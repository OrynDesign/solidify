// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Solids with cavities (voids), written and read back by the independent reader.
//!
//! The reader (`testkit`) is the judge of the orientation convention: OpenCASCADE reads a hollow
//! solid whichever way the shell of the cavity is written (it turns the shells of the voids
//! itself), so it cannot say that a file is wrong. The reader here takes the volume of a solid as
//! that of its outer shell minus those of its voids, each shell taken as written (a void is
//! written like a solid, with its normals pointing into the material, and the flag `.F.` turns it
//! round), and fails a void written any other way.

use super::testkit::{StepFile, verify};
use super::writer::{StepOptions, StepStats, write_brep, write_step};
use crate::solid::prepare;
use crate::testutil::{
    Tri, cube, database_model, model_of, or_why_it_stops, polygon, prism, solids,
};

fn options() -> StepOptions {
    StepOptions {
        created: Some(0),
        ..StepOptions::default()
    }
}

fn write(triangles: &[Tri], options: &StepOptions) -> (String, StepStats) {
    let solid = prepare(&model_of(triangles)).expect("a valid solid with cavities");
    let mut out = Vec::new();
    let stats = write_step(&solid, options, &mut out).unwrap();
    assert_eq!(stats.bytes, out.len() as u64);
    (String::from_utf8(out).expect("STEP files are ASCII"), stats)
}

/// A box from `low` to `high`, facing outwards, or inwards (a cavity).
fn cuboid(low: [f32; 3], high: [f32; 3], inside_out: bool) -> Vec<Tri> {
    let [x0, y0, z0] = low;
    let [x1, y1, z1] = high;
    let quads = [
        [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]],
        [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
        [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
    ];
    let mut triangles = Vec::new();
    for [a, b, c, d] in quads {
        triangles.push([a, b, c]);
        triangles.push([a, c, d]);
    }
    if inside_out {
        triangles.iter_mut().for_each(|t| t.swap(1, 2));
    }
    triangles
}

fn close(found: f64, exact: f64) {
    assert!(
        (found - exact).abs() <= 1e-9 * exact.abs().max(1.0),
        "{found} against {exact}"
    );
}

#[test]
fn a_block_with_a_cavity_is_one_solid_with_a_void() {
    let mut part = cube([0.0; 3], 10.0, false);
    part.extend(cube([3.0; 3], 4.0, true));
    let (text, stats) = write(&part, &options());
    let found = verify(&StepFile::parse(&text));
    assert_eq!((found.solids, found.voids, found.faces), (1, 1, 12));
    assert_eq!((stats.solids, stats.voids, stats.faces), (1, 1, 12));
    close(found.volume, 1000.0 - 64.0);
    assert_eq!(text.matches("BREP_WITH_VOIDS(").count(), 1);
    assert_eq!(text.matches("MANIFOLD_SOLID_BREP(").count(), 0);
    assert_eq!(text.matches("CLOSED_SHELL('',(").count(), 2);
    assert_eq!(text.matches("=ORIENTED_CLOSED_SHELL('',*,#").count(), 1);
    let oriented = text
        .lines()
        .find(|line| line.contains("ORIENTED_CLOSED_SHELL"))
        .expect("an oriented shell");
    assert!(
        oriented.ends_with(",.F.);"),
        "the void is turned with .F.: {oriented}"
    );
}

#[test]
fn a_cavity_in_a_cuboid_that_is_not_a_cube_and_not_centred() {
    let mut part = cuboid([0.0; 3], [40.0, 30.0, 20.0], false);
    part.extend(cuboid([10.0, 8.0, 6.0], [30.0, 22.0, 14.0], true));
    let (text, _) = write(&part, &options());
    let found = verify(&StepFile::parse(&text));
    assert_eq!((found.solids, found.voids), (1, 1));
    close(found.volume, 40.0 * 30.0 * 20.0 - 20.0 * 14.0 * 8.0);
}

#[test]
fn two_cavities_are_two_voids_of_one_solid() {
    let mut part = cuboid([0.0; 3], [60.0, 30.0, 20.0], false);
    part.extend(cuboid([8.0, 8.0, 6.0], [22.0, 22.0, 14.0], true));
    part.extend(cuboid([36.0, 8.0, 6.0], [50.0, 22.0, 14.0], true));
    let (text, stats) = write(&part, &options());
    let found = verify(&StepFile::parse(&text));
    assert_eq!((found.solids, found.voids, stats.voids), (1, 2, 2));
    close(found.volume, 36000.0 - 2.0 * 1568.0);
    assert_eq!(text.matches("BREP_WITH_VOIDS(").count(), 1);
}

#[test]
fn a_ball_in_the_cavity_is_a_solid_of_its_own() {
    let mut part = cube([0.0; 3], 20.0, false);
    part.extend(cube([5.0; 3], 10.0, true));
    part.extend(cube([8.0; 3], 4.0, false));
    let (text, stats) = write(&part, &options());
    let found = verify(&StepFile::parse(&text));
    assert_eq!((found.solids, found.voids), (2, 1));
    assert_eq!((stats.solids, stats.voids), (2, 1));
    close(found.volume, 8000.0 - 1000.0 + 64.0);
    assert_eq!(text.matches("BREP_WITH_VOIDS(").count(), 1);
    assert_eq!(text.matches("MANIFOLD_SOLID_BREP(").count(), 1);
}

#[test]
fn a_very_thin_cavity_is_kept() {
    // A slit of 0.05: it holds 1.8 of the 1000.
    let mut part = cube([0.0; 3], 10.0, false);
    part.extend(cuboid([2.0, 2.0, 4.975], [8.0, 8.0, 5.025], true));
    let (text, _) = write(&part, &options());
    let found = verify(&StepFile::parse(&text));
    assert_eq!((found.solids, found.voids), (1, 1));
    close(found.volume, 1000.0 - 36.0 * 0.05);
}

#[test]
fn nested_four_deep_alternates_solid_and_void() {
    // wall, cavity, ball in the cavity, cavity in the ball
    let mut part = cube([0.0; 3], 40.0, false);
    part.extend(cube([5.0; 3], 30.0, true));
    part.extend(cube([10.0; 3], 20.0, false));
    part.extend(cube([15.0; 3], 10.0, true));
    let (text, _) = write(&part, &options());
    let found = verify(&StepFile::parse(&text));
    assert_eq!((found.solids, found.voids), (2, 2));
    close(found.volume, (64_000.0 - 27_000.0) + (8_000.0 - 1_000.0));
    assert_eq!(text.matches("BREP_WITH_VOIDS(").count(), 2);
}

#[test]
fn a_round_cavity_is_a_cylinder_that_the_material_sees_as_a_hole() {
    // A block with a drum of 32 sides inside it, facing into it: the drum is found as a cylinder
    // and two flat faces, written like a boss and turned by the flag.
    let mut part = cube([0.0; 3], 10.0, false);
    let drum = prism(&polygon(32, 3.0, [5.0, 5.0], 0.0), 3.0, 7.0);
    part.extend(drum.iter().map(|t| [t[0], t[2], t[1]]));
    let (text, stats) = write(&part, &options());
    let found = verify(&StepFile::parse(&text));
    assert_eq!((found.solids, found.voids), (1, 1));
    assert_eq!((found.faces, found.cylinders), (9, 1));
    assert_eq!(stats.cylindrical_faces, 1);
    close(found.volume, 1000.0 - std::f64::consts::PI * 9.0 * 4.0);
}

#[test]
fn a_hollow_part_is_the_same_whatever_the_faces_are() {
    // One face per triangle: the cavity is 12 triangles, the wall 12.
    let mut part = cube([0.0; 3], 10.0, false);
    part.extend(cube([3.0; 3], 4.0, true));
    let triangles = StepOptions {
        merge_planes: false,
        cylinders: false,
        align: false,
        ..options()
    };
    let (text, _) = write(&part, &triangles);
    let found = verify(&StepFile::parse(&text));
    assert_eq!((found.solids, found.voids, found.faces), (1, 1, 24));
    close(found.volume, 936.0);
}

#[test]
fn a_hollow_part_is_written_the_same_way_every_time() {
    let mut part = cube([0.0; 3], 20.0, false);
    part.extend(cube([5.0; 3], 10.0, true));
    part.extend(cube([8.0; 3], 4.0, false));
    let (first, _) = write(&part, &options());
    let (second, _) = write(&part, &options());
    assert_eq!(first, second);
}

// What the reader must refuse. OpenCASCADE reads all of these as the same hollow block (it
// turns the shells of the voids by itself), so this is the only judge of the convention.

#[test]
#[should_panic(expected = "must be oriented FALSE")]
fn a_void_with_the_flag_true_fails_the_reader() {
    let mut part = cube([0.0; 3], 10.0, false);
    part.extend(cube([3.0; 3], 4.0, true));
    let (text, _) = write(&part, &options());
    let wrong: String = text
        .lines()
        .map(|line| {
            if line.contains("ORIENTED_CLOSED_SHELL") {
                line.replace(",.F.);", ",.T.);")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert_ne!(wrong, text);
    verify(&StepFile::parse(&wrong));
}

#[test]
#[should_panic(expected = "written like a solid")]
fn a_void_whose_shell_faces_into_the_cavity_fails_the_reader() {
    // The cavity left facing the way the file has it, as the material sees it: the shell that
    // STEP wants for a void is the other one.
    let mut part = cube([0.0; 3], 10.0, false);
    part.extend(cube([3.0; 3], 4.0, true));
    let solid = prepare(&model_of(&part)).unwrap();
    let brep = solid.brep_with(true, true, true, false).unwrap();
    let mut out = Vec::new();
    write_brep(&brep, &options(), &mut out).unwrap();
    verify(&StepFile::parse(&String::from_utf8(out).unwrap()));
}

#[test]
#[should_panic(expected = "not smaller than its outer shell")]
fn a_void_bigger_than_its_solid_fails_the_reader() {
    // The two roles swapped: the cavity as the outer shell and the wall as its void.
    let mut part = cube([0.0; 3], 10.0, false);
    part.extend(cube([3.0; 3], 4.0, true));
    let solid = prepare(&model_of(&part)).unwrap();
    let mut brep = solid.brep(true, true, true).unwrap();
    brep.roles = vec![
        crate::nesting::Role::Void { of: 1 },
        crate::nesting::Role::Solid,
    ];
    let mut out = Vec::new();
    write_brep(&brep, &options(), &mut out).unwrap();
    verify(&StepFile::parse(&String::from_utf8(out).unwrap()));
}

#[test]
fn a_cavity_written_as_a_solid_adds_its_volume_instead_of_taking_it_out() {
    // What the exporter did with such a piece before cavities were supported, as numbers the
    // reader can tell from the right ones: 1000 + 64, not 1000 - 64.
    let mut part = cube([0.0; 3], 10.0, false);
    part.extend(cube([3.0; 3], 4.0, true));
    let solid = prepare(&model_of(&part)).unwrap();
    let mut brep = solid.brep(true, true, true).unwrap();
    brep.roles = vec![crate::nesting::Role::Solid; 2];
    let mut out = Vec::new();
    write_brep(&brep, &options(), &mut out).unwrap();
    let found = verify(&StepFile::parse(&String::from_utf8(out).unwrap()));
    assert_eq!((found.solids, found.voids), (2, 0));
    close(found.volume, 1064.0);
}

// The models of the database (`SOLIDIFY_MODELS`) converted and read back by the independent reader. They are big
// for a unit test, so they are ignored by default: `SOLIDIFY_MODELS=FOLDER cargo test -p solidify-core --release --
// --ignored real_`. Without the folder they say `skipped` and pass.

/// The most that the volume of the file may differ from the mesh's, as a share of it: a true surface is rounder than
/// its facets by (the turn of a facet in radians)^2 / 6 of its radius at most, 1.1% for facets of 15 degrees; a mesh
/// whose facets turn by more is too coarse for the volume to say anything about the conversion.
const SAGITTA: f64 = 1.2e-2;

/// Converts the model at `path`, reads the STEP back, and checks the solids and the voids against what the writer says
/// and what `prepare` found. The independent reader stops at a face it cannot read yet (a cylinder whose arcs lie on
/// three circles, a torus that ends in chords): then it gives why it stopped (an error). Otherwise it gives how far the
/// volume of the file is from the signed volume of the mesh, as a share of it (the true surfaces are rounder than the
/// facets, so within `SAGITTA` for a mesh that is fine enough; not asserted, a model of the database may be coarser).
fn real_file(path: &std::path::Path) -> Result<f64, String> {
    let name = path.display();
    let model = database_model(path);
    let solid = prepare(&model).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut out = Vec::new();
    let stats = write_step(&solid, &options(), &mut out).unwrap();
    assert_eq!(
        (stats.solids, stats.voids),
        (solid.solids(), solid.voids()),
        "{name}"
    );
    let text = String::from_utf8(out).expect("STEP files are ASCII");
    // No leeway: the uncertainty the file declares covers the end vertices of circles and curves too.
    let found = or_why_it_stops(|| verify(&StepFile::parse(&text)))?;
    assert_eq!(
        (found.solids, found.voids),
        (stats.solids, stats.voids),
        "{name}"
    );
    let mesh = model.report.signed_volume;
    Ok((found.volume - mesh).abs() / mesh.abs())
}

/// Every model of the database written and read back by the independent reader: the solids and the voids of the file
/// are the ones `prepare` found, and one line says, for each model, why the reader stops or how far the volume is from
/// the mesh's. The reader stopping and the volume beyond `SAGITTA` are not assertions (the reader does not read every
/// face the writer makes yet, and a coarse mesh has a volume that says little of the file): the lines and the totals
/// are what is looked at.
#[test]
#[ignore = "reads the models of the database and checks their STEP"]
fn real_models_are_written_with_their_solids_and_voids_and_read_back_by_the_reader() {
    let files = solids();
    let (mut read, mut near) = (0, 0);
    for path in &files {
        match real_file(path) {
            Ok(off) => {
                read += 1;
                near += usize::from(off <= SAGITTA);
                println!(
                    "{}: read back whole, the volume is {off:.2e} off the mesh's",
                    path.display()
                );
            }
            Err(why) => println!("{}: the reader stops: {why}", path.display()),
        }
    }
    println!(
        "{read} of {} models read back whole, {near} of them with the volume within {SAGITTA} of the mesh's",
        files.len()
    );
}
