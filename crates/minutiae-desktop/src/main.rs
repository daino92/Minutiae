//! Desktop app of Minutiae.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod state;
mod view;

use state::AppState;
use tauri::{Manager, RunEvent};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let state = AppState::new()?;
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::list_meetings,
            commands::meeting,
            commands::start_recording,
            commands::stop_recording,
            commands::recording_status,
            commands::transcribe,
            commands::summarize,
            commands::open_minutes,
            commands::open_video,
            commands::show_files,
            commands::settings,
            commands::choose_folder,
            commands::set_language,
            commands::set_model,
        ])
        .build(tauri::generate_context!())?
        .run(|app, event| {
            // Quitting in the middle of a meeting must not lose its length.
            if let RunEvent::Exit = event
                && let Err(error) = app.state::<AppState>().stop_recording()
            {
                eprintln!("{error}");
            }
        });
    Ok(())
}
