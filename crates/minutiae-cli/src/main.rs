//! Command line front end of Minutiae.

use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
    sync::mpsc::{RecvTimeoutError, channel},
    thread,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use jiff::{Timestamp, tz::TimeZone};
use minutiae_core::{
    audio::import_wav,
    config::{AppPaths, Config, WhisperConfig},
    llm::OpenAiClient,
    meeting::{Meeting, MeetingId, Summary, Track},
    recorder::{Consent, Recording, RecordingReport},
    store::MeetingStore,
    summarize::summarize,
    transcribe::{Language, Transcriber},
};

const HEALTH_CHECK_INTERVAL: Duration = Duration::from_millis(500);

/// Records, transcribes and summarizes meetings on this computer.
#[derive(Parser)]
#[command(name = "minutiae", version)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Record the microphone and the computer's audio
    Record {
        /// Title of the meeting
        title: String,
    },
    /// Add an existing WAV recording
    Import {
        /// The WAV file
        file: PathBuf,
        /// Title of the meeting
        title: String,
    },
    /// Turn a meeting's audio into text
    Transcribe {
        /// Id of the meeting
        id: MeetingId,
        /// Language code such as "el", or "auto"
        #[arg(long)]
        language: Option<Language>,
    },
    /// Write the minutes with the configured language model
    Summarize {
        /// Id of the meeting
        id: MeetingId,
    },
    /// List all meetings
    List,
    /// Show the minutes and the transcript of a meeting
    Show {
        /// Id of the meeting
        id: MeetingId,
    },
    /// Show where settings, models and meetings are kept
    Paths,
}

fn main() -> Result<()> {
    let arguments = Arguments::parse();
    let paths = AppPaths::standard()?;
    let config = Config::load(&paths.config_file())?;
    let meetings = paths.meetings(&config.storage)?;
    if matches!(arguments.command, Command::Paths) {
        println!("settings: {}", paths.config_file().display());
        println!(
            "model:    {}",
            model_path(&paths, &config.whisper).display()
        );
        println!("meetings: {}", meetings.display());
        return Ok(());
    }
    let store = MeetingStore::open(meetings)?;
    match arguments.command {
        Command::Record { title } => record(&store, &title),
        Command::Import { file, title } => import(&store, &file, &title),
        Command::Transcribe { id, language } => {
            transcribe(&store, &paths, config.whisper, &id, language)
        }
        Command::Summarize { id } => {
            let llm = config.llm.with_context(|| {
                format!(
                    "no language model is set; add an [llm] section to {}",
                    paths.config_file().display()
                )
            })?;
            print_summary(&summarize(&store, &id, &OpenAiClient::new(llm)?)?);
            Ok(())
        }
        Command::List => list(&store),
        Command::Show { id } => show(&store, &id),
        // Handled above, because it must not create the folder.
        Command::Paths => Ok(()),
    }
}

fn record(store: &MeetingStore, title: &str) -> Result<()> {
    print!("Has every participant agreed to be recorded? [y/N] ");
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
        bail!("not recording without everyone's consent");
    }

    let mut meeting = store.create(title, Timestamp::now())?;
    let recording = match Recording::start(store, &meeting.id, Consent::confirmed_by_user()) {
        Ok(recording) => recording,
        Err(error) => {
            // Nothing was recorded, so leave no empty meeting behind.
            store.delete(&meeting.id)?;
            return Err(error.into());
        }
    };
    println!("Recording. Press Enter to stop.");
    wait_for_stop(&recording);

    let report = recording.stop()?;
    meeting.duration_ms = Some(report.duration_ms);
    store.save(&meeting)?;
    print_problems(&report);
    println!("Saved {}", meeting.id);
    Ok(())
}

/// Returns when the user presses Enter or a track fails.
fn wait_for_stop(recording: &Recording) {
    let (sender, enter) = channel();
    thread::spawn(move || {
        let mut line = String::new();
        // The end of the input also means stop.
        let _ = io::stdin().lock().read_line(&mut line);
        let _ = sender.send(());
    });
    while enter.recv_timeout(HEALTH_CHECK_INTERVAL) == Err(RecvTimeoutError::Timeout) {
        if !recording.is_healthy() {
            eprintln!("A track stopped working; ending the recording.");
            return;
        }
    }
}

fn print_problems(report: &RecordingReport) {
    for track in &report.tracks {
        if let Some(error) = &track.device_error {
            eprintln!("Warning: {} stopped early: {error}", track.track);
        }
        if track.dropped_buffers > 0 {
            eprintln!(
                "Warning: {} lost {} buffers",
                track.track, track.dropped_buffers
            );
        }
        if track.silent {
            eprintln!(
                "Warning: {} is completely silent; check the recording permission of this terminal",
                track.track
            );
        }
    }
}

fn import(store: &MeetingStore, file: &std::path::Path, title: &str) -> Result<()> {
    let mut meeting = store.create(title, Timestamp::now())?;
    match import_wav(file, &store.track_path(&meeting.id, Track::System)) {
        Ok(duration_ms) => meeting.duration_ms = Some(duration_ms),
        Err(error) => {
            store.delete(&meeting.id)?;
            return Err(error.into());
        }
    }
    store.save(&meeting)?;
    println!("Saved {}", meeting.id);
    Ok(())
}

fn transcribe(
    store: &MeetingStore,
    paths: &AppPaths,
    config: WhisperConfig,
    id: &MeetingId,
    language: Option<Language>,
) -> Result<()> {
    store.load(id)?;
    let model = model_path(paths, &config);
    let language = match (language, config.language) {
        (Some(language), _) => language,
        (None, Some(text)) => text.parse()?,
        (None, None) => Language::Auto,
    };
    let transcript = Transcriber::load(&model, language)?.transcribe(store, id)?;
    if transcript.is_empty() {
        println!("No speech found.");
    }
    for segment in transcript.segments() {
        println!("{segment}");
    }
    Ok(())
}

fn model_path(paths: &AppPaths, config: &WhisperConfig) -> PathBuf {
    config
        .model
        .clone()
        .unwrap_or_else(|| paths.default_model())
}

fn list(store: &MeetingStore) -> Result<()> {
    for meeting in store.list()? {
        println!("{}", describe(&meeting));
    }
    Ok(())
}

fn show(store: &MeetingStore, id: &MeetingId) -> Result<()> {
    println!("{}", describe(&store.load(id)?));
    if let Some(summary) = store.load_summary(id)? {
        println!();
        print_summary(&summary);
    }
    if let Some(transcript) = store.load_transcript(id)? {
        println!("\nTranscript");
        for segment in transcript.segments() {
            println!("{segment}");
        }
    }
    Ok(())
}

fn describe(meeting: &Meeting) -> String {
    let start = meeting.started_at.to_zoned_datetime(TimeZone::system());
    let length = meeting.duration_ms.map_or_else(
        || "unfinished".to_owned(),
        |ms| format!("{}:{:02}", ms / 60_000, ms / 1_000 % 60),
    );
    format!(
        "{}  {}  {length}  {}",
        meeting.id,
        start.strftime("%Y-%m-%d %H:%M"),
        meeting.title
    )
}

fn print_summary(summary: &Summary) {
    println!("{}", summary.overview);
    if !summary.decisions.is_empty() {
        println!("\nDecisions");
        for decision in &summary.decisions {
            println!("- {decision}");
        }
    }
    if !summary.action_items.is_empty() {
        println!("\nAction items");
        for item in &summary.action_items {
            let owner = item.owner.as_deref().unwrap_or("nobody named");
            let due = item.due.as_deref().unwrap_or("no deadline");
            println!("- {} ({owner}, {due})", item.task);
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn arguments_are_consistent() {
        Arguments::command().debug_assert();
    }
}
