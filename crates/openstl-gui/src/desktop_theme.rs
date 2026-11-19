// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The look of the desktop (dark or light) on Linux and the BSDs, for "PC mode".
//!
//! Windows and macOS tell `winit` the system theme and say when it changes. On X11
//! `winit` knows nothing of it, and on Wayland it only knows what the program set
//! itself, so the window would stay dark. The desktops do keep the answer in a
//! place that every toolkit reads, the freedesktop `Settings` portal
//! (`org.freedesktop.appearance`, `color-scheme`: 0 no preference, 1 dark, 2
//! light), which GNOME and KDE fill in. It is a D-Bus call, and the program has no
//! D-Bus library; it asks the tools that every desktop has instead:
//!
//! 1. `dbus-send` (package `dbus`) calls the portal, and `gdbus` (GLib) does when
//!    `dbus-send` could not;
//! 2. `gsettings get org.gnome.desktop.interface color-scheme` (GNOME 42 and later
//!    without a portal, and the desktops that follow its settings);
//! 3. `gsettings get org.gnome.desktop.interface gtk-theme`: a name with "dark" in
//!    it (older GTK desktops, and desktops that keep their theme there).
//!
//! An answer that says dark or light ends the asking. "No preference" (the portal's 0, the
//! `'default'` of gsettings, a theme whose name does not say dark) does not: nobody has asked
//! for either, and the next source may know more (a dark GTK theme under a desktop that
//! never set its color scheme). When every source that answered had no preference the look
//! is light, the usual look of an application. A source that answered is not asked again
//! by its second tool.
//!
//! The commands are slow (milliseconds, but a process each) and so the window asks
//! on a thread of its own and again every few seconds while "PC mode" is on. The
//! parsers of their output, and the rule that decides among the answers, are plain
//! functions, tested on every system with output copied from a real session.

use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use eframe::egui;

/// What the desktop prefers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Dark,
    Light,
}

/// What one way of asking says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The desktop prefers dark.
    Dark,
    /// The desktop prefers light.
    Light,
    /// No preference: nobody asked for either, and something else the desktop keeps may say.
    Default,
}

/// How often the window asks again, in seconds.
pub const POLL_SECONDS: f64 = 3.0;

/// The answer of the portal, as `dbus-send --print-reply` or `gdbus call` print it:
/// `variant variant uint32 1` and `(<<uint32 1>>,)`.
pub fn parse_portal(reply: &str) -> Option<Answer> {
    let after = reply.split("uint32").nth(1)?.trim_start();
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    match digits.parse::<u32>().ok()? {
        1 => Some(Answer::Dark),
        2 => Some(Answer::Light),
        0 => Some(Answer::Default),
        _ => None,
    }
}

/// `gsettings get org.gnome.desktop.interface color-scheme`: `'prefer-dark'`,
/// `'prefer-light'` or `'default'`.
pub fn parse_color_scheme(text: &str) -> Option<Answer> {
    match text.trim().trim_matches('\'') {
        "prefer-dark" => Some(Answer::Dark),
        "prefer-light" => Some(Answer::Light),
        "default" => Some(Answer::Default),
        _ => None,
    }
}

/// `gsettings get org.gnome.desktop.interface gtk-theme`: `'Adwaita-dark'`,
/// `'Yaru'`. A name with "dark" in it (`Adwaita-dark`, `Breeze-Dark`, `Materia-dark-compact`)
/// is dark; any other says nothing, a theme being light by default.
pub fn parse_gtk_theme(text: &str) -> Option<Answer> {
    let name = text.trim().trim_matches('\'');
    if name.is_empty() {
        None
    } else if name.to_ascii_lowercase().contains("dark") {
        Some(Answer::Dark)
    } else {
        Some(Answer::Default)
    }
}

/// What a way of asking is about: the second tool of a source is for when the first could
/// not ask it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Portal,
    ColorScheme,
    GtkTheme,
}

/// A way to ask: what it is about, the program, its arguments, and the reader of its output.
struct Ask {
    source: Source,
    program: &'static str,
    args: &'static [&'static str],
    parse: fn(&str) -> Option<Answer>,
}

const ASKS: [Ask; 4] = [
    Ask {
        source: Source::Portal,
        program: "dbus-send",
        args: &[
            "--session",
            "--print-reply",
            "--reply-timeout=1000",
            "--dest=org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings.Read",
            "string:org.freedesktop.appearance",
            "string:color-scheme",
        ],
        parse: parse_portal,
    },
    Ask {
        source: Source::Portal,
        program: "gdbus",
        args: &[
            "call",
            "--session",
            "--timeout",
            "1",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.Read",
            "org.freedesktop.appearance",
            "color-scheme",
        ],
        parse: parse_portal,
    },
    Ask {
        source: Source::ColorScheme,
        program: "gsettings",
        args: &["get", "org.gnome.desktop.interface", "color-scheme"],
        parse: parse_color_scheme,
    },
    Ask {
        source: Source::GtkTheme,
        program: "gsettings",
        args: &["get", "org.gnome.desktop.interface", "gtk-theme"],
        parse: parse_gtk_theme,
    },
];

/// What the desktop prefers, given what each way of asking says (`run`): the first answer
/// that says dark or light decides; "no preference" lets the next source speak, and a source
/// that said it is not asked again by its second tool; if every answer was no preference
/// the look is light, and if none was given it is not known.
fn decide(mut run: impl FnMut(&Ask) -> Option<Answer>) -> Option<Look> {
    let mut heard: Vec<Source> = Vec::new();
    for ask in &ASKS {
        if heard.contains(&ask.source) {
            continue;
        }
        match run(ask) {
            Some(Answer::Dark) => return Some(Look::Dark),
            Some(Answer::Light) => return Some(Look::Light),
            Some(Answer::Default) => heard.push(ask.source),
            None => {}
        }
    }
    (!heard.is_empty()).then_some(Look::Light)
}

/// Asks the desktop; `None` if no way of asking worked.
pub fn detect() -> Option<Look> {
    decide(|ask| {
        let output = Command::new(ask.program)
            .args(ask.args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        (ask.parse)(&String::from_utf8_lossy(&output.stdout))
    })
}

/// Makes egui use `look` where `winit` gives it no system theme (which is always the
/// case on X11): "PC mode" is egui's `System` preference, and what it falls back to.
/// The title bar is told too: on X11 the window manager takes a dark or light variant
/// from it (`_GTK_THEME_VARIANT`), on Wayland the frame the program draws does.
pub fn apply(ctx: &egui::Context, look: Look) {
    let (theme, system) = match look {
        Look::Dark => (egui::Theme::Dark, egui::SystemTheme::Dark),
        Look::Light => (egui::Theme::Light, egui::SystemTheme::Light),
    };
    if ctx.options(|options| options.fallback_theme) != theme {
        ctx.options_mut(|options| options.fallback_theme = theme);
        ctx.request_repaint();
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(system));
}

/// Asks the desktop now and then, on a thread of its own, and applies the answer.
#[derive(Default)]
pub struct Follower {
    asking: Option<Receiver<Option<Look>>>,
    /// When to ask next (egui's clock, in seconds).
    next_at: f64,
    /// The look that was last applied, so that it is applied again only when it
    /// changes.
    applied: Option<Look>,
}

impl Follower {
    /// Asks the desktop at once, before the first frame, and applies the answer.
    pub fn begin(&mut self, ctx: &egui::Context) {
        if let Some(look) = detect() {
            self.applied = Some(look);
            apply(ctx, look);
        }
    }

    /// Asks again at the next frame (the person has just chosen "PC mode").
    pub fn ask_now(&mut self) {
        self.next_at = 0.0;
        self.applied = None;
    }

    /// Called at every frame while "PC mode" is on.
    pub fn update(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|input| input.time);
        if let Some(asking) = &self.asking {
            match asking.try_recv() {
                Ok(answer) => {
                    self.asking = None;
                    if let Some(look) = answer
                        && self.applied != Some(look)
                    {
                        self.applied = Some(look);
                        apply(ctx, look);
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.asking = None,
            }
        }
        if self.asking.is_none() && now >= self.next_at {
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            thread::spawn(move || {
                let _ = tx.send(detect());
                ctx.request_repaint();
            });
            self.asking = Some(rx);
            self.next_at = now + POLL_SECONDS;
        }
        // Wake up for the next question even if nothing else happens.
        ctx.request_repaint_after_secs(POLL_SECONDS as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_portal_reply_is_read_from_dbus_send_and_from_gdbus() {
        // Copied from a session with the portal running.
        let dbus_send = "method return time=1794558817.612682 sender=:1.56 -> \
                         destination=:1.143 serial=251 reply_serial=2\n   \
                         variant       variant          uint32 0\n";
        // 0 is "no preference": not light, which the portal has another number for.
        assert_eq!(parse_portal(dbus_send), Some(Answer::Default));
        assert_eq!(parse_portal("(<<uint32 0>>,)\n"), Some(Answer::Default));
        assert_eq!(parse_portal("(<<uint32 1>>,)\n"), Some(Answer::Dark));
        assert_eq!(
            parse_portal("   variant       variant          uint32 1\n"),
            Some(Answer::Dark)
        );
        assert_eq!(parse_portal("(<<uint32 2>>,)"), Some(Answer::Light));
        // Nothing to read, or a value that is not defined.
        assert_eq!(parse_portal(""), None);
        assert_eq!(
            parse_portal("Error org.freedesktop.DBus.Error.NoReply"),
            None
        );
        assert_eq!(parse_portal("(<<uint32 7>>,)"), None);
        assert_eq!(parse_portal("uint32"), None);
    }

    #[test]
    fn gsettings_color_schemes_and_gtk_themes_are_read() {
        assert_eq!(parse_color_scheme("'prefer-dark'\n"), Some(Answer::Dark));
        assert_eq!(parse_color_scheme("'prefer-light'\n"), Some(Answer::Light));
        assert_eq!(parse_color_scheme("'default'\n"), Some(Answer::Default));
        assert_eq!(parse_color_scheme("'sepia'\n"), None);
        assert_eq!(parse_color_scheme(""), None);
        assert_eq!(parse_gtk_theme("'Adwaita-dark'\n"), Some(Answer::Dark));
        assert_eq!(parse_gtk_theme("'Breeze-Dark'\n"), Some(Answer::Dark));
        assert_eq!(
            parse_gtk_theme("'Materia-dark-compact'\n"),
            Some(Answer::Dark)
        );
        // A name that does not say dark says nothing: the theme may well be light.
        assert_eq!(parse_gtk_theme("'Adwaita'\n"), Some(Answer::Default));
        assert_eq!(parse_gtk_theme("''\n"), None);
    }

    /// What `decide` makes of what the sources answer, and which ways of asking it used:
    /// `dbus_send` is what `dbus-send` says, the portal's other tool says `portal`.
    fn decided(
        dbus_send: Option<Answer>,
        portal: Option<Answer>,
        scheme: Option<Answer>,
        theme: Option<Answer>,
    ) -> (Option<Look>, Vec<&'static str>) {
        let mut asked = Vec::new();
        let look = decide(|ask| {
            asked.push(ask.program);
            match (ask.source, ask.program) {
                (Source::Portal, "dbus-send") => dbus_send,
                (Source::Portal, _) => portal,
                (Source::ColorScheme, _) => scheme,
                (Source::GtkTheme, _) => theme,
            }
        });
        (look, asked)
    }

    #[test]
    fn an_answer_that_says_dark_or_light_ends_the_asking() {
        use Answer::{Dark, Light};
        let (look, asked) = decided(Some(Dark), None, Some(Light), Some(Light));
        assert_eq!((look, asked), (Some(Look::Dark), vec!["dbus-send"]));
        let (look, asked) = decided(Some(Light), Some(Dark), Some(Dark), Some(Dark));
        assert_eq!((look, asked), (Some(Look::Light), vec!["dbus-send"]));
        // The second tool of the portal is for when the first could not ask.
        let (look, asked) = decided(None, Some(Dark), None, None);
        assert_eq!(
            (look, asked),
            (Some(Look::Dark), vec!["dbus-send", "gdbus"])
        );
    }

    #[test]
    fn no_preference_lets_the_theme_of_the_desktop_say_dark() {
        use Answer::{Dark, Default, Light};
        // A desktop that never set its color scheme and has a dark GTK theme: dark. (Before,
        // the portal's 0 was light and nothing else was asked.)
        let (look, asked) = decided(Some(Default), None, Some(Default), Some(Dark));
        assert_eq!(look, Some(Look::Dark));
        // The portal said it: gdbus does not say it again, the other sources are asked.
        assert_eq!(asked, ["dbus-send", "gsettings", "gsettings"]);
        // An explicit dark of a later source wins over the no preference before it...
        let (look, _) = decided(Some(Default), None, Some(Dark), Some(Light));
        assert_eq!(look, Some(Look::Dark));
        // ... and an explicit light over a dark theme that comes after it.
        let (look, _) = decided(None, None, Some(Light), Some(Dark));
        assert_eq!(look, Some(Look::Light));
        // The name of a theme that says nothing of dark is no answer for light.
        let (look, _) = decided(Some(Default), None, Some(Default), Some(Default));
        assert_eq!(look, Some(Look::Light));
    }

    #[test]
    fn what_is_known_is_the_look_and_nothing_known_is_no_look() {
        use Answer::Default;
        // A desktop that answers only through the old key.
        assert_eq!(
            decided(None, None, None, Some(Default)).0,
            Some(Look::Light)
        );
        // Not one of the ways of asking worked (no D-Bus, no gsettings): not known, and the
        // window keeps the look it has.
        let (look, asked) = decided(None, None, None, None);
        assert_eq!(look, None);
        assert_eq!(asked, ["dbus-send", "gdbus", "gsettings", "gsettings"]);
    }
}
