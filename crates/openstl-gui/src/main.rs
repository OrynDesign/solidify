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
mod queue;
mod queue_view;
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

/// The models given on the command line: every argument (a file manager or a drop on the
/// icon of the program gives all the files that were chosen).
fn initial_paths() -> Vec<std::path::PathBuf> {
    std::env::args_os()
        .skip(1)
        .map(std::path::PathBuf::from)
        .collect()
}

#[cfg(not(any(xdg, target_os = "macos")))]
fn main() -> eframe::Result {
    // `openstl-gui model.stl` (also: dragging a file onto the .exe) pre-selects the input;
    // several files (dragging them all onto the .exe) or a folder open the queue.
    let initial = initial_paths();
    app::run(initial)
}

/// macOS: a document that Finder or the Dock hands over arrives as an Apple event, so
/// the handler is installed before the window; a window that cannot be opened is started
/// again once without multisampling (see `retry.rs`).
#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    macos::start();
    let initial = initial_paths();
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
    let initial = initial_paths();
    match app::run(initial) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => session::fail(&error),
    }
}
