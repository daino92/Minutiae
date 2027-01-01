//! What the desktop app and its user interface say to each other.
//!
//! Texts such as dates are ready to be shown. Secrets never appear here.

use serde::{Deserialize, Serialize};

/// What is happening to a meeting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    /// It is being recorded.
    Recording,
    /// It has only audio.
    AudioOnly,
    /// Whisper is working on it.
    Transcribing,
    /// It was transcribed, but nobody spoke.
    NoSpeech,
    /// It has a transcript and no minutes.
    Transcribed,
    /// The language model is working on it.
    Summarizing,
    /// It has minutes.
    Done,
}

/// A meeting in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingItem {
    /// Unique id.
    pub id: String,
    /// Title.
    pub title: String,
    /// Short date.
    pub day: String,
    /// Full date and time.
    pub when: String,
    /// Length, or an empty text if unknown.
    pub length: String,
    /// What is happening to it.
    pub status: Status,
    /// Why the last attempt to process it failed.
    pub error: Option<String>,
}

/// Everything that is shown about one meeting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingDetail {
    /// The minutes.
    pub minutes: Option<Minutes>,
    /// The transcript.
    pub lines: Vec<Line>,
    /// Names of its files.
    pub files: Vec<String>,
    /// The folder of its files.
    pub folder: String,
    /// Whether there is a movie of it.
    pub has_video: bool,
}

/// The minutes of a meeting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Minutes {
    /// What it was about.
    pub overview: String,
    /// Subjects with their main points.
    pub topics: Vec<(String, Vec<String>)>,
    /// Decisions.
    pub decisions: Vec<String>,
    /// Tasks.
    pub actions: Vec<Action>,
    /// What was left open.
    pub open_questions: Vec<String>,
}

/// A task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    /// What to do.
    pub task: String,
    /// Who does it.
    pub owner: Option<String>,
    /// By when.
    pub due: Option<String>,
}

/// A line of the transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// Time since the start.
    pub time: String,
    /// Whether the user said it.
    pub me: bool,
    /// What was said.
    pub text: String,
}

/// The recording in progress.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordingStatus {
    /// Title of the meeting.
    pub title: String,
    /// Seconds since the start.
    pub seconds: u64,
    /// Level of the microphone, from 0 to 1.
    pub me: f32,
    /// Level of the other participants, from 0 to 1.
    pub others: f32,
    /// Whether the microphone gave any sound yet.
    pub me_heard: bool,
    /// Whether the other participants gave any sound yet.
    pub others_heard: bool,
    /// Whether both tracks are still being recorded.
    pub healthy: bool,
    /// The movie, if there is one.
    pub video: Option<Video>,
}

/// How the movie of a recording stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Video {
    /// It is being recorded.
    Recording,
    /// Every chosen window is closed.
    WindowClosed,
    /// It stopped for this reason.
    Failed(String),
}

/// A recording that just ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stopped {
    /// Id of its meeting.
    pub id: String,
    /// Why the movie is missing or ends early, if it does.
    pub video_error: Option<String>,
}

/// The settings that the user interface shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Folder of all meetings.
    pub folder: String,
    /// Language code or `auto`.
    pub language: String,
    /// The language model, if one is set.
    pub model: Option<Model>,
    /// Whether this computer can record video.
    pub video_supported: bool,
}

/// The language model in use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    /// Its name.
    pub name: String,
    /// Address of its server.
    pub url: String,
    /// Whether a key for the server is saved. The key itself stays in the app.
    pub has_key: bool,
    /// The computer that transcripts are sent to, or `None` for this one.
    pub remote_host: Option<String>,
}
