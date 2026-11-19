// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Regularisation: faces that the numbers cannot tell apart are made to agree.
//!
//! Every plane and every curved surface is fitted on its own, so the faces of a
//! part that a CAD system made parallel, perpendicular or coaxial come out a few
//! parts in 10^7 off, whichever way the part lies (the coordinates of an STL are
//! `f32` and carry that much noise). This module gives them back what the design
//! had:
//!
//! * the normals of parallel planes become one direction, and the axes of
//!   cylinders, cones and tori that are parallel to a plane's normal or to each
//!   other take that same direction;
//! * a direction that is perpendicular to the heaviest ones is made exactly so (a
//!   hole's axis perpendicular to a wall, one plane square to another);
//! * the axes of surfaces that are parallel and on one line become one line;
//! * cylinders, fillets and spheres whose radii are the same number become equal.
//!
//! **A change is made only if the data cannot tell the difference.** After each
//! one every corner of the face must still be within the tolerance of the mesh of
//! its surface (the distance that made it flat or round in the first place), or
//! what the surface already was if that is more: a plane is only called parallel to
//! another when the corners of both would still lie on the planes to the noise of
//! the numbers. A face that does not agree keeps what it was fitted to; a real draft
//! of a degree is nowhere near. Nothing is aligned to anything by angle alone.
//!
//! The directions are taken heaviest first (by area, since a large face has the best
//! normal) and each is made to agree with what is already settled: the first with
//! the axes of the coordinate system, then with the directions the heavier faces
//! decided on. A direction that is parallel to one of them takes it; otherwise it
//! is made perpendicular to those it is perpendicular to (Gram-Schmidt, over directions
//! that are perpendicular to one another), and is itself settled for the lighter ones.

use std::collections::HashMap;

use crate::Mesh;
use crate::curved::{Curved, Kind};
use crate::cylinder::{axis_of, design, frame_of};
use crate::planar::{FREE, Plane, Regions, snap_value};
use crate::validate::{cross, dot, norm, sub};

/// A direction is never turned by more than this (radians), whatever the size of
/// the face: that is about as far as the other parts of the converter look for
/// planes and axes that belong together.
const MAX_ANGLE: f64 = 5e-3;
/// How many of the heaviest directions are looked at for perpendicular ones.
const FRAME: usize = 32;
/// Two settled directions are perpendicular to one another when their dot product
/// is below this.
const ORTHOGONAL: f64 = 1e-9;
/// A face may end up this far from its surface, in tolerances, if it was no closer:
/// the distance that decided it was flat or round to begin with. The noise of the
/// numbers is a fraction of it (a vertex is off by a half unit of the last digit of
/// its largest coordinate, and the tolerance is eight of them), but a surface fitted
/// through a few corners is only as good as they are, and rounding a radius to a
/// decimal uses some of the margin.
const BUDGET: f64 = 1.0;
/// ...and this much more than the distance it was at.
const SLACK: f64 = 1.05;
/// The origin of a surface is rounded to a decimal that close, in tolerances.
const ROUND: f64 = 1.0 / 8.0;

/// What aligning did, for the tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct Aligned {
    /// Planes whose normal changed.
    pub planes: usize,
    /// Curved surfaces whose axis changed.
    pub axes: usize,
    /// Surfaces moved onto the axis line of a heavier one.
    pub lines: usize,
    /// Surfaces given the radius of a heavier one.
    pub radii: usize,
}

/// The corners of every region, without repeats, and where its area is.
struct Gathered {
    /// `ids[start[r]..start[r + 1]]` are the corners of region `r`.
    start: Vec<usize>,
    ids: Vec<u32>,
    /// Area of the triangles of every region.
    area: Vec<f64>,
    /// The centre of that area.
    centre: Vec<[f64; 3]>,
}

impl Gathered {
    fn new(mesh: &Mesh, positions: &[[f64; 3]], regions: &Regions) -> Self {
        let count = regions.count();
        let mut first = vec![0usize; count + 1];
        for &r in &regions.region_of {
            if r != FREE {
                first[r as usize + 1] += 1;
            }
        }
        for r in 0..count {
            first[r + 1] += first[r];
        }
        let mut cursor = first.clone();
        let mut order = vec![0u32; first[count]];
        for (t, &r) in regions.region_of.iter().enumerate() {
            if r != FREE {
                order[cursor[r as usize]] = t as u32;
                cursor[r as usize] += 1;
            }
        }

        let mut start = vec![0usize; count + 1];
        let mut ids: Vec<u32> = Vec::new();
        let mut area = vec![0.0; count];
        let mut centre = vec![[0.0; 3]; count];
        let mut seen = vec![u32::MAX; positions.len()];
        for r in 0..count {
            let mut sum = [0.0; 3];
            for &t in &order[first[r]..first[r + 1]] {
                let corners = mesh.triangles[t as usize];
                let [a, b, c] = corners.map(|v| positions[v as usize]);
                let twice = norm(cross(sub(b, a), sub(c, a)));
                area[r] += twice / 2.0;
                for i in 0..3 {
                    sum[i] += twice / 2.0 * (a[i] + b[i] + c[i]) / 3.0;
                }
                for v in corners {
                    if seen[v as usize] != r as u32 {
                        seen[v as usize] = r as u32;
                        ids.push(v);
                    }
                }
            }
            start[r + 1] = ids.len();
            if area[r] > 0.0 {
                centre[r] = sum.map(|x| x / area[r]);
            }
        }
        Gathered {
            start,
            ids,
            area,
            centre,
        }
    }

    fn is_live(&self, region: usize) -> bool {
        self.start[region + 1] > self.start[region]
    }

    fn corners<'a>(
        &'a self,
        positions: &'a [[f64; 3]],
        region: usize,
    ) -> impl Iterator<Item = [f64; 3]> + 'a {
        self.ids[self.start[region]..self.start[region + 1]]
            .iter()
            .map(|&v| positions[v as usize])
    }
}

/// One plane or axis to settle.
struct Item {
    region: usize,
    /// Area of the face: the bigger, the better its direction is known.
    weight: f64,
    /// Its direction as it is now: the normal of a plane, the axis of a surface,
    /// with the sign of the largest component positive.
    direction: [f64; 3],
    /// How far from its surface a corner may be at the end.
    limit: f64,
    /// The largest angle the direction may turn through, in radians.
    angle: f64,
}

/// The directions that have been settled, found by a hash of their cell.
struct Frame {
    directions: Vec<[f64; 3]>,
    cells: HashMap<[i32; 3], Vec<u32>>,
}

impl Frame {
    fn new() -> Self {
        let mut frame = Frame {
            directions: Vec::new(),
            cells: HashMap::new(),
        };
        for axis in 0..3 {
            let mut unit = [0.0; 3];
            unit[axis] = 1.0;
            frame.add(unit);
        }
        frame
    }

    fn cell(d: [f64; 3]) -> [i32; 3] {
        d.map(|x| (x / MAX_ANGLE).floor() as i32)
    }

    /// Settles a direction; the number of it is returned.
    fn add(&mut self, direction: [f64; 3]) -> usize {
        let index = self.directions.len();
        self.directions.push(direction);
        // Under the cell of the direction and of its opposite, so that a direction
        // is found whichever way it points.
        for d in [direction, direction.map(|x| -x)] {
            self.cells
                .entry(Self::cell(d))
                .or_default()
                .push(index as u32);
        }
        index
    }

    /// The settled directions within `angle` of being parallel to `d`, the
    /// nearest first.
    fn near(&self, d: [f64; 3], angle: f64) -> Vec<usize> {
        let [cx, cy, cz] = Self::cell(d);
        let mut found: Vec<(f64, usize)> = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(list) = self.cells.get(&[cx + dx, cy + dy, cz + dz]) else {
                        continue;
                    };
                    for &i in list {
                        let off = norm(cross(d, self.directions[i as usize]));
                        if off <= angle.sin() && dot(d, self.directions[i as usize]).abs() > 0.5 {
                            found.push((off, i as usize));
                        }
                    }
                }
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        found.dedup_by_key(|f| f.1);
        found.into_iter().map(|(_, i)| i).collect()
    }
}

/// The axes of surfaces that are on one line, found by where the line crosses a
/// plane perpendicular to it.
struct Lines {
    /// `(direction, u, v)` of every line.
    found: Vec<(usize, f64, f64)>,
    cells: HashMap<(usize, i64, i64), Vec<u32>>,
    cell: f64,
}

impl Lines {
    fn key(&self, direction: usize, u: f64, v: f64) -> (usize, i64, i64) {
        (
            direction,
            (u / self.cell).floor() as i64,
            (v / self.cell).floor() as i64,
        )
    }

    fn add(&mut self, direction: usize, u: f64, v: f64) {
        let key = self.key(direction, u, v);
        self.cells
            .entry(key)
            .or_default()
            .push(self.found.len() as u32);
        self.found.push((direction, u, v));
    }

    /// The lines of this direction within the cells round `(u, v)`.
    fn near(&self, direction: usize, u: f64, v: f64) -> Vec<(f64, f64)> {
        let (_, cu, cv) = self.key(direction, u, v);
        let mut lines = Vec::new();
        for du in -1..=1 {
            for dv in -1..=1 {
                if let Some(list) = self.cells.get(&(direction, cu + du, cv + dv)) {
                    lines.extend(list.iter().map(|&i| {
                        let (_, lu, lv) = self.found[i as usize];
                        (lu, lv)
                    }));
                }
            }
        }
        lines
    }
}

struct Work<'a> {
    positions: &'a [[f64; 3]],
    live: Gathered,
    planes: usize,
    tolerance: f64,
}

impl Work<'_> {
    fn deviation_of_plane(&self, region: usize, plane: &Plane) -> f64 {
        self.live
            .corners(self.positions, region)
            .map(|p| plane.distance(p).abs())
            .fold(0.0, f64::max)
    }

    fn deviation_of_surface(&self, region: usize, surface: &Curved) -> f64 {
        self.live
            .corners(self.positions, region)
            .map(|p| surface.distance(p).abs())
            .fold(0.0, f64::max)
    }

    /// Gives the face the direction `d` (an axis or a normal, either way it points)
    /// if its corners still lie on the surface to within the limit.
    fn adopt(&self, regions: &mut Regions, item: &Item, d: [f64; 3]) -> bool {
        let r = item.region;
        if r < self.planes {
            let plane = regions.planes[r];
            let sign = if dot(d, plane.normal) < 0.0 {
                -1.0
            } else {
                1.0
            };
            let normal = d.map(|x| if x == 0.0 { 0.0 } else { sign * x });
            let offset = dot(normal, self.live.centre[r]);
            for offset in [snap_value(offset), offset] {
                let candidate = Plane { normal, offset };
                if self.deviation_of_plane(r, &candidate) <= item.limit {
                    regions.planes[r] = candidate;
                    return true;
                }
            }
            false
        } else {
            let surface = regions.curved[r - self.planes].clone();
            let sign = if dot(d, surface.axis()) < 0.0 {
                -1.0
            } else {
                1.0
            };
            let axis = d.map(|x| if x == 0.0 { 0.0 } else { sign * x });
            let moved = surface.with_axis(axis, self.live.centre[r]);
            if self.deviation_of_surface(r, &moved) <= item.limit {
                regions.curved[r - self.planes] = moved;
                true
            } else {
                false
            }
        }
    }

    /// Puts the axis of a curved surface on a line that is already there, or makes
    /// it a line: a surface whose axis is parallel to that of a heavier one and
    /// within the limit of its line is moved onto it. The origin of an axis along a
    /// coordinate axis is rounded to the decimal the design had.
    fn settle_line(
        &self,
        regions: &mut Regions,
        item: &Item,
        direction: (usize, [f64; 3]),
        lines: &mut Lines,
        moved_onto: &mut usize,
    ) {
        let r = item.region;
        let surface = regions.curved[r - self.planes].clone();
        let (index, canonical) = direction;
        let (u, v) = frame_of(canonical);
        let origin = surface.origin();
        let (ou, ov) = (dot(origin, u), dot(origin, v));
        for (lu, lv) in lines.near(index, ou, ov) {
            let w: [f64; 3] = std::array::from_fn(|i| u[i] * (lu - ou) + v[i] * (lv - ov));
            if norm(w) > item.limit {
                continue;
            }
            let shifted = surface.placed(surface.axis(), std::array::from_fn(|i| origin[i] + w[i]));
            if self.deviation_of_surface(r, &shifted) <= item.limit {
                regions.curved[r - self.planes] = shifted;
                if norm(w) > 0.0 {
                    *moved_onto += 1;
                }
                return;
            }
        }
        // A line of its own: at the round numbers of the design if it lies along an axis.
        let mut surface = surface;
        if surface.axis().iter().filter(|&&x| x == 0.0).count() == 2 {
            let eps = ROUND * self.tolerance;
            let rounded: [f64; 3] = std::array::from_fn(|i| {
                if surface.axis()[i] == 0.0 {
                    design(origin[i], eps)
                } else {
                    origin[i]
                }
            });
            let candidate = surface.placed(surface.axis(), rounded);
            if self.deviation_of_surface(r, &candidate) <= item.limit {
                regions.curved[r - self.planes] = candidate.clone();
                surface = candidate;
            }
        }
        let origin = surface.origin();
        lines.add(index, dot(origin, u), dot(origin, v));
    }
}

/// The radius that makes two surfaces alike: a cylinder's, a fillet's (the tube of a
/// torus), a sphere's.
fn radius_of(surface: &Curved) -> Option<f64> {
    match surface {
        Curved::Cylinder(c) => Some(c.radius),
        Curved::Torus(t) => Some(t.minor),
        Curved::Sphere(s) => Some(s.radius),
        Curved::Cone(_) | Curved::Extrusion(_) => None,
    }
}

fn with_radius(surface: &Curved, radius: f64) -> Curved {
    let mut surface = surface.clone();
    match &mut surface {
        Curved::Cylinder(c) => c.radius = radius,
        Curved::Torus(t) => t.minor = radius,
        Curved::Sphere(s) => s.radius = radius,
        Curved::Cone(_) | Curved::Extrusion(_) => {}
    }
    surface
}

/// Makes the planes and curved surfaces of `regions` agree with each other where
/// the numbers allow it (see the module).
pub(crate) fn align(mesh: &Mesh, regions: &mut Regions) -> Aligned {
    let mut done = Aligned::default();
    let tolerance = regions.tolerance;
    if tolerance <= 0.0 || regions.count() == 0 {
        return done;
    }
    let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
    let work = Work {
        live: Gathered::new(mesh, &positions, regions),
        positions: &positions,
        planes: regions.planes.len(),
        tolerance,
    };

    // The faces that are still there (a facet taken over by a cylinder is not).
    let mut items: Vec<Item> = Vec::new();
    let mut by_size: Vec<usize> = Vec::new();
    for r in 0..regions.count() {
        if !work.live.is_live(r) {
            continue;
        }
        let centre = work.live.centre[r];
        let corners = || work.live.corners(&positions, r);
        let (direction, deviation, lever) = if r < work.planes {
            let plane = regions.planes[r];
            let deviation = work.deviation_of_plane(r, &plane);
            let lever = corners().map(|p| norm(sub(p, centre))).fold(0.0, f64::max);
            (plane.normal, deviation, lever)
        } else {
            let surface = regions.curved[r - work.planes].clone();
            by_size.push(r);
            if matches!(surface.kind(), Kind::Sphere | Kind::Extrusion) {
                continue; // a sphere has no axis, and a free-form wall is left as it was fitted
            }
            let axis = surface.axis();
            let deviation = work.deviation_of_surface(r, &surface);
            let lever = corners()
                .map(|p| dot(sub(p, centre), axis).abs())
                .fold(0.0, f64::max);
            (axis, deviation, lever)
        };
        let limit = (BUDGET * tolerance).max(SLACK * deviation);
        let angle = if lever > 0.0 {
            (limit / lever).min(MAX_ANGLE)
        } else {
            MAX_ANGLE
        };
        items.push(Item {
            region: r,
            weight: work.live.area[r],
            direction: axis_of(direction).unwrap_or(direction),
            limit,
            angle,
        });
    }
    items.sort_by(|a, b| b.weight.total_cmp(&a.weight).then(a.region.cmp(&b.region)));

    let mut frame = Frame::new();
    let mut lines = Lines {
        found: Vec::new(),
        cells: HashMap::new(),
        // Wider than the farthest a surface is moved (a limit is below two tolerances).
        cell: 4.0 * tolerance,
    };
    for item in &items {
        let d = item.direction;
        let before = if item.region < work.planes {
            regions.planes[item.region].normal
        } else {
            regions.curved[item.region - work.planes].axis()
        };

        // Parallel to a direction that is settled: take it.
        let mut settled = None;
        for index in frame.near(d, item.angle) {
            let target = frame.directions[index];
            if work.adopt(regions, item, target) {
                settled = Some(index);
                break;
            }
        }
        // Otherwise perpendicular to the settled ones it is perpendicular to.
        if settled.is_none() {
            let mut turned = d;
            let mut used: Vec<usize> = Vec::new();
            for (index, &p) in frame.directions.iter().enumerate().take(FRAME) {
                if used
                    .iter()
                    .any(|&u| dot(frame.directions[u], p).abs() > ORTHOGONAL)
                {
                    continue;
                }
                let along = dot(turned, p);
                if along.abs() <= item.angle.sin() {
                    let flat: [f64; 3] = std::array::from_fn(|i| turned[i] - along * p[i]);
                    let length = norm(flat);
                    if length > 0.0 {
                        turned = flat.map(|x| x / length);
                        used.push(index);
                    }
                }
            }
            // All of them if the face allows it, else only the heaviest one.
            let mut candidates: Vec<[f64; 3]> = Vec::new();
            if !used.is_empty() {
                candidates.push(turned);
                if used.len() > 1 {
                    let p = frame.directions[used[0]];
                    let along = dot(d, p);
                    let flat: [f64; 3] = std::array::from_fn(|i| d[i] - along * p[i]);
                    let length = norm(flat);
                    if length > 0.0 {
                        candidates.push(flat.map(|x| x / length));
                    }
                }
            }
            for candidate in candidates {
                if work.adopt(regions, item, candidate) {
                    settled = Some(frame.add(axis_of(candidate).unwrap_or(candidate)));
                    break;
                }
            }
        }
        let index = settled.unwrap_or_else(|| frame.add(d));

        let after = if item.region < work.planes {
            regions.planes[item.region].normal
        } else {
            regions.curved[item.region - work.planes].axis()
        };
        if after != before {
            if item.region < work.planes {
                done.planes += 1;
            } else {
                done.axes += 1;
            }
        }
        if item.region >= work.planes {
            let canonical = frame.directions[index];
            work.settle_line(
                regions,
                item,
                (index, canonical),
                &mut lines,
                &mut done.lines,
            );
        }
    }

    // Radii that are the same number.
    by_size.sort_by(|&a, &b| {
        work.live.area[b]
            .total_cmp(&work.live.area[a])
            .then(a.cmp(&b))
    });
    // Classes: the first (heaviest) radius, and the surfaces whose radius is within
    // reach of it.
    let mut classes: Vec<(f64, Vec<usize>)> = Vec::new();
    for r in by_size {
        let surface = regions.curved[r - work.planes].clone();
        let Some(radius) = radius_of(&surface) else {
            continue;
        };
        let limit = limit_of(&work, r, &surface);
        let nearest = classes
            .iter_mut()
            .filter(|(anchor, _)| (anchor - radius).abs() <= limit)
            .min_by(|a, b| (a.0 - radius).abs().total_cmp(&(b.0 - radius).abs()));
        match nearest {
            Some((_, members)) => members.push(r),
            None => classes.push((radius, vec![r])),
        }
    }
    // The radius of a class is the mean of its members, weighted by their area (each
    // radius carries the noise of its own corners, and the mean has less of it), at a
    // round decimal if the mean is close to one. A member that would then be too far
    // from its corners keeps its own.
    for (_, members) in classes.iter().filter(|(_, members)| members.len() > 1) {
        let (mut sum, mut weight) = (0.0, 0.0);
        for &r in members {
            if let Some(radius) = radius_of(&regions.curved[r - work.planes]) {
                sum += work.live.area[r] * radius;
                weight += work.live.area[r];
            }
        }
        let value = design(sum / weight, ROUND * tolerance);
        for &r in members {
            let index = r - work.planes;
            let surface = regions.curved[index].clone();
            if radius_of(&surface) == Some(value) {
                continue;
            }
            let candidate = with_radius(&surface, value);
            if work.deviation_of_surface(r, &candidate) <= limit_of(&work, r, &surface) {
                regions.curved[index] = candidate;
                done.radii += 1;
            }
        }
    }
    done
}

/// How far from its surface a corner of region `r` may be when the surface changes.
fn limit_of(work: &Work, r: usize, surface: &Curved) -> f64 {
    let deviation = work.deviation_of_surface(r, surface);
    (BUDGET * work.tolerance).max(SLACK * deviation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::planar::grow;
    use crate::testutil::{
        Tri, cube, holed_prism, revolution, rounded_box, square_with_round_hole, turned, uv_sphere,
    };
    use crate::topology::Topology;

    fn found(triangles: &[Tri]) -> (Mesh, Regions) {
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = grow(&mesh, &topology);
        regions.fit = true; // the finder of surfaces from loose triangles, whatever the default is
        crate::shapes::find(&mesh, &topology, &mut regions);
        (mesh, regions)
    }

    /// The normals of the planes and the axes of the surfaces that are faces.
    fn directions(regions: &Regions) -> Vec<[f64; 3]> {
        let planes = regions.planes.len();
        let mut used = vec![false; regions.count()];
        for &r in &regions.region_of {
            if r != FREE {
                used[r as usize] = true;
            }
        }
        (0..regions.count())
            .filter(|&r| used[r])
            .filter_map(|r| {
                if r < planes {
                    Some(regions.planes[r].normal)
                } else {
                    let surface = &regions.curved[r - planes];
                    (surface.kind() != Kind::Sphere).then(|| surface.axis())
                }
            })
            .collect()
    }

    /// How far the worst pair that is meant to be parallel or perpendicular is from
    /// being so (pairs at any other angle are not looked at).
    fn worst_agreement(directions: &[[f64; 3]]) -> f64 {
        let mut worst = 0.0f64;
        for (i, a) in directions.iter().enumerate() {
            for b in &directions[i + 1..] {
                let off = norm(cross(*a, *b)).min(dot(*a, *b).abs());
                if off < 1e-3 {
                    worst = worst.max(off);
                }
            }
        }
        worst
    }

    /// The largest distance of a corner from the surface of its face.
    fn farthest(mesh: &Mesh, regions: &Regions) -> f64 {
        let planes = regions.planes.len();
        let mut far = 0.0f64;
        for (t, &r) in regions.region_of.iter().enumerate() {
            if r == FREE {
                continue;
            }
            for v in mesh.triangles[t] {
                let p = mesh.vertices[v as usize].map(f64::from);
                let d = if (r as usize) < planes {
                    regions.planes[r as usize].distance(p)
                } else {
                    regions.curved[r as usize - planes].distance(p)
                };
                far = far.max(d.abs());
            }
        }
        far
    }

    fn radii(regions: &Regions) -> Vec<f64> {
        regions.curved.iter().filter_map(radius_of).collect()
    }

    #[test]
    fn a_turned_plate_with_a_hole_gets_exact_parallels_perpendiculars_and_an_axis() {
        let (outer, inner) = square_with_round_hole(20.0, 16, 6.0);
        let plate = holed_prism(&outer, &inner, 0.0, 8.0);
        let part = turned(&plate, [0.3, -0.7, 1.1], [100.0, -50.0, 30.0]);
        let (mesh, mut regions) = found(&part);
        assert_eq!(regions.curved.len(), 1, "the hole is found");

        let before = worst_agreement(&directions(&regions));
        assert!(before > 1e-9, "the noise of the numbers is there: {before}");
        let done = align(&mesh, &mut regions);
        let after = worst_agreement(&directions(&regions));
        assert!(after < 1e-14, "{after}");
        assert_eq!(done.axes, 1, "{done:?}");
        assert!(done.planes >= 5, "{done:?}");
        assert!(farthest(&mesh, &regions) <= 1.6 * regions.tolerance);
    }

    #[test]
    fn a_real_slope_is_not_straightened() {
        // The top rises 2 mm in a thousand: far more than the noise of the numbers.
        let mut part = cube([0.0, 0.0, 0.0], 20.0, false);
        for triangle in &mut part {
            for v in triangle.iter_mut() {
                if v[2] == 20.0 {
                    v[2] += 0.002 * v[0];
                }
            }
        }
        let (mesh, mut regions) = found(&part);
        align(&mesh, &mut regions);
        let tilted = regions
            .planes
            .iter()
            .filter(|p| p.normal[2] > 0.5)
            .map(|p| p.normal[2])
            .collect::<Vec<_>>();
        assert_eq!(tilted.len(), 1);
        assert!(
            tilted[0] < 1.0 - 1e-7,
            "the slope is still there: {tilted:?}"
        );
        // The walls are still square to the bottom and to one another.
        assert!(worst_agreement(&directions(&regions)) < 1e-14);
    }

    #[test]
    fn a_stepped_pin_has_one_axis_and_its_caps_are_square_to_it() {
        let profile = [
            (0.0, 0.0),
            (10.0, 0.0),
            (10.0, 5.0),
            (6.0, 5.0),
            (6.0, 12.0),
            (0.0, 12.0),
        ];
        let part = turned(
            &revolution(&profile, 48),
            [0.5, 0.2, -0.4],
            [60.0, 20.0, -35.0],
        );
        let (mesh, mut regions) = found(&part);
        assert_eq!(regions.curved.len(), 2, "two cylinders");
        let before = worst_agreement(&directions(&regions));
        assert!(before > 1e-10, "{before}");

        let done = align(&mesh, &mut regions);
        assert!(done.axes >= 1, "{done:?}");
        assert!(worst_agreement(&directions(&regions)) < 1e-14);
        // One line: the origin of the second is on the axis of the first.
        let (a, b) = (&regions.curved[0], &regions.curved[1]);
        let apart = sub(b.origin(), a.origin());
        let along = dot(apart, a.axis());
        let off = norm(std::array::from_fn::<f64, 3, _>(|i| {
            apart[i] - along * a.axis()[i]
        }));
        assert!(off < 1e-10, "{off}");
        assert!(farthest(&mesh, &regions) <= 1.6 * regions.tolerance);
        assert_ne!(radii(&regions)[0], radii(&regions)[1]);
    }

    #[test]
    fn a_turned_box_with_rounded_edges_agrees_with_itself() {
        let part = turned(
            &rounded_box((30.0, 20.0, 12.0), 4.0, 8),
            [0.9, 0.4, -1.3],
            [-40.0, 25.0, 70.0],
        );
        let (mesh, mut regions) = found(&part);
        assert_eq!(
            regions.curved.len(),
            20,
            "12 cylinders and 8 spheres of the corners"
        );
        let before = worst_agreement(&directions(&regions));
        assert!(before > 1e-10, "{before}");

        let done = align(&mesh, &mut regions);
        // 6 planes and 12 axes, along three directions.
        assert!(worst_agreement(&directions(&regions)) < 1e-14);
        assert!(done.axes >= 1 && done.planes >= 1, "{done:?}");
        // Every fillet is the same radius: all of them are one number now.
        let all = radii(&regions);
        assert_eq!(all.len(), 20);
        assert!(all.iter().all(|&r| (r - all[0]).abs() < 1e-12), "{all:?}");
        assert!(farthest(&mesh, &regions) <= 1.6 * regions.tolerance);
    }

    #[test]
    fn radii_that_are_not_round_numbers_are_made_equal_all_the_same() {
        // 25.4 / 6 has no short decimal, so each surface keeps what its corners say.
        let radius = 25.4 / 6.0;
        let part = turned(
            &rounded_box((30.0, 20.0, 12.0), radius, 8),
            [0.9, 0.4, -1.3],
            [-40.0, 25.0, 70.0],
        );
        let (mesh, mut regions) = found(&part);
        let spread = |all: &[f64]| {
            let (low, high) = all
                .iter()
                .fold((f64::MAX, f64::MIN), |(l, h), &r| (l.min(r), h.max(r)));
            high - low
        };
        let before = radii(&regions);
        assert_eq!(before.len(), 20);
        assert!(spread(&before) > 1e-9, "{before:?}");

        let done = align(&mesh, &mut regions);
        assert!(done.radii > 0, "{done:?}");
        let after = radii(&regions);
        assert!(spread(&after) < 1e-12, "{after:?}");
        assert!(
            (after[0] - radius).abs() < 1e-5,
            "still the radius it was: {}",
            after[0]
        );
        assert!(farthest(&mesh, &regions) <= 1.6 * regions.tolerance);
    }

    #[test]
    fn a_model_in_the_axes_of_the_coordinates_is_not_touched() {
        let (mesh, mut regions) = found(&cube([0.0, 0.0, 0.0], 25.4, false));
        let before: Vec<_> = regions
            .planes
            .iter()
            .map(|p| (p.normal, p.offset))
            .collect();
        let done = align(&mesh, &mut regions);
        assert_eq!(
            done,
            Aligned::default(),
            "nothing is aligned that is already exact"
        );
        let after: Vec<_> = regions
            .planes
            .iter()
            .map(|p| (p.normal, p.offset))
            .collect();
        assert_eq!(after, before);
    }

    #[test]
    fn a_fine_sphere_with_thousands_of_unrelated_planes_is_quick() {
        let part = turned(&uv_sphere(100, 200, 10.0), [0.2, 0.1, 0.3], [5.0, 5.0, 5.0]);
        let (mesh, mut regions) = found(&part);
        let started = std::time::Instant::now();
        align(&mesh, &mut regions);
        assert!(
            started.elapsed().as_secs() < 10,
            "{:?} for {} planes",
            started.elapsed(),
            regions.planes.len()
        );
        assert!(farthest(&mesh, &regions) <= 1.6 * regions.tolerance);
    }
}
