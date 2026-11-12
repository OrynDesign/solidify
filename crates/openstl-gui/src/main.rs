//! `openstl-gui`: a minimal drag-and-drop converter window.
//!
//! Drop a model on the window (or onto the executable's icon) and press
//! *Convert*. Only Windows is supported for now.

// Release builds on Windows are a pure GUI program: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// Used by the Windows window only; the logic itself is portable and tested everywhere.
#[cfg_attr(not(windows), allow(dead_code))]
mod drop;
#[cfg_attr(not(windows), allow(dead_code))]
mod i18n;
#[cfg_attr(not(windows), allow(dead_code))]
mod reveal;
#[cfg_attr(not(windows), allow(dead_code))]
mod settings;

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod fonts;
#[cfg(windows)]
mod hero;
#[cfg(windows)]
mod icons;
#[cfg(windows)]
mod inspector;
#[cfg(windows)]
mod menu;
#[cfg(windows)]
mod overlay;
#[cfg(all(windows, test))]
mod preview;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod topbar;
#[cfg(windows)]
mod viewer;
#[cfg(windows)]
mod widgets;

#[cfg(windows)]
fn main() -> eframe::Result {
    // `openstl-gui.exe model.stl` (also: dragging a file onto the .exe) pre-selects the input.
    let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    app::run(initial)
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("openstl-gui currently supports Windows only; use the `openstl` command-line tool.");
    std::process::ExitCode::FAILURE
}
