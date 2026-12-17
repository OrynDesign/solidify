// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Tests of the objects of a file: how a file is read as its objects, and the names of the results.

use super::*;
use crate::testutil::{TempFile, binary_stl, boxes, unit_cube};

fn names(list: &[&str]) -> Vec<Option<String>> {
    list.iter()
        .map(|n| (!n.is_empty()).then(|| n.to_string()))
        .collect()
}

#[test]
fn an_object_without_a_name_is_named_by_its_number() {
    assert_eq!(
        object_stems(&names(&["", "bracket", ""])),
        ["1", "bracket", "3"]
    );
}

#[test]
fn objects_of_one_name_are_numbered_from_the_second_and_never_take_a_name_another_has() {
    assert_eq!(
        object_stems(&names(&["gear", "gear", "gear"])),
        ["gear", "gear-2", "gear-3"]
    );
    // Case does not tell names apart: the file systems of Windows and macOS do not.
    assert_eq!(
        object_stems(&names(&["Bracket", "bracket", "BRACKET"])),
        ["Bracket", "bracket-2", "BRACKET-3"]
    );
    // `a-2` is a name an object has: the number made for the second `a` goes round it.
    assert_eq!(
        object_stems(&names(&["a", "a", "a-2"])),
        ["a", "a-3", "a-2"]
    );
    // A number that an unnamed object gets is a name like another.
    assert_eq!(object_stems(&names(&["2", ""])), ["2", "2-2"]);
}

#[test]
fn a_name_never_makes_a_path_or_a_name_that_a_system_keeps() {
    let stems = object_stems(&names(&[
        "../x",
        "a/b\\c",
        "report: <final>?*",
        "CON",
        "nul",
        "LPT9.txt",
        "com1",
        "COM\u{B2}",
        ".hidden",
        "-rf",
        "  spaced out. ",
        "???",
        "..",
        "\u{202E}gnp.exe",
    ]));
    assert_eq!(
        stems,
        [
            "_x",
            "a_b_c",
            "report_ _final___",
            "_CON",
            "_nul",
            "_LPT9.txt",
            "_com1",
            "_COM\u{B2}",
            "hidden",
            "_rf",
            "spaced out",
            "12",
            "13",
            "_gnp.exe",
        ]
    );
    for stem in &stems {
        assert!(!stem.contains(['/', '\\', ':']), "{stem}");
    }
}

#[test]
fn a_long_name_is_cut_between_characters_by_all_three_measures() {
    let long = "x".repeat(300);
    assert_eq!(object_stems(&names(&[&long]))[0].chars().count(), 80);
    // 100 characters of 3 bytes and one UTF-16 unit: the bytes (200) allow 66.
    let cjk = "\u{4E2D}".repeat(100);
    assert_eq!(object_stems(&names(&[&cjk]))[0].chars().count(), 66);
    // Emoji are two UTF-16 units: the units (100) allow 50.
    let emoji = "\u{1F600}".repeat(100);
    assert_eq!(object_stems(&names(&[&emoji]))[0].chars().count(), 50);
}

#[test]
fn the_name_in_the_file_has_no_control_character_and_falls_back_to_the_number() {
    let info = |name: Option<&str>| ObjectInfo {
        number: 3,
        count: 5,
        name: name.map(str::to_string),
        part_number: None,
    };
    let model = Path::new("dir/plate.3mf");
    assert_eq!(
        object_label(model, &info(Some("gear\nwheel"))),
        "gear wheel"
    );
    assert_eq!(object_label(model, &info(Some(" \t "))), "plate-3");
    assert_eq!(object_label(model, &info(None)), "plate-3");
}

#[test]
fn a_file_of_one_object_is_what_load_gives_and_other_formats_are_one_object() {
    let file = TempFile::new("cube.stl", &binary_stl("cube", &unit_cube()));
    let read = load_objects(file.path()).unwrap();
    assert_eq!(read.objects.len(), 1);
    assert!(read.objects[0].object.is_none() && read.warnings.is_empty());
    let alone = crate::load(file.path()).unwrap();
    assert_eq!(read.objects[0].mesh, alone.mesh);
    // No extension, no format.
    let error = load_objects(Path::new("cube")).unwrap_err();
    assert!(matches!(error, Error::UnsupportedFormat(_)), "{error}");
}

#[test]
fn the_objects_of_a_file_are_the_solids_of_one_file_that_holds_the_sum_of_their_volumes() {
    use crate::convert::export_together;
    use crate::step::testkit::{StepFile, verify};
    use crate::{ExportOptions, FaceMode, OutputFormat};

    let text = boxes(&[
        (Some("base"), [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
        (Some("lid, 'far'"), [100.0, 0.0, 0.0], [2.0, 1.0, 1.0]),
        (Some(""), [0.0, 5.0, 0.0], [1.0, 2.0, 3.0]),
    ]);
    let file = TempFile::new("plate.obj", text.as_bytes());
    let read = load_objects(file.path()).unwrap();
    assert_eq!(read.objects.len(), 3);
    let output = file.path().with_extension("step");
    let report = export_together(
        &read.objects,
        OutputFormat::Step,
        &output,
        &ExportOptions::default(),
        FaceMode::default(),
        false,
    )
    .unwrap();
    assert_eq!(
        (report.solids, report.faces, report.planar_faces),
        (3, 18, 18)
    );
    assert!(report.warnings.contains(&Warning::ObjectsTogether {
        objects: 3,
        solids: 3
    }));

    let step = std::fs::read_to_string(&output).unwrap();
    let verified = verify(&StepFile::parse(&step));
    assert_eq!(
        (verified.solids, verified.faces, verified.voids),
        (3, 18, 0)
    );
    // The solids hold 1, 2 and 6 cubic units, each where the file puts it.
    assert!((verified.volume - 9.0).abs() < 1e-6, "{}", verified.volume);
    // One product named like the file; a solid for each object under the name of the object (the
    // file's own name for the part it has none of) and the name goes through the escaping of the
    // writer.
    assert_eq!(step.matches("PRODUCT(").count(), 1);
    for name in ["'base'", "'lid, ''far'''", "'plate-3'"] {
        assert!(
            step.contains(&format!("MANIFOLD_SOLID_BREP({name},")),
            "{name}"
        );
    }
    assert!(step.contains("PRODUCT('plate',"), "{step}");
    // The far object is at its place and the others did not move to it.
    assert!(step.contains("(100.") && step.contains("(102."), "{step}");
}

#[test]
fn an_object_that_is_not_a_solid_stops_the_file_and_is_named() {
    use crate::convert::export_together;
    use crate::{Blocker, ExportOptions, FaceMode, OutputFormat};

    // The second box lacks its top face.
    let mut text = boxes(&[
        (Some("good"), [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
        (Some("open"), [5.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
    ]);
    text = text.replace("f 13 14 15 16\n", "");
    let file = TempFile::new("plate.obj", text.as_bytes());
    let read = load_objects(file.path()).unwrap();
    let output = file.path().with_extension("step");
    let error = export_together(
        &read.objects,
        OutputFormat::Step,
        &output,
        &ExportOptions::default(),
        FaceMode::default(),
        false,
    )
    .unwrap_err();
    let Error::Unsuitable(blockers) = error else {
        panic!("{error}");
    };
    assert!(!blockers.is_empty());
    for blocker in &blockers {
        let Blocker::Topology(text) = blocker else {
            panic!("{blocker}");
        };
        assert!(text.starts_with("open: "), "{text}");
    }
    assert!(
        !output.exists(),
        "nothing is written for a file that is not whole"
    );
}

#[test]
fn one_object_written_together_is_the_file_that_a_conversion_writes() {
    use crate::convert::export_together;
    use crate::{ExportOptions, FaceMode, OutputFormat, export_with_fit};

    let file = TempFile::new(
        "one.obj",
        boxes(&[(Some("only"), [0.0; 3], [1.0, 2.0, 3.0])]).as_bytes(),
    );
    let read = load_objects(file.path()).unwrap();
    assert!(read.objects[0].object.is_none());
    let (alone, together) = (
        file.path().with_extension("a.step"),
        file.path().with_extension("b.step"),
    );
    let options = ExportOptions::default();
    let made = export_with_fit(
        &read.objects[0],
        OutputFormat::Step,
        &alone,
        &options,
        FaceMode::default(),
        false,
    )
    .unwrap();
    let joined = export_together(
        &read.objects,
        OutputFormat::Step,
        &together,
        &options,
        FaceMode::default(),
        false,
    )
    .unwrap();
    assert_eq!(made.warnings, joined.warnings);
    // The same bytes but for the file name and the time that the header holds.
    let without_header = |path: &Path| {
        let text = std::fs::read_to_string(path).unwrap();
        text.split_once("FILE_SCHEMA").unwrap().1.to_string()
    };
    assert_eq!(without_header(&alone), without_header(&together));
}

#[test]
fn the_copies_of_an_object_are_told_apart_in_the_file_as_in_its_names_but_case_stays() {
    let labels = |list: &[(&str, bool)]| -> Vec<(String, bool)> {
        list.iter().map(|(n, own)| (n.to_string(), *own)).collect()
    };
    assert_eq!(
        solid_names(labels(&[
            ("gear", true),
            ("gear", true),
            ("gear-2", true),
            ("plate-4", false)
        ])),
        ["gear", "gear-3", "gear-2", "plate-4"]
    );
    // Inside a file `Gear` and `gear` are two names.
    assert_eq!(
        solid_names(labels(&[("Gear", true), ("gear", true)])),
        ["Gear", "gear"]
    );
}

/// The facets of a unit cube whose corner nearest the origin is at `x`, `0`, `0`.
fn cube_at(x: f32) -> Vec<[[f32; 3]; 3]> {
    unit_cube()
        .iter()
        .map(|t| t.map(|[a, b, c]| [a + x, b, c]))
        .collect()
}

#[test]
fn the_solids_of_an_ascii_stl_are_objects_with_their_names_and_are_not_welded() {
    use crate::convert::export_together;
    use crate::testutil::ascii_stl;
    use crate::{ExportOptions, FaceMode, OutputFormat};

    // The second cube shares a face with the first, the third stands apart and has no name.
    let text = [("left", 0.0), ("right", 1.0), ("", 5.0)]
        .iter()
        .map(|(name, x)| ascii_stl(name, &cube_at(*x)))
        .collect::<String>();
    let file = TempFile::new("pair.stl", text.as_bytes());
    let read = load_objects(file.path()).unwrap();
    let names: Vec<_> = read
        .objects
        .iter()
        .map(|m| m.object.as_ref().unwrap().name.clone())
        .collect();
    assert_eq!(names, [Some("left".into()), Some("right".into()), None]);
    assert!(read.objects.iter().all(|m| m.report.is_valid_solid()));
    assert!(
        read.objects
            .iter()
            .all(|m| m.stl_kind == Some(StlKind::Ascii))
    );
    // As one mesh the blocks are welded together and the faces they share are no solid.
    assert!(!crate::load(file.path()).unwrap().report.is_valid_solid());

    let output = file.path().with_extension("step");
    let report = export_together(
        &read.objects,
        OutputFormat::Step,
        &output,
        &ExportOptions::default(),
        FaceMode::default(),
        false,
    )
    .unwrap();
    assert_eq!((report.solids, report.faces), (3, 18));
    let step = std::fs::read_to_string(&output).unwrap();
    for name in ["'left'", "'right'", "'pair-3'"] {
        assert!(
            step.contains(&format!("MANIFOLD_SOLID_BREP({name},")),
            "{name}"
        );
    }
}

#[test]
fn the_solids_of_an_ascii_stl_that_close_only_together_are_one_object() {
    use crate::testutil::ascii_stl;

    // A cube written as a `solid` of five faces and a `solid` of the sixth: no solid alone.
    let cube = cube_at(0.0);
    let text = ascii_stl("walls", &cube[..10]) + &ascii_stl("lid", &cube[10..]);
    let file = TempFile::new("cube.stl", text.as_bytes());
    let read = load_objects(file.path()).unwrap();
    assert_eq!(read.objects.len(), 1);
    assert!(read.objects[0].object.is_none());
    assert!(read.objects[0].report.is_valid_solid());
    assert_eq!(read.objects[0].mesh.triangle_count(), 12);
}

#[test]
fn an_ascii_stl_of_one_solid_is_read_as_load_reads_it_and_so_is_one_of_far_too_many() {
    use crate::testutil::ascii_stl;

    let file = TempFile::new("one.stl", ascii_stl("cube", &unit_cube()).as_bytes());
    let read = load_objects(file.path()).unwrap();
    assert_eq!(read.objects.len(), 1);
    assert!(read.objects[0].object.is_none());
    assert_eq!(read.objects[0].mesh, crate::load(file.path()).unwrap().mesh);
    assert_eq!(read.objects[0].stl_kind, Some(StlKind::Ascii));

    // More cubes than the limit, each a solid of its own: one mesh, as it was read before.
    let many = (0..=MAX_OBJECTS)
        .map(|k| ascii_stl("cube", &cube_at(2.0 * k as f32)))
        .collect::<String>();
    let file = TempFile::new("many.stl", many.as_bytes());
    let read = load_objects(file.path()).unwrap();
    assert_eq!(read.objects.len(), 1);
    assert_eq!(
        read.objects[0].mesh.triangle_count(),
        12 * (MAX_OBJECTS + 1)
    );
}
