// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! STL reader (binary and ASCII).
//!
//! Detection is by structure, not by the first word: many exporters write
//! `solid` at the start of the 80-byte header of a *binary* file, so the
//! declared triangle count is checked against the file size first.

use std::fs;
use std::path::Path;

use crate::objects::{MAX_OBJECTS, ParsedObjects, ReadObject, join_open_blocks, kept_name};
use crate::precision::Digits;
use crate::{Error, InputFormat, Mesh, MeshBuilder, Result, Warning, position};

/// An error for a file that is not a valid STL.
fn invalid(detail: impl Into<String>) -> Error {
    Error::invalid(InputFormat::Stl, detail)
}

const HEADER_LEN: usize = 80;
const BODY_START: usize = HEADER_LEN + 4;
const TRIANGLE_LEN: usize = 50;
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
/// How far into an ASCII file the first `facet`/`endsolid` keyword is looked for.
const SNIFF_LEN: usize = 4096;
/// Largest triangle count whose corners still fit `u32` vertex indices.
const MAX_TRIANGLES: usize = (u32::MAX / 3) as usize;

/// Flavour of an STL file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StlKind {
    /// 80-byte header, triangle count, then 50 bytes per triangle.
    Binary,
    /// `solid ... facet ... vertex ... endsolid` text.
    Ascii,
}

impl StlKind {
    /// Human readable name.
    pub fn name(self) -> &'static str {
        match self {
            StlKind::Binary => "binary",
            StlKind::Ascii => "ASCII",
        }
    }
}

/// Result of reading an STL file.
#[derive(Debug)]
pub struct ParsedStl {
    /// Triangles with welded vertices.
    pub mesh: Mesh,
    /// Which flavour of STL the data was.
    pub kind: StlKind,
    /// Non-fatal oddities found while reading.
    pub warnings: Vec<Warning>,
}

/// Reads and parses the STL file at `path`.
pub fn read_file(path: &Path) -> Result<ParsedStl> {
    let bytes = fs::read(path).map_err(|e| Error::io(path, e))?;
    parse(&bytes)
}

/// Parses STL data held in memory.
pub fn parse(bytes: &[u8]) -> Result<ParsedStl> {
    let mut warnings = Vec::new();
    let (kind, mesh) = match detect(bytes, &mut warnings)? {
        Detected::Binary(count) => (StlKind::Binary, parse_binary(bytes, count)?),
        Detected::Ascii => (StlKind::Ascii, parse_ascii(bytes)?),
    };
    if mesh.triangle_count() == 0 {
        return Err(invalid("the file contains no triangles"));
    }
    Ok(ParsedStl {
        mesh,
        kind,
        warnings,
    })
}

enum Detected {
    Binary(usize),
    Ascii,
}

fn detect(bytes: &[u8], warnings: &mut Vec<Warning>) -> Result<Detected> {
    // Triangle count declared by a would-be binary header.
    let declared = bytes
        .get(HEADER_LEN..BODY_START)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
    let expected_len = |count: usize| count.checked_mul(TRIANGLE_LEN)?.checked_add(BODY_START);

    // 1. Size matches the declared count exactly: binary, whatever the header says.
    if let Some(count) = declared
        && expected_len(count) == Some(bytes.len())
    {
        return Ok(Detected::Binary(count));
    }

    // 2. Text that looks like an ASCII STL.
    if looks_like_ascii(bytes) {
        return Ok(Detected::Ascii);
    }

    // 3. Binary header followed by more data than declared.
    if let Some(count) = declared {
        match expected_len(count) {
            Some(len) if len < bytes.len() => {
                let extra = bytes.len() - len;
                let held = (bytes.len() - BODY_START) / TRIANGLE_LEN;
                // Whole triangles after the declared ones: the writer did not know the count
                // when it wrote the header (one that streams the triangles leaves 0 there), and
                // the size of the file says how many there are. Zeros are the padding that some
                // tools add, not triangles.
                let data = bytes[len..].iter().any(|&b| b != 0);
                if held > count && data && (count == 0 || extra.is_multiple_of(TRIANGLE_LEN)) {
                    warnings.push(Warning::TriangleCountFromSize {
                        declared: count,
                        found: held,
                    });
                    let rest = (bytes.len() - BODY_START) % TRIANGLE_LEN;
                    if rest > 0 {
                        warnings.push(Warning::TrailingBytes(rest));
                    }
                    return Ok(Detected::Binary(held));
                }
                // Some tools pad the file.
                warnings.push(Warning::TrailingBytes(extra));
                return Ok(Detected::Binary(count));
            }
            Some(_) if is_utf16_text(bytes) => return Err(utf16()),
            Some(len) => {
                let held = (bytes.len() - BODY_START) / TRIANGLE_LEN;
                return Err(invalid(format!(
                    "truncated file: the header declares {count} triangles ({len} bytes) \
                     but the file holds only {held} ({} bytes)",
                    bytes.len()
                )));
            }
            None => {}
        }
    }

    if is_utf16_text(bytes) {
        return Err(utf16());
    }
    Err(invalid("not recognised as binary or ASCII STL"))
}

/// Whether the data starts with the byte order mark of UTF-16 text, which Windows editors
/// call "Unicode" and PowerShell 5 writes when it redirects to a file. Every second byte
/// of such a file is zero, so it matches neither of the two kinds of STL, and the size
/// check would call it "truncated" for the number it makes of four letters of text.
fn is_utf16_text(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF])
}

fn utf16() -> Error {
    invalid(
        "the file is text saved as UTF-16, which Solidify does not read: \
         save it again as ASCII or UTF-8",
    )
}

/// True when the data starts with `solid` and contains a `facet`/`endsolid` keyword, in
/// its first `SNIFF_LEN` bytes or in the `SNIFF_LEN` that follow its first line (the name
/// of the solid may be of any length).
fn looks_like_ascii(bytes: &[u8]) -> bool {
    let text = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    let text = text.trim_ascii_start();
    if text.len() < 5 || !text[..5].eq_ignore_ascii_case(b"solid") {
        return false;
    }
    let first_line = text
        .iter()
        .position(|&b| b == b'\n' || b == b'\r')
        .unwrap_or(text.len());
    [
        &text[..text.len().min(SNIFF_LEN)],
        &text[first_line..text.len().min(first_line + SNIFF_LEN)],
    ]
    .iter()
    .any(|head| contains_ignore_case(head, b"facet") || contains_ignore_case(head, b"endsolid"))
}

fn contains_ignore_case(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

fn parse_binary(bytes: &[u8], count: usize) -> Result<Mesh> {
    if count > MAX_TRIANGLES {
        return Err(invalid(format!(
            "{count} triangles is more than Solidify can index"
        )));
    }
    let body = &bytes[BODY_START..BODY_START + count * TRIANGLE_LEN];
    let mut builder = MeshBuilder::with_capacity(count);
    for (index, record) in body.chunks_exact(TRIANGLE_LEN).enumerate() {
        // Record: normal (12 bytes, ignored), 3 corners (36 bytes), attribute (2 bytes).
        let mut corners = [[0f32; 3]; 3];
        for (corner, xyz) in corners.iter_mut().enumerate() {
            for (axis, value) in xyz.iter_mut().enumerate() {
                let at = 12 + (corner * 3 + axis) * 4;
                *value = f32::from_le_bytes(record[at..at + 4].try_into().unwrap());
            }
        }
        if corners.iter().flatten().any(|c| !c.is_finite()) {
            return Err(invalid(format!(
                "triangle {index} has a NaN or infinite coordinate"
            )));
        }
        builder.push_triangle(corners);
    }
    Ok(builder.finish())
}

/// What the text of an ASCII STL says.
struct Ascii {
    /// The corners of every facet, three to a facet, in the file's own numbers.
    corners: Vec<[f64; 3]>,
    /// Where in `corners` each `solid` starts, and the name after it.
    solids: Vec<(usize, Option<String>)>,
    /// How the numbers were written.
    digits: Digits,
}

/// Reads the triangles of an ASCII STL. The numbers are text, so they are kept as `f64` until the
/// whole file has been read: a model that stands far from its origin has a round centre taken off
/// before they are rounded to `f32` (see `position.rs`) and keeps it in [`Mesh::offset`]; any
/// other is rounded as it is, as before.
fn parse_ascii(bytes: &[u8]) -> Result<Mesh> {
    let ascii = read_ascii(bytes)?;
    Ok(mesh_of(
        &ascii.corners,
        centre_of(&ascii.corners),
        &ascii.digits,
    ))
}

/// The text of an ASCII STL as the numbers it holds and where its `solid`s start.
fn read_ascii(bytes: &[u8]) -> Result<Ascii> {
    // Lossy keeps odd bytes in solid names harmless and copies nothing for valid UTF-8.
    let text = String::from_utf8_lossy(bytes);
    let mut all: Vec<[f64; 3]> = Vec::new();
    let mut solids = Vec::new();
    let mut corners = [[0f64; 3]; 3];
    let mut filled = 0;
    let mut digits = Digits::default();
    // Lines end with `\n` (`\r\n` too: the `\r` is white space). Old Macintosh files end
    // them with a bare `\r`, as the OBJ and PLY readers also accept.
    let separator = if text.contains('\n') { '\n' } else { '\r' };

    for (line_index, line) in text.split(separator).enumerate() {
        let line_no = line_index + 1;
        let mut words = line.split_ascii_whitespace();
        match words.next() {
            Some(word) if word.eq_ignore_ascii_case("vertex") => {}
            Some(word) if word.eq_ignore_ascii_case("solid") => {
                let name = line.trim_start_matches(|c: char| c.is_ascii_whitespace());
                solids.push((all.len(), kept_name(&name[word.len()..])));
                continue;
            }
            _ => continue,
        }
        for slot in &mut corners[filled] {
            let word = words.next().ok_or_else(|| {
                invalid(format!("line {line_no}: vertex needs three coordinates"))
            })?;
            let value: f64 = word
                .parse()
                .map_err(|_| invalid(format!("line {line_no}: invalid number `{word}`")))?;
            digits.see(word);
            // A number that an `f32` cannot hold is as bad as one that is not a number.
            if !value.is_finite() || value.abs() > f64::from(f32::MAX) {
                return Err(invalid(format!(
                    "line {line_no}: NaN or infinite coordinate `{word}`"
                )));
            }
            *slot = value;
        }
        filled += 1;
        if filled == 3 {
            all.extend_from_slice(&corners);
            filled = 0;
        }
    }
    if filled != 0 {
        return Err(invalid("the number of vertices is not a multiple of three"));
    }
    Ok(Ascii {
        corners: all,
        solids,
        digits,
    })
}

/// The centre taken off the numbers of a file whose model stands far from its origin.
fn centre_of(corners: &[[f64; 3]]) -> [f64; 3] {
    position::bounds(corners.iter().copied())
        .map_or([0.0; 3], |(low, high)| position::round_centre(low, high))
}

/// The mesh of facets read from a text, `centre` taken off their numbers.
fn mesh_of(corners: &[[f64; 3]], centre: [f64; 3], digits: &Digits) -> Mesh {
    // The largest coordinate in the file's own numbers, for the digits (the step of the text is
    // worked out at the size of the numbers it was written for).
    let largest = corners
        .iter()
        .flatten()
        .fold(0.0_f64, |largest, c| largest.max(c.abs()));
    let mut builder = MeshBuilder::with_capacity(corners.len() / 3);
    for triangle in corners.chunks_exact(3) {
        let narrow =
            |p: &[f64; 3]| -> [f32; 3] { std::array::from_fn(|i| (p[i] - centre[i]) as f32) };
        builder.push_triangle([
            narrow(&triangle[0]),
            narrow(&triangle[1]),
            narrow(&triangle[2]),
        ]);
    }
    let mut mesh = builder.finish();
    mesh.offset = centre;
    mesh.resolution = digits.step(largest);
    mesh
}

/// What an STL holds (see [`parse_objects`]).
#[derive(Debug)]
pub enum Found {
    /// One mesh, as [`parse`] gives it.
    One(ParsedStl),
    /// The `solid`s of an ASCII file, two or more.
    Several(ParsedObjects),
}

/// Parses STL data held in memory as the objects it holds: the `solid`s of an ASCII file that have
/// facets, each with the name after its `solid`, in the file's own frame and not welded to one
/// another. A binary file, an ASCII file of one `solid` and one of more than [`MAX_OBJECTS`] are
/// one mesh, as [`parse`] reads them; `solid`s that are no solid alone but are one together are
/// one object (as the `o` blocks of an OBJ are).
///
/// # Errors
/// As [`parse`].
pub fn parse_objects(bytes: &[u8]) -> Result<Found> {
    let mut warnings = Vec::new();
    if !matches!(detect(bytes, &mut warnings)?, Detected::Ascii) {
        return parse(bytes).map(Found::One);
    }
    let ascii = read_ascii(bytes)?;
    let centre = centre_of(&ascii.corners);
    // Where each block of facets starts: before the first `solid` there may be facets too.
    let mut starts = Vec::new();
    if ascii.solids.first().is_none_or(|(at, _)| *at > 0) {
        starts.push((0, None));
    }
    starts.extend(ascii.solids.iter().cloned());
    let ends = starts
        .iter()
        .skip(1)
        .map(|(at, _)| *at)
        .chain([ascii.corners.len()]);
    let ranges: Vec<_> = starts
        .iter()
        .zip(ends)
        .filter(|((from, _), to)| to > from)
        .map(|((from, name), to)| (name, *from..to))
        .collect();
    // A file of more `solid`s than that (one for each facet or each face of the surface is not
    // unheard of) is no list of objects: it is not taken apart, whatever they would make.
    if (2..=MAX_OBJECTS).contains(&ranges.len()) {
        let blocks = ranges
            .into_iter()
            .map(|(name, range)| {
                let mesh = mesh_of(&ascii.corners[range], centre, &ascii.digits);
                (name.clone(), mesh)
            })
            .collect();
        let joined = join_open_blocks(blocks);
        if joined.len() > 1 {
            return Ok(Found::Several(ParsedObjects {
                objects: joined
                    .into_iter()
                    .map(|(name, mesh)| ReadObject {
                        mesh,
                        name,
                        part_number: None,
                    })
                    .collect(),
                unit: None,
                warnings,
            }));
        }
    }
    let mesh = mesh_of(&ascii.corners, centre, &ascii.digits);
    if mesh.triangle_count() == 0 {
        return Err(invalid("the file contains no triangles"));
    }
    Ok(Found::One(ParsedStl {
        mesh,
        kind: StlKind::Ascii,
        warnings,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{ascii_stl, binary_stl, unit_cube};

    #[test]
    fn parses_binary_cube() {
        let parsed = parse(&binary_stl("a cube", &unit_cube())).unwrap();
        assert_eq!(parsed.kind, StlKind::Binary);
        assert_eq!(parsed.mesh.triangle_count(), 12);
        assert_eq!(parsed.mesh.vertex_count(), 8);
        assert!(parsed.warnings.is_empty());
    }

    #[test]
    fn ascii_and_binary_give_the_same_mesh() {
        let binary = parse(&binary_stl("", &unit_cube())).unwrap();
        let ascii = parse(ascii_stl("cube", &unit_cube()).as_bytes()).unwrap();
        assert_eq!(ascii.kind, StlKind::Ascii);
        assert_eq!(ascii.mesh, binary.mesh);
    }

    #[test]
    fn binary_header_starting_with_solid_is_still_binary() {
        // Real-world trap: exporters write "solid <name>" into the binary header.
        let bytes = binary_stl("solid exported by some CAD tool", &unit_cube());
        let parsed = parse(&bytes).unwrap();
        assert_eq!(parsed.kind, StlKind::Binary);
        assert_eq!(parsed.mesh.triangle_count(), 12);
    }

    #[test]
    fn ascii_tolerates_case_crlf_tabs_exponents_and_several_solids() {
        let text = "SOLID one\r\n\
            \tFACET NORMAL 0 0 0\r\n\
            \t\tOUTER LOOP\r\n\
            \t\t\tVERTEX 0.0 0.0 0.0\r\n\
            \t\t\tVERTEX 1.0E+00 0 0\r\n\
            \t\t\tVERTEX 0 1e0 0\r\n\
            \t\tENDLOOP\r\n\
            \tENDFACET\r\n\
            ENDSOLID one\r\n\
            \r\n\
            solid two\r\n\
            facet normal 0 0 1\r\n\
            outer loop\r\n\
            vertex 0 0 1\r\n\
            vertex 1 0 1\r\n\
            vertex 0 1 1\r\n\
            endloop\r\n\
            endfacet\r\n\
            endsolid two\r\n";
        let parsed = parse(text.as_bytes()).unwrap();
        assert_eq!(parsed.kind, StlKind::Ascii);
        assert_eq!(parsed.mesh.triangle_count(), 2);
        assert_eq!(parsed.mesh.vertex_count(), 6);
    }

    #[test]
    fn ascii_with_bare_carriage_returns_as_line_ends_is_read() {
        // The line end of the classic Mac OS: the OBJ and PLY readers take it, so does this.
        let text = ascii_stl("mac", &unit_cube()).replace('\n', "\r");
        assert!(!text.contains('\n'));
        let parsed = parse(text.as_bytes()).unwrap();
        assert_eq!(parsed.kind, StlKind::Ascii);
        assert_eq!(parsed.mesh.triangle_count(), 12);
        // ...and a vertex that is wrong is still reported on its own line.
        let broken = text.replacen("vertex", "vertex x", 1);
        let msg = parse(broken.as_bytes()).unwrap_err().to_string();
        assert!(msg.contains("line 4") && msg.contains("`x`"), "{msg}");
    }

    #[test]
    fn ascii_with_utf8_bom_is_accepted() {
        let mut bytes = UTF8_BOM.to_vec();
        bytes.extend_from_slice(ascii_stl("bom", &unit_cube()).as_bytes());
        assert_eq!(parse(&bytes).unwrap().mesh.triangle_count(), 12);
    }

    /// A binary STL with the count in its header replaced.
    fn with_count(count: u32, tail: &[u8]) -> Vec<u8> {
        let mut bytes = binary_stl("", &unit_cube());
        bytes[HEADER_LEN..BODY_START].copy_from_slice(&count.to_le_bytes());
        bytes.extend_from_slice(tail);
        bytes
    }

    #[test]
    fn a_count_of_zero_or_too_small_is_replaced_by_what_the_size_says() {
        // A writer that streams the triangles does not know their number when it writes the
        // header and leaves 0 (or a number that is out of date): the size of the file says it.
        for declared in [0, 6, 11] {
            let parsed = parse(&with_count(declared, &[])).unwrap();
            assert_eq!(parsed.kind, StlKind::Binary);
            assert_eq!(parsed.mesh.triangle_count(), 12, "declared {declared}");
            assert_eq!(
                parsed.warnings,
                [Warning::TriangleCountFromSize {
                    declared: declared as usize,
                    found: 12
                }]
            );
        }
        // Bytes that are not a whole triangle after them are still ignored, and said.
        let parsed = parse(&with_count(0, &[1; 7])).unwrap();
        assert_eq!(parsed.mesh.triangle_count(), 12);
        assert_eq!(parsed.warnings.len(), 2);
        assert!(parsed.warnings.contains(&Warning::TrailingBytes(7)));
        // Zeros after the triangles are padding, not triangles, when the count is not 0.
        let parsed = parse(&with_count(12, &[0; 100]));
        assert_eq!(parsed.unwrap().warnings, [Warning::TrailingBytes(100)]);
        let mut padded = binary_stl("", &unit_cube());
        padded.extend_from_slice(&[0; 100]);
        let parsed = parse(&padded).unwrap();
        assert_eq!(parsed.mesh.triangle_count(), 12);
        assert_eq!(parsed.warnings, [Warning::TrailingBytes(100)]);
        // Nothing to read after a count of 0, or only zeros, stays what it was.
        assert!(parse(&with_count(0, &[])[..BODY_START]).is_err());
        let zeros = parse(&[0; BODY_START + 500]).unwrap_err().to_string();
        assert!(zeros.contains("no triangles"), "{zeros}");
    }

    #[test]
    fn a_name_of_any_length_does_not_make_an_ascii_file_a_binary_one() {
        // The keywords were looked for in the first 4,096 bytes only; a first line longer than
        // that sent the file to the size check, which called it "truncated".
        let long = "N".repeat(5000);
        let parsed = parse(ascii_stl(&long, &unit_cube()).as_bytes()).unwrap();
        assert_eq!(parsed.kind, StlKind::Ascii);
        assert_eq!(parsed.mesh.triangle_count(), 12);
        // ...and with a carriage return only as line end.
        let text = ascii_stl(&long, &unit_cube()).replace('\n', "\r");
        assert_eq!(parse(text.as_bytes()).unwrap().mesh.triangle_count(), 12);
    }

    #[test]
    fn text_saved_as_utf16_is_named_as_such() {
        // What Windows editors call "Unicode", and what PowerShell 5 writes with `>`.
        let text = ascii_stl("cube", &unit_cube());
        for (bom, little_endian) in [([0xFF, 0xFE], true), ([0xFE, 0xFF], false)] {
            let mut bytes = bom.to_vec();
            for unit in text.encode_utf16() {
                bytes.extend(if little_endian {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                });
            }
            let msg = parse(&bytes).unwrap_err().to_string();
            assert!(msg.contains("UTF-16"), "{msg}");
            assert!(!msg.contains("truncated"), "{msg}");
        }
        // A binary file that merely starts with those two bytes is still binary.
        let mut header = vec![0xFF, 0xFE];
        header.extend_from_slice(b" a binary file");
        let mut bytes = binary_stl("", &unit_cube());
        bytes[..header.len()].copy_from_slice(&header);
        assert_eq!(parse(&bytes).unwrap().mesh.triangle_count(), 12);
    }

    #[test]
    fn solid_name_containing_the_word_vertex_is_not_a_vertex() {
        let text = ascii_stl("vertex", &unit_cube());
        assert_eq!(parse(text.as_bytes()).unwrap().mesh.triangle_count(), 12);
    }

    #[test]
    fn truncated_binary_reports_declared_and_actual_counts() {
        let mut bytes = binary_stl("", &unit_cube());
        bytes.truncate(bytes.len() - 120);
        let msg = parse(&bytes).unwrap_err().to_string();
        assert!(msg.contains("declares 12 triangles"), "{msg}");
        assert!(msg.contains("only 9"), "{msg}");
    }

    #[test]
    fn trailing_bytes_after_binary_body_are_ignored_with_a_warning() {
        let mut bytes = binary_stl("", &unit_cube());
        bytes.extend_from_slice(&[0u8; 7]);
        let parsed = parse(&bytes).unwrap();
        assert_eq!(parsed.mesh.triangle_count(), 12);
        assert_eq!(parsed.warnings, [Warning::TrailingBytes(7)]);
        assert!(parsed.warnings[0].to_string().contains("7 trailing bytes"));
    }

    #[test]
    fn non_finite_binary_coordinate_is_rejected() {
        let mut tris = unit_cube();
        tris[3][1][2] = f32::NAN;
        let msg = parse(&binary_stl("", &tris)).unwrap_err().to_string();
        assert!(msg.contains("triangle 3"), "{msg}");
    }

    #[test]
    fn ascii_errors_carry_the_line_number() {
        let text = "solid x\nfacet normal 0 0 0\nouter loop\nvertex 0 0 0\nvertex 1 oops 0\n";
        let msg = parse(text.as_bytes()).unwrap_err().to_string();
        assert!(msg.contains("line 5") && msg.contains("oops"), "{msg}");
    }

    #[test]
    fn ascii_with_incomplete_triangle_is_rejected() {
        let text = "solid x\nfacet normal 0 0 0\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nendloop\nendfacet\nendsolid x\n";
        let msg = parse(text.as_bytes()).unwrap_err().to_string();
        assert!(msg.contains("multiple of three"), "{msg}");
    }

    #[test]
    fn empty_and_garbage_input_are_rejected() {
        assert!(parse(b"").is_err());
        assert!(parse(b"hello world").is_err());
        assert!(parse(&[0u8; 84]).is_err(), "zero triangles");
        assert!(parse(b"solid x\nendsolid x\n").is_err(), "no facets");
    }

    #[test]
    fn missing_file_reports_its_path() {
        let err = read_file(Path::new("definitely/not/here.stl")).unwrap_err();
        assert!(matches!(err, Error::Io { .. }));
        assert!(err.to_string().contains("here.stl"));
    }
}
