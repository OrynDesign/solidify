// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The cylinder across a cut: the wall of a hole drilled across another cylinder.
//!
//! Where a hole crosses a cylinder, the rim is a closed curve that no ring or line describes,
//! and a cylinder whose rim it is has nothing on its boundary that [`crate::cylinder`] or
//! [`crate::bands`] can start a search from: the wall of the hole has no flat facets (a mesher
//! writes it as a strip of triangles between the two rims, which share no corners with anything
//! else) and no circle that is known. What is known is the surface that the hole cuts: it lists
//! the triangles across its cuts in [`Found::crossed`], and those are the wall.
//!
//! The corners of the wall lie on the true cylinder, like those of any tessellation, so a
//! cylinder fitted to them is exact. Its axis starts from the normals of the triangles (all of
//! them are at right angles to it) and the fit is refined on the distances (Gauss-Newton over
//! the axis, a point on it and the radius). The wall grows from there over the triangles whose
//! corners are on the cylinder and whose facets agree with it, and it is a surface of its own
//! only if it ends the way [`crate::cylinder`] demands: two rings or curves that go round it at
//! least (its rims, which are the cuts of the other surface; more where a ledge cuts the wall).

use std::collections::HashSet;

use crate::bands::{MAX_SAG, MIN_UNITS, Units, wide_facets};
use crate::curved::Curved;
use crate::cylinder::{
    Context, Cylinder, Edges, Found, ROUGH, STRICT, analyse_cuts, axis_of, boundary, finish,
    fit_circle, frame_of, wrong_ends,
};
use crate::planar::smallest_eigenvector;
use crate::validate::{dot, norm, sub};

/// Up to this many Gauss-Newton steps refine the cylinder.
const STEPS: usize = 30;

/// A cylinder as a fit leaves it.
#[derive(Debug, Clone, Copy)]
struct Fit {
    axis: [f64; 3],
    /// A point of the axis.
    centre: [f64; 3],
    radius: f64,
}

impl Fit {
    /// Distance of `p` from the axis.
    fn rho(&self, p: [f64; 3]) -> f64 {
        let d = sub(p, self.centre);
        let h = dot(d, self.axis);
        norm(std::array::from_fn(|i| d[i] - h * self.axis[i]))
    }

    /// Unit vector from the axis to `p`; none on the axis.
    fn radial(&self, p: [f64; 3]) -> Option<[f64; 3]> {
        let d = sub(p, self.centre);
        let h = dot(d, self.axis);
        let flat: [f64; 3] = std::array::from_fn(|i| d[i] - h * self.axis[i]);
        let length = norm(flat);
        (length > 0.0).then(|| flat.map(|x| x / length))
    }
}

/// Solves a small linear system by Gaussian elimination with pivoting.
fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for col in 0..N {
        let pivot = (col..N).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let pivot_row = a[col];
        for row in col + 1..N {
            let factor = a[row][col] / pivot_row[col];
            for (x, p) in a[row][col..].iter_mut().zip(&pivot_row[col..]) {
                *x -= factor * p;
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = [0.0; N];
    for row in (0..N).rev() {
        let sum: f64 = (row + 1..N).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - sum) / a[row][row];
    }
    Some(x)
}

/// The cylinder through `points`, started from the direction `axis`: the circle they make seen
/// along it, then Gauss-Newton on the distances from the axis over its direction (two numbers), a
/// point on it (two) and the radius.
fn fit_cylinder(points: &[[f64; 3]], axis: [f64; 3]) -> Option<Fit> {
    let length = norm(axis);
    if points.len() < 6 || length <= 0.0 || !length.is_finite() {
        return None;
    }
    let mut axis = axis.map(|x| x / length);
    let n = points.len() as f64;
    let mean: [f64; 3] = std::array::from_fn(|i| points.iter().map(|p| p[i]).sum::<f64>() / n);
    let (u, v) = frame_of(axis);
    let flat: Vec<[f64; 2]> = points
        .iter()
        .map(|p| {
            let d = sub(*p, mean);
            [dot(d, u), dot(d, v)]
        })
        .collect();
    let (x, y, mut radius) = fit_circle(&flat)?;
    let mut centre: [f64; 3] = std::array::from_fn(|i| mean[i] + u[i] * x + v[i] * y);

    for _ in 0..STEPS {
        let (e1, e2) = frame_of(axis);
        let mut a = [[0.0; 5]; 5];
        let mut b = [0.0; 5];
        for &p in points {
            let d = sub(p, centre);
            let h = dot(d, axis);
            let flat: [f64; 3] = std::array::from_fn(|i| d[i] - h * axis[i]);
            let rho = norm(flat);
            if rho <= 0.0 {
                continue;
            }
            let dir = flat.map(|x| x / rho);
            // d rho / d (turn about e1, turn about e2, move along e1, move along e2, radius)
            let row = [
                -h * dot(dir, e1),
                -h * dot(dir, e2),
                -dot(dir, e1),
                -dot(dir, e2),
                -1.0,
            ];
            let residual = rho - radius;
            for i in 0..5 {
                b[i] -= row[i] * residual;
                for j in 0..5 {
                    a[i][j] += row[i] * row[j];
                }
            }
        }
        let scale: f64 = (0..5).map(|i| a[i][i]).sum::<f64>() / 5.0;
        for (i, row) in a.iter_mut().enumerate() {
            row[i] += 1e-12 * scale.max(1e-300);
        }
        let Some(step) = solve(a, b) else { break };
        axis = {
            let moved: [f64; 3] =
                std::array::from_fn(|i| axis[i] + step[0] * e1[i] + step[1] * e2[i]);
            let length = norm(moved);
            moved.map(|x| x / length)
        };
        centre = std::array::from_fn(|i| centre[i] + step[2] * e1[i] + step[3] * e2[i]);
        radius += step[4];
        if step.iter().all(|s| s.abs() < 1e-13) {
            break;
        }
    }
    (radius.is_finite() && radius > 0.0 && axis.iter().all(|x| x.is_finite())).then_some(Fit {
        axis,
        centre,
        radius,
    })
}

/// The corners (vertices of the mesh) of the triangles `tris`, without repeats.
fn corners_of(cx: &Context, tris: impl IntoIterator<Item = u32>) -> Vec<u32> {
    let mut seen: HashSet<u32> = HashSet::new();
    let mut corners = Vec::new();
    for t in tris {
        for &v in &cx.triangles[t as usize] {
            if seen.insert(v) {
                corners.push(v);
            }
        }
    }
    corners
}

/// Finds the cylinders across the cuts of the surfaces in `found`, and adds them to it. `taken`
/// marks the units (regions, then loose triangles) that a surface has.
pub(crate) fn complete(cx: &Context, found: &mut Vec<Found>, taken: &mut [bool]) {
    let planar = cx.regions.planes.len() as u32;
    let units = Units { cx, planar };
    let mut at = 0;
    // The triangles that a search started from (and failed): it would fail again.
    let mut tried: HashSet<u32> = HashSet::new();
    while at < found.len() {
        let crossed: Vec<u32> = found[at].crossed.clone();
        let across: HashSet<u32> = crossed.iter().copied().collect();
        for &t in &crossed {
            if taken[units.of(t) as usize] || tried.contains(&t) {
                continue;
            }
            // The triangles across the same loop, which touch one another.
            let component = touching(cx, &across, t);
            tried.extend(component.iter().copied());
            if let Some(wall) = wall_across(&units, &component, taken) {
                for &m in &wall.members {
                    taken[m as usize] = true;
                }
                for &tri in &wall.triangles {
                    taken[(planar + tri) as usize] = true;
                }
                found.push(wall);
            }
        }
        at += 1;
    }
}

/// The triangles of `across` that can be reached from `start` through shared edges.
fn touching(cx: &Context, across: &HashSet<u32>, start: u32) -> Vec<u32> {
    let mut reached: HashSet<u32> = HashSet::from([start]);
    let mut list = vec![start];
    let mut i = 0;
    while i < list.len() {
        let t = list[i];
        i += 1;
        for side in 0..3 {
            let e = cx.topology.sides[t as usize][side].0 as usize;
            let [a, b] = cx.topology.edge_triangles[e];
            let other = if a == t { b } else { a };
            if across.contains(&other) && reached.insert(other) {
                list.push(other);
            }
        }
    }
    list
}

/// The cylinder that the triangles of `component` lie on, grown over the units that are not
/// `taken`, if they are one and it ends the way a cylinder does.
fn wall_across(units: &Units, component: &[u32], taken: &[bool]) -> Option<Found> {
    let cx = units.cx;
    let tolerance = cx.tolerance;
    let planar = units.planar;

    // The axis is at right angles to every normal: the direction the normals vary least in.
    let mut m = [[0.0; 3]; 3];
    for &t in component {
        let n = cx.triangle_normal(t);
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += n[i] * n[j];
            }
        }
    }
    let axis = smallest_eigenvector(m);
    let corners = corners_of(cx, component.iter().copied());
    let points: Vec<[f64; 3]> = corners.iter().map(|&v| cx.positions[v as usize]).collect();
    let mut fit = fit_cylinder(&points, axis)?;
    if fit.radius <= 4.0 * tolerance
        || points
            .iter()
            .any(|&p| (fit.rho(p) - fit.radius).abs() > ROUGH * tolerance)
    {
        return None;
    }

    // Does a unit belong to the cylinder: its corners are on it, and it lies on it.
    let belongs = |fit: &Fit, u: u32| -> bool {
        let mut centroid = [0.0; 3];
        let mut count = 0.0;
        let mut on = true;
        units.corners(u, |v| {
            let p = cx.positions[v as usize];
            on &= (fit.rho(p) - fit.radius).abs() <= ROUGH * tolerance;
            for (c, x) in centroid.iter_mut().zip(p) {
                *c += x;
            }
            count += 1.0;
        });
        if !on {
            return false;
        }
        let centroid = centroid.map(|x| x / count);
        let Some(radial) = fit.radial(centroid) else {
            return false;
        };
        (fit.rho(centroid) - fit.radius).abs() <= MAX_SAG * fit.radius
            && dot(units.normal(u), radial).abs() >= 0.5
    };

    // Grow over the units around the component.
    let mut members: Vec<u32> = Vec::new();
    let mut in_group: HashSet<u32> = HashSet::new();
    let mut queue: std::collections::VecDeque<u32> = std::collections::VecDeque::new();
    let mut tried: HashSet<u32> = HashSet::new();
    for &t in component {
        let u = units.of(t);
        if tried.insert(u) {
            queue.push_back(u);
        }
    }
    let starts: Vec<u32> = queue.iter().copied().collect();
    let mut next_refit = 32;
    while let Some(u) = queue.pop_front() {
        if taken[u as usize] || !belongs(&fit, u) {
            continue;
        }
        members.push(u);
        in_group.insert(u);
        units.each_triangle(u, |t| {
            for side in 0..3 {
                let e = cx.topology.sides[t as usize][side].0 as usize;
                let [a, b] = cx.topology.edge_triangles[e];
                let y = units.of(if a == t { b } else { a });
                if tried.insert(y) {
                    queue.push_back(y);
                }
            }
        });
        if members.len() >= next_refit {
            let tris = members.iter().flat_map(|&m| triangles_of(units, m));
            let pts: Vec<[f64; 3]> = corners_of(cx, tris)
                .iter()
                .map(|&v| cx.positions[v as usize])
                .collect();
            if let Some(better) = fit_cylinder(&pts, fit.axis) {
                fit = better;
            }
            next_refit = 2 * members.len();
        }
    }
    if members.len() < MIN_UNITS {
        return None;
    }

    // The final fit, and every corner must be on it.
    for _ in 0..4 {
        let tris = members.iter().flat_map(|&m| triangles_of(units, m));
        let pts: Vec<[f64; 3]> = corners_of(cx, tris)
            .iter()
            .map(|&v| cx.positions[v as usize])
            .collect();
        fit = fit_cylinder(&pts, fit.axis)?;
        let before = members.len();
        members.retain(|&m| {
            let mut on = true;
            units.corners(m, |v| {
                on &= (fit.rho(cx.positions[v as usize]) - fit.radius).abs() <= STRICT * tolerance;
            });
            on
        });
        if members.len() == before {
            break;
        }
    }
    let kept: HashSet<u32> = members.iter().copied().collect();
    let members = reachable(units, &kept, &starts);
    if members.len() < MIN_UNITS || fit.radius <= 4.0 * tolerance {
        return None;
    }
    let group: HashSet<u32> = members.iter().copied().collect();

    // Its facets are the small ones of a tessellated circle: the walls of a prism with six sides
    // have all their corners on a circle too, and are flat.
    if wide_facets(units, &members, fit.axis, fit.centre, tolerance) > 0 {
        return None;
    }

    // Which way it faces.
    let mut outward = 0usize;
    for &m in &members {
        let mut centroid = [0.0; 3];
        let mut count = 0.0;
        units.corners(m, |v| {
            for (c, x) in centroid.iter_mut().zip(cx.positions[v as usize]) {
                *c += x;
            }
            count += 1.0;
        });
        let radial = fit.radial(centroid.map(|x| x / count))?;
        let side = dot(units.normal(m), radial);
        if side.abs() < 0.5 {
            return None;
        }
        outward += usize::from(side > 0.0);
    }
    if outward != 0 && outward != members.len() {
        return None;
    }

    // Where it ends: two curves that go round it, or a ring and one.
    let axis = axis_of(fit.axis)?;
    let origin = fit.centre;
    let tris: Vec<u32> = members
        .iter()
        .flat_map(|&m| triangles_of(units, m))
        .collect();
    let ends = boundary(
        cx,
        &tris,
        &|t| group.contains(&units.of(t)),
        axis,
        origin,
        Edges::Cylinder,
        true,
    )?;
    let owned = |t: u32| taken[units.of(t) as usize];
    let loops = analyse_cuts(cx, &ends.cuts, axis, origin, &owned)?;
    let mut rings = ends.rings;
    if wrong_ends(rings.len() + loops.winding, &rings, &loops) {
        return None;
    }
    let lowest = rings.first().map_or(0.0, |r| r.height);
    let cylinder = finish(
        Cylinder {
            origin,
            axis,
            ref_dir: frame_of(axis).0,
            radius: fit.radius,
            concave: outward == 0,
        },
        lowest,
        tolerance,
        true,
    );
    for ring in &mut rings {
        ring.height -= lowest;
    }
    let (regions, triangles): (Vec<u32>, Vec<u32>) =
        members.iter().partition(|&&m| units.is_region(m));
    Some(Found {
        members: regions,
        triangles: triangles.into_iter().map(|u| u - planar).collect(),
        surface: Curved::Cylinder(cylinder),
        rings,
        crossed: loops.sides.clone(),
        sides: loops.sides,
    })
}

/// The triangles of unit `u`.
fn triangles_of(units: &Units, u: u32) -> Vec<u32> {
    let mut tris = Vec::new();
    units.each_triangle(u, |t| tris.push(t));
    tris
}

/// The units of `inside` that can be reached from `starts` through shared edges, staying inside.
fn reachable(units: &Units, inside: &HashSet<u32>, starts: &[u32]) -> Vec<u32> {
    let cx = units.cx;
    let mut reached: HashSet<u32> = HashSet::new();
    let mut order: Vec<u32> = Vec::new();
    for &s in starts {
        if inside.contains(&s) && reached.insert(s) {
            order.push(s);
        }
    }
    let mut i = 0;
    while i < order.len() {
        let x = order[i];
        i += 1;
        units.each_triangle(x, |t| {
            for side in 0..3 {
                let e = cx.topology.sides[t as usize][side].0 as usize;
                let [a, b] = cx.topology.edge_triangles[e];
                let y = units.of(if a == t { b } else { a });
                if inside.contains(&y) && reached.insert(y) {
                    order.push(y);
                }
            }
        });
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate::cross;

    #[test]
    fn a_cylinder_is_fitted_to_points_on_it_from_a_rough_axis() {
        // Points on a cylinder of radius 2.5 whose axis is (1, 0.02, -0.01) through (3, 1, 35).
        let axis = {
            let a = [1.0, 0.02, -0.01];
            let l = norm(a);
            a.map(|x| x / l)
        };
        let (u, _) = frame_of(axis);
        let v = cross(axis, u);
        let points: Vec<[f64; 3]> = (0..60)
            .map(|k| {
                let angle = k as f64 * 0.37;
                let h = -5.0 + 0.4 * (k % 7) as f64;
                std::array::from_fn(|i| {
                    [3.0, 1.0, 35.0][i]
                        + h * axis[i]
                        + 2.5 * (angle.cos() * u[i] + angle.sin() * v[i])
                })
            })
            .collect();
        // Start from an axis that is off by a few degrees.
        let fit = fit_cylinder(&points, [1.0, 0.1, 0.05]).expect("a fit");
        assert!((fit.radius - 2.5).abs() < 1e-9, "{}", fit.radius);
        assert!(norm(cross(fit.axis, axis)) < 1e-9, "{:?}", fit.axis);
    }
}
