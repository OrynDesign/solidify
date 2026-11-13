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
//! 4. **accepts exactly one**: a file that places several objects is refused, with
//!    the number found, because merging them is not supported yet (and must never
//!    happen silently); objects that are not part of the model (supports,
//!    surfaces) are left out and said so;
//! 5. applies the transform in `f64`, turns the winding round if the transform is
//!    a mirror, and hands over a [`Mesh`](crate::Mesh) and the declared unit.
//!
//! The numbers are never scaled by the unit: it is only reported, and the
//! interfaces preselect it. Colours, materials, textures, names and thumbnails
//! are ignored. A package that *requires* an extension that would change the solid
//! (beam lattices, boolean operations, slices, displacement, volumetric data,
//! encryption) is refused by name.

mod model;
pub(crate) mod zip;

use std::fs;
use std::path::Path;

use crate::{Error, InputFormat, LengthUnit, Mesh, MeshBuilder, Result, Warning};
use model::{Budget, Content, IDENTITY, Part, Transform, apply, determinant, then};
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
    let root = root_part(&archive)?;
    let mut package = Package {
        archive: &archive,
        parts: Vec::new(),
        names: Vec::new(),
        budget: Budget::default(),
        visits: 0,
    };
    package.load(&root)?;
    let unit = package.parts[0].unit;

    let mut instances = Vec::new();
    let mut skipped = 0;
    let items: Vec<_> = package.parts[0]
        .items
        .iter()
        .map(|item| (item.object, item.path.clone(), item.transform))
        .collect();
    if items.is_empty() {
        return Err(invalid(
            "the `<build>` has no items, so there is nothing to convert",
        ));
    }
    for (object, path, transform) in items {
        let part = match path {
            Some(path) => package.load(&path)?,
            None => 0,
        };
        package.collect(part, object, transform, 0, &mut instances, &mut skipped)?;
    }

    let mut warnings = Vec::new();
    if skipped > 0 {
        warnings.push(Warning::SkippedObjects(skipped));
    }
    let instance = match instances.len() {
        0 if skipped > 0 => {
            return Err(invalid(
                "the build holds only supports and helper objects, no object of the model",
            ));
        }
        0 => return Err(invalid("the file contains no triangles")),
        1 => &instances[0],
        found => {
            return Err(Error::SeveralObjects {
                format: InputFormat::ThreeMf,
                found,
            });
        }
    };

    let mesh = package.mesh_of(instance)?;
    if mesh.triangle_count() == 0 {
        return Err(invalid("the file contains no triangles"));
    }
    Ok(Parsed3mf {
        mesh,
        unit: Some(unit),
        warnings,
    })
}

fn invalid(detail: impl Into<String>) -> Error {
    Error::invalid(InputFormat::ThreeMf, detail)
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
struct Instance {
    part: usize,
    object: u32,
    transform: Transform,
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
        // Parts in other units would need scaling, which openSTL never does.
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
                if instances.len() >= MAX_INSTANCES {
                    return Err(invalid(format!(
                        "the build places more than {MAX_INSTANCES} objects"
                    )));
                }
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

    /// The mesh of `instance` in the world: its numbers moved by the transform in
    /// `f64` and rounded to `f32` once, and, when the transform is a mirror, the
    /// triangles turned round so that they still face outwards.
    fn mesh_of(&self, instance: &Instance) -> Result<Mesh> {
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
        let mirrored = determinant < 0.0;
        let identity = instance.transform == IDENTITY;

        let mut moved: Vec<[f32; 3]> = Vec::with_capacity(data.vertices.len());
        for &vertex in &data.vertices {
            let world = if identity {
                vertex
            } else {
                apply(&instance.transform, vertex)
            };
            let narrow = world.map(|c| c as f32);
            if !narrow.iter().all(|c| c.is_finite()) {
                return Err(invalid("a coordinate is too large for a 32-bit number"));
            }
            moved.push(narrow);
        }

        let mut builder = MeshBuilder::with_capacity(data.triangles.len());
        for &[a, b, c] in &data.triangles {
            let (a, b, c) = (moved[a as usize], moved[b as usize], moved[c as usize]);
            builder.push_triangle(if mirrored { [a, c, b] } else { [a, b, c] });
        }
        Ok(builder.finish())
    }
}

#[cfg(test)]
mod tests;
