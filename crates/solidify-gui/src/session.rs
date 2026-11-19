// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Linux, the BSDs, macOS and Windows: how the window is started and what happens when it
//! cannot be. The rules are in `backend.rs` and `retry.rs`; this file reads the real
//! environment, sets the options of eframe and starts the program again (`exec` on the
//! systems that have it, a new process on Windows, which has not).

use std::any::Any;
use std::ffi::OsString;
#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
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
            "solidify-gui: running on native Wayland, where the window cannot receive dropped \
             files (use File > Import, or give the path on the command line)."
        );
    }
}

/// macOS: sets the multisampling (4x, none after a failure).
#[cfg(target_os = "macos")]
pub fn configure_mac(options: &mut NativeOptions) {
    options.multisampling = retry::multisampling(retry::gl_level(&var));
}

/// Windows: sets the multisampling (4x, none after a failure), like macOS.
#[cfg(windows)]
pub fn configure_windows(options: &mut NativeOptions) {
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

/// What stopped the window: an error that eframe returned, or a panic inside it. eframe
/// panics where `glutin` lists no configuration for the window (see `retry.rs`), and
/// nothing comes back from a panic unless it is caught.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub enum Startup {
    /// eframe returned this.
    Error(eframe::Error),
    /// A panic, as `catch_unwind` has it.
    Panic(Box<dyn Any + Send>),
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
impl Startup {
    /// The kind of problem, for [`retry`] to decide on.
    fn failure(&self) -> Failure {
        match self {
            Startup::Error(error) => classify(error),
            Startup::Panic(payload) => retry::classify_panic(&panic_message(payload.as_ref())),
        }
    }

    /// What happened, in the words of the library.
    fn text(&self) -> String {
        match self {
            Startup::Error(error) => error.to_string(),
            Startup::Panic(payload) => panic_message(payload.as_ref()),
        }
    }
}

/// The message of a panic: what `panic!("...")` or `expect("...")` was given.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "the program panicked".to_string()
    }
}

/// Runs the window. A panic does not unwind out of here: it comes back as
/// [`Startup::Panic`], so that the caller can start again, or say what happened where there
/// is no console to read it.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn run(initial: Vec<PathBuf>) -> Result<(), Startup> {
    catch(|| crate::app::run(initial))
}

/// [`run`] for any function that opens the window.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn catch(open: impl FnOnce() -> eframe::Result) -> Result<(), Startup> {
    match panic::catch_unwind(AssertUnwindSafe(open)) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(Startup::Error(error)),
        Err(payload) => Err(Startup::Panic(payload)),
    }
}

/// The window could not be opened or the program failed: starts again with a gentler
/// setting if there is one, else says what to do. Returns only when it could not
/// start again.
#[cfg(xdg)]
pub fn fail(stopped: Startup) -> ExitCode {
    // A panic that is no problem of OpenGL is a bug: it ends the program as it always did
    // (its message has been printed by the panic hook already).
    if let Startup::Panic(payload) = stopped {
        let message = panic_message(payload.as_ref());
        let failure = retry::classify_panic(&message);
        if failure == Failure::Other {
            panic::resume_unwind(payload);
        }
        return restart_or_report(failure, &message, |failure| retry::plan(failure, var));
    }
    let (failure, text) = (stopped.failure(), stopped.text());
    restart_or_report(failure, &text, |failure| retry::plan(failure, var))
}

/// The same on macOS, where there is one window system and no Mesa: an OpenGL failure
/// is tried once more without multisampling.
#[cfg(target_os = "macos")]
pub fn fail_mac(error: &eframe::Error) -> ExitCode {
    restart_or_report(classify(error), &error.to_string(), |failure| {
        retry::plan_mac(failure, var)
    })
}

/// The same on Windows: an OpenGL failure is tried once more, in a new process, without
/// multisampling; when that fails too, or there is nothing to try, a message box says what
/// happened (the release build has no console).
#[cfg(windows)]
pub fn fail_windows(stopped: Startup) -> ExitCode {
    let (failure, text) = (stopped.failure(), stopped.text());
    restart_or_report(failure, &text, |failure| retry::plan_windows(failure, var))
}

/// What the byte of the exit status of a program that ended with `code` is: the same
/// failure when it was one, never zero for it.
#[cfg_attr(not(windows), allow(dead_code))]
fn exit_byte(code: Option<i32>) -> u8 {
    match code {
        Some(0) => 0,
        Some(code) => u8::try_from(code)
            .ok()
            .filter(|&byte| byte != 0)
            .unwrap_or(1),
        None => 1,
    }
}

fn restart_or_report(
    failure: Failure,
    text: &str,
    plan: impl Fn(Failure) -> Option<retry::Retry>,
) -> ExitCode {
    eprintln!("solidify-gui: {text}");
    if let Some(next) = plan(failure)
        && let Ok(exe) = std::env::current_exe()
    {
        let mut command = Command::new(exe);
        command.args(std::env::args_os().skip(1));
        for (name, value) in &next.env {
            command.env(name, value);
        }
        eprintln!(
            "solidify-gui: starting again with {}",
            next.env
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
        // `exec` replaces this process: it returns only when it could not.
        #[cfg(unix)]
        {
            let problem = command.exec();
            eprintln!("solidify-gui: cannot start again: {problem}");
        }
        // Windows has no `exec`: the new process runs, this one waits for it and ends
        // the way it did (and it has said what it had to say, in its own message box).
        #[cfg(windows)]
        match command.status() {
            Ok(status) => return ExitCode::from(exit_byte(status.code())),
            Err(problem) => eprintln!("solidify-gui: cannot start again: {problem}"),
        }
    }
    report(failure, text);
    ExitCode::FAILURE
}

/// Says that there is nothing more to try: on the console, where a person who started the
/// program from a terminal reads it.
#[cfg(unix)]
fn report(failure: Failure, _text: &str) {
    eprintln!("{}", retry::advice(failure));
}

/// Says that there is nothing more to try: in a message box, because the release build has
/// no console (and none is needed to show one: no window has been made).
#[cfg(windows)]
fn report(failure: Failure, text: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Solidify")
        .set_description(retry::windows_message(
            failure,
            text,
            retry::gl_level(&var) > 0,
        ))
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed() -> eframe::Result {
        Err(eframe::Error::AppCreation("no window for you".into()))
    }

    #[test]
    fn a_window_that_ends_well_is_no_failure() {
        assert!(catch(|| Ok(())).is_ok());
    }

    #[test]
    fn an_error_of_eframe_comes_back_with_its_words() {
        let Err(stopped) = catch(failed) else {
            panic!("an error is a failure");
        };
        assert!(matches!(stopped, Startup::Error(_)));
        assert_eq!(stopped.failure(), Failure::Other);
        assert!(
            stopped.text().contains("no window for you"),
            "{}",
            stopped.text()
        );
    }

    #[test]
    fn the_panic_of_eframe_about_a_configuration_comes_back_as_an_opengl_failure() {
        // The call of eframe 0.35 (glow_integration.rs) when `glutin` lists no configuration:
        // the picker takes the first of an iterator with nothing in it.
        let Err(stopped) = catch(|| {
            let mut configurations = std::iter::empty::<u8>();
            configurations
                .next()
                .expect("failed to find a matching configuration for creating glutin config");
            Ok(())
        }) else {
            panic!("a panic is a failure");
        };
        assert!(matches!(stopped, Startup::Panic(_)));
        assert_eq!(stopped.failure(), Failure::OpenGl);
        assert!(
            stopped.text().contains("matching configuration"),
            "{}",
            stopped.text()
        );
    }

    #[test]
    fn any_other_panic_is_a_bug_and_keeps_its_message() {
        let Err(stopped) = catch(|| panic!("index {} is out of bounds", 7)) else {
            panic!("a panic is a failure");
        };
        assert_eq!(stopped.failure(), Failure::Other);
        assert_eq!(stopped.text(), "index 7 is out of bounds");
        // A literal is a `&str` and a formatted message a `String`; anything else has no text.
        assert_eq!(panic_message(&"literal"), "literal");
        assert_eq!(panic_message(&String::from("formatted")), "formatted");
        assert_eq!(panic_message(&42_u8), "the program panicked");
    }

    #[test]
    fn a_program_that_failed_is_not_reported_as_one_that_did_not() {
        assert_eq!(exit_byte(Some(0)), 0);
        assert_eq!(exit_byte(Some(1)), 1);
        assert_eq!(exit_byte(Some(101)), 101);
        // Codes of Windows that do not fit a byte (a crash is 0xC0000005) or are unknown.
        assert_eq!(exit_byte(Some(0xC000_0005_u32 as i32)), 1);
        assert_eq!(exit_byte(Some(256)), 1);
        assert_eq!(exit_byte(None), 1);
    }
}
