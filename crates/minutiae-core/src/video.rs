//! Records the picture of a meeting, together with its sound, as a movie.
//!
//! The user chooses in a dialog of the operating system what is recorded, so
//! Minutiae never sees more of the screen than that. The movie is an extra:
//! the audio tracks do not depend on it.

#[cfg(any(windows, test))]
mod picture;
#[cfg_attr(not(windows), allow(dead_code, reason = "only Windows reads it"))]
mod soundtrack;

#[cfg(target_os = "macos")]
#[path = "video/macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "video/windows.rs"]
mod platform;
#[cfg(not(any(target_os = "macos", windows)))]
#[path = "video/unsupported.rs"]
mod platform;

pub(crate) use platform::VideoRecording;
pub use platform::VideoSource;
#[cfg(any(target_os = "macos", windows))]
use shared::{FINISH_WAIT, FRAMES_PER_SECOND, State, fail, failed, fit};
pub(crate) use soundtrack::Soundtrack;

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

/// What macOS and Windows have in common.
#[cfg(any(target_os = "macos", windows))]
mod shared {
    use std::{
        sync::{Arc, Mutex, PoisonError},
        time::Duration,
    };

    use super::VideoState;
    use crate::Error;

    /// Enough for slides and faces, and much smaller than 30.
    pub(super) const FRAMES_PER_SECOND: u32 = 15;
    /// The longer side of the picture, in pixels.
    const MAX_SIDE: u32 = 1920;
    /// A movie that is not completed cannot be played, so wait for it.
    pub(super) const FINISH_WAIT: Duration = Duration::from_secs(20);

    pub(super) type State = Arc<Mutex<VideoState>>;

    pub(super) fn failed(error: impl std::fmt::Display) -> Error {
        Error::Video(error.to_string())
    }

    /// Notes why the movie stopped. The first reason is the real one.
    pub(super) fn fail(state: &State, reason: String) {
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        if !matches!(*state, VideoState::Failed(_)) {
            *state = VideoState::Failed(reason);
        }
    }

    /// Shrinks a picture to [`MAX_SIDE`]. Encoders need even sides.
    pub(super) fn fit((width, height): (u32, u32)) -> (u32, u32) {
        let longest = width.max(height).max(1);
        let scale = (f64::from(MAX_SIDE) / f64::from(longest)).min(1.0);
        let side = |length: u32| ((f64::from(length) * scale / 2.0).round() as u32).max(1) * 2;
        (side(width), side(height))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_picture_keeps_its_shape_and_has_even_sides() {
            assert_eq!(fit((3840, 2160)), (1920, 1080));
            assert_eq!(fit((1000, 3000)), (640, 1920));
            assert_eq!(fit((801, 601)), (802, 602));
            assert_eq!(fit((0, 0)), (2, 2));
        }
    }
}
