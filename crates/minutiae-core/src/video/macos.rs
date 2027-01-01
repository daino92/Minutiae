//! Video through ScreenCaptureKit, which writes the movie itself.

use std::{
    path::Path,
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{Receiver, channel},
    },
    time::Duration,
};

use screencapturekit::{
    content_sharing_picker::{
        SCContentSharingPicker, SCContentSharingPickerConfiguration, SCContentSharingPickerMode,
        SCPickerOutcome, SCPickerResult,
    },
    recording_output::{
        RecordingCallbacks, SCRecordingOutput, SCRecordingOutputCodec,
        SCRecordingOutputConfiguration, SCRecordingOutputFileType,
    },
    stream::{SCStream, configuration::SCStreamConfiguration, delegate_trait::StreamCallbacks},
};

use super::VideoState;
use crate::{Error, Result};

/// Enough for slides and faces, and much smaller than 30.
const FRAMES_PER_SECOND: u32 = 15;
/// The longer side of the picture, in pixels.
const MAX_SIDE: u32 = 1920;
/// A movie that is not completed cannot be played, so wait for it.
const FINISH_WAIT: Duration = Duration::from_secs(20);

/// What the user chose to record.
#[derive(Debug)]
pub struct VideoSource(SCPickerResult);

impl VideoSource {
    /// Whether this computer can record video. It needs macOS 15.
    #[must_use]
    pub fn is_supported() -> bool {
        SCRecordingOutput::is_available() && SCContentSharingPicker::is_available()
    }

    /// Lets the user choose a window, an app or a screen in a dialog of macOS.
    /// Returns `None` if they cancel.
    ///
    /// It waits for the user, and the app must be running its event loop, so
    /// do not call it from the main thread.
    ///
    /// # Errors
    ///
    /// Fails if this version of macOS cannot record video or the dialog fails.
    pub fn choose() -> Result<Option<Self>> {
        if !Self::is_supported() {
            return Err(Error::VideoUnsupported);
        }
        let mut dialog = SCContentSharingPickerConfiguration::new().map_err(failed)?;
        dialog.set_allowed_picker_modes(&[
            SCContentSharingPickerMode::SingleWindow,
            SCContentSharingPickerMode::SingleApplication,
            SCContentSharingPickerMode::SingleDisplay,
        ]);
        let (sender, answer) = channel();
        SCContentSharingPicker::show(&dialog, move |outcome| {
            // Nobody waits any more if the app is closing.
            let _ = sender.send(outcome);
        });
        match answer.recv() {
            Ok(SCPickerOutcome::Picked(result)) => Ok(Some(Self(result))),
            Ok(SCPickerOutcome::Cancelled) | Err(_) => Ok(None),
            Ok(SCPickerOutcome::Error(message)) => Err(Error::Video(message)),
        }
    }
}

type State = Arc<Mutex<VideoState>>;

/// A movie in progress.
pub(crate) struct VideoRecording {
    stream: SCStream,
    /// Keeps the output alive until the movie is complete.
    _output: SCRecordingOutput,
    state: State,
    /// Gets a message when the file is complete, or never will be.
    ended: Receiver<()>,
}

impl VideoRecording {
    pub(crate) fn start(source: &VideoSource, path: &Path) -> Result<Self> {
        let (width, height) = fit(source.0.pixel_size());
        let picture = SCStreamConfiguration::new()
            .with_width(width)
            .with_height(height)
            .with_scales_to_fit(true)
            .with_fps(FRAMES_PER_SECOND)
            .with_captures_audio(true)
            .with_excludes_current_process_audio(true)
            .with_captures_microphone(true)
            .map_err(failed)?;
        let file = SCRecordingOutputConfiguration::new()
            .map_err(failed)?
            .with_output_url(path)
            .map_err(failed)?
            .with_video_codec(SCRecordingOutputCodec::H264)
            .with_output_file_type(SCRecordingOutputFileType::MP4);

        let state = State::new(Mutex::new(VideoState::Recording));
        let (on_finish, ended) = channel();
        let on_fail = on_finish.clone();
        let output = SCRecordingOutput::new_with_delegate(
            &file,
            RecordingCallbacks::new()
                .on_fail({
                    let state = Arc::clone(&state);
                    move |error| {
                        fail(&state, error);
                        let _ = on_fail.send(());
                    }
                })
                .on_finish(move || {
                    let _ = on_finish.send(());
                }),
        )
        .ok_or(Error::VideoUnsupported)?;
        let on_stop = Arc::clone(&state);
        let on_inactive = Arc::clone(&state);
        let on_active = Arc::clone(&state);
        let stream = SCStream::new_with_delegate(
            &source.0.filter(),
            &picture,
            StreamCallbacks::new()
                .on_error(move |error| fail(&on_stop, error.to_string()))
                .on_inactive(move || {
                    replace(
                        &on_inactive,
                        &VideoState::Recording,
                        VideoState::WindowClosed,
                    );
                })
                .on_active(move || {
                    replace(&on_active, &VideoState::WindowClosed, VideoState::Recording);
                }),
        )
        .map_err(failed)?;
        stream.add_recording_output(&output).map_err(failed)?;
        stream.start_capture().map_err(failed)?;
        Ok(Self {
            stream,
            _output: output,
            state,
            ended,
        })
    }

    pub(crate) fn state(&self) -> VideoState {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Stops and waits until the movie is complete.
    pub(crate) fn stop(self) -> VideoState {
        // It fails if the stream ended by itself; the movie may still be fine.
        let stopped = self.stream.stop_capture();
        if self.ended.recv_timeout(FINISH_WAIT).is_err() {
            let reason = stopped.err().map_or_else(
                || "the movie was not completed in time".to_owned(),
                |error| error.to_string(),
            );
            fail(&self.state, reason);
        }
        self.state()
    }
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::Video(error.to_string())
}

/// Notes why the movie stopped. The first reason is the real one.
fn fail(state: &State, reason: String) {
    let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
    if !matches!(*state, VideoState::Failed(_)) {
        *state = VideoState::Failed(reason);
    }
}

fn replace(state: &State, old: &VideoState, new: VideoState) {
    let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
    if *state == *old {
        *state = new;
    }
}

/// Shrinks a picture to [`MAX_SIDE`]. Encoders need even sides.
fn fit((width, height): (u32, u32)) -> (u32, u32) {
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

    #[test]
    fn the_first_failure_is_kept() {
        let state = State::new(Mutex::new(VideoState::Recording));
        replace(&state, &VideoState::Recording, VideoState::WindowClosed);
        fail(&state, "first".to_owned());
        fail(&state, "second".to_owned());
        replace(&state, &VideoState::WindowClosed, VideoState::Recording);
        let state = state.lock().unwrap().clone();
        assert_eq!(state, VideoState::Failed("first".to_owned()));
    }
}
