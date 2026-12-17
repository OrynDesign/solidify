// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! End-to-end tests: run the real `solidify` executable.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::{Mutex, PoisonError};

/// The models database of the tests (`SOLIDIFY_MODELS`), the file that the tests of the core include too.
#[path = "../../solidify-core/tests/common/mod.rs"]
mod database;

/// A folder of its own for one test, new and empty at every call: the test finds nothing that an earlier run or
/// another test left, so the tests can run in parallel and be repeated in the same target folder. A `key` belongs to
/// one test, a second use of it is refused (two tests in one folder would erase each other's files).
/// shortcut: two runs of this program at the same time in one target folder still share the folders, give each its own.
fn own_dir(key: &str) -> PathBuf {
    static KEYS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
    let first = KEYS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(key.to_string());
    assert!(first, "two tests use the folder `{key}`");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("own")
        .join(key);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The path of the file `name` in a folder of its own: `cube.stl` and `cube.obj` do not share the `cube.step` that
/// `convert` writes next to them.
fn private(name: &str) -> PathBuf {
    own_dir(name).join(name)
}

/// Writes a binary STL with the first `count` triangles of a unit tetrahedron
/// (4 make the closed solid, volume 1/6) and returns its path. Each test uses its
/// own file name (see [`private`]).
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
    let path = private(name);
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
    let path = private(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Writes a binary STL of a closed plate, 20 by 15, whose top is the free-form surface
/// `z = 3 + 0.4 sin(x / 3) cos(y / 4)` (a grid of 24 by 18 cells, 864 triangles) over a flat bottom and
/// four straight walls: the top is no plane, cylinder, cone, torus or sphere.
fn write_bump_plate(name: &str) -> PathBuf {
    let (nx, ny) = (24usize, 18usize);
    let z = |x: f64, y: f64| 3.0 + 0.4 * (x / 3.0).sin() * (y / 4.0).cos();
    let p = |i: usize, j: usize, top: bool| -> [f32; 3] {
        let (x, y) = (i as f64 * 20.0 / nx as f64, j as f64 * 15.0 / ny as f64);
        [x as f32, y as f32, if top { z(x, y) as f32 } else { 0.0 }]
    };
    let mut triangles: Vec<[[f32; 3]; 3]> = Vec::new();
    for i in 0..nx {
        for j in 0..ny {
            triangles.push([p(i, j, true), p(i + 1, j, true), p(i + 1, j + 1, true)]);
            triangles.push([p(i, j, true), p(i + 1, j + 1, true), p(i, j + 1, true)]);
        }
    }
    let tops = triangles.len();
    for i in 0..nx {
        for j in 0..ny {
            triangles.push([p(i, j, false), p(i + 1, j, false), p(i + 1, j + 1, false)]);
            triangles.push([p(i, j, false), p(i + 1, j + 1, false), p(i, j + 1, false)]);
        }
    }
    for i in 0..nx {
        for y in [0, ny] {
            triangles.push([p(i, y, false), p(i + 1, y, false), p(i + 1, y, true)]);
            triangles.push([p(i, y, false), p(i + 1, y, true), p(i, y, true)]);
        }
    }
    for j in 0..ny {
        for x in [0, nx] {
            triangles.push([p(x, j, false), p(x, j + 1, false), p(x, j + 1, true)]);
            triangles.push([p(x, j, false), p(x, j + 1, true), p(x, j, true)]);
        }
    }
    // the bottom and the walls are flat: turn each so that it faces away from the middle of the plate
    let middle = [10f32, 7.5, 1.5];
    for t in &mut triangles[tops..] {
        let (a, b) = (
            std::array::from_fn::<f32, 3, _>(|k| t[1][k] - t[0][k]),
            std::array::from_fn::<f32, 3, _>(|k| t[2][k] - t[0][k]),
        );
        let n = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let c: [f32; 3] = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0 - middle[k]);
        if n[0] * c[0] + n[1] * c[1] + n[2] * c[2] < 0.0 {
            t.swap(1, 2);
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
    let path = private(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Writes a binary STL of a hollow cube: the cube of edge 10 and, inside it, a cube of edge 4
/// facing inwards (a cavity): 24 triangles, two shells, one solid with one void.
fn write_hollow_cube(name: &str) -> PathBuf {
    let faces: [[[f32; 3]; 4]; 6] = [
        [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]],
        [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]],
        [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]],
        [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]],
        [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]],
        [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]],
    ];
    let mut triangles: Vec<[[f32; 3]; 3]> = Vec::new();
    // The wall faces outwards; the cavity, from 3 to 7, faces into the empty space it encloses.
    for (corner, edge, inwards) in [(0.0_f32, 10.0_f32, false), (3.0, 4.0, true)] {
        for q in faces {
            let place = |p: [f32; 3]| p.map(|c| corner + c * edge);
            for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                let t = t.map(place);
                triangles.push(if inwards { [t[0], t[2], t[1]] } else { t });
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
    let path = private(name);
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
    let path = private(name);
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
    let path = private(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn solidify(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_solidify"))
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
    let out = solidify(&["info", file.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(stdout.contains("Triangles     : 4"), "{stdout}");
    assert!(stdout.contains("Volume        : 0.166667"), "{stdout}");
    assert!(stdout.contains("Watertight    : yes"), "{stdout}");
    assert!(stdout.contains("Verdict: valid closed solid"), "{stdout}");
}

#[test]
fn info_on_a_missing_file_fails_with_a_message() {
    let out = solidify(&["info", "does-not-exist.stl"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).starts_with("error: does-not-exist.stl"));
}

#[test]
fn info_on_an_unsupported_extension_names_the_supported_ones() {
    let out = solidify(&["info", "model.dxf"]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("`.dxf`") && stderr.contains("STL, 3MF, OBJ, PLY"),
        "{stderr}"
    );
}

#[test]
fn help_and_version_succeed() {
    let help = solidify(&["--help"]);
    assert!(help.status.success());
    assert!(text(&help.stdout).contains("USAGE:"));
    let version = solidify(&["--version"]);
    assert_eq!(
        text(&version.stdout).trim(),
        concat!("solidify ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn convert_and_info_show_the_help_too() {
    for args in [&["convert", "--help"][..], &["info", "-h"]] {
        let out = solidify(args);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{args:?}: {}",
            text(&out.stderr)
        );
        assert!(text(&out.stdout).contains("USAGE:"), "{args:?}");
    }
}

#[test]
fn wrong_usage_exits_with_code_two() {
    let out = solidify(&["--bogus"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("--help"));
}

/// Removes a file that an earlier step of the test wrote, so that a later step can write it again.
fn fresh(path: &std::path::Path) -> PathBuf {
    let _ = std::fs::remove_file(path);
    path.to_path_buf()
}

#[test]
fn convert_writes_a_step_solid_next_to_the_input() {
    let file = write_tetrahedron("convert.stl");
    let step = file.with_extension("step");
    let out = solidify(&["convert", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("4 triangles, closed solid"));
    assert!(text(&out.stdout).contains("Wrote "));
    let content = std::fs::read_to_string(&step).unwrap();
    assert!(content.starts_with("ISO-10303-21;"));
    assert!(content.contains("MANIFOLD_SOLID_BREP("));
    assert!(content.ends_with("END-ISO-10303-21;\n"));
}

#[test]
fn straight_edges_are_polylines_unless_no_compact_is_asked_for_and_it_is_the_same_solid() {
    let file = write_cube("compact.stl");
    let step = file.with_extension("step");
    let compact = solidify(&["convert", file.to_str().unwrap()]);
    assert!(compact.status.success(), "{}", text(&compact.stderr));
    let small = std::fs::read_to_string(&step).unwrap();
    // 12 edges as polylines, and a plane without a reference direction (`$`)
    assert_eq!(small.matches("POLYLINE(").count(), 12, "{small}");
    assert!(
        !small.contains("LINE('',#") && small.contains(",$)"),
        "{small}"
    );
    let usual = solidify(&[
        "convert",
        file.to_str().unwrap(),
        "--overwrite",
        "--no-compact",
    ]);
    assert!(usual.status.success(), "{}", text(&usual.stderr));
    let large = std::fs::read_to_string(&step).unwrap();
    assert!(
        large.contains("LINE('',#") && !large.contains("POLYLINE("),
        "{large}"
    );
    assert!(!large.contains(",$)"), "{large}");
    // the same solid: faces, edges and corners
    for out in [&compact, &usual] {
        assert!(
            text(&out.stdout).contains("1 solid(s), 6 faces (6 planar), 12 edges, 8 vertices"),
            "{}",
            text(&out.stdout)
        );
    }
    // `info` has no file to write the entities of
    let refused = solidify(&["info", file.to_str().unwrap(), "--no-compact"]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(text(&refused.stderr).contains("`--no-compact` is for `convert`"));
}

#[test]
fn nurbs_makes_the_free_top_of_a_plate_one_face_and_is_off_unless_asked_for() {
    let file = write_bump_plate("nurbs-plate.stl");
    let step = file.with_extension("step");
    let plain = solidify(&["convert", file.to_str().unwrap()]);
    assert!(plain.status.success(), "{}", text(&plain.stderr));
    let before = std::fs::read_to_string(&step).unwrap();
    assert!(!before.contains("B_SPLINE_SURFACE"), "off unless asked for");
    assert!(!text(&plain.stdout).contains("B-spline faces:"));
    let out = solidify(&[
        "convert",
        file.to_str().unwrap(),
        "--overwrite",
        "--nurbs=0.002",
    ]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{}{}", stdout, text(&out.stderr));
    let after = std::fs::read_to_string(&step).unwrap();
    assert_eq!(after.matches("=B_SPLINE_SURFACE_WITH_KNOTS(").count(), 1);
    // the top (864 triangles, most of them faces of their own) is one face with the walls and the bottom
    assert!(
        stdout.contains("1 solid(s), 6 faces (5 planar, 1 B-spline)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("B-spline faces: 1 patch(es) of 864 triangles"),
        "{stdout}"
    );
    // where a wall cuts the top the rim is a B-spline curve of the file, and the line says how many
    assert!(
        stdout.contains("with 2 edge(s) on curves where a flat face cuts the surface"),
        "{stdout}"
    );
    assert_eq!(after.matches("=B_SPLINE_CURVE_WITH_KNOTS(").count(), 2);
    assert!(
        after.len() * 10 < before.len(),
        "{} against {}",
        after.len(),
        before.len()
    );
    // the deviation line is that of the vertices, within the distance asked for
    let line = stdout
        .lines()
        .find(|l| l.starts_with("Deviation: "))
        .unwrap();
    assert!(
        line.contains("e-4 mm at most") || line.contains("0.001"),
        "{line}"
    );
    // the same file twice
    let again = solidify(&[
        "convert",
        file.to_str().unwrap(),
        "-o",
        step.with_extension("again.step").to_str().unwrap(),
        "--overwrite",
        "--nurbs=0.002",
    ]);
    assert!(again.status.success(), "{}", text(&again.stderr));
    let strip = |text: &str| {
        text.lines().skip(5).collect::<Vec<_>>().join(
            "
",
        )
    };
    let second = std::fs::read_to_string(step.with_extension("again.step")).unwrap();
    assert_eq!(strip(&after), strip(&second));
    let _ = std::fs::remove_file(step.with_extension("again.step"));
}

#[test]
fn nurbs_is_for_one_model_and_for_convert_only() {
    let file = write_cube("nurbs-usage.stl");
    let path = file.to_str().unwrap();
    for args in [
        vec!["convert", path, "--nurbs", "--report", "x.json"],
        vec!["convert", path, "--nurbs", "-r"],
        vec!["convert", path, "--nurbs", "--out-dir", "x"],
        vec!["convert", path, "--nurbs=0"],
        vec!["info", path, "--nurbs"],
    ] {
        let out = solidify(&args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            text(&out.stderr)
        );
        assert!(
            text(&out.stderr).contains("--nurbs"),
            "{args:?}: {}",
            text(&out.stderr)
        );
    }
}

#[test]
fn the_deviation_from_the_vertices_is_reported_in_the_chosen_unit() {
    let file = write_tetrahedron("deviation.stl");
    let out = solidify(&["convert", file.to_str().unwrap(), "--unit", "cm"]);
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
    let step = file.with_extension("step");
    let out = solidify(&[file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(step.exists());
}

#[test]
fn the_unit_is_written_into_the_file_and_announced() {
    let file = write_tetrahedron("unit.stl");
    let step = file.with_extension("step");
    let out = solidify(&["convert", file.to_str().unwrap(), "--unit", "in"]);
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
    let step = file.with_extension("step");
    let out = solidify(&["convert", file.to_str().unwrap()]);
    assert!(text(&out.stdout).contains("Units: millimetres"));
    assert!(
        std::fs::read_to_string(&step)
            .unwrap()
            .contains("SI_UNIT(.MILLI.,.METRE.)")
    );
}

#[test]
fn a_wrong_unit_is_a_usage_error() {
    let out = solidify(&["convert", "model.stl", "--unit", "furlong"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("mm, cm, m, in"));
}

#[test]
fn an_existing_output_is_kept_unless_overwrite_is_given() {
    let file = write_tetrahedron("exists.stl");
    let step = file.with_extension("step");
    assert!(
        solidify(&["convert", file.to_str().unwrap()])
            .status
            .success()
    );
    let first = std::fs::read(&step).unwrap();

    let second = solidify(&["convert", file.to_str().unwrap()]);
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

    let third = solidify(&["convert", file.to_str().unwrap(), "--overwrite"]);
    assert!(third.status.success(), "{}", text(&third.stderr));
}

#[test]
fn an_explicit_output_path_is_used() {
    let file = write_tetrahedron("explicit.stl");
    let target = private("chosen-name.step");
    let out = solidify(&[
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
    let step = file.with_extension("step");
    let out = solidify(&["convert", file.to_str().unwrap(), "--no-repair"]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(stderr.contains("cannot be exported as a solid"), "{stderr}");
    assert!(stderr.contains("holes"), "{stderr}");
    assert!(!step.exists(), "no output must be created");
}

#[test]
fn a_model_with_a_hole_is_repaired_by_default_and_says_so() {
    let file = write_tetrahedron_parts("open_repaired.stl", 3);
    let step = file.with_extension("step");
    let out = solidify(&["convert", file.to_str().unwrap()]);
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
        text(&solidify(&["info", good.to_str().unwrap()]).stdout)
            .contains("STEP export: possible.")
    );
    let open = write_tetrahedron_parts("export_blocked.stl", 3);
    let stdout = text(&solidify(&["info", open.to_str().unwrap()]).stdout);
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
fn flat_triangles_become_one_face() {
    let file = write_cube("cube.stl");
    let merged = solidify(&["convert", file.to_str().unwrap()]);
    assert!(merged.status.success(), "{}", text(&merged.stderr));
    assert!(
        text(&merged.stdout).contains("1 solid(s), 6 faces (6 planar), 12 edges, 8 vertices"),
        "{}",
        text(&merged.stdout)
    );
}

#[test]
fn a_round_pin_becomes_one_cylindrical_face() {
    let file = write_pin("pin.stl", 48);
    let output = file.with_extension("step");
    let analytic = solidify(&["convert", file.to_str().unwrap()]);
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
}

#[test]
fn a_chamfered_pin_has_a_cone_and_a_cylinder() {
    // A pin of radius 5 and height 12 with a 45 degree chamfer on its rim.
    let file = write_revolved(
        "chamfer.stl",
        &[(0., 0.), (5., 0.), (5., 11.), (4., 12.), (0., 12.)],
        48,
    );
    let output = file.with_extension("step");
    let analytic = solidify(&["convert", file.to_str().unwrap()]);
    assert!(analytic.status.success(), "{}", text(&analytic.stderr));
    assert!(
        text(&analytic.stdout)
            .contains("4 faces (2 planar, 1 cylindrical, 1 conical), 5 edges, 3 vertices"),
        "{}",
        text(&analytic.stdout)
    );
    let step = std::fs::read_to_string(&output).unwrap();
    assert!(step.contains("CONICAL_SURFACE('',#"), "{step}");
}

#[test]
fn the_output_is_a_solid_the_size_of_the_model() {
    // The tetrahedron has 4 faces, 6 edges, 4 vertices.
    let file = write_tetrahedron("counts.stl");
    let out = solidify(&["convert", file.to_str().unwrap()]);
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
    let path = private(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_3mf_is_converted_in_the_unit_it_declares_and_says_so() {
    let file = write_3mf("declared.3mf", "inch", 1);
    let step = file.with_extension("step");
    let out = solidify(&["convert", file.to_str().unwrap()]);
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
    let step = file.with_extension("step");
    let out = solidify(&["convert", file.to_str().unwrap(), "--unit", "mm"]);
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
    let again = solidify(&[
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
    let out = solidify(&["info", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("(3MF)"), "{stdout}");
    assert!(
        stdout.contains("Unit          : micrometres (declared by the file)"),
        "{stdout}"
    );
    let stl = write_tetrahedron("info_unit.stl");
    let out = solidify(&["info", stl.to_str().unwrap()]);
    assert!(text(&out.stdout).contains("Unit          : not declared by the file"));
}

#[test]
fn the_objects_of_a_3mf_are_written_together_as_the_solids_of_one_file() {
    let file = write_3mf("several.3mf", "millimeter", 3);
    let step = file.with_extension("step");
    let out = solidify(&["convert", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("3 objects, 36 triangles, closed solids"),
        "{stdout}"
    );
    assert!(
        stdout.contains("3 solid(s), 18 faces (18 planar)"),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "Objects: 3 objects written together as 3 solid(s) in one file; \
             `--objects separate` writes one file for each."
        ),
        "{stdout}"
    );
    // A solid for each placed copy, named after the file and its number, each at its place.
    let content = std::fs::read_to_string(&step).unwrap();
    for name in ["several-1", "several-2", "several-3"] {
        assert!(
            content.contains(&format!("MANIFOLD_SOLID_BREP('{name}',")),
            "{name}"
        );
    }
    assert!(
        content.contains("CARTESIAN_POINT('',(12.,2.,2.))"),
        "{content}"
    );
    assert!(content.contains("PRODUCT('several',"), "{content}");
}

#[test]
fn the_objects_of_a_file_can_be_written_as_a_file_each_next_to_one_another() {
    let file = write_3mf("separate.3mf", "millimeter", 3);
    let folder = file.parent().unwrap().join("out");
    let out = solidify(&[
        "convert",
        file.to_str().unwrap(),
        "--objects",
        "separate",
        "--out-dir",
        folder.to_str().unwrap(),
    ]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    for k in 1..=3 {
        let step = folder.join(format!("separate-{k}.step"));
        let content = std::fs::read_to_string(&step).unwrap();
        assert_eq!(content.matches("MANIFOLD_SOLID_BREP(").count(), 1, "{k}");
        assert!(
            content.contains(&format!("MANIFOLD_SOLID_BREP('separate-{k}',")),
            "{k}"
        );
    }
    assert!(!folder.join("separate.step").exists());
    // A row for each object, under the column that names it.
    let header = stdout.lines().find(|l| l.starts_with("File ")).unwrap();
    assert!(header.contains("Object"), "{stdout}");
    let rows = stdout.lines().filter(|l| l.contains(" converted ")).count();
    assert_eq!(rows, 3, "{stdout}");
    assert!(
        stdout.contains(
            "separate.3mf: 3 objects written as separate files (--objects together writes one file)"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains("Batch: 1 file (3 results): 1 converted."),
        "{stdout}"
    );
}

#[test]
fn a_single_file_name_does_not_go_with_the_objects_written_as_a_file_each() {
    let file = write_3mf("name-clash.3mf", "millimeter", 2);
    let out = solidify(&[
        "convert",
        file.to_str().unwrap(),
        "--objects",
        "separate",
        "-o",
        "one.step",
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        text(&out.stderr).contains("`-o` names a single file"),
        "{}",
        text(&out.stderr)
    );
    // Nor does one report.
    let report = solidify(&[
        "convert",
        file.to_str().unwrap(),
        "--objects",
        "separate",
        "--report",
        "r.json",
    ]);
    assert_eq!(report.status.code(), Some(2));
    assert!(
        text(&report.stderr).contains("`--report` names a single file"),
        "{}",
        text(&report.stderr)
    );
    // Nor a face report of a file that holds several objects written together.
    let together = solidify(&["convert", file.to_str().unwrap(), "--report", "r.json"]);
    assert_eq!(together.status.code(), Some(2));
    assert!(
        text(&together.stderr).contains("holds 2 objects"),
        "{}",
        text(&together.stderr)
    );
    for bad in [["--objects", "both"].as_slice(), ["--objects"].as_slice()] {
        let out = solidify(&[&["convert", file.to_str().unwrap()][..], bad].concat());
        assert_eq!(out.status.code(), Some(2), "{bad:?}");
    }
}

#[test]
fn info_lists_the_objects_of_a_file_and_what_is_possible_for_each() {
    let file = write_3mf("info-objects.3mf", "millimeter", 2);
    let out = solidify(&["info", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("Object        : 1 of 2, (no name)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Object        : 2 of 2, (no name)"),
        "{stdout}"
    );
    assert_eq!(
        stdout.matches("STEP export: possible.").count(),
        2,
        "{stdout}"
    );
}

#[test]
fn a_file_that_is_not_a_3mf_is_refused_with_the_format_in_the_message() {
    let path = private("broken.3mf");
    std::fs::write(&path, b"this is not a zip file").unwrap();
    let out = solidify(&["convert", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("invalid 3MF file"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn the_help_lists_the_input_formats_and_the_new_units() {
    let out = solidify(&["--help"]);
    let stdout = text(&out.stdout);
    assert!(stdout.contains("input : STL, 3MF, OBJ, PLY"), "{stdout}");
    assert!(stdout.contains("um, mm, cm, m, in, ft"), "{stdout}");
    // Every kind of face that the file can hold is named, not only the first two.
    let outputs = stdout.split("output: STEP").nth(1).unwrap();
    for kind in [
        "cylinders",
        "cones",
        "tori",
        "spheres",
        "free-form",
        "B-spline",
    ] {
        assert!(outputs.contains(kind), "{kind}: {outputs}");
    }
    assert!(outputs.contains("only what no surface explains stays triangles"));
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
    let path = private(name);
    std::fs::write(&path, text).unwrap();
    path
}

/// Writes an OBJ with a free-form surface, which is not read: a model that is refused.
fn write_obj_surface(name: &str) -> PathBuf {
    let path = private(name);
    std::fs::write(
        &path,
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\nsurf 0 1 0 1 1 2 3 4\n",
    )
    .unwrap();
    path
}

#[test]
fn an_obj_is_converted_and_the_tool_says_it_declares_no_unit() {
    let file = write_obj("cube.obj", 1);
    let step = file.with_extension("step");
    let out = solidify(&["convert", file.to_str().unwrap()]);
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
    let inches = solidify(&[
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
    let out = solidify(&["info", file.to_str().unwrap()]);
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
fn an_obj_with_several_objects_is_written_with_a_solid_named_after_each() {
    let file = write_obj("several.obj", 2);
    let step = file.with_extension("step");
    let out = solidify(&["convert", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let content = std::fs::read_to_string(&step).unwrap();
    for name in ["cube0", "cube1"] {
        assert!(
            content.contains(&format!("MANIFOLD_SOLID_BREP('{name}',")),
            "{name}"
        );
    }
}

#[test]
fn an_ascii_stl_with_several_solids_is_written_with_a_solid_named_after_each() {
    // Two unit cubes that touch, a `solid` each: as one mesh they would share a face and be no solid.
    let faces: [[[f32; 3]; 4]; 6] = [
        [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]],
        [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]],
        [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]],
        [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]],
        [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]],
        [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]],
    ];
    let mut stl = String::new();
    for (name, x) in [("left", 0.0), ("right", 1.0)] {
        stl += &format!("solid {name}\n");
        for q in faces {
            for [a, b, c] in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                stl += "facet normal 0 0 0\nouter loop\n";
                for [px, py, pz] in [a, b, c] {
                    stl += &format!("vertex {} {py} {pz}\n", px + x);
                }
                stl += "endloop\nendfacet\n";
            }
        }
        stl += &format!("endsolid {name}\n");
    }
    let file = private("solids.stl");
    std::fs::write(&file, stl).unwrap();
    let out = solidify(&["convert", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("Read ") && stdout.contains("2 objects"),
        "{stdout}"
    );
    let content = std::fs::read_to_string(file.with_extension("step")).unwrap();
    for name in ["left", "right"] {
        assert!(
            content.contains(&format!("MANIFOLD_SOLID_BREP('{name}',")),
            "{name}"
        );
    }
}

#[test]
fn a_binary_file_called_obj_is_refused_with_the_format_in_the_message() {
    let path = private("compiled.obj");
    std::fs::write(&path, [0x64, 0x86, 3, 0, 0, 0, 0, 0]).unwrap();
    let out = solidify(&["convert", path.to_str().unwrap()]);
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
    let step = file.with_extension("step");
    let out = solidify(&["convert", file.to_str().unwrap()]);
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
    let step = file.with_extension("step");
    let out = solidify(&["convert", file.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("warning: repair: 1 holes closed with 2 triangles"),
        "{}",
        text(&out.stderr)
    );
    assert!(step.exists());
    // `info` says what `convert` would do, and `--no-repair` refuses the open model.
    let info = solidify(&["info", file.to_str().unwrap()]);
    let info = text(&info.stdout);
    assert!(
        info.contains("(OBJ)") && info.contains("Repair (done by `convert`"),
        "{info}"
    );
    let refused = solidify(&[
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
    let path = private(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_ply_in_text_or_binary_is_converted_and_the_tool_says_it_declares_no_unit() {
    for (name, binary) in [("cube_text.ply", false), ("cube_binary.ply", true)] {
        let file = write_ply(name, binary, 6);
        let step = file.with_extension("step");
        let out = solidify(&["convert", file.to_str().unwrap()]);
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
    let step = file.with_extension("step");
    let info = text(&solidify(&["info", file.to_str().unwrap()]).stdout);
    assert!(info.contains("(PLY)"), "{info}");
    assert!(
        info.contains("Unit          : not declared by the file"),
        "{info}"
    );
    assert!(info.contains("Repair (done by `convert`"), "{info}");
    let out = solidify(&["convert", file.to_str().unwrap()]);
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
    let path = private("cloud.ply");
    std::fs::write(
        &path,
        "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\n\
         property float z\nend_header\n0 0 0\n1 1 1\n",
    )
    .unwrap();
    let out = solidify(&["convert", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("invalid PLY file: the file has no faces: it is a point cloud"),
        "{}",
        text(&out.stderr)
    );
    let cut = write_ply("cut.ply", true, 6);
    let bytes = std::fs::read(&cut).unwrap();
    std::fs::write(&cut, &bytes[..bytes.len() - 7]).unwrap();
    let out = solidify(&["convert", cut.to_str().unwrap()]);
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
    let step = file.with_extension("step");
    let report = file.with_extension("json");
    let out = solidify(&[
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
        json.starts_with("{\n  \"format\": \"solidify-face-report\",\n  \"version\": 1,\n"),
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
fn the_report_is_in_the_unit_that_was_chosen() {
    let file = write_cube("report_unit.stl");
    let report = file.with_extension("json");
    let out = solidify(&[
        "convert",
        file.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
        "--unit",
        "in",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let json = read_report(&report);
    assert!(json.contains("\"unit\": \"in\""), "{json}");
    assert!(json.contains("\"mode\": \"aligned\""), "{json}");
}

#[test]
fn a_csv_report_has_a_header_and_a_row_for_every_face() {
    let file = write_pin("report_pin.stl", 48);
    let report = file.with_extension("csv");
    let out = solidify(&[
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
    let step = file.with_extension("step");
    let from_convert = file.with_extension("convert.json");
    let from_info = file.with_extension("info.json");
    let out = solidify(&[
        "convert",
        file.to_str().unwrap(),
        "--report",
        from_convert.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    fresh(&step);
    let out = solidify(&[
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
    let report = file.with_extension("json");
    let out = solidify(&[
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
    let step = file.with_extension("step");
    let report = file.with_extension("json");
    std::fs::write(&report, "precious").unwrap();
    let out = solidify(&[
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
    let out = solidify(&[
        "convert",
        file.to_str().unwrap(),
        "--report",
        report.to_str().unwrap(),
        "--overwrite",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(read_report(&report).contains("solidify-face-report"));
    assert!(step.exists());
}

#[test]
fn a_report_never_replaces_the_model_or_the_converted_file() {
    let file = write_cube("report_clash.stl");
    let step = file.with_extension("step");
    let before = std::fs::read(&file).unwrap();
    let out = solidify(&[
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
    let out = solidify(&[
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
    let out = solidify(&[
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
    let report = file.with_extension("json");
    let out = solidify(&[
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
    let out = solidify(&[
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
    let help = text(&solidify(&["--help"]).stdout);
    assert!(help.contains("--report <FILE>"), "{help}");
    assert!(
        help.contains("FACE REPORT:") && help.contains("solidify-face-report"),
        "{help}"
    );
    // `info` does not accept the options of a conversion without a report.
    let out = solidify(&["info", "model.stl", "--unit", "in"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        text(&out.stderr).contains("--report"),
        "{}",
        text(&out.stderr)
    );
}

// --- Batch conversion --------------------------------------------------------------------

/// A fresh, empty folder for one test of the batch mode.
fn batch_dir(name: &str) -> PathBuf {
    own_dir(&format!("batch-{name}"))
}

/// Copies the file `source` into `dir` as `relative` (folders are made).
fn put(dir: &std::path::Path, relative: &str, source: &std::path::Path) -> PathBuf {
    let path = dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::copy(source, &path).unwrap();
    path
}

fn s(path: &std::path::Path) -> &str {
    path.to_str().unwrap()
}

/// The text with `/` in the place of the separators of the paths: the program prints the separator of
/// the system (`rep\a.report.json` on Windows, and `rep\\a.report.json` inside a JSON file).
fn slashes(text: &str) -> String {
    text.replace("\\\\", "/").replace('\\', "/")
}

/// The row of the table (or the line) that mentions `name`, whole.
fn row<'a>(stdout: &'a str, name: &str) -> &'a str {
    stdout
        .lines()
        .rfind(|line| line.contains(name) && !line.starts_with('['))
        .unwrap_or_else(|| panic!("no row for {name} in\n{stdout}"))
}

/// The fields of the CSV summary for the file whose name ends with `name`, by column.
fn csv_row(csv: &str, name: &str) -> std::collections::HashMap<String, String> {
    let mut lines = csv.lines();
    let header: Vec<&str> = lines.next().unwrap().split(',').collect();
    let line = lines
        .find(|l| l.split(',').next().unwrap().ends_with(name))
        .unwrap_or_else(|| panic!("no row for {name} in\n{csv}"));
    let fields: Vec<&str> = line.split(',').collect();
    header
        .iter()
        .zip(fields)
        .map(|(h, f)| (h.to_string(), f.to_string()))
        .collect()
}

#[test]
fn several_files_of_every_format_are_converted_and_listed_in_a_table() {
    let dir = batch_dir("every-format");
    let files = [
        put(&dir, "a.stl", &write_cube("batch-every-a.stl")),
        put(
            &dir,
            "b.3mf",
            &write_3mf("batch-every-b.3mf", "millimeter", 1),
        ),
        put(&dir, "c.obj", &write_obj("batch-every-c.obj", 1)),
        put(&dir, "d.ply", &write_ply("batch-every-d.ply", true, 6)),
    ];
    let args: Vec<&str> = ["convert"]
        .into_iter()
        .chain(files.iter().map(|f| s(f)))
        .collect();
    let out = solidify(&args);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    for (name, step) in [
        ("a", "a.step"),
        ("b", "b.step"),
        ("c", "c.step"),
        ("d", "d.step"),
    ] {
        assert!(dir.join(step).is_file(), "{step} is missing\n{stdout}");
        let line = row(&stdout, &format!("{name}."));
        assert!(line.contains("converted"), "{line}");
    }
    assert!(stdout.contains("Result") && stdout.contains("Loose") && stdout.contains("Deviation"));
    assert!(stdout.contains("Batch: 4 files: 4 converted."), "{stdout}");
    // One line per model while it ran, then the table.
    assert!(stdout.contains("[4/4]"), "{stdout}");
}

#[test]
fn a_folder_gives_its_models_and_the_subfolders_only_with_recursive() {
    let dir = batch_dir("folder");
    put(&dir, "a.stl", &write_cube("batch-folder-a.stl"));
    put(&dir, "b.obj", &write_obj("batch-folder-b.obj", 1));
    put(&dir, "notes.txt", &write_cube("batch-folder-notes.txt"));
    put(&dir, "sub/c.stl", &write_cube("batch-folder-c.stl"));
    put(
        &dir,
        "sub/deeper/d.ply",
        &write_ply("batch-folder-d.ply", false, 6),
    );

    let out = solidify(&["convert", s(&dir)]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(dir.join("a.step").is_file() && dir.join("b.step").is_file());
    assert!(!dir.join("sub/c.step").exists(), "subfolders are for -r");
    assert!(text(&out.stdout).contains("Batch: 2 files: 2 converted."));

    let out = solidify(&["convert", s(&dir), "-r", "--overwrite"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(dir.join("sub/c.step").is_file());
    assert!(dir.join("sub/deeper/d.step").is_file());
    assert!(!dir.join("notes.step").exists());
    assert!(text(&out.stdout).contains("Batch: 4 files: 4 converted."));
}

#[test]
fn the_shorthand_takes_folders_and_several_files_too() {
    let dir = batch_dir("shorthand");
    let a = put(&dir, "a.stl", &write_cube("batch-short-a.stl"));
    let b = put(&dir, "b.stl", &write_cube("batch-short-b.stl"));
    let out = solidify(&[s(&a), s(&b)]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(dir.join("a.step").is_file() && dir.join("b.step").is_file());
    let dir2 = batch_dir("shorthand-folder");
    put(&dir2, "x.stl", &write_cube("batch-short-x.stl"));
    let out = solidify(&[s(&dir2)]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(dir2.join("x.step").is_file());
}

#[test]
fn only_filters_what_a_folder_gives_but_not_a_file_named_on_its_own() {
    let dir = batch_dir("only");
    put(&dir, "a.stl", &write_cube("batch-only-a.stl"));
    put(&dir, "b.obj", &write_obj("batch-only-b.obj", 1));
    put(
        &dir,
        "c.3mf",
        &write_3mf("batch-only-c.3mf", "millimeter", 1),
    );
    let out = solidify(&["convert", s(&dir), "--only", "OBJ,3mf"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!dir.join("a.step").exists());
    assert!(dir.join("b.step").is_file() && dir.join("c.step").is_file());

    let out = solidify(&[
        "convert",
        s(&dir),
        s(&dir.join("a.stl")),
        "--only",
        "ply",
        "-q",
    ]);
    assert_eq!(out.status.code(), Some(1), "an empty folder is not success");
    let stdout = text(&out.stdout);
    assert!(row(&stdout, "a.stl").contains("converted"), "{stdout}");
    assert!(stdout.contains("no model in the folder"), "{stdout}");
    assert!(dir.join("a.step").is_file());
}

#[test]
fn patterns_are_expanded_by_the_program_not_only_by_the_shell() {
    let dir = batch_dir("glob");
    put(&dir, "one.stl", &write_cube("batch-glob-one.stl"));
    put(&dir, "TWO.STL", &write_cube("batch-glob-two.stl"));
    put(&dir, "x/three.stl", &write_cube("batch-glob-three.stl"));
    put(&dir, "x/four.obj", &write_obj("batch-glob-four.obj", 1));
    let pattern = |tail: &str| format!("{}/{tail}", s(&dir));
    // Quoted: no shell is in between, as with cmd.exe.
    let out = solidify(&["convert", &pattern("*.stl")]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(dir.join("one.step").is_file() && dir.join("TWO.step").is_file());
    assert!(!dir.join("x/three.step").exists());

    let out = solidify(&[
        "convert",
        &pattern("**/*.stl"),
        &pattern("x/*.obj"),
        "--overwrite",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(dir.join("x/three.step").is_file() && dir.join("x/four.step").is_file());

    let out = solidify(&["convert", &pattern("*.ply")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stdout).contains("no model matches the pattern"));
}

#[test]
fn the_results_go_to_the_output_folder_with_the_subfolders_copied() {
    let dir = batch_dir("outdir");
    let models = dir.join("models");
    let out_dir = dir.join("out");
    put(&models, "a.stl", &write_cube("batch-outdir-a.stl"));
    put(&models, "sub/a.stl", &write_cube("batch-outdir-a2.stl"));
    put(
        &models,
        "sub/deeper/b.ply",
        &write_ply("batch-outdir-b.ply", true, 6),
    );
    let out = solidify(&["convert", s(&models), "-r", "--out-dir", s(&out_dir)]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(out_dir.join("a.step").is_file());
    assert!(out_dir.join("sub/a.step").is_file());
    assert!(out_dir.join("sub/deeper/b.step").is_file());
    assert!(
        !models.join("a.step").exists(),
        "nothing next to the models"
    );

    // Single files go flat into the folder.
    let flat = dir.join("flat");
    let out = solidify(&[
        "convert",
        s(&models.join("a.stl")),
        s(&models.join("sub/deeper/b.ply")),
        "--out-dir",
        s(&flat),
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(flat.join("a.step").is_file() && flat.join("b.step").is_file());
}

#[test]
fn two_models_of_one_name_get_two_names_and_nothing_is_overwritten() {
    let dir = batch_dir("same-stem");
    put(&dir, "part.stl", &write_cube("batch-stem-part.stl"));
    put(
        &dir,
        "part.3mf",
        &write_3mf("batch-stem-part.3mf", "millimeter", 1),
    );
    put(&dir, "part.obj", &write_obj("batch-stem-part.obj", 1));
    put(&dir, "other.stl", &write_cube("batch-stem-other.stl"));
    let out = solidify(&["convert", s(&dir)]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    for name in [
        "part-stl.step",
        "part-3mf.step",
        "part-obj.step",
        "other.step",
    ] {
        assert!(dir.join(name).is_file(), "{name} is missing\n{stdout}");
    }
    assert!(!dir.join("part.step").exists());
    // The progress line says where each result went.
    assert!(stdout.contains("part-3mf.step"), "{stdout}");
}

#[test]
fn a_failure_never_stops_the_batch_and_the_exit_code_says_so() {
    let dir = batch_dir("failures");
    put(&dir, "1-good.stl", &write_cube("batch-fail-good.stl"));
    put(
        &dir,
        "2-open.stl",
        &write_tetrahedron_parts("batch-fail-open.stl", 3),
    );
    put(
        &dir,
        "3-surface.obj",
        &write_obj_surface("batch-fail-surface.obj"),
    );
    std::fs::write(dir.join("4-junk.stl"), b"this is not a mesh").unwrap();
    put(&dir, "5-good.obj", &write_obj("batch-fail-good.obj", 1));
    let missing = dir.join("6-missing.stl");
    let out = solidify(&["convert", s(&dir), s(&missing), "--no-repair"]);
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert!(dir.join("1-good.step").is_file() && dir.join("5-good.step").is_file());
    for name in [
        "2-open.step",
        "3-surface.step",
        "4-junk.step",
        "6-missing.step",
    ] {
        assert!(!dir.join(name).exists(), "{name} must not exist");
    }
    assert!(row(&stdout, "1-good.stl").contains("converted"));
    assert!(row(&stdout, "2-open.stl").contains("refused"));
    assert!(row(&stdout, "2-open.stl").contains("boundary edges"));
    assert!(row(&stdout, "3-surface.obj").contains("refused"));
    assert!(row(&stdout, "3-surface.obj").contains("free-form surface"));
    assert!(row(&stdout, "4-junk.stl").contains("failed"));
    assert!(row(&stdout, "6-missing.stl").contains("failed"));
    assert!(row(&stdout, "6-missing.stl").contains("no such file"));
    assert!(row(&stdout, "5-good.obj").contains("converted"));
    assert!(
        stdout.contains("Batch: 6 files: 2 converted, 2 refused, 2 failed."),
        "{stdout}"
    );
}

#[test]
fn every_model_is_repaired_on_its_own_and_the_notices_come_after_the_table() {
    let dir = batch_dir("repair");
    put(
        &dir,
        "a-open.stl",
        &write_tetrahedron_parts("batch-repair-open.stl", 3),
    );
    put(
        &dir,
        "b-open.3mf",
        &write_3mf_with_faces("batch-repair-open.3mf", "inch", 1, 5),
    );
    put(
        &dir,
        "c-open.obj",
        &write_obj_with_faces("batch-repair-open.obj", 1, 5),
    );
    put(
        &dir,
        "d-open.ply",
        &write_ply("batch-repair-open.ply", false, 5),
    );
    put(&dir, "e-closed.stl", &write_cube("batch-repair-closed.stl"));
    let out = solidify(&["convert", s(&dir), "--summary", s(&dir.join("sum.csv"))]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    let (table, notices) = stdout
        .split_once("\nNotices:\n")
        .expect("a notices section");
    assert!(table.contains("Result") && !table.contains("repair:"));
    for name in ["a-open.stl", "b-open.3mf", "c-open.obj", "d-open.ply"] {
        assert!(
            notices.contains(&format!("{name}: repair: 1 holes closed")),
            "{name}\n{notices}"
        );
    }
    assert!(!notices.contains("e-closed"), "{notices}");
    // The declared unit of one file is that file's unit, whatever the others are.
    let csv = std::fs::read_to_string(dir.join("sum.csv")).unwrap();
    assert_eq!(csv_row(&csv, "b-open.3mf")["unit"], "in");
    assert_eq!(csv_row(&csv, "b-open.3mf")["unit_source"], "declared");
    assert_eq!(csv_row(&csv, "a-open.stl")["unit_source"], "default");

    // And with --no-repair they are all refused, the closed one is not.
    let out = solidify(&["convert", s(&dir), "--no-repair", "--overwrite", "-q"]);
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stdout.contains("Batch: 5 files: 1 converted, 4 refused."),
        "{stdout}"
    );
}

#[test]
fn results_that_exist_are_left_alone_and_reported_until_overwrite_is_given() {
    let dir = batch_dir("exists");
    let a = put(&dir, "a.stl", &write_cube("batch-exists-a.stl"));
    put(&dir, "b.stl", &write_cube("batch-exists-b.stl"));
    std::fs::write(dir.join("a.step"), b"precious").unwrap();
    let out = solidify(&["convert", s(&dir), "-q"]);
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert_eq!(std::fs::read(dir.join("a.step")).unwrap(), b"precious");
    assert!(dir.join("b.step").is_file());
    assert!(row(&stdout, "a.stl").contains("exists"));
    assert!(row(&stdout, "a.stl").contains("--overwrite"));
    assert!(stdout.contains("Batch: 2 files: 1 converted, 1 skipped (result exists)."));

    let out = solidify(&["convert", s(&dir), "--overwrite", "-q"]);
    assert!(out.status.success(), "{}", text(&out.stdout));
    assert_ne!(std::fs::read(dir.join("a.step")).unwrap(), b"precious");
    // The shorthand with one file is the single mode: a clear error, as before.
    let out = solidify(&["convert", s(&a)]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("already exists"));
}

#[test]
fn each_file_keeps_the_unit_it_declares_and_the_others_get_the_one_asked_for() {
    let dir = batch_dir("units");
    put(
        &dir,
        "inches.3mf",
        &write_3mf("batch-units-in.3mf", "inch", 1),
    );
    put(&dir, "plain.stl", &write_cube("batch-units-plain.stl"));
    put(&dir, "plain.obj", &write_obj("batch-units-plain.obj", 1));
    let summary = dir.join("units.json");
    let out = solidify(&["convert", s(&dir), "--unit", "cm", "--summary", s(&summary)]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    // The row of the table (the notice of a model, under the table, names it too).
    let table_row = |name: &str| {
        stdout
            .lines()
            .find(|line| {
                !line.starts_with('[') && line.contains(name) && line.contains("converted")
            })
            .unwrap_or_else(|| panic!("no row for {name} in\n{stdout}"))
    };
    assert!(table_row("inches.3mf").contains(" in "), "{stdout}");
    assert!(table_row("plain.stl").contains(" cm "), "{stdout}");
    let json = std::fs::read_to_string(&summary).unwrap();
    assert!(
        json.contains(r#""unit": "in", "unit_source": "declared""#),
        "{json}"
    );
    assert_eq!(
        json.matches(r#""unit": "cm", "unit_source": "chosen""#)
            .count(),
        2
    );
    let step = std::fs::read_to_string(dir.join("inches.step")).unwrap();
    assert!(step.contains("INCH"));
    let step = std::fs::read_to_string(dir.join("plain-stl.step")).unwrap();
    assert!(step.contains(".CENTI."), "{step}");
    // The file that kept its unit is told so, under the table and in the summary; the
    // others, which got the unit that was asked for, are not.
    let said = "--unit cm ignored: the file declares inches";
    let notice = stdout
        .lines()
        .skip_while(|line| *line != "Notices:")
        .nth(1)
        .unwrap_or_else(|| panic!("no notices in\n{stdout}"));
    assert!(
        notice.contains("inches.3mf") && notice.ends_with(said),
        "{notice}"
    );
    assert_eq!(stdout.matches("ignored").count(), 1, "{stdout}");
    assert!(json.contains(&format!(r#""notes": "{said}""#)), "{json}");
    assert_eq!(json.matches("ignored").count(), 1, "{json}");
    // No `--unit`: millimetres, said by nobody.
    let out = solidify(&[
        "convert",
        s(&dir.join("plain.stl")),
        s(&dir.join("plain.obj")),
        "--overwrite",
    ]);
    assert!(out.status.success());
    assert!(text(&out.stdout).contains(" mm "), "{}", text(&out.stdout));
    // The same unit that the file declares is nothing to tell either.
    let out = solidify(&[
        "convert",
        s(&dir.join("inches.3mf")),
        "--unit",
        "in",
        "--overwrite",
        "-q",
    ]);
    assert!(out.status.success());
    assert!(
        !text(&out.stdout).contains("ignored"),
        "{}",
        text(&out.stdout)
    );
}

#[test]
fn the_summary_is_written_as_json_or_csv_and_is_not_overwritten_unasked() {
    let dir = batch_dir("summary");
    put(&dir, "a.stl", &write_cube("batch-summary-a.stl"));
    put(
        &dir,
        "surface.obj",
        &write_obj_surface("batch-summary-surface.obj"),
    );
    let json = dir.join("out/report.json");
    let csv = dir.join("report.csv");
    let out = solidify(&["convert", s(&dir), "--summary", s(&json)]);
    assert_eq!(out.status.code(), Some(1));
    let text_json = std::fs::read_to_string(&json).unwrap();
    assert!(text_json.starts_with("{\n  \"files\": ["), "{text_json}");
    assert!(text_json.contains(r#""result": "converted""#));
    assert!(text_json.contains(r#""result": "refused""#));
    assert!(text_json.contains(r#""faces": 6"#));
    assert!(
        text_json.contains(r#""totals": {"files": 2, "converted": 1, "exists": 0, "refused": 1"#)
    );
    assert!(text(&out.stdout).contains("Summary written to"));

    let out = solidify(&["convert", s(&dir), "--summary", s(&csv), "--overwrite"]);
    assert_eq!(out.status.code(), Some(1));
    let text_csv = std::fs::read_to_string(&csv).unwrap();
    assert!(text_csv.starts_with("file,output,face_report,format,result,reason,unit,"));
    let fields = csv_row(&text_csv, "a.stl");
    assert_eq!(fields["result"], "converted");
    assert_eq!(fields["format"], "STL");
    assert_eq!(fields["faces"], "6");
    assert_eq!(fields["loose_faces"], "0");
    assert_eq!(fields["solids"], "1");

    // A summary that exists is checked before anything is converted.
    let _ = std::fs::remove_file(dir.join("a.step"));
    let out = solidify(&[
        "convert",
        s(&dir),
        "--summary",
        s(&csv),
        "--overwrite",
        "--quiet",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let before = std::fs::read_to_string(&csv).unwrap();
    let _ = std::fs::remove_file(dir.join("a.step"));
    let out = solidify(&["convert", s(&dir), "--summary", s(&csv)]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("already exists"),
        "{}",
        text(&out.stderr)
    );
    assert!(!dir.join("a.step").exists(), "nothing was converted");
    assert_eq!(std::fs::read_to_string(&csv).unwrap(), before);
}

#[test]
fn quiet_leaves_the_table_and_hides_the_line_per_model() {
    let dir = batch_dir("quiet");
    put(&dir, "a.stl", &write_cube("batch-quiet-a.stl"));
    put(&dir, "b.stl", &write_cube("batch-quiet-b.stl"));
    let out = solidify(&["convert", s(&dir), "-q"]);
    let stdout = text(&out.stdout);
    assert!(out.status.success());
    assert!(
        !stdout.contains("[1/2]") && !stdout.contains("Converting"),
        "{stdout}"
    );
    assert!(stdout.contains("Batch: 2 files: 2 converted."));
    // Nothing comes before the table, not even an empty line.
    assert!(stdout.starts_with("File "), "{stdout:?}");
    // A single file with an option of a batch is a batch of one.
    let out = solidify(&["convert", s(&dir.join("a.stl")), "-q", "--overwrite"]);
    assert!(out.status.success());
    assert!(text(&out.stdout).contains("Batch: 1 file: 1 converted."));
}

#[test]
fn the_same_files_come_out_with_one_job_or_many() {
    let dir = batch_dir("jobs");
    let models = dir.join("models");
    for k in 0..12 {
        let source = write_pin(&format!("batch-jobs-{k}.stl"), 12 + 2 * k);
        put(&models, &format!("pin{k:02}.stl"), &source);
    }
    put(&models, "cube.stl", &write_cube("batch-jobs-cube.stl"));
    put(&models, "cube.obj", &write_obj("batch-jobs-cube.obj", 1));
    let one = dir.join("one");
    let many = dir.join("many");
    let out = solidify(&["convert", s(&models), "--out-dir", s(&one), "-j", "1", "-q"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let out = solidify(&[
        "convert",
        s(&models),
        "--out-dir",
        s(&many),
        "--jobs",
        "6",
        "-q",
    ]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let mut names: Vec<_> = std::fs::read_dir(&one)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    names.sort();
    assert_eq!(names.len(), 14);
    // The files are the same but for the time they were written, in the header.
    let without_time = |path: std::path::PathBuf| -> String {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .filter(|line| !line.starts_with("FILE_NAME("))
            .collect::<Vec<_>>()
            .join("\n")
    };
    for name in names {
        assert_eq!(
            without_time(one.join(&name)),
            without_time(many.join(&name)),
            "{name:?}"
        );
    }
}

#[test]
fn a_wrong_batch_command_line_exits_with_code_two() {
    let dir = batch_dir("usage");
    let a = put(&dir, "a.stl", &write_cube("batch-usage-a.stl"));
    let b = put(&dir, "b.stl", &write_cube("batch-usage-b.stl"));
    let usage = |args: &[&str], expect: &str| {
        let out = solidify(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let stderr = text(&out.stderr);
        assert!(stderr.contains(expect), "{args:?}: {stderr}");
    };
    usage(&["convert", s(&a), s(&b), "-o", "x.step"], "--out-dir");
    usage(&["convert", s(&dir), "-o", "x.step"], "--out-dir");
    usage(&["convert", s(&dir), "--jobs", "0"], "--jobs");
    usage(&["convert", s(&dir), "--jobs"], "--jobs");
    usage(&["convert", s(&dir), "--only", "dxf"], "dxf");
    usage(&["convert", s(&dir), "--summary", "r.txt"], ".json or .csv");
    usage(&["convert", s(&dir), "--out-dir"], "--out-dir");
    usage(
        &["convert", s(&dir), "--out-dir", "a", "--out-dir", "b"],
        "more than once",
    );
    // Nothing was converted by any of them.
    assert!(!dir.join("a.step").exists());
}

#[test]
fn the_help_describes_the_batch_options() {
    let out = solidify(&["--help"]);
    let stdout = text(&out.stdout);
    for word in [
        "--recursive",
        "--only",
        "--out-dir",
        "--jobs",
        "--summary",
        "--quiet",
        "part-stl.step",
    ] {
        assert!(stdout.contains(word), "{word}\n{stdout}");
    }
}

// --- Face reports in a batch ---------------------------------------------------------------

/// Runs `solidify` with `folder` as the current folder (names are typed relative to it).
fn solidify_in(folder: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_solidify"))
        .current_dir(folder)
        .args(args)
        .output()
        .unwrap()
}

/// The text of a STEP file but for the line that has the time it was written.
fn step_without_time(path: &std::path::Path) -> String {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with("FILE_NAME("))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A mixed folder `models/` in `base`: a model of each format, an open one that the repair
/// mends, one with a surface that is not read (refused) and one that is not a mesh (failed).
fn mixed_models(base: &std::path::Path, tag: &str) {
    let models = base.join("models");
    put(&models, "a.stl", &write_cube(&format!("batch-{tag}-a.stl")));
    put(
        &models,
        "b.3mf",
        &write_3mf(&format!("batch-{tag}-b.3mf"), "inch", 1),
    );
    put(
        &models,
        "c.obj",
        &write_obj(&format!("batch-{tag}-c.obj"), 1),
    );
    put(
        &models,
        "d.ply",
        &write_ply(&format!("batch-{tag}-d.ply"), true, 6),
    );
    put(
        &models,
        "open.stl",
        &write_tetrahedron_parts(&format!("batch-{tag}-open.stl"), 3),
    );
    put(
        &models,
        "surface.obj",
        &write_obj_surface(&format!("batch-{tag}-surface.obj")),
    );
    std::fs::write(models.join("junk.stl"), b"this is not a mesh").unwrap();
}

#[test]
fn a_batch_writes_a_face_report_per_converted_model_that_is_the_one_made_alone() {
    let dir = batch_dir("report-dir");
    mixed_models(&dir, "rd");
    let out = solidify_in(
        &dir,
        &[
            "convert",
            "models",
            "--report-dir",
            "rep",
            "--summary",
            "sum.json",
        ],
    );
    let stdout = text(&out.stdout);
    assert_eq!(
        out.status.code(),
        Some(1),
        "{stdout}\n{}",
        text(&out.stderr)
    );
    assert!(
        stdout.contains(
            "Face reports: 5 written in rep; none for the 2 models that were not converted."
        ),
        "{stdout}"
    );

    // A model that was refused or failed has no report; the others have one.
    for name in ["surface", "junk"] {
        assert!(!dir.join(format!("rep/{name}.report.json")).exists());
    }
    let alone = dir.join("alone");
    for name in ["a.stl", "b.3mf", "c.obj", "d.ply", "open.stl"] {
        let stem = name.split('.').next().unwrap();
        let batch_report = dir.join(format!("rep/{stem}.report.json"));
        assert!(batch_report.is_file(), "{stem}\n{stdout}");
        // What `convert --report` gives for that model alone, byte for byte; and the STEP
        // file is the same too (but for the time in its header).
        let model = format!("models/{name}");
        let result = format!("alone/{stem}.step");
        let report = format!("alone/{stem}.json");
        std::fs::create_dir_all(&alone).unwrap();
        let single = solidify_in(
            &dir,
            &["convert", &model, "-o", &result, "--report", &report],
        );
        assert!(single.status.success(), "{}", text(&single.stderr));
        assert_eq!(
            std::fs::read(&batch_report).unwrap(),
            std::fs::read(dir.join(&report)).unwrap(),
            "{name}: the report"
        );
        assert_eq!(
            step_without_time(&dir.join(format!("models/{stem}.step"))),
            step_without_time(&dir.join(&result)),
            "{name}: the STEP file"
        );
    }

    // The summary says where each report is, and that there is none where there is none.
    let json = std::fs::read_to_string(dir.join("sum.json")).unwrap();
    assert_eq!(
        slashes(&json).matches("\"face_report\": \"rep/").count(),
        5,
        "{json}"
    );
    assert_eq!(json.matches("\"face_report\": null").count(), 2, "{json}");
    assert!(
        slashes(&stdout).contains("-> models/a.step, rep/a.report.json"),
        "{stdout}"
    );
}

#[test]
fn without_a_report_dir_the_files_are_the_ones_converted_alone_too() {
    let dir = batch_dir("report-none");
    mixed_models(&dir, "rn");
    let out = solidify_in(&dir, &["convert", "models", "--out-dir", "out", "-q"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stdout));
    assert!(!text(&out.stdout).contains("Face reports"));
    assert!(!dir.join("rep").exists());
    std::fs::create_dir_all(dir.join("alone")).unwrap();
    for name in ["a.stl", "b.3mf", "c.obj", "d.ply", "open.stl"] {
        let stem = name.split('.').next().unwrap();
        let result = format!("alone/{stem}.step");
        let single = solidify_in(&dir, &["convert", &format!("models/{name}"), "-o", &result]);
        assert!(single.status.success(), "{}", text(&single.stderr));
        assert_eq!(
            step_without_time(&dir.join(format!("out/{stem}.step"))),
            step_without_time(&dir.join(&result)),
            "{name}"
        );
    }
}

#[test]
fn the_reports_of_a_batch_are_csv_when_asked() {
    let dir = batch_dir("report-csv");
    let models = dir.join("models");
    put(&models, "a.stl", &write_cube("batch-rc-a.stl"));
    put(&models, "sub/b.obj", &write_obj("batch-rc-b.obj", 1));
    let out = solidify_in(
        &dir,
        &[
            "convert",
            "models",
            "-r",
            "--report-dir",
            "rep",
            "--report-csv",
            "--out-dir",
            "out",
        ],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    // The subfolders are copied, as for the results.
    for name in ["a", "sub/b"] {
        let csv = dir.join(format!("rep/{name}.report.csv"));
        assert!(csv.is_file(), "{name}");
        assert!(!text(&std::fs::read(&csv).unwrap()).starts_with('{'));
        let report = format!("alone-{}.csv", name.replace('/', "-"));
        let source = if name == "a" {
            "models/a.stl"
        } else {
            "models/sub/b.obj"
        };
        let single = solidify_in(
            &dir,
            &["convert", source, "-o", "alone.step", "--report", &report],
        );
        assert!(single.status.success(), "{}", text(&single.stderr));
        assert_eq!(
            std::fs::read(&csv).unwrap(),
            std::fs::read(dir.join(&report)).unwrap()
        );
        let _ = std::fs::remove_file(dir.join("alone.step"));
    }
}

#[test]
fn a_report_that_exists_is_not_replaced_without_overwrite() {
    let dir = batch_dir("report-exists");
    let models = dir.join("models");
    put(&models, "a.stl", &write_cube("batch-re-a.stl"));
    put(&models, "b.stl", &write_cube("batch-re-b.stl"));
    std::fs::create_dir_all(dir.join("rep")).unwrap();
    std::fs::write(dir.join("rep/a.report.json"), b"precious").unwrap();
    let args = ["convert", "models", "--report-dir", "rep", "-q"];
    let out = solidify_in(&dir, &args);
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert_eq!(
        std::fs::read(dir.join("rep/a.report.json")).unwrap(),
        b"precious"
    );
    assert!(
        !dir.join("models/a.step").exists(),
        "nothing of that model is written"
    );
    assert!(row(&stdout, "a.stl").contains("exists"), "{stdout}");
    assert!(
        slashes(row(&stdout, "a.stl")).contains("rep/a.report.json already exists"),
        "{stdout}"
    );
    assert!(dir.join("models/b.step").is_file() && dir.join("rep/b.report.json").is_file());

    let out = solidify_in(&dir, &[&args[..], &["--overwrite"]].concat());
    assert!(out.status.success(), "{}", text(&out.stdout));
    assert_ne!(
        std::fs::read(dir.join("rep/a.report.json")).unwrap(),
        b"precious"
    );
}

#[test]
fn several_models_cannot_share_one_report_file_and_the_options_must_agree() {
    let dir = batch_dir("report-usage");
    let a = put(&dir, "a.stl", &write_cube("batch-ru-a.stl"));
    let b = put(&dir, "b.stl", &write_cube("batch-ru-b.stl"));
    let usage = |args: &[&str], expect: &str| {
        let out = solidify(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let stderr = text(&out.stderr);
        assert!(stderr.contains(expect), "{args:?}: {stderr}");
    };
    usage(
        &["convert", s(&a), s(&b), "--report", "r.json"],
        "--report-dir",
    );
    usage(&["convert", s(&dir), "--report", "r.json"], "--report-dir");
    usage(
        &["convert", s(&a), "-q", "--report", "r.json"],
        "single file",
    );
    usage(&["convert", s(&dir), "--report-csv"], "--report-dir");
    usage(
        &[
            "convert",
            s(&dir),
            "--report-dir",
            "r",
            "--report",
            "r.json",
        ],
        "use one of them",
    );
    usage(&["convert", s(&dir), "--report-dir"], "--report-dir");
    usage(
        &["convert", s(&dir), "--report-dir", "x", "--report-dir", "y"],
        "more than once",
    );
    usage(&["info", s(&a), "--report-dir", "r"], "batch");
    // Nothing was converted by any of them.
    assert!(!dir.join("a.step").exists());

    // One model keeps `--report` as it was: a file, JSON, or CSV by its name.
    let json = dir.join("one.json");
    let out = solidify(&["convert", s(&a), "--report", s(&json)]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&std::fs::read(&json).unwrap()).starts_with('{'));
    // A batch of one model, asked for by a batch option, writes its report in the folder.
    let out = solidify(&["convert", s(&b), "--report-dir", s(&dir.join("rep"))]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(dir.join("rep/b.report.json").is_file());
}

/// A pin tilted about a skew axis and moved far from the origin, written as the text of an
/// STL with `digits` decimals: what a program that prints few digits makes of a round part.
fn write_tilted_pin_text(name: &str, digits: usize) -> PathBuf {
    let (axis, angle): ([f64; 3], f64) = ([1.0, 2.0, 3.0], 0.7);
    let norm = axis.iter().map(|c| c * c).sum::<f64>().sqrt();
    let [x, y, z] = axis.map(|c| c / norm);
    let (c, s) = (angle.cos(), angle.sin());
    let t = 1.0 - c;
    let rotation = [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ];
    let place = |p: [f64; 3]| -> [f64; 3] {
        let offset = [123.4567, -45.6789, 67.891];
        std::array::from_fn(|i| (0..3).map(|j| rotation[i][j] * p[j]).sum::<f64>() + offset[i])
    };
    let sides = 48;
    let ring = |z: f64| -> Vec<[f64; 3]> {
        (0..sides)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / sides as f64;
                [5.0 * a.cos(), 5.0 * a.sin(), z]
            })
            .collect()
    };
    let (bottom, top) = (ring(0.0), ring(12.0));
    let mut triangles = Vec::new();
    for k in 0..sides {
        let j = (k + 1) % sides;
        triangles.push([[0.0, 0.0, 12.0], top[k], top[j]]);
        triangles.push([[0.0, 0.0, 0.0], bottom[j], bottom[k]]);
        triangles.push([bottom[k], bottom[j], top[j]]);
        triangles.push([bottom[k], top[j], top[k]]);
    }
    let mut text = String::from("solid pin\n");
    for triangle in triangles {
        text += "facet normal 0 0 0\n outer loop\n";
        for corner in triangle {
            let [x, y, z] = place(corner);
            text += &format!("  vertex {x:.digits$} {y:.digits$} {z:.digits$}\n");
        }
        text += " endloop\nendfacet\n";
    }
    text += "endsolid pin\n";
    let path = private(name);
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn text_files_with_few_digits_are_converted_in_a_batch_as_they_are_alone() {
    let dir = batch_dir("few-digits");
    put(
        &dir,
        "pin4.stl",
        &write_tilted_pin_text("batch-fd-pin4.stl", 4),
    );
    put(
        &dir,
        "pin6.stl",
        &write_tilted_pin_text("batch-fd-pin6.stl", 6),
    );
    let out = solidify_in(&dir, &["convert", ".", "--report-dir", "rep", "-q"]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}\n{}", text(&out.stderr));
    for name in ["pin4", "pin6"] {
        // A round pin is three faces, whatever the digits: two flat ends and a cylinder.
        let line = row(&stdout, &format!("{name}.stl"));
        assert!(
            line.contains("converted") && line.contains("  3  "),
            "{line}"
        );
        let single = solidify_in(
            &dir,
            &[
                "convert",
                &format!("./{name}.stl"),
                "-o",
                "alone.step",
                "--report",
                "alone.json",
                "--overwrite",
            ],
        );
        assert!(single.status.success(), "{}", text(&single.stderr));
        assert!(text(&single.stdout).contains("3 faces (2 planar, 1 cylindrical)"));
        // The same report as alone (the model is named the same way in both).
        let batch = std::fs::read_to_string(dir.join(format!("rep/{name}.report.json"))).unwrap();
        let alone = std::fs::read_to_string(dir.join("alone.json")).unwrap();
        assert_eq!(batch, alone, "{name}");
    }
}

// --- A closed pipe -----------------------------------------------------------------------

/// Runs `solidify` in `folder` with the reading end of its standard output already closed, as
/// in `solidify ... | head -1` once `head` has gone, and returns what it did.
fn solidify_with_closed_stdout(folder: &std::path::Path, args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_solidify"))
        .current_dir(folder)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // The reader goes away at once, long before the program has a table to print.
    drop(child.stdout.take());
    child.wait_with_output().unwrap()
}

#[test]
fn a_closed_pipe_does_not_panic_and_does_not_stop_the_work() {
    let dir = batch_dir("closed-pipe");
    put(&dir, "a.stl", &write_cube("closed-pipe-a.stl"));
    put(&dir, "b.stl", &write_tetrahedron("closed-pipe-b.stl"));

    // A batch: its models are converted, its summary is written, the exit code is the
    // one of the work.
    let out = solidify_with_closed_stdout(&dir, &["convert", ".", "--summary", "s.json"]);
    let stderr = text(&out.stderr);
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert!(dir.join("a.step").exists() && dir.join("b.step").exists());
    let summary = std::fs::read_to_string(dir.join("s.json")).unwrap();
    assert!(summary.contains("\"converted\": 2"), "{summary}");

    // A single conversion, and the commands that only print.
    for args in [
        &["convert", "a.stl", "--overwrite"][..],
        &["info", "a.stl"],
        &["--help"],
        &["--version"],
    ] {
        let out = solidify_with_closed_stdout(&dir, args);
        let stderr = text(&out.stderr);
        assert!(!stderr.contains("panicked"), "{args:?}: {stderr}");
        assert_eq!(out.status.code(), Some(0), "{args:?}: {stderr}");
    }
}

#[test]
fn an_error_of_reading_a_file_names_the_file() {
    // A truncated STL, a file with no triangles, an extension that is not a model: the
    // message used to be only "invalid STL file: ...", with nothing to say which file.
    let truncated = private("names-truncated.stl");
    std::fs::write(&truncated, vec![0u8; 100]).unwrap();
    let wrong = private("names-wrong.dxf");
    std::fs::write(&wrong, b"x").unwrap();
    for (command, file) in [
        ("convert", &truncated),
        ("info", &truncated),
        ("convert", &wrong),
    ] {
        let out = solidify(&[command, file.to_str().unwrap()]);
        assert_eq!(out.status.code(), Some(1));
        let stderr = text(&out.stderr);
        assert!(
            stderr.starts_with(&format!("error: {}: ", file.display())),
            "{command}: {stderr}"
        );
    }
}

#[test]
fn a_report_in_a_folder_that_is_missing_is_refused_before_the_work() {
    let dir = batch_dir("report-folder");
    put(&dir, "m.stl", &write_cube("report-folder.stl"));
    let out = solidify_in(&dir, &["convert", "m.stl", "--report", "nowhere/f.json"]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("nowhere") && stderr.contains("does not exist"),
        "{stderr}"
    );
    // It used to write the STEP file and then fail with `No such file or directory`.
    assert!(!dir.join("m.step").exists());
    // The same with `info`, which writes nothing else.
    let out = solidify_in(&dir, &["info", "m.stl", "--report", "nowhere/f.json"]);
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn a_results_folder_that_is_a_file_is_one_error_not_one_per_model() {
    let dir = batch_dir("folder-is-a-file");
    put(&dir, "in/a.stl", &write_cube("folder-is-a-file-a.stl"));
    put(&dir, "in/b.stl", &write_cube("folder-is-a-file-b.stl"));
    std::fs::write(dir.join("afile"), b"x").unwrap();
    for option in ["--out-dir", "--report-dir"] {
        let out = solidify_in(&dir, &["convert", "in", option, "afile"]);
        assert_eq!(out.status.code(), Some(1), "{option}");
        let stderr = text(&out.stderr);
        assert!(
            stderr.contains(option) && stderr.contains("is a file"),
            "{option}: {stderr}"
        );
        assert!(!text(&out.stdout).contains("failed"), "{option}");
    }
}

#[cfg(unix)]
#[test]
fn a_summary_that_cannot_be_written_whole_is_not_left_cut() {
    // With a limit on the size of a file the summary of eight models is longer than the
    // limit: `std::fs::write` left it cut at the limit. The signal that ends a process that
    // passes the limit is ignored, as a full disk would not send it.
    let dir = batch_dir("summary-cut");
    for i in 0..8 {
        put(
            &dir,
            &format!("m{i}.stl"),
            &write_cube(&format!("summary-cut-{i}.stl")),
        );
    }
    let script = "trap '' XFSZ; ulimit -f 1; exec \"$0\" convert . --summary s.json -q";
    let out = Command::new("sh")
        .current_dir(&dir)
        .args(["-c", script, env!("CARGO_BIN_EXE_solidify")])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    // Whole or not there, and no temporary file.
    if let Ok(summary) = std::fs::read_to_string(dir.join("s.json")) {
        assert!(
            summary.trim_end().ends_with('}'),
            "a cut summary: {summary}"
        );
    }
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.iter().all(|n| !n.contains("solidify-tmp")),
        "{names:?}"
    );
}

// --- Long names --------------------------------------------------------------------------

/// A file name can be 255 bytes. The name of the result is the one of the model with `.step`
/// (or `-stl.step`, or `.report.json`) added, and the temporary file that it is written to
/// first had `.` and a suffix added to it as well: a model of 238 characters or more
/// failed with `File name too long (os error 36)`.
#[cfg(unix)]
#[test]
fn a_long_model_name_is_converted_and_a_result_that_cannot_have_a_name_says_so() {
    let dir = batch_dir("long-names");
    let cube = write_cube("long-names-cube.stl");

    // 240 characters: the model, its result and its report all have names of their own.
    let long = "a".repeat(240);
    put(&dir, &format!("{long}.stl"), &cube);
    let out = solidify_in(&dir, &["convert", &format!("{long}.stl")]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(dir.join(format!("{long}.step")).exists());
    let out = solidify_in(
        &dir,
        &[
            "convert",
            &format!("{long}.stl"),
            "--overwrite",
            "--report",
            "r.json",
        ],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let out = solidify_in(
        &dir,
        &["convert", ".", "--overwrite", "--report-dir", "rep", "-q"],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(dir.join(format!("rep/{long}.report.json")).exists());

    // 251 characters: the model has a name (255 bytes with `.stl`), its result does not
    // (256 with `.step`). One clear sentence, not `os error 36`.
    let longer = "b".repeat(251);
    put(&dir, &format!("{longer}.stl"), &cube);
    let out = solidify_in(&dir, &["convert", &format!("{longer}.stl")]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("256") && stderr.contains("255") && !stderr.contains("os error"),
        "{stderr}"
    );
    assert!(!dir.join(format!("{longer}.step")).exists());

    // 245 characters: the result has a name (250) and the report of a batch does not (257):
    // the model fails and no result is left without its report.
    let middle = "c".repeat(245);
    put(&dir, &format!("{middle}.stl"), &cube);
    let out = solidify_in(
        &dir,
        &[
            "convert",
            &format!("{middle}.stl"),
            "--report-dir",
            "rep2",
            "-q",
        ],
    );
    assert_eq!(out.status.code(), Some(1));
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("257") && !stdout.contains("os error"),
        "{stdout}"
    );
    assert!(!dir.join(format!("{middle}.step")).exists());
}

/// A reader that has gone away is no error, but a disk that is full behind `> file` is: the
/// table that did not reach it must not be a success (the output used to be dropped without
/// a word, exit code 0).
#[cfg(target_os = "linux")]
#[test]
fn a_write_error_of_standard_output_that_is_not_a_closed_pipe_is_said() {
    let model = write_cube("full-stdout.stl");
    let full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_solidify"))
        .args(["info", model.to_str().unwrap()])
        .stdout(full)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("cannot write to standard output"),
        "{stderr}"
    );
}

#[test]
fn a_hollow_part_is_one_solid_with_one_void_and_the_command_line_says_so() {
    let file = write_hollow_cube("hollow.stl");
    // `info`: the model can be exported now, and it says what it makes.
    let info = text(&solidify(&["info", file.to_str().unwrap()]).stdout);
    assert!(info.contains("Shells        : 2"), "{info}");
    assert!(info.contains("Solids        : 1 and 1 void(s)"), "{info}");
    assert!(info.contains("STEP export: possible."), "{info}");
    // `convert`: one solid and one void in the file, said on the line it writes.
    let output = file.with_extension("step");
    let _ = std::fs::remove_file(&output);
    let out = solidify(&[
        "convert",
        file.to_str().unwrap(),
        "-o",
        output.to_str().unwrap(),
    ]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        stdout.contains("1 solid(s) and 1 void(s), 12 faces"),
        "{stdout}"
    );
    let step = std::fs::read_to_string(&output).unwrap();
    assert!(step.contains("BREP_WITH_VOIDS"), "{step}");
    // A part without a cavity says what it always said.
    let plain = write_cube("plain_for_voids.stl");
    let out = solidify(&["info", plain.to_str().unwrap()]);
    assert!(
        !text(&out.stdout).contains("Solids        :"),
        "{}",
        text(&out.stdout)
    );
    let out = solidify(&[
        "convert",
        plain.to_str().unwrap(),
        "-o",
        plain.with_extension("step").to_str().unwrap(),
        "--overwrite",
    ]);
    assert!(
        text(&out.stdout).contains(": 1 solid(s), 6 faces"),
        "{}",
        text(&out.stdout)
    );
}

/// The number of faces that a `convert` line says (`1 solid(s), 91 faces (...)`, or `3 solid(s) and 1 void(s), 91 faces`).
fn faces_said(stdout: &str) -> usize {
    let line = stdout
        .lines()
        .find(|l| l.contains("solid(s)"))
        .unwrap_or_else(|| panic!("no result line in {stdout}"));
    let before = &line[..line
        .find(" faces")
        .unwrap_or_else(|| panic!("no faces in {line}"))];
    before
        .rsplit(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap_or_else(|_| panic!("no number of faces in {line}"))
}

/// The runs of the program on the mesh `file`, in the folder of the test `key`: a conversion, a batch and a conversion
/// with a report make the same file, and it has the faces that the library makes with fitting. Returns the faces with
/// fitting and the faces without it (fitting does not always make fewer: it may find more faces on a model).
fn the_runs_make_the_complete_recognition_with_fitting(file: &str, key: &str) -> (usize, usize) {
    use solidify_core::{ExportOptions, FaceMode, OutputFormat, export_with_fit};
    let tmp = own_dir(key);
    let fitted = tmp.join("fit-on.step");
    let on = solidify(&["convert", file, "-o", fitted.to_str().unwrap()]);
    assert!(on.status.success(), "{file}: {}", text(&on.stderr));
    // The program says the faces that the library makes with fitting, which is its default.
    let model = solidify_core::load(std::path::Path::new(file)).unwrap();
    let model = solidify_core::repair(&model).map_or(model, |done| done.model);
    let options = ExportOptions {
        overwrite: true,
        ..ExportOptions::default()
    };
    let library = |fit: bool| {
        let path = tmp.join(format!("library-{fit}.step"));
        let made = export_with_fit(
            &model,
            OutputFormat::Step,
            &path,
            &options,
            FaceMode::Aligned,
            fit,
        );
        made.unwrap().faces
    };
    let (with, without) = (library(true), library(false));
    assert_eq!(faces_said(&text(&on.stdout)), with, "{file}");
    // A batch and a conversion with a face report make the file that a single conversion does.
    let many = tmp.join("fit-batch");
    let batch = solidify(&["convert", file, "--out-dir", many.to_str().unwrap()]);
    assert!(batch.status.success(), "{}", text(&batch.stderr));
    let stem = std::path::Path::new(file).file_stem().unwrap();
    assert_eq!(
        step_without_time(&many.join(stem).with_extension("step")),
        step_without_time(&fitted),
        "{file}: a batch"
    );
    let (report, json) = (tmp.join("fit-report.step"), tmp.join("fit-report.json"));
    let args = ["convert", file, "-o", report.to_str().unwrap()];
    let with_report = solidify(&[&args[..], &["--report", json.to_str().unwrap()]].concat());
    assert!(
        with_report.status.success(),
        "{}",
        text(&with_report.stderr)
    );
    assert_eq!(
        step_without_time(&report),
        step_without_time(&fitted),
        "{file}: a report"
    );
    (with, without)
}

#[test]
fn every_kind_of_run_makes_the_complete_recognition_with_fitting() {
    let cube = write_cube("fit-cube.stl");
    let (with, without) =
        the_runs_make_the_complete_recognition_with_fitting(cube.to_str().unwrap(), "fit");
    assert_eq!((with, without), (6, 6));
}

#[test]
#[ignore = "converts the models of the database several times"]
fn every_kind_of_run_makes_the_complete_recognition_with_fitting_on_the_database() {
    use solidify_core::{load, prepare, repair};
    let files = database::files(&database::MESHES).unwrap_or_default();
    let files = database::keep(files, |path| {
        let model = load(path).map_err(|e| e.to_string())?;
        let model = repair(&model).map_or(model, |done| done.model);
        prepare(&model).map(|_| ()).map_err(|e| e.to_string())
    });
    let mut lighter = 0;
    for (k, file) in files.iter().enumerate() {
        let (with, without) = the_runs_make_the_complete_recognition_with_fitting(
            file.to_str().unwrap(),
            &format!("fit-database-{k}"),
        );
        lighter += usize::from(with < without);
    }
    println!("fitting makes {lighter} of {} models lighter", files.len());
}

#[test]
fn the_options_that_asked_for_less_recognition_are_unknown_options() {
    let file = write_cube("less_recognition.stl");
    let (file, step) = (file.to_str().unwrap(), file.with_extension("step"));
    let help = text(&solidify(&["--help"]).stdout);
    for flag in ["--shapes", "--planar", "--triangles", "--no-fit", "--fit"] {
        assert!(!help.contains(flag), "{flag} is in the help");
        for args in [
            vec!["convert", file, flag],
            vec!["info", file, "--report", "r.json", flag],
            vec![file, flag],
        ] {
            let out = solidify(&args);
            assert_eq!(out.status.code(), Some(2), "{args:?}");
            let stderr = text(&out.stderr);
            assert!(
                stderr.contains(&format!("error: unknown option `{flag}`")),
                "{args:?}: {stderr}"
            );
            assert!(!step.exists(), "{args:?} wrote a file");
        }
    }
}
