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
    let out = openstl(&["info", "model.obj"]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("`.obj`") && stderr.contains("STL"),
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
