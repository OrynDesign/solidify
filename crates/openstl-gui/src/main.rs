//! `openstl-gui`: a minimal drag-and-drop converter window.
//!
//! Drop a model on the window (or onto the executable's icon) and press
//! *Convert*. Windows is the first target; the same code builds on Linux.

// Release builds on Windows are a pure GUI program: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
// Decides the window system on Linux and the BSDs; portable, tested everywhere.
#[cfg_attr(not(xdg), allow(dead_code))]
mod backend;
mod desktop_theme;
mod dialogs;
mod drop;
mod fonts;
mod hero;
mod i18n;
mod icons;
mod inspect;
mod inspect_gl;
mod inspect_list;
mod inspect_panel;
mod inspector;
mod macos;
mod menu;
mod overlay;
#[cfg(test)]
mod preview;
mod reveal;
// Starts the window again with gentler settings on Linux and macOS; portable rules.
#[cfg_attr(not(any(xdg, target_os = "macos")), allow(dead_code))]
mod retry;
#[cfg(any(xdg, target_os = "macos"))]
mod session;
mod settings;
mod theme;
mod topbar;
mod viewer;
mod widgets;

#[cfg(not(any(xdg, target_os = "macos")))]
fn main() -> eframe::Result {
    // `openstl-gui model.stl` (also: dragging a file onto the .exe) pre-selects the input.
    let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    app::run(initial)
}

/// macOS: a document that Finder or the Dock hands over arrives as an Apple event, so
/// the handler is installed before the window; a window that cannot be opened is started
/// again once without multisampling (see `retry.rs`).
#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    macos::start();
    let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    match app::run(initial) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => session::fail_mac(&error),
    }
}

/// Linux and the BSDs: the warnings of the libraries go to the console, and a window
/// that cannot be opened is started again with gentler settings (see `retry.rs`).
#[cfg(xdg)]
fn main() -> std::process::ExitCode {
    dialogs::install_diagnostics();
    let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    match app::run(initial) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => session::fail(&error),
    }
}
