// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! How far a fitted surface is from the mesh it was fitted to, in both directions.
//!
//! The fit controls the distance of the **vertices** from the surface, which is what the
//! converter reports for every other surface too. The vertices of a mesh from a CAD lie on the
//! true surface, but its flat triangles do not: they cut inside (or outside) it by their
//! sagitta, so a surface through the vertices is as far from the middle of a coarse triangle as
//! the triangle is from the truth. Two more numbers say what the fit did between the vertices:
//!
//! * **mesh to surface**: points spread over the triangles, each to its nearest point of the
//!   surface (the facets are within this of the surface);
//! * **surface to mesh**: points of the surface over the footprint of every triangle (at the
//!   parameters its corners suggest), each to the nearest of the triangles round it (the
//!   surface is within this of the facets). A surface that wanders between sparse vertices
//!   shows here, and nowhere else.

use super::surface::BSplineSurface;

/// The largest, the 99th percentile and the mean of a set of distances.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Distances {
    /// The largest.
    pub max: f64,
    /// The 99th percentile (nearest rank).
    pub p99: f64,
    /// The mean.
    pub mean: f64,
}

impl Distances {
    /// The numbers of `values` (all zero for none).
    pub(crate) fn of(values: &[f64]) -> Distances {
        if values.is_empty() {
            return Distances::default();
        }
        let mut sorted = values.to_vec();
        sorted.sort_by(f64::total_cmp);
        let rank = ((sorted.len() as f64 * 0.99).ceil() as usize).clamp(1, sorted.len());
        Distances {
            max: sorted[sorted.len() - 1],
            p99: sorted[rank - 1],
            mean: sorted.iter().sum::<f64>() / sorted.len() as f64,
        }
    }
}

/// The three distances of a fit.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Checks {
    /// Vertices of the mesh to the surface.
    pub vertices: Distances,
    /// Points over the triangles to the surface.
    pub mesh_to_surface: Distances,
    /// Points of the surface over the triangles to the triangles.
    pub surface_to_mesh: Distances,
    /// The largest of the distances of the two kinds above taken as a fraction of the longest
    /// edge of the triangle the point belongs to: how far the surface is from a facet compared
    /// with the size of the facet. A flat facet of edge `h` is `h * h / (8 r)` from a surface
    /// that bends with radius `r`, so a fraction of a tenth means a surface that turns by about
    /// a radian over one facet (a very coarse mesh); more means that the surface wanders.
    pub off_mesh: f64,
    /// The largest of the distances of the two kinds as a multiple of what is allowed at the point
    /// (`allowed`, one number for each triangle of the patch, in `check_at_the_knots`): 1 or less
    /// when none is farther than it may be; 0 when nothing was allowed to be measured against.
    pub over_allowed: f64,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn along(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + t * b[0], a[1] + t * b[1], a[2] + t * b[2]]
}

/// The distance from `p` to the triangle `a b c` (Ericson, Real-Time Collision Detection 5.1.5).
pub(crate) fn point_triangle_distance(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    let closest = if d1 <= 0.0 && d2 <= 0.0 {
        a
    } else {
        let bp = sub(p, b);
        let (d3, d4) = (dot(ab, bp), dot(ac, bp));
        if d3 >= 0.0 && d4 <= d3 {
            b
        } else {
            let vc = d1 * d4 - d3 * d2;
            if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
                along(a, ab, d1 / (d1 - d3))
            } else {
                let cp = sub(p, c);
                let (d5, d6) = (dot(ab, cp), dot(ac, cp));
                if d6 >= 0.0 && d5 <= d6 {
                    c
                } else {
                    let vb = d5 * d2 - d1 * d6;
                    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
                        along(a, ac, d2 / (d2 - d6))
                    } else {
                        let va = d3 * d6 - d5 * d4;
                        if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
                            let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
                            along(b, sub(c, b), w)
                        } else {
                            let denominator = 1.0 / (va + vb + vc);
                            let (v, w) = (vb * denominator, vc * denominator);
                            [
                                a[0] + ab[0] * v + ac[0] * w,
                                a[1] + ab[1] * v + ac[1] * w,
                                a[2] + ab[2] * v + ac[2] * w,
                            ]
                        }
                    }
                }
            }
        }
    };
    let d = sub(p, closest);
    dot(d, d).sqrt()
}

/// The barycentric points of a triangle cut into `k * k` small ones, without the corners.
fn samples(k: usize) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for i in 0..=k {
        for j in 0..=(k - i) {
            let w = [
                i as f64 / k as f64,
                j as f64 / k as f64,
                (k - i - j) as f64 / k as f64,
            ];
            if w.iter().all(|&x| x < 1.0) {
                out.push(w);
            }
        }
    }
    out
}

/// The three distances of `surface` from a patch: its vertices (`vertex_distances`, which the fit
/// has), and points spread `samples_per_edge` to a side over its triangles, with the parameters
/// of the vertices `uv`.
pub(crate) fn check(
    surface: &BSplineSurface,
    uv: &[[f64; 2]],
    positions: &[[f64; 3]],
    triangles: &[[u32; 3]],
    vertex_distances: &[f64],
    samples_per_edge: usize,
) -> Checks {
    check_by(
        surface,
        Data {
            uv,
            positions,
            triangles,
        },
        vertex_distances,
        samples_per_edge,
        false,
        &[],
    )
}

/// The two largest numbers of [`check`] (`off_mesh` and `over_allowed` of [`Checks`], in that order), with at least
/// `samples_per_edge` points to a side and more where the surface has its knots close together
/// ([`BSplineSurface::points_to_a_side`]): a surface with many control points for the data it follows can have a dip
/// between the points that the mesh alone would put there. `allowed` is how far the surface may be from each triangle of
/// the patch (see [`Checks::over_allowed`]). The distances of the points are not kept, so that the points that cannot
/// raise either number are not searched for their nearest point of the surface at all.
pub(crate) fn check_at_the_knots(
    surface: &BSplineSurface,
    uv: &[[f64; 2]],
    positions: &[[f64; 3]],
    triangles: &[[u32; 3]],
    samples_per_edge: usize,
    allowed: &[f64],
) -> (f64, f64) {
    let worst = check_by(
        surface,
        Data {
            uv,
            positions,
            triangles,
        },
        &[],
        samples_per_edge,
        true,
        allowed,
    );
    (worst.off_mesh, worst.over_allowed)
}

/// What a check looks at of a patch: the parameters of its vertices, their positions and its triangles.
struct Data<'a> {
    uv: &'a [[f64; 2]],
    positions: &'a [[f64; 3]],
    triangles: &'a [[u32; 3]],
}

/// Does a point of the check leave `off_mesh` and `over_allowed`, its two largest numbers, as they are? Said from what is
/// known of the point before it is looked at closely: its distance from the surface is at most `to`, its distance from the
/// nearest triangle at most `best`, its own triangle allows `own` and the nearest one at least `near` (`INFINITY` where only
/// `to` is in question). What the point gives to the two numbers goes up with the distances and down with what is allowed,
/// and a quotient is never smaller for a larger dividend or a smaller divisor, so where the bounds cannot raise the numbers
/// the true values cannot. A bound that is not a number says it can.
fn cannot_raise(
    to: f64,
    best: f64,
    longest: f64,
    own: f64,
    near: f64,
    off_mesh: f64,
    over_allowed: f64,
) -> bool {
    (longest <= 0.0 || longest.is_nan() || to.max(best) / longest <= off_mesh)
        && to / own <= over_allowed
        && best / near <= over_allowed
}

/// The least that any triangle of `ring` allows (what the nearest one of them does, at least), kept off zero.
fn least_allowed(ring: &[u32], allowed: &[f64]) -> f64 {
    ring.iter()
        .filter_map(|&o| allowed.get(o as usize))
        .fold(f64::INFINITY, |least, a| {
            least.min(a.max(f64::MIN_POSITIVE))
        })
}

fn check_by(
    surface: &BSplineSurface,
    Data {
        uv,
        positions,
        triangles,
    }: Data,
    vertex_distances: &[f64],
    samples_per_edge: usize,
    at_the_knots: bool,
    allowed: &[f64],
) -> Checks {
    // The triangles round every vertex, to look through for the nearest to a point of the surface.
    let mut start = vec![0u32; positions.len() + 1];
    for t in triangles {
        for &c in t {
            start[c as usize + 1] += 1;
        }
    }
    for i in 0..positions.len() {
        start[i + 1] += start[i];
    }
    let mut cursor = start.clone();
    let mut around = vec![0u32; 3 * triangles.len()];
    for (index, t) in triangles.iter().enumerate() {
        for &c in t {
            around[cursor[c as usize] as usize] = index as u32;
            cursor[c as usize] += 1;
        }
    }
    let least = samples_per_edge.max(1);
    let mut weights_of: std::collections::BTreeMap<usize, Vec<[f64; 3]>> =
        std::collections::BTreeMap::new();
    let mut to_surface = Vec::with_capacity(triangles.len() * samples(least).len());
    let mut to_mesh = Vec::with_capacity(triangles.len() * samples(least).len());
    let mut off_mesh: f64 = 0.0;
    let mut over_allowed: f64 = 0.0;
    let mut ring: Vec<u32> = Vec::new();
    for (index, &[a, b, c]) in triangles.iter().enumerate() {
        let corners = [a as usize, b as usize, c as usize];
        ring.clear();
        for &v in &corners {
            ring.extend_from_slice(&around[start[v] as usize..start[v + 1] as usize]);
        }
        ring.sort_unstable();
        ring.dedup();
        debug_assert!(ring.contains(&(index as u32)));
        let longest = {
            let at = |i: usize| positions[corners[i]];
            let length = |p: [f64; 3], q: [f64; 3]| {
                let d = sub(p, q);
                dot(d, d).sqrt()
            };
            length(at(0), at(1))
                .max(length(at(1), at(2)))
                .max(length(at(2), at(0)))
        };
        // What the nearest triangle of a point may allow, at least: the smallest of the ring. Where `allowed` has no number
        // for some triangle, `own_allowed` is none and nothing is left out of the ring.
        let complete = allowed.len() == triangles.len();
        let own_allowed = if complete {
            allowed.get(index).map(|a| a.max(f64::MIN_POSITIVE))
        } else {
            None
        };
        let near_floor = least_allowed(&ring, allowed);
        let each = if at_the_knots {
            surface.points_to_a_side(corners.map(|c| uv[c]), least)
        } else {
            least
        };
        let weights = weights_of.entry(each).or_insert_with(|| samples(each));
        for w in weights.iter() {
            let mut x = [0.0; 3];
            let mut p = [0.0; 2];
            for (k, &v) in corners.iter().enumerate() {
                for i in 0..3 {
                    x[i] += w[k] * positions[v][i];
                }
                p[0] += w[k] * uv[v][0];
                p[1] += w[k] * uv[v][1];
            }
            // Where the two largest numbers are all that is asked for, the search for the nearest point of the surface
            // starts from the point at the parameters and ends no farther from `x` than that (the distance only goes
            // down), so it is made only where that could raise one of them.
            let (searched, s) = if at_the_knots {
                let (s, reach) = surface.start_from(x, p[0], p[1]);
                (Err(reach), s)
            } else {
                let (_, _, to, s) = surface.nearest_from(x, p[0], p[1]);
                (Ok(to), s)
            };
            // The nearest triangle is no farther from the point than the triangle it is a point of: where that and `reach`
            // cannot raise either number, the other triangles of the ring need not be looked through.
            if let (Err(reach), Some(own)) = (searched, own_allowed) {
                let own_distance = point_triangle_distance(
                    s,
                    positions[corners[0]],
                    positions[corners[1]],
                    positions[corners[2]],
                );
                if cannot_raise(
                    reach,
                    own_distance,
                    longest,
                    own,
                    near_floor,
                    off_mesh,
                    over_allowed,
                ) {
                    continue;
                }
            }
            let mut best = f64::INFINITY;
            let mut nearest = index;
            for &other in &ring {
                let [oa, ob, oc] = triangles[other as usize];
                let d = point_triangle_distance(
                    s,
                    positions[oa as usize],
                    positions[ob as usize],
                    positions[oc as usize],
                );
                if d < best {
                    (best, nearest) = (d, other as usize);
                }
            }
            let limits = allowed.get(index).zip(allowed.get(nearest));
            let to = match searched {
                Ok(to) => to,
                Err(reach) => {
                    let own = limits.map_or(f64::INFINITY, |(&own, _)| own.max(f64::MIN_POSITIVE));
                    if cannot_raise(
                        reach,
                        best,
                        longest,
                        own,
                        f64::INFINITY,
                        off_mesh,
                        over_allowed,
                    ) {
                        reach
                    } else {
                        surface.nearest(x, p[0], p[1]).2
                    }
                }
            };
            if !at_the_knots {
                to_surface.push(to);
                to_mesh.push(best);
            }
            if longest > 0.0 {
                off_mesh = off_mesh.max(to.max(best) / longest);
            }
            // the mesh point against what its own triangle allows, the point of the surface against what the triangle
            // nearest to it does
            if let Some((&own, &near)) = limits {
                over_allowed = over_allowed
                    .max(to / own.max(f64::MIN_POSITIVE))
                    .max(best / near.max(f64::MIN_POSITIVE));
            }
        }
    }
    Checks {
        vertices: Distances::of(vertex_distances),
        mesh_to_surface: Distances::of(&to_surface),
        surface_to_mesh: Distances::of(&to_mesh),
        off_mesh,
        over_allowed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_distance_to_a_triangle_is_found_in_every_region() {
        let (a, b, c) = ([0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]);
        let close = |p: [f64; 3]| point_triangle_distance(p, a, b, c);
        assert!((close([0.5, 0.5, 1.0]) - 1.0).abs() < 1e-12); // above the inside
        assert!((close([-1.0, -1.0, 0.0]) - 2f64.sqrt()).abs() < 1e-12); // beyond the corner a
        assert!((close([3.0, -1.0, 0.0]) - 2f64.sqrt()).abs() < 1e-12); // beyond the corner b
        assert!((close([-1.0, 3.0, 0.0]) - 2f64.sqrt()).abs() < 1e-12); // beyond the corner c
        assert!((close([1.0, -2.0, 0.0]) - 2.0).abs() < 1e-12); // beside the edge ab
        assert!((close([-3.0, 1.0, 0.0]) - 3.0).abs() < 1e-12); // beside the edge ac
        assert!((close([2.0, 2.0, 0.0]) - 2f64.sqrt()).abs() < 1e-12); // beside the edge bc
    }

    #[test]
    fn the_two_largest_numbers_do_not_depend_on_the_searches_that_are_left_out() {
        use super::super::surface::clamped_uniform;
        // A bump turned about an axis of no particular direction and scaled; a mesh of its own parameters whose
        // vertices are off it by a little, and a different limit for every triangle.
        let (n, cells) = (8, 6);
        let knots = clamped_uniform(n, 0.0, 1.0);
        let (c, s) = (0.9f64.cos(), 0.9f64.sin());
        let mut seed = 5u64;
        let mut random = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for size in [0.1, 1.0, 10.0] {
            let turned = |p: [f64; 3]| {
                let (x, z) = (c * p[0] + s * p[2], c * p[2] - s * p[0]);
                [
                    size * x,
                    size * (c * p[1] - s * z),
                    size * (c * z + s * p[1]),
                ]
            };
            let points: Vec<[f64; 3]> = (0..n * n)
                .map(|k| {
                    let (x, y) = ((k / n) as f64 / 7.0, (k % n) as f64 / 7.0);
                    turned([x, y, 0.4 * (3.0 * x).sin() * (2.0 * y).cos()])
                })
                .collect();
            let surface = BSplineSurface::new(knots.clone(), knots.clone(), n, n, points);
            let mut uv = Vec::new();
            for i in 0..=cells {
                for j in 0..=cells {
                    uv.push([
                        0.05 + 0.9 * i as f64 / cells as f64,
                        0.05 + 0.9 * j as f64 / cells as f64,
                    ]);
                }
            }
            let mut triangles = Vec::new();
            for i in 0..cells {
                for j in 0..cells {
                    let at = |a: usize, b: usize| (a * (cells + 1) + b) as u32;
                    triangles.push([at(i, j), at(i + 1, j), at(i, j + 1)]);
                    triangles.push([at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                }
            }
            for t in &triangles {
                let corners = t.map(|v| uv[v as usize]);
                assert_eq!(
                    surface.points_to_a_side(corners, 5),
                    5,
                    "the same points for both"
                );
            }
            // Many draws, so that the largest numbers are reached at every point of the way: a mesh that is off the
            // surface by more or less, and limits that differ from one triangle to the next by orders of magnitude
            // (the numbers are set by the nearest triangle of a point as well as by its own) or by a little.
            for draw in 0..16 {
                let off = 0.002 * size * f64::from(1 + draw % 4);
                // The mesh is where the surface is at parameters a fraction of a triangle off its own, in half of the
                // draws: the point of the surface at the parameters of a point of the mesh is then across an edge, in
                // a triangle that allows something else, and it is that triangle that sets the second number.
                let shift = if draw % 8 >= 4 { 0.04 } else { 0.0 };
                let mut positions: Vec<[f64; 3]> = uv
                    .iter()
                    .map(|p| {
                        surface
                            .point(p[0] + shift, p[1] - 0.5 * shift)
                            .map(|x| x + off * (random() - 0.5))
                    })
                    .collect();
                let mut allowed: Vec<f64> = triangles
                    .iter()
                    .map(|_| {
                        if draw % 2 == 0 {
                            size * 10f64.powf(-0.5 - 3.0 * (random() + 0.5))
                        } else {
                            size * 0.01 * (0.5 + random())
                        }
                    })
                    .collect();
                if draw % 4 >= 2 {
                    // One corner far off the surface, in triangles that are allowed anything: its points set the first
                    // number for good, and what is left is for the second.
                    positions[0][2] += 0.5 * size;
                    for (t, limit) in triangles.iter().zip(&mut allowed) {
                        if t.contains(&0) {
                            *limit = 1e3 * size;
                        }
                    }
                }
                let data = || Data {
                    uv: &uv,
                    positions: &positions,
                    triangles: &triangles,
                };
                let all = check_by(&surface, data(), &[], 5, false, &allowed);
                let (off_mesh, over_allowed) =
                    check_at_the_knots(&surface, &uv, &positions, &triangles, 5, &allowed);
                assert!(all.off_mesh > 0.0 && all.over_allowed > 0.0);
                assert_eq!(
                    off_mesh.to_bits(),
                    all.off_mesh.to_bits(),
                    "size {size}, draw {draw}"
                );
                assert_eq!(
                    over_allowed.to_bits(),
                    all.over_allowed.to_bits(),
                    "size {size}, draw {draw}"
                );
            }
        }
    }

    #[test]
    fn a_point_that_the_bounds_cannot_raise_is_one_the_true_values_cannot() {
        let mut seed = 9u64;
        let mut random = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let magnitude = |r: f64| 10f64.powf(12.0 * r - 6.0);
        let (mut cannot, mut could) = (0, 0);
        for _ in 0..200_000 {
            let (reach, own_distance, own, near_floor) = (
                magnitude(random()),
                magnitude(random()),
                magnitude(random()),
                magnitude(random()),
            );
            let longest = if random() < 0.05 {
                0.0
            } else {
                magnitude(random())
            };
            // The largest numbers so far, a little above or below what the bounds would give.
            let mut around = |ratio: f64| ratio * 10f64.powf(2.0 * random() - 1.0);
            let off_mesh = around(reach.max(own_distance) / longest.max(f64::MIN_POSITIVE));
            let over_allowed = around((reach / own).max(own_distance / near_floor));
            // What the point gives is within its bounds.
            let (to, best) = (reach * random(), own_distance * random());
            let near = near_floor * (1.0 + 9.0 * random());
            let off = if longest > 0.0 {
                off_mesh.max(to.max(best) / longest)
            } else {
                off_mesh
            };
            let over = over_allowed.max(to / own).max(best / near);
            let raised =
                off.to_bits() != off_mesh.to_bits() || over.to_bits() != over_allowed.to_bits();
            if cannot_raise(
                reach,
                own_distance,
                longest,
                own,
                near_floor,
                off_mesh,
                over_allowed,
            ) {
                cannot += 1;
                assert!(
                    !raised,
                    "{reach} {own_distance} {longest} {own} {near_floor} {off_mesh} {over_allowed}"
                );
            } else {
                could += 1;
            }
        }
        assert!(cannot > 20_000 && could > 20_000, "{cannot} {could}");
    }

    #[test]
    fn what_the_nearest_triangle_allows_is_at_least_the_least_of_the_ring() {
        let allowed = [5.0, 0.25, 3.0, 0.0, 9.0];
        // the ring is every triangle it names, whichever the nearest is
        for nearest in [0, 1, 2, 4] {
            assert!(least_allowed(&[0, 1, 2, 4], &allowed) <= allowed[nearest]);
        }
        assert_eq!(least_allowed(&[0, 1, 2, 4], &allowed), 0.25);
        assert_eq!(least_allowed(&[0, 2], &allowed), 3.0);
        // nothing allowed is kept off zero
        assert_eq!(least_allowed(&[3, 4], &allowed), f64::MIN_POSITIVE);
    }

    #[test]
    fn percentiles_are_nearest_rank() {
        let values: Vec<f64> = (1..=200).map(f64::from).collect();
        let d = Distances::of(&values);
        assert_eq!(d.max, 200.0);
        assert_eq!(d.p99, 198.0);
        assert!((d.mean - 100.5).abs() < 1e-12);
        assert_eq!(Distances::of(&[]), Distances::default());
    }

    #[test]
    fn the_samples_leave_out_the_corners() {
        let s = samples(3);
        assert_eq!(s.len(), 10 - 3);
        assert!(s.iter().all(|w| (w[0] + w[1] + w[2] - 1.0).abs() < 1e-15));
    }
}
