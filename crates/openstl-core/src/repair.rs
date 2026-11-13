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
//! 3. **Duplicates.** A repeated triangle is kept once; two copies facing opposite
//!    ways cancel out and both go.
//! 4. **Orientation.** Neighbouring triangles are made to agree on which side is
//!    outside.
//! 5. **Holes.** Every hole is closed with triangles between its own corners: no
//!    vertex is added, so no dimension changes. A stray triangle that floats free is a
//!    hole of its own, and is taken out together with the triangle that closed it.
//! 6. **Pieces.** A closed piece that faces inwards, and that is not inside another
//!    one, is turned around. (Cavities stay as they are: they need another kind
//!    of solid.)
//!
//! A mesh that is already a valid solid is never touched, and what cannot be
//! repaired (edges shared by more than two triangles, needle triangles with a
//! long side, very large holes) is left for the checks of [`crate::solid`] to
//! report.

use std::collections::{HashMap, HashSet};

use crate::solid::blockers;
use crate::validate::{DisjointSets, analyze, cross, dot, norm, sub};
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
/// A shell whose volume is below this fraction of the cube of its size is flat.
const FLAT_VOLUME: f64 = 1e-9;
/// Smallest area, as a fraction of the squared size of a hole, for a triangle
/// that closes it.
const EAR_AREA: f64 = 1e-9;
/// A direction that no edge of a model is likely to lie along.
const RAY: [f64; 3] = [0.577_350_3, 0.371_103_4, 0.731_728_9];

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
    let (mesh, repairs) = repair_mesh(&model.mesh);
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
        },
        repairs,
    })
}

/// Repairs `mesh`, whatever its state, and says what was done.
pub fn repair_mesh(mesh: &Mesh) -> (Mesh, Repairs) {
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
    collapse_short_sides(vertices, &mut tris, tolerance, &mut repairs);
    weld_cracks(vertices, &mut tris, tolerance, &mut repairs);
    remove_duplicates(&mut tris, &mut repairs);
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
    orient_shells(vertices, &mut tris);

    repairs.flipped_triangles = tris.iter().filter(|t| t.flipped && !t.added).count();
    let mut repaired = compact(vertices, &tris);
    repaired.resolution = mesh.resolution;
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

/// Turns around the closed pieces that face inwards, unless they are inside
/// another piece (a cavity), and what a piece that was turned holds. Does nothing when
/// no closed piece faces outwards: a whole model that faces inwards is turned around by
/// the export itself.
///
/// A piece that is turned was inside out, and so may be what is inside it: a hollow part
/// with every normal reversed has its outer wall facing inwards and its cavity facing
/// outwards. Turning the wall alone made the cavity a solid inside a solid, with the
/// volume of both added and no word said; every piece in the wall faces the way its depth
/// asks (outwards at an even depth, inwards at an odd one, counted from the wall), which
/// makes the part what it was, a hollow one that the export refuses like any other.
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

    // The closed pieces that enclose a volume, and which way each faces.
    let mut faces_out: Vec<Option<bool>> = vec![None; shells.len()];
    let mut inward = Vec::new();
    let mut outward = 0;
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
        if volume > 0.0 {
            outward += 1;
        } else {
            inward.push(shell);
        }
    }
    if outward == 0 {
        return;
    }

    // How many times the ray from `start` crosses the triangles of `shell`: odd when
    // `start` is inside it.
    let crossings = |start: [f64; 3], shell: usize| -> usize {
        shells[shell]
            .1
            .iter()
            .filter(|&&t| ray_hits(start, tris[t].corners.map(|c| point(vertices, c)), size))
            .count()
    };
    let start_of = |shell: usize| point(vertices, tris[shells[shell].1[0]].corners[0]);

    // A piece that faces inwards and is inside no other (or inside two) is no cavity.
    let mut turn = vec![false; shells.len()];
    for &shell in &inward {
        let start = start_of(shell);
        let total: usize = (0..shells.len())
            .filter(|&other| other != shell)
            .map(|other| crossings(start, other))
            .sum();
        turn[shell] = total.is_multiple_of(2);
    }

    // What a turned piece holds faces the way its depth in it asks.
    let turned: Vec<usize> = (0..shells.len()).filter(|&s| turn[s]).collect();
    if !turned.is_empty() {
        let bounds: Vec<([f64; 3], [f64; 3])> = shells
            .iter()
            .map(|(_, members)| {
                let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
                for &t in members {
                    for corner in tris[t].corners {
                        let p = point(vertices, corner);
                        for axis in 0..3 {
                            low[axis] = low[axis].min(p[axis]);
                            high[axis] = high[axis].max(p[axis]);
                        }
                    }
                }
                (low, high)
            })
            .collect();
        // Whether the piece `inner` lies inside the piece `outer`.
        let lies_in = |inner: usize, outer: usize| -> bool {
            let start = start_of(inner);
            let (low, high) = bounds[outer];
            (0..3).all(|axis| low[axis] <= start[axis] && start[axis] <= high[axis])
                && crossings(start, outer) % 2 == 1
        };
        for &wall in &turned {
            let held: Vec<usize> = (0..shells.len())
                .filter(|&x| x != wall && faces_out[x].is_some() && lies_in(x, wall))
                .collect();
            for &x in &held {
                // The pieces that face inwards were dealt with above.
                if faces_out[x] != Some(true) {
                    continue;
                }
                let depth = held.iter().filter(|&&y| y != x && lies_in(x, y)).count();
                if depth.is_multiple_of(2) {
                    turn[x] = true;
                }
            }
        }
    }

    for (shell, (_, members)) in shells.iter().enumerate() {
        if turn[shell] {
            for &t in members {
                tris[t].turn();
            }
        }
    }
}

/// True if the ray from `start` along [`RAY`] crosses the triangle.
fn ray_hits(start: [f64; 3], [a, b, c]: [[f64; 3]; 3], size: f64) -> bool {
    let (e1, e2) = (sub(b, a), sub(c, a));
    let h = cross(RAY, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-30 {
        return false;
    }
    let f = 1.0 / det;
    let s = sub(start, a);
    let u = f * dot(s, h);
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = cross(s, e1);
    let v = f * dot(RAY, q);
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    f * dot(e2, q) > 1e-9 * size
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solid::{Blocker, prepare};
    use crate::testutil::{Tri as Triangle, cube, model_of, polygon, prism, unit_cube, uv_sphere};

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

        // a small cube inside a big one, inside out: a cavity
        let mut hollow = cube([0.0; 3], 10.0, false);
        hollow.extend(cube([4.0, 4.0, 4.0], 2.0, true));
        let model = model_of(&hollow);
        assert!(!blockers(&model).is_empty());
        assert!(repair(&model).is_none(), "a cavity is not repaired");
    }

    #[test]
    fn a_hollow_part_that_is_inside_out_is_turned_whole_not_left_as_two_solids() {
        // Every normal reversed: the outer wall faces inwards and the cavity outwards.
        // Turning only the wall made a solid inside a solid (volume 9000 for a hollow
        // box of 7000, and no word said); the part the right way round is refused for
        // its cavity, and so is this one now.
        let mut broken = cube([0.0; 3], 20.0, true);
        broken.extend(cube([5.0; 3], 10.0, false));
        let done = repair(&model_of(&broken)).expect("the wall is turned");
        assert!((volume_of(&done.model) - 7000.0).abs() < 1e-6);
        assert_eq!(done.repairs.flipped_triangles, 24);
        assert_eq!(
            blockers(&done.model),
            vec![Blocker::InwardShells {
                inward: 1,
                total: 2
            }]
        );
        // with a ball in the cavity, turned like the rest (the wall, the cavity, the ball)
        broken.extend(cube([8.0; 3], 4.0, true));
        let done = repair(&model_of(&broken)).expect("everything is turned");
        assert!((volume_of(&done.model) - 7064.0).abs() < 1e-6);
        assert_eq!(done.repairs.flipped_triangles, 36);
        assert_eq!(
            blockers(&done.model),
            vec![Blocker::InwardShells {
                inward: 1,
                total: 3
            }]
        );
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
                    match dice.below(5) {
                        0 | 1 => {
                            broken.remove(at);
                        }
                        2 => broken[at].swap(1, 2),
                        3 => broken.push(broken[at]),
                        // a crack: one triangle moved a hair
                        _ => {
                            for corner in &mut broken[at] {
                                corner[dice.below(3)] += 1.0e-6;
                            }
                        }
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
