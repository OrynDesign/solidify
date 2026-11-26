// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The blend a ball of one radius makes between two faces, as a bicubic B-spline surface.
//!
//! The spine, where the two faces moved by the radius meet, is marched from one end of the strip to the other
//! (a step along the tangent, then back onto both moved faces). At every station the section of the blend is the arc of
//! the ball between its two touching points, a circle of the radius about the spine point in the plane the normals of the
//! faces span; it is written as cubic arcs, none longer than a [`MAX_ARC`], which a cubic Bezier makes within a few
//! millionths of the radius (45 degrees: 4e-6, 90 degrees: 3e-4). The control rows of the stations are then interpolated along
//! the spine by one cubic B-spline (the same knots for all of them), and the result is checked against the tube it is
//! meant to be: the signed distance of points between the stations from the blend of that radius.

use std::f64::consts::FRAC_PI_4;

use crate::blend::{Field, GRAZING_SINE, centre};
use crate::nurbs::BSplineSurface;
use crate::validate::{cross, dot, norm, sub};

/// The longest arc of a section that one cubic makes: a quarter of a right angle.
const MAX_ARC: f64 = FRAC_PI_4;
/// The spine turns by at most this much (cosine of six degrees) between two stations: the stations are as close as it needs
/// for a cubic through them to follow it.
const MIN_TURN_COSINE: f64 = 0.9945;
/// A step that turns the spine by less than this (cosine of two degrees) makes the next one twice as long.
const EASY_TURN_COSINE: f64 = 0.9994;
/// The most stations of a spine.
const MAX_STATIONS: usize = 4000;
/// Between stations, the surface is looked at in this many places along and at this many across each cubic arc.
const CHECK_ALONG: usize = 3;
const CHECK_ACROSS: usize = 4;

/// The unit tangent of the spine at `c`, the cross product of the normals of the faces.
fn tangent(a: &Field, b: &Field, c: [f64; 3]) -> Option<[f64; 3]> {
    let (_, ga) = a.at(c)?;
    let (_, gb) = b.at(c)?;
    let t = cross(ga, gb);
    let length = norm(t);
    (length > 1e-9).then(|| t.map(|x| x / length))
}

/// The point of the spine nearest to `guess`: both faces moved by `r` towards the side `s`, by steps of least length.
fn onto_spine(a: &Field, b: &Field, s: f64, r: f64, guess: [f64; 3]) -> Option<[f64; 3]> {
    let mut c = guess;
    for _ in 0..30 {
        let (da, ga) = a.at(c)?;
        let (db, gb) = b.at(c)?;
        let f = [da - s * r, db - s * r];
        if f[0].abs() <= 1e-10 * r && f[1].abs() <= 1e-10 * r {
            return Some(c);
        }
        let (p, q, w) = (dot(ga, ga), dot(ga, gb), dot(gb, gb));
        let det = p * w - q * q;
        if det < 1e-12 {
            return None;
        }
        let (l1, l2) = ((w * f[0] - q * f[1]) / det, (p * f[1] - q * f[0]) / det);
        c = std::array::from_fn(|k| c[k] - l1 * ga[k] - l2 * gb[k]);
    }
    None
}

/// The spine from `start` along `way` (a unit vector the strip runs along, or its opposite) until `done` says the end is
/// passed: the stations, the first one after `start`.
#[allow(clippy::too_many_arguments)]
fn march(
    a: &Field,
    b: &Field,
    s: f64,
    r: f64,
    start: [f64; 3],
    way: [f64; 3],
    longest: f64,
    done: &dyn Fn([f64; 3]) -> bool,
) -> Option<Vec<[f64; 3]>> {
    let orient = |t: [f64; 3], towards: [f64; 3]| {
        if dot(t, towards) < 0.0 {
            t.map(|x| -x)
        } else {
            t
        }
    };
    let (mut c, mut t, mut h) = (start, orient(tangent(a, b, start)?, way), 0.25 * r);
    let mut out = Vec::new();
    while out.len() < MAX_STATIONS {
        let next = loop {
            let guess: [f64; 3] = std::array::from_fn(|k| c[k] + h * t[k]);
            if let Some(n) = onto_spine(a, b, s, r, guess)
                && let Some(tn) = tangent(a, b, n)
            {
                let tn = orient(tn, t);
                if dot(tn, t) >= MIN_TURN_COSINE {
                    if dot(tn, t) >= EASY_TURN_COSINE {
                        h = (2.0 * h).min(longest);
                    }
                    break (n, tn);
                }
            }
            h *= 0.5;
            if h < 1e-4 * r {
                return None;
            }
        };
        (c, t) = next;
        out.push(c);
        if done(c) {
            return Some(out);
        }
    }
    None
}

/// The knots, in `[0, 1]`, of a clamped cubic through `parameters` (de Boor's averaging).
fn interpolating_knots(parameters: &[f64]) -> Vec<f64> {
    let k = parameters.len();
    let mut knots = vec![0.0; 4];
    for j in 1..k - 3 {
        knots.push((parameters[j] + parameters[j + 1] + parameters[j + 2]) / 3.0);
    }
    knots.extend([1.0; 4]);
    knots
}

/// The four cubic basis functions that are not zero at `u`, and the index of the first control point they belong to.
fn basis(knots: &[f64], count: usize, u: f64) -> (usize, [f64; 4]) {
    let mut span = 3;
    while span + 1 < count && u >= knots[span + 1] {
        span += 1;
    }
    let mut n = [0.0; 4];
    n[0] = 1.0;
    let (mut left, mut right) = ([0.0; 4], [0.0; 4]);
    for j in 1..=3 {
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
    (span - 3, n)
}

/// Solves `matrix x = rows` for every column of `rows` by elimination with pivoting; none when it is singular.
#[allow(clippy::needless_range_loop)] // a dense system is clearer with its indices
pub(crate) fn solve(mut matrix: Vec<Vec<f64>>, mut rows: Vec<Vec<f64>>) -> Option<Vec<Vec<f64>>> {
    let n = matrix.len();
    for col in 0..n {
        let pivot =
            (col..n).max_by(|&i, &j| matrix[i][col].abs().total_cmp(&matrix[j][col].abs()))?;
        if matrix[pivot][col].abs() < 1e-14 {
            return None;
        }
        matrix.swap(col, pivot);
        rows.swap(col, pivot);
        for row in col + 1..n {
            let factor = matrix[row][col] / matrix[col][col];
            if factor != 0.0 {
                for k in col..n {
                    matrix[row][k] -= factor * matrix[col][k];
                }
                for k in 0..rows[row].len() {
                    rows[row][k] -= factor * rows[col][k];
                }
            }
        }
    }
    for col in (0..n).rev() {
        for k in 0..rows[col].len() {
            let sum: f64 = (col + 1..n).map(|j| matrix[col][j] * rows[j][k]).sum();
            rows[col][k] = (rows[col][k] - sum) / matrix[col][col];
        }
    }
    Some(rows)
}

/// The surface of the blend of radius `r` (`s`: -1 a round, +1 a fillet) between `a` and `b`, over the stretch of the spine
/// that the corners `vertices` stand over, extended by `margin` at both ends so that the outline of the face, which runs
/// through them, is inside it; and how far it is, at the worst of the places it was looked at, from the tube (none when that
/// is more than `limit`, which the stations are made closer three times to bring it under).
pub(crate) fn tube(
    a: &Field,
    b: &Field,
    s: f64,
    r: f64,
    vertices: &[[f64; 3]],
    margin: f64,
    limit: f64,
) -> Option<(BSplineSurface, f64)> {
    let centres: Vec<[f64; 3]> = vertices
        .iter()
        .filter_map(|&v| centre(a, b, v, r, s))
        .collect();
    if centres.len() < 2 {
        return None;
    }
    // the way the strip runs: from the first centre to the farthest one, then to the one farthest from that
    let far = |from: [f64; 3]| {
        centres
            .iter()
            .copied()
            .max_by(|p, q| norm(sub(*p, from)).total_cmp(&norm(sub(*q, from))))
            .expect("centres is not empty")
    };
    let (low_end, high_end) = {
        let first = far(centres[0]);
        (first, far(first))
    };
    let along = sub(high_end, low_end);
    let extent = norm(along);
    if extent < 1e-9 {
        return None;
    }
    let way = along.map(|x| x / extent);
    let position = |c: [f64; 3]| dot(sub(c, low_end), way);
    let (low, high) = (position(low_end) - margin, position(high_end) + margin);
    let start = onto_spine(a, b, s, r, low_end)?;
    let mut longest = 0.5 * extent.max(r);
    for _ in 0..3 {
        let back = march(a, b, s, r, start, way.map(|x| -x), longest, &|c| {
            position(c) <= low
        })?;
        let forward = march(a, b, s, r, start, way, longest, &|c| position(c) >= high)?;
        let mut stations: Vec<[f64; 3]> = back.into_iter().rev().collect();
        stations.push(start);
        stations.extend(forward);
        // at least four stations for a cubic: halve the gaps until there are
        while stations.len() < 4 {
            let mut more = Vec::new();
            for w in stations.windows(2) {
                more.push(w[0]);
                more.push(onto_spine(
                    a,
                    b,
                    s,
                    r,
                    std::array::from_fn(|k| 0.5 * (w[0][k] + w[1][k])),
                )?);
            }
            more.push(*stations.last()?);
            stations = more;
        }
        if let Some(found) = build(a, b, s, r, &stations)
            && found.1 <= limit
        {
            return Some(found);
        }
        longest *= 0.25;
    }
    None
}

/// The surface through the sections at `stations`, and its distance from the tube.
#[allow(clippy::needless_range_loop)] // the stations and their parameters are walked together
fn build(
    a: &Field,
    b: &Field,
    s: f64,
    r: f64,
    stations: &[[f64; 3]],
) -> Option<(BSplineSurface, f64)> {
    // the sections: the two directions from the spine point to the touching points, and the turn between them
    let mut sections = Vec::with_capacity(stations.len());
    let mut widest = 0.0f64;
    for &c in stations {
        let (_, ga) = a.at(c)?;
        let (_, gb) = b.at(c)?;
        let (va, vb) = (ga.map(|x| -s * x), gb.map(|x| -s * x));
        let cosine = dot(va, vb).clamp(-1.0, 1.0);
        let phi = cosine.acos();
        // under ten degrees the faces graze and over a straight turn they fold back
        if norm(cross(va, vb)) < GRAZING_SINE || cosine < -0.985 {
            return None;
        }
        widest = widest.max(phi);
        sections.push((c, va, vb, phi));
    }
    let arcs = (widest / MAX_ARC).ceil().max(1.0) as usize;
    let rows = 3 * arcs + 1;
    // the control points of every section
    let net: Vec<Vec<[f64; 3]>> = sections
        .iter()
        .map(|&(c, va, vb, phi)| {
            let at = |alpha: f64| -> ([f64; 3], [f64; 3]) {
                let sine = phi.sin();
                let (w1, w2) = (((phi - alpha).sin()) / sine, alpha.sin() / sine);
                let (d1, d2) = (-((phi - alpha).cos()) / sine, alpha.cos() / sine);
                (
                    std::array::from_fn(|k| w1 * va[k] + w2 * vb[k]),
                    std::array::from_fn(|k| d1 * va[k] + d2 * vb[k]),
                )
            };
            let step = phi / arcs as f64;
            let handle = 4.0 / 3.0 * (step / 4.0).tan() * r;
            let point = |e: [f64; 3]| -> [f64; 3] { std::array::from_fn(|k| c[k] + r * e[k]) };
            let mut row = Vec::with_capacity(rows);
            for arc in 0..arcs {
                let (e0, t0) = at(step * arc as f64);
                let (e3, t3) = at(step * (arc + 1) as f64);
                let (p0, p3) = (point(e0), point(e3));
                if arc == 0 {
                    row.push(p0);
                }
                row.push(std::array::from_fn(|k| p0[k] + handle * t0[k]));
                row.push(std::array::from_fn(|k| p3[k] - handle * t3[k]));
                row.push(p3);
            }
            row
        })
        .collect();
    // along the spine: one cubic interpolating every row, over the chord length of the stations
    let k = stations.len();
    let mut parameters = vec![0.0; k];
    for i in 1..k {
        parameters[i] = parameters[i - 1] + norm(sub(stations[i], stations[i - 1]));
    }
    let total = parameters[k - 1];
    if total <= 0.0 {
        return None;
    }
    parameters.iter_mut().for_each(|p| *p /= total);
    let knots_v = interpolating_knots(&parameters);
    let mut collocation = vec![vec![0.0; k]; k];
    for (row, &t) in collocation.iter_mut().zip(&parameters) {
        let (first, values) = basis(&knots_v, k, t.min(1.0));
        for (m, v) in values.iter().enumerate() {
            row[first + m] = *v;
        }
    }
    // one right-hand side column per coordinate of each of the `rows` control points of a section
    let data: Vec<Vec<f64>> = net
        .iter()
        .map(|section| section.iter().flat_map(|p| p.iter().copied()).collect())
        .collect();
    let solved = solve(collocation, data)?;
    let mut points = vec![[0.0; 3]; rows * k];
    for (j, column) in solved.iter().enumerate() {
        for i in 0..rows {
            points[i * k + j] = [column[3 * i], column[3 * i + 1], column[3 * i + 2]];
        }
    }
    let mut knots_u = vec![0.0; 4];
    for m in 1..arcs {
        knots_u.extend([m as f64 / arcs as f64; 3]);
    }
    knots_u.extend([1.0; 4]);
    let surface = BSplineSurface::new(knots_u, knots_v, rows, k, points);
    // how far it is from the tube between the stations and over every arc
    let mut worst = 0.0f64;
    for j in 0..k - 1 {
        for m in 0..CHECK_ALONG {
            let v = parameters[j]
                + (parameters[j + 1] - parameters[j]) * (m as f64 + 0.5) / CHECK_ALONG as f64;
            for i in 0..=arcs * CHECK_ACROSS {
                let u = i as f64 / (arcs * CHECK_ACROSS) as f64;
                let p = surface.point(u, v);
                let c = centre(a, b, p, r, s)?;
                worst = worst.max((norm(sub(p, c)) - r).abs());
            }
        }
    }
    Some((surface, worst))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two planes at a right angle (a floor and a wall) and a fillet of radius `r` between them along a stretch of their
    /// edge: the surface goes along the edge, is within a millionth of the radius of the tube, touches both planes along
    /// straight lines and has the quarter circle as its section.
    #[test]
    fn a_fillet_between_a_floor_and_a_wall_is_a_quarter_tube() {
        let floor = Field::Plane {
            point: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
        };
        let wall = Field::Plane {
            point: [0.0; 3],
            normal: [0.0, 1.0, 0.0],
        };
        // material below the floor and behind the wall: a fillet in the corner, the ball outside, on the line y = z = r
        let (r, s) = (1.5, 1.0);
        let corner = r - r * std::f64::consts::FRAC_1_SQRT_2;
        let on_blend: Vec<[f64; 3]> = (0..=10).map(|i| [2.0 * i as f64, corner, corner]).collect();
        let (surface, worst) = tube(&floor, &wall, s, r, &on_blend, 0.5, 1e-4).expect("a surface");
        assert!(worst < 1e-5 * r, "{worst}");
        // the touching points of the middle: on the floor at y = r, on the wall at z = r
        let mid = 0.5;
        let on_floor = surface.point(0.0, mid);
        let on_wall = surface.point(1.0, mid);
        assert!(
            on_floor[2].abs() < 1e-9 && (on_floor[1] - r).abs() < 1e-9,
            "{on_floor:?}"
        );
        assert!(
            on_wall[1].abs() < 1e-9 && (on_wall[2] - r).abs() < 1e-9,
            "{on_wall:?}"
        );
        // the middle of the arc is r from the spine, towards the corner
        let middle = surface.point(0.5, mid);
        let d = ((middle[1] - r).powi(2) + (middle[2] - r).powi(2)).sqrt();
        assert!((d - r).abs() < 1e-5 * r, "{d}");
    }

    /// A plate and a round boss standing on it with its axis tilted by thirty degrees, a fillet of radius `r` at the foot:
    /// the spine is the ellipse where the plane moved up by `r` and the cylinder moved out by `r` meet, written down here
    /// from that definition. The surface touches the plate along a line of the plate (to rounding), touches the boss along a
    /// curve of its cylinder, and is a tube of that radius everywhere between, all to a tenth of a micrometre.
    #[test]
    fn a_fillet_between_a_plate_and_a_tilted_boss_is_a_tube_that_touches_both() {
        use crate::curved::Curved;
        use crate::cylinder::Cylinder;
        let (tilt, boss, r) = (30f64.to_radians(), 8.0, 0.8);
        let axis = [tilt.sin(), 0.0, tilt.cos()];
        let e1 = [tilt.cos(), 0.0, -tilt.sin()];
        let cylinder = Curved::Cylinder(Cylinder {
            origin: [0.0, 0.0, -5.0],
            axis,
            ref_dir: e1,
            radius: boss,
            concave: false,
        });
        let plate = Field::Plane {
            point: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
        };
        let boss_field = Field::of(&cylinder).expect("a cylinder has a field");
        // the middle of the arc of the ball, at every twentieth of a radian round the boss, over two radians of the way (a spine that
        // turns by a half turn or more is not ordered by its ends, which this does not do)
        let vertices: Vec<[f64; 3]> = (0..=40)
            .map(|i| {
                let psi = 0.05 * i as f64;
                let radial: [f64; 3] =
                    std::array::from_fn(|k| psi.cos() * e1[k] + psi.sin() * [0.0, 1.0, 0.0][k]);
                let h = (r + 5.0 - (boss + r) * radial[2]) / axis[2];
                let c: [f64; 3] = std::array::from_fn(|k| {
                    (boss + r) * radial[k] + h * axis[k] + if k == 2 { -5.0 } else { 0.0 }
                });
                let (va, vb) = ([0.0, 0.0, -1.0], radial.map(|x| -x));
                let mid = [va[0] + vb[0], va[1] + vb[1], va[2] + vb[2]];
                let length = norm(mid);
                std::array::from_fn(|k| c[k] + r * mid[k] / length)
            })
            .collect();
        let (surface, worst) =
            tube(&plate, &boss_field, 1.0, r, &vertices, 0.1, 1e-4).expect("a surface");
        assert!(worst < 1e-4, "{worst}");
        for k in 1..20 {
            let v = k as f64 / 20.0;
            let on_plate = surface.point(0.0, v);
            assert!(on_plate[2].abs() < 1e-9, "{on_plate:?}");
            let on_boss = surface.point(1.0, v);
            let d = sub(on_boss, [0.0, 0.0, -5.0]);
            let h = dot(d, axis);
            let away = norm(std::array::from_fn::<f64, 3, _>(|i| d[i] - h * axis[i]));
            assert!((away - boss).abs() < 1e-4, "{away}");
        }
    }
}
