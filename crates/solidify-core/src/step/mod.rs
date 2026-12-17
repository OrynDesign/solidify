// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! STEP (ISO 10303-21) export.
//!
//! The file is written directly as text, without a CAD kernel. The structure is
//! the one CAD systems produce for a solid part (AP214: product, shape
//! representation, `MANIFOLD_SOLID_BREP` made of `ADVANCED_FACE`s on planes with
//! shared edges), so other tools read it as an ordinary solid.

mod edges;
mod faces;
pub mod format;
mod shells;
mod sink;
mod writer;

#[cfg(test)]
mod legacy;
#[cfg(test)]
mod nurbs_tests;
#[cfg(test)]
mod same;
#[cfg(test)]
pub(crate) mod testkit;
#[cfg(test)]
mod void_tests;

pub use writer::{Compact, StepOptions, StepStats, write_step};
pub(crate) use writer::{
    MIN_UNCERTAINTY, UNCERTAINTY_MARGIN, edge_mismatch, write_brep, write_breps,
};
