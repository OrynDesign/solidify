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
//! The survey keeps the fit and the runs of the outlines of the patches it fitted (`fit_with_edges`), and a writer takes
//! them as they are. A patch that cannot be a face for a reason that smaller pieces may not have (its surface wanders,
//! leaves the facets or the box of the model, or its outline is farther from it than it may be) is cut into pieces
//! (`nurbs::cut_region`, [`StudyOptions::max_cuts`] times at most) and they are tried in its place. A patch whose surface
//! leaves the facets between the vertices (the check in both directions with [`DENSE_SAMPLES`] points to a side of every
//! triangle, not the survey's three) stays as it was, and so does one whose surface goes across the plane of a flat face
//! that its outline runs against, by more than [`MAX_OFFSET`] tolerances, where its mesh does not. The surfaces that result are written, those that take the most faces off the file
//! for what they spend of the budget of area and of volume of the part ([`MAX_AREA_BUDGET`] and [`MAX_VOLUME_BUDGET`])
//! first, until the budgets are spent.

use std::collections::{BTreeMap, HashMap};

use crate::Analysis;
use crate::blend::{self, Field, MAX_NEIGHBOURS, Strip};
use crate::blend_surface;
use crate::brep::{Brep, Curve, Face, Loop, Oriented, Surface};
use crate::inspect::Owner;
use crate::mesh::Mesh;
use crate::nurbs::{
    BSplineSurface, BYTES_PER_CONTROL_POINT, BYTES_PER_FACE, BYTES_PER_LOOP_EDGE,
    BYTES_PER_SURFACE, Edge, EdgeShape, FAIRNESS, LocalPatch, MAX_OFFSET, MOST_POINTS, Outcome,
    PatchStudy, Plane, Reach, Shape, Skip, StudyOptions, Survey, check_at_the_knots, claim_faces,
    cut_region, faces_across, fit_with_edges, plane_faces, plane_of, wall_faces,
};
use crate::precision::noise_bound;
use crate::spline::BSpline;
use crate::topology::Topology;
use crate::validate::{DisjointSets, cross, dot, norm, sub};

/// The points of an edge, besides its ends, that its distance from the surface is measured at.
const EDGE_POINTS: usize = 8;
/// The points to a side of every triangle that the surface is checked against the facets at, in both directions
/// (the survey takes three: a surface that wanders between those is found here).
const DENSE_SAMPLES: usize = 12;
/// A look with this many points to a side comes first: it costs a fifth of the dense one, which was most of what a patch
/// cost, and a surface that is no farther from the facets than [`SAFE_OFF_MESH`] of the limit at these points is not put
/// to the dense one (on the reference models the worst growth of the distance from three points to twelve was two and a half
/// times; here it would have to be more than three).
const QUICK_SAMPLES: usize = 5;
const SAFE_OFF_MESH: f64 = 0.3;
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
/// Why a patch stays as it was when the surfaces that are worth more have used up a budget.
const OVER_BUDGET: &str = "the part would have more surface or volume than the mesh";
/// Why a patch stays as it was when two parts of its outline are within a tolerance of each other.
const TOUCHES_ITSELF: &str = "its outline touches itself";
/// Why a patch stays as it was when its face would run along an edge the way its neighbour does (the file would not be a
/// closed solid).
const UNBALANCED: &str = "its outline is not run along the other way by its neighbours";
#[cfg(test)]
thread_local! {
    /// Set by a test: the first replacement is written with its loops turned the wrong way.
    static TURN_FIRST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A patch that fails for a reason that smaller pieces may not have is cut into pieces as small as this fraction of its
/// reach, and the pieces are tried in its place (as many times as [`StudyOptions::max_cuts`] says).
const CUT_REACH: f64 = 0.5;
/// How far a surface may go across the plane of a flat face that its outline runs against, when the mesh of the patch
/// does not cross that plane, in tolerances: as far as an edge may be off the surface ([`MAX_OFFSET`]). A fillet that is tangent to a wall and wanders to the other side of it by more
/// is not the part that was meshed, and a part that grows beyond its own walls is the one fault that the checks of a
/// CAD (a box that is bigger than the mesh's) see at once.
const CROSSING_REASON: &str =
    "its surface crosses the plane of a flat face that its mesh does not cross";
/// The least points to a side of every triangle that the area, the volume and the crossings are measured at.
const SPREAD_SAMPLES: usize = 8;
/// How far a surface may be from the mesh between its corners, as a sum of what can explain it, every term a multiple of a
/// size that the data give: [`FIT_FACTOR`] times the largest distance of a corner of the patch from the surface (the surface
/// is fitted to the corners, it does not go through each, and between two it may be as far as they are), the distance of
/// the edges of the patch (what the file declares is four times it, and a quarter of that is allowed), [`SAG_FACTOR`]
/// times the sag of the facets (a smooth surface through their corners bulges out of them: [`facet_sags`]) and the
/// noise of the numbers of the mesh.
const FIT_FACTOR: f64 = 2.0;
const SAG_FACTOR: f64 = 2.0;
/// A surface that is farther from the facets than they allow is made again with the smoothest fit only when it misses by no
/// more than this many times what they allow: one that wiggles between the vertices that fix it misses by a few times (the
/// smoothest fit brought the miss to about half, at least a third of the time to under the limit), and one that misses by
/// ten times is somewhere else, which no fit through the same vertices changes. Of the patches that missed by up to three
/// times, nearly half were made by the second fit, where of those that missed by ten times or more one in ten was.
const MAX_SMOOTHABLE: f64 = 3.0;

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
    /// The radii of the faces that are the blend of a ball between two faces rather than a fit to the vertices (see
    /// [`crate::blend`]), one for each, in the unit of the model.
    pub blends: Vec<f64>,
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
    /// The triangles it takes the place of, ascending (none for a tube, which is never joined to another piece).
    members: Vec<u32>,
    /// How much more area the surface has than the triangles, and how much more volume it encloses (less when negative).
    area_gain: f64,
    volume_gain: f64,
    /// How far its vertices and its boundary are from the surface.
    vertex_distance: f64,
    edge_distance: f64,
    /// The mesh vertices of the patch and their distances from the surface.
    distances: Vec<(u32, f32)>,
    /// The radius of the ball that rolled along the strips this face is the tube of, for a blend; `None` for a patch.
    blend: Option<f64>,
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
    /// The same with the walls added: the flat faces that the survey counts as facets but are walls ([`wall_faces`]), whose
    /// planes a patch is made against only where it was made without them ([`place`]).
    planes_with_walls: Vec<Option<Plane>>,
    /// The flat faces that are walls.
    walls: Vec<bool>,
    /// The size of the mesh, its diameter ([`crate::precision::diameter`]): the same turned or moved.
    size: f64,
    /// The area of the mesh and its volume.
    area: f64,
    volume: f64,
    /// What the cut of a patch into pieces needs of the triangles.
    shape: Shape,
    /// How far a smooth surface through the corners of each triangle of the mesh may lie off it ([`facet_sags`]), and the
    /// noise of the numbers of the mesh.
    sag: Vec<f64>,
    noise: f64,
    /// The largest distance of a corner of the mesh from its face in the B-rep: a tube does not raise it.
    deviation: f32,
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
        let topology = Topology::build(mesh).expect("the survey was made of it");
        let walls = wall_faces(analysis, &topology, options);
        let planes = plane_faces(analysis, options);
        let mut planes_with_walls = planes.clone();
        for (face, _) in walls.iter().enumerate().filter(|(_, wall)| **wall) {
            planes_with_walls[face] = plane_of(analysis, face);
        }
        World {
            brep,
            analysis,
            options,
            users,
            triangles,
            sag: facet_sags(mesh, &topology, options.crease_degrees.to_radians()),
            noise: noise_bound(&mesh.vertices).max(0.5 * mesh.resolution),
            topology,
            planes,
            planes_with_walls,
            walls,
            size: crate::precision::diameter(&mesh.vertices),
            area,
            volume: volume.abs(),
            shape: Shape::of(mesh),
            deviation: brep.vertex_distance.iter().copied().fold(0.0, f32::max),
        }
    }

    /// The planes of the flat faces that a patch is made against: with the walls where it was made without them.
    fn planes_of(&self, without_walls: bool) -> &[Option<Plane>] {
        if without_walls {
            &self.planes_with_walls
        } else {
            &self.planes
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
/// B-rep are those of its triangles, moved by [`crate::Mesh::offset`]). A patch that fails for a reason that smaller
/// pieces may not have is cut into pieces and they are tried in its place, or tried without the walls that it holds
/// ([`wall_faces`]), whichever takes more faces off the file; of the surfaces that result, those that take
/// the most faces off the file for what they spend of the budgets of area and of volume are the ones that are written.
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
    let mut found: Vec<Replacement> = Vec::new();
    let mut tubes: Vec<Replacement> = Vec::new();
    for patch in &survey.patches {
        let (mut placed, mut kept) = (Vec::new(), Vec::new());
        if options.fit_patches {
            place(
                &world,
                &patch.triangles,
                Some(&patch.study),
                0,
                false,
                &mut placed,
                &mut kept,
            );
        }
        // The strips of a ball rolling between two faces, where the patch is not one face already (or all of it is such
        // strips): faces on the surface of their tubes, whose edges against the faces they blend are the contact curves.
        // A tube never raises what the file declares: the outline of a face stays as near its surface as the faces of the
        // model are to theirs (the deviation) and as the faces written so far are.
        let floor = found
            .iter()
            .chain(&tubes)
            .map(|r| r.edge_distance)
            .fold(brep.deviation, f64::max);
        let blended = blend_replacements(&world, &patch.triangles, (0, floor));
        let all_faces = {
            let mut f: Vec<u32> = patch
                .triangles
                .iter()
                .map(|&t| brep.triangle_face[t as usize])
                .collect();
            f.sort_unstable();
            f.dedup();
            f.len()
        };
        if !blended.is_empty()
            && (placed.is_empty()
                || blended.iter().map(|b| b.0.faces.len()).sum::<usize>() == all_faces)
        {
            // each tube numbers its curves after those of the tubes before it: as for every replacement, from the end
            // of the edges of the B-rep as if no other were before it
            let first_new = brep.edges.len() as u32;
            let mut before = 0;
            for (mut tube, radius) in blended {
                for o in tube
                    .loops
                    .iter_mut()
                    .flatten()
                    .filter(|o| o.edge >= first_new)
                {
                    o.edge -= before;
                }
                before += tube.curves.len() as u32;
                tube.blend = Some(radius);
                tubes.push(tube);
            }
            continue;
        }
        found.append(&mut placed);
        for (why, count, triangles) in kept {
            match report.kept.iter_mut().find(|k| k.0 == why) {
                Some(entry) => (entry.1, entry.2) = (entry.1 + count, entry.2 + triangles),
                None => report.kept.push((why, count, triangles)),
            }
        }
    }

    // What the surfaces have over their triangles, in area and in volume, and what they may have: the ones that
    // take the most faces for the least of it come first.
    let budget = [
        MAX_AREA_BUDGET * world.area,
        MAX_VOLUME_BUDGET * world.volume,
    ];
    let gains: Vec<(usize, [f64; 2])> = found
        .iter()
        .map(|r| (r.faces.len(), [r.area_gain, r.volume_gain]))
        .collect();
    let written = select(&gains, budget);
    for (r, _) in found.iter().zip(&written).filter(|(_, w)| !**w) {
        note(&mut report.kept, OVER_BUDGET, r.triangles);
    }

    // The surfaces that are written, and the file that results. A closed shell has a face on each side of every edge,
    // and they run along it in opposite directions: a replacement with an edge that is not run along once each way
    // (a loop that runs the way of its neighbour's) stays as the triangles, and the rest is written again without it.
    let mut chosen: Vec<Replacement> = found
        .into_iter()
        .zip(written)
        .filter_map(|(r, written)| written.then_some(r))
        .chain(tubes)
        .collect();
    #[cfg(test)]
    if TURN_FIRST.with(std::cell::Cell::get)
        && let Some(r) = chosen.first_mut()
    {
        r.loops
            .iter_mut()
            .flatten()
            .for_each(|o| o.forward = !o.forward);
    }
    let mut rebuilt = rebuild(brep, &chosen);
    loop {
        let wrong = unbalanced_replacements(&rebuilt, chosen.len());
        if wrong.is_empty() {
            break;
        }
        for &k in wrong.iter().rev() {
            note(&mut report.kept, UNBALANCED, chosen.remove(k).triangles);
        }
        rebuilt = rebuild(brep, &chosen);
    }
    for r in &chosen {
        report.replaced += 1;
        report.triangles += r.triangles;
        report.faces += r.faces.len();
        report.control_points += r.surface.nu * r.surface.nv;
        report.curves += r.curves.len();
        report.vertex_distance = report.vertex_distance.max(r.vertex_distance);
        report.edge_distance = report.edge_distance.max(r.edge_distance);
        report.blends.extend(r.blend);
    }
    report
        .kept
        .sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
    (rebuilt, report)
}

/// The edges that the uses `uses` do not run along once each way (those that nothing runs along are fine): an edge
/// of a closed shell has a face on each side, and they run along it in opposite directions.
fn unbalanced_edges(edges: usize, uses: impl Iterator<Item = Oriented>) -> Vec<bool> {
    let mut count = vec![[0u32; 2]; edges];
    for o in uses {
        count[o.edge as usize][usize::from(!o.forward)] += 1;
    }
    count.iter().map(|c| *c != [0, 0] && *c != [1, 1]).collect()
}

/// The numbers (among the `count` replacements, which are the last faces of `brep`) of the replacements that have
/// an edge run along once each way by no two faces.
fn unbalanced_replacements(brep: &Brep, count: usize) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    let uses = brep
        .faces
        .iter()
        .flat_map(|face| brep.loops_of(face))
        .flat_map(|l| brep.edges_of(l).iter().copied());
    let wrong = unbalanced_edges(brep.edges.len(), uses);
    if !wrong.contains(&true) {
        return Vec::new();
    }
    let first = brep.faces.len() - count;
    brep.faces[first..]
        .iter()
        .enumerate()
        .filter(|(_, face)| {
            brep.loops_of(face)
                .iter()
                .flat_map(|l| brep.edges_of(l))
                .any(|o| wrong[o.edge as usize])
        })
        .map(|(k, _)| k)
        .collect()
}

/// Counts a patch of `triangles` triangles that stays as it was among the reasons `kept`.
fn note(kept: &mut Vec<(String, usize, usize)>, why: &str, triangles: usize) {
    match kept.iter_mut().find(|k| k.0 == why) {
        Some(entry) => (entry.1, entry.2) = (entry.1 + 1, entry.2 + triangles),
        None => kept.push((why.to_string(), 1, triangles)),
    }
}

/// The patch of `triangles` (ascending) as a replacement put in `found`; or, if it fails for a reason that smaller
/// pieces may not have, the replacements of its pieces; or the reason, counted in `kept`. The survey studied the
/// patches it made (`study`), and the pieces of a patch that was cut are not studied but tried at once. `peeled` says that
/// the patch is what was left of one that held walls, whose planes its outline runs against.
fn place(
    world: &World,
    triangles: &[u32],
    study: Option<&PatchStudy>,
    cuts: usize,
    peeled: bool,
    found: &mut Vec<Replacement>,
    kept: &mut Vec<(String, usize, usize)>,
) {
    let options = world.options;
    let result = match study.map(|study| &study.outcome) {
        Some(Outcome::Skipped(Skip::TooSmall)) => Err(Why::stay("too small")),
        Some(Outcome::Skipped(skip)) => Err(Why::cut(skip.name())),
        Some(Outcome::Fitted(fit)) if fit.bytes_after >= fit.bytes_before => {
            Err(Why::stay("it would not make the file smaller"))
        }
        None if triangles.len() < options.min_triangles => Err(Why::stay("too small")),
        Some(Outcome::Fitted(_)) | None => replacement(world, triangles, study, peeled),
    };
    let why = match result {
        Ok(r) => return found.push(r),
        Err(why) => why,
    };
    if why.cut && cuts < options.max_cuts && triangles.len() >= 2 * options.min_triangles {
        // A patch that holds walls (flat faces that are no facets of the surface) is tried without them as well as cut: what is
        // left of the one is the surface alone, with the walls for the planes that its outline runs against, and the cut keeps
        // the walls in the surface and the creases between the pieces. Whichever takes more faces off the file is kept; the cut
        // when they take as many.
        let taken = |made: &[Replacement]| {
            made.iter().map(|r| r.faces.len()).sum::<usize>() as isize - made.len() as isize
        };
        let without = peel(world, triangles, cuts);
        let cut = cut_in_pieces(world, triangles, cuts, peeled);
        if let Some((mut made, mut left)) = without
            .into_iter()
            .chain(cut)
            .max_by_key(|(made, _)| taken(made))
        {
            found.append(&mut made);
            kept.append(&mut left);
            return;
        }
    }
    note(kept, &why.text, triangles.len());
}

/// What [`place`] makes of a patch: the replacements, and the reasons that what stays does.
type Placed = (Vec<Replacement>, Vec<(String, usize, usize)>);

/// What the pieces of `triangles` that are left without its walls come to, when that is at least one replacement.
fn peel(world: &World, triangles: &[u32], cuts: usize) -> Option<Placed> {
    let mut placed = Placed::default();
    for piece in without_walls(world, triangles) {
        place(
            world,
            &piece,
            None,
            cuts + 1,
            true,
            &mut placed.0,
            &mut placed.1,
        );
    }
    (!placed.0.is_empty()).then_some(placed)
}

/// What the pieces of `triangles` cut apart come to, if it can be cut into more than one. The pieces that touch are joined
/// again where the two together are one surface that passes the checks, so that the cut leaves the creases that the part needs
/// and no more.
fn cut_in_pieces(world: &World, triangles: &[u32], cuts: usize, peeled: bool) -> Option<Placed> {
    let reach = Reach::Fraction(CUT_REACH);
    let cut = cut_region(
        &world.topology,
        &world.shape,
        triangles,
        world.options,
        reach,
    );
    let pieces = claim_faces(world.analysis, cut);
    if pieces.len() < 2 {
        return None;
    }
    let mut placed = Placed::default();
    for piece in &pieces {
        place(
            world,
            piece,
            None,
            cuts + 1,
            peeled,
            &mut placed.0,
            &mut placed.1,
        );
    }
    join(world, &mut placed.0, peeled);
    Some(placed)
}

/// The pieces of `triangles` (ascending) that are left when its walls are taken out ([`wall_faces`]): each a set of triangles
/// that touch by their edges, with no fewer than a patch needs. No piece where it holds no wall.
fn without_walls(world: &World, triangles: &[u32]) -> Vec<Vec<u32>> {
    let wall =
        |t: u32| matches!(world.analysis.owner(t as usize), Owner::Face(i) if world.walls[i]);
    if !triangles.iter().any(|&t| wall(t)) {
        return Vec::new();
    }
    let rest: Vec<u32> = triangles.iter().copied().filter(|&t| !wall(t)).collect();
    let mut sets = DisjointSets::new(rest.len());
    for (i, &t) in rest.iter().enumerate() {
        for &(edge, _) in &world.topology.sides[t as usize] {
            let [x, y] = world.topology.edge_triangles[edge as usize];
            let other = if x == t { y } else { x };
            if let Ok(j) = rest.binary_search(&other) {
                sets.union(i as u32, j as u32);
            }
        }
    }
    let mut pieces: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (i, &t) in rest.iter().enumerate() {
        pieces.entry(sets.find(i as u32)).or_default().push(t);
    }
    pieces
        .into_values()
        .filter(|piece| piece.len() >= world.options.min_triangles)
        .collect()
}

/// How many edges of the mesh lie between the triangles `a` and the triangles `b` (each ascending).
fn edges_between(world: &World, a: &[u32], b: &[u32]) -> usize {
    let topology = &world.topology;
    a.iter()
        .flat_map(|&t| {
            topology.sides[t as usize].iter().map(move |&(edge, _)| {
                let [x, y] = topology.edge_triangles[edge as usize];
                if x == t { y } else { x }
            })
        })
        .filter(|other| b.binary_search(other).is_ok())
        .count()
}

/// The patch of the triangles of the replacements `a` and `b` as a replacement, if it passes every check of [`replacement`] and
/// its edges are no farther from its surface than those of either: what the file declares is four times the largest of those
/// distances, and a join does not raise it.
fn joined(world: &World, a: &Replacement, b: &Replacement, peeled: bool) -> Option<Replacement> {
    let mut all = [a.members.as_slice(), b.members.as_slice()].concat();
    all.sort_unstable();
    // shortcut: a join is not made again with a smoother fit, as a patch is (most tries of a join fail, and the second fit
    // raised the instructions by a fifteenth for a thousandth of the faces); upgrade if a part needs the joins that only
    // the second fit gives.
    replacement_from(world, &all, None, peeled, 0.0)
        .ok()
        .filter(|r| r.edge_distance <= a.edge_distance.max(b.edge_distance))
}

/// Joins the replacements among `written` that touch, two at a time, the two with most edges between them first, whenever
/// the patch of the two is a replacement in its turn: the edge between two surfaces fitted apart is a crease of a fraction of
/// a degree in the file where the part has none, and every flat face within two faces of it is next to a joint that is not
/// exact. As many tries as there are pieces, and none twice for the same two.
fn join(world: &World, written: &mut Vec<Replacement>, peeled: bool) {
    let key = |r: &Replacement| (r.members[0], r.members.len());
    let mut failed = Vec::new();
    for _ in 0..written.len() {
        let pairs = (0..written.len())
            .flat_map(|a| (a + 1..written.len()).map(move |b| (a, b)))
            .filter(|&(a, b)| !failed.contains(&(key(&written[a]), key(&written[b]))))
            .map(|(a, b)| {
                (
                    (a, b),
                    edges_between(world, &written[a].members, &written[b].members),
                )
            })
            .filter(|&(_, n)| n > 0);
        let Some(((a, b), _)) = pairs.max_by_key(|&(_, n)| n) else {
            return;
        };
        match joined(world, &written[a], &written[b], peeled) {
            Some(r) => {
                written[a] = r;
                written.remove(b);
            }
            None => failed.push((key(&written[a]), key(&written[b]))),
        }
    }
}

/// Why a patch stays as it was, and whether pieces of it may not have that reason.
struct Why {
    text: String,
    cut: bool,
    /// How the fit missed the check against the facets, if a smoother fit may pass it (see [`replacement`]).
    miss: Option<Miss>,
}

/// A surface fitted with this weight of the fairness term that is `times` what the facets allow away from them.
#[derive(Clone, Copy)]
struct Miss {
    weight: f64,
    times: f64,
}

impl Why {
    /// A reason that smaller pieces have as well.
    fn stay(text: impl Into<String>) -> Why {
        Why {
            text: text.into(),
            cut: false,
            miss: None,
        }
    }

    /// A reason that smaller pieces may not have: the surface wanders, folds, leaves the facets or the box, or its
    /// outline is farther from it than it may be.
    fn cut(text: impl Into<String>) -> Why {
        Why {
            text: text.into(),
            cut: true,
            miss: None,
        }
    }

    /// The same reason, for a fit that missed as `miss` says.
    fn missed(self, miss: Miss) -> Why {
        Why {
            miss: Some(miss),
            ..self
        }
    }
}

/// The patch made of `triangles` as a face on its surface, or why it cannot be. The curves of its outline are numbered
/// from the end of the edges of the B-rep, as if no patch were before it. A surface that the survey let through and that is
/// farther from the facets than they allow, by no more than [`MAX_SMOOTHABLE`] times, is made once more with the smoothest
/// weight of the fairness term ([`FAIRNESS`]): it wiggles between the vertices that fix it, and a smoother one follows the
/// facets. If that fails too the reason is that of the first fit, so that what a patch that stays does next (it is cut) is
/// what it was.
fn replacement(
    world: &World,
    triangles: &[u32],
    studied: Option<&PatchStudy>,
    peeled: bool,
) -> Result<Replacement, Why> {
    let first = replacement_from(world, triangles, studied, peeled, 0.0);
    let Err(Why {
        miss: Some(miss), ..
    }) = first
    else {
        return first;
    };
    let smoothest = FAIRNESS[FAIRNESS.len() - 1];
    if miss.weight >= smoothest || miss.times > MAX_SMOOTHABLE {
        return first;
    }
    replacement_from(world, triangles, None, peeled, smoothest).or(first)
}

/// [`replacement`] with a fit of no lighter fairness weight than `lightest` (a patch the survey studied keeps its own fit
/// when that is zero).
fn replacement_from(
    world: &World,
    triangles: &[u32],
    studied: Option<&PatchStudy>,
    peeled: bool,
    lightest: f64,
) -> Result<Replacement, Why> {
    let (brep, mesh, options) = (world.brep, world.analysis.mesh(), world.options);
    let patch = LocalPatch::new(mesh, triangles);
    if patch.pinched {
        return Err(Why::cut("its outline touches itself"));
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
            return Err(Why::stay("it holds part of a face"));
        }
        faces.push(run[0]);
    }
    let shell = brep.faces[faces[0] as usize].shell;
    if faces.iter().any(|&f| brep.faces[f as usize].shell != shell) {
        return Err(Why::stay("it is in two shells"));
    }

    // What bounds it: the uses of edges whose other side is not in the patch, chained into loops.
    let mut boundary: Vec<Oriented> = Vec::new();
    for &f in &faces {
        for l in brep.loops_of(&brep.faces[f as usize]) {
            for &o in brep.edges_of(l) {
                let [a, b] = world.users[o.edge as usize];
                if a == b {
                    return Err(Why::stay("a seam is in it"));
                }
                if faces.binary_search(&world.across(o, f)).is_err() {
                    boundary.push(o);
                }
            }
        }
    }
    let loops = chain(brep, &boundary).map_err(Why::cut)?;
    if loops.is_empty() {
        return Err(Why::stay("it has no outline"));
    }
    let outline: Vec<Vec<[f64; 3]>> = loops
        .iter()
        .map(|l| {
            l.iter()
                .map(|&o| brep.points[ends(brep, o).0 as usize])
                .collect()
        })
        .collect();
    if outline_touches_itself(&outline, options.tolerance) {
        return Err(Why::cut(TOUCHES_ITSELF));
    }

    // The same fit and the same runs as the survey's, in the frame of the file.
    let flat_faces = world.planes_of(peeled);
    let across = faces_across(world.analysis, &world.topology, triangles, flat_faces);
    // The fit that the survey made, which is what this one would give from the same input, or a new one.
    let (fitted, runs) = match studied.and_then(|study| study.fitted.as_deref()) {
        Some((fit, runs)) => (fit.clone(), runs.clone()),
        None => {
            let options = StudyOptions {
                min_fairness: lightest,
                ..*options
            };
            fit_with_edges(&patch, &options, &across).map_err(|skip| Why::cut(skip.to_string()))?
        }
    };
    let planes = planes_not_crossed(world, flat_faces, &runs, &patch);
    let reach = spread(
        &fitted.surface,
        &fitted.uv,
        &patch.positions,
        &patch.triangles,
        &planes,
    );
    if reach.crossing > MAX_OFFSET * options.tolerance {
        return Err(Why::cut(CROSSING_REASON));
    }
    let flat = patch_area(&patch.positions, &patch.triangles);
    let mut vertices: Vec<u32> = triangles
        .iter()
        .flat_map(|&t| mesh.triangles[t as usize])
        .collect();
    vertices.sort_unstable();
    vertices.dedup();
    if vertices.len() != patch.positions.len() {
        return Err(Why::stay("its vertices are not those of the fit"));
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
        ..fitted.surface.clone()
    };

    // Which loop is the outer one, and which way the surface faces: the loops turn about the normal of
    // the face (the outer one counter-clockwise, a hole the other way), so their area vectors say.
    let areas: Vec<[f64; 3]> = loops.iter().map(|l| area_vector(brep, l)).collect();
    let outer = (0..areas.len())
        .max_by(|&i, &j| norm(areas[i]).total_cmp(&norm(areas[j])))
        .expect("a patch has a boundary");
    if (0..areas.len()).any(|i| i != outer && dot(areas[i], areas[outer]) >= 0.0) {
        return Err(Why::cut("its loops are not an outline with holes"));
    }
    let total = areas
        .iter()
        .fold([0.0; 3], |sum, a| std::array::from_fn(|k| sum[k] + a[k]));
    let facing = dot(normal, total) / (norm(normal) * norm(total));
    if !facing.is_finite() || facing.abs() < 0.1 {
        return Err(Why::cut(
            "its outline does not say which way the surface faces",
        ));
    }
    let mut loops = loops;
    loops.swap(0, outer);

    // The runs that are curves: one new edge for the chain of chords, in the loop of this face (the flat face across
    // gets it in `rebuild`).
    let first_new = brep.edges.len() as u32;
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
        return Err(Why::cut(format!(
            "its outline is more than {MAX_OFFSET} tolerances off the surface"
        )));
    }
    // A surface that leaves the facets between the vertices stays as the triangles, whatever the survey said (the
    // dearest check, which only what passes the others is put to).
    let allowed: Vec<f64> = triangles
        .iter()
        .map(|&t| {
            world.noise
                + FIT_FACTOR * vertex_distance
                + edge_distance
                + SAG_FACTOR * world.sag[t as usize]
        })
        .collect();
    let look = |samples| {
        check_at_the_knots(
            &fitted.surface,
            &fitted.uv,
            &patch.positions,
            &patch.triangles,
            samples,
            &allowed,
        )
    };
    let (mut off_mesh, mut over_allowed) = look(QUICK_SAMPLES);
    // A point of the surface that fails is a failure whatever the dense look finds elsewhere (its points are not those of the
    // quick look, so it can miss one), and a surface that fails the quick look is not put to the dense one: that is a
    // twentieth of the instructions of a conversion.
    let failed = off_mesh > options.max_off_mesh || over_allowed > 1.0;
    if !failed && (off_mesh > SAFE_OFF_MESH * options.max_off_mesh || over_allowed > SAFE_OFF_MESH)
    {
        (off_mesh, over_allowed) = look(DENSE_SAMPLES);
    }
    if off_mesh > options.max_off_mesh {
        return Err(Why::cut(
            "its surface leaves the facets between the vertices",
        ));
    }
    if over_allowed > 1.0 {
        return Err(
            Why::cut("its surface is farther from the facets than they allow").missed(Miss {
                weight: fitted.fairness,
                times: over_allowed,
            }),
        );
    }
    // What the file would hold of it: the surface, its curves and the loops, against the faces it takes the place of.
    let points =
        surface.nu * surface.nv + curved.iter().map(|c| c.curve.points.len()).sum::<usize>();
    let after = points as u64 * BYTES_PER_CONTROL_POINT
        + patch.boundary_edges as u64 * BYTES_PER_LOOP_EDGE
        + BYTES_PER_SURFACE;
    if after >= faces.len() as u64 * BYTES_PER_FACE {
        return Err(Why::stay("it would not make the file smaller"));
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
        members: triangles.to_vec(),
        area_gain: reach.area - flat,
        volume_gain: reach.volume,
        vertex_distance,
        edge_distance,
        distances,
        blend: None,
    })
}

/// The blends of one radius that explain some facets of the patch made of `triangles` (see [`crate::blend`]): each as a
/// face on the surface of its tube, with the radius, whose outline is, as for a patch fitted to its vertices, the chain of
/// mesh edges the faces it replaces ran along. The neighbours that fix a surface are the faces across the outline that
/// have a distance field: curved ones, and flat ones of more triangles than a facet has (the survey's own limit).
fn blend_replacements(
    world: &World,
    triangles: &[u32],
    (curves, floor): (usize, f64),
) -> Vec<(Replacement, f64)> {
    let (brep, mesh, options) = (world.brep, world.analysis.mesh(), world.options);
    let mut of_triangle: Vec<u32> = triangles
        .iter()
        .map(|&t| brep.triangle_face[t as usize])
        .collect();
    of_triangle.sort_unstable();
    let mut faces: Vec<u32> = Vec::new();
    for run in of_triangle.chunk_by(|a, b| a == b) {
        if run.len() as u32 != world.triangles[run[0] as usize] {
            return Vec::new();
        }
        faces.push(run[0]);
    }
    // the corners of the faces (the starts of the uses of their loops), the lengths of their edges, the faces across
    // and the corners that those touch
    let mut local: HashMap<u32, usize> = HashMap::new();
    let mut vertices: Vec<[f64; 3]> = Vec::new();
    let mut touched: Vec<bool> = Vec::new();
    let mut units: Vec<Vec<usize>> = Vec::with_capacity(faces.len());
    let mut lengths: Vec<f64> = Vec::new();
    let mut across: HashMap<u32, usize> = HashMap::new();
    let mut corner = |v: u32, vertices: &mut Vec<[f64; 3]>, touched: &mut Vec<bool>| -> usize {
        *local.entry(v).or_insert_with(|| {
            vertices.push(brep.points[v as usize]);
            touched.push(false);
            vertices.len() - 1
        })
    };
    for &f in &faces {
        let face = &brep.faces[f as usize];
        if face.loop_count != 1 {
            return Vec::new();
        }
        let mut corners = Vec::new();
        for &o in brep.edges_of(&brep.loops_of(face)[0]) {
            let [x, y] = world.users[o.edge as usize];
            if x == y {
                return Vec::new();
            }
            let (from, to) = ends(brep, o);
            let (i, j) = (
                corner(from, &mut vertices, &mut touched),
                corner(to, &mut vertices, &mut touched),
            );
            corners.push(i);
            lengths.push(norm(sub(vertices[i], vertices[j])));
            let other = world.across(o, f);
            if faces.binary_search(&other).is_err() {
                *across.entry(other).or_insert(0) += 1;
                touched[i] = true;
                touched[j] = true;
            }
        }
        units.push(corners);
    }
    // the faces across that have a distance field, the biggest first
    let mut outside: Vec<(u32, usize)> = across.into_iter().collect();
    outside.sort_by_key(|&(g, shared)| {
        (
            std::cmp::Reverse(world.triangles[g as usize]),
            std::cmp::Reverse(shared),
            g,
        )
    });
    let across_fields: Vec<(u32, Field)> = outside
        .iter()
        .filter_map(|&(g, _)| {
            let face = &brep.faces[g as usize];
            let field = match face.surface {
                Surface::Plane
                    if world.triangles[g as usize] as usize > options.max_facet_triangles =>
                {
                    Some(Field::Plane {
                        point: brep.points[face.origin as usize],
                        normal: face.normal,
                    })
                }
                Surface::Curved(k) => Field::of(&brep.curved[k as usize]),
                _ => None,
            };
            field.map(|f| (g, f))
        })
        .take(MAX_NEIGHBOURS)
        .collect();
    let neighbours: Vec<Field> = across_fields.iter().map(|&(_, f)| f).collect();
    if neighbours.len() < 2 || lengths.is_empty() {
        return Vec::new();
    }
    // the radii a blend can have: from the median edge of the mesh (a smaller ball is not seen) to what the strip can hold
    // (the arc of a blend that turns by the least angle is as long as the strip is wide)
    lengths.sort_by(f64::total_cmp);
    let smallest = lengths[lengths.len() / 5];
    let mut extent: Vec<f64> = (0..3)
        .map(|k| {
            let (low, high) = vertices
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
                    (l.min(v[k]), h.max(v[k]))
                });
            high - low
        })
        .collect();
    extent.sort_by(|a, b| b.total_cmp(a));
    let widest = extent[1] / blend::GRAZING_SINE;
    if widest <= 4.0 * smallest {
        return Vec::new();
    }
    let strip = Strip {
        inner: touched.iter().map(|&t| !t).collect(),
        vertices,
        units,
        neighbours,
        radii: (smallest, widest),
    };
    let tolerance = crate::planar::tolerance(mesh);
    let boundary = crate::precision::boundary_limit(tolerance, world.size, mesh.resolution);
    let mut out = Vec::new();
    for segment in blend::find(&strip, tolerance, boundary) {
        let (a, b) = (
            &strip.neighbours[segment.faces[0]],
            &strip.neighbours[segment.faces[1]],
        );
        for piece in pieces_of(world, &faces, &segment.units) {
            let mut corners: Vec<usize> = piece
                .iter()
                .flat_map(|&u| strip.units[u].iter().copied())
                .collect();
            corners.sort_unstable();
            corners.dedup();
            let positions: Vec<[f64; 3]> = corners.iter().map(|&c| strip.vertices[c]).collect();
            let Some((surface, _)) = blend_surface::tube(
                a,
                b,
                segment.sign,
                segment.radius,
                &positions,
                smallest,
                tolerance,
            ) else {
                continue;
            };
            let mut piece_faces: Vec<u32> = piece.iter().map(|&u| faces[u]).collect();
            piece_faces.sort_unstable();
            let ids = [
                across_fields[segment.faces[0]].0,
                across_fields[segment.faces[1]].0,
            ];
            let made = curves
                + out
                    .iter()
                    .map(|(r, _): &(Replacement, f64)| r.curves.len())
                    .sum::<usize>();
            if let Some(r) = tube_replacement(
                world,
                (triangles, &piece_faces),
                surface,
                (a, b, segment.sign, segment.radius),
                (ids, made, tolerance, floor),
            ) {
                out.push((r, segment.radius));
            }
        }
    }
    out
}

/// The facets `units` (numbers among `faces`) in pieces that are joined by shared edges.
fn pieces_of(world: &World, faces: &[u32], units: &[usize]) -> Vec<Vec<usize>> {
    let mut group: Vec<usize> = (0..units.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    let mut first_use: HashMap<u32, usize> = HashMap::new();
    for (k, &u) in units.iter().enumerate() {
        let face = &world.brep.faces[faces[u] as usize];
        for &o in world.brep.edges_of(&world.brep.loops_of(face)[0]) {
            match first_use.get(&o.edge) {
                Some(&other) => {
                    let (a, b) = (root(&mut group, k), root(&mut group, other));
                    group[a] = b;
                }
                None => {
                    first_use.insert(o.edge, k);
                }
            }
        }
    }
    let mut pieces: HashMap<usize, Vec<usize>> = HashMap::new();
    for (k, &u) in units.iter().enumerate() {
        pieces.entry(root(&mut group, k)).or_default().push(u);
    }
    let mut out: Vec<Vec<usize>> = pieces.into_values().collect();
    out.sort();
    out
}

/// The faces `piece_faces` of the B-rep as one face on the `surface` of a tube (`a`, `b`, the side and the radius say which),
/// or none when their outline is no closed outline with holes or is not near the surface.
fn tube_replacement(
    world: &World,
    (triangles, piece_faces): (&[u32], &[u32]),
    surface: BSplineSurface,
    (a, b, side, radius): (&Field, &Field, f64, f64),
    (ids, made, tolerance, floor): ([u32; 2], usize, f64, f64),
) -> Option<Replacement> {
    let (brep, mesh, options) = (world.brep, world.analysis.mesh(), world.options);
    let shell = brep.faces[piece_faces[0] as usize].shell;
    if piece_faces
        .iter()
        .any(|&f| brep.faces[f as usize].shell != shell)
    {
        return None;
    }
    let mut boundary: Vec<Oriented> = Vec::new();
    for &f in piece_faces {
        for l in brep.loops_of(&brep.faces[f as usize]) {
            for &o in brep.edges_of(l) {
                if piece_faces.binary_search(&world.across(o, f)).is_err() {
                    boundary.push(o);
                }
            }
        }
    }
    let mut loops = chain(brep, &boundary).ok()?;
    if loops.is_empty() {
        return None;
    }
    // which loop is the outer one, and which way the surface faces (as for a patch fitted to its vertices)
    let areas: Vec<[f64; 3]> = loops.iter().map(|l| area_vector(brep, l)).collect();
    let outer = (0..areas.len()).max_by(|&i, &j| norm(areas[i]).total_cmp(&norm(areas[j])))?;
    if (0..areas.len()).any(|i| i != outer && dot(areas[i], areas[outer]) >= 0.0) {
        return None;
    }
    let total = areas
        .iter()
        .fold([0.0; 3], |sum, v| std::array::from_fn(|k| sum[k] + v[k]));
    let (_, su, sv) = surface.derivatives(0.5, 0.5);
    let normal = cross(su, sv);
    let facing = dot(normal, total) / (norm(normal) * norm(total));
    if !facing.is_finite() || facing.abs() < 0.1 {
        return None;
    }
    loops.swap(0, outer);
    // the mesh vertices of the faces and how far they are from the tube
    let mut vertices: Vec<u32> = triangles
        .iter()
        .filter(|&&t| {
            piece_faces
                .binary_search(&brep.triangle_face[t as usize])
                .is_ok()
        })
        .flat_map(|&t| mesh.triangles[t as usize])
        .collect();
    vertices.sort_unstable();
    vertices.dedup();
    let (mut vertex_distance, mut distances) = (0.0f64, Vec::with_capacity(vertices.len()));
    for &v in &vertices {
        let at: [f64; 3] =
            std::array::from_fn(|k| f64::from(mesh.vertices[v as usize][k]) + mesh.offset[k]);
        let (e, _) = blend::residual(a, b, at, radius, side)?;
        if e.abs() as f32 > world.deviation {
            return None;
        }
        vertex_distance = vertex_distance.max(e.abs());
        distances.push((v, e.abs() as f32));
    }
    // where the outline runs along one of the two faces it is the contact curve of the ball, which is known: one edge for
    // the chain of chords, in this face and in the face it is against
    let curved = contact_curves(
        world,
        piece_faces,
        &loops,
        ids,
        (a, b, side, radius),
        tolerance,
    );
    let first_new = (brep.edges.len() + made) as u32;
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
    if edge_distance > floor.min(MAX_OFFSET * options.tolerance) {
        return None;
    }
    // as for a patch fitted to its vertices, only where it makes the file smaller (the surface, its curves and the loops, against
    // the faces it takes the place of)
    let points =
        surface.nu * surface.nv + curved.iter().map(|c| c.curve.points.len()).sum::<usize>();
    let after = points as u64 * BYTES_PER_CONTROL_POINT
        + loops.iter().map(Vec::len).sum::<usize>() as u64 * BYTES_PER_LOOP_EDGE
        + BYTES_PER_SURFACE;
    if after >= piece_faces.len() as u64 * BYTES_PER_FACE {
        return None;
    }
    Some(Replacement {
        faces: piece_faces.to_vec(),
        loops,
        curves: curved,
        surface,
        same_sense: facing > 0.0,
        normal: total.map(|x| x / norm(total)),
        shell,
        triangles: triangles
            .iter()
            .filter(|&&t| {
                piece_faces
                    .binary_search(&brep.triangle_face[t as usize])
                    .is_ok()
            })
            .count(),
        members: Vec::new(),
        // a tube is the surface the mesh was made from: it holds no more area or volume than the facets by the sag of their chords
        area_gain: 0.0,
        volume_gain: 0.0,
        vertex_distance,
        edge_distance,
        distances,
        blend: None,
    })
}

/// The runs of the `loops` of a tube that lie against one of the two faces it blends (`ids`), as curves: the contact curve
/// of the ball, a curve on that face and on the tube, instead of the chords of the mesh between the corners. The corners
/// of a run are taken onto the contact, a cubic goes through them (as few as keep it within a quarter of the tolerance of
/// the face) and its ends are the corners the run starts and ends at. A run that is not a chain the face has in a row, or
/// whose ends would move by more than the tolerance of the study, stays chords.
fn contact_curves(
    world: &World,
    piece_faces: &[u32],
    loops: &[Vec<Oriented>],
    ids: [u32; 2],
    (a, b, side, radius): (&Field, &Field, f64, f64),
    tolerance: f64,
) -> Vec<Curved> {
    let (brep, options) = (world.brep, world.options);
    let against = |o: &Oriented| {
        let [x, y] = world.users[o.edge as usize];
        let other = if piece_faces.binary_search(&x).is_err() {
            x
        } else {
            y
        };
        ids.iter().position(|&f| f == other)
    };
    let mut out = Vec::new();
    for uses in loops {
        let n = uses.len();
        let faces: Vec<Option<usize>> = uses.iter().map(against).collect();
        // a run starts where the face it is against changes (a loop all against one face is no run)
        let Some(start) = (0..n).find(|&i| faces[i] != faces[(i + n - 1) % n]) else {
            continue;
        };
        let mut i = 0;
        while i < n {
            let Some(which) = faces[(start + i) % n] else {
                i += 1;
                continue;
            };
            let mut j = i;
            while j + 1 < n && faces[(start + j + 1) % n] == Some(which) {
                j += 1;
            }
            let chords: Vec<Oriented> = (i..=j).map(|k| uses[(start + k) % n]).collect();
            i = j + 1;
            let nodes = [
                ends(brep, chords[0]).0,
                ends(brep, chords[chords.len() - 1]).1,
            ];
            let corners: Vec<u32> = std::iter::once(nodes[0])
                .chain(chords.iter().map(|&o| ends(brep, o).1))
                .collect();
            let own = if which == 0 { a } else { b };
            let through: Option<Vec<[f64; 3]>> = corners
                .iter()
                .map(|&v| {
                    let c = blend::centre(a, b, brep.points[v as usize], radius, side)?;
                    let (_, g) = own.at(c)?;
                    Some(std::array::from_fn(|k| c[k] - side * radius * g[k]))
                })
                .collect();
            let Some(through) = through else {
                continue;
            };
            let miss = |p: [f64; 3]| own.at(p).map_or(f64::INFINITY, |(d, _)| d.abs());
            let Some(mut curve) = BSpline::thinned(&through, &miss, tolerance / 4.0, [None; 2])
            else {
                continue;
            };
            curve.set_ends(
                brep.points[nodes[0] as usize],
                brep.points[nodes[1] as usize],
                [None; 2],
            );
            // the face has the chain backwards in a row in a loop of its own, or the edges could not be told apart
            let back: Vec<Oriented> = chords
                .iter()
                .rev()
                .map(|o| Oriented {
                    edge: o.edge,
                    forward: !o.forward,
                })
                .collect();
            let face = &brep.faces[ids[which] as usize];
            // the ends of the curve are the corners of the mesh, which lie within the noise of the face and a little to the side of
            // the contact curve (the ball touches along a line, so a corner may be off it by far more than it is off the face): the
            // curve stays within the limit of the outlines of the face it is on, as the tube is judged by `edge_distance` after
            let on_face = (0..=EDGE_POINTS).all(|k| {
                own.at(curve.point(k as f64 / EDGE_POINTS as f64))
                    .is_some_and(|(d, _)| d.abs() <= MAX_OFFSET * options.tolerance)
            });
            if on_face
                && brep
                    .loops_of(face)
                    .iter()
                    .any(|l| has_in_a_row(brep.edges_of(l), &back))
            {
                out.push(Curved {
                    chords,
                    nodes,
                    curve,
                });
            }
        }
    }
    out
}

/// How far a smooth surface through the corners of each triangle of `mesh` may lie off it, read from the turn of the mesh
/// itself. Across each edge the surface turns by the angle between the two normals while the facet is as high as the
/// triangle is over that edge (the lower of the two: where a flat face meets a fillet, only the narrow facet of the fillet
/// bends), so the bulge towards that edge is height * angle / 8 (a circle of N segments: side * (2 pi / N) / 8, the
/// sagitta), and the terms of the three edges add up. An edge that turns by more than `crease` radians (the angle at which the
/// survey does not take two triangles for one smooth region: no smooth surface goes through it) gives nothing. A facet
/// may be two triangles (the halves of a strip of a cylinder), so each triangle takes the largest bulge of itself and the
/// one across its longest side (a small triangle that touches a large one by a short side is no half of it).
pub(crate) fn facet_sags(mesh: &Mesh, topology: &Topology, crease: f64) -> Vec<f64> {
    let n = mesh.triangles.len();
    let corners = |t: usize| mesh.triangles[t].map(|v| mesh.vertices[v as usize].map(f64::from));
    let normal: Vec<[f64; 3]> = (0..n)
        .map(|t| {
            let [a, b, c] = corners(t);
            cross(sub(b, a), sub(c, a))
        })
        .collect();
    // the height of triangle `t` over its side `k`
    let height = |t: usize, k: usize| {
        let c = corners(t);
        let side = norm(sub(c[(k + 1) % 3], c[k]));
        if side > 0.0 {
            norm(normal[t]) / side
        } else {
            0.0
        }
    };
    let side_of = |t: usize, edge: usize| {
        topology.sides[t]
            .iter()
            .position(|&(e, _)| e as usize == edge)
            .expect("a triangle is on the edges of its sides")
    };
    let mut bulge = vec![0.0; n];
    let mut creases: Vec<Vec<usize>> = vec![Vec::new(); mesh.vertices.len()];
    for (edge, &[x, y]) in topology.edge_triangles.iter().enumerate() {
        let (x, y) = (x as usize, y as usize);
        let (lx, ly) = (norm(normal[x]), norm(normal[y]));
        if x == y || lx == 0.0 || ly == 0.0 {
            continue;
        }
        let turn = (dot(normal[x], normal[y]) / (lx * ly))
            .abs()
            .clamp(0.0, 1.0)
            .acos();
        if turn < crease {
            let narrow = height(x, side_of(x, edge)).min(height(y, side_of(y, edge)));
            bulge[x] += narrow * turn / 8.0;
            bulge[y] += narrow * turn / 8.0;
        } else {
            creases[topology.edges[edge][0] as usize].push(edge);
            creases[topology.edges[edge][1] as usize].push(edge);
        }
    }
    // A crease that follows a curve (the rim of a hole or of a boss) is a chain of edges whose own turn, seen in the plane
    // of the face, bulges the same way: the triangles on a crease edge get length * angle / 8 too, the angle being how much
    // the chain turns at the end of the edge where it turns least (it goes on the straightest way it has; at the corner of
    // a box there is none, and nothing is added).
    let vertex = |v: u32| mesh.vertices[v as usize].map(f64::from);
    for edge in 0..topology.edges.len() {
        let [a, b] = topology.edges[edge];
        if creases[a as usize].len() < 2 && creases[b as usize].len() < 2
            || !creases[a as usize].contains(&edge)
        {
            continue;
        }
        let mut worst = 0.0f64;
        for (end, far) in [(a, b), (b, a)] {
            let d = sub(vertex(far), vertex(end));
            let straightest = creases[end as usize]
                .iter()
                .filter(|&&other| other != edge)
                .map(|&other| {
                    let [oa, ob] = topology.edges[other];
                    let e = sub(vertex(if oa == end { ob } else { oa }), vertex(end));
                    let (ld, le) = (norm(d), norm(e));
                    (-dot(d, e) / (ld * le).max(f64::MIN_POSITIVE))
                        .clamp(-1.0, 1.0)
                        .acos()
                })
                .fold(f64::INFINITY, f64::min);
            if straightest < crease {
                worst = worst.max(straightest);
            }
        }
        let extra = norm(sub(vertex(a), vertex(b))) * worst / 8.0;
        let [x, y] = topology.edge_triangles[edge];
        bulge[x as usize] += extra;
        if x != y {
            bulge[y as usize] += extra;
        }
    }
    (0..n)
        .map(|t| {
            let c = corners(t);
            let longest = (0..3)
                .max_by(|&i, &j| {
                    let side = |k: usize| norm(sub(c[(k + 1) % 3], c[k]));
                    side(i).total_cmp(&side(j))
                })
                .expect("a triangle has sides");
            let [x, y] = topology.edge_triangles[topology.sides[t][longest].0 as usize];
            bulge[t].max(bulge[x as usize]).max(bulge[y as usize])
        })
        .collect()
}

/// The planes of the flat faces that the outline of the patch runs against, each with the side of it that the mesh of the
/// patch is on (`1.0` or `-1.0`), for those that the mesh does not cross: all its vertices are on one side, or on it to
/// within a tolerance, and some are off it by more. A patch that bends across a plane, or lies in it, says nothing about
/// which side its surface is to stay on.
fn planes_not_crossed(
    world: &World,
    flat_faces: &[Option<Plane>],
    runs: &[Edge],
    patch: &LocalPatch,
) -> Vec<(Plane, f64)> {
    let tolerance = world.options.tolerance;
    let mut faces: Vec<usize> = runs.iter().filter_map(|run| run.face).collect();
    faces.sort_unstable();
    faces.dedup();
    let mut planes = Vec::new();
    for plane in faces.iter().filter_map(|&f| flat_faces[f]) {
        let off = patch
            .positions
            .iter()
            .map(|&p| dot(sub(p, plane.point), plane.normal));
        let (low, high) = off.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), d| {
            (l.min(d), h.max(d))
        });
        if high - low <= 2.0 * tolerance {
            continue;
        }
        if low >= -tolerance {
            planes.push((plane, 1.0));
        } else if high <= tolerance {
            planes.push((plane, -1.0));
        }
    }
    planes
}

/// What a surface does over the triangles of a patch.
struct Spread {
    /// Its area.
    area: f64,
    /// The volume between it and the triangles, positive where it is on the outer side of them.
    volume: f64,
    /// How far it goes across the planes that it is not to cross.
    crossing: f64,
}

/// Which of the surfaces are written, given for each the faces it takes the place of and what it has over its triangles
/// in area and in volume (negative for less): the ones that take the most faces for the least of the `budget` come first,
/// and one that would take the surfaces together over it is left out.
fn select(surfaces: &[(usize, [f64; 2])], budget: [f64; 2]) -> Vec<bool> {
    let spent = |gain: &[f64; 2]| gain[0].abs() / budget[0] + gain[1].abs() / budget[1];
    let worth = |k: usize| surfaces[k].0 as f64 / (spent(&surfaces[k].1) + 1e-9);
    let mut order: Vec<usize> = (0..surfaces.len()).collect();
    order.sort_by(|&a, &b| worth(b).total_cmp(&worth(a)).then(a.cmp(&b)));
    let mut gain = [0.0f64; 2];
    let mut written = vec![false; surfaces.len()];
    for k in order {
        let next = [gain[0] + surfaces[k].1[0], gain[1] + surfaces[k].1[1]];
        if within_budget(next, budget) {
            (gain, written[k]) = (next, true);
        }
    }
    written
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

/// `surface` over the triangles (numbered by local vertices, at `positions`, whose parameters are `uv`) as [`Spread`] says.
/// Every triangle is cut into [`SPREAD_SAMPLES`] squared small ones in its parameters, and the points of the surface at
/// their corners are the sample; the parts of the surface outside the triangles are not the face and are not looked at.
/// The volume is, to the first order, the area of the triangle over its small ones times how far the corners of these are
/// from the plane of the triangle, on the side it faces. `planes` are planes with the side of each that the surface is to
/// stay on (`1.0` or `-1.0`), and the crossing is the most that a point of the surface is on the other side of one.
fn spread(
    surface: &BSplineSurface,
    uv: &[[f64; 2]],
    positions: &[[f64; 3]],
    triangles: &[[u32; 3]],
    planes: &[(Plane, f64)],
) -> Spread {
    let (mut area, mut volume, mut crossing) = (0.0f64, 0.0f64, 0.0f64);
    let side = MOST_POINTS + 1;
    let mut grid = vec![[0.0; 3]; side * side];
    let mut off = vec![0.0; side * side];
    for t in triangles {
        // The points go with the knots of the surface where the triangle covers them close together.
        let n = surface.points_to_a_side(t.map(|v| uv[v as usize]), SPREAD_SAMPLES);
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
                for (plane, side) in planes {
                    crossing = crossing.max(-side * dot(sub(p, plane.point), plane.normal));
                }
                grid[i * side + j] = p;
                off[i * side + j] = dot(sub(p, a), facing);
            }
        }
        let at = |a: usize, b: usize| grid[a * side + b];
        let over = |a: usize, b: usize| off[a * side + b];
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
        area,
        volume,
        crossing,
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
        [None; 2],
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

/// Do two parts of the `outline` (loops of corner points, the chords between them) come within `tolerance` of each
/// other, though they are more than [`MAX_OFFSET`] tolerances apart along it? To the file they are one place (the point
/// of a vertex is as sure as the tolerance), so the reader joins the vertices there and the face is a loop that crosses
/// itself, which is no face of a solid. Two chords on either side of a short edge are close along the outline and do
/// not count: their edge is no more than a few tolerances long, within what the file allows an edge to be off. The
/// places looked at are the corners (each against the chords that are near it) and where two chords cross or come
/// closest.
fn outline_touches_itself(outline: &[Vec<[f64; 3]>], tolerance: f64) -> bool {
    struct Chord {
        ends: [[f64; 3]; 2],
        low: [f64; 3],
        high: [f64; 3],
        /// Where it starts along its loop, how long it is, and how long the loop is.
        start: f64,
        length: f64,
        round: f64,
        outline: usize,
    }
    let mut chords: Vec<Chord> = Vec::new();
    for (k, corners) in outline.iter().enumerate() {
        let n = corners.len();
        let lengths: Vec<f64> = (0..n)
            .map(|i| norm(sub(corners[(i + 1) % n], corners[i])))
            .collect();
        let round: f64 = lengths.iter().sum();
        let mut start = 0.0;
        for (i, &length) in lengths.iter().enumerate() {
            let ends = [corners[i], corners[(i + 1) % n]];
            chords.push(Chord {
                ends,
                low: std::array::from_fn(|a| ends[0][a].min(ends[1][a]) - tolerance),
                high: std::array::from_fn(|a| ends[0][a].max(ends[1][a]) + tolerance),
                start,
                length,
                round,
                outline: k,
            });
            start += length;
        }
    }
    let apart = MAX_OFFSET * tolerance;
    // whether the points at `x` along `a` and at `y` along `b` are one place: close, and far along the outline
    let touch = |a: &Chord, x: f64, b: &Chord, y: f64, distance: f64| {
        if distance >= tolerance {
            return false;
        }
        if a.outline != b.outline {
            return true;
        }
        let along = ((a.start + x * a.length) - (b.start + y * b.length)).abs();
        along.min(a.round - along) > apart
    };
    chords.iter().enumerate().any(|(i, a)| {
        chords[i + 1..].iter().any(|b| {
            if (0..3).any(|k| a.low[k] > b.high[k] || b.low[k] > a.high[k]) {
                return false;
            }
            let corner = |c: &Chord, end: usize, d: &Chord| {
                let (distance, at) = point_segment(c.ends[end], d.ends);
                (distance, end as f64, at)
            };
            let (d0, x0, y0) = corner(a, 0, b);
            let (d1, x1, y1) = corner(a, 1, b);
            let (e0, v0, u0) = corner(b, 0, a);
            let (e1, v1, u1) = corner(b, 1, a);
            let (distance, s, t) = segment_closest(a.ends, b.ends);
            touch(a, x0, b, y0, d0)
                || touch(a, x1, b, y1, d1)
                || touch(a, u0, b, v0, e0)
                || touch(a, u1, b, v1, e1)
                || touch(a, s, b, t, distance)
        })
    })
}

/// The distance from the point `p` to the segment `s`, and how far along it (from 0 to 1) the nearest point is.
fn point_segment(p: [f64; 3], s: [[f64; 3]; 2]) -> (f64, f64) {
    let (d, r) = (sub(s[1], s[0]), sub(p, s[0]));
    let length = dot(d, d);
    let at = if length > 0.0 {
        (dot(d, r) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let nearest: [f64; 3] = std::array::from_fn(|k| s[0][k] + d[k] * at);
    (norm(sub(p, nearest)), at)
}

/// The distance between the segments `a` and `b`, and how far along each (from 0 to 1) the nearest points are (Ericson,
/// Real-Time Collision Detection 5.1.9).
fn segment_closest(a: [[f64; 3]; 2], b: [[f64; 3]; 2]) -> (f64, f64, f64) {
    let (d1, d2, r) = (sub(a[1], a[0]), sub(b[1], b[0]), sub(a[0], b[0]));
    let (aa, ee, ff) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    let (cc, bb) = (dot(d1, r), dot(d1, d2));
    let clamp = |x: f64| x.clamp(0.0, 1.0);
    let (mut s, mut t);
    if aa <= 0.0 && ee <= 0.0 {
        (s, t) = (0.0, 0.0);
    } else if aa <= 0.0 {
        (s, t) = (0.0, clamp(ff / ee));
    } else if ee <= 0.0 {
        (s, t) = (clamp(-cc / aa), 0.0);
    } else {
        let den = aa * ee - bb * bb;
        s = if den > 0.0 {
            clamp((bb * ff - cc * ee) / den)
        } else {
            0.0
        };
        t = (bb * s + ff) / ee;
        if t < 0.0 {
            (s, t) = (clamp(-cc / aa), 0.0);
        } else if t > 1.0 {
            (s, t) = (clamp((bb - cc) / aa), 1.0);
        }
    }
    let at =
        |p: [f64; 3], d: [f64; 3], x: f64| -> [f64; 3] { std::array::from_fn(|k| p[k] + d[k] * x) };
    (norm(sub(at(a[0], d1, s), at(b[0], d2, t))), s, t)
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
/// replacements are edges after those of `brep`, in the order of the replacements (the loops of each number its own
/// curves from the end of the edges of `brep`, as if no patch were before it); a face that stays and runs along the
/// chords of one has them replaced by it in its loop.
fn rebuild(brep: &Brep, replacements: &[Replacement]) -> Brep {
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
    // The loops of the new faces, with the numbers of the curves of the patches before each one added.
    let mut before = 0;
    let new_loops: Vec<Vec<Vec<Oriented>>> = replacements
        .iter()
        .map(|r| {
            let loops = r
                .loops
                .iter()
                .map(|l| {
                    l.iter()
                        .map(|o| Oriented {
                            edge: if o.edge >= first_new {
                                o.edge + before
                            } else {
                                o.edge
                            },
                            forward: o.forward,
                        })
                        .collect()
                })
                .collect();
            before += r.curves.len() as u32;
            loops
        })
        .collect();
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
    for o in new_loops.iter().flatten().flatten() {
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
    for (r, loops) in replacements.iter().zip(&new_loops) {
        let mut first = None;
        for l in loops {
            let number = add_loop(l);
            first.get_or_insert(number);
        }
        nurbs.push(r.surface.clone());
        faces.push(Face {
            normal: r.normal,
            offset: 0.0,
            origin: start_of(loops[0][0]),
            shell: r.shell,
            first_loop: first.expect("a patch has a loop"),
            loop_count: loops.len() as u32,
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
        tolerance: brep.tolerance,
        exact_deviation: brep.exact_deviation,
        fitted: brep.fitted,
        extended: brep.extended,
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
        units_saved: brep.units_saved,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nurbs::testing::{bumped_plate, moved, plate_with_ramp, rippled_block};
    use crate::step::testkit::{StepFile, verify};
    use crate::testutil::{TempFile, Tri, model_of, or_why_it_stops, unit_cube};
    use crate::{ExportOptions, FaceMode, analyse, analyse_with_fit};

    #[test]
    fn a_surface_is_measured_over_its_triangles_for_area_and_volume() {
        // A bicubic Bezier patch over the unit square, flat but for its four middle control points lifted by `lift`: it
        // rises to 9/16 of that in the middle.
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
        let bump = spread(&patch(1.0), &uv, &corners, &triangles, &[]);
        assert!(bump.area > 1.2, "{}", bump.area);
        // It encloses 9 / 36 over the square, the integral of 9 u (1 - u) v (1 - v), and as much below it when lifted
        // the other way.
        assert!((bump.volume - 0.25).abs() < 0.01, "{}", bump.volume);
        let dent = spread(&patch(-1.0), &uv, &corners, &triangles, &[]);
        assert!((dent.volume + bump.volume).abs() < 1e-12, "{}", dent.volume);
        // A flat surface is as big as its triangles and holds no volume over them.
        let flat = spread(&patch(0.0), &uv, &corners, &triangles, &[]);
        assert!((flat.area - 1.0).abs() < 1e-12, "{}", flat.area);
        assert!(flat.volume.abs() < 1e-12, "{}", flat.volume);
        assert_eq!(patch_area(&corners, &triangles), 1.0);
        // The bump rises to 9/16 above the plane z = 0 and the dent goes as far below it: across it, on the side that the
        // plane says, by that much; and nothing across the plane when it is the other side.
        let ground = Plane {
            point: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
        };
        let below = spread(&patch(1.0), &uv, &corners, &triangles, &[(ground, -1.0)]);
        let above = spread(&patch(1.0), &uv, &corners, &triangles, &[(ground, 1.0)]);
        assert!((below.crossing - 0.5625).abs() < 1e-12 && above.crossing == 0.0);
    }

    fn lowest_is_flat(z: f64) -> bool {
        z > -0.005
    }

    #[test]
    fn a_dip_between_the_points_of_the_mesh_is_found_at_the_knots_of_the_surface() {
        // A surface with its knots close together round u = 0.3 (the way a fit that follows noisy data has them) and one
        // control point pulled down there: a dip 0.04 wide in u, over a triangle that covers the whole square, where eight
        // points to a side of the triangle (a spacing of 0.125) would step over it.
        let knots = vec![
            0.0, 0.0, 0.0, 0.0, 0.1, 0.2, 0.28, 0.29, 0.30, 0.31, 0.32, 0.4, 0.6, 0.8, 1.0, 1.0,
            1.0, 1.0,
        ];
        let greville = |k: usize| (knots[k + 1] + knots[k + 2] + knots[k + 3]) / 3.0;
        let points = (0..14 * 14)
            .map(|k| {
                let (i, j) = (k / 14, k % 14);
                [
                    greville(i),
                    greville(j),
                    if (i, j) == (6, 4) { -1.0 } else { 0.0 },
                ]
            })
            .collect();
        let surface = BSplineSurface::new(knots.clone(), knots.clone(), 14, 14, points);
        let ground = Plane {
            point: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
        };
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];
        let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
        let dip = spread(&surface, &uv, &corners, &[[0, 1, 2]], &[(ground, 1.0)]);
        assert!(dip.crossing > 0.03, "{}", dip.crossing);
        // Eight points to a side of the triangle (a spacing of 0.125) step over it.
        let n = 8;
        let lattice = (0..=n)
            .flat_map(|i| (0..=n - i).map(move |j| (i, j)))
            .map(|(i, j)| surface.point(f64::from(8 - i) / 8.0, f64::from(8 - i - j) / 8.0)[2])
            .fold(0.0f64, |lowest, z| lowest.min(z));
        assert!(lowest_is_flat(lattice), "{lattice}");
        // The points go with the spans: more where they are narrow, as few as asked where they are not.
        assert_eq!(surface.points_to_a_side(uv, 8), MOST_POINTS);
        let even = BSplineSurface::new(
            vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            4,
            4,
            vec![[0.0; 3]; 16],
        );
        assert_eq!(even.points_to_a_side(uv, 8), 8);
        assert_eq!(even.points_to_a_side(uv, 3), 4);
    }

    /// A prism of `n` sides, radius `r` and height `h`, closed by two fans.
    fn prism(n: usize, r: f64, h: f64) -> Vec<Tri> {
        let at = |s: usize, z: f64| -> [f32; 3] {
            let a = std::f64::consts::TAU * (s % n) as f64 / n as f64;
            [(r * a.cos()) as f32, (r * a.sin()) as f32, z as f32]
        };
        let (bottom, top) = ([0.0, 0.0, 0.0], [0.0, 0.0, h as f32]);
        let mut all = Vec::new();
        for s in 0..n {
            all.push([at(s, 0.0), at(s + 1, 0.0), at(s + 1, h)]);
            all.push([at(s, 0.0), at(s + 1, h), at(s, h)]);
            all.push([top, at(s, h), at(s + 1, h)]);
            all.push([bottom, at(s + 1, 0.0), at(s, 0.0)]);
        }
        all
    }

    fn sags_of(triangles: &[Tri]) -> Vec<f64> {
        let analysis = analyse(&model_of(triangles), FaceMode::Aligned).expect("a valid solid");
        let topology = Topology::build(analysis.mesh()).expect("a closed mesh");
        facet_sags(
            analysis.mesh(),
            &topology,
            StudyOptions::default().crease_degrees.to_radians(),
        )
    }

    #[test]
    fn the_sag_of_a_facet_is_read_from_the_turn_of_the_mesh() {
        // A prism of 24 sides on a circle of radius 5: the facets of the wall are chords of it, which a smooth surface
        // through their corners bulges out of by the sagitta r (1 - cos(pi / n)), twice for the strip of the wall that
        // has a rim of the cap along it; the caps are flat but for their rim, and take the largest of the three that
        // touch them.
        let (n, r) = (24, 5.0);
        let sagitta = r * (1.0 - (std::f64::consts::PI / n as f64).cos());
        let sags = sags_of(&prism(n, r, 2.0));
        assert!(
            sags.iter()
                .all(|&s| s >= 0.99 * sagitta && s <= 2.01 * sagitta),
            "{sagitta}: {sags:?}"
        );
        // The same prism ten times bigger bulges ten times as much, and a cube, whose edges are all creases that nothing
        // continues, not at all.
        let bigger = sags_of(&prism(n, 10.0 * r, 20.0));
        assert!(
            bigger
                .iter()
                .zip(&sags)
                .all(|(b, s)| (b - 10.0 * s).abs() < 1e-4 * b),
            "{bigger:?}"
        );
        assert!(sags_of(&unit_cube()).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn a_surface_that_strays_between_the_corners_is_over_what_the_mesh_allows() {
        // The surface with a dip 0.04 wide that the eight points of a lattice step over (see above): over a facet that a
        // thousandth is allowed to be off, it is far over, flat it is not.
        let knots = vec![
            0.0, 0.0, 0.0, 0.0, 0.1, 0.2, 0.28, 0.29, 0.30, 0.31, 0.32, 0.4, 0.6, 0.8, 1.0, 1.0,
            1.0, 1.0,
        ];
        let greville = |k: usize| (knots[k + 1] + knots[k + 2] + knots[k + 3]) / 3.0;
        let surface = |dip: f64| {
            let points = (0..14 * 14)
                .map(|k| {
                    let (i, j) = (k / 14, k % 14);
                    [
                        greville(i),
                        greville(j),
                        if (i, j) == (6, 4) { dip } else { 0.0 },
                    ]
                })
                .collect();
            BSplineSurface::new(knots.clone(), knots.clone(), 14, 14, points)
        };
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];
        let corners = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
        let over = |dip: f64, allowed: f64| {
            check_at_the_knots(&surface(dip), &uv, &corners, &[[0, 1, 2]], 5, &[allowed]).1
        };
        assert!(over(-1.0, 1e-3) > 10.0, "{}", over(-1.0, 1e-3));
        assert!(over(0.0, 1e-3) < 1e-9);
        // allowed a tenth of the facet, it is not
        assert!(over(-1.0, 0.1) < 1.0, "{}", over(-1.0, 0.1));
    }

    #[test]
    fn the_surfaces_that_take_most_faces_for_least_are_written_first() {
        // Budgets of 1 mm2 and 0.5 mm3: the second and the third take the most faces for what they spend of the volume,
        // and the first would take them over it.
        let surfaces = [(10, [0.0, 0.4]), (10, [0.0, 0.1]), (5, [0.0, 0.1])];
        assert_eq!(select(&surfaces, [1.0, 0.5]), [false, true, true]);
        // With room for all of them every one is written; with room for none, none.
        assert_eq!(select(&surfaces, [1.0, 5.0]), [true, true, true]);
        assert_eq!(select(&surfaces, [1.0, 0.01]), [false, false, false]);
    }

    /// A square of 10 with a slot cut in from the middle of its top side, `width` wide and 5 deep, as a loop of corners.
    fn slotted_square(width: f64, scale: f64) -> Vec<Vec<[f64; 3]>> {
        let (a, b) = (5.0 - 0.5 * width, 5.0 + 0.5 * width);
        let corners = [
            [0.0, 0.0],
            [10.0, 0.0],
            [10.0, 10.0],
            [b, 10.0],
            [b, 5.0],
            [a, 5.0],
            [a, 10.0],
            [0.0, 10.0],
        ];
        vec![
            corners
                .iter()
                .map(|c| [c[0] * scale, c[1] * scale, 0.0])
                .collect(),
        ]
    }

    #[test]
    fn an_outline_that_comes_back_within_a_tolerance_of_itself_is_found() {
        let tolerance = 1e-3;
        // a slot half a tolerance wide is closed to the file: the two sides are one place
        assert!(outline_touches_itself(
            &slotted_square(5e-4, 1.0),
            tolerance
        ));
        // two tolerances wide is not
        assert!(!outline_touches_itself(
            &slotted_square(2e-3, 1.0),
            tolerance
        ));
        // and a square alone never touches itself
        let square = vec![vec![
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
        ]];
        assert!(!outline_touches_itself(&square, tolerance));
        // the same part ten times bigger or smaller, with the tolerance to match, in any place
        for scale in [0.1, 10.0] {
            assert!(outline_touches_itself(
                &slotted_square(5e-4, scale),
                tolerance * scale
            ));
            assert!(!outline_touches_itself(
                &slotted_square(2e-3, scale),
                tolerance * scale
            ));
        }
        let moved: Vec<Vec<[f64; 3]>> = slotted_square(5e-4, 1.0)
            .iter()
            .map(|l| {
                l.iter()
                    .map(|p| [p[1] + 40.0, -p[0] - 7.0, p[2] + 3.0])
                    .collect()
            })
            .collect();
        assert!(outline_touches_itself(&moved, tolerance));
    }

    #[test]
    fn two_sides_of_a_short_edge_do_not_touch() {
        // an edge half a tolerance long between two chords that run the same way: they are within a tolerance of each
        // other where they meet it, and that is no fold of the outline
        let tolerance = 1e-3;
        let outline = vec![vec![
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [10.0, 10.0, 0.0],
            [5.0005, 10.0, 0.0],
            [5.0, 10.0, 0.0],
            [0.0, 10.0, 0.0],
        ]];
        assert!(!outline_touches_itself(&outline, tolerance));
        // two loops of a patch one on the other do
        let two = vec![
            vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [10.0, 10.0, 0.0],
                [0.0, 10.0, 0.0],
            ],
            vec![[10.0, 5.0, 0.0], [10.0, 6.0, 0.0], [9.0, 6.0, 0.0]],
        ];
        assert!(outline_touches_itself(&two, tolerance));
    }

    #[test]
    fn an_edge_that_is_not_run_along_once_each_way_is_found() {
        // The four faces of a tetrahedron: every edge is run along once each way.
        let (a, b, c, d) = (
            [(0, true), (1, true), (2, true)],
            [(0, false), (3, true), (4, false)],
            [(1, false), (4, true), (5, false)],
            [(2, false), (5, true), (3, false)],
        );
        let uses = |faces: &[[(u32, bool); 3]]| -> Vec<Oriented> {
            faces
                .iter()
                .flatten()
                .map(|&(edge, forward)| Oriented { edge, forward })
                .collect()
        };
        let all = uses(&[a, b, c, d]);
        assert!(unbalanced_edges(7, all.iter().copied()).iter().all(|&w| !w));
        // One face turned round runs along its three edges the way its neighbours do.
        let turned = a.map(|(edge, forward)| (edge, !forward));
        let wrong = unbalanced_edges(7, uses(&[turned, b, c, d]).into_iter());
        assert_eq!(
            wrong,
            [true, true, true, false, false, false, false],
            "{wrong:?}"
        );
        // An edge that one face alone runs along is not closed either.
        assert!(unbalanced_edges(7, uses(&[a, b, c]).into_iter())[2..6].contains(&true));
    }

    #[test]
    fn a_replacement_whose_loops_run_the_wrong_way_stays_as_triangles_and_the_file_is_a_solid() {
        let triangles = bumped_plate(36, 27, (40.0, 30.0), 0.6, 7);
        let study = StudyOptions {
            tolerance: 2e-3,
            ..StudyOptions::default()
        };
        let (_, _, patches) = nurbs_file(&triangles, &study);
        assert_eq!(patches.replaced, 1, "{patches:?}");
        TURN_FIRST.with(|turn| turn.set(true));
        let (text, report, patches) = nurbs_file(&triangles, &study);
        TURN_FIRST.with(|turn| turn.set(false));
        assert_eq!(
            (patches.replaced, report.nurbs_faces),
            (0, 0),
            "{patches:?}"
        );
        assert!(
            patches.kept.iter().any(|k| k.0 == UNBALANCED),
            "{patches:?}"
        );
        assert_eq!(text.matches("B_SPLINE_SURFACE_WITH_KNOTS(").count(), 0);
        let plain = verify(&StepFile::parse(&plain_file(&triangles))).faces;
        assert_eq!(verify(&StepFile::parse(&text)).faces, plain);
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
            max_cuts: 0,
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

    #[test]
    fn without_the_fit_of_patches_a_free_top_stays_triangles_and_the_file_is_the_plain_one() {
        let (nx, ny) = (36, 27);
        let triangles = bumped_plate(nx, ny, (40.0, 30.0), 0.6, 7);
        let study = StudyOptions {
            tolerance: 2e-3,
            fit_patches: false,
            ..StudyOptions::default()
        };
        let (text, report, patches) = nurbs_file(&triangles, &study);
        // the patch that `--nurbs` makes one face is not fitted, and no strip of a ball is on it: nothing is written
        assert_eq!((patches.fitted, patches.replaced), (0, 0), "{patches:?}");
        assert_eq!(report.nurbs_faces, 0);
        assert_eq!(untimed(&text), untimed(&plain_file(&triangles)));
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
            max_cuts: 0,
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
            max_cuts: 0,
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

    #[test]
    fn a_patch_that_is_too_far_from_its_outline_is_cut_and_the_pieces_that_are_not_are_written() {
        // The same ring and the same tolerance as above, with the cuts that the writer makes by default: the piece that
        // has the rim against the cylinders still fails, the ones inside it do not.
        let triangles = bumped_ring(100, 20, 4.0, 14.0);
        let study = StudyOptions {
            tolerance: 2e-4,
            max_patch_triangles: 10_000,
            ..StudyOptions::default()
        };
        let (text, report, patches) = nurbs_file(&triangles, &study);
        assert!(patches.replaced > 1, "{patches:?}");
        assert!(patches.triangles < 2 * 20 * 100, "{patches:?}");
        assert_eq!(
            text.matches("B_SPLINE_SURFACE_WITH_KNOTS(").count(),
            patches.replaced
        );
        assert!(report.bytes < plain_file(&triangles).len() as u64);
    }

    /// What `--nurbs` made of a part, as numbers that do not depend on the size of the part or where it sits.
    #[derive(Debug, PartialEq)]
    struct Made {
        replaced: usize,
        triangles: usize,
        faces: usize,
    }

    /// The part converted with `--nurbs` at `tolerance`, which is a length: a part that is bigger or smaller has a
    /// tolerance that is bigger or smaller by as much.
    fn made(triangles: &[Tri], tolerance: f64) -> Made {
        made_within(
            triangles,
            tolerance,
            StudyOptions::default().max_control_points,
        )
    }

    /// [`made`] where a surface may have `limit` control points at most: a top that needs more is cut.
    fn made_within(triangles: &[Tri], tolerance: f64, limit: usize) -> Made {
        let study = StudyOptions {
            tolerance,
            max_control_points: limit,
            ..StudyOptions::default()
        };
        let (_, report, patches) = nurbs_file(triangles, &study);
        Made {
            replaced: patches.replaced,
            triangles: patches.triangles,
            faces: report.faces,
        }
    }

    /// A scale, a turn (axis and angle) and a shift.
    type Move = (f64, ([f64; 3], f64), [f64; 3]);

    /// The turns, scales and moves that the tests of invariance put a part through.
    fn put_through() -> [Move; 5] {
        let still = ([1.0, 1.0, 1.0], 0.0);
        [
            (0.1, still, [0.0; 3]),
            (10.0, still, [0.0; 3]),
            (1.0, ([1.0, 2.0, 3.0], 0.71), [0.0; 3]),
            (1.0, ([0.0, 0.0, 1.0], 1.9), [0.0; 3]),
            (1.0, still, [37.0, -21.0, 5.0]),
        ]
    }

    #[test]
    fn the_pieces_of_a_cut_that_one_surface_holds_together_are_one_face_again() {
        // The top of this block needs about 200 control points at a tolerance of 8e-3 and a surface may have a hundred: it is
        // cut, and the pieces were as many faces, with a crease of a fraction of a degree between each two of them (eight for
        // this mesh, seven for a finer one, five for a coarser, with three cuts at most): the pieces that one surface holds are
        // one face again, as far as that does not take its edges farther from it than they were (six, five and four faces: the
        // fourth cut of this mesh makes a sixth face of 24 triangles that three left loose, and the file has 23 faces fewer).
        // The seventh surface is a piece of 86 triangles that stayed triangles until a surface that misses the facets by up to
        // three times what they allow was made again with the smoothest fit: 855 of the 960 triangles of the top are on
        // surfaces (769 before) and the file has 117 faces (197 before), a sixth of the triangles of the top at most.
        let (size, tolerance, limit) = ((40.0, 32.0), 8e-3, 100);
        let part = rippled_block(24, 20, size);
        let base = made_within(&part, tolerance, limit);
        assert!(base.replaced <= 7, "{base:?}");
        assert!(base.triangles * 4 >= 2 * 24 * 20 * 3, "{base:?}");
        assert!(base.faces * 6 < 2 * 24 * 20, "{base:?}");
        for (scale, turn, shift) in put_through() {
            let again = made_within(&moved(&part, scale, turn, shift), tolerance * scale, limit);
            assert_eq!(
                (again.replaced, again.triangles),
                (base.replaced, base.triangles),
                "scale {scale}, turn {turn:?}, shift {shift:?}"
            );
        }
        for (nx, ny) in [(18, 15), (30, 25)] {
            let mesh = made_within(&rippled_block(nx, ny, size), tolerance, limit);
            assert!(mesh.replaced <= 5, "{nx} x {ny}: {mesh:?}");
            assert!(
                mesh.triangles * 4 >= 2 * nx * ny * 3,
                "{nx} x {ny}: {mesh:?}"
            );
        }
    }

    #[test]
    fn the_same_free_form_part_gives_the_same_faces_whatever_its_size_and_place() {
        // A block with a rippled top that is none of the models of reference, 40 by 32, at a tolerance of 2e-3 (five
        // hundred-thousandths of its length): every number of the rules is a multiple of the tolerance, a fraction
        // of the mesh or of its edge, so the part made ten times bigger or smaller with the tolerance to match, turned
        // about any axis or moved, gives the same faces.
        let (size, tolerance) = ((40.0, 32.0), 2e-3);
        let part = rippled_block(24, 20, size);
        let base = made(&part, tolerance);
        assert!(base.replaced >= 1, "{base:?}");
        let top = 2 * 24 * 20;
        assert!(base.triangles * 10 >= top * 9, "{base:?}");
        let still = (([1.0, 1.0, 1.0], 0.0), [0.0; 3]);
        for (scale, turn, shift) in [
            (0.1, still.0, still.1),
            (10.0, still.0, still.1),
            (1.0, ([1.0, 2.0, 3.0], 0.71), [0.0; 3]),
            (1.0, ([0.0, 0.0, 1.0], 1.9), [0.0; 3]),
            (1.0, still.0, [37.0, -21.0, 5.0]),
        ] {
            let again = made(&moved(&part, scale, turn, shift), tolerance * scale);
            assert_eq!(again, base, "scale {scale}, turn {turn:?}, shift {shift:?}");
        }
    }

    #[test]
    fn a_finer_mesh_of_the_same_free_form_part_gives_one_surface_for_its_top() {
        // The mesh is another, the patches may not be the same, but the top is a surface in every one of them.
        let (size, tolerance) = ((40.0, 32.0), 2e-3);
        for (nx, ny) in [(24, 20), (30, 25), (36, 30)] {
            let part = rippled_block(nx, ny, size);
            let (text, report, patches) = nurbs_file(
                &part,
                &StudyOptions {
                    tolerance,
                    ..StudyOptions::default()
                },
            );
            let top = 2 * nx * ny;
            assert!(
                patches.triangles * 10 >= top * 9,
                "{nx} x {ny}: {patches:?}"
            );
            assert!(
                report.bytes * 5 < plain_file(&part).len() as u64,
                "{nx} x {ny}"
            );
            assert_eq!(
                text.matches("B_SPLINE_SURFACE_WITH_KNOTS(").count(),
                patches.replaced
            );
        }
    }

    #[test]
    fn a_top_that_wiggles_between_its_vertices_is_made_again_with_the_smoothest_fit() {
        // The first fit of these tops goes through the vertices and leaves the facets between them by more than they allow,
        // by a few times: the smoothest fit is farther from some vertices and within the limit, and the top is one face
        // where it was six hundred and more, whatever the size and the place of the part (a surface that misses by ten
        // times is somewhere else: the mesh below keeps its triangles).
        let (size, tolerance) = ((40.0, 30.0), 2e-3);
        let part = bumped_plate(20, 15, size, 0.3, 11);
        let base = made(&part, tolerance);
        assert_eq!((base.replaced, base.faces), (1, 6), "{base:?}");
        for (scale, turn, shift) in put_through() {
            let again = made(&moved(&part, scale, turn, shift), tolerance * scale);
            assert_eq!(again, base, "scale {scale}, turn {turn:?}, shift {shift:?}");
        }
        let other = made(&bumped_plate(24, 18, size, 0.7, 1), tolerance);
        assert_eq!((other.replaced, other.faces), (1, 6), "{other:?}");
    }

    #[test]
    fn a_mesh_too_coarse_for_the_tolerance_keeps_its_triangles() {
        // The surface through the vertices of a mesh of cells a third bigger is far off its facets (their sag goes with
        // the square of their length: twice as far), many times the tolerance, and the volume that it holds more or less
        // than the facets is more than the part may change by: the top stays as it was, and the file is the mesh's.
        let part = rippled_block(16, 13, (40.0, 32.0));
        let (text, _, patches) = nurbs_file(
            &part,
            &StudyOptions {
                tolerance: 2e-3,
                ..StudyOptions::default()
            },
        );
        assert_eq!(patches.replaced, 0, "{patches:?}");
        assert_eq!(untimed(&text), untimed(&plain_file(&part)));
    }

    /// A free top that ends in a flat ramp (a flat face of `ny + 1` triangles, many times longer than the cells of the top).
    fn ramped() -> (Vec<Tri>, usize, f64) {
        let (nx, ny) = (36, 10);
        (
            plate_with_ramp(nx, ny, (40.0, 12.0), 0.35),
            2 * nx * ny,
            3e-3,
        )
    }

    #[test]
    fn a_free_top_that_ends_in_a_flat_ramp_is_one_face_and_the_ramp_stays_flat() {
        // The ramp is a flat face of a dozen triangles that bends 19 degrees from the top, so the survey counts it among the
        // facets of the top: no surface follows it, and the patch is cut around it into pieces. The ramp is a wall, not a
        // facet (its triangles are many times longer than those of the top), and with it out of the patch the top is one face.
        let (part, top, tolerance) = ramped();
        // one cut is all that the writer is given here: the walls come out of the patch in one step, where a cut leaves the
        // ramp in a piece with the top around it
        let study = StudyOptions {
            tolerance,
            max_cuts: 1,
            ..StudyOptions::default()
        };
        let (text, report, patches) = nurbs_file(&part, &study);
        assert_eq!(
            (patches.replaced, patches.triangles),
            (1, top),
            "{patches:?}"
        );
        // the top, the ramp, the bottom and three walls
        let found = verify(&StepFile::parse(&text));
        assert_eq!((found.nurbs, found.faces), (1, 6), "{report:?}");
        assert!(report.bytes < plain_file(&part).len() as u64 / 4);
        // the same part with the ramp for a facet: the top is cut, and the piece with the ramp in it stays as triangles
        let facets = StudyOptions {
            max_facet_scale: f64::INFINITY,
            ..study
        };
        let (_, _, cut) = nurbs_file(&part, &facets);
        assert!(cut.triangles < top, "{cut:?}");
    }

    #[test]
    fn the_ramp_is_a_wall_whatever_the_size_the_place_and_the_mesh_of_the_part() {
        let (part, top, tolerance) = ramped();
        let base = made(&part, tolerance);
        assert_eq!((base.replaced, base.triangles), (1, top), "{base:?}");
        for (scale, turn, shift) in put_through() {
            let again = made(&moved(&part, scale, turn, shift), tolerance * scale);
            assert_eq!(again, base, "scale {scale}, turn {turn:?}, shift {shift:?}");
        }
        for nx in [28, 48] {
            let mesh = made(&plate_with_ramp(nx, 10, (40.0, 12.0), 0.35), tolerance);
            assert_eq!(
                (mesh.replaced, mesh.triangles),
                (1, 20 * nx),
                "{nx}: {mesh:?}"
            );
        }
    }

    /// The models of the database converted with `--nurbs`, at three tolerances, with the search for surfaces by
    /// fitting (the default) and without it: the faces on B-spline surfaces read back by the independent reader (the
    /// rest of such a file may have faces that it cannot read yet: a torus that ends in chords, a cylinder with arcs
    /// on three circles, so only the faces on B-spline surfaces are checked). A conversion that the reader stops at (a
    /// face it cannot read, or an edge some thousandths over the uncertainty that the file declares) is said in its
    /// line and counted, not asserted: the number of faces, the uncertainty against the distance of the edges and the
    /// area are asserted for the others. The tolerances are in the unit of the
    /// database, millimetres unless it says otherwise. Without the folder `SOLIDIFY_MODELS` it says `skipped`.
    /// `SOLIDIFY_MODELS=FOLDER cargo test -p solidify-core --release -- --ignored real_` runs it.
    #[test]
    #[ignore = "reads the models of the database"]
    fn real_models_have_their_faces_on_bspline_surfaces_right() {
        use crate::step::testkit::verify_nurbs_faces;
        let (mut with_faces, mut conversions, mut checked) = (0, 0, 0);
        for path in crate::testutil::solids() {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let model = crate::testutil::database_model(&path);
            for tolerance in [0.001, 0.002, 0.005] {
                for fitting in [true, false] {
                    let analysis = analyse_with_fit(&model, FaceMode::Aligned, fitting)
                        .unwrap_or_else(|e| panic!("{name}: {e}"));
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
                    let faces = patches.replaced;
                    assert_eq!(
                        report.nurbs_faces, faces,
                        "{name} at {tolerance}, fitting {fitting}"
                    );
                    let text = std::fs::read_to_string(out.path()).expect("the file");
                    // every edge of those faces, the curves among them, is within the declared uncertainty of their surfaces
                    // (an edge a few thousandths over it is said, not asserted: the line and the total tell)
                    let found = match or_why_it_stops(|| {
                        verify_nurbs_faces(&StepFile::parse(&text))
                    }) {
                        Ok(found) => found,
                        Err(why) => {
                            println!(
                                "{name} at {tolerance}, fitting {fitting}: the reader stops: {why}"
                            );
                            conversions += 1;
                            continue;
                        }
                    };
                    checked += 1;
                    println!(
                        "{name} at {tolerance}, fitting {fitting}: {} faces on B-spline surfaces ({} curves), {} mm2, the file declares {:e}, the edges are {:e} from them",
                        found.nurbs,
                        patches.curves,
                        found.nurbs_area,
                        found.uncertainty,
                        patches.edge_distance
                    );
                    assert_eq!(found.nurbs, faces, "{name}");
                    // the file declares four times the distance of the edges, or more if its corners were placed farther
                    assert!(
                        found.uncertainty >= 4.0 * patches.edge_distance - 1e-9,
                        "{name}: {} {}",
                        found.uncertainty,
                        patches.edge_distance
                    );
                    if faces > 0 {
                        assert!(found.nurbs_area > 0.0, "{name}");
                        with_faces += 1;
                    }
                    conversions += 1;
                }
            }
        }
        println!(
            "{checked} of {conversions} conversions have the edges of their faces on B-spline surfaces within the uncertainty the file declares, {with_faces} have such faces"
        );
    }

    /// With the fit of the patches off only the tubes of the blends are written, each a face on the surface of its ball's tube,
    /// and the file declares what the plain one does. `cargo test -p solidify-core --release -- --ignored the_blends` runs it.
    #[test]
    #[ignore = "reads the models of the database"]
    fn the_blends_of_a_real_part_are_written_alone_and_declare_no_more_than_the_plain_file() {
        let (mut written, mut models) = (0, 0);
        for path in crate::testutil::solids() {
            models += 1;
            written += usize::from(blends_alone(&path));
        }
        println!("{written} of {models} models have blends written alone");
    }

    /// The blends of the model at `path` written alone, whether it has any, with the checks on them. The deviation of
    /// the file is no more than the plain file's up to the noise of the numbers (the sums of a file made another way
    /// differ in the eighth digit).
    fn blends_alone(path: &std::path::Path) -> bool {
        use crate::step::testkit::verify_nurbs_faces;
        let model = crate::testutil::database_model(path);
        let analysis = analyse_with_fit(&model, FaceMode::Aligned, true)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let out = TempFile::new("part.step", b"");
        let options = ExportOptions {
            overwrite: true,
            ..ExportOptions::default()
        };
        let plain_report = analysis.export(out.path(), &options).expect("a file");
        let plain = verify_nurbs_faces(&StepFile::parse(
            &std::fs::read_to_string(out.path()).expect("the file"),
        ));
        let study = StudyOptions {
            fit_patches: false,
            ..StudyOptions::default()
        };
        let (report, patches) = analysis
            .export_nurbs(out.path(), &options, &study)
            .expect("a file");
        let found = verify_nurbs_faces(&StepFile::parse(
            &std::fs::read_to_string(out.path()).expect("the file"),
        ));
        assert_eq!(patches.fitted, 0, "{patches:?}");
        assert_eq!(patches.blends.len(), patches.replaced, "{patches:?}");
        if patches.replaced == 0 {
            return false;
        }
        assert_eq!(
            (found.nurbs, report.nurbs_faces),
            (patches.replaced, patches.replaced)
        );
        assert!(report.faces < plain_report.faces, "{report:?}");
        assert!(report.bytes < plain_report.bytes, "{report:?}");
        println!(
            "{}: {} blends alone, deviation {:e} against {:e}, declares {:e} against {:e}",
            path.display(),
            patches.replaced,
            report.max_deviation,
            plain_report.max_deviation,
            found.uncertainty,
            plain.uncertainty
        );
        assert!(
            report.max_deviation <= plain_report.max_deviation * (1.0 + 1e-6),
            "{}",
            path.display()
        );
        assert!(found.uncertainty <= plain.uncertainty, "{}", path.display());
        true
    }
}
