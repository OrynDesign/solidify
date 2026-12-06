// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Bands: cones, tori and spheres that run round a circle already known, and the
//! cylinders whose facets are not flat regions.
//!
//! A chamfer, a rounded edge or a dome is a ring of facets between two circles
//! that lie in planes perpendicular to one axis. Such a ring is found by
//! *marching* from a circle that is already known, an arc or the whole edge of a
//! flat face or the end of a cylinder: the circle gives the axis, and every corner
//! of the facets across it is described by two numbers, its height along the axis
//! and its distance from it. In those two numbers the surface is a curve, the
//! *profile*: a straight line is a cone, a circle that does not touch the axis a
//! torus, and a circle centred on the axis a sphere. The march adds facets while
//! their corners stay on one such curve, so the profile is found from the corners,
//! which lie on the true surface, and the numbers of the surface are exact to the
//! precision of the stored coordinates.
//!
//! A line parallel to the axis is a cylinder. [`crate::cylinder`] finds those whose
//! facets are flat regions (long thin quads); an exporter that writes a cylinder as a
//! strip of triangles zigzagging between rings of points at different angles leaves
//! nothing coplanar, and the march finds it instead. The wall of a hole drilled across a
//! cylinder has no corner of its own (its triangles are chords between the two rims, whose
//! corners lie on the cylinder): the march takes it for part of the cylinder, and leaves
//! it out again when its triangles do not lie on the surface. The facets of a torus are
//! coplanar in pairs and so already flat regions; those of a cone or a sphere are single
//! triangles that belong to no region. The march works on *units*, which are regions
//! and loose triangles alike.
//!
//! A band is kept only when what lies across each of its circles is a flat face
//! perpendicular to the axis or another curved surface that was found as well (see
//! `shapes.rs`): a circle is the edge of exactly two faces. A cone may also end
//! against a flat face along a straight edge: tangent to it, or at a miter where its
//! chamfer meets the chamfer of a wall that turns away from it.
//!
//! What is not found: a ring whose axis is not that of the circle it starts from.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::curved::{Cone, Curved, Sphere, Torus};
use crate::cylinder::{
    Context, Cylinder, Edges, Found, PLANE_ANGLE, ROUGH, STRICT, analyse_arc_cuts, analyse_cuts,
    axis_of, boundary, counted_rings, design, finish, fit_circle, frame_of,
    is_a_patch_between_flat_faces, start_direction, wrong_ends,
};
use crate::planar::FREE;
use crate::validate::{dot, norm, sub};

/// A flat region of at most this many triangles is a facet of a curved surface, not a flat face.
const MAX_FACET_TRIANGLES: usize = 2;
/// A ring of facets has at least this many units.
pub(crate) const MIN_UNITS: usize = 8;
/// A band marched from a circle that is already known (the end of a cylinder, the edge of a flat
/// face) has at least this many units: the corner of a part has as few as six at the coarse
/// tessellation of a quick export (a linear deflection of 0.2 mm on a radius of 6 mm).
const MIN_BAND_UNITS: usize = 6;
/// A circle of the boundary of a flat face has at least this many corners to start
/// a band from (fewer is a polygon, which is as likely a design).
const MIN_LOOP: usize = 8;
/// An arc in the boundary of a flat face has at least this many corners, turns by at most
/// this angle at each (the limit of a facet of a cylinder) and by this much in all (about
/// fifteen degrees: a nearly straight run on a huge circle is no arc).
const MIN_ARC_CORNERS: usize = MIN_LOOP;
const MAX_ARC_TURN: f64 = std::f64::consts::FRAC_PI_6;
const MIN_ARC_SWEEP: f64 = 0.261_799_387_799_149_4;
/// A band has corners at least this many different angles round its axis (a column
/// of facets has two), and two angles are different if they are this far apart.
const MIN_COLUMNS: usize = 3;
const MIN_COLUMN_GAP: f64 = 2e-3;
/// Up to this many points the profile is fitted again at every unit.
const FIT_EVERY_UNIT: usize = 12;
/// A circle for a profile needs this many distinct points: three to define it and
/// two to prove it.
const MIN_CIRCLE_POINTS: usize = 5;
/// The centre of a unit of a cylinder is at most this fraction of the radius from the surface
/// (the sag of a facet that takes up 84 degrees): a unit whose corners lie on the cylinder but
/// whose middle is farther is a chord across it, not a facet.
pub(crate) const MAX_SAG: f64 = 0.25;
/// The middle of a facet of a cone, a torus or a sphere is at most this fraction of the length of the facet from the
/// surface: neighbouring facets turn by 30 degrees at most (`cylinder::MAX_FACET_COS`), so the sag of a chord is 0.066
/// of its length at most, and twice that is the limit.
const MAX_CHORD_SAG: f64 = 0.125;
/// A flat face along the axis whose middle is farther from a cylinder than this fraction of its
/// radius is a chord across it, not a facet of it (the sag of a facet of 36 degrees).
const CHORD_SAG: f64 = 0.05;
/// Of the units of a cylinder that another surface cuts, one in this many may take up more than
/// a small angle about its axis (the rest are the facets of the circle: a polygon has none).
const MAX_WIDE_SHARE: usize = 2;
/// A cone is between these angles from its axis (radians): about half a degree and
/// eighty-five degrees. A flatter line is a cylinder, a steeper one a plane.
const MIN_HALF_ANGLE: f64 = 0.008_726_646;
const MAX_HALF_ANGLE: f64 = 1.483_529_864;

/// A circle to march from: the axis, a point on it at the height of the circle,
/// the radius of the circle and the units across it.
#[derive(Debug, Clone)]
struct Seed {
    axis: [f64; 3],
    origin: [f64; 3],
    rho: f64,
    starts: Vec<u32>,
}

/// The curve of a profile in (distance from the axis, height) coordinates.
#[derive(Debug, Clone, Copy)]
enum Profile {
    Line { point: [f64; 2], dir: [f64; 2] },
    Circle { centre: [f64; 2], radius: f64 },
}

impl Profile {
    fn distance(&self, p: [f64; 2]) -> f64 {
        match *self {
            Profile::Line { point, dir } => {
                ((p[0] - point[0]) * dir[1] - (p[1] - point[1]) * dir[0]).abs()
            }
            Profile::Circle { centre, radius } => {
                (((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt() - radius).abs()
            }
        }
    }
}

/// The curve that the points lie on within `limit`: a line, else a circle. Two
/// points are a line; three that are not on one are a circle for now.
fn fit_profile(points: &[[f64; 2]], limit: f64) -> Option<Profile> {
    match points.len() {
        0 => return None,
        1 => {
            return Some(Profile::Line {
                point: points[0],
                dir: [0.0, 1.0],
            });
        }
        _ => {}
    }
    let n = points.len() as f64;
    let mean = [
        points.iter().map(|p| p[0]).sum::<f64>() / n,
        points.iter().map(|p| p[1]).sum::<f64>() / n,
    ];
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for p in points {
        let (x, y) = (p[0] - mean[0], p[1] - mean[1]);
        sxx += x * x;
        sxy += x * y;
        syy += y * y;
    }
    let angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let line = Profile::Line {
        point: mean,
        dir: [angle.cos(), angle.sin()],
    };
    if points.iter().all(|&p| line.distance(p) <= limit) {
        return Some(line);
    }
    if points.len() < 3 {
        return None;
    }
    let flat: Vec<[f64; 2]> = points
        .iter()
        .map(|p| [p[0] - mean[0], p[1] - mean[1]])
        .collect();
    let (cx, cy, radius) = fit_circle(&flat)?;
    let circle = Profile::Circle {
        centre: [mean[0] + cx, mean[1] + cy],
        radius,
    };
    let extent = (sxx + syy).sqrt();
    (radius <= 1e4 * extent.max(limit) && points.iter().all(|&p| circle.distance(p) <= limit))
        .then_some(circle)
}

/// The units of the model: a region `r` is unit `r`, a triangle that is in no
/// region is unit `planar + t`.
pub(crate) struct Units<'a> {
    pub(crate) cx: &'a Context<'a>,
    pub(crate) planar: u32,
}

impl Units<'_> {
    pub(crate) fn of(&self, t: u32) -> u32 {
        let r = self.cx.regions.region_of[t as usize];
        if r == FREE || r >= self.planar {
            self.planar + t
        } else {
            r
        }
    }

    pub(crate) fn is_region(&self, u: u32) -> bool {
        u < self.planar
    }

    /// Calls `action` with every triangle of the unit.
    pub(crate) fn each_triangle(&self, u: u32, mut action: impl FnMut(u32)) {
        if self.is_region(u) {
            self.cx.tris_of(u).iter().for_each(|&t| action(t));
        } else {
            action(u - self.planar);
        }
    }

    /// Calls `action` with every corner of the unit.
    pub(crate) fn corners(&self, u: u32, mut action: impl FnMut(u32)) {
        if self.is_region(u) {
            self.cx.verts_of(u).iter().for_each(|&v| action(v));
        } else {
            self.cx.triangles[(u - self.planar) as usize]
                .iter()
                .for_each(|&v| action(v));
        }
    }

    pub(crate) fn normal(&self, u: u32) -> [f64; 3] {
        if self.is_region(u) {
            self.cx.regions.planes[u as usize].normal
        } else {
            self.cx.triangle_normal(u - self.planar)
        }
    }
}

/// Is a unit whose corners lie on `surface` a chord across it, not a facet of it? `off` is how far its middle is from
/// the surface and `extent` the length of the unit. The wall of a hole that crosses a cylinder has no corner of its
/// own: its triangles are chords between the two rims, with their middle far off it (a fourth of the radius). So are
/// those of a hole that cuts a torus, which have it a fifth of their length off or more where a facet has a fifteenth
/// of it (`MAX_CHORD_SAG`). Not for a cone or a sphere: what lies across them with its corners on them, flat quads of
/// the rounding of a corner whose middle is a fifth of their length off a sphere, is another surface, and a band taken
/// without it makes as many cones (5 to 85 degrees) of one torus, whose edges are chords of conics: a part of 220 mm went
/// from 1,890 faces and 4e-5 mm of declared uncertainty to 1,818 and 0.15 mm.
fn is_chord_across(surface: &Curved, off: f64, extent: f64) -> bool {
    match surface {
        Curved::Cylinder(c) => off > MAX_SAG * c.radius,
        Curved::Torus(_) => off > MAX_CHORD_SAG * extent,
        _ => false,
    }
}

/// Marks that survive from one march to the next.
struct Walk {
    in_group: Vec<bool>,
    tried: Vec<bool>,
    touched: Vec<u32>,
}

impl Walk {
    fn new(units: usize) -> Self {
        Walk {
            in_group: vec![false; units],
            tried: vec![false; units],
            touched: Vec::new(),
        }
    }

    fn clear(&mut self) {
        for u in self.touched.drain(..) {
            self.in_group[u as usize] = false;
            self.tried[u as usize] = false;
        }
    }
}

/// The bands among the units that are not already `taken` (the cylinders found
/// before are marked in it).
pub(crate) fn candidates(cx: &Context, cylinders: &[Found], taken: &mut [bool]) -> Vec<Found> {
    let planar = cx.regions.planes.len() as u32;
    let units = Units { cx, planar };
    let mut queue: VecDeque<Seed> = VecDeque::new();
    for g in cylinders {
        queue.extend(seeds_of(&units, g));
    }
    for r in 0..planar {
        if !taken[r as usize] && cx.verts_of(r).len() >= MIN_LOOP {
            queue.extend(circle_seeds(&units, r, taken));
        }
    }
    // The biggest circles first. A band marched round its own axis takes all its facets;
    // marched from a smaller circle beside it (the strip along the side of a plate, at
    // the corner where the torus of the rounded edge starts) it would take a column of
    // them that happens to lie on a circle about that axis, and leave the torus short.
    let mut queue: VecDeque<Seed> = {
        let mut seeds: Vec<Seed> = queue.into();
        seeds.sort_by(|a, b| b.rho.total_cmp(&a.rho));
        seeds.into()
    };

    let mut walk = Walk::new(taken.len());
    // The units that a march that failed has been over: a seed that starts inside
    // them has nothing new to find. A fine sphere has strips beside its poles that
    // look like cylinders to within the tolerance, each of them is a candidate with a
    // ring to march from, and every march would walk over the whole sphere.
    let mut explored = vec![false; taken.len()];
    let mut found: Vec<Found> = Vec::new();
    // When the queue is empty the cylinders that are known (found by the search for strips of facets
    // or by a march) are looked at once more for loose triangles that lie on them: other patches of
    // the same cylinder, which have no circle of eight corners to start a march from.
    let mut known_looked_at = false;
    loop {
        let Some(seed) = queue.pop_front() else {
            if known_looked_at {
                break;
            }
            known_looked_at = true;
            let surfaces: Vec<Cylinder> = cylinders
                .iter()
                .chain(found.iter())
                .filter_map(|g| match g.surface {
                    Curved::Cylinder(c) => Some(c),
                    _ => None,
                })
                .collect();
            queue.extend(known_cylinder_seeds(&units, &surfaces, taken));
            continue;
        };
        let starts: Vec<u32> = seed
            .starts
            .iter()
            .copied()
            .filter(|&u| !taken[u as usize])
            .collect();
        if starts.is_empty() || starts.iter().all(|&u| explored[u as usize]) {
            continue;
        }
        let seed = Seed { starts, ..seed };
        let band = march(&units, &seed, taken, &mut walk, &mut explored);
        walk.clear();
        let Some(band) = band else { continue };
        for &m in &band.members {
            taken[m as usize] = true;
        }
        for &t in &band.triangles {
            taken[(planar + t) as usize] = true;
        }
        // What lies beyond the far ring may be another band.
        queue.extend(seeds_of(&units, &band));
        found.push(band);
    }
    found
}

/// The most work that looking for loose triangles on the known cylinders may take: triangles times
/// cylinders (a model with many of both skips it).
const MAX_KNOWN_WORK: usize = 100_000_000;

/// The patches of loose triangles whose corners all lie on one of the `cylinders` that are known, as
/// places to march from: a cylinder that was found has other patches that nothing started a march
/// from (they lie between flat faces and have only a few corners in the outline of any of them).
/// Each patch is a set of loose triangles joined along edges, at least `MIN_BAND_UNITS` of them,
/// none lying across the axis; whether it is a face is for the march and its ends to say.
fn known_cylinder_seeds(units: &Units, cylinders: &[Cylinder], taken: &[bool]) -> Vec<Seed> {
    let cx = units.cx;
    let free: Vec<u32> = (0..cx.triangles.len() as u32)
        .filter(|&t| {
            let u = units.of(t);
            !units.is_region(u) && !taken[u as usize]
        })
        .collect();
    if free.len().saturating_mul(cylinders.len()) > MAX_KNOWN_WORK {
        return Vec::new();
    }
    let limit = ROUGH * cx.tolerance;
    let mut seeds = Vec::new();
    let mut stamp = vec![0u32; cx.triangles.len()];
    for (k, cylinder) in cylinders.iter().enumerate() {
        let mark = k as u32 + 1;
        let rho = |p: [f64; 3]| {
            let r = sub(p, cylinder.origin);
            let h = dot(r, cylinder.axis);
            norm(std::array::from_fn::<f64, 3, _>(|i| {
                r[i] - h * cylinder.axis[i]
            }))
        };
        // The loose triangles whose corners are on the cylinder and that do not lie across the axis.
        let on: Vec<u32> = free
            .iter()
            .copied()
            .filter(|&t| {
                cx.triangles[t as usize]
                    .iter()
                    .all(|&v| (rho(cx.positions[v as usize]) - cylinder.radius).abs() <= limit)
                    && dot(cx.triangle_normal(t), cylinder.axis).abs() < 0.5
            })
            .collect();
        for &t in &on {
            stamp[t as usize] = mark;
        }
        // The patches: the triangles of `on` joined along edges.
        let mut done: HashSet<u32> = HashSet::new();
        for &first in &on {
            if !done.insert(first) {
                continue;
            }
            let mut patch = vec![first];
            let mut at = 0;
            while at < patch.len() {
                let t = patch[at];
                at += 1;
                for side in 0..3 {
                    let e = cx.topology.sides[t as usize][side].0 as usize;
                    let [a, b] = cx.topology.edge_triangles[e];
                    let y = if a == t { b } else { a };
                    if stamp[y as usize] == mark && done.insert(y) {
                        patch.push(y);
                    }
                }
            }
            if patch.len() >= MIN_BAND_UNITS {
                seeds.push(Seed {
                    axis: cylinder.axis,
                    origin: cylinder.origin,
                    rho: cylinder.radius,
                    starts: patch.iter().map(|&t| units.planar + t).collect(),
                });
            }
        }
    }
    seeds
}

/// The circles where `found` ends against facets: places to march from.
fn seeds_of(units: &Units, found: &Found) -> Vec<Seed> {
    let (axis, origin) = (found.surface.axis(), found.surface.origin());
    found
        .rings
        .iter()
        .filter(|ring| !ring.neighbours.is_empty())
        .map(|ring| Seed {
            axis,
            origin: std::array::from_fn(|i| origin[i] + ring.height * axis[i]),
            rho: ring.rho,
            starts: {
                let mut starts: Vec<u32> = ring.neighbours.iter().map(|&t| units.of(t)).collect();
                starts.sort_unstable();
                starts.dedup();
                starts
            },
        })
        .collect()
}

/// A closed loop of the boundary of a flat region: its corners in order (the way the region
/// is on the left) and the unit across the edge that starts at each of them.
pub(crate) struct Loop {
    pub corners: Vec<u32>,
    pub across: Vec<u32>,
}

/// The closed loops of the boundary of the flat region `r`; none when the boundary touches
/// itself at a vertex (the loops would not be told apart).
pub(crate) fn boundary_loops(units: &Units, r: u32) -> Vec<Loop> {
    let cx = units.cx;
    let region = &cx.regions.region_of;
    // The directed edges of the boundary, with the triangle across each.
    let mut edges: Vec<(u32, u32, u32)> = Vec::new();
    for &t in cx.tris_of(r) {
        for side in 0..3 {
            let (e, along) = cx.topology.sides[t as usize][side];
            let [x, y] = cx.topology.edge_triangles[e as usize];
            let across = if x == t { y } else { x };
            if region[across as usize] == r {
                continue;
            }
            let [low, high] = cx.topology.edges[e as usize];
            let (from, to) = if along { (low, high) } else { (high, low) };
            edges.push((from, to, across));
        }
    }
    edges.sort_unstable();
    if edges.windows(2).any(|w| w[0].0 == w[1].0) {
        return Vec::new(); // a boundary that touches itself
    }
    let mut used = vec![false; edges.len()];
    let mut loops = Vec::new();
    for first in 0..edges.len() {
        if used[first] {
            continue;
        }
        let mut corners: Vec<u32> = Vec::new();
        let mut across: Vec<u32> = Vec::new();
        let mut at = first;
        let closed = loop {
            used[at] = true;
            corners.push(edges[at].0);
            across.push(units.of(edges[at].2));
            let to = edges[at].1;
            match edges.binary_search_by_key(&to, |e| e.0) {
                Ok(next) if next == first => break true,
                Ok(next) if !used[next] => at = next,
                _ => break false,
            }
        };
        if closed {
            loops.push(Loop { corners, across });
        }
    }
    loops
}

/// The circles of the boundary of the flat region `r`: its closed loops that are circles,
/// and the arcs of any other loop.
fn circle_seeds(units: &Units, r: u32, taken: &[bool]) -> Vec<Seed> {
    let cx = units.cx;
    let plane = cx.regions.planes[r as usize];
    let (u, v) = frame_of(plane.normal);
    let mut seeds = Vec::new();
    for Loop { corners, across } in boundary_loops(units, r) {
        if corners.len() < MIN_LOOP {
            continue;
        }
        let points: Vec<[f64; 3]> = corners.iter().map(|&c| cx.positions[c as usize]).collect();
        let n = points.len() as f64;
        let mean: [f64; 3] = std::array::from_fn(|i| points.iter().map(|p| p[i]).sum::<f64>() / n);
        let flat: Vec<[f64; 2]> = points
            .iter()
            .map(|p| {
                let d = sub(*p, mean);
                [dot(d, u), dot(d, v)]
            })
            .collect();
        let limit = ROUGH * cx.tolerance;
        let whole = fit_circle(&flat).filter(|&(x, y, radius)| {
            radius > 4.0 * cx.tolerance
                && flat
                    .iter()
                    .all(|q| ((q[0] - x).hypot(q[1] - y) - radius).abs() <= limit)
        });
        // The circle's centre in space, and the units across the edges that run along it.
        let seed_of = |(x, y, radius): (f64, f64, f64), mut starts: Vec<u32>| {
            starts.sort_unstable();
            starts.dedup();
            starts.retain(|&a| a != r && !taken[a as usize]);
            Seed {
                axis: plane.normal,
                origin: std::array::from_fn(|i| mean[i] + u[i] * x + v[i] * y),
                rho: radius,
                starts,
            }
        };
        match whole {
            Some(circle) => seeds.push(seed_of(circle, across)),
            // A flat face whose outline is not a circle may have arcs in it: the C-shaped bore
            // of a clip, the rounded corner of a plate.
            None => {
                for run in circular_runs(&flat, limit) {
                    let edges = (run.first..run.last).map(|k| across[(run.cut + k) % across.len()]);
                    seeds.push(seed_of(run.circle, edges.collect()));
                }
            }
        }
    }
    seeds
}

/// An arc of consecutive corners of a closed outline that lie on a circle.
pub(crate) struct Run {
    /// The outline is walked from corner `cut`: the arc runs from the `first`-th corner
    /// after it to the `last`-th (the corner `n` is the corner `0` again).
    pub(crate) cut: usize,
    pub(crate) first: usize,
    pub(crate) last: usize,
    /// Centre and radius of the circle, in the coordinates of the points given.
    circle: (f64, f64, f64),
}

/// The arcs of a closed outline (points in a plane): runs of at least `MIN_ARC_CORNERS`
/// consecutive corners within `limit` of one circle, turning the same way by at most
/// `MAX_ARC_TURN` at each corner and by `MIN_ARC_SWEEP` in all. A tessellated circle
/// does that; a polygon, a free curve and a straight edge with a few extra corners do
/// not. The outline is cut where it turns most (a real corner, never inside an arc) and
/// the arcs are found greedily from there, so the work is linear in the corners.
pub(crate) fn circular_runs(points: &[[f64; 2]], limit: f64) -> Vec<Run> {
    circular_runs_from(points, limit, None)
}

/// [`circular_runs`] with the outline cut at corner `cut`, where the caller knows one that is not
/// inside an arc (an outline that is smooth all round has no real corner to cut at: the turn
/// that is greatest may be in the middle of an arc, which is then found in two pieces).
pub(crate) fn circular_runs_from(points: &[[f64; 2]], limit: f64, cut: Option<usize>) -> Vec<Run> {
    let n = points.len();
    let turn_at = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| -> f64 {
        let (d, e) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        (d[0] * e[1] - d[1] * e[0]).atan2(d[0] * e[0] + d[1] * e[1])
    };
    let cut = cut.unwrap_or_else(|| {
        (0..n)
            .max_by(|&i, &j| {
                let sharp = |k: usize| {
                    turn_at(points[(k + n - 1) % n], points[k], points[(k + 1) % n]).abs()
                };
                sharp(i).total_cmp(&sharp(j))
            })
            .unwrap_or(0)
    });
    let at = |k: usize| points[(cut + k) % n];
    // The turn at corner `k`, between the one before it and the one after.
    let turn = |k: usize| turn_at(at(k + n - 1), at(k), at(k + 1));
    // The circle through corners `a..=b` if they all lie on it.
    let fit = |a: usize, b: usize| {
        let slice: Vec<[f64; 2]> = (a..=b).map(at).collect();
        fit_circle(&slice).filter(|&(x, y, radius)| {
            radius > limit / ROUGH
                && slice
                    .iter()
                    .all(|q| ((q[0] - x).hypot(q[1] - y) - radius).abs() <= limit)
        })
    };
    let mut runs = Vec::new();
    let mut budget = 64 * n;
    let mut first = 0;
    while first + MIN_ARC_CORNERS <= n + 1 && budget > 0 {
        // Grow from corner `first` while the next one is on the circle through the others.
        let mut last = first;
        let (mut circle, mut sign, mut refit_at) = (None, 0.0, 0);
        while last < n {
            let next = last + 1;
            let size = next - first + 1;
            if size >= 3 {
                let t = turn(last);
                if sign == 0.0 {
                    sign = t.signum();
                }
                if t * sign <= 0.0 || t.abs() > MAX_ARC_TURN {
                    break;
                }
                let on = |c: (f64, f64, f64)| {
                    let q = at(next);
                    ((q[0] - c.0).hypot(q[1] - c.1) - c.2).abs() <= limit
                };
                match circle {
                    Some(c) if size > FIT_EVERY_UNIT && size < refit_at => {
                        if !on(c) {
                            break;
                        }
                    }
                    // A circle through a few points is only as good as their noise lets it be,
                    // so the circle is fitted again at every corner of a short run and then
                    // whenever the run has doubled.
                    _ => {
                        let Some(c) = fit(first, next) else { break };
                        (circle, refit_at) = (Some(c), 2 * size);
                    }
                }
            }
            last = next;
        }
        budget = budget.saturating_sub(last - first + 1);
        // The circle through the whole run, which may leave out the last corners.
        let mut found = None;
        for end in (first + MIN_ARC_CORNERS - 1..=last).rev().take(4) {
            if let Some(c) = fit(first, end) {
                found = Some((end, c));
                break;
            }
        }
        match found {
            Some((end, c))
                if (first + 1..end).map(|k| turn(k).abs()).sum::<f64>() >= MIN_ARC_SWEEP =>
            {
                runs.push(Run {
                    cut,
                    first,
                    last: end,
                    circle: c,
                });
                first = end;
            }
            _ => first += 1,
        }
    }
    runs
}

/// The profile coordinates of a point: distance from the axis and height.
fn to_profile(seed: &Seed, p: [f64; 3]) -> [f64; 2] {
    let r = sub(p, seed.origin);
    let h = dot(r, seed.axis);
    let flat = [
        r[0] - h * seed.axis[0],
        r[1] - h * seed.axis[1],
        r[2] - h * seed.axis[2],
    ];
    [norm(flat), h]
}

/// Marches from `seed` over the units across it while their corners stay on one
/// profile, and turns what it reached into a surface if it is one.
///
/// A chamfer and the first strip of the wall beside it are three or four points of one
/// profile, which any three points that are not on a line make a circle: the march takes
/// them both, and ends with a circle of too few points to be a torus or a sphere. When it
/// does (or ends with a circle that is neither a torus nor a sphere: its centre is across the axis), it is made again
/// with straight profiles only, which takes the chamfer alone (the cone) and leaves the wall to the march from the far
/// ring of the cone.
fn march(
    units: &Units,
    seed: &Seed,
    taken: &[bool],
    walk: &mut Walk,
    explored: &mut [bool],
) -> Option<Found> {
    let mut short_circle: Option<Vec<u32>> = None;
    let first = march_pass(units, seed, taken, walk, explored, false, &mut short_circle);
    if first.is_some() {
        return first;
    }
    let first_members = short_circle?;
    walk.clear();
    let found = march_pass(units, seed, taken, walk, explored, true, &mut None);
    if found.is_some() {
        // The units of the first pass that the cone does not have are free for the march
        // from its far ring (the first pass had marked them as explored).
        for m in first_members {
            explored[m as usize] = false;
        }
    }
    found
}

/// One march: with `lines_only` the profile must be a straight line, as a cone or a cylinder
/// has; `short_circle` gets the units of a march that ended as a circle of too few points.
/// Is the centre of a profile circle on the axis, as far as the march can tell? Within twice its
/// limit: the torus that a circle `offset` off the axis would make is a spindle of a major radius
/// of a few microns, which no design has and which a CAD kernel finds self-intersecting.
fn on_the_axis(offset: f64, limit: f64) -> bool {
    offset.abs() <= 2.0 * limit
}

fn march_pass(
    units: &Units,
    seed: &Seed,
    taken: &[bool],
    walk: &mut Walk,
    explored: &mut [bool],
    lines_only: bool,
    short_circle: &mut Option<Vec<u32>>,
) -> Option<Found> {
    let cx = units.cx;
    let tolerance = cx.tolerance;
    let limit = ROUGH * tolerance;
    let perpendicular = PLANE_ANGLE.cos();
    // The points of the profile, one for each place of the half plane (a grid of cells
    // of twice the tolerance finds the one that is already there at once), and the
    // curve they lie on: a few points are fitted again at every unit, many are only
    // checked against the curve and fitted again when their number has doubled, so
    // that a march costs what it walks over and not the square of it.
    let fit = |points: &[[f64; 2]]| {
        let profile = fit_profile(points, limit);
        if lines_only {
            profile.filter(|p| matches!(p, Profile::Line { .. }))
        } else {
            profile
        }
    };
    let cell = 2.0 * tolerance;
    let cell_squared = cell * cell;
    let cell_of = |q: [f64; 2]| ((q[0] / cell).floor() as i64, (q[1] / cell).floor() as i64);
    let mut points: Vec<[f64; 2]> = vec![[seed.rho, 0.0]];
    let mut grid: HashMap<(i64, i64), [f64; 2]> = HashMap::new();
    grid.insert(cell_of(points[0]), points[0]);
    let mut model: Option<Profile> = None;
    let mut next_refit = 2 * FIT_EVERY_UNIT;
    let mut members: Vec<u32> = Vec::new();
    let mut queue: VecDeque<u32> = VecDeque::new();
    for &s in &seed.starts {
        walk.tried[s as usize] = true; // queued
        walk.touched.push(s);
        queue.push_back(s);
    }
    let mut fresh: Vec<[f64; 2]> = Vec::new();
    while let Some(x) = queue.pop_front() {
        // A flat face perpendicular to the axis is not part of a band.
        if dot(units.normal(x), seed.axis).abs() >= perpendicular {
            continue;
        }
        // The corners of this unit that are not on the profile yet.
        fresh.clear();
        units.corners(x, |v| {
            let q = to_profile(seed, cx.positions[v as usize]);
            let (i, j) = cell_of(q);
            // Not `hypot`: libm's is a hundred instructions where this is three, and it ran for every corner against nine cells.
            let near = |p: &[f64; 2]| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) <= cell_squared;
            let known = (i - 1..=i + 1)
                .flat_map(|a| (j - 1..=j + 1).map(move |b| (a, b)))
                .any(|key| grid.get(&key).is_some_and(near))
                || fresh.iter().any(near);
            if !known {
                fresh.push(q);
            }
        });
        if !fresh.is_empty() {
            let accepted = match model {
                Some(curve) if points.len() >= FIT_EVERY_UNIT => {
                    fresh.iter().all(|&q| curve.distance(q) <= limit)
                }
                _ => {
                    let mut trial = points.clone();
                    trial.extend_from_slice(&fresh);
                    let fitted = fit(&trial);
                    if trial.len() >= FIT_EVERY_UNIT {
                        model = fitted;
                    }
                    fitted.is_some()
                }
            };
            if !accepted {
                continue; // the profile bends here: the next band starts
            }
            for &q in &fresh {
                grid.insert(cell_of(q), q);
            }
            points.extend_from_slice(&fresh);
            if points.len() >= next_refit {
                if let Some(better) = fit(&points) {
                    model = Some(better);
                }
                next_refit = 2 * points.len();
            }
        }
        walk.in_group[x as usize] = true;
        members.push(x);
        units.each_triangle(x, |t| {
            for side in 0..3 {
                let e = cx.topology.sides[t as usize][side].0 as usize;
                let [a, b] = cx.topology.edge_triangles[e];
                let y = units.of(if a == t { b } else { a });
                if taken[y as usize] || walk.tried[y as usize] || walk.in_group[y as usize] {
                    continue;
                }
                walk.tried[y as usize] = true; // queued: tried once
                walk.touched.push(y);
                queue.push_back(y);
            }
        });
    }
    if members.len() < MIN_BAND_UNITS {
        return None;
    }
    for &m in &members {
        explored[m as usize] = true;
    }
    // A band goes some way round its axis: the facets of one column of a torus, which
    // all lie on a circle about the axis of the strip beside it, are not a sphere.
    {
        let (u, v) = frame_of(seed.axis);
        let mut azimuths: Vec<f64> = Vec::new();
        for &m in &members {
            units.corners(m, |c| {
                let r = sub(cx.positions[c as usize], seed.origin);
                let h = dot(r, seed.axis);
                let flat: [f64; 3] = std::array::from_fn(|i| r[i] - h * seed.axis[i]);
                if norm(flat) > 20.0 * tolerance {
                    azimuths.push(dot(flat, v).atan2(dot(flat, u)));
                }
            });
        }
        azimuths.sort_by(f64::total_cmp);
        let columns = 1 + azimuths
            .windows(2)
            .filter(|w| w[1] - w[0] > MIN_COLUMN_GAP)
            .count();
        if columns < MIN_COLUMNS {
            return None;
        }
    }
    let profile = fit(&points)?;
    // The axis of a torus or a sphere may point either way: take the canonical one.
    let a = axis_of(seed.axis).unwrap_or(seed.axis);
    let flip = if dot(a, seed.axis) < 0.0 { -1.0 } else { 1.0 };
    let u = start_direction(a);

    // The surface that the profile is.
    let mut surface = match profile {
        Profile::Circle { centre, radius } => {
            if points.len() < MIN_CIRCLE_POINTS {
                *short_circle = Some(members.clone());
                return None;
            }
            let at: [f64; 3] = std::array::from_fn(|i| seed.origin[i] + flip * centre[1] * a[i]);
            if on_the_axis(centre[0], limit) {
                Curved::Sphere(Sphere {
                    centre: at,
                    axis: a,
                    ref_dir: u,
                    radius,
                    concave: false,
                })
            } else if centre[0] > 0.0 && points.iter().all(|p| p[0] > -limit) {
                Curved::Torus(Torus {
                    centre: at,
                    axis: a,
                    ref_dir: u,
                    major: centre[0],
                    minor: radius,
                    concave: false,
                })
            } else {
                *short_circle = Some(members.clone());
                return None;
            }
        }
        Profile::Line { point, dir } => {
            // The two end rings, rounded to what the design most likely had, give the
            // cone exactly (as they give the circles that bound it): the line through
            // them replaces the fitted one when they agree to within the noise.
            let (point, dir) = {
                let low = points
                    .iter()
                    .copied()
                    .fold(points[0], |a, p| if p[1] < a[1] { p } else { a });
                let high = points
                    .iter()
                    .copied()
                    .fold(points[0], |a, p| if p[1] > a[1] { p } else { a });
                let eps = tolerance / 8.0;
                let along_axis = seed.axis.iter().filter(|x| x.abs() < 1e-9).count() == 2;
                let base = dot(seed.origin, seed.axis);
                let snap = |p: [f64; 2]| {
                    [
                        design(p[0], eps),
                        if along_axis {
                            design(base + p[1], eps) - base
                        } else {
                            p[1]
                        },
                    ]
                };
                let (a, b) = (snap(low), snap(high));
                let close = |x: [f64; 2], y: [f64; 2]| (x[0] - y[0]).hypot(x[1] - y[1]) <= limit;
                if close(a, low) && close(b, high) && (b[1] - a[1]).abs() > limit && b[0] != a[0] {
                    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
                    (a, [(b[0] - a[0]) / length, (b[1] - a[1]) / length])
                } else {
                    (point, dir)
                }
            };
            // Distance from the axis against height: a cone if it is slanted, a cylinder if
            // it is parallel to the axis (when its facets are not coplanar in pairs, so that
            // `cylinder.rs` cannot see them: a strip of triangles zigzagging between two rings).
            let (d_rho, d_h) = (dir[0], dir[1]);
            let angle = d_rho.abs().atan2(d_h.abs());
            if angle < MIN_HALF_ANGLE {
                Curved::Cylinder(Cylinder {
                    origin: seed.origin,
                    axis: a,
                    ref_dir: u,
                    radius: point[0],
                    concave: false,
                })
            } else if angle > MAX_HALF_ANGLE {
                return None;
            } else {
                // Where the line meets the axis, and which way the cone widens.
                let h_apex = point[1] - point[0] * d_h / d_rho;
                let widens_up = d_rho / d_h > 0.0;
                let axis = if widens_up {
                    seed.axis
                } else {
                    seed.axis.map(|x| -x)
                };
                let apex: [f64; 3] = std::array::from_fn(|i| seed.origin[i] + flip * h_apex * a[i]);
                let ref_dir = start_direction(axis);
                // The ring nearest to the apex describes the cone.
                let near = points
                    .iter()
                    .map(|p| (p[1] - h_apex).abs())
                    .fold(f64::MAX, f64::min);
                Curved::Cone(Cone {
                    apex,
                    axis,
                    ref_dir,
                    half_angle: angle,
                    base: near,
                    concave: false,
                })
            }
        }
    };

    // Every corner of every unit must be on it, and the facets must agree about
    // which side of it they face.
    let radius = match &surface {
        Curved::Cylinder(c) => Some(c.radius),
        _ => None,
    };
    // The corners on an edge that the group shares with another unit: where another surface meets
    // it, the vertices are those of that surface's mesh too, and an exporter puts the ones on the
    // curve where two surfaces meet on its own approximation of it (a few thousandths of a
    // millimetre off both). The surface is judged on its interior corners; these get the limit of
    // the boundary.
    let mut on_edge: HashSet<u32> = HashSet::new();
    for &m in &members {
        units.each_triangle(m, |t| {
            for side in 0..3 {
                let e = cx.topology.sides[t as usize][side].0 as usize;
                let [a, b] = cx.topology.edge_triangles[e];
                if !walk.in_group[units.of(if a == t { b } else { a }) as usize] {
                    on_edge.extend(cx.topology.edges[e]);
                }
            }
        });
    }
    let edge_limit = cx.regions.boundary_tolerance.max(STRICT * tolerance);
    let mut faces_out: Vec<(u32, bool)> = Vec::with_capacity(members.len());
    // How far the facets that stay are from the surface in their middle (their sag).
    let mut sag = 0.0f64;
    for &m in &members {
        let mut centroid = [0.0; 3];
        let mut count = 0.0;
        let mut off = false;
        let (mut low, mut high) = ([f64::MAX; 3], [f64::MIN; 3]);
        units.corners(m, |v| {
            let p = cx.positions[v as usize];
            let limit = if on_edge.contains(&v) {
                edge_limit
            } else {
                STRICT * tolerance
            };
            off |= surface.distance(p).abs() > limit;
            for (i, &x) in p.iter().enumerate() {
                centroid[i] += x;
                low[i] = low[i].min(x);
                high[i] = high[i].max(x);
            }
            count += 1.0;
        });
        if off {
            return None;
        }
        let centroid = centroid.map(|x| x / count);
        let normal = surface.gradient(centroid)?;
        let side = dot(units.normal(m), normal);
        // A unit whose corners are all on a cylinder but which is not part of it: the wall of a
        // hole that crosses it has no corner of its own, its facets are chords between the two
        // rims, which cross the axis or lie across the surface. They belong to the other surface.
        let apart = is_chord_across(
            &surface,
            surface.distance(centroid).abs(),
            norm(sub(high, low)),
        );
        // A flat face along the axis that takes up a good angle about it and whose middle is well
        // off the cylinder (a twentieth of the radius: a facet of 36 degrees), with its corners on
        // it, is a chord across it (the D of a shaft, the flat that arcs end against), not a facet of
        // it: the wall of the cylinder ends there and the flat is its own face. The facets round
        // the opening of a hole across the cylinder take up a wide angle too, but their middle is on
        // it, and the triangles of the wall of the hole are loose or lean across the axis: they stay
        // for `wide_facets`. A prism has nothing but such flats and is left with fewer than a band.
        let wide = radius.is_some_and(|r| {
            units.is_region(m)
                && surface.distance(centroid).abs() > CHORD_SAG * r
                && dot(units.normal(m), seed.axis).abs() <= PLANE_ANGLE.sin()
                && is_wide(units, m, seed.axis, seed.origin, tolerance)
        });
        if side.abs() < 0.5 || apart || wide {
            if radius.is_some() || apart {
                continue;
            }
            return None;
        }
        sag = sag.max(surface.distance(centroid).abs());
        faces_out.push((m, side > 0.0));
    }
    // A torus is all convex or all concave: what faces the other way than most of it is no facet of it, whatever its
    // corners say (a plane that cuts it has its corners on it, as the wall of a slot does).
    if matches!(surface, Curved::Torus(_)) {
        let outward = faces_out.iter().filter(|&&(_, out)| out).count() * 2 > faces_out.len();
        faces_out.retain(|&(_, out)| out == outward);
    }
    if faces_out.len() < members.len() {
        let kept: Vec<u32> = faces_out.iter().map(|&(m, _)| m).collect();
        let kept = connected(units, &kept, &seed.starts);
        let alive: HashSet<u32> = kept.iter().copied().collect();
        for &m in &members {
            walk.in_group[m as usize] = alive.contains(&m);
            // What was left out is another surface's, and may be where a search starts.
            explored[m as usize] &= alive.contains(&m);
        }
        faces_out.retain(|(m, _)| alive.contains(m));
        members = kept;
        if members.len() < MIN_BAND_UNITS {
            return None;
        }
    }
    // A face is one patch. The march starts from every unit across the outline of a flat face whose
    // corners lie on one circle (the corners of the chords between the arcs do), so it may have gone
    // over several patches of the cylinder that nothing joins (the flats between them are no part of
    // it): the largest is the group, the others are looked for again from the cylinder.
    {
        let mut best: Vec<u32> = Vec::new();
        let mut seen: HashSet<u32> = HashSet::new();
        for &start in &seed.starts {
            if seen.contains(&start) || !walk.in_group[start as usize] {
                continue;
            }
            let part = connected(units, &members, &[start]);
            seen.extend(part.iter().copied());
            if part.len() > best.len() {
                best = part;
            }
        }
        if best.len() < members.len() {
            let alive: HashSet<u32> = best.iter().copied().collect();
            for &m in &members {
                walk.in_group[m as usize] = alive.contains(&m);
                explored[m as usize] &= alive.contains(&m);
            }
            faces_out.retain(|(m, _)| alive.contains(m));
            members = best;
            if members.len() < MIN_BAND_UNITS {
                return None;
            }
        }
    }
    let outward = faces_out.iter().filter(|&&(_, out)| out).count();
    if outward != 0 && outward != members.len() {
        return None;
    }
    surface.set_concave(outward == 0);

    // The triangles beside the group that are free, whose corners are all on the surface to within
    // the limit of the boundary, and that face the way it does: the tiny triangles that an exporter
    // leaves where two surfaces meet (their corners are on its own approximation of the curve, a
    // little off both, more than the group let a corner be while it grew). They are part of it: if
    // they stayed out, whatever lies across the group from them would have nothing to say it is
    // a surface.
    if !matches!(surface, Curved::Sphere(_)) {
        let outward = outward != 0;
        let mut more: Vec<u32> = Vec::new();
        for &m in &members {
            units.each_triangle(m, |t| {
                for side in 0..3 {
                    let e = cx.topology.sides[t as usize][side].0 as usize;
                    let [a, b] = cx.topology.edge_triangles[e];
                    let y = units.of(if a == t { b } else { a });
                    if units.is_region(y)
                        || taken[y as usize]
                        || walk.in_group[y as usize]
                        || more.contains(&y)
                    {
                        continue;
                    }
                    let mut centroid = [0.0; 3];
                    let mut near = true;
                    units.corners(y, |v| {
                        let p = cx.positions[v as usize];
                        near &= surface.distance(p).abs() <= edge_limit;
                        for (c, x) in centroid.iter_mut().zip(p) {
                            *c += x / 3.0;
                        }
                    });
                    let facing = surface
                        .gradient(centroid)
                        .map(|n| dot(units.normal(y), n) * if outward { 1.0 } else { -1.0 });
                    if near && facing.is_some_and(|f| f >= 0.9) {
                        more.push(y);
                    }
                }
            });
        }
        for y in more {
            walk.in_group[y as usize] = true;
            members.push(y);
        }
    }

    // Where it ends: rings, never a loose edge.
    let mut tris: Vec<u32> = Vec::new();
    for &m in &members {
        units.each_triangle(m, |t| tris.push(t));
    }
    // A cone or a torus ends in rings and, if it is part of a ring, along its profile; a
    // sphere may be bounded by arcs that have no common axis.
    let sphere = matches!(surface, Curved::Sphere(_));
    let cone = matches!(surface, Curved::Cone(_));
    let owned = |t: u32| taken[units.of(t) as usize];
    let ends_of = |edges: Edges| {
        boundary(
            cx,
            &tris,
            &|t| walk.in_group[units.of(t) as usize],
            surface.axis(),
            surface.origin(),
            edges,
            radius.is_some() || cone,
        )
    };
    let mut ends = ends_of(match surface {
        Curved::Sphere(_) => Edges::Free,
        Curved::Cone(_) => Edges::Cone,
        Curved::Cylinder(_) => Edges::Strip,
        // A torus that is a part of a ring may end against a flat face along any straight
        // edge too (the rounded rim of an arc meeting the chamfer of a straight side), which
        // is a chain of chords where the faces are allowed them.
        Curved::Torus(_) if cx.regions.chords => Edges::Torus,
        _ => Edges::Band,
    })?;
    // A cone that `Edges::Cone` cannot read (a ring that goes on in a chain of edges against loose triangles is
    // taken for a cut, and rings and cuts that do not close are refused) may end against those triangles along
    // chords instead.
    if cone
        && cx.regions.chords
        && !((1..=2).contains(&ends.rings.len())
            && analyse_cuts(cx, &ends.cuts, surface.axis(), surface.origin(), &owned).is_some())
        && let Some(loose) = ends_of(Edges::LooseCone)
    {
        ends = loose;
    }
    // A torus may end against loose triangles only where they are the wall of a hole that cuts it: chords between
    // rims that lie on it, whose middle is far from it (as for the units left out above). Anything else beside it
    // is another surface that is not found, and the torus is no better found than it was. The chords of its edge
    // end in `brep`, which gives them up beyond what `chord_limit` allows: such a torus is left alone too, and
    // its units are free for what else may be found in them. A cone ends against loose triangles along chords as
    // well (the next chamfer of a rim that no fit takes), and is judged by the same limit of its chords.
    if matches!(surface, Curved::Torus(_) | Curved::Cone(_))
        && ends.walls.iter().any(|&(t, middle)| {
            let corners = cx.triangles[t as usize].map(|v| cx.positions[v as usize]);
            let middle_of_it: [f64; 3] =
                std::array::from_fn(|i| (corners[0][i] + corners[1][i] + corners[2][i]) / 3.0);
            let length = (0..3)
                .map(|k| norm(sub(corners[k], corners[(k + 1) % 3])))
                .fold(0.0, f64::max);
            // A torus has loose triangles across it that are far from it (the wall of a hole); a cone, ones that are
            // as near to it as a facet of it is, a chamfer that goes on from it: beyond that the neighbour leaves
            // the cone at a crease, and what lies there says nothing of the cone.
            let near = surface.distance(middle_of_it).abs() <= MAX_CHORD_SAG * length;
            near == matches!(surface, Curved::Torus(_))
                || surface.distance(middle).abs()
                    > crate::chords::chord_limit(cx.regions.boundary_tolerance, sag)
        })
    {
        return None;
    }
    // What a cone has against loose triangles is the proof of the cone, so it needs both of its circles: a strip of
    // the facets of a free-form face is a cone to the numbers of its corners, and no ring closes its chain of chords.
    if matches!(surface, Curved::Cone(_)) && !ends.walls.is_empty() && ends.rings.len() != 2 {
        return None;
    }
    let cylinder = radius.is_some();
    // The rings as ends: those that the walls of a step join into one loop round the axis are one.
    let counted = if cylinder {
        counted_rings(cx.positions, (surface.axis(), surface.origin()), &ends)
    } else {
        Vec::new()
    };
    let mut rings = ends.rings;
    // Where another surface cuts a cylinder: the rim of a hole across it, or a tilted plane.
    let loops = match analyse_cuts(cx, &ends.cuts, surface.axis(), surface.origin(), &owned) {
        Some(loops) => loops,
        // An arc that goes only part of the way round (a rounded corner, a fillet) ends in chains
        // of edges that run from one line along its axis to the other, where planes cut it
        // obliquely: `cylinder.rs` reads them for the facets that are flat regions, and so does
        // the march for the facets that are not.
        None if cylinder => match analyse_arc_cuts(cx, &ends.cuts, surface.axis(), &owned) {
            Some(loops) => loops,
            // An end against the loose triangles of a fillet and the few small flat faces that its
            // quads make (two triangles each) is a chain of chords, judged by `brep` like any other:
            // those flat faces are facets of the fillet and no plane cuts the wall there.
            None if cx.regions.chords => {
                let facet_of_a_fillet = |t: u32| {
                    owned(t) || {
                        let r = cx.regions.region_of[t as usize] as usize;
                        r < cx.regions.planes.len()
                            && cx.tris_of(r as u32).len() <= MAX_FACET_TRIANGLES
                    }
                };
                analyse_arc_cuts(cx, &ends.cuts, surface.axis(), &facet_of_a_fillet)?
            }
            None => return None,
        },
        None => return None,
    };
    // A cylinder ends at two heights or curves at least, as `cylinder.rs` demands (more where a rib or a ledge
    // cuts it: every ring is the edge of a flat face square to the axis or of a surface found as well); or its
    // rings go on into its cuts and the whole boundary is loops of edges that lie all against flat faces (see
    // `is_a_patch_between_flat_faces`).
    let ends_made = counted.len() + loops.winding + loops.chains;
    if cylinder
        && (wrong_ends(ends_made, &counted, &loops)
            && !(ends_made < 2 && is_a_patch_between_flat_faces(cx, &ends.cuts, &loops, &owned)))
        || !cylinder && !sphere && (rings.is_empty() || rings.len() > 2)
    {
        return None;
    }
    // Its facets are small. Where another surface cuts it, the triangles between the rim and the
    // rest are long and may take up more (a few of them, round the openings).
    if cylinder {
        let cut = ends.cuts.iter().any(|c| !c.fine);
        let allowed = if cut {
            members.len() / MAX_WIDE_SHARE
        } else {
            0
        };
        if wide_facets(units, &members, seed.axis, seed.origin, tolerance) > allowed {
            return None;
        }
    }
    // A flat face across a straight edge of a cone is no reason to refuse it: the plane
    // tangent to the cone along a line of it (the chamfer along the edge of a plate whose
    // corner is a quarter of a cone), or the miter where it meets the flat chamfer of a
    // wall that turns away from it (`brep::classify` writes both as straight edges). A
    // cylinder may end against a flat face parallel to its axis, as the cylinders of
    // `cylinder.rs` do: the wall of the slot that opens a bore.
    let planar = cx.regions.planes.len();
    let patch = !ends.sides.is_empty();
    let sides: Vec<u32> = ends
        .sides
        .into_iter()
        .filter(|&(t, _)| {
            let flat = (cx.regions.region_of[t as usize] as usize) < planar;
            let parallel = dot(cx.normal_of(t), surface.axis()).abs() <= PLANE_ANGLE.sin();
            !(flat && (matches!(surface, Curved::Cone(_)) || cylinder && parallel))
        })
        .map(|(t, _)| t)
        .chain(loops.sides.iter().copied())
        .collect();
    let crossed = loops.sides;
    let (regions, triangles): (Vec<u32>, Vec<u32>) =
        members.iter().partition(|&&m| units.is_region(m));
    // The numbers of a patch are less sure than those of a whole ring.
    let surface = match surface {
        // The origin goes to the lowest ring, and the numbers to round decimals, as for
        // the cylinders of `cylinder.rs`.
        Curved::Cylinder(c) => {
            let lowest = rings.first().map_or(0.0, |r| r.height);
            for ring in &mut rings {
                ring.height -= lowest;
            }
            Curved::Cylinder(finish(c, lowest, tolerance, !patch))
        }
        other => round_off(other, tolerance, sphere || !sides.is_empty()),
    };
    Some(Found {
        members: regions,
        triangles: triangles.into_iter().map(|u| u - units.planar).collect(),
        surface,
        rings,
        sides,
        crossed,
    })
}

/// The units of `members` that can be reached from one of `starts` through units of `members`.
pub(crate) fn connected(units: &Units, members: &[u32], starts: &[u32]) -> Vec<u32> {
    let cx = units.cx;
    let inside: HashSet<u32> = members.iter().copied().collect();
    let mut reached: HashSet<u32> = HashSet::new();
    let mut queue: VecDeque<u32> = VecDeque::new();
    for &s in starts {
        if inside.contains(&s) && reached.insert(s) {
            queue.push_back(s);
        }
    }
    while let Some(x) = queue.pop_front() {
        units.each_triangle(x, |t| {
            for side in 0..3 {
                let e = cx.topology.sides[t as usize][side].0 as usize;
                let [a, b] = cx.topology.edge_triangles[e];
                let y = units.of(if a == t { b } else { a });
                if inside.contains(&y) && reached.insert(y) {
                    queue.push_back(y);
                }
            }
        });
    }
    members
        .iter()
        .copied()
        .filter(|m| reached.contains(m))
        .collect()
}

/// How many units of the cylinder that the march found take up more than a small angle about
/// the axis? A facet of a tessellated circle takes up little (it turns by at most 30 degrees from
/// the next, as `cylinder.rs` demands); the walls of a prism do not, and a prism with
/// eight sides has all its corners on a circle too.
pub(crate) fn wide_facets(
    units: &Units,
    members: &[u32],
    axis: [f64; 3],
    origin: [f64; 3],
    tolerance: f64,
) -> usize {
    members
        .iter()
        .filter(|&&m| is_wide(units, m, axis, origin, tolerance))
        .count()
}

/// Does the unit `m` take up more than a small angle about the axis (see [`wide_facets`])?
fn is_wide(units: &Units, m: u32, axis: [f64; 3], origin: [f64; 3], tolerance: f64) -> bool {
    let (u, v) = frame_of(axis);
    let mut angles: Vec<f64> = Vec::new();
    units.corners(m, |c| {
        let r = sub(units.cx.positions[c as usize], origin);
        let h = dot(r, axis);
        let flat: [f64; 3] = std::array::from_fn(|i| r[i] - h * axis[i]);
        if norm(flat) > 20.0 * tolerance {
            angles.push(dot(flat, v).atan2(dot(flat, u)));
        }
    });
    let Some(&first) = angles.first() else {
        return false;
    };
    let wrapped = angles.iter().map(|&a| {
        let d = a - first;
        (d + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
    });
    let (low, high) = wrapped.fold((0.0f64, 0.0f64), |(lo, hi), d| (lo.min(d), hi.max(d)));
    high - low > MAX_ARC_TURN
}

/// The numbers of the surface as the design most likely had them: the radii, and the
/// centre when the axis runs along a coordinate axis.
///
/// A patch of a sphere or a part of a ring leaves its radii and its centre
/// correlated, as the arc of a cylinder does: its margin is wider.
fn round_off(surface: Curved, tolerance: f64, patch: bool) -> Curved {
    let eps = if patch {
        tolerance / 2.0
    } else {
        tolerance / 8.0
    };
    let along_axis = |axis: [f64; 3]| axis.iter().filter(|x| x.abs() < 1e-9).count() == 2;
    let snap_point = |p: [f64; 3], axis: [f64; 3]| {
        if along_axis(axis) {
            p.map(|x| design(x, eps))
        } else {
            p
        }
    };
    match surface {
        Curved::Sphere(mut s) => {
            s.radius = design(s.radius, eps);
            s.centre = snap_point(s.centre, s.axis);
            Curved::Sphere(s)
        }
        Curved::Torus(mut t) => {
            t.major = design(t.major, eps);
            t.minor = design(t.minor, eps);
            t.centre = snap_point(t.centre, t.axis);
            Curved::Torus(t)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::curved::Kind;
    use crate::planar::{Regions, grow};
    use crate::testutil::{
        Tri, arc, chamfered_zigzag_holed_prism, holed_prism, polygon, prism, revolution,
        rounded_box, sector, slab_with_top_edge, square_with_round_hole, uv_sphere,
        zigzag_holed_prism,
    };
    use crate::topology::Topology;
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

    #[test]
    fn a_unit_far_from_a_torus_is_a_chord_across_it_but_not_so_for_a_cone_or_a_sphere() {
        use crate::curved::{Cone, Sphere, Torus};
        let (axis, ref_dir) = ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        let cylinder = Curved::Cylinder(Cylinder {
            origin: [0.0; 3],
            axis,
            ref_dir,
            radius: 4.0,
            concave: false,
        });
        let torus = Curved::Torus(Torus {
            centre: [0.0; 3],
            axis,
            ref_dir,
            major: 10.0,
            minor: 1.0,
            concave: true,
        });
        let cone = Curved::Cone(Cone {
            apex: [0.0; 3],
            axis,
            ref_dir,
            half_angle: 0.5,
            base: 1.0,
            concave: false,
        });
        let sphere = Curved::Sphere(Sphere {
            centre: [0.0; 3],
            axis,
            ref_dir,
            radius: 5.0,
            concave: false,
        });
        // A chord of the wall of a hole is far off the surface for its length; the facet of a tessellated one is not.
        assert!(is_chord_across(&torus, 5.0, 17.0) && !is_chord_across(&torus, 0.02, 1.0));
        assert!(is_chord_across(&cylinder, 1.5, 17.0) && !is_chord_across(&cylinder, 0.02, 1.0));
        // A quad of another surface a fifth of its length off a sphere or a cone is no chord across them.
        assert!(!is_chord_across(&sphere, 0.35, 1.75) && !is_chord_across(&cone, 0.35, 1.75));
    }

    fn regions_of(triangles: &[Tri]) -> Regions {
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = grow(&mesh, &topology);
        crate::shapes::find(&mesh, &topology, &mut regions);
        regions
    }

    /// [`regions_of`] without the search by fitting (`--no-fit`), so that what is found of the cones is found by the
    /// march of this module.
    fn regions_of_by_marching(triangles: &[Tri]) -> Regions {
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = grow(&mesh, &topology);
        regions.fit = false;
        crate::shapes::find(&mesh, &topology, &mut regions);
        regions
    }

    fn of_kind(regions: &Regions, kind: Kind) -> Vec<Curved> {
        regions
            .curved
            .iter()
            .filter(|c| c.kind() == kind)
            .cloned()
            .collect()
    }

    /// A pin of radius 5 and height 12 whose top rim is cut by a 45 degree chamfer.
    fn chamfered_pin() -> Vec<Tri> {
        revolution(
            &[
                (0.0, 0.0),
                (5.0, 0.0),
                (5.0, 11.0),
                (4.0, 12.0),
                (0.0, 12.0),
            ],
            48,
        )
    }

    #[test]
    fn a_chamfer_is_a_cone_with_its_apex_where_the_lines_meet() {
        let regions = regions_of(&chamfered_pin());
        assert_eq!(regions.curved.len(), 2, "a cylinder and a cone");
        assert_eq!(of_kind(&regions, Kind::Cylinder).len(), 1);
        let [Curved::Cone(cone)] = of_kind(&regions, Kind::Cone)[..] else {
            panic!("one cone");
        };
        assert!((cone.half_angle - std::f64::consts::FRAC_PI_4).abs() < 1e-6);
        // It widens downwards, and the lines of the chamfer meet at height 16.
        assert!((cone.axis[2] + 1.0).abs() < 1e-9, "{:?}", cone.axis);
        assert!(cone.apex[0].abs() < 1e-5 && cone.apex[1].abs() < 1e-5);
        assert!((cone.apex[2] - 16.0).abs() < 1e-5, "{:?}", cone.apex);
        assert!(!cone.concave);
        assert!(
            (cone.base - 4.0).abs() < 1e-5,
            "the narrow ring: {}",
            cone.base
        );
    }

    #[test]
    fn a_countersink_is_a_cone_that_faces_the_axis() {
        // A plate, radius 10 and 5 high, with a bore of radius 3 that widens to 4.5.
        let regions = regions_of(&revolution(
            &[(3.0, 0.0), (10.0, 0.0), (10.0, 5.0), (4.5, 5.0), (3.0, 3.5)],
            48,
        ));
        assert_eq!(of_kind(&regions, Kind::Cylinder).len(), 2);
        let [Curved::Cone(cone)] = of_kind(&regions, Kind::Cone)[..] else {
            panic!("one cone");
        };
        assert!(cone.concave, "its normal points to the axis");
        assert!((cone.half_angle - std::f64::consts::FRAC_PI_4).abs() < 1e-6);
    }

    #[test]
    fn a_rounded_rim_is_a_torus_with_round_numbers() {
        let mut profile = vec![(0.0, 0.0), (5.0, 0.0)];
        profile.extend(arc((3.5, 10.5), 1.5, 0.0, FRAC_PI_2, 24));
        profile.push((0.0, 12.0));
        let regions = regions_of(&revolution(&profile, 48));
        assert_eq!(regions.curved.len(), 2, "a cylinder and a torus");
        let [Curved::Torus(torus)] = of_kind(&regions, Kind::Torus)[..] else {
            panic!("one torus");
        };
        assert_eq!((torus.major, torus.minor), (3.5, 1.5));
        assert!((torus.centre[2] - 10.5).abs() < 1e-6, "{:?}", torus.centre);
        assert!(!torus.concave);
    }

    #[test]
    fn a_rounded_base_is_a_concave_torus() {
        // A boss of radius 4 on a plate, with a fillet of radius 2 where they meet: the
        // profile runs along the plate, round the fillet and up the boss.
        let mut profile = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 4.0)];
        profile.extend(arc((6.0, 6.0), 2.0, -FRAC_PI_2, -std::f64::consts::PI, 24));
        profile.extend([(4.0, 12.0), (0.0, 12.0)]);
        let regions = regions_of(&revolution(&profile, 48));
        let [Curved::Torus(torus)] = of_kind(&regions, Kind::Torus)[..] else {
            panic!(
                "one torus: {:?}",
                regions.curved.iter().map(Curved::kind).collect::<Vec<_>>()
            );
        };
        assert_eq!((torus.major, torus.minor), (6.0, 2.0));
        assert!(torus.concave, "the fillet of an inside corner");
    }

    #[test]
    fn a_dome_is_a_sphere_cap() {
        let mut profile = vec![(0.0, 0.0), (6.0, 0.0)];
        profile.extend(arc((0.0, 14.0), 6.0, 0.0, FRAC_PI_2, 24));
        let regions = regions_of(&revolution(&profile, 48));
        assert_eq!(regions.curved.len(), 2, "a cylinder and a sphere");
        let [Curved::Sphere(sphere)] = of_kind(&regions, Kind::Sphere)[..] else {
            panic!("one sphere");
        };
        assert_eq!(sphere.radius, 6.0);
        assert!(sphere.centre[0].abs() < 1e-5 && sphere.centre[1].abs() < 1e-5);
        assert!(
            (sphere.centre[2] - 14.0).abs() < 1e-5,
            "{:?}",
            sphere.centre
        );
        assert!(!sphere.concave);
    }

    #[test]
    fn a_profile_circle_a_hair_off_the_axis_is_a_sphere_and_no_spindle() {
        // The rounded end of a rod of the model E of the real-world models: a circle of radius 0.3
        // whose centre is 9e-5 off the axis, found at a limit of 7e-5, is no torus (a spindle of a
        // major radius of 9e-5 that a CAD kernel finds self-intersecting).
        assert!(on_the_axis(9e-5, 7e-5));
        assert!(on_the_axis(0.0, 7e-5));
        assert!(on_the_axis(-1.4e-4, 7e-5));
        // Anything beyond twice the limit is a torus, and so is a major radius that was drawn.
        assert!(!on_the_axis(1.5e-4, 7e-5));
        assert!(!on_the_axis(0.2, 7e-5));
    }

    #[test]
    fn a_ring_that_is_no_surface_leaves_the_chamfer_flat_and_the_wall_a_cylinder() {
        // The chamfer ring wobbles: its corners are on no cone, so the chamfer stays flat; the wall
        // under it is the cylinder it was, which ends against loose triangles along chords.
        let mut triangles = chamfered_pin();
        for t in &mut triangles {
            for p in t.iter_mut() {
                if p[2] == 12.0 && (p[0] != 0.0 || p[1] != 0.0) {
                    let wobble = 1.0 + 0.05 * (5.0 * f64::from(p[1]).atan2(f64::from(p[0]))).sin();
                    p[0] = (f64::from(p[0]) * wobble) as f32;
                    p[1] = (f64::from(p[1]) * wobble) as f32;
                }
            }
        }
        let regions = regions_of(&triangles);
        assert!(of_kind(&regions, Kind::Cone).is_empty());
        assert_eq!(of_kind(&regions, Kind::Cylinder).len(), 1);
        assert_eq!(regions.curved.len(), 1);
    }

    #[test]
    fn a_sphere_has_no_ring_to_start_from() {
        assert!(regions_of(&uv_sphere(24, 36, 10.0)).curved.is_empty());
    }

    #[test]
    fn the_profile_of_points_is_a_line_or_a_circle() {
        let line: Vec<[f64; 2]> = (0..6)
            .map(|k| [1.0 + 0.5 * k as f64, 0.5 * k as f64])
            .collect();
        assert!(matches!(
            fit_profile(&line, 1e-9),
            Some(Profile::Line { .. })
        ));
        let circle: Vec<[f64; 2]> = arc((5.0, 1.0), 2.0, 0.2, 1.4, 8)
            .into_iter()
            .map(|(x, y)| [x, y])
            .collect();
        let Some(Profile::Circle { centre, radius }) = fit_profile(&circle, 1e-9) else {
            panic!("a circle");
        };
        assert!((centre[0] - 5.0).abs() < 1e-9 && (centre[1] - 1.0).abs() < 1e-9);
        assert!((radius - 2.0).abs() < 1e-9);
        // A zigzag is neither.
        let zigzag = [[0.0, 0.0], [1.0, 1.0], [2.0, 0.0], [3.0, 1.0], [4.0, 0.2]];
        assert!(fit_profile(&zigzag, 1e-6).is_none());
    }

    #[test]
    fn a_rounded_top_edge_is_cylinders_along_the_sides_and_a_torus_at_each_corner() {
        let regions = regions_of(&slab_with_top_edge(
            (40.0, 30.0, 10.0),
            6.0,
            2.0,
            true,
            (12, 12),
        ));
        // the four vertical corners and the four strips along the sides
        assert_eq!(of_kind(&regions, Kind::Cylinder).len(), 8);
        let tori = of_kind(&regions, Kind::Torus);
        assert_eq!(tori.len(), 4);
        for torus in tori {
            let Curved::Torus(t) = torus else {
                unreachable!()
            };
            assert_eq!((t.major, t.minor), (4.0, 2.0));
            assert!(!t.concave);
        }
    }

    #[test]
    fn a_chamfered_top_edge_is_a_cone_at_each_corner_and_planes_along_the_sides() {
        let regions = regions_of(&slab_with_top_edge(
            (40.0, 30.0, 10.0),
            6.0,
            1.5,
            false,
            (12, 12),
        ));
        assert_eq!(of_kind(&regions, Kind::Cylinder).len(), 4);
        let cones = of_kind(&regions, Kind::Cone);
        assert_eq!(cones.len(), 4);
        for cone in cones {
            let Curved::Cone(c) = cone else {
                unreachable!()
            };
            assert!((c.half_angle - std::f64::consts::FRAC_PI_4).abs() < 1e-6);
        }
    }

    #[test]
    fn a_chamfer_round_a_corner_of_six_facets_is_still_a_cone() {
        // The coarse mesh of a quick export: a quarter turn in six facets, so that the chamfer
        // at a corner is six units.
        let regions = regions_of(&slab_with_top_edge(
            (40.0, 30.0, 10.0),
            6.0,
            1.5,
            false,
            (6, 12),
        ));
        assert_eq!(of_kind(&regions, Kind::Cylinder).len(), 4);
        assert_eq!(of_kind(&regions, Kind::Cone).len(), 4);
    }

    #[test]
    fn a_box_with_every_edge_rounded_is_twelve_cylinders_and_eight_spheres() {
        let regions = regions_of(&rounded_box((40.0, 30.0, 20.0), 4.0, 12));
        assert_eq!(of_kind(&regions, Kind::Cylinder).len(), 12);
        let spheres = of_kind(&regions, Kind::Sphere);
        assert_eq!(spheres.len(), 8);
        let mut centres: Vec<[i64; 3]> = spheres
            .iter()
            .map(|c| {
                let Curved::Sphere(s) = c else { unreachable!() };
                assert_eq!(s.radius, 4.0);
                assert!(!s.concave);
                s.centre.map(|x| x.round() as i64)
            })
            .collect();
        centres.sort_unstable();
        // the corners of the inner box, 32 x 22 x 12
        let mut corners = Vec::new();
        for x in [-16, 16] {
            for y in [-11, 11] {
                for z in [-6, 6] {
                    corners.push([x, y, z]);
                }
            }
        }
        corners.sort_unstable();
        assert_eq!(centres, corners);
    }

    /// A sector of radius 10 and 120 degrees, 6 tall, its top edge chamfered by 0.5 all round.
    fn chamfered_sector() -> Vec<Tri> {
        sector(
            (10.0, 2.0 * std::f64::consts::FRAC_PI_3, 6.0),
            0.5,
            (24, 17),
            false,
        )
    }

    #[test]
    fn a_chamfer_along_an_arc_ends_at_a_miter_against_the_chamfer_of_a_straight_side() {
        // The arc meets the straight sides at right angles and the chamfers meet there
        // along a line that is not along the profile of the cone: a cone ends against a
        // plane that is neither tangent to it nor perpendicular to its axis.
        let regions = regions_of(&chamfered_sector());
        assert_eq!(of_kind(&regions, Kind::Cylinder).len(), 1);
        let [Curved::Cone(cone)] = of_kind(&regions, Kind::Cone)[..] else {
            panic!("one cone");
        };
        assert!(
            (cone.half_angle - FRAC_PI_4).abs() < 1e-4,
            "{}",
            cone.half_angle
        );
        assert!(!cone.concave);
        assert!(cone.apex[0].abs() < 1e-4 && cone.apex[1].abs() < 1e-4);
    }

    #[test]
    fn a_cone_does_not_end_against_a_face_that_is_not_flat() {
        // The same chamfer, with the apex of the rim lifted a little: the two triangles of
        // each chamfer plane along a straight side no longer lie in one plane, so there is
        // no flat face for the cone to end against.
        let bent: Vec<Tri> = chamfered_sector()
            .into_iter()
            .map(|t| {
                t.map(|v| {
                    if (v[2] - 6.0).abs() < 1e-6 && v[0].hypot(v[1]) < 1.0 {
                        [v[0], v[1], v[2] + 0.01]
                    } else {
                        v
                    }
                })
            })
            .collect();
        let regions = regions_of(&bent);
        assert!(of_kind(&regions, Kind::Cone).is_empty());
    }

    /// A pin of radius 5 and 12 tall with a chamfer of 1 at the top whose cone is whole over the half of the turn.
    /// Over the other half every facet of the chamfer is four triangles round a node a little inside it (a hundredth
    /// or two hundredths of the radius, by turns): loose triangles a little off the cone, and no cone of their own,
    /// as a chamfer that goes on from the cone in another surface. The node of the rim at each end of the cone is
    /// moved along the rim, so that the edge it ends in is a chord of the cone and not along its profile.
    fn pin_whose_chamfer_goes_loose(sides: usize) -> Vec<Tri> {
        use std::f64::consts::TAU;
        // Half a degree: the chord it makes of the edge sags off the cone by a few millionths of the size of the pin.
        const SHEAR: f64 = 0.0087;
        let at = |r: f64, z: f64, k: usize, shear: f64| -> [f32; 3] {
            let angle = TAU * k as f64 / sides as f64 + shear;
            [(r * angle.cos()) as f32, (r * angle.sin()) as f32, z as f32]
        };
        let rim = |k: usize| {
            let shear = if k == 0 {
                -SHEAR
            } else if k == sides / 2 {
                SHEAR
            } else {
                0.0
            };
            at(4.0, 12.0, k, shear)
        };
        let foot = |k: usize| at(5.0, 11.0, k, 0.0);
        let on_the_rim = |v: [f32; 3]| v[2] == 12.0 && f64::from(v[0]).hypot(f64::from(v[1])) > 3.5;
        // The pin with its chamfer taken out, and the rim as it is with the sheared nodes.
        let mut triangles: Vec<Tri> = revolution(
            &[
                (0.0, 0.0),
                (5.0, 0.0),
                (5.0, 11.0),
                (4.0, 12.0),
                (0.0, 12.0),
            ],
            sides,
        )
        .into_iter()
        .filter(|t| !(t.iter().any(|v| v[2] == 11.0) && t.iter().any(|v| v[2] == 12.0)))
        .map(|t| {
            t.map(|v| {
                match [0, sides / 2]
                    .into_iter()
                    .find(|&k| on_the_rim(v) && v == at(4.0, 12.0, k, 0.0))
                {
                    Some(k) => rim(k),
                    None => v,
                }
            })
        })
        .collect();
        for k in 0..sides {
            let j = (k + 1) % sides;
            if k < sides / 2 {
                triangles.push([foot(k), foot(j), rim(j)]);
                triangles.push([foot(k), rim(j), rim(k)]);
            } else {
                let inset = if k % 2 == 0 { 0.02 } else { 0.04 };
                let node = at(4.5 - inset, 11.5, k, 0.0);
                let half = TAU * 0.5 / sides as f64;
                let node = [
                    (f64::from(node[0]) * half.cos() - f64::from(node[1]) * half.sin()) as f32,
                    (f64::from(node[0]) * half.sin() + f64::from(node[1]) * half.cos()) as f32,
                    node[2],
                ];
                for (a, b) in [
                    (foot(k), foot(j)),
                    (foot(j), rim(j)),
                    (rim(j), rim(k)),
                    (rim(k), foot(k)),
                ] {
                    triangles.push([node, a, b]);
                }
            }
        }
        triangles
    }

    #[test]
    fn a_cone_ends_against_loose_triangles_that_go_on_from_it() {
        use crate::testutil::turned;
        // Half a turn of a chamfer is a cone, the rest is loose triangles that stay as near to it as its own facets
        // are, and the edges where it ends are chords of it: the rings go on in cuts that are no loop, and the cone
        // is found along those chords, as a torus is beside loose triangles. The same at three finenesses of the
        // facets, a tenth and ten times the size, turned about a skew axis and moved.
        for sides in [24, 48, 96] {
            for scale in [0.1, 1.0, 10.0] {
                for (angles, shift) in [
                    ([0.0; 3], [0.0; 3]),
                    ([0.4, -0.7, 1.1], [35.0, -20.0, 15.0]),
                ] {
                    let scaled: Vec<Tri> = pin_whose_chamfer_goes_loose(sides)
                        .iter()
                        .map(|t| t.map(|v| v.map(|x| (f64::from(x) * scale) as f32)))
                        .collect();
                    let regions = regions_of_by_marching(&turned(&scaled, angles, shift));
                    // The half turn of the chamfer is `sides` triangles, all of the cone.
                    let planar = regions.planes.len();
                    let covered = regions
                        .region_of
                        .iter()
                        .filter(|&&r| {
                            (planar..planar + regions.curved.len()).contains(&(r as usize))
                                && regions.curved[r as usize - planar].kind() == Kind::Cone
                        })
                        .count();
                    assert_eq!(
                        covered, sides,
                        "{sides} sides, x{scale}, turned {angles:?}: triangles in cones"
                    );
                }
            }
        }
    }

    #[test]
    fn a_wall_of_zigzag_triangles_is_a_cylinder_found_from_the_arc_of_the_floor() {
        // No two of its triangles are coplanar, so no flat region and no cylinder for the
        // other search; the floor is a flat face whose outline has an arc (and the apex of
        // the sector, so the outline as a whole is no circle).
        let regions = regions_of(&sector(
            (10.0, 2.0 * std::f64::consts::FRAC_PI_3, 6.0),
            0.0,
            (24, 0),
            true,
        ));
        let [Curved::Cylinder(cylinder)] = of_kind(&regions, Kind::Cylinder)[..] else {
            panic!("one cylinder");
        };
        assert_eq!(cylinder.radius, 10.0);
        assert_eq!(cylinder.axis, [0.0, 0.0, 1.0]);
        assert!(cylinder.origin[0].abs() < 1e-6 && cylinder.origin[1].abs() < 1e-6);
        assert_eq!(cylinder.origin[2], 0.0);
        assert!(!cylinder.concave);
        // Every triangle of the wall is in it: the two strips between the three rows.
        let walls = regions
            .region_of
            .iter()
            .filter(|&&r| regions.is_curved(r))
            .count();
        assert_eq!(walls, 2 * (25 + 26 - 2));
    }

    #[test]
    fn a_hole_whose_wall_zigzags_is_a_concave_cylinder() {
        let (outer, inner) = square_with_round_hole(20.0, 6, 6.0);
        let regions = regions_of(&zigzag_holed_prism(&outer, &inner, 0.0, 8.0));
        let [Curved::Cylinder(cylinder)] = of_kind(&regions, Kind::Cylinder)[..] else {
            panic!("one cylinder");
        };
        assert!(cylinder.concave);
        assert_eq!(cylinder.radius, 6.0);
        assert!(cylinder.origin[0].abs() < 1e-5 && cylinder.origin[1].abs() < 1e-5);
        // the plain one has its flat facets found by the other search, as before
        let plain = regions_of(&holed_prism(&outer, &inner, 0.0, 8.0));
        assert_eq!(of_kind(&plain, Kind::Cylinder).len(), 1);
    }

    #[test]
    fn a_chamfered_bore_whose_wall_has_rows_at_other_heights_is_two_cones_and_a_cylinder() {
        // A tall part: the wall of the bore is in three strips (rows of points between the ends of
        // the hole), each row half a step off the one below, and the chamfers zigzag too. The
        // march from the rim of the chamfer takes the chamfer and the first strip of the wall as
        // the three points of a circle, which are too few: it has to go on with the chamfer alone.
        let (outer, inner) = square_with_round_hole(20.0, 12, 2.0);
        for bands in [1, 2, 3, 4] {
            let regions = regions_of(&chamfered_zigzag_holed_prism(
                &outer,
                &inner,
                (0.0, 16.0),
                0.2,
                bands,
            ));
            let cylinders = of_kind(&regions, Kind::Cylinder);
            let cones = of_kind(&regions, Kind::Cone);
            assert_eq!(cylinders.len(), 1, "{bands} bands");
            assert_eq!(cones.len(), 2, "{bands} bands");
            let Curved::Cylinder(cylinder) = &cylinders[0] else {
                unreachable!()
            };
            assert!(cylinder.concave);
            assert_eq!(cylinder.radius, 2.0, "{bands} bands");
            for cone in &cones {
                let Curved::Cone(cone) = cone else {
                    unreachable!()
                };
                assert!((cone.half_angle - FRAC_PI_4).abs() < 1e-4, "{bands} bands");
            }
        }
    }

    #[test]
    fn the_ring_of_a_cone_may_be_off_its_circle_by_the_boundary_limit_not_by_four_tolerances() {
        // The corners of the ring where a chamfer meets the wall are an exporter's approximation of the curve
        // where the two surfaces meet: here the nodes of one half of the ring are a little outside its circle and
        // those of the other half inside. The chamfers are still cones, at the size, a tenth of it and ten times it,
        // with the hole turned.
        use crate::testutil::turned;
        let (outer, inner) = square_with_round_hole(20.0, 12, 2.0);
        let clean = chamfered_zigzag_holed_prism(&outer, &inner, (0.0, 16.0), 0.2, 3);
        for scale in [0.1, 1.0, 10.0] {
            for (angles, shift) in [
                ([0.0; 3], [0.0; 3]),
                ([0.4, -0.7, 1.1], [35.0, -20.0, 15.0]),
            ] {
                let scaled: Vec<Tri> = clean
                    .iter()
                    .map(|t| t.map(|v| v.map(|x| (f64::from(x) * scale) as f32)))
                    .collect();
                let base = regions_of(&turned(&scaled, angles, shift));
                // 2.5 tolerances of the mesh: the chords of the two halves of the ring then differ by 5, over the four that
                // a ring was held to and under the fourteen of the boundary limit, and the profile of the cone is still a line.
                let off = 2.5 * base.tolerance;
                let noisy: Vec<Tri> = scaled
                    .iter()
                    .map(|t| {
                        t.map(|v| {
                            let r = f64::from(v[0]).hypot(f64::from(v[1]));
                            let ring = (r - 2.0 * scale).abs() < 1e-6 * scale
                                && (v[2] == 0.2 * scale as f32 || v[2] == 15.8 * scale as f32);
                            if !ring {
                                return v;
                            }
                            // Half of the nodes of the circle outwards and half inwards, the same at each of the triangles
                            // that share a node.
                            let node = (f64::from(v[1]).atan2(f64::from(v[0]))
                                / (std::f64::consts::TAU / 12.0))
                                .round() as i64;
                            let s = if node.rem_euclid(12) < 6 { 1.0 } else { -1.0 } * off / r;
                            [v[0] * (1.0 + s) as f32, v[1] * (1.0 + s) as f32, v[2]]
                        })
                    })
                    .collect();
                let regions = regions_of(&turned(&noisy, angles, shift));
                assert_eq!(
                    of_kind(&regions, Kind::Cone).len(),
                    2,
                    "x{scale}, turned {angles:?}"
                );
            }
        }
    }

    #[test]
    fn the_walls_of_a_prism_are_no_cylinder_even_when_their_corners_are_on_a_circle() {
        // Eight sides, each 45 degrees across: a facet of a tessellated circle turns by at
        // most 30 degrees from the next. The floor and the top have corners on a circle,
        // which is where a march starts.
        for sides in [8, 10] {
            let regions = regions_of(&prism(&polygon(sides, 5.0, [0.0, 0.0], 0.0), 0.0, 4.0));
            assert!(regions.curved.is_empty(), "{sides} sides");
        }
    }

    #[test]
    fn the_arcs_of_an_outline_are_runs_of_corners_on_a_circle() {
        let arc_points = |from: f64, to: f64, steps: usize, radius: f64| -> Vec<[f64; 2]> {
            (0..=steps)
                .map(|k| {
                    let a = from + (to - from) * k as f64 / steps as f64;
                    [radius * a.cos(), radius * a.sin()]
                })
                .collect()
        };
        // The apex of a sector and then an arc of 120 degrees in 12 steps: the arc, not
        // the whole outline, is on a circle.
        let mut outline = vec![[0.0, 0.0]];
        outline.extend(arc_points(0.0, 2.0 * std::f64::consts::FRAC_PI_3, 12, 5.0));
        let runs = circular_runs(&outline, 1e-4);
        assert_eq!(runs.len(), 1);
        let run = &runs[0];
        assert_eq!(run.last - run.first + 1, 13);
        assert!(
            run.circle.0.abs() + run.circle.1.abs() < 1e-9 && (run.circle.2 - 5.0).abs() < 1e-9
        );

        // The same outline written from the middle of the arc: the run goes past the end
        // of the list and comes back to its start.
        let mut turned = outline[7..].to_vec();
        turned.extend_from_slice(&outline[..7]);
        let runs = circular_runs(&turned, 1e-4);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].last - runs[0].first + 1, 13);

        // Noise within the limit does not hide it, noise beyond it does.
        let noisy = |amount: f64| -> Vec<[f64; 2]> {
            outline
                .iter()
                .enumerate()
                .map(|(k, p)| [p[0] + amount * if k % 2 == 0 { 1.0 } else { -1.0 }, p[1]])
                .collect()
        };
        assert_eq!(circular_runs(&noisy(3e-5), 1e-4).len(), 1);
        assert!(circular_runs(&noisy(3e-4), 1e-4).is_empty());

        // Too few corners, a polygon (45 degrees at every corner), a straight row of
        // points and a long gentle curve are no arcs.
        assert!(circular_runs(&arc_points(0.0, 1.5, 6, 5.0), 1e-4).is_empty());
        let octagon: Vec<[f64; 2]> = arc_points(0.0, std::f64::consts::TAU, 8, 5.0)[..8].to_vec();
        assert!(circular_runs(&octagon, 1e-4).is_empty());
        let row: Vec<[f64; 2]> = (0..40).map(|k| [k as f64, 0.0]).collect();
        assert!(circular_runs(&row, 1e-4).is_empty());
        let gentle = arc_points(0.0, 0.1, 30, 500.0);
        assert!(circular_runs(&gentle, 1e-4).is_empty());
    }
}
