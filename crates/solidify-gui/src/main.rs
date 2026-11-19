// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! `solidify-gui`: a minimal drag-and-drop converter window.
//!
//! Drop a model on the window (or onto the executable's icon) and press
//! *Convert*. Windows is the first target; the same code builds on Linux.

// Release builds on Windows are a pure GUI program: no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod about;
mod about_card;
mod app;
// Decides the window system on Linux and the BSDs; portable, tested everywhere.
#[cfg_attr(not(xdg), allow(dead_code))]
mod backend;
mod colour_card;
mod desktop_theme;
mod dialogs;
mod drop;
mod feedback;
mod fonts;
mod hero;
mod i18n;
mod icons;
mod inspect;
mod inspect_gl;
mod inspect_list;
mod inspect_panel;
mod inspector;
mod logo;
mod macos;
mod menu;
mod model_colour;
mod overlay;
#[cfg(test)]
mod preview;
mod queue;
mod queue_view;
mod reset_card;
mod reveal;
// Starts the window again with gentler settings on Linux, macOS and Windows; portable rules.
#[cfg_attr(not(any(xdg, target_os = "macos", windows)), allow(dead_code))]
mod retry;
#[cfg(any(xdg, target_os = "macos", windows))]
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

/// Any other system: the window, and whatever it returns.
#[cfg(not(any(xdg, target_os = "macos", windows)))]
fn main() -> eframe::Result {
    // `solidify-gui model.stl` (also: dragging a file onto the .exe) pre-selects the input;
    // several files (dragging them all onto the .exe) or a folder open the queue.
    let initial = initial_paths();
    app::run(initial)
}

/// Windows: `solidify-gui model.stl` (also: dragging a file onto the .exe) pre-selects the
/// input; several files (dragging them all onto the .exe) or a folder open the queue. The
/// release build has no console, so a window that cannot be opened is started once again
/// without multisampling and, if that fails too, said in a message box (see `retry.rs`).
#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let initial = initial_paths();
    match session::run(initial) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(stopped) => session::fail_windows(stopped),
    }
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
/// that cannot be opened is started again with gentler settings (see `retry.rs`); eframe
/// panics, instead of returning an error, when no configuration of OpenGL fits, and
/// `session::run` hands that panic over too.
#[cfg(xdg)]
fn main() -> std::process::ExitCode {
    dialogs::install_diagnostics();
    let initial = initial_paths();
    match session::run(initial) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(stopped) => session::fail(stopped),
    }
}
