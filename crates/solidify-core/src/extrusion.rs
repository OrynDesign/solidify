// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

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
//!
//! A wall that is a B-spline surface for the exporter (OpenCASCADE meshes it so) is no strip of
//! facets: the nodes are on a grid of the surface, at different heights on the two sides of a
//! facet, and the triangles between them lean by up to a degree. What it still has is that
//! every corner lies on the true surface, and so, seen along the axis, on the outline. The
//! outline is known where the wall meets a flat face (the corners of the flat face's boundary
//! are on it), so [`outline_walls`] marches from there: a triangle belongs to the wall if its
//! corners, seen along the axis, lie on the curve through the corners of that boundary, and
//! the curve is then made again through every corner of the wall (hundreds of points on it
//! instead of the few of the edge).
//!
//! An outline that is arcs of circles and the straight chords between them (a slot, a flat
//! tangent to a rounded corner) is what a designer draws with lines and arcs, and what a CAD system
//! edits as planes and cylinders: a B-spline through it would round off what the numbers say is
//! exact. [`outline_walls`] leaves such a run to the search for cylinders and [`late_outline_walls`]
//! takes whatever that search did not take.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use crate::bands::{Loop, Units, boundary_loops, circular_runs_from, connected};
use crate::curved::{Curved, Extrusion};
use crate::cylinder::{
    AXIS_ANGLE, Context, Edges, Found, Link, PLANE_ANGLE, ROUGH, Ring, STRICT, axis_of, boundary,
    fit_circle, frame_of, start_direction,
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
/// A corner of a wall that is marched over may be this many tolerances from the curve through
/// the corners of the outline of the flat face it starts from: that curve has only as many
/// points as the edge was cut in, and is not as good a copy as the wall's own will be.
const ON_CURVE: f64 = 64.0;
/// The curve through the corners of a wall misses the ones it leaves out by this share of the sag of the
/// chord they lie on, at most, where the outline is smooth: a cubic through points of a smooth curve is
/// off it by a hundredth of that sag or less (0.03 to 1.3% on plates of three outlines meshed at ten
/// deflections), and a corner of the outline that turns by 8 to 28% of it is a kink. A corner that the curve
/// misses by more is left out of the wall, as it was, and makes no node. The walls are the same for any
/// value from 1.5% to 6%.
const CUBIC_ERROR: f64 = 0.03;
/// The normal of a triangle of such a wall leans this much from being at right angles to the
/// axis, at most (the sine: twenty-three degrees; a wall that is a B-spline surface leans by up to
/// one and a half degrees where the nodes of neighbouring facets are at different heights, and
/// by ten where the nodes are everywhere at heights of their own, as in the hole of a fine mesh).
/// What is on the outline seen along the axis and leans more is a chamfer, a fillet or a cap.
const LEAN: f64 = 0.4;
/// Three consecutive corners of a boundary are on a line if the middle one is within this many
/// tolerances of it: the edge of a flat face along a straight wall, with the nodes that the
/// neighbouring walls put on it.
const STRAIGHT: f64 = 2.0;
/// An edge of a boundary more than this many times longer than the edges either side of it is a
/// straight wall, not a piece of a curve (a curve is cut in edges whose lengths change slowly; the
/// last edge of one that ends tangent to a straight side is a few times shorter than the side).
const LONG_EDGE: f64 = 4.0;
/// A triangle of the wall is a chord of its curve that is no farther from it than this fraction
/// of its length (the sag of an arc that turns by about 28 degrees): a longer one, across a bend,
/// is a flat face from one stretch of the curve to another.
const WALL_CHORD_SAG: f64 = 0.065;
/// ...and for a triangle that is in no region, about 67 degrees (a mesh with a linear deflection
/// of half a millimetre cuts a wall into triangles of that size).
const LOOSE_CHORD_SAG: f64 = 0.15;
/// Where the corners of the mesh are on a curve: their parameter and their place seen along the
/// axis, for those that are on it.
type Places = HashMap<u32, Option<(f64, [f64; 3])>>;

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
                    let made = cylinders_or_wall(cx, *group, &used);
                    for group in &made {
                        for &m in &group.members {
                            used[m as usize] = true;
                        }
                    }
                    found.extend(made);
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

/// A wall of facets that are arcs of circles is cylinders, whatever the next surface of the outline is meshed like (the strip
/// search of [`crate::cylinder`] left it when an end was against loose triangles): the cylinders that are in it replace it and
/// the rest of its facets, the flat chords between the arcs, are left as the faces they have. `used` marks the regions that
/// have a surface.
fn cylinders_or_wall(cx: &Context, wall: Found, used: &[bool]) -> Vec<Found> {
    let arcs = crate::cylinder::arcs_in(cx, &wall.members, used);
    if arcs.is_empty() { vec![wall] } else { arcs }
}

/// A stretch of the boundary of a flat face that a free-form wall may follow: consecutive
/// corners (the whole loop when it is `closed`) and the unit across the edge that starts at
/// each of them but the last.
struct Run {
    corners: Vec<u32>,
    across: Vec<u32>,
    closed: bool,
}

/// The stretches of a boundary loop that are curved: not along a line (three corners on a
/// line, to the noise of the numbers, are a straight wall, which is a plane) and not cut by a
/// corner (a turn of more than 20 degrees, where a wall ends and another starts).
///
/// With `bridge` it is the other reading of a loop that is a smooth closed curve all round but
/// for short stretches that look like lines: those stretches are taken for parts of the curve and
/// the loop is the one run (none if the loop is not like that).
fn runs_of(cx: &Context, lp: &Loop, bridge: bool) -> Vec<Run> {
    let n = lp.corners.len();
    if n < MIN_FACETS {
        return Vec::new();
    }
    let at = |i: usize| cx.positions[lp.corners[i % n] as usize];
    // At corner `i`: is it on the line of its neighbours, and how much does the boundary turn?
    let mut straight = vec![false; n];
    let mut sharp = vec![false; n];
    for i in 0..n {
        let (a, b, c) = (at(i + n - 1), at(i), at(i + 1));
        let (before, after) = (sub(b, a), sub(c, b));
        let (lb, la) = (norm(before), norm(after));
        let line = sub(c, a);
        let length = norm(line);
        if length > 0.0 {
            straight[i] = norm(cross(sub(b, a), line)) / length <= STRAIGHT * cx.tolerance;
        }
        if lb > 0.0 && la > 0.0 {
            sharp[i] = dot(before, after) / (lb * la) < MAX_TURN_COS;
        }
    }
    // Edge `i` runs from corner `i` to the next. A straight wall is a plane and stays one: it is
    // a stretch of edges along a line (three corners or more) or a single edge, and long: much
    // longer than the edges that cut a curve, which are short wherever it bends, and not many
    // times longer where it is flat (the exporter puts no node in the middle of a line).
    let lengths: Vec<f64> = (0..n).map(|i| norm(sub(at(i + 1), at(i)))).collect();
    let mut curved: Vec<bool> = (0..n)
        .map(|i| {
            // The edges either side that it goes on into, not across a corner.
            let before = if sharp[i] {
                0.0
            } else {
                lengths[(i + n - 1) % n]
            };
            let after = if sharp[(i + 1) % n] {
                0.0
            } else {
                lengths[(i + 1) % n]
            };
            !(straight[i] || straight[(i + 1) % n] || lengths[i] > LONG_EDGE * before.max(after))
        })
        .collect();
    if bridge {
        // The tip of a small ellipse: its facets are so short that three corners are on a line to the
        // noise of the numbers (far from the origin that is some 1e-4 mm, the sagitta of facets 0.02
        // mm long on a curve of radius 0.8). Taken for a flat wall the stretch cuts the wall at the
        // tip and leaves its facets flat. What tells it from a flat is the curvature: a curve goes on
        // bending at the rate at which it bent at the corners either side of the stretch, and a flat
        // (the side of a letter, the line between two arcs) does not bend at all. So a stretch is
        // part of the curve if every corner in it turns at half the rate of the weaker of those two
        // corners at least (the turn over the mean length of its two edges) and the stretch is no
        // longer than the edges beside it, to within the factor that makes one long edge a flat
        // wall. Only a loop that is a smooth curve all round is read that way: no corner, and no
        // stretch that is a flat.
        if curved.iter().all(|&c| c) || sharp.iter().any(|&s| s) {
            return Vec::new();
        }
        let bend = |i: usize| {
            let (a, b, c) = (at(i + n - 1), at(i), at(i + 1));
            let (before, after) = (sub(b, a), sub(c, b));
            let mean = 0.5 * (norm(before) + norm(after));
            if mean > 0.0 {
                norm(cross(before, after)).atan2(dot(before, after)) / mean
            } else {
                0.0
            }
        };
        for first in 0..n {
            if curved[first] || !curved[(first + n - 1) % n] {
                continue;
            }
            let mut last = first;
            while !curved[(last + 1) % n] {
                last += 1;
            }
            let beside = lengths[(first + n - 1) % n].max(lengths[(last + 1) % n]);
            let stretch: f64 = (first..=last).map(|k| lengths[k % n]).sum();
            let weakest = bend(first % n).min(bend((last + 1) % n));
            let goes_on = (first + 1..=last).all(|k| bend(k % n) >= 0.5 * weakest);
            if stretch > LONG_EDGE * beside || !goes_on {
                return Vec::new();
            }
            for k in first..=last {
                curved[k % n] = true;
            }
        }
        if !curved.iter().all(|&c| c) {
            return Vec::new();
        }
    }
    let goes_on = |i: usize| curved[(i + n - 1) % n] && curved[i % n] && !sharp[i % n];
    let starts: Vec<usize> = (0..n).filter(|&i| curved[i] && !goes_on(i)).collect();
    let run_of = |first: usize, edges: usize, closed: bool| Run {
        corners: (0..=edges).map(|k| lp.corners[(first + k) % n]).collect(),
        across: (0..edges).map(|k| lp.across[(first + k) % n]).collect(),
        closed,
    };
    if starts.is_empty() {
        // Every edge of the loop goes on from the one before it, or there is none that bends.
        return if curved.iter().all(|&c| c) {
            vec![Run {
                corners: lp.corners.clone(),
                across: lp.across.clone(),
                closed: true,
            }]
        } else {
            Vec::new()
        };
    }
    starts
        .into_iter()
        .filter_map(|first| {
            let mut edges = 1;
            while edges < n && goes_on(first + edges) {
                edges += 1;
            }
            (edges >= MIN_FACETS).then(|| run_of(first, edges, false))
        })
        .collect()
}

/// A run of the outline of a flat face that is arcs of circles and the chords between them, set
/// aside by [`outline_walls`] for [`late_outline_walls`].
pub(crate) struct Deferred {
    cap: u32,
    run: Run,
}

/// The free-form walls that start from the outline of a flat face: its boundary has runs that
/// bend smoothly and are no circle, and across them there are triangles whose corners, seen along
/// the plane's normal, lie on the curve through the run's corners. `taken` marks the units
/// (flat regions, then loose triangles) that a surface has already. The runs that are arcs and
/// straight chords are not marched over: they are returned apart, for [`late_outline_walls`].
pub(crate) fn outline_walls(cx: &Context, taken: &mut [bool]) -> (Vec<Found>, Vec<Deferred>) {
    let planar = cx.regions.planes.len() as u32;
    let units = Units { cx, planar };
    let mut found = Vec::new();
    let mut deferred = Vec::new();
    for cap in 0..planar {
        if taken[cap as usize] || cx.verts_of(cap).len() < MIN_FACETS {
            continue;
        }
        for lp in boundary_loops(&units, cap) {
            // A loop that is a smooth curve but for a flat-looking tip is looked at whole first; if
            // nothing comes of that, as it was before: run by run.
            let whole = runs_of(cx, &lp, true);
            let runs = if whole.is_empty() {
                runs_of(cx, &lp, false)
            } else {
                let before = (found.len(), deferred.len());
                for run in whole {
                    outline_run(cx, &units, cap, run, taken, &mut found, &mut deferred);
                }
                if (found.len(), deferred.len()) != before {
                    continue;
                }
                runs_of(cx, &lp, false)
            };
            for run in runs {
                outline_run(cx, &units, cap, run, taken, &mut found, &mut deferred);
            }
        }
    }
    (found, deferred)
}

/// One run of the outline of the flat face `cap`: set aside if it is arcs, else marched over.
fn outline_run(
    cx: &Context,
    units: &Units,
    cap: u32,
    run: Run,
    taken: &mut [bool],
    found: &mut Vec<Found>,
    deferred: &mut Vec<Deferred>,
) {
    if run.across.iter().all(|&u| taken[u as usize]) {
        return;
    }
    if made_of_arcs(cx, cap, &run) {
        deferred.push(Deferred { cap, run });
        return;
    }
    take_walls(march(units, cap, &run, taken), taken, units.planar, found);
}

/// The walls over the runs that [`outline_walls`] set aside, once the cylinders have taken what
/// they take: what is left of such a run is a free-form wall after all (an exporter that writes
/// its arcs as triangles that are no flat facets leaves the cylinders nothing to find).
pub(crate) fn late_outline_walls(
    cx: &Context,
    taken: &mut [bool],
    deferred: Vec<Deferred>,
) -> Vec<Found> {
    let planar = cx.regions.planes.len() as u32;
    let units = Units { cx, planar };
    let mut found = Vec::new();
    for Deferred { cap, run } in deferred {
        if run.across.iter().all(|&u| taken[u as usize]) {
            continue;
        }
        take_walls(march(&units, cap, &run, taken), taken, planar, &mut found);
    }
    found
}

/// Marks the units of `walls` as taken and adds them to `found`.
fn take_walls(walls: Vec<Found>, taken: &mut [bool], planar: u32, found: &mut Vec<Found>) {
    for wall in walls {
        for &m in &wall.members {
            taken[m as usize] = true;
        }
        for &t in &wall.triangles {
            taken[(planar + t) as usize] = true;
        }
        found.push(wall);
    }
}

/// Is the run made of circular arcs: is every corner of it on an arc (a stretch of at least
/// eight corners within the rough tolerance of one circle, see [`circular_runs_from`]), or, in an open
/// run, the far corner of a chord at one of its ends?
///
/// The chords between the arcs are straight lines then (a flat tangent to a rounded corner, the
/// flats of a slot), and the arcs the facets of cylinders. A free curve is no such thing: an
/// ellipse has no stretch of eight corners that lies on a circle to within the noise of the
/// numbers, so it is not taken for arcs, and a run that is one circle altogether is left to
/// the cylinders by [`march`] already.
fn made_of_arcs(cx: &Context, cap: u32, run: &Run) -> bool {
    let Some(axis) = axis_of(cx.regions.planes[cap as usize].normal) else {
        return false;
    };
    let origin = cx.positions[run.corners[0] as usize];
    let (u, v) = frame_of(axis);
    let flat: Vec<[f64; 2]> = run
        .corners
        .iter()
        .map(|&c| {
            let r = sub(cx.positions[c as usize], origin);
            [dot(r, u), dot(r, v)]
        })
        .collect();
    let n = flat.len();
    // The outline is cut where the longest chord ends: a flat between two arcs. A run that is smooth
    // all round has no corner to cut at, and a cut inside an arc would find it in two pieces. (The
    // chord that closes an open run, from its last corner to its first, is its longest: the walk
    // starts at the first corner.)
    let chord = |k: usize| {
        let (a, b) = (flat[k], flat[(k + 1) % n]);
        (b[0] - a[0]).hypot(b[1] - a[1])
    };
    let longest = (0..n)
        .max_by(|&i, &j| chord(i).total_cmp(&chord(j)))
        .unwrap_or(0);
    let mut on_arc = vec![false; n];
    for arc in circular_runs_from(&flat, ROUGH * cx.tolerance, Some((longest + 1) % n)) {
        for k in arc.first..=arc.last {
            on_arc[(arc.cut + k) % n] = true;
        }
    }
    if run.closed {
        on_arc.iter().all(|&on| on)
    } else {
        (0..n).all(|k| on_arc[k] || (k == 0 && on_arc[1]) || (k + 1 == n && on_arc[n - 2]))
    }
}

/// What came of looking at one piece of what a march found.
enum Piece {
    Wall(Box<Found>),
    /// Units whose corners are not on the curve made through the corners of the piece, and the
    /// corners that it misses by little: the nodes to make it through next time.
    Off(Vec<u32>, Vec<u32>),
    /// Not a wall.
    No,
}

/// Marches from the corners of `run`, on the boundary of the flat face `cap`, over the units
/// whose corners are on the outline, and makes the walls they are of: every piece of what it
/// found that is joined is one (a wall of a part with flat sides and cylinders in the outline
/// is several pieces of one curve, and each is a face).
fn march(units: &Units, cap: u32, run: &Run, taken: &[bool]) -> Vec<Found> {
    let cx = units.cx;
    let tolerance = cx.tolerance;
    let planar = units.planar;
    let Some(axis) = axis_of(cx.regions.planes[cap as usize].normal) else {
        return Vec::new();
    };
    let origin = cx.positions[run.corners[0] as usize];
    let flat = |p: [f64; 3]| -> [f64; 3] {
        let lift = dot(sub(p, origin), axis);
        std::array::from_fn(|i| p[i] - lift * axis[i])
    };
    let flat_corner = |v: u32| flat(cx.positions[v as usize]);

    // The outline as far as the edge says (where it turns by a lot is where runs end).
    let mut points: Vec<[f64; 3]> = run.corners.iter().map(|&v| flat_corner(v)).collect();
    if run.closed {
        points.push(points[0]);
    }
    if points
        .windows(2)
        .any(|w| norm(sub(w[1], w[0])) <= MIN_HEIGHT * tolerance)
        || on_a_circle(&points, axis, origin, tolerance)
    {
        return Vec::new();
    }
    let Some(seed) = BSpline::interpolate(&points) else {
        return Vec::new();
    };

    // The units whose corners are on the curve, and where on it each corner is (looked for
    // once). The curve is the edge's, which has few points and may be off by a good part of how
    // much the outline bends between them: a corner of the wall that is not at an edge's corner
    // may be that far from it. The wall's own curve, through every corner, decides after.
    let bend = (1..points.len() - 1)
        .map(|i| {
            let line = sub(points[i + 1], points[i - 1]);
            let length = norm(line);
            if length > 0.0 {
                norm(cross(sub(points[i], points[i - 1]), line)) / length
            } else {
                0.0
            }
        })
        .fold(0.0, f64::max);
    let limit = (ON_CURVE * tolerance).max(0.25 * bend);
    let seed_closed = run.closed;
    // The spacing of the corners of the edge (the median of the lengths of its edges).
    let edge_spacing = {
        let mut lengths: Vec<f64> = points.windows(2).map(|w| norm(sub(w[1], w[0]))).collect();
        lengths.sort_by(f64::total_cmp);
        lengths.get(lengths.len() / 2).copied().unwrap_or(0.0)
    };
    let mut place: Places = HashMap::new();
    let mut on_curve = |v: u32| -> Option<(f64, [f64; 3])> {
        *place.entry(v).or_insert_with(|| {
            let p = flat_corner(v);
            let (t, q) = seed.closest(p);
            (norm(sub(p, q)) <= limit).then_some((t, p))
        })
    };
    let mut members: Vec<u32> = Vec::new();
    let mut queued: HashSet<u32> = HashSet::new();
    let mut queue: VecDeque<u32> = VecDeque::new();
    for &u in &run.across {
        if !taken[u as usize] && queued.insert(u) {
            queue.push_back(u);
        }
    }
    while let Some(u) = queue.pop_front() {
        if dot(units.normal(u), axis).abs() > LEAN {
            continue; // a flat face across the axis, or something that leans too much
        }
        let (mut placed, mut count): (Vec<(f64, [f64; 3])>, usize) = (Vec::new(), 0);
        units.corners(u, |v| {
            count += 1;
            if let Some(at) = on_curve(v) {
                placed.push(at);
            }
        });
        if placed.len() != count {
            continue;
        }
        // A flat face from one stretch of the curve to another is no part of the wall where the
        // curve bends in between (the straight side of a part whose other side is a curve has
        // its corners on the curve and all of the curve between them off its plane): the curve
        // between the ends of its widest chord is no farther from the chord than a chord of a
        // wall is, the sag of an arc of a few degrees.
        let far = |from: &(f64, [f64; 3])| {
            *placed
                .iter()
                .max_by(|a, b| norm(sub(a.1, from.1)).total_cmp(&norm(sub(b.1, from.1))))
                .unwrap_or(from)
        };
        let b = far(&placed[0]);
        let a = far(&b);
        let length = norm(sub(b.1, a.1));
        if length > 0.0 {
            let mut dt = b.0 - a.0;
            if seed_closed && dt.abs() > 0.5 {
                dt -= dt.signum();
            }
            let line = sub(b.1, a.1);
            let sag = (1..8)
                .map(|k| {
                    let t = a.0 + dt * f64::from(k) / 8.0;
                    let t = if seed_closed { t.rem_euclid(1.0) } else { t };
                    norm(cross(sub(seed.point(t), a.1), line)) / length
                })
                .fold(0.0, f64::max);
            // A flat face across a bend has a chord that is a good part of the way round it; the
            // chord of a facet is bent by no more than the edges of the outline are (`bend`), and
            // that of a triangle in a mesh that cuts its wall in big ones may be a good deal more.
            let share = if units.is_region(u) {
                WALL_CHORD_SAG
            } else {
                LOOSE_CHORD_SAG
            };
            if sag > limit.max(bend).max(share * length) {
                continue;
            }
        }
        members.push(u);
        units.each_triangle(u, |t| {
            for side in 0..3 {
                let e = cx.topology.sides[t as usize][side].0 as usize;
                let [a, b] = cx.topology.edge_triangles[e];
                let y = units.of(if a == t { b } else { a });
                if !taken[y as usize] && queued.insert(y) {
                    queue.push_back(y);
                }
            }
        });
    }

    // The wall that a piece of what was found is.
    let wall_of = |piece: &[u32], nodes: &HashSet<u32>| -> Piece {
        // Its corners along the curve, one every so often: a corner a hair from the one before is
        // left out (the curve through points that close would wobble by the noise of the numbers
        // times how much closer they are than the rest).
        let mut seen: HashSet<u32> = HashSet::new();
        let mut stations: Vec<(f64, [f64; 3], u32)> = Vec::new();
        for &u in piece {
            units.corners(u, |v| {
                if seen.insert(v)
                    && let Some((t, p)) = place.get(&v).copied().flatten()
                {
                    stations.push((t, p, v));
                }
            });
        }
        stations.sort_by(|a, b| a.0.total_cmp(&b.0));
        let step = |a: [f64; 3], b: [f64; 3]| norm(sub(b, a));
        let mut spacing: Vec<f64> = stations.windows(2).map(|w| step(w[0].1, w[1].1)).collect();
        spacing.sort_by(f64::total_cmp);
        let median = spacing.get(spacing.len() / 2).copied().unwrap_or(0.0);
        // A wall meshed with nodes at heights of their own has a corner every few hundredths of
        // the spacing of the nodes of the edge: the curve is made through no more of them than
        // the edge has, which are as many as it needs.
        let gap = (8.0 * tolerance).max(0.1 * median.max(edge_spacing));
        let mut through: Vec<[f64; 3]> = Vec::new();
        for &(_, p, v) in &stations {
            let apart = through.last().map(|&q| step(q, p));
            if apart.is_none_or(|a| a >= gap || (a > STRICT * tolerance && nodes.contains(&v))) {
                through.push(p);
            }
        }
        // All round, or from one end to the other: all round only if the loop is closed and the
        // piece has a unit across every edge of it (a wall that a cylinder or a flat side
        // interrupts has not).
        let n = through.len();
        if n < MIN_FACETS {
            return Piece::No;
        }
        let across = |k: usize| step(through[k % n], through[(k + 1) % n]);
        let widest = (0..n)
            .max_by(|&a, &b| across(a).total_cmp(&across(b)))
            .unwrap_or(0);
        let group: HashSet<u32> = piece.iter().copied().collect();
        let closed = run.closed && run.across.iter().all(|u| group.contains(u));
        if closed {
            if step(through[n - 1], through[0]) < gap {
                through.pop();
            }
            through.push(through[0]);
        } else if run.closed {
            through.rotate_left(widest + 1);
        }
        let Some(dense) = BSpline::interpolate(&through) else {
            return Piece::No;
        };
        // It bulges nowhere: between two of its points it is as far from their chord as a curve
        // that turns as little as the chords either side of it would be, and not farther (the
        // curve through a long straight edge and many short ones of a curve overshoots the
        // line: that wall is a plane, not a free-form wall).
        let m = through.len();
        let mut at_point = vec![0.0];
        for w in through.windows(2) {
            at_point.push(at_point[at_point.len() - 1] + step(w[0], w[1]));
        }
        let total = at_point[m - 1];
        let turn_at = |before: [f64; 3], from: [f64; 3], after: [f64; 3]| -> f64 {
            let (d1, d2) = (sub(from, before), sub(after, from));
            let (l1, l2) = (norm(d1), norm(d2));
            if l1 > 0.0 && l2 > 0.0 {
                (dot(d1, d2) / (l1 * l2)).clamp(-1.0, 1.0).acos()
            } else {
                0.0
            }
        };
        let mut sag = vec![0.0; m];
        for k in 0..m - 1 {
            let (a, b) = (through[k], through[k + 1]);
            let length = step(a, b);
            let (turn_a, turn_b) = if closed {
                (
                    turn_at(through[(k + m - 2) % (m - 1)], a, b),
                    turn_at(a, b, through[(k + 2) % (m - 1)]),
                )
            } else {
                (
                    if k > 0 {
                        turn_at(through[k - 1], a, b)
                    } else {
                        0.0
                    },
                    if k + 2 < m {
                        turn_at(a, b, through[k + 2])
                    } else {
                        0.0
                    },
                )
            };
            let middle = dense.point((at_point[k] + at_point[k + 1]) / 2.0 / total);
            let mid_chord: [f64; 3] = std::array::from_fn(|i| (a[i] + b[i]) / 2.0);
            // The sag of a circular arc that turns by `turn_a + turn_b` over its length (a
            // quarter of the sum of the two turns, times the length, over four) and the noise.
            let allowed = length * (turn_a + turn_b) / 4.0 + 16.0 * tolerance;
            sag[k] = allowed;
            if norm(sub(middle, mid_chord)) > allowed {
                return Piece::No;
            }
        }
        let Some(profile) = BSpline::thinned(
            &through,
            &|p| norm(sub(p, dense.closest(p).1)),
            tolerance / 4.0,
            [None; 2],
        ) else {
            return Piece::No;
        };

        // Every corner must be on it: what is not belongs to something else. A corner that the
        // curve misses by less than `ON_CURVE` (the cubic's own error between the corners it passes
        // through, which even the curve of the march may have as well) is on the wall, and a node.
        let mut off: HashMap<u32, f64> = HashMap::new();
        let mut leaves: Vec<u32> = Vec::new();
        for &u in piece {
            let mut ok = true;
            units.corners(u, |v| {
                let miss = *off.entry(v).or_insert_with(|| {
                    let p = flat_corner(v);
                    norm(sub(p, profile.closest(p).1))
                });
                ok &= miss <= STRICT * tolerance;
            });
            if !ok {
                leaves.push(u);
            }
        }
        if !leaves.is_empty() {
            let near: Vec<u32> = off
                .iter()
                .filter(|&(v, &miss)| {
                    miss > STRICT * tolerance && miss <= ON_CURVE * tolerance && !nodes.contains(v)
                })
                .map(|(&v, _)| v)
                .collect();
            let smooth = near.iter().all(|&v| {
                let p = flat_corner(v);
                let k = (0..m)
                    .min_by(|&i, &j| step(through[i], p).total_cmp(&step(through[j], p)))
                    .unwrap_or(0);
                off[&v] <= CUBIC_ERROR * sag[k].max(sag[k.saturating_sub(1)])
            });
            return Piece::Off(leaves, if smooth { near } else { Vec::new() });
        }

        // Where it ends: two heights, whatever the curves there are like.
        let tris: Vec<u32> = piece
            .iter()
            .flat_map(|&u| {
                let mut tris = Vec::new();
                units.each_triangle(u, |t| tris.push(t));
                tris
            })
            .collect();
        let Some(ends) = boundary(
            cx,
            &tris,
            &|t| group.contains(&units.of(t)),
            axis,
            origin,
            Edges::Outline,
            false,
        ) else {
            return Piece::No;
        };
        if ends.rings.len() != 2
            || ends.rings[1].height - ends.rings[0].height <= MIN_HEIGHT * tolerance
        {
            return Piece::No;
        }
        let lowest = ends.rings[0].height;
        let lift: [f64; 3] = axis.map(|a| a * lowest);
        let mut surface = Curved::Extrusion(Extrusion {
            origin: std::array::from_fn(|i| origin[i] + lift[i]),
            axis,
            ref_dir: start_direction(axis),
            profile: Arc::new(profile.translated(lift)),
            concave: false,
        });

        // Which side the material is on, from the triangles: every one must agree with the
        // surface about where it faces.
        let mut outward = 0usize;
        for &u in piece {
            let (mut centroid, mut count) = ([0.0; 3], 0.0);
            units.corners(u, |v| {
                for (c, x) in centroid.iter_mut().zip(cx.positions[v as usize]) {
                    *c += x;
                }
                count += 1.0;
            });
            let Some(normal) = surface.gradient(centroid.map(|x| x / count)) else {
                return Piece::No;
            };
            let side = dot(units.normal(u), normal);
            if side.abs() < 0.9 {
                return Piece::No;
            }
            outward += usize::from(side > 0.0);
        }
        if outward != 0 && outward != piece.len() {
            return Piece::No;
        }
        surface.set_concave(outward == 0);

        // A flat face along a line of the wall is no reason to refuse it; what else is across
        // has to be found as well.
        let region_of = &cx.regions.region_of;
        let sides: Vec<u32> = ends
            .sides
            .into_iter()
            .filter(|&(t, _)| {
                let flat = (region_of[t as usize] as usize) < planar as usize;
                let parallel = dot(cx.normal_of(t), axis).abs() <= PLANE_ANGLE.sin();
                !(flat && parallel)
            })
            .map(|(t, _)| t)
            .collect();
        let rings = ends
            .rings
            .into_iter()
            .map(|r| Ring {
                height: r.height - lowest,
                ..r
            })
            .collect();
        let (regions, triangles): (Vec<u32>, Vec<u32>) =
            piece.iter().partition(|&&m| units.is_region(m));
        Piece::Wall(Box::new(Found {
            members: regions,
            triangles: triangles.into_iter().map(|u| u - planar).collect(),
            surface,
            rings,
            sides,
            crossed: Vec::new(),
        }))
    };

    // The pieces that are joined, each a wall; what is not on its curve is left out and the rest
    // looked at again.
    loop {
        if members.len() < MIN_FACETS {
            return Vec::new();
        }
        let mut walls: Vec<Found> = Vec::new();
        let mut left: HashSet<u32> = HashSet::new();
        let mut done: HashSet<u32> = HashSet::new();
        for &first in &members {
            if done.contains(&first) {
                continue;
            }
            let piece = connected(units, &members, &[first]);
            done.extend(piece.iter().copied());
            if piece.len() < MIN_FACETS {
                continue;
            }
            // Made again through the corners that it missed by little, for as long as that leaves fewer
            // units off.
            let (mut nodes, mut fewest) = (HashSet::new(), usize::MAX);
            let wall = loop {
                match wall_of(&piece, &nodes) {
                    Piece::Off(units, near) if units.len() < fewest && !near.is_empty() => {
                        fewest = units.len();
                        nodes.extend(near);
                    }
                    other => break other,
                }
            };
            match wall {
                Piece::Wall(found) => walls.push(*found),
                Piece::Off(units, _) => left.extend(units),
                Piece::No => {}
            }
        }
        if left.is_empty() {
            return walls;
        }
        members.retain(|u| !left.contains(u));
    }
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
    use crate::testutil::{Tri, ellipse, holed_prism, polygon, prism, turned};
    use crate::topology::Topology;
    use std::f64::consts::FRAC_PI_2;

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

    /// A slot: two half circles of `radius`, each cut in `steps` facets, joined by two flats of
    /// length `flat` (a few facets long, so that no edge of the outline stands out as straight by
    /// its length), counter-clockwise. The outline is smooth all round.
    fn slot(radius: f64, flat: f64, steps: usize) -> Vec<[f32; 2]> {
        let mut profile = Vec::new();
        for (x, from) in [(flat / 2.0, -FRAC_PI_2), (-flat / 2.0, FRAC_PI_2)] {
            for k in 0..=steps {
                let angle = from + std::f64::consts::PI * k as f64 / steps as f64;
                profile.push([
                    (x + radius * angle.cos()) as f32,
                    (radius * angle.sin()) as f32,
                ]);
            }
        }
        profile
    }

    /// A plate 20 by 7 whose lower right corner is a quarter circle of radius 4 in 8 facets that
    /// goes on in a flat of 3 mm (a few facets long) up to a real corner: an open run of the eight
    /// chords of the arc and a straight one, between two long flats.
    fn paddle() -> Vec<[f32; 2]> {
        let mut profile = vec![[0.0, 0.0]];
        for k in 0..=8 {
            let angle = -FRAC_PI_2 + FRAC_PI_2 * f64::from(k) / 8.0;
            profile.push([
                (16.0 + 4.0 * angle.cos()) as f32,
                (4.0 + 4.0 * angle.sin()) as f32,
            ]);
        }
        profile.extend([[20.0, 7.0], [0.0, 7.0]]);
        profile
    }

    /// The surfaces that `shapes::find` makes of a prism of `profile`: their kinds and, for a
    /// cylinder, its radius.
    fn surfaces_of(profile: &[[f32; 2]]) -> Vec<(Kind, f64)> {
        let mut builder = MeshBuilder::new();
        for t in prism(profile, 0.0, 6.0) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = grow_planes(&mesh, &topology);
        crate::shapes::find(&mesh, &topology, &mut regions);
        regions
            .curved
            .iter()
            .map(|c| match c {
                Curved::Cylinder(cylinder) => (Kind::Cylinder, cylinder.radius),
                other => (other.kind(), 0.0),
            })
            .collect()
    }

    #[test]
    fn a_slot_with_short_flats_is_two_cylinders_not_one_spline() {
        // The flats are three facets long: not long enough to be cut off from the curve, so the
        // outline is one smooth closed chain, and a B-spline through it is neither what the
        // designer drew (two half circles and two lines) nor what a CAD system edits.
        let surfaces = surfaces_of(&slot(5.0, 3.0, 16));
        assert_eq!(surfaces.len(), 2, "{surfaces:?}");
        for (kind, radius) in surfaces {
            assert_eq!(kind, Kind::Cylinder);
            assert!((radius - 5.0).abs() < 1e-5, "{radius}");
        }
    }

    #[test]
    fn an_arc_with_a_short_flat_tangent_to_it_is_a_cylinder_and_a_plane_not_a_spline() {
        // An open run: the arc and its flat end at real corners, and a long flat on the other side.
        let surfaces = surfaces_of(&paddle());
        assert_eq!(surfaces.len(), 1, "{surfaces:?}");
        assert_eq!(surfaces[0].0, Kind::Cylinder);
        assert!((surfaces[0].1 - 4.0).abs() < 1e-5, "{}", surfaces[0].1);
    }

    #[test]
    fn arcs_and_flats_wait_for_the_cylinders_and_are_a_wall_if_they_take_nothing() {
        let mut builder = MeshBuilder::new();
        for t in prism(&paddle(), 0.0, 6.0) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let regions = grow_planes(&mesh, &topology);
        let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
        let cx = crate::cylinder::build_context(
            &mesh,
            &topology,
            &positions,
            &regions,
            regions.tolerance,
        );
        let units = regions.planes.len() + mesh.triangles.len();
        // Nothing is marched over yet: the run is set aside.
        let mut taken = vec![false; units];
        let (found, deferred) = outline_walls(&cx, &mut taken);
        // One for each of the two caps, which both have the outline.
        assert!(found.is_empty() && deferred.len() == 2, "{}", found.len());
        // If nobody takes its facets (an exporter whose arcs are no flat facets) it is a wall...
        let late = late_outline_walls(&cx, &mut taken, deferred);
        assert_eq!(late.len(), 1);
        assert_eq!(late[0].surface.kind(), Kind::Extrusion);
        // ...and if the cylinders have taken them, nothing is left for it.
        let mut taken = vec![false; units];
        let (_, deferred) = outline_walls(&cx, &mut taken);
        for group in crate::cylinder::candidates(&cx, mesh.vertices.len()) {
            for &m in &group.members {
                taken[m as usize] = true;
            }
        }
        assert!(late_outline_walls(&cx, &mut taken, deferred).is_empty());
    }

    /// The wall found over the outline of an oval of 10 by 4 in 96 facets of equal steps of the
    /// angle, centred `x` from the origin, whose two facets beside the tip at its right are 0.017
    /// mm wide (an exporter puts short edges next to the vertex where a closed curve starts); with
    /// `flat` the tip itself is moved onto the line between those two corners. Its facets are
    /// returned with the wall and whether the wall is a closed curve.
    fn oval_with_a_short_tip(x: f64, flat: bool) -> (usize, bool) {
        let tau = std::f64::consts::TAU;
        let mut angles: Vec<f64> = (0..96).map(|k| tau * k as f64 / 96.0).collect();
        angles[1] = 0.0085;
        angles[95] = tau - 0.0085;
        let mut oval: Vec<[f32; 2]> = angles
            .iter()
            .map(|t| [(x + 5.0 * t.cos()) as f32, (2.0 * t.sin()) as f32])
            .collect();
        if flat {
            oval[0][0] = oval[1][0];
            oval[0][1] = 0.0;
        }
        let mut builder = MeshBuilder::new();
        for t in prism(&oval, 0.0, 6.0) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let regions = grow_planes(&mesh, &topology);
        let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
        let cx = crate::cylinder::build_context(
            &mesh,
            &topology,
            &positions,
            &regions,
            regions.tolerance,
        );
        let mut taken = vec![false; regions.planes.len() + mesh.triangles.len()];
        let (found, deferred) = outline_walls(&cx, &mut taken);
        assert!(deferred.is_empty());
        assert_eq!(found.len(), 1, "x = {x}: {}", found.len());
        assert_eq!(found[0].surface.kind(), Kind::Extrusion);
        let Curved::Extrusion(wall) = &found[0].surface else {
            unreachable!()
        };
        (found[0].members.len(), wall.profile.is_closed())
    }

    #[test]
    fn the_tip_of_a_small_oval_is_part_of_its_wall_where_the_numbers_are_coarse() {
        // The middle corner of the tip is 1.8e-4 mm off the line of its neighbours: at the origin
        // that is a bend, at 300 mm from it (a tolerance of 1.2e-4) it is a line to the noise of
        // the numbers, but the curve bends there as it does either side, and the wall must not end.
        for x in [0.0, 300.0, 600.0] {
            // Every facet, the two at the tip too, in a closed curve.
            assert_eq!(oval_with_a_short_tip(x, false), (96, true), "x = {x}");
        }
    }

    #[test]
    fn a_flat_that_is_no_bend_at_all_in_a_smooth_outline_stays_a_flat() {
        // The same tip with its middle corner on the line of its neighbours: nothing bends there,
        // the two facets are one plane, and the wall is the other 94, an open curve.
        for x in [0.0, 300.0] {
            assert_eq!(oval_with_a_short_tip(x, true), (94, false), "x = {x}");
        }
    }

    /// How many free-form walls `outline_walls` finds over a plate made of these triangles.
    fn outline_walls_over(triangles: &[Tri]) -> usize {
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let regions = grow_planes(&mesh, &topology);
        let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
        let cx = crate::cylinder::build_context(
            &mesh,
            &topology,
            &positions,
            &regions,
            regions.tolerance,
        );
        let mut taken = vec![false; regions.planes.len() + mesh.triangles.len()];
        outline_walls(&cx, &mut taken).0.len()
    }

    /// A plate whose outline is the squircle `|x/14|^4 + |y/10|^4 = 1` times `scale`, with rows of
    /// nodes at heights of their own shifted by a few hundredths of a step against each other, as
    /// the nodes of a B-spline wall are in the meshes of OpenCASCADE: some corners lie closer to
    /// another than the gap that the curve is made through, so they are left out of it.
    fn squircle_plate(steps: usize, scale: f64) -> Vec<Tri> {
        let squircle = |t: f64| {
            let (c, s) = (t.cos(), t.sin());
            [
                14.0 * scale * c.signum() * c.abs().sqrt(),
                10.0 * scale * s.signum() * s.abs().sqrt(),
            ]
        };
        let heights = [0.0, 1.3, 2.9, 4.4, 6.0].map(|h| h * scale);
        let phase = |row: usize| [0.0, 0.05, 0.08, 0.03][row % 4];
        crate::testutil::staggered_ring_phased(&squircle, None, steps, &heights, &phase)
    }

    #[test]
    fn a_corner_that_is_a_kink_of_the_outline_is_left_out_of_the_wall_and_is_no_node_of_it() {
        // A polygon of 18 or 24 sides on an ellipse of 0.4 by 0.25, 40 up from the origin so that the
        // tolerance is that of a part of that size: every corner turns by 15 to 20 degrees between
        // chords a tenth of a millimetre long, and the nodes of the middle rows are a few hundredths
        // of a chord from them. The curve through the corners misses those nodes by a good share of the
        // sag of its chords (a kink), not by the small error of a cubic: they must not become nodes, which
        // would take the whole outline for one smooth wall and lose it (nothing is found), where leaving
        // them out finds the walls between the corners.
        for sides in [18usize, 24] {
            for shift in [0.01, 0.04] {
                let corners: Vec<[f64; 2]> = (0..sides)
                    .map(|k| {
                        let a = std::f64::consts::TAU * k as f64 / sides as f64;
                        [0.4 * a.cos(), 0.25 * a.sin()]
                    })
                    .collect();
                let polygon = |t: f64| {
                    let x = (t / std::f64::consts::TAU).rem_euclid(1.0) * sides as f64;
                    let (i, f) = (x.floor() as usize % sides, x.fract());
                    let (p, q) = (corners[i], corners[(i + 1) % sides]);
                    [p[0] + f * (q[0] - p[0]), p[1] + f * (q[1] - p[1])]
                };
                let heights = [40.0, 40.1, 40.2, 40.3];
                let plate = crate::testutil::staggered_ring_phased(
                    &polygon,
                    None,
                    sides,
                    &heights,
                    &|_| shift,
                );
                assert!(
                    outline_walls_over(&plate) > 0,
                    "{sides} sides, nodes shifted by {shift} of a step"
                );
            }
        }
    }

    #[test]
    fn corners_that_the_curve_through_the_others_misses_by_a_few_tolerances_are_nodes_of_it() {
        // The cubic through the corners a gap apart is off the ones in between by up to a dozen
        // tolerances where the outline bends fast: those corners are on the wall, and a wall is
        // not refused (nor its units taken out, leaving holes) for the error of its own curve.
        for scale in [0.1, 1.0, 10.0] {
            for steps in [40, 56, 72] {
                let plate = squircle_plate(steps, scale);
                let shift = [4.0 * scale, -3.0 * scale, 2.0 * scale];
                let moved = turned(&plate, [0.3, -0.5, 0.9], shift);
                for (label, triangles) in [("as made", plate), ("turned", moved)] {
                    assert_eq!(
                        outline_walls_over(&triangles),
                        1,
                        "x{scale}, {steps} nodes, {label}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_corner_far_from_the_curve_is_not_made_a_node_of_it() {
        // One node of the wall pushed out by a hundredth of a millimetre (thousands of
        // tolerances): another surface, which the wall does not take with it.
        let mut plate = squircle_plate(56, 1.0);
        let bump = plate
            .iter()
            .flatten()
            .find(|v| v[2] > 1.0 && v[2] < 5.0)
            .copied()
            .unwrap();
        for corner in plate.iter_mut().flatten().filter(|v| **v == bump) {
            corner[0] += 0.01 * corner[0].signum();
        }
        assert_eq!(outline_walls_over(&plate), 0);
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
