//! The look of the desktop (dark or light) on Linux and the BSDs, for "PC mode".
//!
//! Windows and macOS tell `winit` the system theme and say when it changes. On X11
//! `winit` knows nothing of it, and on Wayland it only knows what the program set
//! itself, so the window would stay dark. The desktops do keep the answer in a
//! place that every toolkit reads, the freedesktop `Settings` portal
//! (`org.freedesktop.appearance`, `color-scheme`: 0 no preference, 1 dark, 2
//! light), which GNOME and KDE fill in. It is a D-Bus call, and the program has no
//! D-Bus library; it asks the tools that every desktop has instead, one after the
//! other, until one answers:
//!
//! 1. `dbus-send` (package `dbus`) calls the portal;
//! 2. `gdbus` (GLib) calls the portal;
//! 3. `gsettings get org.gnome.desktop.interface color-scheme` (GNOME 42 and later
//!    without a portal, and the desktops that follow its settings);
//! 4. `gsettings get org.gnome.desktop.interface gtk-theme`: a name with "dark" in
//!    it (older GTK desktops).
//!
//! The commands are slow (milliseconds, but a process each) and so the window asks
//! on a thread of its own and again every few seconds while "PC mode" is on. The
//! parsers of their output are plain functions, tested on every system with output
//! copied from a real session.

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

/// How often the window asks again, in seconds.
pub const POLL_SECONDS: f64 = 3.0;

/// The answer of the portal, as `dbus-send --print-reply` or `gdbus call` print it:
/// `variant variant uint32 1` and `(<<uint32 1>>,)`.
pub fn parse_portal(reply: &str) -> Option<Look> {
    let after = reply.split("uint32").nth(1)?.trim_start();
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    match digits.parse::<u32>().ok()? {
        1 => Some(Look::Dark),
        // 0 is "no preference": the usual look of an application is light.
        0 | 2 => Some(Look::Light),
        _ => None,
    }
}

/// `gsettings get org.gnome.desktop.interface color-scheme`: `'prefer-dark'`,
/// `'prefer-light'` or `'default'`.
pub fn parse_color_scheme(text: &str) -> Option<Look> {
    match text.trim().trim_matches('\'') {
        "prefer-dark" => Some(Look::Dark),
        "prefer-light" | "default" => Some(Look::Light),
        _ => None,
    }
}

/// `gsettings get org.gnome.desktop.interface gtk-theme`: `'Adwaita-dark'`,
/// `'Yaru'`.
pub fn parse_gtk_theme(text: &str) -> Option<Look> {
    let name = text.trim().trim_matches('\'');
    if name.is_empty() {
        None
    } else if name.to_ascii_lowercase().contains("dark") {
        Some(Look::Dark)
    } else {
        Some(Look::Light)
    }
}

/// A way to ask: the program, its arguments, and the reader of its output.
struct Ask {
    program: &'static str,
    args: &'static [&'static str],
    parse: fn(&str) -> Option<Look>,
}

const ASKS: [Ask; 4] = [
    Ask {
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
        program: "gsettings",
        args: &["get", "org.gnome.desktop.interface", "color-scheme"],
        parse: parse_color_scheme,
    },
    Ask {
        program: "gsettings",
        args: &["get", "org.gnome.desktop.interface", "gtk-theme"],
        parse: parse_gtk_theme,
    },
];

/// Asks the desktop; `None` if no way of asking worked.
pub fn detect() -> Option<Look> {
    ASKS.iter().find_map(|ask| {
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
        assert_eq!(parse_portal(dbus_send), Some(Look::Light));
        assert_eq!(parse_portal("(<<uint32 0>>,)\n"), Some(Look::Light));
        assert_eq!(parse_portal("(<<uint32 1>>,)\n"), Some(Look::Dark));
        assert_eq!(
            parse_portal("   variant       variant          uint32 1\n"),
            Some(Look::Dark)
        );
        assert_eq!(parse_portal("(<<uint32 2>>,)"), Some(Look::Light));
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
        assert_eq!(parse_color_scheme("'prefer-dark'\n"), Some(Look::Dark));
        assert_eq!(parse_color_scheme("'prefer-light'\n"), Some(Look::Light));
        assert_eq!(parse_color_scheme("'default'\n"), Some(Look::Light));
        assert_eq!(parse_color_scheme("'sepia'\n"), None);
        assert_eq!(parse_color_scheme(""), None);
        assert_eq!(parse_gtk_theme("'Adwaita-dark'\n"), Some(Look::Dark));
        assert_eq!(parse_gtk_theme("'Breeze-Dark'\n"), Some(Look::Dark));
        assert_eq!(parse_gtk_theme("'Adwaita'\n"), Some(Look::Light));
        assert_eq!(parse_gtk_theme("''\n"), None);
    }
}
