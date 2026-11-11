//! Length units for exported CAD files.
//!
//! STL carries no unit, so the user says which one its numbers are in. The
//! numbers are never scaled: the unit only labels them in the output file, so a
//! CAD tool reads the model at exactly the size it has in the STL.

use std::fmt;
use std::str::FromStr;

/// The unit the coordinates of a model are expressed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LengthUnit {
    /// Millimetres (the default).
    #[default]
    Millimetre,
    /// Centimetres.
    Centimetre,
    /// Metres.
    Metre,
    /// Inches.
    Inch,
}

impl LengthUnit {
    /// Every unit, in the order shown to the user.
    pub const ALL: [LengthUnit; 4] = [
        LengthUnit::Millimetre,
        LengthUnit::Centimetre,
        LengthUnit::Metre,
        LengthUnit::Inch,
    ];

    /// Full name, in the plural.
    pub fn name(self) -> &'static str {
        match self {
            LengthUnit::Millimetre => "millimetres",
            LengthUnit::Centimetre => "centimetres",
            LengthUnit::Metre => "metres",
            LengthUnit::Inch => "inches",
        }
    }

    /// Short symbol, also what the command line accepts.
    pub fn symbol(self) -> &'static str {
        match self {
            LengthUnit::Millimetre => "mm",
            LengthUnit::Centimetre => "cm",
            LengthUnit::Metre => "m",
            LengthUnit::Inch => "in",
        }
    }

    /// Size of one unit in millimetres.
    pub fn millimetres(self) -> f64 {
        match self {
            LengthUnit::Millimetre => 1.0,
            LengthUnit::Centimetre => 10.0,
            LengthUnit::Metre => 1000.0,
            LengthUnit::Inch => 25.4,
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
        match text.trim().to_ascii_lowercase().as_str() {
            "mm" | "millimetre" | "millimetres" | "millimeter" | "millimeters" => {
                Ok(LengthUnit::Millimetre)
            }
            "cm" | "centimetre" | "centimetres" | "centimeter" | "centimeters" => {
                Ok(LengthUnit::Centimetre)
            }
            "m" | "metre" | "metres" | "meter" | "meters" => Ok(LengthUnit::Metre),
            "in" | "inch" | "inches" => Ok(LengthUnit::Inch),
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
    }

    #[test]
    fn unknown_units_are_rejected_with_the_valid_choices() {
        let message = "furlong".parse::<LengthUnit>().unwrap_err();
        assert!(message.contains("`furlong`"), "{message}");
        assert!(message.contains("mm, cm, m, in"), "{message}");
    }

    #[test]
    fn display_is_the_symbol_and_sizes_are_right() {
        assert_eq!(LengthUnit::Inch.to_string(), "in");
        assert_eq!(LengthUnit::Inch.millimetres(), 25.4);
        assert_eq!(LengthUnit::Metre.millimetres(), 1000.0);
    }
}
