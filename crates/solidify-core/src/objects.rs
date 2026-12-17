// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Files that hold several objects: what an object is, how a file is read as its objects, and
//! how the results are named.
//!
//! [`load`](crate::load) reads a file that holds one object and refuses the others (the number
//! found is in the error). [`load_objects`] reads the same file as the list of its objects, each a
//! complete [`LoadedModel`]: the repair, the check and the export run on it unchanged. What to do
//! with the objects, write them together as the solids of one file or each into a file of its own,
//! is [`Objects`]; see `doc/design/multi-object-output-study.md`.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::convert::{LoadedModel, format_of, from_stl, load_as, part_name};
use crate::stl::{self, StlKind};
use crate::unit::LengthUnit;
use crate::validate::analyze;
use crate::{
    Error, InputFormat, InputFormat::ThreeMf, Mesh, MeshBuilder, Result, Warning, obj, threemf,
};

/// The most objects of one file that are read: each is a mesh in memory and a result of its own.
/// A bed of a slicer has dozens, a few hundred at most; a file with more is refused with the
/// number it holds, before any mesh is built.
pub const MAX_OBJECTS: usize = 1_000;

/// The longest name of an object that is kept, in characters: the STEP files of CAD systems cut
/// a name at 255.
const MAX_NAME: usize = 255;

/// What to do with the objects of a file that holds several.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Objects {
    /// A file of one object only: a file that holds several is refused, as before objects were
    /// read (the default of the library; the command line chooses another).
    #[default]
    One,
    /// One result with every object in it, as a solid each (the default of the command line):
    /// all or nothing, an object that cannot be written stops the file.
    Together,
    /// One result for each object, next to one another (`<model>-<object>.step`): an object that
    /// cannot be written does not stop the others.
    Separate,
}

/// Which object of its file a model is. A model read from a file of one object has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectInfo {
    /// Its place in the file, from 1, in the order the file lists the objects.
    pub number: usize,
    /// How many objects the file holds.
    pub count: usize,
    /// The name the file gives it (3MF: the `name` of the object; OBJ: the text after `o`), cut at
    /// 255 characters; `None` when it has none.
    pub name: Option<String>,
    /// Its part number (3MF: that of the build item, else that of the object), if it has one.
    pub part_number: Option<String>,
}

impl ObjectInfo {
    /// The name the file gives the object, else its number: how a message calls it.
    pub fn display_name(&self) -> String {
        self.name.clone().unwrap_or_else(|| self.number.to_string())
    }
}

/// One object as a reader hands it over.
#[derive(Debug)]
pub struct ReadObject {
    /// Triangles with welded vertices, in the frame of the object (see [`Mesh::offset`]).
    pub mesh: Mesh,
    /// The name the file gives it.
    pub name: Option<String>,
    /// Its part number.
    pub part_number: Option<String>,
}

/// What a reader that finds several objects hands over.
#[derive(Debug)]
pub struct ParsedObjects {
    /// The objects in the order of the file: never none, never empty of triangles.
    pub objects: Vec<ReadObject>,
    /// The unit the file declares (3MF).
    pub unit: Option<LengthUnit>,
    /// Non-fatal oddities found while reading, about the file as a whole.
    pub warnings: Vec<Warning>,
}

/// A file read as the objects it holds (see [`load_objects`]).
#[derive(Debug)]
pub struct ObjectFile {
    /// The objects in file order, each a complete model. With one, it is exactly what
    /// [`load`](crate::load) gives (its `object` is `None`); with several each has its
    /// [`ObjectInfo`] and holds no warning (they are the file's).
    pub objects: Vec<LoadedModel>,
    /// What the reader said about the file as a whole: that objects were left out.
    pub warnings: Vec<Warning>,
}

/// Reads and validates `path` as the objects it holds, choosing the format from its extension.
///
/// # Errors
/// As [`load`](crate::load), except that several objects are no error; more than [`MAX_OBJECTS`]
/// are.
pub fn load_objects(path: &Path) -> Result<ObjectFile> {
    load_objects_as(path, format_of(path)?)
}

/// [`load_objects`] as the given `format`, ignoring the extension.
///
/// # Errors
/// As [`load_objects`].
pub fn load_objects_as(path: &Path, format: InputFormat) -> Result<ObjectFile> {
    let (found, stl_kind) = match format {
        ThreeMf => (threemf::read_objects(path)?, None),
        InputFormat::Obj => (obj::read_objects(path)?, None),
        // An STL has objects only as the `solid` blocks of an ASCII file; a binary one, an ASCII
        // one of a single block and a PLY are one mesh, whose pieces the export keeps as the solids
        // of one result.
        InputFormat::Stl => {
            let bytes = fs::read(path).map_err(|e| Error::io(path, e))?;
            match stl::parse_objects(&bytes)? {
                stl::Found::One(parsed) => {
                    return Ok(ObjectFile {
                        objects: vec![from_stl(path, parsed)],
                        warnings: Vec::new(),
                    });
                }
                stl::Found::Several(found) => (found, Some(StlKind::Ascii)),
            }
        }
        InputFormat::Ply => {
            return Ok(ObjectFile {
                objects: vec![load_as(path, format)?],
                warnings: Vec::new(),
            });
        }
    };
    let count = found.objects.len();
    let mut warnings = found.warnings;
    let objects = found
        .objects
        .into_iter()
        .enumerate()
        .map(|(at, object)| {
            let report = analyze(&object.mesh);
            let alone = count == 1;
            LoadedModel {
                path: path.to_path_buf(),
                format,
                stl_kind,
                declared_unit: found.unit,
                mesh: object.mesh,
                report,
                // A file of one object is what `load` gives, its notices in the model.
                warnings: if alone {
                    std::mem::take(&mut warnings)
                } else {
                    Vec::new()
                },
                object: (!alone).then(|| ObjectInfo {
                    number: at + 1,
                    count,
                    name: object.name,
                    part_number: object.part_number,
                }),
            }
        })
        .collect();
    Ok(ObjectFile { objects, warnings })
}

/// The `Error` of a file that holds more than [`MAX_OBJECTS`] objects.
pub(crate) fn too_many(format: InputFormat, found: usize) -> Error {
    Error::UnsupportedFeature {
        format,
        feature: format!("{found} objects (at most {MAX_OBJECTS} are read from one file)"),
    }
}

/// Blocks that are no solid alone but are one together are one object: a file may spread the faces of
/// one solid over several blocks (an OBJ with an `o` for each material, an ASCII STL with a `solid`
/// for each face), and a block that is a face of a cube is nothing to convert. Only the blocks that
/// are no solid alone are tried, all in one union welded by position, and only if the union is a
/// solid; the object is named after the first of them and stands where it was. A file whose blocks
/// are all solids, or whose open ones do not close together, is read as the blocks it has. The
/// blocks must stand in one frame (the same [`Mesh::offset`]).
pub(crate) fn join_open_blocks(blocks: Vec<(Option<String>, Mesh)>) -> Vec<(Option<String>, Mesh)> {
    let open: Vec<usize> = (0..blocks.len())
        .filter(|&i| !analyze(&blocks[i].1).is_valid_solid())
        .collect();
    if open.len() < 2 {
        return blocks;
    }
    let mut builder = MeshBuilder::new();
    let mut resolution = 0.0f64;
    for &i in &open {
        let mesh = &blocks[i].1;
        resolution = resolution.max(mesh.resolution);
        for t in 0..mesh.triangle_count() {
            builder.push_triangle(mesh.triangle_corners(t));
        }
    }
    let mut union = builder.finish();
    union.resolution = resolution;
    union.offset = blocks[open[0]].1.offset;
    if !analyze(&union).is_valid_solid() {
        return blocks;
    }
    let mut union = Some(union);
    blocks
        .into_iter()
        .enumerate()
        .filter_map(|(i, (name, mesh))| match open.binary_search(&i) {
            Err(_) => Some((name, mesh)),
            // The first of the open blocks gives the union its place and its name.
            Ok(_) => union.take().map(|joined| (name, joined)),
        })
        .collect()
}

/// A name that a file gives to an object, as it is kept: cut at 255 characters, `None` when it is
/// empty or only blanks.
pub(crate) fn kept_name(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(MAX_NAME).collect())
}

/// The name of the product and of the solids that an object has in a STEP file: its own name
/// (control characters as blanks), else `<model>-<number>`.
pub(crate) fn object_label(model: &Path, info: &ObjectInfo) -> String {
    let own = info.name.as_deref().map(|name| {
        name.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>()
    });
    match own
        .map(|name| name.trim().to_string())
        .filter(|n| !n.is_empty())
    {
        Some(name) => name,
        None => format!("{}-{}", part_name(model), info.number),
    }
}

/// Characters that no file name has: the ones Windows refuses, which a path is made of or which a
/// shell reads.
const FORBIDDEN: &str = "<>:\"/\\|?*";
/// The names of devices that Windows opens whatever the extension (`con.step` is the console),
/// judged on what comes before the first dot, in any case; `COM` and `LPT` and a digit are devices too.
const DEVICES: [&str; 7] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"];

/// The most characters, bytes and UTF-16 units of the object's part of a file name, so that
/// `<model>-<object>.report.json` still fits the 255 of a file system.
const STEM_CHARS: usize = 80;
const STEM_BYTES: usize = 200;
const STEM_UNITS: usize = 100;

/// An object's name as a piece of a file name; `None` if nothing is left of it.
fn file_stem_of(name: &str) -> Option<String> {
    let invisible = |c: char| matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}');
    let mapped: String = name
        .chars()
        .map(|c| {
            if FORBIDDEN.contains(c) || c.is_control() || invisible(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    // Windows drops blanks and dots at the end of a name, and a dot at the start hides the file.
    let trimmed = mapped.trim_matches(|c| c == ' ' || c == '.');
    let mut stem = match trimmed.strip_prefix('-') {
        Some(rest) => format!("_{rest}"),
        None => trimmed.to_string(),
    };
    if stem.chars().all(|c| c == '_') {
        return None;
    }
    let upper = stem
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_uppercase();
    let numbered = |prefix: &str| {
        let mut rest = upper.strip_prefix(prefix).into_iter().flat_map(str::chars);
        matches!(
            (rest.next(), rest.next()),
            (Some('0'..='9' | '\u{B9}' | '\u{B2}' | '\u{B3}'), None)
        )
    };
    if DEVICES.contains(&upper.as_str()) || numbered("COM") || numbered("LPT") {
        stem.insert(0, '_');
    }
    // Cut between characters, by the three measures.
    let (mut chars, mut bytes, mut units) = (0, 0, 0);
    let kept: String = stem
        .chars()
        .take_while(|c| {
            chars += 1;
            bytes += c.len_utf8();
            units += c.len_utf16();
            chars <= STEM_CHARS && bytes <= STEM_BYTES && units <= STEM_UNITS
        })
        .collect();
    Some(kept)
}

/// The part of the name of each result that says which object it is: the object's name made safe
/// (see [`file_stem_of`]), or its number when it has none. Two that would be one, compared
/// without regard to case, are told apart: the first keeps the name and the next ones get `-2`,
/// `-3`... except where that is the name another object really has (`a`, `a`, `a-2` give `a`,
/// `a-3`, `a-2`). `names` are the raw names in file order; the number of the object is its place
/// in `names`, from 1.
pub fn object_stems(names: &[Option<String>]) -> Vec<String> {
    let bases = names
        .iter()
        .enumerate()
        .map(|(at, name)| match name.as_deref().and_then(file_stem_of) {
            Some(stem) => (stem, true),
            None => ((at + 1).to_string(), false),
        })
        .collect();
    tell_apart(bases, |text| text.to_lowercase())
}

/// The names of the solids of a file that holds several objects, each `(its name, whether the file
/// gave it that name)`: an object placed more than once has the same name every time, and the
/// copies are told apart as the files of the objects are (`gear`, `gear-2`...), except that case
/// tells names apart: inside a file `Gear` and `gear` are two names.
pub(crate) fn solid_names(labels: Vec<(String, bool)>) -> Vec<String> {
    tell_apart(labels, str::to_string)
}

/// `bases` (`(name, whether the object has that name of its own)`) made different, two being the
/// same when `key` of them is: the first keeps its name and the next ones get `-2`, `-3`... except
/// where that is a name another object really has.
fn tell_apart(bases: Vec<(String, bool)>, key: impl Fn(&str) -> String) -> Vec<String> {
    // The names that objects have by themselves: a number made for another object never takes them.
    let own: HashSet<String> = bases
        .iter()
        .filter(|(_, named)| *named)
        .map(|(name, _)| key(name))
        .collect();
    let mut taken = HashSet::new();
    bases
        .into_iter()
        .map(|(base, _)| {
            if taken.insert(key(&base)) {
                return base;
            }
            (2..)
                .map(|n| format!("{base}-{n}"))
                .find(|candidate| !own.contains(&key(candidate)) && taken.insert(key(candidate)))
                .expect("a number is free")
        })
        .collect()
}

#[cfg(test)]
mod tests;
