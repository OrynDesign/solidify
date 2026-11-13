//! Free-form walls: facets that are one surface swept by a smooth curve that is no circle.
//!
//! A CAD part that is an outline extruded (a plate cut to a spline, an oval slot, the
//! flank of a clip) has walls made of long thin flat facets, like the cylinders of
//! [`crate::cylinder`], but the outline they follow is any smooth curve. This module
//! looks for the chains of facets that share straight edges parallel to one axis and
//! turn by a little from one to the next, whatever the shape of the chain; the
//! cylinders have been taken before, so what is found here is not a circle.
//!
//! The corners of the chain, seen along the axis, are points of the outline, which lie on
//! the true curve like those of any tessellation, so a cubic B-spline passed through them
//! ([`crate::spline`]) is the outline. The wall is that curve swept along the axis. A group
//! is only taken for such a wall if
//!
//! * its facets form one chain (a path or a closed ring), turning the same way and by at
//!   most 20 degrees from one to the next;
//! * the chain is smooth: each corner is where its neighbours say it is (a polygon with a
//!   real corner is no spline), within the noise or a third of the bend it makes;
//! * it ends at exactly two heights, against planes perpendicular to the axis or against
//!   what [`crate::shapes`] decides is a surface (the rest of what `boundary` asks of a
//!   cylinder, but the ends need not be circles).

use std::collections::HashMap;
use std::sync::Arc;

use crate::curved::{Curved, Extrusion};
use crate::cylinder::{
    AXIS_ANGLE, Context, Edges, Found, Link, ROUGH, Ring, STRICT, axis_of, boundary, fit_circle,
    frame_of, start_direction,
};
use crate::spline::BSpline;
use crate::validate::{cross, dot, norm, sub};

/// Two neighbouring facets turn by at most this angle (its cosine is stored): 20 degrees.
const MAX_TURN_COS: f64 = 0.939_692_620_785_908_4;
/// A wall is this many facets at least.
const MIN_FACETS: usize = 6;
/// A corner may be this many tolerances from where its neighbours put it...
const PREDICT_TOLERANCES: f64 = 10.0;
/// ...or this fraction of the bend it makes (its distance from the line of its neighbours).
const PREDICT_BEND: f64 = 0.3;
/// A wall ends at two heights at least this many tolerances apart.
const MIN_HEIGHT: f64 = 8.0;

/// What the search for a group of facets leaves behind.
struct Scratch {
    /// Marks the regions of the group being grown with `epoch`.
    stamp: Vec<u32>,
    epoch: u32,
    members: Vec<u32>,
}

/// What came out of growing a group.
enum Grown {
    Wall(Box<Found>),
    /// Not a wall: the axis it was growing round, to skip the same strip next time.
    No([f64; 3]),
}

/// The free-form walls among the planar regions that are not `taken` (by cylinders).
pub(crate) fn candidates(cx: &Context, taken: &[bool]) -> Vec<Found> {
    let planar = cx.regions.planes.len();
    let mut used: Vec<bool> = taken[..planar].to_vec();
    // Bit k of `tried[r]`: the k-th link of `r` lies in a strip that was grown and
    // rejected; growing it again from there would find the same.
    let mut tried = vec![0u8; planar];
    let mut found: Vec<Found> = Vec::new();
    let mut scratch = Scratch {
        stamp: vec![0; planar],
        epoch: 0,
        members: Vec::new(),
    };
    for seed in 0..planar as u32 {
        if used[seed as usize] {
            continue;
        }
        for (k, link) in cx.links[seed as usize].iter().enumerate().take(4) {
            if used[link.other as usize] || tried[seed as usize] & (1 << k) != 0 {
                continue;
            }
            match grow(cx, seed, link, &used, &mut scratch) {
                Grown::Wall(group) => {
                    for &m in &group.members {
                        used[m as usize] = true;
                    }
                    found.push(*group);
                    break;
                }
                Grown::No(axis) => {
                    for &m in &scratch.members {
                        for (j, l) in cx.links[m as usize].iter().enumerate().take(4) {
                            if dot(l.dir, axis).abs() >= (2.0 * AXIS_ANGLE).cos() {
                                tried[m as usize] |= 1 << j;
                            }
                        }
                    }
                }
            }
        }
    }
    found
}

/// Is the link from `x` along `link` one of a wall round `axis`: the edge parallel to the
/// axis, the two facets turning by little, and the same kind of bend as `convex`?
fn continues(cx: &Context, x: u32, link: &Link, axis: [f64; 3], convex: bool) -> bool {
    if link.convex != convex {
        return false;
    }
    let along = dot(link.dir, axis);
    let off = (1.0 - along * along).max(0.0).sqrt();
    if off > AXIS_ANGLE + 8.0 * cx.tolerance / link.length.max(f64::MIN_POSITIVE) {
        return false;
    }
    let normal = |r: u32| cx.regions.planes[r as usize].normal;
    dot(normal(x), normal(link.other)) >= MAX_TURN_COS
}

fn grow(cx: &Context, seed: u32, first: &Link, used: &[bool], scratch: &mut Scratch) -> Grown {
    let tolerance = cx.tolerance;
    let convex = first.convex;
    scratch.epoch += 1;
    let epoch = scratch.epoch;
    scratch.members.clear();
    scratch.members.extend([seed, first.other]);
    scratch.stamp[seed as usize] = epoch;
    scratch.stamp[first.other as usize] = epoch;
    let mut axis_sum = first.dir.map(|x| x * first.length);
    let Some(mut axis) = axis_of(axis_sum) else {
        return Grown::No(first.dir);
    };
    if !continues(cx, seed, first, axis, convex) {
        return Grown::No(first.dir);
    }

    // Grow over the links that continue the wall.
    let mut at = 0;
    while at < scratch.members.len() {
        let x = scratch.members[at];
        at += 1;
        for link in &cx.links[x as usize] {
            let y = link.other;
            if used[y as usize] || scratch.stamp[y as usize] == epoch {
                continue;
            }
            if !continues(cx, x, link, axis, convex) {
                continue;
            }
            scratch.stamp[y as usize] = epoch;
            scratch.members.push(y);
            let sign = if dot(link.dir, axis_sum) < 0.0 {
                -1.0
            } else {
                1.0
            };
            for (sum, d) in axis_sum.iter_mut().zip(link.dir) {
                *sum += sign * d * link.length;
            }
            if let Some(better) = axis_of(axis_sum) {
                axis = better;
            }
        }
    }
    if scratch.members.len() < MIN_FACETS {
        return Grown::No(axis);
    }
    match build(cx, axis, scratch, tolerance) {
        Some(found) => Grown::Wall(Box::new(found)),
        None => Grown::No(axis),
    }
}

/// The chords of the facets of a wall, seen along the axis, and where they meet: the corners
/// of the outline, found by grouping the ends of the chords that are within a few tolerances.
struct Outline {
    cell: f64,
    grid: HashMap<[i64; 3], Vec<u32>>,
    corners: Vec<[f64; 3]>,
}

impl Outline {
    fn new(tolerance: f64) -> Self {
        Outline {
            cell: 4.0 * tolerance,
            grid: HashMap::new(),
            corners: Vec::new(),
        }
    }

    /// The number of the corner at `p`, a new one if there is none within a cell.
    fn corner(&mut self, p: [f64; 3]) -> u32 {
        let key = p.map(|x| (x / self.cell).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let near = [key[0] + dx, key[1] + dy, key[2] + dz];
                    for &c in self.grid.get(&near).into_iter().flatten() {
                        if norm(sub(self.corners[c as usize], p)) <= self.cell {
                            return c;
                        }
                    }
                }
            }
        }
        let id = self.corners.len() as u32;
        self.corners.push(p);
        self.grid.entry(key).or_default().push(id);
        id
    }
}

/// The wall that the group in `scratch` is, if it is one.
///
/// A wall is not a tidy strip of quads: a CAD exporter may put nodes along a vertical edge
/// at any height, so that several facets stand one above the other on the same chord and a
/// facet touches its neighbour along a part of its edge. What a facet is, seen along the
/// axis, is a chord, and the chain that matters is the one the chords make. The cheap tests
/// come first: a fine sphere is full of chains of facets that share parallel edges (its
/// columns between two meridians), and each of them has to be turned down at the cost of
/// looking at it once, long before a curve is fitted to it.
fn build(cx: &Context, axis: [f64; 3], scratch: &Scratch, tolerance: f64) -> Option<Found> {
    let members = &scratch.members;
    let epoch = scratch.epoch;
    let planar = cx.regions.planes.len();
    let normal = |r: u32| cx.regions.planes[r as usize].normal;

    // It must end the way a wall does: at exactly two heights, and against what a wall may
    // be beside (the facets of a sphere's column have neighbours that turn about the pole).
    let origin = cx.positions[cx.verts_of(members[0])[0] as usize];
    let tris: Vec<u32> = members
        .iter()
        .flat_map(|&facet| cx.tris_of(facet).iter().copied())
        .collect();
    let region_of = &cx.regions.region_of;
    let in_group = |t: u32| {
        let r = region_of[t as usize];
        (r as usize) < planar && scratch.stamp[r as usize] == epoch
    };
    let found_ends = boundary(cx, &tris, &in_group, axis, origin, Edges::Wall, false)?;
    if found_ends.rings.len() != 2
        || found_ends.rings[1].height - found_ends.rings[0].height <= MIN_HEIGHT * tolerance
    {
        return None;
    }

    // The chord of every facet: its corners seen along the axis lie on a line, and its two
    // ends are the corners of the outline.
    let flat = |p: [f64; 3]| -> [f64; 3] {
        let lift = dot(sub(p, origin), axis);
        std::array::from_fn(|i| p[i] - lift * axis[i])
    };
    let mut outline = Outline::new(tolerance);
    let mut chords: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    let mut degree: HashMap<u32, Vec<u32>> = HashMap::new();
    for &facet in members {
        let seen: Vec<[f64; 3]> = cx
            .verts_of(facet)
            .iter()
            .map(|&v| flat(cx.positions[v as usize]))
            .collect();
        let far = |from: [f64; 3]| -> [f64; 3] {
            *seen
                .iter()
                .max_by(|&&a, &&b| norm(sub(a, from)).total_cmp(&norm(sub(b, from))))
                .expect("a facet has corners")
        };
        let a = far(seen[0]);
        let b = far(a);
        let span = sub(b, a);
        let length = norm(span);
        if length <= MIN_HEIGHT * tolerance {
            return None;
        }
        let direction = span.map(|x| x / length);
        for &p in &seen {
            let along = dot(sub(p, a), direction);
            let off = norm(sub(sub(p, a), direction.map(|d| d * along)));
            if off > STRICT * tolerance
                || along < -STRICT * tolerance
                || along > length + STRICT * tolerance
            {
                return None; // not a facet that stands along the axis
            }
        }
        let (u, v) = (outline.corner(a), outline.corner(b));
        if u == v {
            return None;
        }
        let key = (u.min(v), u.max(v));
        let stack = chords.entry(key).or_default();
        if stack.is_empty() {
            degree.entry(u).or_default().push(v);
            degree.entry(v).or_default().push(u);
        }
        stack.push(facet);
    }

    // The chords make one chain: a path (two corners with one chord) or a ring (none).
    if degree.values().any(|d| d.len() > 2) {
        return None;
    }
    let ends: Vec<u32> = degree
        .iter()
        .filter(|(_, d)| d.len() == 1)
        .map(|(&c, _)| c)
        .collect();
    let closed = ends.is_empty();
    if !closed && ends.len() != 2 {
        return None;
    }
    let first = if closed {
        *degree.keys().min()?
    } else {
        *ends.iter().min()?
    };
    let mut chain: Vec<u32> = vec![first];
    let mut previous = u32::MAX;
    let mut current = first;
    loop {
        let next = degree[&current].iter().copied().find(|&n| n != previous);
        match next {
            Some(n) if n != first && chain.len() <= chords.len() => {
                chain.push(n);
                (previous, current) = (current, n);
            }
            _ => break,
        }
    }
    if chain.len() != degree.len() {
        return None;
    }
    let mut points: Vec<[f64; 3]> = chain.iter().map(|&c| outline.corners[c as usize]).collect();
    if closed {
        points.push(points[0]);
    }
    if points
        .windows(2)
        .any(|w| norm(sub(w[1], w[0])) <= MIN_HEIGHT * tolerance)
    {
        return None;
    }

    // The side of the wall the material is on, from the normals of the facets: every facet
    // must agree, and agree with the chord it stands on.
    let (mut outward, mut count) = (0, 0);
    for i in 0..points.len() - 1 {
        let side = cross(sub(points[i + 1], points[i]), axis);
        let length = norm(side);
        let (u, v) = (chain[i], chain[(i + 1) % chain.len()]);
        for &facet in &chords[&(u.min(v), u.max(v))] {
            let along = dot(normal(facet), side) / length;
            if along.abs() < 0.9 {
                return None;
            }
            outward += usize::from(along > 0.0);
            count += 1;
        }
    }
    if outward != 0 && outward != count {
        return None;
    }
    // The normal of the face against that of the surface (the chord crossed with the axis):
    // which way the chain is run decides it, so it says nothing of boss or hole by itself.
    let concave = outward == 0;
    if !is_smooth(&points, closed, tolerance) {
        return None;
    }
    // A chain on a circle about the axis is a cylinder. It is not left to this search: a
    // B-spline is no better a surface for it, it would make the bore of a part three faces of
    // two kinds where one strip of it is a wall and the rest zigzags (the other searches take
    // the whole of it), and its edges would be curves where the circles of a cylinder are.
    if on_a_circle(&points, axis, origin, tolerance) {
        return None;
    }

    // A wall: the curve through the corners, in the plane of the lower end.
    let lowest = found_ends.rings[0].height;
    let lift: [f64; 3] = axis.map(|a| a * lowest);
    let profile = Arc::new(BSpline::interpolate(&points)?.translated(lift));
    let surface = Curved::Extrusion(Extrusion {
        origin: std::array::from_fn(|i| origin[i] + lift[i]),
        axis,
        ref_dir: start_direction(axis),
        profile,
        concave,
    });
    let rings = found_ends
        .rings
        .into_iter()
        .map(|r| Ring {
            height: r.height - lowest,
            ..r
        })
        .collect();
    Some(Found {
        members: members.clone(),
        triangles: Vec::new(),
        surface,
        rings,
        sides: Vec::new(),
        crossed: Vec::new(),
    })
}

/// Do the corners seen along `axis` lie on one circle, to within the rough tolerance of the
/// searches for cylinders?
fn on_a_circle(points: &[[f64; 3]], axis: [f64; 3], origin: [f64; 3], tolerance: f64) -> bool {
    let (u, v) = frame_of(axis);
    let flat: Vec<[f64; 2]> = points
        .iter()
        .map(|&p| {
            let r = sub(p, origin);
            [dot(r, u), dot(r, v)]
        })
        .collect();
    let n = flat.len() as f64;
    let mean = [
        flat.iter().map(|q| q[0]).sum::<f64>() / n,
        flat.iter().map(|q| q[1]).sum::<f64>() / n,
    ];
    let centred: Vec<[f64; 2]> = flat
        .iter()
        .map(|q| [q[0] - mean[0], q[1] - mean[1]])
        .collect();
    fit_circle(&centred).is_some_and(|(x, y, radius)| {
        radius > 4.0 * tolerance
            && centred
                .iter()
                .all(|q| ((q[0] - x).hypot(q[1] - y) - radius).abs() <= ROUGH * tolerance)
    })
}

/// Is the chain of points smooth: is each one, but the first two and the last two of an
/// open chain, about where a cubic through its two neighbours on either side puts it?
/// The distances are measured along the chain, so the test does not mind that the facets
/// of a curve are short where it bends and long where it is flat.
fn is_smooth(points: &[[f64; 3]], closed: bool, tolerance: f64) -> bool {
    let n = points.len() - 1; // the number of distinct points of a closed chain
    let at = |i: isize| -> [f64; 3] {
        if closed {
            points[i.rem_euclid(n as isize) as usize]
        } else {
            points[i as usize]
        }
    };
    let range: Vec<isize> = if closed {
        (0..n as isize).collect()
    } else {
        (2..n as isize - 1).collect()
    };
    for i in range {
        let (a, b, c, d, e) = (at(i - 2), at(i - 1), at(i), at(i + 1), at(i + 2));
        let (before, after) = (norm(sub(c, b)), norm(sub(d, c)));
        // The positions along the chain, from the point itself.
        let t = [
            -(norm(sub(b, a)) + before),
            -before,
            after,
            after + norm(sub(e, d)),
        ];
        let nodes = [a, b, d, e];
        let mut predicted = [0.0; 3];
        for k in 0..4 {
            let mut weight = 1.0;
            for j in 0..4 {
                if j != k {
                    weight *= (0.0 - t[j]) / (t[k] - t[j]);
                }
            }
            for m in 0..3 {
                predicted[m] += weight * nodes[k][m];
            }
        }
        let miss = norm(sub(c, predicted));
        // How much the chain bends here: the distance of the point from its neighbours' line.
        let line = sub(d, b);
        let length = norm(line);
        let bend = if length > 0.0 {
            norm(cross(sub(c, b), line)) / length
        } else {
            0.0
        };
        if miss > (PREDICT_TOLERANCES * tolerance).max(PREDICT_BEND * bend) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::curved::Kind;
    use crate::planar::grow as grow_planes;
    use crate::testutil::{Tri, ellipse, holed_prism, polygon, prism};
    use crate::topology::Topology;

    fn walls(triangles: &[Tri]) -> (crate::planar::Regions, Vec<Found>) {
        walls_after(triangles, true)
    }

    /// The walls found with or without the search for cylinders having taken its facets first.
    fn walls_after(
        triangles: &[Tri],
        cylinders_first: bool,
    ) -> (crate::planar::Regions, Vec<Found>) {
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = grow_planes(&mesh, &topology);
        let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
        let cx = crate::cylinder::build_context(
            &mesh,
            &topology,
            &positions,
            &regions,
            regions.tolerance,
        );
        let planar = regions.planes.len();
        let mut taken = vec![false; planar];
        if cylinders_first {
            for group in crate::cylinder::candidates(&cx, mesh.vertices.len()) {
                for &m in &group.members {
                    taken[m as usize] = true;
                }
            }
        }
        let found = candidates(&cx, &taken);
        // Planar regions are all there is; the surfaces are not committed.
        regions.curved.clear();
        (regions, found)
    }

    /// An oval plate of 5 by 2 with a hole in the shape of a smaller oval.
    fn oval_hole_plate() -> Vec<Tri> {
        let outer = ellipse(64, 12.0, 8.0, [0.0, 0.0], 0.0);
        let inner = ellipse(64, 5.0, 2.0, [0.0, 0.0], 0.0);
        holed_prism(&outer, &inner, 0.0, 6.0)
    }

    #[test]
    fn the_wall_of_an_oval_hole_is_one_free_form_wall_and_so_is_the_oval_outside() {
        let (_, found) = walls(&oval_hole_plate());
        let kinds: Vec<Kind> = found.iter().map(|f| f.surface.kind()).collect();
        assert_eq!(kinds, [Kind::Extrusion, Kind::Extrusion], "{kinds:?}");
        for group in &found {
            assert_eq!(group.members.len(), 64);
            assert_eq!(group.rings.len(), 2);
            assert!(
                (group.rings[1].height - 6.0).abs() < 1e-5,
                "{}",
                group.rings[1].height
            );
            let Curved::Extrusion(wall) = &group.surface else {
                unreachable!()
            };
            assert!(wall.profile.is_closed());
            assert!(dot(wall.axis, [0.0, 0.0, 1.0]).abs() > 0.999_999);
        }
        // The hole faces its axis (the material is outside it), the rim looks away from it.
        let concave: Vec<bool> = found.iter().map(|f| f.surface.concave()).collect();
        assert_eq!(concave.iter().filter(|&&c| c).count(), 1, "{concave:?}");
    }

    #[test]
    fn a_chain_on_a_circle_is_left_to_the_searches_for_cylinders() {
        // Whoever finds the cylinder (the facets of a round hole are a smooth chain of chords
        // too): this search does not make a B-spline of a circle, which would also take the
        // strip of a bore that the march over its zigzag triangles has to take whole.
        let triangles = prism(&polygon(48, 5.0, [0.0, 0.0], 0.0), 0.0, 6.0);
        let (_, found) = walls_after(&triangles, false);
        assert!(found.is_empty(), "{}", found.len());
        // An oval is no circle, not even to the rough tolerance of a march.
        let (_, oval) = walls_after(&oval_hole_plate(), false);
        assert_eq!(oval.len(), 2);
    }

    #[test]
    fn a_round_hole_is_a_cylinder_not_a_free_form_wall() {
        let triangles = prism(&polygon(48, 5.0, [0.0, 0.0], 0.0), 0.0, 6.0);
        let (_, found) = walls(&triangles);
        assert!(found.is_empty(), "a circle is the cylinders' work");
    }

    #[test]
    fn a_polygon_with_real_corners_is_no_free_form_wall() {
        // A hexagon turns by 60 degrees at each corner.
        let triangles = prism(&polygon(6, 5.0, [0.0, 0.0], 0.0), 0.0, 6.0);
        assert!(walls(&triangles).1.is_empty());
    }

    #[test]
    fn a_spike_in_the_outline_stays_flat_and_the_rest_is_a_wall() {
        let mut oval = ellipse(48, 6.0, 3.0, [0.0, 0.0], 0.0);
        // One vertex pulled out: the facets either side of it turn by far more than 20 degrees.
        oval[5] = [oval[5][0] * 1.25, oval[5][1] * 1.25];
        let (_, found) = walls(&prism(&oval, 0.0, 6.0));
        assert_eq!(found.len(), 1);
        assert!(found[0].members.len() <= 46, "{}", found[0].members.len());
        let Curved::Extrusion(wall) = &found[0].surface else {
            unreachable!()
        };
        assert!(!wall.profile.is_closed(), "the chain is open at the spike");
    }

    #[test]
    fn smoothness_asks_a_corner_to_be_where_its_neighbours_say() {
        let circle = |n: usize| -> Vec<[f64; 3]> {
            (0..=n)
                .map(|k| {
                    let a = 0.1 * k as f64;
                    [4.0 * a.cos(), 4.0 * a.sin(), 0.0]
                })
                .collect()
        };
        assert!(is_smooth(&circle(20), false, 1e-5));
        // Noise of a few tolerances is no corner.
        let mut noisy = circle(20);
        noisy[10][0] += 3e-5;
        assert!(is_smooth(&noisy, false, 1e-5));
        // A corner of 0.3 of a millimetre is.
        let mut bent = circle(20);
        bent[10] = [bent[10][0] * 1.08, bent[10][1] * 1.08, 0.0];
        assert!(!is_smooth(&bent, false, 1e-5));
    }
}
