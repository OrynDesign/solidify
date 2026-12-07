// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! One patch: what it is, whether it can be fitted, and what the fit would do to the file.
//!
//! [`study_patch`] takes a set of triangles of a mesh (a patch), finds its boundary and its
//! topology, maps it to the plane, fits a bicubic B-spline surface to its vertices and measures
//! the fit in both directions. It writes nothing and changes nothing: the answer is a report, and
//! a patch that cannot be fitted says why.

use std::fmt;

use super::boundary::{Across, BoundaryStudy, Edge, EdgeShape, Kept, lerp, lerp2, outline_edges};
use super::check::{Checks, check};
use super::fit::{Settings, fit_adaptive, refine};
use super::param::{align, area_spread, folds, lscm, pin_pair};
use super::surface::BSplineSurface;
use crate::Mesh;

/// What a face of the STEP file costs on average (measured on the real-world models: 800 to 880).
pub const BYTES_PER_FACE: u64 = 850;
/// What a control point costs in the file (a `CARTESIAN_POINT` and its place in the grid).
pub const BYTES_PER_CONTROL_POINT: u64 = 92;
/// What the loop of a face costs for each edge of it, an `ORIENTED_EDGE` (the edges themselves
/// are shared with the neighbours and stay).
pub const BYTES_PER_LOOP_EDGE: u64 = 50;
/// The face, its bound, its loop and the surface entity.
pub const BYTES_PER_SURFACE: u64 = 300;

/// What to ask of the patches and of the fit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StudyOptions {
    /// The largest distance of a vertex of the mesh from its surface that is accepted, in the unit
    /// of the mesh.
    pub tolerance: f64,
    /// The most control points of one surface.
    pub max_control_points: usize,
    /// A patch of fewer triangles is not fitted.
    pub min_triangles: usize,
    /// Points to a side that the both-way checks spread over every triangle.
    pub check_samples: usize,
    /// A surface that is farther from a facet than this fraction of the facet's longest edge is not
    /// a smooth surface through the vertices of a tessellation: it wanders between them (see
    /// [`Checks::off_mesh`]).
    pub max_off_mesh: f64,
    /// A smooth region of more triangles than this is cut into patches by its shape (surveys only).
    pub max_patch_triangles: usize,
    /// The reach of a patch when a region is cut: crossing a triangle costs one, and bending by a
    /// degree costs one (surveys only).
    pub layout_radius: f64,
    /// Neighbours that differ by more than this many degrees are not one smooth region (surveys
    /// only).
    pub crease_degrees: f64,
    /// A flat face of at most this many triangles is taken for a facet of a curved surface and
    /// counted with the free-form ones (surveys only).
    pub max_facet_triangles: usize,
    /// A flat face of few triangles is a facet of the surface around it, and not a wall of its own, only when its longest edge
    /// is no more than this many times the median longest edge of the loose triangles of its smooth region (writers only:
    /// the walls of a patch are taken out of it before it is cut). The facets of one surface are cut to the same sag, so their
    /// size follows its curvature, and a flat face of the same few triangles that is several times longer than the loose ones
    /// beside it sags as many times as much from the surface its neighbours follow. A ratio between lengths of one mesh does
    /// not change with the size of the part or with how finely it is meshed. Infinite: no flat face is a wall.
    pub max_facet_scale: f64,
    /// A patch that a writer cannot make a face of, for a reason that smaller pieces may not have, is cut into pieces and
    /// they are tried instead; a piece that fails is cut again, this many times at most (zero: never).
    pub max_cuts: usize,
    /// Whether a survey fits the free-form patches and a writer makes faces of them; off, a writer takes only the strips
    /// that one ball radius explains (the blends), which it can say are exact (`solidify convert --blends`).
    pub fit_patches: bool,
    /// The lightest weight of the fairness term ([`FAIRNESS`]) that a fit is made with: a writer that finds the surface of a
    /// patch off the facets between its vertices asks for a smoother one (zero: the whole ladder, from the lightest).
    pub min_fairness: f64,
}

impl Default for StudyOptions {
    fn default() -> Self {
        StudyOptions {
            tolerance: 1e-3,
            max_control_points: 1600,
            min_triangles: 20,
            check_samples: 3,
            max_off_mesh: 0.2,
            max_patch_triangles: 3000,
            layout_radius: 45.0,
            crease_degrees: 35.0,
            max_facet_triangles: 12,
            // The sag of a facet goes with the square of its length: one four times the length of the loose ones sags sixteen
            // times as much, and from there a flat face is a wall.
            max_facet_scale: 4.0,
            // Five halvings: a region of thousands of triangles has pieces that are still too big for a surface after three,
            // and the faces of the file do not change with a sixth.
            max_cuts: 5,
            fit_patches: true,
            min_fairness: 0.0,
        }
    }
}

/// Why a patch is not fitted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Skip {
    /// It has fewer triangles than [`StudyOptions::min_triangles`].
    TooSmall,
    /// An edge of it is used by more than two of its triangles.
    NotManifold,
    /// It has no boundary: it is a closed surface, which a single map cannot flatten.
    Closed,
    /// No parametrisation could be made (no triangle with an area, or no extent in the plane).
    Unmappable,
    /// The map turns triangles round: it would fold the surface over itself.
    Folded {
        /// How many triangles it turns round.
        triangles: usize,
    },
    /// The surface could not be solved for.
    Unsolvable,
    /// The surface is within the tolerance of the vertices but farther from the facets between
    /// them than a smooth surface can be: it wanders.
    OffTheMesh {
        /// The fraction of the edge of a facet that it is off (see [`Checks::off_mesh`]).
        fraction: f64,
        /// The largest distance of a point of the surface from the triangles.
        surface_to_mesh: f64,
    },
    /// The limit on control points was reached before every vertex was within the tolerance.
    ToleranceNotReached {
        /// The largest distance of a vertex from the surface then.
        worst: f64,
        /// The control points it had.
        control_points: usize,
    },
}

impl Skip {
    /// The reason in two or three words, to count patches by.
    pub fn name(&self) -> &'static str {
        match self {
            Skip::TooSmall => "too small",
            Skip::NotManifold => "not manifold",
            Skip::Closed => "closed",
            Skip::Unmappable => "no parametrisation",
            Skip::Folded { .. } => "folded",
            Skip::Unsolvable => "unsolvable",
            Skip::OffTheMesh { .. } => "surface wanders",
            Skip::ToleranceNotReached { .. } => "tolerance not reached",
        }
    }
}

impl fmt::Display for Skip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Skip::TooSmall => write!(f, "too few triangles"),
            Skip::NotManifold => write!(f, "an edge is used more than twice"),
            Skip::Closed => write!(f, "no boundary (a closed surface)"),
            Skip::Unmappable => write!(f, "no parametrisation"),
            Skip::Folded { triangles } => write!(f, "the map folds {triangles} triangles"),
            Skip::Unsolvable => write!(f, "the surface could not be solved for"),
            Skip::OffTheMesh {
                fraction,
                surface_to_mesh,
            } => write!(
                f,
                "the surface wanders ({surface_to_mesh:.2e} from the facets, {fraction:.2} of their size)"
            ),
            Skip::ToleranceNotReached {
                worst,
                control_points,
            } => write!(
                f,
                "tolerance not reached ({worst:.1e} with {control_points} control points)"
            ),
        }
    }
}

/// What the fit of a patch came to.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    /// Control points along `u` and along `v`.
    pub control_points: [usize; 2],
    /// Rounds of refinement it took.
    pub rounds: usize,
    /// How unevenly the parametrisation spreads the area (see `param::area_spread`): one is even.
    pub area_spread: f64,
    /// The three distances, in the unit of the mesh.
    pub checks: Checks,
    /// What the faces of the patch take in the file today, and what the surface and its loops
    /// would take (a guess from the sizes of the entities, see the `BYTES_` constants).
    pub bytes_before: u64,
    /// See `bytes_before` (it counts the control points of the curves of the outline as well).
    pub bytes_after: u64,
    /// The weight of the fairness term the fit was made with: 1e-6 for a surface that did not need to be smoothed,
    /// more for one that wandered between its vertices (a canal fillet).
    pub fairness: f64,
    /// What the outline comes to when the flat faces across it cut the surface; `None` when the faces across
    /// are not known (see [`study_patch`]).
    pub boundary: Option<Box<BoundaryStudy>>,
}

impl Fit {
    /// How many control points in all.
    pub fn total_control_points(&self) -> usize {
        self.control_points[0] * self.control_points[1]
    }
}

/// What can be said of a patch.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// A surface was fitted within the tolerance.
    Fitted(Fit),
    /// It was not, for this reason.
    Skipped(Skip),
}

/// The report on one patch.
#[derive(Debug, Clone, PartialEq)]
pub struct PatchStudy {
    /// Triangles of the patch.
    pub triangles: usize,
    /// Vertices of the patch.
    pub vertices: usize,
    /// Faces of the file that the patch takes today.
    pub faces: usize,
    /// Edges of the patch.
    pub edges: usize,
    /// Boundary loops (a disc has one; each hole adds one).
    pub boundary_loops: usize,
    /// Edges on the boundary.
    pub boundary_edges: usize,
    /// Euler characteristic `V - E + F`: one for a disc, and one less for each hole.
    pub euler: i64,
    /// A boundary vertex that the outline passes more than once.
    pub pinched: bool,
    /// The longest edge of a triangle of the patch, and the median longest edge of its triangles: the
    /// scale the distances of the checks are to be read against (a flat facet of this size cuts
    /// inside a curved surface by its sagitta).
    pub longest_edge: f64,
    /// See `longest_edge`.
    pub median_edge: f64,
    /// What came of it.
    pub outcome: Outcome,
    /// The fit and the runs of the outline of a patch with an outline study, for a writer to take as they are (it
    /// would make them again from the same input).
    pub(crate) fitted: Option<Box<(PatchFit, Vec<Edge>)>>,
}

impl PatchStudy {
    /// The bytes the file would lose (zero when the patch is not fitted or would not shrink).
    pub fn bytes_saved(&self) -> u64 {
        match &self.outcome {
            Outcome::Fitted(f) => f.bytes_before.saturating_sub(f.bytes_after),
            Outcome::Skipped(_) => 0,
        }
    }
}

/// The patch as a small mesh of its own, with its boundary.
pub(crate) struct LocalPatch {
    pub positions: Vec<[f64; 3]>,
    /// The number in the mesh of every local vertex.
    pub vertex_ids: Vec<u32>,
    /// The triangles, numbered by the local vertices.
    pub triangles: Vec<[u32; 3]>,
    /// The local vertices on the boundary, in ascending order.
    pub boundary: Vec<u32>,
    pub boundary_edges: usize,
    pub loops: usize,
    /// The boundary loops: the local vertices of each in order, the patch on the left of every edge.
    pub outlines: Vec<Vec<u32>>,
    pub edges: usize,
    pub manifold: bool,
    pub pinched: bool,
}

impl LocalPatch {
    /// The patch made of `triangles` (numbers of triangles of `mesh`).
    pub(crate) fn new(mesh: &Mesh, triangles: &[u32]) -> LocalPatch {
        let mut vertices: Vec<u32> = triangles
            .iter()
            .flat_map(|&t| mesh.triangles[t as usize])
            .collect();
        vertices.sort_unstable();
        vertices.dedup();
        let local = |v: u32| vertices.binary_search(&v).expect("a vertex of the patch") as u32;
        let positions: Vec<[f64; 3]> = vertices
            .iter()
            .map(|&v| mesh.vertices[v as usize].map(f64::from))
            .collect();
        let tris: Vec<[u32; 3]> = triangles
            .iter()
            .map(|&t| mesh.triangles[t as usize].map(local))
            .collect();
        // Every side of every triangle, by the edge it lies on.
        let mut sides: Vec<(u32, u32, u32, u32)> = Vec::with_capacity(3 * tris.len());
        for t in &tris {
            for k in 0..3 {
                let (from, to) = (t[k], t[(k + 1) % 3]);
                sides.push((from.min(to), from.max(to), from, to));
            }
        }
        sides.sort_unstable();
        let (mut edges, mut manifold) = (0, true);
        let mut directed: Vec<(u32, u32)> = Vec::new();
        for group in sides.chunk_by(|x, y| (x.0, x.1) == (y.0, y.1)) {
            edges += 1;
            match group.len() {
                1 => directed.push((group[0].2, group[0].3)),
                2 => {}
                _ => manifold = false,
            }
        }
        directed.sort_unstable();
        let mut boundary: Vec<u32> = directed.iter().flat_map(|&(a, b)| [a, b]).collect();
        boundary.sort_unstable();
        boundary.dedup();
        let pinched = directed.windows(2).any(|w| w[0].0 == w[1].0);
        // Loops: follow the directed boundary edges from edge to edge.
        let mut used = vec![false; directed.len()];
        let mut outlines: Vec<Vec<u32>> = Vec::new();
        for start in 0..directed.len() {
            if used[start] {
                continue;
            }
            let first = directed[start].0;
            let mut outline = vec![first];
            let mut at = start;
            loop {
                used[at] = true;
                let head = directed[at].1;
                if head == first {
                    break;
                }
                outline.push(head);
                let low = directed.partition_point(|e| e.0 < head);
                match (low..directed.len())
                    .take_while(|&k| directed[k].0 == head)
                    .find(|&k| !used[k])
                {
                    Some(next) => at = next,
                    None => break,
                }
            }
            outlines.push(outline);
        }
        LocalPatch {
            positions,
            vertex_ids: vertices,
            triangles: tris,
            boundary,
            boundary_edges: directed.len(),
            loops: outlines.len(),
            outlines,
            edges,
            manifold,
            pinched,
        }
    }

    /// The longest edge of a triangle of the patch, and the median over the triangles of their
    /// longest edge.
    fn edge_lengths(&self) -> (f64, f64) {
        let mut longest: Vec<f64> = self
            .triangles
            .iter()
            .map(|t| {
                let at = |i: usize| self.positions[t[i] as usize];
                let length = |a: [f64; 3], b: [f64; 3]| {
                    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
                };
                length(at(0), at(1))
                    .max(length(at(1), at(2)))
                    .max(length(at(2), at(0)))
            })
            .collect();
        longest.sort_by(f64::total_cmp);
        match longest.last() {
            Some(&max) => (max, longest[longest.len() / 2]),
            None => (0.0, 0.0),
        }
    }

    fn euler(&self) -> i64 {
        self.positions.len() as i64 - self.edges as i64 + self.triangles.len() as i64
    }
}

/// A patch fitted: the surface, the parameters of its vertices and the measurements.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PatchFit {
    pub surface: BSplineSurface,
    /// The parameters of the vertices on the surface (a curve of the outline starts from them).
    pub uv: Vec<[f64; 2]>,
    pub rounds: usize,
    pub area_spread: f64,
    pub checks: Checks,
    /// The weight of the fairness term that gave the surface.
    pub fairness: f64,
}

/// The weights of the fairness term that a fit is tried with in turn.
pub(crate) const FAIRNESS: [f64; 3] = [1e-6, 1e-4, 1e-3];

/// Maps and fits a patch, or says why not.
pub(crate) fn fit_local(patch: &LocalPatch, options: &StudyOptions) -> Result<PatchFit, Skip> {
    if patch.triangles.len() < options.min_triangles {
        return Err(Skip::TooSmall);
    }
    if !patch.manifold {
        return Err(Skip::NotManifold);
    }
    let pins = match pin_pair(&patch.positions, &patch.boundary) {
        Some(pins) => pins,
        None => return Err(Skip::Closed),
    };
    let uv = lscm(&patch.positions, &patch.triangles, pins)
        .and_then(|uv| align(&uv))
        .ok_or(Skip::Unmappable)?;
    let (folded, flat) = folds(&uv, &patch.triangles);
    if folded + flat > 0 {
        return Err(Skip::Folded {
            triangles: folded + flat,
        });
    }
    let settings = Settings {
        tolerance: options.tolerance,
        max_control: options.max_control_points,
        ..Settings::default()
    };
    // A surface that wanders between sparse vertices is smoothed harder (and needs more control points) before
    // it is given up.
    let mut skip = Skip::Unsolvable;
    let ladder: Vec<f64> = FAIRNESS
        .into_iter()
        .filter(|&weight| weight >= options.min_fairness)
        .collect();
    for &fairness in &ladder {
        let settings = Settings {
            fairness,
            ..settings
        };
        let fitted = fit_adaptive(&uv, &patch.positions, &settings).ok_or(Skip::Unsolvable)?;
        if !fitted.reached {
            // Smoothing harder takes more control points, not fewer: the plain fit failing is the answer.
            if fairness == ladder[0] {
                skip = Skip::ToleranceNotReached {
                    worst: fitted.distances.iter().copied().fold(0.0, f64::max),
                    control_points: fitted.surface.nu * fitted.surface.nv,
                };
            }
            break;
        }
        let checks = check(
            &fitted.surface,
            &fitted.uv,
            &patch.positions,
            &patch.triangles,
            &fitted.distances,
            options.check_samples,
        );
        if checks.off_mesh <= options.max_off_mesh {
            return Ok(PatchFit {
                area_spread: area_spread(&patch.positions, &patch.triangles, &fitted.uv),
                rounds: fitted.rounds,
                surface: fitted.surface,
                uv: fitted.uv,
                checks,
                fairness,
            });
        }
        skip = Skip::OffTheMesh {
            fraction: checks.off_mesh,
            surface_to_mesh: checks.surface_to_mesh.max.max(checks.mesh_to_surface.max),
        };
    }
    Err(skip)
}

/// The surface is asked to come within this many tolerances of the points of the chords it follows (the chord of a
/// tangent contact is within a few thousandths of a millimetre of the true surface, which is a few tolerances).
const CHORD_FACTOR: f64 = 5.0;
/// Rounds of [`follow_chords`] at most: where the surface has been made to follow the chords, between the points it
/// followed it may still be off, and the points it is off at join them.
const CHORD_ROUNDS: usize = 4;
/// The points of a chord that the surface is followed at: an eighth of its length apart. shortcut: eight to a chord however
/// long, so a chord over knots closer than an eighth of it can still be off between the points; the rounds add the points it is
/// off at, and a chord that needs more than the rounds give stays as the last round left it.
const CHORD_POINTS: usize = 8;
/// Refinement rounds that a surface made again to follow the chords may take.
const CHORD_REFINEMENTS: usize = 8;

/// The surface of `fit` made again so that it passes near the chords of the runs that stay chords: the plane across is
/// (nearly) tangent to it, or (when `no_plane`) what lies across is no plane at all (a cut between two patches, a
/// cylinder, a cone, loose triangles: the neighbour keeps the chords as its own edges, so the surface has to be on
/// them). Such a chord is within
/// `s * s / (2 r)` of the true surface (`s` the sag of the true rim from the chord, `r` the radius of the fillet across
/// it: a few thousandths of a millimetre), where a surface controlled at the vertices only is a tenth of a millimetre
/// off it between two vertices a few millimetres apart. The
/// points of every such chord that are farther than the tolerance from the surface, at the eighths of its length, join
/// `points` (the ones of the earlier rounds stay), and the surface is fitted to them as well as to the vertices, refined
/// from the knots it has until the vertices are within the tolerance and the points within [`CHORD_FACTOR`] times it.
/// `None` when there is nothing new to follow, or when that cannot be had, or makes the surface leave the facets. The
/// chords against no plane are followed only when `no_plane` says so.
fn follow_chords(
    patch: &LocalPatch,
    fit: &PatchFit,
    edges: &[Edge],
    points: &mut Vec<([f64; 3], [f64; 2])>,
    options: &StudyOptions,
    no_plane: bool,
) -> Option<PatchFit> {
    let (n, known) = (patch.positions.len(), points.len());
    for e in edges {
        let follow = match e.shape {
            EdgeShape::Chords(Kept::Tangent(_) | Kept::NoCut) => true,
            EdgeShape::Chords(Kept::NoPlane) => no_plane,
            _ => false,
        };
        if !follow {
            continue;
        }
        for w in e.vertices.windows(2) {
            let (a, b) = (w[0] as usize, w[1] as usize);
            for j in 1..CHORD_POINTS {
                let s = j as f64 / CHORD_POINTS as f64;
                let x = lerp(patch.positions[a], patch.positions[b], s);
                let h = lerp2(fit.uv[a], fit.uv[b], s);
                if fit.surface.nearest_beyond(x, h[0], h[1], options.tolerance) > options.tolerance
                    && points.iter().all(|p| p.0 != x)
                {
                    points.push((x, h));
                }
            }
        }
    }
    if points.len() == known {
        return None;
    }
    let mut xyz = patch.positions.clone();
    let mut uv = fit.uv.clone();
    xyz.extend(points.iter().map(|p| p.0));
    uv.extend(points.iter().map(|p| p.1));
    let settings = Settings {
        tolerance: options.tolerance,
        max_control: options.max_control_points,
        fairness: fit.fairness,
        max_rounds: CHORD_REFINEMENTS,
        loose: Some((n, CHORD_FACTOR)),
        ..Settings::default()
    };
    let (knots_u, knots_v) = (fit.surface.knots_u.clone(), fit.surface.knots_v.clone());
    let fitted = refine(knots_u, knots_v, &uv, &xyz, None, &settings)?;
    if !fitted.reached {
        return None;
    }
    let checks = check(
        &fitted.surface,
        &fitted.uv[..n],
        &patch.positions,
        &patch.triangles,
        &fitted.distances[..n],
        options.check_samples,
    );
    (checks.off_mesh <= options.max_off_mesh).then(|| PatchFit {
        area_spread: area_spread(&patch.positions, &patch.triangles, &fitted.uv[..n]),
        rounds: fitted.rounds,
        uv: fitted.uv[..n].to_vec(),
        surface: fitted.surface,
        checks,
        fairness: fit.fairness,
    })
}

/// How many tolerances a surface may go across the plane of a flat face that its outline runs against, where its mesh does
/// not, and the farthest that an edge of a patch may be from its surface (the file declares four times that).
pub(crate) const MAX_OFFSET: f64 = 10.0;

/// The chords against no plane (the cuts between patches, curved faces) are followed only when one of them is farther
/// from the surface than this many tolerances: a quarter of [`MAX_OFFSET`], because the file declares four times how far
/// its edges are from their surfaces, so where the refit pulls the chords in it declares at most [`MAX_OFFSET`]
/// tolerances. Waiting until one was [`MAX_OFFSET`] tolerances off left most of the parts declaring four times that.
pub(crate) const FOLLOW_OFFSET: f64 = MAX_OFFSET / 4.0;

/// [`fit_local`], and the runs of the outline of the fitted patch ([`outline_edges`]) with the surface made again to
/// follow the chords that stay (see [`follow_chords`]): the surface and its edges, which belong together. The chords
/// against no plane are followed only when one of them is farther from the surface than [`FOLLOW_OFFSET`] tolerances.
pub(crate) fn fit_with_edges(
    patch: &LocalPatch,
    options: &StudyOptions,
    across: Across,
) -> Result<(PatchFit, Vec<Edge>), Skip> {
    let mut fit = fit_local(patch, options)?;
    let mut edges = outline_edges(patch, &fit.surface, &fit.uv, across, options.tolerance);
    let mut points = Vec::new();
    for no_plane in [false, true] {
        let far = |e: &Edge| {
            matches!(e.shape, EdgeShape::Chords(Kept::NoPlane))
                && e.chords > FOLLOW_OFFSET * options.tolerance
        };
        if no_plane && !edges.iter().any(far) {
            break;
        }
        for _ in 0..CHORD_ROUNDS {
            let Some(better) = follow_chords(patch, &fit, &edges, &mut points, options, no_plane)
            else {
                break;
            };
            fit = better;
            edges = outline_edges(patch, &fit.surface, &fit.uv, across, options.tolerance);
        }
    }
    Ok((fit, edges))
}

/// The study of the patch made of `triangles` (numbers of triangles of `mesh`), which the file
/// writes today as `faces` faces.
///
/// # Panics
/// Panics if a triangle number is out of range.
pub fn study_patch(
    mesh: &Mesh,
    triangles: &[u32],
    faces: usize,
    options: &StudyOptions,
) -> PatchStudy {
    study_patch_across(mesh, triangles, faces, options, None)
}

/// [`study_patch`], and when `across` says what lies across the edges of the outline, the study of the outline
/// too ([`Fit::boundary`]).
pub(crate) fn study_patch_across(
    mesh: &Mesh,
    triangles: &[u32],
    faces: usize,
    options: &StudyOptions,
    across: Option<Across>,
) -> PatchStudy {
    let patch = LocalPatch::new(mesh, triangles);
    let fitted = match across {
        Some(across) => {
            fit_with_edges(&patch, options, across).map(|(fit, edges)| (fit, Some(edges)))
        }
        None => fit_local(&patch, options).map(|fit| (fit, None)),
    };
    let mut kept = None;
    let outcome = match fitted {
        Ok((fit, edges)) => {
            let boundary = edges.as_deref().map(|e| Box::new(BoundaryStudy::of(e)));
            let control = (fit.surface.nu * fit.surface.nv) as u64;
            let curves = boundary.as_ref().map_or(0, |b| b.curve_points as u64);
            let outcome = Outcome::Fitted(Fit {
                control_points: [fit.surface.nu, fit.surface.nv],
                rounds: fit.rounds,
                area_spread: fit.area_spread,
                checks: fit.checks,
                bytes_before: faces as u64 * BYTES_PER_FACE,
                bytes_after: (control + curves) * BYTES_PER_CONTROL_POINT
                    + patch.boundary_edges as u64 * BYTES_PER_LOOP_EDGE
                    + BYTES_PER_SURFACE,
                fairness: fit.fairness,
                boundary,
            });
            if let Some(edges) = edges {
                kept = Some(Box::new((fit, edges)));
            }
            outcome
        }
        Err(skip) => Outcome::Skipped(skip),
    };
    let (longest_edge, median_edge) = patch.edge_lengths();
    PatchStudy {
        triangles: patch.triangles.len(),
        vertices: patch.positions.len(),
        faces,
        edges: patch.edges,
        boundary_loops: patch.loops,
        boundary_edges: patch.boundary_edges,
        euler: patch.euler(),
        pinched: patch.pinched,
        longest_edge,
        median_edge,
        outcome,
        fitted: kept,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::nurbs::boundary::Plane;
    use crate::nurbs::testing::{annulus, bump, grid, mesh_of, plate_top};
    use crate::testutil::uv_sphere;

    /// A tube (a cylinder wall with no seam: both ends open) as a patch.
    fn tube(slices: usize, rows: usize) -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
        let mut positions = Vec::new();
        for r in 0..=rows {
            for s in 0..slices {
                let a = std::f64::consts::TAU * s as f64 / slices as f64;
                positions.push([2.0 * a.cos(), 2.0 * a.sin(), 6.0 * r as f64 / rows as f64]);
            }
        }
        let at = |r: usize, s: usize| (r * slices + s % slices) as u32;
        let mut triangles = Vec::new();
        for r in 0..rows {
            for s in 0..slices {
                triangles.push([at(r, s), at(r, s + 1), at(r + 1, s)]);
                triangles.push([at(r, s + 1), at(r + 1, s + 1), at(r + 1, s)]);
            }
        }
        (positions, triangles)
    }

    fn all(n: usize) -> Vec<u32> {
        (0..n as u32).collect()
    }

    fn fitted(study: &PatchStudy) -> &Fit {
        match &study.outcome {
            Outcome::Fitted(fit) => fit,
            Outcome::Skipped(skip) => panic!("skipped: {skip}"),
        }
    }

    #[test]
    fn a_bumped_patch_is_fitted_within_the_tolerance_in_both_directions() {
        let (mesh, count) = plate_top(36, 27);
        let options = StudyOptions {
            tolerance: 1e-3,
            ..StudyOptions::default()
        };
        let study = study_patch(&mesh, &all(count), count, &options);
        assert_eq!(
            (study.boundary_loops, study.euler, study.pinched),
            (1, 1, false)
        );
        assert_eq!(study.triangles, count);
        let fit = fitted(&study);
        // The vertices are within the tolerance of the surface; the points between them follow
        // the facets, which cut inside the true surface by their sagitta (a few hundredths here).
        assert!(fit.checks.vertices.max <= 1e-3, "{:?}", fit.checks.vertices);
        assert!(
            fit.checks.mesh_to_surface.max < 0.05,
            "{:?}",
            fit.checks.mesh_to_surface
        );
        assert!(
            fit.checks.surface_to_mesh.max < 0.05,
            "{:?}",
            fit.checks.surface_to_mesh
        );
        assert!(fit.checks.vertices.p99 <= fit.checks.vertices.max);
        // A great deal fewer control points than vertices, and a file that shrinks by far more.
        assert!(
            fit.total_control_points() * 3 < study.vertices,
            "{:?}",
            fit.control_points
        );
        assert!(
            study.bytes_saved() > 10 * fit.bytes_after,
            "{} {}",
            fit.bytes_before,
            fit.bytes_after
        );
        assert_eq!(study.bytes_saved(), fit.bytes_before - fit.bytes_after);
        assert!(fit.area_spread < 3.0, "{}", fit.area_spread);
    }

    #[test]
    fn the_surface_is_close_to_the_true_surface_between_the_vertices() {
        // The vertices lie on `bump`; the fit follows them, so it follows the true surface to a
        // small fraction of the sagitta of the facets.
        let (mesh, count) = plate_top(36, 27);
        let options = StudyOptions {
            tolerance: 1e-3,
            ..StudyOptions::default()
        };
        let patch = LocalPatch::new(&mesh, &all(count));
        let fit = fit_local(&patch, &options).expect("fits");
        let mut worst: f64 = 0.0;
        for t in &patch.triangles {
            for w in [
                [0.2, 0.3, 0.5],
                [0.6, 0.2, 0.2],
                [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0],
            ] {
                let (mut u, mut v) = (0.0, 0.0);
                for k in 0..3 {
                    u += w[k] * fit.uv[t[k] as usize][0];
                    v += w[k] * fit.uv[t[k] as usize][1];
                }
                let s = fit.surface.point(u, v);
                worst = worst.max((s[2] - bump(s[0], s[1], 40.0, 30.0)).abs());
            }
        }
        assert!(worst < 3e-3, "{worst}");
    }

    #[test]
    fn a_disc_with_a_hole_is_fitted() {
        let (mut positions, triangles) = annulus(30, 6, 1.0, 3.0);
        for p in &mut positions {
            p[2] = 0.25 * (1.3 * p[0]).sin() * (0.9 * p[1]).cos() + 0.1 * p[0];
        }
        let mesh = mesh_of(&positions, &triangles);
        let study = study_patch(
            &mesh,
            &all(triangles.len()),
            triangles.len(),
            &StudyOptions::default(),
        );
        assert_eq!((study.boundary_loops, study.euler), (2, 0));
        assert_eq!(study.boundary_edges, 60);
        let fit = fitted(&study);
        assert!(fit.checks.vertices.max <= 1e-3);
    }

    #[test]
    fn a_tube_folds_and_is_skipped() {
        let (positions, triangles) = tube(24, 6);
        let mesh = mesh_of(&positions, &triangles);
        let study = study_patch(
            &mesh,
            &all(triangles.len()),
            triangles.len(),
            &StudyOptions::default(),
        );
        assert_eq!((study.boundary_loops, study.euler), (2, 0));
        assert!(
            matches!(study.outcome, Outcome::Skipped(Skip::Folded { triangles }) if triangles > 0),
            "{:?}",
            study.outcome
        );
        assert_eq!(study.bytes_saved(), 0);
    }

    #[test]
    fn a_closed_surface_has_no_boundary() {
        let mut builder = MeshBuilder::new();
        for t in uv_sphere(8, 12, 1.0) {
            builder.push_triangle(t);
        }
        let mesh = builder.finish();
        let n = mesh.triangles.len();
        let study = study_patch(&mesh, &all(n), n, &StudyOptions::default());
        assert_eq!(study.boundary_loops, 0);
        assert_eq!(study.euler, 2);
        assert_eq!(study.outcome, Outcome::Skipped(Skip::Closed));
    }

    #[test]
    fn a_small_patch_and_a_bad_edge_are_skipped_with_their_reasons() {
        let (mesh, _) = plate_top(10, 10);
        let study = study_patch(&mesh, &all(10), 10, &StudyOptions::default());
        assert_eq!(study.outcome, Outcome::Skipped(Skip::TooSmall));
        // Three triangles on one edge: not a surface.
        let book = mesh_of(
            &[
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, -1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
            &[[0, 1, 2], [1, 0, 3], [0, 1, 4]],
        );
        let options = StudyOptions {
            min_triangles: 1,
            ..StudyOptions::default()
        };
        let study = study_patch(&book, &[0, 1, 2], 3, &options);
        assert_eq!(study.outcome, Outcome::Skipped(Skip::NotManifold));
    }

    #[test]
    fn a_tolerance_that_the_limit_cannot_meet_is_reported() {
        let (mesh, count) = plate_top(24, 18);
        let options = StudyOptions {
            tolerance: 1e-9,
            max_control_points: 16,
            ..StudyOptions::default()
        };
        let study = study_patch(&mesh, &all(count), count, &options);
        match study.outcome {
            Outcome::Skipped(Skip::ToleranceNotReached {
                worst,
                control_points,
            }) => {
                assert!(worst > 1e-9);
                assert!(control_points >= 16);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_surface_that_leaves_the_facets_by_more_than_the_limit_is_skipped() {
        let (mesh, count) = plate_top(24, 18);
        // What the plate does: its facets are a few hundredths of their size from the surface.
        let study = study_patch(&mesh, &all(count), count, &StudyOptions::default());
        let fit = fitted(&study);
        assert!(
            fit.checks.off_mesh > 0.0 && fit.checks.off_mesh < 0.1,
            "{}",
            fit.checks.off_mesh
        );
        // A limit below that skips it and says how far it was.
        let strict = StudyOptions {
            max_off_mesh: fit.checks.off_mesh / 2.0,
            ..StudyOptions::default()
        };
        match study_patch(&mesh, &all(count), count, &strict).outcome {
            Outcome::Skipped(Skip::OffTheMesh {
                fraction,
                surface_to_mesh,
            }) => {
                assert!(fraction > strict.max_off_mesh);
                assert!(surface_to_mesh > 0.0);
            }
            other => panic!("{other:?}"),
        }
    }

    /// How far from the facets the plate top is with each weight of the fairness term in turn.
    fn off_mesh_by_fairness(patch: &LocalPatch) -> Vec<f64> {
        let pins = pin_pair(&patch.positions, &patch.boundary).expect("pins");
        let uv = lscm(&patch.positions, &patch.triangles, pins)
            .and_then(|uv| align(&uv))
            .expect("map");
        FAIRNESS
            .iter()
            .map(|&fairness| {
                let settings = Settings {
                    tolerance: StudyOptions::default().tolerance,
                    fairness,
                    ..Settings::default()
                };
                let fit = fit_adaptive(&uv, &patch.positions, &settings).expect("fits");
                let all = (&fit.surface, &fit.uv, &fit.distances);
                check(all.0, all.1, &patch.positions, &patch.triangles, all.2, 3).off_mesh
            })
            .collect()
    }

    #[test]
    fn a_surface_that_wanders_is_smoothed_harder_before_it_is_given_up() {
        let (mesh, count) = plate_top(24, 18);
        let patch = LocalPatch::new(&mesh, &all(count));
        let off = off_mesh_by_fairness(&patch);
        // On this plate the three weights give slightly different surfaces: the second is nearer the facets
        // than the first. A limit between them takes the second.
        assert!(off[1] < off[0], "{off:?}");
        let options = StudyOptions {
            max_off_mesh: 0.5 * (off[0] + off[1]),
            ..StudyOptions::default()
        };
        let fit = fit_local(&patch, &options).expect("the second weight fits");
        assert_eq!(fit.checks.off_mesh, off[1]);
        // A limit below all three is not met: the answer is what the last weight gave.
        let low = off.iter().copied().fold(f64::INFINITY, f64::min);
        let options = StudyOptions {
            max_off_mesh: 0.5 * low,
            ..StudyOptions::default()
        };
        match fit_local(&patch, &options) {
            Err(Skip::OffTheMesh { fraction, .. }) => assert_eq!(fraction, off[2]),
            other => panic!("{:?}", other.map(|f| f.checks)),
        }
        // A first attempt that cannot reach the tolerance is the answer without any other: smoothing harder
        // takes more control points, not fewer.
        let options = StudyOptions {
            tolerance: 1e-9,
            max_control_points: 16,
            ..StudyOptions::default()
        };
        assert!(matches!(
            fit_local(&patch, &options),
            Err(Skip::ToleranceNotReached { .. })
        ));
    }

    #[test]
    fn a_fit_asked_for_a_smoother_weight_is_not_made_with_a_lighter_one() {
        let (mesh, count) = plate_top(24, 18);
        let patch = LocalPatch::new(&mesh, &all(count));
        // The lightest weight that reaches the tolerance is the fit, unless the options start from a heavier one.
        assert_eq!(
            fit_local(&patch, &StudyOptions::default())
                .expect("fits")
                .fairness,
            FAIRNESS[0]
        );
        for &weight in &FAIRNESS[1..] {
            let options = StudyOptions {
                min_fairness: weight,
                ..StudyOptions::default()
            };
            assert_eq!(fit_local(&patch, &options).expect("fits").fairness, weight);
        }
    }

    /// A strip 20 by 6 over `height(x)` in `cells` columns, as a patch, and the run of its outline along `y = 0` that a
    /// tangent contact leaves as chords: every fourth vertex of the rim.
    fn strip(height: impl Fn(f64) -> f64, cells: usize) -> (LocalPatch, Edge) {
        let (positions, triangles) = grid(cells, 6, |u, v| [20.0 * u, 6.0 * v, height(20.0 * u)]);
        let patch = LocalPatch::new(&mesh_of(&positions, &triangles), &all(triangles.len()));
        let rim = (0..=cells / 4).map(|i| (4 * i * 7) as u32).collect();
        let run = Edge {
            vertices: rim,
            face: Some(1),
            shape: EdgeShape::Chords(Kept::Tangent(1.0)),
            chords: 0.05,
        };
        (patch, run)
    }

    /// The largest distance of the points of the chords of `run`, between the points that are fitted to, from the surface.
    fn chords_off(patch: &LocalPatch, fit: &PatchFit, run: &Edge) -> f64 {
        let mut worst: f64 = 0.0;
        for w in run.vertices.windows(2) {
            let (a, b) = (w[0] as usize, w[1] as usize);
            for k in 0..8 {
                let s = (2.0 * f64::from(k) + 1.0) / 16.0;
                let h = lerp2(fit.uv[a], fit.uv[b], s);
                let x = lerp(patch.positions[a], patch.positions[b], s);
                worst = worst.max(fit.surface.nearest(x, h[0], h[1]).2);
            }
        }
        worst
    }

    #[test]
    fn a_surface_that_leaves_a_chord_that_stays_is_made_to_follow_it() {
        // Whatever keeps the run as chords: a tangent plane, no cut found, or nothing flat across (another patch).
        for kept in [Kept::Tangent(1.0), Kept::NoCut, Kept::NoPlane] {
            made_to_follow(kept);
        }
    }

    fn made_to_follow(kept: Kept) {
        let (patch, mut run) = strip(|_| 0.0, 20);
        run.shape = EdgeShape::Chords(kept);
        let options = StudyOptions::default();
        let mut fit = fit_local(&patch, &options).expect("fits");
        // Pushed off the plane in the middle, as a surface fitted through sparse vertices wanders between them.
        for p in &mut fit.surface.points {
            p[2] -= 0.05 * (-((p[0] - 10.0) / 4.0).powi(2)).exp();
        }
        let before = chords_off(&patch, &fit, &run);
        assert!(before > 0.01, "{before}");
        let mut points = Vec::new();
        let better = follow_chords(
            &patch,
            &fit,
            std::slice::from_ref(&run),
            &mut points,
            &options,
            true,
        )
        .expect("the chords are on the true surface");
        // Seven points to a chord at most, on the chords, and the surface is within the tolerance of the vertices
        // and within five of the chords, between the points that it was fitted to as well.
        assert!(
            !points.is_empty() && points.len() <= 7 * 5,
            "{}",
            points.len()
        );
        assert!(points.iter().all(|p| p.0[1] == 0.0 && p.0[2] == 0.0));
        assert!(better.checks.vertices.max <= options.tolerance);
        let after = chords_off(&patch, &better, &run);
        assert!(
            after < CHORD_FACTOR * options.tolerance,
            "{after} from {before}"
        );
        // Nothing is new the second time: the points that are on the surface now are not fitted to again.
        assert!(
            follow_chords(
                &patch,
                &better,
                std::slice::from_ref(&run),
                &mut points,
                &options,
                true
            )
            .is_none()
        );
        // The chords against no plane are left alone unless they are asked for.
        if matches!(kept, Kept::NoPlane) {
            let mut fresh = Vec::new();
            let runs = std::slice::from_ref(&run);
            let alone = follow_chords(&patch, &fit, runs, &mut fresh, &options, false);
            assert!(alone.is_none() && fresh.is_empty());
        }
    }

    #[test]
    fn chords_that_the_vertices_contradict_are_not_followed() {
        // The rim is a sine whose vertices are every half unit: the chords between every fourth of them are off the
        // surface that all the vertices make by their sag (0.017), which no surface that passes through the vertices
        // can follow to five tolerances.
        let (patch, run) = strip(|x| 0.3 * (x / 3.0).sin(), 40);
        let options = StudyOptions::default();
        let fit = fit_local(&patch, &options).expect("fits");
        assert!(chords_off(&patch, &fit, &run) > 0.01);
        assert!(
            follow_chords(
                &patch,
                &fit,
                std::slice::from_ref(&run),
                &mut Vec::new(),
                &options,
                true
            )
            .is_none()
        );
    }

    #[test]
    fn a_patch_with_no_chord_to_follow_is_the_fit_and_the_outline_it_always_was() {
        // The walls of the plate: its rim is a cut or chords within the tolerance, never a tangent contact.
        let (mesh, count) = plate_top(36, 27);
        let patch = LocalPatch::new(&mesh, &all(count));
        let across = |from: u32, to: u32| -> Option<(usize, Plane)> {
            let (a, b) = (mesh.vertices[from as usize], mesh.vertices[to as usize]);
            [(0, 0.0, 0), (0, 40.0, 1), (1, 0.0, 2), (1, 30.0, 3)]
                .into_iter()
                .find(|&(axis, at, _)| a[axis] == at && b[axis] == at)
                .map(|(axis, at, face)| {
                    let (mut point, mut normal) = ([0.0; 3], [0.0; 3]);
                    (point[axis], normal[axis]) = (f64::from(at), 1.0);
                    (face, Plane { point, normal })
                })
        };
        let options = StudyOptions::default();
        let plain = fit_local(&patch, &options).expect("fits");
        let edges = outline_edges(
            &patch,
            &plain.surface,
            &plain.uv,
            &across,
            options.tolerance,
        );
        assert!(
            edges
                .iter()
                .all(|e| !matches!(e.shape, EdgeShape::Chords(Kept::Tangent(_) | Kept::NoCut)))
        );
        let (fit, again) = fit_with_edges(&patch, &options, &across).expect("fits");
        assert_eq!(fit.surface.to_bytes(), plain.surface.to_bytes());
        assert_eq!(again, edges);
    }

    #[test]
    fn a_study_keeps_the_fit_that_a_writer_would_make_again() {
        let (mesh, count) = plate_top(30, 22);
        let (triangles, options) = (all(count), StudyOptions::default());
        let across = |_: u32, _: u32| -> Option<(usize, Plane)> { None };
        let study = study_patch_across(&mesh, &triangles, count, &options, Some(&across));
        let kept = study
            .fitted
            .as_deref()
            .expect("a fitted patch with an outline");
        let patch = LocalPatch::new(&mesh, &triangles);
        let (fit, edges) = fit_with_edges(&patch, &options, &across).expect("fits");
        assert_eq!(kept.0.surface.to_bytes(), fit.surface.to_bytes());
        assert_eq!(kept.1, edges);
        // With nothing said about what lies across the outline there are no runs, and nothing is kept.
        assert!(
            study_patch(&mesh, &triangles, count, &options)
                .fitted
                .is_none()
        );
    }

    #[test]
    fn the_same_patch_gives_the_same_report_and_the_same_surface() {
        let (mesh, count) = plate_top(30, 22);
        let options = StudyOptions::default();
        let (a, b) = (
            study_patch(&mesh, &all(count), count, &options),
            study_patch(&mesh, &all(count), count, &options),
        );
        assert_eq!(a, b);
        let patch = LocalPatch::new(&mesh, &all(count));
        let (x, y) = (
            fit_local(&patch, &options).expect("fits"),
            fit_local(&patch, &options).expect("fits"),
        );
        assert_eq!(x.surface.to_bytes(), y.surface.to_bytes());
        // The same triangles in another order are another input: the sums of the map are added in
        // another order, so the numbers agree to rounding, not to the last bit (the survey always
        // lists a patch in ascending order).
        let mut reversed = all(count);
        reversed.reverse();
        let c = study_patch(&mesh, &reversed, count, &options);
        let (Outcome::Fitted(p), Outcome::Fitted(q)) = (&a.outcome, &c.outcome) else {
            panic!("fitted");
        };
        assert_eq!(p.control_points, q.control_points);
        assert!((p.checks.vertices.max - q.checks.vertices.max).abs() < 1e-8);
    }
}
