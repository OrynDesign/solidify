// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Number, text and date formatting for STEP (ISO 10303-21) files.
//!
//! STEP is strict about syntax: a real number always has a decimal point
//! (`25.`, never `25`), its exponent is written with a capital `E`, and text
//! has its own escapes for quotes and non-ASCII characters.

use std::fmt;
use std::io::{self, Write};

/// Numbers in `[SMALL, LARGE)` are written in plain decimal, others with an exponent.
const SMALL: f64 = 1e-6;
const LARGE: f64 = 1e15;

/// Renders `args` into `buf` and returns how many bytes were written.
fn render(buf: &mut [u8; 64], args: fmt::Arguments<'_>) -> usize {
    let total = buf.len();
    let mut rest: &mut [u8] = &mut buf[..];
    rest.write_fmt(args)
        .expect("a formatted number always fits 64 bytes");
    total - rest.len()
}

/// The `f32` coordinate as the shortest decimal that identifies it, as a `f64`.
///
/// `25.4` stored as `f32` is really `25.399999618530273`; the shortest decimal
/// that reads back as the same `f32` is `25.4`. CAD models are designed with
/// round numbers, so this recovers the intended value instead of exporting the
/// binary rounding error. The result is what [`write_real`] prints.
pub fn snap(value: f32) -> f64 {
    let mut buf = [0u8; 64];
    let n = render(&mut buf, format_args!("{value:e}"));
    std::str::from_utf8(&buf[..n])
        .expect("formatted numbers are ASCII")
        .parse()
        .expect("a formatted float parses back")
}

/// Writes a measured or given value with the shortest exact representation.
///
/// Used for coordinates, so they read back identically.
pub fn write_real<W: Write>(w: &mut W, value: f64) -> io::Result<()> {
    debug_assert!(value.is_finite(), "STEP cannot hold NaN or infinity");
    if value == 0.0 {
        return w.write_all(b"0.");
    }
    let mut buf = [0u8; 64];
    if (SMALL..LARGE).contains(&value.abs()) {
        let n = render(&mut buf, format_args!("{value}"));
        w.write_all(&buf[..n])?;
        if !buf[..n].contains(&b'.') {
            w.write_all(b".")?;
        }
        Ok(())
    } else {
        // `1.5e-7` -> `1.5E-7`, `1e15` -> `1.E15`
        let n = render(&mut buf, format_args!("{value:e}"));
        let text = &buf[..n];
        let at = text.iter().position(|&b| b == b'e').expect("exponent form");
        w.write_all(&text[..at])?;
        if !text[..at].contains(&b'.') {
            w.write_all(b".")?;
        }
        w.write_all(b"E")?;
        w.write_all(&text[at + 1..])
    }
}

/// Half a unit of the last decimal, for 0 to 12 decimals: what a value must reach not to be written
/// as zero.
const HALF_UNITS: [f64; 13] = [
    0.5, 5e-2, 5e-3, 5e-4, 5e-5, 5e-6, 5e-7, 5e-8, 5e-9, 5e-10, 5e-11, 5e-12, 5e-13,
];

/// The most decimals a computed value is written with: it carries no more precision than that.
pub const DERIVED_DECIMALS: u8 = 12;

/// Writes a computed value (a direction, a length) with 12 decimals.
///
/// Computed values carry no more precision than that, and trimming keeps the
/// file small: `1.000000000000` becomes `1.` and `0.250000000000` `0.25`.
pub fn write_derived<W: Write>(w: &mut W, value: f64) -> io::Result<()> {
    write_fixed(w, value, DERIVED_DECIMALS)
}

/// Writes a computed value with `decimals` decimals (at most 12), trailing zeros trimmed:
/// [`write_derived`] is this with 12. For positions that need no more than the file's uncertainty.
pub fn write_fixed<W: Write>(w: &mut W, value: f64, decimals: u8) -> io::Result<()> {
    debug_assert!(value.is_finite(), "STEP cannot hold NaN or infinity");
    let decimals = decimals.min(DERIVED_DECIMALS);
    if value.abs() >= LARGE {
        return write_real(w, value);
    }
    if value.abs() < HALF_UNITS[usize::from(decimals)] {
        return w.write_all(b"0.");
    }
    let mut buf = [0u8; 64];
    let n = render(&mut buf, format_args!("{value:.*}", usize::from(decimals)));
    let mut text = &buf[..n];
    if decimals == 0 {
        // no point to trim after, and a real always has one
        return if text == b"-0" {
            w.write_all(b"0.")
        } else {
            w.write_all(text)?;
            w.write_all(b".")
        };
    }
    while text.last() == Some(&b'0') {
        text = &text[..text.len() - 1];
    }
    if text == b"-0." {
        text = b"0.";
    }
    w.write_all(text)
}

/// [`write_real`] into a `String`.
pub fn real(value: f64) -> String {
    let mut out = Vec::new();
    write_real(&mut out, value).expect("writing to a Vec cannot fail");
    String::from_utf8(out).expect("numbers are ASCII")
}

/// [`write_derived`] into a `String`.
pub fn derived(value: f64) -> String {
    let mut out = Vec::new();
    write_derived(&mut out, value).expect("writing to a Vec cannot fail");
    String::from_utf8(out).expect("numbers are ASCII")
}

/// A STEP text literal: quoted, with `'` and `\` doubled and everything that
/// is not printable ASCII escaped (`\X\HH` for control characters, `\X2\HHHH\X0\`
/// and `\X4\HHHHHHHH\X0\` for other characters).
pub fn string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for c in text.chars() {
        match c {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            ' '..='~' => out.push(c),
            c if (c as u32) < 0x80 => out.push_str(&format!("\\X\\{:02X}", c as u32)),
            c if (c as u32) <= 0xFFFF => out.push_str(&format!("\\X2\\{:04X}\\X0\\", c as u32)),
            c => out.push_str(&format!("\\X4\\{:08X}\\X0\\", c as u32)),
        }
    }
    out.push('\'');
    out
}

/// `YYYY-MM-DDTHH:MM:SS` (UTC) for a Unix time in seconds.
pub fn timestamp(unix_seconds: u64) -> String {
    let days = (unix_seconds / 86_400) as i64;
    let rest = unix_seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Calendar date for a number of days since 1970-01-01 (proleptic Gregorian).
pub(crate) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`write_fixed`] into a `String`.
    fn fixed(value: f64, decimals: u8) -> String {
        let mut out = Vec::new();
        write_fixed(&mut out, value, decimals).expect("writing to a Vec cannot fail");
        String::from_utf8(out).expect("numbers are ASCII")
    }

    #[test]
    fn reals_always_have_a_decimal_point() {
        assert_eq!(real(0.0), "0.");
        assert_eq!(real(-0.0), "0.");
        assert_eq!(real(1.0), "1.");
        assert_eq!(real(100.0), "100.");
        assert_eq!(real(-25.4), "-25.4");
        assert_eq!(real(0.5), "0.5");
        assert_eq!(real(123456.789), "123456.789");
    }

    #[test]
    fn extreme_reals_use_a_capital_e_exponent() {
        assert_eq!(real(1e-7), "1.E-7");
        assert_eq!(real(-1.5e-9), "-1.5E-9");
        assert_eq!(real(1e15), "1.E15");
        assert_eq!(real(2.5e20), "2.5E20");
        assert_eq!(real(1e-6), "0.000001"); // the edge of the plain range
    }

    #[test]
    fn reals_read_back_exactly() {
        for value in [
            25.4,
            0.1 + 0.2,
            1.0 / 3.0,
            123456.789012345,
            -7.5e-4,
            4.0e-6,
        ] {
            assert_eq!(
                real(value).replace('E', "e").parse::<f64>(),
                Ok(value),
                "{value}"
            );
        }
    }

    #[test]
    fn computed_values_are_trimmed_to_twelve_decimals() {
        assert_eq!(derived(1.0), "1.");
        assert_eq!(derived(-1.0), "-1.");
        assert_eq!(derived(0.25), "0.25");
        assert_eq!(derived(100.0), "100.");
        assert_eq!(derived(1.0 / 3.0), "0.333333333333");
        assert_eq!(derived(2.0f64.sqrt() / 2.0), "0.707106781187");
        assert_eq!(derived(123.456_789_012_345_68), "123.456789012346");
    }

    #[test]
    fn positions_are_written_to_the_decimals_they_are_given() {
        assert_eq!(fixed(134.304_230_229_358, 8), "134.30423023");
        assert_eq!(fixed(-0.000_015_258_789, 8), "-0.00001526");
        assert_eq!(fixed(25.4, 8), "25.4");
        assert_eq!(fixed(2.0, 8), "2.");
        assert_eq!(fixed(0.999_999_999_6, 8), "1.");
        // a value below half a unit of the last decimal is zero, with no minus sign
        assert_eq!(fixed(4.9e-9, 8), "0.");
        assert_eq!(fixed(-4.9e-9, 8), "0.");
        assert_eq!(fixed(5.1e-9, 8), "0.00000001");
        // twelve is what `derived` does, and more than twelve is twelve
        for value in [
            1.0 / 3.0,
            -0.707_106_781_186_547_5,
            123.456_789_012_345_68,
            4e-13,
            1e-12,
        ] {
            assert_eq!(fixed(value, 12), derived(value), "{value}");
            assert_eq!(fixed(value, 15), derived(value), "{value}");
        }
        assert_eq!(fixed(0.6, 0), "1.");
        assert_eq!(fixed(1234.567, 0), "1235.");
        assert_eq!(fixed(1000.2, 0), "1000.");
        assert_eq!(fixed(-0.5, 0), "0.");
        assert_eq!(fixed(1e15, 6), real(1e15));
    }

    #[test]
    fn tiny_computed_values_become_zero_without_a_minus_sign() {
        assert_eq!(derived(0.0), "0.");
        assert_eq!(derived(4e-13), "0.");
        assert_eq!(derived(-4e-13), "0.");
        assert_eq!(derived(1e-12), "0.000000000001");
    }

    #[test]
    fn snapping_recovers_the_intended_decimal() {
        // 25.4f32 is really 25.399999618530273.
        assert_eq!(f64::from(25.4f32), 25.399999618530273);
        assert_eq!(snap(25.4f32), 25.4);
        assert_eq!(snap(0.1f32), 0.1);
        assert_eq!(snap(100.0f32), 100.0);
        assert_eq!(snap(-0.0f32), 0.0);
        assert_eq!(real(snap(25.4f32)), "25.4");
        // An f32 has about 7 significant digits: that is all the file claims.
        assert_eq!(real(snap(123_456.79_f32)), "123456.79");
    }

    #[test]
    fn snapping_is_idempotent_and_keeps_extremes_finite() {
        for value in [1e-7f32, 3.4e38, f32::MIN_POSITIVE, 1.0e-45, 16_777_216.0] {
            let snapped = snap(value);
            assert!(snapped.is_finite(), "{value}");
            assert_eq!(
                snapped as f32, value,
                "{value} must read back as the same f32"
            );
        }
    }

    #[test]
    fn text_is_quoted_and_escaped() {
        assert_eq!(string("part"), "'part'");
        assert_eq!(string("O'Brien"), "'O''Brien'");
        assert_eq!(string(r"a\b"), r"'a\\b'");
        assert_eq!(string("pi\u{e8}ce"), r"'pi\X2\00E8\X0\ce'");
        assert_eq!(string("tab\there"), r"'tab\X\09here'");
        assert_eq!(string("\u{1F600}"), r"'\X4\0001F600\X0\'");
    }

    #[test]
    fn timestamps_are_iso_8601_utc() {
        assert_eq!(timestamp(0), "1970-01-01T00:00:00");
        assert_eq!(timestamp(951_782_400), "2000-02-29T00:00:00"); // leap day
        assert_eq!(timestamp(1_700_000_000), "2023-11-14T22:13:20");
        assert_eq!(timestamp(4_107_542_400), "2100-03-01T00:00:00"); // 2100 is not a leap year
        assert_eq!(timestamp(1_794_388_087), "2026-11-11T09:08:07");
    }
}
