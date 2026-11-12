//! Bands: cones, tori and spheres that run round a circle already known.
//!
//! A chamfer, a rounded edge or a dome is a ring of facets between two circles
//! that lie in planes perpendicular to one axis. Such a ring is found by
//! *marching* from a circle that is already known, the edge of a flat face or the
//! end of a cylinder: the circle gives the axis, and every corner of the facets
//! across it is described by two numbers, its height along the axis and its
//! distance from it. In those two numbers the surface is a curve, the *profile*:
//! a straight line is a cone, a circle that does not touch the axis a torus, and
//! a circle centred on the axis a sphere. The march adds facets while their corners
//! stay on one such curve, so the profile is found from the corners, which lie on
//! the true surface, and the numbers of the surface are exact to the precision of
//! the stored coordinates.
//!
//! The facets of a torus are coplanar in pairs and so already flat regions; those
//! of a cone or a sphere are single triangles that belong to no region. The march
//! works on *units*, which are regions and loose triangles alike.
//!
//! A band is kept only when what lies across each of its circles is a flat face
//! perpendicular to the axis or another curved surface that was found as well (see
//! `shapes.rs`): a circle is the edge of exactly two faces.
//!
//! What is not found: a band that is only part of a ring (a rounded corner of a
//! plate), and a ring whose axis is not that of the circle it starts from.

use std::collections::{HashMap, VecDeque};

use crate::curved::{Cone, Curved, Sphere, Torus};
use crate::cylinder::{
    Context, Edges, Found, PLANE_ANGLE, ROUGH, STRICT, axis_of, boundary, design, fit_circle,
    frame_of, start_direction,
};
use crate::planar::FREE;
use crate::validate::{dot, norm, sub};

/// A ring of facets has at least this many units.
const MIN_UNITS: usize = 8;
/// A circle of the boundary of a flat face has at least this many corners to start
/// a band from (fewer is a polygon, which is as likely a design).
const MIN_LOOP: usize = 8;
/// A band has corners at least this many different angles round its axis (a column
/// of facets has two), and two angles are different if they are this far apart.
const MIN_COLUMNS: usize = 3;
const MIN_COLUMN_GAP: f64 = 2e-3;
/// Up to this many points the profile is fitted again at every unit.
const FIT_EVERY_UNIT: usize = 12;
/// A circle for a profile needs this many distinct points: three to define it and
/// two to prove it.
const MIN_CIRCLE_POINTS: usize = 5;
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
struct Units<'a> {
    cx: &'a Context<'a>,
    planar: u32,
}

impl Units<'_> {
    fn of(&self, t: u32) -> u32 {
        let r = self.cx.regions.region_of[t as usize];
        if r == FREE || r >= self.planar {
            self.planar + t
        } else {
            r
        }
    }

    fn is_region(&self, u: u32) -> bool {
        u < self.planar
    }

    /// Calls `action` with every triangle of the unit.
    fn each_triangle(&self, u: u32, mut action: impl FnMut(u32)) {
        if self.is_region(u) {
            self.cx.tris_of(u).iter().for_each(|&t| action(t));
        } else {
            action(u - self.planar);
        }
    }

    /// Calls `action` with every corner of the unit.
    fn corners(&self, u: u32, mut action: impl FnMut(u32)) {
        if self.is_region(u) {
            self.cx.verts_of(u).iter().for_each(|&v| action(v));
        } else {
            self.cx.triangles[(u - self.planar) as usize]
                .iter()
                .for_each(|&v| action(v));
        }
    }

    fn normal(&self, u: u32) -> [f64; 3] {
        if self.is_region(u) {
            self.cx.regions.planes[u as usize].normal
        } else {
            self.cx.triangle_normal(u - self.planar)
        }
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
    while let Some(seed) = queue.pop_front() {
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

/// The closed boundaries of the flat region `r` that are circles.
fn circle_seeds(units: &Units, r: u32, taken: &[bool]) -> Vec<Seed> {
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
    let plane = cx.regions.planes[r as usize];
    let (u, v) = frame_of(plane.normal);
    let mut used = vec![false; edges.len()];
    let mut seeds = Vec::new();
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
        if !closed || corners.len() < MIN_LOOP {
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
        let Some((cx0, cy0, radius)) = fit_circle(&flat) else {
            continue;
        };
        let worst = flat
            .iter()
            .map(|q| (((q[0] - cx0).powi(2) + (q[1] - cy0).powi(2)).sqrt() - radius).abs())
            .fold(0.0, f64::max);
        if worst > ROUGH * cx.tolerance || radius <= 4.0 * cx.tolerance {
            continue;
        }
        across.sort_unstable();
        across.dedup();
        across.retain(|&a| a != r && !taken[a as usize]);
        seeds.push(Seed {
            axis: plane.normal,
            origin: std::array::from_fn(|i| mean[i] + u[i] * cx0 + v[i] * cy0),
            rho: radius,
            starts: across,
        });
    }
    seeds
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
fn march(
    units: &Units,
    seed: &Seed,
    taken: &[bool],
    walk: &mut Walk,
    explored: &mut [bool],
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
    let cell = 2.0 * tolerance;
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
            let near = |p: &[f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) <= cell;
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
                    let fitted = fit_profile(&trial, limit);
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
                if let Some(better) = fit_profile(&points, limit) {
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
    if members.len() < MIN_UNITS {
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
    let profile = fit_profile(&points, limit)?;
    // The axis of a torus or a sphere may point either way: take the canonical one.
    let a = axis_of(seed.axis).unwrap_or(seed.axis);
    let flip = if dot(a, seed.axis) < 0.0 { -1.0 } else { 1.0 };
    let u = start_direction(a);

    // The surface that the profile is.
    let mut surface = match profile {
        Profile::Circle { centre, radius } => {
            if points.len() < MIN_CIRCLE_POINTS {
                return None;
            }
            let at: [f64; 3] = std::array::from_fn(|i| seed.origin[i] + flip * centre[1] * a[i]);
            if centre[0].abs() <= limit {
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
            // Distance from the axis against height: a cone if it is slanted.
            let (d_rho, d_h) = (dir[0], dir[1]);
            let angle = d_rho.abs().atan2(d_h.abs());
            if !(MIN_HALF_ANGLE..=MAX_HALF_ANGLE).contains(&angle) {
                return None;
            }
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
    };

    // Every corner of every unit must be on it, and the facets must agree about
    // which side of it they face.
    let mut outward = 0usize;
    for &m in &members {
        let mut centroid = [0.0; 3];
        let mut count = 0.0;
        let mut off = false;
        units.corners(m, |v| {
            let p = cx.positions[v as usize];
            off |= surface.distance(p).abs() > STRICT * tolerance;
            for (c, x) in centroid.iter_mut().zip(p) {
                *c += x;
            }
            count += 1.0;
        });
        if off {
            return None;
        }
        let centroid = centroid.map(|x| x / count);
        let normal = surface.gradient(centroid)?;
        let side = dot(units.normal(m), normal);
        if side.abs() < 0.5 {
            return None;
        }
        outward += usize::from(side > 0.0);
    }
    if outward != 0 && outward != members.len() {
        return None;
    }
    surface.set_concave(outward == 0);

    // Where it ends: rings, never a loose edge.
    let mut tris: Vec<u32> = Vec::new();
    for &m in &members {
        units.each_triangle(m, |t| tris.push(t));
    }
    // A cone or a torus ends in rings and, if it is part of a ring, along its profile; a
    // sphere may be bounded by arcs that have no common axis.
    let sphere = matches!(surface, Curved::Sphere(_));
    let ends = boundary(
        cx,
        &tris,
        &|t| walk.in_group[units.of(t) as usize],
        surface.axis(),
        surface.origin(),
        if sphere { Edges::Free } else { Edges::Band },
    )?;
    let rings = ends.rings;
    if !sphere && (rings.is_empty() || rings.len() > 2) {
        return None;
    }
    // A flat face tangent to a cone along a straight line of it (the chamfer along the
    // edge of a plate whose corner is a quarter of a cone) is no reason to refuse it.
    let planar = cx.regions.planes.len();
    let sides: Vec<u32> = ends
        .sides
        .into_iter()
        .filter(|&(t, middle)| {
            let flat = (cx.regions.region_of[t as usize] as usize) < planar;
            let tangent = matches!(surface, Curved::Cone(_))
                && surface
                    .gradient(middle)
                    .is_some_and(|g| dot(g, cx.normal_of(t)).abs() >= PLANE_ANGLE.cos());
            !(flat && tangent)
        })
        .map(|(t, _)| t)
        .collect();
    let (regions, triangles): (Vec<u32>, Vec<u32>) =
        members.iter().partition(|&&m| units.is_region(m));
    // The numbers of a patch are less sure than those of a whole ring.
    let surface = round_off(surface, tolerance, sphere || !sides.is_empty());
    Some(Found {
        members: regions,
        triangles: triangles.into_iter().map(|u| u - units.planar).collect(),
        surface,
        rings,
        sides,
    })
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
    use crate::testutil::{Tri, arc, revolution, rounded_box, slab_with_top_edge, uv_sphere};
    use crate::topology::Topology;
    use std::f64::consts::FRAC_PI_2;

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

    fn of_kind(regions: &Regions, kind: Kind) -> Vec<Curved> {
        regions
            .curved
            .iter()
            .copied()
            .filter(|c| c.kind() == kind)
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
    fn a_ring_that_is_no_surface_leaves_everything_flat() {
        // The chamfer ring wobbles: its corners are on no cone, so the cylinder it
        // ends against has nothing to end against either.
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
        assert!(regions_of(&triangles).curved.is_empty());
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
}
