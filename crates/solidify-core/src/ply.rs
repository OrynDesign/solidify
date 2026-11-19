// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! PLY reader (the Polygon File Format, or Stanford Triangle Format).
//!
//! PLY is what 3D scanners, photogrammetry programs and mesh tools such as MeshLab
//! write. A file is a header that declares *elements* (a list of vertices, a list of
//! faces, and anything else a program cares to add), each with named *properties*,
//! followed by the data, as text or as binary numbers in either byte order:
//!
//! ```text
//! ply
//! format binary_little_endian 1.0
//! element vertex 8
//! property float x            (and y, z; then perhaps nx ny nz, red green blue...)
//! element face 6
//! property list uchar int vertex_indices
//! end_header
//! ```
//!
//! Solidify reads the `x`, `y` and `z` of the `vertex` element and the
//! `vertex_indices` (or `vertex_index`) list of the `face` element, in any of the
//! eight number types (`char`, `uchar`, `short`, `ushort`, `int`, `uint`, `float`,
//! `double`, and their `int8`... `float64` names). Every other property and every
//! other element is skipped exactly, which needs nothing more than the header:
//! normals, colours, texture coordinates, confidence values, edges, materials.
//! Faces with more than three corners are cut into triangles that keep every corner
//! (`polygon.rs`, shared with OBJ).
//!
//! A PLY file holds one object: there is nothing in the format that tells two
//! apart, so nothing is refused for being several; pieces that are not connected
//! are shells, as in an STL. The format declares no unit. A file with vertices and
//! no faces is a point cloud, which is not a mesh, and is refused as such. Triangle
//! strips (the `tristrips` element of some old files) are refused by name, because
//! ignoring them would leave out the geometry.
//!
//! Positions are read as `f32`, like the rest of Solidify (a `double` is rounded),
//! and equal positions become one vertex. Every mistake is reported where it is: a
//! line in a text file, a byte offset in a binary one.

use std::fs;
use std::path::Path;

use crate::polygon::{Cutter, MAX_CORNERS};
use crate::precision::Digits;
use crate::{Error, InputFormat, Mesh, MeshBuilder, Result, Warning, position};

/// How far into the file the header may reach.
const MAX_HEADER: usize = 1 << 20;
/// The most elements, and the most properties in one element, that are read.
const MAX_DECLARED: usize = 1000;
/// Largest triangle count whose corners still fit `u32` vertex indices.
const MAX_TRIANGLES: usize = (u32::MAX / 3) as usize;

/// Result of reading a PLY file.
#[derive(Debug)]
pub struct ParsedPly {
    /// Triangles with welded vertices.
    pub mesh: Mesh,
    /// Non-fatal oddities found while reading.
    pub warnings: Vec<Warning>,
}

/// Reads and parses the PLY file at `path`.
pub fn read_file(path: &Path) -> Result<ParsedPly> {
    let bytes = fs::read(path).map_err(|e| Error::io(path, e))?;
    parse(&bytes)
}

fn invalid(detail: impl Into<String>) -> Error {
    Error::invalid(InputFormat::Ply, detail)
}

/// The number types of PLY.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Kind {
    fn named(name: &str) -> Option<Kind> {
        Some(match name {
            "char" | "int8" => Kind::I8,
            "uchar" | "uint8" => Kind::U8,
            "short" | "int16" => Kind::I16,
            "ushort" | "uint16" => Kind::U16,
            "int" | "int32" => Kind::I32,
            "uint" | "uint32" => Kind::U32,
            "float" | "float32" => Kind::F32,
            "double" | "float64" => Kind::F64,
            _ => return None,
        })
    }

    fn size(self) -> usize {
        match self {
            Kind::I8 | Kind::U8 => 1,
            Kind::I16 | Kind::U16 => 2,
            Kind::I32 | Kind::U32 | Kind::F32 => 4,
            Kind::F64 => 8,
        }
    }

    fn is_integer(self) -> bool {
        !matches!(self, Kind::F32 | Kind::F64)
    }
}

#[derive(Debug, Clone)]
enum Property {
    Scalar {
        kind: Kind,
        name: String,
    },
    List {
        count: Kind,
        item: Kind,
        name: String,
    },
}

#[derive(Debug)]
struct Element {
    name: String,
    count: u64,
    properties: Vec<Property>,
}

impl Element {
    /// The size of one record when every property is a scalar, as binary data has it.
    fn record_size(&self) -> Option<usize> {
        self.properties
            .iter()
            .map(|p| match p {
                Property::Scalar { kind, .. } => Some(kind.size()),
                Property::List { .. } => None,
            })
            .sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Ascii,
    Binary { big_endian: bool },
}

struct Header {
    encoding: Encoding,
    elements: Vec<Element>,
    /// Where the data starts.
    data: usize,
}

/// Reads the header at the start of `bytes`.
fn read_header(bytes: &[u8]) -> Result<Header> {
    if !bytes.starts_with(b"ply") || !matches!(bytes.get(3), Some(b'\n' | b'\r')) {
        return Err(invalid(
            "this is not a PLY file: it does not start with the word `ply` on a line of its own",
        ));
    }
    // Lines end with `\n` or `\r\n`; very old files end them with a bare `\r`.
    let separator = if bytes[3] == b'\r' && bytes.get(4) != Some(&b'\n') {
        b'\r'
    } else {
        b'\n'
    };
    let mut encoding = None;
    let mut elements: Vec<Element> = Vec::new();
    let mut at = 0;
    let mut line_no = 0;
    loop {
        if at >= bytes.len() || at > MAX_HEADER {
            return Err(invalid(
                "the header has no `end_header` line (or it is longer than 1 MiB)",
            ));
        }
        let end = bytes[at..]
            .iter()
            .position(|&b| b == separator)
            .map_or(bytes.len(), |k| at + k);
        let line = &bytes[at..end];
        at = (end + 1).min(bytes.len());
        line_no += 1;
        // A header is text; a zero byte is the start of a binary file with no header.
        if line.contains(&0) {
            return Err(invalid(format!("line {line_no}: the header is not text")));
        }
        let text = String::from_utf8_lossy(line);
        let mut words = text.split_ascii_whitespace();
        let Some(keyword) = words.next() else {
            continue;
        };
        let words: Vec<&str> = words.collect();
        match keyword {
            "ply" | "comment" | "obj_info" => {}
            "format" => {
                encoding = Some(match words.first().copied() {
                    Some("ascii") => Encoding::Ascii,
                    Some("binary_little_endian") => Encoding::Binary { big_endian: false },
                    Some("binary_big_endian") => Encoding::Binary { big_endian: true },
                    other => {
                        return Err(invalid(format!(
                            "line {line_no}: `{}` is not a PLY format (ascii, binary_little_endian \
                             or binary_big_endian)",
                            other.unwrap_or("")
                        )));
                    }
                });
            }
            "element" => {
                let [name, count] = words[..] else {
                    return Err(invalid(format!(
                        "line {line_no}: an element needs a name and a count"
                    )));
                };
                let count = count.parse::<u64>().map_err(|_| {
                    invalid(format!(
                        "line {line_no}: `{count}` is not a number of elements"
                    ))
                })?;
                if elements.len() >= MAX_DECLARED {
                    return Err(invalid(format!("more than {MAX_DECLARED} elements")));
                }
                if elements.iter().any(|e| e.name == name) {
                    return Err(invalid(format!(
                        "line {line_no}: the element `{name}` is declared twice"
                    )));
                }
                elements.push(Element {
                    name: name.to_string(),
                    count,
                    properties: Vec::new(),
                });
            }
            "property" => {
                let Some(element) = elements.last_mut() else {
                    return Err(invalid(format!(
                        "line {line_no}: a property comes before any element"
                    )));
                };
                if element.properties.len() >= MAX_DECLARED {
                    return Err(invalid(format!(
                        "more than {MAX_DECLARED} properties in `{}`",
                        element.name
                    )));
                }
                let kind = |word: &str| {
                    Kind::named(word).ok_or_else(|| {
                        invalid(format!("line {line_no}: `{word}` is not a PLY number type"))
                    })
                };
                let property = match words[..] {
                    ["list", count, item, name] => {
                        let (count, item) = (kind(count)?, kind(item)?);
                        if !count.is_integer() {
                            return Err(invalid(format!(
                                "line {line_no}: the list `{name}` has to be counted with a whole \
                                 number"
                            )));
                        }
                        Property::List {
                            count,
                            item,
                            name: name.to_string(),
                        }
                    }
                    [ty, name] => Property::Scalar {
                        kind: kind(ty)?,
                        name: name.to_string(),
                    },
                    _ => {
                        return Err(invalid(format!(
                            "line {line_no}: a property is `property <type> <name>` or `property \
                             list <count type> <item type> <name>`"
                        )));
                    }
                };
                element.properties.push(property);
            }
            "end_header" => {
                let encoding =
                    encoding.ok_or_else(|| invalid("the header has no `format` line"))?;
                return Ok(Header {
                    encoding,
                    elements,
                    data: at,
                });
            }
            other => {
                return Err(invalid(format!(
                    "line {line_no}: `{other}` is not a statement of a PLY header"
                )));
            }
        }
    }
}

/// The data of the file, read value by value.
struct Data<'a> {
    bytes: &'a [u8],
    at: usize,
    line: usize,
    encoding: Encoding,
    /// The digits the coordinates of a text file were written with.
    digits: Digits,
}

impl<'a> Data<'a> {
    /// Where the reader is, for a message.
    fn place(&self) -> String {
        match self.encoding {
            Encoding::Ascii => format!("line {}", self.line),
            Encoding::Binary { .. } => format!("byte {}", self.at),
        }
    }

    fn ended(&self, what: &str) -> Error {
        invalid(format!(
            "the file ends too soon, in {what} ({})",
            self.place()
        ))
    }

    /// The next word of a text file.
    fn word(&mut self, what: &str) -> Result<&'a [u8]> {
        let bytes = self.bytes;
        while let Some(&b) = bytes.get(self.at) {
            if !b.is_ascii_whitespace() {
                break;
            }
            if b == b'\n' {
                self.line += 1;
            }
            self.at += 1;
        }
        let start = self.at;
        while bytes.get(self.at).is_some_and(|b| !b.is_ascii_whitespace()) {
            self.at += 1;
        }
        if start == self.at {
            return Err(self.ended(what));
        }
        Ok(&bytes[start..self.at])
    }

    /// The next `size` bytes of a binary file.
    fn take(&mut self, size: usize, what: &str) -> Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(size)
            .filter(|&end| end <= self.bytes.len())
            .ok_or_else(|| self.ended(what))?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    /// A whole number (a count, an index) of the given type.
    fn integer(&mut self, kind: Kind, what: &str) -> Result<i64> {
        match self.encoding {
            Encoding::Ascii => {
                let place = self.place();
                let word = self.word(what)?;
                whole(word).ok_or_else(|| {
                    invalid(format!(
                        "`{}` is not a whole number, in {what} ({place})",
                        String::from_utf8_lossy(word)
                    ))
                })
            }
            Encoding::Binary { big_endian } => {
                let raw = self.take(kind.size(), what)?;
                Ok(match kind {
                    Kind::I8 => i64::from(raw[0] as i8),
                    Kind::U8 => i64::from(raw[0]),
                    Kind::I16 => i64::from(if big_endian {
                        i16::from_be_bytes([raw[0], raw[1]])
                    } else {
                        i16::from_le_bytes([raw[0], raw[1]])
                    }),
                    Kind::U16 => i64::from(if big_endian {
                        u16::from_be_bytes([raw[0], raw[1]])
                    } else {
                        u16::from_le_bytes([raw[0], raw[1]])
                    }),
                    Kind::I32 => i64::from(if big_endian {
                        i32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]])
                    } else {
                        i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]])
                    }),
                    Kind::U32 => i64::from(if big_endian {
                        u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]])
                    } else {
                        u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]])
                    }),
                    Kind::F32 | Kind::F64 => unreachable!("the header refuses real counts"),
                })
            }
        }
    }

    /// A coordinate of any type, as the file has it (an `f32` and an integer are exact in an
    /// `f64`): the rounding to `f32` is for the caller, which may take a centre off first.
    fn coordinate(&mut self, kind: Kind, what: &str) -> Result<f64> {
        match self.encoding {
            Encoding::Ascii => {
                let place = self.place();
                let word = self.word(what)?;
                let text = std::str::from_utf8(word).unwrap_or("?");
                self.digits.see(text);
                let value = text.parse::<f64>().ok();
                value.ok_or_else(|| {
                    invalid(format!(
                        "`{}` is not a number, in {what} ({place})",
                        String::from_utf8_lossy(word)
                    ))
                })
            }
            Encoding::Binary { big_endian } => {
                if kind.is_integer() {
                    return Ok(self.integer(kind, what)? as f64);
                }
                let raw = self.take(kind.size(), what)?;
                Ok(match (kind, big_endian) {
                    (Kind::F32, false) => {
                        f64::from(f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
                    }
                    (Kind::F32, true) => {
                        f64::from(f32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]))
                    }
                    (_, false) => f64::from_le_bytes(raw.try_into().unwrap()),
                    (_, true) => f64::from_be_bytes(raw.try_into().unwrap()),
                })
            }
        }
    }

    /// Steps over a value of any type.
    fn skip(&mut self, kind: Kind, what: &str) -> Result<()> {
        match self.encoding {
            Encoding::Ascii => self.word(what).map(|_| ()),
            Encoding::Binary { .. } => self.take(kind.size(), what).map(|_| ()),
        }
    }

    /// Steps over a property that is not wanted.
    fn skip_property(&mut self, property: &Property, what: &str) -> Result<()> {
        match property {
            Property::Scalar { kind, .. } => self.skip(*kind, what),
            Property::List { count, item, .. } => {
                let n = self.integer(*count, what)?;
                if n < 0 {
                    return Err(invalid(format!(
                        "a list has {n} items, in {what} ({})",
                        self.place()
                    )));
                }
                match self.encoding {
                    Encoding::Binary { .. } => {
                        let size = (n as usize).checked_mul(item.size());
                        self.take(size.unwrap_or(usize::MAX), what).map(|_| ())
                    }
                    Encoding::Ascii => (0..n).try_for_each(|_| self.skip(*item, what)),
                }
            }
        }
    }

    /// Bytes of data left (binary files).
    fn left(&self) -> usize {
        self.bytes.len() - self.at
    }
}

/// A whole number with an optional sign.
fn whole(word: &[u8]) -> Option<i64> {
    let (negative, digits) = match word.first()? {
        b'-' => (true, &word[1..]),
        b'+' => (false, &word[1..]),
        _ => (false, word),
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut value: i64 = 0;
    for &digit in digits {
        value = value
            .checked_mul(10)?
            .checked_add(i64::from(digit - b'0'))?;
    }
    Some(if negative { -value } else { value })
}

/// The faces as read: the corner numbers of all of them in one list, and how many
/// corners each has.
#[derive(Default)]
struct Faces {
    corners: Vec<u32>,
    counts: Vec<u32>,
}

/// Parses PLY data held in memory.
pub fn parse(bytes: &[u8]) -> Result<ParsedPly> {
    let header = read_header(bytes)?;
    if header
        .elements
        .iter()
        .any(|e| e.name == "tristrips" && e.count > 0)
    {
        return Err(Error::UnsupportedFeature {
            format: InputFormat::Ply,
            feature: "triangle strips (a `tristrips` element)".into(),
        });
    }
    if !header.elements.iter().any(|e| e.name == "vertex") {
        return Err(invalid("the file has no `vertex` element"));
    }
    let mut data = Data {
        bytes,
        at: header.data,
        line: 1 + bytes[..header.data].iter().filter(|&&b| b == b'\n').count(),
        encoding: header.encoding,
        digits: Digits::default(),
    };
    let mut vertices: Option<Vertices> = None;
    let mut faces: Option<Faces> = None;
    for element in &header.elements {
        match element.name.as_str() {
            "vertex" => vertices = Some(read_vertices(&mut data, element)?),
            "face" => {
                faces = Some(read_faces(
                    &mut data,
                    element,
                    vertices.as_ref().map(|v| v.positions.len()),
                )?);
            }
            _ => skip_element(&mut data, element)?,
        }
    }
    let vertices = vertices.ok_or_else(|| invalid("the file has no `vertex` element"))?;
    let faces = faces.unwrap_or_default();
    if faces.counts.is_empty() {
        return Err(invalid(
            "the file has no faces: it is a point cloud, not a mesh",
        ));
    }
    // Faces read before the vertices were known are checked now.
    if let Some(bad) = faces
        .corners
        .iter()
        .find(|&&c| c as usize >= vertices.positions.len())
    {
        return Err(invalid(format!(
            "a face refers to vertex {bad}, but the file has {}",
            vertices.positions.len()
        )));
    }
    let mut parsed = build(&vertices.positions, &faces)?;
    parsed.mesh.offset = vertices.offset;
    parsed.mesh.resolution = data.digits.step(vertices.largest);
    Ok(parsed)
}

/// The positions of the vertices of a file, rounded to `f32` after the round centre `offset` of
/// a model that stands far from its origin is taken off (see `position.rs`); `largest` is the
/// largest coordinate in the file's own numbers, for the digits.
struct Vertices {
    positions: Vec<[f32; 3]>,
    offset: [f64; 3],
    largest: f64,
}

/// The vertices: the `x`, `y` and `z` of each, whatever else it carries. Numbers that are text,
/// or `double`s, or integers are kept as `f64` until all are read, so that a centre can be taken
/// off before they are rounded; `float`s of a binary file are final and are not touched.
fn read_vertices(data: &mut Data<'_>, element: &Element) -> Result<Vertices> {
    let find = |name: &str| {
        element
            .properties
            .iter()
            .position(|p| matches!(p, Property::Scalar { name: n, .. } if n == name))
    };
    let (Some(x), Some(y), Some(z)) = (find("x"), find("y"), find("z")) else {
        return Err(invalid(
            "the `vertex` element has no `x`, `y` and `z` properties",
        ));
    };
    let slots = [x, y, z];
    if element.count > u64::from(u32::MAX) {
        return Err(invalid(format!(
            "{} vertices is more than Solidify can index",
            element.count
        )));
    }
    let count = element.count as usize;
    // A file cannot hold more vertices than it has bytes: the count in a header is
    // not trusted to size anything.
    if let (Encoding::Binary { .. }, Some(size)) = (data.encoding, element.record_size()) {
        let room = data.left() / size.max(1);
        if count > room {
            return Err(invalid(format!(
                "the header declares {count} vertices but the file has room for {room} \
                 (byte {})",
                data.at
            )));
        }
    }
    let wide = matches!(data.encoding, Encoding::Ascii)
        || slots.iter().any(|&s| {
            !matches!(
                &element.properties[s],
                Property::Scalar {
                    kind: Kind::F32,
                    ..
                }
            )
        });
    let room = count.min(data.left() / 2 + 1);
    let mut exact: Vec<[f64; 3]> = Vec::with_capacity(if wide { room } else { 0 });
    let mut narrow: Vec<[f32; 3]> = Vec::with_capacity(if wide { 0 } else { room });
    for number in 0..count {
        let mut position = [0f64; 3];
        for (k, property) in element.properties.iter().enumerate() {
            let what = format!("vertex {number}");
            match (slots.iter().position(|&s| s == k), property) {
                (Some(axis), Property::Scalar { kind, .. }) => {
                    position[axis] = data.coordinate(*kind, &what)?;
                }
                _ => data.skip_property(property, &what)?,
            }
        }
        // A number that an `f32` cannot hold is as bad as one that is not a number.
        if !position
            .iter()
            .all(|c| c.is_finite() && c.abs() <= f64::from(f32::MAX))
        {
            return Err(invalid(format!(
                "vertex {number} has a NaN or infinite coordinate ({})",
                data.place()
            )));
        }
        if wide {
            exact.push(position);
        } else {
            narrow.push(position.map(|c| c as f32));
        }
    }
    if !wide {
        let largest = narrow
            .iter()
            .flatten()
            .fold(0.0_f64, |m, &c| m.max(f64::from(c).abs()));
        return Ok(Vertices {
            positions: narrow,
            offset: [0.0; 3],
            largest,
        });
    }
    let offset = position::bounds(exact.iter().copied())
        .map_or([0.0; 3], |(low, high)| position::round_centre(low, high));
    let largest = exact.iter().flatten().fold(0.0_f64, |m, &c| m.max(c.abs()));
    let positions = exact
        .iter()
        .map(|p| std::array::from_fn(|i| (p[i] - offset[i]) as f32))
        .collect();
    Ok(Vertices {
        positions,
        offset,
        largest,
    })
}

/// The faces: the corner list of each, whatever else it carries. `known` is the
/// number of vertices if the `vertex` element came first.
fn read_faces(data: &mut Data<'_>, element: &Element, known: Option<usize>) -> Result<Faces> {
    let list = element.properties.iter().position(|p| {
        matches!(p, Property::List { name, .. } if name == "vertex_indices" || name == "vertex_index")
    });
    let Some(list) = list else {
        // No list of corners: then no face can be made. An empty element is fine.
        if element.count == 0 {
            return Ok(Faces::default());
        }
        return Err(invalid(
            "the `face` element has no `vertex_indices` list of corners",
        ));
    };
    let Property::List {
        count: count_kind,
        item: item_kind,
        ..
    } = element.properties[list]
    else {
        unreachable!("found as a list")
    };
    if element.count > u64::from(u32::MAX) {
        return Err(invalid(format!(
            "{} faces is more than Solidify can index",
            element.count
        )));
    }
    if !item_kind.is_integer() {
        return Err(invalid(
            "the list of corners of the faces has to be numbered with whole numbers",
        ));
    }
    let count = element.count as usize;
    let mut faces = Faces {
        corners: Vec::with_capacity((3 * count).min(data.left() / 2 + 1)),
        counts: Vec::with_capacity(count.min(data.left() / 2 + 1)),
    };
    for number in 0..count {
        let what = format!("face {number}");
        for (k, property) in element.properties.iter().enumerate() {
            if k != list {
                data.skip_property(property, &what)?;
                continue;
            }
            let corners = data.integer(count_kind, &what)?;
            if !(3..=MAX_CORNERS as i64).contains(&corners) {
                return Err(invalid(if corners < 3 {
                    format!(
                        "face {number} has {corners} corners, and a face needs at least three ({})",
                        data.place()
                    )
                } else {
                    format!(
                        "face {number} has {corners} corners, more than the {MAX_CORNERS} that Solidify \
                         cuts into triangles ({})",
                        data.place()
                    )
                }));
            }
            faces.counts.push(corners as u32);
            for _ in 0..corners {
                let index = data.integer(item_kind, &what)?;
                if index < 0 || index >= known.map_or(i64::from(u32::MAX), |n| n as i64) {
                    return Err(invalid(match known {
                        Some(n) if index >= 0 => format!(
                            "face {number} refers to vertex {index}, but the file has {n} ({})",
                            data.place()
                        ),
                        _ => format!(
                            "face {number} has the vertex number {index}, which does not exist ({})",
                            data.place()
                        ),
                    }));
                }
                faces.corners.push(index as u32);
            }
        }
    }
    Ok(faces)
}

/// Steps over an element that is not wanted.
fn skip_element(data: &mut Data<'_>, element: &Element) -> Result<()> {
    if element.properties.is_empty() {
        return Ok(()); // no values: nothing to step over, however many there are
    }
    if let (Encoding::Binary { .. }, Some(size)) = (data.encoding, element.record_size()) {
        let total = u128::from(element.count) * size as u128;
        if total > data.left() as u128 {
            return Err(invalid(format!(
                "the file ends too soon, in the `{}` element (byte {})",
                element.name, data.at
            )));
        }
        data.at += total as usize;
        return Ok(());
    }
    // Every record takes at least one word or byte, so the end of the file stops
    // a count that is too large.
    for number in 0..element.count {
        let what = format!("{} {number}", element.name);
        for property in &element.properties {
            data.skip_property(property, &what)?;
        }
    }
    Ok(())
}

/// The triangles of the faces, cut where they have more than three corners.
fn build(vertices: &[[f32; 3]], faces: &Faces) -> Result<ParsedPly> {
    let mut builder = MeshBuilder::with_capacity(faces.counts.len());
    let mut cutter = Cutter::default();
    let mut polygon: Vec<[f32; 3]> = Vec::new();
    let mut cut: Vec<[usize; 3]> = Vec::new();
    let mut triangles = 0usize;
    let mut at = 0;
    for &corners in &faces.counts {
        let face = &faces.corners[at..at + corners as usize];
        at += corners as usize;
        triangles += corners as usize - 2;
        if triangles > MAX_TRIANGLES {
            return Err(invalid("more triangles than Solidify can index"));
        }
        let position = |c: u32| vertices[c as usize];
        if corners == 3 {
            builder.push_triangle([position(face[0]), position(face[1]), position(face[2])]);
        } else {
            polygon.clear();
            polygon.extend(face.iter().map(|&c| position(c)));
            cutter.cut(&polygon, &mut cut);
            for &[a, b, c] in &cut {
                builder.push_triangle([position(face[a]), position(face[b]), position(face[c])]);
            }
        }
    }
    Ok(ParsedPly {
        mesh: builder.finish(),
        warnings: Vec::new(),
    })
}

#[cfg(test)]
mod tests;
