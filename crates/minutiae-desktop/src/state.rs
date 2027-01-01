//! What the app is doing right now.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use jiff::Timestamp;
use minutiae_core::{
    Error, Result,
    config::{AppPaths, Config},
    llm::OpenAiClient,
    meeting::{Meeting, MeetingId},
    recorder::{Consent, Recording, TrackLevel},
    store::MeetingStore,
    summarize::summarize,
    transcribe::{Language, Transcriber},
    video::{VideoSource, VideoState},
};

/// Work that takes a while.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    /// Turning audio into text.
    Transcribe,
    /// Writing the minutes.
    Summarize,
}

/// How the last task of a meeting stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// It is waiting or running.
    Running(Task),
    /// It failed for this reason.
    Failed(String),
}

struct Active {
    store: MeetingStore,
    meeting: Meeting,
    recording: Recording,
}

/// A snapshot of the recording in progress.
pub struct ActiveStatus {
    pub title: String,
    pub seconds: u64,
    pub levels: Vec<TrackLevel>,
    pub healthy: bool,
    pub video: Option<VideoState>,
}

/// A recording that just ended.
#[derive(Debug, PartialEq, Eq)]
pub struct Ended {
    pub id: MeetingId,
    /// Why the movie is missing or ends early, if it does.
    pub video_error: Option<String>,
}

/// Shared by all commands.
pub struct AppState {
    paths: AppPaths,
    active: Mutex<Option<Active>>,
    progress: Mutex<HashMap<MeetingId, Progress>>,
    /// Held while a task runs: two models at once need too much memory.
    worker: Mutex<()>,
}

impl AppState {
    pub fn new() -> Result<Self> {
        Ok(Self {
            paths: AppPaths::standard()?,
            active: Mutex::default(),
            progress: Mutex::default(),
            worker: Mutex::default(),
        })
    }

    pub fn config(&self) -> Result<Config> {
        Config::load(&self.paths.config_file())
    }

    /// Opens the folder that the settings name now.
    pub fn store(&self) -> Result<MeetingStore> {
        MeetingStore::open(self.paths.meetings(&self.config()?.storage)?)
    }

    pub fn meetings_folder(&self) -> Result<PathBuf> {
        self.paths.meetings(&self.config()?.storage)
    }

    pub fn set_folder(&self, folder: &Path) -> Result<()> {
        Config::set_folder(&self.paths.config_file(), folder)
    }

    pub fn set_language(&self, language: &Language) -> Result<()> {
        Config::set_language(&self.paths.config_file(), language)
    }

    pub fn set_model(&self, url: &str, name: &str, key: Option<&str>) -> Result<()> {
        Config::set_model(&self.paths.config_file(), url, name, key)
    }

    /// Starts a recording. Does nothing if one is already running.
    pub fn start_recording(
        &self,
        title: &str,
        consent: Consent,
        video: Option<&VideoSource>,
    ) -> Result<()> {
        let mut active = lock(&self.active);
        if active.is_some() {
            return Ok(());
        }
        let store = self.store()?;
        let meeting = store.create(title, Timestamp::now())?;
        match Recording::start(&store, &meeting.id, consent, video) {
            Ok(recording) => {
                *active = Some(Active {
                    store,
                    meeting,
                    recording,
                });
                Ok(())
            }
            Err(error) => {
                // Nothing was recorded, so leave no empty meeting behind.
                store.delete(&meeting.id)?;
                Err(error)
            }
        }
    }

    /// Ends the recording, if there is one.
    pub fn stop_recording(&self) -> Result<Option<Ended>> {
        let Some(Active {
            store,
            mut meeting,
            recording,
        }) = lock(&self.active).take()
        else {
            return Ok(None);
        };
        let report = recording.stop()?;
        meeting.duration_ms = Some(report.duration_ms);
        store.save(&meeting)?;
        Ok(Some(Ended {
            id: meeting.id,
            video_error: report.video_error,
        }))
    }

    pub fn recording_status(&self) -> Option<ActiveStatus> {
        lock(&self.active).as_ref().map(|active| ActiveStatus {
            title: active.meeting.title.clone(),
            seconds: active.recording.elapsed().as_secs(),
            levels: active.recording.levels(),
            healthy: active.recording.is_healthy(),
            video: active.recording.video_state(),
        })
    }

    pub fn has_recording(&self) -> bool {
        lock(&self.active).is_some()
    }

    pub fn is_recording(&self, id: &MeetingId) -> bool {
        lock(&self.active)
            .as_ref()
            .is_some_and(|active| active.meeting.id == *id)
    }

    pub fn progress(&self, id: &MeetingId) -> Option<Progress> {
        lock(&self.progress).get(id).cloned()
    }

    /// Marks a task as running. Returns whether the caller should run it.
    pub fn begin(&self, id: &MeetingId, task: Task) -> bool {
        let mut progress = lock(&self.progress);
        if let Some(Progress::Running(_)) = progress.get(id) {
            return false;
        }
        progress.insert(id.clone(), Progress::Running(task));
        true
    }

    /// Runs a task that [`begin`](Self::begin) allowed, and notes its result.
    pub fn run(&self, id: &MeetingId, task: Task) {
        let result = {
            let _worker = lock(&self.worker);
            match task {
                Task::Transcribe => self.transcribe(id),
                Task::Summarize => self.summarize(id),
            }
        };
        let mut progress = lock(&self.progress);
        match result {
            Ok(()) => progress.remove(id),
            Err(error) => progress.insert(id.clone(), Progress::Failed(describe(&error))),
        };
    }

    fn transcribe(&self, id: &MeetingId) -> Result<()> {
        let config = self.config()?.whisper;
        let language = match config.language {
            Some(text) => text.parse()?,
            None => Language::Auto,
        };
        let model = config.model.unwrap_or_else(|| self.paths.default_model());
        Transcriber::load(&model, language)?.transcribe(&self.store()?, id)?;
        Ok(())
    }

    fn summarize(&self, id: &MeetingId) -> Result<()> {
        let llm = self
            .config()?
            .llm
            .ok_or_else(|| Error::Llm("no model is set in the settings file".to_owned()))?;
        summarize(&self.store()?, id, &OpenAiClient::new(llm)?)?;
        Ok(())
    }
}

/// An error with all its causes.
pub fn describe(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text = format!("{text}: {cause}");
        source = cause.source();
    }
    text
}

/// A panic elsewhere must not block the whole app.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meeting_has_one_task_at_a_time() {
        let state = AppState::new().unwrap();
        let id = "20270101-080000".parse().unwrap();
        assert!(state.begin(&id, Task::Transcribe));
        assert!(!state.begin(&id, Task::Summarize));
        assert_eq!(
            state.progress(&id),
            Some(Progress::Running(Task::Transcribe))
        );
    }

    #[test]
    fn stopping_without_a_recording_is_fine() {
        let state = AppState::new().unwrap();
        assert_eq!(state.stop_recording().unwrap(), None);
        assert!(state.recording_status().is_none());
    }
}
