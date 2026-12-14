//! MossTank Loot Editor: a standalone editor for VTClassic loot profiles (`.utl`).
//!
//! `mosstank-loot-editor [profile.utl]` opens the window, with the profile when one is
//! given (a file dropped on the window opens too).

// No console window behind the editor on Windows in a release build.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod document;
mod keys;
mod mode;
mod schema;
mod tools;

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("MossTank Loot Editor")
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([640.0, 400.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "MossTank Loot Editor",
        options,
        Box::new(move |_creation| Ok(Box::new(app::EditorApp::new(path)))),
    )
}
