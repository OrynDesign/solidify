// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Cylinders: rings of flat facets that are really one cylinder.
//!
//! A CAD exporter tessellates a cylinder as a strip of flat quads whose corners
//! lie on the true surface, and [`crate::planar`] has already merged each quad
//! into a planar region. This module looks for chains of such regions that touch
//! along straight edges parallel to one axis, turn by a small angle from one to
//! the next, and whose corners all lie at one distance from that axis: a
//! cylinder. The radius and the axis come from the corners, which are on the
//! surface, so they are exact to the precision of the numbers.
//!
//! Groups grow from the narrowest facets, which are the ones of a tessellated
//! circle (a wide flat wall beside them would fit a huge circle through its two
//! ends and the corners of its neighbours), and the facets of a group must have
//! about the same width.
//!
//! The facets must agree with the circle: a polygon inscribed in a circle turns,
//! at each corner, by half the sum of the angles its two sides subtend, so a
//! wide flat wall beside a few narrow facets (which would fit a huge circle
//! through their corners) is not a facet of a cylinder.
//!
//! A group of facets is only taken for a cylinder if it ends the way a CAD
//! cylinder does: against planes perpendicular to its axis (circles) or parallel
//! to it (tangent lines). A hexagonal prism is also inscribed in a cylinder, but
//! its facets turn by 60 degrees, more than a tessellated circle, so it stays a
//! prism; the band of a sphere ends against tilted planes, so it is not a
//! cylinder either.
//!
//! The rest of its boundary may be closed loops where another surface cuts it
//! ([`analyse_cuts`]): a tilted plane (the end of a pin cut at an angle), or the rim of
//! a hole drilled across it, whose wall is a cylinder of its own to be found next
//! ([`crate::crossing`]). Every loop goes once round the axis, an end of the cylinder like
//! its rings, or not at all, a hole in it.

use std::collections::{HashMap, HashSet};

use crate::Mesh;
use crate::brep::solve3;
use crate::curved::Curved;
use crate::planar::{FREE, Regions};
use crate::topology::Topology;
use crate::validate::{cross, dot, norm, sub};

/// Two neighbouring facets of a cylinder turn by at most this angle (its cosine
/// is stored): 30 degrees.
const MAX_FACET_COS: f64 = 0.866_025_403_784_438_6;
/// Facets in a closed ring: fewer make a prism, which is as likely a design.
const MIN_FACETS_RING: usize = 8;
/// Facets in an arc (a fillet).
const MIN_FACETS_ARC: usize = 3;
/// Where an end of an arc is cut by several flat faces (planes that meet in a crease), each has at
/// least this many edges of the chain.
const MIN_CUT_EDGES: usize = 3;
/// Where several flat faces across the end of an arc have fewer edges of the chain than that, they
/// are not planes that cut the arc but the facets of another surface (the fillet that meets the
/// arc at a mitre) if they turn away from one another along the chain by at least 60 degrees
/// (`MIN_ACROSS_TURN_COS`), as the facets of a quarter round do, and crease away from the arc by at
/// least 50 degrees (`MITRE_CREASE_COS`) somewhere on the chain. At the corner of a block whose top
/// edges are rounded the facets across a mitre crease by 88 to 90 degrees at the far end; across
/// the end of a torus or a dome they crease by one facet (12 degrees on a part with tori). Two cases are
/// left to triangles: a strip that goes on into the next one at a tangent (the arcs of the
/// a small part with tori: creases under 5 degrees), where taking every chain across 8 flat faces or more took
/// the strips of a dome and of a torus too (four tests of the repository, 63 more cylinders and 51
/// more faces on a part with thin fillets); and the mitre at a corner that turns by 45 degrees (the slots of the
/// a part with slots: 44 degrees), which `brep` takes back (the edge of the mitre has no length where
/// three surfaces meet) after the arcs have moved the corners by a micron.
const MIN_ACROSS_TURN_COS: f64 = 0.5;
/// The cosine of 50 degrees: see [`MIN_ACROSS_TURN_COS`].
const MITRE_CREASE_COS: f64 = 0.642_787_609_686_539_4;
/// How far from parallel to the axis the edge between two facets may be (radians).
pub(crate) const AXIS_ANGLE: f64 = 5e-3;
/// How far from perpendicular or parallel to the axis an end plane may be (radians).
pub(crate) const PLANE_ANGLE: f64 = 5e-3;
/// While a group grows its corners may be this many tolerances off the cylinder.
pub(crate) const ROUGH: f64 = 3.0;
/// At the end every corner must be within this many tolerances.
pub(crate) const STRICT: f64 = 1.5;
/// Largest number of decimals tried when looking for the round value of a size.
const DESIGN_DIGITS: i32 = 8;

/// A cylinder: its axis passes through `origin` with direction `axis`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cylinder {
    /// A point on the axis.
    pub origin: [f64; 3],
    /// Unit direction of the axis.
    pub axis: [f64; 3],
    /// Unit direction perpendicular to the axis: where every circle of the
    /// cylinder starts.
    pub ref_dir: [f64; 3],
    pub radius: f64,
    /// The material is outside the cylinder (a hole): the normal of the face
    /// points towards the axis.
    pub concave: bool,
}

impl Cylinder {
    /// Unit direction from the axis to `p`; none when `p` is on the axis.
    pub(crate) fn radial(&self, p: [f64; 3]) -> Option<[f64; 3]> {
        let r = sub(p, self.origin);
        let h = dot(r, self.axis);
        let flat = [
            r[0] - h * self.axis[0],
            r[1] - h * self.axis[1],
            r[2] - h * self.axis[2],
        ];
        let length = norm(flat);
        (length > 0.0).then(|| flat.map(|x| x / length))
    }
}

/// The direction every circle round the line of `axis` starts from, whichever way
/// the axis points: surfaces that share a circle must start it at the same place,
/// or the seams of their faces would not meet.
pub(crate) fn start_direction(axis: [f64; 3]) -> [f64; 3] {
    let canonical = axis_of(axis).unwrap_or(axis);
    frame_of(canonical).0
}

/// Two unit directions that complete `axis` to a right-handed frame.
pub(crate) fn frame_of(axis: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let smallest = (0..3)
        .min_by(|&i, &j| axis[i].abs().total_cmp(&axis[j].abs()))
        .expect("three axes");
    let mut unit = [0.0; 3];
    unit[smallest] = 1.0;
    let u = cross(axis, unit);
    let length = norm(u);
    let u = u.map(|x| x / length);
    (u, cross(axis, u))
}

/// `value` rounded to the shortest decimal within `eps` of it: a size designed as
/// `3.2` and stored as `3.2000001` comes back as `3.2`.
pub(crate) fn design(value: f64, eps: f64) -> f64 {
    for digits in 0..=DESIGN_DIGITS {
        let scale = 10f64.powi(digits);
        let rounded = (value * scale).round() / scale;
        if (rounded - value).abs() <= eps {
            return if rounded == 0.0 { 0.0 } else { rounded };
        }
    }
    value
}

/// A shared straight boundary between two planar regions that could be two
/// neighbouring facets of a cylinder.
#[derive(Clone, Copy)]
pub(crate) struct Link {
    pub other: u32,
    /// Unit direction of the shared edge (its sign is arbitrary).
    pub dir: [f64; 3],
    pub length: f64,
    /// The solid bends away from the viewer here (a convex edge).
    pub convex: bool,
}

/// A circle where a group ends: every edge of the group that is a chord of it.
#[derive(Debug, Clone)]
pub(crate) struct Ring {
    /// Height along the axis, from the origin the group was measured from.
    pub height: f64,
    /// Distance of the chords' ends from the axis.
    pub rho: f64,
    /// The triangles across the ring that are not part of a flat face
    /// perpendicular to the axis: facets of another curved surface, which has to be
    /// found as well for the group to be a face (a circle is the edge of exactly two
    /// faces).
    pub neighbours: Vec<u32>,
    /// A flat face perpendicular to the axis lies across some of the ring.
    pub plane_across: bool,
}

/// What was found: the regions of a curved surface (and the triangles that were in
/// no region, for a surface whose facets are not coplanar in pairs) and the surface.
#[derive(Clone)]
pub(crate) struct Found {
    pub members: Vec<u32>,
    /// Triangles that were not part of any region.
    pub triangles: Vec<u32>,
    pub surface: Curved,
    /// The rings it ends at, lowest first.
    pub rings: Vec<Ring>,
    /// Triangles across the other edges of a part of a ring (where it ends along its
    /// profile), or of a patch of a sphere, that are not a flat face tangent to it:
    /// facets of another curved surface that has to be found as well.
    pub sides: Vec<u32>,
    /// The part of `sides` that lies across closed loops where another surface cuts this one (a
    /// hole drilled across a cylinder): the surface to look for in [`crate::crossing`].
    pub crossed: Vec<u32>,
}

/// Triangles to take out of a flat region so that what is left is a facet of a cylinder: the
/// slivers of another surface that the tolerance let the region take in.
///
/// An exporter that meshes a sphere finely puts a row of nodes a few hundredths of a millimetre
/// from the circle where it meets a fillet; a sliver between that row and the circle is flat to
/// within the tolerance of the long facet beside it, whichever the angle, and is merged into its
/// region now and then (one facet in sixty). The facet is then no quad: its corners are off the
/// cylinder, the strip of facets is broken at it and nothing that depends on the cylinder (the
/// sphere that ends it) holds. Taking the slivers out gives the cylinder and the sphere what
/// they are.
#[derive(Debug, Clone)]
pub(crate) struct Trim {
    pub region: u32,
    pub triangles: Vec<u32>,
}

pub(crate) struct Context<'a> {
    pub topology: &'a Topology,
    pub positions: &'a [[f64; 3]],
    /// The corners of every triangle of the mesh.
    pub triangles: &'a [[u32; 3]],
    pub regions: &'a Regions,
    pub tolerance: f64,
    /// Triangles of every planar region: `tris[tri_start[r]..tri_start[r + 1]]`.
    tri_start: Vec<usize>,
    tris: Vec<u32>,
    /// Corners of every planar region, without repeats.
    vert_start: Vec<usize>,
    verts: Vec<u32>,
    pub links: Vec<Vec<Link>>,
}

impl Context<'_> {
    /// Unit normal of a triangle of the mesh (pointing out of the solid).
    pub(crate) fn triangle_normal(&self, t: u32) -> [f64; 3] {
        let [a, b, c] = self.triangles[t as usize].map(|v| self.positions[v as usize]);
        let n = cross(sub(b, a), sub(c, a));
        let length = norm(n);
        if length > 0.0 {
            n.map(|x| x / length)
        } else {
            n
        }
    }

    /// Unit normal of the flat face a triangle belongs to, or its own normal.
    pub(crate) fn normal_of(&self, t: u32) -> [f64; 3] {
        let r = self.regions.region_of[t as usize];
        if (r as usize) < self.regions.planes.len() {
            self.regions.planes[r as usize].normal
        } else {
            self.triangle_normal(t)
        }
    }

    pub(crate) fn tris_of(&self, r: u32) -> &[u32] {
        &self.tris[self.tri_start[r as usize]..self.tri_start[r as usize + 1]]
    }

    pub(crate) fn verts_of(&self, r: u32) -> &[u32] {
        &self.verts[self.vert_start[r as usize]..self.vert_start[r as usize + 1]]
    }
}

/// The cylinders among the planar regions of the model, before it is known what
/// lies against their rings.
#[cfg(test)]
pub(crate) fn candidates(cx: &Context, vertices: usize) -> Vec<Found> {
    candidates_and_trims(cx, vertices, &[]).0
}

/// The cylinders among the planar regions (but those marked in `taken`, which is shorter than
/// the regions when it marks none of the last), and the regions that are facets of them with
/// slivers of something else merged in (see [`Trim`]), from the groups that were found.
pub(crate) fn candidates_and_trims(
    cx: &Context,
    vertices: usize,
    already: &[bool],
) -> (Vec<Found>, Vec<Trim>) {
    let planar = cx.regions.planes.len();
    let mut taken = vec![false; planar];
    for (t, &a) in taken.iter_mut().zip(already) {
        *t = a;
    }
    strips(cx, vertices, taken, 0..planar as u32, false)
}

/// The cylinders among the facets `members` (flat regions) that are arcs of one, whose ends may also be against loose
/// triangles that leave the circle ([`Edges::LooseArc`]): the strip search over those facets alone. `taken` marks the
/// regions that have a surface.
pub(crate) fn arcs_in(cx: &Context, members: &[u32], taken: &[bool]) -> Vec<Found> {
    let mut out_of_reach = vec![true; cx.regions.planes.len()];
    for &m in members {
        out_of_reach[m as usize] = taken[m as usize];
    }
    let vertices = cx.positions.len();
    strips(cx, vertices, out_of_reach, members.iter().copied(), true).0
}

/// The strips of facets that are cylinders, grown from the `seeds` among the regions that are not `taken`.
fn strips(
    cx: &Context,
    vertices: usize,
    mut taken: Vec<bool>,
    seeds: impl Iterator<Item = u32>,
    loose: bool,
) -> (Vec<Found>, Vec<Trim>) {
    let planar = cx.regions.planes.len();
    let mut trims: Vec<Trim> = Vec::new();
    // Bit k of `tried[r]`: the k-th link of `r` lies in a strip that was grown
    // and rejected, growing it again from there would find the same.
    let mut tried = vec![0u8; planar];
    let mut found: Vec<Found> = Vec::new();
    let mut scratch = Scratch::new(planar, vertices);
    scratch.loose = loose;
    // The narrowest facets first.
    let mut order: Vec<(f64, u32)> = seeds
        .filter(|&r| !cx.links[r as usize].is_empty())
        .map(|r| (facet_width(cx, r, cx.links[r as usize][0].dir), r))
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for &(_, seed) in &order {
        let seed = seed as usize;
        if taken[seed] {
            continue;
        }
        for (k, link) in cx.links[seed].iter().enumerate().take(4) {
            if taken[link.other as usize] || tried[seed] & (1 << k) != 0 {
                continue;
            }
            let group = grow(cx, seed as u32, link, &taken, &mut scratch);
            // What a group asks to have taken out of its regions, found or not (a cylinder
            // that is one only without the slivers is not found).
            for t in scratch.trims.drain(..) {
                if !trims.iter().any(|x| x.region == t.region) {
                    trims.push(t);
                }
            }
            if let Some(group) = group {
                for &m in &group.members {
                    taken[m as usize] = true;
                }
                found.push(group);
                break;
            }
            let axis = scratch.visited_axis;
            for &m in &scratch.visited {
                for (j, l) in cx.links[m as usize].iter().enumerate().take(4) {
                    if dot(l.dir, axis).abs() >= (2.0 * AXIS_ANGLE).cos() {
                        tried[m as usize] |= 1 << j;
                    }
                }
            }
        }
    }
    (found, trims)
}

pub(crate) fn build_context<'a>(
    mesh: &'a Mesh,
    topology: &'a Topology,
    positions: &'a [[f64; 3]],
    regions: &'a Regions,
    tolerance: f64,
) -> Context<'a> {
    let planar = regions.planes.len();

    // Triangles and corners of every planar region.
    let mut tri_start = vec![0usize; planar + 1];
    for &r in &regions.region_of {
        if (r as usize) < planar {
            tri_start[r as usize + 1] += 1;
        }
    }
    for r in 0..planar {
        tri_start[r + 1] += tri_start[r];
    }
    let mut cursor = tri_start.clone();
    let mut tris = vec![0u32; tri_start[planar]];
    for (t, &r) in regions.region_of.iter().enumerate() {
        if (r as usize) < planar {
            tris[cursor[r as usize]] = t as u32;
            cursor[r as usize] += 1;
        }
    }
    let mut vert_start = vec![0usize; planar + 1];
    let mut verts: Vec<u32> = Vec::new();
    let mut seen = vec![u32::MAX; mesh.vertices.len()];
    for r in 0..planar {
        for &t in &tris[tri_start[r]..tri_start[r + 1]] {
            for &v in &mesh.triangles[t as usize] {
                if seen[v as usize] != r as u32 {
                    seen[v as usize] = r as u32;
                    verts.push(v);
                }
            }
        }
        vert_start[r + 1] = verts.len();
    }

    let mut cx = Context {
        topology,
        positions,
        triangles: &mesh.triangles,
        regions,
        tolerance,
        tri_start,
        tris,
        vert_start,
        verts,
        links: vec![Vec::new(); planar],
    };
    cx.links = build_links(&cx);
    cx
}

/// The pairs of planar regions that touch along one straight edge and bend by a
/// small angle, which is what two neighbouring facets of a cylinder do.
fn build_links(cx: &Context) -> Vec<Vec<Link>> {
    let planar = cx.regions.planes.len();
    let region = &cx.regions.region_of;
    let mut shared: Vec<(u32, u32, u32)> = Vec::new();
    for (e, tris) in cx.topology.edge_triangles.iter().enumerate() {
        let (a, b) = (region[tris[0] as usize], region[tris[1] as usize]);
        if (a as usize) < planar && (b as usize) < planar && a != b {
            shared.push((a.min(b), a.max(b), e as u32));
        }
    }
    shared.sort_unstable();

    let tolerance = cx.tolerance;
    let mut links: Vec<Vec<Link>> = vec![Vec::new(); planar];
    for group in shared.chunk_by(|x, y| (x.0, x.1) == (y.0, y.1)) {
        let (r0, r1) = (group[0].0, group[0].1);
        let n0 = cx.regions.planes[r0 as usize].normal;
        let n1 = cx.regions.planes[r1 as usize].normal;
        let cos = dot(n0, n1);
        if !(MAX_FACET_COS..1.0 - 1e-9).contains(&cos) {
            continue;
        }
        // The shared edges must lie on one straight line.
        let first = cx.topology.edges[group[0].2 as usize];
        let (p0, p1) = (
            cx.positions[first[0] as usize],
            cx.positions[first[1] as usize],
        );
        let direction = sub(p1, p0);
        let length0 = norm(direction);
        if length0 <= 0.0 {
            continue;
        }
        let dir = direction.map(|x| x / length0);
        let mut straight = true;
        let mut length = 0.0;
        for &(_, _, e) in group {
            for &v in &cx.topology.edges[e as usize] {
                let rel = sub(cx.positions[v as usize], p0);
                let along = dot(rel, dir);
                let off = norm([
                    rel[0] - along * dir[0],
                    rel[1] - along * dir[1],
                    rel[2] - along * dir[2],
                ]);
                if off > tolerance {
                    straight = false;
                }
            }
            let [x, y] = cx.topology.edges[e as usize];
            length += norm(sub(cx.positions[x as usize], cx.positions[y as usize]));
        }
        if !straight {
            continue;
        }
        // Convex when the second region lies behind the plane of the first.
        let plane = cx.regions.planes[r0 as usize];
        let verts = cx.verts_of(r1);
        let mean: f64 = verts
            .iter()
            .map(|&v| plane.distance(cx.positions[v as usize]))
            .sum::<f64>()
            / verts.len() as f64;
        if mean.abs() <= tolerance {
            continue;
        }
        let convex = mean < 0.0;
        links[r0 as usize].push(Link {
            other: r1,
            dir,
            length,
            convex,
        });
        links[r1 as usize].push(Link {
            other: r0,
            dir,
            length,
            convex,
        });
    }
    links
}

/// Marks that survive from one attempt to the next, so that an attempt costs what
/// it touches and not the size of the model.
struct Scratch {
    /// Regions of the group being grown (all false between attempts).
    in_group: Vec<bool>,
    /// Regions already reached by the connectivity walk (all false between attempts).
    reached: Vec<bool>,
    /// Every region either of the two arrays above was set for in this attempt.
    touched: Vec<u32>,
    /// What the attempt had reached when it grew as far as it could, and the
    /// axis it was growing around: a failed attempt hands this back so that the
    /// same strip is not grown again from each of its facets.
    visited: Vec<u32>,
    visited_axis: [f64; 3],
    vertex: Vec<u32>,
    epoch: u32,
    /// Regions beside the group being grown that are off the cylinder by a few corners: facets
    /// with slivers, perhaps.
    uneven: Vec<u32>,
    /// What the last group that was found asks to have taken out of the regions beside it.
    trims: Vec<Trim>,
    /// An arc may end against loose triangles that leave its circle ([`Edges::LooseArc`]).
    loose: bool,
}

impl Scratch {
    fn new(regions: usize, vertices: usize) -> Self {
        Scratch {
            in_group: vec![false; regions],
            reached: vec![false; regions],
            touched: Vec::new(),
            visited: Vec::new(),
            visited_axis: [0.0; 3],
            vertex: vec![0; vertices],
            epoch: 0,
            uneven: Vec::new(),
            trims: Vec::new(),
            loose: false,
        }
    }

    /// The group is exactly `members` from now on.
    fn set_group(&mut self, members: &[u32]) {
        for &t in &self.touched {
            self.in_group[t as usize] = false;
        }
        for &m in members {
            self.in_group[m as usize] = true;
            self.touched.push(m);
        }
    }

    /// Back to the state between attempts.
    fn clear(&mut self) {
        for t in self.touched.drain(..) {
            self.in_group[t as usize] = false;
            self.reached[t as usize] = false;
        }
    }
}

/// A circle fitted to the corners of a group, in the plane perpendicular to the axis.
struct Fit {
    axis: [f64; 3],
    /// A point of the axis.
    centre: [f64; 3],
    radius: f64,
}

/// The circle through flat points: its centre and radius (an algebraic fit, then
/// Gauss-Newton on the distances themselves).
pub(crate) fn fit_circle(flat: &[[f64; 2]]) -> Option<(f64, f64, f64)> {
    // Algebraic fit: x^2 + y^2 = A x + B y + C.
    let (mut sxx, mut sxy, mut syy, mut sx, mut sy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut sxz, mut syz, mut sz) = (0.0, 0.0, 0.0);
    for &[x, y] in flat {
        let z = x * x + y * y;
        sxx += x * x;
        sxy += x * y;
        syy += y * y;
        sx += x;
        sy += y;
        sxz += x * z;
        syz += y * z;
        sz += z;
    }
    let n = flat.len() as f64;
    let solution = solve3(
        [[sxx, sxy, sx], [sxy, syy, sy], [sx, sy, n]],
        [sxz, syz, sz],
    )?;
    let (mut cx0, mut cy0) = (solution[0] / 2.0, solution[1] / 2.0);
    let mut radius = (solution[2] + cx0 * cx0 + cy0 * cy0).max(0.0).sqrt();

    // Refine to minimise the distances themselves (Gauss-Newton).
    for _ in 0..5 {
        let mut a = [[0.0; 3]; 3];
        let mut b = [0.0; 3];
        for &[x, y] in flat {
            let (dx, dy) = (x - cx0, y - cy0);
            let r = (dx * dx + dy * dy).sqrt();
            if r <= 0.0 {
                continue;
            }
            let row = [-dx / r, -dy / r, -1.0];
            let residual = r - radius;
            for i in 0..3 {
                b[i] -= row[i] * residual;
                for j in 0..3 {
                    a[i][j] += row[i] * row[j];
                }
            }
        }
        let Some(step) = solve3(a, b) else { break };
        cx0 += step[0];
        cy0 += step[1];
        radius += step[2];
        if step.iter().all(|s| s.abs() < 1e-14) {
            break;
        }
    }
    if !radius.is_finite() || radius <= 0.0 {
        return None;
    }
    Some((cx0, cy0, radius))
}

/// The circle through the corners of `members`, seen along `axis`.
fn fit_group(cx: &Context, members: &[u32], axis: [f64; 3], scratch: &mut Scratch) -> Option<Fit> {
    scratch.epoch += 1;
    let mark = scratch.epoch;
    let mut points: Vec<[f64; 3]> = Vec::new();
    for &m in members {
        for &v in cx.verts_of(m) {
            if scratch.vertex[v as usize] != mark {
                scratch.vertex[v as usize] = mark;
                points.push(cx.positions[v as usize]);
            }
        }
    }
    if points.len() < 3 {
        return None;
    }
    let mean = {
        let mut sum = [0.0; 3];
        for p in &points {
            for i in 0..3 {
                sum[i] += p[i];
            }
        }
        sum.map(|x| x / points.len() as f64)
    };
    let (u, v) = frame_of(axis);
    let flat: Vec<[f64; 2]> = points
        .iter()
        .map(|p| {
            let r = sub(*p, mean);
            [dot(r, u), dot(r, v)]
        })
        .collect();

    let (cx0, cy0, radius) = fit_circle(&flat)?;
    let centre = [
        mean[0] + u[0] * cx0 + v[0] * cy0,
        mean[1] + u[1] * cx0 + v[1] * cy0,
        mean[2] + u[2] * cx0 + v[2] * cy0,
    ];
    Some(Fit {
        axis,
        centre,
        radius,
    })
}

fn rho(fit: &Fit, p: [f64; 3]) -> f64 {
    let r = sub(p, fit.centre);
    let h = dot(r, fit.axis);
    norm([
        r[0] - h * fit.axis[0],
        r[1] - h * fit.axis[1],
        r[2] - h * fit.axis[2],
    ])
}

/// Width of the facet `region` across the axis: its extent along the chord.
fn facet_width(cx: &Context, region: u32, axis: [f64; 3]) -> f64 {
    let chord = cross(axis, cx.regions.planes[region as usize].normal);
    let length = norm(chord);
    if length < 0.5 {
        return 0.0; // the plane is not parallel to the axis
    }
    let chord = chord.map(|x| x / length);
    let (mut low, mut high) = (f64::MAX, f64::MIN);
    for &v in cx.verts_of(region) {
        let along = dot(cx.positions[v as usize], chord);
        low = low.min(along);
        high = high.max(along);
    }
    high - low
}

/// The slivers in the region `region`, if it is a facet of the cylinder `fit` with a few small
/// triangles merged in whose corners are off it: the triangles whose corners are not all on the
/// cylinder, when those that are make one piece and the others are small beside it.
fn slivers(cx: &Context, fit: &Fit, region: u32) -> Option<Trim> {
    let on =
        |v: u32| (rho(fit, cx.positions[v as usize]) - fit.radius).abs() <= STRICT * cx.tolerance;
    let (core, off): (Vec<u32>, Vec<u32>) = cx
        .tris_of(region)
        .iter()
        .partition(|&&t| cx.triangles[t as usize].iter().all(|&v| on(v)));
    // What is left has to be a region (two triangles at least) and one piece, as every region is.
    if core.len() < 2 || off.is_empty() {
        return None;
    }
    let area = |triangles: &[u32]| -> f64 {
        triangles
            .iter()
            .map(|&t| {
                let [a, b, c] = cx.triangles[t as usize].map(|v| cx.positions[v as usize]);
                0.5 * norm(cross(sub(b, a), sub(c, a)))
            })
            .sum()
    };
    if area(&off) > 0.25 * area(&core) {
        return None;
    }
    // What is left is one piece: every triangle of it reaches the first across an edge.
    let mut reached = vec![core[0]];
    let mut i = 0;
    while i < reached.len() {
        for side in 0..3 {
            let e = cx.topology.sides[reached[i] as usize][side].0 as usize;
            let [a, b] = cx.topology.edge_triangles[e];
            let other = if a == reached[i] { b } else { a };
            if core.contains(&other) && !reached.contains(&other) {
                reached.push(other);
            }
        }
        i += 1;
    }
    (reached.len() == core.len()).then_some(Trim {
        region,
        triangles: off,
    })
}

/// The triangles among `slanted`, of the regions `members`, that are slivers: small beside the
/// rest of their region, which is enough of it (two triangles) to be the facet. None when one of
/// them is not.
fn slivers_of(cx: &Context, members: &[u32], slanted: &[u32]) -> Option<Vec<u32>> {
    let area = |t: u32| -> f64 {
        let [a, b, c] = cx.triangles[t as usize].map(|v| cx.positions[v as usize]);
        0.5 * norm(cross(sub(b, a), sub(c, a)))
    };
    let mut loose: Vec<u32> = slanted.to_vec();
    loose.sort_unstable();
    loose.dedup();
    for &m in members {
        let (off, core): (Vec<u32>, Vec<u32>) =
            cx.tris_of(m).iter().partition(|t| loose.contains(t));
        if off.is_empty() {
            continue;
        }
        if core.len() < 2
            || off.iter().map(|&t| area(t)).sum::<f64>()
                > 0.25 * core.iter().map(|&t| area(t)).sum::<f64>()
        {
            return None;
        }
    }
    Some(loose)
}

/// Do the facets `x` and `y` turn from one to the other by the angle that two
/// chords of this circle turn by?
fn turns_like_a_circle(cx: &Context, fit: &Fit, x: u32, y: u32) -> bool {
    let n = |r: u32| cx.regions.planes[r as usize].normal;
    let turn = dot(n(x), n(y)).clamp(-1.0, 1.0).acos();
    let half = |r: u32| {
        (facet_width(cx, r, fit.axis) / (2.0 * fit.radius))
            .min(1.0)
            .asin()
    };
    let expected = half(x) + half(y);
    (turn - expected).abs() <= 0.05 * turn + 2e-3
}

/// Grows a group of facets from `seed` and the region `link` leads to, and
/// accepts it if it is a cylinder that ends the way a CAD cylinder does.
fn grow(
    cx: &Context,
    seed: u32,
    first: &Link,
    taken: &[bool],
    scratch: &mut Scratch,
) -> Option<Found> {
    scratch.uneven.clear();
    scratch.trims.clear();
    let found = grow_group(cx, seed, first, taken, scratch);
    scratch.clear();
    found
}

fn grow_group(
    cx: &Context,
    seed: u32,
    first: &Link,
    taken: &[bool],
    scratch: &mut Scratch,
) -> Option<Found> {
    let tolerance = cx.tolerance;
    let convex = first.convex;
    let mut axis_sum = first.dir.map(|x| x * first.length);
    let mut members: Vec<u32> = vec![seed, first.other];
    scratch.visited.clear();
    scratch.visited.extend(&members);
    scratch.visited_axis = first.dir;
    let mut fit = fit_group(cx, &members, axis_of(axis_sum)?, scratch)?;
    if fit.radius <= 4.0 * tolerance || !turns_like_a_circle(cx, &fit, seed, first.other) {
        return None;
    }

    // Grow over the links whose edge is parallel to the axis and whose corners
    // lie on the cylinder.
    scratch.set_group(&members);
    let mut next_refit = 2 * members.len();
    let mut at = 0;
    while at < members.len() {
        let x = members[at];
        at += 1;
        for link in &cx.links[x as usize] {
            let y = link.other;
            if taken[y as usize] || scratch.in_group[y as usize] || link.convex != convex {
                continue;
            }
            let along = dot(link.dir, fit.axis);
            let off = (1.0 - along * along).max(0.0).sqrt();
            if off > AXIS_ANGLE + 8.0 * tolerance / link.length.max(f64::MIN_POSITIVE) {
                continue;
            }
            if cx.verts_of(y).iter().any(|&v| {
                (rho(&fit, cx.positions[v as usize]) - fit.radius).abs() > ROUGH * tolerance
            }) {
                // Perhaps a facet that has slivers of another surface in its region: looked at
                // again with the final fit, if the group is found.
                if cx.tris_of(y).len() > 2 && turns_like_a_circle(cx, &fit, x, y) {
                    scratch.uneven.push(y);
                }
                continue;
            }
            if !turns_like_a_circle(cx, &fit, x, y) {
                continue;
            }
            scratch.in_group[y as usize] = true;
            scratch.touched.push(y);
            members.push(y);
            let sign = if dot(link.dir, axis_sum) < 0.0 {
                -1.0
            } else {
                1.0
            };
            for (sum, d) in axis_sum.iter_mut().zip(link.dir) {
                *sum += sign * d * link.length;
            }
            if members.len() >= next_refit {
                if let Some(better) = fit_group(cx, &members, axis_of(axis_sum)?, scratch) {
                    fit = better;
                }
                next_refit = 2 * members.len();
            }
        }
    }

    scratch.visited.clear();
    scratch.visited.extend(&members);
    scratch.visited_axis = fit.axis;

    // The final fit, and every corner must now be on it: drop what is not.
    for _ in 0..4 {
        fit = fit_group(cx, &members, axis_of(axis_sum)?, scratch)?;
        let before = members.len();
        // A facet with slivers of another surface in its region stays: its corners that are off the
        // cylinder are the slivers', and they are taken out of the region afterwards (see `Trim`).
        // Dropping it (the seed, if the seed is such a facet, ended the search for good) breaks
        // the strip, and with it every cylinder and sphere that ends against it.
        members.retain(|&m| {
            cx.verts_of(m).iter().all(|&v| {
                (rho(&fit, cx.positions[v as usize]) - fit.radius).abs() <= STRICT * tolerance
            }) || slivers(cx, &fit, m).is_some()
        });
        if !members.contains(&seed) {
            return None;
        }
        if members.len() == before {
            break;
        }
    }
    scratch.set_group(&members);
    // Keep what is connected to the seed.
    let mut reached = vec![seed];
    scratch.reached[seed as usize] = true;
    let mut i = 0;
    while i < reached.len() {
        for link in &cx.links[reached[i] as usize] {
            let y = link.other as usize;
            if scratch.in_group[y] && !scratch.reached[y] && link.convex == convex {
                scratch.reached[y] = true;
                reached.push(link.other);
            }
        }
        i += 1;
    }
    members = reached;
    fit = fit_group(cx, &members, axis_of(axis_sum)?, scratch)?;
    if fit.radius <= 4.0 * tolerance {
        return None;
    }
    scratch.set_group(&members);
    let in_group = &scratch.in_group;

    // A closed ring: every facet touches exactly two others of the group.
    let degrees: Vec<usize> = members
        .iter()
        .map(|&m| {
            cx.links[m as usize]
                .iter()
                .filter(|l| in_group[l.other as usize] && l.convex == convex)
                .count()
        })
        .collect();
    let ring = degrees.iter().all(|&d| d == 2);
    let facets = members.len();
    if (ring && facets < MIN_FACETS_RING) || (!ring && facets < MIN_FACETS_ARC) {
        return None;
    }

    // The facets all turn the same way: their normals point away from the axis
    // (a boss) or all towards it (a hole), and that agrees with the edges.
    let probe = Cylinder {
        origin: fit.centre,
        axis: fit.axis,
        ref_dir: frame_of(fit.axis).0,
        radius: fit.radius,
        concave: false,
    };
    let mut outward = 0;
    for &m in &members {
        let verts = cx.verts_of(m);
        let mut centroid = [0.0; 3];
        for &v in verts {
            for (c, p) in centroid.iter_mut().zip(cx.positions[v as usize]) {
                *c += p / verts.len() as f64;
            }
        }
        let radial = probe.radial(centroid)?;
        let side = dot(cx.regions.planes[m as usize].normal, radial);
        if side.abs() < 0.5 {
            return None;
        }
        outward += usize::from(side > 0.0);
    }
    if outward != 0 && outward != members.len() {
        return None;
    }
    let concave = outward == 0;
    if concave == convex {
        return None; // the edges and the normals disagree
    }

    // The facets are alike in width, to within a factor of three of the median: a wide wall beside
    // narrow facets is not one of them. The facets at the two ends of an arc may be narrower: the
    // angle of an arc is rarely a whole number of the steps an exporter cuts it in, and it ends with
    // what is left (the turn between the facets is told by the circle, see `turns_like_a_circle`).
    let widths: Vec<(f64, bool)> = members
        .iter()
        .zip(&degrees)
        .map(|(&m, &degree)| (facet_width(cx, m, fit.axis), !ring && degree <= 1))
        .collect();
    let mut sorted: Vec<f64> = widths.iter().map(|&(w, _)| w).collect();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    if median <= 0.0
        || widths
            .iter()
            .any(|&(w, end)| w > 3.0 * median || (w < median / 3.0 && !end))
    {
        return None;
    }

    let tris: Vec<u32> = members
        .iter()
        .flat_map(|&m| cx.tris_of(m).iter().copied())
        .collect();
    let mut trimmed: Vec<u32> = Vec::new();
    let planar = cx.regions.planes.len();
    let in_group_tri = |t: u32| {
        let r = cx.regions.region_of[t as usize];
        (r as usize) < planar && in_group[r as usize]
    };
    let edges = if ring {
        Edges::Cylinder
    } else if scratch.loose {
        Edges::LooseArc
    } else {
        Edges::Arc
    };
    // Only a ring that goes all round has curves of its own to end in; an arc ends in lines
    // along its axis and nothing else.
    let mut slanted: Vec<u32> = Vec::new();
    // The slivers of the facets that stayed in the group with them (see above): the group is looked
    // at without them, and if it is a cylinder then, they are asked to be taken out of their regions.
    // (Left in, the two edges of a sliver that slant would be cuts of a ring, a loop of their own,
    // or the end of an arc that goes up to the corner of the sliver.)
    let mut with_slivers: Vec<u32> = members
        .iter()
        .filter_map(|&m| slivers(cx, &fit, m))
        .flat_map(|trim| trim.triangles)
        .collect();
    with_slivers.sort_unstable();
    // A first look: the group without the slivers that are known, if there are any.
    let first = if with_slivers.is_empty() {
        boundary_with(
            cx,
            &tris,
            &in_group_tri,
            probe.axis,
            probe.origin,
            edges,
            ring,
            Some(&mut slanted),
        )
    } else {
        let outside = |t: u32| with_slivers.binary_search(&t).is_ok();
        let kept: Vec<u32> = tris.iter().copied().filter(|&t| !outside(t)).collect();
        boundary_with(
            cx,
            &kept,
            &|t| in_group_tri(t) && !outside(t),
            probe.axis,
            probe.origin,
            edges,
            ring,
            Some(&mut slanted),
        )
    };
    // An arc that ends against planes that cut it obliquely (not in a circle, not in a line along
    // its axis) has chains of edges for ends, which only the cuts say: see [`analyse_arc_cuts`].
    let mut oblique = false;
    let ends = match first {
        Some(ends) => {
            trimmed = std::mem::take(&mut with_slivers);
            ends
        }
        None => match slivers_of(cx, &members, &slanted) {
            // Slivers of another surface merged into the regions of the facets, with corners
            // that the tolerance let pass: a cylinder if they are left out.
            Some(more) => {
                let mut loose = more;
                loose.extend_from_slice(&with_slivers);
                loose.sort_unstable();
                loose.dedup();
                let ends = {
                    let outside = |t: u32| loose.binary_search(&t).is_ok();
                    let kept: Vec<u32> = tris.iter().copied().filter(|&t| !outside(t)).collect();
                    boundary(
                        cx,
                        &kept,
                        &|t| in_group_tri(t) && !outside(t),
                        probe.axis,
                        probe.origin,
                        edges,
                        ring,
                    )?
                };
                trimmed = loose;
                ends
            }
            None if !ring && !slanted.is_empty() && with_slivers.is_empty() => {
                oblique = true;
                boundary(
                    cx,
                    &tris,
                    &in_group_tri,
                    probe.axis,
                    probe.origin,
                    edges,
                    true,
                )?
            }
            None => return None,
        },
    };
    // Where another surface cuts the group: a tilted plane (the end of a pin cut at an angle),
    // or the rim of a hole, the facets of which have to be found as well.
    let owned = |t: u32| {
        let r = cx.regions.region_of[t as usize] as usize;
        r < planar && taken[r]
    };
    let loops = if oblique {
        analyse_arc_cuts(cx, &ends.cuts, probe.axis, &owned)?
    } else {
        analyse_cuts(cx, &ends.cuts, probe.axis, probe.origin, &owned)?
    };
    let rings = ends.rings;
    if rings.len() + loops.winding + loops.chains != 2 {
        return None; // a cylinder ends at exactly two heights, or curves that go round it
    }
    let mut uneven = std::mem::take(&mut scratch.uneven);
    uneven.sort_unstable();
    uneven.dedup();
    for y in uneven {
        if !members.contains(&y)
            && !scratch.trims.iter().any(|t| t.region == y)
            && let Some(trim) = slivers(cx, &fit, y)
        {
            scratch.trims.push(trim);
        }
    }
    if !trimmed.is_empty() {
        // The group is a cylinder only with the slivers out of its facets, which they are not
        // yet: it is looked for again when they are (see `Trim`).
        let mut regions: Vec<u32> = trimmed
            .iter()
            .map(|&t| cx.regions.region_of[t as usize])
            .collect();
        regions.sort_unstable();
        regions.dedup();
        for region in regions {
            let triangles = trimmed
                .iter()
                .copied()
                .filter(|&t| cx.regions.region_of[t as usize] == region)
                .collect();
            scratch.trims.push(Trim { region, triangles });
        }
        return None;
    }
    let lowest = rings.first().map_or(0.0, |r| r.height);
    let mut cylinder = probe;
    cylinder.concave = concave;
    let cylinder = finish(cylinder, lowest, tolerance, ring);
    // The rings, measured from the origin the cylinder now has.
    let rings = rings
        .into_iter()
        .map(|r| Ring {
            height: r.height - lowest,
            ..r
        })
        .collect();
    Some(Found {
        members,
        triangles: Vec::new(),
        surface: Curved::Cylinder(cylinder),
        rings,
        crossed: loops.sides.clone(),
        sides: loops.sides.into_iter().chain(loops.chain_sides).collect(),
    })
}

/// The unit axis along `sum`, turned so that its largest component is positive:
/// the sign of an axis is arbitrary, this makes it a stable one.
pub(crate) fn axis_of(sum: [f64; 3]) -> Option<[f64; 3]> {
    let axis = normalised(sum)?;
    let largest = (0..3)
        .max_by(|&i, &j| axis[i].abs().total_cmp(&axis[j].abs()))
        .expect("three axes");
    Some(if axis[largest] < 0.0 {
        axis.map(|x| -x)
    } else {
        axis
    })
}

fn normalised(v: [f64; 3]) -> Option<[f64; 3]> {
    let length = norm(v);
    (length > 0.0 && length.is_finite()).then(|| v.map(|x| x / length))
}

/// What a group may have along its boundary besides the circles of its rings.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edges {
    /// Tangent lines against a plane parallel to the axis (a cylinder).
    Cylinder,
    /// As `Cylinder` for a part of a ring, which ends along the axis: its end must be a line
    /// along the axis with a flat face across, not any edge that has a triangle across.
    Arc,
    /// As `Arc`, and the end may also be against loose triangles that leave the circle of the group (its corner off the circle
    /// by more than four tolerances): the surface does not go on there, as it does where the next triangles are on the
    /// circle. The fillet of another radius that an arc runs into is meshed so (see [`arcs_in`]).
    LooseArc,
    /// As `Cylinder`, but the chords of a ring need not lie on a circle about the axis: the
    /// wall of a free-form outline, which ends at two heights in curves of any shape.
    Wall,
    /// Chords that lie in a plane through the axis, along the profile: where a part
    /// of a ring (a quarter of a torus at a rounded corner) ends.
    Band,
    /// As `Band`, and a cone may also end against a flat face along a straight edge
    /// that is not along the profile: the miter where the chamfer of an arc meets the
    /// chamfer of the straight wall that follows it at an angle (the intersection of
    /// a cone and a plane is a conic, which the mesh has as a short chain of chords).
    Cone,
    /// As `Cone`, and where the faces are allowed chords it may also end against loose triangles along any edge, as a
    /// torus does: for a cone that `Cone` does not take (see `bands`).
    LooseCone,
    /// As `Band`, and a flat face parallel to the axis may be across any edge, not only across
    /// one along the profile: the wall of the slot that opens a bore, whose edge with a wall of
    /// zigzag triangles runs a little slantwise because the rows of nodes are not at the same
    /// angles on the two sides.
    Strip,
    /// As `Wall`, for a free-form wall found by marching over the triangles: its ends are
    /// curves of any shape, and where it does not end in a ring it ends along lines parallel
    /// to the axis (against a plane parallel to it, or against another wall), whatever the
    /// triangle across leans like.
    Outline,
    /// As `Cone` for a torus, which with chords may also end against loose triangles along any edge: the wall of a
    /// hole that cuts it.
    Torus,
    /// Anything: a patch of a sphere is bounded by arcs of circles that have no
    /// common axis.
    Free,
}

/// Where a group of facets ends.
pub(crate) struct Ends {
    /// The rings, lowest first.
    pub rings: Vec<Ring>,
    /// The triangle across every other edge that is not a tangent plane's line,
    /// with the middle of that edge.
    pub sides: Vec<(u32, [f64; 3])>,
    /// The part of `sides` that only a torus may have: the loose triangles across the edges that are not along its
    /// profile, with the middle of each edge (see [`Edges::Torus`]).
    pub walls: Vec<(u32, [f64; 3])>,
    /// The edges that are neither a chord of a ring nor anything the kind of group allows
    /// (only when the caller asked for them: see [`boundary`]).
    pub cuts: Vec<Cut>,
    /// The chords that make each ring (the two corners of every one), in the order of `rings`.
    pub ring_chords: Vec<Vec<[u32; 2]>>,
}

/// An edge of the boundary of a group of facets that is not a chord of a ring: a straight edge
/// along the axis (a tangent plane, the next facet), or where another surface cuts the group,
/// along a curve of its own (the saddle where two cylinders cross, the ellipse where a tilted
/// plane cuts one). The corners of its two ends lie on both surfaces.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Cut {
    /// The triangle across the edge.
    pub across: u32,
    /// The two corners of the edge, as vertices of the mesh.
    pub ends: [u32; 2],
    /// A kind of edge that a group may have whatever the curve it is on: along the axis or the
    /// profile. The others only make a cut if they close into loops (see [`analyse_cuts`]).
    pub fine: bool,
}

/// What the cuts of a group make: closed loops of edges where other surfaces meet it.
#[derive(Debug, Default)]
pub(crate) struct Loops {
    /// How many go once round the axis. They are ends of the group, like its rings: a cylinder
    /// that goes all round has two of them in all.
    pub winding: usize,
    /// The triangles across the cuts that are not part of one flat face: facets of other
    /// surfaces, which have to be found as well for the group to be a face.
    pub sides: Vec<u32>,
    /// How many ends of an arc are curves of their own (see [`analyse_arc_cuts`]).
    pub chains: usize,
    /// The part of the triangles across those ends that are no flat face (they are `sides`, but no
    /// hole is drilled across the group there: nothing to look for beyond them).
    pub chain_sides: Vec<u32>,
}

/// Sorts the edges of a group of facets that are not chords of rings (`cuts`) into loops about
/// `axis`, and says what lies across them.
///
/// The fine edges that hang off the rest (a straight edge along the axis from a ring to the rim
/// of a hole: it ends in a vertex that nothing else touches) are what a group of facets has
/// anyway, and are left out. What remains must be loops, where another surface cuts the group:
/// every vertex has two edges, or the group is not a surface that ends in curves it can describe.
/// A loop goes once round the axis (an end of the group, like a ring) or not at all (a hole);
/// anything else is refused. What lies across a loop is either one flat face that is neither
/// perpendicular nor parallel to the axis (a tilted plane cuts a cylinder along an ellipse),
/// taking every edge of the loop, or other triangles, which are `sides` for [`crate::shapes`] to
/// confirm. A flat face that `owned` says another surface took is not flat for this purpose: it is
/// one of those.
pub(crate) fn analyse_cuts(
    cx: &Context,
    cuts: &[Cut],
    axis: [f64; 3],
    origin: [f64; 3],
    owned: &dyn Fn(u32) -> bool,
) -> Option<Loops> {
    let mut loops = Loops::default();
    if cuts.iter().all(|c| c.fine) {
        return Some(loops);
    }
    // The cuts at every vertex (found by search in a sorted list: a boundary that is no loop is
    // refused, and it is the common case); fine edges that dangle are taken away until none is
    // left.
    let mut incident: Vec<(u32, u32)> = Vec::with_capacity(2 * cuts.len());
    for (k, cut) in cuts.iter().enumerate() {
        incident.extend(cut.ends.map(|v| (v, k as u32)));
    }
    incident.sort_unstable();
    let at = |v: u32| {
        let low = incident.partition_point(|&(x, _)| x < v);
        let high = incident.partition_point(|&(x, _)| x <= v);
        &incident[low..high]
    };
    let mut left = vec![true; cuts.len()];
    let degree = |left: &[bool], v: u32| at(v).iter().filter(|&&(_, k)| left[k as usize]).count();
    let mut pending: Vec<usize> = (0..cuts.len()).filter(|&k| cuts[k].fine).collect();
    while let Some(k) = pending.pop() {
        if !left[k] || !cuts[k].ends.iter().any(|&v| degree(&left, v) == 1) {
            continue;
        }
        left[k] = false;
        // The edges at the other end may dangle now.
        for v in cuts[k].ends {
            pending.extend(
                at(v)
                    .iter()
                    .map(|&(_, j)| j as usize)
                    .filter(|&j| left[j] && cuts[j].fine),
            );
        }
    }
    let remaining: Vec<usize> = (0..cuts.len()).filter(|&k| left[k]).collect();
    if remaining
        .iter()
        .any(|&k| cuts[k].ends.iter().any(|&v| degree(&left, v) != 2))
    {
        return None; // an open chain, or where several meet
    }
    let (perpendicular, parallel) = (PLANE_ANGLE.cos(), PLANE_ANGLE.sin());
    let (u, v) = frame_of(axis);
    let angle = |p: [f64; 3]| {
        let r = sub(p, origin);
        dot(r, v).atan2(dot(r, u))
    };
    let planar = cx.regions.planes.len() as u32;
    let mut done = vec![false; cuts.len()];
    for &first in &remaining {
        if done[first] {
            continue;
        }
        // Walk the loop from this cut, to see how far round the axis it goes.
        let mut members: Vec<usize> = Vec::new();
        let mut corners: Vec<u32> = vec![cuts[first].ends[0]];
        let (mut k, mut vertex) = (first, cuts[first].ends[0]);
        loop {
            done[k] = true;
            members.push(k);
            let [a, b] = cuts[k].ends;
            vertex = if a == vertex { b } else { a };
            corners.push(vertex);
            let next = at(vertex)
                .iter()
                .map(|&(_, j)| j as usize)
                .find(|&j| left[j] && j != k)?;
            if done[next] {
                break;
            }
            k = next;
        }
        if corners.first() != corners.last() {
            return None;
        }
        let mut turned = 0.0;
        for w in corners.windows(2) {
            let (pa, pb) = (cx.positions[w[0] as usize], cx.positions[w[1] as usize]);
            let mut step = angle(pb) - angle(pa);
            if step > std::f64::consts::PI {
                step -= std::f64::consts::TAU;
            } else if step <= -std::f64::consts::PI {
                step += std::f64::consts::TAU;
            }
            turned += step;
        }
        match (turned / std::f64::consts::TAU).round() as i64 {
            0 => {}
            1 | -1 => loops.winding += 1,
            _ => return None,
        }
        // What lies across: one flat face (a plane cutting), or whatever it is, which has to be
        // found as a surface of its own.
        let flat_of = |t: u32| {
            let r = cx.regions.region_of[t as usize];
            (r < planar && !owned(t)).then_some(r)
        };
        let flat_region = |k: usize| flat_of(cuts[k].across);
        let first_flat = flat_region(members[0]);
        let one_plane =
            first_flat.is_some() && members.iter().all(|&k| flat_region(k) == first_flat);
        if let (true, Some(r)) = (one_plane, first_flat) {
            let along = dot(cx.regions.planes[r as usize].normal, axis).abs();
            if along >= perpendicular || along <= parallel {
                return None;
            }
        } else {
            // What is flat across is a face as it is (the chord of a ring against the plane that
            // ends the cylinder, a cut against a plane that cuts it); what is not is to be found.
            loops.sides.extend(
                members
                    .iter()
                    .map(|&k| cuts[k].across)
                    .filter(|&t| flat_of(t).is_none()),
            );
        }
    }
    loops.sides.sort_unstable();
    loops.sides.dedup();
    Some(loops)
}

/// The ends of a group that are no ledge: its rings that are not the edge of a flat face square to the axis, and the
/// loops and chains that go round it or end it.
fn real_ends(rings: &[Ring], loops: &Loops) -> usize {
    rings.iter().filter(|r| !r.plane_across).count() + loops.winding + loops.chains
}

/// Does a wall that has `ends` ends in all have too many or too few of them? A wall has two ends (more where a rib or a
/// step cuts it: a ring at every height it is cut at, each against a flat face), and at most two that are no ledge. One
/// that has nothing but flat faces round it is the pieces of two walls that a step separates (a bore through a plate and
/// the part above it), which are two faces.
pub(crate) fn wrong_ends(ends: usize, rings: &[Ring], loops: &Loops) -> bool {
    let real = real_ends(rings, loops);
    ends < 2 || real > 2 || ends > 2 && real == 0
}

/// The smallest cosine of the angle between a triangle across a cut of `chain` and the triangle of
/// the group on the other side of the same edge: 1 where the two surfaces are smooth, the cosine
/// of the crease where they are not.
fn crease_along(cx: &Context, cuts: &[Cut], chain: &[usize]) -> f64 {
    let mut least = 1.0f64;
    for &k in chain {
        let Cut { across, ends, .. } = cuts[k];
        let key = [ends[0].min(ends[1]), ends[0].max(ends[1])];
        let edge = cx.topology.sides[across as usize]
            .iter()
            .map(|side| side.0 as usize)
            .find(|&e| cx.topology.edges[e] == key);
        if let Some(e) = edge {
            let [x, y] = cx.topology.edge_triangles[e];
            let own = if x == across { y } else { x };
            let (a, b) = (cx.triangle_normal(across), cx.triangle_normal(own));
            least = least.min(dot(a, b));
        }
    }
    least
}

/// Are the flat regions across the end of an arc (`regions`, each with how many edges of `chain`
/// it has) the facets of another surface that meets the arc at a mitre? See
/// [`MIN_ACROSS_TURN_COS`].
fn is_another_surface_across(
    cx: &Context,
    cuts: &[Cut],
    chain: &[usize],
    regions: &[(u32, usize)],
) -> bool {
    let normals: Vec<[f64; 3]> = regions
        .iter()
        .map(|&(r, _)| cx.regions.planes[r as usize].normal)
        .collect();
    let turn = normals
        .iter()
        .any(|&a| normals.iter().any(|&b| dot(a, b) < MIN_ACROSS_TURN_COS));
    turn && crease_along(cx, cuts, chain) < MITRE_CREASE_COS
}

/// What the cuts of an ARC make: the ends where it is cut by a surface that does not meet it in a
/// circle, an arc of an ellipse where a tilted plane cuts it, the curve where another surface does.
///
/// An arc ends in two lines along its axis, against flat faces tangent to it (`fine` cuts), and
/// between them in two ends of its own: a circle (a ring of chords at one height, see
/// [`Ends::rings`]) or a chain of edges that are not fine, which runs from the end of one line to
/// the end of the other. Each chain is an end of the arc (`chains`): the B-rep writes the curve of
/// each as a B-spline through its corners. What is across a chain is one flat face that is neither
/// perpendicular nor parallel to the axis (a plane cutting the cylinder: the edge is an arc of an
/// ellipse), or triangles that are no flat face, which are `chain_sides` for [`crate::shapes`] to
/// confirm.
///
/// `None` for what is not that: a chain that does not start and end at a line along the axis, one
/// where several meet, a closed loop (a hole in the arc: an arc is refused with one), and an end
/// whose neighbours are several flat faces or flat faces and other triangles. The facets of a
/// sphere beside one of its strips are flat regions of their own, one beside another: a strip of
/// them is no cylinder, and what lies across its ends says so. Flat regions that turn away from one
/// another and crease away from the arc, as the facets of the next fillet do at a mitre, are
/// `chain_sides` all the same (see [`MIN_ACROSS_TURN_COS`]).
pub(crate) fn analyse_arc_cuts(
    cx: &Context,
    cuts: &[Cut],
    axis: [f64; 3],
    owned: &dyn Fn(u32) -> bool,
) -> Option<Loops> {
    let mut loops = Loops::default();
    let mut incident: Vec<(u32, u32)> = Vec::with_capacity(2 * cuts.len());
    for (k, cut) in cuts.iter().enumerate() {
        incident.extend(cut.ends.map(|v| (v, k as u32)));
    }
    incident.sort_unstable();
    let at = |v: u32| {
        let low = incident.partition_point(|&(x, _)| x < v);
        let high = incident.partition_point(|&(x, _)| x <= v);
        &incident[low..high]
    };
    let slanted = |k: usize| !cuts[k].fine;
    let degree = |v: u32| at(v).iter().filter(|&&(_, k)| slanted(k as usize)).count();
    let planar = cx.regions.planes.len() as u32;
    let flat = |t: u32| {
        let r = cx.regions.region_of[t as usize];
        (r < planar && !owned(t)).then_some(r)
    };
    let (perpendicular, parallel) = (PLANE_ANGLE.cos(), PLANE_ANGLE.sin());
    let mut done = vec![false; cuts.len()];
    // From the end of a chain walked so far (`v`, reached by cut `e`) to the end of the chain.
    let walk =
        |mut v: u32, mut e: usize, chain: &mut Vec<usize>, done: &mut Vec<bool>| -> Option<u32> {
            loop {
                match degree(v) {
                    1 => return Some(v),
                    2 => {
                        let next = at(v)
                            .iter()
                            .map(|&(_, k)| k as usize)
                            .find(|&k| slanted(k) && k != e)?;
                        if done[next] {
                            return None; // all the way round: a loop, not an end
                        }
                        done[next] = true;
                        chain.push(next);
                        let [a, b] = cuts[next].ends;
                        v = if a == v { b } else { a };
                        e = next;
                    }
                    _ => return None, // where several meet
                }
            }
        };
    for first in (0..cuts.len()).filter(|&k| slanted(k)) {
        if done[first] {
            continue;
        }
        done[first] = true;
        let mut chain = vec![first];
        let [a, b] = cuts[first].ends;
        let (start, finish) = (
            walk(a, first, &mut chain, &mut done)?,
            walk(b, first, &mut chain, &mut done)?,
        );
        // Each end of the chain is where a line along the axis goes off.
        let meets_a_line = |v: u32| at(v).iter().any(|&(_, k)| cuts[k as usize].fine);
        if start == finish || !meets_a_line(start) || !meets_a_line(finish) {
            return None;
        }
        loops.chains += 1;
        let across: Vec<u32> = chain.iter().map(|&k| cuts[k].across).collect();
        let (flats, others): (Vec<u32>, Vec<u32>) =
            across.iter().partition(|&&t| flat(t).is_some());
        match (flats.first(), others.is_empty()) {
            // flat faces all along the chain, each cutting the cylinder obliquely
            (Some(_), true) => {
                // The flat faces across the chain and how many of its edges each has. One is a plane
                // cutting the cylinder. Several are planes that meet in a crease on the arc (a
                // rounded wall that ends against two chamfers) only if each is a cut of its own, a
                // good few edges of the chain: the facets of a sphere beside one of its strips are
                // flat regions one beside another with an edge or two each, and a strip of them is
                // no cylinder (a first version that took them for ends found 241 bogus arcs on a
                // dome, see `doc/design/walls-design.md` 4.4).
                let mut regions: Vec<u32> =
                    flats.iter().map(|&t| flat(t)).collect::<Option<_>>()?;
                regions.sort_unstable();
                let mut runs: Vec<(u32, usize)> = Vec::new();
                for &region in &regions {
                    match runs.last_mut() {
                        Some((r, n)) if *r == region => *n += 1,
                        _ => runs.push((region, 1)),
                    }
                }
                if runs.len() > 1 && runs.iter().any(|&(_, n)| n < MIN_CUT_EDGES) {
                    // Unless they are the facets of another surface that meets the arc here (the
                    // mitre of two fillets), which is found as a surface of its own.
                    if !is_another_surface_across(cx, cuts, &chain, &runs) {
                        return None;
                    }
                    loops.chain_sides.extend(across);
                    continue;
                }
                for &(region, _) in &runs {
                    let along = dot(cx.regions.planes[region as usize].normal, axis).abs();
                    // A plane along the axis is a line, never the end of a chain. One across it
                    // is a ring and stays one (`boundary`), except as a stretch of a chain that
                    // goes on into a tilted plane (a chamfer that ends half way along the arc: a
                    // circle and an ellipse that meet at a node).
                    if along <= parallel || (along >= perpendicular && runs.len() == 1) {
                        return None;
                    }
                }
            }
            // no flat face: what is there has to be found as a surface of its own
            (None, _) => loops.chain_sides.extend(others),
            _ => return None,
        }
    }
    loops.chain_sides.sort_unstable();
    loops.chain_sides.dedup();
    Some(loops)
}

/// Is a group that has fewer ends than a band (`rings + winding + chains` is below two: its rings go
/// on into its cuts, so its whole boundary is one closed loop) a face of its own bounded by that
/// loop? Only if every edge of the loop is justified by what lies across it: a flat face that
/// another surface has not taken, and for a slanted edge a flat face that has at least
/// `MIN_CUT_EDGES` edges of the loop, however many flat faces there are (a plane that cuts a
/// surface has a good few edges of its curve; a facet of a sphere or a torus beside a strip has one
/// or two, and a strip of them is no cylinder: see [`analyse_arc_cuts`]). Loose triangles across
/// any edge, or a surface that is not found yet, say no.
pub(crate) fn is_a_patch_between_flat_faces(
    cx: &Context,
    cuts: &[Cut],
    loops: &Loops,
    owned: &dyn Fn(u32) -> bool,
) -> bool {
    if !loops.chain_sides.is_empty() || !loops.sides.is_empty() {
        return false;
    }
    let planar = cx.regions.planes.len() as u32;
    let flat = |t: u32| {
        let r = cx.regions.region_of[t as usize];
        (r < planar && !owned(t)).then_some(r)
    };
    let mut slanted: Vec<u32> = Vec::new();
    for cut in cuts {
        match flat(cut.across) {
            None => return false,
            Some(r) if !cut.fine => slanted.push(r),
            Some(_) => {}
        }
    }
    slanted.sort_unstable();
    let mut run = 0usize;
    for (k, &r) in slanted.iter().enumerate() {
        run = if k > 0 && slanted[k - 1] == r {
            run + 1
        } else {
            1
        };
        let last = k + 1 == slanted.len() || slanted[k + 1] != r;
        if last && run < MIN_CUT_EDGES {
            return false;
        }
    }
    !slanted.is_empty()
}

/// The rings a group of facets ends at, lowest first, and what else it borders.
///
/// Every edge of the group that borders another triangle must be a chord of a ring
/// (both its ends at one height along the axis) or what `edges` allows: a tangent
/// line against a plane parallel to the axis (a cylinder), a chord in a plane through
/// the axis (a part of a ring), anything (a sphere). A chord of a ring is the edge of
/// a circle whatever lies across it: a plane perpendicular to the axis, or a ring of
/// facets of another curved surface, which the caller has to find too. Anything else
/// makes it `None`.
///
/// With `cuts` an edge that is none of these (and that `edges` would refuse) is not an error: it is
/// where another surface cuts the group, and is listed in [`Ends::cuts`] for [`analyse_cuts`].
pub(crate) fn boundary(
    cx: &Context,
    tris: &[u32],
    in_group: &dyn Fn(u32) -> bool,
    axis: [f64; 3],
    origin: [f64; 3],
    edges: Edges,
    cuts: bool,
) -> Option<Ends> {
    boundary_with(cx, tris, in_group, axis, origin, edges, cuts, None)
}

/// [`boundary`], which with `slanted` does not stop at the first edge that is neither along the
/// axis nor round it but collects the triangles of the group that have one (and then finds
/// nothing).
#[allow(clippy::too_many_arguments)]
fn boundary_with(
    cx: &Context,
    tris: &[u32],
    in_group: &dyn Fn(u32) -> bool,
    axis: [f64; 3],
    origin: [f64; 3],
    edges: Edges,
    cuts: bool,
    mut slanted: Option<&mut Vec<u32>>,
) -> Option<Ends> {
    let (perpendicular, parallel) = (PLANE_ANGLE.cos(), PLANE_ANGLE.sin());
    // Four times the noise of the numbers: `cx.tolerance` is units in the last place of the largest coordinate (see
    // `planar::tolerance`), a limit that the data give and no length in millimetres.
    let gap = 4.0 * cx.tolerance;
    let (u, v) = frame_of(axis);
    let rho = |p: [f64; 3]| {
        let r = sub(p, origin);
        let h = dot(r, axis);
        norm([r[0] - h * axis[0], r[1] - h * axis[1], r[2] - h * axis[2]])
    };
    let azimuth = |p: [f64; 3]| {
        let r = sub(p, origin);
        dot(r, v).atan2(dot(r, u))
    };
    // (height, distance from the axis, triangle across, is it a plane perpendicular, the ends)
    let mut chords: Vec<(f64, f64, u32, bool, [u32; 2])> = Vec::new();
    let mut sides: Vec<(u32, [f64; 3])> = Vec::new();
    let mut walls: Vec<(u32, [f64; 3])> = Vec::new();
    let mut cut_list: Vec<Cut> = Vec::new();
    for &t in tris {
        for side in 0..3 {
            let e = cx.topology.sides[t as usize][side].0 as usize;
            let [x, y] = cx.topology.edge_triangles[e];
            let other = if x == t { y } else { x };
            if in_group(other) {
                continue;
            }
            let c = dot(cx.normal_of(other), axis).abs();
            let [a, b] = cx.topology.edges[e];
            let (pa, pb) = (cx.positions[a as usize], cx.positions[b as usize]);
            let (ha, hb) = (dot(sub(pa, origin), axis), dot(sub(pb, origin), axis));
            if (ha - hb).abs() <= gap {
                // Across a ring there is a plane perpendicular to the axis or facets of
                // another curved surface, which the caller has to find too.
                chords.push((
                    (ha + hb) / 2.0,
                    (rho(pa) + rho(pb)) / 2.0,
                    other,
                    c >= perpendicular,
                    [a, b],
                ));
                continue;
            }
            let middle = std::array::from_fn(|i| (pa[i] + pb[i]) / 2.0);
            match edges {
                Edges::Cylinder | Edges::Wall | Edges::Arc | Edges::LooseArc => {
                    // A tangent plane is a flat face that touches along a line of the surface,
                    // along the axis. At the end of an arc nothing else will do: a loose
                    // triangle across, or an edge that slants (the fan of triangles round an
                    // opening), is where the surface goes on, and the arc is part of a larger
                    // group that has not been found whole; unless the loose triangles leave the
                    // circle of the arc (`LooseArc`): the surface ends there.
                    let tangent = c <= parallel
                        && (!matches!(edges, Edges::Arc | Edges::LooseArc) || {
                            let turn = (azimuth(pa) - azimuth(pb)).abs();
                            let turn = turn.min(std::f64::consts::TAU - turn);
                            let flat = (cx.regions.region_of[other as usize] as usize)
                                < cx.regions.planes.len();
                            let leaves = edges == Edges::LooseArc
                                && cx.triangles[other as usize]
                                    .into_iter()
                                    .find(|&v| v != a && v != b)
                                    .is_some_and(|v| {
                                        (rho(cx.positions[v as usize]) - rho(pa)).abs() > gap
                                    });
                            (flat || leaves) && rho(pa).max(rho(pb)) * turn <= gap
                        });
                    if !tangent {
                        if cuts {
                            cut_list.push(Cut {
                                across: other,
                                ends: [a, b],
                                fine: false,
                            });
                            continue;
                        }
                        if let Some(list) = slanted.as_deref_mut() {
                            list.push(t);
                            continue;
                        }
                        return None; // neither a ring nor a tangent line
                    }
                    if cuts {
                        cut_list.push(Cut {
                            across: other,
                            ends: [a, b],
                            fine: true,
                        });
                    }
                }
                Edges::Band | Edges::Cone | Edges::LooseCone | Edges::Torus | Edges::Strip => {
                    // A chord of the profile: both ends at one angle round the axis.
                    let turn = (azimuth(pa) - azimuth(pb)).abs();
                    let turn = turn.min(std::f64::consts::TAU - turn);
                    let along_profile = rho(pa).max(rho(pb)) * turn <= gap;
                    // A cone may also end against a flat face along any straight edge, and a torus (or a cone that
                    // `Edges::LooseCone` asks for) against loose triangles too.
                    let flat =
                        (cx.regions.region_of[other as usize] as usize) < cx.regions.planes.len();
                    let loose = matches!(edges, Edges::Torus | Edges::LooseCone)
                        && cx.regions.region_of[other as usize] == FREE;
                    let beside_a_wall = edges == Edges::Strip && flat && c <= parallel;
                    let on_a_face =
                        matches!(edges, Edges::Cone | Edges::LooseCone | Edges::Torus) && flat;
                    if !(along_profile || on_a_face || loose || beside_a_wall) {
                        if cuts {
                            cut_list.push(Cut {
                                across: other,
                                ends: [a, b],
                                fine: false,
                            });
                            continue;
                        }
                        return None;
                    }
                    if cuts {
                        cut_list.push(Cut {
                            across: other,
                            ends: [a, b],
                            fine: true,
                        });
                    }
                    sides.push((other, middle));
                    if loose && !along_profile {
                        walls.push((other, middle));
                    }
                }
                Edges::Outline => {
                    let turn = (azimuth(pa) - azimuth(pb)).abs();
                    let turn = turn.min(std::f64::consts::TAU - turn);
                    if rho(pa).max(rho(pb)) * turn > gap {
                        return None; // neither a ring nor a line along the axis
                    }
                    sides.push((other, middle));
                }
                Edges::Free => sides.push((other, middle)),
            }
        }
    }
    if slanted.as_deref().is_some_and(|list| !list.is_empty()) {
        return None;
    }
    if chords.is_empty()
        && cut_list.iter().all(|c| c.fine)
        && (edges != Edges::Free || sides.is_empty())
    {
        return None;
    }
    chords.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The rings, each with the chords (a range of `chords`) that make it.
    let mut rings: Vec<Ring> = Vec::new();
    let mut made_of: Vec<std::ops::Range<usize>> = Vec::new();
    let mut count = 0usize;
    for (k, &(h, rho, across, plane, _)) in chords.iter().enumerate() {
        match rings.last_mut() {
            Some(ring) if (h - ring.height).abs() <= gap => {
                // The corners of a ring of a cone sit on the curve where two surfaces meet, which an exporter writes as its own
                // approximation of it (a few thousandths of a millimetre off both): the march of `bands` lets them be
                // `boundary_tolerance` off the cone (its `edge_limit`), so the ring is one circle to that, not to four tolerances.
                let apart = if matches!(edges, Edges::Cone | Edges::LooseCone) {
                    cx.regions.boundary_tolerance.max(gap)
                } else {
                    gap
                };
                if !matches!(edges, Edges::Wall | Edges::Outline) && (rho - ring.rho).abs() > apart
                {
                    return None; // not one circle
                }
                ring.height = (ring.height * count as f64 + h) / (count + 1) as f64;
                ring.rho = (ring.rho * count as f64 + rho) / (count + 1) as f64;
                count += 1;
                if plane {
                    ring.plane_across = true;
                } else {
                    ring.neighbours.push(across);
                }
                made_of.last_mut().expect("a ring has chords").end = k + 1;
            }
            _ => {
                count = 1;
                rings.push(Ring {
                    height: h,
                    rho,
                    neighbours: if plane { Vec::new() } else { vec![across] },
                    plane_across: plane,
                });
                made_of.push(k..k + 1);
            }
        }
    }
    // Where there are cuts in the boundary, a run of chords that lies level may be one of them: a
    // cut is level by chance where it is at its highest or lowest, or where it is flat enough for
    // the tolerance of a big model. A ring is a closed circle, or an arc of a few chords that ends
    // where the edge turns into a line along the axis or meets a corner, not one that goes on in
    // a cut. Taking one away may free the next.
    if cuts && cut_list.iter().any(|c| !c.fine) {
        loop {
            let continuing: HashSet<u32> = cut_list
                .iter()
                .filter(|c| !c.fine)
                .flat_map(|c| c.ends)
                .collect();
            let mut moved = false;
            let mut i = 0;
            while i < rings.len() {
                // The vertices where a run of chords ends: they have one chord of the group.
                let mut uses: HashMap<u32, u32> = HashMap::new();
                for chord in &chords[made_of[i].clone()] {
                    for v in chord.4 {
                        *uses.entry(v).or_insert(0) += 1;
                    }
                }
                let goes_on = uses.iter().any(|(v, &n)| n == 1 && continuing.contains(v));
                if made_of[i].len() < MIN_FACETS_ARC || goes_on {
                    cut_list.extend(chords[made_of.remove(i)].iter().map(
                        |&(_, _, across, _, ends)| Cut {
                            across,
                            ends,
                            fine: false,
                        },
                    ));
                    rings.remove(i);
                    moved = true;
                } else {
                    i += 1;
                }
            }
            if !moved {
                break;
            }
        }
    }
    for ring in &mut rings {
        ring.neighbours.sort_unstable();
        ring.neighbours.dedup();
    }
    sides.sort_by_key(|&(t, _)| t);
    sides.dedup_by_key(|&mut (t, _)| t);
    let ring_chords = made_of
        .iter()
        .map(|range| chords[range.clone()].iter().map(|c| c.4).collect())
        .collect();
    Some(Ends {
        rings,
        sides,
        walls,
        cuts: cut_list,
        ring_chords,
    })
}

/// The rings of a wall as they count for its ends. Rings that the straight edges along the axis join (the cuts that are
/// `fine`) into one closed loop that goes once round the axis are one end, as a ring that goes all round is: the top of a
/// peg with a notch is an arc at one height and an arc at another, joined by the two walls of the step, and the peg
/// has two ends, not three. A loop that does not go round (the arcs at the top and at the foot of a wall that a flat
/// face cuts, joined by its two edges) is no such end, and its rings stay as they are. Each joined loop is given as
/// one ring that is a ledge only if all of its rings are.
pub(crate) fn counted_rings(
    positions: &[[f64; 3]],
    (axis, origin): ([f64; 3], [f64; 3]),
    ends: &Ends,
) -> Vec<Ring> {
    let lines: Vec<[u32; 2]> = ends
        .cuts
        .iter()
        .filter(|c| c.fine)
        .map(|c| c.ends)
        .collect();
    if lines.is_empty() || ends.rings.len() < 2 {
        return ends.rings.clone();
    }
    // The graph of the chords of every ring and the lines: edge `k` is a chord of ring `owner[k]`, or a line.
    let mut edges: Vec<[u32; 2]> = Vec::new();
    let mut owner: Vec<Option<usize>> = Vec::new();
    for (ring, chords) in ends.ring_chords.iter().enumerate() {
        for &chord in chords {
            edges.push(chord);
            owner.push(Some(ring));
        }
    }
    for &line in &lines {
        edges.push(line);
        owner.push(None);
    }
    let mut at: HashMap<u32, Vec<usize>> = HashMap::new();
    for (k, edge) in edges.iter().enumerate() {
        for v in *edge {
            at.entry(v).or_default().push(k);
        }
    }
    let (u, v) = frame_of(axis);
    let angle = |vertex: u32| {
        let r = sub(positions[vertex as usize], origin);
        dot(r, v).atan2(dot(r, u))
    };
    let mut seen = vec![false; edges.len()];
    let mut joined: Vec<Vec<usize>> = Vec::new();
    for first in 0..edges.len() {
        if seen[first] || owner[first].is_none() {
            continue;
        }
        // Walk the loop from this chord: every corner of it has two edges, or it is no closed loop.
        let (mut k, mut vertex) = (first, edges[first][0]);
        let (mut turned, mut rings, mut closed) = (0.0, Vec::new(), true);
        loop {
            seen[k] = true;
            if let Some(ring) = owner[k] {
                rings.push(ring);
            }
            let [a, b] = edges[k];
            let next_vertex = if a == vertex { b } else { a };
            let mut step = angle(next_vertex) - angle(vertex);
            if step > std::f64::consts::PI {
                step -= std::f64::consts::TAU;
            } else if step <= -std::f64::consts::PI {
                step += std::f64::consts::TAU;
            }
            turned += step;
            vertex = next_vertex;
            let around = &at[&vertex];
            if around.len() != 2 {
                closed = false;
                break;
            }
            let next = if around[0] == k { around[1] } else { around[0] };
            if next == first {
                break;
            }
            if seen[next] {
                closed = false;
                break;
            }
            k = next;
        }
        rings.sort_unstable();
        rings.dedup();
        if closed && rings.len() >= 2 && (turned / std::f64::consts::TAU).round().abs() == 1.0 {
            joined.push(rings);
        }
    }
    let mut counted: Vec<Ring> = Vec::new();
    let mut taken = vec![false; ends.rings.len()];
    for group in &joined {
        let mut ring = ends.rings[group[0]].clone();
        ring.plane_across = group.iter().all(|&r| ends.rings[r].plane_across);
        counted.push(ring);
        for &r in group {
            taken[r] = true;
        }
    }
    counted.extend(
        ends.rings
            .iter()
            .enumerate()
            .filter(|&(r, _)| !taken[r])
            .map(|(_, ring)| ring.clone()),
    );
    counted
}

/// The origin goes to the lower end of the axis, and the axis, the centre and the
/// radius become round numbers where the numbers allow it.
///
/// A full ring pins its centre and radius down to a fraction of the noise of the
/// coordinates; an arc leaves the two correlated (the centre can slide along the
/// bisector while the radius follows), so it is rounded with a wider margin.
pub(crate) fn finish(mut cylinder: Cylinder, lowest: f64, tolerance: f64, ring: bool) -> Cylinder {
    let eps = if ring {
        tolerance / 8.0
    } else {
        tolerance / 2.0
    };
    cylinder.origin = std::array::from_fn(|i| cylinder.origin[i] + cylinder.axis[i] * lowest);
    // An axis along a coordinate axis is written exactly.
    let mut axis = cylinder.axis;
    for x in &mut axis {
        if x.abs() < 1e-9 {
            *x = 0.0;
        } else if (x.abs() - 1.0).abs() < 1e-9 {
            *x = x.signum();
        }
    }
    cylinder.axis = normalised(axis).unwrap_or(cylinder.axis);
    cylinder.radius = design(cylinder.radius, eps);
    if cylinder.axis.iter().filter(|x| **x == 0.0).count() == 2 {
        for x in &mut cylinder.origin {
            *x = design(*x, eps);
        }
    }
    cylinder.ref_dir = frame_of(cylinder.axis).0;
    cylinder
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::planar::grow as grow_planes;
    use crate::testutil::{
        Tri, holed_prism, polygon, prism, rounded_square, square_with_round_hole, uv_sphere,
    };

    #[test]
    fn a_wall_has_two_ends_and_a_ledge_for_every_flat_face_that_cuts_it() {
        let ring = |height: f64, flat: bool| Ring {
            height,
            rho: 1.0,
            neighbours: Vec::new(),
            plane_across: flat,
        };
        let loops = Loops::default();
        // The wall of a bore between two flat faces has two ends...
        assert!(!wrong_ends(2, &[ring(0.0, true), ring(9.0, true)], &loops));
        // ...a wall with a fillet at its foot and a flat face at its top has them too, and a rib across
        // the foot is a third one at its own height against a flat face (the top of the rib)...
        let foot = [ring(0.0, false), ring(4.0, true), ring(9.0, true)];
        assert!(!wrong_ends(3, &foot, &loops));
        // ...but a wall with nothing round it but flat faces at three heights is two walls that a step
        // separates, and one with more than two ends that are no ledge is the fragments of several.
        assert!(wrong_ends(
            3,
            &[ring(0.0, true), ring(3.0, true), ring(9.0, true)],
            &loops
        ));
        let fragments = [ring(0.0, false), ring(4.0, false), ring(9.0, false)];
        assert!(wrong_ends(3, &fragments, &loops));
        assert!(wrong_ends(1, &[ring(0.0, true)], &loops));
    }

    /// The `k`-th curved surface, which the test knows is a cylinder.
    fn cylinder_at(regions: &Regions, k: usize) -> Cylinder {
        let Curved::Cylinder(cylinder) = regions.curved[k] else {
            panic!("surface {k} is not a cylinder");
        };
        cylinder
    }

    fn regions_of(triangles: &[Tri]) -> Regions {
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = grow_planes(&mesh, &topology);
        crate::shapes::find(&mesh, &topology, &mut regions);
        regions
    }

    #[test]
    fn a_round_pin_is_one_cylinder_with_round_numbers() {
        let regions = regions_of(&prism(&polygon(32, 5.0, [10.0, 20.0], 0.3), 0.0, 12.0));
        assert_eq!(regions.curved.len(), 1);
        // two caps, and the 32 facets are now one cylinder
        assert_eq!(regions.planes.len(), 2 + 32);
        let c = cylinder_at(&regions, 0);
        assert_eq!(c.axis, [0.0, 0.0, 1.0]);
        assert!((c.radius - 5.0).abs() < 1e-5, "{}", c.radius);
        assert!((c.origin[0] - 10.0).abs() < 1e-5 && (c.origin[1] - 20.0).abs() < 1e-5);
        assert_eq!(c.origin[2], 0.0);
        assert!(!c.concave);
        let in_cylinder = regions
            .region_of
            .iter()
            .filter(|&&r| regions.is_curved(r))
            .count();
        assert_eq!(in_cylinder, 64);
    }

    #[test]
    fn a_round_hole_is_a_concave_cylinder() {
        let (outer, inner) = square_with_round_hole(20.0, 6, 6.0);
        let regions = regions_of(&holed_prism(&outer, &inner, 0.0, 8.0));
        assert_eq!(regions.curved.len(), 1);
        let c = cylinder_at(&regions, 0);
        assert!(c.concave);
        assert!((c.radius - 6.0).abs() < 1e-5, "{}", c.radius);
        assert!(c.origin[0].abs() < 1e-5 && c.origin[1].abs() < 1e-5);
    }

    #[test]
    fn a_rounded_corner_is_an_arc_of_a_cylinder() {
        let regions = regions_of(&prism(&rounded_square(20.0, 5.0, 6), 0.0, 10.0));
        assert_eq!(regions.curved.len(), 1, "{:?}", regions.planes.len());
        let c = cylinder_at(&regions, 0);
        assert!((c.radius - 5.0).abs() < 1e-5, "{}", c.radius);
        assert!((c.origin[0] - 15.0).abs() < 1e-5 && (c.origin[1] - 15.0).abs() < 1e-5);
        assert!(!c.concave);
        let facets = regions
            .region_of
            .iter()
            .filter(|&&r| regions.is_curved(r))
            .count();
        assert_eq!(facets, 12); // six quads
    }

    /// A plate 20 by 20 and 10 high whose upper right corner is an arc of radius 5 with a corner of
    /// the outline at each of `angles` (degrees, from 0 to 90).
    fn plate_with_arc_at(angles: &[f64]) -> Vec<Tri> {
        let (side, radius) = (20.0, 5.0);
        let c = side - radius;
        let mut profile = vec![[0.0, 0.0], [side as f32, 0.0]];
        for a in angles {
            let a = a.to_radians();
            profile.push([(c + radius * a.cos()) as f32, (c + radius * a.sin()) as f32]);
        }
        profile.push([0.0, side as f32]);
        prism(&profile, 0.0, 10.0)
    }

    #[test]
    fn the_facets_at_the_ends_of_an_arc_may_be_short() {
        // The angle of an arc is rarely a whole number of the steps an exporter cuts it in: steps of
        // 8 degrees end in a facet of 2, a quarter of the others (a third is the limit inside an arc).
        let mut angles: Vec<f64> = (0..=11).map(|k| 8.0 * f64::from(k)).collect();
        angles.push(90.0);
        let regions = regions_of(&plate_with_arc_at(&angles));
        assert_eq!(regions.curved.len(), 1);
        let c = cylinder_at(&regions, 0);
        assert!((c.radius - 5.0).abs() < 1e-5, "{}", c.radius);
        assert!((c.origin[0] - 15.0).abs() < 1e-5 && (c.origin[1] - 15.0).abs() < 1e-5);
        // Both ends short, and the cylinder takes every facet.
        let angles = [
            0.0, 2.0, 10.0, 18.0, 26.0, 34.0, 42.0, 50.0, 58.0, 66.0, 74.0, 82.0, 88.0, 90.0,
        ];
        let regions = regions_of(&plate_with_arc_at(&angles));
        assert_eq!(regions.curved.len(), 1);
        let taken = regions
            .region_of
            .iter()
            .filter(|&&r| regions.is_curved(r))
            .count();
        assert_eq!(taken, 2 * (angles.len() - 1));
    }

    #[test]
    fn a_narrow_facet_inside_an_arc_still_refuses_it() {
        // Eight degrees all along but a facet of 2 in the middle: that is not a tessellated circle.
        let found = |angles: &[f64]| -> usize {
            let mut builder = MeshBuilder::new();
            for t in plate_with_arc_at(angles) {
                builder.push_triangle(t);
            }
            let mesh = builder.finish();
            let topology = Topology::build(&mesh).unwrap();
            let regions = grow_planes(&mesh, &topology);
            let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
            let cx = build_context(&mesh, &topology, &positions, &regions, regions.tolerance);
            candidates(&cx, mesh.vertices.len()).len()
        };
        let inside = [
            0.0, 8.0, 16.0, 24.0, 32.0, 40.0, 42.0, 50.0, 58.0, 66.0, 74.0, 82.0, 90.0,
        ];
        assert_eq!(found(&inside), 0);
        // The same facets with the narrow one at the end are the arc.
        let end = [
            0.0, 8.0, 16.0, 24.0, 32.0, 40.0, 48.0, 56.0, 64.0, 72.0, 80.0, 88.0, 90.0,
        ];
        assert_eq!(found(&end), 1);
    }

    #[test]
    fn few_sides_stay_a_prism_and_many_are_a_cylinder() {
        // A hexagon is as likely a design as a circle: it stays a prism.
        assert!(
            regions_of(&prism(&polygon(6, 5.0, [0.0, 0.0], 0.0), 0.0, 4.0))
                .curved
                .is_empty()
        );
        // Ten sides turn by 36 degrees, more than a tessellated circle.
        assert!(
            regions_of(&prism(&polygon(10, 5.0, [0.0, 0.0], 0.0), 0.0, 4.0))
                .curved
                .is_empty()
        );
        // Sixteen sides turn by 22.5 degrees.
        assert_eq!(
            regions_of(&prism(&polygon(16, 5.0, [0.0, 0.0], 0.0), 0.0, 4.0))
                .curved
                .len(),
            1
        );
    }

    #[test]
    fn a_sphere_has_no_cylinder() {
        // Its bands are flat quads in rings, but they end against tilted planes.
        assert!(regions_of(&uv_sphere(24, 36, 10.0)).curved.is_empty());
    }

    /// How many of the surfaces found are cylinders.
    fn cylinders_in(regions: &Regions) -> usize {
        let is_cylinder = |c: &&Curved| matches!(c, Curved::Cylinder(_));
        regions.curved.iter().filter(is_cylinder).count()
    }

    #[test]
    fn the_fillets_of_a_block_meet_at_mitres_that_end_the_arcs_even_when_the_facets_are_coarse() {
        use crate::testutil::mitre_block;
        // The flat regions across the end of an arc are the facets of the next fillet, one or two
        // edges of the chain each, and the facets turn away from the arc by up to ninety degrees.
        for steps in [4, 5, 8, 12] {
            let regions = regions_of(&mitre_block((50.0, 60.0, 10.0), 3.0, steps));
            assert_eq!(cylinders_in(&regions), 4, "{steps} facets to a fillet");
        }
    }

    #[test]
    fn the_coarse_facets_of_a_dome_or_a_torus_beside_a_strip_are_no_mitre() {
        use crate::testutil::{arc, revolution};
        use std::f64::consts::FRAC_PI_2;
        // A pin with a dome on it, and a pin with a rounded rim, their profiles in three facets
        // (a part with tori has such ones): the facets across the end of a strip crease by one facet.
        let mut dome = vec![(0.0, 0.0), (6.0, 0.0)];
        dome.extend(arc((0.0, 14.0), 6.0, 0.0, FRAC_PI_2, 3));
        let mut rim = vec![(0.0, 0.0), (5.0, 0.0)];
        rim.extend(arc((3.5, 10.5), 1.5, 0.0, FRAC_PI_2, 3));
        rim.push((0.0, 12.0));
        for profile in [dome, rim] {
            let regions = regions_of(&revolution(&profile, 48));
            assert_eq!(
                cylinders_in(&regions),
                1,
                "the wall of the pin and nothing else"
            );
        }
    }

    #[test]
    fn a_tilted_axis_is_found() {
        let angle = 0.5f64;
        let (s, c) = angle.sin_cos();
        let tilted: Vec<Tri> = prism(&polygon(32, 5.0, [0.0, 0.0], 0.0), 0.0, 12.0)
            .into_iter()
            .map(|t| {
                t.map(|p| {
                    let (y, z) = (f64::from(p[1]), f64::from(p[2]));
                    [p[0], (c * y - s * z) as f32, (s * y + c * z) as f32]
                })
            })
            .collect();
        let regions = regions_of(&tilted);
        assert_eq!(regions.curved.len(), 1);
        let cyl = cylinder_at(&regions, 0);
        let expected = [0.0, -s, c];
        let off = norm(cross(cyl.axis, expected));
        assert!(off < 1e-5, "axis {:?}", cyl.axis);
        assert!((cyl.radius - 5.0).abs() < 1e-4, "{}", cyl.radius);
    }

    #[test]
    fn noise_below_the_tolerance_does_not_hide_a_cylinder() {
        let jitter = |p: [f32; 3]| -> [f32; 3] {
            let h = (p[0] * 12.9898 + p[1] * 78.233 + p[2] * 37.719).sin() * 43758.545;
            let n = |k: f32| ((h * k).fract() - 0.5) * 3e-6;
            [p[0] + n(1.0), p[1] + n(7.0), p[2] + n(13.0)]
        };
        let noisy: Vec<Tri> = prism(&polygon(32, 5.0, [10.0, 20.0], 0.3), 0.0, 12.0)
            .into_iter()
            .map(|t| t.map(jitter))
            .collect();
        assert_eq!(regions_of(&noisy).curved.len(), 1);
    }

    #[test]
    fn a_plane_demoted_back_restores_its_facets() {
        let mut regions = regions_of(&prism(&polygon(32, 5.0, [0.0, 0.0], 0.0), 0.0, 12.0));
        let planar = regions.planes.len();
        let before = regions.region_of.clone();
        let mut bad = vec![false; regions.count()];
        bad[planar] = true; // the cylinder
        regions.demote(&bad);
        assert!(regions.region_of.iter().all(|&r| !regions.is_curved(r)));
        assert_ne!(before, regions.region_of);
        assert_eq!(regions.region_of, regions.original);
    }

    /// The vertices of the lower cap of a pin of radius 5 on z = 0, in order round it, and the
    /// vertices above them, with `loose` triangles (no regions) to look at them through.
    fn with_pin_cuts(check: impl Fn(&Context, &[u32], &[u32])) {
        let triangles = prism(&polygon(48, 5.0, [0.0, 0.0], 0.0), 0.0, 10.0);
        let mut builder = MeshBuilder::new();
        for t in &triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let regions = Regions::none(mesh.triangles.len());
        let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
        let cx = build_context(&mesh, &topology, &positions, &regions, 1e-6);
        let mut round: Vec<(f64, u32)> = (0..mesh.vertices.len() as u32)
            .filter(|&v| {
                positions[v as usize][2] == 0.0
                    && positions[v as usize][0].hypot(positions[v as usize][1]) > 1.0
            })
            .map(|v| (positions[v as usize][1].atan2(positions[v as usize][0]), v))
            .collect();
        round.sort_by(|a, b| a.0.total_cmp(&b.0));
        let low: Vec<u32> = round.iter().map(|r| r.1).collect();
        let above: Vec<u32> = low
            .iter()
            .map(|&v| {
                let p = positions[v as usize];
                (0..mesh.vertices.len() as u32)
                    .find(|&w| {
                        let q = positions[w as usize];
                        q[2] == 10.0 && q[0] == p[0] && q[1] == p[1]
                    })
                    .expect("the vertex above")
            })
            .collect();
        check(&cx, &low, &above);
    }

    fn cut(ends: [u32; 2], fine: bool) -> Cut {
        Cut {
            across: 0,
            ends,
            fine,
        }
    }

    #[test]
    fn a_loop_round_the_axis_is_an_end_and_a_line_that_hangs_off_it_is_left_out() {
        with_pin_cuts(|cx, low, above| {
            let n = low.len();
            let mut cuts: Vec<Cut> = (0..n)
                .map(|k| cut([low[k], low[(k + 1) % n]], false))
                .collect();
            let axis = [0.0, 0.0, 1.0];
            let loops = analyse_cuts(cx, &cuts, axis, [0.0; 3], &|_| false).expect("a loop");
            assert_eq!(loops.winding, 1);
            assert_eq!(loops.sides, vec![0], "what lies across is to be found");
            // A straight edge along the axis from one of its corners ends where nothing else
            // touches it: it is what a cylinder has anyway.
            cuts.push(cut([low[7], above[7]], true));
            cuts.push(cut([above[7], above[8]], true));
            let loops = analyse_cuts(cx, &cuts, axis, [0.0; 3], &|_| false).expect("a loop");
            assert_eq!(loops.winding, 1);
            // ...but not when it is no fine edge: a chain that does not close is refused
            cuts[n] = cut([low[7], above[7]], false);
            assert!(analyse_cuts(cx, &cuts, axis, [0.0; 3], &|_| false).is_none());
        });
    }

    #[test]
    fn a_loop_that_goes_round_nothing_is_a_hole_and_an_open_chain_is_refused() {
        with_pin_cuts(|cx, low, _| {
            let axis = [0.0, 0.0, 1.0];
            // three corners next to one another
            let hole = [
                cut([low[3], low[4]], false),
                cut([low[4], low[5]], false),
                cut([low[5], low[3]], false),
            ];
            let loops = analyse_cuts(cx, &hole, axis, [0.0; 3], &|_| false).expect("a hole");
            assert_eq!(loops.winding, 0);
            // the same with one edge missing
            assert!(analyse_cuts(cx, &hole[..2], axis, [0.0; 3], &|_| false).is_none());
            // and a loop that goes twice round the axis is no end of a cylinder
            let n = low.len();
            let twice: Vec<Cut> = (0..2 * n)
                .map(|k| cut([low[k % n], low[(k + 1) % n]], false))
                .collect();
            assert!(analyse_cuts(cx, &twice, axis, [0.0; 3], &|_| false).is_none());
        });
    }

    #[test]
    fn an_arc_ends_in_a_flat_face_along_the_axis_not_in_the_next_facets() {
        with_pin_cuts(|cx, _, _| {
            // The half of the wall on the side of positive y, and nothing else of the pin.
            let wall: Vec<u32> = (0..cx.triangles.len() as u32)
                .filter(|&t| {
                    let [a, b, c] = cx.triangles[t as usize];
                    let y = [a, b, c].map(|v| cx.positions[v as usize][1]);
                    cx.triangle_normal(t)[2].abs() < 1e-6 && y.iter().sum::<f64>() > 0.0
                })
                .collect();
            let inside: HashSet<u32> = wall.iter().copied().collect();
            let axis = [0.0, 0.0, 1.0];
            let ends = |edges| {
                boundary(
                    cx,
                    &wall,
                    &|t| inside.contains(&t),
                    axis,
                    [0.0; 3],
                    edges,
                    true,
                )
                .expect("a boundary")
            };
            // A closed ring of facets takes the next facets of the wall (triangles with a normal
            // across the axis, and no flat face) for tangent lines...
            let ring = ends(Edges::Cylinder);
            assert!(!ring.cuts.is_empty() && ring.cuts.iter().all(|c| c.fine));
            // ...an arc does not: it ends in a flat face, and where the surface goes on it is a
            // part of a larger group that has not been found whole.
            let arc = ends(Edges::Arc);
            assert!(arc.cuts.iter().any(|c| !c.fine));
        });
    }

    /// A half pin of radius 5 `scale` (12 facets of 15 degrees), closed by two sides that leave the circle where it ends,
    /// each side two triangles that are not in one plane: the arc is flat regions, what it ends against is loose triangles.
    fn half_pin_with_loose_sides(scale: f64) -> Vec<Tri> {
        use crate::testutil::arc;
        let mut profile: Vec<[f32; 2]> = arc((0.0, 0.0), 5.0, 0.0, std::f64::consts::PI, 12)
            .iter()
            .map(|p| [(p.0 * scale) as f32, (p.1 * scale) as f32])
            .collect();
        for p in [[-4.7, -4.0], [4.7, -4.0]] {
            profile.push([(p[0] * scale) as f32, (p[1] * scale) as f32]);
        }
        let top = (10.0 * scale) as f32;
        let mut triangles = prism(&profile, 0.0, top);
        // The far top corner of each side moves away from its plane (and not from the plane of the caps).
        let (low, high) = (profile.len() - 2, profile.len() - 1);
        let away = (0.8 * scale) as f32;
        for v in triangles.iter_mut().flatten().filter(|v| v[2] == top) {
            if v[..2] == profile[low] {
                v[0] -= away;
            } else if v[..2] == profile[high] {
                v[0] += away;
            }
        }
        triangles
    }

    #[test]
    fn an_arc_ending_against_loose_triangles_that_leave_its_circle_is_a_cylinder() {
        use crate::testutil::turned;
        for scale in [0.1, 1.0, 10.0] {
            for (angles, shift) in [([0.0; 3], [0.0; 3]), ([0.4, -0.7, 1.1], [3.0, -2.0, 5.0])] {
                let mut builder = MeshBuilder::new();
                for t in turned(&half_pin_with_loose_sides(scale), angles, shift) {
                    builder.push_triangle(t);
                }
                let mesh = builder.finish();
                let topology = Topology::build(&mesh).unwrap();
                let regions = grow_planes(&mesh, &topology);
                let positions: Vec<[f64; 3]> =
                    mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
                let cx = build_context(&mesh, &topology, &positions, &regions, regions.tolerance);
                let planar = regions.planes.len();
                // The strip search leaves the arc where it ends against loose triangles that leave its circle...
                assert!(
                    candidates(&cx, mesh.vertices.len()).is_empty(),
                    "scale {scale}"
                );
                // ...and over the facets of a wall that no cylinder took (the flat regions of two triangles: the 12 facets
                // of the arc and the flat side) they are one cylinder.
                let facets: Vec<u32> = (0..planar as u32)
                    .filter(|&r| cx.tris_of(r).len() == 2)
                    .collect();
                let found = arcs_in(&cx, &facets, &vec![false; planar]);
                assert_eq!(found.len(), 1, "scale {scale}");
                let Curved::Cylinder(c) = found[0].surface else {
                    panic!("not a cylinder");
                };
                assert!(
                    (c.radius - 5.0 * scale).abs() < 1e-3 * scale,
                    "{}",
                    c.radius
                );
                assert_eq!(found[0].members.len(), 12, "scale {scale}");
            }
        }
    }

    #[test]
    fn design_values_are_recovered() {
        assert_eq!(design(3.2000001, 1e-6), 3.2);
        assert_eq!(design(29.9999998, 1e-6), 30.0);
        assert_eq!(design(0.0000001, 1e-6), 0.0);
        // a value that is not within reach of a short decimal stays
        assert_eq!(design(1.23456789, 1e-9), 1.23456789);
    }

    /// A pin of radius 5 and the given height with a dome on it, some of the facets of which have
    /// the first triangle of the dome in their regions (flat with them), the cylinder it would be
    /// a facet of, and the regions that have such a triangle (three of them in the region).
    fn with_domed_pin(height: f64, check: impl Fn(&Context, &Fit, &[u32])) {
        use crate::testutil::pin_with_staggered_dome;
        let triangles = pin_with_staggered_dome(96, 5.0, height, 12, &|k| k % 7 == 3);
        let mut builder = MeshBuilder::new();
        for t in &triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let regions = grow_planes(&mesh, &topology);
        let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
        let cx = build_context(&mesh, &topology, &positions, &regions, regions.tolerance);
        let fit = Fit {
            axis: [0.0, 0.0, 1.0],
            centre: [0.0; 3],
            radius: 5.0,
        };
        let with_sliver: Vec<u32> = (0..regions.planes.len() as u32)
            .filter(|&r| cx.tris_of(r).len() == 3)
            .collect();
        check(&cx, &fit, &with_sliver);
    }

    /// The triangle of `region` that is highest (the sliver of the dome, if it has one).
    fn highest(cx: &Context, region: u32) -> u32 {
        *cx.tris_of(region)
            .iter()
            .max_by(|&&a, &&b| {
                let top = |t: u32| {
                    cx.triangles[t as usize]
                        .iter()
                        .map(|&v| cx.positions[v as usize][2])
                        .sum::<f64>()
                };
                top(a).total_cmp(&top(b))
            })
            .expect("a triangle")
    }

    #[test]
    fn the_sliver_of_a_dome_in_the_region_of_a_facet_is_what_is_trimmed_from_it() {
        with_domed_pin(20.0, |cx, fit, with_sliver| {
            assert!(with_sliver.len() >= 10, "{}", with_sliver.len());
            for &r in with_sliver {
                let trim = slivers(cx, fit, r).expect("a facet with a sliver");
                assert_eq!(trim.region, r);
                assert_eq!(trim.triangles, vec![highest(cx, r)]);
                // seen from a member of the group, where the edge of the region slants instead
                let loose = slivers_of(cx, &[r], &[highest(cx, r)]).expect("a sliver");
                assert_eq!(loose, vec![highest(cx, r)]);
            }
        });
    }

    #[test]
    fn a_facet_whose_sliver_is_between_one_and_a_half_and_three_tolerances_off_is_still_trimmed() {
        // A strip of 960 facets (the sag of one is a few tolerances, so the corner of the sliver
        // that is not the facet's lies between the strict limit and the rough one: the facet joins
        // the group while it grows and the strict check of the end would drop it, leaving the strip
        // broken there, or the group without its seed when the facet is the one the search starts
        // from, and with nothing asking for the sliver to be taken out). A part moved 200 mm from
        // the origin has the same, with its few facets that have slivers.
        use crate::testutil::pin_with_staggered_dome;
        for k in [0, 1, 480] {
            let triangles = pin_with_staggered_dome(960, 5.0, 20.0, 4, &|j| j == k);
            let mut builder = MeshBuilder::new();
            for t in &triangles {
                builder.push_triangle(*t);
            }
            let mesh = builder.finish();
            let topology = Topology::build(&mesh).unwrap();
            let regions = grow_planes(&mesh, &topology);
            let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.map(f64::from)).collect();
            let cx = build_context(&mesh, &topology, &positions, &regions, regions.tolerance);
            let with_sliver: Vec<u32> = (0..regions.planes.len() as u32)
                .filter(|&r| cx.tris_of(r).len() == 3)
                .collect();
            assert_eq!(with_sliver.len(), 1, "facet {k}");
            let (_, trims) = candidates_and_trims(&cx, mesh.vertices.len(), &[]);
            assert!(
                trims.iter().any(|t| t.region == with_sliver[0]),
                "the sliver of facet {k} is not asked to be taken out"
            );
        }
    }

    #[test]
    fn a_region_that_is_mostly_off_the_cylinder_is_no_facet_with_a_sliver() {
        // The pin is a rim a twentieth of a millimetre high: the triangle of the dome is a good
        // part of the region (and so it is a part of another surface, whatever its corners).
        with_domed_pin(0.05, |cx, fit, with_sliver| {
            assert!(with_sliver.len() >= 10, "{}", with_sliver.len());
            for &r in with_sliver {
                assert!(slivers(cx, fit, r).is_none());
                assert!(slivers_of(cx, &[r], &[highest(cx, r)]).is_none());
            }
        });
    }

    /// The corners of a peg of radius 5 whose top is cut into a step: `n` corners round the foot, and round the top
    /// the first half at the height 12 and the second at 7, turned and scaled; with the chords of each ring, the
    /// two lines of the step (the cuts along the axis) and the rings as `Ends` has them.
    fn stepped_top(n: usize, scale: f64, angles: [f64; 3], lines: bool) -> (Vec<[f64; 3]>, Ends) {
        use crate::testutil::turn_by;
        let mut positions: Vec<[f64; 3]> = Vec::new();
        let mut at = |angle: f64, z: f64| -> u32 {
            let p = turn_by(
                angles,
                [
                    5.0 * scale * angle.cos(),
                    5.0 * scale * angle.sin(),
                    z * scale,
                ],
            );
            positions.push(p);
            positions.len() as u32 - 1
        };
        let step = std::f64::consts::TAU / n as f64;
        let foot: Vec<u32> = (0..n).map(|k| at(step * k as f64, 0.0)).collect();
        // The first half of the top, from angle 0 to pi, at 12; the second, from pi round to 2 pi, at 7.
        let high: Vec<u32> = (0..=n / 2).map(|k| at(step * k as f64, 12.0)).collect();
        let low: Vec<u32> = (n / 2..=n).map(|k| at(step * k as f64, 7.0)).collect();
        let chords = |points: &[u32], closed: bool| -> Vec<[u32; 2]> {
            let mut c: Vec<[u32; 2]> = points.windows(2).map(|w| [w[0], w[1]]).collect();
            if closed {
                c.push([points[points.len() - 1], points[0]]);
            }
            c
        };
        let ring = |height: f64| Ring {
            height: height * scale,
            rho: 5.0 * scale,
            neighbours: Vec::new(),
            plane_across: true,
        };
        let cuts: Vec<Cut> = if lines {
            // The two walls of the step, where the top changes height: at angle 0 (end of `low`, start of `high`) and pi.
            vec![
                Cut {
                    across: 0,
                    ends: [high[0], low[low.len() - 1]],
                    fine: true,
                },
                Cut {
                    across: 0,
                    ends: [high[n / 2], low[0]],
                    fine: true,
                },
            ]
        } else {
            Vec::new()
        };
        let ends = Ends {
            rings: vec![ring(0.0), ring(7.0), ring(12.0)],
            sides: Vec::new(),
            walls: Vec::new(),
            cuts,
            ring_chords: vec![
                chords(&foot, true),
                chords(&low, false),
                chords(&high, false),
            ],
        };
        (positions, ends)
    }

    #[test]
    fn the_arcs_that_the_walls_of_a_step_join_into_one_loop_round_the_axis_are_one_end() {
        // A peg whose top is a half at one height and a half at another, joined by the two walls of the step, has two
        // ends (its foot and its top), not three; without the walls the three rings stay three, and the arcs of a
        // wall that a flat face cuts (joined by the edges of the flat, which do not go round) stay two. The same at a
        // tenth of the size, ten times it, turned, and with coarser and finer rings.
        for (scale, angles) in [
            (1.0, [0.0; 3]),
            (0.1, [0.0; 3]),
            (10.0, [0.0; 3]),
            (1.0, [0.5, -0.9, 1.3]),
        ] {
            for n in [16, 48, 96] {
                let (positions, stepped) = stepped_top(n, scale, angles, true);
                let axis = {
                    let z = crate::testutil::turn_by(angles, [0.0, 0.0, 1.0]);
                    let o = crate::testutil::turn_by(angles, [0.0; 3]);
                    std::array::from_fn(|i| z[i] - o[i])
                };
                let origin = crate::testutil::turn_by(angles, [0.0; 3]);
                let counted = counted_rings(&positions, (axis, origin), &stepped);
                assert_eq!(
                    counted.len(),
                    2,
                    "x{scale} {angles:?} {n}: a step joins two of three rings"
                );
                let (positions, plain) = stepped_top(n, scale, angles, false);
                assert_eq!(
                    counted_rings(&positions, (axis, origin), &plain).len(),
                    3,
                    "x{scale} {angles:?} {n}: no walls, no join"
                );
                // The wall of a cylinder cut by a flat face: an arc at the top and one at the foot over the same
                // three quarters of the circle, joined by the two edges of the flat: that loop goes up and comes
                // back, it does not go round, and the two arcs are two ends.
                let step = std::f64::consts::TAU / n as f64;
                let m = 3 * n / 4;
                let mut points: Vec<[f64; 3]> = Vec::new();
                let mut arc = |z: f64| -> Vec<u32> {
                    (0..=m)
                        .map(|k| {
                            let a = step * k as f64;
                            points.push(crate::testutil::turn_by(
                                angles,
                                [5.0 * scale * a.cos(), 5.0 * scale * a.sin(), z * scale],
                            ));
                            points.len() as u32 - 1
                        })
                        .collect()
                };
                let (top, foot) = (arc(12.0), arc(0.0));
                let chain =
                    |p: &[u32]| -> Vec<[u32; 2]> { p.windows(2).map(|w| [w[0], w[1]]).collect() };
                let ring = |height: f64| Ring {
                    height: height * scale,
                    rho: 5.0 * scale,
                    neighbours: Vec::new(),
                    plane_across: true,
                };
                let flat = Ends {
                    rings: vec![ring(0.0), ring(12.0)],
                    sides: Vec::new(),
                    walls: Vec::new(),
                    cuts: vec![
                        Cut {
                            across: 0,
                            ends: [top[0], foot[0]],
                            fine: true,
                        },
                        Cut {
                            across: 0,
                            ends: [top[m], foot[m]],
                            fine: true,
                        },
                    ],
                    ring_chords: vec![chain(&foot), chain(&top)],
                };
                assert_eq!(
                    counted_rings(&points, (axis, origin), &flat).len(),
                    2,
                    "x{scale} {angles:?} {n}: a flat cut keeps its two ends"
                );
            }
        }
    }

    /// A peg of radius 5 and height 12 whose top is a half at height 12 and a half at height 7, meshed in `n` facets round
    /// and closed (the high facets are cut at the height of the low ones, so that no edge ends on another), at `scale`.
    fn peg_with_a_step(n: usize, scale: f64) -> Vec<Tri> {
        let (radius, high, low) = (5.0 * scale, 12.0 * scale, 7.0 * scale);
        let at = |k: usize, z: f64| {
            let angle = std::f64::consts::TAU * (k % n) as f64 / n as f64;
            [
                (radius * angle.cos()) as f32,
                (radius * angle.sin()) as f32,
                z as f32,
            ]
        };
        let mut triangles: Vec<Tri> = Vec::new();
        for k in 0..n {
            let top = if k < n / 2 { high } else { low };
            let levels: &[f64] = if k < n / 2 {
                &[0.0, low, high]
            } else {
                &[0.0, low]
            };
            for w in levels.windows(2) {
                triangles.push([at(k, w[0]), at(k + 1, w[0]), at(k + 1, w[1])]);
                triangles.push([at(k, w[0]), at(k + 1, w[1]), at(k, w[1])]);
            }
            triangles.push([[0.0, 0.0, top as f32], at(k, top), at(k + 1, top)]);
            triangles.push([[0.0; 3], at(k + 1, 0.0), at(k, 0.0)]);
        }
        // The two walls of the step, in the plane through the axis, at the angle 0 and at the angle pi.
        let axis = |z: f64| [0.0, 0.0, z as f32];
        for (k, flip) in [(0, false), (n / 2, true)] {
            let (a, b, c, d) = (axis(low), at(k, low), at(k, high), axis(high));
            if flip {
                triangles.extend([[a, d, c], [a, c, b]]);
            } else {
                triangles.extend([[a, c, d], [a, b, c]]);
            }
        }
        triangles
    }

    #[test]
    fn a_peg_whose_top_is_cut_into_a_step_is_one_cylinder_and_four_flat_faces() {
        // Its wall goes once round the axis, with an arc at the foot and, at the top, an arc at one height and an arc at
        // the other that the two walls of the step join: two ends, not three, and a cylinder. Meshed in 24, 48 and 96
        // facets, at a tenth and ten times the size, and turned about a skew axis. (Without `counted_rings` the peg
        // is a facet per facet of flat faces: 28, 52 and 100.)
        for scale in [1.0, 0.1, 10.0] {
            for angles in [[0.0; 3], [0.4, -0.7, 1.1]] {
                for n in [24, 48, 96] {
                    let peg = crate::testutil::turned(&peg_with_a_step(n, scale), angles, [0.0; 3]);
                    let solid = crate::solid::prepare(&crate::testutil::model_of(&peg)).unwrap();
                    let brep = solid.brep_chords(true, true, true, true, true).unwrap();
                    assert_eq!(
                        (brep.cylindrical_faces, brep.faces.len()),
                        (1, 5),
                        "x{scale} {angles:?} {n}: the wall is one cylinder; the foot, two tops and the step are four flat faces"
                    );
                }
            }
        }
    }
}
