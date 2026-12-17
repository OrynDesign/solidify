// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! OBJ reader (Wavefront): polygon meshes as text.
//!
//! OBJ is what many CAD systems, 3D scanners, photogrammetry programs and
//! modelling tools write when they have nothing more specific to say. The format
//! is a list of statements, one per line, and Solidify reads three of them:
//!
//! - `v x y z` a vertex (a fourth number, a weight, and the `r g b` colour that
//!   some exporters add are read past);
//! - `f a b c ...` a face of three or more corners. A corner is `v`, `v/vt`,
//!   `v//vn` or `v/vt/vn`; only the vertex counts. Indices start at 1, and a
//!   negative one counts back from the last vertex defined so far. Faces with
//!   more than three corners (quads, and polygons that are not convex) are cut
//!   into triangles that keep every corner, so that neighbouring faces still
//!   share their edges;
//! - `o name` an object. [`parse`] refuses a file that places faces in more than one
//!   object, with the number found, and never merges them; [`parse_objects`] hands
//!   over each object, with its name, and welds nothing across two of them. Groups (`g`), smoothing groups,
//!   materials (`usemtl`, `mtllib`), normals, texture coordinates, lines and
//!   points do not matter and are skipped; free-form surfaces (`surf`) would
//!   change the solid and are refused by name.
//!
//! An OBJ has no unit, no up axis and no promise that its mesh is closed or
//! consistently oriented: the checks of the library say what is wrong with it.
//! Positions are read as `f32`, like the rest of Solidify, and equal positions
//! become one vertex however many `v` lines repeat them (a vertex is often written
//! once for every normal or texture coordinate it has).

use std::fs;
use std::path::Path;

use crate::objects::{
    MAX_OBJECTS, ParsedObjects, ReadObject, join_open_blocks, kept_name, too_many,
};
use crate::polygon::{Cutter, MAX_CORNERS, whole};
use crate::precision::{Digits, largest_coordinate};
use crate::{Error, InputFormat, Mesh, MeshBuilder, Result, Warning};

const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
/// How far into the file a zero byte is looked for: text has none, an object file
/// (the other thing that is called `.obj`) and any binary data has.
const SNIFF_LEN: usize = 4096;
/// Largest triangle count whose corners still fit `u32` vertex indices.
const MAX_TRIANGLES: usize = (u32::MAX / 3) as usize;

/// Result of reading an OBJ file.
#[derive(Debug)]
pub struct ParsedObj {
    /// Triangles with welded vertices.
    pub mesh: Mesh,
    /// Non-fatal oddities found while reading.
    pub warnings: Vec<Warning>,
}

/// Reads and parses the OBJ file at `path`.
pub fn read_file(path: &Path) -> Result<ParsedObj> {
    let bytes = fs::read(path).map_err(|e| Error::io(path, e))?;
    parse(&bytes)
}

fn invalid(detail: impl Into<String>) -> Error {
    Error::invalid(InputFormat::Obj, detail)
}

/// Parses OBJ data held in memory.
pub fn parse(bytes: &[u8]) -> Result<ParsedObj> {
    let mut blocks = read_blocks(bytes)?;
    match blocks.len() {
        0 => Err(invalid("the file contains no triangles")),
        1 => Ok(ParsedObj {
            mesh: blocks.remove(0).1,
            warnings: Vec::new(),
        }),
        found => Err(Error::SeveralObjects {
            format: InputFormat::Obj,
            found,
        }),
    }
}

/// Reads the OBJ file at `path` as the objects it holds (see [`parse_objects`]).
pub fn read_objects(path: &Path) -> Result<ParsedObjects> {
    let bytes = fs::read(path).map_err(|e| Error::io(path, e))?;
    parse_objects(&bytes)
}

/// Parses OBJ data held in memory as the objects it holds: each `o` block that has faces (and the
/// faces before the first `o`), in file order, with its name. The vertices of a block are welded
/// among themselves only: two blocks that share a corner or a face stay two shells. At most
/// [`MAX_OBJECTS`] are read.
///
/// # Errors
/// What [`parse`] refuses, but for several objects; more than [`MAX_OBJECTS`] objects.
pub fn parse_objects(bytes: &[u8]) -> Result<ParsedObjects> {
    let blocks = join_open_blocks(read_blocks(bytes)?);
    match blocks.len() {
        0 => Err(invalid("the file contains no triangles")),
        n if n > MAX_OBJECTS => Err(too_many(InputFormat::Obj, n)),
        _ => Ok(ParsedObjects {
            objects: blocks
                .into_iter()
                .map(|(name, mesh)| ReadObject {
                    mesh,
                    name,
                    part_number: None,
                })
                .collect(),
            unit: None,
            warnings: Vec::new(),
        }),
    }
}

/// The blocks of the file that have faces, each with its name and its mesh.
fn read_blocks(bytes: &[u8]) -> Result<Vec<(Option<String>, Mesh)>> {
    let bytes = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    if bytes[..bytes.len().min(SNIFF_LEN)].contains(&0) {
        return Err(invalid("this is binary data, not the text of an OBJ"));
    }
    // Lines end with `\n` (`\r\n` too: the `\r` is white space). Old Macintosh
    // files end them with a bare `\r`.
    let separator = if bytes.contains(&b'\n') { b'\n' } else { b'\r' };

    let mut reader = Reader::default();
    let mut lines = bytes.split(|&b| b == separator);
    let mut line_no = 0;
    // The lines of a statement that continues over several, joined.
    let mut joined: Vec<u8> = Vec::new();
    while let Some(first) = lines.next() {
        line_no += 1;
        let start = line_no;
        if !continues(first) {
            reader.statement(first, start)?;
            continue;
        }
        joined.clear();
        joined.extend_from_slice(without_backslash(first));
        for next in lines.by_ref() {
            line_no += 1;
            joined.push(b' ');
            if continues(next) {
                joined.extend_from_slice(without_backslash(next));
            } else {
                joined.extend_from_slice(next);
                break;
            }
        }
        reader.statement(&joined, start)?;
    }
    reader.end_block();
    Ok(reader.blocks)
}

/// Whether the line ends with the backslash that joins it to the next one.
fn continues(line: &[u8]) -> bool {
    line.trim_ascii_end().last() == Some(&b'\\')
}

fn without_backslash(line: &[u8]) -> &[u8] {
    let line = line.trim_ascii_end();
    &line[..line.len() - 1]
}

/// What has been read so far.
#[derive(Default)]
struct Reader {
    positions: Vec<[f32; 3]>,
    /// The triangles of the block that is being read.
    builder: MeshBuilder,
    triangles: usize,
    /// The blocks that are done and have faces (`o` blocks, or what comes before the first
    /// one): the name each has, and its mesh.
    blocks: Vec<(Option<String>, Mesh)>,
    /// The name of the block that is being read.
    name: Option<String>,
    /// Whether the current block has had a face yet.
    faces_in_block: bool,
    // Scratch space, kept between faces.
    corners: Vec<usize>,
    polygon: Vec<[f32; 3]>,
    cutter: Cutter,
    cut: Vec<[usize; 3]>,
    /// The digits the coordinates were written with.
    digits: Digits,
}

impl Reader {
    fn statement(&mut self, line: &[u8], line_no: usize) -> Result<()> {
        let mut words = line
            .split(u8::is_ascii_whitespace)
            .filter(|word| !word.is_empty())
            // A comment may follow a statement on its line.
            .take_while(|word| word[0] != b'#');
        let Some(keyword) = words.next() else {
            return Ok(());
        };
        match keyword {
            b"v" => self.vertex(words, line_no),
            b"f" => self.face(words, line_no),
            b"o" => {
                self.end_block();
                let words: Vec<_> = words.map(String::from_utf8_lossy).collect();
                self.name = kept_name(&words.join(" "));
                Ok(())
            }
            b"surf" => Err(Error::UnsupportedFeature {
                format: InputFormat::Obj,
                feature: format!("a free-form surface (line {line_no})"),
            }),
            _ => Ok(()),
        }
    }

    fn vertex<'a>(
        &mut self,
        mut words: impl Iterator<Item = &'a [u8]>,
        line_no: usize,
    ) -> Result<()> {
        let mut position = [0f32; 3];
        for slot in &mut position {
            let word = words.next().ok_or_else(|| {
                invalid(format!("line {line_no}: a vertex needs three coordinates"))
            })?;
            *slot = number(word, line_no)?;
            if let Ok(text) = std::str::from_utf8(word) {
                self.digits.see(text);
            }
        }
        if self.positions.len() >= u32::MAX as usize {
            return Err(invalid("more vertices than Solidify can index"));
        }
        self.positions.push(position);
        Ok(())
    }

    fn face<'a>(&mut self, words: impl Iterator<Item = &'a [u8]>, line_no: usize) -> Result<()> {
        self.corners.clear();
        let defined = self.positions.len() as i64;
        for word in words {
            if self.corners.len() == MAX_CORNERS {
                return Err(invalid(format!(
                    "line {line_no}: a face with more than {MAX_CORNERS} corners"
                )));
            }
            // `v`, `v/vt`, `v//vn` or `v/vt/vn`: only the first part is a vertex.
            let vertex = word.split(|&b| b == b'/').next().unwrap_or(word);
            let index = whole(vertex).ok_or_else(|| {
                invalid(format!(
                    "line {line_no}: `{}` is not a vertex index",
                    String::from_utf8_lossy(vertex)
                ))
            })?;
            let at = match index {
                0 => {
                    return Err(invalid(format!(
                        "line {line_no}: vertex 0 does not exist (the first one is 1)"
                    )));
                }
                1.. => index - 1,
                _ => defined + index,
            };
            if at < 0 || at >= defined {
                return Err(invalid(format!(
                    "line {line_no}: the face refers to vertex {index}, but {defined} are defined so far"
                )));
            }
            self.corners.push(at as usize);
        }
        if self.corners.len() < 3 {
            return Err(invalid(format!(
                "line {line_no}: a face needs at least three corners"
            )));
        }

        self.faces_in_block = true;
        if self.corners.len() == 3 {
            self.triangle(self.corners[0], self.corners[1], self.corners[2])?;
        } else {
            self.polygon.clear();
            self.polygon
                .extend(self.corners.iter().map(|&c| self.positions[c]));
            self.cutter.cut(&self.polygon, &mut self.cut);
            for k in 0..self.cut.len() {
                let [a, b, c] = self.cut[k];
                self.triangle(self.corners[a], self.corners[b], self.corners[c])?;
            }
        }
        Ok(())
    }

    fn triangle(&mut self, a: usize, b: usize, c: usize) -> Result<()> {
        self.triangles += 1;
        if self.triangles > MAX_TRIANGLES {
            return Err(invalid("more triangles than Solidify can index"));
        }
        self.builder
            .push_triangle([self.positions[a], self.positions[b], self.positions[c]]);
        Ok(())
    }

    /// Ends the block that is being read: with faces it is kept, with its digits.
    fn end_block(&mut self) {
        let name = self.name.take();
        if !std::mem::take(&mut self.faces_in_block) {
            return;
        }
        let mut mesh = std::mem::take(&mut self.builder).finish();
        mesh.resolution = self.digits.step(largest_coordinate(&mesh.vertices));
        self.blocks.push((name, mesh));
    }
}

/// A coordinate. Anything that is not a finite number is refused.
fn number(word: &[u8], line_no: usize) -> Result<f32> {
    let text = std::str::from_utf8(word).unwrap_or("?");
    match text.parse::<f32>() {
        Ok(value) if value.is_finite() => Ok(value),
        _ => Err(invalid(format!(
            "line {line_no}: `{}` is not a finite number",
            String::from_utf8_lossy(word)
        ))),
    }
}

#[cfg(test)]
mod tests;
