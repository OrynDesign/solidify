// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Showing a file in the file manager of the system ("Show in folder"), with
//! nothing but the standard library.
//!
//! | System | Command |
//! |---|---|
//! | Windows | `explorer /select,"<file>"` (the folder opens with the file selected) |
//! | macOS | `open -R <file>` (Finder shows the file) |
//! | Linux and others | first `dbus-send` calls `org.freedesktop.FileManager1.ShowItems` (Nautilus, Dolphin, Nemo, Thunar and others open the folder with the file selected); if that fails, `xdg-open <folder of the file>` (the folder opens) |
//!
//! The commands of each system are built as plain data by [`commands_for`], so that
//! the three can be tested on any machine. The Windows one has only been seen to
//! be well formed here; the macOS and Linux ones were written from the manuals of
//! `open`, `xdg-open` and the FileManager1 specification, and have never been run
//! with a file manager (`dbus-send` was seen to report a missing service with a
//! failing exit status, which is what makes the fallback work).

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use crate::i18n::Msg;
use crate::settings::Os;

/// The text of the menu entry that calls [`reveal`] on `os`: a Mac calls it "Reveal in
/// Finder" (in each language, what macOS itself says), the others "Show in folder".
pub fn menu_label(os: Os) -> Msg {
    match os {
        Os::Mac => Msg::MenuRevealInFinder,
        Os::Windows | Os::Other => Msg::MenuShowInFolder,
    }
}

/// A command to run, as data.
#[derive(Debug, PartialEq, Eq)]
pub struct RevealCommand {
    pub program: &'static str,
    pub args: Vec<OsString>,
    /// An argument that has to reach the program exactly as written, quotes
    /// included (Windows: `explorer` does not understand the usual quoting of a
    /// whole `/select,<path>` argument that has a space in it).
    pub raw: Option<String>,
}

/// The commands that show `path` in the file manager of `os`, in the order to try
/// them: each one is tried only if the one before it failed.
pub fn commands_for(os: Os, path: &Path) -> Vec<RevealCommand> {
    match os {
        Os::Windows => vec![RevealCommand {
            program: "explorer",
            args: Vec::new(),
            // Explorer selects nothing (and opens the Documents folder) when the path
            // has a forward slash, as one typed on a command line may have.
            raw: Some(format!(
                "/select,\"{}\"",
                path.display().to_string().replace('/', "\\")
            )),
        }],
        Os::Mac => vec![RevealCommand {
            program: "open",
            args: vec![OsString::from("-R"), path.as_os_str().to_owned()],
            raw: None,
        }],
        Os::Other => {
            // The folder that holds the file; a path with no folder part is here.
            let folder = match path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent,
                _ => Path::new("."),
            };
            let select = RevealCommand {
                program: "dbus-send",
                args: [
                    "--session".to_string(),
                    "--print-reply".to_string(),
                    "--reply-timeout=5000".to_string(),
                    "--dest=org.freedesktop.FileManager1".to_string(),
                    "--type=method_call".to_string(),
                    "/org/freedesktop/FileManager1".to_string(),
                    "org.freedesktop.FileManager1.ShowItems".to_string(),
                    format!("array:string:{}", file_uri(path)),
                    "string:".to_string(),
                ]
                .into_iter()
                .map(OsString::from)
                .collect(),
                raw: None,
            };
            let open = RevealCommand {
                program: "xdg-open",
                args: vec![folder.as_os_str().to_owned()],
                raw: None,
            };
            vec![select, open]
        }
    }
}

/// `path` as a `file://` URI, percent-encoded (an absolute path: a relative one is
/// taken from the current folder). Everything but letters, digits and `-._~/` is
/// written as `%XX`, which also keeps a comma from ending an element of the array
/// of `dbus-send`.
pub fn file_uri(path: &Path) -> String {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut uri = String::from("file://");
    for &byte in absolute.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// Runs `spec` to its end; whether it started and succeeded.
fn run(spec: &RevealCommand) -> bool {
    let mut command = Command::new(spec.program);
    command.args(&spec.args);
    #[cfg(windows)]
    if let Some(raw) = &spec.raw {
        use std::os::windows::process::CommandExt as _;
        command.raw_arg(raw);
    }
    command
        .spawn()
        .ok()
        .and_then(|mut child| child.wait().ok())
        .is_some_and(|status| status.success())
}

/// Shows `path` in the file manager. The commands run on a thread of their own, so
/// the window never waits for them and they do not stay zombies; where there are
/// two (Linux), the second runs only if the first did not start or failed. Returns
/// whether there was anything to run (not whether it worked: `explorer` reports
/// failure even when it did).
pub fn reveal(path: &Path) -> bool {
    let commands = commands_for(Os::current(), path);
    if commands.is_empty() {
        return false;
    }
    std::thread::spawn(move || {
        for spec in &commands {
            if run(spec) {
                break;
            }
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_selects_the_file_and_quotes_it_as_a_whole() {
        let commands = commands_for(Os::Windows, Path::new(r"C:\My Models\part.step"));
        assert_eq!(commands.len(), 1);
        let command = &commands[0];
        assert_eq!(command.program, "explorer");
        assert!(command.args.is_empty());
        assert_eq!(
            command.raw.as_deref(),
            Some(r#"/select,"C:\My Models\part.step""#)
        );
    }

    #[test]
    fn windows_gets_backslashes_because_explorer_ignores_a_path_with_forward_slashes() {
        // A model given on the command line as `C:/Models/part.stl` gives such a path.
        let commands = commands_for(Os::Windows, Path::new("C:/My Models/sub/part.step"));
        assert_eq!(
            commands[0].raw.as_deref(),
            Some(r#"/select,"C:\My Models\sub\part.step""#)
        );
        let commands = commands_for(Os::Windows, Path::new("//server/share/part.step"));
        assert_eq!(
            commands[0].raw.as_deref(),
            Some(r#"/select,"\\server\share\part.step""#)
        );
    }

    #[test]
    fn macos_reveals_the_file_in_finder() {
        let commands = commands_for(Os::Mac, Path::new("/Users/me/My Models/part.step"));
        assert_eq!(commands.len(), 1);
        let command = &commands[0];
        assert_eq!(command.program, "open");
        assert_eq!(
            command.args,
            [
                OsString::from("-R"),
                OsString::from("/Users/me/My Models/part.step")
            ]
        );
        assert_eq!(command.raw, None);
    }

    #[test]
    fn linux_selects_the_file_through_the_file_manager_and_else_opens_its_folder() {
        let commands = commands_for(Os::Other, Path::new("/home/me/my models/part.step"));
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].program, "dbus-send");
        let args: Vec<String> = commands[0]
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args[0], "--session");
        assert!(args.contains(&"--print-reply".to_string()), "{args:?}");
        assert!(args.contains(&"--dest=org.freedesktop.FileManager1".to_string()));
        assert!(args.contains(&"org.freedesktop.FileManager1.ShowItems".to_string()));
        assert!(args.iter().any(|a| a.starts_with("array:string:file://")));
        // The second one opens the folder that holds the file.
        assert_eq!(commands[1].program, "xdg-open");
        assert_eq!(commands[1].args, [OsString::from("/home/me/my models")]);
        // A bare file name is in the current folder.
        let commands = commands_for(Os::Other, Path::new("part.step"));
        assert_eq!(commands[1].args, [OsString::from(".")]);
    }

    #[test]
    fn a_mac_calls_the_entry_reveal_in_finder_in_every_language_and_the_others_do_not() {
        assert_eq!(menu_label(Os::Mac), Msg::MenuRevealInFinder);
        assert_eq!(menu_label(Os::Windows), Msg::MenuShowInFolder);
        assert_eq!(menu_label(Os::Other), Msg::MenuShowInFolder);
        use crate::i18n::Lang;
        for &lang in Lang::ALL {
            let mac = lang.t(Msg::MenuRevealInFinder);
            // Finder is "Finder" everywhere but in Chinese, where macOS calls it 访达.
            assert!(
                mac.contains("Finder") || mac.contains('访'),
                "{lang:?}: {mac}"
            );
            assert_ne!(mac, lang.t(Msg::MenuShowInFolder), "{lang:?}");
        }
    }

    // Absolute paths look different on Windows, where the tests also run.
    #[cfg(unix)]
    #[test]
    fn the_file_manager_is_told_the_uri_of_the_file() {
        let commands = commands_for(Os::Other, Path::new("/home/me/my models/part.step"));
        let args: Vec<_> = commands[0].args.iter().collect();
        assert!(args.contains(&&OsString::from(
            "array:string:file:///home/me/my%20models/part.step"
        )));
    }

    #[cfg(unix)]
    #[test]
    fn a_file_uri_is_percent_encoded_so_that_nothing_breaks_the_array_of_dbus_send() {
        assert_eq!(file_uri(Path::new("/a/b.step")), "file:///a/b.step");
        assert_eq!(
            file_uri(Path::new("/m/a b,c:d%e.step")),
            "file:///m/a%20b%2Cc%3Ad%25e.step"
        );
        // Letters beyond ASCII become the bytes of their UTF-8.
        assert_eq!(
            file_uri(Path::new("/m/\u{e9}.step")),
            "file:///m/%C3%A9.step"
        );
    }
}
