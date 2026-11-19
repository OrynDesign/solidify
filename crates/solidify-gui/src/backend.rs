// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Which window system the window opens on, when a Linux session offers two.
//!
//! A Wayland session usually also runs XWayland, so both `WAYLAND_DISPLAY` and
//! `DISPLAY` are set. `winit` (0.30, under eframe 0.35) prefers Wayland then, but
//! its Wayland back end cannot receive dropped files, and dropping a model on the
//! window is the way this program is used. X11 windows get their drop, their icon
//! (`_NET_WM_ICON`) and the title bar of the desktop itself, so the window opens
//! through XWayland when it can, and on native Wayland only when there is no X11
//! (or the person asked for it).
//!
//! The rule is data in, data out, so that it is tested on every system; it is only
//! used on Linux and the BSDs.

use std::ffi::OsString;

/// The variable that overrides the choice: `x11`, `wayland` or `auto`.
pub const OVERRIDE: &str = "SOLIDIFY_BACKEND";

/// A window system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// Leave the choice to `winit`: Wayland if `WAYLAND_DISPLAY` is set, else X11.
    Auto,
    X11,
    Wayland,
}

/// What the person asked for in [`OVERRIDE`], if anything.
pub fn requested(var: &impl Fn(&str) -> Option<OsString>) -> Option<Backend> {
    let word = var(OVERRIDE)?.into_string().ok()?;
    match word.trim().to_ascii_lowercase().as_str() {
        "x11" => Some(Backend::X11),
        "wayland" => Some(Backend::Wayland),
        _ => None,
    }
}

/// Whether the session has a Wayland compositor to talk to.
pub fn wayland_present(var: &impl Fn(&str) -> Option<OsString>) -> bool {
    non_empty(var, "WAYLAND_DISPLAY") || non_empty(var, "WAYLAND_SOCKET")
}

fn non_empty(var: &impl Fn(&str) -> Option<OsString>, name: &str) -> bool {
    var(name).is_some_and(|value| !value.is_empty())
}

/// The window system to open the window on, given a way to read the environment.
pub fn choose(var: impl Fn(&str) -> Option<OsString>) -> Backend {
    if let Some(asked) = requested(&var) {
        return asked;
    }
    if wayland_present(&var) && non_empty(&var, "DISPLAY") {
        Backend::X11
    } else {
        Backend::Auto
    }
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
    fn a_wayland_session_with_xwayland_opens_on_x11_so_that_drops_work() {
        let both = env(&[("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":0")]);
        assert_eq!(choose(both), Backend::X11);
        let socket = env(&[("WAYLAND_SOCKET", "3"), ("DISPLAY", ":1")]);
        assert_eq!(choose(socket), Backend::X11);
    }

    #[test]
    fn a_session_with_one_window_system_is_left_to_winit() {
        assert_eq!(
            choose(env(&[("WAYLAND_DISPLAY", "wayland-0")])),
            Backend::Auto
        );
        assert_eq!(choose(env(&[("DISPLAY", ":0")])), Backend::Auto);
        assert_eq!(choose(env(&[])), Backend::Auto);
        // Empty variables count as unset, as in winit.
        assert_eq!(
            choose(env(&[("WAYLAND_DISPLAY", ""), ("DISPLAY", ":0")])),
            Backend::Auto
        );
    }

    #[test]
    fn the_person_can_choose_whatever_the_session_offers() {
        let session = [("WAYLAND_DISPLAY", "wayland-0"), ("DISPLAY", ":0")];
        for (word, backend) in [
            ("wayland", Backend::Wayland),
            (" Wayland ", Backend::Wayland),
            ("X11", Backend::X11),
        ] {
            let mut pairs = session.to_vec();
            pairs.push((OVERRIDE, word));
            assert_eq!(choose(env(&pairs)), backend, "{word}");
        }
        // `auto` and anything unknown mean the rule above.
        for word in ["auto", "", "gtk"] {
            let mut pairs = session.to_vec();
            pairs.push((OVERRIDE, word));
            assert_eq!(choose(env(&pairs)), Backend::X11, "{word:?}");
        }
    }
}
