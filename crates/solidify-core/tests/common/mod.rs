// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The models database of the tests: a folder of the contributor's own models, named by `SOLIDIFY_MODELS`.
//! Nothing in the repository depends on what it holds. The tests that read it say `skipped` and pass when
//! the variable is not set. This file is shared: `tests/models_database.rs` includes it as a module, and
//! `src/testutil.rs` and `crates/solidify-cli/tests/cli.rs` include it by path, so that every test finds the same files.

#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// The extensions of the meshes a database holds (`.step` and `.stp` are the CAD parts, which these tests do not read).
pub const MESHES: [&str; 4] = ["stl", "3mf", "obj", "ply"];

/// How deep the search goes below the folder: a link that points back to a folder above it must not run for ever.
const DEPTH: usize = 12;

/// The files of the database whose extension is in `extensions` (lower case), in the order of their paths, or `None`
/// after a line that says why the test has nothing to do: the variable is not set, or no file matches. The folder is
/// searched in its subfolders and through links; a name that starts with a dot (`.git`) is left out. When
/// `SOLIDIFY_MODEL` is set only the files whose path below the folder contains its text are kept.
pub fn files(extensions: &[&str]) -> Option<Vec<PathBuf>> {
    let Some(root) = std::env::var_os("SOLIDIFY_MODELS").filter(|v| !v.is_empty()) else {
        println!("skipped: SOLIDIFY_MODELS not set");
        return None;
    };
    let root = PathBuf::from(root);
    assert!(
        root.is_dir(),
        "SOLIDIFY_MODELS is not a folder: {}",
        root.display()
    );
    let mut found = Vec::new();
    walk(&root, extensions, 0, &mut found);
    if let Ok(only) = std::env::var("SOLIDIFY_MODEL") {
        found.retain(|p| {
            p.strip_prefix(&root)
                .unwrap_or(p)
                .to_string_lossy()
                .contains(&only)
        });
    }
    found.sort();
    if found.is_empty() {
        println!("skipped: no {extensions:?} file in SOLIDIFY_MODELS");
        return None;
    }
    Some(found)
}

/// The files for which `usable` says `Ok`. A model that the program cannot take (an open mesh, one that encloses no
/// volume) has nothing to check: for each of the others a line says `skipped` and why.
pub fn keep(files: Vec<PathBuf>, usable: impl Fn(&Path) -> Result<(), String>) -> Vec<PathBuf> {
    let mut kept = Vec::new();
    for path in files {
        match usable(&path) {
            Ok(()) => kept.push(path),
            Err(why) => println!("skipped: {}: {why}", path.display()),
        }
    }
    kept
}

fn walk(folder: &Path, extensions: &[&str], depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        // `metadata` follows a link, so a linked folder or file counts as what it points to.
        let Ok(kind) = std::fs::metadata(&path) else {
            continue;
        };
        if kind.is_dir() {
            if depth < DEPTH {
                walk(&path, extensions, depth + 1, found);
            }
        } else if path
            .extension()
            .is_some_and(|e| extensions.contains(&e.to_string_lossy().to_lowercase().as_str()))
        {
            found.push(path);
        }
    }
}
