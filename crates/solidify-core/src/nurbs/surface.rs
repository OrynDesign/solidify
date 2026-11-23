// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Bicubic B-spline surfaces: the type, its evaluation and the point of it nearest to a point.
//!
//! A surface is a grid of control points with a clamped knot vector in each direction, so it
//! starts and ends at the corner control points and every edge of the grid is a curve of its own
//! (the control points of that row). Everything here is `+ - * /`, comparisons and square roots,
//! with fixed loop bounds, so the same input gives the same bytes on every run.

/// Degree of the surface in both directions.
pub(crate) const DEGREE: usize = 3;

/// A non-rational tensor-product B-spline surface of degree 3 in `u` and in `v`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BSplineSurface {
    /// All the knots along `u`, with their multiplicities: `nu + DEGREE + 1` of them.
    pub knots_u: Vec<f64>,
    /// All the knots along `v`: `nv + DEGREE + 1` of them.
    pub knots_v: Vec<f64>,
    /// Control points along `u`.
    pub nu: usize,
    /// Control points along `v`.
    pub nv: usize,
    /// The control points, row by row: `points[i * nv + j]` is point `i` along `u` and `j` along `v`.
    pub points: Vec<[f64; 3]>,
}

/// A clamped knot vector for `count` control points with the inner knots evenly spaced between
/// `low` and `high`.
pub(crate) fn clamped_uniform(count: usize, low: f64, high: f64) -> Vec<f64> {
    debug_assert!(count > DEGREE, "a cubic needs four control points");
    let inner = count - DEGREE - 1;
    let mut knots = vec![low; DEGREE + 1];
    for k in 1..=inner {
        knots.push(low + (high - low) * k as f64 / (inner + 1) as f64);
    }
    knots.extend(std::iter::repeat_n(high, DEGREE + 1));
    knots
}

/// `knots` with `extra` inserted in order (the clamped ends are kept as they are).
pub(crate) fn with_inserted(knots: &[f64], extra: &[f64]) -> Vec<f64> {
    let m = knots.len();
    let mut inner: Vec<f64> = knots[DEGREE + 1..m - DEGREE - 1].to_vec();
    inner.extend_from_slice(extra);
    inner.sort_by(f64::total_cmp);
    let mut out = knots[..=DEGREE].to_vec();
    out.extend(inner);
    out.extend_from_slice(&knots[m - DEGREE - 1..]);
    out
}

/// The span of `knots` that holds `u`, for `count` control points: the index `k` in
/// `DEGREE..count` with `knots[k] <= u < knots[k + 1]`, the last span for the end of the domain.
fn find_span(knots: &[f64], count: usize, u: f64) -> usize {
    if u >= knots[count] {
        return count - 1;
    }
    if u <= knots[DEGREE] {
        return DEGREE;
    }
    let (mut low, mut high) = (DEGREE, count);
    while high - low > 1 {
        let mid = (low + high) / 2;
        if u < knots[mid] {
            high = mid;
        } else {
            low = mid;
        }
    }
    low
}

/// The `degree + 1` basis functions of `degree` that are not zero at `u` in `span`
/// (the first `degree + 1` entries of the result).
fn basis(knots: &[f64], span: usize, u: f64, degree: usize) -> [f64; 4] {
    let mut n = [0.0; 4];
    n[0] = 1.0;
    let mut left = [0.0; 4];
    let mut right = [0.0; 4];
    for j in 1..=degree {
        left[j] = u - knots[span + 1 - j];
        right[j] = knots[span + j] - u;
        let mut saved = 0.0;
        for r in 0..j {
            let denominator = right[r + 1] + left[j - r];
            let ratio = if denominator != 0.0 {
                n[r] / denominator
            } else {
                0.0
            };
            n[r] = saved + right[r + 1] * ratio;
            saved = left[j - r] * ratio;
        }
        n[j] = saved;
    }
    n
}

/// The four cubic basis functions that are not zero at `u` and their derivatives.
fn basis_with_derivative(knots: &[f64], span: usize, u: f64) -> ([f64; 4], [f64; 4]) {
    let n = basis(knots, span, u, DEGREE);
    let lower = basis(knots, span, u, DEGREE - 1);
    let mut d = [0.0; 4];
    for (k, slot) in d.iter_mut().enumerate() {
        let i = span + k - DEGREE;
        if k >= 1 {
            let width = knots[i + DEGREE] - knots[i];
            if width > 0.0 {
                *slot += DEGREE as f64 * lower[k - 1] / width;
            }
        }
        if k < DEGREE {
            let width = knots[i + DEGREE + 1] - knots[i + 1];
            if width > 0.0 {
                *slot -= DEGREE as f64 * lower[k] / width;
            }
        }
    }
    (n, d)
}

/// The non-zero basis functions of `knots` at `u` for `count` control points: the first control
/// point they belong to and the four values.
pub(crate) fn basis_at(knots: &[f64], count: usize, u: f64) -> (usize, [f64; 4]) {
    let span = find_span(knots, count, u);
    (span - DEGREE, basis(knots, span, u, DEGREE))
}

/// The span index of `u` among the knots of `count` control points (what a refinement counts
/// the error of).
pub(crate) fn span_of(knots: &[f64], count: usize, u: f64) -> usize {
    find_span(knots, count, u)
}

/// A surface is looked at this many times in every knot span that a triangle covers, in each direction: a cubic has at
/// most two turning points in a span, and four points find a dip of its depth a quarter of a span wide or more.
pub(crate) const POINTS_PER_SPAN: usize = 4;
/// The most points to a side that a triangle is looked at with, however narrow the spans it covers (the cost of a look
/// goes with their square).
pub(crate) const MOST_POINTS: usize = 32;

/// The smallest gap between the distinct knots that lies over `[low, high]`.
fn narrowest_span(knots: &[f64], low: f64, high: f64) -> f64 {
    let mut narrowest = f64::INFINITY;
    for w in knots.windows(2) {
        let width = w[1] - w[0];
        if width > 0.0 && w[1] > low && w[0] < high {
            narrowest = narrowest.min(width);
        }
    }
    narrowest
}

impl BSplineSurface {
    /// How many points to a side a triangle, whose corners have the parameters `corners`, is to be looked at with so
    /// that every knot span of the surface that it covers gets [`POINTS_PER_SPAN`] of them in each direction: at least
    /// `least` and at most [`MOST_POINTS`]. A surface with many control points for the data it follows (the knots close
    /// together where its error was) can have a dip between the points that the mesh alone would put there.
    pub(crate) fn points_to_a_side(&self, corners: [[f64; 2]; 3], least: usize) -> usize {
        let mut needed = least;
        for (k, knots) in [(0, &self.knots_u), (1, &self.knots_v)] {
            let low = corners.iter().map(|c| c[k]).fold(f64::INFINITY, f64::min);
            let high = corners
                .iter()
                .map(|c| c[k])
                .fold(f64::NEG_INFINITY, f64::max);
            let span = narrowest_span(knots, low, high);
            if span.is_finite() {
                needed = needed.max((POINTS_PER_SPAN as f64 * (high - low) / span).ceil() as usize);
            }
        }
        needed.min(MOST_POINTS.max(least))
    }

    /// The surface with these knots and control points (row by row).
    pub(crate) fn new(
        knots_u: Vec<f64>,
        knots_v: Vec<f64>,
        nu: usize,
        nv: usize,
        points: Vec<[f64; 3]>,
    ) -> Self {
        debug_assert_eq!(knots_u.len(), nu + DEGREE + 1);
        debug_assert_eq!(knots_v.len(), nv + DEGREE + 1);
        debug_assert_eq!(points.len(), nu * nv);
        Self {
            knots_u,
            knots_v,
            nu,
            nv,
            points,
        }
    }

    /// The range of `u` and of `v`: `[[u_low, u_high], [v_low, v_high]]`.
    pub(crate) fn domain(&self) -> [[f64; 2]; 2] {
        [
            [self.knots_u[DEGREE], self.knots_u[self.nu]],
            [self.knots_v[DEGREE], self.knots_v[self.nv]],
        ]
    }

    /// The control points that `u` and `v` weigh: first row and column, and the 4 x 4 weights.
    fn weights(&self, u: f64, v: f64) -> (usize, usize, [f64; 4], [f64; 4]) {
        let [[u_low, u_high], [v_low, v_high]] = self.domain();
        let (u, v) = (u.clamp(u_low, u_high), v.clamp(v_low, v_high));
        let (i, nu) = basis_at(&self.knots_u, self.nu, u);
        let (j, nv) = basis_at(&self.knots_v, self.nv, v);
        (i, j, nu, nv)
    }

    /// The point of the surface at `(u, v)` (the parameters are held inside the domain).
    pub(crate) fn point(&self, u: f64, v: f64) -> [f64; 3] {
        let (i, j, nu, nv) = self.weights(u, v);
        let mut p = [0.0; 3];
        for (a, &wu) in nu.iter().enumerate() {
            for (b, &wv) in nv.iter().enumerate() {
                let c = self.points[(i + a) * self.nv + j + b];
                for k in 0..3 {
                    p[k] += wu * wv * c[k];
                }
            }
        }
        p
    }

    /// The point and the two partial derivatives at `(u, v)`.
    pub(crate) fn derivatives(&self, u: f64, v: f64) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let [[u_low, u_high], [v_low, v_high]] = self.domain();
        let (u, v) = (u.clamp(u_low, u_high), v.clamp(v_low, v_high));
        let span_u = find_span(&self.knots_u, self.nu, u);
        let span_v = find_span(&self.knots_v, self.nv, v);
        let (nu, du) = basis_with_derivative(&self.knots_u, span_u, u);
        let (nv, dv) = basis_with_derivative(&self.knots_v, span_v, v);
        let (i, j) = (span_u - DEGREE, span_v - DEGREE);
        let (mut p, mut pu, mut pv) = ([0.0; 3], [0.0; 3], [0.0; 3]);
        for a in 0..4 {
            for b in 0..4 {
                let c = self.points[(i + a) * self.nv + j + b];
                for k in 0..3 {
                    p[k] += nu[a] * nv[b] * c[k];
                    pu[k] += du[a] * nv[b] * c[k];
                    pv[k] += nu[a] * dv[b] * c[k];
                }
            }
        }
        (p, pu, pv)
    }

    /// The point of the surface nearest to `target`, found by Gauss-Newton from `(u, v)` with
    /// the parameters held inside the domain: its parameters and its distance from `target`.
    ///
    /// A step is halved (six times at most) until it does not take the point farther from
    /// `target`, so the distance only goes down; there is a fixed number of steps, so the result
    /// does not depend on how fast it converges. It is right when `(u, v)` is near the answer,
    /// as the parameters of a vertex of the mesh are.
    pub(crate) fn nearest(&self, target: [f64; 3], mut u: f64, mut v: f64) -> (f64, f64, f64) {
        const STEPS: usize = 12;
        let [[u_low, u_high], [v_low, v_high]] = self.domain();
        let squared = |p: [f64; 3]| {
            let d = [p[0] - target[0], p[1] - target[1], p[2] - target[2]];
            dot3(d, d)
        };
        u = u.clamp(u_low, u_high);
        v = v.clamp(v_low, v_high);
        let mut best = squared(self.point(u, v));
        for _ in 0..STEPS {
            let (p, pu, pv) = self.derivatives(u, v);
            let r = [p[0] - target[0], p[1] - target[1], p[2] - target[2]];
            let (a, b, c) = (dot3(pu, pu), dot3(pu, pv), dot3(pv, pv));
            let (f, g) = (-dot3(pu, r), -dot3(pv, r));
            let determinant = a * c - b * b;
            if determinant.abs() < 1e-30 {
                break;
            }
            let du = (f * c - g * b) / determinant;
            let dv = (a * g - b * f) / determinant;
            let mut scale = 1.0;
            let mut moved = false;
            for _ in 0..6 {
                let (nu, nv) = (
                    (u + scale * du).clamp(u_low, u_high),
                    (v + scale * dv).clamp(v_low, v_high),
                );
                let d = squared(self.point(nu, nv));
                if d <= best {
                    (u, v, best, moved) = (nu, nv, d, true);
                    break;
                }
                scale *= 0.5;
            }
            if !moved || (scale * du).abs() < 1e-14 && (scale * dv).abs() < 1e-14 {
                break;
            }
        }
        (u, v, best.sqrt())
    }

    /// The distinct knots along `u` and their multiplicities, as a STEP file lists them.
    pub(crate) fn knot_list_u(&self) -> (Vec<usize>, Vec<f64>) {
        knot_list(&self.knots_u)
    }

    /// The distinct knots along `v` and their multiplicities.
    pub(crate) fn knot_list_v(&self) -> (Vec<usize>, Vec<f64>) {
        knot_list(&self.knots_v)
    }

    /// The bytes of the surface, the same for the same surface (the knots and the points as
    /// little-endian numbers): what a test compares to say that two runs agree.
    #[cfg(test)]
    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(
            8 * (self.knots_u.len() + self.knots_v.len() + 3 * self.points.len()) + 16,
        );
        out.extend_from_slice(&(self.nu as u64).to_le_bytes());
        out.extend_from_slice(&(self.nv as u64).to_le_bytes());
        for k in self.knots_u.iter().chain(&self.knots_v) {
            out.extend_from_slice(&k.to_le_bytes());
        }
        for p in &self.points {
            for c in p {
                out.extend_from_slice(&c.to_le_bytes());
            }
        }
        out
    }
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn knot_list(knots: &[f64]) -> (Vec<usize>, Vec<f64>) {
    let mut multiplicities: Vec<usize> = Vec::new();
    let mut distinct: Vec<f64> = Vec::new();
    for &k in knots {
        if distinct.last().is_some_and(|&last| last == k) {
            *multiplicities.last_mut().expect("one for each knot") += 1;
        } else {
            distinct.push(k);
            multiplicities.push(1);
        }
    }
    (multiplicities, distinct)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A surface that is the graph z = x + 2y over the unit square (a plane, so every
    /// quantity is known): control points of a clamped cubic on a uniform grid are on the plane
    /// as well, because a cubic reproduces a linear function from its Greville abscissae.
    fn plane(nu: usize, nv: usize) -> BSplineSurface {
        let knots_u = clamped_uniform(nu, 0.0, 1.0);
        let knots_v = clamped_uniform(nv, 0.0, 1.0);
        let greville = |knots: &[f64], i: usize| (knots[i + 1] + knots[i + 2] + knots[i + 3]) / 3.0;
        let mut points = Vec::new();
        for i in 0..nu {
            for j in 0..nv {
                let (x, y) = (greville(&knots_u, i), greville(&knots_v, j));
                points.push([x, y, x + 2.0 * y]);
            }
        }
        BSplineSurface::new(knots_u, knots_v, nu, nv, points)
    }

    #[test]
    fn a_clamped_uniform_vector_starts_and_ends_with_four_equal_knots() {
        let k = clamped_uniform(7, 0.0, 1.0);
        assert_eq!(
            k,
            vec![0.0, 0.0, 0.0, 0.0, 0.25, 0.5, 0.75, 1.0, 1.0, 1.0, 1.0]
        );
        assert_eq!(k.len(), 7 + DEGREE + 1);
        assert_eq!(
            clamped_uniform(4, 2.0, 3.0),
            vec![2.0; 4]
                .into_iter()
                .chain(vec![3.0; 4])
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_basis_is_a_partition_of_unity() {
        let knots = clamped_uniform(9, 0.0, 1.0);
        for step in 0..=100 {
            let u = step as f64 / 100.0;
            let (_, n) = basis_at(&knots, 9, u);
            let sum: f64 = n.iter().sum();
            assert!((sum - 1.0).abs() < 1e-14, "u = {u}: {sum}");
            assert!(n.iter().all(|&x| x >= -1e-15));
        }
    }

    #[test]
    fn a_plane_is_reproduced_with_its_derivatives() {
        let s = plane(8, 6);
        for &(u, v) in &[
            (0.0, 0.0),
            (0.3, 0.7),
            (1.0, 1.0),
            (0.5, 0.5),
            (0.999, 0.01),
        ] {
            let (p, pu, pv) = s.derivatives(u, v);
            assert!(
                (p[0] - u).abs() < 1e-13
                    && (p[1] - v).abs() < 1e-13
                    && (p[2] - (u + 2.0 * v)).abs() < 1e-13,
                "{p:?} at {u},{v}"
            );
            assert!(
                (pu[0] - 1.0).abs() < 1e-12 && pu[1].abs() < 1e-12 && (pu[2] - 1.0).abs() < 1e-12,
                "{pu:?}"
            );
            assert!(
                pv[0].abs() < 1e-12 && (pv[1] - 1.0).abs() < 1e-12 && (pv[2] - 2.0).abs() < 1e-12,
                "{pv:?}"
            );
        }
    }

    #[test]
    fn the_derivatives_agree_with_differences() {
        // A curved surface: a bump.
        let (nu, nv) = (7, 7);
        let mut s = plane(nu, nv);
        for i in 0..nu {
            for j in 0..nv {
                s.points[i * nv + j][2] += ((i * 3 + j * 5) % 7) as f64 * 0.1;
            }
        }
        let h = 1e-6;
        for &(u, v) in &[(0.2, 0.3), (0.55, 0.9), (0.9, 0.1)] {
            let (_, pu, pv) = s.derivatives(u, v);
            let (a, b) = (s.point(u + h, v), s.point(u - h, v));
            let (c, d) = (s.point(u, v + h), s.point(u, v - h));
            for k in 0..3 {
                assert!((pu[k] - (a[k] - b[k]) / (2.0 * h)).abs() < 1e-6, "u {k}");
                assert!((pv[k] - (c[k] - d[k]) / (2.0 * h)).abs() < 1e-6, "v {k}");
            }
        }
    }

    #[test]
    fn the_nearest_point_of_a_plane_is_the_foot_point() {
        let s = plane(6, 6);
        // A point above (0.4, 0.6, 0.4 + 1.2 = 1.6) along the normal (-1, -2, 1)/sqrt(6).
        let foot = [0.4, 0.6, 1.6];
        let n = [-1.0 / 6f64.sqrt(), -2.0 / 6f64.sqrt(), 1.0 / 6f64.sqrt()];
        let target = [
            foot[0] + 0.1 * n[0],
            foot[1] + 0.1 * n[1],
            foot[2] + 0.1 * n[2],
        ];
        let (u, v, d) = s.nearest(target, 0.5, 0.5);
        assert!((u - 0.4).abs() < 1e-9 && (v - 0.6).abs() < 1e-9, "{u} {v}");
        assert!((d - 0.1).abs() < 1e-9, "{d}");
        // Outside the domain the nearest point is on its edge.
        let (u, _, _) = s.nearest([5.0, 0.5, 3.0], 0.9, 0.5);
        assert_eq!(u, 1.0);
    }

    #[test]
    fn knots_are_listed_with_their_multiplicities() {
        let s = plane(6, 5);
        let (m, k) = s.knot_list_u();
        assert_eq!(m, vec![4, 1, 1, 4]);
        assert_eq!(k.len(), 4);
        let (m, _) = s.knot_list_v();
        assert_eq!(m, vec![4, 1, 4]);
    }

    #[test]
    fn inserting_knots_keeps_the_ends_and_the_order() {
        let k = clamped_uniform(6, 0.0, 1.0);
        let more = with_inserted(&k, &[0.5, 0.1]);
        assert_eq!(more.len(), k.len() + 2);
        assert!(more.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(&more[..4], &[0.0; 4]);
        assert_eq!(&more[more.len() - 4..], &[1.0; 4]);
    }
}
