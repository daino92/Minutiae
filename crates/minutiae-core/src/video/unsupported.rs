//! Stands in where video cannot be recorded yet. Its types have no values.

use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use super::{Soundtrack, VideoState};
use crate::{Error, Result};

/// What the user chose to record.
#[derive(Debug)]
pub enum VideoSource {}

impl VideoSource {
    /// Whether this computer can record video.
    #[must_use]
    pub fn is_supported() -> bool {
        false
    }

    /// Lets the user choose what is recorded. Returns `None` if they cancel.
    ///
    /// # Errors
    ///
    /// Always fails on this operating system.
    pub fn choose() -> Result<Option<Self>> {
        Err(Error::VideoUnsupported)
    }
}

pub(crate) enum VideoRecording {}

impl VideoRecording {
    pub(crate) fn soundtrack() -> Option<Arc<Soundtrack>> {
        None
    }

    pub(crate) fn start(
        source: &VideoSource,
        _path: &Path,
        _started: Instant,
        _sound: Option<Arc<Soundtrack>>,
    ) -> Result<Self> {
        match *source {}
    }

    pub(crate) fn state(&self) -> VideoState {
        match *self {}
    }

    pub(crate) fn stop(self, _length: Duration) -> VideoState {
        match self {}
    }
}
