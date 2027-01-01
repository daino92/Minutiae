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
        Status::Summarizing => "Writing the notes",
        Status::Done => "Notes ready",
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
            <Details meeting />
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

/// The notes beside its source, so that one can be checked against the other.
/// In a small window the style sheet shows only the part that the tab names.
#[component]
fn Details(meeting: MeetingItem) -> impl IntoView {
    let state = expect_context::<AppState>();
    let when = if meeting.length.is_empty() {
        meeting.when.clone()
    } else {
        format!("{} · {}", meeting.when, meeting.length)
    };
    let shown = move || match state.tab.get() {
        Tab::Minutes => "minutes",
        Tab::Transcript => "transcript",
        Tab::Files => "files",
    };
    let failed = meeting
        .error
        .clone()
        .map(|reason| view! { <p class="missing selectable" role="alert">{reason}</p> });
    let title = meeting.title.clone();
    let id = meeting.id.clone();
    let status = meeting.status;
    let minutes = move || {
        let meeting = meeting.clone();
        Some(match state.detail.get()?.minutes {
            Some(minutes) => view! { <MinutesPanel id=meeting.id minutes /> }.into_any(),
            None => view! { <NextStep meeting /> }.into_any(),
        })
    };
    let transcript = move || {
        let detail = state.detail.get()?;
        Some(if detail.lines.is_empty() {
            view! { <p class="soft">{no_transcript(status)}</p> }.into_any()
        } else {
            view! { <TranscriptPanel detail /> }.into_any()
        })
    };
    let files = move || {
        let detail = state.detail.get()?;
        Some(view! { <FilesPanel id=id.clone() detail /> })
    };
    view! {
        <div class="meeting" data-tab=shown>
            <div class="bar tabs narrow-only" role="group" aria-label="View">
                <TabButton tab=Tab::Minutes label="Notes" pressed=move || state.tab.get() == Tab::Minutes />
                <TabButton
                    tab=Tab::Transcript
                    label="Transcript"
                    pressed=move || state.tab.get() == Tab::Transcript
                />
                <TabButton tab=Tab::Files label="Files" pressed=move || state.tab.get() == Tab::Files />
            </div>
            <section class="pane minutes" aria-label="Notes">
                <header class="bar wide-only">
                    <h2>"Notes"</h2>
                    <span class="soft small">{when.clone()}</span>
                </header>
                <div class="scroll">
                    <h1 class="selectable">{title}</h1>
                    <p class="soft narrow-only">{when}</p>
                    {failed}
                    {minutes}
                </div>
            </section>
            <section class="pane source" aria-label="Transcript and files">
                <div class="bar tabs wide-only" role="group" aria-label="Source">
                    <TabButton
                        tab=Tab::Transcript
                        label="Transcript"
                        pressed=move || state.tab.get() != Tab::Files
                    />
                    <TabButton tab=Tab::Files label="Files" pressed=move || state.tab.get() == Tab::Files />
                </div>
                <div class="scroll text">{transcript}</div>
                <div class="scroll files">{files}</div>
            </section>
        </div>
    }
}

#[component]
fn TabButton(
    tab: Tab,
    label: &'static str,
    pressed: impl Fn() -> bool + Send + Sync + 'static,
) -> impl IntoView {
    let state = expect_context::<AppState>();
    view! {
        <button
            type="button"
            aria-pressed=move || pressed().to_string()
            on:click=move |_| state.tab.set(tab)
        >
            {label}
        </button>
    }
}

fn no_transcript(status: Status) -> &'static str {
    match status {
        Status::Recording => "The transcript is written when the recording ends.",
        Status::NoSpeech => "No words could be recognized.",
        _ => "The transcript appears here when it is ready.",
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
            "No notes yet",
            "The transcript is ready. The language model writes the notes from it.",
        ),
        Status::Summarizing => ("Writing the notes", "They appear here when they are done."),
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
                    "Create Notes"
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
                    "Open notes"
                </button>
                <button type="button" class="button" on:click=move |_| state.ask_for_minutes(again.clone())>
                    "Write them again"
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
