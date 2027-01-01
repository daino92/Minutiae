//! The page of the recording in progress.

use std::collections::VecDeque;

use leptos::prelude::*;
use minutiae_api::{RecordingStatus, Video};

use crate::state::{AppState, clock};

/// Time that a track may stay silent before the user is warned.
const SILENCE_SECONDS: u64 = 8;
/// Moments in the picture of the sound, four each second.
const COLUMNS: usize = 72;
/// Seconds that the picture of the sound covers.
const SPAN: u64 = COLUMNS as u64 / 4;

#[component]
pub fn RecordingPage() -> impl IntoView {
    let state = expect_context::<AppState>();
    let status = move || state.recording.get();
    let kind = move || {
        let video = status().and_then(|status| status.video);
        if video == Some(Video::Recording) {
            "Recording audio and video"
        } else {
            "Recording audio"
        }
    };
    let warning = move || {
        let status = status()?;
        let late = status.seconds >= SILENCE_SECONDS;
        let text = if !status.healthy {
            "One track stopped recording. End this recording and start a new one.".to_owned()
        } else if late && !status.me_heard {
            "Your microphone is silent. Check the device and the microphone permission.".to_owned()
        } else if late && !status.others_heard {
            "The others are silent. If they are talking now, check the permission to record system audio.".to_owned()
        } else {
            match status.video? {
                Video::Recording => return None,
                Video::WindowClosed => {
                    "The recorded window is closed. The audio goes on, and the video continues when the window opens again.".to_owned()
                }
                Video::Failed(reason) => {
                    format!("The video stopped, but the audio goes on. {reason}")
                }
            }
        };
        Some(view! { <p class="warning" role="alert">{text}</p> })
    };
    let axis = move || {
        let now = state
            .recording
            .with(|status| status.as_ref().map_or(0, |status| status.seconds));
        [SPAN, SPAN * 2 / 3, SPAN / 3, 0]
            .map(|ago| view! { <span>{now.checked_sub(ago).map(clock)}</span> })
    };
    view! {
        <section class="record" aria-label="Recording">
            <header>
                <div>
                    <h1>{move || status().map(|status| status.title)}</h1>
                    <p class="soft">{kind}</p>
                </div>
                <p class="clock">{move || state.recording_time()}</p>
            </header>
            <Lane name="Me" ink="me-ink" level=|status| status.me />
            <Lane name="Others" ink="others-ink" level=|status| status.others />
            <div class="axis time soft small" aria-hidden="true">{axis}</div>
            {warning}
            <button type="button" class="button stop" on:click=move |_| state.stop_recording()>
                "End recording"
            </button>
        </section>
    }
}

/// How loud one side was in the last seconds.
#[component]
fn Lane(
    name: &'static str,
    ink: &'static str,
    level: fn(&RecordingStatus) -> f32,
) -> impl IntoView {
    let state = expect_context::<AppState>();
    let levels = RwSignal::new(VecDeque::from([0.0; COLUMNS]));
    Effect::new(move |_| {
        if let Some(status) = state.recording.get() {
            levels.update(|levels| {
                levels.pop_front();
                levels.push_back(level(&status));
            });
        }
    });
    let bars = move || {
        levels.with(|levels| {
            levels
                .iter()
                .enumerate()
                .map(|(column, level)| {
                    // Speech is far below full scale, so a linear bar would
                    // hardly move. Silence stays visible as a dot.
                    let height = (level.clamp(0.0, 1.0).sqrt() * 92.0).max(0.5);
                    let top = 50.0 - height / 2.0;
                    format!("M{column}.5 {top:.1}v{height:.1}")
                })
                .collect::<String>()
        })
    };
    view! {
        <div class=format!("lane {ink}")>
            {name}
            <svg viewBox=format!("0 0 {COLUMNS} 100") preserveAspectRatio="none" aria-hidden="true">
                <path class=ink d=bars></path>
            </svg>
        </div>
    }
}
