// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The torus of a strip of tube that turns little about the axis of its ring: a fillet along a short arc of a circle (a
//! fillet of 0.5 mm along 6 degrees of a ring of 19.5 mm). The normals of such a patch are nearly all square to the
//! direction of the tube, so the line that meets them all (what [`crate::fit`] takes for the axis) is that direction and
//! not the axis of the ring: the tube is a straight one, bent by a little, and the guess is made that way. The tube is
//! fitted as a cylinder (its axis comes from the normals, the circle across it from the corners); how far its corners are
//! off that cylinder, by where they are along it and round it, is the bend (a linear fit: a point of a tube that bends by
//! `k` is off the straight one by `k . e s^2 / 2` along the direction `e` round the tube, `s` along it); the axis of the
//! ring is square to the tube and to the bend, and its radius is the inverse of the bend. A least squares fit in the
//! numbers of the tube then makes the guess exact ([`refine`]).

use std::cell::Cell;

use crate::cylinder::{fit_circle, frame_of};
use crate::validate::{cross, dot, norm, sub};

/// The first guess of [`thin_torus`]: the numbers of the torus that the `points` of a straight tube along `tube` (a unit
/// vector) bent by a little fit: the axis of the ring, a point of it (the middle of the ring), the radius of the ring and
/// the radius of the tube, in the order that [`crate::fit`] keeps the torus in. `None` when the tube is not bent that the
/// points can tell.
fn linear_bend(points: &[[f64; 3]], tube: [f64; 3]) -> Option<[f64; 8]> {
    if points.len() < 7 {
        return None;
    }
    let count = points.len() as f64;
    let mean: [f64; 3] = std::array::from_fn(|i| points.iter().map(|p| p[i]).sum::<f64>() / count);
    let (e1, e2) = frame_of(tube);
    // The circle across the tube, in the plane square to it.
    let across: Vec<[f64; 2]> = points
        .iter()
        .map(|&x| {
            let d = sub(x, mean);
            [dot(d, e1), dot(d, e2)]
        })
        .collect();
    let (cx, cy, radius) = fit_circle(&across)?;
    // How far every corner is off that circle, round the tube and along it.
    let along: Vec<f64> = points.iter().map(|&x| dot(sub(x, mean), tube)).collect();
    let middle = along.iter().sum::<f64>() / count;
    let mut a = [[0.0f64; 6]; 6];
    let mut b = [0.0f64; 6];
    for (&[x, y], &s) in across.iter().zip(&along) {
        let (dx, dy) = (x - cx, y - cy);
        let round = dx.hypot(dy);
        if round < 1e-12 {
            continue;
        }
        let (c, d) = (dx / round, dy / round);
        let s = s - middle;
        // A shift of the tube, a tilt of it and a bend: each along `e`.
        let row = [c, d, s * c, s * d, 0.5 * s * s * c, 0.5 * s * s * d];
        let off = round - radius;
        for i in 0..6 {
            b[i] += row[i] * off;
            for j in 0..6 {
                a[i][j] += row[i] * row[j];
            }
        }
    }
    let [shift_x, shift_y, tilt_x, tilt_y, bend_x, bend_y] = solve_n(a, b)?;
    let shift: [f64; 3] = std::array::from_fn(|i| shift_x * e1[i] + shift_y * e2[i]);
    let tilt: [f64; 3] = std::array::from_fn(|i| tilt_x * e1[i] + tilt_y * e2[i]);
    let bend: [f64; 3] = std::array::from_fn(|i| bend_x * e1[i] + bend_y * e2[i]);
    // The tube as it runs through the middle of the corners: its direction, and the bend across it.
    let direction: [f64; 3] = std::array::from_fn(|i| tube[i] + tilt[i]);
    let direction = direction.map(|c| c / norm(direction));
    let bend: [f64; 3] = std::array::from_fn(|i| bend[i] - dot(bend, direction) * direction[i]);
    let curvature = norm(bend);
    if !curvature.is_finite() || curvature < 1e-12 {
        return None;
    }
    let toward = bend.map(|c| c / curvature);
    let ring = 1.0 / curvature;
    let core: [f64; 3] =
        std::array::from_fn(|i| mean[i] + e1[i] * cx + e2[i] * cy + shift[i] + tube[i] * middle);
    let axis = cross(direction, toward);
    let axis = axis.map(|c| c / norm(axis));
    let centre: [f64; 3] = std::array::from_fn(|i| core[i] + toward[i] * ring);
    let mut p = [0.0; 8];
    p[..3].copy_from_slice(&axis);
    p[3..6].copy_from_slice(&centre);
    p[6] = ring;
    p[7] = radius;
    p.iter().all(|c| c.is_finite()).then_some(p)
}

/// A strip of tube is within this share of the radius of its tube of the first guess of [`linear_bend`] at every one of its
/// corners: the guess leaves out what grows with the square of the bend, and that is little for a strip that is one; a patch
/// that is no tube is far off it and is not fitted further.
const GUESS_WITHIN_TUBE: f64 = 0.1;

/// The numbers of the torus that the `points` of a straight tube along `tube` (a unit vector) bent by a little fit, to the
/// precision of the points: the axis of the ring, a point of it (the middle of the ring), the radius of the ring and the
/// radius of the tube, in the order that [`crate::fit`] keeps the torus in; when it is a ring and every one of the `points`
/// is within `reach` of it. The guess of [`linear_bend`] is made exact by a least squares fit of the numbers that the points
/// can tell: the tube through the middle of them (a point across it and the direction), its radius and the bend (a curvature
/// across it). The numbers of the ring itself are not fitted: a ring of 19.5 for one of 20.5 is 0.0008 off over a patch of
/// two millimetres, and the centre and the radius of the ring can trade that between them for dozens of steps; the bend is
/// what the points tell, and it is a number that the fit finds in a few. `None` when the tube is not bent that the points can
/// tell. `work` counts the distances evaluated, as the fits of [`crate::fit`] do.
pub(crate) fn thin_torus(
    points: &[[f64; 3]],
    tube: [f64; 3],
    reach: f64,
    work: &mut u64,
) -> Option<[f64; 8]> {
    let start = linear_bend(points, tube)?;
    *work += points.len() as u64;
    if points
        .iter()
        .any(|&x| off(&start, x).abs() > GUESS_WITHIN_TUBE * start[7])
    {
        return None;
    }
    let p = refine(points, start, work).unwrap_or(start);
    (p[6] > p[7] && points.iter().all(|&x| off(&p, x).abs() <= reach)).then_some(p)
}

/// The distance of `x` from the torus `p` (axis, centre, ring, tube).
fn off(p: &[f64; 8], x: [f64; 3]) -> f64 {
    let d = sub(x, [p[3], p[4], p[5]]);
    let h = dot(d, [p[0], p[1], p[2]]);
    let across = [d[0] - h * p[0], d[1] - h * p[1], d[2] - h * p[2]];
    ((norm(across) - p[6]).powi(2) + h * h).sqrt() - p[7]
}

/// The torus of the tube `core` (a point of the ring, its direction there, the bend across it) and the radius `tube`.
fn ring_of(point: [f64; 3], direction: [f64; 3], bend: [f64; 3], tube: f64) -> Option<[f64; 8]> {
    let bend: [f64; 3] = std::array::from_fn(|i| bend[i] - dot(bend, direction) * direction[i]);
    let curvature = norm(bend);
    if !curvature.is_finite() || curvature < 1e-300 {
        return None;
    }
    let toward = bend.map(|c| c / curvature);
    let ring = 1.0 / curvature;
    let axis = cross(direction, toward);
    let axis = axis.map(|c| c / norm(axis));
    let mut p = [0.0; 8];
    p[..3].copy_from_slice(&axis);
    for i in 0..3 {
        p[3 + i] = point[i] + toward[i] * ring;
    }
    p[6] = ring;
    p[7] = tube;
    p.iter().all(|c| c.is_finite()).then_some(p)
}

/// The Levenberg-Marquardt fit of `start` to `points` in the numbers of the tube (see [`thin_torus`]), all in units of the
/// size of the patch. `work` counts the distances evaluated.
pub(crate) fn refine(points: &[[f64; 3]], start: [f64; 8], work: &mut u64) -> Option<[f64; 8]> {
    let evaluated = Cell::new(0u64);
    let fitted = refine_counting(points, start, &evaluated);
    *work += evaluated.get();
    fitted
}

fn refine_counting(
    points: &[[f64; 3]],
    start: [f64; 8],
    evaluated: &Cell<u64>,
) -> Option<[f64; 8]> {
    let count = points.len() as f64;
    let mean: [f64; 3] = std::array::from_fn(|i| points.iter().map(|p| p[i]).sum::<f64>() / count);
    let size = points
        .iter()
        .map(|&x| norm(sub(x, mean)))
        .fold(0.0, f64::max);
    if size <= 0.0 {
        return None;
    }
    let axis = [start[0], start[1], start[2]];
    let centre = [start[3], start[4], start[5]];
    // The point of the ring nearest the middle of the points, and the way round the ring there.
    let d = sub(mean, centre);
    let h = dot(d, axis);
    let across: [f64; 3] = std::array::from_fn(|i| d[i] - h * axis[i]);
    let radial = across.map(|c| c / norm(across));
    let point: [f64; 3] = std::array::from_fn(|i| centre[i] + start[6] * radial[i]);
    let direction = cross(axis, radial);
    let (ea, eb) = frame_of(direction);
    let bend: [f64; 3] = std::array::from_fn(|i| (centre[i] - point[i]) / (start[6] * start[6]));
    let build = |q: &[f64; 7]| -> Option<[f64; 8]> {
        let at: [f64; 3] = std::array::from_fn(|i| point[i] + size * (q[0] * ea[i] + q[1] * eb[i]));
        let way: [f64; 3] = std::array::from_fn(|i| direction[i] + q[2] * ea[i] + q[3] * eb[i]);
        let way = way.map(|c| c / norm(way));
        let curve: [f64; 3] = std::array::from_fn(|i| (q[4] * ea[i] + q[5] * eb[i]) / size);
        ring_of(at, way, curve, size * q[6])
    };
    let cost = |q: &[f64; 7]| -> Option<f64> {
        let p = build(q)?;
        evaluated.set(evaluated.get() + points.len() as u64);
        let sum: f64 = points.iter().map(|&x| off(&p, x).powi(2)).sum();
        sum.is_finite().then_some(sum)
    };
    let mut q = [
        0.0,
        0.0,
        0.0,
        0.0,
        size * dot(bend, ea),
        size * dot(bend, eb),
        start[7] / size,
    ];
    let mut now = cost(&q)?;
    let mut lambda = 1e-3;
    for _ in 0..40 {
        let here = build(&q)?;
        evaluated.set(evaluated.get() + (points.len() * (1 + 7)) as u64);
        let residuals: Vec<f64> = points.iter().map(|&x| off(&here, x)).collect();
        let mut jacobian = vec![[0.0f64; 7]; points.len()];
        for k in 0..7 {
            let mut up = q;
            up[k] += 1e-6;
            let p = build(&up)?;
            for (row, (&x, &r)) in jacobian.iter_mut().zip(points.iter().zip(&residuals)) {
                row[k] = (off(&p, x) - r) / 1e-6;
            }
        }
        let mut a = [[0.0f64; 7]; 7];
        let mut g = [0.0f64; 7];
        for (row, &r) in jacobian.iter().zip(&residuals) {
            for i in 0..7 {
                g[i] += row[i] * r;
                for j in 0..7 {
                    a[i][j] += row[i] * row[j];
                }
            }
        }
        let mut better = false;
        for _ in 0..30 {
            let mut damped = a;
            for i in 0..7 {
                damped[i][i] += lambda * (a[i][i] + 1e-18);
            }
            if let Some(step) = solve_n(damped, g.map(|c| -c)) {
                let trial: [f64; 7] = std::array::from_fn(|i| q[i] + step[i]);
                if let Some(after) = cost(&trial)
                    && after < now
                {
                    let gain = now - after;
                    (q, now, better) = (trial, after, true);
                    lambda = (lambda * 0.3).max(1e-9);
                    if gain < 1e-12 * now {
                        return build(&q);
                    }
                    break;
                }
            }
            lambda *= 4.0;
        }
        if !better {
            break;
        }
    }
    build(&q)
}

/// Solves `a x = b` by Gaussian elimination with pivoting.
fn solve_n<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for col in 0..N {
        let pivot = (col..N).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let row = a[col];
        for r in col + 1..N {
            let f = a[r][col] / row[col];
            for k in col..N {
                a[r][k] -= f * row[k];
            }
            b[r] -= f * b[col];
        }
    }
    let mut x = [0.0; N];
    for r in (0..N).rev() {
        let sum: f64 = (r + 1..N).map(|k| a[r][k] * x[k]).sum();
        x[r] = (b[r] - sum) / a[r][r];
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The corners of a torus patch that goes `turn` radians round the ring and a quarter of the way round the tube, as a
    /// mesh of it has them: a row every three degrees round the tube, every other row shifted half a column along the ring,
    /// the whole turned about `(1, 2, 3)` and moved. With the axis of the ring, the middle of it and the direction of the
    /// tube in the middle of the patch.
    #[allow(clippy::type_complexity)]
    fn patch(ring: f64, tube: f64, turn: f64) -> (Vec<[f64; 3]>, [f64; 3], [f64; 3], [f64; 3]) {
        let (rows, columns) = (30, 4);
        let axis = {
            let a = [1.0f64, 2.0, 3.0];
            a.map(|c| c / norm(a))
        };
        let (angle, shift) = (0.7f64, [100.0, -50.0, 30.0]);
        // Rodrigues' rotation about `axis`.
        let turned = |p: [f64; 3]| -> [f64; 3] {
            let c = cross(axis, p);
            let d = dot(axis, p);
            std::array::from_fn(|i| {
                p[i] * angle.cos() + c[i] * angle.sin() + axis[i] * d * (1.0 - angle.cos())
            })
        };
        let mut points = Vec::new();
        for row in 0..=rows {
            let v = std::f64::consts::FRAC_PI_2 * f64::from(row) / f64::from(rows);
            for column in 0..=columns {
                let u = turn * (f64::from(column) + 0.5 * f64::from(row % 2))
                    / (f64::from(columns) + 0.5);
                let at = [
                    (ring + tube * v.cos()) * u.cos(),
                    (ring + tube * v.cos()) * u.sin(),
                    tube * v.sin(),
                ];
                let at = turned(at);
                points.push(std::array::from_fn(|i| at[i] + shift[i]));
            }
        }
        let middle = turn / 2.0;
        (
            points,
            turned([0.0, 0.0, 1.0]),
            std::array::from_fn(|i| turned([0.0; 3])[i] + shift[i]),
            turned([-middle.sin(), middle.cos(), 0.0]),
        )
    }

    #[test]
    fn a_thin_tube_along_a_short_arc_gives_the_torus_it_is_a_piece_of() {
        // A fillet of 0.5 along 6 degrees of a ring of 19.5, at every size, with the tube given exactly and two degrees off.
        for scale in [0.1f64, 1.0, 10.0] {
            for tilt in [0.0f64, 0.035] {
                let (points, axis, centre, tube) = patch(19.5 * scale, 0.5 * scale, 0.1);
                let tilted: [f64; 3] = std::array::from_fn(|i| tube[i] + tilt * axis[i]);
                let tilted = tilted.map(|c| c / norm(tilted));
                let p = thin_torus(&points, tilted, f64::INFINITY, &mut 0).expect("a torus");
                let found = [p[0], p[1], p[2]];
                let at = format!("x{scale}, tube {tilt} off");
                assert!(
                    dot(found, axis).abs() > 0.998,
                    "{at}: axis {found:?} against {axis:?}"
                );
                assert!(
                    (p[6] / (19.5 * scale) - 1.0).abs() < 0.15,
                    "{at}: ring {} of {}",
                    p[6],
                    19.5 * scale
                );
                assert!(
                    (p[7] / (0.5 * scale) - 1.0).abs() < 1e-3,
                    "{at}: tube {} of {}",
                    p[7],
                    0.5 * scale
                );
                let off = norm(sub([p[3], p[4], p[5]], centre));
                // (the middle of the ring is along the axis as far as the data say: only its distance across the axis counts)
                let along = dot(sub([p[3], p[4], p[5]], centre), axis);
                let across = (off * off - along * along).max(0.0).sqrt();
                assert!(
                    across < 0.15 * 19.5 * scale,
                    "{at}: the middle of the ring is {across} off"
                );
            }
        }
    }

    #[test]
    fn a_straight_tube_has_no_torus() {
        // A cylinder of radius 0.5 and length 2 whose corners lie on rows of three degrees: no bend to speak of.
        let mut points = Vec::new();
        for row in 0..=30 {
            let v = std::f64::consts::FRAC_PI_2 * f64::from(row) / 30.0;
            for column in 0..=4 {
                points.push([0.5 * v.cos(), 0.5 * v.sin(), 2.0 * f64::from(column) / 4.0]);
            }
        }
        if let Some(p) = thin_torus(&points, [0.0, 0.0, 1.0], f64::INFINITY, &mut 0) {
            assert!(p[6] > 1e6 * p[7], "ring {} for a tube of {}", p[6], p[7]);
        }
    }
}
