//! What the window shows, and the actions that change it.

use gloo_timers::future::TimeoutFuture;
use leptos::{prelude::*, task::spawn_local};
use minutiae_api::{MeetingDetail, MeetingItem, RecordingStatus, Settings, Status, Stopped};
use wasm_bindgen::JsValue;

use crate::bridge::call;

/// The pages of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Meetings,
    Recording,
    Settings,
}

/// The parts of a meeting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Minutes,
    Transcript,
    Files,
}

/// A question that must be answered first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    NewRecording,
    /// The address and the name of the language model.
    Model,
    /// May the transcript of meeting `id` be sent to `host`?
    SendTo {
        id: String,
        host: String,
    },
}

/// Minutes and seconds.
pub fn clock(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

#[derive(Clone, Copy)]
pub struct AppState {
    pub page: RwSignal<Page>,
    pub tab: RwSignal<Tab>,
    pub meetings: RwSignal<Vec<MeetingItem>>,
    pub selected: RwSignal<Option<String>>,
    pub detail: RwSignal<Option<MeetingDetail>>,
    pub recording: RwSignal<Option<RecordingStatus>>,
    pub settings: RwSignal<Option<Settings>>,
    pub dialog: RwSignal<Option<Dialog>>,
    pub error: RwSignal<Option<String>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            page: RwSignal::new(Page::Meetings),
            tab: RwSignal::new(Tab::Minutes),
            meetings: RwSignal::default(),
            selected: RwSignal::default(),
            detail: RwSignal::default(),
            recording: RwSignal::default(),
            settings: RwSignal::default(),
            dialog: RwSignal::default(),
            error: RwSignal::default(),
        }
    }

    /// The selected meeting.
    pub fn current(self) -> Option<MeetingItem> {
        let id = self.selected.get()?;
        self.meetings
            .with(|all| all.iter().find(|meeting| meeting.id == id).cloned())
    }

    /// How long the recording in progress is.
    pub fn recording_time(self) -> String {
        let seconds = self
            .recording
            .with(|status| status.as_ref().map_or(0, |status| status.seconds));
        clock(seconds)
    }

    /// Runs an action in the background and shows its error, if any.
    fn act(self, action: impl Future<Output = Result<(), String>> + 'static) {
        spawn_local(async move {
            if let Err(error) = action.await {
                self.error.set(Some(error));
            }
        });
    }

    async fn load_meetings(self) -> Result<(), String> {
        let meetings: Vec<MeetingItem> = call("list_meetings", &[]).await?;
        let selected = self.selected.get_untracked();
        if !meetings.iter().any(|m| Some(&m.id) == selected.as_ref()) {
            self.selected
                .set(meetings.first().map(|meeting| meeting.id.clone()));
        }
        if self.meetings.with_untracked(|old| *old != meetings) {
            self.meetings.set(meetings);
        }
        Ok(())
    }

    async fn load_settings(self) -> Result<(), String> {
        self.settings.set(Some(call("settings", &[]).await?));
        Ok(())
    }

    /// Loads everything, and from then on follows what the app is doing.
    pub fn start(self) {
        self.act(self.load_settings());
        // The command line tool may have added a meeting in the meantime.
        Effect::new(move |_| {
            if self.page.get() == Page::Meetings {
                self.act(self.load_meetings());
            }
        });
        let shown = Memo::new(move |_| self.current().map(|m| (m.id, m.status)));
        Effect::new(move |_| match shown.get() {
            Some((id, _)) => self.load_detail(id),
            None => self.detail.set(None),
        });
        spawn_local(async move {
            if let Ok(status) = call("recording_status", &[]).await {
                self.recording.set(status);
            }
            let mut tick = 0_u8;
            loop {
                tick = (tick + 1) % 4;
                TimeoutFuture::new(250).await;
                if self.recording.with_untracked(Option::is_some)
                    && let Ok(status) = call("recording_status", &[]).await
                {
                    self.recording.set(status);
                }
                let busy = self.meetings.with_untracked(|all| {
                    all.iter()
                        .any(|m| matches!(m.status, Status::Transcribing | Status::Summarizing))
                });
                if busy && tick == 0 {
                    // The next round tries again.
                    let _ = self.load_meetings().await;
                }
            }
        });
    }

    fn load_detail(self, id: String) {
        self.act(async move {
            let detail = call("meeting", &[("id", id.as_str().into())]).await?;
            // Another meeting may have been selected in the meantime.
            if self.selected.get_untracked() == Some(id) {
                self.detail.set(Some(detail));
            }
            Ok(())
        });
    }

    pub fn select(self, id: String) {
        self.page.set(Page::Meetings);
        if self.selected.get_untracked().as_ref() != Some(&id) {
            self.detail.set(None);
            self.tab.set(Tab::Minutes);
            self.selected.set(Some(id));
        }
    }

    pub fn start_recording(self, title: String, everyone_agreed: bool, video: bool) {
        self.dialog.set(None);
        self.act(async move {
            let arguments = [
                ("title", title.into()),
                ("everyoneAgreed", everyone_agreed.into()),
                ("video", video.into()),
            ];
            if !call::<bool>("start_recording", &arguments).await? {
                return Ok(());
            }
            self.recording.set(call("recording_status", &[]).await?);
            self.page.set(Page::Recording);
            self.load_meetings().await
        });
    }

    pub fn stop_recording(self) {
        self.act(async move {
            let stopped = call::<Option<Stopped>>("stop_recording", &[]).await;
            self.recording.set(None);
            self.page.set(Page::Meetings);
            self.load_meetings().await?;
            let Some(stopped) = stopped? else {
                return Ok(());
            };
            self.select(stopped.id);
            stopped.video_error.map_or(Ok(()), |reason| {
                Err(format!(
                    "The audio is complete, but the video is not: {reason}"
                ))
            })
        });
    }

    pub fn transcribe(self, id: String) {
        self.act(async move {
            call::<()>("transcribe", &[("id", id.into())]).await?;
            self.load_meetings().await
        });
    }

    /// Writes the minutes, but asks first if the text leaves the computer.
    pub fn ask_for_minutes(self, id: String) {
        self.act(async move {
            self.load_settings().await?;
            let model = self.settings.get_untracked().and_then(|s| s.model);
            match model {
                None => Err("No language model is set. Add one in Settings.".to_owned()),
                Some(model) => {
                    match model.remote_host {
                        Some(host) => self.dialog.set(Some(Dialog::SendTo { id, host })),
                        None => self.summarize(id, None),
                    }
                    Ok(())
                }
            }
        });
    }

    pub fn summarize(self, id: String, allowed_host: Option<String>) {
        self.dialog.set(None);
        self.act(async move {
            let host = allowed_host.map_or(JsValue::NULL, JsValue::from);
            call::<()>("summarize", &[("id", id.into()), ("allowedHost", host)]).await?;
            self.load_meetings().await
        });
    }

    /// Opens something of a meeting in another app.
    pub fn open(self, command: &'static str, id: String) {
        self.act(async move { call(command, &[("id", id.into())]).await });
    }

    pub fn choose_folder(self) {
        self.act(async move {
            call::<()>("choose_folder", &[]).await?;
            self.load_settings().await?;
            self.load_meetings().await
        });
    }

    /// Closes the dialog only if the values can be used.
    pub fn set_model(self, url: String, name: String, key: String) {
        self.error.set(None);
        self.act(async move {
            let arguments = [
                ("url", url.into()),
                ("name", name.into()),
                ("key", key.into()),
            ];
            call::<()>("set_model", &arguments).await?;
            self.dialog.set(None);
            self.load_settings().await
        });
    }

    pub fn set_language(self, language: String) {
        self.act(async move {
            let result = call::<()>("set_language", &[("language", language.into())]).await;
            self.load_settings().await?;
            result
        });
    }
}
