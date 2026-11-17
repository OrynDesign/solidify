// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Length units for exported CAD files.
//!
//! STL carries no unit, so the user says which one its numbers are in; a format
//! that does declare one (3MF) preselects it. The numbers are never scaled: the
//! unit only labels them in the output file, so a CAD tool reads the model at
//! exactly the size it has in the input file.

use std::fmt;
use std::str::FromStr;

/// The unit the coordinates of a model are expressed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LengthUnit {
    /// Micrometres (microns).
    Micrometre,
    /// Millimetres (the default).
    #[default]
    Millimetre,
    /// Centimetres.
    Centimetre,
    /// Metres.
    Metre,
    /// Inches.
    Inch,
    /// Feet.
    Foot,
}

impl LengthUnit {
    /// Every unit, in the order shown to the user.
    pub const ALL: [LengthUnit; 6] = [
        LengthUnit::Micrometre,
        LengthUnit::Millimetre,
        LengthUnit::Centimetre,
        LengthUnit::Metre,
        LengthUnit::Inch,
        LengthUnit::Foot,
    ];

    /// Full name, in the plural.
    pub fn name(self) -> &'static str {
        match self {
            LengthUnit::Micrometre => "micrometres",
            LengthUnit::Millimetre => "millimetres",
            LengthUnit::Centimetre => "centimetres",
            LengthUnit::Metre => "metres",
            LengthUnit::Inch => "inches",
            LengthUnit::Foot => "feet",
        }
    }

    /// Short symbol, also what the command line accepts (`um` is the plain ASCII
    /// spelling of the micrometre).
    pub fn symbol(self) -> &'static str {
        match self {
            LengthUnit::Micrometre => "um",
            LengthUnit::Millimetre => "mm",
            LengthUnit::Centimetre => "cm",
            LengthUnit::Metre => "m",
            LengthUnit::Inch => "in",
            LengthUnit::Foot => "ft",
        }
    }

    /// Size of one unit in millimetres.
    pub fn millimetres(self) -> f64 {
        match self {
            LengthUnit::Micrometre => 0.001,
            LengthUnit::Millimetre => 1.0,
            LengthUnit::Centimetre => 10.0,
            LengthUnit::Metre => 1000.0,
            LengthUnit::Inch => 25.4,
            LengthUnit::Foot => 304.8,
        }
    }

    /// For the units that STEP defines through a factor to the millimetre rather
    /// than as an SI unit with a prefix: the name written in the file and the
    /// factor (an inch is 25.4 millimetres exactly, a foot 304.8).
    pub(crate) fn conversion_based(self) -> Option<(&'static str, f64)> {
        match self {
            LengthUnit::Inch => Some(("INCH", 25.4)),
            LengthUnit::Foot => Some(("FOOT", 304.8)),
            _ => None,
        }
    }
}

impl fmt::Display for LengthUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.symbol())
    }
}

impl FromStr for LengthUnit {
    type Err = String;

    /// Accepts the symbol or the name, in any case (`mm`, `inch`, `Metres`...).
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim().to_lowercase().as_str() {
            "um" | "\u{b5}m" | "\u{3bc}m" | "micron" | "microns" | "micrometre" | "micrometres"
            | "micrometer" | "micrometers" => Ok(LengthUnit::Micrometre),
            "mm" | "millimetre" | "millimetres" | "millimeter" | "millimeters" => {
                Ok(LengthUnit::Millimetre)
            }
            "cm" | "centimetre" | "centimetres" | "centimeter" | "centimeters" => {
                Ok(LengthUnit::Centimetre)
            }
            "m" | "metre" | "metres" | "meter" | "meters" => Ok(LengthUnit::Metre),
            "in" | "inch" | "inches" => Ok(LengthUnit::Inch),
            "ft" | "foot" | "feet" => Ok(LengthUnit::Foot),
            _ => Err(format!(
                "unknown unit `{}`; use one of: {}",
                text.trim(),
                LengthUnit::ALL.map(|u| u.symbol()).join(", ")
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn millimetres_are_the_default() {
        assert_eq!(LengthUnit::default(), LengthUnit::Millimetre);
    }

    #[test]
    fn symbols_and_names_parse_back_in_any_case() {
        for unit in LengthUnit::ALL {
            assert_eq!(unit.symbol().parse::<LengthUnit>(), Ok(unit));
            assert_eq!(unit.name().to_uppercase().parse::<LengthUnit>(), Ok(unit));
        }
        assert_eq!(" Inch ".parse::<LengthUnit>(), Ok(LengthUnit::Inch));
        assert_eq!("meter".parse::<LengthUnit>(), Ok(LengthUnit::Metre));
        assert_eq!("Feet".parse::<LengthUnit>(), Ok(LengthUnit::Foot));
        // The micron has several spellings: ASCII, micro sign, Greek mu.
        for spelling in ["um", "\u{b5}m", "\u{3bc}m", "Micron", "micrometers"] {
            assert_eq!(spelling.parse::<LengthUnit>(), Ok(LengthUnit::Micrometre));
        }
    }

    #[test]
    fn unknown_units_are_rejected_with_the_valid_choices() {
        let message = "furlong".parse::<LengthUnit>().unwrap_err();
        assert!(message.contains("`furlong`"), "{message}");
        assert!(message.contains("um, mm, cm, m, in, ft"), "{message}");
    }

    #[test]
    fn display_is_the_symbol_and_sizes_are_right() {
        assert_eq!(LengthUnit::Inch.to_string(), "in");
        assert_eq!(LengthUnit::Inch.millimetres(), 25.4);
        assert_eq!(LengthUnit::Metre.millimetres(), 1000.0);
        assert_eq!(LengthUnit::Foot.millimetres(), 304.8);
        assert_eq!(LengthUnit::Micrometre.millimetres(), 0.001);
    }

    #[test]
    fn only_inches_and_feet_are_defined_by_a_factor() {
        for unit in LengthUnit::ALL {
            match unit.conversion_based() {
                Some((_, factor)) => assert_eq!(factor, unit.millimetres()),
                None => assert!(!matches!(unit, LengthUnit::Inch | LengthUnit::Foot)),
            }
        }
        assert_eq!(LengthUnit::Foot.conversion_based(), Some(("FOOT", 304.8)));
    }
}
