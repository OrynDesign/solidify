// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! B-spline surface patches for the free-form regions that no recogniser takes: a study.
//!
//! After every analytic recogniser has had its turn, a real model still has regions that are
//! smooth but are no standard surface (a fillet along a curved edge, a sculpted hull). The
//! file writes each of their triangles as a face of its own, about 850 bytes each. A CAD holds
//! such a region as a few trimmed B-spline faces. This module finds out, for a patch of such
//! triangles, what a bicubic B-spline surface fitted to its vertices would be: how many control
//! points it takes for a stated distance of the vertices from it, how far it is from the
//! triangles between the vertices, and how many bytes the file would lose. **It writes nothing
//! and changes no output**: the answer is a report ([`study_patch`], [`survey`]).
//!
//! The method, the measurements behind it and the plan are in `doc/design/nurbs-design.md`. In short: a
//! least-squares conformal map ([`param`]) flattens the patch, a least-squares fit
//! ([`fit`]) with knots inserted where the error is largest follows it, and [`check`] measures
//! the result in both directions. Everything is `+ - * /`, comparisons and square roots with fixed
//! loop orders and bounds, so the same input gives the same bytes every time.

mod boundary;
mod check;
mod fit;
mod param;
#[cfg(test)]
mod real;
mod study;
pub(crate) mod surface;
mod survey;
#[cfg(test)]
pub(crate) mod testing;

// What the B-rep, the STEP writer and `nurbs_faces.rs` need of the library: the surface type and its degree, the fit of
// one patch with the runs of its outline, the check in both directions, and the flat face across every edge of an outline.
pub(crate) use boundary::Plane;
pub(crate) use check::check_at_the_knots;
pub(crate) use study::{FAIRNESS, LocalPatch, MAX_OFFSET, fit_with_edges};
pub(crate) use surface::{BSplineSurface, DEGREE, MOST_POINTS};
pub(crate) use survey::{
    Reach, Shape, claim_faces, cut_region, faces_across, plane_faces, plane_of, wall_faces,
};

pub use boundary::{BoundaryStudy, Curve, Edge, EdgeShape, Kept};
pub use check::{Checks, Distances};
pub use study::{
    BYTES_PER_CONTROL_POINT, BYTES_PER_FACE, BYTES_PER_LOOP_EDGE, BYTES_PER_SURFACE, Fit, Outcome,
    PatchStudy, Skip, StudyOptions, study_patch,
};
pub use survey::{Survey, SurveyPatch, SurveyTotals, candidates, faces_of, survey};
