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

use super::check::{Checks, check};
use super::fit::{Settings, fit_adaptive};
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
    /// See `bytes_before`.
    pub bytes_after: u64,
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
    /// The triangles, numbered by the local vertices.
    pub triangles: Vec<[u32; 3]>,
    /// The local vertices on the boundary, in ascending order.
    pub boundary: Vec<u32>,
    pub boundary_edges: usize,
    pub loops: usize,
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
        let mut loops = 0;
        for start in 0..directed.len() {
            if used[start] {
                continue;
            }
            loops += 1;
            let first = directed[start].0;
            let mut at = start;
            loop {
                used[at] = true;
                let head = directed[at].1;
                if head == first {
                    break;
                }
                let low = directed.partition_point(|e| e.0 < head);
                match (low..directed.len())
                    .take_while(|&k| directed[k].0 == head)
                    .find(|&k| !used[k])
                {
                    Some(next) => at = next,
                    None => break,
                }
            }
        }
        LocalPatch {
            positions,
            triangles: tris,
            boundary,
            boundary_edges: directed.len(),
            loops,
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
pub(crate) struct PatchFit {
    pub surface: BSplineSurface,
    /// The parameters of the vertices on the surface (the trim of a later slice is made of them).
    #[cfg_attr(not(test), allow(dead_code))]
    pub uv: Vec<[f64; 2]>,
    pub rounds: usize,
    pub area_spread: f64,
    pub checks: Checks,
}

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
    let fitted = fit_adaptive(&uv, &patch.positions, &settings).ok_or(Skip::Unsolvable)?;
    if !fitted.reached {
        return Err(Skip::ToleranceNotReached {
            worst: fitted.distances.iter().copied().fold(0.0, f64::max),
            control_points: fitted.surface.nu * fitted.surface.nv,
        });
    }
    let checks = check(
        &fitted.surface,
        &fitted.uv,
        &patch.positions,
        &patch.triangles,
        &fitted.distances,
        options.check_samples,
    );
    if checks.off_mesh > options.max_off_mesh {
        return Err(Skip::OffTheMesh {
            fraction: checks.off_mesh,
            surface_to_mesh: checks.surface_to_mesh.max.max(checks.mesh_to_surface.max),
        });
    }
    Ok(PatchFit {
        area_spread: area_spread(&patch.positions, &patch.triangles, &fitted.uv),
        rounds: fitted.rounds,
        surface: fitted.surface,
        uv: fitted.uv,
        checks,
    })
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
    let patch = LocalPatch::new(mesh, triangles);
    let outcome = match fit_local(&patch, options) {
        Ok(fit) => {
            let control = (fit.surface.nu * fit.surface.nv) as u64;
            Outcome::Fitted(Fit {
                control_points: [fit.surface.nu, fit.surface.nv],
                rounds: fit.rounds,
                area_spread: fit.area_spread,
                checks: fit.checks,
                bytes_before: faces as u64 * BYTES_PER_FACE,
                bytes_after: control * BYTES_PER_CONTROL_POINT
                    + patch.boundary_edges as u64 * BYTES_PER_LOOP_EDGE
                    + BYTES_PER_SURFACE,
            })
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::nurbs::testing::{annulus, bump, grid, mesh_of};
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

    /// The top of a test plate 40 by 30: a grid of nodes moved a little in the plane, every vertex
    /// on the true surface `bump`.
    fn plate_top(nx: usize, ny: usize) -> (crate::Mesh, usize) {
        let (positions, triangles) = grid(nx, ny, |u, v| {
            let x = 40.0 * u + 0.35 * (1.0 - (2.0 * u - 1.0).powi(2)) * (17.0 * v + 3.0 * u).sin();
            let y = 30.0 * v + 0.35 * (1.0 - (2.0 * v - 1.0).powi(2)) * (13.0 * u).cos();
            [x, y, bump(x, y, 40.0, 30.0)]
        });
        (mesh_of(&positions, &triangles), triangles.len())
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
