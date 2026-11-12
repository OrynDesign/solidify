//! The boundary representation of a solid: faces bounded by loops of straight
//! edges, ready to be written by a CAD format.
//!
//! It is built from the triangles of a closed mesh and its planar regions
//! ([`crate::planar`]): the triangles of a region become one flat face, every
//! other triangle stays a face of its own, so partial recognition never loses
//! geometry.
//!
//! * **Edges.** A mesh edge separates two faces when its triangles belong to
//!   different regions. The boundary edges between two vertices that are *nodes*
//!   (a vertex where three or more faces meet, or one touched by a triangle that
//!   is not part of a region) form chains; a chain that is straight within the
//!   tolerance becomes one straight edge, and the vertices in the middle of it
//!   disappear. A chain that bends is cut at the corners.
//! * **Loops.** The boundary of a region chains into loops by walking the
//!   triangles that touch each vertex: one outer loop and any number of holes.
//! * **Exact geometry.** The plane of a face comes from the fit of its region,
//!   and every node is moved onto the planes that meet there (a corner is the
//!   intersection of its planes), so each face is exactly flat and each edge
//!   exactly the intersection of the two planes beside it.
//!
//! A region whose loops are not a clean outer loop with holes, or whose geometry
//! collapses, goes back to being triangles and the construction is repeated, so
//! the result is always a valid solid.

use crate::Mesh;
use crate::planar::{FREE, Plane, Regions};
use crate::step::format::snap;
use crate::topology::Topology;
use crate::validate::{cross, dot, norm, sub};

const NONE: u32 = u32::MAX;
/// How many times regions are given up before all of them are.
const MAX_ROUNDS: usize = 6;
/// A node is not moved further than this many tolerances to reach its planes.
const MAX_MOVE: f64 = 8.0;
/// An edge shorter than this many tolerances is not an edge.
const MIN_EDGE: f64 = 0.01;

/// One use of an edge by a loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Oriented {
    /// Edge number.
    pub edge: u32,
    /// True when the loop runs along the edge from its first to its second vertex.
    pub forward: bool,
}

/// A closed chain of edges, a range of [`Brep::oriented`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Loop {
    pub first: u32,
    pub len: u32,
}

/// A face on a plane: its loops are a range of [`Brep::loops`], the outer loop
/// first, then the holes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Face {
    /// Unit normal, pointing out of the solid.
    pub normal: [f64; 3],
    /// A vertex of the outer loop (a point on the plane).
    pub origin: u32,
    /// Shell the face belongs to.
    pub shell: u32,
    pub first_loop: u32,
    pub loop_count: u32,
    /// Made of several triangles (as opposed to a single triangle).
    pub merged: bool,
}

/// The faces, edges and vertices of a solid.
#[derive(Debug)]
pub(crate) struct Brep {
    /// Position of every vertex.
    pub points: Vec<[f64; 3]>,
    /// True for a position that was computed (written with 12 decimals), false
    /// for one that is a vertex of the mesh (written as its shortest decimal).
    pub moved: Vec<bool>,
    /// Straight edges as two vertex numbers: the line runs from the first to the second.
    pub edges: Vec<[u32; 2]>,
    pub faces: Vec<Face>,
    pub loops: Vec<Loop>,
    pub oriented: Vec<Oriented>,
    /// Number of shells (separate solids).
    pub shells: usize,
    /// Faces made of more than one triangle.
    pub planar_faces: usize,
    /// The largest distance of a vertex from the plane of a face it bounds. It is
    /// zero when every face is a single triangle; otherwise it is about the
    /// noise of the coordinates, since a vertex shared by four or more faces
    /// cannot lie exactly on all their planes.
    pub deviation: f64,
}

impl Brep {
    /// The loops of a face, outer loop first.
    pub(crate) fn loops_of(&self, face: &Face) -> &[Loop] {
        &self.loops[face.first_loop as usize..(face.first_loop + face.loop_count) as usize]
    }

    /// The edges of a loop in order.
    pub(crate) fn edges_of(&self, l: &Loop) -> &[Oriented] {
        &self.oriented[l.first as usize..(l.first + l.len) as usize]
    }

    /// The vertex a loop reaches the use `o` from.
    #[cfg(test)]
    pub(crate) fn start_of(&self, o: Oriented) -> u32 {
        let [a, b] = self.edges[o.edge as usize];
        if o.forward { a } else { b }
    }
}

struct Context<'a> {
    mesh: &'a Mesh,
    topology: &'a Topology,
    positions: Vec<[f64; 3]>,
}

enum Attempt {
    Done(Brep),
    /// Regions to give up before trying again.
    Demote(Vec<bool>),
}

/// Builds the faces of a closed mesh from its planar regions.
pub(crate) fn build(
    mesh: &Mesh,
    topology: &Topology,
    mut regions: Regions,
) -> Result<Brep, String> {
    let cx = Context {
        mesh,
        topology,
        positions: mesh.vertices.iter().map(|v| v.map(f64::from)).collect(),
    };
    for _ in 0..MAX_ROUNDS {
        match attempt(&cx, &regions)? {
            Attempt::Done(brep) => return Ok(brep),
            Attempt::Demote(bad) => regions.demote(&bad),
        }
    }
    regions = Regions::none(mesh.triangles.len());
    match attempt(&cx, &regions)? {
        Attempt::Done(brep) => Ok(brep),
        Attempt::Demote(_) => Err("the faces of the model could not be built".into()),
    }
}

/// A loop as found on the mesh, before it is checked.
struct RawLoop {
    region: u32,
    first: usize,
    len: usize,
}

fn attempt(cx: &Context, regions: &Regions) -> Result<Attempt, String> {
    let (mesh, topology) = (cx.mesh, cx.topology);
    let region = &regions.region_of;
    let tolerance = regions.tolerance;
    let triangles = mesh.triangles.len();
    let vertices = mesh.vertices.len();
    let edge_count = topology.edges.len();

    // Which edges separate two faces, and what each vertex touches.
    let mut boundary = vec![false; edge_count];
    let mut degree = vec![0u32; vertices];
    let mut forced = vec![false; vertices];
    let mut held = vec![[NONE; 2]; vertices];
    for (e, &[low, high]) in topology.edges.iter().enumerate() {
        let [a, b] = topology.edge_triangles[e];
        let (ra, rb) = (region[a as usize], region[b as usize]);
        if ra == FREE || rb == FREE {
            forced[low as usize] = true;
            forced[high as usize] = true;
        }
        if ra != FREE && ra == rb {
            continue; // inside a region: the edge disappears
        }
        boundary[e] = true;
        for v in [low as usize, high as usize] {
            if degree[v] < 2 {
                held[v][degree[v] as usize] = e as u32;
            }
            degree[v] += 1;
        }
    }
    // A node is where faces meet in a corner or a triangle stands alone.
    let mut is_node: Vec<bool> = (0..vertices)
        .map(|v| degree[v] > 0 && (forced[v] || degree[v] != 2))
        .collect();

    // Chains of boundary edges between nodes become straight segments.
    let mut seg_of = vec![NONE; edge_count];
    let mut seg_forward = vec![true; edge_count];
    let mut segments: Vec<[u32; 2]> = Vec::new();
    let mut chain = Chain::default();
    for e in 0..edge_count {
        if !boundary[e] || seg_of[e] != NONE {
            continue;
        }
        let [low, high] = topology.edges[e];
        if is_node[low as usize] && is_node[high as usize] {
            seg_of[e] = segments.len() as u32;
            segments.push([low, high]);
            continue;
        }
        chain.collect(e as u32, topology, &held, &is_node);
        if chain.vertices.first() == chain.vertices.last() {
            is_node[chain.vertices[0] as usize] = true; // a loop with no corner
        }
        chain.points.clear();
        chain
            .points
            .extend(chain.vertices.iter().map(|&v| cx.positions[v as usize]));
        for pair in straight_cuts(&chain.points, tolerance).windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let id = segments.len() as u32;
            let ends = [chain.vertices[from], chain.vertices[to]];
            segments.push(ends);
            is_node[ends[0] as usize] = true;
            is_node[ends[1] as usize] = true;
            for index in from..to {
                let edge = chain.edges[index] as usize;
                seg_of[edge] = id;
                seg_forward[edge] = topology.edges[edge][0] == chain.vertices[index];
            }
        }
    }

    // The loops that bound each region, found by walking round its triangles.
    let mut buffer: Vec<(u32, bool)> = Vec::new();
    let mut raw: Vec<RawLoop> = Vec::new();
    let mut visited = vec![false; 3 * triangles];
    for t in 0..triangles {
        let r = region[t];
        if r == FREE {
            continue;
        }
        for k in 0..3 {
            if !boundary[topology.sides[t][k].0 as usize] || visited[3 * t + k] {
                continue;
            }
            let first = buffer.len();
            let mut current = (t, k);
            let mut steps = 0usize;
            loop {
                visited[3 * current.0 + current.1] = true;
                let (e, along) = topology.sides[current.0][current.1];
                let segment = seg_of[e as usize];
                if buffer.len() == first || buffer[buffer.len() - 1].0 != segment {
                    buffer.push((segment, along == seg_forward[e as usize]));
                }
                let Some(next) = next_half_edge(topology, &boundary, current, triangles) else {
                    return Err("the boundary of a face could not be followed".into());
                };
                current = next;
                if current == (t, k) {
                    break;
                }
                steps += 1;
                if steps > 3 * triangles {
                    return Err("the boundary of a face does not close".into());
                }
            }
            // A loop that started inside a segment ends inside it too.
            if buffer.len() - first > 1 && buffer[first].0 == buffer[buffer.len() - 1].0 {
                buffer.pop();
            }
            raw.push(RawLoop {
                region: r,
                first,
                len: buffer.len() - first,
            });
        }
    }

    // Where the nodes go: onto the planes of the regions that meet there.
    let mut plane_start = vec![0u32; vertices + 1];
    let visit_planes = |action: &mut dyn FnMut(usize, u32)| {
        for (e, &[low, high]) in topology.edges.iter().enumerate() {
            if !boundary[e] {
                continue;
            }
            for t in topology.edge_triangles[e] {
                let r = region[t as usize];
                if r == FREE {
                    continue;
                }
                for v in [low as usize, high as usize] {
                    if is_node[v] {
                        action(v, r);
                    }
                }
            }
        }
    };
    visit_planes(&mut |v, _| plane_start[v + 1] += 1);
    for v in 0..vertices {
        plane_start[v + 1] += plane_start[v];
    }
    let mut cursor = plane_start.clone();
    let mut plane_list = vec![0u32; plane_start[vertices] as usize];
    visit_planes(&mut |v, r| {
        plane_list[cursor[v] as usize] = r;
        cursor[v] += 1;
    });

    let mut brep_id = vec![NONE; vertices];
    let mut deviation = 0.0f64;
    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut moved: Vec<bool> = Vec::new();
    let mut touching: Vec<u32> = Vec::new();
    let mut planes: Vec<Plane> = Vec::new();
    for v in 0..vertices {
        if !is_node[v] {
            continue;
        }
        brep_id[v] = points.len() as u32;
        touching.clear();
        touching
            .extend_from_slice(&plane_list[plane_start[v] as usize..plane_start[v + 1] as usize]);
        touching.sort_unstable();
        touching.dedup();
        if touching.is_empty() {
            points.push(mesh.vertices[v].map(snap));
            moved.push(false);
        } else {
            planes.clear();
            planes.extend(touching.iter().map(|&r| regions.planes[r as usize]));
            let at = place(cx.positions[v], &planes, tolerance);
            for plane in &planes {
                deviation = deviation.max(plane.distance(at).abs());
            }
            points.push(at);
            moved.push(true);
        }
    }

    // What has to go back to triangles.
    let mut bad = vec![false; regions.planes.len()];
    let mut any_bad = false;
    let mut collapsed = vec![false; segments.len()];
    let mut any_collapsed = false;
    for (s, &[a, b]) in segments.iter().enumerate() {
        let length = norm(sub(
            points[brep_id[b as usize] as usize],
            points[brep_id[a as usize] as usize],
        ));
        if length <= MIN_EDGE * tolerance || !length.is_finite() {
            collapsed[s] = true;
            any_collapsed = true;
        }
    }
    if any_collapsed {
        let mut free_only = true;
        for (e, &is_boundary) in boundary.iter().enumerate() {
            if is_boundary && collapsed[seg_of[e] as usize] {
                for t in topology.edge_triangles[e] {
                    let r = region[t as usize];
                    if r != FREE {
                        bad[r as usize] = true;
                        any_bad = true;
                        free_only = false;
                    }
                }
            }
        }
        if free_only {
            return Err("an edge of the model has no length".into());
        }
    }

    // Loops by region, and the checks that make a region a face.
    let region_count = regions.planes.len();
    let mut loop_start = vec![0usize; region_count + 1];
    for l in &raw {
        loop_start[l.region as usize + 1] += 1;
    }
    for r in 0..region_count {
        loop_start[r + 1] += loop_start[r];
    }
    let mut cursor = loop_start.clone();
    let mut by_region = vec![0usize; raw.len()];
    for (i, l) in raw.iter().enumerate() {
        by_region[cursor[l.region as usize]] = i;
        cursor[l.region as usize] += 1;
    }

    let from_of = |&(segment, forward): &(u32, bool)| -> usize {
        let [a, b] = segments[segment as usize];
        brep_id[if forward { a } else { b } as usize] as usize
    };
    let mut nodes: Vec<usize> = Vec::new();
    // Per region: the loops, the outer one first.
    let mut ordered: Vec<usize> = Vec::with_capacity(raw.len());
    for r in 0..region_count {
        if bad[r] {
            continue;
        }
        let ids = &by_region[loop_start[r]..loop_start[r + 1]];
        let normal = regions.planes[r].normal;
        let mut outer = None;
        let mut valid = !ids.is_empty();
        nodes.clear();
        for &i in ids {
            let l = &raw[i];
            let ring = &buffer[l.first..l.first + l.len];
            if ring.len() < 3 {
                valid = false;
                break;
            }
            let start = points[from_of(&ring[0])];
            let mut area = [0.0; 3];
            for k in 1..ring.len() - 1 {
                let c = cross(
                    sub(points[from_of(&ring[k])], start),
                    sub(points[from_of(&ring[k + 1])], start),
                );
                area = [area[0] + c[0], area[1] + c[1], area[2] + c[2]];
            }
            let signed = dot(normal, area) / 2.0;
            nodes.extend(ring.iter().map(from_of));
            if signed > tolerance * tolerance {
                if outer.is_some() {
                    valid = false; // two outer loops: not a disc with holes
                    break;
                }
                outer = Some(i);
            } else if signed >= 0.0 {
                valid = false; // a loop without area
                break;
            }
        }
        if valid {
            nodes.sort_unstable();
            valid = nodes.windows(2).all(|w| w[0] != w[1]); // no vertex used twice
        }
        match (valid, outer) {
            (true, Some(outer)) => {
                ordered.push(outer);
                ordered.extend(ids.iter().copied().filter(|&i| i != outer));
            }
            _ => {
                bad[r] = true;
                any_bad = true;
            }
        }
    }
    if any_bad {
        return Ok(Attempt::Demote(bad));
    }

    // The faces, in the order of their first triangle.
    let mut first_triangle = vec![NONE; region_count];
    for (t, &r) in region.iter().enumerate() {
        if r != FREE && first_triangle[r as usize] == NONE {
            first_triangle[r as usize] = t as u32;
        }
    }
    let ordered_start = {
        // `ordered` lists the loops region by region in the same order as `by_region`.
        let mut starts = vec![0usize; region_count + 1];
        for r in 0..region_count {
            starts[r + 1] = starts[r] + (loop_start[r + 1] - loop_start[r]);
        }
        starts
    };

    let mut faces: Vec<Face> = Vec::new();
    let mut loops: Vec<Loop> = Vec::new();
    let mut oriented: Vec<Oriented> = Vec::new();
    let mut planar_faces = 0;
    let push_loop = |oriented: &mut Vec<Oriented>, loops: &mut Vec<Loop>, ring: &[(u32, bool)]| {
        loops.push(Loop {
            first: oriented.len() as u32,
            len: ring.len() as u32,
        });
        oriented.extend(ring.iter().map(|&(segment, forward)| Oriented {
            edge: segment,
            forward,
        }));
    };
    for (t, &r) in region.iter().enumerate() {
        if r == FREE {
            let [a, b, c] = mesh.triangles[t];
            let [pa, pb, pc] = [a, b, c].map(|v| points[brep_id[v as usize] as usize]);
            let normal = cross(sub(pb, pa), sub(pc, pa));
            let length = norm(normal);
            if length <= 0.0 || !length.is_finite() {
                return Err(format!("triangle {t} has no area"));
            }
            let ring: [(u32, bool); 3] = std::array::from_fn(|k| {
                let (e, along) = topology.sides[t][k];
                (seg_of[e as usize], along == seg_forward[e as usize])
            });
            faces.push(Face {
                normal: normal.map(|x| x / length),
                origin: brep_id[a as usize],
                shell: topology.shell_of[t],
                first_loop: loops.len() as u32,
                loop_count: 1,
                merged: false,
            });
            push_loop(&mut oriented, &mut loops, &ring);
        } else if first_triangle[r as usize] == t as u32 {
            let ids = &ordered[ordered_start[r as usize]..ordered_start[r as usize + 1]];
            let first_loop = loops.len() as u32;
            for &i in ids {
                let l = &raw[i];
                push_loop(&mut oriented, &mut loops, &buffer[l.first..l.first + l.len]);
            }
            let (segment, forward) = buffer[raw[ids[0]].first];
            let [a, b] = segments[segment as usize];
            let origin = brep_id[(if forward { a } else { b }) as usize];
            faces.push(Face {
                normal: regions.planes[r as usize].normal,
                origin,
                shell: topology.shell_of[t],
                first_loop,
                loop_count: ids.len() as u32,
                merged: true,
            });
            planar_faces += 1;
        }
    }

    Ok(Attempt::Done(Brep {
        points,
        moved,
        edges: segments
            .iter()
            .map(|&[a, b]| [brep_id[a as usize], brep_id[b as usize]])
            .collect(),
        faces,
        loops,
        oriented,
        shells: topology.shells,
        planar_faces,
        deviation,
    }))
}

/// The next boundary half-edge of the same region after `(triangle, side)`,
/// found by turning round the vertex the half-edge ends at, through the
/// triangles of the region.
fn next_half_edge(
    topology: &Topology,
    boundary: &[bool],
    (triangle, side): (usize, usize),
    limit: usize,
) -> Option<(usize, usize)> {
    let (mut t, mut s) = (triangle, (side + 1) % 3);
    for _ in 0..=limit {
        let e = topology.sides[t][s].0;
        if boundary[e as usize] {
            return Some((t, s));
        }
        let [x, y] = topology.edge_triangles[e as usize];
        let other = if x as usize == t { y } else { x } as usize;
        let at = (0..3).find(|&i| topology.sides[other][i].0 == e)?;
        (t, s) = (other, (at + 1) % 3);
    }
    None
}

/// Scratch space for walking a chain of boundary edges.
#[derive(Default)]
struct Chain {
    vertices: Vec<u32>,
    edges: Vec<u32>,
    points: Vec<[f64; 3]>,
    behind: Vec<(u32, u32)>,
}

impl Chain {
    /// The chain through edge `start`: it extends over vertices that touch
    /// exactly two boundary edges and are not nodes, in both directions.
    fn collect(&mut self, start: u32, topology: &Topology, held: &[[u32; 2]], is_node: &[bool]) {
        self.vertices.clear();
        self.edges.clear();
        self.behind.clear();
        let [low, high] = topology.edges[start as usize];
        self.vertices.extend([low, high]);
        self.edges.push(start);
        let step = |v: u32, from: u32| -> (u32, u32) {
            let [x, y] = held[v as usize];
            let next = if x == from { y } else { x };
            let [l, h] = topology.edges[next as usize];
            (next, if l == v { h } else { l })
        };
        let (mut v, mut e) = (high, start);
        while !is_node[v as usize] {
            let (next_edge, next_vertex) = step(v, e);
            if next_edge == start {
                break; // all the way round: a closed loop
            }
            self.edges.push(next_edge);
            self.vertices.push(next_vertex);
            (v, e) = (next_vertex, next_edge);
        }
        if self.vertices.first() != self.vertices.last() && !is_node[low as usize] {
            let (mut v, mut e) = (low, start);
            while !is_node[v as usize] {
                let (next_edge, next_vertex) = step(v, e);
                self.behind.push((next_edge, next_vertex));
                (v, e) = (next_vertex, next_edge);
            }
            let mut vertices: Vec<u32> = self.behind.iter().rev().map(|&(_, v)| v).collect();
            vertices.extend_from_slice(&self.vertices);
            let mut edges: Vec<u32> = self.behind.iter().rev().map(|&(e, _)| e).collect();
            edges.extend_from_slice(&self.edges);
            self.vertices = vertices;
            self.edges = edges;
        }
    }
}

/// Indices into `points` where a polyline must be cut so that every piece is
/// straight within `tolerance`: the first and last, and the corners between.
fn straight_cuts(points: &[[f64; 3]], tolerance: f64) -> Vec<usize> {
    let last = points.len() - 1;
    let mut bounds = vec![0, last];
    if points[0] == points[last] && last >= 2 {
        // A closed loop: its farthest vertex is a corner.
        let far = (1..last)
            .max_by(|&a, &b| {
                let (da, db) = (sub(points[a], points[0]), sub(points[b], points[0]));
                dot(da, da).total_cmp(&dot(db, db))
            })
            .expect("a loop has vertices");
        bounds.insert(1, far);
    }
    let mut cuts = vec![0];
    let mut pending: Vec<(usize, usize)> = bounds.windows(2).map(|w| (w[0], w[1])).rev().collect();
    while let Some((from, to)) = pending.pop() {
        match worst_vertex(points, from, to, tolerance) {
            None => cuts.push(to),
            Some(k) => {
                pending.push((k, to));
                pending.push((from, k));
            }
        }
    }
    cuts
}

/// The vertex between `from` and `to` that most spoils a straight line from one
/// to the other (too far from it, outside it, or going back), if any is beyond
/// `tolerance`.
fn worst_vertex(points: &[[f64; 3]], from: usize, to: usize, tolerance: f64) -> Option<usize> {
    if to == from + 1 {
        return None;
    }
    let delta = sub(points[to], points[from]);
    let length = norm(delta);
    if length <= 0.0 {
        return (from + 1..to).max_by(|&a, &b| {
            let (da, db) = (sub(points[a], points[from]), sub(points[b], points[from]));
            dot(da, da).total_cmp(&dot(db, db))
        });
    }
    let direction = delta.map(|x| x / length);
    let (mut worst, mut at, mut reached) = (0.0f64, from + 1, 0.0f64);
    for (k, &point) in points.iter().enumerate().take(to).skip(from + 1) {
        let relative = sub(point, points[from]);
        let along = dot(relative, direction);
        let off = norm(sub(relative, direction.map(|x| x * along)));
        let outside = if along < 0.0 {
            -along
        } else {
            (along - length).max(0.0)
        };
        let score = off.max(outside).max(reached - along);
        if score > worst {
            (worst, at) = (score, k);
        }
        reached = reached.max(along);
    }
    (worst > tolerance).then_some(at)
}

/// The point nearest to `original` that lies on every plane (a corner is the
/// intersection of its planes). Planes that do not meet in a point leave the
/// movement along their common line to the original position. The point never
/// moves further than a few tolerances.
fn place(original: [f64; 3], planes: &[Plane], tolerance: f64) -> [f64; 3] {
    let limit = MAX_MOVE * tolerance;
    for damping in [1e-10, 1e-8, 1e-6, 1e-4, 1e-2, 1.0] {
        let mut a = [[0.0; 3]; 3];
        let mut b = [0.0; 3];
        for plane in planes {
            let n = plane.normal;
            let missing = -plane.distance(original);
            for i in 0..3 {
                b[i] += n[i] * missing;
                for j in 0..3 {
                    a[i][j] += n[i] * n[j];
                }
            }
        }
        for (i, row) in a.iter_mut().enumerate() {
            row[i] += damping;
        }
        if let Some(d) = solve3(a, b)
            && norm(d) <= limit
        {
            return [original[0] + d[0], original[1] + d[1], original[2] + d[2]];
        }
    }
    original
}

/// Solves a 3x3 linear system by Gaussian elimination with pivoting.
fn solve3(mut a: [[f64; 3]; 3], mut b: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let pivot = (col..3).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        let pivot_row = a[col];
        for row in col + 1..3 {
            let factor = a[row][col] / pivot_row[col];
            for (x, p) in a[row][col..].iter_mut().zip(&pivot_row[col..]) {
                *x -= factor * p;
            }
            b[row] -= factor * b[col];
        }
    }
    let mut x = [0.0; 3];
    for row in (0..3).rev() {
        let mut sum = b[row];
        for k in row + 1..3 {
            sum -= a[row][k] * x[k];
        }
        x[row] = sum / a[row][row];
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::planar::grow;
    use crate::testutil::{cube, uv_sphere, voxels};

    fn brep_of(triangles: &[[[f32; 3]; 3]], merge: bool) -> Brep {
        let mut builder = MeshBuilder::new();
        for t in triangles {
            builder.push_triangle(*t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let regions = if merge {
            grow(&mesh, &topology)
        } else {
            Regions::none(mesh.triangles.len())
        };
        build(&mesh, &topology, regions).unwrap()
    }

    fn holes(brep: &Brep) -> usize {
        brep.faces.iter().map(|f| f.loop_count as usize - 1).sum()
    }

    /// Euler-Poincare: V - E + F - holes = 2 - 2 * genus, for one shell.
    fn genus(brep: &Brep) -> i64 {
        let characteristic = brep.points.len() as i64 - brep.edges.len() as i64
            + brep.faces.len() as i64
            - holes(brep) as i64;
        (2 - characteristic) / 2
    }

    /// Every edge is used by exactly two loops, running opposite ways.
    fn assert_closed(brep: &Brep) {
        let mut uses = vec![[0u32; 2]; brep.edges.len()];
        for face in &brep.faces {
            for l in brep.loops_of(face) {
                for o in brep.edges_of(l) {
                    uses[o.edge as usize][usize::from(o.forward)] += 1;
                }
            }
        }
        assert!(uses.iter().all(|&u| u == [1, 1]), "{uses:?}");
    }

    #[test]
    fn a_cube_is_six_faces_twelve_edges_eight_vertices() {
        let brep = brep_of(&cube([0.0; 3], 1.0, false), true);
        assert_eq!(
            (brep.faces.len(), brep.edges.len(), brep.points.len()),
            (6, 12, 8)
        );
        assert_eq!(brep.planar_faces, 6);
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
        for face in &brep.faces {
            assert_eq!(brep.loops_of(face)[0].len, 4);
        }
    }

    #[test]
    fn without_regions_every_triangle_is_a_face() {
        let brep = brep_of(&cube([0.0; 3], 1.0, false), false);
        assert_eq!(
            (brep.faces.len(), brep.edges.len(), brep.points.len()),
            (12, 18, 8)
        );
        assert_eq!(brep.planar_faces, 0);
        assert!(brep.moved.iter().all(|&m| !m));
        assert_closed(&brep);
    }

    #[test]
    fn the_corners_of_a_cube_are_round_numbers() {
        let brep = brep_of(&cube([0.0; 3], 25.4, false), true);
        for p in &brep.points {
            for c in p {
                assert!(*c == 0.0 || (c - 25.4).abs() < 1e-12, "{p:?}");
            }
        }
    }

    #[test]
    fn an_l_bracket_has_eight_faces() {
        let cells = [[0, 0, 0], [1, 0, 0], [0, 1, 0]];
        let brep = brep_of(&voxels(&cells, 10.0), true);
        assert_eq!(brep.faces.len(), 8);
        assert_eq!(brep.points.len(), 12);
        assert_eq!(brep.edges.len(), 18);
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
    }

    #[test]
    fn a_plate_with_a_hole_has_faces_with_an_inner_loop() {
        let cells: Vec<[i32; 3]> = (0..3)
            .flat_map(|x| (0..3).map(move |y| [x, y, 0]))
            .filter(|&c| c != [1, 1, 0])
            .collect();
        let brep = brep_of(&voxels(&cells, 10.0), true);
        // top and bottom with a hole, four outer walls, four walls of the hole
        assert_eq!(brep.faces.len(), 10);
        assert_eq!(holes(&brep), 2);
        assert_eq!((brep.points.len(), brep.edges.len()), (16, 24));
        assert_eq!(genus(&brep), 1);
        assert_closed(&brep);
        // The outer loop comes first and turns the other way from the hole.
        for face in brep.faces.iter().filter(|f| f.loop_count == 2) {
            let area = |l: &Loop| {
                let mut sum = [0.0; 3];
                let ring = brep.edges_of(l);
                let origin = brep.points[brep.start_of(ring[0]) as usize];
                for k in 1..ring.len() - 1 {
                    let c = cross(
                        sub(brep.points[brep.start_of(ring[k]) as usize], origin),
                        sub(brep.points[brep.start_of(ring[k + 1]) as usize], origin),
                    );
                    sum = [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2]];
                }
                dot(face.normal, sum) / 2.0
            };
            let [outer, hole] = [area(&brep.loops_of(face)[0]), area(&brep.loops_of(face)[1])];
            assert!((outer - 900.0).abs() < 1e-9, "{outer}");
            assert!((hole + 100.0).abs() < 1e-9, "{hole}");
        }
    }

    #[test]
    fn a_big_flat_face_loses_its_interior_vertices() {
        let cells: Vec<[i32; 3]> = (0..8)
            .flat_map(|x| (0..8).flat_map(move |y| (0..2).map(move |z| [x, y, z])))
            .collect();
        let triangles = voxels(&cells, 1.0);
        let merged = brep_of(&triangles, true);
        let faceted = brep_of(&triangles, false);
        assert_eq!(merged.faces.len(), 6);
        assert_eq!((merged.points.len(), merged.edges.len()), (8, 12));
        assert!(faceted.faces.len() > 300);
        assert_closed(&merged);
    }

    #[test]
    fn a_curved_part_keeps_its_triangles_next_to_its_flat_faces() {
        // A coarse sphere: flat quads in the bands, triangles at the poles.
        let brep = brep_of(&uv_sphere(8, 12, 3.0), true);
        assert_eq!(brep.planar_faces, 12 * 6);
        assert!(brep.faces.len() > brep.planar_faces);
        assert_eq!(genus(&brep), 0);
        assert_closed(&brep);
    }

    #[test]
    fn a_region_that_is_not_one_disc_goes_back_to_triangles() {
        // Two triangles of opposite sides of a cube declared to be one region:
        // they are not neighbours, so the region has two outer loops.
        let mut builder = MeshBuilder::new();
        for t in cube([0.0; 3], 1.0, false) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let topology = Topology::build(&mesh).unwrap();
        let mut regions = Regions::none(mesh.triangles.len());
        let first = regions.planes.len() as u32;
        regions.region_of[0] = first;
        regions.region_of[11] = first;
        let [a, b, c] = mesh.triangle_corners(0).map(|v| v.map(f64::from));
        let n = cross(sub(b, a), sub(c, a));
        let length = norm(n);
        regions.planes.push(Plane {
            normal: n.map(|x| x / length),
            offset: dot(n.map(|x| x / length), a),
        });
        regions.tolerance = 1e-6;
        let brep = build(&mesh, &topology, regions).unwrap();
        assert_eq!((brep.faces.len(), brep.planar_faces), (12, 0));
        assert_closed(&brep);
    }

    #[test]
    fn cubes_touching_at_a_corner_are_two_solids() {
        let mut triangles = cube([0.0; 3], 1.0, false);
        triangles.extend(cube([1.0, 1.0, 1.0], 1.0, false));
        let brep = brep_of(&triangles, true);
        // The corner (1, 1, 1) is a vertex of both cubes.
        assert_eq!(
            (brep.shells, brep.faces.len(), brep.points.len()),
            (2, 12, 15)
        );
        assert_eq!(brep.planar_faces, 12);
        assert_closed(&brep);
    }

    #[test]
    fn two_separate_pieces_are_two_shells() {
        let mut triangles = cube([0.0; 3], 1.0, false);
        triangles.extend(cube([5.0, 0.0, 0.0], 2.0, false));
        let brep = brep_of(&triangles, true);
        assert_eq!((brep.shells, brep.faces.len()), (2, 12));
        assert_closed(&brep);
    }

    #[test]
    fn a_chain_that_bends_is_cut_at_the_corner() {
        let line = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [3.0, 0.0, 0.0],
        ];
        assert_eq!(straight_cuts(&line, 1e-6), vec![0, 3]);
        let bent = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 1.0, 0.0],
        ];
        assert_eq!(straight_cuts(&bent, 1e-6), vec![0, 2, 3]);
        // Within the tolerance a vertex off the line is absorbed...
        let slight = [[0.0, 0.0, 0.0], [1.0, 1e-9, 0.0], [2.0, 0.0, 0.0]];
        assert_eq!(straight_cuts(&slight, 1e-6), vec![0, 2]);
        // ...and a line that doubles back is not straight.
        let back = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [3.0, 0.0, 0.0],
        ];
        assert!(straight_cuts(&back, 1e-6).len() > 2);
    }

    #[test]
    fn a_closed_loop_is_cut_in_two_at_least() {
        let square = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
        ];
        let cuts = straight_cuts(&square, 1e-6);
        assert!(cuts.len() >= 4, "{cuts:?}");
        assert_eq!((cuts[0], *cuts.last().unwrap()), (0, 4));
    }

    #[test]
    fn three_planes_meet_in_their_intersection() {
        let planes = [
            Plane {
                normal: [1.0, 0.0, 0.0],
                offset: 2.0,
            },
            Plane {
                normal: [0.0, 1.0, 0.0],
                offset: 3.0,
            },
            Plane {
                normal: [0.0, 0.0, 1.0],
                offset: 5.0,
            },
        ];
        let p = place([2.00001, 2.99999, 5.00002], &planes, 1e-5);
        for (got, want) in p.iter().zip([2.0, 3.0, 5.0]) {
            assert!((got - want).abs() < 1e-9, "{p:?}");
        }
        // Two planes leave the position along their line alone.
        let p = place([2.00001, 2.99999, 7.5], &planes[..2], 1e-5);
        assert!((p[0] - 2.0).abs() < 1e-9 && (p[1] - 3.0).abs() < 1e-9 && p[2] == 7.5);
    }

    #[test]
    fn parallel_planes_do_not_blow_the_position_up() {
        let planes = [
            Plane {
                normal: [0.0, 0.0, 1.0],
                offset: 1.0,
            },
            Plane {
                normal: [0.0, 0.0, 1.0],
                offset: 1.0 + 1e-7,
            },
        ];
        let p = place([1.0, 2.0, 1.0], &planes, 1e-5);
        assert!(
            (p[2] - 1.0).abs() < 1e-6 && p[0] == 1.0 && p[1] == 2.0,
            "{p:?}"
        );
    }
}
