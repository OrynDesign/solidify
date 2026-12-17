// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Tests of the batch engine. Every file is written here, in code, in a folder of its
//! own that is removed afterwards.

use super::*;
use crate::testutil::{binary_stl, damaged_cubes, unit_cube};
use crate::{FaceMode, MeshBuilder, Warning, analyse};
use std::sync::atomic::AtomicUsize;

// --- Files made in code ----------------------------------------------------------------

/// A folder in the temporary directory, removed when dropped.
struct Dir {
    path: PathBuf,
}

impl Dir {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "solidify-batch-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Dir { path }
    }

    /// Writes `bytes` to `relative` (folders are made) and gives the path.
    fn file(&self, relative: &str, bytes: &[u8]) -> PathBuf {
        let path = self.path.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn at(&self, relative: &str) -> PathBuf {
        self.path.join(relative)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn stl_cube() -> Vec<u8> {
    binary_stl("cube", &unit_cube())
}

/// `objects` cubes of edge 1 as an OBJ, one `o` object each.
fn obj_cubes(objects: usize) -> String {
    const FACES: [[usize; 4]; 6] = [
        [1, 4, 3, 2],
        [5, 6, 7, 8],
        [1, 2, 6, 5],
        [4, 8, 7, 3],
        [1, 5, 8, 4],
        [2, 3, 7, 6],
    ];
    let mut text = String::new();
    for k in 0..objects {
        text += &format!("o cube{k}\n");
        for corner in 0..8usize {
            // The corners go round the bottom square, then round the top one.
            let (y, z) = ((corner >> 1) & 1, corner >> 2);
            let x = (corner & 1) ^ y;
            text += &format!("v {} {y} {z}\n", x + 3 * k);
        }
        for face in FACES {
            let ids: Vec<String> = face.iter().map(|i| (i + 8 * k).to_string()).collect();
            text += &format!("f {}\n", ids.join(" "));
        }
    }
    text
}

fn ply_cube() -> String {
    let corners = [
        [0, 0, 0],
        [1, 0, 0],
        [1, 1, 0],
        [0, 1, 0],
        [0, 0, 1],
        [1, 0, 1],
        [1, 1, 1],
        [0, 1, 1],
    ];
    let quads = [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [3, 7, 6, 2],
        [0, 4, 7, 3],
        [1, 2, 6, 5],
    ];
    let mut text = String::from(
        "ply\nformat ascii 1.0\nelement vertex 8\nproperty float x\nproperty float y\n\
         property float z\nelement face 6\nproperty list uchar int vertex_indices\nend_header\n",
    );
    for [x, y, z] in corners {
        text += &format!("{x} {y} {z}\n");
    }
    for [a, b, c, d] in quads {
        text += &format!("4 {a} {b} {c} {d}\n");
    }
    text
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A ZIP archive with stored (not compressed) entries.
fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut directory = Vec::new();
    for (name, contents) in entries {
        let crc = crc32(contents);
        let offset = out.len() as u32;
        out.extend(0x0403_4b50u32.to_le_bytes());
        out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        out.extend(crc.to_le_bytes());
        out.extend((contents.len() as u32).to_le_bytes());
        out.extend((contents.len() as u32).to_le_bytes());
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(name.as_bytes());
        out.extend(*contents);
        directory.extend(0x0201_4b50u32.to_le_bytes());
        directory.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        directory.extend(crc.to_le_bytes());
        directory.extend((contents.len() as u32).to_le_bytes());
        directory.extend((contents.len() as u32).to_le_bytes());
        directory.extend((name.len() as u16).to_le_bytes());
        directory.extend([0; 12]);
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let count = entries.len() as u16;
    let directory_at = out.len() as u32;
    out.extend(&directory);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0, 0, 0, 0]);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((directory.len() as u32).to_le_bytes());
    out.extend(directory_at.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// A 3MF of one cube of edge 1, declaring `unit`.
fn threemf_cube(unit: &str) -> Vec<u8> {
    let mut builder = MeshBuilder::new();
    for triangle in unit_cube() {
        builder.push_triangle(triangle);
    }
    let mesh = builder.finish();
    let mut xml = String::new();
    for [x, y, z] in &mesh.vertices {
        xml += &format!(r#"<vertex x="{x}" y="{y}" z="{z}"/>"#);
    }
    let mut triangles = String::new();
    for [a, b, c] in &mesh.triangles {
        triangles += &format!(r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#);
    }
    let model = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="{unit}" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
<resources><object id="1" type="model"><mesh><vertices>{xml}</vertices><triangles>{triangles}</triangles></mesh></object></resources>
<build><item objectid="1"/></build></model>"#
    );
    zip(&[
        ("[Content_Types].xml", b"<Types/>"),
        (
            "_rels/.rels",
            br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#,
        ),
        ("3D/3dmodel.model", model.as_bytes()),
    ])
}

fn paths(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| match entry {
            Entry::Input(input) => input
                .path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            Entry::Problem(problem) => format!("!{:?}", problem.kind),
        })
        .collect()
}

fn names(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

fn input(path: &Path) -> Input {
    Input {
        path: path.to_path_buf(),
        root: None,
    }
}

// --- Glob patterns -----------------------------------------------------------------------

#[test]
fn a_pattern_matches_like_a_shell_glob_without_regard_to_case() {
    for (pattern, name, expected) in [
        ("*.stl", "part.stl", true),
        ("*.stl", "PART.STL", true),
        ("*.stl", "part.stl.bak", false),
        ("*", "", true),
        ("*", "anything", true),
        ("a*b*c", "aXXbYYc", true),
        ("a*b*c", "aXXbYY", false),
        ("a*a*a", "aaa", true),
        ("a*a*a", "aa", false),
        ("*.s?l", "x.stl", true),
        ("*.s?l", "x.sl", false),
        ("part-[0-9].stl", "part-7.stl", true),
        ("part-[0-9].stl", "part-x.stl", false),
        ("part-[!0-9].stl", "part-x.stl", true),
        ("part-[!0-9].stl", "part-7.stl", false),
        ("[abc]*", "banana", true),
        ("[abc]*", "date", false),
        // A bracket that is never closed is an ordinary character.
        ("a[b", "a[b", true),
        ("a[b", "ab", false),
        ("x*", "x", true),
        ("?", "", false),
        ("é*", "Éa", true),
    ] {
        assert_eq!(matches(pattern, name), expected, "{pattern} against {name}");
    }
}

#[test]
fn a_pattern_finds_files_at_any_depth_and_skips_hidden_ones() {
    let dir = Dir::new();
    dir.file("a/x.stl", b"");
    dir.file("a/Y.STL", b"");
    dir.file("a/z.ply", b"");
    dir.file("a/.dot.stl", b"");
    dir.file("a/sub/deep.stl", b"");
    dir.file("b/w.ply", b"");
    dir.file(".hidden/h.stl", b"");

    let found = |pattern: &str| names(&expand_glob(&dir.at(pattern)));
    assert_eq!(found("a/*.stl"), ["x.stl", "Y.STL"]);
    assert_eq!(found("a/.*.stl"), [".dot.stl"]);
    assert_eq!(found("*/*.ply"), ["z.ply", "w.ply"]);
    assert_eq!(found("?/w.ply"), ["w.ply"]);
    assert_eq!(found("[ab]/*.ply"), ["z.ply", "w.ply"]);
    assert_eq!(found("**/*.stl"), ["x.stl", "Y.STL", "deep.stl"]);
    assert_eq!(found("a/**/deep.stl"), ["deep.stl"]);
    assert_eq!(found("a/x.stl"), ["x.stl"]);
    assert!(found("a/*.obj").is_empty());
    assert!(found("nothing/*.stl").is_empty());
}

// --- Collecting --------------------------------------------------------------------------

#[test]
fn a_folder_gives_its_models_sorted_and_not_those_of_its_subfolders() {
    let dir = Dir::new();
    for name in [
        "b.stl",
        "A.3mf",
        "c.obj",
        "d.ply",
        "notes.txt",
        ".hidden.stl",
        "e.STL",
    ] {
        dir.file(name, b"");
    }
    dir.file("sub/deep.stl", b"");
    let entries = collect(std::slice::from_ref(&dir.path), &Selection::default());
    assert_eq!(
        paths(&entries),
        ["A.3mf", "b.stl", "c.obj", "d.ply", "e.STL"]
    );
    let Entry::Input(first) = &entries[0] else {
        panic!("not a model");
    };
    assert_eq!(first.root.as_deref(), Some(dir.path.as_path()));
}

#[test]
fn recursion_and_the_format_filter_apply_to_folders() {
    let dir = Dir::new();
    for name in [
        "a.stl",
        "b.3mf",
        "sub/c.stl",
        "sub/d.obj",
        "sub/deeper/e.ply",
    ] {
        dir.file(name, b"");
    }
    let all = Selection {
        recursive: true,
        formats: vec![],
    };
    assert_eq!(
        paths(&collect(std::slice::from_ref(&dir.path), &all)),
        ["a.stl", "b.3mf", "c.stl", "d.obj", "e.ply"]
    );
    let only_stl = Selection {
        recursive: true,
        formats: vec![InputFormat::Stl],
    };
    assert_eq!(
        paths(&collect(std::slice::from_ref(&dir.path), &only_stl)),
        ["a.stl", "c.stl"]
    );
    let two = Selection {
        recursive: false,
        formats: vec![InputFormat::Obj, InputFormat::ThreeMf],
    };
    assert_eq!(
        paths(&collect(std::slice::from_ref(&dir.path), &two)),
        ["b.3mf"]
    );
}

#[test]
fn a_file_named_by_itself_is_taken_whatever_the_filter() {
    let dir = Dir::new();
    let stl = dir.file("a.stl", b"");
    let obj = dir.file("b.obj", b"");
    let selection = Selection {
        recursive: false,
        formats: vec![InputFormat::Obj],
    };
    assert_eq!(paths(&collect(&[stl, obj], &selection)), ["a.stl", "b.obj"]);
}

#[test]
fn what_cannot_be_used_is_said_and_the_rest_is_kept() {
    let dir = Dir::new();
    let good = dir.file("good.stl", b"");
    let text = dir.file("notes.txt", b"");
    dir.file("empty/readme.md", b"");
    let entries = collect(
        &[
            good,
            text.clone(),
            dir.at("missing.stl"),
            dir.at("empty"),
            dir.at("*.xyz"),
        ],
        &Selection::default(),
    );
    assert_eq!(
        paths(&entries),
        [
            "good.stl",
            "!Unsupported",
            "!Missing",
            "!EmptyFolder",
            "!NoMatch"
        ]
    );
    let Entry::Problem(problem) = &entries[1] else {
        panic!("not a problem");
    };
    assert_eq!(problem.argument, text);
    assert!(problem.reason().contains("STL, 3MF, OBJ, PLY"));
}

#[test]
fn a_file_reached_twice_is_converted_once() {
    let dir = Dir::new();
    let a = dir.file("a.stl", b"");
    dir.file("b.stl", b"");
    let entries = collect(
        &[a.clone(), dir.path.clone(), dir.at("*.stl"), a],
        &Selection::default(),
    );
    assert_eq!(paths(&entries), ["a.stl", "b.stl"]);
}

#[test]
fn patterns_work_where_the_shell_does_not_expand_them() {
    let dir = Dir::new();
    dir.file("a/one.stl", b"");
    dir.file("a/two.OBJ", b"");
    dir.file("a/three.txt", b"");
    dir.file("a/sub/four.ply", b"");
    // As with a shell: a folder that the pattern matches is an argument too.
    let entries = collect(&[dir.at("a/*")], &Selection::default());
    assert_eq!(paths(&entries), ["one.stl", "four.ply", "two.OBJ"]);
    let entries = collect(
        &[dir.at("a/**/*")],
        &Selection {
            recursive: false,
            formats: vec![InputFormat::Ply],
        },
    );
    assert_eq!(paths(&entries), ["four.ply"]);
    // A pattern that matches a folder takes the folder's models.
    let entries = collect(&[dir.at("a/s*")], &Selection::default());
    assert_eq!(paths(&entries), ["four.ply"]);
}

// --- Naming ------------------------------------------------------------------------------

#[test]
fn a_result_goes_next_to_its_model_or_in_the_folder_asked_for() {
    let inputs = [input(Path::new("models/a.stl")), input(Path::new("b.obj"))];
    assert_eq!(
        output_paths(&inputs, None),
        [PathBuf::from("models/a.step"), PathBuf::from("b.step")]
    );
    assert_eq!(
        output_paths(&inputs, Some(Path::new("out"))),
        [PathBuf::from("out/a.step"), PathBuf::from("out/b.step")]
    );
}

#[test]
fn the_subfolders_of_a_folder_are_copied_into_the_output_folder() {
    let root = PathBuf::from("models");
    let inside = |path: &str| Input {
        path: PathBuf::from(path),
        root: Some(root.clone()),
    };
    let inputs = [
        inside("models/a.stl"),
        inside("models/sub/a.stl"),
        inside("models/sub/deeper/b.ply"),
    ];
    assert_eq!(
        output_paths(&inputs, Some(Path::new("out"))),
        [
            PathBuf::from("out/a.step"),
            PathBuf::from("out/sub/a.step"),
            PathBuf::from("out/sub/deeper/b.step"),
        ]
    );
    // Next to the models, nothing is copied.
    assert_eq!(
        output_paths(&inputs, None),
        [
            PathBuf::from("models/a.step"),
            PathBuf::from("models/sub/a.step"),
            PathBuf::from("models/sub/deeper/b.step"),
        ]
    );
}

#[test]
fn two_models_with_one_name_each_keep_their_format_in_it() {
    let one = [
        input(Path::new("d/part.stl")),
        input(Path::new("d/part.3mf")),
        input(Path::new("d/other.obj")),
    ];
    let expected = [
        PathBuf::from("d/part-stl.step"),
        PathBuf::from("d/part-3mf.step"),
        PathBuf::from("d/other.step"),
    ];
    assert_eq!(output_paths(&one, None), expected);
    // The order of the arguments changes nothing about a name.
    let reversed = [one[2].clone(), one[1].clone(), one[0].clone()];
    let got = output_paths(&reversed, None);
    assert_eq!(got[0], expected[2]);
    assert_eq!(got[1], expected[1]);
    assert_eq!(got[2], expected[0]);
}

#[cfg(unix)]
#[test]
fn a_name_that_is_not_text_is_kept_as_it_is() {
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let odd = OsString::from_vec(b"caf\xe9.stl".to_vec());
    let inputs = [input(Path::new(&odd))];
    let got = output_paths(&inputs, None);
    assert_eq!(got[0].as_os_str().as_bytes(), b"caf\xe9.step");
    // Also when it has to be told apart from another.
    let inputs = [
        input(Path::new(&odd)),
        input(Path::new(&OsString::from_vec(b"caf\xe9.obj".to_vec()))),
    ];
    let got = output_paths(&inputs, None);
    assert_eq!(got[0].as_os_str().as_bytes(), b"caf\xe9-stl.step");
    assert_eq!(got[1].as_os_str().as_bytes(), b"caf\xe9-obj.step");
}

#[test]
fn names_are_compared_without_regard_to_case() {
    let inputs = [input(Path::new("Part.STL")), input(Path::new("part.obj"))];
    let got = output_paths(&inputs, None);
    assert_eq!(
        got,
        [
            PathBuf::from("Part-stl.step"),
            PathBuf::from("part-obj.step")
        ]
    );
}

#[test]
fn models_that_still_collide_are_numbered() {
    let inputs = [
        Input {
            path: PathBuf::from("a/part.stl"),
            root: None,
        },
        Input {
            path: PathBuf::from("b/part.stl"),
            root: None,
        },
        Input {
            path: PathBuf::from("c/part.stl"),
            root: None,
        },
    ];
    // Three folders, one output folder: the same name three times, all one format.
    let got = output_paths(&inputs, Some(Path::new("out")));
    assert_eq!(
        got,
        [
            PathBuf::from("out/part-stl.step"),
            PathBuf::from("out/part-stl-2.step"),
            PathBuf::from("out/part-stl-3.step"),
        ]
    );
    let all: HashSet<_> = got.iter().collect();
    assert_eq!(all.len(), 3);
}

#[test]
fn numbering_never_makes_two_names_one() {
    let inputs = [
        Input {
            path: PathBuf::from("a/part.stl"),
            root: None,
        },
        Input {
            path: PathBuf::from("b/part.stl"),
            root: None,
        },
        Input {
            path: PathBuf::from("c/part-stl-2.obj"),
            root: None,
        },
    ];
    let got = output_paths(&inputs, Some(Path::new("out")));
    let all: HashSet<_> = got
        .iter()
        .map(|p| p.to_string_lossy().to_lowercase())
        .collect();
    assert_eq!(all.len(), 3, "{got:?}");
}

// --- One file ----------------------------------------------------------------------------

fn defaults() -> Options {
    Options::default()
}

#[test]
fn a_model_is_converted_next_to_itself_and_the_numbers_are_kept() {
    let dir = Dir::new();
    let model = dir.file("cube.stl", &stl_cube());
    let output = dir.at("cube.step");
    let result = convert_file(&model, &output, &defaults());
    assert_eq!(result.verdict(), Verdict::Converted, "{}", result.reason());
    assert!(output.is_file());
    assert_eq!(result.format, Some(InputFormat::Stl));
    assert_eq!(
        result.unit,
        Some((LengthUnit::Millimetre, UnitSource::Default))
    );
    assert_eq!(result.triangles, 12);
    let report = result.report.as_ref().unwrap();
    assert_eq!(
        (report.faces, report.planar_faces, report.loose_faces()),
        (6, 6, 0)
    );
    assert!(result.reason().is_empty());
    assert!(result.seconds >= 0.0);
}

#[test]
fn every_input_format_is_converted() {
    let dir = Dir::new();
    let files = [
        dir.file("a.stl", &stl_cube()),
        dir.file("b.3mf", &threemf_cube("millimeter")),
        dir.file("c.obj", obj_cubes(1).as_bytes()),
        dir.file("d.ply", ply_cube().as_bytes()),
    ];
    let formats = [
        InputFormat::Stl,
        InputFormat::ThreeMf,
        InputFormat::Obj,
        InputFormat::Ply,
    ];
    for (file, format) in files.iter().zip(formats) {
        let output = file.with_extension("step");
        let result = convert_file(file, &output, &defaults());
        assert_eq!(
            result.verdict(),
            Verdict::Converted,
            "{format}: {}",
            result.reason()
        );
        assert_eq!(result.format, Some(format));
        assert_eq!(result.report.as_ref().unwrap().faces, 6, "{format}");
    }
}

#[test]
fn a_result_that_exists_is_left_alone_unless_replacing_is_asked_for() {
    let dir = Dir::new();
    let model = dir.file("cube.stl", &stl_cube());
    let output = dir.file("cube.step", b"precious");
    let result = convert_file(&model, &output, &defaults());
    assert_eq!(result.verdict(), Verdict::Exists);
    assert!(result.reason().contains("--overwrite"));
    assert_eq!(fs::read(&output).unwrap(), b"precious");
    // Nothing was read: the format is not known.
    assert!(result.format.is_none());

    let options = Options {
        overwrite: true,
        ..defaults()
    };
    let result = convert_file(&model, &output, &options);
    assert_eq!(result.verdict(), Verdict::Converted);
    assert_ne!(fs::read(&output).unwrap(), b"precious");
}

#[test]
fn the_unit_is_declared_else_chosen_else_millimetres() {
    let dir = Dir::new();
    let declaring = dir.file("in.3mf", &threemf_cube("inch"));
    let silent = dir.file("plain.stl", &stl_cube());
    let chosen = Options {
        unit: Some(LengthUnit::Centimetre),
        ..defaults()
    };
    let unit_of = |file: &Path, options: &Options| {
        let result = convert_file(file, &file.with_extension("step"), options);
        assert_eq!(result.verdict(), Verdict::Converted, "{}", result.reason());
        result.unit.unwrap()
    };
    assert_eq!(
        unit_of(&declaring, &chosen),
        (LengthUnit::Inch, UnitSource::Declared)
    );
    assert_eq!(
        unit_of(&silent, &chosen),
        (LengthUnit::Centimetre, UnitSource::Chosen)
    );
    let both = Options {
        overwrite: true,
        ..defaults()
    };
    assert_eq!(
        unit_of(&declaring, &both),
        (LengthUnit::Inch, UnitSource::Declared)
    );
    assert_eq!(
        unit_of(&silent, &both),
        (LengthUnit::Millimetre, UnitSource::Default)
    );
    let text = fs::read_to_string(dir.at("in.step")).unwrap();
    assert!(text.contains("INCH"), "the declared unit reaches the file");
}

#[test]
fn a_unit_that_was_asked_for_and_not_used_is_said_for_that_model() {
    // A file keeps the unit it declares, and the table and the summary say that `--unit` was
    // not used for it (they showed only the unit of the result).
    let dir = Dir::new();
    let declaring = dir.file("in.3mf", &threemf_cube("inch"));
    let silent = dir.file("plain.stl", &stl_cube());
    let asked = |unit: Option<LengthUnit>| Options {
        unit,
        overwrite: true,
        ..defaults()
    };
    let convert = |file: &Path, unit: Option<LengthUnit>| {
        let result = convert_file(file, &file.with_extension("step"), &asked(unit));
        assert_eq!(result.verdict(), Verdict::Converted, "{}", result.reason());
        result
    };
    let said = "--unit mm ignored: the file declares inches";

    let result = convert(&declaring, Some(LengthUnit::Millimetre));
    assert_eq!(result.unit, Some((LengthUnit::Inch, UnitSource::Declared)));
    assert_eq!(result.ignored_unit, Some(LengthUnit::Millimetre));
    assert_eq!(result.unit_notice().as_deref(), Some(said));
    assert_eq!(result.notices(), [said]);
    assert!(
        fs::read_to_string(dir.at("in.step"))
            .unwrap()
            .contains("INCH")
    );
    let json = to_json(std::slice::from_ref(&result));
    assert!(json.contains(&format!(r#""notes": "{said}""#)), "{json}");
    let csv = to_csv(std::slice::from_ref(&result));
    assert!(csv.trim_end().ends_with(&format!(",{said},,,")), "{csv}");

    // The notices of the repair keep their place before it.
    let mut with_repair = result.clone();
    with_repair.warnings.push(Warning::FlippedTriangles(2));
    assert_eq!(
        with_repair.notices(),
        [
            "repair: 2 triangles turned around to face outwards".to_string(),
            said.to_string()
        ]
    );

    // Said only when what was asked for was not used.
    for (file, unit) in [
        (&declaring, Some(LengthUnit::Inch)),    // the same unit
        (&declaring, None),                      // none asked for
        (&silent, Some(LengthUnit::Millimetre)), // used: the file declares none
        (&silent, None),
    ] {
        let result = convert(file, unit);
        assert_eq!(result.ignored_unit, None);
        assert_eq!(result.unit_notice(), None);
        assert!(result.notices().is_empty(), "{:?}", result.notices());
    }
}

#[test]
fn a_damaged_model_is_repaired_with_its_notices_unless_told_not_to() {
    let dir = Dir::new();
    let (_, triangles) = damaged_cubes().remove(0);
    let model = dir.file("open.stl", &binary_stl("open", &triangles));
    let output = dir.at("open.step");

    let off = Options {
        repair: false,
        ..defaults()
    };
    let refused = convert_file(&model, &output, &off);
    assert_eq!(refused.verdict(), Verdict::Refused);
    assert!(
        refused.reason().contains("boundary edges"),
        "{}",
        refused.reason()
    );
    assert!(!refused.reason().contains('\n'));
    assert!(!output.exists());
    // What was refused is still described.
    assert_eq!(refused.format, Some(InputFormat::Stl));
    assert!(refused.report.is_none());

    let repaired = convert_file(&model, &output, &defaults());
    assert_eq!(
        repaired.verdict(),
        Verdict::Converted,
        "{}",
        repaired.reason()
    );
    assert!(
        repaired
            .warnings
            .iter()
            .any(|w| matches!(w, Warning::FilledHoles { .. })),
        "{:?}",
        repaired.warnings
    );
    assert!(output.is_file());
}

#[test]
fn several_objects_are_refused_with_the_count_and_a_damaged_file_is_a_failure() {
    let dir = Dir::new();
    let two = dir.file("two.obj", obj_cubes(2).as_bytes());
    let result = convert_file(&two, &dir.at("two.step"), &defaults());
    assert_eq!(result.verdict(), Verdict::Refused);
    assert!(result.reason().contains("2 objects"), "{}", result.reason());

    let garbage = dir.file("garbage.stl", b"this is not a mesh at all");
    let result = convert_file(&garbage, &dir.at("garbage.step"), &defaults());
    assert_eq!(result.verdict(), Verdict::Failed, "{}", result.reason());
    assert!(!dir.at("garbage.step").exists());

    let missing = convert_file(&dir.at("gone.stl"), &dir.at("gone.step"), &defaults());
    assert_eq!(missing.verdict(), Verdict::Failed);
    assert!(missing.reason().contains("gone.stl"));
}

#[test]
fn the_output_folder_is_created() {
    let dir = Dir::new();
    let model = dir.file("cube.stl", &stl_cube());
    let output = dir.at("new/deeper/cube.step");
    let result = convert_file(&model, &output, &defaults());
    assert_eq!(result.verdict(), Verdict::Converted, "{}", result.reason());
    assert!(output.is_file());
}

#[test]
fn an_output_folder_that_is_a_file_is_a_failure_not_a_crash() {
    let dir = Dir::new();
    let model = dir.file("cube.stl", &stl_cube());
    dir.file("blocked", b"a file where a folder should be");
    let result = convert_file(&model, &dir.at("blocked/cube.step"), &defaults());
    assert_eq!(result.verdict(), Verdict::Failed);
    assert!(result.reason().contains("blocked"), "{}", result.reason());
}

#[test]
fn every_surface_mode_is_applied() {
    let dir = Dir::new();
    let model = dir.file("cube.stl", &stl_cube());
    let faces = |mode: FaceMode| {
        let options = Options {
            faces: mode,
            overwrite: true,
            ..defaults()
        };
        let result = convert_file(&model, &dir.at("cube.step"), &options);
        let report = result.report.unwrap();
        (report.faces, report.loose_faces())
    };
    assert_eq!(faces(FaceMode::Aligned), (6, 0));
    assert_eq!(faces(FaceMode::Triangles), (12, 12));
}

// --- Converting many ---------------------------------------------------------------------

/// A mixed folder: each format, a damaged model, a refused one, one that is not a
/// mesh, and one whose result is already there.
fn mixed(dir: &Dir) -> Vec<PathBuf> {
    let (_, open) = damaged_cubes().remove(0);
    vec![
        dir.file("a.stl", &stl_cube()),
        dir.file("b.3mf", &threemf_cube("millimeter")),
        dir.file("c.obj", obj_cubes(1).as_bytes()),
        dir.file("d.ply", ply_cube().as_bytes()),
        dir.file("open.stl", &binary_stl("open", &open)),
        dir.file("two.obj", obj_cubes(2).as_bytes()),
        dir.file("garbage.ply", b"nonsense"),
        dir.file("old.stl", &stl_cube()),
    ]
}

fn pairs(inputs: &[PathBuf]) -> Vec<Job> {
    inputs
        .iter()
        .map(|p| Job::new(p.clone(), p.with_extension("step")))
        .collect()
}

fn no_events() -> impl Fn(Event<'_>) + Sync {
    |_| {}
}

#[test]
fn a_mixed_batch_ends_with_one_result_per_file_in_order_and_nothing_stops_it() {
    let dir = Dir::new();
    let inputs = mixed(&dir);
    dir.file("old.step", b"precious");
    let workers = Workers {
        jobs: 3,
        memory_budget: DEFAULT_MEMORY_BUDGET,
    };
    let results = run(
        &pairs(&inputs),
        &defaults(),
        workers,
        &AtomicBool::new(false),
        &no_events(),
    );
    let verdicts: Vec<Verdict> = results.iter().map(FileResult::verdict).collect();
    assert_eq!(
        verdicts,
        [
            Verdict::Converted,
            Verdict::Converted,
            Verdict::Converted,
            Verdict::Converted,
            Verdict::Converted, // the open model is repaired
            Verdict::Refused,
            Verdict::Failed,
            Verdict::Exists,
        ]
    );
    for (result, input) in results.iter().zip(&inputs) {
        assert_eq!(&result.input, input, "results are in the order of the list");
    }
    assert_eq!(fs::read(dir.at("old.step")).unwrap(), b"precious");
    assert!(!dir.at("two.step").exists());
    assert!(!dir.at("garbage.step").exists());
    assert!(dir.at("open.step").is_file());

    let sum = totals(&results);
    assert_eq!(
        sum,
        Totals {
            converted: 5,
            exists: 1,
            refused: 1,
            failed: 1,
            cancelled: 0,
            partial: 0,
            results: 8
        }
    );
    assert_eq!(sum.files(), 8);
    assert!(!sum.all_converted());
}

#[test]
fn the_same_results_come_out_with_one_worker_or_many() {
    let summary = |jobs: usize| {
        let dir = Dir::new();
        let inputs = mixed(&dir);
        let results = run(
            &pairs(&inputs),
            &defaults(),
            Workers {
                jobs,
                memory_budget: DEFAULT_MEMORY_BUDGET,
            },
            &AtomicBool::new(false),
            &no_events(),
        );
        results
            .iter()
            .map(|r| {
                (
                    r.verdict(),
                    r.report
                        .as_ref()
                        .map(|x| (x.faces, x.planar_faces, x.bytes)),
                    r.reason().replace(&dir.path.display().to_string(), ""),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(summary(1), summary(4));
}

#[test]
fn every_file_is_announced_once_when_it_starts_and_once_when_it_ends() {
    let dir = Dir::new();
    let inputs = mixed(&dir);
    let log: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let on_event = |event: Event<'_>| {
        let line = match event {
            Event::Started { index } => format!("start {index}"),
            Event::Finished { index, result } => {
                format!("end {index} {}", result.verdict().label())
            }
        };
        log.lock().unwrap().push(line);
    };
    let results = run(
        &pairs(&inputs),
        &defaults(),
        Workers {
            jobs: 4,
            memory_budget: DEFAULT_MEMORY_BUDGET,
        },
        &AtomicBool::new(false),
        &on_event,
    );
    let log = log.into_inner().unwrap();
    assert_eq!(log.len(), 2 * results.len());
    for (index, result) in results.iter().enumerate() {
        let start = log
            .iter()
            .position(|l| *l == format!("start {index}"))
            .unwrap();
        let end = log
            .iter()
            .position(|l| *l == format!("end {index} {}", result.verdict().label()))
            .unwrap();
        assert!(start < end, "{index} ends after it starts");
    }
}

#[test]
fn a_batch_cancelled_before_it_starts_converts_nothing() {
    let dir = Dir::new();
    let inputs = mixed(&dir);
    let ended = AtomicUsize::new(0);
    let on_event = |event: Event<'_>| match event {
        Event::Started { .. } => panic!("nothing should start"),
        Event::Finished { .. } => {
            ended.fetch_add(1, Ordering::SeqCst);
        }
    };
    let results = run(
        &pairs(&inputs),
        &defaults(),
        Workers::default(),
        &AtomicBool::new(true),
        &on_event,
    );
    assert!(results.iter().all(|r| r.verdict() == Verdict::Cancelled));
    assert_eq!(ended.load(Ordering::SeqCst), inputs.len());
    assert!(!dir.at("a.step").exists());
    assert_eq!(totals(&results).cancelled, inputs.len());
    assert!(results[0].reason().contains("cancelled"));
}

#[test]
fn cancelling_between_files_lets_the_current_one_finish_and_stops_the_rest() {
    let dir = Dir::new();
    let inputs = mixed(&dir);
    let cancel = AtomicBool::new(false);
    let on_event = |event: Event<'_>| {
        // The second file is cancelled while it is being converted.
        if let Event::Started { index: 1 } = event {
            cancel.store(true, Ordering::SeqCst);
        }
    };
    let results = run(
        &pairs(&inputs),
        &defaults(),
        Workers {
            jobs: 1,
            memory_budget: DEFAULT_MEMORY_BUDGET,
        },
        &cancel,
        &on_event,
    );
    let verdicts: Vec<Verdict> = results.iter().map(FileResult::verdict).collect();
    assert_eq!(verdicts[0], Verdict::Converted);
    assert_eq!(
        verdicts[1],
        Verdict::Converted,
        "a file under way is never cut"
    );
    assert!(verdicts[2..].iter().all(|v| *v == Verdict::Cancelled));
    assert!(dir.at("b.step").is_file());
    assert!(!dir.at("c.step").exists());
}

#[test]
fn the_memory_budget_keeps_big_files_from_running_together() {
    let dir = Dir::new();
    let inputs: Vec<PathBuf> = (0..6)
        .map(|k| dir.file(&format!("cube{k}.stl"), &stl_cube()))
        .collect();
    let running = AtomicUsize::new(0);
    let most = AtomicUsize::new(0);
    let on_event = |event: Event<'_>| match event {
        Event::Started { .. } => {
            let now = running.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
        }
        Event::Finished { .. } => {
            running.fetch_sub(1, Ordering::SeqCst);
        }
    };
    // A budget that no file fits in: each one runs alone.
    let results = run(
        &pairs(&inputs),
        &defaults(),
        Workers {
            jobs: 4,
            memory_budget: 1,
        },
        &AtomicBool::new(false),
        &on_event,
    );
    assert!(totals(&results).all_converted());
    assert_eq!(most.load(Ordering::SeqCst), 1);

    // With room, no more than the number of workers.
    most.store(0, Ordering::SeqCst);
    let again = Options {
        overwrite: true,
        ..defaults()
    };
    let results = run(
        &pairs(&inputs),
        &again,
        Workers {
            jobs: 3,
            memory_budget: DEFAULT_MEMORY_BUDGET,
        },
        &AtomicBool::new(false),
        &on_event,
    );
    assert!(totals(&results).all_converted());
    assert!((1..=3).contains(&most.load(Ordering::SeqCst)));
}

#[test]
fn an_empty_list_and_silly_numbers_of_workers_are_harmless() {
    let results = run(
        &[],
        &defaults(),
        Workers::default(),
        &AtomicBool::new(false),
        &no_events(),
    );
    assert!(results.is_empty());
    assert!(!totals(&results).all_converted());

    let dir = Dir::new();
    let inputs = [dir.file("a.stl", &stl_cube())];
    for jobs in [0, 1, 1000] {
        let results = run(
            &pairs(&inputs),
            &Options {
                overwrite: true,
                ..defaults()
            },
            Workers {
                jobs,
                memory_budget: DEFAULT_MEMORY_BUDGET,
            },
            &AtomicBool::new(false),
            &no_events(),
        );
        assert!(totals(&results).all_converted(), "{jobs} workers");
    }
}

#[test]
fn the_estimate_of_memory_grows_with_the_file_and_is_larger_for_3mf() {
    let dir = Dir::new();
    let small = dir.file("s.stl", &[0; 1000]);
    let big = dir.file("b.stl", &vec![0; 10_000_000]);
    let zipped = dir.file("z.3mf", &[0; 1000]);
    assert!(estimated_memory(&small, false) < estimated_memory(&big, false));
    assert_eq!(estimated_memory(&big, false), BASE_MEMORY + 80_000_000);
    assert_eq!(estimated_memory(&zipped, false), BASE_MEMORY + 40_000);
    assert_eq!(estimated_memory(&dir.at("gone.stl"), false), BASE_MEMORY);
    // A face report keeps the faces: more memory.
    assert_eq!(estimated_memory(&big, true), BASE_MEMORY + 130_000_000);
    assert_eq!(estimated_memory(&zipped, true), BASE_MEMORY + 65_000);
}

#[test]
fn the_default_number_of_workers_is_modest() {
    let jobs = default_jobs();
    assert!((1..=4).contains(&jobs));
}

// --- The summary -------------------------------------------------------------------------

/// The results of a small run with a name that is hard to write. The name is put on the
/// first result after the run and not on the file: Windows cannot make a file with a quote
/// in its name.
fn summary_results(dir: &Dir) -> Vec<FileResult> {
    let model = dir.file("weird.stl", &stl_cube());
    let two = dir.file("two.obj", obj_cubes(2).as_bytes());
    let mut results = run(
        &pairs(&[model, two]),
        &defaults(),
        Workers {
            jobs: 1,
            memory_budget: DEFAULT_MEMORY_BUDGET,
        },
        &AtomicBool::new(false),
        &no_events(),
    );
    results[0].input = dir.at("we,ird \"name\".stl");
    results.push(FileResult::from_problem(&Problem {
        argument: PathBuf::from("back\\slash.dxf"),
        kind: ProblemKind::Unsupported,
    }));
    results
}

/// Splits one CSV record into its fields, the way a spreadsheet does.
fn csv_fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                chars.next();
                fields.last_mut().unwrap().push('"');
            }
            ('"', _) => quoted = !quoted,
            (',', false) => fields.push(String::new()),
            (c, _) => fields.last_mut().unwrap().push(c),
        }
    }
    fields
}

#[test]
fn the_csv_summary_has_a_header_and_a_row_per_file_that_a_spreadsheet_can_read() {
    let dir = Dir::new();
    let results = summary_results(&dir);
    let csv = to_csv(&results);
    let mut lines = csv.lines();
    let header = csv_fields(lines.next().unwrap());
    assert_eq!(header, COLUMNS);
    let rows: Vec<Vec<String>> = lines.map(csv_fields).collect();
    assert_eq!(rows.len(), 3);
    for row in &rows {
        assert_eq!(row.len(), COLUMNS.len(), "{row:?}");
    }
    let column = |name: &str| COLUMNS.iter().position(|c| *c == name).unwrap();
    assert!(rows[0][column("file")].ends_with("we,ird \"name\".stl"));
    assert_eq!(rows[0][column("result")], "converted");
    assert_eq!(rows[0][column("format")], "STL");
    assert_eq!(rows[0][column("unit")], "mm");
    assert_eq!(rows[0][column("unit_source")], "default");
    assert_eq!(rows[0][column("faces")], "6");
    assert_eq!(rows[0][column("loose_faces")], "0");
    assert_eq!(rows[0][column("solids")], "1");
    assert_eq!(rows[1][column("result")], "refused");
    assert!(rows[1][column("reason")].contains("2 objects"));
    assert_eq!(rows[1][column("faces")], "");
    assert_eq!(rows[2][column("result")], "refused");
    assert_eq!(rows[2][column("output")], "");
}

/// Checks that `text` is JSON by walking it: strings close, brackets pair up, and
/// every value is a string, a number, `null`, an array or an object.
fn assert_json(text: &str) {
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    value(&chars, &mut at);
    skip(&chars, &mut at);
    assert_eq!(at, chars.len(), "text after the value");

    fn skip(c: &[char], at: &mut usize) {
        while c.get(*at).is_some_and(|x| x.is_whitespace()) {
            *at += 1;
        }
    }
    fn string(c: &[char], at: &mut usize) {
        assert_eq!(c[*at], '"');
        *at += 1;
        loop {
            match c[*at] {
                '"' => break,
                '\\' => {
                    assert!("\"\\/bfnrtu".contains(c[*at + 1]));
                    *at += 2;
                }
                x => {
                    assert!(x as u32 >= 0x20, "raw control character");
                    *at += 1;
                }
            }
        }
        *at += 1;
    }
    fn value(c: &[char], at: &mut usize) {
        skip(c, at);
        match c[*at] {
            '"' => string(c, at),
            '{' => {
                *at += 1;
                skip(c, at);
                if c[*at] == '}' {
                    *at += 1;
                    return;
                }
                loop {
                    skip(c, at);
                    string(c, at);
                    skip(c, at);
                    assert_eq!(c[*at], ':');
                    *at += 1;
                    value(c, at);
                    skip(c, at);
                    match c[*at] {
                        ',' => *at += 1,
                        '}' => break,
                        x => panic!("unexpected {x:?} in an object"),
                    }
                }
                *at += 1;
            }
            '[' => {
                *at += 1;
                skip(c, at);
                if c[*at] == ']' {
                    *at += 1;
                    return;
                }
                loop {
                    value(c, at);
                    skip(c, at);
                    match c[*at] {
                        ',' => *at += 1,
                        ']' => break,
                        x => panic!("unexpected {x:?} in an array"),
                    }
                }
                *at += 1;
            }
            _ => {
                let start = *at;
                while c
                    .get(*at)
                    .is_some_and(|x| x.is_ascii_alphanumeric() || "+-.".contains(*x))
                {
                    *at += 1;
                }
                let word: String = c[start..*at].iter().collect();
                assert!(
                    word == "null"
                        || word == "true"
                        || word == "false"
                        || word.parse::<f64>().is_ok(),
                    "not a value: {word:?}"
                );
            }
        }
    }
}

#[test]
fn the_json_summary_is_json_with_every_column_and_the_totals() {
    let dir = Dir::new();
    let results = summary_results(&dir);
    let json = to_json(&results);
    assert_json(&json);
    for column in COLUMNS {
        assert_eq!(
            json.matches(&format!("\"{column}\": ")).count(),
            3,
            "{column}"
        );
    }
    assert!(json.contains(r#"we,ird \"name\".stl"#));
    assert!(json.contains(r"back\\slash.dxf"));
    assert!(json.contains(r#""result": "converted""#));
    assert!(json.contains(r#""faces": 6"#));
    assert!(json.contains(r#""faces": null"#));
    assert!(json.contains(
        r#""totals": {"files": 3, "converted": 1, "exists": 0, "refused": 2, "failed": 0, "cancelled": 0, "partial": 0, "results": 3}"#
    ));
    assert_json(&to_json(&[]));
}

#[test]
fn a_file_that_is_not_a_model_is_refused_in_the_summary_with_the_formats_that_work() {
    let result = FileResult::from_problem(&Problem {
        argument: PathBuf::from("drawing.dxf"),
        kind: ProblemKind::Unsupported,
    });
    assert_eq!(result.verdict(), Verdict::Refused);
    assert!(
        result.reason().contains("STL, 3MF, OBJ, PLY"),
        "{}",
        result.reason()
    );
    let missing = FileResult::from_problem(&Problem {
        argument: PathBuf::from("gone.stl"),
        kind: ProblemKind::Missing,
    });
    assert_eq!(missing.verdict(), Verdict::Failed);
    assert!(missing.reason().contains("no such file"));
}

#[test]
fn line_breaks_and_control_characters_are_escaped_or_quoted() {
    let json = quoted("a\nb\tc\u{1}\"\\é");
    assert_eq!(json, "\"a\\nb\\tc\\u0001\\\"\\\\é\"");
    assert_eq!(csv_field("plain"), "plain");
    assert_eq!(csv_field("a,b"), "\"a,b\"");
    assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
    assert_eq!(csv_field("two\nlines"), "\"two\nlines\"");
}

// --- Face reports --------------------------------------------------------------------------

/// Without regard to the line that has the time the file was written.
fn without_time(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with("FILE_NAME("))
        .map(str::to_string)
        .collect()
}

#[test]
fn a_report_is_named_after_its_result_and_nothing_is_named_like_another() {
    let root = PathBuf::from("models");
    let inside = |path: &str| Input {
        path: PathBuf::from(path),
        root: Some(root.clone()),
    };
    let inputs = [
        inside("models/a.stl"),
        inside("models/sub/a.stl"),
        input(Path::new("other/a.stl")),
        input(Path::new("elsewhere/part.stl")),
        input(Path::new("elsewhere/part.3mf")),
    ];
    let outputs = output_paths(&inputs, Some(Path::new("out")));
    let json = report_paths(&inputs, &outputs, Path::new("rep"), false);
    // Subfolders are copied as for the results; the name is the result's (the two
    // models called `a` that land in one folder are `a-stl` and `a-stl-2`).
    assert_eq!(json[0], PathBuf::from("rep/a-stl.report.json"));
    assert_eq!(json[1], PathBuf::from("rep/sub/a.report.json"));
    assert_eq!(json[2], PathBuf::from("rep/a-stl-2.report.json"));
    // Two models of one name keep their format in the name of the report too.
    assert_eq!(json[3], PathBuf::from("rep/part-stl.report.json"));
    assert_eq!(json[4], PathBuf::from("rep/part-3mf.report.json"));
    let csv = report_paths(&inputs[..1], &outputs[..1], Path::new("rep"), true);
    assert_eq!(csv, [PathBuf::from("rep/a-stl.report.csv")]);
    let upper = report_paths(
        &[input(Path::new("x/A.stl")), input(Path::new("y/a.obj"))],
        &[PathBuf::from("o/A.step"), PathBuf::from("o/a.step")],
        Path::new("rep"),
        false,
    );
    assert_eq!(upper[1], PathBuf::from("rep/a-2.report.json"));
}

#[test]
fn a_job_with_a_report_writes_the_file_and_the_report_from_the_same_faces() {
    let dir = Dir::new();
    let model = dir.file("cube.stl", &stl_cube());
    let alone = dir.at("alone.step");
    let plain = convert_file(&model, &alone, &defaults());
    assert!(plain.face_report.is_none());

    for name in ["cube.report.json", "cube.report.csv"] {
        let job = Job {
            input: model.clone(),
            output: dir.at("with.step"),
            report: Some(dir.at("rep").join(name)),
        };
        let options = Options {
            overwrite: true,
            ..defaults()
        };
        let result = convert_job(&job, &options);
        assert_eq!(result.verdict(), Verdict::Converted, "{}", result.reason());
        assert_eq!(result.face_report.as_deref(), job.report.as_deref());
        // The folder of the report was made, and the file is the one of a plain
        // conversion.
        let text = fs::read_to_string(job.report.as_ref().unwrap()).unwrap();
        if name.ends_with(".csv") {
            assert!(text.lines().count() > 1 && !text.starts_with('{'), "{text}");
        } else {
            assert!(
                text.contains("\"format\": \"solidify-face-report\""),
                "{text}"
            );
        }
        assert_eq!(without_time(&dir.at("with.step")), without_time(&alone));
        assert_eq!(
            result
                .report
                .as_ref()
                .map(|r| (r.faces, r.edges, r.planar_faces)),
            plain
                .report
                .as_ref()
                .map(|r| (r.faces, r.edges, r.planar_faces))
        );
    }
}

#[test]
fn the_json_report_of_a_job_is_the_one_of_the_analysis_of_the_model() {
    let dir = Dir::new();
    let model = dir.file("cube.stl", &stl_cube());
    let job = Job {
        input: model.clone(),
        output: dir.at("cube.step"),
        report: Some(dir.at("cube.report.json")),
    };
    let result = convert_job(&job, &defaults());
    assert_eq!(result.verdict(), Verdict::Converted, "{}", result.reason());
    let loaded = load(&model).unwrap();
    let expected = analyse(&loaded, FaceMode::Aligned)
        .unwrap()
        .report_json(LengthUnit::Millimetre);
    assert_eq!(
        fs::read_to_string(dir.at("cube.report.json")).unwrap(),
        expected
    );
}

#[test]
fn a_report_whose_name_is_too_long_stops_the_job_before_anything_is_written() {
    // 240 characters: the result (`.step`, 245) and its report (`.report.json`, 252) have
    // names that a file system takes; at 245 the result does (250) and the report does not
    // (257). The result was written and then the report failed.
    let dir = Dir::new();
    let stem = "m".repeat(245);
    let model = dir.file(&format!("{stem}.stl"), &stl_cube());
    let job = Job {
        input: model,
        output: dir.at(&format!("{stem}.step")),
        report: Some(dir.at(&format!("{stem}.report.json"))),
    };
    let result = convert_job(&job, &defaults());
    assert_eq!(result.verdict(), Verdict::Failed);
    let reason = result.reason();
    assert!(
        reason.contains("257") && reason.contains("255") && !reason.contains("os error"),
        "{reason}"
    );
    assert!(
        !dir.at(&format!("{stem}.step")).exists(),
        "no result without its report"
    );
    // Without the report the same model is converted.
    let job = Job {
        report: None,
        ..job
    };
    let result = convert_job(&job, &defaults());
    assert_eq!(result.verdict(), Verdict::Converted, "{}", result.reason());
}

#[test]
fn a_report_that_exists_keeps_the_model_from_being_converted_unless_replacing_is_asked_for() {
    let dir = Dir::new();
    let model = dir.file("cube.stl", &stl_cube());
    dir.file("cube.report.json", b"precious");
    let job = Job {
        input: model,
        output: dir.at("cube.step"),
        report: Some(dir.at("cube.report.json")),
    };
    let result = convert_job(&job, &defaults());
    assert_eq!(result.verdict(), Verdict::Exists);
    assert_eq!(result.existing_path(), dir.at("cube.report.json"));
    assert!(
        result.reason().contains("cube.report.json"),
        "{}",
        result.reason()
    );
    assert!(
        !dir.at("cube.step").exists(),
        "not even the file is written"
    );
    assert!(result.face_report.is_none());
    assert_eq!(fs::read(dir.at("cube.report.json")).unwrap(), b"precious");

    let options = Options {
        overwrite: true,
        ..defaults()
    };
    let result = convert_job(&job, &options);
    assert_eq!(result.verdict(), Verdict::Converted);
    assert_ne!(fs::read(dir.at("cube.report.json")).unwrap(), b"precious");
    // A result that exists is still what it says (the report is not the cause).
    let again = convert_job(&job, &defaults());
    assert_eq!(again.existing_path(), dir.at("cube.step"));
}

#[test]
fn a_model_that_is_refused_or_fails_has_no_report() {
    let dir = Dir::new();
    let two = dir.file("two.obj", obj_cubes(2).as_bytes());
    let junk = dir.file("junk.stl", b"not a mesh");
    for model in [&two, &junk] {
        let job = Job {
            input: model.clone(),
            output: model.with_extension("step"),
            report: Some(model.with_extension("report.json")),
        };
        let result = convert_job(&job, &defaults());
        assert!(matches!(
            result.verdict(),
            Verdict::Refused | Verdict::Failed
        ));
        assert!(result.face_report.is_none());
        assert!(!job.output.exists() && !job.report.as_ref().unwrap().exists());
    }
    // An open model that cannot be repaired is refused by the analysis, as by the export.
    let (_, open) = damaged_cubes().remove(0);
    let model = dir.file("open.stl", &binary_stl("open", &open));
    let job = Job {
        input: model.clone(),
        output: dir.at("open.step"),
        report: Some(dir.at("open.report.json")),
    };
    let off = Options {
        repair: false,
        ..defaults()
    };
    let result = convert_job(&job, &off);
    assert_eq!(result.verdict(), Verdict::Refused);
    assert!(result.reason().contains("boundary edges"));
    assert!(!dir.at("open.step").exists() && !dir.at("open.report.json").exists());
}

#[test]
fn a_batch_with_reports_writes_one_per_converted_model_and_the_summary_says_where() {
    let dir = Dir::new();
    let files = [
        dir.file("a.stl", &stl_cube()),
        dir.file("b.obj", obj_cubes(1).as_bytes()),
        dir.file("two.obj", obj_cubes(2).as_bytes()),
        dir.file("c.ply", ply_cube().as_bytes()),
    ];
    let inputs: Vec<Input> = files.iter().map(|f| input(f)).collect();
    let outputs = output_paths(&inputs, Some(&dir.at("out")));
    let reports = report_paths(&inputs, &outputs, &dir.at("rep"), false);
    let jobs: Vec<Job> = (0..files.len())
        .map(|i| Job {
            input: files[i].clone(),
            output: outputs[i].clone(),
            report: Some(reports[i].clone()),
        })
        .collect();
    let results = run(
        &jobs,
        &defaults(),
        Workers {
            jobs: 3,
            memory_budget: DEFAULT_MEMORY_BUDGET,
        },
        &AtomicBool::new(false),
        &no_events(),
    );
    let verdicts: Vec<Verdict> = results.iter().map(FileResult::verdict).collect();
    assert_eq!(
        verdicts,
        [
            Verdict::Converted,
            Verdict::Converted,
            Verdict::Refused,
            Verdict::Converted
        ]
    );
    for (i, result) in results.iter().enumerate() {
        let written = reports[i].is_file();
        assert_eq!(result.face_report.is_some(), written, "{i}");
        assert_eq!(written, verdicts[i] == Verdict::Converted, "{i}");
    }
    // The summary has the column, empty where there is none.
    let csv = to_csv(&results);
    let header: Vec<&str> = csv.lines().next().unwrap().split(',').collect();
    let at = header.iter().position(|c| *c == "face_report").unwrap();
    let rows: Vec<&str> = csv.lines().skip(1).collect();
    assert!(
        rows[0]
            .split(',')
            .nth(at)
            .unwrap()
            .ends_with("a.report.json")
    );
    assert_eq!(rows[2].split(',').nth(at).unwrap(), "");
    let json = to_json(&results);
    assert!(json.contains("\"face_report\": \""));
    assert!(json.contains("\"face_report\": null"));
    assert_json(&json);
}

// --- Files of several objects --------------------------------------------------------------

fn objects_as(objects: Objects) -> Options {
    Options {
        objects,
        ..Options::default()
    }
}

#[test]
fn separate_writes_a_file_for_each_object_next_to_one_another() {
    let dir = Dir::new();
    let model = dir.file("plate.obj", obj_cubes(3).as_bytes());
    let output = dir.at("out/plate.step");
    let result = convert_file(&model, &output, &objects_as(Objects::Separate));
    assert_eq!(result.verdict(), Verdict::Converted, "{}", result.reason());
    assert_eq!((result.objects, result.parts.len()), (3, 3));
    assert!(
        !output.exists(),
        "the file of the model itself is not written"
    );
    for (k, part) in result.rows().into_iter().enumerate() {
        let name = format!("plate-cube{k}.step");
        assert_eq!(part.output, dir.at(&format!("out/{name}")));
        assert!(part.output.is_file(), "{name}");
        assert_eq!(part.verdict(), Verdict::Converted);
        assert_eq!(
            part.object.as_ref().map(|o| (o.number, o.count)),
            Some((k + 1, 3))
        );
        assert_eq!(
            (
                part.report.as_ref().map(|r| (r.solids, r.faces)),
                part.triangles
            ),
            (Some((1, 6)), 12)
        );
        assert_eq!(part.label(), format!("{} (cube{k})", model.display()));
    }
    assert_eq!(result.triangles, 36);
    assert!(
        result
            .notices()
            .iter()
            .any(|n| n.contains("3 objects written as separate files")),
        "{:?}",
        result.notices()
    );
    let sum = totals(std::slice::from_ref(&result));
    assert_eq!(
        (sum.files(), sum.converted, sum.partial, sum.results),
        (1, 1, 0, 3)
    );
    assert!(sum.all_converted());
}

#[test]
fn one_object_that_cannot_be_written_does_not_stop_the_others_and_the_file_is_partial() {
    let dir = Dir::new();
    // The second cube lacks its top face: not a solid, and nothing repairs it here.
    let text = obj_cubes(3).replace("f 13 14 15 16\n", "");
    let model = dir.file("plate.obj", text.as_bytes());
    let options = Options {
        repair: false,
        ..objects_as(Objects::Separate)
    };
    let result = convert_file(&model, &dir.at("plate.step"), &options);
    let verdicts: Vec<Verdict> = result.parts.iter().map(FileResult::verdict).collect();
    assert_eq!(
        verdicts,
        [Verdict::Converted, Verdict::Refused, Verdict::Converted]
    );
    assert!(dir.at("plate-cube0.step").is_file() && dir.at("plate-cube2.step").is_file());
    assert!(!dir.at("plate-cube1.step").exists());
    assert!(result.is_partial());
    assert_eq!(
        result.verdict(),
        Verdict::Refused,
        "the file ends as its first object that did not"
    );
    assert!(
        result
            .notices()
            .iter()
            .any(|n| n.contains("3 objects, 2 written")),
        "{:?}",
        result.notices()
    );
    let sum = totals(std::slice::from_ref(&result));
    assert_eq!(
        (
            sum.files(),
            sum.converted,
            sum.refused,
            sum.partial,
            sum.results
        ),
        (1, 0, 0, 1, 3)
    );
    assert!(!sum.all_converted());

    // The summary has a row for each object, the new columns last.
    let json = to_json(std::slice::from_ref(&result));
    assert_eq!(json.matches("\"object_number\"").count(), 3, "{json}");
    assert!(
        json.contains(r#""object": "cube1", "object_number": 2, "objects": 3}"#),
        "{json}"
    );
    assert!(json.contains(r#""partial": 1, "results": 3}"#), "{json}");
    let csv = to_csv(std::slice::from_ref(&result));
    assert_eq!(csv.lines().count(), 4);
    assert!(
        csv.lines()
            .next()
            .unwrap()
            .ends_with(",object,object_number,objects")
    );
    assert!(csv.lines().nth(2).unwrap().ends_with(",cube1,2,3"), "{csv}");
}

#[test]
fn an_object_whose_result_exists_is_left_and_the_others_are_written() {
    let dir = Dir::new();
    let model = dir.file("plate.obj", obj_cubes(2).as_bytes());
    dir.file("plate-cube0.step", b"precious");
    let output = dir.at("plate.step");
    let result = convert_file(&model, &output, &objects_as(Objects::Separate));
    let verdicts: Vec<Verdict> = result.parts.iter().map(FileResult::verdict).collect();
    assert_eq!(verdicts, [Verdict::Exists, Verdict::Converted]);
    assert_eq!(fs::read(dir.at("plate-cube0.step")).unwrap(), b"precious");
    assert!(result.is_partial());
    assert_eq!(result.existing_path(), dir.at("plate-cube0.step"));
    let replaced = convert_file(
        &model,
        &output,
        &Options {
            overwrite: true,
            ..objects_as(Objects::Separate)
        },
    );
    assert_eq!(
        replaced.verdict(),
        Verdict::Converted,
        "{}",
        replaced.reason()
    );
    assert_ne!(fs::read(dir.at("plate-cube0.step")).unwrap(), b"precious");
}

#[test]
fn separate_gives_a_face_report_to_each_object() {
    let dir = Dir::new();
    let model = dir.file("plate.obj", obj_cubes(2).as_bytes());
    let job = Job {
        input: model,
        output: dir.at("plate.step"),
        report: Some(dir.at("reports/plate.report.csv")),
    };
    let result = convert_job(&job, &objects_as(Objects::Separate));
    assert_eq!(result.verdict(), Verdict::Converted, "{}", result.reason());
    for k in 0..2 {
        let report = dir.at(&format!("reports/plate-cube{k}.report.csv"));
        assert!(report.is_file(), "{}", report.display());
        assert_eq!(
            result.parts[k].face_report.as_deref(),
            Some(report.as_path())
        );
        // A report of the object holds its faces: a cube has six.
        assert_eq!(fs::read_to_string(report).unwrap().lines().count(), 7);
    }
}

#[test]
fn together_writes_one_file_with_a_solid_for_each_object_and_says_so() {
    let dir = Dir::new();
    let model = dir.file("plate.obj", obj_cubes(3).as_bytes());
    let output = dir.at("plate.step");
    let result = convert_file(&model, &output, &objects_as(Objects::Together));
    assert_eq!(result.verdict(), Verdict::Converted, "{}", result.reason());
    assert_eq!(
        (result.objects, result.parts.len(), result.rows().len()),
        (3, 0, 1)
    );
    let report = result.report.as_ref().unwrap();
    assert_eq!((report.solids, report.faces), (3, 18));
    assert!(result.warnings.contains(&Warning::ObjectsTogether {
        objects: 3,
        solids: 3
    }));
    let text = fs::read_to_string(&output).unwrap();
    assert_eq!(text.matches("MANIFOLD_SOLID_BREP(").count(), 3);
    assert!(text.contains("MANIFOLD_SOLID_BREP('cube1',"));
    // The row says how many objects the file holds, and none of them in particular.
    let csv = to_csv(std::slice::from_ref(&result));
    assert!(csv.lines().nth(1).unwrap().ends_with(",,,3"), "{csv}");
}

#[test]
fn together_is_all_or_nothing_and_names_the_object_that_stops_it() {
    let dir = Dir::new();
    let text = obj_cubes(3).replace("f 13 14 15 16\n", "");
    let model = dir.file("plate.obj", text.as_bytes());
    let options = Options {
        repair: false,
        ..objects_as(Objects::Together)
    };
    let result = convert_file(&model, &dir.at("plate.step"), &options);
    assert_eq!(result.verdict(), Verdict::Refused);
    assert!(result.reason().contains("cube1: "), "{}", result.reason());
    assert!(!dir.at("plate.step").exists());
    // With the repair the missing face is added and all three are written.
    let repaired = convert_file(
        &model,
        &dir.at("plate.step"),
        &objects_as(Objects::Together),
    );
    assert_eq!(
        repaired.verdict(),
        Verdict::Converted,
        "{}",
        repaired.reason()
    );
    assert!(
        repaired
            .notices()
            .iter()
            .any(|n| n.starts_with("cube1: repair: 1 holes closed")),
        "{:?}",
        repaired.notices()
    );
}

#[test]
fn a_file_of_one_object_is_converted_as_before_whatever_is_asked_for_the_objects() {
    for objects in [Objects::One, Objects::Together, Objects::Separate] {
        let dir = Dir::new();
        let model = dir.file("cube.obj", obj_cubes(1).as_bytes());
        let result = convert_file(&model, &dir.at("cube.step"), &objects_as(objects));
        assert_eq!(
            result.verdict(),
            Verdict::Converted,
            "{objects:?}: {}",
            result.reason()
        );
        assert_eq!(
            (result.objects, result.parts.len(), result.object.is_none()),
            (0, 0, true)
        );
        assert_eq!(result.output, dir.at("cube.step"));
        assert!(dir.at("cube.step").is_file(), "{objects:?}");
        assert!(result.notes.is_empty(), "{objects:?}");
    }
}
