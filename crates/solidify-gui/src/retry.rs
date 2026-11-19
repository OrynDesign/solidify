// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! What to do when the window cannot be opened on Linux and the BSDs.
//!
//! The window asks for a 24-bit depth buffer, 4x multisampling and an OpenGL core
//! 3.3 context. A remote X desktop, a virtual machine or an old driver may offer
//! none of them, and then eframe returns an error before any window is shown. The
//! event loop of `winit` cannot be created twice in one process, so the program
//! starts itself again (`exec`, same process id, same arguments) with a gentler
//! setting, in two steps:
//!
//! | `SOLIDIFY_GL` | Asks for | How it is reached |
//! |---|---|---|
//! | 0 (default) | 4x multisampling | the first start |
//! | 1 | no multisampling | after an OpenGL failure |
//! | 2 | no multisampling, and Mesa's software renderer (`LIBGL_ALWAYS_SOFTWARE=1`) | after a second OpenGL failure |
//!
//! The same variable can be set by hand to begin at a step. When the window was sent
//! to X11 on the program's own initiative (see `backend.rs`) and neither step 0 nor
//! step 1 gave a context there, the next start is on native Wayland, from step 0,
//! and goes down the steps again. A failure to reach X11 at all also ends in a start
//! on Wayland.
//!
//! The rules are data in, data out so that they are tested on every system; the
//! `exec` itself is in `session.rs`. On macOS only the first step applies
//! ([`plan_mac`]).
//!
//! Windows has the same one step ([`plan_windows`]), started as a new process, since it
//! has no `exec`; when that fails too, or there is nothing to try, the release build has
//! no console to say so on, and a message box does ([`windows_message`]).
//!
//! eframe does not always return an error when OpenGL cannot be had: when `glutin` lists
//! no configuration for the window (no pixel format with the depth buffer and the
//! multisampling asked for, on `WGL` and `EGL`) its picker `expect`s one and panics.
//! `session.rs` catches that panic and [`classify_panic`] puts it among the OpenGL
//! failures, so that the steps above are tried for it too.

use std::ffi::OsString;

use crate::backend::{self, Backend};
use crate::settings::Os;

/// The variable that holds the step of the table above.
pub const GL_LEVEL: &str = "SOLIDIFY_GL";
/// The highest step.
pub const LAST_LEVEL: u8 = 2;
/// The variable of Mesa that turns its software renderer on.
#[cfg_attr(not(xdg), allow(dead_code))]
pub const MESA_SOFTWARE: &str = "LIBGL_ALWAYS_SOFTWARE";

/// Why the window could not be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// OpenGL: no configuration with the depth buffer and the multisampling asked
    /// for, no context, or no driver.
    OpenGl,
    /// The connection to X11 or Wayland, or the window itself.
    Display,
    /// Anything else (the window was open and the program failed later).
    Other,
}

/// The step in [`GL_LEVEL`]: 0 when it is missing or not a number, at most
/// [`LAST_LEVEL`].
pub fn gl_level(var: &impl Fn(&str) -> Option<OsString>) -> u8 {
    var(GL_LEVEL)
        .and_then(|value| value.into_string().ok())
        .and_then(|text| text.trim().parse::<u8>().ok())
        .map_or(0, |level| level.min(LAST_LEVEL))
}

/// The number of samples to ask for at `level`.
pub fn multisampling(level: u8) -> u16 {
    if level == 0 { 4 } else { 0 }
}

/// How to start again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retry {
    /// The variables to set for the new start.
    pub env: Vec<(&'static str, String)>,
}

/// Whether and how to start again after `failure`, given the environment of the
/// start that failed.
#[cfg_attr(not(xdg), allow(dead_code))]
pub fn plan(failure: Failure, var: impl Fn(&str) -> Option<OsString>) -> Option<Retry> {
    // Whether it was this program, not the person, that sent the window to X11 while
    // a Wayland compositor is there as well (see `backend.rs`): then Wayland is the
    // other thing to try.
    let can_try_wayland = backend::requested(&var).is_none()
        && backend::choose(&var) == Backend::X11
        && backend::wayland_present(&var);
    let to_wayland = (backend::OVERRIDE, "wayland".to_string());
    match failure {
        Failure::OpenGl => {
            let level = gl_level(&var);
            if level == 0 {
                // First without multisampling, on the same window system.
                return Some(Retry {
                    env: vec![(GL_LEVEL, "1".to_string())],
                });
            }
            if can_try_wayland {
                // XWayland did not give a context (an NVIDIA driver without
                // modesetting, say): native Wayland, all over again.
                return Some(Retry {
                    env: vec![to_wayland, (GL_LEVEL, "0".to_string())],
                });
            }
            let next = level + 1;
            if next > LAST_LEVEL {
                return None;
            }
            let mut env = vec![(GL_LEVEL, next.to_string())];
            if next == LAST_LEVEL {
                env.push((MESA_SOFTWARE, "1".to_string()));
            }
            Some(Retry { env })
        }
        Failure::Display => can_try_wayland.then(|| Retry {
            env: vec![to_wayland],
        }),
        Failure::Other => None,
    }
}

/// macOS: there is one window system and no Mesa, so the one thing to try is the
/// window without multisampling (a Mac in a virtual machine may have no format with
/// samples).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn plan_mac(failure: Failure, var: impl Fn(&str) -> Option<OsString>) -> Option<Retry> {
    plan_without_multisampling(failure, var)
}

/// Windows: the same as on a Mac. A remote desktop session or a virtual machine may
/// have no pixel format with samples; one without OpenGL 3.3 at all cannot be helped,
/// and the message box says so.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn plan_windows(failure: Failure, var: impl Fn(&str) -> Option<OsString>) -> Option<Retry> {
    plan_without_multisampling(failure, var)
}

/// The one step of the systems that have one window system and no Mesa: after an OpenGL
/// failure at the first step, the window without multisampling.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn plan_without_multisampling(
    failure: Failure,
    var: impl Fn(&str) -> Option<OsString>,
) -> Option<Retry> {
    (failure == Failure::OpenGl && gl_level(&var) == 0).then(|| Retry {
        env: vec![(GL_LEVEL, "1".to_string())],
    })
}

/// What a panic that was caught while the window was opened means. eframe 0.35 panics,
/// instead of returning an error, when `glutin` lists no configuration for the window
/// ("failed to find a matching configuration for creating glutin config"): that is an
/// OpenGL failure, whatever it is called. Any other panic is a bug.
#[cfg_attr(not(any(xdg, windows)), allow(dead_code))]
pub fn classify_panic(message: &str) -> Failure {
    let message = message.to_ascii_lowercase();
    if message.contains("matching configuration") || message.contains("glutin") {
        Failure::OpenGl
    } else {
        Failure::Other
    }
}

/// What to tell on the console when there is no way to start again (Windows has no
/// console in the release build and says it in a message box: [`windows_message`]).
#[cfg_attr(windows, allow(dead_code))]
pub fn advice(failure: Failure) -> &'static str {
    advice_for(Os::current(), failure)
}

/// [`advice`] for the system `os`, so that every system's words are tested on any.
pub fn advice_for(os: Os, failure: Failure) -> &'static str {
    match (os, failure) {
        (Os::Mac, Failure::Display) => {
            "solidify-gui could not open a window. It has to be started in a login session \
             (not over plain ssh)."
        }
        (Os::Mac, Failure::OpenGl) => {
            "solidify-gui could not get an OpenGL context. It needs OpenGL 3.2 or later, \
             which every Mac of the last ten years has; a virtual machine without 3D \
             acceleration may only offer OpenGL 2.1 and cannot show the window."
        }
        (Os::Windows, Failure::Display) => {
            "solidify-gui could not open a window. It has to be started in a desktop session \
             (not as a service or from a scheduled task that has no desktop)."
        }
        (Os::Windows, Failure::OpenGl) => {
            "solidify-gui could not get an OpenGL context. It needs a graphics driver with \
             OpenGL 3.3. A remote desktop session or a virtual machine without 3D acceleration \
             only offers OpenGL 1.1 and cannot show the window: start the program on the PC \
             itself, or update the driver of the graphics card (from its maker, not only \
             through Windows Update). The command-line tool solidify.exe needs none of this."
        }
        (Os::Other, Failure::Display) => {
            "solidify-gui needs a graphical session (X11 or Wayland) and could not reach one. \
             On a server without a display use the `solidify` command-line tool."
        }
        (Os::Other, Failure::OpenGl) => {
            "solidify-gui could not get an OpenGL context. It needs a graphics driver with \
             OpenGL 3.3 (Mesa will do: libEGL and libGL must be installed); on a remote or \
             virtual desktop try LIBGL_ALWAYS_SOFTWARE=1."
        }
        (_, Failure::Other) => "solidify-gui stopped because of an error.",
    }
}

/// How much of what the system said goes into the message box: a driver can write a page.
const MESSAGE_DETAIL_CHARS: usize = 400;

/// The text of the message box that a Windows release build (it has no console) shows when
/// the window cannot be opened and nothing more is tried: what happened, in the words of the
/// library, and [`advice_for`] Windows. `tried_again` says that the window had been tried
/// without multisampling already. A failure that is no problem of the window or of OpenGL
/// (a bug, at any time) does not say that the window could not be opened.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_message(failure: Failure, detail: &str, tried_again: bool) -> String {
    let headline = match failure {
        Failure::Other => "Solidify stopped because of an error.",
        Failure::OpenGl | Failure::Display => "Solidify could not open its window.",
    };
    let mut text = format!(
        "{headline}\n\n{}\n\n{}",
        crate::app::shorten(detail.trim(), MESSAGE_DETAIL_CHARS),
        advice_for(Os::Windows, failure)
    );
    if tried_again && failure == Failure::OpenGl {
        text.push_str(
            "\n\nIt was started again without antialiasing (SOLIDIFY_GL=1) and that failed too.",
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), OsString::from(v)))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn the_step_is_read_from_the_environment_and_clamped() {
        assert_eq!(gl_level(&env(&[])), 0);
        assert_eq!(gl_level(&env(&[(GL_LEVEL, "1")])), 1);
        assert_eq!(gl_level(&env(&[(GL_LEVEL, " 2 ")])), 2);
        assert_eq!(gl_level(&env(&[(GL_LEVEL, "9")])), LAST_LEVEL);
        assert_eq!(gl_level(&env(&[(GL_LEVEL, "soft")])), 0);
        assert_eq!(multisampling(0), 4);
        assert_eq!(multisampling(1), 0);
        assert_eq!(multisampling(2), 0);
    }

    #[test]
    fn an_opengl_failure_steps_down_twice_and_then_gives_up() {
        // An X11 session, nothing else to try.
        let x11 = [("DISPLAY", ":0")];
        let first = plan(Failure::OpenGl, env(&x11)).unwrap();
        assert_eq!(first.env, [(GL_LEVEL, "1".to_string())]);
        let mut level1 = x11.to_vec();
        level1.push((GL_LEVEL, "1"));
        let second = plan(Failure::OpenGl, env(&level1)).unwrap();
        assert_eq!(
            second.env,
            [
                (GL_LEVEL, "2".to_string()),
                (MESA_SOFTWARE, "1".to_string())
            ]
        );
        let mut level2 = x11.to_vec();
        level2.push((GL_LEVEL, "2"));
        assert_eq!(plan(Failure::OpenGl, env(&level2)), None);
    }

    #[test]
    fn xwayland_without_a_context_is_followed_by_native_wayland_before_software() {
        let session = [("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":0")];
        // Same window system first, without multisampling.
        let first = plan(Failure::OpenGl, env(&session)).unwrap();
        assert_eq!(first.env, [(GL_LEVEL, "1".to_string())]);
        // Then Wayland, from the start.
        let mut level1 = session.to_vec();
        level1.push((GL_LEVEL, "1"));
        let second = plan(Failure::OpenGl, env(&level1)).unwrap();
        assert_eq!(
            second.env,
            [
                (backend::OVERRIDE, "wayland".to_string()),
                (GL_LEVEL, "0".to_string())
            ]
        );
        // On Wayland (now the choice) the steps go down as before.
        let wayland = [
            ("WAYLAND_DISPLAY", "wayland-0"),
            ("DISPLAY", ":0"),
            (backend::OVERRIDE, "wayland"),
            (GL_LEVEL, "1"),
        ];
        let third = plan(Failure::OpenGl, env(&wayland)).unwrap();
        assert_eq!(
            third.env,
            [
                (GL_LEVEL, "2".to_string()),
                (MESA_SOFTWARE, "1".to_string())
            ]
        );
    }

    #[test]
    fn a_window_sent_to_x11_by_the_program_falls_back_to_wayland() {
        let session = [("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":0")];
        let retry = plan(Failure::Display, env(&session)).unwrap();
        assert_eq!(retry.env, [(backend::OVERRIDE, "wayland".to_string())]);
        // Not when the person chose (the new start has chosen: no loop).
        let mut chosen = session.to_vec();
        chosen.push((backend::OVERRIDE, "x11"));
        assert_eq!(plan(Failure::Display, env(&chosen)), None);
        let mut wayland = session.to_vec();
        wayland.push((backend::OVERRIDE, "wayland"));
        assert_eq!(plan(Failure::Display, env(&wayland)), None);
        // Not when there was nothing else to try.
        assert_eq!(plan(Failure::Display, env(&[("DISPLAY", ":0")])), None);
        assert_eq!(plan(Failure::Display, env(&[])), None);
    }

    #[test]
    fn a_mac_tries_once_without_multisampling_and_nothing_else() {
        let first = plan_mac(Failure::OpenGl, env(&[])).unwrap();
        assert_eq!(first.env, [(GL_LEVEL, "1".to_string())]);
        assert_eq!(plan_mac(Failure::OpenGl, env(&[(GL_LEVEL, "1")])), None);
        assert_eq!(plan_mac(Failure::OpenGl, env(&[(GL_LEVEL, "2")])), None);
        // No other window system to go to, no Mesa to turn on.
        assert_eq!(plan_mac(Failure::Display, env(&[])), None);
        assert_eq!(plan_mac(Failure::Other, env(&[])), None);
    }

    #[test]
    fn other_failures_are_not_retried() {
        assert_eq!(plan(Failure::Other, env(&[])), None);
        for failure in [Failure::OpenGl, Failure::Display, Failure::Other] {
            assert!(advice(failure).starts_with("solidify-gui"));
        }
    }

    #[test]
    fn windows_tries_once_without_multisampling_and_then_gives_up() {
        let first = plan_windows(Failure::OpenGl, env(&[])).unwrap();
        assert_eq!(first.env, [(GL_LEVEL, "1".to_string())]);
        // The new process has the step in its environment: no second restart, no loop.
        assert_eq!(plan_windows(Failure::OpenGl, env(&[(GL_LEVEL, "1")])), None);
        assert_eq!(plan_windows(Failure::OpenGl, env(&[(GL_LEVEL, "2")])), None);
        // Nothing else helps a window that is not an OpenGL problem.
        assert_eq!(plan_windows(Failure::Display, env(&[])), None);
        assert_eq!(plan_windows(Failure::Other, env(&[])), None);
        // And the window that is tried again asks for no samples.
        assert_eq!(multisampling(gl_level(&env(&[(GL_LEVEL, "1")]))), 0);
    }

    #[test]
    fn the_panic_of_eframe_about_a_configuration_is_an_opengl_failure() {
        // The words of eframe 0.35 (glow_integration.rs), when glutin lists no config.
        let eframe = "failed to find a matching configuration for creating glutin config";
        assert_eq!(classify_panic(eframe), Failure::OpenGl);
        assert_eq!(classify_panic("Glutin: BadConfig"), Failure::OpenGl);
        // A bug is not an OpenGL problem, and is not made to look like one.
        assert_eq!(classify_panic("index out of bounds"), Failure::Other);
        assert_eq!(
            classify_panic("called `Option::unwrap()` on a `None`"),
            Failure::Other
        );
        assert_eq!(classify_panic(""), Failure::Other);
        // So a window that panicked this way is started again, like one that returned an error.
        let retry = plan_windows(classify_panic(eframe), env(&[])).unwrap();
        assert_eq!(retry.env, [(GL_LEVEL, "1".to_string())]);
        assert!(plan(classify_panic(eframe), env(&[("DISPLAY", ":0")])).is_some());
    }

    #[test]
    fn the_words_for_each_system_name_what_it_needs() {
        for os in [Os::Windows, Os::Mac, Os::Other] {
            for failure in [Failure::OpenGl, Failure::Display, Failure::Other] {
                assert!(
                    advice_for(os, failure).starts_with("solidify-gui"),
                    "{os:?}"
                );
            }
        }
        assert!(advice_for(Os::Windows, Failure::OpenGl).contains("OpenGL 3.3"));
        assert!(advice_for(Os::Windows, Failure::OpenGl).contains("remote desktop"));
        assert!(advice_for(Os::Windows, Failure::OpenGl).contains("solidify.exe"));
        // The other systems keep their own words (X11 and Mesa mean nothing on Windows).
        assert!(advice_for(Os::Other, Failure::OpenGl).contains("LIBGL_ALWAYS_SOFTWARE"));
        assert!(!advice_for(Os::Windows, Failure::OpenGl).contains("Mesa"));
        assert!(advice_for(Os::Mac, Failure::OpenGl).contains("OpenGL 3.2"));
        assert!(advice_for(Os::Other, Failure::Display).contains("X11 or Wayland"));
        assert!(!advice_for(Os::Windows, Failure::Display).contains("X11"));
    }

    #[test]
    fn the_message_box_says_what_happened_and_what_to_try() {
        let detail = "Glutin error: BadConfig";
        let text = windows_message(Failure::OpenGl, detail, false);
        assert!(text.starts_with("Solidify could not open its window.\n\n"));
        assert!(text.contains(detail), "{text}");
        assert!(text.contains("OpenGL 3.3") && text.contains("remote desktop"));
        assert!(!text.contains("SOLIDIFY_GL"));
        // After the restart without antialiasing, it says that this was tried.
        let text = windows_message(Failure::OpenGl, detail, true);
        assert!(text.contains("without antialiasing"), "{text}");
        // Not for a failure that has nothing to do with OpenGL, which is no failure to open
        // the window either (a bug can come at any time).
        let other = windows_message(Failure::Other, "index 7 is out of bounds", true);
        assert!(!other.contains("antialiasing"));
        assert!(
            other.starts_with("Solidify stopped because of an error.\n\n"),
            "{other}"
        );
        assert!(other.contains("index 7 is out of bounds"));
        // A driver that writes a page does not make a page of the box.
        let page = "a long line of a driver\n".repeat(500);
        let text = windows_message(Failure::OpenGl, &page, false);
        assert!(
            text.chars().count() < 1_200,
            "{} characters",
            text.chars().count()
        );
        assert!(text.contains("a long line of a driver"));
    }
}
