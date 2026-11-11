//! Core library of **openSTL**.
//!
//! It turns triangle meshes (STL) into CAD data that can be opened and edited
//! in commercial CAD tools. The library is shared by the command-line tool and
//! the GUI and has no external dependencies.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod convert;
pub mod error;
pub mod format;
pub mod mesh;
pub mod solid;
pub mod step;
pub mod stl;
mod topology;
pub mod unit;
pub mod validate;

#[cfg(test)]
mod testutil;

pub use convert::{ExportOptions, ExportReport, LoadedModel, export, load, load_as};
pub use error::{Error, Result};
pub use format::{InputFormat, OutputFormat, human_size};
pub use mesh::{Mesh, MeshBuilder};
pub use solid::{Solid, blockers as export_blockers, prepare};
pub use stl::{ParsedStl, StlKind};
pub use unit::LengthUnit;
pub use validate::{MeshReport, analyze};
