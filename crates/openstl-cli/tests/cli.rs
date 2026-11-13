//! End-to-end tests: run the real `openstl` executable.

use std::path::PathBuf;
use std::process::{Command, Output};

/// Writes a binary STL with the first `count` triangles of a unit tetrahedron
/// (4 make the closed solid, volume 1/6) and returns its path. Each test uses its
/// own file name, so tests can run in parallel.
fn write_tetrahedron_parts(name: &str, count: usize) -> PathBuf {
    let (o, x, y, z) = (
        [0f32, 0., 0.],
        [1f32, 0., 0.],
        [0f32, 1., 0.],
        [0f32, 0., 1.],
    );
    // Counter-clockwise seen from outside.
    let all = [[o, y, x], [o, z, y], [o, x, z], [x, y, z]];
    let triangles = &all[..count];

    let mut bytes = vec![0u8; 80];
    bytes.extend_from_slice(&(triangles.len() as u32).to_le_bytes());
    for triangle in triangles {
        bytes.extend_from_slice(&[0u8; 12]);
        for coordinate in triangle.iter().flatten() {
            bytes.extend_from_slice(&coordinate.to_le_bytes());
        }
        bytes.extend_from_slice(&[0u8; 2]);
    }
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn write_tetrahedron(name: &str) -> PathBuf {
    write_tetrahedron_parts(name, 4)
}

/// Writes a binary STL of the unit cube: twelve triangles, two to a flat face.
fn write_cube(name: &str) -> PathBuf {
    // Corners of the six faces, counter-clockwise seen from outside.
    let faces: [[[f32; 3]; 4]; 6] = [
        [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]],
        [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]],
        [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]],
        [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]],
        [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]],
        [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]],
    ];
    let mut bytes = vec![0u8; 80];
    bytes.extend_from_slice(&12u32.to_le_bytes());
    for q in faces {
        for triangle in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            bytes.extend_from_slice(&[0u8; 12]);
            for coordinate in triangle.iter().flatten() {
                bytes.extend_from_slice(&coordinate.to_le_bytes());
            }
            bytes.extend_from_slice(&[0u8; 2]);
        }
    }
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Writes a binary STL of a round pin: radius 5, height 12, `sides` flat facets, the
/// caps fanned from their centres.
fn write_pin(name: &str, sides: usize) -> PathBuf {
    let ring = |z: f32| -> Vec<[f32; 3]> {
        (0..sides)
            .map(|k| {
                let angle = std::f64::consts::TAU * k as f64 / sides as f64;
                [(5.0 * angle.cos()) as f32, (5.0 * angle.sin()) as f32, z]
            })
            .collect()
    };
    let (bottom, top) = (ring(0.0), ring(12.0));
    let mut triangles = Vec::new();
    for k in 0..sides {
        let j = (k + 1) % sides;
        triangles.push([[0., 0., 12.], top[k], top[j]]);
        triangles.push([[0., 0., 0.], bottom[j], bottom[k]]);
        triangles.push([bottom[k], bottom[j], top[j]]);
        triangles.push([bottom[k], top[j], top[k]]);
    }
    let mut bytes = vec![0u8; 80];
    bytes.extend_from_slice(&(triangles.len() as u32).to_le_bytes());
    for triangle in &triangles {
        bytes.extend_from_slice(&[0u8; 12]);
        for coordinate in triangle.iter().flatten() {
            bytes.extend_from_slice(&coordinate.to_le_bytes());
        }
        bytes.extend_from_slice(&[0u8; 2]);
    }
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Writes a binary STL of a solid of revolution about the z axis: `profile` lists
/// points (distance from the axis, height) counter-clockwise, `sides` flat facets go
/// round it, a segment that ends on the axis becomes a fan of triangles.
fn write_revolved(name: &str, profile: &[(f64, f64)], sides: usize) -> PathBuf {
    let point = |p: (f64, f64), i: usize| -> [f32; 3] {
        let angle = std::f64::consts::TAU * i as f64 / sides as f64;
        [
            (p.0 * angle.cos()) as f32,
            (p.0 * angle.sin()) as f32,
            p.1 as f32,
        ]
    };
    let mut triangles: Vec<[[f32; 3]; 3]> = Vec::new();
    for k in 0..profile.len() {
        let (p, q) = (profile[k], profile[(k + 1) % profile.len()]);
        if p.0 == 0.0 && q.0 == 0.0 {
            continue;
        }
        for i in 0..sides {
            let j = (i + 1) % sides;
            let (a, b, c, d) = (point(p, i), point(p, j), point(q, j), point(q, i));
            if p.0 == 0.0 {
                triangles.push([a, c, d]);
            } else if q.0 == 0.0 {
                triangles.push([a, b, c]);
            } else {
                triangles.push([a, b, c]);
                triangles.push([a, c, d]);
            }
        }
    }
    let mut bytes = vec![0u8; 80];
    bytes.extend_from_slice(&(triangles.len() as u32).to_le_bytes());
    for triangle in &triangles {
        bytes.extend_from_slice(&[0u8; 12]);
        for coordinate in triangle.iter().flatten() {
            bytes.extend_from_slice(&coordinate.to_le_bytes());
        }
        bytes.extend_from_slice(&[0u8; 2]);
    }
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn openstl(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_openstl"))
        .args(args)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn info_reports_a_valid_solid() {
    let file = write_tetrahedron("info.stl");
    let out = openstl(&["info", file.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(stdout.contains("Triangles     : 4"), "{stdout}");
    assert!(stdout.contains("Volume        : 0.166667"), "{stdout}");
    assert!(stdout.contains("Watertight    : yes"), "{stdout}");
    assert!(stdout.contains("Verdict: valid closed solid"), "{stdout}");
}

#[test]
fn info_on_a_missing_file_fails_with_a_message() {
    let out = openstl(&["info", "does-not-exist.stl"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).starts_with("error: does-not-exist.stl"));
}

#[test]
fn info_on_an_unsupported_extension_names_the_supported_ones() {
    let out = openstl(&["info", "model.dxf"]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("`.dxf`") && stderr.contains("STL, 3MF, OBJ, PLY"),
        "{stderr}"
    );
}

#[test]
fn help_and_version_succeed() {
    let help = openstl(&["--help"]);
    assert!(help.status.success());
    assert!(text(&help.stdout).contains("USAGE:"));
    let version = openstl(&["--version"]);
    assert_eq!(
        text(&version.stdout).trim(),
        concat!("openstl ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn wrong_usage_exits_with_code_two() {
    let out = openstl(&["--bogus"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("--help"));
}

/// Removes the output of a previous run so the tests can be repeated.
fn fresh(path: &std::path::Path) -> PathBuf {
    let _ = std::fs::remove_file(path);
    path.to_path_buf()
}

#[test]
fn convert_writes_a_step_solid_next_to_the_input() {
    let file = write_tetrahedron("convert.stl");
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("4 triangles, closed solid"));
    assert!(text(&out.stdout).contains("Wrote "));
    let content = std::fs::read_to_string(&step).unwrap();
    assert!(content.starts_with("ISO-10303-21;"));
    assert!(content.contains("MANIFOLD_SOLID_BREP("));
    assert!(content.ends_with("END-ISO-10303-21;\n"));
}

#[test]
fn the_deviation_from_the_vertices_is_reported_in_the_chosen_unit() {
    let file = write_tetrahedron("deviation.stl");
    fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap(), "--unit", "cm"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    let line = stdout
        .lines()
        .find(|l| l.starts_with("Deviation: "))
        .unwrap_or_else(|| panic!("no deviation line in {stdout}"));
    assert!(
        line.contains(" cm at most, ") && line.contains(" cm on average"),
        "{line}"
    );
}

#[test]
fn a_bare_file_argument_behaves_like_convert() {
    let file = write_tetrahedron("bare.stl");
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&[file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(step.exists());
}

#[test]
fn the_unit_is_written_into_the_file_and_announced() {
    let file = write_tetrahedron("unit.stl");
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap(), "--unit", "in"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).contains("Units: inches"),
        "{}",
        text(&out.stdout)
    );
    assert!(
        std::fs::read_to_string(&step)
            .unwrap()
            .contains("CONVERSION_BASED_UNIT('INCH'")
    );
}

#[test]
fn the_default_unit_is_millimetres_and_is_announced() {
    let file = write_tetrahedron("default_unit.stl");
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap()]);
    assert!(text(&out.stdout).contains("Units: millimetres"));
    assert!(
        std::fs::read_to_string(&step)
            .unwrap()
            .contains("SI_UNIT(.MILLI.,.METRE.)")
    );
}

#[test]
fn a_wrong_unit_is_a_usage_error() {
    let out = openstl(&["convert", "model.stl", "--unit", "furlong"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("mm, cm, m, in"));
}

#[test]
fn an_existing_output_is_kept_unless_overwrite_is_given() {
    let file = write_tetrahedron("exists.stl");
    let step = fresh(&file.with_extension("step"));
    assert!(
        openstl(&["convert", file.to_str().unwrap()])
            .status
            .success()
    );
    let first = std::fs::read(&step).unwrap();

    let second = openstl(&["convert", file.to_str().unwrap()]);
    assert_eq!(second.status.code(), Some(1));
    assert!(
        text(&second.stderr).contains("already exists"),
        "{}",
        text(&second.stderr)
    );
    assert!(text(&second.stderr).contains("--overwrite"));
    assert_eq!(
        std::fs::read(&step).unwrap(),
        first,
        "the existing file must be untouched"
    );

    let third = openstl(&["convert", file.to_str().unwrap(), "--overwrite"]);
    assert!(third.status.success(), "{}", text(&third.stderr));
}

#[test]
fn an_explicit_output_path_is_used() {
    let file = write_tetrahedron("explicit.stl");
    let target = fresh(&PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("chosen-name.step"));
    let out = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "-o",
        target.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(target.exists());
}

#[test]
fn a_model_with_holes_is_refused_when_repair_is_off_and_writes_nothing() {
    let file = write_tetrahedron_parts("open.stl", 3);
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap(), "--no-repair"]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(stderr.contains("cannot be exported as a solid"), "{stderr}");
    assert!(stderr.contains("holes"), "{stderr}");
    assert!(!step.exists(), "no output must be created");
}

#[test]
fn a_model_with_a_hole_is_repaired_by_default_and_says_so() {
    let file = write_tetrahedron_parts("open_repaired.stl", 3);
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("repair: 1 holes closed with 1 triangles"),
        "{}",
        text(&out.stderr)
    );
    assert!(step.exists());
}

#[test]
fn info_says_whether_the_model_can_be_exported_and_what_the_repair_would_do() {
    let good = write_tetrahedron("export_ok.stl");
    assert!(
        text(&openstl(&["info", good.to_str().unwrap()]).stdout).contains("STEP export: possible.")
    );
    let open = write_tetrahedron_parts("export_blocked.stl", 3);
    let stdout = text(&openstl(&["info", open.to_str().unwrap()]).stdout);
    assert!(
        stdout.contains("STEP export: not possible as it is:"),
        "{stdout}"
    );
    assert!(stdout.contains("repair: 1 holes closed"), "{stdout}");
    assert!(
        stdout.contains("Afterwards the STEP export is possible."),
        "{stdout}"
    );
}

#[test]
fn flat_triangles_become_one_face_unless_triangles_is_asked_for() {
    let file = write_cube("cube.stl");
    fresh(&file.with_extension("step"));
    let merged = openstl(&["convert", file.to_str().unwrap()]);
    assert!(merged.status.success(), "{}", text(&merged.stderr));
    assert!(
        text(&merged.stdout).contains("1 solid(s), 6 faces (6 planar), 12 edges, 8 vertices"),
        "{}",
        text(&merged.stdout)
    );
    let faceted = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "--overwrite",
        "--triangles",
    ]);
    assert!(faceted.status.success(), "{}", text(&faceted.stderr));
    assert!(
        text(&faceted.stdout).contains("1 solid(s), 12 faces, 18 edges, 8 vertices"),
        "{}",
        text(&faceted.stdout)
    );
}

#[test]
fn a_round_pin_becomes_one_cylindrical_face_unless_planar_is_asked_for() {
    let file = write_pin("pin.stl", 48);
    let output = file.with_extension("step");
    fresh(&output);
    let analytic = openstl(&["convert", file.to_str().unwrap()]);
    assert!(analytic.status.success(), "{}", text(&analytic.stderr));
    assert!(
        text(&analytic.stdout)
            .contains("1 solid(s), 3 faces (2 planar, 1 cylindrical), 3 edges, 2 vertices"),
        "{}",
        text(&analytic.stdout)
    );
    let step = std::fs::read_to_string(&output).unwrap();
    assert!(step.contains("CYLINDRICAL_SURFACE('',#"), "{step}");
    assert!(step.contains("CIRCLE('',#"), "{step}");

    let planar = openstl(&["convert", file.to_str().unwrap(), "--overwrite", "--planar"]);
    assert!(planar.status.success(), "{}", text(&planar.stderr));
    assert!(
        text(&planar.stdout).contains("50 faces (50 planar)"),
        "{}",
        text(&planar.stdout)
    );
    let step = std::fs::read_to_string(&output).unwrap();
    assert!(!step.contains("CYLINDRICAL_SURFACE"), "{step}");

    // `--shapes` recognises the cylinder too, and only leaves it unaligned.
    let shapes = openstl(&["convert", file.to_str().unwrap(), "--overwrite", "--shapes"]);
    assert!(shapes.status.success(), "{}", text(&shapes.stderr));
    assert!(
        text(&shapes.stdout).contains("3 faces (2 planar, 1 cylindrical)"),
        "{}",
        text(&shapes.stdout)
    );
}

#[test]
fn a_chamfered_pin_has_a_cone_and_a_cylinder_unless_planar_is_asked_for() {
    // A pin of radius 5 and height 12 with a 45 degree chamfer on its rim.
    let file = write_revolved(
        "chamfer.stl",
        &[(0., 0.), (5., 0.), (5., 11.), (4., 12.), (0., 12.)],
        48,
    );
    let output = file.with_extension("step");
    fresh(&output);
    let analytic = openstl(&["convert", file.to_str().unwrap()]);
    assert!(analytic.status.success(), "{}", text(&analytic.stderr));
    assert!(
        text(&analytic.stdout)
            .contains("4 faces (2 planar, 1 cylindrical, 1 conical), 5 edges, 3 vertices"),
        "{}",
        text(&analytic.stdout)
    );
    let step = std::fs::read_to_string(&output).unwrap();
    assert!(step.contains("CONICAL_SURFACE('',#"), "{step}");

    let planar = openstl(&["convert", file.to_str().unwrap(), "--overwrite", "--planar"]);
    assert!(planar.status.success(), "{}", text(&planar.stderr));
    assert!(
        !text(&planar.stdout).contains("conical"),
        "{}",
        text(&planar.stdout)
    );
    let step = std::fs::read_to_string(&output).unwrap();
    assert!(!step.contains("CONICAL_SURFACE"), "{step}");
}

#[test]
fn the_output_is_a_solid_the_size_of_the_model() {
    // The tetrahedron has 4 faces, 6 edges, 4 vertices.
    let file = write_tetrahedron("counts.stl");
    fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap()]);
    assert!(
        text(&out.stdout).contains("1 solid(s), 4 faces, 6 edges, 4 vertices"),
        "{}",
        text(&out.stdout)
    );
}

/// The CRC-32 of a ZIP entry (bit by bit: the test files are tiny).
fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                0xEDB8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A ZIP archive of stored (uncompressed) entries.
fn zip_stored(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut directory = Vec::new();
    for (name, contents) in entries {
        let offset = out.len() as u32;
        let crc = crc32(contents);
        let sizes = (contents.len() as u32).to_le_bytes();
        out.extend([0x50, 0x4b, 3, 4, 20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        out.extend(crc.to_le_bytes());
        out.extend(sizes);
        out.extend(sizes);
        out.extend((name.len() as u16).to_le_bytes());
        out.extend([0, 0]);
        out.extend(name.as_bytes());
        out.extend(*contents);
        directory.extend([0x50, 0x4b, 1, 2, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        directory.extend(crc.to_le_bytes());
        directory.extend(sizes);
        directory.extend(sizes);
        directory.extend((name.len() as u16).to_le_bytes());
        directory.extend([0u8; 12]);
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    out.extend(&directory);
    out.extend([0x50, 0x4b, 5, 6, 0, 0, 0, 0]);
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((directory.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// Writes a 3MF of `objects` unit cubes (edge 2, side by side) in the given unit, each
/// one placed by a build item, and returns its path.
fn write_3mf(name: &str, unit: &str, objects: usize) -> PathBuf {
    write_3mf_with_faces(name, unit, objects, 6)
}

/// [`write_3mf`] with only the first `kept` of the six faces: a cube that is open.
fn write_3mf_with_faces(name: &str, unit: &str, objects: usize, kept: usize) -> PathBuf {
    let faces: [[[u8; 3]; 4]; 6] = [
        [[0, 0, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0]],
        [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]],
        [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]],
        [[0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]],
        [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]],
        [[1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]],
    ];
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
    let index = |c: [u8; 3]| corners.iter().position(|&k| k == c).unwrap();
    let mut mesh = String::from("<mesh><vertices>");
    for [x, y, z] in corners {
        mesh += &format!(r#"<vertex x="{}" y="{}" z="{}"/>"#, x * 2, y * 2, z * 2);
    }
    mesh += "</vertices><triangles>";
    for q in &faces[..kept] {
        for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            mesh += &format!(
                r#"<triangle v1="{}" v2="{}" v3="{}"/>"#,
                index(t[0]),
                index(t[1]),
                index(t[2])
            );
        }
    }
    mesh += "</triangles></mesh>";
    let mut build = String::new();
    for k in 0..objects {
        build += &format!(
            r#"<item objectid="1" transform="1 0 0 0 1 0 0 0 1 {} 0 0"/>"#,
            k * 5
        );
    }
    let model = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="{unit}" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
<resources><object id="1" type="model">{mesh}</object></resources>
<build>{build}</build></model>"#
    );
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#;
    let bytes = zip_stored(&[
        ("[Content_Types].xml", b"<Types/>"),
        ("_rels/.rels", rels.as_bytes()),
        ("3D/3dmodel.model", model.as_bytes()),
    ]);
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_3mf_is_converted_in_the_unit_it_declares_and_says_so() {
    let file = write_3mf("declared.3mf", "inch", 1);
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("12 triangles, closed solid"), "{stdout}");
    assert!(
        stdout.contains("Units: inches (declared by the file; use --unit to change it)."),
        "{stdout}"
    );
    assert!(
        stdout.contains("(distance from the vertices of the 3MF to the result)"),
        "{stdout}"
    );
    let content = std::fs::read_to_string(&step).unwrap();
    assert!(
        content.contains("CONVERSION_BASED_UNIT('INCH'"),
        "{content}"
    );
    // The numbers are the file's, not scaled: the cube is 2 units wide.
    assert!(
        content.contains("CARTESIAN_POINT('',(2.,2.,2.))"),
        "{content}"
    );
}

#[test]
fn the_unit_option_overrides_the_declared_unit_and_the_tool_says_so() {
    let file = write_3mf("override.3mf", "inch", 1);
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap(), "--unit", "mm"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr)
            .contains("warning: --unit mm overrides the unit the file declares (inches)"),
        "{}",
        text(&out.stderr)
    );
    assert!(text(&out.stdout).contains("Units: millimetres (chosen with --unit)."));
    assert!(
        std::fs::read_to_string(&step)
            .unwrap()
            .contains("SI_UNIT(.MILLI.,.METRE.)")
    );
    // The same unit as the file's is no override.
    let again = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "--overwrite",
        "--unit",
        "in",
    ]);
    assert!(again.status.success(), "{}", text(&again.stderr));
    assert!(!text(&again.stderr).contains("overrides"));
}

#[test]
fn info_shows_the_unit_a_file_declares() {
    let file = write_3mf("info.3mf", "micron", 1);
    let out = openstl(&["info", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("(3MF)"), "{stdout}");
    assert!(
        stdout.contains("Unit          : micrometres (declared by the file)"),
        "{stdout}"
    );
    let stl = write_tetrahedron("info_unit.stl");
    let out = openstl(&["info", stl.to_str().unwrap()]);
    assert!(text(&out.stdout).contains("Unit          : not declared by the file"));
}

#[test]
fn a_3mf_with_several_objects_is_refused_and_writes_nothing() {
    let file = write_3mf("several.3mf", "millimeter", 3);
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("3MF file holds 3 objects")
            && stderr.contains("does not support several yet"),
        "{stderr}"
    );
    assert!(!step.exists());
}

#[test]
fn a_file_that_is_not_a_3mf_is_refused_with_the_format_in_the_message() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("broken.3mf");
    std::fs::write(&path, b"this is not a zip file").unwrap();
    let out = openstl(&["convert", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("invalid 3MF file"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn the_help_lists_the_input_formats_and_the_new_units() {
    let out = openstl(&["--help"]);
    let stdout = text(&out.stdout);
    assert!(stdout.contains("input : STL, 3MF, OBJ, PLY"), "{stdout}");
    assert!(stdout.contains("um, mm, cm, m, in, ft"), "{stdout}");
}

/// Writes an OBJ of a cube of edge 2 (eight vertices, six quads, written with the
/// normals and texture coordinates that CAD systems add) as `objects` objects, each
/// one a copy of the cube, and returns its path.
fn write_obj(name: &str, objects: usize) -> PathBuf {
    write_obj_with_faces(name, objects, 6)
}

/// [`write_obj`] with only the first `kept` of the six faces: a cube that is open.
fn write_obj_with_faces(name: &str, objects: usize, kept: usize) -> PathBuf {
    let mut text = String::from("# cube.obj\nmtllib cube.mtl\nvn 0 0 1\nvt 0 0\n");
    let faces = [
        [1, 4, 3, 2],
        [5, 6, 7, 8],
        [1, 2, 6, 5],
        [4, 8, 7, 3],
        [1, 5, 8, 4],
        [2, 3, 7, 6],
    ];
    for k in 0..objects {
        text += &format!("o cube{k}\n");
        for corner in 0..8u32 {
            let (x, y, z) = (corner & 1, (corner >> 1) & 1, corner >> 2);
            // The corners in the order of the faces above: 0,0,0 1,0,0 1,1,0 0,1,0 ...
            let (x, y) = if y == 1 { (1 - x, 1) } else { (x, 0) };
            text += &format!("v {} {} {}\n", 2 * x + 5 * k as u32, 2 * y, 2 * z);
        }
        for face in &faces[..kept] {
            text += "f";
            for corner in face {
                let at = corner + 8 * k;
                text += &format!(" {at}/1/1");
            }
            text += "\n";
        }
    }
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn an_obj_is_converted_and_the_tool_says_it_declares_no_unit() {
    let file = write_obj("cube.obj", 1);
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("12 triangles, closed solid"), "{stdout}");
    assert!(stdout.contains("6 faces (6 planar)"), "{stdout}");
    assert!(
        stdout.contains("Units: millimetres (the file declares no unit; use --unit to change it)."),
        "{stdout}"
    );
    assert!(
        stdout.contains("(distance from the vertices of the OBJ to the result)"),
        "{stdout}"
    );
    let content = std::fs::read_to_string(&step).unwrap();
    assert!(
        content.contains("CARTESIAN_POINT('',(2.,2.,2.))"),
        "{content}"
    );
    // The unit is the user's to give.
    let inches = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "--overwrite",
        "--unit",
        "in",
    ]);
    assert!(inches.status.success(), "{}", text(&inches.stderr));
    assert!(text(&inches.stdout).contains("Units: inches (chosen with --unit)."));
}

#[test]
fn info_describes_an_obj() {
    let file = write_obj("info.obj", 1);
    let out = openstl(&["info", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("(OBJ)"), "{stdout}");
    assert!(
        stdout.contains("Unit          : not declared by the file"),
        "{stdout}"
    );
    assert!(stdout.contains("Verdict: valid closed solid."), "{stdout}");
}

#[test]
fn an_obj_with_several_objects_is_refused_and_writes_nothing() {
    let file = write_obj("several.obj", 2);
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("OBJ file holds 2 objects")
            && stderr.contains("does not support several yet"),
        "{stderr}"
    );
    assert!(!step.exists());
}

#[test]
fn a_binary_file_called_obj_is_refused_with_the_format_in_the_message() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("compiled.obj");
    std::fs::write(&path, [0x64, 0x86, 3, 0, 0, 0, 0, 0]).unwrap();
    let out = openstl(&["convert", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("invalid OBJ file: this is binary data"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn a_3mf_that_is_not_closed_is_repaired_and_keeps_its_declared_unit() {
    let file = write_3mf_with_faces("repair_unit.3mf", "inch", 1, 5);
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("warning: repair: 1 holes closed with 2 triangles"),
        "{stderr}"
    );
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("10 triangles, 4 issue(s)") || stdout.contains("10 triangles"),
        "{stdout}"
    );
    // The unit of the file is still the unit of the result.
    assert!(
        stdout.contains("Units: inches (declared by the file; use --unit to change it)."),
        "{stdout}"
    );
    assert!(stdout.contains("6 faces (6 planar)"), "{stdout}");
    let content = std::fs::read_to_string(&step).unwrap();
    assert!(
        content.contains("CONVERSION_BASED_UNIT('INCH'"),
        "{content}"
    );
    assert!(
        content.contains("CARTESIAN_POINT('',(2.,2.,2.))"),
        "{content}"
    );
}

#[test]
fn an_obj_that_is_not_closed_is_repaired_and_the_notice_is_printed() {
    let file = write_obj_with_faces("repair_notice.obj", 1, 5);
    let step = fresh(&file.with_extension("step"));
    let out = openstl(&["convert", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("warning: repair: 1 holes closed with 2 triangles"),
        "{}",
        text(&out.stderr)
    );
    assert!(step.exists());
    // `info` says what `convert` would do, and `--no-repair` refuses the open model.
    let info = openstl(&["info", file.to_str().unwrap()]);
    let info = text(&info.stdout);
    assert!(
        info.contains("(OBJ)") && info.contains("Repair (done by `convert`"),
        "{info}"
    );
    let refused = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "--overwrite",
        "--no-repair",
    ]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(
        text(&refused.stderr).contains("cannot be exported as a solid"),
        "{}",
        text(&refused.stderr)
    );
}

/// Writes a PLY of the cube of edge 2 (eight vertices, the first `kept` of its six
/// faces as quads), as text or as little-endian binary with doubles for the
/// coordinates and the normals and a colour that are not wanted, and returns its path.
fn write_ply(name: &str, binary: bool, kept: usize) -> PathBuf {
    let corners: [[u8; 3]; 8] = [
        [0, 0, 0],
        [1, 0, 0],
        [1, 1, 0],
        [0, 1, 0],
        [0, 0, 1],
        [1, 0, 1],
        [1, 1, 1],
        [0, 1, 1],
    ];
    let quads: [[u8; 4]; 6] = [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [3, 7, 6, 2],
        [0, 4, 7, 3],
        [1, 2, 6, 5],
    ];
    let format = if binary {
        "binary_little_endian"
    } else {
        "ascii"
    };
    let mut bytes = format!(
        "ply\nformat {format} 1.0\ncomment a cube\nelement vertex 8\nproperty double x\nproperty double y\n\
         property double z\nproperty float nx\nproperty uchar red\nelement face {kept}\n\
         property list uchar int vertex_indices\nend_header\n"
    )
    .into_bytes();
    for corner in corners {
        let [x, y, z] = corner.map(|c| f64::from(c) * 2.0);
        if binary {
            for value in [x, y, z] {
                bytes.extend(value.to_le_bytes());
            }
            bytes.extend(0.5f32.to_le_bytes());
            bytes.push(200);
        } else {
            bytes.extend(format!("{x} {y} {z} 0.5 200\n").into_bytes());
        }
    }
    for quad in &quads[..kept] {
        if binary {
            bytes.push(4);
            for c in quad {
                bytes.extend(i32::from(*c).to_le_bytes());
            }
        } else {
            bytes.extend(
                format!("4 {} {} {} {}\n", quad[0], quad[1], quad[2], quad[3]).into_bytes(),
            );
        }
    }
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_ply_in_text_or_binary_is_converted_and_the_tool_says_it_declares_no_unit() {
    for (name, binary) in [("cube_text.ply", false), ("cube_binary.ply", true)] {
        let file = write_ply(name, binary, 6);
        let step = fresh(&file.with_extension("step"));
        let out = openstl(&["convert", file.to_str().unwrap()]);
        assert!(out.status.success(), "{name}: {}", text(&out.stderr));
        let stdout = text(&out.stdout);
        assert!(stdout.contains("12 triangles, closed solid"), "{stdout}");
        assert!(stdout.contains("6 faces (6 planar)"), "{stdout}");
        assert!(
            stdout.contains(
                "Units: millimetres (the file declares no unit; use --unit to change it)."
            ),
            "{stdout}"
        );
        assert!(
            stdout.contains("(distance from the vertices of the PLY to the result)"),
            "{stdout}"
        );
        let content = std::fs::read_to_string(&step).unwrap();
        assert!(
            content.contains("CARTESIAN_POINT('',(2.,2.,2.))"),
            "{content}"
        );
    }
}

#[test]
fn info_describes_a_ply_and_a_ply_that_is_not_closed_is_repaired() {
    let file = write_ply("repair_notice.ply", true, 5);
    let step = fresh(&file.with_extension("step"));
    let info = text(&openstl(&["info", file.to_str().unwrap()]).stdout);
    assert!(info.contains("(PLY)"), "{info}");
    assert!(
        info.contains("Unit          : not declared by the file"),
        "{info}"
    );
    assert!(info.contains("Repair (done by `convert`"), "{info}");
    let out = openstl(&["convert", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("warning: repair: 1 holes closed with 2 triangles"),
        "{}",
        text(&out.stderr)
    );
    assert!(step.exists());
}

#[test]
fn a_ply_that_is_a_point_cloud_or_damaged_is_refused_with_the_format_and_the_place() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cloud.ply");
    std::fs::write(
        &path,
        "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\n\
         property float z\nend_header\n0 0 0\n1 1 1\n",
    )
    .unwrap();
    let out = openstl(&["convert", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("invalid PLY file: the file has no faces: it is a point cloud"),
        "{}",
        text(&out.stderr)
    );
    let cut = write_ply("cut.ply", true, 6);
    let bytes = std::fs::read(&cut).unwrap();
    std::fs::write(&cut, &bytes[..bytes.len() - 7]).unwrap();
    let out = openstl(&["convert", cut.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("the file ends too soon, in face 5 (byte"),
        "{}",
        text(&out.stderr)
    );
}

// ----- the face report -----

/// The text of a report, which the tests read with plain string searches: the format has one
/// line per face, so a line is a face.
fn read_report(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn convert_can_write_a_json_report_of_the_faces_it_wrote() {
    let file = write_cube("report_cube.stl");
    let step = fresh(&file.with_extension("step"));
    let report = fresh(&file.with_extension("json"));
    let out = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("6 faces (6 planar)"), "{stdout}");
    assert!(
        stdout.contains(
            "(JSON, version 1): 6 recognised faces, every triangle belongs to a recognised face."
        ),
        "{stdout}"
    );
    assert!(step.exists());
    let json = read_report(&report);
    assert!(
        json.starts_with("{\n  \"format\": \"openstl-face-report\",\n  \"version\": 1,\n"),
        "{json}"
    );
    assert!(json.contains("\"file\": \"report_cube.stl\""), "{json}");
    assert!(json.contains("\"unit\": \"mm\""), "{json}");
    assert!(json.contains("\"mode\": \"aligned\""), "{json}");
    assert!(
        json.contains("\"plane\": {\"faces\": 6, \"triangles\": 12, \"area\": 6.0}"),
        "{json}"
    );
    // One line per face.
    let faces: Vec<&str> = json
        .lines()
        .filter(|l| l.contains("\"kind\": \"plane\", \"triangles\""))
        .collect();
    assert_eq!(faces.len(), 6, "{json}");
    assert!(
        faces
            .iter()
            .all(|l| l.contains("\"geometry\": {\"normal\": [")),
        "{json}"
    );
    assert!(json.contains("\"patches\": []"), "{json}");
    assert!(json.ends_with("}\n"));
}

#[test]
fn the_report_is_in_the_unit_that_was_chosen_and_follows_the_face_mode() {
    let file = write_cube("report_modes.stl");
    let report = fresh(&file.with_extension("json"));
    fresh(&file.with_extension("step"));
    let out = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
        "--unit",
        "in",
        "--triangles",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let json = read_report(&report);
    assert!(json.contains("\"unit\": \"in\""), "{json}");
    assert!(json.contains("\"mode\": \"triangles\""), "{json}");
    // Every triangle is a face of its own: one patch of the twelve, no recognised face.
    assert!(json.contains("\"faces\": [],"), "{json}");
    assert!(json.contains("\"patches\": 1,"), "{json}");
    assert!(
        text(&out.stdout)
            .contains("0 recognised faces, 12 triangles in 1 patches were not recognised."),
        "{}",
        text(&out.stdout)
    );
}

#[test]
fn a_csv_report_has_a_header_and_a_row_for_every_face() {
    let file = write_pin("report_pin.stl", 48);
    let report = fresh(&file.with_extension("csv"));
    fresh(&file.with_extension("step"));
    let out = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).contains("(CSV): 3 recognised faces"),
        "{}",
        text(&out.stdout)
    );
    let csv = read_report(&report);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 1 + 3, "{csv}");
    assert!(
        lines[0].starts_with("id,kind,triangles,area,min_x,"),
        "{csv}"
    );
    let width = lines[0].split(',').count();
    assert!(lines.iter().all(|l| l.split(',').count() == width), "{csv}");
    let cylinder: Vec<&str> = lines
        .iter()
        .find(|l| l.contains(",cylinder,"))
        .unwrap()
        .split(',')
        .collect();
    let radius = lines[0].split(',').position(|c| c == "radius").unwrap();
    let measured: f64 = cylinder[radius].parse().unwrap();
    assert!((measured - 5.0).abs() < 1e-4, "{csv}");
    let length = lines[0].split(',').position(|c| c == "length").unwrap();
    let measured: f64 = cylinder[length].parse().unwrap();
    assert!((measured - 12.0).abs() < 1e-4, "{csv}");
}

#[test]
fn info_writes_the_same_report_as_convert_without_converting() {
    let file = write_pin("report_info.stl", 48);
    let step = fresh(&file.with_extension("step"));
    let from_convert = fresh(&file.with_extension("convert.json"));
    let from_info = fresh(&file.with_extension("info.json"));
    let out = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "--report",
        from_convert.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    fresh(&step);
    let out = openstl(&[
        "info",
        file.to_str().unwrap(),
        "--report",
        from_info.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).contains("Verdict: valid closed solid."),
        "{}",
        text(&out.stdout)
    );
    assert!(
        text(&out.stdout).contains("Face report: "),
        "{}",
        text(&out.stdout)
    );
    assert!(!step.exists(), "info converts nothing");
    assert_eq!(read_report(&from_info), read_report(&from_convert));
}

#[test]
fn triangles_that_no_face_took_are_the_leftover_patches_of_the_report() {
    // The faces of a tetrahedron are single triangles: nothing to merge.
    let file = write_tetrahedron("report_tetra.stl");
    let report = fresh(&file.with_extension("json"));
    let out = openstl(&[
        "info",
        file.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout)
            .contains("0 recognised faces, 4 triangles in 1 patches were not recognised."),
        "{}",
        text(&out.stdout)
    );
    let json = read_report(&report);
    let patch = json
        .lines()
        .find(|l| l.contains("\"kind\": \"leftover\"") && l.contains("\"id\""))
        .unwrap();
    assert!(patch.contains("\"triangles\": 4"), "{json}");
    assert!(!patch.contains("geometry"), "{json}");
    assert!(
        json.contains("\"leftover\": {\"faces\": 4, \"triangles\": 4,"),
        "{json}"
    );
    assert!(
        json.contains("\"faces\": 4,\n    \"triangles\": 4,"),
        "{json}"
    );
}

#[test]
fn a_report_is_not_written_over_a_file_unless_overwrite_is_given() {
    let file = write_cube("report_exists.stl");
    let step = fresh(&file.with_extension("step"));
    let report = fresh(&file.with_extension("json"));
    std::fs::write(&report, "precious").unwrap();
    let out = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("already exists"),
        "{}",
        text(&out.stderr)
    );
    assert!(
        text(&out.stderr).contains("--overwrite"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(read_report(&report), "precious");
    assert!(
        !step.exists(),
        "nothing is converted when the report cannot be written"
    );
    let out = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
        "--overwrite",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(read_report(&report).contains("openstl-face-report"));
    assert!(step.exists());
}

#[test]
fn a_report_never_replaces_the_model_or_the_converted_file() {
    let file = write_cube("report_clash.stl");
    let step = fresh(&file.with_extension("step"));
    let before = std::fs::read(&file).unwrap();
    let out = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "--report",
        file.to_str().unwrap(),
        "--overwrite",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("would replace the model"),
        "{}",
        text(&out.stderr)
    );
    assert_eq!(std::fs::read(&file).unwrap(), before);
    let out = openstl(&[
        "convert",
        file.to_str().unwrap(),
        "-o",
        step.to_str().unwrap(),
        "--report",
        step.to_str().unwrap(),
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("would both be"),
        "{}",
        text(&out.stderr)
    );
    assert!(!step.exists());
    let out = openstl(&[
        "info",
        file.to_str().unwrap(),
        "--report",
        file.to_str().unwrap(),
        "--overwrite",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn a_model_that_cannot_be_a_solid_gets_no_report_and_says_why() {
    let file = write_tetrahedron_parts("report_open.stl", 3);
    let report = fresh(&file.with_extension("json"));
    let out = openstl(&[
        "info",
        file.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
        "--no-repair",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("cannot be exported as a solid"),
        "{}",
        text(&out.stderr)
    );
    assert!(!report.exists());
    // Repaired first, as `convert` does it, the model has a report.
    let out = openstl(&[
        "info",
        file.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        read_report(&report).contains("\"triangles\": 4,"),
        "{}",
        read_report(&report)
    );
}

#[test]
fn the_help_describes_the_report() {
    let help = text(&openstl(&["--help"]).stdout);
    assert!(help.contains("--report <FILE>"), "{help}");
    assert!(
        help.contains("FACE REPORT:") && help.contains("openstl-face-report"),
        "{help}"
    );
    // `info` does not accept the options of a conversion without a report.
    let out = openstl(&["info", "model.stl", "--unit", "in"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        text(&out.stderr).contains("--report"),
        "{}",
        text(&out.stderr)
    );
}
