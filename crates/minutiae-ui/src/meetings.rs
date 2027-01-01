//! The list of meetings and the selected one.

use leptos::prelude::*;
use minutiae_api::{MeetingDetail, MeetingItem, Minutes, Status};

use crate::{
    Logo,
    state::{AppState, Dialog, Page, Tab},
};

fn status_text(status: Status) -> &'static str {
    match status {
        Status::Recording => "Recording now",
        Status::AudioOnly => "Audio only",
        Status::Transcribing => "Transcribing",
        Status::NoSpeech => "No speech",
        Status::Transcribed => "Transcript only",
        Status::Summarizing => "Writing the MoM",
        Status::Done => "MoM ready",
    }
}

#[component]
pub fn MeetingList(query: RwSignal<String>) -> impl IntoView {
    let state = expect_context::<AppState>();
    let found = Memo::new(move |_| {
        let query = query.get().trim().to_lowercase();
        let mut meetings = state.meetings.get();
        meetings.retain(|meeting| meeting.title.to_lowercase().contains(&query));
        meetings
    });
    let nothing = move || {
        found.with(Vec::is_empty).then(|| {
            let text = if state.meetings.with(Vec::is_empty) {
                "Your meetings appear here."
            } else {
                "No meeting with this title."
            };
            view! { <p class="soft">{text}</p> }
        })
    };
    view! {
        <nav class="list" aria-label="Meetings">
            {move || found.get().into_iter().map(|meeting| view! { <Row meeting /> }).collect_view()}
            {nothing}
        </nav>
    }
}

/// The selected meeting, or a welcome if there is none.
#[component]
pub fn MeetingPage() -> impl IntoView {
    let state = expect_context::<AppState>();
    let meeting = Memo::new(move |_| state.current());
    move || {
        match meeting.get() {
        Some(meeting) => view! {
            <section class="content" aria-label="Meeting"><Details meeting /></section>
        }
        .into_any(),
        None => view! {
            <section class="welcome">
                <Logo size=56 />
                <h1>"Record your first meeting"</h1>
                <p class="soft">
                    "Minutiae records what you and the others say in any app, and turns it into text on this computer."
                </p>
                <button
                    type="button"
                    class="button main"
                    on:click=move |_| state.dialog.set(Some(Dialog::NewRecording))
                >
                    "New recording"
                </button>
            </section>
        }
        .into_any(),
    }
    }
}

#[component]
fn Row(meeting: MeetingItem) -> impl IntoView {
    let state = expect_context::<AppState>();
    let id = meeting.id.clone();
    let pressed = move || {
        let shown = state.page.get() == Page::Meetings;
        (shown && state.selected.get().as_ref() == Some(&id)).to_string()
    };
    let facts = [meeting.length.as_str(), status_text(meeting.status)]
        .into_iter()
        .filter(|fact| !fact.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let id = meeting.id;
    view! {
        <button type="button" class="item" aria-pressed=pressed on:click=move |_| state.select(id.clone())>
            <span class="head">
                <strong>{meeting.title}</strong>
                <span class="day soft small">{meeting.day}</span>
            </span>
            <span class="soft small">{facts}</span>
        </button>
    }
}

#[component]
fn Details(meeting: MeetingItem) -> impl IntoView {
    let state = expect_context::<AppState>();
    let when = if meeting.length.is_empty() {
        meeting.when.clone()
    } else {
        format!("{} · {}", meeting.when, meeting.length)
    };
    let tabs = [
        (Tab::Minutes, "MoM"),
        (Tab::Transcript, "Transcript"),
        (Tab::Files, "Files"),
    ]
    .map(|(tab, label)| {
        view! {
            <button
                type="button"
                aria-pressed=move || (state.tab.get() == tab).to_string()
                on:click=move |_| state.tab.set(tab)
            >
                {label}
            </button>
        }
    });
    let failed = meeting
        .error
        .clone()
        .map(|reason| view! { <p class="missing selectable" role="alert">{reason}</p> });
    let title = meeting.title.clone();
    let panel = move || {
        let detail = state.detail.get()?;
        let meeting = meeting.clone();
        Some(match state.tab.get() {
            Tab::Minutes => match detail.minutes {
                Some(minutes) => view! { <MinutesPanel id=meeting.id minutes /> }.into_any(),
                None => view! { <NextStep meeting /> }.into_any(),
            },
            Tab::Transcript if detail.lines.is_empty() => view! { <NextStep meeting /> }.into_any(),
            Tab::Transcript => view! { <TranscriptPanel detail /> }.into_any(),
            Tab::Files => view! { <FilesPanel id=meeting.id detail /> }.into_any(),
        })
    };
    view! {
        <h1 class="selectable">{title}</h1>
        <p class="soft">{when}</p>
        {failed}
        <div class="tabs" role="group" aria-label="View">{tabs}</div>
        {panel}
    }
}

/// Shown in place of something that does not exist yet.
#[component]
fn NextStep(meeting: MeetingItem) -> impl IntoView {
    let state = expect_context::<AppState>();
    let (title, text) = match meeting.status {
        Status::Recording => (
            "Recording in progress",
            "The transcript is written when it ends.",
        ),
        Status::AudioOnly => (
            "Only the audio exists",
            "Transcription runs on your computer.",
        ),
        Status::Transcribing => (
            "Transcribing",
            "The audio is being turned into text on your computer.",
        ),
        Status::NoSpeech => (
            "No speech found",
            "The audio has no words that could be recognized.",
        ),
        Status::Transcribed | Status::Done => (
            "No MoM yet",
            "The transcript is ready. The language model writes the MoM from it.",
        ),
        Status::Summarizing => ("Writing the MoM", "It appears here when it is done."),
    };
    let id = meeting.id;
    let button = match meeting.status {
        Status::AudioOnly | Status::NoSpeech => Some(
            view! {
                <button type="button" class="button main" on:click=move |_| state.transcribe(id.clone())>
                    "Transcribe"
                </button>
            }
            .into_any(),
        ),
        Status::Transcribed => Some(
            view! {
                <button type="button" class="button main" on:click=move |_| state.ask_for_minutes(id.clone())>
                    "Create MoM"
                </button>
            }
            .into_any(),
        ),
        _ => None,
    };
    view! {
        <div class="empty">
            <h2>{title}</h2>
            <p class="soft">{text}</p>
            {button}
        </div>
    }
}

fn bullets(title: &'static str, items: Vec<String>) -> impl IntoView {
    (!items.is_empty()).then(|| {
        let items = items.into_iter().map(|item| view! { <li>{item}</li> });
        view! { <div><h3>{title}</h3><ul>{items.collect_view()}</ul></div> }
    })
}

#[component]
fn MinutesPanel(id: String, minutes: Minutes) -> impl IntoView {
    let state = expect_context::<AppState>();
    let topics = minutes
        .topics
        .into_iter()
        .map(|(title, points)| {
            let points = points.into_iter().map(|point| view! { <li>{point}</li> });
            view! { <div><h3>{title}</h3><ul>{points.collect_view()}</ul></div> }
        })
        .collect_view();
    let actions = (!minutes.actions.is_empty()).then(|| {
        let rows = minutes.actions.into_iter().map(|action| {
            let owner = match action.owner {
                Some(owner) => view! { <span class="owner">{owner}</span> }.into_any(),
                None => view! { <span class="owner missing">"Unassigned"</span> }.into_any(),
            };
            view! {
                <div class="action">
                    <span>{action.task}</span>
                    {owner}
                    <span class="soft">{action.due}</span>
                </div>
            }
        });
        view! { <div><h3>"Action items"</h3>{rows.collect_view()}</div> }
    });
    let again = id.clone();
    view! {
        <div class="panel">
            <p class="lead">{minutes.overview}</p>
            {bullets("Decisions", minutes.decisions)}
            {actions}
            {bullets("Open questions", minutes.open_questions)}
            {topics}
            <div class="row">
                <button type="button" class="button" on:click=move |_| state.open("open_minutes", id.clone())>
                    "Open MoM"
                </button>
                <button type="button" class="button" on:click=move |_| state.ask_for_minutes(again.clone())>
                    "Write it again"
                </button>
            </div>
        </div>
    }
}

#[component]
fn TranscriptPanel(detail: MeetingDetail) -> impl IntoView {
    let mut speaker = None;
    let lines = detail.lines.into_iter().map(|line| {
        // The name appears only where the speaker changes.
        let name = (speaker.replace(line.me) != Some(line.me)).then(|| {
            view! {
                <h3 class="who" class:me=line.me>{if line.me { "Me" } else { "Others" }}</h3>
            }
        });
        view! {
            {name}
            <span class="time soft small">{line.time}</span>
            <p>{line.text}</p>
        }
    });
    view! { <div class="transcript selectable">{lines.collect_view()}</div> }
}

#[component]
fn FilesPanel(id: String, detail: MeetingDetail) -> impl IntoView {
    let state = expect_context::<AppState>();
    let files = detail
        .files
        .into_iter()
        .map(|name| view! { <li>{name}</li> });
    let video = id.clone();
    let video = detail.has_video.then(|| {
        view! {
            <button type="button" class="button" on:click=move |_| state.open("open_video", video.clone())>
                "Play video"
            </button>
        }
    });
    view! {
        <div class="panel">
            <ul>{files.collect_view()}</ul>
            <p class="soft path">{detail.folder}</p>
            <div class="row">
                {video}
                <button type="button" class="button" on:click=move |_| state.open("show_files", id.clone())>
                    "Open folder"
                </button>
            </div>
        </div>
    }
}
