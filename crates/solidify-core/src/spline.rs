// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! B-spline curves: what a free-form edge is, and the profile of a free-form wall.
//!
//! A mesh gives a curve as a chain of points that lie on it. [`interpolate`] passes a
//! cubic B-spline through them: clamped (it starts and ends at the first and last
//! point), parametrised by chord length, with the knots the points suggest (their
//! averages) and the end tangents the first and last three points suggest, so that the
//! curve is twice differentiable inside and a chain that comes back to its start closes
//! with the same tangent at both ends. The system is banded, so a chain of thousands of
//! points costs thousands of operations, not their cube.
//!
//! The points of a tessellated curve lie on the true one and the chords are what is
//! wrong, so the spline is as good a copy of the true curve as the points can make it:
//! for points on a circle a step of 0.1 radian away from each other it is off the circle by
//! about a millionth of the radius between them.

use crate::nurbs::surface::cubic;
use crate::validate::{dot, norm, sub};

/// Degree of every curve.
pub(crate) const DEGREE: usize = 3;
/// Smallest number of points a curve is made through.
pub(crate) const MIN_POINTS: usize = 4;

/// A clamped cubic B-spline curve with knots in `[0, 1]`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BSpline {
    /// All the knots, with their multiplicities: `points.len() + DEGREE + 1` of them.
    pub knots: Vec<f64>,
    pub points: Vec<[f64; 3]>,
    samples: Samples,
}

/// Points of a curve at evenly spaced parameters, which [`BSpline::closest`] looks through
/// before it looks closely: made when the first search is, and what the searches found by the bits of the
/// point they were asked about (the same points are asked again by every build of the same faces). Not part
/// of what a curve is (two curves are the same if their knots and points are).
#[derive(Debug, Default)]
struct Samples(
    std::sync::OnceLock<Vec<[f64; 3]>>,
    std::sync::Mutex<Answers>,
);

/// The answers of [`BSpline::closest`] by the bits of the point: the parameter and the point of the curve.
type Answers =
    std::collections::HashMap<(u64, u64, u64), (f64, [f64; 3]), std::hash::BuildHasherDefault<Mix>>;

/// The hasher of the bits of a point: the product spreads them (the low bits of a coordinate that was an `f32` are all
/// zero) and the fold brings the high bits down to where the table looks. Far cheaper than the default, which a table
/// that is asked this often cannot afford.
#[derive(Debug, Default)]
struct Mix(u64);

impl std::hash::Hasher for Mix {
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&b| self.write_u64(b.into()));
    }

    fn write_u64(&mut self, word: u64) {
        let product = (self.0 ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = product ^ (product >> 32);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

impl Clone for Samples {
    fn clone(&self) -> Self {
        Samples(self.0.clone(), Default::default())
    }
}

/// The most answers that a curve keeps: what a search costs is a few thousand operations, and a curve that is
/// asked more than this about has no use for the rest.
const MOST_ANSWERS: usize = 1 << 18;

impl PartialEq for Samples {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl BSpline {
    /// The curve with these knots and control points.
    pub(crate) fn new(knots: Vec<f64>, points: Vec<[f64; 3]>) -> BSpline {
        BSpline {
            knots,
            points,
            samples: Samples::default(),
        }
    }

    /// The curve through `through` in order. It is closed when the first point and the
    /// last are the same. `None` when there are fewer than [`MIN_POINTS`] of them, two
    /// consecutive ones are the same, or the system cannot be solved.
    pub(crate) fn interpolate(through: &[[f64; 3]]) -> Option<BSpline> {
        BSpline::interpolate_ending(through, [None; 2])
    }

    /// [`BSpline::interpolate`] of an open curve whose direction at an end is known, at one end or at both (the
    /// surfaces it runs along say it): the unit direction, forward, takes the place of the one that the first
    /// or last three points suggest, with the length of that (a bend of a tenth of a degree is what three
    /// points of a curve that turns give, and the edge that goes on from the end has the true one).
    pub(crate) fn interpolate_ending(
        through: &[[f64; 3]],
        ends: [Option<[f64; 3]>; 2],
    ) -> Option<BSpline> {
        let count = through.len();
        if count < MIN_POINTS {
            return None;
        }
        let n = count - 1;
        let closed = through[0] == through[n];

        // Parameters: the length of the chain up to each point, as a fraction of the whole.
        let mut u = vec![0.0; count];
        let mut total = 0.0;
        for k in 1..count {
            total += norm(sub(through[k], through[k - 1]));
            u[k] = total;
        }
        if total.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || !total.is_finite() {
            return None;
        }
        if (1..count).any(|k| u[k] - u[k - 1] <= 1e-12 * total) {
            return None;
        }
        for x in &mut u {
            *x /= total;
        }
        u[n] = 1.0;

        // The tangents (derivatives with respect to the parameter) at the two ends.
        let (d0, dn) = if closed {
            // The parabola through the start and its two neighbours, one on each side (the one
            // before it at a parameter below 0): the same tangent at both ends, and right to
            // the second order where the points are not evenly spaced (the difference of the
            // neighbours is only right to the first).
            let d = end_tangent(
                &[through[0], through[1], through[n - 1]],
                &[0.0, u[1], u[n - 1] - 1.0],
                [0, 1, 2],
            );
            (d, d)
        } else {
            let (d0, dn) = (
                end_tangent(through, &u, [0, 1, 2]),
                end_tangent(through, &u, [n, n - 1, n - 2]),
            );
            // The known direction, as long as the estimate and pointing the way it does.
            let along = |known: [f64; 3], estimate: [f64; 3]| -> [f64; 3] {
                let side = if dot(known, estimate) < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                known.map(|x| x * side * norm(estimate))
            };
            let [first, last] = ends;
            (
                first.map_or(d0, |known| along(known, d0)),
                last.map_or(dn, |known| along(known, dn)),
            )
        };

        // The knots: the first and last four, and the averages of three parameters.
        let mut knots = vec![0.0; DEGREE + 1];
        for j in 0..=n - 2 {
            knots.push((u[j] + u[j + 1] + u[j + 2]) / 3.0);
        }
        knots.extend([1.0; DEGREE + 1]);
        let controls = n + 3;
        debug_assert_eq!(knots.len(), controls + DEGREE + 1);

        // The equations: the curve starts and ends at the points, has the tangents there,
        // and passes through the points between.
        let mut system = Banded::new(controls);
        let mut rhs: Vec<[f64; 3]> = vec![[0.0; 3]; controls];
        system.set(0, 0, 1.0);
        rhs[0] = through[0];
        let first = knots[DEGREE + 1] / DEGREE as f64;
        system.set(1, 0, -1.0);
        system.set(1, 1, 1.0);
        rhs[1] = d0.map(|x| x * first);
        for k in 1..n {
            let span = find_span(&knots, controls, u[k]);
            let basis = basis_functions(&knots, span, u[k], DEGREE);
            for (i, b) in basis.iter().enumerate() {
                system.set(k + 1, span - DEGREE + i, *b);
            }
            rhs[k + 1] = through[k];
        }
        let last = (1.0 - knots[controls - 1]) / DEGREE as f64;
        system.set(n + 1, n + 1, -1.0);
        system.set(n + 1, n + 2, 1.0);
        rhs[n + 1] = dn.map(|x| x * last);
        system.set(n + 2, n + 2, 1.0);
        rhs[n + 2] = through[n];

        let points = system.solve(rhs)?;
        points
            .iter()
            .all(|p| p.iter().all(|x| x.is_finite()))
            .then(|| BSpline::new(knots, points))
    }

    /// A curve through `through` with as few of the points as keep it within `limit` of what
    /// they lie on, judged by `miss` (the distance of a point from the curve or surfaces they
    /// are on) at three places between each two the curve keeps: the points of a tessellated
    /// curve lie close together, and a cubic through every few of them is as good a copy of the
    /// curve as all of them make. The first and the last are always kept (it is closed when
    /// they are the same).
    pub(crate) fn thinned(
        through: &[[f64; 3]],
        miss: &dyn Fn([f64; 3]) -> f64,
        limit: f64,
        ends: [Option<[f64; 3]>; 2],
    ) -> Option<BSpline> {
        let last = through.len().checked_sub(1)?;
        for step in [16usize, 8, 6, 4, 3, 2] {
            if last < 4 * step {
                continue;
            }
            let mut kept: Vec<usize> = (0..last).step_by(step).collect();
            // The last piece is not left very short.
            if last - kept[kept.len() - 1] < step / 2 && kept.len() > 1 {
                kept.pop();
            }
            kept.push(last);
            let subset: Vec<[f64; 3]> = kept.iter().map(|&k| through[k]).collect();
            let Some(curve) = BSpline::interpolate_ending(&subset, ends) else {
                continue;
            };
            // Halfway between the points it keeps (the parameter is the length along them).
            let mut length = vec![0.0];
            for w in subset.windows(2) {
                length.push(length[length.len() - 1] + norm(sub(w[1], w[0])));
            }
            let total = length[length.len() - 1];
            let worst = length
                .windows(2)
                .flat_map(|w| [0.25, 0.5, 0.75].map(|f| (w[0] + f * (w[1] - w[0])) / total))
                .map(|t| miss(curve.point(t)))
                .fold(0.0, f64::max);
            if worst <= limit {
                return Some(curve);
            }
        }
        BSpline::interpolate_ending(through, ends)
    }

    /// Is the curve closed (its two ends are the same point)?
    pub(crate) fn is_closed(&self) -> bool {
        self.points.first() == self.points.last()
    }

    /// The point at parameter `t` in `[0, 1]`.
    pub(crate) fn point(&self, t: f64) -> [f64; 3] {
        let t = t.clamp(0.0, 1.0);
        let span = find_span(&self.knots, self.points.len(), t);
        let (basis, _) = cubic(&self.knots, span, t);
        let mut p = [0.0; 3];
        for (i, b) in basis.iter().enumerate() {
            let c = self.points[span - DEGREE + i];
            for k in 0..3 {
                p[k] += b * c[k];
            }
        }
        p
    }

    /// The derivative with respect to the parameter at `t` in `[0, 1]`.
    pub(crate) fn tangent(&self, t: f64) -> [f64; 3] {
        let t = t.clamp(0.0, 1.0);
        let count = self.points.len();
        let span = find_span(&self.knots, count, t);
        // The derivative of a B-spline is one of a degree less, over these points and knots.
        let basis = basis_functions(
            &self.knots[1..self.knots.len() - 1],
            span - 1,
            t,
            DEGREE - 1,
        );
        let mut d = [0.0; 3];
        for (i, b) in basis.iter().take(DEGREE).enumerate() {
            let j = span - DEGREE + i;
            let width = self.knots[j + DEGREE + 1] - self.knots[j + 1];
            if width > 0.0 {
                for (k, dk) in d.iter_mut().enumerate() {
                    *dk += b * DEGREE as f64 * (self.points[j + 1][k] - self.points[j][k]) / width;
                }
            }
        }
        d
    }

    /// The parameter and the point of the curve nearest to `p`.
    pub(crate) fn closest(&self, p: [f64; 3]) -> (f64, [f64; 3]) {
        let key = (p[0].to_bits(), p[1].to_bits(), p[2].to_bits());
        let answers = || self.samples.1.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&found) = answers().get(&key) {
            return found;
        }
        let found = self.nearest(p);
        let mut kept = answers();
        if kept.len() < MOST_ANSWERS {
            kept.insert(key, found);
        }
        found
    }

    /// [`BSpline::closest`], searched for.
    fn nearest(&self, p: [f64; 3]) -> (f64, [f64; 3]) {
        let samples = (4 * self.points.len()).max(32);
        let distance = |t: f64| {
            let c = self.point(t);
            let d = sub(c, p);
            dot(d, d)
        };
        let points = self.samples.0.get_or_init(|| {
            (0..=samples)
                .map(|i| self.point(i as f64 / samples as f64))
                .collect()
        });
        let mut best = (0usize, f64::MAX);
        for (i, &c) in points.iter().enumerate() {
            let d = sub(c, p);
            let d = dot(d, d);
            if d < best.1 {
                best = (i, d);
            }
        }
        // Golden-section search between the neighbours of the best sample. At the seam of a closed
        // curve the first and the last sample are one point, and the nearest point may lie on
        // either side of it: both windows are searched.
        let step = 1.0 / samples as f64;
        let ratio = 0.618_033_988_749_894_9;
        let search = |low: f64, high: f64| -> f64 {
            let (mut low, mut high) = (low, high);
            let (mut a, mut b) = (high - ratio * (high - low), low + ratio * (high - low));
            let (mut fa, mut fb) = (distance(a), distance(b));
            for _ in 0..48 {
                if fa < fb {
                    high = b;
                    (b, fb) = (a, fa);
                    a = high - ratio * (high - low);
                    fa = distance(a);
                } else {
                    low = a;
                    (a, fa) = (b, fb);
                    b = low + ratio * (high - low);
                    fb = distance(b);
                }
            }
            (low + high) / 2.0
        };
        let mut t = search(
            ((best.0 as f64 - 1.0) * step).max(0.0),
            ((best.0 as f64 + 1.0) * step).min(1.0),
        );
        if (best.0 == 0 || best.0 == samples) && self.is_closed() {
            let across = if best.0 == 0 {
                search(1.0 - step, 1.0)
            } else {
                search(0.0, step)
            };
            if distance(across) < distance(t) {
                t = across;
            }
        }
        (t, self.point(t))
    }

    /// Makes the curve start at `start` and end at `end` (its first and last control point:
    /// the curve is clamped), and returns how far each end moved, the larger. The control point
    /// next to each end goes with it, so that the direction at the end (the line between the two,
    /// for a clamped curve) is the one it had: an end moved a micron on a curve whose first span is
    /// a millimetre long would otherwise turn it by a twentieth of a degree.
    pub(crate) fn set_ends(
        &mut self,
        start: [f64; 3],
        end: [f64; 3],
        directions: [Option<[f64; 3]>; 2],
    ) -> f64 {
        let last = self.points.len() - 1;
        let (by_start, by_end) = (sub(start, self.points[0]), sub(end, self.points[last]));
        for (k, by) in [
            (0, by_start),
            (1, by_start),
            (last, by_end),
            (last - 1, by_end),
        ] {
            self.points[k] = std::array::from_fn(|i| self.points[k][i] + by[i]);
        }
        // Where the surfaces it runs along say which way the curve leaves an end (the corner is not
        // where the curve was made to end, and the direction there is not quite that of the end it had),
        // the control point next to that end is turned about it to that direction.
        for (end_point, next, known) in [(0, 1, directions[0]), (last, last - 1, directions[1])] {
            let Some(known) = known else { continue };
            let leg = sub(self.points[next], self.points[end_point]);
            let side = if dot(known, leg) < 0.0 { -1.0 } else { 1.0 };
            self.points[next] =
                std::array::from_fn(|i| self.points[end_point][i] + known[i] * side * norm(leg));
        }
        self.samples = Samples::default();
        norm(by_start).max(norm(by_end))
    }

    /// The same curve moved by `by`.
    pub(crate) fn translated(&self, by: [f64; 3]) -> BSpline {
        BSpline::new(
            self.knots.clone(),
            self.points
                .iter()
                .map(|p| std::array::from_fn(|i| p[i] + by[i]))
                .collect(),
        )
    }

    /// The distinct knots and how many times each is repeated, as STEP lists them.
    pub(crate) fn knot_list(&self) -> (Vec<usize>, Vec<f64>) {
        let mut multiplicities: Vec<usize> = Vec::new();
        let mut distinct: Vec<f64> = Vec::new();
        for &k in &self.knots {
            if distinct.last() == Some(&k) {
                *multiplicities.last_mut().expect("a knot was pushed") += 1;
            } else {
                distinct.push(k);
                multiplicities.push(1);
            }
        }
        (multiplicities, distinct)
    }
}

/// The derivative at the first of three points of the parabola through them, with
/// respect to the parameter; `at` are their indices, the end first.
fn end_tangent(points: &[[f64; 3]], u: &[f64], at: [usize; 3]) -> [f64; 3] {
    let [i, j, k] = at;
    let (x0, x1, x2) = (u[i], u[j], u[k]);
    let a = (2.0 * x0 - x1 - x2) / ((x0 - x1) * (x0 - x2));
    let b = (x0 - x2) / ((x1 - x0) * (x1 - x2));
    let c = (x0 - x1) / ((x2 - x0) * (x2 - x1));
    std::array::from_fn(|m| a * points[i][m] + b * points[j][m] + c * points[k][m])
}

/// The index of the knot span that holds `t`: `knots[span] <= t < knots[span + 1]`, the last
/// non-empty one for `t` at the end.
fn find_span(knots: &[f64], controls: usize, t: f64) -> usize {
    if t >= knots[controls] {
        return controls - 1;
    }
    let (mut low, mut high) = (DEGREE, controls);
    while high - low > 1 {
        let middle = (low + high) / 2;
        if t < knots[middle] {
            high = middle;
        } else {
            low = middle;
        }
    }
    low
}

/// The `degree + 1` basis functions of that degree that are not zero in `span`, at `t`.
/// (An array, the first `degree + 1` of its entries: this is the inner loop of every search for
/// the nearest point of a curve, and a vector there costs more than the arithmetic.)
fn basis_functions(knots: &[f64], span: usize, t: f64, degree: usize) -> [f64; DEGREE + 1] {
    let mut basis = [0.0; DEGREE + 1];
    let mut left = [0.0; DEGREE + 1];
    let mut right = [0.0; DEGREE + 1];
    basis[0] = 1.0;
    for j in 1..=degree {
        left[j] = t - knots[span + 1 - j];
        right[j] = knots[span + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            let denominator = right[r + 1] + left[j - r];
            let temp = if denominator == 0.0 {
                0.0
            } else {
                basis[r] / denominator
            };
            basis[r] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        basis[j] = saved;
    }
    basis
}

/// A square matrix with few diagonals, solved by elimination without pivoting (the
/// matrices of an interpolation are well behaved).
struct Banded {
    size: usize,
    /// Row `i` holds the columns `i - LOWER ..= i + UPPER`.
    rows: Vec<[f64; LOWER + UPPER + 1]>,
}

const LOWER: usize = 3;
const UPPER: usize = 3;

impl Banded {
    fn new(size: usize) -> Self {
        Banded {
            size,
            rows: vec![[0.0; LOWER + UPPER + 1]; size],
        }
    }

    fn set(&mut self, row: usize, column: usize, value: f64) {
        assert!(
            column + LOWER >= row && column <= row + UPPER,
            "({row}, {column}) is outside the band"
        );
        self.rows[row][column + LOWER - row] = value;
    }

    fn get(&self, row: usize, column: usize) -> f64 {
        self.rows[row][column + LOWER - row]
    }

    fn solve(mut self, mut rhs: Vec<[f64; 3]>) -> Option<Vec<[f64; 3]>> {
        let n = self.size;
        for k in 0..n {
            let pivot = self.get(k, k);
            if pivot.abs() < 1e-14 {
                return None;
            }
            for i in k + 1..(k + LOWER + 1).min(n) {
                let factor = self.get(i, k) / pivot;
                if factor == 0.0 {
                    continue;
                }
                for j in k..(k + UPPER + 1).min(n) {
                    let value = self.get(i, j) - factor * self.get(k, j);
                    self.rows[i][j + LOWER - i] = value;
                }
                let pivot_row = rhs[k];
                for (target, value) in rhs[i].iter_mut().zip(pivot_row) {
                    *target -= factor * value;
                }
            }
        }
        for k in (0..n).rev() {
            let mut sum = rhs[k];
            let end = (k + UPPER + 1).min(n);
            for (offset, solved) in rhs[k + 1..end].iter().enumerate() {
                let coefficient = self.get(k, k + 1 + offset);
                for (target, value) in sum.iter_mut().zip(solved) {
                    *target -= coefficient * value;
                }
            }
            let diagonal = self.get(k, k);
            rhs[k] = sum.map(|x| x / diagonal);
        }
        Some(rhs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate::cross;

    fn circle(n: usize, radius: f64, from: f64, to: f64) -> Vec<[f64; 3]> {
        (0..=n)
            .map(|k| {
                let a = from + (to - from) * k as f64 / n as f64;
                [radius * a.cos(), radius * a.sin(), 1.5]
            })
            .collect()
    }

    fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
        norm(sub(a, b))
    }

    #[test]
    fn the_curve_passes_through_every_point_and_is_clamped() {
        let points = circle(40, 3.0, 0.2, 2.9);
        let curve = BSpline::interpolate(&points).expect("a curve");
        assert_eq!(curve.points.len(), 43);
        assert_eq!(curve.knots.len(), 43 + DEGREE + 1);
        assert!(curve.knots.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(&curve.knots[..4], &[0.0; 4]);
        assert_eq!(&curve.knots[curve.knots.len() - 4..], &[1.0; 4]);
        assert!(distance(curve.point(0.0), points[0]) < 1e-12);
        assert!(distance(curve.point(1.0), points[40]) < 1e-12);
        // Each point is where the curve is nearest to it, to the precision of the search.
        for p in &points {
            let (_, c) = curve.closest(*p);
            assert!(distance(c, *p) < 1e-9, "{}", distance(c, *p));
        }
    }

    #[test]
    fn a_kept_answer_is_the_answer_of_a_search_and_goes_when_the_ends_move() {
        // Arcs of any size and turn: the same points asked twice (the second time of what was kept), and again
        // after the ends moved.
        for (radius, from, to) in [(0.3, 0.1, 2.0), (3.0, 0.2, 2.9), (30.0, -1.0, 1.0)] {
            let mut curve = BSpline::interpolate(&circle(24, radius, from, to)).expect("a curve");
            let asked: Vec<[f64; 3]> = (0..50)
                .map(|k| {
                    let a = 0.37 * k as f64;
                    [
                        1.1 * radius * a.cos(),
                        0.9 * radius * a.sin(),
                        1.5 + 0.1 * radius * a.sin(),
                    ]
                })
                .collect();
            for round in 0..3 {
                if round == 2 {
                    let end = curve.point(1.0);
                    let moved = [end[0] + 0.01 * radius, end[1], end[2]];
                    curve.set_ends(curve.point(0.0), moved, [None; 2]);
                }
                for &p in &asked {
                    assert_eq!(curve.closest(p), curve.nearest(p));
                }
            }
        }
    }

    #[test]
    fn a_closed_curve_through_points_that_are_not_evenly_spaced_stays_on_its_circle() {
        // The points of a mesh lie where the mesher put them: the steps round the circle are
        // short in one place and long in another, and the curve closes with the tangent that a
        // parabola through the start and its two neighbours gives, not the difference of the
        // neighbours (which is wrong at the start by the difference of the steps there, and
        // moved the curve by 1e-4 of a radius of 2.5 with steps of 0.1).
        let radius = 2.5;
        let steps: Vec<f64> = (0..120)
            .map(|k| 0.04 + 0.08 * (0.5 + 0.5 * (k as f64 * 0.7).sin()))
            .collect();
        let total: f64 = steps.iter().sum();
        let mut angle = 0.0;
        let mut points: Vec<[f64; 3]> = vec![[radius, 0.0, 0.0]];
        for step in &steps[..steps.len() - 1] {
            angle += step / total * std::f64::consts::TAU;
            points.push([radius * angle.cos(), radius * angle.sin(), 0.0]);
        }
        // The first step is the shortest and the last the longest, as at a seam.
        points.push(points[0]);
        let curve = BSpline::interpolate(&points).expect("a curve");
        assert!(curve.is_closed());
        let worst = (0..=4000)
            .map(|k| {
                let p = curve.point(k as f64 / 4000.0);
                (p[0].hypot(p[1]) - radius).abs()
            })
            .fold(0.0, f64::max);
        assert!(worst < 2e-6, "{worst}");
    }

    #[test]
    fn between_points_of_a_circle_the_curve_stays_on_it() {
        // 64 points a step of 0.1 radian apart: the curve between them is off the circle by far
        // less than the chord, which is off it by 1.2e-3 of the radius.
        let points = circle(63, 4.0, 0.0, 6.3);
        let curve = BSpline::interpolate(&points).expect("a curve");
        let mut worst = 0.0f64;
        for k in 0..2000 {
            let p = curve.point(k as f64 / 1999.0);
            worst = worst.max((norm([p[0], p[1], 0.0]) - 4.0).abs());
        }
        assert!(worst < 2e-5, "{worst}");
    }

    #[test]
    fn an_ellipse_is_followed_closely_and_closes_smoothly() {
        // Points of an ellipse with axes 5 and 2, 48 of them, a closed chain.
        let mut points: Vec<[f64; 3]> = (0..48)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 48.0;
                [5.0 * a.cos(), 2.0 * a.sin(), 0.0]
            })
            .collect();
        points.push(points[0]);
        let curve = BSpline::interpolate(&points).expect("a curve");
        assert!(curve.is_closed());
        // The same tangent where it closes.
        let (start, end) = (curve.tangent(0.0), curve.tangent(1.0));
        assert!(
            distance(start, end) < 1e-9 * norm(start),
            "{start:?} {end:?}"
        );
        // On the ellipse, to within a thousandth of the chord's own distance from it.
        let mut worst = 0.0f64;
        for k in 0..3000 {
            let p = curve.point(k as f64 / 2999.0);
            worst = worst.max(((p[0] / 5.0).powi(2) + (p[1] / 2.0).powi(2)).sqrt() - 1.0);
            worst = worst.max(1.0 - ((p[0] / 5.0).powi(2) + (p[1] / 2.0).powi(2)).sqrt());
        }
        assert!(worst < 1e-3, "{worst}");
    }

    #[test]
    fn the_tangent_is_the_derivative_of_the_curve() {
        let curve = BSpline::interpolate(&circle(30, 2.0, 0.0, 3.0)).expect("a curve");
        for &t in &[0.0, 0.13, 0.5, 0.77, 1.0] {
            let h = 1e-6_f64;
            let (a, b) = (curve.point((t - h).max(0.0)), curve.point((t + h).min(1.0)));
            let width = (t + h).min(1.0) - (t - h).max(0.0);
            let numeric: [f64; 3] = std::array::from_fn(|i| (b[i] - a[i]) / width);
            let exact = curve.tangent(t);
            assert!(
                distance(numeric, exact) < 1e-5 * norm(exact),
                "{t}: {numeric:?} {exact:?}"
            );
        }
    }

    #[test]
    fn the_unrolled_cubic_basis_is_the_generic_one_to_the_last_bit() {
        // The knots of curves through points of different spacing and number, at the knots and between them.
        for (count, from, to) in [(7, 0.0, 3.0), (30, 0.0, 6.0), (61, 0.3, 5.0)] {
            let curve = BSpline::interpolate(&circle(count, 2.0, from, to)).expect("a curve");
            let controls = curve.points.len();
            let mut seed = 11u64;
            for step in 0..2000 {
                let t = if step < curve.knots.len() {
                    curve.knots[step]
                } else {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    (seed >> 11) as f64 / (1u64 << 53) as f64
                };
                let span = find_span(&curve.knots, controls, t);
                let plain = basis_functions(&curve.knots, span, t, DEGREE);
                let fast = cubic(&curve.knots, span, t).0;
                assert_eq!(
                    plain.map(f64::to_bits),
                    fast.map(f64::to_bits),
                    "{count} points, t {t}"
                );
            }
        }
    }

    #[test]
    fn the_closest_point_to_a_point_off_the_curve_is_found() {
        let curve = BSpline::interpolate(&circle(60, 5.0, 0.0, 3.1)).expect("a curve");
        // Seen from outside along the radius at angle 1.0.
        let (t, c) = curve.closest([8.0 * 1.0f64.cos(), 8.0 * 1.0f64.sin(), 1.5]);
        assert!((t - 1.0 / 3.1).abs() < 1e-3, "{t}");
        assert!(distance(c, [5.0 * 1.0f64.cos(), 5.0 * 1.0f64.sin(), 1.5]) < 1e-4);
    }

    #[test]
    fn the_closest_point_to_one_just_before_the_seam_of_a_closed_curve_is_found() {
        use std::f64::consts::TAU;
        // The curve starts and ends at angle 0: a point on it a fraction of a sample before the
        // end is nearer to the end than to anything else, and the search must look on both sides
        // of the seam.
        let mut points = circle(60, 5.0, 0.0, TAU);
        points[60] = points[0];
        let curve = BSpline::interpolate(&points).expect("a closed curve");
        assert!(curve.is_closed());
        let step = TAU / (4.0 * 60.0);
        for k in [0.1, 0.3, 0.7] {
            for angle in [TAU - k * step, k * step] {
                let on = [5.0 * angle.cos(), 5.0 * angle.sin(), 1.5];
                let (_, c) = curve.closest(on);
                assert!(distance(c, on) < 1e-4, "{angle}: {}", distance(c, on));
            }
        }
    }

    #[test]
    fn a_curve_in_space_translates_and_lists_its_knots() {
        let points: Vec<[f64; 3]> = (0..=20)
            .map(|k| {
                let a = k as f64 * 0.2;
                [a.cos(), a.sin(), 0.3 * a]
            })
            .collect();
        let curve = BSpline::interpolate(&points).expect("a curve");
        let moved = curve.translated([1.0, -2.0, 3.0]);
        assert!(
            distance(moved.point(0.4), {
                let p = curve.point(0.4);
                [p[0] + 1.0, p[1] - 2.0, p[2] + 3.0]
            }) < 1e-12
        );
        let (multiplicities, distinct) = curve.knot_list();
        assert_eq!(multiplicities.iter().sum::<usize>(), curve.knots.len());
        assert_eq!((multiplicities[0], *multiplicities.last().unwrap()), (4, 4));
        assert_eq!(distinct.len(), multiplicities.len());
    }

    #[test]
    fn too_few_points_or_a_repeated_one_make_no_curve() {
        assert!(BSpline::interpolate(&circle(2, 1.0, 0.0, 1.0)).is_none());
        let mut points = circle(10, 1.0, 0.0, 2.0);
        points[5] = points[4];
        assert!(BSpline::interpolate(&points).is_none());
    }

    #[test]
    fn a_short_curve_is_as_good_as_a_long_one() {
        for n in [4usize, 5, 6, 7, 8, 9, 12] {
            let points: Vec<[f64; 3]> = (0..n)
                .map(|k| {
                    let t = k as f64 * 0.0207;
                    [t * 0.5, t * 0.6, 0.01 * t * t]
                })
                .collect();
            let curve = BSpline::interpolate(&points).unwrap_or_else(|| panic!("{n} points"));
            // Through every one of them, however short the curve is (the whole of it a tenth of a unit).
            for p in &points {
                let (_, c) = curve.closest(*p);
                assert!(distance(c, *p) < 1e-9, "{n} points: {}", distance(c, *p));
            }
        }
    }

    #[test]
    fn thousands_of_points_are_quick() {
        let points = circle(20_000, 50.0, 0.0, 5.0);
        let started = std::time::Instant::now();
        let curve = BSpline::interpolate(&points).expect("a curve");
        assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
        assert!(distance(curve.point(0.5), points[10_000]) < 1e-3);
    }

    /// The angle between the direction of the curve at `t` and `along`, in radians.
    fn off_direction(curve: &BSpline, t: f64, along: [f64; 3]) -> f64 {
        let d = curve.tangent(t);
        (norm(cross(d, along)) / (norm(d) * norm(along))).asin()
    }

    #[test]
    fn an_end_moved_a_hair_keeps_its_direction_and_can_be_given_another() {
        // A quarter of a circle through six points, at several sizes (the numbers are all in proportion): the
        // ends are moved by a thousandth of the radius along the curve and across it.
        for radius in [0.1, 1.0, 10.0] {
            let points = circle(5, radius, 0.0, std::f64::consts::FRAC_PI_2);
            let curve = BSpline::interpolate(&points).expect("a curve");
            let (first, last) = (curve.tangent(0.0), curve.tangent(1.0));
            let (start, end) = (
                [
                    points[0][0] + 1e-3 * radius,
                    points[0][1] + 2e-3 * radius,
                    1.5,
                ],
                [
                    points[5][0] - 3e-3 * radius,
                    points[5][1] - 1e-3 * radius,
                    1.5,
                ],
            );
            let mut kept = curve.clone();
            let moved = kept.set_ends(start, end, [None; 2]);
            assert!((moved - 3.2e-3 * radius).abs() < 3e-4 * radius, "{moved:e}");
            assert!(distance(kept.point(0.0), start) < 1e-12 * radius);
            assert!(distance(kept.point(1.0), end) < 1e-12 * radius);
            assert!(
                off_direction(&kept, 0.0, first) < 1e-12 && off_direction(&kept, 1.0, last) < 1e-12
            );
            // Given directions, it leaves along them, the way it went before.
            let (a, b) = ([0.3, 0.9, 0.1], [-0.8, -0.2, 0.4]);
            let unit = |v: [f64; 3]| v.map(|x| x / norm(v));
            let mut aimed = curve.clone();
            aimed.set_ends(start, end, [Some(unit(a)), Some(unit(b))]);
            assert!(distance(aimed.point(0.0), start) < 1e-12 * radius);
            assert!(off_direction(&aimed, 0.0, a) < 1e-12 && off_direction(&aimed, 1.0, b) < 1e-12);
            assert!(dot(aimed.tangent(0.0), first) > 0.0 && dot(aimed.tangent(1.0), last) > 0.0);
            // Given at one end only, the other end has the one it had (the surfaces graze there).
            let mut one = curve.clone();
            one.set_ends(start, end, [None, Some(unit(b))]);
            assert!(off_direction(&one, 0.0, first) < 1e-12 && off_direction(&one, 1.0, b) < 1e-12);
            let from =
                BSpline::interpolate_ending(&points, [Some(unit(a)), None]).expect("a curve");
            assert!(
                off_direction(&from, 0.0, a) < 1e-12 && off_direction(&from, 1.0, last) < 1e-12
            );
        }
    }
}
