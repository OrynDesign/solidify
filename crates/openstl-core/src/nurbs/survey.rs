// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! A survey of the free-form regions of a model: what B-spline patches would do to it.
//!
//! The candidates are the triangles that no recogniser took (the leftover patches of the
//! analysis) and the flat faces of a few triangles, which are mostly the facets of curved
//! surfaces that the planar recogniser took by accident. Neighbouring candidates that do not
//! bend sharply are one smooth region. A region of a few thousand triangles is one patch; a bigger
//! one is cut by its shape: seeds are placed farthest first in a metric where crossing a
//! triangle costs one and bending by a degree costs one, and every triangle goes to its nearest
//! seed, so that a patch is a piece of limited bend and of about the same reach all round.
//! Every patch is then studied by [`study_patch`](super::study_patch).

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use super::study::{Outcome, PatchStudy, Skip, StudyOptions, study_patch};
use crate::inspect::{FaceKind, Owner};
use crate::topology::Topology;
use crate::validate::{DisjointSets, cross, dot, norm, sub};
use crate::{Analysis, Mesh};

/// A patch of a survey.
#[derive(Debug, Clone, PartialEq)]
pub struct SurveyPatch {
    /// The smooth region it belongs to (regions are numbered by their lowest triangle).
    pub region: usize,
    /// Its lowest triangle (a number of a triangle of the mesh), to find it again.
    pub first_triangle: u32,
    /// The lowest and the highest coordinates of its vertices.
    pub bounds: [[f64; 3]; 2],
    /// The study.
    pub study: PatchStudy,
}

/// What a survey adds up to.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SurveyTotals {
    /// Triangles that are candidates.
    pub candidate_triangles: usize,
    /// Faces of the file that they are.
    pub candidate_faces: usize,
    /// Smooth regions.
    pub regions: usize,
    /// Patches (a region may be cut into several).
    pub patches: usize,
    /// Patches that were fitted.
    pub fitted: usize,
    /// Triangles of those.
    pub fitted_triangles: usize,
    /// Faces of the file that they replace.
    pub fitted_faces: usize,
    /// Control points of all the surfaces.
    pub control_points: usize,
    /// What the faces of the fitted patches take in the file, and what their surfaces would take.
    pub bytes_before: u64,
    /// See `bytes_before`.
    pub bytes_after: u64,
    /// The largest distance of a vertex from its surface over the fitted patches.
    pub worst_vertex_distance: f64,
    /// The largest distance of a surface from the facets over the fitted patches.
    pub worst_surface_to_mesh: f64,
}

/// The result of a survey.
#[derive(Debug, Clone, PartialEq)]
pub struct Survey {
    /// The patches, by region and then by the lowest triangle.
    pub patches: Vec<SurveyPatch>,
    /// The sums.
    pub totals: SurveyTotals,
}

impl Survey {
    /// How many patches were skipped for each reason (the reasons in alphabetical order).
    pub fn skipped_by_reason(&self) -> Vec<(&'static str, usize)> {
        let mut counts: Vec<(&'static str, usize)> = Vec::new();
        for p in &self.patches {
            if let Outcome::Skipped(skip) = &p.study.outcome {
                let name = match skip {
                    Skip::TooSmall => "too small",
                    Skip::NotManifold => "not manifold",
                    Skip::Closed => "closed",
                    Skip::Unmappable => "no parametrisation",
                    Skip::Folded { .. } => "folded",
                    Skip::Unsolvable => "unsolvable",
                    Skip::OffTheMesh { .. } => "surface wanders",
                    Skip::ToleranceNotReached { .. } => "tolerance not reached",
                };
                match counts.iter_mut().find(|(n, _)| *n == name) {
                    Some(entry) => entry.1 += 1,
                    None => counts.push((name, 1)),
                }
            }
        }
        counts.sort_unstable();
        counts
    }
}

/// The triangles of `analysis` that are free-form candidates: the leftover ones and the flat
/// faces of at most [`StudyOptions::max_facet_triangles`] triangles.
pub fn candidates(analysis: &Analysis, options: &StudyOptions) -> Vec<bool> {
    (0..analysis.mesh().triangles.len())
        .map(|t| match analysis.owner(t) {
            Owner::Patch(_) => true,
            Owner::Face(i) => {
                let face = &analysis.faces()[i];
                face.kind == FaceKind::Plane && face.triangles <= options.max_facet_triangles
            }
        })
        .collect()
}

/// How many faces of the file the triangles stand for: one for every leftover triangle and one for
/// every recognised face they belong to.
pub fn faces_of(analysis: &Analysis, triangles: &[u32]) -> usize {
    let mut recognised: Vec<usize> = Vec::new();
    let mut leftover = 0;
    for &t in triangles {
        match analysis.owner(t as usize) {
            Owner::Patch(_) => leftover += 1,
            Owner::Face(i) => recognised.push(i),
        }
    }
    recognised.sort_unstable();
    recognised.dedup();
    leftover + recognised.len()
}

fn unit_normals(mesh: &Mesh) -> Vec<[f64; 3]> {
    let at = |v: u32| mesh.vertices[v as usize].map(f64::from);
    mesh.triangles
        .iter()
        .map(|&[a, b, c]| {
            let n = cross(sub(at(b), at(a)), sub(at(c), at(a)));
            let length = norm(n);
            if length > 0.0 {
                n.map(|x| x / length)
            } else {
                [0.0; 3]
            }
        })
        .collect()
}

fn centroids(mesh: &Mesh) -> Vec<[f64; 3]> {
    mesh.triangles
        .iter()
        .map(|t| {
            let mut c = [0.0; 3];
            for &v in t {
                let p = mesh.vertices[v as usize];
                for k in 0..3 {
                    c[k] += f64::from(p[k]) / 3.0;
                }
            }
            c
        })
        .collect()
}

/// A triangle and its distance from a seed, ordered so that a `BinaryHeap` gives the nearest.
struct Reach {
    distance: f64,
    node: u32,
}

impl PartialEq for Reach {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Reach {}

impl PartialOrd for Reach {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Reach {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .distance
            .total_cmp(&self.distance)
            .then(other.node.cmp(&self.node))
    }
}

/// Cuts a smooth region (triangles in ascending order, joined by the edges that
/// `smooth_neighbours` lists) into pieces by shape; the triangles of every piece, each in
/// ascending order, the pieces in the order of their seeds.
fn cut_by_shape(
    region: &[u32],
    neighbours: &[Vec<(u32, f64)>],
    radius: f64,
    min_triangles: usize,
) -> Vec<Vec<u32>> {
    let n = region.len();
    let mut distance = vec![f64::INFINITY; n];
    let mut label = vec![u32::MAX; n];
    let mut seeds: Vec<u32> = Vec::new();
    let mut heap: BinaryHeap<Reach> = BinaryHeap::new();
    let limit = (n / min_triangles.max(1)).max(1);
    let mut seed = 0u32;
    loop {
        let k = seeds.len() as u32;
        seeds.push(seed);
        distance[seed as usize] = 0.0;
        label[seed as usize] = k;
        heap.push(Reach {
            distance: 0.0,
            node: seed,
        });
        while let Some(Reach { distance: d, node }) = heap.pop() {
            if d > distance[node as usize] {
                continue;
            }
            for &(other, w) in &neighbours[node as usize] {
                let nd = d + w;
                if nd < distance[other as usize] {
                    distance[other as usize] = nd;
                    label[other as usize] = k;
                    heap.push(Reach {
                        distance: nd,
                        node: other,
                    });
                }
            }
        }
        // The farthest triangle from every seed so far (the first one on a tie).
        let (mut far, mut far_distance) = (0usize, -1.0f64);
        for (i, &d) in distance.iter().enumerate() {
            if d.is_finite() && d > far_distance {
                far = i;
                far_distance = d;
            }
        }
        if far_distance < radius || seeds.len() >= limit {
            break;
        }
        seed = far as u32;
    }
    let mut pieces = vec![Vec::new(); seeds.len()];
    for (i, &t) in region.iter().enumerate() {
        if label[i] != u32::MAX {
            pieces[label[i] as usize].push(t);
        }
    }
    pieces
}

/// Surveys the free-form regions of `analysis`: for every patch what it is and what a fitted
/// surface would do to the file. Nothing is written and nothing changes.
///
/// # Errors
/// The mesh of the analysis is not a closed, consistently oriented surface (it always is for an
/// analysis made by the exporter's own pipeline).
pub fn survey(analysis: &Analysis, options: &StudyOptions) -> Result<Survey, String> {
    let mesh = analysis.mesh();
    let topology = Topology::build(mesh)?;
    let mask = candidates(analysis, options);
    let normals = unit_normals(mesh);
    let cosine = options.crease_degrees.to_radians().cos();
    let smooth = |a: u32, b: u32| {
        mask[a as usize]
            && mask[b as usize]
            && dot(normals[a as usize], normals[b as usize]) >= cosine
    };
    // Smooth regions: candidates joined across edges that do not bend sharply.
    let mut sets = DisjointSets::new(mesh.triangles.len());
    for &[a, b] in &topology.edge_triangles {
        if smooth(a, b) {
            sets.union(a, b);
        }
    }
    let mut region_of_root = vec![u32::MAX; mesh.triangles.len()];
    let mut regions: Vec<Vec<u32>> = Vec::new();
    for t in 0..mesh.triangles.len() as u32 {
        if !mask[t as usize] {
            continue;
        }
        let root = sets.find(t) as usize;
        if region_of_root[root] == u32::MAX {
            region_of_root[root] = regions.len() as u32;
            regions.push(Vec::new());
        }
        regions[region_of_root[root] as usize].push(t);
    }
    let centroid = centroids(mesh);
    let mut local = vec![u32::MAX; mesh.triangles.len()];
    let mut totals = SurveyTotals {
        candidate_triangles: mask.iter().filter(|&&m| m).count(),
        regions: regions.len(),
        ..SurveyTotals::default()
    };
    let mut patches = Vec::new();
    for (index, region) in regions.iter().enumerate() {
        let pieces: Vec<Vec<u32>> = if region.len() <= options.max_patch_triangles {
            vec![region.clone()]
        } else {
            for (i, &t) in region.iter().enumerate() {
                local[t as usize] = i as u32;
            }
            // The smooth neighbours of every triangle with the cost of crossing to them.
            let mut lengths: Vec<f64> = Vec::new();
            let mut raw: Vec<Vec<(u32, f64, f64)>> = vec![Vec::new(); region.len()];
            for (i, &t) in region.iter().enumerate() {
                for &(edge, _) in &topology.sides[t as usize] {
                    let [x, y] = topology.edge_triangles[edge as usize];
                    let other = if x == t { y } else { x };
                    if local[other as usize] == u32::MAX || !smooth(t, other) {
                        continue;
                    }
                    let d = norm(sub(centroid[t as usize], centroid[other as usize]));
                    let bend = dot(normals[t as usize], normals[other as usize])
                        .clamp(-1.0, 1.0)
                        .acos()
                        .to_degrees();
                    raw[i].push((local[other as usize], d, bend));
                    lengths.push(d);
                }
            }
            lengths.sort_by(f64::total_cmp);
            let unit = lengths
                .get(lengths.len() / 2)
                .copied()
                .unwrap_or(1.0)
                .max(1e-300);
            let neighbours: Vec<Vec<(u32, f64)>> = raw
                .iter()
                .map(|list| {
                    list.iter()
                        .map(|&(o, d, bend)| (o, d / unit + bend))
                        .collect()
                })
                .collect();
            for &t in region {
                local[t as usize] = u32::MAX;
            }
            cut_by_shape(
                region,
                &neighbours,
                options.layout_radius,
                options.min_triangles,
            )
        };
        for piece in pieces {
            if piece.is_empty() {
                continue;
            }
            let faces = faces_of(analysis, &piece);
            totals.candidate_faces += faces;
            let study = study_patch(mesh, &piece, faces, options);
            let mut low = [f64::INFINITY; 3];
            let mut high = [f64::NEG_INFINITY; 3];
            for &t in &piece {
                for &v in &mesh.triangles[t as usize] {
                    let p = mesh.vertices[v as usize];
                    for k in 0..3 {
                        low[k] = low[k].min(f64::from(p[k]));
                        high[k] = high[k].max(f64::from(p[k]));
                    }
                }
            }
            totals.patches += 1;
            if let Outcome::Fitted(fit) = &study.outcome {
                totals.fitted += 1;
                totals.fitted_triangles += study.triangles;
                totals.fitted_faces += study.faces;
                totals.control_points += fit.total_control_points();
                totals.bytes_before += fit.bytes_before;
                totals.bytes_after += fit.bytes_after;
                totals.worst_vertex_distance =
                    totals.worst_vertex_distance.max(fit.checks.vertices.max);
                totals.worst_surface_to_mesh = totals
                    .worst_surface_to_mesh
                    .max(fit.checks.surface_to_mesh.max);
            }
            patches.push(SurveyPatch {
                region: index,
                first_triangle: piece[0],
                bounds: [low, high],
                study,
            });
        }
    }
    Ok(Survey { patches, totals })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nurbs::testing::bumped_plate;
    use crate::testutil::model_of;
    use crate::{FaceMode, analyse};

    fn analysis_of(nx: usize, ny: usize) -> Analysis {
        let triangles = bumped_plate(nx, ny, (40.0, 30.0), 0.6, 7);
        analyse(&model_of(&triangles), FaceMode::Aligned).expect("a valid solid")
    }

    fn describe(s: &Survey) -> String {
        let mut out = format!("{:?}\n", s.totals);
        for p in &s.patches {
            out += &format!(
                "region {} first {} tris {} faces {} loops {} outcome {:?}\n",
                p.region,
                p.first_triangle,
                p.study.triangles,
                p.study.faces,
                p.study.boundary_loops,
                p.study.outcome
            );
        }
        out
    }

    #[test]
    fn the_free_top_of_a_plate_is_one_fitted_patch() {
        let analysis = analysis_of(36, 27);
        let survey = survey(&analysis, &StudyOptions::default()).expect("a survey");
        let report = describe(&survey);
        let top = 2 * 36 * 27;
        let t = &survey.totals;
        // The walls and the bottom are flat faces of many triangles: not candidates.
        assert!(
            t.candidate_triangles >= top - 100 && t.candidate_triangles <= top + 100,
            "{report}"
        );
        assert!(t.fitted >= 1, "{report}");
        assert!(t.fitted_triangles >= top - 200, "{report}");
        assert!(t.worst_vertex_distance <= 1e-3, "{report}");
        // The surfaces are a small fraction of the triangles and the file loses most of its bytes.
        assert!(t.control_points * 4 < t.fitted_triangles, "{report}");
        assert!(t.bytes_after * 10 < t.bytes_before, "{report}");
        assert!(
            survey
                .patches
                .iter()
                .all(|p| p.bounds[0][0] < p.bounds[1][0])
        );
    }

    #[test]
    fn a_big_region_is_cut_by_shape_and_every_piece_is_fitted() {
        let analysis = analysis_of(90, 70);
        let options = StudyOptions {
            max_patch_triangles: 1500,
            ..StudyOptions::default()
        };
        let survey = survey(&analysis, &options).expect("a survey");
        let report = describe(&survey);
        let top = 2 * 90 * 70;
        let big: Vec<&SurveyPatch> = survey
            .patches
            .iter()
            .filter(|p| p.study.triangles >= 100)
            .collect();
        assert!(big.len() >= 4, "{report}");
        assert!(
            big.iter().map(|p| p.study.triangles).sum::<usize>() >= top - 400,
            "{report}"
        );
        assert!(
            big.iter()
                .all(|p| matches!(p.study.outcome, Outcome::Fitted(_))),
            "{report}"
        );
        // The same model gives the same survey.
        let again = super::survey(&analysis, &options).expect("a survey");
        assert_eq!(survey, again);
        // Patches are listed by region and then by their lowest triangle.
        assert!(
            survey
                .patches
                .windows(2)
                .all(|w| w[0].region <= w[1].region)
        );
    }

    /// The survey of the real-world models, one line each, to compare with `doc/nurbs-design.md`:
    /// `cargo test -p openstl-core --release nurbs::survey::tests::real_world -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads the real-world models (11 MB, 225,000 triangles at most): about a minute"]
    fn real_world_models_are_surveyed() {
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/real-world");
        for name in [
            "model-g.stl",
            "model-d.stl",
            "model-f.stl",
            "model-e.STL",
            "model-a.stl",
        ] {
            let mut model = crate::load(&folder.join(name)).expect("a model");
            if let Some(done) = crate::repair(&model) {
                model = done.model;
            }
            let analysis = analyse(&model, FaceMode::Aligned).expect("a valid solid");
            let started = std::time::Instant::now();
            let survey = survey(&analysis, &StudyOptions::default()).expect("a survey");
            let t = &survey.totals;
            println!(
                "{name}: {} candidate triangles, {} patches, {} fitted ({} triangles), {} control points, {} -> {} bytes, {:.1} s, skipped {:?}",
                t.candidate_triangles,
                t.patches,
                t.fitted,
                t.fitted_triangles,
                t.control_points,
                t.bytes_before,
                t.bytes_after,
                started.elapsed().as_secs_f64(),
                survey.skipped_by_reason()
            );
            assert!(t.worst_vertex_distance <= StudyOptions::default().tolerance);
        }
    }

    #[test]
    fn candidates_are_the_leftover_triangles_and_the_small_flat_faces() {
        let analysis = analysis_of(20, 15);
        let mask = candidates(&analysis, &StudyOptions::default());
        assert_eq!(mask.len(), analysis.mesh().triangles.len());
        let top = 2 * 20 * 15;
        let count = mask.iter().filter(|&&m| m).count();
        assert!(count >= top - 60 && count <= top + 60, "{count}");
        // With no limit on the size of a flat face every triangle counts.
        let every = StudyOptions {
            max_facet_triangles: usize::MAX,
            ..StudyOptions::default()
        };
        let all = candidates(&analysis, &every);
        assert!(all.iter().filter(|&&m| m).count() > count);
        // The faces a set of triangles stand for: one each when none is in a recognised face.
        let leftover: Vec<u32> = (0..mask.len() as u32)
            .filter(|&t| matches!(analysis.owner(t as usize), Owner::Patch(_)))
            .collect();
        assert_eq!(faces_of(&analysis, &leftover), leftover.len());
    }
}
