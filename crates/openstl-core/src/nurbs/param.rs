// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The parametrisation of a patch: a map from its vertices to the plane.
//!
//! A tensor-product surface needs a pair of parameters for every vertex it is fitted to. A
//! least-squares conformal map (LSCM, Levy et al. 2002) gives them: every triangle is taken to
//! the plane as nearly as a similarity as it can be, with the boundary free, so a patch that
//! can be unrolled (a wall, a fillet, a strip) is unrolled with no distortion, and one that
//! cannot is spread as evenly as angles allow. It is the minimum of a quadratic form, found
//! here by a conjugate gradient that never builds the matrix, so it needs no solver and no
//! memory beyond a few vectors. A map is then turned to the principal axes of its points and
//! scaled into the unit square, which is the domain of the fit.
//!
//! A map can fold (a triangle comes out turned round): [`folds`] counts them, and a patch that
//! folds is not fitted.

/// The two weights of every corner of a triangle in the complex form of the conformal condition:
/// `sum_j (a_j + i b_j)(u_j + i v_j) = 0`.
struct Weights {
    corners: [u32; 3],
    a: [f64; 3],
    b: [f64; 3],
}

fn weights(positions: &[[f64; 3]], triangles: &[[u32; 3]]) -> Vec<Weights> {
    let mut out = Vec::with_capacity(triangles.len());
    for &corners in triangles {
        let [p, q, r] = corners.map(|c| positions[c as usize]);
        let e1 = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
        let e2 = [r[0] - p[0], r[1] - p[1], r[2] - p[2]];
        let length = dot(e1, e1).sqrt();
        let normal = cross(e1, e2);
        let twice_area = dot(normal, normal).sqrt();
        if !(length > 0.0 && twice_area > 1e-300 && twice_area.is_finite()) {
            continue; // a triangle with no area says nothing about the map
        }
        let ex = [e1[0] / length, e1[1] / length, e1[2] / length];
        let unit = [
            normal[0] / twice_area,
            normal[1] / twice_area,
            normal[2] / twice_area,
        ];
        let ey = cross(unit, ex);
        let x = [0.0, length, dot(e2, ex)];
        let y = [0.0, 0.0, dot(e2, ey)];
        let scale = 1.0 / twice_area.sqrt();
        let (mut a, mut b) = ([0.0; 3], [0.0; 3]);
        for j in 0..3 {
            let (j1, j2) = ((j + 1) % 3, (j + 2) % 3);
            a[j] = (x[j2] - x[j1]) * scale;
            b[j] = (y[j2] - y[j1]) * scale;
        }
        out.push(Weights { corners, a, b });
    }
    out
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The gradient of the conformal energy at `(u, v)`: `A^T A` applied to them.
fn gradient(ws: &[Weights], u: &[f64], v: &[f64], gu: &mut [f64], gv: &mut [f64]) {
    gu.fill(0.0);
    gv.fill(0.0);
    for w in ws {
        let (mut re, mut im) = (0.0, 0.0);
        for j in 0..3 {
            let c = w.corners[j] as usize;
            re += w.a[j] * u[c] - w.b[j] * v[c];
            im += w.b[j] * u[c] + w.a[j] * v[c];
        }
        for j in 0..3 {
            let c = w.corners[j] as usize;
            gu[c] += w.a[j] * re + w.b[j] * im;
            gv[c] += -w.b[j] * re + w.a[j] * im;
        }
    }
}

/// The two vertices to hold in place: of `candidates` (vertex numbers in ascending order, the
/// boundary of the patch), the two farthest apart as a quick search finds them (the one farthest
/// from the first, then the one farthest from that). `None` with fewer than two candidates.
pub(crate) fn pin_pair(positions: &[[f64; 3]], candidates: &[u32]) -> Option<[usize; 2]> {
    let first = *candidates.first()? as usize;
    let farthest = |from: usize| {
        let mut best = (from, -1.0f64);
        for &c in candidates {
            let q = positions[c as usize];
            let p = positions[from];
            let d = (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2);
            if d > best.1 {
                best = (c as usize, d);
            }
        }
        best.0
    };
    let far = farthest(first);
    let other = farthest(far);
    (other != far).then_some([far, other])
}

/// The least-squares conformal map of a patch (`positions`, `triangles` indexing them), the two
/// vertices `pins` held at `(0, 0)` and `(d, 0)` with `d` their distance in space. The
/// parameters of every vertex; `None` when the patch has no triangle with an area or the
/// iteration does not give numbers.
///
/// The conjugate gradient runs a fixed number of steps at most and stops when the residual is
/// a ten-billionth of what it was; the Jacobi preconditioner is the diagonal of the system.
pub(crate) fn lscm(
    positions: &[[f64; 3]],
    triangles: &[[u32; 3]],
    pins: [usize; 2],
) -> Option<Vec<[f64; 2]>> {
    let n = positions.len();
    let ws = weights(positions, triangles);
    if ws.is_empty() || pins[0] == pins[1] {
        return None;
    }
    let (p0, p1) = (positions[pins[0]], positions[pins[1]]);
    let d = dot(
        [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]],
        [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]],
    )
    .sqrt();
    let mut fixed = vec![false; n];
    fixed[pins[0]] = true;
    fixed[pins[1]] = true;
    // The diagonal of A^T A for u and for v (the same for both).
    let mut diagonal = vec![0.0; n];
    for w in &ws {
        for j in 0..3 {
            diagonal[w.corners[j] as usize] += w.a[j] * w.a[j] + w.b[j] * w.b[j];
        }
    }
    let inverse = |i: usize| {
        if fixed[i] || diagonal[i] <= 0.0 {
            0.0
        } else {
            1.0 / diagonal[i]
        }
    };
    // x holds the unknowns (zero where fixed); the fixed values go to the right-hand side.
    let (mut u, mut v) = (vec![0.0; n], vec![0.0; n]);
    let (mut gu, mut gv) = (vec![0.0; n], vec![0.0; n]);
    let mut fixed_u = vec![0.0; n];
    fixed_u[pins[1]] = d;
    let fixed_v = vec![0.0; n];
    gradient(&ws, &fixed_u, &fixed_v, &mut gu, &mut gv);
    let mut ru: Vec<f64> = (0..n)
        .map(|i| if fixed[i] { 0.0 } else { -gu[i] })
        .collect();
    let mut rv: Vec<f64> = (0..n)
        .map(|i| if fixed[i] { 0.0 } else { -gv[i] })
        .collect();
    let mut zu: Vec<f64> = (0..n).map(|i| ru[i] * inverse(i)).collect();
    let mut zv: Vec<f64> = (0..n).map(|i| rv[i] * inverse(i)).collect();
    let (mut pu, mut pv) = (zu.clone(), zv.clone());
    let mut rz: f64 = (0..n).map(|i| ru[i] * zu[i] + rv[i] * zv[i]).sum();
    let first_residual: f64 = (0..n).map(|i| ru[i] * ru[i] + rv[i] * rv[i]).sum();
    if first_residual > 0.0 {
        let limit = (2 * n).clamp(200, 20_000);
        for _ in 0..limit {
            gradient(&ws, &pu, &pv, &mut gu, &mut gv);
            let mut curvature = 0.0;
            for i in 0..n {
                if fixed[i] {
                    gu[i] = 0.0;
                    gv[i] = 0.0;
                } else {
                    curvature += pu[i] * gu[i] + pv[i] * gv[i];
                }
            }
            if curvature.is_nan() || curvature <= 0.0 {
                break;
            }
            let step = rz / curvature;
            for i in 0..n {
                u[i] += step * pu[i];
                v[i] += step * pv[i];
                ru[i] -= step * gu[i];
                rv[i] -= step * gv[i];
            }
            let residual: f64 = (0..n).map(|i| ru[i] * ru[i] + rv[i] * rv[i]).sum();
            if residual <= 1e-20 * first_residual {
                break;
            }
            for i in 0..n {
                zu[i] = ru[i] * inverse(i);
                zv[i] = rv[i] * inverse(i);
            }
            let next: f64 = (0..n).map(|i| ru[i] * zu[i] + rv[i] * zv[i]).sum();
            let beta = next / rz;
            rz = next;
            for i in 0..n {
                pu[i] = zu[i] + beta * pu[i];
                pv[i] = zv[i] + beta * pv[i];
            }
        }
    }
    u[pins[1]] = d;
    let uv: Vec<[f64; 2]> = u.into_iter().zip(v).map(|(a, b)| [a, b]).collect();
    uv.iter().flatten().all(|c| c.is_finite()).then_some(uv)
}

/// The points turned to their principal axes (the longer first) and scaled into the unit
/// square, each axis on its own; `None` when they have no extent in one of the directions.
pub(crate) fn align(uv: &[[f64; 2]]) -> Option<Vec<[f64; 2]>> {
    let count = uv.len() as f64;
    let mean = uv.iter().fold([0.0, 0.0], |m, p| {
        [m[0] + p[0] / count, m[1] + p[1] / count]
    });
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for p in uv {
        let (x, y) = (p[0] - mean[0], p[1] - mean[1]);
        sxx += x * x;
        sxy += x * y;
        syy += y * y;
    }
    // The eigenvector of the larger eigenvalue of [[sxx, sxy], [sxy, syy]].
    let half = (sxx - syy) / 2.0;
    let root = (half * half + sxy * sxy).sqrt();
    let lambda = (sxx + syy) / 2.0 + root;
    let mut axis = if sxy.abs() > 1e-300 {
        [sxy, lambda - sxx]
    } else if sxx >= syy {
        [1.0, 0.0]
    } else {
        [0.0, 1.0]
    };
    let length = (axis[0] * axis[0] + axis[1] * axis[1]).sqrt();
    if length.is_nan() || length <= 0.0 {
        return None;
    }
    axis = [axis[0] / length, axis[1] / length];
    let side = [-axis[1], axis[0]];
    let turned: Vec<[f64; 2]> = uv
        .iter()
        .map(|p| {
            let (x, y) = (p[0] - mean[0], p[1] - mean[1]);
            [x * axis[0] + y * axis[1], x * side[0] + y * side[1]]
        })
        .collect();
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    for p in &turned {
        for k in 0..2 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    if !(high[0] > low[0] && high[1] > low[1]) {
        return None;
    }
    Some(
        turned
            .iter()
            .map(|p| {
                [
                    (p[0] - low[0]) / (high[0] - low[0]),
                    (p[1] - low[1]) / (high[1] - low[1]),
                ]
            })
            .collect(),
    )
}

/// The signed area (twice) of every triangle of the map.
fn signed_areas(uv: &[[f64; 2]], triangles: &[[u32; 3]]) -> Vec<f64> {
    triangles
        .iter()
        .map(|&[a, b, c]| {
            let (a, b, c) = (uv[a as usize], uv[b as usize], uv[c as usize]);
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        })
        .collect()
}

/// How many triangles the map turns round (those of the less common orientation) and how many it
/// flattens to nothing.
pub(crate) fn folds(uv: &[[f64; 2]], triangles: &[[u32; 3]]) -> (usize, usize) {
    let areas = signed_areas(uv, triangles);
    let positive = areas.iter().filter(|&&s| s > 1e-15).count();
    let negative = areas.iter().filter(|&&s| s < -1e-15).count();
    (positive.min(negative), areas.len() - positive - negative)
}

/// How unevenly a map spreads the area: the ratio between the 95th and the 5th percentile of
/// (area in the plane) / (area in space) over the triangles that are not folded. One for an
/// even map, a few for a good one, hundreds for a map that crushes some triangles.
pub(crate) fn area_spread(positions: &[[f64; 3]], triangles: &[[u32; 3]], uv: &[[f64; 2]]) -> f64 {
    let planar = signed_areas(uv, triangles);
    let mut ratios: Vec<f64> = triangles
        .iter()
        .zip(&planar)
        .filter_map(|(&[a, b, c], &s)| {
            let (p, q, r) = (
                positions[a as usize],
                positions[b as usize],
                positions[c as usize],
            );
            let n = cross(
                [q[0] - p[0], q[1] - p[1], q[2] - p[2]],
                [r[0] - p[0], r[1] - p[1], r[2] - p[2]],
            );
            let space = dot(n, n).sqrt();
            (space > 0.0 && s.abs() > 0.0).then(|| s.abs() / space)
        })
        .collect();
    if ratios.len() < 2 {
        return f64::INFINITY;
    }
    ratios.sort_by(f64::total_cmp);
    let at = |q: f64| ratios[((ratios.len() - 1) as f64 * q).round() as usize];
    at(0.95) / at(0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nurbs::testing::{annulus, grid};

    fn edge_lengths(positions: &[[f64; 3]], triangles: &[[u32; 3]]) -> Vec<(usize, usize, f64)> {
        let mut edges = Vec::new();
        for &[a, b, c] in triangles {
            for (p, q) in [(a, b), (b, c), (c, a)] {
                let (p, q) = (p as usize, q as usize);
                let (x, y) = (positions[p], positions[q]);
                let d =
                    ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt();
                edges.push((p, q, d));
            }
        }
        edges
    }

    fn boundary_vertices(count: usize, triangles: &[[u32; 3]]) -> Vec<u32> {
        let mut uses = std::collections::BTreeMap::new();
        for &[a, b, c] in triangles {
            for (p, q) in [(a, b), (b, c), (c, a)] {
                *uses.entry((p.min(q), p.max(q))).or_insert(0) += 1;
            }
        }
        let mut on = vec![false; count];
        for (&(p, q), &k) in &uses {
            if k == 1 {
                on[p as usize] = true;
                on[q as usize] = true;
            }
        }
        (0..count as u32).filter(|&i| on[i as usize]).collect()
    }

    #[test]
    fn a_flat_patch_keeps_its_lengths() {
        // A tilted flat rectangle: the map is a rigid motion.
        let (positions, triangles) = grid(9, 5, |u, v| {
            [4.0 * u + 0.3 * v, 2.0 * v + 0.5 * u, 0.7 * u + 0.1 * v]
        });
        let boundary = boundary_vertices(positions.len(), &triangles);
        let pins = pin_pair(&positions, &boundary).expect("pins");
        let uv = lscm(&positions, &triangles, pins).expect("maps");
        for (p, q, d) in edge_lengths(&positions, &triangles) {
            let e = ((uv[p][0] - uv[q][0]).powi(2) + (uv[p][1] - uv[q][1]).powi(2)).sqrt();
            assert!((e - d).abs() < 1e-6 * d.max(1.0), "{e} {d}");
        }
        assert_eq!(folds(&uv, &triangles), (0, 0));
    }

    #[test]
    fn a_cylinder_wall_is_unrolled_without_distortion() {
        // A quarter of a cylinder of radius 3 and height 5 is developable.
        let (positions, triangles) = grid(14, 6, |u, v| {
            let angle = u * std::f64::consts::FRAC_PI_2;
            [3.0 * angle.cos(), 3.0 * angle.sin(), 5.0 * v]
        });
        let boundary = boundary_vertices(positions.len(), &triangles);
        let pins = pin_pair(&positions, &boundary).expect("pins");
        let uv = lscm(&positions, &triangles, pins).expect("maps");
        // The two pinned vertices are held at their distance in space, which is shorter than the
        // way round the wall: the whole map is smaller by one factor, and every edge by that same
        // factor.
        let ratios: Vec<f64> = edge_lengths(&positions, &triangles)
            .into_iter()
            .map(|(p, q, d)| {
                ((uv[p][0] - uv[q][0]).powi(2) + (uv[p][1] - uv[q][1]).powi(2)).sqrt() / d
            })
            .collect();
        let low = ratios.iter().copied().fold(f64::INFINITY, f64::min);
        let high = ratios.iter().copied().fold(0.0, f64::max);
        assert!(high - low < 1e-4 * high, "{low} {high}");
        assert_eq!(folds(&uv, &triangles), (0, 0));
        assert!(area_spread(&positions, &triangles, &uv) < 1.2);
    }

    #[test]
    fn a_patch_with_a_hole_is_mapped_without_folds() {
        let (positions, triangles) = annulus(24, 5, 1.0, 3.0);
        let boundary = boundary_vertices(positions.len(), &triangles);
        let pins = pin_pair(&positions, &boundary).expect("pins");
        let uv = lscm(&positions, &triangles, pins).expect("maps");
        assert_eq!(folds(&uv, &triangles), (0, 0));
        // The hole stays a hole: the inner ring is not mapped onto the outer one.
        let inner: Vec<_> = (0..24).map(|k| uv[k]).collect();
        let outer: Vec<_> = (0..24).map(|k| uv[5 * 24 + k]).collect();
        let centre = outer
            .iter()
            .fold([0.0, 0.0], |c, p| [c[0] + p[0] / 24.0, c[1] + p[1] / 24.0]);
        let radius = |points: &[[f64; 2]]| {
            points
                .iter()
                .map(|p| ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt())
                .sum::<f64>()
                / points.len() as f64
        };
        assert!(
            radius(&inner) < 0.6 * radius(&outer),
            "{} {}",
            radius(&inner),
            radius(&outer)
        );
    }

    #[test]
    fn a_map_that_turns_a_triangle_round_is_counted() {
        let triangles = [[0u32, 1, 2], [1, 3, 2], [2, 3, 4]];
        let good = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0], [0.5, 2.0]];
        assert_eq!(folds(&good, &triangles), (0, 0));
        // Move the last vertex across the edge 2-3: the last triangle is turned round.
        let bad = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0], [0.5, 0.2]];
        assert_eq!(folds(&bad, &triangles), (1, 0));
        // A flat triangle is counted apart.
        let flat = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0], [2.0, 1.0]];
        assert_eq!(folds(&flat, &triangles).1, 1);
    }

    #[test]
    fn the_axes_are_turned_to_the_long_side_and_scaled() {
        // A thin rectangle turned by 30 degrees.
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let mut points = Vec::new();
        for i in 0..=10 {
            for j in 0..=2 {
                let (x, y) = (i as f64 * 1.0, j as f64 * 0.2);
                points.push([c * x - s * y + 5.0, s * x + c * y - 2.0]);
            }
        }
        let aligned = align(&points).expect("extent");
        // The long side runs along the first axis: a point at the end of it has u = 0 or 1.
        let us: Vec<f64> = aligned.iter().map(|p| p[0]).collect();
        let vs: Vec<f64> = aligned.iter().map(|p| p[1]).collect();
        assert!((us.iter().copied().fold(f64::INFINITY, f64::min)).abs() < 1e-12);
        assert!((us.iter().copied().fold(0.0, f64::max) - 1.0).abs() < 1e-12);
        assert!((vs.iter().copied().fold(0.0, f64::max) - 1.0).abs() < 1e-12);
        // Points in a row along the long side have the same v.
        assert!(
            (aligned[0][1] - aligned[3][1]).abs() < 1e-9
                || (aligned[0][1] - aligned[6][1]).abs() < 1e-9
        );
        assert!(align(&[[1.0, 1.0], [1.0, 1.0]]).is_none());
    }

    #[test]
    fn the_same_patch_gives_the_same_map_twice() {
        let (positions, triangles) =
            grid(11, 7, |u, v| [5.0 * u, 3.0 * v, 0.4 * (3.0 * u).sin() * v]);
        let boundary = boundary_vertices(positions.len(), &triangles);
        let pins = pin_pair(&positions, &boundary).expect("pins");
        let a = lscm(&positions, &triangles, pins).expect("maps");
        let b = lscm(&positions, &triangles, pins).expect("maps");
        let bytes = |uv: &[[f64; 2]]| {
            uv.iter()
                .flatten()
                .flat_map(|c| c.to_le_bytes())
                .collect::<Vec<u8>>()
        };
        assert_eq!(bytes(&a), bytes(&b));
    }

    #[test]
    fn pins_are_the_two_far_ends() {
        let positions = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [5.0, 1.0, 0.0],
        ];
        assert_eq!(pin_pair(&positions, &[0, 1, 2, 3]), Some([2, 0]));
        assert_eq!(pin_pair(&positions, &[1]), None);
        assert_eq!(pin_pair(&positions, &[]), None);
    }
}
