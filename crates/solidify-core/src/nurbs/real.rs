// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The real-world models through the library, one JSON line each (tests only, all ignored: they read
//! `samples/real-world/`). Run them one at a time:
//! `cargo test -p solidify-core --release -- --ignored real_ --nocapture --test-threads 1`.

use std::path::Path;
use std::time::Instant;

use super::BoundaryStudy;
use super::study::{FAIRNESS, Outcome, StudyOptions};
use super::survey::{Survey, survey};
use crate::{Analysis, FaceMode, analyse_with_fit};

/// The seven models of `samples/real-world/`.
pub(crate) const MODELS: [&str; 7] = [
    "model-g.stl",
    "model-d.stl",
    "model-f.stl",
    "model-e.STL",
    "model-c.stl",
    "model-b.3mf",
    "model-a.stl",
];

/// The fewest candidate triangles that the survey fits of a model with the default options (what it fitted on
/// 2026-11-19, a little less), with the search for surfaces by fitting and without it: a patch that wanders is smoothed
/// harder before it is given up, which is why model F has 4,560 of its 6,590 without fitting and not 188.
const FITTED_AT_LEAST: [(&str, usize, usize); 4] = [
    ("model-f.stl", 1_600, 4_400),
    ("model-e.STL", 74_000, 74_000),
    ("model-b.3mf", 148_000, 148_000),
    ("model-a.stl", 195_000, 195_000),
];

/// The fewest triangles of the patches that `writable` counts with the default options (what the survey of 2026-11-19
/// found, a little less), with the search for surfaces by fitting and without it: the chords that the surface follows
/// are why model F has 4,176 without fitting and not 188.
const WRITABLE_AT_LEAST: [(&str, usize, usize); 3] = [
    ("model-f.stl", 500, 4_100),
    ("model-e.STL", 44_000, 44_000),
    ("model-a.stl", 147_000, 147_000),
];

/// The analysis of a real-world model the way the exporter makes it (repaired when it needs it), with the search for
/// surfaces by fitting that is the default unless `SOLIDIFY_NO_FIT` is set (the search `convert --nurbs` made until
/// 2026-11-19: the loose triangles that fitting takes are not candidates for a patch).
pub(crate) fn analysis_of(name: &str) -> Analysis {
    analysis_with(name, std::env::var_os("SOLIDIFY_NO_FIT").is_none())
}

/// [`analysis_of`] with or without the search for surfaces by fitting.
pub(crate) fn analysis_with(name: &str, fitting: bool) -> Analysis {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples/real-world")
        .join(name);
    let mut model = crate::load(&path).expect("a model");
    if let Some(done) = crate::repair(&model) {
        model = done.model;
    }
    analyse_with_fit(&model, FaceMode::Aligned, fitting).expect("a valid solid")
}

/// A number as JSON (`null` when it is not finite).
pub(crate) fn number(x: f64) -> String {
    if x.is_finite() {
        format!("{x}")
    } else {
        "null".to_string()
    }
}

/// The patches of a survey whose outline, curves and chords together, is within ten tolerances of the surface: the ones
/// that a writer which keeps a patch as triangles beyond that (`MAX_OFFSET` of `nurbs_faces.rs`) would write
/// as faces on their surfaces. Patches and triangles; then the same with the chords that the file has today, which is
/// what the curves and the chords that follow the surface add.
fn writable(survey: &Survey) -> [usize; 4] {
    let limit = super::study::MAX_OFFSET * StudyOptions::default().tolerance;
    let mut count = [0usize; 4];
    for p in &survey.patches {
        if let Outcome::Fitted(f) = &p.study.outcome
            && let Some(b) = &f.boundary
        {
            for (k, worst) in [b.after_max.max(b.other_max), b.chords_max.max(b.other_max)]
                .into_iter()
                .enumerate()
            {
                if worst <= limit {
                    count[2 * k] += 1;
                    count[2 * k + 1] += p.study.triangles;
                }
            }
        }
    }
    count
}

/// The survey of one model as a line of JSON: the totals, the skips by reason (patches and
/// triangles) and the twelve largest patches that were not fitted.
fn survey_json(name: &str, analysis: &Analysis, survey: &Survey, seconds: f64) -> String {
    let t = &survey.totals;
    let mut reasons: Vec<(&str, usize, usize)> = Vec::new();
    for p in &survey.patches {
        if let Outcome::Skipped(skip) = &p.study.outcome {
            match reasons.iter_mut().find(|r| r.0 == skip.name()) {
                Some(r) => (r.1, r.2) = (r.1 + 1, r.2 + p.study.triangles),
                None => reasons.push((skip.name(), 1, p.study.triangles)),
            }
        }
    }
    reasons.sort_unstable();
    let skipped: Vec<String> = reasons
        .iter()
        .map(|(n, p, tr)| format!("\"{n}\":{{\"patches\":{p},\"triangles\":{tr}}}"))
        .collect();
    let mut biggest: Vec<&super::survey::SurveyPatch> = survey
        .patches
        .iter()
        .filter(|p| matches!(p.study.outcome, Outcome::Skipped(_)))
        .collect();
    biggest.sort_by(|a, b| {
        b.study
            .triangles
            .cmp(&a.study.triangles)
            .then(a.first_triangle.cmp(&b.first_triangle))
    });
    let biggest: Vec<String> = biggest
        .iter()
        .take(12)
        .map(|p| {
            let Outcome::Skipped(skip) = &p.study.outcome else {
                unreachable!("filtered")
            };
            format!(
                "{{\"triangles\":{},\"first\":{},\"loops\":{},\"longest_edge\":{},\"reason\":\"{skip}\"}}",
                p.study.triangles,
                p.first_triangle,
                p.study.boundary_loops,
                number(p.study.longest_edge)
            )
        })
        .collect();
    let mut outlines: Vec<(&super::survey::SurveyPatch, &BoundaryStudy)> = survey
        .patches
        .iter()
        .filter_map(|p| match &p.study.outcome {
            Outcome::Fitted(f) => f.boundary.as_ref().map(|b| (p, &**b)),
            Outcome::Skipped(_) => None,
        })
        .collect();
    outlines.sort_by(|a, b| {
        b.1.chords_max
            .total_cmp(&a.1.chords_max)
            .then(a.0.first_triangle.cmp(&b.0.first_triangle))
    });
    let outlines: Vec<String> = outlines
        .iter()
        .take(6)
        .map(|(p, b)| {
            format!(
                "{{\"first\":{},\"triangles\":{},\"outline\":{}}}",
                p.first_triangle,
                p.study.triangles,
                boundary_json(b)
            )
        })
        .collect();
    // The patches that wandered with the plain fit and were smoothed harder (the canal fillets): patches, triangles,
    // control points and the bytes before and after.
    let mut strips = [0u64; 5];
    for p in &survey.patches {
        if let Outcome::Fitted(f) = &p.study.outcome
            && f.fairness > FAIRNESS[0]
        {
            for (sum, x) in strips.iter_mut().zip([
                1,
                p.study.triangles as u64,
                f.total_control_points() as u64,
                f.bytes_before,
                f.bytes_after,
            ]) {
                *sum += x;
            }
        }
    }
    let writable = writable(survey);
    let [edges, cut, close, tangent, failed, other] = t.outline_edges;
    let [chords_max, after_max, cut_max, kept_max, other_max] = t.outline_worst;
    let all = BoundaryStudy {
        edges,
        cut,
        close,
        tangent,
        failed,
        other,
        curve_points: t.curve_points,
        chords_max,
        after_max,
        cut_max,
        kept_max,
        other_max,
    };
    format!(
        "{{\"model\":\"{name}\",\"triangles\":{},\"faces\":{},\"candidate_triangles\":{},\"candidate_faces\":{},\"regions\":{},\"patches\":{},\"fitted\":{},\"fitted_triangles\":{},\"fitted_faces\":{},\"control_points\":{},\"bytes_before\":{},\"bytes_after\":{},\"worst_vertex\":{},\"worst_surface_to_mesh\":{},\"seconds\":{:.2},\"smoothed\":{{\"patches\":{},\"triangles\":{},\"control_points\":{},\"bytes_before\":{},\"bytes_after\":{}}},\"writable\":{{\"patches\":{},\"triangles\":{},\"patches_with_chords\":{},\"triangles_with_chords\":{}}},\"outline\":{},\"worst_outlines\":[{}],\"skipped\":{{{}}},\"biggest_skipped\":[{}]}}",
        analysis.mesh().triangles.len(),
        analysis.totals().faces,
        t.candidate_triangles,
        t.candidate_faces,
        t.regions,
        t.patches,
        t.fitted,
        t.fitted_triangles,
        t.fitted_faces,
        t.control_points,
        t.bytes_before,
        t.bytes_after,
        number(t.worst_vertex_distance),
        number(t.worst_surface_to_mesh),
        seconds,
        strips[0],
        strips[1],
        strips[2],
        strips[3],
        strips[4],
        writable[0],
        writable[1],
        writable[2],
        writable[3],
        boundary_json(&all),
        outlines.join(","),
        skipped.join(","),
        biggest.join(",")
    )
}

/// An outline study as JSON.
fn boundary_json(b: &BoundaryStudy) -> String {
    format!(
        "{{\"edges\":{},\"cut\":{},\"close\":{},\"tangent\":{},\"failed\":{},\"other\":{},\"curve_points\":{},\"chords_max\":{},\"after_max\":{},\"cut_max\":{},\"kept_max\":{},\"other_max\":{}}}",
        b.edges,
        b.cut,
        b.close,
        b.tangent,
        b.failed,
        b.other,
        b.curve_points,
        number(b.chords_max),
        number(b.after_max),
        number(b.cut_max),
        number(b.kept_max),
        number(b.other_max)
    )
}

/// Diagnosis of the patches of a model that are skipped because the surface wanders: for the
/// patches with `first` among the numbers in the environment variable `SOLIDIFY_PATCHES` (comma separated,
/// the model in `SOLIDIFY_MODEL`) and every weight of the fairness term in `SOLIDIFY_FAIRNESS`, the fit, the
/// checks and the triangles where the surface is farthest from the facets compared with their size.
#[test]
#[ignore = "diagnosis: reads a real-world model and prints"]
fn real_patches_are_looked_at() {
    use super::check::{check, point_triangle_distance};
    use super::fit::{Settings, fit_adaptive};
    use super::param::{align, area_spread, folds, lscm, pin_pair};
    use super::study::LocalPatch;
    use super::survey::layout;
    use crate::topology::Topology;
    use crate::validate::sub;
    let name = std::env::var("SOLIDIFY_MODEL").unwrap_or_else(|_| "model-f.stl".into());
    let wanted: Vec<u32> = std::env::var("SOLIDIFY_PATCHES")
        .unwrap_or_else(|_| "445".into())
        .split(',')
        .map(|s| s.trim().parse().expect("a triangle number"))
        .collect();
    // The weights of the fairness term to try (the survey tries 1e-6, then 1e-4, then 1e-3).
    let weights: Vec<f64> = std::env::var("SOLIDIFY_FAIRNESS")
        .unwrap_or_else(|_| "1e-6,1e-4,1e-3".into())
        .split(',')
        .map(|s| s.trim().parse().expect("a number"))
        .collect();
    let analysis = analysis_of(&name);
    let mesh = analysis.mesh();
    let topology = Topology::build(mesh).expect("closed");
    let options = StudyOptions::default();
    let (pieces, _, _) = layout(&analysis, &topology, &options);
    for (_, piece) in pieces.iter().filter(|(_, p)| wanted.contains(&p[0])) {
        let patch = LocalPatch::new(mesh, piece);
        let pins = pin_pair(&patch.positions, &patch.boundary).expect("pins");
        let uv = lscm(&patch.positions, &patch.triangles, pins)
            .and_then(|uv| align(&uv))
            .expect("map");
        let (fold, flat) = folds(&uv, &patch.triangles);
        for &fairness in &weights {
            let settings = Settings {
                tolerance: options.tolerance,
                max_control: options.max_control_points,
                fairness,
                ..Settings::default()
            };
            let fit = fit_adaptive(&uv, &patch.positions, &settings).expect("fit");
            let checks = check(
                &fit.surface,
                &fit.uv,
                &patch.positions,
                &patch.triangles,
                &fit.distances,
                options.check_samples,
            );
            println!(
                "patch {}: {} triangles, {} vertices, {} loops, folds {fold}+{flat}, fairness {fairness:.0e}, spread {:.2}; surface {}x{} ({} rounds, reached {}); vertices {:?}; mesh->surface {:?}; surface->mesh {:?}; off_mesh {:.3}",
                piece[0],
                patch.triangles.len(),
                patch.positions.len(),
                patch.loops,
                area_spread(&patch.positions, &patch.triangles, &fit.uv),
                fit.surface.nu,
                fit.surface.nv,
                fit.rounds,
                fit.reached,
                checks.vertices,
                checks.mesh_to_surface,
                checks.surface_to_mesh,
                checks.off_mesh
            );
            // The triangles where the surface is farthest from the facets compared with their size.
            let mut worst: Vec<(f64, usize, f64, f64, f64)> = Vec::new();
            for (index, t) in patch.triangles.iter().enumerate() {
                let at = |k: usize| patch.positions[t[k] as usize];
                let len = |a: [f64; 3], b: [f64; 3]| crate::validate::norm(sub(a, b));
                let longest = len(at(0), at(1))
                    .max(len(at(1), at(2)))
                    .max(len(at(2), at(0)));
                let (mut to_max, mut mesh_max): (f64, f64) = (0.0, 0.0);
                for w in [
                    [0.5, 0.5, 0.0],
                    [0.0, 0.5, 0.5],
                    [0.5, 0.0, 0.5],
                    [1.0 / 3.0; 3],
                ] {
                    let (mut x, mut p) = ([0.0; 3], [0.0; 2]);
                    for (k, &v) in t.iter().enumerate() {
                        for (slot, c) in x.iter_mut().zip(patch.positions[v as usize]) {
                            *slot += w[k] * c;
                        }
                        p[0] += w[k] * fit.uv[v as usize][0];
                        p[1] += w[k] * fit.uv[v as usize][1];
                    }
                    to_max = to_max.max(fit.surface.nearest(x, p[0], p[1]).2);
                    let s = fit.surface.point(p[0], p[1]);
                    mesh_max = mesh_max.max(point_triangle_distance(s, at(0), at(1), at(2)));
                }
                worst.push((
                    to_max.max(mesh_max) / longest,
                    index,
                    longest,
                    to_max,
                    mesh_max,
                ));
            }
            worst.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (ratio, index, longest, to, best) in worst.iter().take(8) {
                let t = patch.triangles[*index];
                let uv = |k: usize| fit.uv[t[k] as usize];
                println!(
                    "   ratio {ratio:.3} triangle {index}: longest {longest:.3}, mesh->surface {to:.3}, surface->mesh {best:.3}, uv ({:.3},{:.3}) ({:.3},{:.3}) ({:.3},{:.3})",
                    uv(0)[0],
                    uv(0)[1],
                    uv(1)[0],
                    uv(1)[1],
                    uv(2)[0],
                    uv(2)[1]
                );
            }
            let above = worst.iter().filter(|w| w.0 > options.max_off_mesh).count();
            println!(
                "   {above} of {} triangles are above the limit {}",
                worst.len(),
                options.max_off_mesh
            );
        }
    }
}

/// Diagnosis of the outline of a patch: every run with the face across it and what became of it. The patches by
/// the number of their first triangle in `SOLIDIFY_PATCHES`, the model in `SOLIDIFY_MODEL`, the rule that skips a
/// surface that wanders lifted by `SOLIDIFY_MAX_OFF_MESH`.
#[test]
#[ignore = "diagnosis: reads a real-world model and prints"]
fn real_outlines_are_looked_at() {
    use super::boundary::{EdgeShape, outline_edges};
    use super::study::{LocalPatch, fit_local, fit_with_edges};
    use super::survey::{faces_across, layout, plane_faces};
    use crate::topology::Topology;
    let name = std::env::var("SOLIDIFY_MODEL").unwrap_or_else(|_| "model-f.stl".into());
    let wanted: Vec<u32> = std::env::var("SOLIDIFY_PATCHES")
        .unwrap_or_else(|_| "445".into())
        .split(',')
        .map(|s| s.trim().parse().expect("a triangle number"))
        .collect();
    let options = StudyOptions {
        max_off_mesh: std::env::var("SOLIDIFY_MAX_OFF_MESH")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(StudyOptions::default().max_off_mesh),
        ..StudyOptions::default()
    };
    let analysis = analysis_of(&name);
    let topology = Topology::build(analysis.mesh()).expect("closed");
    let planes = plane_faces(&analysis, &options);
    let (pieces, _, _) = layout(&analysis, &topology, &options);
    for (_, piece) in pieces.iter().filter(|(_, p)| wanted.contains(&p[0])) {
        let patch = LocalPatch::new(analysis.mesh(), piece);
        let fit = match fit_local(&patch, &options) {
            Ok(fit) => fit,
            Err(skip) => {
                println!("patch {}: skipped, {skip}", piece[0]);
                continue;
            }
        };
        let across = faces_across(&analysis, &topology, piece, &planes);
        let first = outline_edges(&patch, &fit.surface, &fit.uv, &across, options.tolerance);
        let (fit, edges) = fit_with_edges(&patch, &options, &across).expect("fits again");
        println!(
            "patch {}: {} triangles, {} runs; surface {}x{}, off_mesh {:.3}, vertices {:.2e}",
            piece[0],
            piece.len(),
            edges.len(),
            fit.surface.nu,
            fit.surface.nv,
            fit.checks.off_mesh,
            fit.checks.vertices.max
        );
        for (e, was) in edges.iter().zip(&first) {
            let length: f64 = e
                .vertices
                .windows(2)
                .map(|w| {
                    crate::validate::norm(crate::validate::sub(
                        patch.positions[w[0] as usize],
                        patch.positions[w[1] as usize],
                    ))
                })
                .sum();
            let what = match &e.shape {
                EdgeShape::Curve {
                    curve,
                    to_surface,
                    to_plane,
                    degrees,
                } => format!(
                    "curve of {} points, {degrees:.1} degrees, to the surface {to_surface:.1e}, to the plane {to_plane:.1e}",
                    curve.points.len()
                ),
                EdgeShape::Chords(why) => format!("chords stay: {why:?}"),
            };
            println!(
                "   face {:?}: {} edges, {length:.2} mm, chords off the surface by {:.2e} (first fit {:.2e}); {what}",
                e.face,
                e.vertices.len() - 1,
                e.chords,
                was.chords
            );
        }
    }
}

/// What the faces on B-spline surfaces do to the volume of a part, from the mesh alone: the surface of a patch is a
/// signed distance (positive outwards) from every point of its facets, and the volume between them is that distance
/// over the area (the midpoints of 12 x 12 pieces of every triangle). A coarse mesh cuts the fillets it has, so the
/// surface through its vertices holds a little more or less than the facets do: the gap that a check of the file's
/// volume against the mesh's finds. The patches whose outline is within ten tolerances are the ones a writer takes
/// (`SOLIDIFY_MODEL` and `SOLIDIFY_TOLERANCE`, model F and 1e-3 by default).
#[test]
#[ignore = "diagnosis: reads a real-world model and prints"]
fn real_the_volume_gap_is_the_gap_between_the_surfaces_and_the_facets() {
    use super::study::{LocalPatch, fit_with_edges};
    use super::survey::{faces_across, layout, plane_faces};
    use crate::topology::Topology;
    use crate::validate::{cross, dot, norm, sub};
    let name = std::env::var("SOLIDIFY_MODEL").unwrap_or_else(|_| "model-f.stl".into());
    let options = StudyOptions {
        tolerance: std::env::var("SOLIDIFY_TOLERANCE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1e-3),
        ..StudyOptions::default()
    };
    let analysis = analysis_of(&name);
    let topology = Topology::build(analysis.mesh()).expect("closed");
    let planes = plane_faces(&analysis, &options);
    let (pieces, _, _) = layout(&analysis, &topology, &options);
    let k = 12usize;
    let (mut taken, mut all) = (0.0, 0.0);
    for (_, piece) in &pieces {
        let patch = LocalPatch::new(analysis.mesh(), piece);
        let across = faces_across(&analysis, &topology, piece, &planes);
        let Ok((fit, edges)) = fit_with_edges(&patch, &options, &across) else {
            continue;
        };
        let outline = BoundaryStudy::of(&edges);
        let mut gap = 0.0;
        for t in &patch.triangles {
            let at = |i: usize| patch.positions[t[i] as usize];
            let n = cross(sub(at(1), at(0)), sub(at(2), at(0)));
            let (area, normal) = (0.5 * norm(n), n.map(|c| c / norm(n)));
            let mut pieces = Vec::new();
            for i in 0..k {
                for j in 0..k - i {
                    pieces.push([
                        (i as f64 + 1.0 / 3.0) / k as f64,
                        (j as f64 + 1.0 / 3.0) / k as f64,
                    ]);
                    if i + j + 2 <= k {
                        pieces.push([
                            (i as f64 + 2.0 / 3.0) / k as f64,
                            (j as f64 + 2.0 / 3.0) / k as f64,
                        ]);
                    }
                }
            }
            assert_eq!(pieces.len(), k * k);
            for [a, b] in pieces {
                let w = [a, b, 1.0 - a - b];
                let (mut x, mut h) = ([0.0; 3], [0.0; 2]);
                for (m, &v) in t.iter().enumerate() {
                    for (slot, c) in x.iter_mut().zip(patch.positions[v as usize]) {
                        *slot += w[m] * c;
                    }
                    h[0] += w[m] * fit.uv[v as usize][0];
                    h[1] += w[m] * fit.uv[v as usize][1];
                }
                let (u, v, _) = fit.surface.nearest(x, h[0], h[1]);
                let p = fit.surface.point(u, v);
                gap += dot(sub(p, x), normal) * area / (k * k) as f64;
            }
        }
        let worst = outline.after_max.max(outline.other_max);
        println!(
            "patch {}: {} triangles, outline {worst:.2e}, the surface holds {gap:+.3} mm3 more than the facets",
            piece[0],
            piece.len()
        );
        all += gap;
        if worst <= 10.0 * options.tolerance {
            taken += gap;
        }
    }
    println!(
        "{name}: {taken:+.3} mm3 for the patches within ten tolerances, {all:+.3} for all that are fitted"
    );
}

/// The two canal fillets of model F (the patches that start at triangles 445 and 637, which the search without fitting
/// leaves: the default search takes them as other faces): the surface follows the chords of the run that stays against
/// the plane it touches (0.12 mm off with the vertices only, a few thousandths now), and every curve is within the
/// tolerance of both faces.
#[test]
#[ignore = "reads samples/real-world/model-f.stl"]
fn real_canal_fillets_follow_their_chords() {
    use super::boundary::{EdgeShape, Kept};
    use super::study::{LocalPatch, fit_with_edges};
    use super::survey::{faces_across, layout, plane_faces};
    use crate::topology::Topology;
    let options = StudyOptions::default();
    let analysis = analysis_with("model-f.stl", false);
    let topology = Topology::build(analysis.mesh()).expect("closed");
    let planes = plane_faces(&analysis, &options);
    let (pieces, _, _) = layout(&analysis, &topology, &options);
    let mut seen = 0;
    for (_, piece) in pieces.iter().filter(|(_, p)| [445, 637].contains(&p[0])) {
        let patch = LocalPatch::new(analysis.mesh(), piece);
        let across = faces_across(&analysis, &topology, piece, &planes);
        let (fit, edges) = fit_with_edges(&patch, &options, &across).expect("fitted");
        assert!(fit.checks.vertices.max <= options.tolerance);
        assert!(fit.checks.off_mesh <= options.max_off_mesh);
        let mut followed = 0;
        for e in &edges {
            match &e.shape {
                EdgeShape::Curve {
                    to_surface,
                    to_plane,
                    ..
                } => assert!(to_surface.max(*to_plane) <= options.tolerance, "{e:?}"),
                EdgeShape::Chords(Kept::Tangent(_) | Kept::Close) => {
                    assert!(
                        e.chords <= 5.0 * options.tolerance,
                        "{} {}",
                        piece[0],
                        e.chords
                    );
                    followed += 1;
                }
                EdgeShape::Chords(why) => panic!("patch {}: {why:?}", piece[0]),
            }
        }
        assert_eq!(followed, 1, "patch {}", piece[0]);
        seen += 1;
    }
    assert_eq!(seen, 2);
}

/// An audit of the curves: every fitted patch of every model (or of `SOLIDIFY_MODEL`), every curve that is
/// farther than the tolerance from the surface or from the plane across, with where it is. The ends of a curve are
/// mesh vertices, which are within the tolerance of the surface, so a curve over the tolerance is a finding.
#[test]
#[ignore = "audit: reads the real-world models and prints"]
fn real_curves_are_audited() {
    use super::boundary::EdgeShape;
    use super::study::{LocalPatch, fit_with_edges};
    use super::survey::{faces_across, layout, plane_faces};
    use crate::topology::Topology;
    let options = StudyOptions::default();
    let models: Vec<String> = match std::env::var("SOLIDIFY_MODEL") {
        Ok(name) => vec![name],
        Err(_) => MODELS.iter().map(|m| m.to_string()).collect(),
    };
    for name in models {
        let analysis = analysis_of(&name);
        let topology = Topology::build(analysis.mesh()).expect("closed");
        let planes = plane_faces(&analysis, &options);
        let (pieces, _, _) = layout(&analysis, &topology, &options);
        let (mut curves, mut over, mut worst) = (0, 0, 0.0f64);
        for (_, piece) in &pieces {
            let patch = LocalPatch::new(analysis.mesh(), piece);
            let across = faces_across(&analysis, &topology, piece, &planes);
            let Ok((_, edges)) = fit_with_edges(&patch, &options, &across) else {
                continue;
            };
            for e in edges {
                if let EdgeShape::Curve {
                    curve,
                    to_surface,
                    to_plane,
                    degrees,
                } = &e.shape
                {
                    curves += 1;
                    worst = worst.max(to_surface.max(*to_plane));
                    if to_surface.max(*to_plane) > options.tolerance {
                        over += 1;
                        println!(
                            "   {name}: patch {} face {:?}: {} edges, {} points, {degrees:.1} degrees, to the surface {to_surface:.2e}, to the plane {to_plane:.2e}, chords {:.2e}",
                            piece[0],
                            e.face,
                            e.vertices.len() - 1,
                            curve.points.len(),
                            e.chords
                        );
                    }
                }
            }
        }
        println!("{name}: {curves} curves, {over} over the tolerance, the worst {worst:.2e}");
    }
}

/// The check in both directions again on every patch the survey fits, with 12 points to a side over every triangle
/// instead of 3 (`SOLIDIFY_MODEL`, model F by default): a surface that wanders between the sample points of the
/// survey shows here, and one line says how far the dense check is from the sparse one.
#[test]
#[ignore = "diagnosis: reads a real-world model and prints"]
fn real_fits_are_checked_densely() {
    use super::check::check;
    use super::study::{LocalPatch, fit_with_edges};
    use super::survey::{faces_across, layout, plane_faces};
    use crate::topology::Topology;
    let name = std::env::var("SOLIDIFY_MODEL").unwrap_or_else(|_| "model-f.stl".into());
    let analysis = analysis_of(&name);
    let mesh = analysis.mesh();
    let topology = Topology::build(mesh).expect("closed");
    let options = StudyOptions::default();
    let planes = plane_faces(&analysis, &options);
    let (pieces, _, _) = layout(&analysis, &topology, &options);
    let (mut fitted, mut triangles, mut over, mut over_triangles) = (0, 0, 0, 0);
    let (mut sparse_off, mut dense_off, mut to_surface, mut to_mesh): (f64, f64, f64, f64) =
        (0.0, 0.0, 0.0, 0.0);
    for (_, piece) in &pieces {
        let patch = LocalPatch::new(mesh, piece);
        let across = faces_across(&analysis, &topology, piece, &planes);
        let Ok((fit, _)) = fit_with_edges(&patch, &options, &across) else {
            continue;
        };
        let dense = check(
            &fit.surface,
            &fit.uv,
            &patch.positions,
            &patch.triangles,
            &[],
            12,
        );
        println!(
            "patch {}: {} triangles, surface {}x{}; off_mesh {:.3} -> {:.3}; mesh->surface max {:.3e} -> {:.3e}; surface->mesh max {:.3e} -> {:.3e}",
            piece[0],
            piece.len(),
            fit.surface.nu,
            fit.surface.nv,
            fit.checks.off_mesh,
            dense.off_mesh,
            fit.checks.mesh_to_surface.max,
            dense.mesh_to_surface.max,
            fit.checks.surface_to_mesh.max,
            dense.surface_to_mesh.max,
        );
        fitted += 1;
        triangles += piece.len();
        if dense.off_mesh > options.max_off_mesh {
            over += 1;
            over_triangles += piece.len();
        }
        sparse_off = sparse_off.max(fit.checks.off_mesh);
        dense_off = dense_off.max(dense.off_mesh);
        to_surface = to_surface.max(dense.mesh_to_surface.max);
        to_mesh = to_mesh.max(dense.surface_to_mesh.max);
    }
    println!(
        "{name}: {fitted} patches ({triangles} triangles); off_mesh at most {sparse_off:.3} ({} points to a side), {dense_off:.3} (12); the largest distance mesh->surface {to_surface:.3e}, surface->mesh {to_mesh:.3e}; over the limit {} at 12 points: {over} patches ({over_triangles} triangles)",
        options.check_samples, options.max_off_mesh
    );
}

/// What lies across the outline edges of the fitted patches, edge by edge, for every model: a flat face of the model,
/// a curved face, a patch of the same smooth region (a cut of the layout), or a patch of another region (a crease
/// between two free-form regions). One line of JSON each.
#[test]
#[ignore = "reads the real-world models: about a minute"]
fn real_neighbours_across_the_outlines() {
    use super::survey::layout;
    use crate::FaceKind;
    use crate::topology::Topology;
    let options = StudyOptions::default();
    for name in MODELS {
        let analysis = analysis_of(name);
        let mesh = analysis.mesh();
        let topology = Topology::build(mesh).expect("closed");
        let (pieces, _, _) = layout(&analysis, &topology, &options);
        let survey = survey(&analysis, &options).expect("a survey");
        let mut region_of = vec![usize::MAX; mesh.triangles.len()];
        for (region, piece) in &pieces {
            for &t in piece {
                region_of[t as usize] = *region;
            }
        }
        // plane, cylinder, cone, torus, sphere, free-form, same region, another region
        let mut count = [0usize; 8];
        for ((region, piece), patch) in pieces.iter().zip(&survey.patches) {
            if !matches!(patch.study.outcome, Outcome::Fitted(_)) {
                continue;
            }
            for &t in piece {
                for &(edge, _) in &topology.sides[t as usize] {
                    let [x, y] = topology.edge_triangles[edge as usize];
                    let other = if x == t { y } else { x };
                    if piece.binary_search(&other).is_ok() {
                        continue;
                    }
                    let class = if region_of[other as usize] == usize::MAX {
                        match analysis.kind_of(other as usize) {
                            FaceKind::Plane => 0,
                            FaceKind::Cylinder => 1,
                            FaceKind::Cone => 2,
                            FaceKind::Torus => 3,
                            FaceKind::Sphere => 4,
                            FaceKind::FreeForm | FaceKind::Leftover => 5,
                        }
                    } else if region_of[other as usize] == *region {
                        6
                    } else {
                        7
                    };
                    count[class] += 1;
                }
            }
        }
        println!(
            "{{\"model\":\"{name}\",\"outline_edges\":{{\"plane\":{},\"cylinder\":{},\"cone\":{},\"torus\":{},\"sphere\":{},\"free_form\":{},\"same_region\":{},\"other_region\":{}}}}}",
            count[0], count[1], count[2], count[3], count[4], count[5], count[6], count[7]
        );
    }
}

/// The survey of every model, default options: `... real_models_are_surveyed ...` (about a minute).
#[test]
#[ignore = "reads the real-world models (16 MB, 225,000 triangles at most): about a minute"]
fn real_models_are_surveyed() {
    // `SOLIDIFY_MAX_OFF_MESH` lifts the rule that skips a surface that wanders, to see what it would fit.
    let options = StudyOptions {
        max_off_mesh: std::env::var("SOLIDIFY_MAX_OFF_MESH")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(StudyOptions::default().max_off_mesh),
        ..StudyOptions::default()
    };
    let fitting = std::env::var_os("SOLIDIFY_NO_FIT").is_none();
    for name in MODELS {
        let analysis = analysis_of(name);
        let started = Instant::now();
        let survey = survey(&analysis, &options).expect("a survey");
        let seconds = started.elapsed().as_secs_f64();
        println!("{}", survey_json(name, &analysis, &survey, seconds));
        assert!(survey.totals.worst_vertex_distance <= options.tolerance);
        if options.max_off_mesh == StudyOptions::default().max_off_mesh {
            let by_fit =
                |&(_, with, without): &(&str, usize, usize)| if fitting { with } else { without };
            if let Some(least) = FITTED_AT_LEAST.iter().find(|m| m.0 == name).map(by_fit) {
                assert!(survey.totals.fitted_triangles >= least, "{name}");
            }
            if let Some(least) = WRITABLE_AT_LEAST.iter().find(|m| m.0 == name).map(by_fit) {
                assert!(writable(&survey)[1] >= least, "{name}");
            }
        }
    }
}
