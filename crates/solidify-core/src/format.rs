// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! File formats known to Solidify.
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

/// A small distance for people, with three significant digits: `0.0123`, `1.23`,
/// `3.8e-7`. Anything below `1e-12` is `0` (it is under the last digit of the numbers
/// of an STL file, however small the model is).
pub fn format_distance(value: f64) -> String {
    if !value.is_finite() {
        return "?".into();
    }
    let value = value.abs();
    if value < 1e-12 {
        return "0".into();
    }
    if value < 1e-3 {
        return format!("{value:.1e}");
    }
    let before_the_point = value.log10().floor() as i32 + 1;
    let decimals = (3 - before_the_point).max(0) as usize;
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

/// Formats that can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputFormat {
    /// STL triangle mesh (binary or ASCII).
    Stl,
    /// 3MF, the 3D Manufacturing Format: a ZIP package of XML parts.
    ThreeMf,
    /// Wavefront OBJ: polygon meshes as text.
    Obj,
    /// PLY, the Polygon File Format: polygon meshes as text or binary numbers.
    Ply,
}

impl InputFormat {
    /// Every supported input format, in the order shown to the user.
    pub const ALL: &'static [InputFormat] = &[
        InputFormat::Stl,
        InputFormat::ThreeMf,
        InputFormat::Obj,
        InputFormat::Ply,
    ];

    /// Human readable name.
    pub fn name(self) -> &'static str {
        match self {
            InputFormat::Stl => "STL",
            InputFormat::ThreeMf => "3MF",
            InputFormat::Obj => "OBJ",
            InputFormat::Ply => "PLY",
        }
    }

    /// Lower-case file extensions (without the dot) used by this format.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            InputFormat::Stl => &["stl"],
            InputFormat::ThreeMf => &["3mf"],
            InputFormat::Obj => &["obj"],
            InputFormat::Ply => &["ply"],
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
        assert_eq!(
            InputFormat::from_path(Path::new("a/b.3mf")),
            Some(InputFormat::ThreeMf)
        );
        assert_eq!(
            InputFormat::from_path(Path::new("B.3MF")),
            Some(InputFormat::ThreeMf)
        );
        assert_eq!(
            InputFormat::from_path(Path::new("a/b.obj")),
            Some(InputFormat::Obj)
        );
        assert_eq!(
            InputFormat::from_path(Path::new("B.OBJ")),
            Some(InputFormat::Obj)
        );
        assert_eq!(
            InputFormat::from_path(Path::new("a/b.ply")),
            Some(InputFormat::Ply)
        );
        assert_eq!(
            InputFormat::from_path(Path::new("B.PLY")),
            Some(InputFormat::Ply)
        );
        assert_eq!(InputFormat::from_path(Path::new("b.dxf")), None);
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
    fn distances_have_three_significant_digits() {
        assert_eq!(format_distance(0.0), "0");
        assert_eq!(format_distance(4e-13), "0");
        assert_eq!(format_distance(3.8e-7), "3.8e-7");
        assert_eq!(format_distance(0.000_123_4), "1.2e-4");
        assert_eq!(format_distance(0.0123), "0.0123");
        assert_eq!(format_distance(0.5), "0.5");
        assert_eq!(format_distance(1.234), "1.23");
        assert_eq!(format_distance(12.0), "12");
        assert_eq!(format_distance(12.34), "12.3");
        assert_eq!(format_distance(123.4), "123");
        assert_eq!(format_distance(1234.5), "1234");
        assert_eq!(format_distance(f64::NAN), "?");
    }

    #[test]
    fn names_are_user_facing() {
        assert_eq!(InputFormat::Stl.to_string(), "STL");
        assert_eq!(InputFormat::ThreeMf.to_string(), "3MF");
        assert_eq!(InputFormat::Obj.to_string(), "OBJ");
        assert_eq!(InputFormat::Ply.to_string(), "PLY");
        assert_eq!(OutputFormat::Step.to_string(), "STEP");
    }
}
