//! STEP (ISO 10303-21) export.
//!
//! The file is written directly as text, without a CAD kernel. The structure is
//! the one CAD systems produce for a solid part (AP214: product, shape
//! representation, `MANIFOLD_SOLID_BREP` made of `ADVANCED_FACE`s on planes with
//! shared edges), so other tools read it as an ordinary solid.

pub mod format;
mod writer;

#[cfg(test)]
pub(crate) mod testkit;
#[cfg(test)]
mod void_tests;

pub(crate) use writer::write_brep;
pub use writer::{StepOptions, StepStats, write_step};
