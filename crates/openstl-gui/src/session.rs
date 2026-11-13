//! Linux, the BSDs and macOS: how the window is started and what happens when it
//! cannot be. The rules are in `backend.rs` and `retry.rs`; this file reads the real
//! environment, sets the options of eframe and starts the program again.

use std::ffi::OsString;
use std::os::unix::process::CommandExt as _;
use std::process::{Command, ExitCode};

use eframe::NativeOptions;
#[cfg(xdg)]
use winit::platform::wayland::EventLoopBuilderExtWayland as _;
#[cfg(xdg)]
use winit::platform::x11::EventLoopBuilderExtX11 as _;

#[cfg(xdg)]
use crate::backend::{self, Backend};
use crate::retry::{self, Failure};

fn var(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

/// Linux and the BSDs: sets the multisampling (4x, less after a failure) and the
/// window system.
#[cfg(xdg)]
pub fn configure(options: &mut NativeOptions) {
    options.multisampling = retry::multisampling(retry::gl_level(&var));
    match backend::choose(var) {
        Backend::X11 => {
            options.event_loop_builder = Some(Box::new(|builder| {
                builder.with_x11();
            }));
        }
        Backend::Wayland => {
            options.event_loop_builder = Some(Box::new(|builder| {
                builder.with_wayland();
            }));
        }
        Backend::Auto => {}
    }
    if backend::choose(var) == Backend::Wayland
        || (backend::choose(var) == Backend::Auto && backend::wayland_present(&var))
    {
        eprintln!(
            "openstl-gui: running on native Wayland, where the window cannot receive dropped \
             files (use File > Import, or give the path on the command line)."
        );
    }
}

/// macOS: sets the multisampling (4x, none after a failure).
#[cfg(target_os = "macos")]
pub fn configure_mac(options: &mut NativeOptions) {
    options.multisampling = retry::multisampling(retry::gl_level(&var));
}

/// What kind of problem an error of eframe is.
fn classify(error: &eframe::Error) -> Failure {
    match error {
        eframe::Error::NoGlutinConfigs(..)
        | eframe::Error::Glutin(_)
        | eframe::Error::OpenGL(_) => Failure::OpenGl,
        eframe::Error::Winit(_) | eframe::Error::WinitEventLoop(_) => Failure::Display,
        _ => Failure::Other,
    }
}

/// The window could not be opened or the program failed: starts again with a gentler
/// setting if there is one, else says what to do. Returns only when it could not
/// start again.
#[cfg(xdg)]
pub fn fail(error: &eframe::Error) -> ExitCode {
    restart_or_report(error, |failure| retry::plan(failure, var))
}

/// The same on macOS, where there is one window system and no Mesa: an OpenGL failure
/// is tried once more without multisampling.
#[cfg(target_os = "macos")]
pub fn fail_mac(error: &eframe::Error) -> ExitCode {
    restart_or_report(error, |failure| retry::plan_mac(failure, var))
}

fn restart_or_report(
    error: &eframe::Error,
    plan: impl Fn(Failure) -> Option<retry::Retry>,
) -> ExitCode {
    let failure = classify(error);
    eprintln!("openstl-gui: {error}");
    if let Some(next) = plan(failure)
        && let Ok(exe) = std::env::current_exe()
    {
        let mut command = Command::new(exe);
        command.args(std::env::args_os().skip(1));
        for (name, value) in &next.env {
            command.env(name, value);
        }
        eprintln!(
            "openstl-gui: starting again with {}",
            next.env
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
        // `exec` replaces this process: it returns only when it could not.
        let problem = command.exec();
        eprintln!("openstl-gui: cannot start again: {problem}");
    }
    eprintln!("{}", retry::advice(failure));
    ExitCode::FAILURE
}
