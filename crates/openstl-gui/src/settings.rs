//! What the window remembers between runs: the look (dark, light, or the same as
//! the computer), the language, how triangles become faces (the surfaces) and the
//! files opened last.
//!
//! They are kept in a small plain-text file in the per-user configuration folder of
//! the system, so nothing has to be installed and the program stays portable:
//!
//! | System | File |
//! |---|---|
//! | Windows | `%APPDATA%\openSTL\settings.txt` |
//! | macOS | `~/Library/Application Support/openSTL/settings.txt` |
//! | Linux and others | `$XDG_CONFIG_HOME/openstl/settings.txt`, or `~/.config/openstl/settings.txt` |
//!
//! The file looks like this, one `key = value` per line (a `#` starts a comment, and
//! `recent` appears once per file, the most recent first):
//!
//! ```text
//! theme = dark
//! language = en
//! surfaces = shapes
//! recent = C:\models\bracket.stl
//! recent = C:\models\gear.stl
//! ```
//!
//! Reading and writing never fail loudly: a missing, unreadable or half-written
//! file just means the defaults (dark look, English, shapes recognised, no recent
//! files) for what cannot be read, and a file that cannot be written is not
//! written. Deleting the file resets everything. This module has no window code, so
//! its tests run on every platform.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::i18n::Lang;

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
    pub fn mode(self) -> openstl_core::FaceMode {
        match self {
            Surfaces::Aligned => openstl_core::FaceMode::Aligned,
            Surfaces::Shapes => openstl_core::FaceMode::Analytic,
            Surfaces::Flat => openstl_core::FaceMode::Planar,
            Surfaces::Triangles => openstl_core::FaceMode::Triangles,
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
            "# openSTL settings. Delete this file to go back to the defaults \
             (dark look, English, shapes recognised, no recent files).\n\
             theme = {}\n\
             language = {}\n\
             surfaces = {}\n",
            self.theme.key(),
            self.language.code(),
            self.surfaces.key()
        );
        for path in &self.recent {
            // One path per line: a path that cannot be written that way is left out.
            if let Some(path) = path.to_str().filter(|p| !p.contains(['\n', '\r'])) {
                text.push_str(&format!("recent = {path}\n"));
            }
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

/// The folder where `os` keeps the settings of openSTL, given a way to read
/// environment variables (a parameter so that every system can be tested on any).
/// `None` if the variables it needs are not set.
pub fn config_dir_for(os: Os, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let set = |name: &str| {
        var(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    match os {
        Os::Windows => set("APPDATA").map(|dir| dir.join("openSTL")),
        Os::Mac => set("HOME").map(|home| {
            home.join("Library")
                .join("Application Support")
                .join("openSTL")
        }),
        Os::Other => set("XDG_CONFIG_HOME")
            // The XDG rules ignore a relative path.
            .filter(|dir| dir.is_absolute())
            .or_else(|| set("HOME").map(|home| home.join(".config")))
            .map(|dir| dir.join("openstl")),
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
        std::env::temp_dir().join(format!("openstl-settings-test-{}-{n}", std::process::id()))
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
        assert!(settings.recent.is_empty());
        assert_eq!(Settings::parse(""), settings);
    }

    #[test]
    fn every_choice_and_language_survives_a_round_trip() {
        for theme in [ThemeChoice::Dark, ThemeChoice::Light, ThemeChoice::System] {
            for surfaces in Surfaces::ALL {
                for &language in Lang::ALL {
                    let settings = Settings {
                        theme,
                        language,
                        surfaces,
                        recent: vec![PathBuf::from("a.stl")],
                    };
                    assert_eq!(Settings::parse(&settings.to_text()), settings);
                }
            }
        }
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
            Some(PathBuf::from(r"C:\Users\me\AppData\Roaming").join("openSTL"))
        );
        let mac = env(&[("HOME", "/Users/me")]);
        assert_eq!(
            config_dir_for(Os::Mac, &mac),
            Some(PathBuf::from(
                "/Users/me/Library/Application Support/openSTL"
            ))
        );
        let linux = env(&[("HOME", "/home/me")]);
        assert_eq!(
            config_dir_for(Os::Other, &linux),
            Some(PathBuf::from("/home/me/.config/openstl"))
        );
    }

    #[test]
    fn xdg_config_home_wins_on_linux_unless_it_is_empty_or_relative() {
        let both = |xdg: &str| env(&[("XDG_CONFIG_HOME", xdg), ("HOME", "/home/me")]);
        let abs = if cfg!(windows) { r"C:\conf" } else { "/conf" };
        assert_eq!(
            config_dir_for(Os::Other, both(abs)),
            Some(PathBuf::from(abs).join("openstl"))
        );
        for ignored in ["", "relative/dir"] {
            assert_eq!(
                config_dir_for(Os::Other, both(ignored)),
                Some(PathBuf::from("/home/me/.config/openstl"))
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
            recent: vec![PathBuf::from("one.stl"), PathBuf::from("two.stl")],
        };
        settings.save_to(&path);
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.contains("theme = system"));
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
