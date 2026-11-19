// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The smallest real-world model (`samples/real-world`, not made by us) keeps its recognition:
//! the bores with their countersinks, the counterbores that the countersinks cut into, the rounded
//! ends and the notch are curved faces, not thousands of triangles.

use std::path::{Path, PathBuf};

use solidify_core::{
    ExportOptions, FaceKind, FaceMode, OutputFormat, analyse, export_with_fit, load, repair,
};

#[test]
fn model_g_is_about_ninety_faces_and_most_of_it_curved_surfaces() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/real-world/model-g.stl");
    let model = load(&path).expect("the sample is there");
    let model = repair(&model).map_or(model, |done| done.model);
    let analysis = analyse(&model, FaceMode::Aligned).expect("a solid");
    let totals = analysis.totals();
    // It was 503 faces (351 single triangles and 126 pairs of triangles among them), and the best
    // it can be is what the flat faces with two triangles (36 of them) and a few triangles make.
    assert!(totals.faces <= 100, "{} faces", totals.faces);
    assert!(totals.of(FaceKind::Cylinder).faces >= 12);
    assert!(totals.of(FaceKind::Cone).faces >= 4);
    assert!(
        totals.of(FaceKind::Leftover).triangles <= 20,
        "{} leftover triangles",
        totals.of(FaceKind::Leftover).triangles
    );
    // The result is as close to the mesh as the numbers of the mesh are: the vertices on the curves
    // where the exporter joined its surfaces are a few ten-thousandths of a millimetre off.
    assert!(
        analysis.deviation().max < 1e-3,
        "{}",
        analysis.deviation().max
    );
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

#[test]
#[ignore = "converts four real models twice (run with --release)"]
fn real_fitting_is_never_worse_than_the_search_without_it() {
    // Fitting is the default: the file it gives has no more faces, no more bytes, no larger deviation
    // and no larger declared uncertainty than the one without it (the other three real models have too
    // many triangles for it and are the same file).
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/real-world");
    let file = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("real-fit.step");
    let options = ExportOptions {
        overwrite: true,
        ..ExportOptions::default()
    };
    for name in [
        "model-g.stl",
        "model-d.stl",
        "model-f.stl",
        "model-c.stl",
    ] {
        let model = load(&folder.join(name)).expect("the sample is there");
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
            .expect("a solid");
            (report, declared(&file))
        };
        let ((with, with_declared), (without, without_declared)) = (convert(true), convert(false));
        assert!(
            with.faces < without.faces,
            "{name}: {} faces against {}",
            with.faces,
            without.faces
        );
        assert!(
            with.bytes <= without.bytes,
            "{name}: {} bytes against {}",
            with.bytes,
            without.bytes
        );
        assert!(
            with.max_deviation <= without.max_deviation,
            "{name}: {:e} against {:e}",
            with.max_deviation,
            without.max_deviation
        );
        assert!(
            with_declared <= without_declared,
            "{name}: declares {with_declared:e} against {without_declared:e}"
        );
    }
    let _ = std::fs::remove_file(&file);
}
