// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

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

/// The size of a mesh: the length of the longest line between two of its vertices, found by sweeping from
/// the first vertex to the farthest one and from that one to the farthest, three times. It is exact for a
/// box and within a few per cent of the true diameter for any part, it is the same for a part turned or
/// moved (the diagonal of the box round a part is not: a cube turned by 45 degrees about one axis has a
/// box 30% larger, a part turned about three axes up to 40%), and it follows a unit. Every limit that is a
/// share of the size of the part uses it.
pub(crate) fn diameter(vertices: &[[f32; 3]]) -> f64 {
    let Some(first) = vertices.first() else {
        return 0.0;
    };
    let far = |from: [f64; 3]| {
        vertices
            .iter()
            .map(|v| v.map(f64::from))
            .map(|v| ((0..3).map(|i| (v[i] - from[i]).powi(2)).sum::<f64>(), v))
            .fold(
                (0.0f64, from),
                |best, x| if x.0 > best.0 { x } else { best },
            )
    };
    let mut at = first.map(f64::from);
    let mut longest = 0.0f64;
    for _ in 0..3 {
        let (squared, v) = far(at);
        longest = longest.max(squared.sqrt());
        at = v;
    }
    longest
}

/// The largest coordinate of the mesh in absolute value.
pub(crate) fn largest_coordinate(vertices: &[[f32; 3]]) -> f64 {
    vertices
        .iter()
        .flatten()
        .fold(0.0f64, |m, &c| m.max(f64::from(c).abs()))
}

/// The distance from `x` to the next `f32` number away from zero: the unit in the last place,
/// twice the most that rounding a number of this size to an `f32` can be off by.
pub(crate) fn spacing(x: f32) -> f64 {
    let size = x.abs();
    if !size.is_finite() {
        return 0.0;
    }
    let next = f64::from(f32::from_bits(size.to_bits() + 1));
    if next.is_finite() {
        next - f64::from(size)
    } else {
        0.0
    }
}

/// How far from the surface it came from a vertex can lie only because its coordinates are
/// `f32` numbers: each coordinate is off by at most half the spacing of the `f32` numbers
/// where it lies, and along the normal of any surface the three of them add up to at most the
/// length of the vector of the three halves (Cauchy-Schwarz), taken here at the largest
/// coordinate of each axis. A part exported at the origin has a bound of a millionth or less;
/// the same part 600 mm away has one of thirty millionths, because that is how coarse the numbers
/// are there. The bound follows the numbers as they are stored: a file that a program moved
/// towards the origin without rounding (by a power of two) keeps the noise it was written with
/// and this bound cannot know it.
pub(crate) fn noise_bound(vertices: &[[f32; 3]]) -> f64 {
    if vertices.is_empty() {
        return 0.0;
    }
    let mut largest = [0.0f32; 3];
    for vertex in vertices {
        for (axis, &c) in vertex.iter().enumerate() {
            largest[axis] = largest[axis].max(c.abs());
        }
    }
    let [x, y, z] = largest.map(spacing);
    0.5 * (x * x + y * y + z * z).sqrt()
}

/// The mantissas of the steps looked for by [`lattice_step`], with every power of ten: ones, twos and fives
/// (a writer that rounds to a micrometre, to 2 or to 5), and the inch (a writer that rounds to a thousandth
/// of an inch, 0.0254 millimetres, or to a half or a fifth of it).
const LATTICE_MANTISSAS: [f64; 6] = [5.08, 5.0, 2.54, 2.0, 1.27, 1.0];
/// The coarsest step looked for is this many times the finest that still counts as a rounding
/// ([`LATTICE_FINER_THAN`] of the size): a coarser grid than that is a design, and the search must
/// meet it to say so (a block of whole millimetres lies on every finer lattice too).
const LATTICE_TOP_OVER: f64 = 10.0;

/// The steps looked for in a mesh of this `size` and numbers as coarse as `spacing`, the coarsest first:
/// every step of [`LATTICE_MANTISSAS`] between [`LATTICE_COARSER`] spacings and the top. They are those
/// of the size of the model, in whatever unit its numbers are.
fn lattice_steps(size: f64, spacing: f64) -> Vec<f64> {
    let (top, bottom) = (
        LATTICE_TOP_OVER * LATTICE_FINER_THAN * size,
        LATTICE_COARSER * spacing,
    );
    if !(top > 0.0 && top.is_finite() && bottom.is_finite()) {
        return Vec::new();
    }
    let first = top.log10().ceil() as i32;
    let mut steps: Vec<f64> = (bottom.max(f64::MIN_POSITIVE).log10().floor() as i32 - 1..=first)
        .flat_map(|power| LATTICE_MANTISSAS.map(|m| m * 10f64.powi(power)))
        .filter(|&step| step <= top && step >= bottom)
        .collect();
    steps.sort_by(|a, b| b.total_cmp(a));
    steps
}
/// A lattice only counts when it is this many times coarser than the spacing of the `f32` numbers of
/// the mesh: a finer one holds every number by chance.
const LATTICE_COARSER: f64 = 8.0;
/// ...and the coarsest lattice that the numbers lie on is a rounding only when it is at most this
/// fraction of the size of the model: a coarser one is a grid that the part was designed on (a block
/// of whole millimetres), not a rounding of its numbers.
const LATTICE_FINER_THAN: f64 = 1e-4;
/// A mesh is on a lattice when at most this fraction of its coordinates is off it (the repair leaves a
/// few corners that were welded or filled in; a mesh whose writer rounded its numbers has none).
const LATTICE_MISSES: f64 = 1e-3;

/// The step that the coordinates of a mesh were rounded to before they were stored, or `0.0` when there
/// is none: the coarsest of [`lattice_steps`] on which (nearly) all of them lie, a number lying on a
/// lattice when it is the `f32` nearest to a multiple of the step. It is what the digits of a text file
/// are for a file that has none: a binary file whose writer rounded its numbers (to a micrometre, say)
/// before it wrote them, so that every vertex is off the surface it came from by up to half a step on
/// each axis, however fine the `f32` numbers are. Of a mesh that was not rounded, no more than a few
/// per cent of the numbers lie on a lattice of a thousandth (the round numbers of the design); of the
/// large boat-like model all of them.
pub(crate) fn lattice_step(vertices: &[[f32; 3]]) -> f64 {
    if 3 * vertices.len() < MIN_NUMBERS {
        return 0.0;
    }
    let mut largest = [0.0f32; 3];
    for vertex in vertices {
        for (axis, &c) in vertex.iter().enumerate() {
            largest[axis] = largest[axis].max(c.abs());
        }
    }
    let size = diameter(vertices);
    let coarsest = largest.map(spacing).into_iter().fold(0.0f64, f64::max);
    let allowed = (LATTICE_MISSES * 3.0 * vertices.len() as f64) as usize;
    for step in lattice_steps(size, coarsest) {
        let mut misses = 0usize;
        'scan: for vertex in vertices {
            for &c in vertex {
                if ((f64::from(c) / step).round() * step) as f32 != c {
                    misses += 1;
                    if misses > allowed {
                        break 'scan;
                    }
                }
            }
        }
        if misses <= allowed {
            // the coarsest lattice there is: a grid that is coarser than a noise is a design, and
            // the finer lattices that it also lies on are no better a reading of it
            return if step > LATTICE_FINER_THAN * size {
                0.0
            } else {
                step
            };
        }
    }
    0.0
}

/// How many tolerances of a vertex off its surface the rounding of the numbers to a step
/// of [`crate::Mesh::resolution`] is worth: a coordinate is off by half of the step, a corner in
/// three dimensions by up to 0.87 of it, and the margin keeps the faces that are exactly
/// there from being split by the noise.
pub(crate) const RESOLUTION_MARGIN: f64 = 2.0;
/// The most that a corner on the boundary of a surface may be off it (see [`boundary_limit`]), as a
/// fraction of the size of the model (its diameter, see [`diameter`]). It has no unit: the corners that an exporter
/// puts on its chords are off their surface by what its mesh deviates, and a mesh of the same part in another
/// unit or of another size deviates by as much, in proportion. Measured on the reference models: part A (58 mm across)
/// 1.3e-4 to 3.6e-4, that is 2e-6 to 6e-6 of the size; part B (33 mm) 5e-4 to 8.6e-4, 1.5e-5 to 2.6e-5;
/// the thin fillets of part C (63 mm) up to 1e-3, 1.6e-5. 3.3e-5 is above the largest of them by a quarter.
pub(crate) const BOUNDARY_RELATIVE: f64 = 3.3e-5;
/// ...and never more than this many tolerances of the noise of the numbers. A part of 84 or 220 mm has a limit
/// of 2.8e-3 or 7.2e-3 by the share of its size, and its corners are no farther off than the thousandth of a
/// millimetre that the corners of every reference model are under: what the larger limit lets in is not an exporter's
/// chord but another surface (model D gets seven rings of cones 0.05 to 0.17 mm wide and a cone of 0.014 mm2 whose
/// wire crosses itself, and is no valid solid; model E loses 24 of its 30 cylinders). This is the ceiling of 1e-3 mm
/// that the limit had, as a number of tolerances instead of millimetres (part A: 14 of its 8.4e-5 are 1.2e-3 mm), and
/// it follows the unit of the part as the tolerance does. 14 is the middle of a window measured on 44 reference models
/// (each as it is, turned, times 0.1 and times 10, for K from 6 to 40 and without a cap): model E has 1.47 times
/// the faces of the old rule for 6 and 8, 0.89 for 10, 1.01 for 14, 0.90 for 20 and 1.35 for 28; model D 1.00 up
/// to 16, 0.97 for 20, 0.86 for 28; the window is 10.5 to 20, its geometric middle 14.5. Twelve parts of
/// `scripts/truth_bench.py`, which did not choose it, do not worsen with it: their right faces are 75.8, 81.1 and
/// 78.8% (coarse, medium, fine) against 74.8, 79.8 and 78.8% with the old rule; 6 gives 75.2, 79.3 and 78.8%, 40
/// gives 76.0, 81.1 and 79.0% and no cap 76.3, 81.8 and 79.0% (none of them is a big part that the cap protects,
/// so they tell where the window starts and not where it ends). Because the tolerance follows the
/// largest coordinate, so does this cap: a part on the origin has a limit 11 times as tight as the same part
/// 100 mm away, and one 10 diameters away does not feel the cap at all (a known limit, see tolerance-design.md).
pub(crate) const BOUNDARY_TOLERANCES: f64 = 14.0;

/// How far from a surface a corner may lie when it is on the edge it shares with another surface, or
/// on the curve where two of them cross, as against a corner inside the surface, which is judged by
/// the tolerance. The exporter puts the nodes of such an edge on its chords: off both surfaces by the
/// deviation of its own mesh, a property of the model and not of the position of the part or of the
/// noise of its numbers (part A: the same corners 1.3e-4 off at its place and at 100 mm further, while the
/// tolerance goes from 8e-5 to 5e-5). So the limit is a share of the size of the model,
/// [`BOUNDARY_RELATIVE`], but no more than [`BOUNDARY_TOLERANCES`] tolerances, and never less than the
/// tolerance of the interior or than the tolerance of a file that was rounded to a step (`resolution`, the
/// digits of a text file or the lattice of a quantised one: twice the step). What the corners that the limit
/// lets in are off is measured like every other corner (`Brep::max_distance`) and declared in the file: at
/// most four times twice this limit (see [`crate::chords::chord_limit`]), 2.64e-4 of the size.
pub(crate) fn boundary_limit(tolerance: f64, size: f64, resolution: f64) -> f64 {
    (BOUNDARY_RELATIVE * size)
        .min(BOUNDARY_TOLERANCES * tolerance)
        .max(tolerance)
        .max(RESOLUTION_MARGIN * resolution)
}

/// What a chord may be off the surfaces it bounds is capped by twice this (see [`crate::chords::chord_limit`]): the
/// share of the size of the part that [`BOUNDARY_RELATIVE`] is, never less than the boundary limit. The cap of
/// [`BOUNDARY_TOLERANCES`] tolerances that keeps the boundary limit from letting in another surface follows the
/// largest coordinate of the part, but the sag of a chord is the deflection of the mesh, which goes with the
/// size of the part and not with where it lies: the same part has the same faces on the origin and a hundred
/// millimetres from it, and the file declares at most 2.64e-4 of the size as before.
pub(crate) fn chord_base(boundary: f64, size: f64) -> f64 {
    boundary.max(BOUNDARY_RELATIVE * size)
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
    fn the_spacing_of_the_f32_numbers_doubles_with_every_power_of_two() {
        assert_eq!(spacing(1.0), f64::from(f32::EPSILON));
        assert_eq!(spacing(-1.0), spacing(1.0));
        assert_eq!(spacing(1.999_999_9), spacing(1.0));
        assert_eq!(spacing(2.0), 2.0 * spacing(1.0));
        assert_eq!(spacing(100.0), 2.0f64.powi(-17));
        assert_eq!(spacing(600.0), 2.0f64.powi(-14));
        // zero and what is no number have no noise worth speaking of
        assert!(spacing(0.0) < 1e-44);
        assert_eq!(spacing(f32::INFINITY), 0.0);
        assert_eq!(spacing(f32::NAN), 0.0);
        assert_eq!(spacing(f32::MAX), 0.0);
    }

    #[test]
    fn the_noise_bound_follows_the_coarsest_axis_and_the_size_of_the_numbers() {
        // One axis at 100 mm: half of its spacing, the others hardly count.
        let along_x = noise_bound(&[[100.0, 0.5, 0.5], [-3.0, 0.25, 1.0]]);
        assert!((along_x - 0.5 * 2.0f64.powi(-17)).abs() < 1e-8, "{along_x}");
        // The same part 500 mm further on: the numbers are coarser four times over.
        let far = noise_bound(&[[600.0, 0.5, 0.5], [497.0, 0.25, 1.0]]);
        assert!((far / along_x - 8.0).abs() < 0.01, "{far} {along_x}");
        // Three axes add as the sides of a right angle, whatever the sign or the order.
        let all = noise_bound(&[[100.0, 100.0, 100.0]]);
        assert!((all - 0.5 * 3.0f64.sqrt() * 2.0f64.powi(-17)).abs() < 1e-12);
        assert_eq!(
            noise_bound(&[[-100.0, 100.0, -100.0], [1.0, 2.0, 3.0]]),
            noise_bound(&[[1.0, 2.0, 3.0], [100.0, -100.0, 100.0]])
        );
        assert_eq!(noise_bound(&[]), 0.0);
    }

    #[test]
    fn the_size_of_a_mesh_is_its_diameter_whichever_way_it_is_turned_or_moved() {
        // A box of 3 by 4 by 12: the longest line is the diagonal, 13.
        let corners: Vec<[f32; 3]> = (0..8)
            .map(|i| {
                [
                    (i & 1) as f32 * 3.0,
                    (i >> 1 & 1) as f32 * 4.0,
                    (i >> 2 & 1) as f32 * 12.0,
                ]
            })
            .collect();
        assert!((diameter(&corners) - 13.0).abs() < 1e-5);
        assert_eq!(diameter(&[]), 0.0);
        // Turned about three axes and moved far: the same length (the box round it is 30% larger).
        let (sa, ca) = 0.7f64.sin_cos();
        let (sb, cb) = 1.9f64.sin_cos();
        let turned: Vec<[f32; 3]> = corners
            .iter()
            .map(|c| {
                let [x, y, z] = c.map(f64::from);
                let (x, y) = (x * ca - y * sa, x * sa + y * ca);
                let (y, z) = (y * cb - z * sb, y * sb + z * cb);
                [(x + 50.0) as f32, (y - 80.0) as f32, (z + 7.0) as f32]
            })
            .collect();
        assert!(
            (diameter(&turned) - 13.0).abs() < 1e-4,
            "{}",
            diameter(&turned)
        );
        // A part with a ball of vertices at one end and a thin arm: still the length of the arm and the ball.
        let mut arm: Vec<[f32; 3]> = (0..200)
            .map(|i| [(i % 10) as f32 * 0.1, (i / 10 % 10) as f32 * 0.1, 0.0])
            .collect();
        arm.push([40.0, 0.0, 0.0]);
        assert!((diameter(&arm) - 40.0).abs() < 1.5, "{}", diameter(&arm));
    }

    #[test]
    fn the_limit_of_a_boundary_corner_is_a_share_of_the_model_capped_in_tolerances_and_never_below_the_tolerance()
     {
        // part B, 33.5 mm across, tolerance 2.9e-4: the share of its size (1.1e-3) holds, and the torus corners
        // that are off by 8.6e-4 are within it.
        assert!((boundary_limit(2.9e-4, 33.5, 0.0) - 1.1055e-3).abs() < 1e-12);
        // part A, 57.6 mm across, tolerance 8.4e-5: 14 of them (1.18e-3) come before the share of its size (1.9e-3), and the
        // corners that are off by 3.6e-4 are within it.
        assert!((boundary_limit(8.4e-5, 57.6, 0.0) - 1.176e-3).abs() < 1e-12);
        // The same part in another unit has the limit of its size and of its tolerance: ten times as big, ten times the limit.
        assert!((boundary_limit(8.4e-4, 576.0, 0.0) - 1.176e-2).abs() < 1e-11);
        assert!((boundary_limit(8.4e-6, 5.76, 0.0) - 1.176e-4).abs() < 1e-14);
        assert!((boundary_limit(2.9e-3, 335.0, 0.0) - 1.1055e-2).abs() < 1e-11);
        // A part of 220 mm whose numbers are rounded to four units of 1e-4 has 1.4e-3, and not the 7.3e-3 of its size.
        assert!((boundary_limit(1e-4, 219.5, 0.0) - 1.4e-3).abs() < 1e-12);
        // A small part has the share of its size, of the numbers of its own.
        assert!((boundary_limit(2e-5, 5.0, 0.0) - 1.65e-4).abs() < 1e-12);
        // ...and it is never less than the tolerance of the interior.
        assert_eq!(boundary_limit(4e-3, 57.6, 0.0), 4e-3);
        assert_eq!(boundary_limit(1e-5, 0.0, 0.0), 1e-5);
        // A file that was rounded to a step has twice the step, the rule of its tolerance.
        assert_eq!(boundary_limit(2e-5, 70.0, 2e-3), 4e-3);
        // ...unless the size of the model gives more.
        assert!((boundary_limit(2e-4, 70.0, 1e-3) - 2.31e-3).abs() < 1e-12);
    }

    /// `count` vertices with numbers that need all their digits, in a box of 60 by 40 by 30, as an
    /// `f32` file of a program that wrote them without rounding.
    fn unrounded(count: usize) -> Vec<[f32; 3]> {
        (0..count)
            .map(|i| {
                let t = i as f64 + 1.0;
                [
                    (t * 0.618_033_988_749_895 % 1.0 * 60.0 - 30.0) as f32,
                    (t * 0.414_213_562_373_095 % 1.0 * 40.0 - 20.0) as f32,
                    (t * 0.732_050_807_568_877 % 1.0 * 30.0) as f32,
                ]
            })
            .collect()
    }

    fn rounded_to(vertices: &[[f32; 3]], step: f64) -> Vec<[f32; 3]> {
        vertices
            .iter()
            .map(|v| v.map(|c| ((f64::from(c) / step).round() * step) as f32))
            .collect()
    }

    #[test]
    fn numbers_rounded_to_a_micrometre_are_on_the_lattice_of_a_thousandth() {
        let part = unrounded(2000);
        assert_eq!(lattice_step(&rounded_to(&part, 1e-3)), 1e-3);
        // a step of half a micrometre is not a thousandth: the coarser lattice is missed by half
        assert_eq!(lattice_step(&rounded_to(&part, 5e-4)), 5e-4);
        assert_eq!(lattice_step(&rounded_to(&part, 2e-3)), 2e-3);
        // a hundredth of a millimetre on a part of 77 mm is a grid, not a rounding (a ten-thousandth of
        // the size is the most): it is not taken for the finer lattice of half of it either
        assert_eq!(lattice_step(&rounded_to(&part, 1e-2)), 0.0);
    }

    #[test]
    fn numbers_that_were_not_rounded_are_on_no_lattice() {
        let part = unrounded(2000);
        assert_eq!(lattice_step(&part), 0.0);
        // not even with the round numbers that a design has: a third of the coordinates on a grid of
        // a hundredth is nowhere near all of them
        let mut designed = part.clone();
        for v in designed.iter_mut().step_by(3) {
            *v = v.map(|c| (f64::from(c) * 100.0).round() as f32 / 100.0);
        }
        assert_eq!(lattice_step(&designed), 0.0);
    }

    #[test]
    fn a_few_numbers_off_the_lattice_are_forgiven_and_many_are_not() {
        let part = rounded_to(&unrounded(3000), 1e-3);
        let mut few = part.clone();
        for v in few.iter_mut().step_by(1500) {
            v[0] += 3.7e-4; // two of 9,000 numbers: below a thousandth
        }
        assert_eq!(lattice_step(&few), 1e-3);
        let mut many = part;
        for v in many.iter_mut().step_by(40) {
            v[1] += 3.7e-4; // 75 of 9,000
        }
        assert_eq!(lattice_step(&many), 0.0);
    }

    #[test]
    fn a_lattice_that_is_finer_than_the_numbers_or_coarser_than_a_noise_is_none() {
        // 600 mm from the origin the numbers are spaced 6e-5 apart: every one of them is on a lattice of
        // 1e-5 and of 2e-5 by chance, and the lattice of 5e-4 is the first that means anything
        let far: Vec<[f32; 3]> = unrounded(2000)
            .iter()
            .map(|v| [v[0] + 600.0, v[1], v[2]])
            .collect();
        assert_eq!(lattice_step(&far), 0.0);
        assert_eq!(lattice_step(&rounded_to(&far, 1e-3)), 1e-3);
        // a block of whole millimetres in a model of 60 mm is a design on a grid of a tenth and more,
        // not a rounding: it is a thousandth of the size
        let block: Vec<[f32; 3]> = (0..400)
            .map(|i| {
                [
                    (i % 7) as f32 * 10.0,
                    (i % 5) as f32 * 10.0,
                    (i % 3) as f32 * 10.0,
                ]
            })
            .collect();
        assert_eq!(lattice_step(&block), 0.0);
    }

    #[test]
    fn the_steps_looked_for_follow_the_size_of_the_model_and_include_the_inch() {
        let steps = lattice_steps(100.0, 1e-6);
        // every one of the ones, twos and fives and of the inch, the coarsest first, from ten times the finest
        // rounding that counts (1e-4 of 100: 1e-2) down to eight spacings of the numbers
        assert_eq!(steps[0], 0.1);
        assert!(steps.windows(2).all(|w| w[0] > w[1]));
        for step in [
            0.0508, 0.05, 0.0254, 0.02, 0.0127, 0.01, 0.00254, 1e-3, 1.27e-4, 1e-5,
        ] {
            assert!(
                steps.iter().any(|s| (s / step - 1.0).abs() < 1e-12),
                "{step}"
            );
        }
        assert!(
            steps
                .iter()
                .all(|s| (8e-6 - 1e-18..=0.1 + 1e-12).contains(s))
        );
        // the same model in metres has the steps of a thousandth of them
        let metres = lattice_steps(0.1, 1e-9);
        assert!((metres[0] / 1e-4 - 1.0).abs() < 1e-9, "{}", metres[0]);
        assert!(metres.iter().any(|&s| (s / 2.54e-6 - 1.0).abs() < 1e-9));
        assert!(lattice_steps(0.0, 1e-6).is_empty());
        assert!(lattice_steps(100.0, f64::NAN).is_empty());
    }

    #[test]
    fn a_lattice_in_inches_or_in_another_unit_is_found_as_the_one_of_a_thousandth_is() {
        // the part of the tests above (78 mm across) at 25.4 times the size, rounded to a thousandth of an inch
        let big: Vec<[f32; 3]> = unrounded(2000)
            .iter()
            .map(|v| v.map(|c| c * 25.4))
            .collect();
        assert!((lattice_step(&rounded_to(&big, 0.0254)) - 0.0254).abs() < 1e-12);
        assert!((lattice_step(&rounded_to(&big, 0.00508)) - 0.00508).abs() < 1e-12);
        assert_eq!(lattice_step(&big), 0.0);
        // and in metres, rounded to a micrometre: the old list stopped at 1e-5
        let metres: Vec<[f32; 3]> = unrounded(2000)
            .iter()
            .map(|v| v.map(|c| c * 1e-3))
            .collect();
        assert!((lattice_step(&rounded_to(&metres, 1e-6)) - 1e-6).abs() < 1e-18);
        // a thousandth of an inch on a part of 78 mm is a grid, as a hundredth of a millimetre is
        let small = unrounded(2000);
        assert_eq!(lattice_step(&rounded_to(&small, 0.0254)), 0.0);
    }

    #[test]
    fn too_few_numbers_have_no_lattice() {
        assert_eq!(lattice_step(&rounded_to(&unrounded(10), 1e-3)), 0.0);
        assert_eq!(lattice_step(&[]), 0.0);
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
