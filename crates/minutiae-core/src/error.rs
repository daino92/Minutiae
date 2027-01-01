//! The error type of the crate.

use std::{io, path::PathBuf};

use crate::meeting::{MeetingId, Track};

/// Result with the crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong in the core.
///
/// A message does not repeat its cause; follow [`source`](std::error::Error::source)
/// for that.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Reading or writing a file failed.
    #[error("cannot access {path}")]
    Io {
        /// The file or folder.
        path: PathBuf,
        /// The cause.
        source: io::Error,
    },
    /// A stored file is not valid JSON of the expected shape.
    #[error("invalid data in {path}")]
    Json {
        /// The file.
        path: PathBuf,
        /// The cause.
        source: serde_json::Error,
    },
    /// The text is not a meeting id.
    #[error("invalid meeting id: {0:?}")]
    InvalidMeetingId(String),
    /// No meeting has this id.
    #[error("no meeting with id {0}")]
    MeetingNotFound(String),
    /// An audio file cannot be read or written.
    #[error("cannot process audio file {path}")]
    Wav {
        /// The file.
        path: PathBuf,
        /// The cause.
        source: hound::Error,
    },
    /// Converting the sample rate failed.
    #[error("cannot resample audio: {0}")]
    Resample(String),
    /// The computer has no device for this track.
    #[error("no audio device for the {0} track")]
    NoAudioDevice(Track),
    /// The output device is also a microphone, as with some USB headsets.
    #[error(
        "cannot record system audio from an output device that has its own microphone; choose another output device"
    )]
    OutputHasMicrophone,
    /// An audio device refused to work.
    #[error("cannot record the {track} track")]
    AudioDevice {
        /// The track being recorded.
        track: Track,
        /// The cause.
        source: cpal::Error,
    },
    /// The thread that writes a track stopped unexpectedly.
    #[error("the writer of the {0} track stopped unexpectedly")]
    WriterStopped(Track),
    /// Video cannot be recorded on this computer.
    #[error("video recording needs macOS 15 or Windows 10, or later")]
    VideoUnsupported,
    /// The operating system refused to record video.
    #[error("cannot record video: {0}")]
    Video(String),
    /// The meeting has no audio.
    #[error("meeting {0} has no audio")]
    NoAudio(MeetingId),
    /// The language is unknown to Whisper.
    #[error("unknown language: {0:?}; use a code such as \"el\" or \"auto\"")]
    UnknownLanguage(String),
    /// The Whisper model cannot be loaded.
    #[error("cannot load the Whisper model {path}")]
    Model {
        /// The model file.
        path: PathBuf,
        /// The cause.
        source: whisper_rs::WhisperError,
    },
    /// Whisper failed.
    #[error("transcription failed")]
    Whisper(#[from] whisper_rs::WhisperError),
    /// The meeting has no transcript, or nothing was said in it.
    #[error("meeting {0} has no transcript to summarize")]
    NoTranscript(MeetingId),
    /// The address of the language model cannot be used.
    #[error("invalid model address {0:?}; use https, or http on this computer only")]
    LlmAddress(String),
    /// The language model has no name.
    #[error("the language model needs a name")]
    NoModelName,
    /// The certificate file holds no certificate.
    #[error("no certificate in {0}")]
    NoCertificate(PathBuf),
    /// The language model could not be reached or refused to answer.
    #[error("the language model failed: {0}")]
    Llm(String),
    /// The language model did not answer in the requested form.
    #[error("the language model gave an unusable summary: {0}")]
    InvalidSummary(String),
    /// The settings are invalid.
    #[error("invalid settings in {path}: {message}")]
    Config {
        /// The settings file.
        path: PathBuf,
        /// What is wrong.
        message: String,
    },
    /// The meetings folder in the settings is not a full path.
    #[error("the storage folder {0:?} is not a full path; start it at the root or with ~/")]
    RelativeFolder(PathBuf),
    /// The operating system reports no home folder.
    #[error("cannot find the home folder of the user")]
    NoHomeFolder,
}

impl Error {
    /// Returns a `map_err` adapter that adds the path to an I/O error.
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Self {
        let path = path.into();
        move |source| Self::Io { path, source }
    }

    /// Returns a `map_err` adapter that adds the path to an audio file error.
    pub(crate) fn wav(path: impl Into<PathBuf>) -> impl FnOnce(hound::Error) -> Self {
        let path = path.into();
        move |source| Self::Wav { path, source }
    }
}
