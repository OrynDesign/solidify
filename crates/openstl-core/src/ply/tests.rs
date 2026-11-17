// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Tests of the PLY reader. Every file is written here, in code, in every encoding
//! and with every number type.

use super::*;
use crate::polygon::MAX_CORNERS;
use crate::step::testkit::{StepFile, verify};
use crate::testutil::{TempFile, Tri, damaged_cubes};
use crate::{ExportOptions, OutputFormat, analyze, export, export_blockers, load, repair};

/// The eight corners of a cube of edge `edge`, and its six faces as quads.
const CORNERS: [[u8; 3]; 8] = [
    [0, 0, 0],
    [1, 0, 0],
    [1, 1, 0],
    [0, 1, 0],
    [0, 0, 1],
    [1, 0, 1],
    [1, 1, 1],
    [0, 1, 1],
];
const QUADS: [[usize; 4]; 6] = [
    [0, 3, 2, 1],
    [4, 5, 6, 7],
    [0, 1, 5, 4],
    [3, 7, 6, 2],
    [0, 4, 7, 3],
    [1, 2, 6, 5],
];

/// A value written the way a PLY type is written in binary (or as text).
enum Value {
    Int(i64),
    Real(f64),
}

/// A PLY file being written: the header lines and the data, as text or as bytes.
struct Writer {
    format: &'static str,
    header: String,
    text: String,
    bytes: Vec<u8>,
}

impl Writer {
    fn new(format: &'static str) -> Self {
        Writer {
            format,
            header: format!("ply\nformat {format} 1.0\n"),
            text: String::new(),
            bytes: Vec::new(),
        }
    }

    fn binary(&self) -> bool {
        self.format != "ascii"
    }

    fn line(&mut self, text: &str) {
        self.header += text;
        self.header += "\n";
    }

    /// Puts a value of the type `kind` in the data.
    fn put(&mut self, kind: &str, value: Value) {
        if !self.binary() {
            self.text += &match value {
                Value::Int(n) => n.to_string(),
                Value::Real(r) => format!("{r}"),
            };
            self.text += " ";
            return;
        }
        let big = self.format == "binary_big_endian";
        let n = match value {
            Value::Int(n) => n,
            Value::Real(r) => r as i64,
        };
        let real = match value {
            Value::Int(n) => n as f64,
            Value::Real(r) => r,
        };
        macro_rules! bytes {
            ($v:expr) => {
                if big {
                    $v.to_be_bytes().to_vec()
                } else {
                    $v.to_le_bytes().to_vec()
                }
            };
        }
        let raw: Vec<u8> = match kind {
            "char" | "int8" => bytes!(n as i8),
            "uchar" | "uint8" => bytes!(n as u8),
            "short" | "int16" => bytes!(n as i16),
            "ushort" | "uint16" => bytes!(n as u16),
            "int" | "int32" => bytes!(n as i32),
            "uint" | "uint32" => bytes!(n as u32),
            "float" | "float32" => bytes!(real as f32),
            "double" | "float64" => bytes!(real),
            other => panic!("{other}"),
        };
        self.bytes.extend(raw);
    }

    fn newline(&mut self) {
        if !self.binary() {
            self.text += "\n";
        }
    }

    fn finish(self) -> Vec<u8> {
        let mut out = self.header.into_bytes();
        out.extend(b"end_header\n");
        out.extend(self.text.into_bytes());
        out.extend(self.bytes);
        out
    }
}

/// A cube of edge 2 of quads: coordinates of type `coord`, corner counts of type
/// `count`, corner numbers of type `index`; with `extras`, properties that are not
/// wanted in the vertices and in the faces, which have to be stepped over.
fn cube(format: &'static str, coord: &str, count: &str, index: &str, extras: bool) -> Vec<u8> {
    let mut w = Writer::new(format);
    w.line("comment a cube");
    w.line("obj_info made by the tests");
    w.line("element vertex 8");
    for axis in ["x", "y", "z"] {
        w.line(&format!("property {coord} {axis}"));
    }
    if extras {
        for p in ["nx", "ny", "nz"] {
            w.line(&format!("property float {p}"));
        }
        for p in ["red", "green", "blue", "alpha"] {
            w.line(&format!("property uchar {p}"));
        }
        w.line("property double confidence");
    }
    w.line("element face 6");
    if extras {
        w.line("property uchar flags");
    }
    w.line(&format!("property list {count} {index} vertex_indices"));
    if extras {
        w.line("property list uchar float texcoord");
    }
    for corner in CORNERS {
        for c in corner {
            w.put(coord, Value::Real(f64::from(c) * 2.0));
        }
        if extras {
            for _ in 0..3 {
                w.put("float", Value::Real(0.5));
            }
            for k in 0..4 {
                w.put("uchar", Value::Int(10 * k));
            }
            w.put("double", Value::Real(0.25));
        }
        w.newline();
    }
    for quad in QUADS {
        if extras {
            w.put("uchar", Value::Int(7));
        }
        w.put(count, Value::Int(4));
        for c in quad {
            w.put(index, Value::Int(c as i64));
        }
        if extras {
            w.put("uchar", Value::Int(3));
            for k in 0..3 {
                w.put("float", Value::Real(f64::from(k)));
            }
        }
        w.newline();
    }
    w.finish()
}

fn read(bytes: &[u8]) -> Result<ParsedPly> {
    parse(bytes)
}

fn error(bytes: &[u8]) -> String {
    read(bytes).unwrap_err().to_string()
}

fn text_error(text: &str) -> String {
    error(text.as_bytes())
}

fn check_cube(parsed: &ParsedPly, what: &str) {
    assert!(parsed.warnings.is_empty(), "{what}");
    assert_eq!(parsed.mesh.vertex_count(), 8, "{what}");
    assert_eq!(parsed.mesh.triangle_count(), 12, "{what}");
    let report = analyze(&parsed.mesh);
    assert!(report.is_valid_solid(), "{what}: {report}");
    assert_eq!(report.signed_volume, 8.0, "{what}");
}

#[test]
fn a_cube_reads_in_every_encoding_with_every_type_and_every_extra() {
    let formats = ["ascii", "binary_little_endian", "binary_big_endian"];
    let coords = [
        "float", "float32", "double", "float64", "int", "short", "uchar",
    ];
    let lists = [
        ("uchar", "int"),
        ("uint8", "uint32"),
        ("uchar", "uchar"),
        ("short", "short"),
        ("int", "uint"),
        ("ushort", "ushort"),
        ("char", "int8"),
        ("uint", "int"),
    ];
    for format in formats {
        for coord in coords {
            for (count, index) in lists {
                for extras in [false, true] {
                    let what = format!("{format} {coord} {count}/{index} extras={extras}");
                    let file = cube(format, coord, count, index, extras);
                    check_cube(
                        &read(&file).unwrap_or_else(|e| panic!("{what}: {e}")),
                        &what,
                    );
                }
            }
        }
    }
}

#[test]
fn other_elements_are_stepped_over_wherever_they_are() {
    for format in ["ascii", "binary_little_endian", "binary_big_endian"] {
        // Elements of several kinds before the vertices, between them and the faces,
        // and after: scalars, lists of both sorts, one with no value at all.
        let mut w = Writer::new(format);
        w.line("element camera 2");
        w.line("property double focal");
        w.line("property list uchar float matrix");
        w.line("element vertex 8");
        for axis in ["x", "y", "z"] {
            w.line(&format!("property float {axis}"));
        }
        w.line("element edge 3");
        w.line("property int vertex1");
        w.line("property int vertex2");
        w.line("property uchar flags");
        w.line("element face 6");
        w.line("property list uchar int vertex_indices");
        w.line("element material 2");
        w.line("property list uchar char name");
        w.line("element empty 100000000");
        for k in 0..2 {
            w.put("double", Value::Real(1.5));
            w.put("uchar", Value::Int(2));
            w.put("float", Value::Real(f64::from(k)));
            w.put("float", Value::Real(9.0));
            w.newline();
        }
        for corner in CORNERS {
            for c in corner {
                w.put("float", Value::Real(f64::from(c) * 2.0));
            }
            w.newline();
        }
        for e in 0..3 {
            w.put("int", Value::Int(e));
            w.put("int", Value::Int(e + 1));
            w.put("uchar", Value::Int(1));
            w.newline();
        }
        for quad in QUADS {
            w.put("uchar", Value::Int(4));
            for c in quad {
                w.put("int", Value::Int(c as i64));
            }
            w.newline();
        }
        for _ in 0..2 {
            w.put("uchar", Value::Int(3));
            for ch in 0..3 {
                w.put("char", Value::Int(65 + ch));
            }
            w.newline();
        }
        check_cube(&read(&w.finish()).unwrap(), format);
    }
}

#[test]
fn faces_that_come_before_the_vertices_are_read_and_checked_afterwards() {
    let text = "ply\nformat ascii 1.0\nelement face 1\nproperty list uchar int vertex_indices\n\
                element vertex 3\nproperty float x\nproperty float y\nproperty float z\nend_header\n\
                3 0 1 2\n0 0 0\n1 0 0\n0 1 0\n";
    assert_eq!(read(text.as_bytes()).unwrap().mesh.triangle_count(), 1);
    let bad = text.replace("3 0 1 2", "3 0 1 5");
    assert!(text_error(&bad).contains("refers to vertex 5, but the file has 3"));
}

#[test]
fn a_header_may_end_its_lines_with_cr_lf_or_a_bare_cr() {
    let unix = String::from_utf8(cube("ascii", "float", "uchar", "int", false)).unwrap();
    let reference = read(unix.as_bytes()).unwrap().mesh;
    for ending in ["\r\n", "\r"] {
        let converted = unix.replace('\n', ending);
        assert_eq!(
            read(converted.as_bytes()).unwrap().mesh,
            reference,
            "{ending:?}"
        );
    }
    // And a binary file with a CR LF header keeps its data intact.
    let mut binary = cube("binary_little_endian", "float", "uchar", "int", false);
    let header_end = binary
        .windows(11)
        .position(|w| w == b"end_header\n")
        .unwrap();
    let (head, data) = binary.split_at(header_end);
    let mut crlf = String::from_utf8(head.to_vec())
        .unwrap()
        .replace('\n', "\r\n")
        .into_bytes();
    crlf.extend(b"end_header\r\n");
    crlf.extend(&data[11..]);
    binary = crlf;
    check_cube(&read(&binary).unwrap(), "binary with a CR LF header");
}

#[test]
fn faces_with_more_corners_are_cut_and_a_concave_prism_comes_out_closed() {
    // An L-shaped prism of height 2: concave hexagons at its ends, quads on its sides.
    let l = [[0, 0], [2, 0], [2, 1], [1, 1], [1, 2], [0, 2]];
    for format in ["ascii", "binary_big_endian"] {
        let mut w = Writer::new(format);
        w.line("element vertex 12");
        for axis in ["x", "y", "z"] {
            w.line(&format!("property float {axis}"));
        }
        w.line("element face 8");
        w.line("property list uchar int vertex_index"); // the other usual name
        for z in [0, 2] {
            for [x, y] in l {
                for c in [x, y, z] {
                    w.put("float", Value::Real(f64::from(c)));
                }
                w.newline();
            }
        }
        let mut faces: Vec<Vec<i64>> = vec![(0..6).rev().collect(), (6..12).collect()];
        for k in 0..6i64 {
            let next = (k + 1) % 6;
            faces.push(vec![k, next, next + 6, k + 6]);
        }
        for face in faces {
            w.put("uchar", Value::Int(face.len() as i64));
            for c in face {
                w.put("int", Value::Int(c));
            }
            w.newline();
        }
        let parsed = read(&w.finish()).unwrap();
        assert_eq!(parsed.mesh.triangle_count(), 4 + 4 + 12);
        let report = analyze(&parsed.mesh);
        assert!(report.is_valid_solid(), "{format}: {report}");
        assert!((report.signed_volume - 6.0).abs() < 1e-9);
    }
}

#[test]
fn vertices_at_the_same_place_become_one_and_separate_pieces_are_separate_shells() {
    // Two triangles that each write their own corners.
    let text = "ply\nformat ascii 1.0\nelement vertex 6\nproperty float x\nproperty float y\n\
                property float z\nelement face 2\nproperty list uchar int vertex_indices\n\
                end_header\n0 0 0\n1 0 0\n0 1 0\n1 0 0\n1 1 0\n0 1 0\n3 0 1 2\n3 3 4 5\n";
    let parsed = read(text.as_bytes()).unwrap();
    assert_eq!(
        (parsed.mesh.vertex_count(), parsed.mesh.triangle_count()),
        (4, 2)
    );

    // Two cubes apart in one file: nothing tells them apart as objects, so they are
    // not refused: they are two shells, as in an STL.
    let mut w = Writer::new("binary_little_endian");
    w.line("element vertex 16");
    for axis in ["x", "y", "z"] {
        w.line(&format!("property float {axis}"));
    }
    w.line("element face 12");
    w.line("property list uchar int vertex_indices");
    for shift in [0.0, 5.0] {
        for corner in CORNERS {
            for (axis, c) in corner.iter().enumerate() {
                w.put(
                    "float",
                    Value::Real(f64::from(*c) + if axis == 0 { shift } else { 0.0 }),
                );
            }
        }
    }
    for offset in [0, 8] {
        for quad in QUADS {
            w.put("uchar", Value::Int(4));
            for c in quad {
                w.put("int", Value::Int(c as i64 + offset));
            }
        }
    }
    let parsed = read(&w.finish()).unwrap();
    assert_eq!(analyze(&parsed.mesh).shells, 2);
}

#[test]
fn mistakes_in_the_header_are_refused_with_their_line() {
    let cases: [(&str, &str); 16] = [
        (
            "solid cube\nfacet normal 0 0 1\n",
            "does not start with the word `ply`",
        ),
        ("ply\n", "no `end_header`"),
        ("ply\nend_header\n", "no `format` line"),
        (
            "ply\nformat text 1.0\nend_header\n",
            "line 2: `text` is not a PLY format",
        ),
        (
            "ply\nformat ascii 1.0\nwhat 1\nend_header\n",
            "line 3: `what` is not a statement",
        ),
        (
            "ply\nformat ascii 1.0\nproperty float x\nend_header\n",
            "line 3: a property comes before any element",
        ),
        (
            "ply\nformat ascii 1.0\nelement vertex\nend_header\n",
            "line 3: an element needs a name and a count",
        ),
        (
            "ply\nformat ascii 1.0\nelement vertex many\nend_header\n",
            "line 3: `many` is not a number",
        ),
        (
            "ply\nformat ascii 1.0\nelement vertex 1\nproperty quad x\nend_header\n",
            "line 4: `quad` is not a PLY number type",
        ),
        (
            "ply\nformat ascii 1.0\nelement vertex 1\nproperty x\nend_header\n",
            "line 4: a property is",
        ),
        (
            "ply\nformat ascii 1.0\nelement face 1\nproperty list float int vertex_indices\nend_header\n",
            "line 4: the list `vertex_indices` has to be counted with a whole number",
        ),
        (
            "ply\nformat ascii 1.0\nelement vertex 1\nelement vertex 2\nend_header\n",
            "line 4: the element `vertex` is declared twice",
        ),
        (
            "ply\nformat ascii 1.0\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n",
            "no `vertex` element",
        ),
        (
            "ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\nproperty float y\nend_header\n0 0\n",
            "no `x`, `y` and `z`",
        ),
        (
            "ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\nproperty float y\nproperty float z\nelement face 1\nproperty int flags\nend_header\n0 0 0\n1\n",
            "no `vertex_indices` list",
        ),
        (
            "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nend_header\n0 0 0\n1 0 0\n0 1 0\n",
            "no faces: it is a point cloud",
        ),
    ];
    for (text, wanted) in cases {
        let message = text_error(text);
        assert!(message.contains(wanted), "{text:?}: {message}");
    }
    // A binary file does not start with `ply` either.
    assert!(error(&[0x64, 0x86, 3, 0, 0, 0, 0, 0]).contains("does not start with the word `ply`"));
    // Not text in the header.
    assert!(error(b"ply\nformat ascii 1.0\n\0\0\0\n").contains("the header is not text"));
}

#[test]
fn a_list_of_corners_numbered_with_real_numbers_is_refused() {
    let text = "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\n\
                property float z\nelement face 1\nproperty list uchar float vertex_indices\n\
                end_header\n0 0 0\n1 0 0\n0 1 0\n3 0 1 2\n";
    assert!(text_error(text).contains("numbered with whole numbers"));
}

#[test]
fn mistakes_in_the_data_say_where_they_are() {
    let head = "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\n\
                property float z\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n";
    let cases: [(String, &str); 9] = [
        (
            format!("{head}0 0 0\n1 0 0\n0 x 0\n3 0 1 2\n"),
            "`x` is not a number, in vertex 2 (line 12)",
        ),
        (
            format!("{head}0 0 0\n1 0 0\n0 1\n"),
            "the file ends too soon, in vertex 2 (line 13)",
        ),
        (
            format!("{head}0 0 0\n1 0 0\n0 nan 0\n3 0 1 2\n"),
            "vertex 2 has a NaN or infinite coordinate",
        ),
        (
            format!("{head}0 0 0\n1 0 0\n0 1 0\n3 0 1 7\n"),
            "face 0 refers to vertex 7, but the file has 3 (line 13)",
        ),
        (
            format!("{head}0 0 0\n1 0 0\n0 1 0\n3 0 1 -1\n"),
            "face 0 has the vertex number -1, which does not exist",
        ),
        (
            format!("{head}0 0 0\n1 0 0\n0 1 0\n2 0 1\n"),
            "face 0 has 2 corners, and a face needs at least three",
        ),
        (
            format!("{head}0 0 0\n1 0 0\n0 1 0\n1500 0 1\n"),
            "face 0 has 1500 corners, more than the 1000",
        ),
        (
            format!("{head}0 0 0\n1 0 0\n0 1 0\n3.5 0 1 2\n"),
            "`3.5` is not a whole number, in face 0",
        ),
        (
            format!("{head}0 0 0\n1 0 0\n0 1 0\n"),
            "the file ends too soon, in face 0",
        ),
    ];
    for (text, wanted) in cases {
        let message = text_error(&text);
        assert!(message.contains(wanted), "{text:?}: {message}");
    }
}

#[test]
fn a_binary_file_that_is_cut_short_says_the_byte() {
    let file = cube("binary_little_endian", "float", "uchar", "int", false);
    let header_end = file.windows(11).position(|w| w == b"end_header\n").unwrap() + 11;
    // Cut in the middle of the vertices, and of the faces.
    let message = error(&file[..header_end + 40]);
    assert!(
        message.contains("the header declares 8 vertices but the file has room for 3"),
        "{message}"
    );
    let message = error(&file[..file.len() - 5]);
    assert!(
        message.contains("the file ends too soon, in face 5 (byte"),
        "{message}"
    );
    // And a count that lies about a big file does not make a big allocation.
    let lie = "ply\nformat binary_little_endian 1.0\nelement vertex 4000000000\n\
               property float x\nproperty float y\nproperty float z\nend_header\n";
    let started = std::time::Instant::now();
    assert!(error(lie.as_bytes()).contains("room for 0"));
    let lie = lie.replace("binary_little_endian", "ascii");
    assert!(error(lie.as_bytes()).contains("the file ends too soon"));
    // The same for an element that is stepped over, in text.
    let skipped = "ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\nproperty float y\n\
                   property float z\nelement hole 4000000000000000\nproperty float a\nend_header\n0 0 0\n";
    assert!(error(skipped.as_bytes()).contains("the file ends too soon, in hole 0"));
    // And in binary, where the size is known without reading it.
    let skipped = skipped
        .replace("ascii", "binary_little_endian")
        .replace("0 0 0\n", "");
    let mut skipped = skipped.into_bytes();
    skipped.extend([0u8; 12]);
    assert!(error(&skipped).contains("the file ends too soon, in the `hole` element"));
    assert!(started.elapsed().as_secs() < 5);
}

#[test]
fn triangle_strips_are_refused_by_name_and_an_empty_strip_element_is_not() {
    let head = "ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\n\
                property float z\nelement face 1\nproperty list uchar int vertex_indices\n\
                element tristrips ";
    let strips = format!(
        "{head}1\nproperty list int int vertex_indices\nend_header\n0 0 0\n1 0 0\n0 1 0\n3 0 1 2\n3 0 1 2\n"
    );
    match read(strips.as_bytes()).unwrap_err() {
        Error::UnsupportedFeature { feature, format } => {
            assert_eq!(format, InputFormat::Ply);
            assert!(feature.contains("tristrips"), "{feature}");
        }
        other => panic!("{other}"),
    }
    let empty = format!(
        "{head}0\nproperty list int int vertex_indices\nend_header\n0 0 0\n1 0 0\n0 1 0\n3 0 1 2\n"
    );
    assert_eq!(read(empty.as_bytes()).unwrap().mesh.triangle_count(), 1);
}

#[test]
fn load_reads_a_ply_file_that_declares_no_unit_and_a_double_comes_out_as_designed() {
    // 25.4 as a double in a big-endian binary file: rounded to f32 it is the f32 of
    // 25.4, which the STEP writer writes as 25.4.
    let mut w = Writer::new("binary_big_endian");
    w.line("element vertex 8");
    for axis in ["x", "y", "z"] {
        w.line(&format!("property double {axis}"));
    }
    w.line("element face 6");
    w.line("property list uchar int vertex_indices");
    for corner in CORNERS {
        for c in corner {
            w.put("double", Value::Real(f64::from(c) * 25.4));
        }
    }
    for quad in QUADS {
        w.put("uchar", Value::Int(4));
        for c in quad {
            w.put("int", Value::Int(c as i64));
        }
    }
    let file = TempFile::new("part.PLY", &w.finish());
    let model = load(file.path()).unwrap();
    assert_eq!(model.format, InputFormat::Ply);
    assert_eq!((model.stl_kind, model.declared_unit), (None, None));
    assert!(model.report.is_valid_solid(), "{}", model.report);
    let output = file.path().with_extension("step");
    let report = export(
        &model,
        OutputFormat::Step,
        &output,
        &ExportOptions::default(),
    )
    .unwrap();
    assert_eq!((report.faces, report.solids), (6, 1));
    let step = std::fs::read_to_string(&output).unwrap();
    assert!(
        step.contains("CARTESIAN_POINT('',(25.4,25.4,25.4))"),
        "{step}"
    );
    verify(&StepFile::parse(&step));
}

#[test]
fn load_names_the_format_of_a_bad_ply() {
    let file = TempFile::new(
        "bad.ply",
        b"ply\nformat ascii 1.0\nelement vertex 1\nend_header\n",
    );
    let error = load(file.path()).unwrap_err();
    assert!(
        matches!(
            error,
            Error::InvalidFile {
                format: InputFormat::Ply,
                ..
            }
        ),
        "{error}"
    );
    assert!(
        error.to_string().starts_with("invalid PLY file:"),
        "{error}"
    );
}

/// A PLY of `triangles`, a vertex for each corner, as text or as little-endian binary.
fn ply_of(triangles: &[Tri], format: &'static str) -> Vec<u8> {
    ply_with(triangles, format, "float")
}

/// [`ply_of`] with the coordinates of the type `kind` (`float` or `double`).
fn ply_with(triangles: &[Tri], format: &'static str, kind: &str) -> Vec<u8> {
    let mut w = Writer::new(format);
    w.line(&format!("element vertex {}", 3 * triangles.len()));
    for axis in ["x", "y", "z"] {
        w.line(&format!("property {kind} {axis}"));
    }
    w.line(&format!("element face {}", triangles.len()));
    w.line("property list uchar int vertex_indices");
    for triangle in triangles {
        for corner in triangle {
            for c in corner {
                w.put(kind, Value::Real(f64::from(*c)));
            }
            w.newline();
        }
    }
    for k in 0..triangles.len() as i64 {
        w.put("uchar", Value::Int(3));
        for c in 0..3 {
            w.put("int", Value::Int(3 * k + c));
        }
        w.newline();
    }
    w.finish()
}

#[test]
fn a_part_far_from_its_origin_is_centred_when_its_numbers_can_be_but_the_floats_of_a_binary_file_are_final()
 {
    let far = crate::testutil::cube([600.0, -250.0, 15.0], 1.0, false);
    // Text and `double`s: the numbers are rounded to `f32` after a round centre is taken off.
    for (format, kind) in [
        ("ascii", "float"),
        ("ascii", "double"),
        ("binary_little_endian", "double"),
        ("binary_big_endian", "double"),
    ] {
        let parsed = read(&ply_with(&far, format, kind)).unwrap();
        // The middle of the cube, 600.5, -249.5 and 15.5, to whole millimetres (the size of the
        // cube is 1): a corner is at most one from the centre.
        assert_eq!(parsed.mesh.offset, [601.0, -250.0, 16.0], "{format} {kind}");
        assert!(
            parsed
                .mesh
                .vertices
                .iter()
                .flatten()
                .all(|c| c.abs() <= 1.0),
            "{format} {kind}: {:?}",
            parsed.mesh.vertices
        );
        // Put back, the corners are where the file has them, to the last digit.
        let at: Vec<[f64; 3]> = parsed
            .mesh
            .vertices
            .iter()
            .map(|v| std::array::from_fn(|i| f64::from(v[i]) + parsed.mesh.offset[i]))
            .collect();
        assert!(
            at.contains(&[601.0, -249.0, 16.0]),
            "{format} {kind}: {at:?}"
        );
    }
    // `float`s in a binary file are what the file holds: nothing is taken off.
    for format in ["binary_little_endian", "binary_big_endian"] {
        let parsed = read(&ply_with(&far, format, "float")).unwrap();
        assert_eq!(parsed.mesh.offset, [0.0; 3], "{format}");
        assert!(
            parsed.mesh.vertices.contains(&[601.0, -249.0, 16.0]),
            "{format}"
        );
    }
}

#[test]
fn a_damaged_ply_is_repaired_whatever_its_encoding() {
    for format in ["ascii", "binary_little_endian"] {
        for (damage, triangles) in damaged_cubes() {
            let what = format!("{format}, {damage}");
            let file = TempFile::new("damaged.ply", &ply_of(&triangles, format));
            let model = load(file.path()).unwrap();
            assert!(!export_blockers(&model).is_empty(), "{what}: not damaged");
            let done = repair(&model).unwrap_or_else(|| panic!("{what}: nothing repaired"));
            assert!(export_blockers(&done.model).is_empty(), "{what}");
            assert!(
                (done.model.report.signed_volume - 1.0).abs() < 1e-5,
                "{what}"
            );
            assert_eq!(done.model.format, InputFormat::Ply, "{what}");
            assert_eq!(done.model.declared_unit, None, "{what}");
            assert_eq!(done.model.warnings, done.repairs.warnings(), "{what}");
            assert!(!done.model.warnings.is_empty(), "{what}");
        }
    }
}

#[test]
fn a_damaged_file_never_panics() {
    for format in ["ascii", "binary_little_endian", "binary_big_endian"] {
        let sample = cube(format, "float", "uchar", "int", true);
        for len in 0..=sample.len() {
            let _ = parse(&sample[..len]);
        }
        for at in 0..sample.len() {
            for flip in [0xFFu8, 0x00, 0x20, b'-', b'9'] {
                let mut bad = sample.clone();
                bad[at] = flip;
                let _ = parse(&bad);
            }
        }
    }
    // A face with as many corners as the limit is cut; one more is refused.
    let ring = |n: usize| -> String {
        let mut text = format!(
            "ply\nformat ascii 1.0\nelement vertex {n}\nproperty float x\nproperty float y\n\
             property float z\nelement face 1\nproperty list int int vertex_indices\nend_header\n"
        );
        for k in 0..n {
            let angle = std::f64::consts::TAU * k as f64 / n as f64;
            text += &format!("{} {} 0\n", 10.0 * angle.cos(), 10.0 * angle.sin());
        }
        text += &format!("{n}");
        for k in 0..n {
            text += &format!(" {k}");
        }
        text + "\n"
    };
    assert_eq!(
        read(ring(MAX_CORNERS).as_bytes())
            .unwrap()
            .mesh
            .triangle_count(),
        MAX_CORNERS - 2
    );
    assert!(text_error(&ring(MAX_CORNERS + 1)).contains("more than the 1000"));
}
