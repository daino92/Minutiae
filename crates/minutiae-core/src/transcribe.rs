//! Turns recorded tracks into text with a local Whisper model.

use std::{path::Path, thread};

use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::{
    Error, Result,
    audio::{SAMPLE_RATE, read_track},
    meeting::{MeetingId, Segment, Speaker, Track, Transcript},
    store::MeetingStore,
};

/// Whisper invents text for silence, so anything quieter than this is not
/// treated as speech.
const SPEECH_PEAK: f32 = 0.005;
const SAMPLES_PER_MS: u64 = SAMPLE_RATE as u64 / 1000;
/// Sound this much quieter than the loudest part of a sentence is background.
const BACKGROUND: f32 = 0.05;
/// How precisely the edges of a sentence are found.
const EDGE_MS: u64 = 50;
const MAX_THREADS: usize = 8;

/// The language spoken in a meeting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Language {
    /// Detected by Whisper from the first 30 seconds of each track.
    Auto,
    /// A code known to Whisper, such as `el`, `en` or `de`.
    Code(String),
}

impl Language {
    /// The code, or `auto`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Auto => "auto",
            Self::Code(code) => code,
        }
    }
}

impl std::str::FromStr for Language {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        if text == "auto" {
            Ok(Self::Auto)
        } else if !text.contains('\0') && whisper_rs::get_lang_id(text).is_some() {
            Ok(Self::Code(text.to_owned()))
        } else {
            Err(Error::UnknownLanguage(text.to_owned()))
        }
    }
}

/// A loaded Whisper model.
pub struct Transcriber {
    context: WhisperContext,
    language: Language,
}

impl Transcriber {
    /// Loads a model in the `ggml` format of whisper.cpp.
    ///
    /// # Errors
    ///
    /// Fails if the file is missing or is not a model.
    pub fn load(model: &Path, language: Language) -> Result<Self> {
        std::fs::metadata(model).map_err(Error::io(model))?;
        // Sends whisper.cpp's own messages to nowhere instead of stderr.
        whisper_rs::install_logging_hooks();
        let context = WhisperContext::new_with_params(model, WhisperContextParameters::default())
            .map_err(|source| Error::Model {
            path: model.to_owned(),
            source,
        })?;
        Ok(Self { context, language })
    }

    /// Transcribes every track of a meeting and stores the result.
    ///
    /// # Errors
    ///
    /// Fails if the meeting has no audio, or if a track cannot be read or
    /// transcribed.
    pub fn transcribe(&self, store: &MeetingStore, id: &MeetingId) -> Result<Transcript> {
        let mut segments = Vec::new();
        let mut found_audio = false;
        // One track at a time, to keep memory use low.
        for track in Track::ALL {
            let path = store.track_path(id, track);
            if path.exists() {
                found_audio = true;
                segments.extend(self.transcribe_samples(&read_track(&path)?, track.speaker())?);
            }
        }
        if !found_audio {
            return Err(Error::NoAudio(id.clone()));
        }
        let transcript = Transcript::new(segments);
        store.save_transcript(id, &transcript)?;
        Ok(transcript)
    }

    fn transcribe_samples(&self, samples: &[f32], speaker: Speaker) -> Result<Vec<Segment>> {
        if !has_speech(samples) {
            return Ok(Vec::new());
        }
        let mut state = self.context.create_state()?;
        state.full(self.parameters(), samples)?;

        let mut segments = Vec::new();
        for segment in state.as_iter() {
            // Whisper counts in hundredths of a second.
            let start_ms = u64::try_from(segment.start_timestamp()).unwrap_or(0) * 10;
            let end_ms = u64::try_from(segment.end_timestamp()).unwrap_or(0) * 10;
            let text = segment.to_str_lossy()?.trim().to_owned();
            if !text.is_empty() && has_speech(range(samples, start_ms, end_ms)) {
                let (start_ms, end_ms) = spoken(samples, start_ms, end_ms);
                segments.push(Segment {
                    speaker,
                    start_ms,
                    end_ms,
                    text,
                });
            }
        }
        Ok(segments)
    }

    fn parameters(&self) -> FullParams<'_, '_> {
        let mut parameters = FullParams::new(SamplingStrategy::BeamSearch {
            beam_size: 5,
            patience: -1.0,
        });
        parameters.set_language(match &self.language {
            Language::Auto => None,
            Language::Code(code) => Some(code),
        });
        let threads = thread::available_parallelism().map_or(4, usize::from);
        parameters.set_n_threads(i32::try_from(threads.min(MAX_THREADS)).unwrap_or(4));
        // Without this, one wrong sentence can repeat for minutes.
        parameters.set_no_context(true);
        parameters.set_suppress_nst(true);
        parameters.set_print_progress(false);
        parameters.set_print_realtime(false);
        parameters.set_print_special(false);
        parameters.set_print_timestamps(false);
        parameters
    }
}

fn has_speech(samples: &[f32]) -> bool {
    samples.iter().any(|sample| sample.abs() > SPEECH_PEAK)
}

/// The samples between two times, as far as they exist.
fn range(samples: &[f32], start_ms: u64, end_ms: u64) -> &[f32] {
    let index = |ms: u64| {
        usize::try_from(ms.saturating_mul(SAMPLES_PER_MS))
            .map_or(samples.len(), |index| index.min(samples.len()))
    };
    let (start, end) = (index(start_ms), index(end_ms));
    &samples[start..end.max(start)]
}

/// Moves the edges of a sentence to where the sound is.
///
/// Whisper often counts the silence before a sentence as part of it. The tracks
/// are then merged in the wrong order.
fn spoken(samples: &[f32], start_ms: u64, end_ms: u64) -> (u64, u64) {
    let peak = |samples: &[f32]| samples.iter().fold(0_f32, |peak, s| peak.max(s.abs()));
    let limit = SPEECH_PEAK.max(peak(range(samples, start_ms, end_ms)) * BACKGROUND);
    let is_loud = |ms: &u64| peak(range(samples, *ms, end_ms.min(ms + EDGE_MS))) > limit;
    let mut steps = (start_ms..end_ms).step_by(EDGE_MS as usize);
    let Some(first) = steps.find(is_loud) else {
        return (start_ms, end_ms);
    };
    let last = steps.filter(is_loud).last().unwrap_or(first);
    (first, end_ms.min(last + EDGE_MS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_starts_and_ends_with_its_sound() {
        // Room noise for 10 s, speech from 4 s to 6 s.
        let mut samples = vec![0.006; 160_000];
        samples[64_000..96_000].fill(0.4);
        assert_eq!(spoken(&samples, 0, 10_000), (4_000, 6_000));
        assert_eq!(spoken(&samples, 4_500, 5_000), (4_500, 5_000));
        // The end may lie after the last sample.
        assert_eq!(spoken(&samples, 5_000, 12_000), (5_000, 6_000));
        assert_eq!(spoken(&[0.0; 16_000], 0, 1_000), (0, 1_000));
    }

    #[test]
    fn languages_are_checked() {
        assert_eq!("auto".parse::<Language>().unwrap(), Language::Auto);
        assert_eq!(
            "el".parse::<Language>().unwrap(),
            Language::Code("el".to_owned())
        );
        assert!("klingon".parse::<Language>().is_err());
        assert!("e\0l".parse::<Language>().is_err());
    }

    #[test]
    fn range_never_leaves_the_track() {
        let samples = [0.0; 32];
        assert_eq!(range(&samples, 1, 2).len(), 16);
        assert_eq!(range(&samples, 1, 500).len(), 16);
        assert_eq!(range(&samples, 500, 900).len(), 0);
        assert_eq!(range(&samples, 2, 1).len(), 0);
    }

    #[test]
    fn a_missing_model_is_reported() {
        let result = Transcriber::load(Path::new("no-such-model.bin"), Language::Auto);
        assert!(matches!(result, Err(Error::Io { .. })));
    }
}
