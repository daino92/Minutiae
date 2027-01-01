//! Turns stored meetings into what the user interface shows.

use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use minutiae_api::{Action, Line, Minutes, Status};
use minutiae_core::meeting::{Segment, Speaker, Summary};

/// The short and the full date, in the time zone of the computer.
pub fn dates(time: Timestamp) -> (String, String) {
    format_dates(time.to_zoned_datetime(TimeZone::system()).datetime())
}

fn format_dates(time: DateTime) -> (String, String) {
    (
        time.strftime("%-d %b").to_string(),
        time.strftime("%A %-d %B, %H:%M").to_string(),
    )
}

pub fn length(duration_ms: Option<u64>) -> String {
    match duration_ms {
        None => String::new(),
        Some(ms) if ms < 60_000 => format!("{} sec", ms / 1000),
        Some(ms) => format!("{} min", (ms + 30_000) / 60_000),
    }
}

/// The status of a meeting that nobody is working on.
pub fn resting_status(speech: Option<bool>, has_minutes: bool) -> Status {
    match (speech, has_minutes) {
        (_, true) => Status::Done,
        (Some(true), false) => Status::Transcribed,
        (Some(false), false) => Status::NoSpeech,
        (None, false) => Status::AudioOnly,
    }
}

pub fn line(segment: &Segment) -> Line {
    let seconds = segment.start_ms / 1000;
    Line {
        time: format!("{:02}:{:02}", seconds / 60, seconds % 60),
        me: segment.speaker == Speaker::Me,
        text: segment.text.clone(),
    }
}

pub fn minutes(summary: Summary) -> Minutes {
    Minutes {
        overview: summary.overview,
        topics: summary
            .topics
            .into_iter()
            .map(|topic| (topic.title, topic.points))
            .collect(),
        decisions: summary.decisions,
        actions: summary
            .action_items
            .into_iter()
            .map(|item| Action {
                task: item.task,
                owner: item.owner,
                due: item.due,
            })
            .collect(),
        open_questions: summary.open_questions,
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn dates_are_readable() {
        assert_eq!(
            format_dates(date(2026, 12, 29).at(10, 5, 0, 0)),
            ("29 Dec".to_owned(), "Tuesday 29 December, 10:05".to_owned())
        );
        assert_eq!(format_dates(date(2027, 1, 3).at(0, 0, 0, 0)).0, "3 Jan");
    }

    #[test]
    fn lengths_are_short() {
        assert_eq!(length(None), "");
        assert_eq!(length(Some(5_980)), "5 sec");
        assert_eq!(length(Some(181_700)), "3 min");
    }
}
