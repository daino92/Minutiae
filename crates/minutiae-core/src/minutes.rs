//! Renders the minutes of a meeting as Markdown.

use std::fmt::Write as _;

use jiff::tz::TimeZone;

use crate::meeting::{Meeting, Summary};

/// The fixed texts of the document.
struct Labels {
    date: &'static str,
    duration: &'static str,
    minutes: &'static str,
    overview: &'static str,
    topics: &'static str,
    decisions: &'static str,
    action_items: &'static str,
    open_questions: &'static str,
    owner: &'static str,
    due: &'static str,
    nobody: &'static str,
    none: &'static str,
    me: &'static str,
}

const ENGLISH: Labels = Labels {
    date: "Date",
    duration: "Duration",
    minutes: "min",
    overview: "Overview",
    topics: "Topics",
    decisions: "Decisions",
    action_items: "Action items",
    open_questions: "Open questions",
    owner: "owner",
    due: "due",
    nobody: "not assigned",
    none: "None recorded",
    me: "Me",
};

const GREEK: Labels = Labels {
    date: "Ημερομηνία",
    duration: "Διάρκεια",
    minutes: "λεπ.",
    overview: "Σύνοψη",
    topics: "Θέματα",
    decisions: "Αποφάσεις",
    action_items: "Ενέργειες",
    open_questions: "Ανοιχτά θέματα",
    owner: "υπεύθυνος/η",
    due: "προθεσμία",
    nobody: "δεν ορίστηκε",
    none: "Δεν καταγράφηκαν",
    me: "Εγώ",
};

/// Renders the minutes. Headings are Greek for a Greek summary and English
/// for any other. The date is shown in `time_zone`.
#[must_use]
pub fn to_markdown(meeting: &Meeting, summary: &Summary, time_zone: &TimeZone) -> String {
    let labels = if is_greek(&summary.overview) {
        &GREEK
    } else {
        &ENGLISH
    };
    let date = meeting
        .started_at
        .to_zoned_datetime(time_zone.clone())
        .strftime("%Y-%m-%d %H:%M")
        .to_string();

    let mut text = format!(
        "# {}\n\n- **{}:** {date}\n",
        one_line(&meeting.title),
        labels.date
    );
    if let Some(duration) = meeting.duration_ms {
        let minutes = duration.div_ceil(60_000);
        // Writing to a `String` cannot fail.
        let _ = writeln!(
            text,
            "- **{}:** {minutes} {}",
            labels.duration, labels.minutes
        );
    }
    section(&mut text, labels.overview);
    text.push_str(summary.overview.trim());
    text.push('\n');

    if !summary.topics.is_empty() {
        section(&mut text, labels.topics);
        for (index, topic) in summary.topics.iter().enumerate() {
            if index > 0 {
                text.push('\n');
            }
            let _ = writeln!(text, "### {}\n", one_line(&topic.title));
            list(&mut text, "-", &topic.points, labels);
        }
    }
    section(&mut text, labels.decisions);
    list(&mut text, "-", &summary.decisions, labels);

    section(&mut text, labels.action_items);
    let actions: Vec<_> = summary
        .action_items
        .iter()
        .map(|item| {
            let owner = match item.owner.as_deref() {
                None => labels.nobody,
                Some("Me") => labels.me,
                Some(name) => name,
            };
            let due = item
                .due
                .as_deref()
                .map(|due| format!(", {}: {due}", labels.due))
                .unwrap_or_default();
            format!("{} ({}: **{owner}**{due})", item.task, labels.owner)
        })
        .collect();
    list(&mut text, "- [ ]", &actions, labels);

    section(&mut text, labels.open_questions);
    list(&mut text, "-", &summary.open_questions, labels);
    text
}

fn section(text: &mut String, title: &str) {
    let _ = write!(text, "\n## {title}\n\n");
}

fn list(text: &mut String, bullet: &str, items: &[String], labels: &Labels) {
    if items.is_empty() {
        let _ = writeln!(text, "{}", labels.none);
    }
    for item in items {
        let _ = writeln!(text, "{bullet} {}", one_line(item));
    }
}

/// Keeps a value from breaking out of its heading or list item.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether most letters are Greek. Greek meetings mix in English terms.
fn is_greek(text: &str) -> bool {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let greek = text
        .chars()
        .filter(|c| matches!(c, '\u{0370}'..='\u{03FF}' | '\u{1F00}'..='\u{1FFF}'))
        .count();
    greek * 2 > letters
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::{ActionItem, Topic};

    fn meeting(title: &str) -> Meeting {
        Meeting {
            id: "20270101-080000".parse().unwrap(),
            title: title.to_owned(),
            started_at: "2027-01-01T08:00:00Z".parse().unwrap(),
            duration_ms: Some(290_000),
        }
    }

    #[test]
    fn greek_minutes_are_complete() {
        let summary = Summary {
            overview: "Συζητήθηκε το release.".to_owned(),
            topics: vec![Topic {
                title: "SSO".to_owned(),
                points: vec!["Υπάρχει bug".to_owned()],
            }],
            decisions: vec!["Κυκλοφορία στις 22".to_owned()],
            action_items: vec![
                ActionItem {
                    task: "Διόρθωση SSO".to_owned(),
                    owner: Some("Me".to_owned()),
                    due: Some("Τετάρτη".to_owned()),
                },
                ActionItem {
                    task: "Ενημέρωση support".to_owned(),
                    owner: None,
                    due: None,
                },
            ],
            open_questions: vec![],
        };
        assert_eq!(
            to_markdown(&meeting("Σχεδιασμός"), &summary, &TimeZone::UTC),
            "\
# Σχεδιασμός

- **Ημερομηνία:** 2027-01-01 08:00
- **Διάρκεια:** 5 λεπ.

## Σύνοψη

Συζητήθηκε το release.

## Θέματα

### SSO

- Υπάρχει bug

## Αποφάσεις

- Κυκλοφορία στις 22

## Ενέργειες

- [ ] Διόρθωση SSO (υπεύθυνος/η: **Εγώ**, προθεσμία: Τετάρτη)
- [ ] Ενημέρωση support (υπεύθυνος/η: **δεν ορίστηκε**)

## Ανοιχτά θέματα

Δεν καταγράφηκαν
"
        );
    }

    #[test]
    fn other_languages_get_english_headings_and_values_stay_on_one_line() {
        let summary = Summary {
            overview: "We met.".to_owned(),
            decisions: vec!["Ship\n# now".to_owned()],
            ..Summary::default()
        };
        let text = to_markdown(&meeting("a\nb"), &summary, &TimeZone::UTC);
        assert!(text.starts_with("# a b\n"));
        assert!(text.contains("## Decisions\n\n- Ship # now\n"));
    }
}
