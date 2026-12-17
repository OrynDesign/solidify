// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Repair of meshes that cannot be exported as a solid yet.
//!
//! Most STL files found in the wild are not closed: a face is missing, two
//! neighbouring triangles do not quite meet, some triangles face the wrong way,
//! a triangle appears twice. [`repair`] fixes what can be fixed without guessing
//! the shape of the part, in this order:
//!
//! 1. **Cracks.** Corners on the edge of a hole that lie a hair apart (the noise
//!    of the coordinates) are merged.
//! 2. **Needles.** A triangle with a side no longer than that noise has (almost)
//!    no area: it is removed by merging the two ends of the side.
//! 3. **Caps.** A triangle whose three corners lie on a line has no area either, and
//!    its sides are too long for a needle: it closes a T-junction, where a corner
//!    lies in the middle of the side of the triangle across from it. That triangle
//!    is cut in two at the corner and the cap goes: nothing moves, nothing is
//!    added, the surface is the same.
//! 4. **Duplicates.** A repeated triangle is kept once; two copies facing opposite
//!    ways cancel out and both go.
//! 5. **Orientation.** Neighbouring triangles are made to agree on which side is
//!    outside.
//! 6. **Holes.** Every hole is closed with triangles between its own corners: no
//!    vertex is added, so no dimension changes. A stray triangle that floats free is a
//!    hole of its own, and is taken out together with the triangle that closed it. A
//!    cap that was waiting for a triangle that the hole lacked is cut then.
//! 7. **Pieces.** A closed piece that faces inwards, and that is not inside another
//!    one, is turned around, and so is a piece that faces inwards inside a cavity
//!    (it is a solid in the cavity). A cavity (a piece that faces inwards inside
//!    a solid) stays as it is: the export writes it as a void. The rule is the one
//!    of the export (see `nesting.rs`).
//!
//! A mesh that is already a valid solid is never touched. When the steps above leave a
//! mesh that the export still refuses, they are done again with a first step that makes one
//! corner of the corners a pole or an apex was spread over (see [`collapse_poles`]), and
//! that second result is kept only if the export takes it.
//!
//! What cannot be repaired (edges shared by more than two triangles, caps whose neighbour is
//! not one triangle of its own, needle triangles whose short side was not merged, very large
//! holes) is left for the checks of [`crate::solid`] to report.

use std::collections::{HashMap, HashSet};

use crate::nesting;
use crate::solid::blockers;
use crate::validate::{DEGENERATE_RATIO, DisjointSets, analyze, cross, dot, norm, sub};
use crate::{LoadedModel, Mesh, Warning};

/// Corners closer than this fraction of the size of the model are the same corner.
const WELD_RATIO: f64 = 1e-5;
/// ...or than this fraction of the largest coordinate, whichever is larger: the
/// `f32` coordinates of a model far from the origin are coarser.
const WELD_COORDINATE_RATIO: f64 = 1e-6;
/// A hole with more corners than this is left alone.
const MAX_HOLE: usize = 256;
/// Rounds of merging needle triangles (merging can expose another one).
const SLIVER_ROUNDS: usize = 8;
/// Rounds of cutting caps: a strip of caps side by side is cut from its end, one in each.
const CAP_ROUNDS: usize = 64;
/// How many times the weld distance a pole (or an apex) may be spread over a line of corners
/// that its triangles with no area join: a few steps of the numbers of a mesher, no more.
const POLE_REACH: f64 = 4.0;
/// A shell whose volume is below this fraction of the cube of its size is flat.
const FLAT_VOLUME: f64 = 1e-9;
/// Smallest area, as a fraction of the squared size of a hole, for a triangle
/// that closes it.
const EAR_AREA: f64 = 1e-9;

/// What a repair changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Repairs {
    /// Corners that were merged with another one a hair away.
    pub welded_vertices: usize,
    /// Triangles with no area that were removed.
    pub removed_degenerate: usize,
    /// Copies of a triangle, or triangles that cancel out, that were removed.
    pub removed_duplicates: usize,
    /// Triangles that were turned around.
    pub flipped_triangles: usize,
    /// Holes that were closed.
    pub filled_holes: usize,
    /// Triangles added to close them.
    pub added_triangles: usize,
}

impl Repairs {
    /// True when nothing was changed.
    pub fn is_empty(&self) -> bool {
        *self == Repairs::default()
    }

    /// What was done, as the notices shown to the user.
    pub fn warnings(&self) -> Vec<Warning> {
        let mut notes = Vec::new();
        if self.welded_vertices > 0 {
            notes.push(Warning::WeldedVertices(self.welded_vertices));
        }
        if self.removed_degenerate > 0 {
            notes.push(Warning::RemovedDegenerateTriangles(self.removed_degenerate));
        }
        if self.removed_duplicates > 0 {
            notes.push(Warning::RemovedDuplicateTriangles(self.removed_duplicates));
        }
        if self.flipped_triangles > 0 {
            notes.push(Warning::FlippedTriangles(self.flipped_triangles));
        }
        if self.filled_holes > 0 {
            notes.push(Warning::FilledHoles {
                holes: self.filled_holes,
                triangles: self.added_triangles,
            });
        }
        notes
    }
}

/// A model after a repair.
#[derive(Debug)]
pub struct Repaired {
    /// The repaired model: its report is that of the new mesh and its warnings
    /// are those of the original plus what the repair did.
    pub model: LoadedModel,
    /// What the repair changed.
    pub repairs: Repairs,
}

/// Repairs `model` if it cannot be exported as it is and something can be done
/// about it. Returns `None` for a model that needs nothing, and for one that
/// nothing here can help; the repaired model may still have problems left, which
/// [`crate::export_blockers`] reports.
pub fn repair(model: &LoadedModel) -> Option<Repaired> {
    if blockers(model).is_empty() {
        return None;
    }
    let attempt = |poles: bool| {
        let (mesh, repairs) = repair_mesh_with(&model.mesh, poles);
        if repairs.is_empty() {
            return None;
        }
        let report = analyze(&mesh);
        let mut warnings = model.warnings.clone();
        warnings.extend(repairs.warnings());
        Some(Repaired {
            model: LoadedModel {
                path: model.path.clone(),
                format: model.format,
                stl_kind: model.stl_kind,
                declared_unit: model.declared_unit,
                mesh,
                report,
                warnings,
                object: model.object.clone(),
            },
            repairs,
        })
    };
    let first = attempt(false);
    if first
        .as_ref()
        .is_some_and(|done| blockers(&done.model).is_empty())
    {
        return first;
    }
    // The second try, which makes one corner of a pole spread over several, is kept only if the
    // export takes what it makes: what the first makes of a model that it cannot repair, and
    // what it repairs, stays as it is.
    attempt(true)
        .filter(|done| blockers(&done.model).is_empty())
        .or(first)
}

/// Repairs `mesh`, whatever its state, and says what was done.
pub fn repair_mesh(mesh: &Mesh) -> (Mesh, Repairs) {
    repair_mesh_with(mesh, false)
}

/// [`repair_mesh`], and with `poles` the corners that a pole or an apex was spread over
/// are made one first (see [`collapse_poles`]).
fn repair_mesh_with(mesh: &Mesh, poles: bool) -> (Mesh, Repairs) {
    let vertices = &mesh.vertices;
    let mut repairs = Repairs::default();
    let mut tris: Vec<Tri> = mesh
        .triangles
        .iter()
        .map(|&corners| Tri {
            corners,
            flipped: false,
            added: false,
        })
        .collect();

    let tolerance = tolerance(vertices);
    drop_repeated_corners(&mut tris, &mut repairs);
    if poles {
        collapse_poles(vertices, &mut tris, tolerance, &mut repairs);
    }
    collapse_short_sides(vertices, &mut tris, tolerance, &mut repairs);
    weld_cracks(vertices, &mut tris, tolerance, &mut repairs);
    // A repeated triangle across from a cap is not "one triangle across", and cutting a
    // cap can repeat a triangle in turn: each is done again after the other until nothing
    // more comes of it.
    for _ in 0..3 {
        let before = (repairs.removed_degenerate, repairs.removed_duplicates);
        cut_caps(vertices, &mut tris, &mut repairs);
        remove_duplicates(&mut tris, &mut repairs);
        if before == (repairs.removed_degenerate, repairs.removed_duplicates) {
            break;
        }
    }
    orient(&mut tris);
    fill_holes(vertices, &mut tris, &mut repairs);
    // A stray triangle that was closed with its own twin goes, and its sides no longer stand
    // in the way of a hole it touched, which is then closed in turn.
    for _ in 0..3 {
        if !cancel_closed_islands(&mut tris, &mut repairs) {
            break;
        }
        fill_holes(vertices, &mut tris, &mut repairs);
    }
    // The triangle that a cap was waiting for may have been the one the hole lacked.
    if repairs.added_triangles > 0 {
        cut_caps(vertices, &mut tris, &mut repairs);
    }
    orient_shells(vertices, &mut tris);

    repairs.flipped_triangles = tris.iter().filter(|t| t.flipped && !t.added).count();
    let mut repaired = compact(vertices, &tris);
    repaired.resolution = mesh.resolution;
    repaired.offset = mesh.offset;
    (repaired, repairs)
}

/// A triangle being worked on.
#[derive(Clone, Copy)]
struct Tri {
    corners: [u32; 3],
    /// Turned around, an odd number of times, since the file was read.
    flipped: bool,
    /// Made by the repair, not in the file.
    added: bool,
}

impl Tri {
    fn turn(&mut self) {
        self.corners.swap(1, 2);
        self.flipped = !self.flipped;
    }

    fn has_repeated_corner(&self) -> bool {
        let [a, b, c] = self.corners;
        a == b || b == c || c == a
    }
}

fn point(vertices: &[[f32; 3]], index: u32) -> [f64; 3] {
    vertices[index as usize].map(f64::from)
}

/// How far apart two corners may be and still be the same one.
fn tolerance(vertices: &[[f32; 3]]) -> f64 {
    if vertices.is_empty() {
        return 0.0;
    }
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut largest: f64 = 0.0;
    for vertex in vertices {
        for axis in 0..3 {
            let c = f64::from(vertex[axis]);
            min[axis] = min[axis].min(c);
            max[axis] = max[axis].max(c);
            largest = largest.max(c.abs());
        }
    }
    (WELD_RATIO * norm(sub(max, min))).max(WELD_COORDINATE_RATIO * largest)
}

/// One side of a triangle.
#[derive(Clone, Copy)]
struct Use {
    /// `(lower vertex << 32) | higher vertex`.
    key: u64,
    triangle: u32,
    from: u32,
    to: u32,
}

/// Every side of every triangle, grouped by the edge it lies on.
fn edge_uses(tris: &[Tri]) -> Vec<Use> {
    let mut uses = Vec::with_capacity(tris.len() * 3);
    for (index, tri) in tris.iter().enumerate() {
        for side in 0..3 {
            let (from, to) = (tri.corners[side], tri.corners[(side + 1) % 3]);
            uses.push(Use {
                key: (u64::from(from.min(to)) << 32) | u64::from(from.max(to)),
                triangle: index as u32,
                from,
                to,
            });
        }
    }
    uses.sort_unstable_by_key(|u| u.key);
    uses
}

fn same_edge(a: &Use, b: &Use) -> bool {
    a.key == b.key
}

fn edge_key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

/// Triangles that repeat a corner have no area and no edges worth keeping.
fn drop_repeated_corners(tris: &mut Vec<Tri>, repairs: &mut Repairs) {
    let before = tris.len();
    tris.retain(|t| !t.has_repeated_corner());
    repairs.removed_degenerate += before - tris.len();
}

/// Merges corners on the edge of a hole that lie a hair apart.
fn weld_cracks(vertices: &[[f32; 3]], tris: &mut Vec<Tri>, tol: f64, repairs: &mut Repairs) {
    if tol <= 0.0 {
        return;
    }
    let mut boundary: Vec<u32> = Vec::new();
    for group in edge_uses(tris).chunk_by(same_edge) {
        if let [only] = group {
            boundary.extend([only.from, only.to]);
        }
    }
    boundary.sort_unstable();
    boundary.dedup();
    if boundary.len() < 2 {
        return;
    }

    // Two corners of one triangle are never merged: it would collapse. Only the pairs
    // that can be merged (one of the two is on the boundary) are kept in the list.
    let on_boundary: HashSet<u32> = boundary.iter().copied().collect();
    let mut together: HashSet<(u32, u32)> = HashSet::new();
    for tri in tris.iter() {
        for side in 0..3 {
            let (a, b) = (tri.corners[side], tri.corners[(side + 1) % 3]);
            if on_boundary.contains(&a) || on_boundary.contains(&b) {
                together.insert(edge_key(a, b));
            }
        }
    }

    let cell = |v: u32| -> [i64; 3] { point(vertices, v).map(|c| (c / tol).floor() as i64) };
    let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    for &v in &boundary {
        grid.entry(cell(v)).or_default().push(v);
    }
    let near = |v: u32, grid: &HashMap<[i64; 3], Vec<u32>>| -> Vec<u32> {
        let c = cell(v);
        let p = point(vertices, v);
        let mut found = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(list) = grid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) else {
                        continue;
                    };
                    for &w in list.iter().filter(|&&w| w != v) {
                        let d = sub(point(vertices, w), p);
                        if dot(d, d) <= tol * tol && !together.contains(&edge_key(v, w)) {
                            found.push(w);
                        }
                    }
                }
            }
        }
        found
    };
    let mut sets = DisjointSets::new(vertices.len());
    for &v in &boundary {
        for w in near(v, &grid).into_iter().filter(|&w| w > v) {
            sets.union(v, w);
        }
    }
    // A corner that is not on the boundary can be a copy of one that is: the stray
    // corner of a triangle repeated a hair apart, whose twin closes the edges of the
    // surface. It joins the corners it lies near.
    let mut used = vec![false; vertices.len()];
    for tri in tris.iter() {
        for &c in &tri.corners {
            used[c as usize] = true;
        }
    }
    let mut joined: Vec<u32> = Vec::new();
    for w in 0..vertices.len() as u32 {
        if !used[w as usize] || on_boundary.contains(&w) {
            continue;
        }
        let neighbours = near(w, &grid);
        if !neighbours.is_empty() {
            for v in neighbours {
                sets.union(v, w);
            }
            joined.push(w);
        }
    }

    let mut clusters: HashMap<u32, Vec<u32>> = HashMap::new();
    for &v in boundary.iter().chain(&joined) {
        clusters.entry(sets.find(v)).or_default().push(v);
    }
    let mut remap: HashMap<u32, u32> = HashMap::new();
    for members in clusters.values().filter(|m| m.len() > 1) {
        let pairs_share_a_triangle = members.iter().enumerate().any(|(i, &a)| {
            members[i + 1..]
                .iter()
                .any(|&b| together.contains(&edge_key(a, b)))
        });
        if pairs_share_a_triangle {
            continue;
        }
        let keep = members.iter().copied().min().unwrap_or(0);
        for &v in members.iter().filter(|&&v| v != keep) {
            remap.insert(v, keep);
        }
    }
    if remap.is_empty() {
        return;
    }
    repairs.welded_vertices += remap.len();
    for tri in tris.iter_mut() {
        for corner in &mut tri.corners {
            if let Some(&keep) = remap.get(corner) {
                *corner = keep;
            }
        }
    }
    drop_repeated_corners(tris, repairs);
}

/// Makes one corner of the corners that a pole or an apex was spread over. Some meshers write
/// the pole of a sphere or the tip of a cone as a line of corners a hair apart and close the
/// hole between them with triangles of no area: the corners on a line, the triangles on a
/// line too. Merging two of them at a time cannot work (each merge would pinch the surface
/// until the last one is made), and the triangles with no area cannot be cut, as the
/// diagonals they close with are sides of the surface around. The corners that the
/// triangles that are all of a few weld distances join (the noise of the numbers keeps them
/// from being exactly on a line, whichever way the part lies), as long as they are all within
/// [`POLE_REACH`] times `tol` of one of them (the one nearest to their middle), become that
/// one; what has two equal corners then goes. No corner is moved and none is added, and a
/// model that is still not a surface after it is not kept (see [`repair`]).
fn collapse_poles(vertices: &[[f32; 3]], tris: &mut Vec<Tri>, tol: f64, repairs: &mut Repairs) {
    let reach = POLE_REACH * tol;
    let within = |i: u32, j: u32, limit: f64| {
        let d = sub(point(vertices, i), point(vertices, j));
        dot(d, d) <= limit * limit
    };
    let mut sets = DisjointSets::new(vertices.len());
    let mut small: Vec<u32> = Vec::new();
    for [a, b, c] in tris.iter().map(|t| t.corners) {
        if within(a, b, 2.0 * reach) && within(b, c, 2.0 * reach) && within(c, a, 2.0 * reach) {
            sets.union(a, b);
            sets.union(a, c);
            small.extend([a, b, c]);
        }
    }
    small.sort_unstable();
    small.dedup();
    let mut clusters: HashMap<u32, Vec<u32>> = HashMap::new();
    for corner in small {
        clusters.entry(sets.find(corner)).or_default().push(corner);
    }
    let mut remap: HashMap<u32, u32> = HashMap::new();
    for members in clusters.values().filter(|m| m.len() > 1) {
        let middle = members.iter().fold([0.0; 3], |sum, &v| {
            let p = point(vertices, v);
            std::array::from_fn(|k| sum[k] + p[k] / members.len() as f64)
        });
        let distance2 = |v: u32| {
            let d = sub(point(vertices, v), middle);
            dot(d, d)
        };
        // the members are in order of index: `min_by` keeps the first of two at the same distance
        let Some(&keep) = members
            .iter()
            .min_by(|&&x, &&y| distance2(x).total_cmp(&distance2(y)))
        else {
            continue;
        };
        if members.iter().all(|&v| within(v, keep, reach)) {
            remap.extend(members.iter().filter(|&&v| v != keep).map(|&v| (v, keep)));
        }
    }
    if remap.is_empty() {
        return;
    }
    repairs.welded_vertices += remap.len();
    for tri in tris.iter_mut() {
        for corner in &mut tri.corners {
            if let Some(&keep) = remap.get(corner) {
                *corner = keep;
            }
        }
    }
    drop_repeated_corners(tris, repairs);
}

/// Merges the two ends of every side no longer than `tol` (the triangle it
/// belongs to has no area to speak of), as long as that keeps the surface a
/// surface. Corners that were duplicated a hair apart often leave such triangles
/// around them.
fn collapse_short_sides(
    vertices: &[[f32; 3]],
    tris: &mut Vec<Tri>,
    tol: f64,
    repairs: &mut Repairs,
) {
    for _ in 0..SLIVER_ROUNDS {
        // the two ends of the short side of every triangle that has one
        let needles: Vec<(u32, u32)> = tris
            .iter()
            .filter_map(|tri| short_side(vertices, tri.corners, tol))
            .collect();
        if needles.is_empty() {
            return;
        }

        let mut around: Vec<Vec<u32>> = vec![Vec::new(); vertices.len()];
        for (index, tri) in tris.iter().enumerate() {
            for &corner in &tri.corners {
                around[corner as usize].push(index as u32);
            }
        }
        let neighbours = |v: u32, tris: &[Tri]| -> HashSet<u32> {
            around[v as usize]
                .iter()
                .flat_map(|&t| tris[t as usize].corners)
                .filter(|&c| c != v)
                .collect()
        };

        let mut touched: HashSet<u32> = HashSet::new();
        let mut remap: HashMap<u32, u32> = HashMap::new();
        for (a, b) in needles {
            let (keep, gone) = (a.min(b), a.max(b));
            if touched.contains(&keep) || touched.contains(&gone) {
                continue;
            }
            // The corners across the edge, and the corners both ends are joined to:
            // merging keeps a surface only if they are the same.
            let opposite: HashSet<u32> = around[keep as usize]
                .iter()
                .map(|&t| tris[t as usize].corners)
                .filter(|c| c.contains(&gone))
                .flatten()
                .filter(|&c| c != keep && c != gone)
                .collect();
            let (near_keep, near_gone) = (neighbours(keep, tris), neighbours(gone, tris));
            let shared: HashSet<u32> = near_keep
                .intersection(&near_gone)
                .copied()
                .filter(|&c| c != keep && c != gone)
                .collect();
            if opposite.is_empty() || shared != opposite {
                continue;
            }
            touched.extend([keep, gone]);
            touched.extend(near_keep);
            touched.extend(near_gone);
            remap.insert(gone, keep);
        }
        if remap.is_empty() {
            return;
        }
        for tri in tris.iter_mut() {
            for corner in &mut tri.corners {
                if let Some(&keep) = remap.get(corner) {
                    *corner = keep;
                }
            }
        }
        drop_repeated_corners(tris, repairs);
    }
}

/// The ends of the shortest side of `corners`, if it is no longer than `tol`.
fn short_side(vertices: &[[f32; 3]], corners: [u32; 3], tol: f64) -> Option<(u32, u32)> {
    let [a, b, c] = corners;
    let [pa, pb, pc] = corners.map(|i| point(vertices, i));
    let (u, v, w) = (sub(pb, pa), sub(pc, pb), sub(pa, pc));
    let (shortest2, from, to) = [(dot(u, u), a, b), (dot(v, v), b, c), (dot(w, w), c, a)]
        .into_iter()
        .min_by(|x, y| x.0.total_cmp(&y.0))?;
    (shortest2 <= tol * tol).then_some((from, to))
}

/// A triangle whose three corners are different and lie on a line, which the checks call
/// degenerate: it joins the side `u`-`w` of the triangle across from it to the two
/// triangles along `u`-`m` and `m`-`w`, where `m` is the corner between the ends.
#[derive(Clone, Copy)]
struct Cap {
    index: usize,
    u: u32,
    w: u32,
    m: u32,
}

/// Whether the checks of [`crate::solid`] call the triangle on `corners` degenerate: its
/// area is no more than the share [`DEGENERATE_RATIO`] of the square of its longest side.
fn is_flat(vertices: &[[f32; 3]], [a, b, c]: [u32; 3]) -> bool {
    let (pa, pb, pc) = (point(vertices, a), point(vertices, b), point(vertices, c));
    let (u, v, w) = (sub(pb, pa), sub(pc, pa), sub(pc, pb));
    let longest2 = dot(u, u).max(dot(v, v)).max(dot(w, w));
    norm(cross(u, v)) <= DEGENERATE_RATIO * longest2
}

/// The ends of the longest side of a degenerate triangle and the corner between them, if
/// it has one: a side that is no longer than the other two, or a corner on the end of it,
/// does not make a cap.
fn cap_of(vertices: &[[f32; 3]], [a, b, c]: [u32; 3]) -> Option<(u32, u32, u32)> {
    if !is_flat(vertices, [a, b, c]) {
        return None;
    }
    let p = |i: u32| point(vertices, i);
    let length2 = |i: u32, j: u32| {
        let d = sub(p(i), p(j));
        dot(d, d)
    };
    let (_, u, w, m) = [
        (length2(a, b), a, b, c),
        (length2(b, c), b, c, a),
        (length2(c, a), c, a, b),
    ]
    .into_iter()
    .max_by(|x, y| x.0.total_cmp(&y.0))?;
    let (along, to_m) = (sub(p(w), p(u)), sub(p(m), p(u)));
    let t = dot(to_m, along) / dot(along, along);
    (t > 0.0 && t < 1.0).then_some((u, w, m))
}

/// Cuts out the caps: triangles with no area whose corners lie on a line, which close a
/// T-junction (a corner in the middle of the side of the triangle across from them) and
/// are too long for the needle step to merge. The triangle across the longest side is cut
/// in two at the middle corner, keeping its order of corners, and the cap goes: the two
/// other sides of the cap are then shared with the two halves exactly as they were
/// shared with the cap, the surface is the one it was, no corner moves and none is added.
///
/// A cap is left alone when the longest side is used by no other triangle (the mesh is
/// open there) or by more than one (it is not a surface), and when the triangle across
/// is degenerate itself (a strip of caps side by side): the others go first, and the
/// next round finds a triangle with an area across the cap that was waiting. Counted
/// among the triangles with no area that were removed.
fn cut_caps(vertices: &[[f32; 3]], tris: &mut Vec<Tri>, repairs: &mut Repairs) {
    for _ in 0..CAP_ROUNDS {
        if !cut_caps_once(vertices, tris, repairs) {
            return;
        }
    }
}

/// One round of [`cut_caps`], and whether it cut any cap.
fn cut_caps_once(vertices: &[[f32; 3]], tris: &mut Vec<Tri>, repairs: &mut Repairs) -> bool {
    let caps: Vec<Cap> = tris
        .iter()
        .enumerate()
        .filter_map(|(index, tri)| {
            cap_of(vertices, tri.corners).map(|(u, w, m)| Cap { index, u, w, m })
        })
        .collect();
    if caps.is_empty() {
        return false;
    }
    // Who uses the longest side of each cap.
    let mut users: HashMap<(u32, u32), Vec<usize>> = caps
        .iter()
        .map(|cap| (edge_key(cap.u, cap.w), Vec::new()))
        .collect();
    for (index, tri) in tris.iter().enumerate() {
        for side in 0..3 {
            let key = edge_key(tri.corners[side], tri.corners[(side + 1) % 3]);
            if let Some(list) = users.get_mut(&key) {
                list.push(index);
            }
        }
    }

    let mut taken = vec![false; tris.len()];
    let mut halves: Vec<Tri> = Vec::new();
    let mut cut = 0;
    for cap in &caps {
        let key = edge_key(cap.u, cap.w);
        let across: Vec<usize> = users[&key]
            .iter()
            .copied()
            .filter(|&t| t != cap.index)
            .collect();
        let [across] = across[..] else { continue };
        if taken[across] || is_flat(vertices, tris[across].corners) {
            continue;
        }
        // The triangle across runs along the side from `x` to `y`, and `p` is its third corner.
        let corners = tris[across].corners;
        let Some(side) = (0..3).find(|&k| edge_key(corners[k], corners[(k + 1) % 3]) == key) else {
            continue;
        };
        let (x, y, p) = (
            corners[side],
            corners[(side + 1) % 3],
            corners[(side + 2) % 3],
        );
        let Tri { flipped, added, .. } = tris[across];
        halves.push(Tri {
            corners: [x, cap.m, p],
            flipped,
            added,
        });
        halves.push(Tri {
            corners: [cap.m, y, p],
            flipped,
            added,
        });
        if added {
            repairs.added_triangles += 1;
        }
        taken[across] = true;
        taken[cap.index] = true;
        cut += 1;
    }
    if cut == 0 {
        return false;
    }
    repairs.removed_degenerate += cut;
    let mut index = 0;
    tris.retain(|_| {
        index += 1;
        !taken[index - 1]
    });
    tris.extend(halves);
    true
}

/// Keeps a triangle that appears several times once, and removes two that are the
/// same triangle facing opposite ways (an internal wall of no thickness).
fn remove_duplicates(tris: &mut Vec<Tri>, repairs: &mut Repairs) {
    // sorted corners -> indices of the triangles with the same facing, and of the others
    let mut groups: HashMap<[u32; 3], (Vec<usize>, Vec<usize>)> = HashMap::new();
    for (index, tri) in tris.iter().enumerate() {
        let mut sorted = tri.corners;
        sorted.sort_unstable();
        let [a, b, c] = tri.corners;
        let even = [a, b, c] == sorted || [b, c, a] == sorted || [c, a, b] == sorted;
        let entry = groups.entry(sorted).or_default();
        if even { &mut entry.0 } else { &mut entry.1 }.push(index);
    }
    let mut remove = vec![false; tris.len()];
    for (even, odd) in groups.values().filter(|(e, o)| e.len() + o.len() > 1) {
        let keep = match even.len().cmp(&odd.len()) {
            std::cmp::Ordering::Greater => even.first(),
            std::cmp::Ordering::Less => odd.first(),
            std::cmp::Ordering::Equal => None,
        };
        for &index in even.iter().chain(odd) {
            if Some(&index) != keep {
                remove[index] = true;
            }
        }
    }
    let removed = remove.iter().filter(|&&r| r).count();
    if removed == 0 {
        return;
    }
    repairs.removed_duplicates += removed;
    let mut index = 0;
    tris.retain(|_| {
        index += 1;
        !remove[index - 1]
    });
}

/// Takes out the stray triangles that `fill_holes` closed with their own twin, and says
/// whether it took out any.
///
/// A triangle that floats free has three open sides, so the loop it makes is a hole of three
/// corners, and the triangle that closes it is the same triangle turned the other way: a
/// closed shell with no volume, which the export refuses. Such a pair is a wall of no
/// thickness, which [`remove_duplicates`] takes out, and the hole is not counted as closed.
fn cancel_closed_islands(tris: &mut Vec<Tri>, repairs: &mut Repairs) -> bool {
    if repairs.added_triangles == 0 {
        return false;
    }
    let added = |tris: &[Tri]| tris.iter().filter(|t| t.added).count();
    let before = added(tris);
    let mut removed = Repairs::default();
    remove_duplicates(tris, &mut removed);
    let gone = before - added(tris);
    repairs.removed_duplicates += removed.removed_duplicates - gone;
    repairs.added_triangles -= gone;
    repairs.filled_holes = repairs.filled_holes.saturating_sub(gone);
    removed.removed_duplicates > 0
}

/// Makes neighbouring triangles agree on which side is outside, piece by piece,
/// turning the smaller half of each piece.
fn orient(tris: &mut [Tri]) {
    let count = tris.len();
    // across every edge shared by exactly two triangles: the neighbour, and
    // whether both run along the edge the same way (then one must be turned)
    let mut across = vec![[(u32::MAX, false); 3]; count];
    let mut known = vec![0usize; count];
    for group in edge_uses(tris).chunk_by(same_edge) {
        if let [a, b] = group {
            let same_way = a.from == b.from;
            for (me, other) in [(a, b), (b, a)] {
                let slot = &mut known[me.triangle as usize];
                across[me.triangle as usize][*slot] = (other.triangle, same_way);
                *slot += 1;
            }
        }
    }

    let mut turn = vec![u8::MAX; count];
    for seed in 0..count {
        if turn[seed] != u8::MAX {
            continue;
        }
        turn[seed] = 0;
        let mut members = vec![seed];
        let mut stack = vec![seed];
        while let Some(t) = stack.pop() {
            for &(n, same_way) in &across[t][..known[t]] {
                let wanted = turn[t] ^ u8::from(same_way);
                if turn[n as usize] == u8::MAX {
                    turn[n as usize] = wanted;
                    stack.push(n as usize);
                    members.push(n as usize);
                }
            }
        }
        let to_turn = members.iter().filter(|&&m| turn[m] == 1).count();
        if to_turn * 2 > members.len() {
            members.iter().for_each(|&m| turn[m] ^= 1);
        }
    }
    for (tri, &flip) in tris.iter_mut().zip(&turn) {
        if flip == 1 {
            tri.turn();
        }
    }
}

/// Closes every hole with triangles between the corners of its edge.
fn fill_holes(vertices: &[[f32; 3]], tris: &mut Vec<Tri>, repairs: &mut Repairs) {
    let mut edges: HashSet<(u32, u32)> = HashSet::new();
    let mut half_edges: Vec<(u32, u32)> = Vec::new();
    for group in edge_uses(tris).chunk_by(same_edge) {
        edges.insert(edge_key(group[0].from, group[0].to));
        if let [only] = group {
            half_edges.push((only.from, only.to));
        }
    }
    if half_edges.is_empty() {
        return;
    }
    for hole in trace_loops(&mut half_edges) {
        if !(3..=MAX_HOLE).contains(&hole.len()) {
            continue;
        }
        let Some(filling) = triangulate(vertices, &hole, &edges) else {
            continue;
        };
        for corners in filling {
            for side in 0..3 {
                edges.insert(edge_key(corners[side], corners[(side + 1) % 3]));
            }
            tris.push(Tri {
                corners,
                flipped: false,
                added: true,
            });
            repairs.added_triangles += 1;
        }
        repairs.filled_holes += 1;
    }
}

/// Chains the sides that have no neighbour into closed loops, each in the
/// direction the triangles run along it.
fn trace_loops(half_edges: &mut [(u32, u32)]) -> Vec<Vec<u32>> {
    half_edges.sort_unstable();
    let mut outgoing: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(from, to) in half_edges.iter() {
        outgoing.entry(from).or_default().push(to);
    }
    let mut used: HashSet<(u32, u32)> = HashSet::new();
    let mut loops = Vec::new();
    for &(start, first) in half_edges.iter() {
        if !used.insert((start, first)) {
            continue;
        }
        let mut path = vec![start];
        let mut position: HashMap<u32, usize> = HashMap::from([(start, 0)]);
        let mut current = first;
        loop {
            if current == path[0] {
                loops.push(path);
                break;
            }
            if let Some(&at) = position.get(&current) {
                // The chain came back to a corner it passed: that part is a loop
                // of its own (two holes touching at a corner).
                let cycle = path.split_off(at);
                for v in &cycle {
                    position.remove(v);
                }
                loops.push(cycle);
            }
            position.insert(current, path.len());
            path.push(current);
            let next = outgoing.get(&current).and_then(|list| {
                list.iter()
                    .copied()
                    .find(|&n| !used.contains(&(current, n)))
            });
            let Some(next) = next else { break };
            used.insert((current, next));
            current = next;
        }
    }
    loops
}

/// Triangulates the hole whose edge runs through `hole` (in the direction of the
/// triangles around it) with triangles that run the other way along it, by ear
/// clipping in the plane that fits the loop. Never adds a vertex, never uses an
/// edge that exists already, never makes a triangle without area. `None` when it
/// cannot be done.
fn triangulate(
    vertices: &[[f32; 3]],
    hole: &[u32],
    edges: &HashSet<(u32, u32)>,
) -> Option<Vec<[u32; 3]>> {
    let mut polygon: Vec<u32> = hole.iter().rev().copied().collect();
    let corner_points: Vec<[f64; 3]> = polygon.iter().map(|&v| point(vertices, v)).collect();
    let n = corner_points.len() as f64;
    let centre = corner_points
        .iter()
        .fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]);
    let centre = centre.map(|c| c / n);

    // Newell's normal: the direction of the plane of the loop, and which way
    // round the loop runs.
    let mut normal = [0.0; 3];
    for (i, &p) in corner_points.iter().enumerate() {
        let q = corner_points[(i + 1) % corner_points.len()];
        let c = cross(sub(p, centre), sub(q, centre));
        normal = [normal[0] + c[0], normal[1] + c[1], normal[2] + c[2]];
    }
    let length = norm(normal);
    if length == 0.0 {
        return None;
    }
    let normal = normal.map(|c| c / length);
    let reach2 = corner_points
        .iter()
        .map(|&p| {
            let d = sub(p, centre);
            dot(d, d)
        })
        .fold(0.0, f64::max);
    let minimum_area2 = EAR_AREA * reach2;

    let p = |v: u32| point(vertices, v);
    let mut filling: Vec<[u32; 3]> = Vec::with_capacity(polygon.len() - 2);
    let mut diagonals: HashSet<(u32, u32)> = HashSet::new();
    while polygon.len() > 3 {
        let m = polygon.len();
        let mut best: Option<(usize, f64)> = None;
        for i in 0..m {
            let (a, b, c) = (polygon[(i + m - 1) % m], polygon[i], polygon[(i + 1) % m]);
            let (pa, pb, pc) = (p(a), p(b), p(c));
            let area2 = dot(cross(sub(pb, pa), sub(pc, pa)), normal);
            if area2 <= minimum_area2 {
                continue;
            }
            let diagonal = edge_key(a, c);
            if edges.contains(&diagonal) || diagonals.contains(&diagonal) {
                continue;
            }
            let blocked = polygon
                .iter()
                .filter(|&&v| v != a && v != b && v != c)
                .any(|&v| in_triangle(p(v), [pa, pb, pc], normal));
            if blocked {
                continue;
            }
            let quality = 2.0 * 3f64.sqrt() * area2 / side_squares(pa, pb, pc);
            if best.is_none_or(|(_, q)| quality > q) {
                best = Some((i, quality));
            }
        }
        let (i, _) = best?;
        let (a, b, c) = (polygon[(i + m - 1) % m], polygon[i], polygon[(i + 1) % m]);
        filling.push([a, b, c]);
        diagonals.insert(edge_key(a, c));
        polygon.remove(i);
    }
    let [a, b, c] = [polygon[0], polygon[1], polygon[2]];
    let area2 = dot(cross(sub(p(b), p(a)), sub(p(c), p(a))), normal);
    if area2 <= minimum_area2 {
        return None;
    }
    filling.push([a, b, c]);
    Some(filling)
}

fn side_squares(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let (u, v, w) = (sub(b, a), sub(c, b), sub(a, c));
    dot(u, u) + dot(v, v) + dot(w, w)
}

/// True if `p`, seen along `normal`, is inside the triangle `[a, b, c]` (run
/// counter-clockwise about `normal`) or on its edge.
fn in_triangle(p: [f64; 3], [a, b, c]: [[f64; 3]; 3], normal: [f64; 3]) -> bool {
    [(a, b), (b, c), (c, a)]
        .into_iter()
        .all(|(from, to)| dot(cross(sub(to, from), sub(p, from)), normal) >= 0.0)
}

/// Turns around the closed pieces that face the wrong way, from the outside in, by the rule
/// of the export (see `nesting`): a piece that is inside no other must face outwards; a piece
/// inside a cavity (a piece that faces inwards) must face outwards, since it is a solid in the
/// cavity; a piece inside a solid keeps the way it faces, inwards for a cavity and outwards for
/// an overlapping solid. Does nothing when no closed piece faces outwards: a whole model that
/// faces inwards is turned around by the export itself.
///
/// A piece that is turned was inside out, and so may be what is inside it: a hollow part
/// with every normal reversed has its outer wall facing inwards and its cavity facing
/// outwards. Turning the wall alone made the cavity a solid inside a solid, with the
/// volume of both added and no word said; every piece in a wall that was turned faces the way
/// its depth asks (outwards at an even depth, inwards at an odd one, counted from the wall),
/// which makes the part what it was, a hollow one.
fn orient_shells(vertices: &[[f32; 3]], tris: &mut [Tri]) {
    let uses = edge_uses(tris);
    let mut pieces = DisjointSets::new(tris.len());
    let mut open = vec![false; tris.len()];
    for group in uses.chunk_by(same_edge) {
        if let [a, b] = group {
            pieces.union(a.triangle, b.triangle);
        } else {
            group.iter().for_each(|u| open[u.triangle as usize] = true);
        }
    }

    let mut shells: Vec<(u32, Vec<usize>)> = Vec::new();
    let mut index_of: HashMap<u32, usize> = HashMap::new();
    for t in 0..tris.len() {
        let root = pieces.find(t as u32);
        let slot = *index_of.entry(root).or_insert_with(|| {
            shells.push((root, Vec::new()));
            shells.len() - 1
        });
        shells[slot].1.push(t);
    }
    if shells.len() < 2 {
        return;
    }

    // Volumes from the centre of the model, as `solid` does.
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for vertex in vertices {
        for axis in 0..3 {
            let c = f64::from(vertex[axis]);
            min[axis] = min[axis].min(c);
            max[axis] = max[axis].max(c);
        }
    }
    let origin: [f64; 3] = std::array::from_fn(|i| (min[i] + max[i]) * 0.5);
    let size = norm(sub(max, min));
    let corners = |tri: &Tri| tri.corners.map(|c| sub(point(vertices, c), origin));

    // The closed pieces that enclose a volume (the others are left alone), and which way each faces.
    let mut faces_out: Vec<Option<bool>> = vec![None; shells.len()];
    let mut outward = 0;
    let mut volumes: Vec<f64> = Vec::new();
    let mut numbered: Vec<usize> = Vec::new();
    let mut shell_of = vec![nesting::NO_SHELL; tris.len()];
    for (shell, (_, members)) in shells.iter().enumerate() {
        if members.iter().any(|&t| open[t]) {
            continue;
        }
        let six_volumes: f64 = members
            .iter()
            .map(|&t| {
                let [a, b, c] = corners(&tris[t]);
                dot(a, cross(b, c))
            })
            .sum();
        let volume = six_volumes / 6.0;
        if volume.abs() <= FLAT_VOLUME * size.powi(3) {
            continue;
        }
        faces_out[shell] = Some(volume > 0.0);
        outward += usize::from(volume > 0.0);
        for &t in members {
            shell_of[t] = numbered.len() as u32;
        }
        numbered.push(shell);
        volumes.push(volume);
    }
    if outward == 0 {
        return;
    }

    // Which piece is inside which: the innermost container of every closed piece.
    let mesh = Mesh {
        vertices: vertices.to_vec(),
        triangles: tris.iter().map(|t| t.corners).collect(),
        ..Mesh::default()
    };
    let nesting::Arrangement {
        container,
        crossing,
    } = nesting::arrange(&mesh, &shell_of, &volumes);
    let depth_of = |mut piece: usize| {
        let mut depth = 0;
        while let Some(parent) = container[piece] {
            depth += 1;
            piece = parent;
        }
        depth
    };
    let mut order: Vec<usize> = (0..numbered.len()).collect();
    order.sort_by_key(|&p| (depth_of(p), p));

    // From the outside in: `faces` is how each piece will face, `wall` the piece that was turned
    // for being inside out and in nothing, which everything inside it follows, and how deep it lies there.
    let mut turn = vec![false; numbered.len()];
    let mut faces: Vec<bool> = volumes.iter().map(|&v| v > 0.0).collect();
    let mut wall: Vec<Option<usize>> = vec![None; numbered.len()];
    for &piece in &order {
        let out = faces[piece];
        match container[piece] {
            None => {
                // A piece that faces inwards and is in nothing is a flipped part, unless it
                // pokes out of a solid it is partly in: that is a cavity open to the outside,
                // which is no flipped part and which the export refuses.
                if !out && !crossing[piece] {
                    turn[piece] = true;
                    faces[piece] = true;
                    wall[piece] = Some(0);
                }
            }
            Some(parent) => {
                let want = match wall[parent] {
                    // Inside a wall that was turned: outwards at an even depth, inwards at an odd one.
                    Some(depth) => {
                        wall[piece] = Some(depth + 1);
                        (depth + 1) % 2 == 0
                    }
                    // Inside a cavity: a solid in it, so outwards. Inside a solid: as it is.
                    None => out || !faces[parent],
                };
                if want != out {
                    turn[piece] = true;
                    faces[piece] = want;
                }
            }
        }
    }

    for (piece, &shell) in numbered.iter().enumerate() {
        if turn[piece] {
            for &t in &shells[shell].1 {
                tris[t].turn();
            }
        }
    }
}

/// The mesh of the surviving triangles, with the vertices they use.
fn compact(vertices: &[[f32; 3]], tris: &[Tri]) -> Mesh {
    let mut new_index = vec![u32::MAX; vertices.len()];
    let mut kept = Vec::new();
    let mut triangles = Vec::with_capacity(tris.len());
    for tri in tris {
        let mut corners = tri.corners;
        for corner in &mut corners {
            let slot = &mut new_index[*corner as usize];
            if *slot == u32::MAX {
                *slot = kept.len() as u32;
                kept.push(vertices[*corner as usize]);
            }
            *corner = *slot;
        }
        triangles.push(corners);
    }
    Mesh {
        vertices: kept,
        triangles,
        resolution: 0.0,
        offset: [0.0; 3],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solid::{Blocker, prepare};
    use crate::testutil::{
        Tri as Triangle, cube, model_of, polygon, prism, revolution, turned, unit_cube, uv_sphere,
        voxels,
    };

    fn volume_of(model: &LoadedModel) -> f64 {
        model.report.signed_volume
    }

    /// The repaired model, which must exist and be exportable.
    fn repaired(triangles: &[Triangle]) -> Repaired {
        let model = model_of(triangles);
        assert!(
            !blockers(&model).is_empty(),
            "the test model must be broken"
        );
        let done = repair(&model).expect("something to repair");
        assert!(
            blockers(&done.model).is_empty(),
            "still not exportable: {:?}",
            blockers(&done.model)
        );
        done
    }

    /// The diagonal of the box that holds `triangles`.
    fn size_of(triangles: &[Triangle]) -> f64 {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for corner in triangles.iter().flatten() {
            for axis in 0..3 {
                min[axis] = min[axis].min(f64::from(corner[axis]));
                max[axis] = max[axis].max(f64::from(corner[axis]));
            }
        }
        norm(sub(max, min))
    }

    /// `triangles` with the corner `pole`, where a fan of triangles meets, spread over `count`
    /// corners `step` apart on a line along z, as a mesher writes the pole of a sphere or the tip
    /// of a cone: each triangle of the fan keeps one of the corners (the first ones one, the
    /// next ones the next), a triangle between two of them is added where the corner of the
    /// ring that the two share is, and the hole that the line of corners makes is closed with
    /// triangles of no area.
    fn with_spread_pole(
        triangles: &[Triangle],
        pole: [f32; 3],
        step: f64,
        count: usize,
    ) -> Vec<Triangle> {
        let (fan, mut out): (Vec<Triangle>, Vec<Triangle>) =
            triangles.iter().partition(|t| t.contains(&pole));
        let spokes: Vec<[[f32; 3]; 2]> = fan
            .iter()
            .map(|t| {
                let k = t.iter().position(|c| *c == pole).unwrap();
                [t[(k + 1) % 3], t[(k + 2) % 3]]
            })
            .collect();
        // the spokes in the order they go round the pole
        let mut ring = vec![spokes[0]];
        while ring.len() < spokes.len() {
            let last = ring[ring.len() - 1][1];
            ring.push(*spokes.iter().find(|s| s[0] == last).unwrap());
        }
        let m = ring.len();
        assert!(m >= count, "a corner for each of the spokes at most");
        let corner = |k: usize| {
            [
                pole[0],
                pole[1],
                (f64::from(pole[2]) + k as f64 * step) as f32,
            ]
        };
        let group = |j: usize| j * count / m;
        for (j, &[a, b]) in ring.iter().enumerate() {
            out.push([corner(group(j)), a, b]);
            let before = group((j + m - 1) % m);
            if before != group(j) {
                out.push([corner(before), a, corner(group(j))]);
            }
        }
        for k in 1..count - 1 {
            out.push([corner(0), corner(k), corner(k + 1)]);
        }
        out
    }

    /// Two shapes that touch at `at`, a pole of each, which are spread over the same line of
    /// corners: seven for `low`, `step` apart, and three for `high`, in the same places.
    fn poles_that_touch(
        low: &[Triangle],
        high: &[Triangle],
        at: [f32; 3],
        step: f64,
    ) -> Vec<Triangle> {
        let mut triangles = with_spread_pole(low, at, step, 7);
        triangles.extend(with_spread_pole(high, at, 3.0 * step, 3));
        triangles
    }

    /// What the repair that does not look for poles leaves in the way of the export.
    fn left_by_the_first_try(model: &LoadedModel) -> Vec<Blocker> {
        let (mesh, _) = repair_mesh(&model.mesh);
        let report = analyze(&mesh);
        blockers(&LoadedModel {
            path: model.path.clone(),
            format: model.format,
            stl_kind: model.stl_kind,
            declared_unit: model.declared_unit,
            mesh,
            report,
            warnings: Vec::new(),
            object: None,
        })
    }

    /// The shapes with a spread pole, the corners a quarter of the weld distance apart times
    /// `spread`: a sphere, a cone and a cylinder (the centres of the fans that close it), and two
    /// spheres and two cones that touch at their poles, spread over the same line of corners
    /// (the triangles that close them are then on the same sides).
    fn shapes_with_spread_poles(size: f64, spread: f64) -> Vec<(&'static str, Vec<Triangle>)> {
        let r = size as f32;
        let step = |shape: &[Triangle]| 0.25 * spread * WELD_RATIO * size_of(shape);
        let sphere = uv_sphere(8, 12, r);
        let cone = revolution(&[(0.0, 0.0), (size, 0.0), (0.0, 1.5 * size)], 12);
        let cylinder = revolution(
            &[
                (0.0, 0.0),
                (size, 0.0),
                (size, 2.0 * size),
                (0.0, 2.0 * size),
            ],
            12,
        );
        let mut shapes = Vec::new();

        let pole = [0.0, 0.0, r];
        shapes.push((
            "a sphere",
            with_spread_pole(&sphere, pole, step(&sphere), 7),
        ));
        let apex = [0.0, 0.0, (1.5 * size) as f32];
        shapes.push(("a cone", with_spread_pole(&cone, apex, step(&cone), 7)));
        let mut cylinder_ends = with_spread_pole(&cylinder, [0.0, 0.0, 0.0], step(&cylinder), 7);
        cylinder_ends = with_spread_pole(
            &cylinder_ends,
            [0.0, 0.0, (2.0 * size) as f32],
            step(&cylinder),
            7,
        );
        shapes.push(("a cylinder", cylinder_ends));

        let upper: Vec<Triangle> = sphere
            .iter()
            .map(|t| t.map(|[x, y, z]| [x, y, z + 2.0 * r]))
            .collect();
        let both: Vec<Triangle> = sphere.iter().chain(&upper).copied().collect();
        let h = (1.5 * size) as f32;
        let mirrored: Vec<Triangle> = cone
            .iter()
            .map(|&[a, b, c]| [a, c, b].map(|[x, y, z]| [x, y, 2.0 * h - z]))
            .collect();
        let hourglass: Vec<Triangle> = cone.iter().chain(&mirrored).copied().collect();
        let (spheres, cones) = (
            poles_that_touch(&sphere, &upper, pole, step(&both)),
            poles_that_touch(&cone, &mirrored, apex, step(&hourglass)),
        );
        shapes.push(("two spheres", spheres));
        shapes.push(("two cones", cones));
        shapes
    }

    /// What `triangles` come to when the repair is done, if they need it: the triangles, and
    /// whether the export would take them.
    fn repaired_or_as_they_are(triangles: &[Triangle]) -> (usize, bool) {
        let model = model_of(triangles);
        match repair(&model) {
            Some(done) => (
                done.model.mesh.triangle_count(),
                blockers(&done.model).is_empty(),
            ),
            None => (model.mesh.triangle_count(), blockers(&model).is_empty()),
        }
    }

    #[test]
    fn a_pole_spread_over_a_line_of_corners_is_made_one_corner_whatever_the_size_and_the_turn() {
        let angles = [0.3, 0.5, 0.7];
        let mut counts: HashMap<&str, Vec<usize>> = HashMap::new();
        for scale in [0.1, 1.0, 10.0] {
            for turn in [false, true] {
                for (name, triangles) in shapes_with_spread_poles(scale, 1.0) {
                    let triangles = if turn {
                        turned(
                            &triangles,
                            angles,
                            [0.1 * scale, -0.2 * scale, 0.05 * scale],
                        )
                    } else {
                        triangles
                    };
                    let (count, exportable) = repaired_or_as_they_are(&triangles);
                    assert!(exportable, "{name} x{scale} turned {turn}: not exportable");
                    // a shape that touches another one is not a surface until the pole is
                    // one corner, whichever way it lies: the others need the repair only
                    // while the triangles with no area are exactly on a line
                    if name.starts_with("two") || !turn {
                        counts.entry(name).or_default().push(count);
                    }
                }
            }
        }
        for (name, counts) in counts {
            assert!(
                counts.windows(2).all(|w| w[0] == w[1]),
                "{name}: the triangles that are left depend on the size or on the turn: {counts:?}"
            );
        }
    }

    #[test]
    fn two_poles_that_touch_are_no_surface_for_the_repair_that_leaves_the_corners_as_they_are() {
        for (name, triangles) in shapes_with_spread_poles(1.0, 1.0)
            .into_iter()
            .filter(|(name, _)| name.starts_with("two"))
        {
            let left = left_by_the_first_try(&model_of(&triangles));
            assert!(
                left.iter()
                    .any(|b| matches!(b, Blocker::NonManifoldEdges(_))),
                "{name}: {left:?}"
            );
        }
    }

    #[test]
    fn a_spread_wider_than_a_few_weld_distances_is_not_made_one_corner() {
        for (name, triangles) in shapes_with_spread_poles(1.0, 40.0)
            .into_iter()
            .filter(|(name, _)| name.starts_with("two"))
        {
            let (_, exportable) = repaired_or_as_they_are(&triangles);
            assert!(
                !exportable,
                "{name}: the corners are not a pole, they are apart"
            );
        }
    }

    #[test]
    fn a_real_opening_next_to_poles_that_touch_is_still_refused() {
        // a band of the first sphere is missing: two openings of 300 corners, more than
        // the repair closes
        let sphere = uv_sphere(8, 300, 1.0);
        let upper: Vec<Triangle> = sphere
            .iter()
            .map(|t| t.map(|[x, y, z]| [x, y, z + 2.0]))
            .collect();
        let with_a_band_missing: Vec<Triangle> = sphere
            .iter()
            .filter(|t| {
                let z = (t[0][2] + t[1][2] + t[2][2]) / 3.0;
                !(z > 0.0 && z < 0.38)
            })
            .copied()
            .collect();
        let step = 0.25 * WELD_RATIO * size_of(&upper);
        let triangles = poles_that_touch(&with_a_band_missing, &upper, [0.0, 0.0, 1.0], step);
        let model = model_of(&triangles);
        let left = repair(&model).map_or_else(|| blockers(&model), |d| blockers(&d.model));
        assert!(
            left.iter().any(|b| matches!(b, Blocker::BoundaryEdges(_))),
            "{left:?}"
        );
    }

    #[test]
    fn a_valid_solid_is_left_alone() {
        assert!(repair(&model_of(&unit_cube())).is_none());
        // ... also when it faces inwards: the export turns that one around itself.
        assert!(repair(&model_of(&cube([0.0; 3], 1.0, true))).is_none());
    }

    #[test]
    fn a_missing_face_is_closed_with_its_own_corners() {
        let mut broken = unit_cube();
        broken.truncate(broken.len() - 2); // a whole face is two triangles
        let done = repaired(&broken);
        assert_eq!(done.repairs.filled_holes, 1);
        assert_eq!(done.repairs.added_triangles, 2);
        assert_eq!(done.model.mesh.vertex_count(), 8, "no vertex is added");
        assert!((volume_of(&done.model) - 1.0).abs() < 1e-9);
        assert!(prepare(&done.model).is_ok());
    }

    #[test]
    fn a_single_missing_triangle_is_closed() {
        let mut broken = unit_cube();
        broken.remove(3);
        let done = repaired(&broken);
        assert_eq!(
            (done.repairs.filled_holes, done.repairs.added_triangles),
            (1, 1)
        );
        assert!((volume_of(&done.model) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn the_open_end_of_a_round_part_gets_one_flat_face() {
        let profile = polygon(32, 5.0, [0.0, 0.0], 0.0);
        let mut broken = prism(&profile, 0.0, 10.0);
        let whole = model_of(&broken);
        // drop the 30 triangles of the top cap: they are the ones at z = 10
        broken.retain(|t| !t.iter().all(|c| c[2] == 10.0));
        let done = repaired(&broken);
        assert_eq!(done.repairs.filled_holes, 1);
        assert_eq!(done.repairs.added_triangles, 30);
        assert!((volume_of(&done.model) - volume_of(&whole)).abs() < 1e-3);
    }

    #[test]
    fn a_hole_in_a_curved_surface_is_closed() {
        let mut broken = uv_sphere(12, 16, 10.0);
        let whole = model_of(&broken);
        // two neighbouring triangles halfway up, then another one apart
        broken.drain(40..42);
        broken.remove(100);
        let done = repaired(&broken);
        assert_eq!(done.repairs.filled_holes, 2);
        assert!((volume_of(&done.model) - volume_of(&whole)).abs() < 1e-6);
    }

    #[test]
    fn triangles_that_face_the_wrong_way_are_turned() {
        let mut broken = unit_cube();
        for index in [1, 4, 9] {
            broken[index].swap(1, 2);
        }
        let done = repaired(&broken);
        assert_eq!(done.repairs.flipped_triangles, 3);
        assert_eq!(done.repairs.filled_holes, 0);
        assert!((volume_of(&done.model) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn more_than_half_of_a_piece_turned_means_the_rest_is_what_is_turned() {
        let mut broken = unit_cube();
        for triangle in broken.iter_mut().take(9) {
            triangle.swap(1, 2);
        }
        let done = repaired(&broken);
        assert_eq!(done.repairs.flipped_triangles, 3);
    }

    #[test]
    fn repeated_triangles_are_kept_once_and_opposite_pairs_cancel() {
        let mut broken = unit_cube();
        broken.push(broken[2]); // the same triangle twice
        let done = repaired(&broken);
        assert_eq!(done.repairs.removed_duplicates, 1);

        // a wall of no thickness inside a closed solid: the same triangle, both ways
        let mut broken = unit_cube();
        let mut back = broken[5];
        back.swap(1, 2);
        broken.extend([broken[5], back]);
        let done = repaired(&broken);
        assert_eq!(
            done.repairs.removed_duplicates, 2,
            "the added pair cancels out"
        );
        assert_eq!(done.model.mesh.triangle_count(), 12);
    }

    #[test]
    fn a_crack_between_two_faces_is_welded() {
        // The right face of the cube is shifted a millionth: its corners are not
        // the corners of its neighbours and the surface has a slit all round.
        let mut broken = unit_cube();
        for triangle in &mut broken {
            if triangle.iter().all(|c| c[0] == 1.0) {
                for corner in triangle.iter_mut() {
                    corner[0] = 1.000_001;
                }
            }
        }
        let model = model_of(&broken);
        assert!(model.report.boundary_edges > 0);
        let done = repair(&model).expect("a crack to weld");
        assert!(blockers(&done.model).is_empty());
        assert_eq!(done.repairs.welded_vertices, 4);
        assert_eq!(done.repairs.filled_holes, 0);
        assert_eq!(done.model.mesh.vertex_count(), 8);
    }

    #[test]
    fn a_triangle_repeated_a_hair_apart_is_welded_and_removed() {
        // One triangle of the cube is there twice: once where it belongs, so that it
        // closes the edges of its neighbours, and once with its corners a millionth
        // off, so that it hangs loose. The loose copy has no corner on the boundary
        // that its twin does not hide, yet it must join the twin and go.
        let mut broken = unit_cube();
        let mut loose = broken[3];
        for corner in &mut loose {
            for c in corner.iter_mut() {
                *c += if *c == 0.0 { 1e-6 } else { -1e-6 };
            }
        }
        broken.push(loose);
        let model = model_of(&broken);
        let done = repair(&model).expect("a stray triangle to weld");
        assert!(blockers(&done.model).is_empty());
        assert_eq!(done.model.mesh.vertex_count(), 8);
        assert_eq!(done.model.mesh.triangle_count(), 12);
        assert_eq!(done.repairs.removed_duplicates, 1);
        assert!((volume_of(&done.model) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn the_result_does_not_depend_on_the_order_of_the_hash_tables() {
        // Every hash table of the standard library starts from its own random seed, in
        // each run and on each system. A repair that depended on the order in which one
        // is walked would give another mesh each time, so damage a sphere in every way
        // at once and repair it again and again: the answer must always be the same.
        let mut broken = uv_sphere(12, 16, 3.0);
        let mut state = 0x2545_F491_u32;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for triangle in &mut broken {
            if next() % 7 == 0 {
                triangle.swap(1, 2); // turned inwards
            }
            if next() % 5 == 0 {
                for corner in triangle.iter_mut() {
                    corner[0] += 1e-6; // a crack all round it
                }
            }
        }
        let repeated: Vec<Triangle> = broken.iter().step_by(11).copied().collect();
        broken.extend(repeated);
        for index in [200, 61, 5] {
            broken.remove(index); // holes
        }
        let model = model_of(&broken);
        let (first, repairs) = repair_mesh(&model.mesh);
        assert!(!repairs.is_empty());
        for _ in 0..30 {
            assert_eq!(repair_mesh(&model.mesh).0, first);
        }
    }

    #[test]
    fn a_needle_triangle_is_merged_away() {
        // Split the edge between two triangles of the cube at a point a billionth
        // from one end: the two triangles around that point are needles.
        let triangles = unit_cube();
        let (a, b) = (0..triangles.len())
            .flat_map(|i| (i + 1..triangles.len()).map(move |j| (i, j)))
            .find(|&(i, j)| {
                triangles[i]
                    .iter()
                    .filter(|c| triangles[j].contains(c))
                    .count()
                    == 2
            })
            .expect("two triangles share an edge");
        let shared: Vec<[f32; 3]> = triangles[a]
            .iter()
            .copied()
            .filter(|c| triangles[b].contains(c))
            .collect();
        let (p, q) = (shared[0], shared[1]);
        let m = [
            p[0] + (q[0] - p[0]) * 1e-9,
            p[1] + (q[1] - p[1]) * 1e-9,
            p[2] + (q[2] - p[2]) * 1e-9,
        ];
        let split = |t: Triangle| -> Vec<Triangle> {
            // the triangle t has the edge p-q: cut it at m
            let third = t.iter().copied().find(|c| *c != p && *c != q).unwrap();
            let at = |c: [f32; 3]| t.iter().position(|x| *x == c).unwrap();
            let forward = (at(p) + 1) % 3 == at(q);
            if forward {
                vec![[p, m, third], [m, q, third]]
            } else {
                vec![[q, m, third], [m, p, third]]
            }
        };
        let mut needled: Vec<Triangle> = triangles
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != a && *i != b)
            .map(|(_, t)| *t)
            .collect();
        needled.extend(split(triangles[a]));
        needled.extend(split(triangles[b]));

        let model = model_of(&needled);
        assert!(
            model.report.degenerate_triangles > 0,
            "no needle in the test"
        );
        assert!(!blockers(&model).is_empty());
        let done = repair(&model).expect("needles to merge");
        assert!(blockers(&done.model).is_empty());
        assert_eq!(done.repairs.removed_degenerate, 2);
        assert_eq!(done.model.mesh.triangle_count(), 12);
    }

    #[test]
    fn a_loose_piece_that_faces_inwards_is_turned_but_a_cavity_is_not() {
        // two cubes apart, one inside out
        let mut two = cube([0.0; 3], 1.0, false);
        two.extend(cube([5.0, 0.0, 0.0], 1.0, true));
        let done = repaired(&two);
        assert_eq!(done.repairs.flipped_triangles, 12);
        assert!((volume_of(&done.model) - 2.0).abs() < 1e-9);

        // a small cube inside a big one, inside out: a cavity, which the export takes as it is
        let mut hollow = cube([0.0; 3], 10.0, false);
        hollow.extend(cube([4.0, 4.0, 4.0], 2.0, true));
        let model = model_of(&hollow);
        assert!(blockers(&model).is_empty());
        assert!(repair(&model).is_none(), "a cavity is not repaired");
    }

    #[test]
    fn a_hollow_part_that_is_inside_out_is_turned_whole_not_left_as_two_solids() {
        // Every normal reversed: the outer wall faces inwards and the cavity outwards.
        // Turning only the wall made a solid inside a solid (volume 9000 for a hollow
        // box of 7000, and no word said); the part is turned whole and is the hollow part
        // the right way round, a solid with a void.
        let mut broken = cube([0.0; 3], 20.0, true);
        broken.extend(cube([5.0; 3], 10.0, false));
        let done = repair(&model_of(&broken)).expect("the wall is turned");
        assert!((volume_of(&done.model) - 7000.0).abs() < 1e-6);
        assert_eq!(done.repairs.flipped_triangles, 24);
        assert!(blockers(&done.model).is_empty());
        let solid = prepare(&done.model).unwrap();
        assert_eq!((solid.solids(), solid.voids()), (1, 1));
        // with a ball in the cavity, turned like the rest (the wall, the cavity, the ball)
        broken.extend(cube([8.0; 3], 4.0, true));
        let done = repair(&model_of(&broken)).expect("everything is turned");
        assert!((volume_of(&done.model) - 7064.0).abs() < 1e-6);
        assert_eq!(done.repairs.flipped_triangles, 36);
        assert!(blockers(&done.model).is_empty());
        let solid = prepare(&done.model).unwrap();
        assert_eq!((solid.solids(), solid.voids()), (2, 1));
    }

    #[test]
    fn a_solid_inside_a_solid_is_left_alone_and_a_correct_hollow_part_with_a_loose_piece_too() {
        // Two solids that overlap (the inner one is no cavity: nothing was turned).
        let mut overlap = cube([0.0; 3], 20.0, false);
        overlap.extend(cube([5.0; 3], 10.0, false));
        let (_, repairs) = repair_mesh(&model_of(&overlap).mesh);
        assert!(repairs.is_empty(), "{repairs:?}");
        // A hollow part the right way round, and a piece beside it that is inside out: only
        // that piece is turned, the cavity stays.
        let mut part = cube([0.0; 3], 20.0, false);
        part.extend(cube([5.0; 3], 10.0, true));
        part.extend(cube([40.0, 0.0, 0.0], 10.0, true));
        let done = repair(&model_of(&part)).expect("the loose piece is turned");
        assert_eq!(done.repairs.flipped_triangles, 12);
        assert!((volume_of(&done.model) - 8000.0).abs() < 1e-6);
    }

    #[test]
    fn a_hollow_part_with_a_hole_in_the_wall_or_in_the_cavity_is_closed_and_keeps_its_cavity() {
        // A triangle missing from the wall, then from the cavity: the hole is closed with the
        // triangle it lacks and the cavity stays a cavity (an inward piece in an outward one).
        for (wall_missing, cavity_missing) in [(true, false), (false, true), (true, true)] {
            let mut wall = cube([0.0; 3], 10.0, false);
            if wall_missing {
                wall.remove(3);
            }
            let mut cavity = cube([3.0; 3], 4.0, true);
            if cavity_missing {
                cavity.remove(7);
            }
            wall.extend(cavity);
            let model = model_of(&wall);
            assert!(!blockers(&model).is_empty());
            let done = repair(&model).expect("the holes are closed");
            assert!(blockers(&done.model).is_empty());
            let solid = prepare(&done.model).unwrap();
            assert_eq!((solid.solids(), solid.voids()), (1, 1));
            assert!((volume_of(&done.model) - 936.0).abs() < 1e-6);
            assert_eq!(done.repairs.flipped_triangles, 0);
        }
    }

    #[test]
    fn cavities_that_overlap_or_poke_through_the_wall_are_not_turned_into_solids() {
        // Two cavities that overlap, and a cavity half out of the wall: no flipped part, nothing to
        // turn (turning one made a solid of what the file says is empty), so the export refuses
        // them with the reason.
        let mut overlapping = cube([0.0; 3], 30.0, false);
        overlapping.extend(cube([5.0; 3], 10.0, true));
        overlapping.extend(cube([10.0; 3], 10.0, true));
        let mut poking = cube([0.0; 3], 10.0, false);
        poking.extend(cube([6.0, 3.0, 3.0], 8.0, true));
        for (what, triangles, why) in [
            ("two cavities that overlap", overlapping, "overlap"),
            ("a cavity half out of the wall", poking, "crosses"),
        ] {
            let model = model_of(&triangles);
            assert!(repair(&model).is_none(), "{what}: nothing to repair");
            match blockers(&model).as_slice() {
                [Blocker::Topology(reason)] => assert!(reason.contains(why), "{what}: {reason}"),
                other => panic!("{what}: {other:?}"),
            }
        }
    }

    #[test]
    fn the_eight_ways_to_face_a_hollow_part_with_a_ball_in_its_cavity() {
        // The wall (20), its cavity (10) and a ball in the cavity (4), each facing outwards (o) or
        // inwards (i). The right way round is (o, i, o): a solid with a void, and a solid in the void.
        // The rule is the orientation: an inward piece in an outward one is a cavity of it, an
        // outward piece in anything is a solid, and an inward piece that is in no solid or in
        // another cavity is a flipped part, which the repair turns (with what it holds).
        // (solids, voids, volume) of what the export gets, for each of the eight.
        let wall_cavity_ball = |wall: bool, cavity: bool, ball: bool| {
            let mut part = cube([0.0; 3], 20.0, !wall);
            part.extend(cube([5.0; 3], 10.0, !cavity));
            part.extend(cube([8.0; 3], 4.0, !ball));
            part
        };
        let hollow = (2, 1, 7064.0); // the right part: 8000 - 1000 + 64
        let overlapping = (3, 0, 9064.0); // three solids, one inside the other: 8000 + 1000 + 64
        let nested = (2, 1, 8936.0); // a solid and, overlapping it, one with a void: 8000 + 1000 - 64
        for (faces, want) in [
            ((true, false, true), hollow),
            ((true, false, false), hollow), // the ball turned the wrong way
            ((false, false, true), hollow), // the wall turned the wrong way
            ((false, true, false), hollow), // all three turned
            ((false, true, true), hollow),  // the wall and the cavity turned
            ((true, true, true), overlapping), // the cavity turned alone: nothing says which is wrong
            ((true, true, false), nested),     // the cavity and the ball turned
            ((false, false, false), overlapping), // all three inward: the whole model is turned
        ] {
            let triangles = wall_cavity_ball(faces.0, faces.1, faces.2);
            let model = model_of(&triangles);
            let model = repair(&model).map_or(model, |done| done.model);
            let solid = prepare(&model).unwrap_or_else(|e| panic!("{faces:?}: {e}"));
            assert_eq!(
                (solid.solids(), solid.voids()),
                (want.0, want.1),
                "{faces:?}"
            );
            let volume = crate::analyze(&solid.mesh).signed_volume;
            assert!((volume - want.2).abs() < 1e-6, "{faces:?}: {volume}");
        }
    }

    /// The unit cube whose bottom face has a corner `m` in the middle of the edge it shares
    /// with the front face (the front face runs along the whole edge: a T-junction), closed
    /// by a triangle on the two ends of the edge and `m`, which has no area: a cap.
    fn cube_with_a_cap() -> Vec<Triangle> {
        let mut triangles: Vec<Triangle> = unit_cube()
            .into_iter()
            .filter(|t| !t.iter().all(|c| c[2] == 0.0))
            .collect();
        let (u, m, w) = ([0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [1.0, 0.0, 0.0]);
        let (c, d) = ([0.0, 1.0, 0.0], [1.0, 1.0, 0.0]);
        triangles.extend([[u, c, m], [m, c, d], [m, d, w]]); // the bottom face, facing down
        triangles.push([u, m, w]); // the cap
        triangles
    }

    /// The same with two corners in the middle of the edge: two caps side by side, and the
    /// longest side of one is a side of the other.
    fn cube_with_two_caps() -> Vec<Triangle> {
        let mut triangles: Vec<Triangle> = unit_cube()
            .into_iter()
            .filter(|t| !t.iter().all(|c| c[2] == 0.0))
            .collect();
        let (u, m1, m2, w) = (
            [0.0, 0.0, 0.0],
            [0.25, 0.0, 0.0],
            [0.5, 0.0, 0.0],
            [1.0, 0.0, 0.0],
        );
        let (c, d) = ([0.0, 1.0, 0.0], [1.0, 1.0, 0.0]);
        triangles.extend([[c, d, w], [c, w, m2], [c, m2, m1], [c, m1, u]]);
        triangles.extend([[u, m1, m2], [u, m2, w]]); // the caps
        triangles
    }

    /// The triangle of the front face that runs along the whole edge.
    const ACROSS: Triangle = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0]];

    /// The corners of a mesh, as the bits of their numbers in order: what a repair that moves
    /// nothing and adds nothing leaves the same.
    fn corner_set(mesh: &Mesh) -> Vec<[u32; 3]> {
        let mut corners: Vec<[u32; 3]> =
            mesh.vertices.iter().map(|c| c.map(f32::to_bits)).collect();
        corners.sort_unstable();
        corners
    }

    #[test]
    fn a_cap_that_closes_a_t_junction_is_cut_out_exactly() {
        // The checks refuse a triangle with no area, and the needle step cannot merge it: its
        // sides are long. Cut the triangle across in two at the middle corner instead.
        let broken = cube_with_a_cap();
        let model = model_of(&broken);
        assert_eq!(blockers(&model), vec![Blocker::DegenerateTriangles(1)]);
        let done = repaired(&broken);
        let only_that = Repairs {
            removed_degenerate: 1,
            ..Repairs::default()
        };
        assert_eq!(done.repairs, only_that);
        // exact: no corner moved, none was added or lost, and the cube is the cube
        assert_eq!(corner_set(&done.model.mesh), corner_set(&model.mesh));
        assert_eq!(done.model.mesh.triangle_count(), 14);
        assert!((volume_of(&done.model) - 1.0).abs() < 1e-9);
        assert!((done.model.report.surface_area - 6.0).abs() < 1e-9);
    }

    #[test]
    fn a_strip_of_caps_side_by_side_is_cut_from_its_end() {
        // The longest side of the first cap is a side of the second: the second goes first,
        // and the next round finds a triangle with an area across the first.
        let broken = cube_with_two_caps();
        let model = model_of(&broken);
        assert_eq!(blockers(&model), vec![Blocker::DegenerateTriangles(2)]);
        let done = repaired(&broken);
        let only_that = Repairs {
            removed_degenerate: 2,
            ..Repairs::default()
        };
        assert_eq!(done.repairs, only_that);
        assert_eq!(corner_set(&done.model.mesh), corner_set(&model.mesh));
        assert_eq!(done.model.mesh.vertex_count(), 10);
        assert!((volume_of(&done.model) - 1.0).abs() < 1e-9);
    }

    /// What `cut_caps` leaves of `triangles` and what it says it did.
    fn after_cutting_caps(triangles: &[Triangle]) -> (Vec<[u32; 3]>, Repairs) {
        let mesh = model_of(triangles).mesh;
        let mut tris: Vec<Tri> = mesh
            .triangles
            .iter()
            .map(|&corners| Tri {
                corners,
                flipped: false,
                added: false,
            })
            .collect();
        let mut repairs = Repairs::default();
        cut_caps(&mesh.vertices, &mut tris, &mut repairs);
        (tris.iter().map(|t| t.corners).collect(), repairs)
    }

    #[test]
    fn a_cap_is_left_alone_when_the_triangle_across_is_missing_or_not_one() {
        let whole = model_of(&cube_with_a_cap()).mesh.triangles;
        // the mesh is open along the longest side: nothing across
        let mut open = cube_with_a_cap();
        open.retain(|t| *t != ACROSS);
        let (left, repairs) = after_cutting_caps(&open);
        assert!(repairs.is_empty(), "{repairs:?}");
        assert_eq!(left.len(), whole.len() - 1);
        // a third triangle on the longest side: not a surface
        let mut shared = cube_with_a_cap();
        shared.push([[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.5, -1.0, 0.5]]);
        let (left, repairs) = after_cutting_caps(&shared);
        assert!(repairs.is_empty(), "{repairs:?}");
        assert_eq!(left.len(), whole.len() + 1);
        // two caps that have their longest side in common: neither has a triangle with an
        // area across, and the first round that cuts nothing is the last
        let mut pillow = cube_with_a_cap();
        pillow.retain(|t| *t != ACROSS);
        pillow.push([[1.0, 0.0, 0.0], [0.25, 0.0, 0.0], [0.0, 0.0, 0.0]]);
        let (_, repairs) = after_cutting_caps(&pillow);
        assert!(repairs.is_empty(), "{repairs:?}");
        // a surface that is no surface stays reported, whatever else the repair does to it
        if let Some(done) = repair(&model_of(&shared)) {
            assert!(!blockers(&done.model).is_empty());
        }
    }

    #[test]
    fn a_cap_waiting_for_a_triangle_that_a_hole_lacks_is_cut_when_the_hole_is_closed() {
        // Nothing is across from the cap until the hole is closed, with the triangle that it
        // lacked, and then the cap is cut like any other: one repair does it all.
        let mut broken = cube_with_a_cap();
        broken.retain(|t| *t != ACROSS);
        let done = repaired(&broken);
        assert_eq!(done.repairs.removed_degenerate, 1);
        assert_eq!(
            (done.repairs.filled_holes, done.repairs.added_triangles),
            (1, 2)
        );
        assert!((volume_of(&done.model) - 1.0).abs() < 1e-9);
        let (_, again) = repair_mesh(&done.model.mesh);
        assert!(again.is_empty(), "{again:?}");
    }

    #[test]
    fn a_cap_beside_a_hole_is_cut_and_the_hole_is_closed() {
        // The triangle along one of the short sides of the cap is missing too: that side has
        // no neighbour. Cutting the cap keeps it as it was (the half that takes the cap's
        // place runs along it the way the cap did), and the hole is closed as any other.
        let mut broken = cube_with_a_cap();
        let (u, c, m) = ([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.5, 0.0, 0.0]);
        broken.retain(|t| *t != [u, c, m]);
        let model = model_of(&broken);
        assert!(model.report.boundary_edges > 0);
        let done = repaired(&broken);
        assert_eq!(done.repairs.removed_degenerate, 1);
        assert_eq!(done.repairs.filled_holes, 1);
        assert!((volume_of(&done.model) - 1.0).abs() < 1e-9);
        let (_, again) = repair_mesh(&done.model.mesh);
        assert!(again.is_empty(), "{again:?}");
    }

    #[test]
    fn caps_are_cut_once_and_for_all_whatever_the_order_of_the_hash_tables() {
        for broken in [cube_with_a_cap(), cube_with_two_caps()] {
            let mesh = model_of(&broken).mesh;
            let (once, first) = repair_mesh(&mesh);
            assert!(!first.is_empty());
            let (twice, second) = repair_mesh(&once);
            assert!(second.is_empty() && twice == once, "{second:?}");
            for _ in 0..30 {
                assert_eq!(repair_mesh(&mesh).0, once);
            }
        }
    }

    #[test]
    fn a_stray_triangle_is_taken_out_not_closed_into_a_flat_pair() {
        // A triangle that floats free, beside a cube: its three sides are open, so the hole
        // it makes is the triangle itself, and "closing" it with a triangle on the same
        // corners turned the other way made a closed shell of no volume, which the export
        // refuses. The pair is a wall of no thickness: both go.
        let mut loose = unit_cube();
        loose.push([[3.0, 0.0, 0.0], [4.0, 0.0, 0.0], [3.0, 1.0, 0.0]]);
        let done = repaired(&loose);
        assert_eq!(done.model.mesh.triangle_count(), 12);
        assert!((volume_of(&done.model) - 1.0).abs() < 1e-9);
        assert_eq!(
            (done.repairs.filled_holes, done.repairs.added_triangles),
            (0, 0)
        );
        assert_eq!(done.repairs.removed_duplicates, 1);
    }

    #[test]
    fn what_cannot_be_repaired_is_reported_not_hidden() {
        // an edge shared by three triangles: a fin sticking out of a cube
        let mut finned = unit_cube();
        finned.push([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.5, -1.0, 0.5]]);
        let model = model_of(&finned);
        let blockers_before = blockers(&model);
        assert!(!blockers_before.is_empty());
        // whatever the repair does, the problem is still reported
        if let Some(done) = repair(&model) {
            assert!(!blockers(&done.model).is_empty());
        }
    }

    #[test]
    fn the_notices_say_what_was_done() {
        let repairs = Repairs {
            welded_vertices: 4,
            filled_holes: 2,
            added_triangles: 5,
            ..Repairs::default()
        };
        assert_eq!(
            repairs.warnings(),
            vec![
                Warning::WeldedVertices(4),
                Warning::FilledHoles {
                    holes: 2,
                    triangles: 5
                }
            ]
        );
        assert!(Repairs::default().is_empty() && Repairs::default().warnings().is_empty());
    }

    /// A small deterministic generator for the damage below (xorshift).
    struct Dice(u64);

    impl Dice {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }

    /// A T-junction closed by caps on a side of the triangle `at`: one corner in the middle of the
    /// side, or three at the quarters of it. The triangle is cut into as many as there are corners
    /// and one, a strip of caps with no area closes the side of the triangle that runs the other
    /// way along it (the longest side of the first is that side, the longest side of each of the
    /// others is a side of the one before). Nothing is done when the corners are not exact in `f32`
    /// (the caps would have an area), when either triangle has no area itself, or when no
    /// triangle runs the other way.
    fn put_caps(triangles: &mut Vec<Triangle>, at: usize, dice: &mut Dice) {
        let side = dice.below(3);
        let t = triangles[at];
        let (x, y, q) = (t[side], t[(side + 1) % 3], t[(side + 2) % 3]);
        let inner = if dice.below(2) == 0 { 1 } else { 3 };
        let on_the_side = |i: usize| -> Option<[f32; 3]> {
            let mut point = [0.0f32; 3];
            for axis in 0..3 {
                let wanted = f64::from(x[axis])
                    + (f64::from(y[axis]) - f64::from(x[axis])) * i as f64 / (inner + 1) as f64;
                point[axis] = wanted as f32;
                if f64::from(point[axis]) != wanted {
                    return None;
                }
            }
            Some(point)
        };
        let corners: Vec<[f32; 3]> = (1..=inner).filter_map(on_the_side).collect();
        let across = triangles
            .iter()
            .position(|t| (0..3).any(|k| t[k] == y && t[(k + 1) % 3] == x));
        let has_no_area = |t: &Triangle| {
            let p = t.map(|c| c.map(f64::from));
            let (u, v, w) = (sub(p[1], p[0]), sub(p[2], p[0]), sub(p[2], p[1]));
            let longest2 = dot(u, u).max(dot(v, v)).max(dot(w, w));
            norm(cross(u, v)) <= DEGENERATE_RATIO * longest2
        };
        let Some(across) = across else { return };
        if corners.len() != inner
            || has_no_area(&t)
            || has_no_area(&triangles[across])
            || corners.iter().any(|c| *c == x || *c == y)
        {
            return;
        }
        // the triangle cut into pieces along the side, and the caps that close the side
        let chain: Vec<[f32; 3]> = std::iter::once(x)
            .chain(corners.iter().copied())
            .chain(std::iter::once(y))
            .collect();
        triangles[at] = [chain[0], chain[1], q];
        for pair in chain[1..].windows(2) {
            triangles.push([pair[0], pair[1], q]);
        }
        let last = corners[inner - 1];
        triangles.push([x, y, last]);
        for pair in corners.windows(2).rev() {
            triangles.push([x, pair[1], pair[0]]);
        }
    }

    #[test]
    fn caps_and_repeated_triangles_on_a_block_are_repaired_into_the_block() {
        // Up to four T-junctions closed by caps, on the edges of the triangles of a block of
        // four cubes (flat faces of many triangles: some caps lie in a plane, some at an
        // edge), with repeated triangles among them: the block comes back, whole.
        let block = voxels(&[[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0]], 2.0);
        let whole = volume_of(&model_of(&block));
        let mut dice = Dice(0x5EED_CA95_0001);
        let mut repaired_rounds = 0;
        for round in 0..400 {
            let mut broken = block.clone();
            for _ in 0..=dice.below(4) {
                let at = dice.below(broken.len());
                if dice.below(4) == 0 {
                    broken.push(broken[at]);
                } else {
                    put_caps(&mut broken, at, &mut dice);
                }
            }
            let model = model_of(&broken);
            // A copy of a triangle that was cut in two since is a third triangle on an edge:
            // no surface, no repair. Nothing came of some damage either.
            if blockers(&model).is_empty() || model.report.non_manifold_edges > 0 {
                continue;
            }
            let Some(done) = repair(&model) else {
                panic!("round {round}: nothing was repaired in {broken:?}");
            };
            let left = blockers(&done.model);
            assert!(left.is_empty(), "round {round}: {left:?} in {broken:?}");
            assert!((volume_of(&done.model) - whole).abs() < 1e-9 * whole);
            repaired_rounds += 1;
        }
        assert!(repaired_rounds > 150, "{repaired_rounds}");
    }

    #[test]
    fn repairing_what_was_repaired_changes_nothing_more() {
        let parts: Vec<(&str, Vec<Triangle>, usize)> = vec![
            ("cube", unit_cube(), 1100),
            ("sphere", uv_sphere(8, 12, 10.0), 300),
            (
                "prism",
                prism(&polygon(20, 5.0, [0.0, 0.0], 0.0), 0.0, 10.0),
                300,
            ),
        ];
        let mut dice = Dice(0xD1B5_4A32_D192_ED03);
        let mut rounds = 0;
        for (name, part, count) in &parts {
            for round in 0..*count {
                let mut broken = part.clone();
                for _ in 0..=dice.below(4) {
                    let at = dice.below(broken.len());
                    match dice.below(6) {
                        0 | 1 => {
                            broken.remove(at);
                        }
                        2 => broken[at].swap(1, 2),
                        3 => broken.push(broken[at]),
                        // a crack: one triangle moved a hair
                        4 => {
                            for corner in &mut broken[at] {
                                corner[dice.below(3)] += 1.0e-6;
                            }
                        }
                        _ => put_caps(&mut broken, at, &mut dice),
                    }
                }
                let (once, first) = repair_mesh(&model_of(&broken).mesh);
                let (twice, second) = repair_mesh(&once);
                assert!(
                    second.is_empty() && twice == once,
                    "{name} round {round}: a second repair did {second:?} after {first:?}"
                );
                rounds += 1;
            }
        }
        assert_eq!(rounds, 1700);
    }
}
