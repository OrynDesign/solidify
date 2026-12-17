// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The least-squares fit of a bicubic B-spline surface to the vertices of a patch.
//!
//! A vertex weighs the 16 control points around its parameters, so the normal equations are
//! banded and a surface of a few thousand control points is solved with a banded Cholesky
//! factorisation, in time and memory that grow with the number of control points and the
//! width of the grid, not with its square. A small fairness term (the second differences of
//! the control net) keeps the control points that no vertex weighs from wandering.
//!
//! [`fit_adaptive`] starts from a grid of 4 x 4 and inserts knots where the error is largest
//! until the largest distance of a vertex from the surface is within the tolerance or the
//! number of control points reaches its limit. The parameters of the vertices are corrected by
//! foot-point projection between the fits: the parametrisation a patch comes with is only a
//! first guess. Every loop has a fixed order and a fixed bound: the same input gives the same
//! surface to the last bit.

use super::surface::{BSplineSurface, DEGREE, basis_at, clamped_uniform, span_of, with_inserted};

/// A symmetric positive definite matrix with a band of `bw` diagonals below the main one,
/// the lower triangle row by row.
pub(super) struct Banded {
    n: usize,
    bw: usize,
    data: Vec<f64>,
}

impl Banded {
    pub(super) fn new(n: usize, bw: usize) -> Self {
        Self {
            n,
            bw,
            data: vec![0.0; n * (bw + 1)],
        }
    }

    /// Where entry `(i, j)` with `j <= i <= j + bw` lives.
    fn slot(&self, i: usize, j: usize) -> usize {
        i * (self.bw + 1) + self.bw + j - i
    }

    /// Adds `value` to entry `(i, j)` of the symmetric matrix (nothing is kept above the diagonal).
    pub(super) fn add(&mut self, i: usize, j: usize, value: f64) {
        let (i, j) = if j > i { (j, i) } else { (i, j) };
        debug_assert!(i - j <= self.bw, "outside the band");
        let slot = self.slot(i, j);
        self.data[slot] += value;
    }

    fn diagonal(&self, i: usize) -> f64 {
        self.data[self.slot(i, i)]
    }

    /// Replaces the matrix by its Cholesky factor `L` (`L L^T` is the matrix); false when a
    /// pivot is not positive. Column by column: the pivot, the column over it, and then what the column takes off the
    /// matrix that is left (every entry loses its terms one after the other in the order of the columns, as it would
    /// row by row, but the entries of a row are independent of each other, which a row at a time is not).
    pub(super) fn factor(&mut self) -> bool {
        let (n, bw) = (self.n, self.bw);
        let mut column: Vec<f64> = Vec::with_capacity(bw);
        for k in 0..n {
            let top = (k + bw).min(n - 1);
            let slot = self.slot(k, k);
            let sum = self.data[slot];
            if sum <= 0.0 || !sum.is_finite() {
                return false;
            }
            let pivot = sum.sqrt();
            self.data[slot] = pivot;
            column.clear();
            for i in k + 1..=top {
                let slot = self.slot(i, k);
                self.data[slot] /= pivot;
                column.push(self.data[slot]);
            }
            for i in k + 1..=top {
                let (first, last) = (self.slot(i, k + 1), self.slot(i, i));
                let from_row = column[i - k - 1];
                for (entry, &of_column) in self.data[first..=last].iter_mut().zip(&column) {
                    *entry -= from_row * of_column;
                }
            }
        }
        true
    }

    /// Solves `L L^T x = b` in place, `self` being the factor.
    pub(super) fn solve(&self, b: &mut [f64]) {
        let (n, bw) = (self.n, self.bw);
        for i in 0..n {
            let low = i.saturating_sub(bw);
            let mut sum = b[i];
            for (k, &bk) in b[low..i].iter().enumerate() {
                sum -= self.data[self.slot(i, low + k)] * bk;
            }
            b[i] = sum / self.data[self.slot(i, i)];
        }
        for i in (0..n).rev() {
            b[i] /= self.data[self.slot(i, i)];
            let low = i.saturating_sub(bw);
            for k in low..i {
                b[k] -= self.data[self.slot(i, k)] * b[i];
            }
        }
    }
}

/// How the control points are numbered: the direction with fewer control points runs fastest,
/// which keeps the band narrow.
#[derive(Clone, Copy)]
struct Numbering {
    nu: usize,
    nv: usize,
    transposed: bool,
}

impl Numbering {
    fn new(nu: usize, nv: usize) -> Self {
        Self {
            nu,
            nv,
            transposed: nv > nu,
        }
    }

    fn index(&self, i: usize, j: usize) -> usize {
        if self.transposed {
            j * self.nu + i
        } else {
            i * self.nv + j
        }
    }

    fn bandwidth(&self) -> usize {
        DEGREE * self.nu.min(self.nv) + DEGREE
    }
}

/// The points a surface is fitted to: the parameters and the position of each, and how much each
/// counts.
pub(crate) struct Data<'a> {
    pub uv: &'a [[f64; 2]],
    pub xyz: &'a [[f64; 3]],
    /// One weight per point, or none for all equal to one.
    pub weight: Option<&'a [f64]>,
}

/// Adds the quadratic form `weight * (sum of coef * x[index])^2` to `matrix`.
fn add_form(matrix: &mut Banded, terms: &[(usize, f64)], weight: f64) {
    for &(p, cp) in terms {
        for &(q, cq) in terms {
            if q <= p {
                matrix.add(p, q, weight * cp * cq);
            }
        }
    }
}

/// The surface with these knots that is nearest to the data in the least-squares sense, with a
/// fairness term `fairness` times the average weight of a control point; `None` when the
/// system cannot be solved.
pub(crate) fn fit_knots(
    data: &Data,
    knots_u: &[f64],
    knots_v: &[f64],
    fairness: f64,
) -> Option<BSplineSurface> {
    let (nu, nv) = (knots_u.len() - DEGREE - 1, knots_v.len() - DEGREE - 1);
    let n = nu * nv;
    let numbering = Numbering::new(nu, nv);
    let mut matrix = Banded::new(n, numbering.bandwidth());
    let mut rhs = [vec![0.0; n], vec![0.0; n], vec![0.0; n]];
    for (m, (&[u, v], x)) in data.uv.iter().zip(data.xyz).enumerate() {
        let weight = data.weight.map_or(1.0, |w| w[m]);
        let (i, wu) = basis_at(knots_u, nu, u.clamp(knots_u[DEGREE], knots_u[nu]));
        let (j, wv) = basis_at(knots_v, nv, v.clamp(knots_v[DEGREE], knots_v[nv]));
        let mut terms = [(0usize, 0.0f64); 16];
        for a in 0..4 {
            for b in 0..4 {
                terms[a * 4 + b] = (numbering.index(i + a, j + b), wu[a] * wv[b]);
            }
        }
        for &(p, cp) in &terms {
            for k in 0..3 {
                rhs[k][p] += weight * cp * x[k];
            }
            for &(q, cq) in &terms {
                if q <= p {
                    matrix.add(p, q, weight * cp * cq);
                }
            }
        }
    }
    let scale = (0..n).map(|i| matrix.diagonal(i)).sum::<f64>() / n as f64;
    if !(scale > 0.0 && scale.is_finite()) {
        return None;
    }
    let lambda = fairness * scale;
    for i in 0..nu {
        for j in 0..nv {
            if i + 2 < nu {
                let terms = [
                    (numbering.index(i, j), 1.0),
                    (numbering.index(i + 1, j), -2.0),
                    (numbering.index(i + 2, j), 1.0),
                ];
                add_form(&mut matrix, &terms, lambda);
            }
            if j + 2 < nv {
                let terms = [
                    (numbering.index(i, j), 1.0),
                    (numbering.index(i, j + 1), -2.0),
                    (numbering.index(i, j + 2), 1.0),
                ];
                add_form(&mut matrix, &terms, lambda);
            }
            if i + 1 < nu && j + 1 < nv {
                let terms = [
                    (numbering.index(i, j), 1.0),
                    (numbering.index(i + 1, j), -1.0),
                    (numbering.index(i, j + 1), -1.0),
                    (numbering.index(i + 1, j + 1), 1.0),
                ];
                add_form(&mut matrix, &terms, lambda);
            }
        }
    }
    // A hair on the diagonal keeps a control point that nothing weighs from being singular; if the
    // factorisation still fails the hair is made thicker, three times at most.
    let (base, saved) = (matrix.data.clone(), 1e-12 * scale);
    let mut jitter = saved;
    let mut factored = false;
    for _ in 0..4 {
        matrix.data.copy_from_slice(&base);
        for i in 0..n {
            matrix.add(i, i, jitter);
        }
        if matrix.factor() {
            factored = true;
            break;
        }
        jitter *= 1e3;
    }
    if !factored {
        return None;
    }
    for column in &mut rhs {
        matrix.solve(column);
    }
    let mut points = vec![[0.0; 3]; n];
    for i in 0..nu {
        for j in 0..nv {
            let p = numbering.index(i, j);
            points[i * nv + j] = [rhs[0][p], rhs[1][p], rhs[2][p]];
        }
    }
    if points.iter().flatten().any(|c| !c.is_finite()) {
        return None;
    }
    Some(BSplineSurface::new(
        knots_u.to_vec(),
        knots_v.to_vec(),
        nu,
        nv,
        points,
    ))
}

/// How an adaptive fit runs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Settings {
    /// The largest distance of a vertex from the surface that is accepted.
    pub tolerance: f64,
    /// Refinement stops when the surface has this many control points.
    pub max_control: usize,
    /// The weight of the fairness term (relative to the average weight of a control point).
    pub fairness: f64,
    /// Rounds of foot-point correction of the parameters between the fits.
    pub corrections: usize,
    /// The grid it starts from.
    pub start: (usize, usize),
    /// Refinement rounds at most.
    pub max_rounds: usize,
    /// Points from this index on count as reached within this many times the tolerance (the points of a fit that are no
    /// vertex of the mesh: the chords that the surface is asked to follow).
    pub loose: Option<(usize, f64)>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            tolerance: 1e-3,
            max_control: 1600,
            fairness: 1e-6,
            corrections: 2,
            start: (4, 4),
            max_rounds: 60,
            loose: None,
        }
    }
}

/// The result of an adaptive fit.
#[derive(Debug, Clone)]
pub(crate) struct Fitted {
    pub surface: BSplineSurface,
    /// The corrected parameters of the points.
    pub uv: Vec<[f64; 2]>,
    /// The distance of each point from the surface.
    pub distances: Vec<f64>,
    /// Is every distance within the tolerance?
    pub reached: bool,
    /// Rounds of refinement it took.
    pub rounds: usize,
}

/// Projects every point on `surface` from its parameters and returns the corrected parameters and
/// the distances.
fn project_all(
    surface: &BSplineSurface,
    uv: &[[f64; 2]],
    xyz: &[[f64; 3]],
) -> (Vec<[f64; 2]>, Vec<f64>) {
    let mut moved = Vec::with_capacity(uv.len());
    let mut distances = Vec::with_capacity(uv.len());
    for (p, x) in uv.iter().zip(xyz) {
        let (u, v, d) = surface.nearest(*x, p[0], p[1]);
        moved.push([u, v]);
        distances.push(d);
    }
    (moved, distances)
}

/// The spans of `knots` (a surface of `count` control points) that hold the most error: the
/// middles of the worst of them, at most a sixth of the spans, those holding more than a quarter
/// of the error of the worst, and none that is already narrow.
fn worst_spans(knots: &[f64], count: usize, params: &[f64], errors: &[f64]) -> (Vec<f64>, f64) {
    let mut mass = vec![0.0; count];
    for (&t, &e) in params.iter().zip(errors) {
        mass[span_of(knots, count, t)] += e;
    }
    let worst = mass.iter().copied().fold(0.0, f64::max);
    let mut order: Vec<usize> = (DEGREE..count).collect();
    order.sort_by(|&a, &b| mass[b].total_cmp(&mass[a]).then(a.cmp(&b)));
    let mut middles = Vec::new();
    for &k in order.iter().take((count / 6).max(1)) {
        if knots[k + 1] - knots[k] > 1e-6 && mass[k] > 0.25 * worst {
            middles.push(0.5 * (knots[k] + knots[k + 1]));
        }
    }
    (middles, worst)
}

/// Fits a surface to the points and refines it until every point is within the tolerance of it
/// (or the surface has [`Settings::max_control`] control points); `uv` are the first parameters of
/// the points. `None` when a system cannot be solved.
pub(crate) fn fit_adaptive(
    uv: &[[f64; 2]],
    xyz: &[[f64; 3]],
    settings: &Settings,
) -> Option<Fitted> {
    fit_adaptive_weighted(uv, xyz, None, settings)
}

/// [`fit_adaptive`] with a weight for each point.
pub(crate) fn fit_adaptive_weighted(
    uv: &[[f64; 2]],
    xyz: &[[f64; 3]],
    weight: Option<&[f64]>,
    settings: &Settings,
) -> Option<Fitted> {
    let knots_u = clamped_uniform(settings.start.0.max(DEGREE + 1), 0.0, 1.0);
    let knots_v = clamped_uniform(settings.start.1.max(DEGREE + 1), 0.0, 1.0);
    refine(knots_u, knots_v, uv, xyz, weight, settings)
}

/// [`fit_adaptive_weighted`] from the knots it is given instead of the grid of `settings.start`.
pub(crate) fn refine(
    mut knots_u: Vec<f64>,
    mut knots_v: Vec<f64>,
    uv: &[[f64; 2]],
    xyz: &[[f64; 3]],
    weight: Option<&[f64]>,
    settings: &Settings,
) -> Option<Fitted> {
    let mut uv = uv.to_vec();
    let mut rounds = 0;
    loop {
        let data = |uv: &[[f64; 2]]| -> Option<BSplineSurface> {
            fit_knots(
                &Data { uv, xyz, weight },
                &knots_u,
                &knots_v,
                settings.fairness,
            )
        };
        let mut surface = data(&uv)?;
        for _ in 0..settings.corrections {
            uv = project_all(&surface, &uv, xyz).0;
            surface = data(&uv)?;
        }
        let (moved, distances) = project_all(&surface, &uv, xyz);
        uv = moved;
        let worst = distances
            .iter()
            .enumerate()
            .map(|(m, &d)| match settings.loose {
                Some((from, factor)) if m >= from => d / factor,
                _ => d,
            })
            .fold(0.0, f64::max);
        let reached = worst <= settings.tolerance;
        let (nu, nv) = (surface.nu, surface.nv);
        if reached || nu * nv >= settings.max_control || rounds + 1 >= settings.max_rounds {
            return Some(Fitted {
                surface,
                uv,
                distances,
                reached,
                rounds: rounds + 1,
            });
        }
        // Where is the error: by span along u and along v.
        let squares: Vec<f64> = distances
            .iter()
            .enumerate()
            .map(|(m, d)| d * d * weight.map_or(1.0, |w| w[m]))
            .collect();
        let us: Vec<f64> = uv.iter().map(|p| p[0]).collect();
        let vs: Vec<f64> = uv.iter().map(|p| p[1]).collect();
        let (more_u, worst_u) = worst_spans(&knots_u, nu, &us, &squares);
        let (more_v, worst_v) = worst_spans(&knots_v, nv, &vs, &squares);
        let (refine_u, refine_v) = if worst_u >= worst_v {
            (true, worst_v > 0.7 * worst_u)
        } else {
            (worst_u > 0.7 * worst_v, true)
        };
        let mut changed = false;
        if refine_u && !more_u.is_empty() {
            knots_u = with_inserted(&knots_u, &more_u);
            changed = true;
        }
        if refine_v && !more_v.is_empty() {
            knots_v = with_inserted(&knots_v, &more_v);
            changed = true;
        }
        if !changed {
            return Some(Fitted {
                surface,
                uv,
                distances,
                reached,
                rounds: rounds + 1,
            });
        }
        rounds += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bumped plate z = f(x, y) over the unit square, sampled at the nodes of a jittered grid.
    pub(crate) fn bump_points(n: usize) -> (Vec<[f64; 2]>, Vec<[f64; 3]>) {
        let f = |x: f64, y: f64| {
            0.3 * (-((x - 0.5).powi(2) + (y - 0.4).powi(2)) / 0.05).exp()
                + 0.05 * (6.0 * x).sin() * (5.0 * y).cos()
        };
        let mut state = 12345u64;
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 33) as f64) / (1u64 << 31) as f64
        };
        let mut uv = Vec::new();
        let mut xyz = Vec::new();
        for i in 0..=n {
            for j in 0..=n {
                let mut x = i as f64 / n as f64;
                let mut y = j as f64 / n as f64;
                if i > 0 && i < n {
                    x += (next() - 0.5) * 0.4 / n as f64;
                }
                if j > 0 && j < n {
                    y += (next() - 0.5) * 0.4 / n as f64;
                }
                uv.push([x, y]);
                xyz.push([x, y, f(x, y)]);
            }
        }
        (uv, xyz)
    }

    #[test]
    #[allow(clippy::needless_range_loop)] // a dense matrix is clearer with its indices
    fn the_banded_solver_agrees_with_a_dense_one() {
        // A random-looking positive definite band matrix (diagonally dominant).
        let (n, bw) = (9, 3);
        let mut dense = vec![vec![0.0; n]; n];
        let mut band = Banded::new(n, bw);
        for i in 0..n {
            for j in i.saturating_sub(bw)..=i {
                let v = if i == j {
                    10.0 + i as f64
                } else {
                    ((i * 7 + j * 3) % 5) as f64 * 0.5 - 1.0
                };
                dense[i][j] = v;
                dense[j][i] = v;
                band.add(i, j, v);
            }
        }
        let b: Vec<f64> = (0..n).map(|i| (i as f64).sin() + 2.0).collect();
        // Gaussian elimination.
        let mut a = dense.clone();
        let mut x = b.clone();
        for c in 0..n {
            for r in c + 1..n {
                let f = a[r][c] / a[c][c];
                for k in c..n {
                    a[r][k] -= f * a[c][k];
                }
                x[r] -= f * x[c];
            }
        }
        for r in (0..n).rev() {
            for k in r + 1..n {
                x[r] -= a[r][k] * x[k];
            }
            x[r] /= a[r][r];
        }
        assert!(band.factor());
        let mut y = b.clone();
        band.solve(&mut y);
        for (p, q) in x.iter().zip(&y) {
            assert!((p - q).abs() < 1e-12, "{p} {q}");
        }
    }

    /// The factorisation as it was written before, row by row: the new one must give the same bits.
    fn factor_by_rows(matrix: &mut Banded) -> bool {
        let (n, bw) = (matrix.n, matrix.bw);
        for i in 0..n {
            let low = i.saturating_sub(bw);
            for j in low..=i {
                let mut sum = matrix.data[matrix.slot(i, j)];
                let first = low.max(j.saturating_sub(bw));
                for k in first..j {
                    sum -= matrix.data[matrix.slot(i, k)] * matrix.data[matrix.slot(j, k)];
                }
                let slot = matrix.slot(i, j);
                if i == j {
                    if sum <= 0.0 || !sum.is_finite() {
                        return false;
                    }
                    matrix.data[slot] = sum.sqrt();
                } else {
                    let pivot = matrix.data[matrix.slot(j, j)];
                    matrix.data[slot] = sum / pivot;
                }
            }
        }
        true
    }

    #[test]
    fn the_factor_has_the_same_bits_whatever_the_size_and_the_band_and_fails_where_it_failed() {
        let mut seed = 3u64;
        let mut random = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        // Bands wider and narrower than the matrix; scales of a thousandth to a thousand; one that is not positive
        // definite (a diagonal too small) and one with a diagonal that is NaN.
        for (n, bw, scale, diagonal) in [
            (1, 0, 1.0, 5.0),
            (2, 1, 1.0, 5.0),
            (9, 3, 1e-3, 4.0),
            (40, 7, 1.0, 3.0),
            (40, 60, 1e3, 3.0),
            (120, 16, 1.0, 2.2),
            (60, 12, 1.0, 0.05),
            (30, 5, 1.0, f64::NAN),
        ] {
            let mut matrix = Banded::new(n, bw);
            for i in 0..n {
                for j in i.saturating_sub(bw)..=i {
                    let v = if i == j { diagonal } else { random() };
                    matrix.add(i, j, scale * v);
                }
            }
            let mut by_rows = Banded {
                n,
                bw,
                data: matrix.data.clone(),
            };
            let (done, by_rows_done) = (matrix.factor(), factor_by_rows(&mut by_rows));
            assert_eq!(done, by_rows_done, "n {n} band {bw}");
            if done {
                let bits = |m: &Banded| m.data.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
                assert_eq!(bits(&matrix), bits(&by_rows), "n {n} band {bw}");
            }
        }
    }

    #[test]
    fn a_matrix_that_is_not_positive_definite_is_refused() {
        let mut band = Banded::new(2, 1);
        band.add(0, 0, 1.0);
        band.add(1, 1, 1.0);
        band.add(1, 0, 2.0);
        assert!(!band.factor());
    }

    #[test]
    fn a_plane_is_fitted_exactly() {
        let mut uv = Vec::new();
        let mut xyz = Vec::new();
        for i in 0..12 {
            for j in 0..12 {
                let (u, v) = (i as f64 / 11.0, j as f64 / 11.0);
                uv.push([u, v]);
                xyz.push([3.0 * u + 1.0, -2.0 * v, 0.5 * u + v]);
            }
        }
        let surface = fit_knots(
            &Data {
                uv: &uv,
                xyz: &xyz,
                weight: None,
            },
            &clamped_uniform(5, 0.0, 1.0),
            &clamped_uniform(4, 0.0, 1.0),
            0.0,
        )
        .expect("solvable");
        for (p, x) in uv.iter().zip(&xyz) {
            let s = surface.point(p[0], p[1]);
            let d = ((s[0] - x[0]).powi(2) + (s[1] - x[1]).powi(2) + (s[2] - x[2]).powi(2)).sqrt();
            assert!(d < 1e-9, "{d}");
        }
        // The fairness term pulls a little (the net of a plane on a clamped grid is not evenly
        // spaced at the ends, so it has second differences): well below the tolerances of a fit.
        let faired = fit_knots(
            &Data {
                uv: &uv,
                xyz: &xyz,
                weight: None,
            },
            &clamped_uniform(5, 0.0, 1.0),
            &clamped_uniform(4, 0.0, 1.0),
            1e-6,
        )
        .expect("solvable");
        for (p, x) in uv.iter().zip(&xyz) {
            let s = faired.point(p[0], p[1]);
            let d = ((s[0] - x[0]).powi(2) + (s[1] - x[1]).powi(2) + (s[2] - x[2]).powi(2)).sqrt();
            assert!(d < 1e-5, "{d}");
        }
    }

    #[test]
    fn the_fit_refines_until_the_tolerance_is_met() {
        let (uv, xyz) = bump_points(24);
        let settings = Settings {
            tolerance: 5e-4,
            ..Settings::default()
        };
        let fit = fit_adaptive(&uv, &xyz, &settings).expect("fits");
        assert!(
            fit.reached,
            "{:?}",
            fit.distances.iter().copied().fold(0.0, f64::max)
        );
        assert!(fit.distances.iter().all(|&d| d <= 5e-4));
        // Far fewer control points than points.
        assert!(
            fit.surface.nu * fit.surface.nv < xyz.len() / 2,
            "{} {}",
            fit.surface.nu,
            fit.surface.nv
        );
        // A looser tolerance needs fewer control points.
        let loose = fit_adaptive(
            &uv,
            &xyz,
            &Settings {
                tolerance: 5e-3,
                ..settings
            },
        )
        .expect("fits");
        assert!(loose.reached);
        assert!(loose.surface.nu * loose.surface.nv <= fit.surface.nu * fit.surface.nv);
    }

    #[test]
    fn the_fit_stops_at_the_limit_and_says_so() {
        let (uv, xyz) = bump_points(24);
        let settings = Settings {
            tolerance: 1e-9,
            max_control: 100,
            ..Settings::default()
        };
        let fit = fit_adaptive(&uv, &xyz, &settings).expect("fits");
        assert!(!fit.reached);
        assert!(fit.surface.nu * fit.surface.nv >= 100);
    }

    #[test]
    fn points_from_an_index_on_may_be_farther_from_the_surface_than_the_tolerance() {
        // A plane sampled on a grid, and four points 3e-3 above it. Strict, the fit refines until the surface goes
        // up to them; with five times the tolerance for them it stops with the grid it starts from.
        let height = |u: f64, v: f64| 0.1 * u + 0.2 * v;
        let (mut uv, mut xyz) = (Vec::new(), Vec::new());
        for i in 0..=8 {
            for j in 0..=8 {
                let (u, v) = (f64::from(i) / 8.0, f64::from(j) / 8.0);
                uv.push([u, v]);
                xyz.push([u, v, height(u, v)]);
            }
        }
        let grid = uv.len();
        for (u, v) in [(0.31, 0.27), (0.62, 0.71), (0.45, 0.13), (0.8, 0.5)] {
            uv.push([u, v]);
            xyz.push([u, v, height(u, v) + 3e-3]);
        }
        let settings = Settings::default();
        let strict = fit_adaptive(&uv, &xyz, &settings).expect("fits");
        assert!(!strict.reached || strict.surface.nu * strict.surface.nv > 16);
        let loose = Settings {
            loose: Some((grid, 5.0)),
            ..settings
        };
        let fit = fit_adaptive(&uv, &xyz, &loose).expect("fits");
        assert!(fit.reached);
        assert_eq!((fit.surface.nu, fit.surface.nv), (4, 4));
        assert!(fit.distances[grid..].iter().all(|&d| d > 1e-3 && d <= 5e-3));
        // Started from the knots of that fit, the refinement is the same fit, whatever the loose points say.
        let again = refine(
            fit.surface.knots_u.clone(),
            fit.surface.knots_v.clone(),
            &uv,
            &xyz,
            None,
            &loose,
        )
        .expect("fits");
        assert_eq!(again.surface.to_bytes(), fit.surface.to_bytes());
    }

    #[test]
    fn the_same_points_give_the_same_surface_to_the_last_bit() {
        let (uv, xyz) = bump_points(20);
        let settings = Settings::default();
        let a = fit_adaptive(&uv, &xyz, &settings).expect("fits");
        let b = fit_adaptive(&uv, &xyz, &settings).expect("fits");
        assert_eq!(a.surface.to_bytes(), b.surface.to_bytes());
        assert_eq!(a.uv, b.uv);
    }

    #[test]
    fn weights_pull_the_surface_towards_the_heavier_points() {
        // Two groups of points at the same place with different heights: the heavier group wins.
        let mut uv = Vec::new();
        let mut xyz = Vec::new();
        let mut weight = Vec::new();
        for i in 0..8 {
            for j in 0..8 {
                let (u, v) = (i as f64 / 7.0, j as f64 / 7.0);
                for (h, w) in [(0.0, 1.0), (1.0, 9.0)] {
                    uv.push([u, v]);
                    xyz.push([u, v, h]);
                    weight.push(w);
                }
            }
        }
        let surface = fit_knots(
            &Data {
                uv: &uv,
                xyz: &xyz,
                weight: Some(&weight),
            },
            &clamped_uniform(4, 0.0, 1.0),
            &clamped_uniform(4, 0.0, 1.0),
            1e-6,
        )
        .expect("solvable");
        let z = surface.point(0.5, 0.5)[2];
        assert!((z - 0.9).abs() < 1e-6, "{z}");
    }
}
