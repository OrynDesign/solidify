//! Core library of **openSTL**.
//!
//! It turns triangle meshes (STL) into CAD data that can be opened and edited
//! in commercial CAD tools. The library is shared by the command-line tool and
//! the GUI and has no external dependencies.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod bands;
mod brep;
pub mod convert;
mod crossing;
mod curved;
mod cylinder;
pub mod error;
mod extrusion;
pub mod format;
pub mod mesh;
mod planar;
mod regular;
pub mod repair;
mod shapes;
pub mod solid;
mod spline;
pub mod step;
pub mod stl;
mod topology;
pub mod unit;
pub mod validate;
pub mod warning;

#[cfg(test)]
mod testutil;

pub use convert::{
    ExportOptions, ExportReport, FaceMode, LoadedModel, export, export_with, load, load_as,
};
pub use error::{Error, Result};
pub use format::{InputFormat, OutputFormat, format_distance, human_size};
pub use mesh::{Mesh, MeshBuilder};
pub use repair::{Repaired, Repairs, repair};
pub use solid::{Blocker, Solid, blockers as export_blockers, prepare};
pub use stl::{ParsedStl, StlKind};
pub use unit::LengthUnit;
pub use validate::{Issue, MeshReport, analyze, format_number};
pub use warning::Warning;
