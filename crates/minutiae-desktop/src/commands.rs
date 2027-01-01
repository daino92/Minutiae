//! What the user interface can ask for.
//!
//! All commands are `async`, which makes Tauri run them outside the thread of
//! the window.

use std::{fs, thread};

use minutiae_api::{
    MeetingDetail, MeetingItem, Model, RecordingStatus, Settings, Status, Stopped, Video,
};
use minutiae_core::{
    Error,
    meeting::{Meeting, MeetingId, Track},
    recorder::Consent,
    store::MeetingStore,
    video::{VideoSource, VideoState},
};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::{
    state::{AppState, Progress, Task, describe},
    view,
};

type Answer<T> = Result<T, String>;

fn text(error: impl std::error::Error) -> String {
    describe(&error)
}

fn parse(id: &str) -> Answer<MeetingId> {
    id.parse().map_err(|error: Error| text(error))
}

#[tauri::command(async)]
pub fn list_meetings(state: State<'_, AppState>) -> Answer<Vec<MeetingItem>> {
    let store = state.store().map_err(text)?;
    store
        .list()
        .map_err(text)?
        .into_iter()
        .map(|meeting| item(&state, &store, meeting))
        .collect()
}

fn item(state: &AppState, store: &MeetingStore, meeting: Meeting) -> Answer<MeetingItem> {
    let progress = state.progress(&meeting.id);
    let status = match progress {
        _ if state.is_recording(&meeting.id) => Status::Recording,
        Some(Progress::Running(Task::Transcribe)) => Status::Transcribing,
        Some(Progress::Running(Task::Summarize)) => Status::Summarizing,
        _ => {
            let transcript = store.load_transcript(&meeting.id).map_err(text)?;
            let summary = store.load_summary(&meeting.id).map_err(text)?;
            view::resting_status(transcript.map(|t| !t.is_empty()), summary.is_some())
        }
    };
    let (day, when) = view::dates(meeting.started_at);
    Ok(MeetingItem {
        id: meeting.id.to_string(),
        title: meeting.title,
        day,
        when,
        length: view::length(meeting.duration_ms),
        status,
        error: match progress {
            Some(Progress::Failed(reason)) => Some(reason),
            _ => None,
        },
    })
}

#[tauri::command(async)]
pub fn meeting(state: State<'_, AppState>, id: &str) -> Answer<MeetingDetail> {
    let id = parse(id)?;
    let store = state.store().map_err(text)?;
    let folder = store.folder(&id);
    let mut files: Vec<String> = fs::read_dir(&folder)
        .map_err(text)?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.'))
        .collect();
    files.sort();
    Ok(MeetingDetail {
        has_video: store.video_path(&id).exists(),
        minutes: store.load_summary(&id).map_err(text)?.map(view::minutes),
        lines: store
            .load_transcript(&id)
            .map_err(text)?
            .unwrap_or_default()
            .segments()
            .iter()
            .map(view::line)
            .collect(),
        files,
        folder: folder.display().to_string(),
    })
}

/// Starts a recording. With `video`, the user first chooses what is recorded.
/// Returns whether a recording is running; it is not if they cancel.
#[tauri::command(async)]
pub fn start_recording(
    state: State<'_, AppState>,
    title: &str,
    everyone_agreed: bool,
    video: bool,
) -> Answer<bool> {
    if !everyone_agreed {
        return Err("Everyone has to agree first.".to_owned());
    }
    let title = match title.trim() {
        "" => "Meeting",
        title => title,
    };
    if state.has_recording() {
        return Ok(true);
    }
    let source = if video {
        let Some(source) = VideoSource::choose().map_err(text)? else {
            return Ok(false);
        };
        Some(source)
    } else {
        None
    };
    state
        .start_recording(title, Consent::confirmed_by_user(), source.as_ref())
        .map_err(text)?;
    Ok(true)
}

/// Ends the recording and starts to transcribe it.
#[tauri::command(async)]
pub fn stop_recording(app: AppHandle) -> Answer<Option<Stopped>> {
    let Some(ended) = app.state::<AppState>().stop_recording().map_err(text)? else {
        return Ok(None);
    };
    let id = ended.id.to_string();
    spawn(&app, ended.id, Task::Transcribe);
    Ok(Some(Stopped {
        id,
        video_error: ended.video_error,
    }))
}

#[tauri::command(async)]
pub fn recording_status(state: State<'_, AppState>) -> Option<RecordingStatus> {
    let status = state.recording_status()?;
    let level = |track| {
        status
            .levels
            .iter()
            .find(|level| level.track == track)
            .map_or((0.0, false), |level| (level.peak, level.heard))
    };
    let (me, me_heard) = level(Track::Microphone);
    let (others, others_heard) = level(Track::System);
    Some(RecordingStatus {
        title: status.title,
        seconds: status.seconds,
        me,
        others,
        me_heard,
        others_heard,
        healthy: status.healthy,
        video: status.video.map(|video| match video {
            VideoState::Recording => Video::Recording,
            VideoState::WindowClosed => Video::WindowClosed,
            VideoState::Failed(reason) => Video::Failed(reason),
        }),
    })
}

#[tauri::command(async)]
pub fn transcribe(app: AppHandle, id: &str) -> Answer<()> {
    spawn(&app, parse(id)?, Task::Transcribe);
    Ok(())
}

/// Writes the minutes. `allowed_host` is the computer that the user agreed to
/// send the transcript to; the settings may have changed since.
#[tauri::command(async)]
pub fn summarize(app: AppHandle, id: &str, allowed_host: Option<String>) -> Answer<()> {
    let id = parse(id)?;
    let llm = app.state::<AppState>().config().map_err(text)?.llm;
    if let Some(llm) = llm
        && let Some(host) = llm.remote_host().map_err(text)?
        && allowed_host.as_ref() != Some(&host)
    {
        return Err(format!(
            "The transcript would go to {host} without your approval."
        ));
    }
    spawn(&app, id, Task::Summarize);
    Ok(())
}

fn spawn(app: &AppHandle, id: MeetingId, task: Task) {
    if app.state::<AppState>().begin(&id, task) {
        let app = app.clone();
        thread::spawn(move || app.state::<AppState>().run(&id, task));
    }
}

#[tauri::command(async)]
pub fn open_minutes(app: AppHandle, state: State<'_, AppState>, id: &str) -> Answer<()> {
    let path = state.store().map_err(text)?.minutes_path(&parse(id)?);
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(text)
}

#[tauri::command(async)]
pub fn open_video(app: AppHandle, state: State<'_, AppState>, id: &str) -> Answer<()> {
    let path = state.store().map_err(text)?.video_path(&parse(id)?);
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(text)
}

#[tauri::command(async)]
pub fn show_files(app: AppHandle, state: State<'_, AppState>, id: &str) -> Answer<()> {
    let folder = state.store().map_err(text)?.folder(&parse(id)?);
    app.opener()
        .open_path(folder.to_string_lossy(), None::<&str>)
        .map_err(text)
}

#[tauri::command(async)]
pub fn settings(state: State<'_, AppState>) -> Answer<Settings> {
    let config = state.config().map_err(text)?;
    let model = config
        .llm
        .map(|llm| {
            let remote_host = llm.remote_host().map_err(text)?;
            Answer::Ok(Model {
                name: llm.model,
                url: llm.url,
                has_key: llm.api_key.is_some(),
                remote_host,
            })
        })
        .transpose()?;
    Ok(Settings {
        folder: state.meetings_folder().map_err(text)?.display().to_string(),
        language: config.whisper.language.unwrap_or_else(|| "auto".to_owned()),
        model,
        video_supported: VideoSource::is_supported(),
    })
}

/// Lets the user pick the folder of all meetings.
#[tauri::command(async)]
pub fn choose_folder(app: AppHandle, state: State<'_, AppState>) -> Answer<()> {
    let Some(folder) = app.dialog().file().blocking_pick_folder() else {
        return Ok(());
    };
    let folder = folder.into_path().map_err(text)?;
    state.set_folder(&folder).map_err(text)
}

#[tauri::command(async)]
pub fn set_language(state: State<'_, AppState>, language: &str) -> Answer<()> {
    let language = language.parse().map_err(text)?;
    state.set_language(&language).map_err(text)
}

/// Changes the language model. An empty `key` leaves the saved one as it is.
#[tauri::command(async)]
pub fn set_model(state: State<'_, AppState>, url: &str, name: &str, key: &str) -> Answer<()> {
    let key = Some(key.trim()).filter(|key| !key.is_empty());
    state.set_model(url.trim(), name.trim(), key).map_err(text)
}
