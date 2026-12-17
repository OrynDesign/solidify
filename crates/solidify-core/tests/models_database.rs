// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The recognition through the public library: on a part made here, and on the models of the database (the folder
//! `SOLIDIFY_MODELS`, see `tests/common/mod.rs`; without it those tests say `skipped` and pass).

mod common;

use std::path::{Path, PathBuf};

use solidify_core::{
    ExportOptions, FaceKind, FaceMode, OutputFormat, analyse, export_with_fit, load, prepare,
    repair,
};

/// The meshes of the database that make a solid as the exporter takes them, or none.
fn solids() -> Vec<PathBuf> {
    let files = common::files(&common::MESHES).unwrap_or_default();
    common::keep(files, |path| {
        let model = load(path).map_err(|e| e.to_string())?;
        let model = repair(&model).map_or(model, |done| done.model);
        prepare(&model).map(|_| ()).map_err(|e| e.to_string())
    })
}

/// A binary STL of a disc: a prism of `sides` sides about the z axis, `radius` across and `height` tall, turned by `turn`
/// radians about the x axis and scaled by `scale`. Two triangles to a side and a fan on each cap.
fn disc(name: &str, (sides, radius, height): (usize, f64, f64), scale: f64, turn: f64) -> PathBuf {
    let place = |[x, y, z]: [f64; 3]| {
        let at = [
            x,
            y * turn.cos() - z * turn.sin(),
            y * turn.sin() + z * turn.cos(),
        ];
        at.map(|c| (c * scale) as f32)
    };
    let rim = |j: usize, z: f64| {
        let angle = std::f64::consts::TAU * (j % sides) as f64 / sides as f64;
        place([radius * angle.cos(), radius * angle.sin(), z])
    };
    let (bottom, top) = (place([0.0, 0.0, 0.0]), place([0.0, 0.0, height]));
    let mut triangles = Vec::new();
    for j in 0..sides {
        let (a, b) = (rim(j, 0.0), rim(j + 1, 0.0));
        let (c, d) = (rim(j + 1, height), rim(j, height));
        triangles.extend([[a, b, c], [a, c, d], [bottom, b, a], [top, d, c]]);
    }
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

#[test]
fn a_disc_is_three_faces_whatever_the_size_and_the_place() {
    for (scale, turn) in [(1.0, 0.0), (0.1, 0.7), (10.0, 2.3)] {
        let path = disc("disc.stl", (48, 5.0, 2.0), scale, turn);
        let model = load(&path).unwrap();
        let analysis = analyse(&model, FaceMode::Aligned).expect("a solid");
        let totals = analysis.totals();
        assert_eq!(totals.faces, 3, "scale {scale}, turn {turn}");
        assert_eq!(
            totals.of(FaceKind::Cylinder).faces,
            1,
            "scale {scale}, turn {turn}"
        );
        assert_eq!(totals.of(FaceKind::Leftover).triangles, 0);
        // The result is as close to the mesh as the numbers of the mesh are (`f32` is 6e-8 of the size).
        assert!(
            analysis.deviation().max <= 1e-5 * 5.0 * scale,
            "{}",
            analysis.deviation().max
        );
    }
}

/// The uncertainty a STEP file declares, in its unit.
fn declared(file: &Path) -> f64 {
    let text = std::fs::read_to_string(file).unwrap();
    let tail = text
        .split("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(")
        .nth(1);
    tail.and_then(|t| t.split(')').next()?.parse().ok())
        .expect("a declared uncertainty")
}

/// The STEP file without the line that holds the time it was written.
fn without_time(file: &Path) -> String {
    let text = std::fs::read_to_string(file).unwrap();
    text.lines()
        .filter(|line| !line.starts_with("FILE_NAME("))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
#[ignore = "converts the models of the database several times (run with --release)"]
fn a_model_of_the_database_is_converted_close_to_its_mesh_and_to_the_same_file_twice() {
    let options = ExportOptions {
        overwrite: true,
        ..ExportOptions::default()
    };
    let (first, second) = (
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("database-first.step"),
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("database-second.step"),
    );
    for path in solids() {
        let name = path.display();
        let model = load(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        let model = repair(&model).map_or(model, |done| done.model);
        let convert = |file: &Path| {
            export_with_fit(
                &model,
                OutputFormat::Step,
                file,
                &options,
                FaceMode::Aligned,
                true,
            )
            .unwrap_or_else(|e| panic!("{name}: {e}"))
        };
        let report = convert(&first);
        convert(&second);
        // The same bytes both times, the time apart.
        assert_eq!(without_time(&first), without_time(&second), "{name}");
        // A face is made of one triangle or more, and the result is as close to the mesh as the chord rule allows: the
        // corners it lets in are off their surface by at most four times twice 3.3e-5 of the size of the part.
        assert!(
            report.faces >= 1 && report.faces <= model.mesh.triangle_count(),
            "{name}"
        );
        let (low, high) =
            model
                .mesh
                .vertices
                .iter()
                .fold(([f64::MAX; 3], [f64::MIN; 3]), |(low, high), v| {
                    (
                        std::array::from_fn(|i| low[i].min(f64::from(v[i]))),
                        std::array::from_fn(|i| high[i].max(f64::from(v[i]))),
                    )
                });
        let size = (0..3)
            .map(|i| (high[i] - low[i]).powi(2))
            .sum::<f64>()
            .sqrt();
        // How close the result is to the mesh is judged by the suite of the repository, with tolerances the contributor
        // sets; here only a gross error fails (a wrong unit, a shifted part): a hundredth of the size of the part.
        assert!(
            report.max_deviation <= 1e-2 * size,
            "{name}: {:e} off the mesh, the part is {size} across",
            report.max_deviation
        );
        println!(
            "{name}: {} faces for {} triangles, deviation {:e} of {size}",
            report.faces,
            model.mesh.triangle_count(),
            report.max_deviation
        );
    }
    let _ = (std::fs::remove_file(&first), std::fs::remove_file(&second));
}

/// Fitting is the default. The file it gives is not always lighter or closer to the mesh than the one without it (on
/// the models this was measured on it was lighter on most, and farther from the vertices of the mesh on many), so this
/// reports what it did to each model and the totals, and checks only that both files are written.
#[test]
#[ignore = "converts the models of the database twice (run with --release)"]
fn fitting_and_the_search_without_it_are_compared_on_the_models_of_the_database() {
    let file = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("real-fit.step");
    let options = ExportOptions {
        overwrite: true,
        ..ExportOptions::default()
    };
    let (mut fewer, mut more, mut models) = (0, 0, 0);
    for path in solids() {
        let name = path.display();
        let model = load(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        let model = repair(&model).map_or(model, |done| done.model);
        let convert = |fit| {
            let report = export_with_fit(
                &model,
                OutputFormat::Step,
                &file,
                &options,
                FaceMode::Aligned,
                fit,
            )
            .unwrap_or_else(|e| panic!("{name}: {e}"));
            (report, declared(&file))
        };
        let ((with, with_declared), (without, without_declared)) = (convert(true), convert(false));
        assert!(with.faces >= 1 && without.faces >= 1, "{name}");
        println!(
            "{name}: faces {} against {}, bytes {} against {}, deviation {:e} against {:e}, declares {with_declared:e} against {without_declared:e}",
            with.faces,
            without.faces,
            with.bytes,
            without.bytes,
            with.max_deviation,
            without.max_deviation
        );
        fewer += usize::from(with.faces < without.faces);
        more += usize::from(with.faces > without.faces);
        models += 1;
    }
    println!("fitting gives fewer faces on {fewer} of {models} models and more on {more}");
    let _ = std::fs::remove_file(&file);
}
