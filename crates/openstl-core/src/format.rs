//! File formats known to openSTL.
//!
//! The two enums mirror the "input format" and "output format" selectors of the
//! GUI and the options of the command line. New formats are added as variants.

use std::fmt;
use std::path::{Path, PathBuf};

/// A file size for people: `1023 bytes`, `1.5 KB`, `5.0 MB`, `3.0 GB`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["bytes", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} bytes")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Formats that can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputFormat {
    /// STL triangle mesh (binary or ASCII).
    Stl,
}

impl InputFormat {
    /// Every supported input format, in the order shown to the user.
    pub const ALL: &'static [InputFormat] = &[InputFormat::Stl];

    /// Human readable name.
    pub fn name(self) -> &'static str {
        match self {
            InputFormat::Stl => "STL",
        }
    }

    /// Lower-case file extensions (without the dot) used by this format.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            InputFormat::Stl => &["stl"],
        }
    }

    /// Guesses the format from a file extension (case-insensitive).
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Self::ALL
            .iter()
            .copied()
            .find(|f| f.extensions().contains(&ext.as_str()))
    }
}

impl fmt::Display for InputFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Formats that can be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutputFormat {
    /// STEP (ISO 10303-21) boundary representation.
    Step,
}

impl OutputFormat {
    /// Every supported output format, in the order shown to the user.
    pub const ALL: &'static [OutputFormat] = &[OutputFormat::Step];

    /// Human readable name.
    pub fn name(self) -> &'static str {
        match self {
            OutputFormat::Step => "STEP",
        }
    }

    /// File extensions (without the dot) used by this format; the first is the
    /// one used when writing.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            OutputFormat::Step => &["step", "stp"],
        }
    }

    /// File extension (without the dot) used when writing this format.
    pub fn extension(self) -> &'static str {
        self.extensions()[0]
    }

    /// `path` with this format's extension added when it has none, so a file
    /// saved as `part` becomes `part.step`. A name that already has an extension,
    /// whichever it is, is the user's choice and is left alone.
    pub fn ensure_extension(self, path: &Path) -> PathBuf {
        if path.extension().is_some() {
            return path.to_path_buf();
        }
        let mut name = path.as_os_str().to_os_string();
        name.push(".");
        name.push(self.extension());
        PathBuf::from(name)
    }

    /// Default output path for `input`: same file name with the new extension,
    /// placed in `dir` or, when `dir` is `None`, next to the input file.
    pub fn default_output_path(self, input: &Path, dir: Option<&Path>) -> PathBuf {
        // Build the name by hand: `with_extension` would treat the `v2` in
        // `part.v2` as an extension and drop it.
        let mut name = input.file_stem().unwrap_or_default().to_os_string();
        name.push(".");
        name.push(self.extension());
        let folder = match dir {
            Some(d) => d,
            None => input.parent().unwrap_or(Path::new("")),
        };
        folder.join(name)
    }
}

impl fmt::Display for OutputFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_format_is_detected_case_insensitively() {
        assert_eq!(
            InputFormat::from_path(Path::new("a/b.stl")),
            Some(InputFormat::Stl)
        );
        assert_eq!(
            InputFormat::from_path(Path::new("B.STL")),
            Some(InputFormat::Stl)
        );
        assert_eq!(InputFormat::from_path(Path::new("b.obj")), None);
        assert_eq!(InputFormat::from_path(Path::new("noext")), None);
    }

    #[test]
    fn output_path_defaults_next_to_input() {
        let out = OutputFormat::Step.default_output_path(Path::new("models/part.stl"), None);
        assert_eq!(out, Path::new("models/part.step"));
    }

    #[test]
    fn output_path_honours_destination_folder() {
        let out = OutputFormat::Step
            .default_output_path(Path::new("models/part.v2.STL"), Some(Path::new("out")));
        assert_eq!(out, Path::new("out/part.v2.step"));
    }

    #[test]
    fn a_missing_extension_is_added_and_an_existing_one_is_respected() {
        let step = OutputFormat::Step;
        assert_eq!(
            step.ensure_extension(Path::new("out/part")),
            Path::new("out/part.step")
        );
        assert_eq!(
            step.ensure_extension(Path::new("part.step")),
            Path::new("part.step")
        );
        assert_eq!(
            step.ensure_extension(Path::new("part.STP")),
            Path::new("part.STP")
        );
        // Whatever the user typed after the dot is their choice.
        assert_eq!(
            step.ensure_extension(Path::new("part.v2")),
            Path::new("part.v2")
        );
    }

    #[test]
    fn the_output_extension_is_the_first_of_the_list() {
        for format in OutputFormat::ALL {
            assert_eq!(format.extension(), format.extensions()[0]);
        }
        assert_eq!(OutputFormat::Step.extensions(), ["step", "stp"]);
    }

    #[test]
    fn sizes_are_human_readable() {
        assert_eq!(human_size(0), "0 bytes");
        assert_eq!(human_size(1023), "1023 bytes");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(human_size(3 * 1024 * 1024 * 1024), "3.0 GB");
    }

    #[test]
    fn names_are_user_facing() {
        assert_eq!(InputFormat::Stl.to_string(), "STL");
        assert_eq!(OutputFormat::Step.to_string(), "STEP");
    }
}
