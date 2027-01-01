//! The page of the recording in progress.

use leptos::prelude::*;
use minutiae_api::Video;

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
                <p class="live"><span class="dot"></span>{kind}</p>
                <p class="clock">{clock}</p>
                <h2>{move || status().map(|status| status.title)}</h2>
            </div>
            <div class="meters">
                <Meter label="Me" level=move || status().map_or(0.0, |s| s.me) />
                <Meter label="Others" level=move || status().map_or(0.0, |s| s.others) />
            </div>
            <button type="button" class="button stop" on:click=move |_| state.stop_recording()>
                "End recording"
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
