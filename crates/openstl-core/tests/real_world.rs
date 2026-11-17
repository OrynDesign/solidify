// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The smallest real-world model (`samples/real-world`, not made by us) keeps its recognition:
//! the bores with their countersinks, the counterbores that the countersinks cut into, the rounded
//! ends and the notch are curved faces, not thousands of triangles.

use std::path::Path;

use openstl_core::{FaceKind, FaceMode, analyse, load, repair};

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
