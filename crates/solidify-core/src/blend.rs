// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Strips of loose facets that a ball of one radius, rolling between two recognised faces, explains.
//!
//! A CAD defines a fillet or a round by two faces and one radius: the ball of that radius that touches both. Its
//! centre runs along the *spine*, the curve where the two faces moved by the radius (towards the side the ball is on)
//! meet, and the blend is the tube of that radius round the spine. A vertex `v` is on the blend when the point `c` of
//! the spine nearest to `v` is at the radius from it: `c` solves three equations, `d_A(c) = s r`, `d_B(c) = s r` (the
//! signed distances from the faces, `s` = -1 for a round, +1 for a fillet) and `(v - c) . t(c) = 0` (`t` the tangent of the
//! spine, the cross product of the normals: `v - c` stands across it), and the signed distance of `v` from the blend
//! is `|v - c| - r`. Without the last equation (`|c - v| = r` in its place) every radius below the true one has
//! a solution for every vertex and the radius has no minimum.
//!
//! The radius is the only number to find: for each pair of faces and each side, the radius that puts most
//! vertices on the blend (a soft count of them, from a scale of many limits down to one), then the facets all of
//! whose corners are on it are the strip. Strips are taken one after the other, the one that explains most first.

use crate::brep::solve3;
use crate::curved::Curved;
use crate::validate::{cross, dot, norm, sub};

/// The sine of the smallest turn between the two faces of a blend: ten degrees, as for faces that graze one another
/// in `brep.rs`. Closer than that the faces are tangent and a blend between them has no radius to speak of.
pub(crate) const GRAZING_SINE: f64 = 0.1736;
/// A vertex is on the blend within this many times the limit the program holds a corner to (the tolerance for a corner
/// inside a face, the boundary limit for one on an edge): the limit itself is what a corner is allowed to be off, and
/// the blend is a second surface the corner has to be near, so twice.
const LIMITS: f64 = 2.0;
/// A strip needs this many vertices inside it (touching no recognised face) that agree: the radius is the one number
/// that is free, so four agreeing vertices are three more than it can make agree by itself.
pub(crate) const MIN_INNER: usize = 4;
/// Strips taken from one patch at most (a patch with more has seams of other kinds than blends).
const MAX_ROUNDS: usize = 6;
/// Radii of the first scan, spread evenly in their logarithm over the range.
const COARSE_RADII: usize = 100;
/// Radii of each narrowing: the best one of the last step and two steps to each side of it.
const ZOOM: usize = 31;
/// The scales, in limits, at which the count of vertices on the blend is made: wide ones find the radius to a few
/// per cent whatever the noise, the last one is the limit itself.
const SCALES: [f64; 4] = [30.0, 10.0, 3.0, 1.0];
/// Vertices that a pair of faces is first tried with, and those the radius of the best ones is found with.
const SCREEN_VERTICES: usize = 24;
const FIT_VERTICES: usize = 60;
/// The pairs of faces (with their sides) that go on from the first try to the second, and from the second to the full one.
const KEEP_FIRST: usize = 12;
const KEEP: usize = 4;
/// Vertices of the first try, which is made of every pair there is.
const FIRST_VERTICES: usize = 8;
/// The most faces across a patch that are paired (a network of fillets has as many of them as it has fragments).
pub(crate) const MAX_NEIGHBOURS: usize = 16;

/// The steps after which a run of [`centre`] whose residual is not under this share of the first one is given up.
const STALL_STEPS: usize = 3;
const STALL_RATIO: f64 = 0.5;

/// A recognised face as a signed distance: positive on the outer side of the solid.
#[derive(Clone, Copy)]
pub(crate) enum Field<'a> {
    Plane {
        point: [f64; 3],
        /// Unit normal, pointing out of the solid.
        normal: [f64; 3],
    },
    Curved {
        surface: &'a Curved,
        /// -1 where the normal of the face points towards the axis (a hole), else 1.
        sign: f64,
    },
}

impl<'a> Field<'a> {
    /// The field of a curved surface; none for a free-form wall, whose distance is no closed form.
    pub(crate) fn of(surface: &'a Curved) -> Option<Field<'a>> {
        let concave = match surface {
            Curved::Cylinder(c) => c.concave,
            Curved::Cone(c) => c.concave,
            Curved::Torus(t) => t.concave,
            Curved::Sphere(s) => s.concave,
            Curved::Extrusion(_) => return None,
        };
        Some(Field::Curved {
            surface,
            sign: if concave { -1.0 } else { 1.0 },
        })
    }

    /// The signed distance of `p` and the unit normal there.
    pub(crate) fn at(&self, p: [f64; 3]) -> Option<(f64, [f64; 3])> {
        match self {
            Field::Plane { point, normal } => Some((dot(*normal, sub(p, *point)), *normal)),
            Field::Curved { surface, sign } => {
                let (g, d) = surface.gradient_and_distance(p)?;
                Some((sign * d, g.map(|x| sign * x)))
            }
        }
    }
}

/// The residuals of the three equations at the guess `c` for the vertex `v`.
fn equations(a: &Field, b: &Field, v: [f64; 3], c: [f64; 3], r: f64, s: f64) -> Option<[f64; 3]> {
    let (da, ga) = a.at(c)?;
    let (db, gb) = b.at(c)?;
    let t = cross(ga, gb);
    let length = norm(t);
    if length < 1e-9 {
        return None;
    }
    Some([
        da - s * r,
        db - s * r,
        dot(sub(v, c), t.map(|x| x / length)),
    ])
}

/// The point of the spine of radius `r` that is nearest to `v` (Newton on the three equations, started half way between
/// the normals of the faces at `v`, on the side the ball is on). None when the equations have no solution near.
#[allow(clippy::needless_range_loop)] // a 3x3 system is clearer with its indices
pub(crate) fn centre(a: &Field, b: &Field, v: [f64; 3], r: f64, s: f64) -> Option<[f64; 3]> {
    let (_, ga) = a.at(v)?;
    let (_, gb) = b.at(v)?;
    let mid = [ga[0] + gb[0], ga[1] + gb[1], ga[2] + gb[2]];
    let length = norm(mid);
    if length < 1e-9 {
        return None;
    }
    let mut c: [f64; 3] = std::array::from_fn(|k| v[k] + s * r * mid[k] / length);
    // steps small against the radius: the differences of the equations are taken over a millionth of it
    let (h, limit) = (1e-6 * r, 1e-8 * r);
    let mut first = 0.0f64;
    for step in 0..30 {
        let f = equations(a, b, v, c, r, s)?;
        if f.iter().all(|x| x.abs() <= limit) {
            return Some(c);
        }
        // Newton's residual falls geometrically inside its basin: one that is not under STALL_RATIO of its first value after
        // STALL_STEPS steps is going round, and the rest of its 30 steps is the cost of most of the search (it changed no tube
        // on the reference CAD parts at the medium mesh and on the reference models; at the fine mesh one part gains two)
        let size = f.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        if step == 0 {
            first = size;
        } else if step == STALL_STEPS && size > STALL_RATIO * first {
            return None;
        }
        let mut jacobian = [[0.0; 3]; 3];
        for col in 0..3 {
            let mut p = c;
            p[col] += h;
            let g = equations(a, b, v, p, r, s)?;
            for row in 0..3 {
                jacobian[row][col] = (g[row] - f[row]) / h;
            }
        }
        let step = solve3(jacobian, f)?;
        // never farther than half a radius at a time
        let scale = (0.5 * r / norm(step)).min(1.0);
        c = std::array::from_fn(|k| c[k] - scale * step[k]);
    }
    None
}

/// The signed distance of `v` from the blend of radius `r`, and the point of the spine it belongs to.
pub(crate) fn residual(
    a: &Field,
    b: &Field,
    v: [f64; 3],
    r: f64,
    s: f64,
) -> Option<(f64, [f64; 3])> {
    let c = centre(a, b, v, r, s)?;
    Some((norm(sub(v, c)) - r, c))
}

/// A vertex the radius is searched with, and how far from the blend it may be to count.
struct Probe {
    position: [f64; 3],
    limit: f64,
}

/// How many of `probes` are on the blend of radius `r`, softly: each counts `1 / (1 + (e / (scale limit))^2)`.
fn count(a: &Field, b: &Field, s: f64, probes: &[Probe], r: f64, scale: f64) -> f64 {
    probes
        .iter()
        .map(|p| match residual(a, b, p.position, r, s) {
            Some((e, _)) => 1.0 / (1.0 + (e / (scale * p.limit)).powi(2)),
            None => 0.0,
        })
        .sum()
}

/// The radius in `range` that puts most of `probes` on the blend, with the count there; the coarse scan at the widest
/// scale, then a narrowing round the best radius at each scale in turn.
fn fit_radius(
    a: &Field,
    b: &Field,
    s: f64,
    probes: &[Probe],
    scales: &[f64],
    range: (f64, f64),
) -> Option<(f64, f64)> {
    let ratio = (range.1 / range.0).powf(1.0 / (COARSE_RADII - 1) as f64);
    let (mut best, mut at) = (0.0, range.0);
    for k in 0..COARSE_RADII {
        let r = range.0 * ratio.powi(k as i32);
        let n = count(a, b, s, probes, r, scales[0]);
        if n > best {
            (best, at) = (n, r);
        }
    }
    if best <= 0.0 {
        return None;
    }
    let (mut low, mut high) = (at / ratio, at * ratio);
    for &scale in scales {
        let (mut top, mut pick) = (-1.0, low);
        for k in 0..ZOOM {
            let r = low + (high - low) * k as f64 / (ZOOM - 1) as f64;
            let n = count(a, b, s, probes, r, scale);
            if n > top {
                (top, pick) = (n, r);
            }
        }
        (best, at) = (top, pick);
        let step = (high - low) / (ZOOM - 1) as f64;
        (low, high) = ((at - 2.0 * step).max(0.5 * range.0), at + 2.0 * step);
    }
    Some((at, best))
}

/// `count` entries of `list`, evenly spread.
fn spread(list: &[usize], count: usize) -> Vec<usize> {
    let step = list.len().div_ceil(count.max(1)).max(1);
    list.iter().copied().step_by(step).collect()
}

/// A patch of loose facets between recognised faces.
pub(crate) struct Strip<'a> {
    /// The corners of the facets.
    pub vertices: Vec<[f64; 3]>,
    /// For each corner: no recognised face touches it.
    pub inner: Vec<bool>,
    /// The facets (a triangle, or a flat facet of a few), by the numbers of their corners.
    pub units: Vec<Vec<usize>>,
    /// The faces across the outline that have a distance field, the ones that fix a surface best first.
    pub neighbours: Vec<Field<'a>>,
    /// The radii a blend may have: from what the mesh can show (the median edge) to what the strip can hold.
    pub radii: (f64, f64),
}

/// What explains some of the facets of a strip.
#[derive(Debug, Clone)]
pub(crate) struct Segment {
    /// The two faces (numbers among the neighbours), and the side the ball is on: -1 a round, +1 a fillet.
    pub faces: [usize; 2],
    pub sign: f64,
    pub radius: f64,
    /// The facets (numbers among the units) that are on the blend.
    pub units: Vec<usize>,
}

/// The strips of `strip`: the blends of one radius that explain its facets, `tolerance` being what the program holds a corner
/// to inside a face and `boundary` what it holds one on an edge to.
pub(crate) fn find(strip: &Strip, tolerance: f64, boundary: f64) -> Vec<Segment> {
    let n = strip.neighbours.len();
    let limit: Vec<f64> = strip
        .inner
        .iter()
        .map(|&inner| LIMITS * if inner { tolerance } else { boundary })
        .collect();
    let pairs: Vec<(usize, usize)> = (0..n)
        .flat_map(|i| (i + 1..n).map(move |j| (i, j)))
        .collect();
    let (mut alive, mut found) = (vec![true; strip.units.len()], Vec::new());
    let probe = |v: usize| Probe {
        position: strip.vertices[v],
        limit: limit[v],
    };
    for _ in 0..MAX_ROUNDS {
        let mut live: Vec<usize> = (0..strip.units.len())
            .filter(|&u| alive[u])
            .flat_map(|u| strip.units[u].iter().copied())
            .collect();
        live.sort_unstable();
        live.dedup();
        let (inner, edge): (Vec<usize>, Vec<usize>) = live.iter().partition(|&&v| strip.inner[v]);
        if inner.len() < MIN_INNER {
            break;
        }
        let pick = |count: usize| -> Vec<Probe> {
            spread(&inner, count * 7 / 10)
                .into_iter()
                .chain(spread(&edge, count * 3 / 10))
                .map(probe)
                .collect()
        };
        // the first try: a coarse scan of every pair with a few vertices, then the best ones again with more
        let scan = |probes: &[Probe],
                    radii: &[f64],
                    pairs: &mut dyn Iterator<Item = (usize, usize, f64)>| {
            pairs
                .map(|(i, j, s)| {
                    let best = radii
                        .iter()
                        .map(|&r| {
                            count(
                                &strip.neighbours[i],
                                &strip.neighbours[j],
                                s,
                                probes,
                                r,
                                SCALES[1],
                            )
                        })
                        .fold(0.0, f64::max);
                    (best, i, j, s)
                })
                .collect::<Vec<_>>()
        };
        let first = pick(FIRST_VERTICES);
        let mut every = pairs.iter().flat_map(|&(i, j)| [(i, j, 1.0), (i, j, -1.0)]);
        let mut tried = scan(
            &first,
            &range_of(strip.radii, COARSE_RADII * 2 / 5),
            &mut every,
        );
        tried.sort_by(|x, y| y.0.total_cmp(&x.0));
        let mut best_pairs = tried.iter().take(KEEP_FIRST).map(|&(_, i, j, s)| (i, j, s));
        let mut tried = scan(
            &pick(SCREEN_VERTICES),
            &range_of(strip.radii, COARSE_RADII / 2),
            &mut best_pairs,
        );
        tried.sort_by(|x, y| y.0.total_cmp(&x.0));
        let fit = pick(FIT_VERTICES);
        let mut best: Option<(usize, Segment)> = None;
        for &(_, i, j, s) in tried.iter().take(KEEP) {
            let (a, b) = (&strip.neighbours[i], &strip.neighbours[j]);
            let Some((r, _)) = fit_radius(a, b, s, &fit, &SCALES, strip.radii) else {
                continue;
            };
            if r <= strip.radii.0 * 1.001 || r >= strip.radii.1 * 0.999 {
                continue;
            }
            let (mut on, mut sines, mut turns) =
                (vec![false; strip.vertices.len()], Vec::new(), Vec::new());
            for &v in &live {
                if let Some((e, c)) = residual(a, b, strip.vertices[v], r, s)
                    && e.abs() <= limit[v]
                {
                    on[v] = true;
                    if let (Some((_, ga)), Some((_, gb))) = (a.at(c), b.at(c)) {
                        sines.push(norm(cross(ga, gb)));
                        turns.push(dot(ga, gb));
                    }
                }
            }
            let units: Vec<usize> = (0..strip.units.len())
                .filter(|&u| alive[u] && strip.units[u].iter().all(|&v| on[v]))
                .collect();
            let corners: Vec<usize> = {
                let mut all: Vec<usize> = units
                    .iter()
                    .flat_map(|&u| strip.units[u].iter().copied())
                    .collect();
                all.sort_unstable();
                all.dedup();
                all
            };
            let inside = corners.iter().filter(|&&v| strip.inner[v]).count();
            // the strip touches both faces: two of its edge corners on each, to the limit
            let touches = |f: &Field| {
                corners
                    .iter()
                    .filter(|&&v| !strip.inner[v])
                    .filter(|&&v| {
                        f.at(strip.vertices[v])
                            .is_some_and(|(d, _)| d.abs() <= limit[v])
                    })
                    .count()
                    >= 2
            };
            let median = |mut x: Vec<f64>| {
                x.sort_by(f64::total_cmp);
                x.get(x.len() / 2).copied()
            };
            // the faces turn by ten degrees at least (and by less than a straight fold back) where the ball rolls
            let turning = median(sines).is_some_and(|x| x >= GRAZING_SINE)
                && median(turns).is_some_and(|x| x > -0.985);
            if inside >= MIN_INNER && turning && touches(a) && touches(b) {
                let weight: usize = units
                    .iter()
                    .map(|&u| strip.units[u].len().saturating_sub(2).max(1))
                    .sum();
                if best.as_ref().is_none_or(|(w, _)| weight > *w) {
                    best = Some((
                        weight,
                        Segment {
                            faces: [i, j],
                            sign: s,
                            radius: r,
                            units,
                        },
                    ));
                }
            }
        }
        let Some((_, segment)) = best else {
            break;
        };
        for &u in &segment.units {
            alive[u] = false;
        }
        found.push(segment);
    }
    found
}

/// `count` radii of `range`, evenly spread in their logarithm.
fn range_of(range: (f64, f64), count: usize) -> Vec<f64> {
    let ratio = (range.1 / range.0).powf(1.0 / (count - 1) as f64);
    (0..count).map(|k| range.0 * ratio.powi(k as i32)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cylinder::Cylinder;

    /// A rotation about a unit axis by an angle (Rodrigues), as a matrix.
    fn rotation(axis: [f64; 3], angle: f64) -> [[f64; 3]; 3] {
        let n = norm(axis);
        let [x, y, z] = axis.map(|c| c / n);
        let (s, c) = angle.sin_cos();
        let k = 1.0 - c;
        [
            [c + x * x * k, x * y * k - z * s, x * z * k + y * s],
            [y * x * k + z * s, c + y * y * k, y * z * k - x * s],
            [z * x * k - y * s, z * y * k + x * s, c + z * z * k],
        ]
    }

    fn apply(m: &[[f64; 3]; 3], p: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|i| dot(m[i], p))
    }

    /// A plate with its top face at `z = 0` and a round boss of radius `boss` standing on it, its axis `tilt` radians from the
    /// plate's normal, with a fillet of radius `r` between them over `sweep` radians of the way round the boss, made as
    /// the definition says: the ball's centre on the plane moved up by `r` and on the cylinder moved out by `r`, the
    /// blend the arc of the ball between the two touching points. `radius` says how the radius changes along the way (1
    /// for a constant one). The mesh is `across` steps over the arc and `along` over the sweep; `scale`, a rotation and a
    /// shift are applied to everything. Returns the two faces, the vertices, which are inside, and the facets.
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn fillet(
        tilt: f64,
        boss: f64,
        r: f64,
        sweep: f64,
        across: usize,
        along: usize,
        radius: impl Fn(f64) -> f64,
        (scale, turn, shift): (f64, [[f64; 3]; 3], [f64; 3]),
    ) -> (
        Curved,
        ([f64; 3], [f64; 3]),
        Vec<[f64; 3]>,
        Vec<bool>,
        Vec<Vec<usize>>,
    ) {
        let axis = [tilt.sin(), 0.0, tilt.cos()];
        let e1 = [tilt.cos(), 0.0, -tilt.sin()];
        let e2 = [0.0, 1.0, 0.0];
        let place = |p: [f64; 3]| -> [f64; 3] {
            let q = apply(&turn, p.map(|x| x * scale));
            std::array::from_fn(|k| q[k] + shift[k])
        };
        let direction = |d: [f64; 3]| apply(&turn, d);
        let cylinder = Curved::Cylinder(Cylinder {
            origin: place([0.0, 0.0, -5.0]),
            axis: direction(axis),
            ref_dir: direction(e1),
            radius: boss * scale,
            concave: false,
        });
        let plane = (place([0.0, 0.0, 0.0]), direction([0.0, 0.0, 1.0]));
        let (mut vertices, mut inner, mut units) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..=along {
            let psi = sweep * i as f64 / along as f64;
            let rr = r * radius(i as f64 / along as f64);
            let radial: [f64; 3] = std::array::from_fn(|k| psi.cos() * e1[k] + psi.sin() * e2[k]);
            // the centre: on the cylinder moved out by rr and at height rr over the plate
            let h = (rr + 5.0 - (boss + rr) * radial[2]) / axis[2];
            let c: [f64; 3] = std::array::from_fn(|k| {
                (boss + rr) * radial[k] + h * axis[k] + if k == 2 { -5.0 } else { 0.0 }
            });
            let (va, vb) = ([0.0, 0.0, -1.0], radial.map(|x| -x));
            let phi = dot(va, vb).clamp(-1.0, 1.0).acos();
            for j in 0..=across {
                let t = j as f64 / across as f64;
                let w = |u: f64| ((1.0 - u) * phi).sin() / phi.sin();
                let (wa, wb) = (w(t), (t * phi).sin() / phi.sin());
                let p: [f64; 3] = std::array::from_fn(|k| c[k] + rr * (wa * va[k] + wb * vb[k]));
                vertices.push(place(p));
                inner.push(j != 0 && j != across);
            }
        }
        for i in 0..along {
            for j in 0..across {
                let at = |i: usize, j: usize| i * (across + 1) + j;
                units.push(vec![at(i, j), at(i + 1, j), at(i, j + 1)]);
                units.push(vec![at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
            }
        }
        (cylinder, plane, vertices, inner, units)
    }

    fn explained(
        tilt: f64,
        r: f64,
        sweep: f64,
        across: usize,
        along: usize,
        radius: impl Fn(f64) -> f64,
        frame: (f64, [[f64; 3]; 3], [f64; 3]),
    ) -> (Vec<Segment>, usize) {
        let (cylinder, (point, normal), vertices, inner, units) =
            fillet(tilt, 8.0, r, sweep, across, along, radius, frame);
        let scale = frame.0;
        let strip = Strip {
            vertices,
            inner,
            units,
            neighbours: vec![
                Field::Plane { point, normal },
                Field::of(&cylinder).expect("a cylinder has a field"),
            ],
            radii: (0.1 * r * scale, 8.0 * r * scale / GRAZING_SINE),
        };
        let found = find(&strip, 1e-5 * scale, 1e-4 * scale);
        let total = strip.units.len();
        (found, total)
    }

    const NO_TURN: (f64, [[f64; 3]; 3], [f64; 3]) = (
        1.0,
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        [0.0; 3],
    );

    #[test]
    fn a_fillet_of_one_radius_between_a_plate_and_a_tilted_boss_gives_its_radius_back() {
        for tilt in [0.0f64, 30.0, 45.0] {
            for r in [0.3, 0.8, 1.5] {
                let (found, total) = explained(tilt.to_radians(), r, 4.0, 6, 60, |_| 1.0, NO_TURN);
                assert_eq!(found.len(), 1, "tilt {tilt} r {r}: {found:?}");
                assert_eq!(found[0].units.len(), total, "every facet is on it");
                // to a micrometre, in the units of a model in millimetres
                assert!(
                    (found[0].radius - r).abs() < 1e-3,
                    "tilt {tilt}: {} for {r}",
                    found[0].radius
                );
                assert_eq!(
                    found[0].sign, 1.0,
                    "a fillet: the ball is outside the solid"
                );
            }
        }
    }

    #[test]
    fn the_radius_is_the_same_scaled_turned_shifted_and_with_a_finer_or_coarser_mesh() {
        let turn = rotation([1.0, 2.0, -0.5], 0.7);
        for (scale, frame_turn, shift) in [
            (0.1, NO_TURN.1, [0.0; 3]),
            (10.0, NO_TURN.1, [0.0; 3]),
            (1.0, turn, [3.0, -2.0, 7.0]),
            (1.0, NO_TURN.1, [500.0, -240.0, 30.0]),
        ] {
            for (across, along) in [(4, 40), (6, 60), (12, 120)] {
                let (found, total) = explained(
                    30f64.to_radians(),
                    0.8,
                    4.0,
                    across,
                    along,
                    |_| 1.0,
                    (scale, frame_turn, shift),
                );
                assert_eq!(
                    found.len(),
                    1,
                    "scale {scale} mesh {across}x{along}: {found:?}"
                );
                assert_eq!(found[0].units.len(), total);
                assert!(
                    (found[0].radius - 0.8 * scale).abs() < 1e-3 * scale,
                    "scale {scale}: {}",
                    found[0].radius
                );
            }
        }
    }

    #[test]
    fn a_radius_that_changes_along_the_way_is_not_one_blend() {
        let (found, total) = explained(
            30f64.to_radians(),
            0.8,
            4.0,
            6,
            60,
            |t| 1.0 + 0.5 * t,
            NO_TURN,
        );
        let covered: usize = found.iter().map(|s| s.units.len()).sum();
        assert!(covered * 10 < total, "{covered} of {total} facets");
    }

    #[test]
    fn a_strip_with_fewer_than_four_corners_inside_stays_as_it_is() {
        // two steps along and one across: one corner inside at each of the three stations
        let (found, _) = explained(30f64.to_radians(), 0.8, 0.2, 2, 2, |_| 1.0, NO_TURN);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn the_corner_where_three_fillets_meet_stays_as_it_is() {
        // a floor and two walls at right angles, a fillet of radius r along each of the three edges, and the sphere of the
        // ball in the corner where they meet: the three strips are blends of two faces, the corner touches three
        let r = 0.8;
        let planes = [
            ([0.0; 3], [0.0, 0.0, 1.0]),
            ([0.0; 3], [1.0, 0.0, 0.0]),
            ([0.0; 3], [0.0, 1.0, 0.0]),
        ];
        let (mut vertices, mut inner, mut units) =
            (Vec::new(), Vec::new(), Vec::<Vec<usize>>::new());
        let slerp = |a: [f64; 3], b: [f64; 3], t: f64| -> [f64; 3] {
            let phi = std::f64::consts::FRAC_PI_2 * t;
            std::array::from_fn(|k| phi.cos() * a[k] + phi.sin() * b[k])
        };
        // the strips: (centre line start, way along, the two directions to the touching points)
        let strips = [
            (
                [r, 0.0, r],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, -1.0],
                [-1.0, 0.0, 0.0],
            ),
            (
                [0.0, r, r],
                [1.0, 0.0, 0.0],
                [0.0, 0.0, -1.0],
                [0.0, -1.0, 0.0],
            ),
            (
                [r, r, 0.0],
                [0.0, 0.0, 1.0],
                [-1.0, 0.0, 0.0],
                [0.0, -1.0, 0.0],
            ),
        ];
        let (across, along) = (6usize, 20usize);
        let mut strip_units = 0;
        for (base, way, va, vb) in strips {
            let first = vertices.len();
            for i in 0..=along {
                let t = r + 6.0 * i as f64 / along as f64;
                for j in 0..=across {
                    let e = slerp(va, vb, j as f64 / across as f64);
                    vertices.push(std::array::from_fn(|k| base[k] + t * way[k] + r * e[k]));
                    inner.push(j != 0 && j != across);
                }
            }
            for i in 0..along {
                for j in 0..across {
                    let at = |i: usize, j: usize| first + i * (across + 1) + j;
                    units.push(vec![at(i, j), at(i + 1, j), at(i, j + 1)]);
                    units.push(vec![at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                }
            }
        }
        strip_units += units.len();
        // the corner: the octant of the sphere about (r, r, r) that faces the corner, its grid kept off the poles and
        // the arcs where the strips touch it, so that no facet is a point or lies along them
        let first = vertices.len();
        let n = 12usize;
        for i in 0..n {
            for j in 0..n {
                let (theta, phi) = (
                    std::f64::consts::FRAC_PI_2 * (i as f64 + 0.5) / n as f64,
                    std::f64::consts::FRAC_PI_2 * (j as f64 + 0.5) / n as f64,
                );
                let u = [
                    theta.sin() * phi.cos(),
                    theta.sin() * phi.sin(),
                    theta.cos(),
                ];
                vertices.push(std::array::from_fn(|k| r - r * u[k]));
                inner.push(true);
            }
        }
        for i in 0..n - 1 {
            for j in 0..n - 1 {
                let at = |i: usize, j: usize| first + i * n + j;
                units.push(vec![at(i, j), at(i + 1, j), at(i, j + 1)]);
                units.push(vec![at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
            }
        }
        let total = units.len();
        let strip = Strip {
            vertices,
            inner,
            units,
            neighbours: planes
                .iter()
                .map(|&(point, normal)| Field::Plane { point, normal })
                .collect(),
            radii: (0.1 * r, 8.0 * r / GRAZING_SINE),
        };
        let found = find(&strip, 1e-5, 1e-4);
        assert_eq!(found.len(), 3, "{found:?}");
        for segment in &found {
            assert!((segment.radius - r).abs() < 1e-3, "{}", segment.radius);
            assert!(
                segment.units.iter().all(|&u| u < strip_units),
                "a facet of the corner is in a strip"
            );
        }
        let covered: usize = found.iter().map(|s| s.units.len()).sum();
        assert_eq!(
            covered, strip_units,
            "the strips are all of the facets of the three fillets"
        );
        assert!(covered < total, "the corner stays");
    }
}
