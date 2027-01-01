//! The settings page.

use leptos::prelude::*;

use crate::state::{AppState, Dialog};

const LANGUAGES: [(&str, &str); 4] = [
    ("auto", "Detect automatically"),
    ("el", "Greek"),
    ("en", "English"),
    ("de", "German"),
];

#[component]
pub fn SettingsPage() -> impl IntoView {
    let state = expect_context::<AppState>();
    let folder = move || state.settings.get().map(|settings| settings.folder);
    let options = move || {
        let current = state.settings.get().map(|s| s.language).unwrap_or_default();
        let mut languages: Vec<_> = LANGUAGES
            .map(|(code, name)| (code.to_owned(), name.to_owned()))
            .into();
        // The settings file accepts more languages than this list.
        if !languages.iter().any(|(code, _)| *code == current) {
            languages.push((current.clone(), current.clone()));
        }
        languages
            .into_iter()
            .map(|(code, name)| {
                let selected = code == current;
                view! { <option value=code selected=selected>{name}</option> }
            })
            .collect_view()
    };
    let model = move || {
        let (name, text) = match state.settings.get()?.model {
            None => (
                None,
                "Recording and transcription work, but no notes can be written.".to_owned(),
            ),
            Some(model) => (
                Some(model.name),
                match model.remote_host {
                    None => "Runs on this computer. Nothing leaves it.".to_owned(),
                    Some(host) => format!(
                        "Runs on {host}. A transcript is sent there only after you approve it, each time."
                    ),
                },
            ),
        };
        let name = name.map(|name| view! { <p class="selectable"><strong>{name}</strong></p> });
        Some(view! { {name}<p class="soft">{text}</p> })
    };
    let address = move || {
        let model = state.settings.get()?.model;
        Some(model.map_or_else(|| "Not set".to_owned(), |model| model.url))
    };
    view! {
        <section class="content" aria-label="Settings">
            <h1>"Settings"</h1>
            <div class="settings">
                <section>
                    <h2>"Storage folder"</h2>
                    <div class="row">
                        <span class="field folder selectable">{folder}</span>
                        <button type="button" class="button" on:click=move |_| state.choose_folder()>
                            "Change"
                        </button>
                    </div>
                    <p class="soft">
                        "New meetings are saved here. Earlier ones stay in the old folder."
                    </p>
                </section>
                <section>
                    <h2><label for="language">"Spoken language"</label></h2>
                    <select
                        id="language"
                        class="field narrow"
                        on:change=move |event| state.set_language(event_target_value(&event))
                    >
                        {options}
                    </select>
                </section>
                <section>
                    <h2>"Language model"</h2>
                    <div class="row">
                        <span class="field folder selectable">{address}</span>
                        <button
                            type="button"
                            class="button"
                            on:click=move |_| state.dialog.set(Some(Dialog::Model))
                        >
                            "Change"
                        </button>
                    </div>
                    {model}
                </section>
            </div>
        </section>
    }
}
