//! STL reader (binary and ASCII).
//!
//! Detection is by structure, not by the first word: many exporters write
//! `solid` at the start of the 80-byte header of a *binary* file, so the
//! declared triangle count is checked against the file size first.

use std::fs;
use std::path::Path;

use crate::precision::{Digits, largest_coordinate};
use crate::{Error, InputFormat, Mesh, MeshBuilder, Result, Warning};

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

    // 3. Binary header followed by more data than declared (some tools pad the file).
    if let Some(count) = declared {
        match expected_len(count) {
            Some(len) if len < bytes.len() => {
                warnings.push(Warning::TrailingBytes(bytes.len() - len));
                return Ok(Detected::Binary(count));
            }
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

    Err(invalid("not recognised as binary or ASCII STL"))
}

/// True when the data starts with `solid` and contains a `facet`/`endsolid` keyword.
fn looks_like_ascii(bytes: &[u8]) -> bool {
    let text = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    let text = text.trim_ascii_start();
    if text.len() < 5 || !text[..5].eq_ignore_ascii_case(b"solid") {
        return false;
    }
    let head = &text[..text.len().min(SNIFF_LEN)];
    contains_ignore_case(head, b"facet") || contains_ignore_case(head, b"endsolid")
}

fn contains_ignore_case(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

fn parse_binary(bytes: &[u8], count: usize) -> Result<Mesh> {
    if count > MAX_TRIANGLES {
        return Err(invalid(format!(
            "{count} triangles is more than openSTL can index"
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

fn parse_ascii(bytes: &[u8]) -> Result<Mesh> {
    // Lossy keeps odd bytes in solid names harmless and copies nothing for valid UTF-8.
    let text = String::from_utf8_lossy(bytes);
    let mut builder = MeshBuilder::new();
    let mut corners = [[0f32; 3]; 3];
    let mut filled = 0;
    let mut digits = Digits::default();

    for (line_index, line) in text.lines().enumerate() {
        let line_no = line_index + 1;
        let mut words = line.split_ascii_whitespace();
        match words.next() {
            Some(word) if word.eq_ignore_ascii_case("vertex") => {}
            _ => continue,
        }
        for slot in &mut corners[filled] {
            let word = words.next().ok_or_else(|| {
                invalid(format!("line {line_no}: vertex needs three coordinates"))
            })?;
            let value: f32 = word
                .parse()
                .map_err(|_| invalid(format!("line {line_no}: invalid number `{word}`")))?;
            digits.see(word);
            if !value.is_finite() {
                return Err(invalid(format!(
                    "line {line_no}: NaN or infinite coordinate `{word}`"
                )));
            }
            *slot = value;
        }
        filled += 1;
        if filled == 3 {
            builder.push_triangle(corners);
            filled = 0;
        }
    }
    if filled != 0 {
        return Err(invalid("the number of vertices is not a multiple of three"));
    }
    let mut mesh = builder.finish();
    mesh.resolution = digits.step(largest_coordinate(&mesh.vertices));
    Ok(mesh)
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
    fn ascii_with_utf8_bom_is_accepted() {
        let mut bytes = UTF8_BOM.to_vec();
        bytes.extend_from_slice(ascii_stl("bom", &unit_cube()).as_bytes());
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
