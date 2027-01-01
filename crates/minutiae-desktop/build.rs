//! Prepares the resources of the app.

use std::{fs, io};

fn main() -> io::Result<()> {
    // Tauri embeds this folder and fails without it. It is empty until Trunk
    // builds the user interface, so that checks and tests do not need Trunk.
    fs::create_dir_all("../minutiae-ui/dist")?;
    tauri_build::build();
    Ok(())
}
