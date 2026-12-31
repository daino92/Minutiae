//! The data a meeting is made of.

use std::{fmt, str::FromStr};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Identifies a meeting, for example `20270101-093000` or `20270101-093000-2`.
///
/// It holds only ASCII digits and dashes, so it is safe as a folder name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MeetingId(String);

impl MeetingId {
    /// Builds the id for a start time. `attempt` above 1 tells apart meetings
    /// that start in the same second.
    pub(crate) fn from_start(started_at: Timestamp, attempt: u32) -> Self {
        // A `Timestamp` is always formatted in UTC.
        let base = started_at.strftime("%Y%m%d-%H%M%S").to_string();
        Self(if attempt > 1 {
            format!("{base}-{attempt}")
        } else {
            base
        })
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MeetingId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for MeetingId {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let starts_with_digit = text.starts_with(|c: char| c.is_ascii_digit());
        if starts_with_digit && text.chars().all(|c| c.is_ascii_digit() || c == '-') {
            Ok(Self(text.to_owned()))
        } else {
            Err(Error::InvalidMeetingId(text.to_owned()))
        }
    }
}

impl TryFrom<String> for MeetingId {
    type Error = Error;

    fn try_from(text: String) -> Result<Self> {
        text.parse()
    }
}

impl From<MeetingId> for String {
    fn from(id: MeetingId) -> Self {
        id.0
    }
}

/// A recorded or imported meeting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meeting {
    /// Unique id.
    pub id: MeetingId,
    /// Title chosen by the user.
    pub title: String,
    /// When it started.
    pub started_at: Timestamp,
    /// Length in milliseconds; `None` until the recording is finished.
    pub duration_ms: Option<u64>,
}

/// One of the audio tracks of a meeting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Track {
    /// The user's own microphone.
    Microphone,
    /// What the computer plays: the other participants.
    System,
}

impl Track {
    /// All tracks.
    pub const ALL: [Self; 2] = [Self::Microphone, Self::System];

    /// The name of the track's file.
    pub(crate) const fn file_name(self) -> &'static str {
        match self {
            Self::Microphone => "microphone.wav",
            Self::System => "system.wav",
        }
    }

    /// Who speaks on this track.
    #[must_use]
    pub const fn speaker(self) -> Speaker {
        match self {
            Self::Microphone => Speaker::Me,
            Self::System => Speaker::Others,
        }
    }
}

impl fmt::Display for Track {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Microphone => "microphone",
            Self::System => "system audio",
        })
    }
}

/// Who said something. Remote participants are not told apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speaker {
    /// The user.
    Me,
    /// Any other participant.
    Others,
}

impl fmt::Display for Speaker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Me => "Me",
            Self::Others => "Others",
        })
    }
}

/// A piece of speech with its time in the meeting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    /// Who spoke.
    pub speaker: Speaker,
    /// Start, in milliseconds from the start of the meeting.
    pub start_ms: u64,
    /// End, in milliseconds from the start of the meeting.
    pub end_ms: u64,
    /// What was said.
    pub text: String,
}

/// Everything that was said, in order of time.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transcript {
    segments: Vec<Segment>,
}

impl Transcript {
    /// Builds a transcript, ordering the segments by start time.
    #[must_use]
    pub fn new(mut segments: Vec<Segment>) -> Self {
        segments.sort_by_key(|segment| segment.start_ms);
        Self { segments }
    }

    /// The segments, in order of time.
    #[must_use]
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Whether nothing was said.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }
}

impl fmt::Display for Segment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.start_ms / 1000;
        let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        write!(
            f,
            "[{hours:02}:{minutes:02}:{seconds:02}] {}: {}",
            self.speaker, self.text
        )
    }
}

/// The minutes of a meeting.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    /// What the meeting was about.
    pub overview: String,
    /// What was discussed, by topic.
    #[serde(default)]
    pub topics: Vec<Topic>,
    /// What was decided.
    #[serde(default)]
    pub decisions: Vec<String>,
    /// What has to be done.
    #[serde(default)]
    pub action_items: Vec<ActionItem>,
    /// What was left undecided or unanswered.
    #[serde(default)]
    pub open_questions: Vec<String>,
}

/// A subject of the meeting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Topic {
    /// The subject.
    pub title: String,
    /// The main points that were made.
    #[serde(default)]
    pub points: Vec<String>,
}

/// Something that somebody has to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionItem {
    /// The task.
    pub task: String,
    /// Who does it, if it was said.
    #[serde(default)]
    pub owner: Option<String>,
    /// By when, as it was said.
    #[serde(default)]
    pub due: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(start_ms: u64, text: &str) -> Segment {
        Segment {
            speaker: Speaker::Me,
            start_ms,
            end_ms: start_ms + 1,
            text: text.to_owned(),
        }
    }

    #[test]
    fn id_comes_from_the_start_time() {
        let start: Timestamp = "2027-01-01T09:30:00Z".parse().unwrap();
        assert_eq!(MeetingId::from_start(start, 1).as_str(), "20270101-093000");
        assert_eq!(
            MeetingId::from_start(start, 2).as_str(),
            "20270101-093000-2"
        );
    }

    #[test]
    fn id_rejects_anything_that_could_leave_the_data_folder() {
        for text in ["", "..", "../x", "a/b", "20270101/..", "-1", "C:\\x"] {
            assert!(text.parse::<MeetingId>().is_err(), "{text:?}");
        }
    }

    #[test]
    fn transcript_is_ordered_by_time() {
        let transcript = Transcript::new(vec![segment(20, "b"), segment(10, "a")]);
        let texts: Vec<_> = transcript.segments().iter().map(|s| &s.text).collect();
        assert_eq!(texts, ["a", "b"]);
    }

    #[test]
    fn segment_shows_time_and_speaker() {
        assert_eq!(segment(3_723_000, "hi").to_string(), "[01:02:03] Me: hi");
    }
}
