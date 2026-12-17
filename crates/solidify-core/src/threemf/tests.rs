// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Tests of the 3MF reader. Every package is built here, in code, from the
//! triangles of the test cubes: no third-party file is involved.

use super::zip::tests::{How, build};
use super::*;
use crate::step::testkit::{StepFile, verify};
use crate::testutil::{TempFile, Tri, cube, damaged_cubes, unit_cube};
use crate::{ExportOptions, OutputFormat, analyze, export, export_blockers, load, repair};

pub(super) const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
pub(super) const PRODUCTION: &str =
    "http://schemas.microsoft.com/3dmanufacturing/production/2015/06";
const BEAMS: &str = "http://schemas.microsoft.com/3dmanufacturing/beamlattice/2017/02";

/// The `<mesh>` of `triangles`, with shared vertices.
pub(super) fn mesh_xml(triangles: &[Tri]) -> String {
    let mut builder = MeshBuilder::new();
    for triangle in triangles {
        builder.push_triangle(*triangle);
    }
    let mesh = builder.finish();
    let mut xml = String::from("<mesh><vertices>");
    for [x, y, z] in &mesh.vertices {
        xml += &format!(r#"<vertex x="{x}" y="{y}" z="{z}"/>"#);
    }
    xml += "</vertices><triangles>";
    for [a, b, c] in &mesh.triangles {
        xml += &format!(r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#);
    }
    xml + "</triangles></mesh>"
}

/// A model part with the given unit (empty: no attribute), extra attributes on
/// `<model>`, resources and build.
pub(super) fn model_xml(unit: &str, attributes: &str, resources: &str, build: &str) -> String {
    let unit = if unit.is_empty() {
        String::new()
    } else {
        format!(r#" unit="{unit}""#)
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model{unit} xml:lang="en-US" xmlns="{CORE}" xmlns:p="{PRODUCTION}" xmlns:b="{BEAMS}"{attributes}>
<metadata name="Application">test</metadata>
<resources>{resources}</resources>
<build>{build}</build>
</model>"#
    )
}

const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#;

/// A package with the usual parts around `model`, and `extra` parts besides.
pub(super) fn package_with(model: &str, extra: &[(&str, &str)]) -> Vec<u8> {
    let mut entries: Vec<(&str, &[u8], How)> = vec![
        ("[Content_Types].xml", b"<Types/>", How::Deflated),
        ("_rels/.rels", RELS.as_bytes(), How::Deflated),
        ("3D/3dmodel.model", model.as_bytes(), How::Deflated),
    ];
    for (name, contents) in extra {
        entries.push((name, contents.as_bytes(), How::Deflated));
    }
    build(&entries, false)
}

/// A package of one object, a cube of edge 1, with a build item as given.
pub(super) fn cube_package(unit: &str, item_attributes: &str) -> Vec<u8> {
    package_with(
        &model_xml(
            unit,
            "",
            &format!(
                r#"<object id="1" type="model">{}</object>"#,
                mesh_xml(&unit_cube())
            ),
            &format!(r#"<item objectid="1"{item_attributes}/>"#),
        ),
        &[],
    )
}

/// The box of the mesh where its file puts it: the offset of the mesh (see `Mesh::offset`) is
/// added to the numbers in `f64`.
pub(super) fn bounds(mesh: &Mesh) -> ([f32; 3], [f32; 3]) {
    let mut low = [f64::MAX; 3];
    let mut high = [f64::MIN; 3];
    for v in &mesh.vertices {
        for i in 0..3 {
            let at = f64::from(v[i]) + mesh.offset[i];
            low[i] = low[i].min(at);
            high[i] = high[i].max(at);
        }
    }
    (low.map(|c| c as f32), high.map(|c| c as f32))
}

pub(super) fn error_text(result: Result<Parsed3mf>) -> String {
    result.unwrap_err().to_string()
}

#[test]
fn a_cube_comes_out_as_a_closed_solid_in_millimetres() {
    let parsed = parse(&cube_package("", "")).unwrap();
    assert_eq!(parsed.unit, Some(LengthUnit::Millimetre)); // the default of the format
    assert!(parsed.warnings.is_empty());
    assert_eq!(parsed.mesh.vertex_count(), 8);
    assert_eq!(parsed.mesh.triangle_count(), 12);
    let report = analyze(&parsed.mesh);
    assert!(report.is_valid_solid(), "{report}");
    assert_eq!(report.signed_volume, 1.0);
}

#[test]
fn every_unit_of_the_format_is_reported_and_nothing_is_scaled() {
    for (name, unit) in [
        ("micron", LengthUnit::Micrometre),
        ("millimeter", LengthUnit::Millimetre),
        ("centimeter", LengthUnit::Centimetre),
        ("meter", LengthUnit::Metre),
        ("inch", LengthUnit::Inch),
        ("foot", LengthUnit::Foot),
    ] {
        let parsed = parse(&cube_package(name, "")).unwrap();
        assert_eq!(parsed.unit, Some(unit), "{name}");
        // The numbers are the file's, whatever the unit.
        assert_eq!(bounds(&parsed.mesh), ([0.0; 3], [1.0; 3]), "{name}");
    }
}

#[test]
fn the_build_transform_moves_the_object_and_is_applied_in_double_precision() {
    // Row-vector convention: scale by 25.4, then move by (10, 20, 30).
    let parsed = parse(&cube_package(
        "",
        r#" transform="25.4 0 0 0 25.4 0 0 0 25.4 10 20 30""#,
    ))
    .unwrap();
    let (low, high) = bounds(&parsed.mesh);
    assert_eq!(low, [10.0, 20.0, 30.0]);
    assert_eq!(high, [35.4, 45.4, 55.4]);
    assert!(analyze(&parsed.mesh).is_valid_solid());

    // 16777217 is not an f32. The numbers are rounded after a centre is taken off in f64 (the
    // mesh holds small numbers, about a centre of its own that is kept in `Mesh::offset`), so
    // the vertex is exactly 1 once the offset is put back; rounding to f32 before the
    // transform would give 0.
    let model = model_xml(
        "",
        "",
        r#"<object id="1"><mesh><vertices>
            <vertex x="16777217" y="0" z="0"/><vertex x="16777218" y="0" z="0"/>
            <vertex x="16777217" y="1" z="0"/></vertices>
            <triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>"#,
        r#"<item objectid="1" transform="1 0 0 0 1 0 0 0 1 -16777216 0 0"/>"#,
    );
    let parsed = parse(&package_with(&model, &[])).unwrap();
    let mesh = &parsed.mesh;
    let world: Vec<[f64; 3]> = mesh
        .vertices
        .iter()
        .map(|v| std::array::from_fn(|i| f64::from(v[i]) + mesh.offset[i]))
        .collect();
    assert_eq!(world, [[1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, 1.0, 0.0]]);
    // What the mesh holds is small: a 32-bit number is fine with it.
    assert!(mesh.vertices.iter().flatten().all(|c| c.abs() <= 1.0));
}

#[test]
fn component_transforms_compose_with_the_item_transform() {
    // Object 2 places object 1 (a unit cube) moved by +5 in x and turned a quarter
    // about z; the build moves object 2 by +100 in y. The result is the cube
    // turned (x -> y, y -> -x), then moved by (5, 100, 0): first the component's
    // transform, then the item's.
    let model = model_xml(
        "",
        "",
        &format!(
            r#"<object id="1">{}</object>
               <object id="2"><components>
                 <component objectid="1" transform="0 1 0 -1 0 0 0 0 1 5 0 0"/>
               </components></object>"#,
            mesh_xml(&unit_cube())
        ),
        r#"<item objectid="2" transform="1 0 0 0 1 0 0 0 1 0 100 0"/>"#,
    );
    let parsed = parse(&package_with(&model, &[])).unwrap();
    let (low, high) = bounds(&parsed.mesh);
    // (x, y, z) -> (-y + 5, x + 100, z)
    assert_eq!(low, [4.0, 100.0, 0.0]);
    assert_eq!(high, [5.0, 101.0, 1.0]);
    assert!(analyze(&parsed.mesh).is_valid_solid());
}

#[test]
fn a_mirror_keeps_the_solid_facing_outwards() {
    let parsed = parse(&cube_package(
        "",
        r#" transform="-1 0 0 0 1 0 0 0 1 0 0 0""#,
    ))
    .unwrap();
    let (low, high) = bounds(&parsed.mesh);
    assert_eq!((low, high), ([-1.0, 0.0, 0.0], [0.0, 1.0, 1.0]));
    let report = analyze(&parsed.mesh);
    assert!(report.is_valid_solid(), "{report}");
    assert!(!report.is_inverted());
    assert_eq!(report.signed_volume, 1.0);
}

#[test]
fn a_transform_that_flattens_the_object_is_refused() {
    let error = error_text(parse(&cube_package(
        "",
        r#" transform="1 0 0 0 1 0 0 0 0 0 0 0""#,
    )));
    assert!(error.contains("flattens"), "{error}");
}

/// The layout of Bambu Studio and OrcaSlicer: the root model holds no geometry,
/// only components that point (production extension, `p:path`) into a file of
/// their own, where the ids are another space.
fn production_package(part_unit: &str) -> Vec<u8> {
    let root = model_xml(
        "millimeter",
        r#" requiredextensions="p""#,
        r#"<object id="2" type="model" p:UUID="00000001-61cb-4c03-9d28-80fed5dfa1dc">
             <components>
               <component p:path="/3D/Objects/object_1.model" objectid="2"
                          transform="1 0 0 0 1 0 0 0 1 0 0 0"/>
             </components></object>"#,
        r#"<item objectid="2" transform="1 0 0 0 1 0 0 0 1 128 128 5" printable="1"/>"#,
    );
    let part = model_xml(
        part_unit,
        "",
        &format!(
            // Object 1 is a decoy: the component asks for object 2 of this file.
            r#"<object id="1">{}</object><object id="2">{}</object>"#,
            mesh_xml(&cube([50.0; 3], 3.0, false)),
            mesh_xml(&cube([0.0; 3], 2.0, false)),
        ),
        "",
    );
    package_with(&root, &[("3D/Objects/object_1.model", &part)])
}

#[test]
fn objects_in_other_files_are_found_through_production_paths() {
    let parsed = parse(&production_package("millimeter")).unwrap();
    // Object 2 of the part file (the cube of edge 2), placed at (128, 128, 5).
    assert_eq!(
        bounds(&parsed.mesh),
        ([128.0, 128.0, 5.0], [130.0, 130.0, 7.0])
    );
    assert!(analyze(&parsed.mesh).is_valid_solid());
    assert_eq!(parsed.unit, Some(LengthUnit::Millimetre));
}

#[test]
fn a_path_to_a_part_that_is_not_there_is_named() {
    let root = model_xml(
        "",
        "",
        r#"<object id="1"><components>
             <component p:path="/3D/Objects/gone.model" objectid="1"/></components></object>"#,
        r#"<item objectid="1"/>"#,
    );
    let error = error_text(parse(&package_with(&root, &[])));
    assert!(error.contains("gone.model"), "{error}");
}

#[test]
fn parts_in_different_units_are_refused_not_rescaled() {
    let error = parse(&production_package("inch")).unwrap_err();
    assert!(
        matches!(error, Error::UnsupportedFeature { ref feature, .. } if feature.contains("different units")),
        "{error}"
    );
}

#[test]
fn a_required_extension_that_would_change_the_solid_is_refused_by_name() {
    let model = model_xml(
        "",
        r#" requiredextensions="b""#,
        &format!(r#"<object id="1">{}</object>"#, mesh_xml(&unit_cube())),
        r#"<item objectid="1"/>"#,
    );
    match parse(&package_with(&model, &[])).unwrap_err() {
        Error::UnsupportedFeature { feature, .. } => {
            assert!(feature.contains("beam lattice"), "{feature}");
        }
        other => panic!("{other}"),
    }
    // The same extension, not required, is read past (the mesh is still there).
    let model = model_xml(
        "",
        r#" recommendedextensions="b""#,
        &format!(
            r#"<object id="1">{}</object>"#,
            mesh_xml(&unit_cube()).replace(
                "</mesh>",
                r#"<b:beamlattice minlength="1"><b:beams/></b:beamlattice></mesh>"#
            )
        ),
        r#"<item objectid="1"/>"#,
    );
    assert!(parse(&package_with(&model, &[])).is_ok());
    // The production extension, required, is understood.
    assert!(parse(&production_package("millimeter")).is_ok());
}

fn two_cubes(build: &str) -> Vec<u8> {
    let model = model_xml(
        "",
        "",
        &format!(
            r#"<object id="1">{}</object><object id="2">{}</object>"#,
            mesh_xml(&unit_cube()),
            mesh_xml(&cube([5.0, 0.0, 0.0], 1.0, false))
        ),
        build,
    );
    package_with(&model, &[])
}

#[test]
fn several_objects_are_refused_with_their_number_and_never_merged() {
    // Two items, two objects.
    let error = parse(&two_cubes(r#"<item objectid="1"/><item objectid="2"/>"#)).unwrap_err();
    assert!(
        matches!(
            error,
            Error::SeveralObjects {
                found: 2,
                format: InputFormat::ThreeMf
            }
        ),
        "{error}"
    );
    let text = error.to_string();
    assert!(
        text.contains("2 objects") && text.contains("not support several"),
        "{text}"
    );
    // The same object placed twice is two objects too.
    let error = parse(&two_cubes(
        r#"<item objectid="1"/><item objectid="1" transform="1 0 0 0 1 0 0 0 1 9 0 0"/>"#,
    ))
    .unwrap_err();
    assert!(
        matches!(error, Error::SeveralObjects { found: 2, .. }),
        "{error}"
    );
    // One item whose object is made of three components is three objects.
    let model = model_xml(
        "",
        "",
        &format!(
            r#"<object id="1">{}</object>
               <object id="2"><components>
                 <component objectid="1"/>
                 <component objectid="1" transform="1 0 0 0 1 0 0 0 1 3 0 0"/>
                 <component objectid="1" transform="1 0 0 0 1 0 0 0 1 6 0 0"/>
               </components></object>"#,
            mesh_xml(&unit_cube())
        ),
        r#"<item objectid="2"/>"#,
    );
    let error = parse(&package_with(&model, &[])).unwrap_err();
    assert!(
        matches!(error, Error::SeveralObjects { found: 3, .. }),
        "{error}"
    );
    // An object that is in the resources but not in the build is not placed.
    let parsed = parse(&two_cubes(r#"<item objectid="2"/>"#)).unwrap();
    assert_eq!(bounds(&parsed.mesh).0, [5.0, 0.0, 0.0]);
}

#[test]
fn one_object_made_of_one_component_is_one_object() {
    let model = model_xml(
        "",
        "",
        &format!(
            r#"<object id="1">{}</object>
               <object id="2"><components><component objectid="1"/></components></object>"#,
            mesh_xml(&unit_cube())
        ),
        r#"<item objectid="2"/>"#,
    );
    assert!(parse(&package_with(&model, &[])).is_ok());
}

#[test]
fn supports_and_helpers_are_left_out_and_said_so() {
    let model = model_xml(
        "",
        "",
        &format!(
            r#"<object id="1" type="model">{}</object>
               <object id="2" type="support">{}</object>
               <object id="3" type="surface">{}</object>"#,
            mesh_xml(&unit_cube()),
            mesh_xml(&cube([5.0, 0.0, 0.0], 1.0, false)),
            mesh_xml(&cube([9.0, 0.0, 0.0], 1.0, false)),
        ),
        r#"<item objectid="1"/><item objectid="2"/><item objectid="3"/>"#,
    );
    let parsed = parse(&package_with(&model, &[])).unwrap();
    assert_eq!(parsed.warnings, [Warning::SkippedObjects(2)]);
    assert_eq!(parsed.mesh.vertex_count(), 8);

    // Nothing but supports: there is no model to convert.
    let only = model.replace(r#"<item objectid="1"/>"#, "");
    let error = error_text(parse(&package_with(&only, &[])));
    assert!(error.contains("only supports"), "{error}");
}

#[test]
fn a_build_with_no_items_or_a_missing_object_is_refused() {
    let model = model_xml(
        "",
        "",
        &format!(r#"<object id="1">{}</object>"#, mesh_xml(&unit_cube())),
        "",
    );
    assert!(error_text(parse(&package_with(&model, &[]))).contains("no items"));
    let model = model_xml("", "", "", r#"<item objectid="7"/>"#);
    assert!(error_text(parse(&package_with(&model, &[]))).contains("object 7"));
}

#[test]
fn an_object_that_contains_itself_does_not_loop() {
    let model = model_xml(
        "",
        "",
        r#"<object id="1"><components><component objectid="2"/></components></object>
           <object id="2"><components><component objectid="1"/></components></object>"#,
        r#"<item objectid="1"/>"#,
    );
    let error = error_text(parse(&package_with(&model, &[])));
    assert!(error.contains("nested too deeply"), "{error}");
}

#[test]
fn objects_that_multiply_without_end_are_stopped() {
    // Twelve levels of ten components each lead to 10^12 leaves that are all
    // supports, which count for nothing: only a limit on the visits ends it.
    let mut resources = String::new();
    for level in 1..=12 {
        resources += &format!(r#"<object id="{level}"><components>"#);
        resources += &format!(r#"<component objectid="{}"/>"#, level + 1).repeat(10);
        resources += "</components></object>";
    }
    resources += r#"<object id="13" type="support"><components/></object>"#;
    let model = model_xml("", "", &resources, r#"<item objectid="1"/>"#);
    let started = std::time::Instant::now();
    let error = error_text(parse(&package_with(&model, &[])));
    assert!(error.contains("too many times"), "{error}");
    assert!(
        started.elapsed().as_secs() < 30,
        "took {:?}",
        started.elapsed()
    );
}

#[test]
fn a_mesh_with_a_stray_index_is_refused() {
    let model = model_xml(
        "",
        "",
        r#"<object id="1"><mesh><vertices><vertex x="0" y="0" z="0"/></vertices>
           <triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>"#,
        r#"<item objectid="1"/>"#,
    );
    assert!(error_text(parse(&package_with(&model, &[]))).contains("beyond the 1"));
}

#[test]
fn an_empty_mesh_is_refused_like_an_empty_stl() {
    let model = model_xml(
        "",
        "",
        r#"<object id="1"><mesh><vertices/><triangles/></mesh></object>"#,
        r#"<item objectid="1"/>"#,
    );
    assert!(error_text(parse(&package_with(&model, &[]))).contains("no triangles"));
}

#[test]
fn the_model_is_found_without_relationships_and_under_another_name() {
    let model = model_xml(
        "",
        "",
        &format!(r#"<object id="1">{}</object>"#, mesh_xml(&unit_cube())),
        r#"<item objectid="1"/>"#,
    );
    // No `_rels/.rels`: the usual name is tried.
    let zip = build(
        &[("3D/3dmodel.model", model.as_bytes(), How::Stored)],
        false,
    );
    assert!(parse(&zip).is_ok());
    // The relationship names another part.
    let rels = RELS.replace("/3D/3dmodel.model", "/3D/other.model");
    let zip = build(
        &[
            ("_rels/.rels", rels.as_bytes(), How::Stored),
            ("3D/other.model", model.as_bytes(), How::Deflated),
        ],
        false,
    );
    assert!(parse(&zip).is_ok());
    // Part names do not depend on case.
    let zip = build(
        &[
            ("_rels/.rels", RELS.as_bytes(), How::Stored),
            ("3d/3DMODEL.MODEL", model.as_bytes(), How::Deflated),
        ],
        false,
    );
    assert!(parse(&zip).is_ok());
    // Nothing to read at all.
    let zip = build(&[("readme.txt", b"hi", How::Stored)], false);
    assert!(error_text(parse(&zip)).contains("no 3D model part"));
}

#[test]
fn zip64_and_stored_packages_are_read() {
    let model = model_xml(
        "",
        "",
        &format!(r#"<object id="1">{}</object>"#, mesh_xml(&unit_cube())),
        r#"<item objectid="1"/>"#,
    );
    for (how, zip64) in [
        (How::Stored, false),
        (How::Deflated, true),
        (How::Stored, true),
    ] {
        let zip = build(
            &[
                ("_rels/.rels", RELS.as_bytes(), how),
                ("3D/3dmodel.model", model.as_bytes(), how),
            ],
            zip64,
        );
        let parsed = parse(&zip).unwrap();
        assert_eq!(parsed.mesh.triangle_count(), 12);
    }
}

#[test]
fn what_is_not_a_package_is_refused_cleanly() {
    assert!(error_text(parse(b"")).contains("not a ZIP"));
    assert!(error_text(parse(b"solid cube\nendsolid\n")).contains("not a ZIP"));
    // A DOCTYPE in the model is refused before anything can be expanded.
    let model = r#"<?xml version="1.0"?><!DOCTYPE model [<!ENTITY a "aaaa">]><model/>"#;
    assert!(error_text(parse(&package_with(model, &[]))).contains("DOCTYPE"));
}

#[test]
fn a_damaged_package_never_panics() {
    let zip = cube_package("inch", r#" transform="1 0 0 0 1 0 0 0 1 1 2 3""#);
    for len in 0..zip.len() {
        let _ = parse(&zip[..len]);
    }
    for at in 0..zip.len() {
        let mut bad = zip.clone();
        bad[at] ^= 0x55;
        let _ = parse(&bad);
    }
}

#[test]
fn a_part_that_inflates_beyond_its_directory_entry_is_refused() {
    // The directory says the part is 50 bytes; it inflates to much more.
    let mut zip = cube_package("", "");
    let needle = [0x50, 0x4b, 1, 2];
    let mut at = 0;
    while let Some(found) = zip[at..].windows(4).position(|w| w == needle) {
        let entry = at + found;
        let name_len = u16::from_le_bytes([zip[entry + 28], zip[entry + 29]]) as usize;
        if &zip[entry + 46..entry + 46 + name_len] == b"3D/3dmodel.model" {
            zip[entry + 24..entry + 28].copy_from_slice(&50u32.to_le_bytes());
        }
        at = entry + 4;
    }
    let error = error_text(parse(&zip));
    assert!(error.contains("larger than"), "{error}");
}

#[test]
fn load_reads_a_3mf_file_and_the_unit_it_declares_reaches_the_step_file() {
    let file = TempFile::new(
        "part.3MF",
        &cube_package("inch", r#" transform="2 0 0 0 2 0 0 0 2 0 0 0""#),
    );
    let model = load(file.path()).unwrap();
    assert_eq!(model.format, InputFormat::ThreeMf);
    assert_eq!(model.stl_kind, None);
    assert_eq!(model.declared_unit, Some(LengthUnit::Inch));
    assert!(model.report.is_valid_solid());
    assert_eq!(model.report.size(), [2.0, 2.0, 2.0]);

    let output = file.path().with_extension("step");
    let options = ExportOptions {
        unit: model.declared_unit.unwrap_or_default(),
        ..ExportOptions::default()
    };
    let report = export(&model, OutputFormat::Step, &output, &options).unwrap();
    assert_eq!(report.faces, 6);
    let text = std::fs::read_to_string(&output).unwrap();
    assert!(text.contains("CONVERSION_BASED_UNIT('INCH'"), "{text}");
    verify(&StepFile::parse(&text));
}

#[test]
fn load_reports_an_unreadable_3mf_with_its_format_in_the_message() {
    let file = TempFile::new("bad.3mf", b"not a zip at all");
    let error = load(file.path()).unwrap_err();
    assert!(
        matches!(
            error,
            Error::InvalidFile {
                format: InputFormat::ThreeMf,
                ..
            }
        ),
        "{error}"
    );
    assert!(error.to_string().starts_with("invalid 3MF file:"));
}

/// A 3MF of `triangles` in inches, with a support object beside the model: the
/// reader leaves it out and says so.
fn damaged_package(triangles: &[Tri]) -> Vec<u8> {
    let model = model_xml(
        "inch",
        "",
        &format!(
            r#"<object id="1">{}</object><object id="2" type="support">{}</object>"#,
            mesh_xml(triangles),
            mesh_xml(&cube([5.0, 0.0, 0.0], 1.0, false))
        ),
        r#"<item objectid="1"/><item objectid="2"/>"#,
    );
    package_with(&model, &[])
}

#[test]
fn a_damaged_3mf_is_repaired_and_keeps_its_unit_and_its_notices() {
    for (damage, triangles) in damaged_cubes() {
        let file = TempFile::new("damaged.3mf", &damaged_package(&triangles));
        let model = load(file.path()).unwrap();
        // What the reader hands over is as damaged as the file: nothing is mended there.
        assert!(!export_blockers(&model).is_empty(), "{damage}: not damaged");
        assert_eq!(model.warnings, [Warning::SkippedObjects(1)], "{damage}");

        let done = repair(&model).unwrap_or_else(|| panic!("{damage}: nothing repaired"));
        assert!(export_blockers(&done.model).is_empty(), "{damage}");
        assert!(
            (done.model.report.signed_volume - 1.0).abs() < 1e-5,
            "{damage}"
        );
        // The unit still comes from the file, the reader's notice stays the first, and
        // the repair's notices follow it.
        assert_eq!(done.model.declared_unit, Some(LengthUnit::Inch), "{damage}");
        assert_eq!(done.model.format, InputFormat::ThreeMf, "{damage}");
        assert_eq!(
            done.model.warnings[0],
            Warning::SkippedObjects(1),
            "{damage}"
        );
        assert_eq!(
            done.model.warnings[1..],
            done.repairs.warnings()[..],
            "{damage}"
        );
        assert!(
            done.model.warnings.len() > 1,
            "{damage}: no notice of the repair"
        );

        // And it converts, in inches, to one cube of six faces.
        let output = file.path().with_extension("step");
        let options = ExportOptions {
            unit: done.model.declared_unit.unwrap_or_default(),
            ..ExportOptions::default()
        };
        let report = export(&done.model, OutputFormat::Step, &output, &options).unwrap();
        assert_eq!((report.faces, report.solids), (6, 1), "{damage}");
        let text = std::fs::read_to_string(&output).unwrap();
        assert!(text.contains("CONVERSION_BASED_UNIT('INCH'"), "{damage}");
        verify(&StepFile::parse(&text));
    }
}

/// A bed of cubes: object 1 is "bracket" (part number "B-1"), object 2 is "gear", object 3 has no name.
fn bed(build: &str) -> Vec<u8> {
    let model = model_xml(
        "",
        "",
        &format!(
            r#"<object id="1" name="bracket" partnumber="B-1">{}</object>
               <object id="2" name="gear &amp; wheel">{}</object>
               <object id="3">{}</object>"#,
            mesh_xml(&unit_cube()),
            mesh_xml(&cube([5.0, 0.0, 0.0], 1.0, false)),
            mesh_xml(&cube([0.0, 0.0, 0.0], 2.0, false)),
        ),
        build,
    );
    package_with(&model, &[])
}

#[test]
fn the_items_of_a_build_are_objects_with_their_names_and_places() {
    let found = parse_objects(&bed(
        r#"<item objectid="2" transform="1 0 0 0 1 0 0 0 1 0 0 40"/>
           <item objectid="1" partnumber="from the item"/>
           <item objectid="3" transform="1 0 0 0 1 0 0 0 1 100 0 0"/>"#,
    ))
    .unwrap();
    assert_eq!(found.unit, Some(LengthUnit::Millimetre));
    assert!(found.warnings.is_empty());
    let objects = &found.objects;
    // The order of the build, not of the resources.
    let names: Vec<_> = objects.iter().map(|o| o.name.as_deref()).collect();
    assert_eq!(names, [Some("gear & wheel"), Some("bracket"), None]);
    // The part number of an item wins over the one of its object.
    let parts: Vec<_> = objects.iter().map(|o| o.part_number.as_deref()).collect();
    assert_eq!(parts, [None, Some("from the item"), None]);
    // Each object where the build puts it, whole and closed.
    assert_eq!(
        bounds(&objects[0].mesh),
        ([5.0, 0.0, 40.0], [6.0, 1.0, 41.0])
    );
    assert_eq!(bounds(&objects[1].mesh), ([0.0; 3], [1.0; 3]));
    assert_eq!(
        bounds(&objects[2].mesh),
        ([100.0, 0.0, 0.0], [102.0, 2.0, 2.0])
    );
    assert!(objects.iter().all(|o| analyze(&o.mesh).is_valid_solid()));
}

#[test]
fn the_part_number_of_an_object_is_used_when_its_item_has_none() {
    let found = parse_objects(&bed(r#"<item objectid="1"/><item objectid="3"/>"#)).unwrap();
    assert_eq!(found.objects[0].part_number.as_deref(), Some("B-1"));
}

#[test]
fn the_same_object_placed_twice_is_two_objects() {
    let found = parse_objects(&two_cubes(
        r#"<item objectid="1"/><item objectid="1" transform="1 0 0 0 1 0 0 0 1 9 0 0"/>"#,
    ))
    .unwrap();
    assert_eq!(found.objects.len(), 2);
    assert_eq!(bounds(&found.objects[0].mesh).0, [0.0; 3]);
    assert_eq!(bounds(&found.objects[1].mesh).0, [9.0, 0.0, 0.0]);
}

#[test]
fn an_assembly_is_one_object_of_several_shells_that_are_not_welded_together() {
    // Two cubes that share a face: welded they would be one box with the face between them gone.
    let model = model_xml(
        "",
        "",
        &format!(
            r#"<object id="1" name="two parts">{}</object>
               <object id="2" name="assembly"><components>
                 <component objectid="1"/>
                 <component objectid="1" transform="1 0 0 0 1 0 0 0 1 1 0 0"/>
               </components></object>"#,
            mesh_xml(&unit_cube())
        ),
        r#"<item objectid="2" transform="1 0 0 0 1 0 0 0 1 0 0 10"/>"#,
    );
    let found = parse_objects(&package_with(&model, &[])).unwrap();
    assert_eq!(found.objects.len(), 1);
    let object = &found.objects[0];
    // The name of the object the item places, not of its components.
    assert_eq!(object.name.as_deref(), Some("assembly"));
    assert_eq!(bounds(&object.mesh), ([0.0, 0.0, 10.0], [2.0, 1.0, 11.0]));
    let report = analyze(&object.mesh);
    assert_eq!((report.shells, report.triangles), (2, 24));
    assert!(report.is_valid_solid(), "{report}");
    // `parse` still counts what the build places: two meshes are two objects.
    assert!(matches!(
        parse(&package_with(&model, &[])),
        Err(Error::SeveralObjects { found: 2, .. })
    ));
}

#[test]
fn an_object_with_no_triangles_is_left_out_with_a_notice() {
    let empty = r#"<mesh><vertices><vertex x="0" y="0" z="0"/></vertices><triangles/></mesh>"#;
    let model = model_xml(
        "",
        "",
        &format!(
            r#"<object id="1">{}</object><object id="2">{empty}</object>
               <object id="3" type="support">{}</object>"#,
            mesh_xml(&unit_cube()),
            mesh_xml(&unit_cube())
        ),
        r#"<item objectid="1"/><item objectid="2"/><item objectid="3"/>"#,
    );
    let found = parse_objects(&package_with(&model, &[])).unwrap();
    assert_eq!(found.objects.len(), 1);
    assert_eq!(
        found.warnings,
        [Warning::SkippedObjects(1), Warning::EmptyObjects(1)]
    );
    // Only empty objects: the same refusal as for an empty file.
    let only = model_xml(
        "",
        "",
        &format!(r#"<object id="2">{empty}</object>"#),
        r#"<item objectid="2"/>"#,
    );
    let error = parse_objects(&package_with(&only, &[]))
        .unwrap_err()
        .to_string();
    assert!(error.contains("no triangles"), "{error}");
}

#[test]
fn a_file_of_one_object_reads_the_same_whichever_way_it_is_read() {
    let mirrored = r#" transform="-1 0 0 0 1 0 0 0 1 3 0 0""#;
    let far = r#" transform="1 0 0 0 1 0 0 0 1 16777216 -450 300""#;
    let turned = r#" transform="0 1 0 -1 0 0 0 0 1 5 6 7""#;
    let mut packages = vec![production_package("millimeter")];
    for attributes in ["", mirrored, far, turned] {
        packages.push(cube_package("inch", attributes));
    }
    for package in packages {
        let alone = parse(&package).unwrap();
        let found = parse_objects(&package).unwrap();
        assert_eq!(found.objects.len(), 1);
        assert_eq!(found.objects[0].mesh, alone.mesh);
        assert_eq!((found.unit, &found.warnings), (alone.unit, &alone.warnings));
    }
}

#[test]
fn no_more_than_the_limit_of_objects_are_read() {
    let items = r#"<item objectid="1"/>"#.repeat(crate::objects::MAX_OBJECTS + 1);
    let error = parse_objects(&cube_package_with_build(&items))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("1001 objects") && error.contains("at most 1000"),
        "{error}"
    );
    let items = r#"<item objectid="1"/>"#.repeat(crate::objects::MAX_OBJECTS);
    assert_eq!(
        parse_objects(&cube_package_with_build(&items))
            .unwrap()
            .objects
            .len(),
        crate::objects::MAX_OBJECTS
    );
}

fn cube_package_with_build(build: &str) -> Vec<u8> {
    let resources = format!(r#"<object id="1">{}</object>"#, mesh_xml(&unit_cube()));
    package_with(&model_xml("", "", &resources, build), &[])
}

#[test]
fn load_objects_gives_each_object_its_place_in_the_file() {
    use crate::{ObjectInfo, load_objects};
    let file = TempFile::new(
        "bed.3mf",
        &bed(r#"<item objectid="2"/><item objectid="3"/>"#),
    );
    let read = load_objects(file.path()).unwrap();
    assert_eq!(read.objects.len(), 2);
    let info: Vec<_> = read
        .objects
        .iter()
        .map(|m| m.object.clone().unwrap())
        .collect();
    assert_eq!(
        info[0],
        ObjectInfo {
            number: 1,
            count: 2,
            name: Some("gear & wheel".into()),
            part_number: None
        }
    );
    assert_eq!((info[1].number, info[1].name.as_deref()), (2, None));
    for model in &read.objects {
        assert_eq!(model.declared_unit, Some(LengthUnit::Millimetre));
        assert!(model.report.is_valid_solid() && model.warnings.is_empty());
    }
    // `load` still refuses what holds several.
    assert!(matches!(
        crate::load(file.path()),
        Err(Error::SeveralObjects { found: 2, .. })
    ));
}
