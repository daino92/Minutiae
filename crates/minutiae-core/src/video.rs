//! Records the picture of a meeting, together with its sound, as a movie.
//!
//! The user chooses in a dialog of the operating system what is recorded, so
//! Minutiae never sees more of the screen than that. The movie is an extra:
//! the audio tracks do not depend on it.

#[cfg(target_os = "macos")]
#[path = "video/macos.rs"]
mod platform;
#[cfg(not(target_os = "macos"))]
#[path = "video/unsupported.rs"]
mod platform;

pub(crate) use platform::VideoRecording;
pub use platform::VideoSource;

/// How the movie of a recording stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoState {
    /// It is being recorded.
    Recording,
    /// Every chosen window is closed. It goes on when one opens again.
    WindowClosed,
    /// It stopped for this reason.
    Failed(String),
}
