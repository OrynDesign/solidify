// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! `solidify_core::remove_unfinished_temporary_files`, the name the window calls when it is
//! closed in the middle of a conversion. This file is a process of its own, and has a single
//! test: the function removes the temporary files of every write that is going on in the
//! process, and in the tests of the library that would cut the writes of the others.

use solidify_core::{ExportOptions, OutputFormat, export, load, remove_unfinished_temporary_files};

/// A binary STL of a unit tetrahedron (a closed solid).
fn tetrahedron() -> Vec<u8> {
    let (o, x, y, z) = (
        [0f32, 0., 0.],
        [1f32, 0., 0.],
        [0f32, 1., 0.],
        [0f32, 0., 1.],
    );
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
    bytes
}

#[test]
fn a_conversion_that_ended_leaves_nothing_to_remove() {
    let folder = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("unfinished");
    std::fs::create_dir_all(&folder).unwrap();
    let model = folder.join("tetra.stl");
    std::fs::write(&model, tetrahedron()).unwrap();
    let output = folder.join("tetra.step");
    let options = ExportOptions {
        overwrite: true,
        ..ExportOptions::default()
    };
    export(
        &load(&model).unwrap(),
        OutputFormat::Step,
        &output,
        &options,
    )
    .unwrap();
    assert!(output.exists());
    // Nothing is noted once the conversion has ended: no file was taken away, and the
    // result is still there.
    assert_eq!(remove_unfinished_temporary_files(), 0);
    assert!(output.exists());
    let hidden: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("solidify-tmp"))
        .collect();
    assert!(hidden.is_empty(), "{hidden:?}");
}
