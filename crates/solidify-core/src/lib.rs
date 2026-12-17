// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Core library of **Solidify**.
//!
//! It turns triangle meshes (STL, 3MF, OBJ, PLY) into CAD data that can be opened and
//! edited in commercial CAD tools. The library is shared by the command-line
//! tool and the GUI. Its only dependencies are the pure-Rust decompressor and
//! XML reader that 3MF needs (see `Cargo.toml`).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod bands;
pub mod batch;
mod blend;
mod blend_surface;
mod brep;
mod chords;
mod contact;
pub mod convert;
mod crossing;
mod curved;
mod cylinder;
pub mod error;
mod extrusion;
mod fit;
pub mod format;
pub mod inspect;
pub mod mesh;
mod nesting;
pub mod nurbs;
mod nurbs_faces;
pub mod obj;
pub mod objects;
mod planar;
pub mod ply;
mod polygon;
mod position;
mod precision;
mod regular;
pub mod repair;
mod shapes;
pub mod solid;
mod spline;
pub mod step;
pub mod stl;
mod strip_tori;
pub mod threemf;
mod topology;
mod unify;
pub mod unit;
pub mod validate;
pub mod warning;
pub mod zipwrite;

#[cfg(test)]
mod testutil;

pub use convert::{
    ExportOptions, ExportReport, FaceMode, LoadedModel, export, export_together, export_with,
    export_with_fit, load, load_as, remove_unfinished_temporary_files,
};
pub use error::{Error, Result};
pub use format::{InputFormat, OutputFormat, format_distance, human_size};
pub use inspect::{Analysis, FaceKind, analyse, analyse_for_nurbs, analyse_with_fit};
pub use mesh::{Mesh, MeshBuilder};
pub use nurbs_faces::NurbsReport;
pub use obj::ParsedObj;
pub use objects::{ObjectFile, ObjectInfo, Objects, load_objects, load_objects_as};
pub use ply::ParsedPly;
pub use repair::{Repaired, Repairs, repair};
pub use solid::{Blocker, Solid, blockers as export_blockers, prepare};
pub use stl::{ParsedStl, StlKind};
pub use threemf::Parsed3mf;
pub use unit::LengthUnit;
pub use validate::{Issue, MeshReport, analyze, format_number};
pub use warning::Warning;
