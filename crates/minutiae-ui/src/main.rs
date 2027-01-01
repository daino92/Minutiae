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
use meetings::MeetingsPage;
use recording::RecordingPage;
use settings::SettingsPage;
use state::{AppState, Dialog, Page};
use wasm_bindgen::JsCast;

const MEETINGS_ICON: &str = "M4 5h14M4 11h14M4 17h9";
const RECORDING_ICON: &str =
    "M11 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3ZM5 11a6 6 0 0 0 12 0M11 17v3";
const SETTINGS_ICON: &str = "M4 6h8M16 6h2M4 16h2M10 16h8M12 6a2 2 0 1 0 4 0a2 2 0 1 0-4 0M6 16a2 2 0 1 0 4 0a2 2 0 1 0-4 0";

fn main() {
    mount_to_body(App);
}

#[component]
fn App() -> impl IntoView {
    let state = AppState::new();
    provide_context(state);
    state.start();

    let query = RwSignal::new(String::new());
    let recording = Memo::new(move |_| state.recording.with(Option::is_some));
    let new_recording = move |_| {
        if recording.get_untracked() {
            state.page.set(Page::Recording);
        } else {
            state.dialog.set(Some(Dialog::NewRecording));
        }
    };
    let page = move || match state.page.get() {
        Page::Meetings => view! { <MeetingsPage query /> }.into_any(),
        Page::Recording => view! { <RecordingPage /> }.into_any(),
        Page::Settings => view! { <SettingsPage /> }.into_any(),
    };
    let dialog = move || {
        state.dialog.get().map(|dialog| match dialog {
            Dialog::NewRecording => view! { <NewRecording /> }.into_any(),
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
            <header class="top">
                <span class="brand"><Logo />"Minutiae"</span>
                <input
                    type="search"
                    class="search"
                    placeholder="Search titles"
                    aria-label="Search titles"
                    bind:value=query
                    on:focus=move |_| state.page.set(Page::Meetings)
                />
                <button type="button" class="button main" on:click=new_recording>
                    {move || if recording.get() { "Show recording" } else { "New recording" }}
                </button>
            </header>
            <div class="body">
                <nav class="rail" aria-label="Main menu">
                    <RailButton page=Page::Meetings label="Meetings" icon=MEETINGS_ICON />
                    {move || recording.get().then(|| view! {
                        <RailButton page=Page::Recording label="Recording" icon=RECORDING_ICON />
                    })}
                    <RailButton page=Page::Settings label="Settings" icon=SETTINGS_ICON />
                </nav>
                <main>{page}</main>
            </div>
            {error}
            {dialog}
        </div>
    }
}

#[component]
fn Logo() -> impl IntoView {
    view! {
        <svg width="26" height="26" viewBox="0 0 26 26" aria-hidden="true">
            <rect width="26" height="26" rx="6" fill="var(--accent)"></rect>
            <path d="M6 9v8M10 6v14M14 10v6M18 8v10" stroke="var(--on)" stroke-width="2" stroke-linecap="round"></path>
        </svg>
    }
}

#[component]
fn RailButton(page: Page, label: &'static str, icon: &'static str) -> impl IntoView {
    let state = expect_context::<AppState>();
    let current = move || (state.page.get() == page).then_some("page");
    view! {
        <button type="button" aria-current=current on:click=move |_| state.page.set(page)>
            <svg
                width="22" height="22" viewBox="0 0 22 22" aria-hidden="true" fill="none"
                stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"
            >
                <path d=icon></path>
            </svg>
            {label}
        </button>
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
                class="settings"
                style="padding-top:0"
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
                        "Record video too. Next, macOS asks which window, app or screen."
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
fn SendTo(id: String, host: String) -> impl IntoView {
    let state = expect_context::<AppState>();
    let cancel = NodeRef::<Button>::new();
    focus_on_open(cancel);
    let text = format!(
        "The language model runs on {host}. To write the MoM, the whole transcript is sent there. The audio stays here."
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
