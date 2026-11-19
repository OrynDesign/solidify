// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Tests of the 3MF reader against the way the slicers write their files: the layout of the one
//! real file we have (Bambu Studio), and the layouts of PrusaSlicer, OrcaSlicer, Cura and the
//! production extension as their sources and documentation describe them. Every package is built
//! here, in code, from the test cubes. `scripts/make_3mf_slicers.py` writes the same layouts to
//! disk for the command line and OpenCASCADE.
//!
//! What a reader must do with each: read it (the object where the build puts it), read it and
//! leave out what is not the shape (and say so), refuse it by name, or ignore what is only
//! settings.

use super::tests::{
    CORE, PRODUCTION, bounds, cube_package, error_text, mesh_xml, model_xml, package_with,
};
use super::*;
use crate::testutil::{Tri, cube};
use crate::{LengthUnit, analyze};

/// The part of the tests: a cube of edge 2 centred on the origin, as a slicer keeps a mesh (near
/// its own origin; the build item says where it stands).
fn part() -> Vec<Tri> {
    cube([-1.0; 3], 2.0, false)
}

/// A modifier or a cut: a box that overlaps the part and sticks out of it.
fn helper() -> Vec<Tri> {
    cube([-0.5, -0.5, 0.0], 3.0, false)
}

const BAMBU: &str = "http://schemas.bambulab.com/package/2021";
const SLIC3R: &str = "http://schemas.slic3r.org/3mf/2017/06";

/// The part of the real Bambu Studio file, as it is, with its metadata, around `resources` and
/// `build`.
fn bambu_model(resources: &str, build: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="{CORE}" xmlns:BambuStudio="{BAMBU}">
 <metadata name="Application">BambuStudio-01.09.03.50</metadata>
 <metadata name="BambuStudio:3mfVersion">1</metadata>
 <metadata name="Copyright"></metadata>
 <metadata name="CreationDate">2024-07-31</metadata>
 <metadata name="Description"></metadata>
 <metadata name="Designer"></metadata>
 <metadata name="DesignerCover"></metadata>
 <metadata name="DesignerUserId">2318924521</metadata>
 <metadata name="License"></metadata>
 <metadata name="ModificationDate">2024-07-31</metadata>
 <metadata name="Origin"></metadata>
 <metadata name="Title"></metadata>
 <resources>
{resources} </resources>
 <build>
{build} </build>
</model>
"#
    )
}

/// The settings that Bambu Studio writes for one object (`holder`) of the given parts
/// (`(id of the mesh object, subtype)`).
fn bambu_settings(holder: u32, parts: &[(u32, &str)]) -> String {
    let mut parts_xml = String::new();
    for (id, subtype) in parts {
        parts_xml += &format!(
            r#"    <part id="{id}" subtype="{subtype}">
      <metadata key="name" value="part.stl"/>
      <metadata key="matrix" value="1 0 0 1.9073486328125e-06 0 1 0 0 0 0 1 0 0 0 0 1"/>
      <metadata key="source_file" value="part.stl"/>
      <mesh_stat edges_fixed="0" degenerate_facets="0" facets_removed="0" facets_reversed="0" backwards_edges="0"/>
    </part>
"#
        );
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<config>
  <object id="{holder}">
    <metadata key="name" value="part.stl"/>
    <metadata key="extruder" value="1"/>
{parts_xml}  </object>
  <plate>
    <metadata key="plater_id" value="1"/>
    <model_instance>
      <metadata key="object_id" value="{holder}"/>
      <metadata key="instance_id" value="0"/>
    </model_instance>
  </plate>
</config>
"#
    )
}

/// What a Bambu Studio package holds besides the model: settings, pictures, the slice info. The
/// reader never opens them (the pictures are not even pictures here).
const BAMBU_EXTRAS: [(&str, &str); 5] = [
    (
        "Metadata/project_settings.config",
        r#"{"layer_height": "0.2"}"#,
    ),
    ("Metadata/slice_info.config", "<config><header/></config>"),
    ("Metadata/cut_information.xml", "<objects/>"),
    ("Metadata/plate_1.json", r#"{"bbox_all": [0, 0, 1, 1]}"#),
    ("Metadata/plate_1.png", "not a picture"),
];

/// The mesh object `id` as Bambu Studio writes it (`paint_color` on every triangle).
fn bambu_mesh_object(id: u32, triangles: &[Tri]) -> String {
    let mesh = mesh_xml(triangles).replace("<triangle ", r#"<triangle paint_color="8" "#);
    format!("  <object id=\"{id}\" type=\"model\">{mesh}</object>\n")
}

/// A package of Bambu Studio's layout, with `settings` as `Metadata/model_settings.config`.
fn bambu_package(resources: &str, build: &str, settings: &str) -> Vec<u8> {
    let mut extra: Vec<(&str, &str)> = BAMBU_EXTRAS.to_vec();
    extra.push(("Metadata/model_settings.config", settings));
    package_with(&bambu_model(resources, build), &extra)
}

/// The item of the real file: a translation, `printable="1"`.
const BAMBU_ITEM: &str = r#"  <item objectid="2" transform="1 0 0 0 1 0 0 0 1 128 128 20.1057301" printable="1"/>
"#;

/// The object of the real file that holds the one component, with its tiny translation.
const BAMBU_HOLDER: &str = r#"  <object id="2" type="model">
   <components>
    <component objectid="1" transform="1 0 0 0 1 0 0 0 1 1.90734863e-06 0 0"/>
   </components>
  </object>
"#;

fn near(found: [f32; 3], wanted: [f32; 3]) -> bool {
    found.iter().zip(wanted).all(|(f, w)| (f - w).abs() < 2e-5)
}

#[test]
fn a_bambu_studio_file_laid_out_like_the_real_one_is_read_where_the_build_puts_it() {
    let package = bambu_package(
        &(bambu_mesh_object(1, &part()) + BAMBU_HOLDER),
        BAMBU_ITEM,
        &bambu_settings(2, &[(1, "normal_part")]),
    );
    let parsed = parse(&package).unwrap();
    assert_eq!(parsed.unit, Some(LengthUnit::Millimetre));
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    // The cube of edge 2 around the origin, moved by the build item (128, 128, 20.1057301) and
    // by the component (1.9e-6 in x).
    let (low, high) = bounds(&parsed.mesh);
    assert!(near(low, [127.0, 127.0, 19.105_73]), "{low:?}");
    assert!(near(high, [129.0, 129.0, 21.105_73]), "{high:?}");
    let report = analyze(&parsed.mesh);
    assert!(report.is_valid_solid(), "{report}");
    assert_eq!(report.signed_volume, 8.0);
}

#[test]
fn a_modifier_part_of_bambu_or_orca_is_left_out_and_a_negative_part_is_refused() {
    let resources = bambu_mesh_object(1, &part())
        + &bambu_mesh_object(3, &helper())
        + r#"  <object id="4" type="model">
   <components>
    <component objectid="1" transform="1 0 0 0 1 0 0 0 1 0 0 0"/>
    <component objectid="3" transform="1 0 0 0 1 0 0 0 1 0 0 0"/>
   </components>
  </object>
"#;
    let item = BAMBU_ITEM.replace(r#"objectid="2""#, r#"objectid="4""#);
    // The parts that are not a shape: the modifier and the blockers and enforcers of supports.
    for subtype in ["modifier_part", "support_blocker", "support_enforcer"] {
        let package = bambu_package(
            &resources,
            &item,
            &bambu_settings(4, &[(1, "normal_part"), (3, subtype)]),
        );
        let parsed = parse(&package).unwrap();
        assert_eq!(parsed.warnings, [Warning::SkippedObjects(1)], "{subtype}");
        let (low, high) = bounds(&parsed.mesh);
        assert!(near(low, [127.0, 127.0, 19.105_73]), "{subtype}: {low:?}");
        assert!(near(high, [129.0, 129.0, 21.105_73]), "{subtype}: {high:?}");
        assert_eq!(parsed.mesh.triangle_count(), 12, "{subtype}");
    }
    // A cut is made by the slicer when it slices: refused by name.
    let package = bambu_package(
        &resources,
        &item,
        &bambu_settings(4, &[(1, "normal_part"), (3, "negative_part")]),
    );
    match parse(&package).unwrap_err() {
        Error::UnsupportedFeature { feature, format } => {
            assert_eq!(format, InputFormat::ThreeMf);
            assert!(feature.contains("negative volumes"), "{feature}");
        }
        other => panic!("{other}"),
    }
    // Without the settings the two parts are two objects, and the file is refused as such.
    let package = bambu_package(&resources, &item, "<config/>");
    assert!(
        matches!(parse(&package), Err(Error::SeveralObjects { found: 2, .. })),
        "two parts and no word about them"
    );
    // The same part ids under another object are not hints for this one.
    let package = bambu_package(
        &resources,
        &item,
        &bambu_settings(9, &[(1, "normal_part"), (3, "modifier_part")]),
    );
    assert!(matches!(
        parse(&package),
        Err(Error::SeveralObjects { found: 2, .. })
    ));
}

#[test]
fn the_modifier_of_a_production_layout_in_another_file_is_left_out_too() {
    // OrcaSlicer's and newer Bambu Studio's layout: the root model has the object that is
    // placed, with a component for each part that points into `3D/Objects/object_1.model`.
    let root = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="{CORE}" xmlns:BambuStudio="{BAMBU}" xmlns:p="{PRODUCTION}" requiredextensions="p">
 <metadata name="BambuStudio:3mfVersion">1</metadata>
 <resources>
  <object id="3" p:UUID="00000003-61cb-4c03-9d28-80fed5dfa1dc" type="model">
   <components>
    <component p:path="/3D/Objects/object_1.model" objectid="1" p:UUID="00010001-b206-40ff-9872-83e8017abed1" transform="1 0 0 0 1 0 0 0 1 0 0 0"/>
    <component p:path="/3D/Objects/object_1.model" objectid="2" p:UUID="00010002-b206-40ff-9872-83e8017abed1" transform="1 0 0 0 1 0 0 0 1 0 0 0"/>
   </components>
  </object>
 </resources>
 <build p:UUID="0000000a-61cb-4c03-9d28-80fed5dfa1dc">
  <item objectid="3" p:UUID="0000000b-b1ec-4553-aec9-835e5b724bb4" transform="1 0 0 0 1 0 0 0 1 100 50 10" printable="1"/>
 </build>
</model>"#
    );
    let objects = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="{CORE}" xmlns:BambuStudio="{BAMBU}" xmlns:p="{PRODUCTION}" requiredextensions="p">
 <resources>
{}{} </resources>
 <build/>
</model>"#,
        bambu_mesh_object(1, &part()).replace(
            "<object id=\"1\"",
            "<object id=\"1\" p:UUID=\"00000001-81cb-4c03-9d28-80fed5dfa1dc\""
        ),
        bambu_mesh_object(2, &helper())
    );
    let settings = bambu_settings(3, &[(1, "normal_part"), (2, "modifier_part")]);
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
 <Relationship Target="/3D/Objects/object_1.model" Id="rel-1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
</Relationships>"#;
    let package = package_with(
        &root,
        &[
            ("3D/Objects/object_1.model", &objects),
            ("3D/_rels/3dmodel.model.rels", rels),
            ("Metadata/model_settings.config", &settings),
        ],
    );
    let parsed = parse(&package).unwrap();
    assert_eq!(parsed.warnings, [Warning::SkippedObjects(1)]);
    assert_eq!(
        bounds(&parsed.mesh),
        ([99.0, 49.0, 9.0], [101.0, 51.0, 11.0])
    );
    assert!(analyze(&parsed.mesh).is_valid_solid());
}

/// A PrusaSlicer package: one mesh with the triangles of every volume one after the other, and
/// `Metadata/Slic3r_PE_model.config` with the range and the kind of each.
fn prusa_package(volumes: &[(&str, Vec<Tri>)], build: &str) -> Vec<u8> {
    let mut triangles: Vec<Tri> = Vec::new();
    let mut volumes_xml = String::new();
    for (kind, shape) in volumes {
        let (first, last) = (triangles.len(), triangles.len() + shape.len() - 1);
        triangles.extend(shape.iter().copied());
        // The older files say `modifier` = 1 instead of a type.
        let how = if *kind == "legacy-modifier" {
            r#"<metadata type="volume" key="modifier" value="1"/>"#.to_string()
        } else {
            format!(r#"<metadata type="volume" key="volume_type" value="{kind}"/>"#)
        };
        volumes_xml += &format!(
            r#"  <volume firstid="{first}" lastid="{last}">
   <metadata type="volume" key="name" value="part.stl"/>
   {how}
   <metadata type="volume" key="matrix" value="1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1"/>
   <mesh edges_fixed="0" degenerate_facets="0" facets_removed="0" facets_reversed="0" backwards_edges="0"/>
  </volume>
"#
        );
    }
    let model = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="{CORE}" xmlns:slic3rpe="{SLIC3R}">
 <metadata name="slic3rpe:Version3mf">1</metadata>
 <metadata name="Title">part</metadata>
 <metadata name="Application">PrusaSlicer-2.7.1</metadata>
 <resources>
  <object id="1" type="model">{}</object>
 </resources>
 <build>
{build} </build>
</model>
"#,
        mesh_xml(&triangles)
    );
    let config = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<config>
 <object id="1" instances_count="1">
  <metadata type="object" key="name" value="part.stl"/>
{volumes_xml} </object>
</config>
"#
    );
    package_with(
        &model,
        &[
            ("Metadata/Slic3r_PE.config", "; layer_height = 0.2\n"),
            ("Metadata/Slic3r_PE_model.config", &config),
            ("Metadata/thumbnail.png", "not a picture"),
        ],
    )
}

const PRUSA_ITEM: &str = r#"  <item objectid="1" transform="1 0 0 0 1 0 0 0 1 105.5 102.5 10" printable="1"/>
"#;

#[test]
fn a_prusaslicer_file_is_read_where_the_build_puts_it() {
    let parsed = parse(&prusa_package(&[("ModelPart", part())], PRUSA_ITEM)).unwrap();
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    assert_eq!(
        bounds(&parsed.mesh),
        ([104.5, 101.5, 9.0], [106.5, 103.5, 11.0])
    );
    assert!(analyze(&parsed.mesh).is_valid_solid());
}

#[test]
fn the_modifiers_and_supports_of_prusaslicer_are_not_part_of_the_shape() {
    // The helpers share the mesh of the object (without the config the file reads as several
    // shells: the part and a box that sticks out of it).
    for (kind, name) in [
        ("ParameterModifier", "a modifier"),
        ("SupportBlocker", "a support blocker"),
        ("SupportEnforcer", "a support enforcer"),
        ("legacy-modifier", "a modifier of the older files"),
    ] {
        let parsed = parse(&prusa_package(
            &[("ModelPart", part()), (kind, helper())],
            PRUSA_ITEM,
        ))
        .unwrap();
        assert_eq!(parsed.warnings, [Warning::SkippedObjects(1)], "{name}");
        assert_eq!(parsed.mesh.triangle_count(), 12, "{name}");
        assert_eq!(
            bounds(&parsed.mesh),
            ([104.5, 101.5, 9.0], [106.5, 103.5, 11.0]),
            "{name}: the box that sticks out is not in it"
        );
        assert!(analyze(&parsed.mesh).is_valid_solid(), "{name}");
    }
    // Two parts, a modifier between them and one after: the parts are kept, the modifiers
    // counted.
    let other = cube([4.0, -1.0, -1.0], 2.0, false);
    let parsed = parse(&prusa_package(
        &[
            ("ModelPart", part()),
            ("ParameterModifier", helper()),
            ("ModelPart", other),
            ("SupportBlocker", helper()),
        ],
        PRUSA_ITEM,
    ))
    .unwrap();
    assert_eq!(parsed.warnings, [Warning::SkippedObjects(2)]);
    assert_eq!(parsed.mesh.triangle_count(), 24);
    // The mesh as the slicer wrote it, without its settings, is read whole: the reader cannot
    // know (and the file says nothing).
    let whole = prusa_package(
        &[("ModelPart", part()), ("ParameterModifier", helper())],
        PRUSA_ITEM,
    )
    .len();
    assert!(whole > 0);
}

#[test]
fn a_modifier_far_from_the_part_does_not_move_the_centre_of_what_is_read() {
    // The box of a modifier may stand anywhere (a big one around the part, or one far away that a
    // person forgot): its corners are not the part's, and the centre is the part's alone. The
    // part is kept 100 mm from the origin of its object here (a mesh that a writer left where it
    // stood), so that it is taken off, and the modifier is 300 mm away: with the corners of the
    // modifier the box would run from 99 to 303 and no longer be far from the origin.
    let moved: Vec<Tri> = part()
        .iter()
        .map(|t| t.map(|p| p.map(|c| c + 100.0)))
        .collect();
    let modifier = cube([300.0, 300.0, 300.0], 3.0, false);
    let parsed = parse(&prusa_package(
        &[("ModelPart", moved), ("ParameterModifier", modifier)],
        PRUSA_ITEM,
    ))
    .unwrap();
    assert_eq!(parsed.warnings, [Warning::SkippedObjects(1)]);
    // The centre of the part is 100 in every axis, and the item adds its own place to it.
    assert_eq!(parsed.mesh.offset, [205.5, 202.5, 110.0]);
    assert!(
        parsed
            .mesh
            .vertices
            .iter()
            .flatten()
            .all(|c| c.abs() <= 1.0)
    );
}

#[test]
fn a_negative_volume_of_prusaslicer_is_refused_by_name() {
    let package = prusa_package(
        &[("ModelPart", part()), ("NegativeVolume", helper())],
        PRUSA_ITEM,
    );
    let error = parse(&package).unwrap_err();
    assert!(
        matches!(&error, Error::UnsupportedFeature { feature, .. } if feature.contains("negative volumes")),
        "{error}"
    );
    let text = error.to_string();
    assert!(
        text.contains("negative volumes") && text.contains("not supported yet"),
        "{text}"
    );
}

#[test]
fn nothing_is_left_when_every_volume_is_a_helper() {
    let package = prusa_package(&[("ParameterModifier", helper())], PRUSA_ITEM);
    let error = error_text(parse(&package));
    assert!(error.contains("no triangles"), "{error}");
}

#[test]
fn a_settings_file_that_is_broken_or_makes_no_sense_changes_nothing() {
    let good = prusa_package(&[("ModelPart", part())], PRUSA_ITEM);
    assert!(parse(&good).is_ok());
    // The model with the settings of each kind of damage: the part is read whole.
    let model = bambu_model(&(bambu_mesh_object(1, &part()) + BAMBU_HOLDER), BAMBU_ITEM);
    for (name, settings) in [
        ("not XML", "{\"layer_height\": 0.2}".to_string()),
        (
            "a DOCTYPE",
            "<!DOCTYPE x [<!ENTITY a 'b'>]><config/>".to_string(),
        ),
        (
            "cut off inside a tag",
            "<config><object id=\"2\"><part id=\"1\" subtype=\"modifier_p".to_string(),
        ),
        (
            "no ids",
            "<config><object><part subtype=\"modifier_part\"/></object></config>".to_string(),
        ),
    ] {
        let package = package_with(&model, &[("Metadata/model_settings.config", &settings)]);
        let parsed = parse(&package).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(parsed.mesh.triangle_count(), 12, "{name}");
        assert!(parsed.warnings.is_empty(), "{name}");
    }
    // Ranges that lie outside the mesh, or run backwards, leave out nothing that is there.
    let config = r#"<config><object id="1">
        <volume firstid="1000" lastid="2000"><metadata type="volume" key="volume_type" value="ParameterModifier"/></volume>
        <volume firstid="5" lastid="2"><metadata type="volume" key="volume_type" value="ParameterModifier"/></volume>
        </object></config>"#;
    let model = good_model();
    let package = package_with(&model, &[("Metadata/Slic3r_PE_model.config", config)]);
    let parsed = parse(&package).unwrap();
    assert_eq!(parsed.mesh.triangle_count(), 12);
}

/// The model of a PrusaSlicer package of the part alone.
fn good_model() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="{CORE}"><resources><object id="1" type="model">{}</object></resources>
<build><item objectid="1"/></build></model>"#,
        mesh_xml(&part())
    )
}

#[test]
fn an_item_that_is_not_printable_is_left_out_and_a_build_of_nothing_else_is_refused() {
    let model = |second: &str| {
        let resources = bambu_mesh_object(1, &part()) + BAMBU_HOLDER;
        let build = format!(
            r#"  <item objectid="2" transform="1 0 0 0 1 0 0 0 1 128 128 10" printable="1"/>
  <item objectid="2" transform="1 0 0 0 1 0 0 0 1 200 128 10" printable="{second}"/>
"#
        );
        package_with(&bambu_model(&resources, &build), &[])
    };
    // Two copies are two objects; the second is not printed: one object.
    let parsed = parse(&model("0")).unwrap();
    assert_eq!(parsed.warnings, [Warning::SkippedObjects(1)]);
    assert!(near(bounds(&parsed.mesh).0, [127.0, 127.0, 9.0]));
    assert!(matches!(
        parse(&model("1")),
        Err(Error::SeveralObjects { found: 2, .. })
    ));
    // Nothing printable at all: there is no model to convert.
    let only = package_with(
        &bambu_model(
            &(bambu_mesh_object(1, &part()) + BAMBU_HOLDER),
            r#"  <item objectid="2" printable="false"/>"#,
        ),
        &[],
    );
    let error = error_text(parse(&only));
    assert!(error.contains("not printable"), "{error}");
}

#[test]
fn cura_stores_the_mesh_with_the_height_in_y_and_a_quarter_turn_stands_it_up() {
    // The part as Cura keeps it (y up): (x, y, z) of the part is (x, z, -y). The item turns it
    // back (rows: what x, y and z of the mesh contribute to x, y and z of 3MF) and moves it.
    let upright: Vec<Tri> = cube([-1.0, -1.0, 0.0], 2.0, false)
        .into_iter()
        .map(|t| t.map(|[x, y, z]| [x, z, -y]))
        .collect();
    let model = format!(
        r#"<?xml version='1.0' encoding='UTF-8'?>
<model xmlns="{CORE}" xmlns:cura="http://software.ultimaker.com/xml/cura/3mf/2015/10" unit="millimeter" xml:lang="en-US">
 <resources><object id="1" name="part" type="model">{}</object></resources>
 <build><item objectid="1" transform="1 0 0 0 0 1 0 -1 0 105 105 0"/></build>
</model>"#,
        mesh_xml(&upright)
    );
    let parsed = parse(&package_with(
        &model,
        &[("Cura/preferences.cfg", "[general]\nversion = 7\n")],
    ))
    .unwrap();
    assert_eq!(
        bounds(&parsed.mesh),
        ([104.0, 104.0, 0.0], [106.0, 106.0, 2.0])
    );
    let report = analyze(&parsed.mesh);
    assert!(report.is_valid_solid() && !report.is_inverted(), "{report}");
}

#[test]
fn mirrors_at_every_level_count_once_each_and_the_solid_faces_outwards_whatever_their_number() {
    let mirror_x = "-1 0 0 0 1 0 0 0 1 0 0 0";
    let mirror_z = "1 0 0 0 1 0 0 0 -1 0 0 0";
    let shift = "1 0 0 0 1 0 0 0 1 10 20 30";
    // (item transform, inner component, outer component, mirrors in all): a part under no mirror,
    // one, two (that cancel) and three.
    let cases = [
        (shift, "", "", 0),
        (mirror_x, "", "", 1),
        (shift, mirror_x, "", 1),
        (shift, mirror_x, mirror_x, 2),
        (mirror_z, mirror_x, mirror_x, 3),
    ];
    for (item, inner, outer, mirrors) in cases {
        let inner = if inner.is_empty() {
            String::new()
        } else {
            format!(r#" transform="{inner}""#)
        };
        let outer = if outer.is_empty() {
            String::new()
        } else {
            format!(r#" transform="{outer}""#)
        };
        let resources = format!(
            r#"<object id="1" type="model">{}</object>
               <object id="2" type="model"><components><component objectid="1"{inner}/></components></object>
               <object id="3" type="model"><components><component objectid="2"{outer}/></components></object>"#,
            mesh_xml(&part())
        );
        let model = model_xml(
            "",
            "",
            &resources,
            &format!(r#"<item objectid="3" transform="{item}"/>"#),
        );
        let parsed = parse(&package_with(&model, &[])).unwrap();
        let report = analyze(&parsed.mesh);
        assert!(
            report.is_valid_solid() && !report.is_inverted(),
            "{mirrors} mirror(s): {report}"
        );
        assert_eq!(report.signed_volume, 8.0, "{mirrors} mirror(s)");
    }
}

#[test]
fn a_byte_order_mark_comments_and_the_extras_of_other_writers_are_harmless() {
    // A BOM and a comment before the root, a `<metadatagroup>`, colours and materials with
    // `pid`/`pindex` on objects and triangles, a thumbnail attribute and a part number.
    let mesh = mesh_xml(&part()).replace("<triangle ", r#"<triangle pid="1" p1="0" "#);
    let model = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- written by a tool -->\n\
         <model unit=\"millimeter\" xmlns=\"{CORE}\" xmlns:m=\"http://schemas.microsoft.com/3dmanufacturing/material/2015/02\" requiredextensions=\"m\">\n\
         <metadata name=\"Title\">a &amp; b</metadata>\n\
         <resources>\n\
          <m:colorgroup id=\"5\"><m:color color=\"#FF0000FF\"/></m:colorgroup>\n\
          <basematerials id=\"6\"><base name=\"PLA\" displaycolor=\"#00FF00FF\"/></basematerials>\n\
          <object id=\"1\" type=\"model\" pid=\"5\" pindex=\"0\" name=\"a\" partnumber=\"P-1\" thumbnail=\"/Metadata/a.png\">\n\
           <metadatagroup><metadata name=\"cura:setting\" type=\"xs:string\">1</metadata></metadatagroup>{mesh}</object>\n\
         </resources>\n\
         <build><item objectid=\"1\" partnumber=\"P-1\"/></build>\n</model>"
    );
    let parsed = parse(&package_with(&model, &[])).unwrap();
    assert_eq!(parsed.mesh.triangle_count(), 12);
    assert!(parsed.warnings.is_empty());
}

#[test]
fn a_build_item_may_point_into_another_file_and_so_may_a_component_of_a_component() {
    // The production extension lets the item itself name the model part that holds its object,
    // and an object of that part may place objects of its own part.
    let root = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="{CORE}" xmlns:p="{PRODUCTION}" requiredextensions="p">
 <resources/>
 <build><item objectid="2" p:path="/3D/Objects/o.model" transform="1 0 0 0 1 0 0 0 1 10 20 30"/></build>
</model>"#
    );
    let objects = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="{CORE}">
 <resources>
  <object id="1" type="model">{}</object>
  <object id="2" type="model"><components><component objectid="1" transform="1 0 0 0 1 0 0 0 1 1 0 0"/></components></object>
 </resources>
 <build/>
</model>"#,
        mesh_xml(&part())
    );
    let parsed = parse(&package_with(&root, &[("3D/Objects/o.model", &objects)])).unwrap();
    assert_eq!(
        bounds(&parsed.mesh),
        ([10.0, 19.0, 29.0], [12.0, 21.0, 31.0])
    );
    assert!(analyze(&parsed.mesh).is_valid_solid());
}

/// The `<mesh>` of `part` with every corner moved by `shift`, in `f64`, written with six decimals
/// (a slicer that keeps a mesh far from its own origin writes numbers like these).
fn mesh_xml_at(part: &[Tri], shift: [f64; 3]) -> String {
    let mut builder = crate::MeshBuilder::new();
    for t in part {
        builder.push_triangle(*t);
    }
    let mesh = builder.finish();
    let mut xml = String::from("<mesh><vertices>");
    for v in &mesh.vertices {
        let at: Vec<String> = (0..3)
            .map(|i| format!("{:.6}", f64::from(v[i]) + shift[i]))
            .collect();
        xml += &format!(r#"<vertex x="{}" y="{}" z="{}"/>"#, at[0], at[1], at[2]);
    }
    xml += "</vertices><triangles>";
    for [a, b, c] in &mesh.triangles {
        xml += &format!(r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#);
    }
    xml + "</triangles></mesh>"
}

#[test]
fn the_translation_of_a_build_item_is_kept_apart_and_the_part_is_recognised_as_at_the_origin() {
    use crate::position::testing::{PART_FACES, faces, model_from, part, step_box, step_of};
    let part = part();
    // The part is made about its own origin, as a slicer keeps it, and the item stands it far
    // from the origin (the translation of a mill's table, with decimals that an `f32` at 600
    // cannot hold).
    let translation = [600.123_456_789, -250.0, 15.0];
    let model = model_xml(
        "",
        "",
        &format!(
            r#"<object id="1" type="model">{}</object>"#,
            mesh_xml_at(&part, [0.0; 3])
        ),
        &format!(
            r#"<item objectid="1" transform="1 0 0 0 1 0 0 0 1 {} {} {}"/>"#,
            translation[0], translation[1], translation[2]
        ),
    );
    let parsed = parse(&package_with(&model, &[])).unwrap();
    // The translation is not added to the numbers before they are rounded: it is the offset,
    // exactly, and the mesh is the part about its own origin.
    assert_eq!(parsed.mesh.offset, translation);
    assert!(
        parsed
            .mesh
            .vertices
            .iter()
            .flatten()
            .all(|c| c.abs() < 30.0),
        "the mesh holds small numbers"
    );
    let model = model_from(parsed.mesh, InputFormat::ThreeMf);
    assert_eq!(faces(&model), PART_FACES);
    // The file puts the part (a box of 40 x 30 x 10 about its origin) there, with the
    // precision of the part (2e-6) and not of the place (3e-5).
    let (low, high) = step_box(&step_of(&model));
    for i in 0..3 {
        let half = [20.0, 15.0, 5.0][i];
        assert!((low[i] - (translation[i] - half)).abs() < 2e-6, "{low:?}");
        assert!((high[i] - (translation[i] + half)).abs() < 2e-6, "{high:?}");
    }
}

#[test]
fn every_position_of_the_step_file_and_of_the_report_of_a_part_that_a_3mf_puts_far_away_is_that_of_the_part_at_the_origin_plus_the_shift()
 {
    use crate::position::guard::{Kinds, SHIFT, agree_after_the_shift, every_kind, model_of_ascii};
    use crate::position::testing::model_from;
    // The two ways a program puts a part far from the origin: the build item moves a mesh that
    // is about its own origin (a slicer), or the mesh stands where it is and the item does not
    // move it (Cura).
    let by_the_item = format!(
        r#"<item objectid="1" transform="1 0 0 0 1 0 0 0 1 {} {} {}"/>"#,
        SHIFT[0], SHIFT[1], SHIFT[2]
    );
    let mut kinds = Kinds::default();
    for (name, part) in every_kind() {
        let near = model_of_ascii(&part, [0.0; 3]);
        for (mesh, item) in [
            (mesh_xml_at(&part, [0.0; 3]), by_the_item.as_str()),
            (mesh_xml_at(&part, SHIFT), r#"<item objectid="1"/>"#),
        ] {
            let model = model_xml(
                "",
                "",
                &format!(r#"<object id="1" type="model">{mesh}</object>"#),
                item,
            );
            let parsed = parse(&package_with(&model, &[])).unwrap();
            assert!(
                parsed.mesh.offset.iter().all(|&c| c != 0.0),
                "{name}: far on every axis: {:?}",
                parsed.mesh.offset
            );
            let far = model_from(parsed.mesh, InputFormat::ThreeMf);
            kinds.add(&agree_after_the_shift(name, &near, &far, SHIFT));
        }
    }
    kinds.assert_all_there();
}

#[test]
fn a_mesh_that_stands_far_from_its_own_origin_is_centred_too() {
    use crate::position::testing::{PART_FACES, faces, model_from, part};
    // Cura and a few other writers keep the mesh where it stands on the plate and the item has
    // no translation.
    let model = model_xml(
        "",
        "",
        &format!(
            r#"<object id="1" type="model">{}</object>"#,
            mesh_xml_at(&part(), [600.0, -250.0, 15.0])
        ),
        r#"<item objectid="1"/>"#,
    );
    let parsed = parse(&package_with(&model, &[])).unwrap();
    assert_eq!(parsed.mesh.offset, [600.0, -250.0, 0.0]);
    assert_eq!(
        bounds(&parsed.mesh),
        ([580.0, -265.0, 10.0], [620.0, -235.0, 20.0])
    );
    assert_eq!(
        faces(&model_from(parsed.mesh, InputFormat::ThreeMf)),
        PART_FACES
    );
}

#[test]
fn an_object_near_its_origin_with_no_translation_is_read_exactly_as_it_was() {
    // Identity and a part about the origin: nothing is taken off, not even by a step of an `f32`.
    let parsed = parse(&cube_package("", "")).unwrap();
    assert_eq!(parsed.mesh.offset, [0.0; 3]);
    assert_eq!(parsed.mesh.vertices.len(), 8);
    assert!(
        parsed
            .mesh
            .vertices
            .iter()
            .flatten()
            .all(|&c| c == 0.0 || c == 1.0)
    );
}

#[test]
#[ignore = "reads the 3 MB Bambu Studio file of samples/real-world (155,622 triangles)"]
fn the_real_bambu_file_is_read_where_the_slicer_puts_it() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples/real-world/model-b.3mf");
    let parsed = read_file(&path).unwrap();
    assert_eq!(parsed.unit, Some(LengthUnit::Millimetre));
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    assert_eq!(parsed.mesh.triangle_count(), 155_622);
    let (low, high) = bounds(&parsed.mesh);
    // The mesh is centred on the origin (x from -43.735 to 43.737, y from -65.327 to 65.325, z
    // from -20.106 to 20.105) and the build moves it by (128, 128, 20.1057301), which stands it
    // on the plate: the box, as a slicer places it.
    let size = [high[0] - low[0], high[1] - low[1], high[2] - low[2]];
    assert!(near(size, [87.472_885, 130.651_57, 40.211_06]), "{size:?}");
    assert!(near(low, [84.264_57, 62.673_17, 0.0]), "{low:?}");
    assert!(near(high, [171.737_45, 193.324_74, 40.211_06]), "{high:?}");
}
