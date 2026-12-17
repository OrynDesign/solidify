// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! 3MF reader: the 3D Manufacturing Format, a ZIP package of XML parts.
//!
//! 3MF is the successor of STL in 3D printing and, unlike STL, it makes promises
//! that suit a conversion to a solid: the meshes of the objects that are part of
//! the model must be closed, consistently oriented and outward-facing, they come
//! with their unit, and each object says where it stands (a transform).
//!
//! What this reader does with a package:
//!
//! 1. finds the model part through the package relationships (`_rels/.rels`);
//! 2. reads it, and the parts of other files that it refers to (the production
//!    extension, which slicers such as Bambu Studio and OrcaSlicer use to keep
//!    each object in a file of its own);
//! 3. follows the items of the `<build>` and the components inside objects,
//!    collecting every mesh that is placed, with the transform that places it;
//! 4. [`parse`] **accepts exactly one**: a file that places several objects is refused,
//!    with the number found (and must never be merged silently); [`parse_objects`]
//!    hands over each build item as an object of its own, with its name and part
//!    number (an item whose object is made of components is one object of several
//!    shells, the meshes of its components not welded to one another; the same
//!    object placed twice is two objects). Objects that are not part of the model
//!    (supports, surfaces), items marked as not printable and the parts of an object
//!    that a slicer says are only modifiers or supports (see `slicer.rs`) are left out
//!    and said so; so are objects with no triangles; a negative volume (a cut that
//!    the slicer applies when it slices) is refused by name;
//! 5. applies the transform in `f64`, turns the winding round if the transform is
//!    a mirror, and hands over a [`Mesh`](crate::Mesh) and the declared unit.
//!
//! The numbers are never scaled by the unit: it is only reported, and the
//! interfaces preselect it. Colours, materials, textures, names, thumbnails and the
//! settings of the slicers are ignored (but for the one thing above). A package
//! that *requires* an extension that would change the solid (beam lattices, boolean
//! operations, slices, displacement, volumetric data, encryption) is refused by name.

mod model;
mod slicer;
pub(crate) mod zip;

use std::fs;
use std::path::Path;

use crate::objects::{MAX_OBJECTS, ParsedObjects, ReadObject, too_many};
use crate::{Error, InputFormat, LengthUnit, Mesh, MeshBuilder, Result, Warning, position};
use model::{Budget, Content, IDENTITY, Part, Transform, apply, determinant, then};
use slicer::{Hints, Kind, LeftOut};
use zip::Archive;

/// The part that holds the model when the package does not say.
const DEFAULT_MODEL: &str = "3D/3dmodel.model";
/// The largest `.rels` part that is read.
const MAX_RELS_BYTES: u64 = 1 << 20;
/// How deep components may place objects inside objects.
const MAX_DEPTH: usize = 32;
/// How many placed meshes are followed before the object tree is called too large.
const MAX_INSTANCES: usize = 100_000;
/// How many objects of the tree are visited before it is called too large (components
/// that point at components that point at components can multiply without end).
const MAX_VISITS: usize = 1_000_000;
/// How many different parts of a package are read.
const MAX_PARTS: usize = 1000;

/// Result of reading a 3MF file.
#[derive(Debug)]
pub struct Parsed3mf {
    /// Triangles with welded vertices.
    pub mesh: Mesh,
    /// The unit the file declares for its numbers (millimetres when it says nothing,
    /// as the specification demands).
    pub unit: Option<LengthUnit>,
    /// Non-fatal oddities found while reading.
    pub warnings: Vec<Warning>,
}

/// Reads and parses the 3MF file at `path`.
pub fn read_file(path: &Path) -> Result<Parsed3mf> {
    let bytes = fs::read(path).map_err(|e| Error::io(path, e))?;
    parse(&bytes)
}

/// Parses 3MF data held in memory.
pub fn parse(bytes: &[u8]) -> Result<Parsed3mf> {
    let archive = Archive::open(bytes).map_err(invalid)?;
    let (package, placed, mut skipped) = read_build(&archive)?;
    let unit = package.parts[0].unit;

    let instances: Vec<Instance> = placed.iter().flat_map(|p| p.instances.clone()).collect();
    let instance = match instances.len() {
        0 => return Err(nothing_placed(skipped)),
        1 => &instances[0],
        found => {
            return Err(Error::SeveralObjects {
                format: InputFormat::ThreeMf,
                found,
            });
        }
    };

    // PrusaSlicer's volumes that are modifiers or supports are triangles of the mesh of the
    // object (a cut is no use to a reader that does not slice).
    let left_out = package.left_out_of(instance);
    if left_out.has_cut {
        return Err(cut());
    }
    let volumes = left_out.volumes;
    skipped += volumes;
    let mut warnings = Vec::new();
    if skipped > 0 {
        warnings.push(Warning::SkippedObjects(skipped));
    }

    let mesh = package.mesh_of(std::slice::from_ref(instance), &[left_out])?;
    if mesh.triangle_count() == 0 {
        return Err(invalid(no_triangles(volumes)));
    }
    Ok(Parsed3mf {
        mesh,
        unit: Some(unit),
        warnings,
    })
}

/// Reads the 3MF file at `path` as the objects it places (see [`parse_objects`]).
pub fn read_objects(path: &Path) -> Result<ParsedObjects> {
    let bytes = fs::read(path).map_err(|e| Error::io(path, e))?;
    parse_objects(&bytes)
}

/// Parses 3MF data held in memory as the objects the build places: one for each build item that
/// is part of the model, in the order of the build, each with the name and the part number it has
/// in the file. An item whose object is made of components is one object whose meshes (one for
/// each component, however deep) are shells of its own, not welded to one another. An object with
/// no triangles is left out and counted in a warning; so are the ones that are not part of the
/// model (see [`parse`]). At most [`MAX_OBJECTS`] are read.
///
/// # Errors
/// What [`parse`] refuses, but for several objects; more than [`MAX_OBJECTS`] objects.
pub fn parse_objects(bytes: &[u8]) -> Result<ParsedObjects> {
    let archive = Archive::open(bytes).map_err(invalid)?;
    let (package, placed, mut skipped) = read_build(&archive)?;
    if placed.len() > MAX_OBJECTS {
        return Err(too_many(InputFormat::ThreeMf, placed.len()));
    }
    if placed.is_empty() {
        return Err(nothing_placed(skipped));
    }

    let mut objects = Vec::with_capacity(placed.len());
    let (mut empty, mut volumes) = (0, 0);
    for item in placed {
        let left_outs: Vec<LeftOut> = item
            .instances
            .iter()
            .map(|instance| package.left_out_of(instance))
            .collect();
        if left_outs.iter().any(|left_out| left_out.has_cut) {
            return Err(cut());
        }
        volumes += left_outs
            .iter()
            .map(|left_out| left_out.volumes)
            .sum::<usize>();
        let mesh = package.mesh_of(&item.instances, &left_outs)?;
        if mesh.triangle_count() == 0 {
            empty += 1;
            continue;
        }
        objects.push(ReadObject {
            mesh,
            name: item.name,
            part_number: item.part_number,
        });
    }
    if objects.is_empty() {
        return Err(invalid(no_triangles(volumes)));
    }
    skipped += volumes;
    let mut warnings = Vec::new();
    if skipped > 0 {
        warnings.push(Warning::SkippedObjects(skipped));
    }
    if empty > 0 {
        warnings.push(Warning::EmptyObjects(empty));
    }
    Ok(ParsedObjects {
        objects,
        unit: Some(package.parts[0].unit),
        warnings,
    })
}

/// Reads the model of the package and follows the build: what the items place.
fn read_build<'a>(archive: &'a Archive<'a>) -> Result<(Package<'a>, Vec<Placed>, usize)> {
    let root = root_part(archive)?;
    let mut package = Package {
        archive,
        parts: Vec::new(),
        names: Vec::new(),
        budget: Budget::default(),
        visits: 0,
        placed_meshes: 0,
        hints: Hints::of(archive),
    };
    package.load(&root)?;

    let items: Vec<_> = package.parts[0]
        .items
        .iter()
        .map(|item| {
            (
                item.object,
                item.path.clone(),
                item.transform,
                item.printable,
                item.partnumber.clone(),
            )
        })
        .collect();
    if items.is_empty() {
        return Err(invalid(
            "the `<build>` has no items, so there is nothing to convert",
        ));
    }
    let (mut placed, mut skipped) = (Vec::new(), 0);
    for (object, path, transform, printable, partnumber) in items {
        // What a slicer keeps on the plate but does not print is not the model.
        if !printable {
            skipped += 1;
            continue;
        }
        let part = match path {
            Some(path) => package.load(&path)?,
            None => 0,
        };
        let mut instances = Vec::new();
        package.collect(part, object, transform, 0, &mut instances, &mut skipped)?;
        if instances.is_empty() {
            continue;
        }
        let found = &package.parts[part].objects[&object];
        placed.push(Placed {
            name: found.name.clone(),
            part_number: partnumber.or_else(|| found.partnumber.clone()),
            instances,
        });
    }
    Ok((package, placed, skipped))
}

/// Why nothing is placed: the build holds only what is not the model, or no triangles.
fn nothing_placed(skipped: usize) -> Error {
    if skipped > 0 {
        return invalid(
            "the build holds only supports, helper objects and items that are not printable, \
             no object of the model",
        );
    }
    invalid("the file contains no triangles")
}

/// The words for a model whose objects have no triangles: with modifiers and supports left out
/// (`volumes` of them) or without.
fn no_triangles(volumes: usize) -> &'static str {
    if volumes > 0 {
        "the file contains no triangles once its modifiers and supports are left out"
    } else {
        "the file contains no triangles"
    }
}

fn invalid(detail: impl Into<String>) -> Error {
    Error::invalid(InputFormat::ThreeMf, detail)
}

/// The refusal of a negative volume: a shape that the slicer subtracts from the object. The file
/// holds the shape and the cut apart, and the slicer makes the cut when it slices.
fn cut() -> Error {
    Error::UnsupportedFeature {
        format: InputFormat::ThreeMf,
        feature: "negative volumes (shapes that the slicer subtracts from the object: a cut \
                  that it makes only when it slices)"
            .into(),
    }
}

/// The name of the model part: the target of the `3dmodel` relationship of the
/// package, or `3D/3dmodel.model` when the package has no relationships.
fn root_part(archive: &Archive<'_>) -> Result<String> {
    if let Some(rels) = archive.find("_rels/.rels") {
        let bytes = archive.read_to_vec(rels, MAX_RELS_BYTES).map_err(invalid)?;
        if let Some(target) = model::model_relationship(&bytes)? {
            return Ok(target);
        }
    }
    if archive.find(DEFAULT_MODEL).is_some() {
        return Ok(DEFAULT_MODEL.into());
    }
    Err(invalid("the package has no 3D model part"))
}

/// A mesh object that the build places: which part and object, and the transform
/// that takes its coordinates to the world.
#[derive(Clone)]
struct Instance {
    part: usize,
    object: u32,
    transform: Transform,
}

/// What a build item places: an object of the file, with its name and part number, and the meshes
/// it is made of (one, or a mesh for each component).
struct Placed {
    name: Option<String>,
    part_number: Option<String>,
    instances: Vec<Instance>,
}

/// The parts of the package that have been read.
struct Package<'a> {
    archive: &'a Archive<'a>,
    /// Index 0 is the root model.
    parts: Vec<Part>,
    /// The names the parts were asked for, in the same order, lower-cased.
    names: Vec<String>,
    budget: Budget,
    /// How many objects of the tree have been visited.
    visits: usize,
    /// How many meshes the build places, instances of one object counted each time.
    placed_meshes: usize,
    /// What the settings files of the slicers say about the parts that are not the shape.
    hints: Hints,
}

impl Package<'_> {
    /// The index of the part called `name`, reading it first if it is new.
    fn load(&mut self, name: &str) -> Result<usize> {
        let key = name.trim_start_matches('/').to_ascii_lowercase();
        if let Some(index) = self.names.iter().position(|known| *known == key) {
            return Ok(index);
        }
        if self.parts.len() >= MAX_PARTS {
            return Err(invalid(format!(
                "the package refers to more than {MAX_PARTS} model parts"
            )));
        }
        let entry = self
            .archive
            .find(name)
            .ok_or_else(|| invalid(format!("the package has no part `{name}`")))?;
        let stream = self.archive.open_entry(entry).map_err(invalid)?;
        let part = model::read_part(stream, &mut self.budget)?;
        // Parts in other units would need scaling, which Solidify never does.
        if let Some(root) = self.parts.first()
            && root.unit != part.unit
        {
            return Err(Error::UnsupportedFeature {
                format: InputFormat::ThreeMf,
                feature: format!(
                    "model parts in different units (`{name}` is in {}, the model in {})",
                    part.unit.name(),
                    root.unit.name()
                ),
            });
        }
        self.parts.push(part);
        self.names.push(key);
        Ok(self.parts.len() - 1)
    }

    /// Follows `object` of `part`, placed by `transform`: a mesh is an instance,
    /// components are followed, objects that are not of the model are counted.
    fn collect(
        &mut self,
        part: usize,
        object: u32,
        transform: Transform,
        depth: usize,
        instances: &mut Vec<Instance>,
        skipped: &mut usize,
    ) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(invalid(
                "components are nested too deeply (does an object contain itself?)",
            ));
        }
        self.visits += 1;
        if self.visits > MAX_VISITS {
            return Err(invalid("the objects place each other too many times"));
        }
        let Some(found) = self.parts[part].objects.get(&object) else {
            return Err(invalid(format!(
                "the model refers to object {object}, which does not exist"
            )));
        };
        if !found.is_model {
            *skipped += 1;
            return Ok(());
        }
        match &found.content {
            Content::Mesh(_) => {
                if self.placed_meshes >= MAX_INSTANCES {
                    return Err(invalid(format!(
                        "the build places more than {MAX_INSTANCES} objects"
                    )));
                }
                self.placed_meshes += 1;
                instances.push(Instance {
                    part,
                    object,
                    transform,
                });
                Ok(())
            }
            Content::Components(list) => {
                let list = list.clone();
                for component in list {
                    // A part that Bambu Studio or OrcaSlicer says is a modifier or a support is
                    // left out; a cut is refused.
                    match self.hints.parts.get(&(object, component.object)) {
                        Some(Kind::Cut) => return Err(cut()),
                        Some(Kind::Helper) => {
                            *skipped += 1;
                            continue;
                        }
                        _ => {}
                    }
                    let child_part = match &component.path {
                        Some(path) => self.load(path)?,
                        None => part,
                    };
                    let placed = then(&component.transform, &transform);
                    self.collect(
                        child_part,
                        component.object,
                        placed,
                        depth + 1,
                        instances,
                        skipped,
                    )?;
                }
                Ok(())
            }
            Content::Nothing => Err(invalid(format!(
                "object {object} has neither a mesh nor components"
            ))),
        }
    }

    /// The triangles of the object of `instance` that a slicer says are not its shape
    /// (PrusaSlicer's volumes: modifiers and supports; only in the root model).
    fn left_out_of(&self, instance: &Instance) -> LeftOut {
        match &self.parts[instance.part].objects[&instance.object].content {
            Content::Mesh(data) if instance.part == 0 => {
                self.hints.left_out(instance.object, data.triangles.len())
            }
            _ => LeftOut::default(),
        }
    }

    /// The mesh of an object made of `instances` (one for a mesh object, one for each component of
    /// an assembly): their numbers turned, scaled and mirrored by their transforms in `f64`, and,
    /// when a transform is a mirror, its triangles turned round so that they still face outwards.
    /// The triangles in `left_outs` (one for each instance) are not part of it. The meshes of the
    /// instances are not welded to one another.
    ///
    /// Where the build puts the object is NOT added to the numbers before they are rounded to
    /// `f32` (that would round a coordinate of 20 at 128 mm from the origin to steps of 1.5e-5):
    /// the translation of the transform is kept apart as an exact `f64`, with the round centre
    /// that is taken off a mesh that stands far from its own origin (see `position.rs`), in
    /// [`Mesh::offset`]. The object is recognised in its own frame, from small numbers, and the
    /// faces are moved to where the build puts it when they are written. With several instances
    /// the frame is that of the first one: the others are moved by how far they stand from it.
    fn mesh_of(&self, instances: &[Instance], left_outs: &[LeftOut]) -> Result<Mesh> {
        let first = instances[0].transform;
        let translation = [first[9], first[10], first[11]];
        // Every instance in the frame of the object, in `f64`, with the corners its triangles use.
        let mut placed = Vec::with_capacity(instances.len());
        for (instance, left_out) in instances.iter().zip(left_outs) {
            let Content::Mesh(data) = &self.parts[instance.part].objects[&instance.object].content
            else {
                unreachable!("an instance is a mesh");
            };
            let determinant = determinant(&instance.transform);
            if determinant == 0.0 || !determinant.is_finite() {
                return Err(invalid(
                    "the transform of the object flattens it or is not a number",
                ));
            }
            let transform = &instance.transform;
            let apart: [f64; 3] = std::array::from_fn(|i| transform[9 + i] - translation[i]);
            let identity = transform[..9] == IDENTITY[..9];
            let mut turn = *transform;
            turn[9..].fill(0.0);

            // The corners that the triangles of the object use (the triangles that are left out
            // have corners of their own, which must not move the centre).
            let mut used = vec![false; data.vertices.len()];
            let mut position = 0;
            for (index, triangle) in data.triangles.iter().enumerate() {
                if !left_out.contains(index, &mut position) {
                    for &corner in triangle {
                        used[corner as usize] = true;
                    }
                }
            }
            let own: Vec<[f64; 3]> = data
                .vertices
                .iter()
                .zip(&used)
                .map(|(&vertex, &used)| match (used, identity) {
                    (false, _) => [0.0; 3],
                    (true, true) => vertex,
                    (true, false) => apply(&turn, vertex),
                })
                .map(|point| {
                    if apart == [0.0; 3] {
                        point
                    } else {
                        std::array::from_fn(|i| point[i] + apart[i])
                    }
                })
                .collect();
            placed.push((data, left_out, determinant < 0.0, used, own));
        }
        let centre = position::bounds(placed.iter().flat_map(|(_, _, _, used, own)| {
            own.iter()
                .zip(used)
                .filter_map(|(point, &used)| used.then_some(*point))
        }))
        .map_or([0.0; 3], |(low, high)| position::round_centre(low, high));

        let mut mesh: Option<Mesh> = None;
        for (data, left_out, mirrored, used, own) in &placed {
            let narrow: Vec<[f32; 3]> = own
                .iter()
                .map(|point| std::array::from_fn(|i| (point[i] - centre[i]) as f32))
                .collect();
            if narrow
                .iter()
                .zip(used)
                .any(|(point, &used)| used && !point.iter().all(|c| c.is_finite()))
            {
                return Err(invalid("a coordinate is too large for a 32-bit number"));
            }
            let mut builder = MeshBuilder::with_capacity(data.triangles.len());
            let mut position = 0;
            for (index, &[a, b, c]) in data.triangles.iter().enumerate() {
                if left_out.contains(index, &mut position) {
                    continue;
                }
                let (a, b, c) = (narrow[a as usize], narrow[b as usize], narrow[c as usize]);
                builder.push_triangle(if *mirrored { [a, c, b] } else { [a, b, c] });
            }
            match &mut mesh {
                None => mesh = Some(builder.finish()),
                Some(all) => all.append(builder.finish()),
            }
        }
        let mut mesh = mesh.expect("an object has an instance");
        mesh.offset = std::array::from_fn(|i| translation[i] + centre[i]);
        Ok(mesh)
    }
}

#[cfg(test)]
mod slicer_tests;
#[cfg(test)]
mod tests;
