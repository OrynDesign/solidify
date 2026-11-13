//! How many digits the numbers of a text file were written with.
//!
//! The coordinates of a binary file are `f32` numbers and nothing says they were ever
//! rounded further. A text file does: a writer that prints with `%g` or with C++'s
//! default stream gives six significant digits, one that prints `%.4f` gives four
//! decimals, and a vertex then lies off the surface of the part by up to half of the last
//! digit. For a flat face that is not tilted along an axis this is far more than the
//! rounding of `f32` and the triangles of the face are no longer coplanar. The digits are
//! in the file, so they can be counted instead of guessed.
//!
//! Two readings of the numbers are kept, because the two kinds of writer leave different
//! traces: a writer of a fixed count of significant digits (`%g`, `%e`) gives the same
//! count to numbers of any size, and one of a fixed count of decimals (`%f`) gives the same
//! decimals to all of them. The coarser of the two steps at the size of the model is the
//! one the numbers were rounded to.

/// Fewer numbers than this say nothing about how the writer rounds.
const MIN_NUMBERS: usize = 64;

/// The digits seen in the numbers of one file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Digits {
    /// The most significant digits any number has.
    significant: i32,
    /// The last digit of the finest number, as a power of ten (-4: ten-thousandths).
    last: i32,
    /// How many numbers were looked at.
    seen: usize,
}

impl Default for Digits {
    fn default() -> Self {
        Digits {
            significant: i32::MIN,
            last: i32::MAX,
            seen: 0,
        }
    }
}

impl Digits {
    /// Looks at one number as it is written (`-12.50`, `1.2345e-3`). Whatever is not a
    /// plain decimal number, and zero (which says nothing about the digits), is ignored.
    pub(crate) fn see(&mut self, word: &str) {
        let bytes = word.as_bytes();
        let mut at = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
        let (mut whole, mut fraction, mut total) = (0i32, 0i32, 0i32);
        let mut first_nonzero: Option<i32> = None;
        let mut after_point = false;
        while at < bytes.len() {
            match bytes[at] {
                digit @ b'0'..=b'9' => {
                    if digit != b'0' && first_nonzero.is_none() {
                        first_nonzero = Some(total);
                    }
                    total += 1;
                    if after_point {
                        fraction += 1;
                    } else {
                        whole += 1;
                    }
                }
                b'.' if !after_point => after_point = true,
                b'e' | b'E' => break,
                _ => return,
            }
            at += 1;
        }
        if total == 0 {
            return;
        }
        let exponent = if at < bytes.len() {
            match word[at + 1..].parse::<i32>() {
                Ok(e) if e.abs() < 1000 => e,
                _ => return,
            }
        } else {
            0
        };
        let Some(first) = first_nonzero else { return };
        let last = exponent - fraction;
        let lead = exponent + whole - 1 - first;
        self.significant = self.significant.max(lead - last + 1);
        self.last = self.last.min(last);
        self.seen += 1;
    }

    /// The step the numbers were rounded to, at the size of the largest coordinate of
    /// the model; `0.0` when too little was seen to tell.
    pub(crate) fn step(&self, largest: f64) -> f64 {
        if self.seen < MIN_NUMBERS || largest <= 0.0 || !largest.is_finite() {
            return 0.0;
        }
        let lead = largest.log10().floor() as i32;
        let by_digits = 10f64.powi(lead - self.significant + 1);
        let by_decimals = 10f64.powi(self.last);
        by_digits.max(by_decimals)
    }
}

/// The largest coordinate of the mesh in absolute value.
pub(crate) fn largest_coordinate(vertices: &[[f32; 3]]) -> f64 {
    vertices
        .iter()
        .flatten()
        .fold(0.0f64, |m, &c| m.max(f64::from(c).abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes numbers like a C printf with `format` would and sees them all.
    fn digits_of(values: &[f64], write: impl Fn(f64) -> String) -> Digits {
        let mut digits = Digits::default();
        for &v in values {
            digits.see(&write(v));
        }
        digits
    }

    /// A few hundred numbers that need all their digits.
    fn spread() -> Vec<f64> {
        (1..400)
            .map(|i| f64::from(i) * 0.173_205_080_756_887_7 + 0.011_235_813_2)
            .collect()
    }

    fn g6(v: f64) -> String {
        // like %g: six significant digits, the trailing zeros dropped
        let text = format!("{v:.5e}");
        let (mantissa, exponent) = text.split_once('e').unwrap();
        let mantissa = if mantissa.contains('.') {
            mantissa.trim_end_matches('0').trim_end_matches('.')
        } else {
            mantissa
        };
        format!("{mantissa}e{exponent}")
    }

    #[test]
    fn six_significant_digits_are_a_step_of_a_ten_thousandth_for_numbers_in_the_tens() {
        let digits = digits_of(&spread(), g6);
        let step = digits.step(70.0);
        assert!((step - 1e-4).abs() < 1e-12, "{step}");
    }

    #[test]
    fn four_decimals_are_a_step_of_a_ten_thousandth_at_any_size() {
        let digits = digits_of(&spread(), |v| format!("{v:.4}"));
        assert!((digits.step(70.0) - 1e-4).abs() < 1e-12);
        assert!((digits.step(0.7) - 1e-4).abs() < 1e-12);
    }

    #[test]
    fn nine_digits_are_finer_than_a_float_can_hold() {
        let digits = digits_of(&spread(), |v| format!("{v:.8e}"));
        assert!(digits.step(70.0) <= 1.1e-7, "{}", digits.step(70.0));
    }

    #[test]
    fn what_cannot_be_judged_gives_no_step() {
        let mut few = Digits::default();
        for v in ["1.5", "2.25", "3"] {
            few.see(v);
        }
        assert_eq!(few.step(10.0), 0.0, "too few numbers to tell");
        let digits = digits_of(&spread(), |v| format!("{v:.4}"));
        assert_eq!(digits.step(0.0), 0.0);
        assert_eq!(digits.step(f64::NAN), 0.0);
    }

    #[test]
    fn zeros_and_words_that_are_no_numbers_say_nothing() {
        let mut digits = Digits::default();
        for word in [
            "0", "0.000000", "-0.0e+00", "", "nan", "inf", "1.5.2", "12abc", "e5",
        ] {
            digits.see(word);
        }
        assert_eq!(digits.seen, 0);
    }

    #[test]
    fn signs_exponents_and_bare_points_are_read() {
        let mut digits = Digits::default();
        for word in ["+12.5", "-0.00123", ".5", "5.", "1.25E+3", "1e-5"] {
            digits.see(word);
        }
        assert_eq!(digits.seen, 6);
        // 1e-5 ends at the 1e-5 place, -0.00123 at the 1e-5 place too
        assert_eq!(digits.last, -5);
        // 1.25E+3: leading place 3, last place 1: three digits; -0.00123: three digits
        assert_eq!(digits.significant, 3);
    }
}
