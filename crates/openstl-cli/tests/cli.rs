//! End-to-end tests: run the real `openstl` executable.

use std::path::PathBuf;
use std::process::{Command, Output};

/// Writes a binary STL of a unit tetrahedron (4 triangles, volume 1/6) and
/// returns its path. Each test uses its own file name, so tests can run in parallel.
fn write_tetrahedron(name: &str) -> PathBuf {
    let (o, x, y, z) = (
        [0f32, 0., 0.],
        [1f32, 0., 0.],
        [0f32, 1., 0.],
        [0f32, 0., 1.],
    );
    // Counter-clockwise seen from outside.
    let triangles = [[o, y, x], [o, z, y], [o, x, z], [x, y, z]];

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

#[test]
fn convert_reads_the_model_then_reports_that_step_is_not_ready() {
    // Milestone M0: reading and validation work, the STEP writer does not exist yet.
    let file = write_tetrahedron("convert.stl");
    let out = openstl(&["convert", file.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stdout).contains("4 triangles, closed solid"));
    assert!(text(&out.stderr).contains("not implemented yet"));
    assert!(
        !file.with_extension("step").exists(),
        "no output must be created"
    );
}

#[test]
fn a_bare_file_argument_behaves_like_convert() {
    let file = write_tetrahedron("bare.stl");
    let out = openstl(&[file.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stdout).contains("Read "));
}
