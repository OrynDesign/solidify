// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! What the window remembers between runs: the look (dark, light, or the same as
//! the computer), the language, how triangles become faces (the surfaces), the colour
//! of the model when the person chose one, the folder the results were last sent to, and
//! the files opened last.
//!
//! They are kept in a small plain-text file in the per-user configuration folder of
//! the system, so nothing has to be installed and the program stays portable:
//!
//! | System | File |
//! |---|---|
//! | Windows | `%APPDATA%\Solidify\settings.txt` |
//! | macOS | `~/Library/Application Support/Solidify/settings.txt` |
//! | Linux and others | `$XDG_CONFIG_HOME/solidify/settings.txt`, or `~/.config/solidify/settings.txt` |
//!
//! The file looks like this, one `key = value` per line (a `#` starts a comment, and
//! `recent` appears once per file, the most recent first):
//!
//! ```text
//! theme = dark
//! language = en
//! surfaces = shapes
//! model_colour = #3D6CF0
//! last_save_dir = C:\models\results
//! recent = C:\models\bracket.stl
//! recent = C:\models\gear.stl
//! ```
//!
//! `model_colour` is there only when the person chose a colour for the model (`#RRGGBB`,
//! one colour for both looks); without the line the model has the colour of the look, as
//! it always had. A program from before the colour does not know the key and skips the
//! line, and this one reads a file without it as no colour chosen.
//!
//! `last_save_dir` is there only after the person chose a folder for the results (the Save
//! dialog of one model, or the folder of a queue): it is where the next such dialog starts,
//! also in the next run, and nothing else (the results still go beside the model when no
//! folder is chosen). It is not checked when read: the window uses it only if it still is a
//! folder. A program that does not know the key skips the line.
//!
//! Reading and writing never fail loudly: a missing, unreadable or half-written
//! file just means the defaults (dark look, English, shapes recognised, the colour of
//! the look for the model, no recent files) for what cannot be read, and a file that
//! cannot be written is not written. Deleting the file resets everything. This module
//! has no window code, so its tests run on every platform.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::i18n::Lang;
use crate::model_colour::Rgb;

/// The name of the settings file inside the folder of [`config_dir_for`].
pub const FILE_NAME: &str = "settings.txt";
/// How many recent files are remembered.
pub const MAX_RECENT: usize = 8;

/// Which look the window has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeChoice {
    /// Always dark. This is what the window starts with when nothing is saved.
    #[default]
    Dark,
    /// Always light.
    Light,
    /// The same as the computer ("PC mode"), also when it changes while the
    /// program runs.
    System,
}

impl ThemeChoice {
    /// The word written in the settings file.
    fn key(self) -> &'static str {
        match self {
            ThemeChoice::Dark => "dark",
            ThemeChoice::Light => "light",
            ThemeChoice::System => "system",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        [ThemeChoice::Dark, ThemeChoice::Light, ThemeChoice::System]
            .into_iter()
            .find(|choice| choice.key() == key)
    }
}

/// How the triangles of a model become the faces of the CAD file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surfaces {
    /// What `Shapes` does, and then the faces that the numbers cannot tell apart are
    /// made parallel, perpendicular, coaxial and equal in radius: the converter's own
    /// way, and the default.
    #[default]
    Aligned,
    /// Flat areas become one face each, and what is a cylinder, a cone, a torus or a
    /// sphere (a hole, a boss, a rounded edge) becomes a face of its own kind, as it
    /// was fitted.
    Shapes,
    /// Neighbouring triangles in one plane become one face; cylinders stay rings
    /// of small flat faces.
    Flat,
    /// Every triangle is a face of its own.
    Triangles,
}

impl Surfaces {
    /// The choices, in the order of the menu.
    pub const ALL: [Surfaces; 4] = [
        Surfaces::Aligned,
        Surfaces::Shapes,
        Surfaces::Flat,
        Surfaces::Triangles,
    ];

    /// How the library makes the faces for this choice.
    pub fn mode(self) -> solidify_core::FaceMode {
        match self {
            Surfaces::Aligned => solidify_core::FaceMode::Aligned,
            Surfaces::Shapes => solidify_core::FaceMode::Analytic,
            Surfaces::Flat => solidify_core::FaceMode::Planar,
            Surfaces::Triangles => solidify_core::FaceMode::Triangles,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Surfaces::Aligned => "aligned",
            // Not `shapes`: that is what the version before the alignment saved as its
            // default, and it is read as the default now (see `from_key`).
            Surfaces::Shapes => "shapes-only",
            Surfaces::Flat => "flat",
            Surfaces::Triangles => "triangles",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        // `merge` and `shapes` are what earlier versions called their only way of
        // merging and then their default, and saved with it: whoever has them did not
        // ask for less than the default.
        if key == "merge" || key == "shapes" {
            return Some(Surfaces::Aligned);
        }
        Self::ALL.into_iter().find(|choice| choice.key() == key)
    }
}

/// What is remembered between runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub theme: ThemeChoice,
    pub language: Lang,
    pub surfaces: Surfaces,
    /// The colour the person chose for the model, the same in both looks; `None` is no
    /// choice, and the model has the colour of the look (the default, written nowhere).
    pub model_colour: Option<Rgb>,
    /// The folder the person last chose for the results (the Save dialog, the folder of a
    /// queue), where the next dialog about results starts; `None` is none yet. Not checked
    /// here: a folder that is gone is dealt with where it is used.
    pub last_save_dir: Option<PathBuf>,
    /// The files opened last, the most recent first (at most [`MAX_RECENT`]).
    pub recent: Vec<PathBuf>,
}

impl Settings {
    /// Reads the text of a settings file. Anything that is not understood (an
    /// unknown key, a value that does not exist, a line without `=`) is ignored and
    /// leaves the default in place.
    pub fn parse(text: &str) -> Self {
        let mut settings = Settings::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            // Paths keep their case; the other values do not care about it.
            let raw = value.trim();
            let word = raw.to_ascii_lowercase();
            match key.as_str() {
                "theme" => {
                    if let Some(theme) = ThemeChoice::from_key(&word) {
                        settings.theme = theme;
                    }
                }
                "language" => {
                    if let Some(language) = Lang::from_code(&word) {
                        settings.language = language;
                    }
                }
                "surfaces" => {
                    if let Some(surfaces) = Surfaces::from_key(&word) {
                        settings.surfaces = surfaces;
                    }
                }
                "model_colour" => {
                    // A value that is no colour leaves what is there, as the others do.
                    if let Some(colour) = Rgb::parse(raw) {
                        settings.model_colour = Some(colour);
                    }
                }
                "last_save_dir" => {
                    // Like `recent`, the case is kept; no value leaves what is there.
                    if !raw.is_empty() {
                        settings.last_save_dir = Some(PathBuf::from(raw));
                    }
                }
                "recent" => {
                    let path = PathBuf::from(raw);
                    if !raw.is_empty()
                        && settings.recent.len() < MAX_RECENT
                        && !settings.recent.contains(&path)
                    {
                        settings.recent.push(path);
                    }
                }
                _ => {}
            }
        }
        settings
    }

    /// The text of the settings file.
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "# Solidify settings. Delete this file to go back to the defaults \
             (dark look, English, shapes recognised, no recent files).\n\
             theme = {}\n\
             language = {}\n\
             surfaces = {}\n",
            self.theme.key(),
            self.language.code(),
            self.surfaces.key()
        );
        // Only a colour that was chosen: no choice leaves the file as it always was.
        if let Some(colour) = self.model_colour {
            text.push_str(&format!("model_colour = {}\n", colour.hex()));
        }
        // One path per line: a path that cannot be written that way is left out.
        let one_line = |path: &Path| {
            path.to_str()
                .filter(|p| !p.contains(['\n', '\r']))
                .map(str::to_owned)
        };
        if let Some(folder) = self.last_save_dir.as_deref().and_then(one_line) {
            text.push_str(&format!("last_save_dir = {folder}\n"));
        }
        for path in self.recent.iter().filter_map(|path| one_line(path)) {
            text.push_str(&format!("recent = {path}\n"));
        }
        text
    }

    /// Reads the settings from `path`; the defaults if it cannot be read.
    pub fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    /// Writes the settings to `path`, creating the folder if needed. If that is not
    /// possible nothing is written and nothing is said.
    pub fn save_to(&self, path: &Path) {
        if let Some(folder) = path.parent() {
            let _ = fs::create_dir_all(folder);
        }
        let _ = fs::write(path, self.to_text());
    }
}

/// Puts `path` at the top of the list of recent files (moving it up if it was
/// already there) and forgets the oldest ones beyond [`MAX_RECENT`].
pub fn remember(recent: &mut Vec<PathBuf>, path: &Path) {
    recent.retain(|known| known != path);
    recent.insert(0, path.to_path_buf());
    recent.truncate(MAX_RECENT);
}

/// `path` with the current folder put in front when it is relative, so that a model
/// given as `part.stl` on the command line is still found by the recent list when the
/// program is started again from another folder. Nothing else is changed: a link is
/// not followed, and the path itself is returned if the system cannot tell.
pub fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The systems that keep their per-user settings in different places (and that
/// reveal a file in different ways, see `reveal.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
    /// Linux and everything else.
    Other,
}

impl Os {
    /// The system the program was built for.
    pub fn current() -> Self {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Other
        }
    }
}

/// The folder where `os` keeps the settings of Solidify, given a way to read
/// environment variables (a parameter so that every system can be tested on any).
/// `None` if the variables it needs are not set.
pub fn config_dir_for(os: Os, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name: &str| {
        var(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    match os {
        Os::Windows => set("APPDATA").map(|dir| dir.join("Solidify")),
        Os::Mac => set("HOME").map(|home| {
            home.join("Library")
                .join("Application Support")
                .join("Solidify")
        }),
        Os::Other => set("XDG_CONFIG_HOME")
            // The XDG rules ignore a relative path.
            .filter(|dir| dir.is_absolute())
            .or_else(|| set("HOME").map(|home| home.join(".config")))
            .map(|dir| dir.join("solidify")),
    }
}

/// The settings file of this system and user, if its folder can be told.
pub fn path() -> Option<PathBuf> {
    config_dir_for(Os::current(), |name| std::env::var_os(name)).map(|dir| dir.join(FILE_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn folder() -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("solidify-settings-test-{}-{n}", std::process::id()))
    }

    type Env = Box<dyn Fn(&str) -> Option<OsString>>;

    fn env(pairs: &[(&str, &str)]) -> Env {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), OsString::from(v)))
            .collect();
        Box::new(move |name| map.get(name).cloned())
    }

    #[test]
    fn the_defaults_are_dark_english_aligned_shapes_and_no_recent_files() {
        let settings = Settings::default();
        assert_eq!(settings.theme, ThemeChoice::Dark);
        assert_eq!(settings.language, Lang::English);
        assert_eq!(settings.surfaces, Surfaces::Aligned);
        assert_eq!(settings.model_colour, None);
        assert_eq!(settings.last_save_dir, None);
        assert!(settings.recent.is_empty());
        assert_eq!(Settings::parse(""), settings);
    }

    #[test]
    fn every_choice_and_language_survives_a_round_trip() {
        for theme in [ThemeChoice::Dark, ThemeChoice::Light, ThemeChoice::System] {
            for surfaces in Surfaces::ALL {
                for &language in Lang::ALL {
                    for model_colour in [None, Some(BLUE)] {
                        let settings = Settings {
                            theme,
                            language,
                            surfaces,
                            model_colour,
                            last_save_dir: Some(PathBuf::from("out")),
                            recent: vec![PathBuf::from("a.stl")],
                        };
                        assert_eq!(Settings::parse(&settings.to_text()), settings);
                    }
                }
            }
        }
    }

    #[test]
    fn every_colour_survives_a_round_trip() {
        // Every value of every channel, in every place, through the text of the file.
        for byte in 0..=255u8 {
            for colour in [
                Rgb::new(byte, 0, 0),
                Rgb::new(0, byte, 0),
                Rgb::new(0, 0, byte),
                Rgb::new(byte, byte, byte),
                Rgb::new(255 - byte, byte, 128),
            ] {
                let settings = Settings {
                    model_colour: Some(colour),
                    ..Settings::default()
                };
                assert_eq!(Settings::parse(&settings.to_text()), settings, "{colour:?}");
            }
        }
    }

    /// A colour for the tests of the file.
    const BLUE: Rgb = Rgb::new(61, 108, 240);

    /// The text of a file with no colour chosen, as every version of the program that has
    /// these settings writes it, byte for byte: choosing no colour must not change the file.
    const FILE_WITHOUT_A_COLOUR: &str = "# Solidify settings. Delete this file to go back to the \
         defaults (dark look, English, shapes recognised, no recent files).\n\
         theme = dark\nlanguage = en\nsurfaces = aligned\n";

    #[test]
    fn no_colour_chosen_leaves_the_file_as_it_always_was() {
        assert_eq!(Settings::default().to_text(), FILE_WITHOUT_A_COLOUR);
        // With files and other choices, the lines are the same ones in the same order.
        let settings = Settings {
            theme: ThemeChoice::Light,
            language: Lang::Italian,
            surfaces: Surfaces::Flat,
            recent: vec![PathBuf::from("a.stl"), PathBuf::from("b.stl")],
            ..Settings::default()
        };
        let lines: Vec<String> = settings.to_text().lines().map(String::from).collect();
        assert_eq!(lines.len(), 1 + 3 + 2);
        assert!(lines[1..].iter().all(|line| !line.contains("colour")));
    }

    #[test]
    fn a_colour_chosen_is_one_more_line_and_nothing_else_changes() {
        let settings = Settings {
            model_colour: Some(BLUE),
            ..Settings::default()
        };
        // The line is `#RRGGBB` in capitals, after the surfaces.
        assert_eq!(
            settings.to_text(),
            format!("{FILE_WITHOUT_A_COLOUR}model_colour = #3D6CF0\n")
        );
        // The older program, which skips a key it does not know, reads the same file
        // as before: take the line out and what is left is the file without a colour.
        let with_files = Settings {
            recent: vec![PathBuf::from("a.stl")],
            model_colour: Some(BLUE),
            ..Settings::default()
        };
        let without_the_line: String = with_files
            .to_text()
            .lines()
            .filter(|line| !line.starts_with("model_colour"))
            .map(|line| format!("{line}\n"))
            .collect();
        let without_the_colour = Settings {
            model_colour: None,
            ..with_files.clone()
        };
        assert_eq!(without_the_line, without_the_colour.to_text());
        // And a person's `recent` lines still come after it.
        assert!(with_files.to_text().ends_with("recent = a.stl\n"));
    }

    #[test]
    fn the_colour_is_read_in_every_way_a_person_may_write_it() {
        for line in [
            "model_colour = #3D6CF0",
            "model_colour=#3D6CF0",
            "model_colour = #3d6cf0",
            "model_colour = 3D6CF0",
            "  Model_Colour =   #3d6CF0  ",
            "MODEL_COLOUR = #3D6CF0\r",
        ] {
            assert_eq!(
                Settings::parse(&format!("{line}\n")).model_colour,
                Some(BLUE),
                "{line:?}"
            );
        }
        assert_eq!(
            Settings::parse("model_colour = #F80\n").model_colour,
            Some(Rgb::new(255, 136, 0))
        );
        // Between other lines, in the middle of a file of the older kind.
        let text = "theme = light\nmodel_colour = #000000\nlanguage = de\n";
        let parsed = Settings::parse(text);
        assert_eq!(parsed.model_colour, Some(Rgb::new(0, 0, 0)));
        assert_eq!(parsed.theme, ThemeChoice::Light);
        assert_eq!(parsed.language, Lang::German);
    }

    #[test]
    fn a_value_that_is_no_colour_leaves_the_default_or_the_earlier_colour() {
        for value in [
            "",
            "red",
            "#12",
            "#12345",
            "#1234567",
            "#12345678",
            "#GG0000",
            "0x3D6CF0",
            "##3D6CF0",
            "rgb(1, 2, 3)",
            "#3D6CF0 # comment",
            "#３D6CF0",
            "\u{0}",
        ] {
            let line = format!("model_colour = {value}\n");
            assert_eq!(Settings::parse(&line).model_colour, None, "{value:?}");
            // An earlier line with a good colour stays when a later one is wrong.
            let text = format!("model_colour = #3D6CF0\n{line}");
            assert_eq!(Settings::parse(&text).model_colour, Some(BLUE), "{value:?}");
        }
        // A key without a value, or only a value, is no colour and no trouble.
        for text in [
            "model_colour\n",
            "model_colour =\n",
            "= #3D6CF0\n",
            "colour = #3D6CF0\n",
        ] {
            assert_eq!(Settings::parse(text), Settings::default(), "{text:?}");
        }
        // As with the other keys, the last good line wins.
        let text = "model_colour = #111111\nmodel_colour = #222222\n";
        assert_eq!(
            Settings::parse(text).model_colour,
            Some(Rgb::new(0x22, 0x22, 0x22))
        );
    }

    #[test]
    fn a_file_of_the_older_kind_has_no_colour_and_all_the_rest() {
        let old = "# Solidify settings. Delete this file to go back to the defaults \
                   (dark look, English, shapes recognised, no recent files).\n\
                   theme = system\nlanguage = ja\nsurfaces = triangles\nrecent = x.stl\n";
        let parsed = Settings::parse(old);
        assert_eq!(parsed.model_colour, None);
        assert_eq!(parsed.last_save_dir, None);
        assert_eq!(parsed.theme, ThemeChoice::System);
        assert_eq!(parsed.language, Lang::Japanese);
        assert_eq!(parsed.surfaces, Surfaces::Triangles);
        assert_eq!(parsed.recent, [PathBuf::from("x.stl")]);
    }

    #[test]
    fn resetting_the_settings_forgets_the_colour() {
        // `Reset settings...` puts `Settings::default()` in place and saves it: the file
        // is then the one of no choice, and the colour is gone from it.
        let chosen = Settings {
            model_colour: Some(BLUE),
            ..Settings::default()
        };
        assert_ne!(chosen, Settings::default());
        let dir = folder();
        let path = dir.join(FILE_NAME);
        chosen.save_to(&path);
        assert_eq!(Settings::load_from(&path).model_colour, Some(BLUE));
        Settings::default().save_to(&path);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            FILE_WITHOUT_A_COLOUR
        );
        assert_eq!(Settings::load_from(&path).model_colour, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_last_folder_is_one_more_line_after_the_colour_and_before_the_files() {
        // None: the file is what it always was, byte for byte.
        let with_files = Settings {
            model_colour: Some(BLUE),
            recent: vec![PathBuf::from("a.stl")],
            ..Settings::default()
        };
        let chosen = Settings {
            last_save_dir: Some(PathBuf::from("/Out/Results")),
            ..with_files.clone()
        };
        let lines: Vec<String> = chosen.to_text().lines().map(String::from).collect();
        assert_eq!(
            lines[lines.len() - 3..],
            [
                "model_colour = #3D6CF0",
                "last_save_dir = /Out/Results",
                "recent = a.stl"
            ]
        );
        // The older program skips the line: without it the file is the one of no folder.
        let without_the_line: String = chosen
            .to_text()
            .lines()
            .filter(|line| !line.starts_with("last_save_dir"))
            .map(|line| format!("{line}\n"))
            .collect();
        assert_eq!(without_the_line, with_files.to_text());
        // And the file with the line is read back whole.
        assert_eq!(Settings::parse(&chosen.to_text()), chosen);
    }

    #[test]
    fn the_last_folder_keeps_its_case_and_is_read_in_every_way_it_may_be_written() {
        let wanted = Some(PathBuf::from("C:\\Models\\Out = 1"));
        for line in [
            "last_save_dir = C:\\Models\\Out = 1",
            "last_save_dir=C:\\Models\\Out = 1",
            "  LAST_SAVE_DIR =   C:\\Models\\Out = 1  ",
            "Last_Save_Dir = C:\\Models\\Out = 1\r",
        ] {
            assert_eq!(
                Settings::parse(&format!("{line}\n")).last_save_dir,
                wanted,
                "{line:?}"
            );
        }
        // No value, or a key that only looks like it: no folder. A later empty line does not
        // take away an earlier good one, and the last good line wins.
        for text in ["last_save_dir =\n", "last_save_dir\n", "save_dir = /x\n"] {
            assert_eq!(Settings::parse(text), Settings::default(), "{text:?}");
        }
        let text = "last_save_dir = /a\nlast_save_dir =\n";
        assert_eq!(
            Settings::parse(text).last_save_dir,
            Some(PathBuf::from("/a"))
        );
        let text = "last_save_dir = /a\nlast_save_dir = /b\n";
        assert_eq!(
            Settings::parse(text).last_save_dir,
            Some(PathBuf::from("/b"))
        );
    }

    #[test]
    fn a_folder_that_is_gone_is_read_all_the_same() {
        // The file does not check the folder: the window does, when it uses it.
        let text = "last_save_dir = /this/folder/does/not/exist\n";
        assert_eq!(
            Settings::parse(text).last_save_dir,
            Some(PathBuf::from("/this/folder/does/not/exist"))
        );
    }

    #[test]
    fn a_folder_that_cannot_be_one_line_is_left_out_of_the_file() {
        let settings = Settings {
            last_save_dir: Some(PathBuf::from("two\nlines")),
            ..Settings::default()
        };
        assert_eq!(settings.to_text(), FILE_WITHOUT_A_COLOUR);
    }

    #[test]
    fn resetting_the_settings_forgets_the_last_folder() {
        let chosen = Settings {
            last_save_dir: Some(PathBuf::from("results")),
            ..Settings::default()
        };
        let dir = folder();
        let path = dir.join(FILE_NAME);
        chosen.save_to(&path);
        assert_eq!(
            Settings::load_from(&path).last_save_dir,
            Some(PathBuf::from("results"))
        );
        Settings::default().save_to(&path);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            FILE_WITHOUT_A_COLOUR
        );
        assert_eq!(Settings::load_from(&path).last_save_dir, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_cannot_be_understood_is_ignored() {
        let text = "# a comment\n\nthe wrong line\n\
                    theme = purple\nTHEME = Light\ncolour = red\n\
                    language = xx\n  Language =  IT  \nsurfaces = lumpy\n";
        let parsed = Settings::parse(text);
        assert_eq!(parsed.theme, ThemeChoice::Light);
        assert_eq!(parsed.language, Lang::Italian);
        assert_eq!(parsed.surfaces, Surfaces::Aligned);

        // A wrong value leaves the other setting alone and the default for itself.
        let parsed = Settings::parse("theme = nonsense\nlanguage = de\nsurfaces = TRIANGLES\n");
        assert_eq!(parsed.theme, ThemeChoice::Dark);
        assert_eq!(parsed.language, Lang::German);
        assert_eq!(parsed.surfaces, Surfaces::Triangles);
        // `merge` and `shapes`, saved by earlier versions as their default, are the
        // default now; recognising shapes without aligning them has a word of its own.
        for old in ["merge", "shapes"] {
            assert_eq!(
                Settings::parse(&format!("surfaces = {old}\n")).surfaces,
                Surfaces::Aligned,
                "{old}"
            );
        }
        assert_eq!(
            Settings::parse("surfaces = shapes-only\n").surfaces,
            Surfaces::Shapes
        );
        assert_eq!(
            Settings::parse("surfaces = flat\n").surfaces,
            Surfaces::Flat
        );
        // Binary rubbish does not panic.
        assert_eq!(
            Settings::parse("\u{0}\u{1}=\u{2}\n=\n=="),
            Settings::default()
        );
    }

    #[test]
    fn recent_files_keep_their_case_their_order_and_their_limit() {
        let text = "recent = C:\\Models\\Bracket One.STL\n\
                    recent =\n\
                    recent = /tmp/a=b.stl\n\
                    recent = C:\\Models\\Bracket One.STL\n\
                    RECENT = ünï.stl\n";
        let parsed = Settings::parse(text);
        assert_eq!(
            parsed.recent,
            [
                PathBuf::from("C:\\Models\\Bracket One.STL"),
                PathBuf::from("/tmp/a=b.stl"),
                PathBuf::from("ünï.stl"),
            ]
        );
        // No more than the limit are read.
        let many: String = (0..20).map(|i| format!("recent = f{i}.stl\n")).collect();
        let parsed = Settings::parse(&many);
        assert_eq!(parsed.recent.len(), MAX_RECENT);
        assert_eq!(parsed.recent[0], PathBuf::from("f0.stl"));
    }

    #[test]
    fn remembering_a_file_moves_it_to_the_top_and_forgets_the_oldest() {
        let mut settings = Settings::default();
        for i in 0..12 {
            remember(&mut settings.recent, Path::new(&format!("f{i}.stl")));
        }
        assert_eq!(settings.recent.len(), MAX_RECENT);
        assert_eq!(settings.recent[0], PathBuf::from("f11.stl"));
        assert_eq!(settings.recent[MAX_RECENT - 1], PathBuf::from("f4.stl"));
        remember(&mut settings.recent, Path::new("f6.stl"));
        assert_eq!(settings.recent[0], PathBuf::from("f6.stl"));
        assert_eq!(settings.recent.len(), MAX_RECENT);
        assert_eq!(
            settings
                .recent
                .iter()
                .filter(|p| **p == Path::new("f6.stl"))
                .count(),
            1
        );
    }

    #[test]
    fn a_path_that_cannot_be_one_line_is_left_out_of_the_file() {
        let settings = Settings {
            recent: vec![PathBuf::from("two\nlines.stl"), PathBuf::from("fine.stl")],
            ..Settings::default()
        };
        let text = settings.to_text();
        assert!(text.contains("recent = fine.stl"));
        assert!(!text.contains("two"));
    }

    #[test]
    fn the_folder_of_each_system() {
        let windows = env(&[("APPDATA", r"C:\Users\me\AppData\Roaming"), ("HOME", "/h")]);
        assert_eq!(
            config_dir_for(Os::Windows, &windows),
            Some(PathBuf::from(r"C:\Users\me\AppData\Roaming").join("Solidify"))
        );
        let mac = env(&[("HOME", "/Users/me")]);
        assert_eq!(
            config_dir_for(Os::Mac, &mac),
            Some(PathBuf::from(
                "/Users/me/Library/Application Support/Solidify"
            ))
        );
        let linux = env(&[("HOME", "/home/me")]);
        assert_eq!(
            config_dir_for(Os::Other, &linux),
            Some(PathBuf::from("/home/me/.config/solidify"))
        );
    }

    #[test]
    fn xdg_config_home_wins_on_linux_unless_it_is_empty_or_relative() {
        let both = |xdg: &str| env(&[("XDG_CONFIG_HOME", xdg), ("HOME", "/home/me")]);
        let abs = if cfg!(windows) { r"C:\conf" } else { "/conf" };
        assert_eq!(
            config_dir_for(Os::Other, both(abs)),
            Some(PathBuf::from(abs).join("solidify"))
        );
        for ignored in ["", "relative/dir"] {
            assert_eq!(
                config_dir_for(Os::Other, both(ignored)),
                Some(PathBuf::from("/home/me/.config/solidify"))
            );
        }
    }

    #[test]
    fn no_variable_means_no_folder() {
        let nothing = env(&[]);
        for os in [Os::Windows, Os::Mac, Os::Other] {
            assert_eq!(config_dir_for(os, &nothing), None);
        }
        let empty = env(&[("APPDATA", ""), ("HOME", "")]);
        for os in [Os::Windows, Os::Mac, Os::Other] {
            assert_eq!(config_dir_for(os, &empty), None);
        }
    }

    #[test]
    fn saving_creates_the_folder_and_loading_reads_it_back() {
        let dir = folder();
        let path = dir.join("deeper").join(FILE_NAME);
        let settings = Settings {
            theme: ThemeChoice::System,
            language: Lang::Japanese,
            surfaces: Surfaces::Triangles,
            model_colour: Some(BLUE),
            last_save_dir: Some(PathBuf::from("results")),
            recent: vec![PathBuf::from("one.stl"), PathBuf::from("two.stl")],
        };
        settings.save_to(&path);
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.contains("theme = system"));
        assert!(written.contains("model_colour = #3D6CF0"));
        assert!(written.contains("last_save_dir = results"));
        assert!(written.contains("recent = one.stl"));
        assert_eq!(Settings::load_from(&path), settings);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_or_unreadable_or_unwritable_file_is_silently_the_defaults() {
        let dir = folder();
        // Missing.
        assert_eq!(
            Settings::load_from(&dir.join(FILE_NAME)),
            Settings::default()
        );
        // A folder where the file should be: reading fails, so do the defaults.
        std::fs::create_dir_all(dir.join(FILE_NAME)).unwrap();
        assert_eq!(
            Settings::load_from(&dir.join(FILE_NAME)),
            Settings::default()
        );
        // A file where the folder should be: writing fails and says nothing.
        let blocker = dir.join("blocker");
        std::fs::write(&blocker, "x").unwrap();
        Settings::default().save_to(&blocker.join(FILE_NAME));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
