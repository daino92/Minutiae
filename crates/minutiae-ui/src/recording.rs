//! The page of the recording in progress.

use leptos::prelude::*;

use crate::state::AppState;

/// Time that a track may stay silent before the user is warned.
const SILENCE_SECONDS: u64 = 8;

#[component]
pub fn RecordingPage() -> impl IntoView {
    let state = expect_context::<AppState>();
    let status = move || state.recording.get();
    let clock = move || {
        let seconds = status().map_or(0, |status| status.seconds);
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    };
    let warning = move || {
        let status = status()?;
        let late = status.seconds >= SILENCE_SECONDS;
        let text = if !status.healthy {
            "Ένα κανάλι σταμάτησε να γράφει. Τέλειωσε την εγγραφή και ξεκίνα νέα."
        } else if late && !status.me_heard {
            "Δεν ακούγεται το μικρόφωνό σου. Έλεγξε τη συσκευή και την άδεια μικροφώνου."
        } else if late && !status.others_heard {
            "Δεν ακούγονται οι άλλοι. Αν μιλάνε τώρα, έλεγξε την άδεια εγγραφής ήχου συστήματος."
        } else {
            return None;
        };
        Some(view! { <p class="warning" role="alert">{text}</p> })
    };
    view! {
        <section class="record" aria-label="Εγγραφή">
            <div>
                <p class="live"><span class="dot"></span>"Γράφει ήχο"</p>
                <p class="clock">{clock}</p>
                <h2>{move || status().map(|status| status.title)}</h2>
            </div>
            <div class="meters">
                <Meter label="Εγώ" level=move || status().map_or(0.0, |s| s.me) />
                <Meter label="Άλλοι" level=move || status().map_or(0.0, |s| s.others) />
            </div>
            <button type="button" class="button stop" on:click=move |_| state.stop_recording()>
                "Τέλος εγγραφής"
            </button>
            {warning}
        </section>
    }
}

#[component]
fn Meter(label: &'static str, level: impl Fn() -> f32 + Send + Sync + 'static) -> impl IntoView {
    // Speech is far below full scale, so a linear bar would hardly move.
    let width = move || format!("{:.0}%", level().clamp(0.0, 1.0).sqrt() * 100.0);
    view! {
        <div class="meter">
            <span>{label}</span>
            <span class="bar"><span style:width=width></span></span>
        </div>
    }
}
