//! Showing a file in the file manager of the system ("Show in folder"), with
//! nothing but the standard library.
//!
//! | System | Command |
//! |---|---|
//! | Windows | `explorer /select,"<file>"` (the folder opens with the file selected) |
//! | macOS | `open -R <file>` (Finder shows the file) |
//! | Linux and others | `xdg-open <folder of the file>` (the folder opens; there is no standard way to select a file) |
//!
//! The command of each system is built as plain data by [`command_for`], so that
//! the three can be tested on any machine. The Windows one has only been seen to
//! be well formed here; the macOS and Linux ones were written from the manuals of
//! `open` and `xdg-open` and have never been run.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use crate::settings::Os;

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

/// The command that shows `path` in the file manager of `os`.
pub fn command_for(os: Os, path: &Path) -> RevealCommand {
    match os {
        Os::Windows => RevealCommand {
            program: "explorer",
            args: Vec::new(),
            raw: Some(format!("/select,\"{}\"", path.display())),
        },
        Os::Mac => RevealCommand {
            program: "open",
            args: vec![OsString::from("-R"), path.as_os_str().to_owned()],
            raw: None,
        },
        Os::Other => {
            // The folder that holds the file; a path with no folder part is here.
            let folder = match path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent,
                _ => Path::new("."),
            };
            RevealCommand {
                program: "xdg-open",
                args: vec![folder.as_os_str().to_owned()],
                raw: None,
            }
        }
    }
}

/// Shows `path` in the file manager. Returns whether the command could be started
/// (not whether it did what it should: `explorer` reports failure even when it
/// worked).
pub fn reveal(path: &Path) -> bool {
    let spec = command_for(Os::current(), path);
    let mut command = Command::new(spec.program);
    command.args(&spec.args);
    #[cfg(windows)]
    if let Some(raw) = &spec.raw {
        use std::os::windows::process::CommandExt as _;
        command.raw_arg(raw);
    }
    match command.spawn() {
        Ok(mut child) => {
            // Wait for it in the background so that it does not stay a zombie.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_selects_the_file_and_quotes_it_as_a_whole() {
        let command = command_for(Os::Windows, Path::new(r"C:\My Models\part.step"));
        assert_eq!(command.program, "explorer");
        assert!(command.args.is_empty());
        assert_eq!(
            command.raw.as_deref(),
            Some(r#"/select,"C:\My Models\part.step""#)
        );
    }

    #[test]
    fn macos_reveals_the_file_in_finder() {
        let command = command_for(Os::Mac, Path::new("/Users/me/My Models/part.step"));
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
    fn linux_opens_the_folder_of_the_file() {
        let command = command_for(Os::Other, Path::new("/home/me/models/part.step"));
        assert_eq!(command.program, "xdg-open");
        assert_eq!(command.args, [OsString::from("/home/me/models")]);
        // A bare file name is in the current folder.
        let command = command_for(Os::Other, Path::new("part.step"));
        assert_eq!(command.args, [OsString::from(".")]);
    }
}
