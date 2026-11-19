// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Viewing logic of **Solidify**.
//!
//! Everything needed to look at a model that does not depend on a GUI toolkit
//! or on OpenGL: an orbit camera and the matrices that describe it. Drawing is
//! done by the front end.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod camera;

pub use camera::{Camera, UpAxis};
