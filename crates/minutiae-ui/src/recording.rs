//! The page of the recording in progress.

use std::collections::VecDeque;

use leptos::prelude::*;
use minutiae_api::Video;

use crate::state::AppState;

/// Time that a track may stay silent before the user is warned.
const SILENCE_SECONDS: u64 = 8;
/// Moments in the picture of the sound, four each second.
const COLUMNS: usize = 72;
/// The longest bar on each side.
const HEIGHT: f32 = 60.0;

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
    view! {
        <section class="record" aria-label="Recording">
            <div>
                <p class="soft">{kind}</p>
                <p class="clock">{move || state.recording_time()}</p>
                <h1>{move || status().map(|status| status.title)}</h1>
            </div>
            <Wave />
            {warning}
            <button type="button" class="button stop" on:click=move |_| state.stop_recording()>
                "End recording"
            </button>
        </section>
    }
}

/// How loud both sides were in the last seconds: the user above the line, the
/// others below.
#[component]
fn Wave() -> impl IntoView {
    let state = expect_context::<AppState>();
    let levels = RwSignal::new(VecDeque::from([(0.0, 0.0); COLUMNS]));
    Effect::new(move |_| {
        if let Some(status) = state.recording.get() {
            levels.update(|levels| {
                levels.pop_front();
                levels.push_back((status.me, status.others));
            });
        }
    });
    let bars = move |start: f32, direction: f32, level: fn(&(f32, f32)) -> f32| {
        levels.with(|levels| {
            levels
                .iter()
                .enumerate()
                .map(|(column, both)| {
                    // Speech is far below full scale, so a linear bar would
                    // hardly move.
                    let height = direction * level(both).clamp(0.0, 1.0).sqrt() * HEIGHT;
                    format!("M{} {start}v{height:.1}", column * 7 + 3)
                })
                .collect::<String>()
        })
    };
    let size = format!("0 0 {} {}", COLUMNS * 7 - 1, 2.0 * HEIGHT + 12.0);
    view! {
        <div class="wave">
            <span class="me-ink">"Me"</span>
            <svg viewBox=size aria-hidden="true">
                <path class="me-ink" d=move || bars(HEIGHT + 2.0, -1.0, |both| both.0)></path>
                <path class="others-ink" d=move || bars(HEIGHT + 10.0, 1.0, |both| both.1)></path>
            </svg>
            <span class="others-ink">"Others"</span>
        </div>
    }
}
