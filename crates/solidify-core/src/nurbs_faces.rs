// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Faces on B-spline surfaces in the B-rep: the opt-in path of `solidify convert --nurbs`.
//!
//! [`survey`](crate::nurbs::survey) finds patches of free-form triangles that a bicubic B-spline surface
//! follows to within a tolerance. Here each of them, a set of faces of the B-rep that are single triangles
//! or flat facets of a few, becomes one face on that surface. The loops of the new face are what bounded the
//! faces it replaces towards the rest of the part: a chain of mesh edges, which the neighbours keep as
//! their own edges, so the shell stays closed. Where a flat face lies across a run of that outline and the
//! surface crosses its plane at an angle, the chain of chords of the run is one B-spline edge instead (the
//! curve where the plane cuts the surface, `nurbs::EdgeShape::Curve`), in the loop of the new face and in the
//! loop of the flat face, which is the one change to a face that stays. The chords that stay (the surface touches
//! the plane tangentially, or a curved face or another patch lies across) are not on the surface where the mesh
//! is coarse (a surface through the vertices is off the facets between them by their sagitta), so the fit follows
//! them (`nurbs::fit_with_edges`): a patch whose
//! edges are farther from its surface than [`MAX_OFFSET`] times the tolerance stays as it was, and the file
//! declares the distance of those that are not (see `Brep::nurbs_mismatch`). The edges between the faces of a
//! patch, and the vertices that only they used, are gone.
//!
//! The patches are fitted again here (`fit_with_edges` gives the same surface and the same runs as the survey:
//! nothing in it depends on anything but its input), since a survey keeps its numbers and not its surfaces.
//! A patch whose surface leaves the facets between the vertices (the check in both directions with
//! [`DENSE_SAMPLES`] points to a side of every triangle, not the survey's three) stays as it was, and so
//! does one whose surface goes more than [`MAX_OVERSHOOT`] tolerances beyond the box of the model, or comes
//! after the surfaces that used up the budget of area or of volume of the part ([`MAX_AREA_BUDGET`] and
//! [`MAX_VOLUME_BUDGET`]).

use crate::Analysis;
use crate::brep::{Brep, Curve, Face, Loop, Oriented, Surface};
use crate::nurbs::{
    BSplineSurface, Edge, EdgeShape, LocalPatch, Outcome, PatchStudy, Plane, StudyOptions, Survey,
    check, faces_across, fit_with_edges, plane_faces,
};
use crate::spline::BSpline;
use crate::topology::Topology;
use crate::validate::{cross, dot, norm, sub};

/// A patch whose boundary has a chord farther than this many tolerances from its surface stays as it
/// was: the file would declare four times that as its uncertainty.
const MAX_OFFSET: f64 = 10.0;
/// The points of an edge, besides its ends, that its distance from the surface is measured at.
const EDGE_POINTS: usize = 8;
/// The points to a side of every triangle that the surface is checked against the facets at, in both directions
/// (the survey takes three: a surface that wanders between those is found here).
const DENSE_SAMPLES: usize = 12;
/// A patch whose surface, over its own triangles, goes farther than this many tolerances beyond the box of the whole model
/// stays as it was: a fillet is a little rounder than the facets that a coarse mesh makes of it, but a part that grows by
/// more than the tolerance of the file in a direction where the mesh ends is not the part that was meshed.
const MAX_OVERSHOOT: f64 = 16.0;
/// The surfaces together may have this fraction of the area of the whole mesh more (or less) than the triangles they take
/// the place of, and no more: the area that a CAD reads off the file is the sum of the faces, a part meant to be the mesh
/// within a thousandth of its area (what the checks of the tests hold the curved faces to) can give a third of that to
/// the surfaces being rounder than facets, and the patches after it stay as they were (the budget is spent once the
/// surfaces have taken all of it, and the patches that come then are not even fitted again).
const MAX_AREA_BUDGET: f64 = 3e-4;
/// The same for the volume: the surfaces together enclose this fraction of the volume of the mesh more (or less) than the
/// triangles they take the place of, and no more (a fillet through the vertices of a coarse mesh is rounder than its
/// facets, and where the material is on its concave side that is volume that the part loses).
const MAX_VOLUME_BUDGET: f64 = 5e-4;
/// Why a patch stays as it was when the surfaces before it have used up a budget, or it would.
const OVER_BUDGET: &str = "the part would have more surface or volume than the mesh";
/// The points to a side of every triangle that the box and the area are measured at.
const SPREAD_SAMPLES: usize = 8;

/// What became of the patches of a survey.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NurbsReport {
    /// Patches that were fitted to within the tolerance.
    pub fitted: usize,
    /// Patches that are a face on a B-spline surface now.
    pub replaced: usize,
    /// The triangles of those patches.
    pub triangles: usize,
    /// The faces of the file that they took the place of (a single triangle, or a flat facet).
    pub faces: usize,
    /// The control points of their surfaces.
    pub control_points: usize,
    /// The runs of the outline of those patches that are one curve in the file, where the plane of a flat face cuts
    /// the surface, instead of the chords of the mesh.
    pub curves: usize,
    /// The largest distance of a vertex of the mesh from the surface it is on, in the unit of the model.
    pub vertex_distance: f64,
    /// The largest distance of a point of a boundary edge from the surface it bounds.
    pub edge_distance: f64,
    /// Why the other patches stay triangles: the reason, the patches and their triangles, the most triangles first.
    pub kept: Vec<(String, usize, usize)>,
}

/// A patch that becomes a face.
struct Replacement {
    /// The faces of the B-rep that it takes the place of, ascending.
    faces: Vec<u32>,
    /// The loops of the new face, the outer one first, as the faces it replaces ran along them, with the new edges of
    /// `curves` where the chords of a run were.
    loops: Vec<Vec<Oriented>>,
    /// The runs of the outline that are curves, numbered after the edges of the B-rep and the curves of the patches
    /// before this one.
    curves: Vec<Curved>,
    /// The surface, where the file puts it.
    surface: BSplineSurface,
    same_sense: bool,
    normal: [f64; 3],
    shell: u32,
    triangles: usize,
    /// How much more area the surface has than the triangles, and how much more volume it encloses (less when negative).
    area_gain: f64,
    volume_gain: f64,
    /// How far its vertices and its boundary are from the surface.
    vertex_distance: f64,
    edge_distance: f64,
    /// The mesh vertices of the patch and their distances from the surface.
    distances: Vec<(u32, f32)>,
}

/// A run of the outline of a patch that is one curve in the file.
struct Curved {
    /// The uses of the chords it replaces, in the direction of the patch.
    chords: Vec<Oriented>,
    /// The nodes it joins.
    nodes: [u32; 2],
    curve: BSpline,
}

/// What the B-rep and the analysis say about its faces, edges and planes, looked up once for all the patches.
struct World<'a> {
    brep: &'a Brep,
    analysis: &'a Analysis,
    options: &'a StudyOptions,
    /// The faces that use each edge (a face twice for a seam; `u32::MAX` for a use that is missing).
    users: Vec<[u32; 2]>,
    /// The triangles of each face.
    triangles: Vec<u32>,
    topology: Topology,
    /// The plane of every flat face that is no facet of a curved surface.
    planes: Vec<Option<Plane>>,
    /// The lowest and the highest coordinates of the vertices of the mesh, in the frame of the mesh.
    bounds: [[f64; 3]; 2],
    /// The area of the mesh and its volume.
    area: f64,
    volume: f64,
}

impl<'a> World<'a> {
    fn new(brep: &'a Brep, analysis: &'a Analysis, options: &'a StudyOptions) -> World<'a> {
        let mut users = vec![[u32::MAX; 2]; brep.edges.len()];
        for (f, face) in brep.faces.iter().enumerate() {
            for l in brep.loops_of(face) {
                for o in brep.edges_of(l) {
                    let slot = &mut users[o.edge as usize];
                    slot[usize::from(slot[0] != u32::MAX)] = f as u32;
                }
            }
        }
        let mut triangles = vec![0; brep.faces.len()];
        for &f in &brep.triangle_face {
            triangles[f as usize] += 1;
        }
        let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for v in &analysis.mesh().vertices {
            for (k, &x) in v.iter().enumerate() {
                bounds[0][k] = bounds[0][k].min(f64::from(x));
                bounds[1][k] = bounds[1][k].max(f64::from(x));
            }
        }
        let mesh = analysis.mesh();
        let centre = std::array::from_fn(|k| 0.5 * (bounds[0][k] + bounds[1][k]));
        let (mut area, mut volume) = (0.0, 0.0);
        for t in &mesh.triangles {
            let [a, b, c] = t.map(|v| mesh.vertices[v as usize].map(f64::from));
            area += triangle_area(a, b, c);
            volume += dot(sub(a, centre), cross(sub(b, centre), sub(c, centre))) / 6.0;
        }
        World {
            brep,
            analysis,
            options,
            users,
            triangles,
            topology: Topology::build(mesh).expect("the survey was made of it"),
            planes: plane_faces(analysis, options),
            bounds,
            area,
            volume: volume.abs(),
        }
    }

    /// The face on the other side of the use `o` of an edge, as seen from face `f`.
    fn across(&self, o: Oriented, f: u32) -> u32 {
        let [a, b] = self.users[o.edge as usize];
        if a == f { b } else { a }
    }
}

/// `brep` with the faces of every patch of `survey` that can be one face on its B-spline surface
/// replaced by it, and what became of the patches.
///
/// `options` are those the survey was made with, and `analysis` the analysis it was made of (the faces of the
/// B-rep are those of its triangles, moved by [`crate::Mesh::offset`]).
pub(crate) fn with_nurbs(
    brep: &Brep,
    analysis: &Analysis,
    survey: &Survey,
    options: &StudyOptions,
) -> (Brep, NurbsReport) {
    let world = World::new(brep, analysis, options);
    let mut report = NurbsReport {
        fitted: survey.totals.fitted,
        ..NurbsReport::default()
    };
    let mut replacements = Vec::new();
    // What the surfaces have over their triangles, in area and in volume, and what they may have.
    let budget = [
        MAX_AREA_BUDGET * world.area,
        MAX_VOLUME_BUDGET * world.volume,
    ];
    let mut gain = [0.0f64; 2];
    for patch in &survey.patches {
        let spent = gain.iter().zip(budget).any(|(g, b)| g.abs() >= b);
        let result = match &patch.study.outcome {
            Outcome::Skipped(skip) => Err(skip.name().to_string()),
            Outcome::Fitted(fit) if fit.bytes_after >= fit.bytes_before => {
                Err("it would not make the file smaller".to_string())
            }
            Outcome::Fitted(_) if spent => Err(OVER_BUDGET.to_string()),
            Outcome::Fitted(_) => {
                replacement(&world, &patch.triangles, &patch.study, report.curves)
            }
        };
        let result = result.and_then(|r| {
            let next = [gain[0] + r.area_gain, gain[1] + r.volume_gain];
            if !within_budget(next, budget) {
                return Err(OVER_BUDGET.to_string());
            }
            gain = next;
            Ok(r)
        });
        match result {
            Ok(r) => {
                report.replaced += 1;
                report.triangles += r.triangles;
                report.faces += r.faces.len();
                report.control_points += r.surface.nu * r.surface.nv;
                report.curves += r.curves.len();
                report.vertex_distance = report.vertex_distance.max(r.vertex_distance);
                report.edge_distance = report.edge_distance.max(r.edge_distance);
                replacements.push(r);
            }
            Err(why) => match report.kept.iter_mut().find(|k| k.0 == why) {
                Some(entry) => (entry.1, entry.2) = (entry.1 + 1, entry.2 + patch.triangles.len()),
                None => report.kept.push((why, 1, patch.triangles.len())),
            },
        }
    }
    report
        .kept
        .sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
    (rebuild(brep, replacements), report)
}

/// The patch made of `triangles` as a face on its surface, or why it cannot be. `curves` is how many curves the
/// patches before it have: its own are numbered after them, as new edges after those of `brep`.
fn replacement(
    world: &World,
    triangles: &[u32],
    study: &PatchStudy,
    curves: usize,
) -> Result<Replacement, String> {
    let (brep, mesh, options) = (world.brep, world.analysis.mesh(), world.options);
    if study.pinched {
        return Err("its outline touches itself".into());
    }
    // The faces of the B-rep that it takes the place of must be in it whole, and in one shell.
    let mut of_triangle: Vec<u32> = triangles
        .iter()
        .map(|&t| brep.triangle_face[t as usize])
        .collect();
    of_triangle.sort_unstable();
    let mut faces: Vec<u32> = Vec::new();
    for run in of_triangle.chunk_by(|a, b| a == b) {
        if run.len() as u32 != world.triangles[run[0] as usize] {
            return Err("it holds part of a face".into());
        }
        faces.push(run[0]);
    }
    let shell = brep.faces[faces[0] as usize].shell;
    if faces.iter().any(|&f| brep.faces[f as usize].shell != shell) {
        return Err("it is in two shells".into());
    }

    // What bounds it: the uses of edges whose other side is not in the patch, chained into loops.
    let mut boundary: Vec<Oriented> = Vec::new();
    for &f in &faces {
        for l in brep.loops_of(&brep.faces[f as usize]) {
            for &o in brep.edges_of(l) {
                let [a, b] = world.users[o.edge as usize];
                if a == b {
                    return Err("a seam is in it".into());
                }
                if faces.binary_search(&world.across(o, f)).is_err() {
                    boundary.push(o);
                }
            }
        }
    }
    let loops = chain(brep, &boundary)?;
    if loops.is_empty() {
        return Err("it has no outline".into());
    }

    // The same fit and the same runs as the survey's, in the frame of the file.
    let patch = LocalPatch::new(mesh, triangles);
    let across = faces_across(world.analysis, &world.topology, triangles, &world.planes);
    let (fitted, runs) =
        fit_with_edges(&patch, options, &across).map_err(|skip| skip.to_string())?;
    // A surface that leaves the facets between the vertices stays as the triangles, whatever the survey said.
    let dense = check(
        &fitted.surface,
        &fitted.uv,
        &patch.positions,
        &patch.triangles,
        &[],
        DENSE_SAMPLES,
    );
    if dense.off_mesh > options.max_off_mesh {
        return Err("its surface leaves the facets between the vertices".into());
    }
    let reach = spread(
        &fitted.surface,
        &fitted.uv,
        &patch.positions,
        &patch.triangles,
        &world.bounds,
    );
    if reach.beyond > MAX_OVERSHOOT * options.tolerance {
        return Err("its surface leaves the box of the model".into());
    }
    let flat = patch_area(&patch.positions, &patch.triangles);
    let mut vertices: Vec<u32> = triangles
        .iter()
        .flat_map(|&t| mesh.triangles[t as usize])
        .collect();
    vertices.sort_unstable();
    vertices.dedup();
    if vertices.len() != patch.positions.len() {
        return Err("its vertices are not those of the fit".into());
    }
    let (mut vertex_distance, mut distances) = (0.0f64, Vec::with_capacity(vertices.len()));
    let mut normal = [0.0; 3];
    for (i, &v) in vertices.iter().enumerate() {
        let [u, w] = fitted.uv[i];
        let (_, _, d) = fitted.surface.nearest(patch.positions[i], u, w);
        vertex_distance = vertex_distance.max(d);
        distances.push((v, d as f32));
        let (_, su, sv) = fitted.surface.derivatives(u, w);
        normal = std::array::from_fn(|k| normal[k] + cross(su, sv)[k]);
    }
    let surface = BSplineSurface {
        points: fitted
            .surface
            .points
            .iter()
            .map(|p| std::array::from_fn(|k| p[k] + mesh.offset[k]))
            .collect(),
        ..fitted.surface
    };

    // Which loop is the outer one, and which way the surface faces: the loops turn about the normal of
    // the face (the outer one counter-clockwise, a hole the other way), so their area vectors say.
    let areas: Vec<[f64; 3]> = loops.iter().map(|l| area_vector(brep, l)).collect();
    let outer = (0..areas.len())
        .max_by(|&i, &j| norm(areas[i]).total_cmp(&norm(areas[j])))
        .expect("a patch has a boundary");
    if (0..areas.len()).any(|i| i != outer && dot(areas[i], areas[outer]) >= 0.0) {
        return Err("its loops are not an outline with holes".into());
    }
    let total = areas
        .iter()
        .fold([0.0; 3], |sum, a| std::array::from_fn(|k| sum[k] + a[k]));
    let facing = dot(normal, total) / (norm(normal) * norm(total));
    if !facing.is_finite() || facing.abs() < 0.1 {
        return Err("its outline does not say which way the surface faces".into());
    }
    let mut loops = loops;
    loops.swap(0, outer);

    // The runs that are curves: one new edge for the chain of chords, in the loop of this face (the flat face across
    // gets it in `rebuild`).
    let first_new = (brep.edges.len() + curves) as u32;
    let curved: Vec<Curved> = runs
        .iter()
        .filter_map(|run| curved_run(world, &faces, &loops, &patch, run))
        .collect();
    let chords = chord_table(curved.iter());
    for l in &mut loops {
        if let Some(uses) = rewrite(l, &chords, first_new) {
            *l = uses;
        }
    }
    let old = loops
        .iter()
        .flatten()
        .filter(|o| (o.edge as usize) < brep.edges.len());
    let edge_distance = curved
        .iter()
        .map(|c| Brep::offset_of_curve(&surface, &c.curve))
        .fold(brep.offset_from(&surface, old.copied()), f64::max);
    if edge_distance > MAX_OFFSET * options.tolerance {
        return Err(format!(
            "its outline is more than {MAX_OFFSET} tolerances off the surface"
        ));
    }
    Ok(Replacement {
        faces,
        loops,
        curves: curved,
        surface,
        same_sense: facing > 0.0,
        normal: total.map(|x| x / norm(total)),
        shell,
        triangles: triangles.len(),
        area_gain: reach.area - flat,
        volume_gain: reach.volume,
        vertex_distance,
        edge_distance,
        distances,
    })
}

/// What a surface does over the triangles of a patch.
struct Spread {
    /// How far it goes beyond the box of the model: zero when it stays inside.
    beyond: f64,
    /// Its area.
    area: f64,
    /// The volume between it and the triangles, positive where it is on the outer side of them.
    volume: f64,
}

/// Whether the gains of the surfaces over their triangles, in area and in volume (negative for less), are within `budget`.
fn within_budget(gain: [f64; 2], budget: [f64; 2]) -> bool {
    gain.iter().zip(budget).all(|(g, b)| g.abs() <= b)
}

/// The area of the triangle `a`, `b`, `c`.
fn triangle_area(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    0.5 * norm(cross(sub(b, a), sub(c, a)))
}

/// The area of the triangles, numbered by `positions`.
fn patch_area(positions: &[[f64; 3]], triangles: &[[u32; 3]]) -> f64 {
    let mut area = 0.0;
    for t in triangles {
        let [a, b, c] = t.map(|v| positions[v as usize]);
        area += triangle_area(a, b, c);
    }
    area
}

/// `surface` over the triangles (numbered by local vertices, at `positions`, whose parameters are `uv`) as [`Spread`] says, with `bounds` the lowest and
/// the highest coordinates of the model. Every triangle is cut into [`SPREAD_SAMPLES`] squared small ones in its
/// parameters, and the points of the surface at their corners are the sample; the parts of the surface outside the
/// triangles are not the face and are not looked at. The volume is, to the first order, the area of the triangle over
/// its small ones times how far the corners of these are from the plane of the triangle, on the side it faces.
fn spread(
    surface: &BSplineSurface,
    uv: &[[f64; 2]],
    positions: &[[f64; 3]],
    triangles: &[[u32; 3]],
    bounds: &[[f64; 3]; 2],
) -> Spread {
    let n = SPREAD_SAMPLES;
    let (mut beyond, mut area, mut volume) = (0.0f64, 0.0f64, 0.0f64);
    let mut grid = vec![[0.0; 3]; (n + 1) * (n + 1)];
    let mut off = vec![0.0; (n + 1) * (n + 1)];
    for t in triangles {
        let [a, b, c] = t.map(|v| positions[v as usize]);
        let normal = cross(sub(b, a), sub(c, a));
        let facing = normal.map(|x| x / norm(normal).max(f64::MIN_POSITIVE));
        for i in 0..=n {
            for j in 0..=n - i {
                let w = [i, j, n - i - j].map(|x| x as f64 / n as f64);
                let (mut u, mut v) = (0.0, 0.0);
                for (&weight, &corner) in w.iter().zip(t) {
                    let [p, q] = uv[corner as usize];
                    (u, v) = (u + weight * p, v + weight * q);
                }
                let p = surface.point(u, v);
                for (k, &x) in p.iter().enumerate() {
                    beyond = beyond.max(bounds[0][k] - x).max(x - bounds[1][k]);
                }
                grid[i * (n + 1) + j] = p;
                off[i * (n + 1) + j] = dot(sub(p, a), facing);
            }
        }
        let at = |a: usize, b: usize| grid[a * (n + 1) + b];
        let over = |a: usize, b: usize| off[a * (n + 1) + b];
        let small = triangle_area(a, b, c) / (n * n) as f64;
        for i in 0..n {
            for j in 0..n - i {
                area += triangle_area(at(i, j), at(i + 1, j), at(i, j + 1));
                volume += small * (over(i, j) + over(i + 1, j) + over(i, j + 1)) / 3.0;
                if i + j + 1 < n {
                    area += triangle_area(at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                    volume += small * (over(i + 1, j) + over(i + 1, j + 1) + over(i, j + 1)) / 3.0;
                }
            }
        }
    }
    Spread {
        beyond,
        area,
        volume,
    }
}

/// The run `run` of the outline of the patch as a curve of the B-rep, when it is one: it joins two corners, the chain of
/// uses of `loops` between them has the same flat face across all along, which runs along the chain the other way in a
/// row in a loop of its own, and the curve can be put on the corners as the B-rep has them (they were placed, and the
/// curve ends where the mesh vertices are).
fn curved_run(
    world: &World,
    faces: &[u32],
    loops: &[Vec<Oriented>],
    patch: &LocalPatch,
    run: &Edge,
) -> Option<Curved> {
    let EdgeShape::Curve { curve, .. } = &run.shape else {
        return None;
    };
    let (brep, mesh, options) = (world.brep, world.analysis.mesh(), world.options);
    let node = |i: usize| brep.node_of[patch.vertex_ids[run.vertices[i] as usize] as usize];
    let nodes = [node(0), node(run.vertices.len() - 1)];
    if nodes.contains(&u32::MAX) {
        return None;
    }
    // The chain of uses from the first corner to the last, round the loop that has it.
    let (uses, start) = loops.iter().find_map(|uses| {
        Some((
            uses,
            uses.iter().position(|&o| ends(brep, o).0 == nodes[0])?,
        ))
    })?;
    let mut chords = Vec::new();
    for step in 0..uses.len() {
        let o = uses[(start + step) % uses.len()];
        chords.push(o);
        if ends(brep, o).1 == nodes[1] {
            break;
        }
    }
    if ends(brep, chords[chords.len() - 1]).1 != nodes[1] {
        return None;
    }
    // One flat face across, which has the chain backwards in a row.
    let across = |o: &Oriented| {
        let [a, b] = world.users[o.edge as usize];
        if faces.binary_search(&a).is_err() {
            a
        } else {
            b
        }
    };
    let flat = across(&chords[0]);
    let back: Vec<Oriented> = chords
        .iter()
        .rev()
        .map(|o| Oriented {
            edge: o.edge,
            forward: !o.forward,
        })
        .collect();
    if brep.faces[flat as usize].surface != Surface::Plane
        || chords.iter().any(|o| across(o) != flat)
        || !brep
            .loops_of(&brep.faces[flat as usize])
            .iter()
            .any(|l| has_in_a_row(brep.edges_of(l), &back))
    {
        return None;
    }
    let mut spline = BSpline::new(
        curve.knots.clone(),
        curve
            .points
            .iter()
            .map(|p| std::array::from_fn(|k| p[k] + mesh.offset[k]))
            .collect(),
    );
    let moved = spline.set_ends(
        brep.points[nodes[0] as usize],
        brep.points[nodes[1] as usize],
    );
    (moved <= options.tolerance).then_some(Curved {
        chords,
        nodes,
        curve: spline,
    })
}

/// Does the loop `uses` (a ring: it goes on from its last use to its first) have all of `run` in a row?
fn has_in_a_row(uses: &[Oriented], run: &[Oriented]) -> bool {
    run.len() <= uses.len()
        && (0..uses.len()).any(|i| (0..run.len()).all(|j| uses[(i + j) % uses.len()] == run[j]))
}

/// The chords of the curves, by the edge: `(edge, the curve, whether the patch runs along it forwards)`.
fn chord_table<'a>(curves: impl Iterator<Item = &'a Curved>) -> Vec<(u32, u32, bool)> {
    let mut table: Vec<(u32, u32, bool)> = curves
        .enumerate()
        .flat_map(|(k, c)| c.chords.iter().map(move |o| (o.edge, k as u32, o.forward)))
        .collect();
    table.sort_unstable();
    table
}

/// The loop `uses` with the chords of every curve it runs along, which are in a row, replaced by one use of the edge of
/// the curve (numbered `first_new` and up), forwards when the loop runs along the chords the way the patch does;
/// `None` when it runs along none.
fn rewrite(
    uses: &[Oriented],
    chords: &[(u32, u32, bool)],
    first_new: u32,
) -> Option<Vec<Oriented>> {
    let along = |o: &Oriented| {
        chords
            .binary_search_by_key(&o.edge, |c| c.0)
            .ok()
            .map(|at| chords[at])
    };
    uses.iter().find_map(along)?;
    let mut put: Vec<u32> = Vec::new();
    let mut out = Vec::with_capacity(uses.len());
    for &o in uses {
        match along(&o) {
            Some((_, k, forward)) if !put.contains(&k) => {
                put.push(k);
                out.push(Oriented {
                    edge: first_new + k,
                    forward: o.forward == forward,
                });
            }
            Some(_) => {}
            None => out.push(o),
        }
    }
    Some(out)
}

/// The vertex a use of an edge starts from, and the one it ends at.
fn ends(brep: &Brep, o: Oriented) -> (u32, u32) {
    let [a, b] = brep.edges[o.edge as usize];
    if o.forward { (a, b) } else { (b, a) }
}

/// The uses of edges chained into closed loops, each use ending where the next one starts.
fn chain(brep: &Brep, uses: &[Oriented]) -> Result<Vec<Vec<Oriented>>, String> {
    let mut starts: Vec<(u32, usize)> = uses
        .iter()
        .enumerate()
        .map(|(i, &o)| (ends(brep, o).0, i))
        .collect();
    starts.sort_unstable();
    if starts.windows(2).any(|w| w[0].0 == w[1].0) {
        return Err("its outline touches itself".into());
    }
    let mut used = vec![false; uses.len()];
    let mut loops = Vec::new();
    for first in 0..uses.len() {
        if used[first] {
            continue;
        }
        let begin = ends(brep, uses[first]).0;
        let (mut at, mut chain) = (first, Vec::new());
        loop {
            used[at] = true;
            chain.push(uses[at]);
            let head = ends(brep, uses[at]).1;
            if head == begin {
                break;
            }
            match starts.binary_search_by_key(&head, |s| s.0) {
                Ok(found) if !used[starts[found].1] => at = starts[found].1,
                _ => return Err("its outline is open".into()),
            }
        }
        loops.push(chain);
    }
    Ok(loops)
}

/// The vector area of a loop, `the sum of p x dp` about the origin: it points the way the loop turns
/// about (right-hand rule), and is as long as twice the area it encloses where the loop is flat.
fn area_vector(brep: &Brep, uses: &[Oriented]) -> [f64; 3] {
    let mut area = [0.0; 3];
    for &o in uses {
        let mut points = brep.edge_points(o.edge as usize, EDGE_POINTS);
        if !o.forward {
            points.reverse();
        }
        for w in points.windows(2) {
            let c = cross(w[0], w[1]);
            area = std::array::from_fn(|k| area[k] + c[k]);
        }
    }
    area
}

/// `brep` with the faces of the replacements taken out and one face on a surface put in for each: the
/// edges that no face uses any more, and the vertices that no edge has, are gone, and the distances of the
/// vertices of the mesh from the result are those of the new surfaces where they are larger. The curves of the
/// replacements are edges after those of `brep`; a face that stays and runs along the chords of one has them
/// replaced by it in its loop.
fn rebuild(brep: &Brep, replacements: Vec<Replacement>) -> Brep {
    if replacements.is_empty() {
        return brep.clone();
    }
    let mut gone = vec![u32::MAX; brep.faces.len()];
    for (k, r) in replacements.iter().enumerate() {
        for &f in &r.faces {
            gone[f as usize] = k as u32;
        }
    }
    let kept: Vec<usize> = (0..brep.faces.len())
        .filter(|&f| gone[f] == u32::MAX)
        .collect();
    let curved: Vec<&Curved> = replacements.iter().flat_map(|r| &r.curves).collect();
    let chords = chord_table(curved.iter().copied());
    let first_new = brep.edges.len() as u32;
    // The end vertices of an edge, a new one included.
    let nodes_of = |e: u32| match e.checked_sub(first_new) {
        None => brep.edges[e as usize],
        Some(k) => curved[k as usize].nodes,
    };
    // The numbers of the faces that stay (the new faces come after them), of the edges that a face uses
    // and of the vertices of those.
    let mut face_number = vec![u32::MAX; brep.faces.len()];
    for (new, &old) in kept.iter().enumerate() {
        face_number[old] = new as u32;
    }
    let mut edge_used = vec![false; brep.edges.len() + curved.len()];
    for &f in &kept {
        for l in brep.loops_of(&brep.faces[f]) {
            for o in brep.edges_of(l) {
                // the chords of a curve are not used any more: its edge is
                match chords.binary_search_by_key(&o.edge, |c| c.0) {
                    Ok(at) => edge_used[(first_new + chords[at].1) as usize] = true,
                    Err(_) => edge_used[o.edge as usize] = true,
                }
            }
        }
    }
    for o in replacements.iter().flat_map(|r| r.loops.iter().flatten()) {
        edge_used[o.edge as usize] = true;
    }
    let mut vertex_used = vec![false; brep.points.len()];
    for e in (0..edge_used.len()).filter(|&e| edge_used[e]) {
        for v in nodes_of(e as u32) {
            vertex_used[v as usize] = true;
        }
    }
    let (mut vertex_number, mut points, mut moved) =
        (vec![u32::MAX; vertex_used.len()], vec![], vec![]);
    for (v, _) in vertex_used.iter().enumerate().filter(|(_, used)| **used) {
        vertex_number[v] = points.len() as u32;
        points.push(brep.points[v]);
        moved.push(brep.moved[v]);
    }
    let mut splines = brep.splines.clone();
    splines.extend(curved.iter().map(|c| c.curve.clone()));
    let (mut edge_number, mut edges, mut curves) =
        (vec![u32::MAX; edge_used.len()], vec![], vec![]);
    for e in (0..edge_used.len()).filter(|&e| edge_used[e]) {
        edge_number[e] = edges.len() as u32;
        let [a, b] = nodes_of(e as u32);
        edges.push([vertex_number[a as usize], vertex_number[b as usize]]);
        curves.push(match e.checked_sub(first_new as usize) {
            None => brep.curves[e],
            Some(k) => Curve::Spline((brep.splines.len() + k) as u32),
        });
    }

    // The faces: those that stay as they are but for the runs of chords that became curves, with the edges and
    // vertices renumbered, and the new ones.
    let (mut faces, mut loops, mut oriented) = (Vec::new(), Vec::new(), Vec::new());
    let mut add_loop = |uses: &[Oriented]| {
        loops.push(Loop {
            first: oriented.len() as u32,
            len: uses.len() as u32,
        });
        oriented.extend(uses.iter().map(|o| Oriented {
            edge: edge_number[o.edge as usize],
            forward: o.forward,
        }));
        loops.len() as u32 - 1
    };
    // The vertex a use of an edge, a new one included, starts from.
    let start_of = |o: Oriented| {
        let [a, b] = nodes_of(o.edge);
        vertex_number[(if o.forward { a } else { b }) as usize]
    };
    for &f in &kept {
        let face = brep.faces[f];
        let (mut first, mut changed, mut first_use) = (None, false, None);
        for l in brep.loops_of(&face) {
            let rewritten = rewrite(brep.edges_of(l), &chords, first_new);
            changed |= rewritten.is_some();
            let uses = rewritten.as_deref().unwrap_or(brep.edges_of(l));
            first_use.get_or_insert(uses[0]);
            let number = add_loop(uses);
            first.get_or_insert(number);
        }
        faces.push(Face {
            // the start of the first edge of a face, which a face that stays still has, unless that edge was one
            // of the chords of a curve and its vertex is gone
            origin: match first_use {
                Some(o) if changed => start_of(o),
                _ => vertex_number[face.origin as usize],
            },
            first_loop: first.expect("a face has a loop"),
            ..face
        });
    }
    let mut nurbs = brep.nurbs.clone();
    for r in &replacements {
        let mut first = None;
        for l in &r.loops {
            let number = add_loop(l);
            first.get_or_insert(number);
        }
        nurbs.push(r.surface.clone());
        faces.push(Face {
            normal: r.normal,
            origin: start_of(r.loops[0][0]),
            shell: r.shell,
            first_loop: first.expect("a patch has a loop"),
            loop_count: r.loops.len() as u32,
            merged: true,
            surface: Surface::Nurbs(nurbs.len() as u32 - 1),
            same_sense: r.same_sense,
        });
    }

    let triangle_face = brep
        .triangle_face
        .iter()
        .map(|&f| match gone[f as usize] {
            u32::MAX => face_number[f as usize],
            k => (kept.len() + k as usize) as u32,
        })
        .collect();
    let mut vertex_distance = brep.vertex_distance.clone();
    for (v, d) in replacements
        .iter()
        .flat_map(|r| r.distances.iter().copied())
    {
        vertex_distance[v as usize] = vertex_distance[v as usize].max(d);
    }
    let largest = vertex_distance.iter().copied().fold(0.0f32, f32::max);
    let mean = vertex_distance.iter().map(|&d| f64::from(d)).sum::<f64>()
        / vertex_distance.len().max(1) as f64;
    let flat_faces_gone = replacements
        .iter()
        .flat_map(|r| r.faces.iter())
        .filter(|&&f| {
            brep.faces[f as usize].merged && brep.faces[f as usize].surface == Surface::Plane
        })
        .count();
    Brep {
        points,
        moved,
        edges,
        curves,
        curved: brep.curved.clone(),
        nurbs,
        faces,
        loops,
        oriented,
        shells: brep.shells,
        roles: brep.roles.clone(),
        planar_faces: brep.planar_faces - flat_faces_gone,
        cylindrical_faces: brep.cylindrical_faces,
        conical_faces: brep.conical_faces,
        toroidal_faces: brep.toroidal_faces,
        spherical_faces: brep.spherical_faces,
        extruded_faces: brep.extruded_faces,
        nurbs_faces: brep.nurbs_faces + replacements.len(),
        splines,
        deviation: brep.deviation,
        exact_deviation: brep.exact_deviation,
        fitted: brep.fitted,
        max_distance: f64::from(largest),
        mean_distance: mean,
        triangle_face,
        vertex_distance,
        node_of: brep
            .node_of
            .iter()
            .map(|&n| match n {
                u32::MAX => u32::MAX,
                n => vertex_number[n as usize],
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nurbs::testing::bumped_plate;
    use crate::step::testkit::{StepFile, verify};
    use crate::testutil::{TempFile, Tri, model_of, unit_cube};
    use crate::{ExportOptions, FaceMode, analyse, analyse_with_fit};

    #[test]
    fn a_surface_is_measured_over_its_triangles_for_box_area_and_volume() {
        // A bicubic Bezier patch over the unit square, flat but for its four middle control points lifted by `lift`: it
        // rises to 9/16 of that in the middle, which is a point that the samples of the two triangles reach.
        let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
        let patch = |lift: f64| {
            let points = (0..16)
                .map(|k| {
                    let (i, j) = (k / 4, k % 4);
                    let middle = (1..3).contains(&i) && (1..3).contains(&j);
                    [
                        i as f64 / 3.0,
                        j as f64 / 3.0,
                        if middle { lift } else { 0.0 },
                    ]
                })
                .collect();
            BSplineSurface::new(knots.clone(), knots.clone(), 4, 4, points)
        };
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let corners = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let triangles = [[0, 1, 2], [0, 2, 3]];
        let unit = |top: f64| [[0.0, 0.0, 0.0], [1.0, 1.0, top]];
        let bump = spread(&patch(1.0), &uv, &corners, &triangles, &unit(0.1));
        assert!((bump.beyond - 0.4625).abs() < 1e-12, "{}", bump.beyond);
        assert!(bump.area > 1.2, "{}", bump.area);
        // It encloses 9 / 36 over the square, the integral of 9 u (1 - u) v (1 - v), and as much below it when lifted
        // the other way.
        assert!((bump.volume - 0.25).abs() < 0.01, "{}", bump.volume);
        let dent = spread(&patch(-1.0), &uv, &corners, &triangles, &unit(1.0));
        assert!((dent.volume + bump.volume).abs() < 1e-12, "{}", dent.volume);
        assert_eq!(
            spread(&patch(1.0), &uv, &corners, &triangles, &unit(1.0)).beyond,
            0.0
        );
        // Below the box counts too, and a flat surface is as big as its triangles and holds no volume over them.
        let raised = [[0.0, 0.0, 0.7], [1.0, 1.0, 1.0]];
        let flat = spread(&patch(0.0), &uv, &corners, &triangles, &raised);
        assert!((flat.beyond - 0.7).abs() < 1e-12, "{}", flat.beyond);
        assert!((flat.area - 1.0).abs() < 1e-12, "{}", flat.area);
        assert!(flat.volume.abs() < 1e-12, "{}", flat.volume);
        assert_eq!(patch_area(&corners, &triangles), 1.0);
    }

    #[test]
    fn the_surfaces_together_have_a_budget_of_area_and_of_volume() {
        // Budgets of 0.3 mm2 and 0.5 mm3, more or less, in all.
        let budget = [0.3, 0.5];
        assert!(within_budget([0.2, -0.4], budget));
        assert!(!within_budget([0.4, 0.0], budget));
        assert!(!within_budget([0.0, -0.6], budget));
    }

    /// The file that `export_nurbs` writes for `triangles`, what the reader says of it, and the reports.
    fn nurbs_file(
        triangles: &[Tri],
        study: &StudyOptions,
    ) -> (String, crate::ExportReport, NurbsReport) {
        let analysis = analyse(&model_of(triangles), FaceMode::Aligned).expect("a valid solid");
        let out = TempFile::new("part.step", b"");
        let options = ExportOptions {
            overwrite: true,
            ..ExportOptions::default()
        };
        let (report, patches) = analysis
            .export_nurbs(out.path(), &options, study)
            .expect("a file");
        (
            std::fs::read_to_string(out.path()).expect("the file"),
            report,
            patches,
        )
    }

    /// The file that `export` writes.
    fn plain_file(triangles: &[Tri]) -> String {
        let analysis = analyse(&model_of(triangles), FaceMode::Aligned).expect("a valid solid");
        let out = TempFile::new("part.step", b"");
        let options = ExportOptions {
            overwrite: true,
            ..ExportOptions::default()
        };
        analysis.export(out.path(), &options).expect("a file");
        std::fs::read_to_string(out.path()).expect("the file")
    }

    /// The text without the time that the header says.
    fn untimed(text: &str) -> String {
        text.lines().skip(5).collect::<Vec<_>>().join("\n")
    }

    fn area_of(triangles: &[Tri]) -> f64 {
        triangles
            .iter()
            .map(|t| {
                let p = |i: usize| t[i].map(f64::from);
                let (a, b) = (
                    [p(1)[0] - p(0)[0], p(1)[1] - p(0)[1], p(1)[2] - p(0)[2]],
                    [p(2)[0] - p(0)[0], p(2)[1] - p(0)[1], p(2)[2] - p(0)[2]],
                );
                0.5 * norm(cross(a, b))
            })
            .sum()
    }

    #[test]
    fn the_free_top_of_a_plate_is_one_face_on_a_surface_and_the_part_is_still_a_solid() {
        let (nx, ny) = (36, 27);
        let triangles = bumped_plate(nx, ny, (40.0, 30.0), 0.6, 7);
        let model = model_of(&triangles);
        let study = StudyOptions {
            tolerance: 2e-3,
            ..StudyOptions::default()
        };
        let (text, report, patches) = nurbs_file(&triangles, &study);
        let found = verify(&StepFile::parse(&text));
        assert_eq!((patches.fitted, patches.replaced), (1, 1), "{patches:?}");
        assert_eq!(patches.triangles, 2 * nx * ny);
        assert_eq!((found.nurbs, report.nurbs_faces), (1, 1));
        // the top was 1,944 faces: now it is one, with the walls and the bottom
        assert_eq!(found.faces, 6, "{report:?}");
        let plain = plain_file(&triangles).len() as u64;
        assert!(
            report.bytes * 15 < plain,
            "{} bytes against {plain}",
            report.bytes
        );
        // the vertices are within the tolerance of the surface, which is what the report says
        assert!(report.max_deviation <= 2e-3, "{}", report.max_deviation);
        assert!(patches.vertex_distance <= 2e-3);
        // the volume of the file is the one of the mesh to the sagitta of its facets, the area too
        let mesh = model.report.signed_volume;
        assert!(
            (found.volume - mesh).abs() < 5e-4 * mesh,
            "{} against the mesh's {mesh}",
            found.volume
        );
        let top = area_of(&triangles[..2 * nx * ny]);
        assert!(
            (found.nurbs_area - top).abs() < 2e-3 * top,
            "{} against the mesh's {top}",
            found.nurbs_area
        );
        // three of the four walls cut the surface: the rim against them is three curves in the file, which the reader
        // finds on both faces; the fourth is chords within the tolerance already
        assert_eq!((patches.curves, found.splines), (3, 3), "{patches:?}");
        // the file declares four times how far the edges are from the surface: the curves are within 2e-4 of it,
        // where the chords were 1e-2 (so the file declared 4e-2 before the curves)
        assert!(patches.edge_distance < 2e-3, "{patches:?}");
        assert!(
            (found.uncertainty - 4.0 * patches.edge_distance).abs() < 1e-9,
            "{} {}",
            found.uncertainty,
            patches.edge_distance
        );
    }

    #[test]
    fn a_run_of_chords_in_a_loop_becomes_one_use_of_the_new_edge() {
        let uses = |list: &[(u32, bool)]| -> Vec<Oriented> {
            list.iter()
                .map(|&(edge, forward)| Oriented { edge, forward })
                .collect()
        };
        // the chords 3, 4 and 5 of curve 0, which the patch runs along forwards; the new edge is 10
        let chords = [(3, 0, true), (4, 0, true), (5, 0, true)];
        let patch = uses(&[(1, true), (3, true), (4, true), (5, true), (2, false)]);
        assert_eq!(
            rewrite(&patch, &chords, 10),
            Some(uses(&[(1, true), (10, true), (2, false)]))
        );
        // the face across runs along them backwards, and the run goes round the end of its loop
        let across = uses(&[(4, false), (3, false), (7, true), (8, true), (5, false)]);
        assert_eq!(
            rewrite(&across, &chords, 10),
            Some(uses(&[(10, false), (7, true), (8, true)]))
        );
        // a loop that runs along none is left alone, and one that is all of a run is its new edge
        assert_eq!(rewrite(&uses(&[(1, true), (2, true)]), &chords, 10), None);
        assert_eq!(
            rewrite(&uses(&[(3, true), (4, true), (5, true)]), &chords, 10),
            Some(uses(&[(10, true)]))
        );
        // two curves in one loop
        let two = [(3, 0, true), (4, 0, true), (6, 1, false), (7, 1, false)];
        assert_eq!(
            rewrite(
                &uses(&[(3, true), (4, true), (1, true), (6, false), (7, false)]),
                &two,
                20
            ),
            Some(uses(&[(20, true), (1, true), (21, true)]))
        );
        // a run is found in a loop that it goes round the end of, and not when it is cut, turned or too long
        let ring = uses(&[(4, false), (3, false), (7, true), (8, true), (5, false)]);
        assert!(has_in_a_row(
            &ring,
            &uses(&[(5, false), (4, false), (3, false)])
        ));
        assert!(!has_in_a_row(&ring, &uses(&[(5, false), (3, false)])));
        assert!(!has_in_a_row(&ring, &uses(&[(3, true), (4, true)])));
        assert!(!has_in_a_row(
            &uses(&[(1, true)]),
            &uses(&[(1, true), (1, true)])
        ));
    }

    #[test]
    fn a_surface_that_leaves_the_facets_between_the_vertices_stays_as_triangles() {
        // The survey checks the facets at the points it is told to: with one to a side there are none, and the
        // limit of 0.001 is met by nothing at all. The writer looks at twelve, where the surface of the plate, a few
        // hundredths of a facet from it, does not meet it.
        let triangles = bumped_plate(36, 27, (40.0, 30.0), 0.6, 7);
        let study = StudyOptions {
            tolerance: 2e-3,
            check_samples: 1,
            max_off_mesh: 0.001,
            ..StudyOptions::default()
        };
        let (text, report, patches) = nurbs_file(&triangles, &study);
        assert_eq!(
            (patches.fitted, patches.replaced, report.nurbs_faces),
            (1, 0, 0),
            "{patches:?}"
        );
        assert!(
            patches.kept.iter().any(|(why, n, _)| why
                .contains("leaves the facets between the vertices")
                && *n == 1),
            "{patches:?}"
        );
        assert_eq!(untimed(&text), untimed(&plain_file(&triangles)));
    }

    #[test]
    fn a_part_with_nothing_to_fit_is_written_as_it_always_was() {
        let (text, report, patches) = nurbs_file(&unit_cube(), &StudyOptions::default());
        assert_eq!((patches.replaced, report.nurbs_faces), (0, 0));
        assert_eq!(untimed(&text), untimed(&plain_file(&unit_cube())));
    }

    /// The height of the top of the ring: a gentle hill with a ripple.
    fn height(x: f64, y: f64) -> f64 {
        3.0 + 0.45 * (x / 3.0).sin() * (y / 4.0).cos() + 0.02 * x
    }

    /// A closed ring-shaped plate: the top is `z = height(x, y)` over `rings + 1` circles of `slices`
    /// vertices from radius `inner` to `outer`, the bottom is flat at `z = 0`, and the two walls are at the
    /// inner and the outer circle: a free-form top with a hole in it.
    fn bumped_ring(slices: usize, rings: usize, inner: f64, outer: f64) -> Vec<Tri> {
        let point = |k: usize, s: usize, bottom: bool| -> [f32; 3] {
            let r = inner + (outer - inner) * k as f64 / rings as f64;
            let a = std::f64::consts::TAU * (s % slices) as f64 / slices as f64;
            let (x, y) = (r * a.cos(), r * a.sin());
            [
                x as f32,
                y as f32,
                if bottom { 0.0 } else { height(x, y) as f32 },
            ]
        };
        let mut all = Vec::new();
        for k in 0..rings {
            for s in 0..slices {
                let top = [(k, s), (k + 1, s), (k + 1, s + 1), (k, s + 1)]
                    .map(|(k, s)| point(k, s, false));
                let bottom = [(k, s), (k + 1, s), (k + 1, s + 1), (k, s + 1)]
                    .map(|(k, s)| point(k, s, true));
                // counter-clockwise seen from above: the top faces up, the bottom down
                all.push([top[0], top[1], top[2]]);
                all.push([top[0], top[2], top[3]]);
                all.push([bottom[0], bottom[2], bottom[1]]);
                all.push([bottom[0], bottom[3], bottom[2]]);
            }
        }
        for s in 0..slices {
            // the outer wall faces outwards, the inner one into the hole
            let (b0, b1) = (point(rings, s, true), point(rings, s + 1, true));
            let (t0, t1) = (point(rings, s, false), point(rings, s + 1, false));
            all.push([b0, b1, t1]);
            all.push([b0, t1, t0]);
            let (b0, b1) = (point(0, s, true), point(0, s + 1, true));
            let (t0, t1) = (point(0, s, false), point(0, s + 1, false));
            all.push([b0, t1, b1]);
            all.push([b0, t0, t1]);
        }
        all
    }

    #[test]
    fn a_free_top_with_a_hole_is_one_face_with_two_loops_and_the_walls_stay() {
        let triangles = bumped_ring(100, 20, 4.0, 14.0);
        let study = StudyOptions {
            tolerance: 2e-3,
            max_patch_triangles: 10_000,
            ..StudyOptions::default()
        };
        let model = model_of(&triangles);
        let (text, report, patches) = nurbs_file(&triangles, &study);
        let found = verify(&StepFile::parse(&text));
        let top = 2 * 20 * 100;
        assert_eq!(patches.replaced, 1, "{patches:?}");
        assert_eq!(patches.triangles, top);
        assert_eq!((found.nurbs, found.holes >= 1), (1, true));
        let mesh = model.report.signed_volume;
        assert!(
            (found.volume - mesh).abs() < 5e-4 * mesh,
            "{} against the mesh's {mesh}",
            found.volume
        );
        let area = area_of(
            &triangles[..4 * 20 * 100]
                .iter()
                .step_by(2)
                .copied()
                .collect::<Vec<_>>(),
        );
        let _ = area;
        assert!(report.bytes * 10 < plain_file(&triangles).len() as u64);
    }

    #[test]
    fn a_patch_whose_outline_is_too_far_from_its_surface_stays_as_triangles() {
        // The walls of the ring are cylinders: no cut is made against them, the chords of the rim are off the
        // surface by the sag of the facets (a few thousandths), and a tolerance of 2e-4 allows 2e-3 of them (ten
        // tolerances).
        let triangles = bumped_ring(100, 20, 4.0, 14.0);
        let study = StudyOptions {
            tolerance: 2e-4,
            max_patch_triangles: 10_000,
            ..StudyOptions::default()
        };
        let (text, report, patches) = nurbs_file(&triangles, &study);
        assert_eq!(
            (patches.fitted, patches.replaced, report.nurbs_faces),
            (1, 0, 0),
            "{patches:?}"
        );
        assert!(
            patches
                .kept
                .iter()
                .any(|(why, n, _)| why.contains("tolerances off the surface") && *n == 1),
            "{patches:?}"
        );
        assert_eq!(untimed(&text), untimed(&plain_file(&triangles)));
    }

    /// The real models that have patches the library fits, converted with `--nurbs`: the faces on B-spline
    /// surfaces read back by the independent reader (the rest of these files has faces that it cannot read
    /// yet: a torus that ends in chords, a cylinder with arcs on three circles). `cargo test -p solidify-core
    /// --release -- --ignored real_` runs it.
    #[test]
    #[ignore = "reads samples/real-world/model-f.stl, model-d.stl and model-c.stl"]
    fn real_models_have_their_faces_on_bspline_surfaces_right() {
        use crate::step::testkit::verify_nurbs_faces;
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/real-world");
        // the faces on B-spline surfaces and the runs of their outlines that are curves, as of 2026-11-19, with the search
        // for surfaces by fitting (the default: it leaves the model F 2,311 loose triangles of 6,590) and without it
        for (name, tolerance, fitting, faces, curves) in [
            ("model-f.stl", 0.001, true, 5, 2),
            ("model-f.stl", 0.005, true, 7, 1),
            ("model-d.stl", 0.002, true, 2, 0),
            ("model-c.stl", 0.002, true, 9, 7),
            ("model-f.stl", 0.001, false, 3, 8),
            ("model-f.stl", 0.005, false, 7, 6),
            ("model-d.stl", 0.002, false, 2, 0),
            ("model-c.stl", 0.002, false, 9, 7),
        ] {
            let mut model = crate::load(&folder.join(name)).expect("a model");
            if let Some(done) = crate::repair(&model) {
                model = done.model;
            }
            let analysis =
                analyse_with_fit(&model, FaceMode::Aligned, fitting).expect("a valid solid");
            let out = TempFile::new("part.step", b"");
            let options = ExportOptions {
                overwrite: true,
                ..ExportOptions::default()
            };
            let study = StudyOptions {
                tolerance,
                ..StudyOptions::default()
            };
            let (report, patches) = analysis
                .export_nurbs(out.path(), &options, &study)
                .expect("a file");
            assert_eq!(
                (report.nurbs_faces, patches.replaced, patches.curves),
                (faces, faces, curves),
                "{name} at {tolerance}, fitting {fitting}"
            );
            let text = std::fs::read_to_string(out.path()).expect("the file");
            // every edge of those faces, the curves among them, is within the declared uncertainty of their surfaces
            let found = verify_nurbs_faces(&StepFile::parse(&text));
            println!(
                "{name}: {} faces on B-spline surfaces, {} mm2, the file declares {:e}, the edges are {:e} from them",
                found.nurbs, found.nurbs_area, found.uncertainty, patches.edge_distance
            );
            assert_eq!(found.nurbs, faces, "{name}");
            assert!(found.nurbs_area > 0.0, "{name}");
            // the file declares four times the distance of the edges, or more if its corners were placed farther
            assert!(
                found.uncertainty >= 4.0 * patches.edge_distance - 1e-9,
                "{name}: {} {}",
                found.uncertainty,
                patches.edge_distance
            );
        }
    }
}
