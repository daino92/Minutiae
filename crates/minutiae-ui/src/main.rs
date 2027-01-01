//! User interface of Minutiae.

mod bridge;
mod meetings;
mod recording;
mod settings;
mod state;

use leptos::{
    html::{Button, ElementType, Input},
    prelude::*,
    web_sys::HtmlElement,
};
use meetings::{MeetingList, MeetingPage};
use recording::RecordingPage;
use settings::SettingsPage;
use state::{AppState, Dialog, Page};
use wasm_bindgen::JsCast;

const SETTINGS_ICON: &str = "M4 6h8M16 6h2M4 16h2M10 16h8M12 6a2 2 0 1 0 4 0a2 2 0 1 0-4 0M6 16a2 2 0 1 0 4 0a2 2 0 1 0-4 0";

fn main() {
    mount_to_body(App);
}

#[component]
fn App() -> impl IntoView {
    let state = AppState::new();
    provide_context(state);
    state.start();

    let page = move || match state.page.get() {
        Page::Meetings => view! { <MeetingPage /> }.into_any(),
        Page::Recording => view! { <RecordingPage /> }.into_any(),
        Page::Settings => view! { <SettingsPage /> }.into_any(),
    };
    let dialog = move || {
        state.dialog.get().map(|dialog| match dialog {
            Dialog::NewRecording => view! { <NewRecording /> }.into_any(),
            Dialog::Model => view! { <EditModel /> }.into_any(),
            Dialog::SendTo { id, host } => view! { <SendTo id host /> }.into_any(),
        })
    };
    let error = move || {
        state.error.get().map(|error| {
            view! {
                <div class="error" role="alert">
                    <p class="selectable">{error}</p>
                    <button type="button" class="button" on:click=move |_| state.error.set(None)>"OK"</button>
                </div>
            }
        })
    };
    view! {
        <div class="app">
            <Sidebar />
            <main>{page}</main>
            {error}
            {dialog}
        </div>
    }
}

/// Starting a recording, the meetings, and the settings.
#[component]
fn Sidebar() -> impl IntoView {
    let state = expect_context::<AppState>();
    let query = RwSignal::new(String::new());
    let recording = Memo::new(move |_| state.recording.with(Option::is_some));
    let on_page = move |page| (state.page.get() == page).to_string();
    let start = move || {
        if recording.get() {
            view! {
                <button
                    type="button"
                    class="live"
                    aria-pressed=move || on_page(Page::Recording)
                    on:click=move |_| state.page.set(Page::Recording)
                >
                    <span class="dot"></span>
                    "Recording"
                    <span class="time">{move || state.recording_time()}</span>
                </button>
            }
            .into_any()
        } else {
            view! {
                <button
                    type="button"
                    class="button main"
                    on:click=move |_| state.dialog.set(Some(Dialog::NewRecording))
                >
                    "New recording"
                </button>
            }
            .into_any()
        }
    };
    view! {
        <aside class="side">
            <header>
                <span class="brand"><Logo size=26 />"Minutiae"</span>
                {start}
                <input
                    type="search"
                    class="field"
                    placeholder="Search titles"
                    aria-label="Search titles"
                    bind:value=query
                />
            </header>
            <MeetingList query />
            <footer>
                <button
                    type="button"
                    class="item plain"
                    aria-pressed=move || on_page(Page::Settings)
                    on:click=move |_| state.page.set(Page::Settings)
                >
                    <svg
                        width="20" height="20" viewBox="0 0 22 22" aria-hidden="true" fill="none"
                        stroke="currentColor" stroke-width="1.7" stroke-linecap="round"
                    >
                        <path d=SETTINGS_ICON></path>
                    </svg>
                    "Settings"
                </button>
            </footer>
        </aside>
    }
}

/// Two voices around a line: the user above it, the others below.
#[component]
fn Logo(size: u32) -> impl IntoView {
    view! {
        <svg width=size height=size viewBox="0 0 26 26" aria-hidden="true" fill="none" stroke-width="3" stroke-linecap="round">
            <path class="me-ink" d="M4 11v-2M10 11v-7M16 11v-4M22 11v-1"></path>
            <path class="others-ink" d="M4 16v1M10 16v3M16 16v6M22 16v3"></path>
        </svg>
    }
}

/// A box over the window. Escape closes it.
#[component]
fn Modal(title: &'static str, children: Children) -> impl IntoView {
    let state = expect_context::<AppState>();
    view! {
        <div
            class="shade"
            on:keydown=move |event| {
                if event.key() == "Escape" {
                    state.dialog.set(None);
                }
            }
        >
            <div class="dialog" role="dialog" aria-modal="true" aria-label=title>
                <h2>{title}</h2>
                {children()}
            </div>
        </div>
    }
}

/// Moves the keyboard into a dialog that just opened.
fn focus_on_open<E>(target: NodeRef<E>)
where
    E: ElementType,
    E::Output: JsCast + Clone + AsRef<HtmlElement> + 'static,
{
    Effect::new(move |_| {
        if let Some(target) = target.get() {
            // Without focus the dialog still works with the mouse.
            let element: &HtmlElement = target.as_ref();
            let _ = element.focus();
        }
    });
}

#[component]
fn NewRecording() -> impl IntoView {
    let state = expect_context::<AppState>();
    let title = RwSignal::new(String::new());
    let agreed = RwSignal::new(false);
    let video = RwSignal::new(false);
    let can_record_video = move || {
        state
            .settings
            .with(|settings| settings.as_ref().is_some_and(|s| s.video_supported))
    };
    let input = NodeRef::<Input>::new();
    focus_on_open(input);
    view! {
        <Modal title="New recording">
            <form
                on:submit=move |event| {
                    event.prevent_default();
                    if agreed.get_untracked() {
                        state.start_recording(title.get_untracked(), true, video.get_untracked());
                    }
                }
            >
                <label>"Title"<input node_ref=input class="field" placeholder="Meeting" bind:value=title /></label>
                {move || can_record_video().then(|| view! {
                    <label class="check">
                        <input type="checkbox" bind:checked=video />
                        "Record video too. Next, you choose which window or screen."
                    </label>
                })}
                <label class="check">
                    <input type="checkbox" bind:checked=agreed />
                    "All participants know and agree that this meeting is recorded."
                </label>
                <div class="row end">
                    <button type="button" class="button" on:click=move |_| state.dialog.set(None)>"Cancel"</button>
                    <button type="submit" class="button main" disabled=move || !agreed.get()>"Start"</button>
                </div>
            </form>
        </Modal>
    }
}

#[component]
fn EditModel() -> impl IntoView {
    let state = expect_context::<AppState>();
    let model = state.settings.get_untracked().and_then(|s| s.model);
    let has_key = model.as_ref().is_some_and(|model| model.has_key);
    let (url, name) = model.map_or_else(Default::default, |model| (model.url, model.name));
    let url = RwSignal::new(url);
    let name = RwSignal::new(name);
    let key = RwSignal::new(String::new());
    let (placeholder, note) = if has_key {
        (
            "Saved",
            "Leave the key empty to keep the saved one. If you choose another server, the saved key is removed.",
        )
    } else {
        ("Optional", "Most servers on this computer need no key.")
    };
    let input = NodeRef::<Input>::new();
    focus_on_open(input);
    view! {
        <Modal title="Language model">
            <form
                on:submit=move |event| {
                    event.prevent_default();
                    state.set_model(url.get_untracked(), name.get_untracked(), key.get_untracked());
                }
            >
                <label>
                    "Server address"
                    <input
                        node_ref=input
                        class="field"
                        placeholder="http://localhost:11434/v1"
                        autocomplete="off"
                        spellcheck="false"
                        bind:value=url
                    />
                </label>
                <label>
                    "Model name"
                    <input
                        class="field"
                        placeholder="gemma3:4b"
                        autocomplete="off"
                        spellcheck="false"
                        bind:value=name
                    />
                </label>
                <label>
                    "API key"
                    <input type="password" class="field" placeholder=placeholder autocomplete="off" bind:value=key />
                </label>
                <p class="soft">{note}</p>
                <div class="row end">
                    <button type="button" class="button" on:click=move |_| state.dialog.set(None)>"Cancel"</button>
                    <button
                        type="submit"
                        class="button main"
                        disabled=move || url.with(|url| url.trim().is_empty()) || name.with(|name| name.trim().is_empty())
                    >
                        "Save"
                    </button>
                </div>
            </form>
        </Modal>
    }
}

#[component]
fn SendTo(id: String, host: String) -> impl IntoView {
    let state = expect_context::<AppState>();
    let cancel = NodeRef::<Button>::new();
    focus_on_open(cancel);
    let text = format!(
        "The language model runs on {host}. To write the notes, the whole transcript is sent there. The audio stays here."
    );
    view! {
        <Modal title="Send the transcript?">
            <p>{text}</p>
            <div class="row end">
                <button node_ref=cancel type="button" class="button" on:click=move |_| state.dialog.set(None)>"Cancel"</button>
                <button
                    type="button"
                    class="button main"
                    on:click=move |_| state.summarize(id.clone(), Some(host.clone()))
                >
                    "Send"
                </button>
            </div>
        </Modal>
    }
}
