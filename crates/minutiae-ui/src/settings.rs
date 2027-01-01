//! The settings page.

use leptos::prelude::*;

use crate::state::AppState;

const LANGUAGES: [(&str, &str); 4] = [
    ("auto", "Αυτόματη αναγνώριση"),
    ("el", "Ελληνικά"),
    ("en", "Αγγλικά"),
    ("de", "Γερμανικά"),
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
        let (title, text) = match state.settings.get()?.model {
            None => (
                "Δεν έχει οριστεί".to_owned(),
                "Η εγγραφή και η μεταγραφή δουλεύουν, αλλά δεν γράφονται MoM.".to_owned(),
            ),
            Some(model) => (
                model.name,
                match model.remote_host {
                    None => "Τρέχει σε αυτόν τον υπολογιστή. Δεν φεύγει τίποτα.".to_owned(),
                    Some(host) => format!(
                        "Τρέχει στο {host}. Το transcript στέλνεται εκεί μόνο αφού το εγκρίνεις κάθε φορά."
                    ),
                },
            ),
        };
        Some(view! { <p><strong>{title}</strong></p><p class="soft">{text}</p> })
    };
    view! {
        <section class="content" aria-label="Ρυθμίσεις">
            <h1>"Ρυθμίσεις"</h1>
            <div class="settings">
                <section>
                    <h2>"Φάκελος αποθήκευσης"</h2>
                    <div class="row">
                        <span class="field folder selectable">{folder}</span>
                        <button type="button" class="button" on:click=move |_| state.choose_folder()>
                            "Αλλαγή"
                        </button>
                    </div>
                    <p class="soft">
                        "Τα νέα meetings γράφονται εδώ. Όσα υπάρχουν μένουν στον παλιό φάκελο."
                    </p>
                </section>
                <section>
                    <h2><label for="language">"Γλώσσα των meetings"</label></h2>
                    <select
                        id="language"
                        class="field narrow"
                        on:change=move |event| state.set_language(event_target_value(&event))
                    >
                        {options}
                    </select>
                </section>
                <section>
                    <h2>"Γλωσσικό μοντέλο"</h2>
                    {model}
                </section>
            </div>
        </section>
    }
}
