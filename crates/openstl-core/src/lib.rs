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
pub mod stl;
pub mod validate;

#[cfg(test)]
mod testutil;

pub use convert::{LoadedModel, export, load, load_as};
pub use error::{Error, Result};
pub use format::{InputFormat, OutputFormat};
pub use mesh::{Mesh, MeshBuilder};
pub use stl::{ParsedStl, StlKind};
pub use validate::{MeshReport, analyze};
