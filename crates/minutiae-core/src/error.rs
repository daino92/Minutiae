//! The error type of the crate.

use std::{io, path::PathBuf};

/// Result with the crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong in the core.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Reading or writing a file failed.
    #[error("cannot access {path}: {source}")]
    Io {
        /// The file or folder.
        path: PathBuf,
        /// The cause.
        source: io::Error,
    },
    /// A stored file is not valid JSON of the expected shape.
    #[error("invalid data in {path}: {source}")]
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
}

impl Error {
    /// Returns a `map_err` adapter that adds the path to an I/O error.
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Self {
        let path = path.into();
        move |source| Self::Io { path, source }
    }
}
