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

/// [`find_span`] for a parameter that is likely to be in the span `near` (the one of the parameter before it in a search).
fn find_span_from(knots: &[f64], count: usize, u: f64, near: usize) -> usize {
    // Only the span of `u` has `knots[k] <= u < knots[k + 1]`, once `u` is inside the domain.
    if u > knots[DEGREE] && knots[near] <= u && u < knots[near + 1] {
        near
    } else {
        find_span(knots, count, u)
    }
}

/// The four cubic basis functions that are not zero at `u` in `span`, and the three quadratic ones that they are made
/// of (the Cox-de Boor recursion, one line for each of its three steps, so that nothing is left to loops and arrays).
pub(crate) fn cubic(knots: &[f64], span: usize, u: f64) -> ([f64; 4], [f64; 3]) {
    let ratio = |n: f64, denominator: f64| {
        if denominator != 0.0 {
            n / denominator
        } else {
            0.0
        }
    };
    let (l1, r1) = (u - knots[span], knots[span + 1] - u);
    let (l2, r2) = (u - knots[span - 1], knots[span + 2] - u);
    let (l3, r3) = (u - knots[span - 2], knots[span + 3] - u);
    let q = ratio(1.0, r1 + l1);
    let (a0, a1) = (0.0 + r1 * q, l1 * q);
    let (q0, q1) = (ratio(a0, r1 + l2), ratio(a1, r2 + l1));
    let lower = [0.0 + r1 * q0, l2 * q0 + r2 * q1, l1 * q1];
    let (p0, p1, p2) = (
        ratio(lower[0], r1 + l3),
        ratio(lower[1], r2 + l2),
        ratio(lower[2], r3 + l1),
    );
    let n = [0.0 + r1 * p0, l3 * p0 + r2 * p1, l2 * p1 + r3 * p2, l1 * p2];
    (n, lower)
}

/// The derivatives of the four cubic basis functions of `span`, from the quadratic ones (`lower`).
fn derivative(knots: &[f64], span: usize, lower: [f64; 3]) -> [f64; 4] {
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
    d
}

/// The non-zero basis functions of `knots` at `u` for `count` control points: the first control
/// point they belong to and the four values.
pub(crate) fn basis_at(knots: &[f64], count: usize, u: f64) -> (usize, [f64; 4]) {
    let span = find_span(knots, count, u);
    (span - DEGREE, cubic(knots, span, u).0)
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

/// What the evaluation of a surface at one `(u, v)` shares between the point and its derivatives: the spans that hold the
/// parameters and the cubic basis functions there, with the quadratic ones that the derivatives are made of.
struct Place {
    span_u: usize,
    span_v: usize,
    nu: [f64; 4],
    nv: [f64; 4],
    lower_u: [f64; 3],
    lower_v: [f64; 3],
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

    /// Where `(u, v)` falls on the grid (the parameters are held inside the domain) and the basis functions there;
    /// `near` is the place of parameters close to them, if there is one.
    fn place(&self, u: f64, v: f64, near: Option<&Place>) -> Place {
        let [[u_low, u_high], [v_low, v_high]] = self.domain();
        let (u, v) = (u.clamp(u_low, u_high), v.clamp(v_low, v_high));
        let (near_u, near_v) = near.map_or((DEGREE, DEGREE), |at| (at.span_u, at.span_v));
        let (span_u, span_v) = (
            find_span_from(&self.knots_u, self.nu, u, near_u),
            find_span_from(&self.knots_v, self.nv, v, near_v),
        );
        let ((nu, lower_u), (nv, lower_v)) = (
            cubic(&self.knots_u, span_u, u),
            cubic(&self.knots_v, span_v, v),
        );
        Place {
            span_u,
            span_v,
            nu,
            nv,
            lower_u,
            lower_v,
        }
    }

    /// The point of the surface at `(u, v)` (the parameters are held inside the domain).
    pub(crate) fn point(&self, u: f64, v: f64) -> [f64; 3] {
        self.point_at(&self.place(u, v, None))
    }

    fn point_at(&self, at: &Place) -> [f64; 3] {
        let (i, j) = (at.span_u - DEGREE, at.span_v - DEGREE);
        let mut p = [0.0; 3];
        for (a, &wu) in at.nu.iter().enumerate() {
            let row = &self.points[(i + a) * self.nv + j..][..4];
            for (c, &wv) in row.iter().zip(&at.nv) {
                for k in 0..3 {
                    p[k] += wu * wv * c[k];
                }
            }
        }
        p
    }

    /// The point and the two partial derivatives at `(u, v)`.
    pub(crate) fn derivatives(&self, u: f64, v: f64) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let at = self.place(u, v, None);
        let (pu, pv) = self.tangents_at(&at);
        (self.point_at(&at), pu, pv)
    }

    /// The two partial derivatives at a place.
    fn tangents_at(&self, at: &Place) -> ([f64; 3], [f64; 3]) {
        let du = derivative(&self.knots_u, at.span_u, at.lower_u);
        let dv = derivative(&self.knots_v, at.span_v, at.lower_v);
        let (i, j) = (at.span_u - DEGREE, at.span_v - DEGREE);
        let (mut pu, mut pv) = ([0.0; 3], [0.0; 3]);
        for (a, (&du_a, &nu_a)) in du.iter().zip(&at.nu).enumerate() {
            let row = &self.points[(i + a) * self.nv + j..][..4];
            for (b, c) in row.iter().enumerate() {
                for k in 0..3 {
                    pu[k] += du_a * at.nv[b] * c[k];
                    pv[k] += nu_a * dv[b] * c[k];
                }
            }
        }
        (pu, pv)
    }

    /// The point of the surface nearest to `target`, found by Gauss-Newton from `(u, v)` with
    /// the parameters held inside the domain: its parameters and its distance from `target`.
    ///
    /// A step is halved (six times at most) until it does not take the point farther from
    /// `target`, so the distance only goes down; there is a fixed number of steps, so the result
    /// does not depend on how fast it converges. It is right when `(u, v)` is near the answer,
    /// as the parameters of a vertex of the mesh are.
    pub(crate) fn nearest(&self, target: [f64; 3], u: f64, v: f64) -> (f64, f64, f64) {
        let (u, v, distance, _) = self.nearest_from(target, u, v);
        (u, v, distance)
    }

    /// Where a search for the point nearest to `target` starts: the place at `(u, v)`, its point and the square of its
    /// distance from `target`.
    fn begin(&self, target: [f64; 3], u: f64, v: f64) -> (Place, [f64; 3], f64) {
        let here = self.place(u, v, None);
        let p = self.point_at(&here);
        (here, p, squared(p, target))
    }

    /// The point of the surface at `(u, v)` (held inside the domain) and its distance from `target`: where
    /// [`BSplineSurface::nearest`] starts, and the farthest it can end up (the distance only goes down).
    pub(crate) fn start_from(&self, target: [f64; 3], u: f64, v: f64) -> ([f64; 3], f64) {
        let (_, p, best) = self.begin(target, u, v);
        (p, best.sqrt())
    }

    /// The distance that [`BSplineSurface::nearest`] gives when it is more than `floor`; otherwise `floor` or less (the
    /// search is not made when the point it starts from is within `floor`, since it ends no farther). For a largest of
    /// distances (`worst.max(nearest_beyond(.., worst))`) or a test that one is more than `floor`.
    pub(crate) fn nearest_beyond(&self, target: [f64; 3], u: f64, v: f64, floor: f64) -> f64 {
        let (_, reach) = self.start_from(target, u, v);
        if reach <= floor {
            floor
        } else {
            self.nearest(target, u, v).2
        }
    }

    /// [`BSplineSurface::nearest`], and the point of the surface at `(u, v)` that the search starts from.
    pub(crate) fn nearest_from(
        &self,
        target: [f64; 3],
        mut u: f64,
        mut v: f64,
    ) -> (f64, f64, f64, [f64; 3]) {
        const STEPS: usize = 12;
        let [[u_low, u_high], [v_low, v_high]] = self.domain();
        u = u.clamp(u_low, u_high);
        v = v.clamp(v_low, v_high);
        let (mut here, mut p, mut best) = self.begin(target, u, v);
        let start = p;
        for _ in 0..STEPS {
            let (pu, pv) = self.tangents_at(&here);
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
                let there = self.place(nu, nv, Some(&here));
                let q = self.point_at(&there);
                let d = squared(q, target);
                if d <= best {
                    (u, v, best, moved, here, p) = (nu, nv, d, true, there, q);
                    break;
                }
                scale *= 0.5;
            }
            if !moved || (scale * du).abs() < 1e-14 && (scale * dv).abs() < 1e-14 {
                break;
            }
        }
        (u, v, best.sqrt(), start)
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

/// The square of the distance between `p` and `target`.
fn squared(p: [f64; 3], target: [f64; 3]) -> f64 {
    let d = [p[0] - target[0], p[1] - target[1], p[2] - target[2]];
    dot3(d, d)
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

    // The evaluation as it was written before the basis was unrolled and the places reused: loops and arrays, the
    // point and the derivatives each from the start. The fast code must give the same bits, not nearly the same.
    fn plain_basis(knots: &[f64], span: usize, u: f64, degree: usize) -> [f64; 4] {
        let mut n = [0.0; 4];
        n[0] = 1.0;
        let (mut left, mut right) = ([0.0; 4], [0.0; 4]);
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

    fn plain_derivatives(s: &BSplineSurface, u: f64, v: f64) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let [[u_low, u_high], [v_low, v_high]] = s.domain();
        let (u, v) = (u.clamp(u_low, u_high), v.clamp(v_low, v_high));
        let (span_u, span_v) = (
            find_span(&s.knots_u, s.nu, u),
            find_span(&s.knots_v, s.nv, v),
        );
        let with_derivative = |knots: &[f64], span: usize, t: f64| {
            let n = plain_basis(knots, span, t, DEGREE);
            let lower = plain_basis(knots, span, t, DEGREE - 1);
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
        };
        let (nu, du) = with_derivative(&s.knots_u, span_u, u);
        let (nv, dv) = with_derivative(&s.knots_v, span_v, v);
        let (i, j) = (span_u - DEGREE, span_v - DEGREE);
        let (mut p, mut pu, mut pv) = ([0.0; 3], [0.0; 3], [0.0; 3]);
        for a in 0..4 {
            for b in 0..4 {
                let c = s.points[(i + a) * s.nv + j + b];
                for k in 0..3 {
                    p[k] += nu[a] * nv[b] * c[k];
                    pu[k] += du[a] * nv[b] * c[k];
                    pv[k] += nu[a] * dv[b] * c[k];
                }
            }
        }
        (p, pu, pv)
    }

    fn plain_nearest(
        s: &BSplineSurface,
        target: [f64; 3],
        mut u: f64,
        mut v: f64,
    ) -> (f64, f64, f64) {
        let [[u_low, u_high], [v_low, v_high]] = s.domain();
        let squared = |p: [f64; 3]| {
            let d = [p[0] - target[0], p[1] - target[1], p[2] - target[2]];
            dot3(d, d)
        };
        u = u.clamp(u_low, u_high);
        v = v.clamp(v_low, v_high);
        let mut best = squared(plain_point(s, u, v));
        for _ in 0..12 {
            let (p, pu, pv) = plain_derivatives(s, u, v);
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
                let d = squared(plain_point(s, nu, nv));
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

    fn plain_point(s: &BSplineSurface, u: f64, v: f64) -> [f64; 3] {
        let [[u_low, u_high], [v_low, v_high]] = s.domain();
        let (u, v) = (u.clamp(u_low, u_high), v.clamp(v_low, v_high));
        let (span_u, span_v) = (
            find_span(&s.knots_u, s.nu, u),
            find_span(&s.knots_v, s.nv, v),
        );
        let (nu, nv) = (
            plain_basis(&s.knots_u, span_u, u, DEGREE),
            plain_basis(&s.knots_v, span_v, v, DEGREE),
        );
        let (i, j) = (span_u - DEGREE, span_v - DEGREE);
        let mut p = [0.0; 3];
        for (a, &wu) in nu.iter().enumerate() {
            for (b, &wv) in nv.iter().enumerate() {
                let c = s.points[(i + a) * s.nv + j + b];
                for k in 0..3 {
                    p[k] += wu * wv * c[k];
                }
            }
        }
        p
    }

    #[test]
    fn the_evaluation_gives_the_same_bits_as_the_plain_one_on_a_bump_of_any_size_and_turn() {
        // A bump over uneven knots (one double, one near the end), turned, moved and scaled; parameters inside and
        // outside the domain, on the knots and between them; targets near, far and very near the surface.
        let (nu, nv) = (10, 8);
        let knots_u = with_inserted(
            &with_inserted(&clamped_uniform(nu - 3, 0.0, 1.0), &[0.3, 0.3]),
            &[0.97],
        );
        let knots_v = with_inserted(&clamped_uniform(nv - 1, 0.0, 1.0), &[0.41]);
        let (c, s) = (0.8f64.cos(), 0.8f64.sin());
        let mut seed = 12345u64;
        let mut random = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let bits = |p: [f64; 3]| p.map(f64::to_bits);
        for size in [0.1, 1.0, 10.0] {
            let mut points = Vec::new();
            for i in 0..nu {
                for j in 0..nv {
                    let (x, y) = (i as f64 / 9.0, j as f64 / 7.0);
                    let z = 0.3 * (3.0 * x).sin() * (2.0 * y).cos() + 0.05 * random();
                    let (x1, z1) = (c * x + s * z, c * z - s * x);
                    let (y2, z2) = (c * y - s * z1, c * z1 + s * y);
                    points.push([size * (x1 + 3.0), size * (y2 - 1.0), size * (z2 + 0.5)]);
                }
            }
            let surface = BSplineSurface::new(knots_u.clone(), knots_v.clone(), nu, nv, points);
            let knots = [0.0, 0.3, 0.41, 0.5, 0.97, 1.0];
            for step in 0..436 {
                let (u, v) = if step < 36 {
                    (knots[step % 6], knots[step / 6])
                } else {
                    (1.4 * random() - 0.2, 1.4 * random() - 0.2)
                };
                let (new, old) = (surface.derivatives(u, v), plain_derivatives(&surface, u, v));
                assert_eq!(
                    [bits(new.0), bits(new.1), bits(new.2)],
                    [bits(old.0), bits(old.1), bits(old.2)],
                    "derivatives at {u} {v}"
                );
                assert_eq!(
                    bits(surface.point(u, v)),
                    bits(plain_point(&surface, u, v)),
                    "point at {u} {v}"
                );
            }
            for step in 0..300 {
                let on = surface.point(random(), random());
                let reach = size * [0.001, 0.2, 3.0][step % 3] * (random() - 0.5);
                let target = on.map(|x| x + reach * (random() + 0.5));
                let (u, v) = (1.4 * random() - 0.2, 1.4 * random() - 0.2);
                let (new, old) = (
                    surface.nearest(target, u, v),
                    plain_nearest(&surface, target, u, v),
                );
                assert_eq!(
                    [new.0.to_bits(), new.1.to_bits(), new.2.to_bits()],
                    [old.0.to_bits(), old.1.to_bits(), old.2.to_bits()],
                    "size {size}: the nearest point to {target:?} from {u} {v}"
                );
                // The search ends no farther than it starts.
                let (_, reach) = surface.start_from(target, u, v);
                assert!(reach >= old.2, "{reach} {}", old.2);
                // From where it has ended it starts as far as it ended, so a floor just under that is beyond: the search
                // is made and finds the distance again.
                let (_, reach_again) = surface.start_from(target, old.0, old.1);
                assert_eq!(reach_again.to_bits(), old.2.to_bits());
                let again = surface.nearest(target, old.0, old.1).2;
                for just_under in [1.0 - 1e-3, 1.0 - 1e-6] {
                    let floor = just_under * again;
                    let beyond = surface.nearest_beyond(target, old.0, old.1, floor);
                    assert!(
                        again == 0.0 || beyond.to_bits() == again.to_bits(),
                        "floor {floor}, distance {again}"
                    );
                }
                // A floor below, at and above the distance: the number is the distance where it is beyond the floor,
                // and a largest taken with it is the largest of the distances.
                for floor in [0.0, 0.5 * old.2, old.2, 2.0 * old.2] {
                    let beyond = surface.nearest_beyond(target, u, v, floor);
                    assert_eq!(beyond > floor, old.2 > floor, "floor {floor}");
                    if old.2 > floor {
                        assert_eq!(beyond.to_bits(), old.2.to_bits(), "floor {floor}");
                    }
                    assert_eq!(
                        floor.max(beyond).to_bits(),
                        floor.max(old.2).to_bits(),
                        "floor {floor}"
                    );
                }
            }
        }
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
