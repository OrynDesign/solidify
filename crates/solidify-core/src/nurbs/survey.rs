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
use std::collections::{BTreeMap, BinaryHeap};

use super::boundary::Plane;
use super::study::{Outcome, PatchStudy, StudyOptions, study_patch_across};
use crate::inspect::{FaceKind, Geometry, Owner};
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
    /// Its triangles (numbers of triangles of the mesh), in ascending order.
    pub triangles: Vec<u32>,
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
    /// The outlines of the fitted patches, edge by edge: how many edges there are, and how many of them are on
    /// a curve (against a flat face that cuts the surface), are chords within the tolerance already, are
    /// against a flat face but nearly tangent to it, are against one where the cut was not found, or are
    /// against anything else (see [`BoundaryStudy`](super::BoundaryStudy)).
    pub outline_edges: [usize; 6],
    /// The control points of the curves of those outlines.
    pub curve_points: usize,
    /// The largest distance from the surface of a chord against a flat face (today), of an edge against one
    /// after the cuts, of a curve, of a chord against a flat face that stays, and of a chord against anything
    /// else.
    pub outline_worst: [f64; 5],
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
                let name = skip.name();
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

/// The longest edge of every triangle of `mesh`.
fn longest_edges(mesh: &Mesh) -> Vec<f64> {
    mesh.triangles
        .iter()
        .map(|t| {
            let p = |k: usize| mesh.vertices[t[k] as usize].map(f64::from);
            let d = |a: usize, b: usize| norm(sub(p(a), p(b)));
            d(0, 1).max(d(1, 2)).max(d(2, 0))
        })
        .collect()
}

/// The flat faces (of `faces`) that are too long for the facets of the region they lie in. `region[t]` is the smooth region of
/// triangle `t` (`u32::MAX` if it is no candidate), `face[t]` the flat face it belongs to (`u32::MAX` if it is loose) and
/// `long[t]` its longest edge. A face is too long when one of its triangles is more than `scale` times the median longest edge
/// of the loose triangles of its region (of all its candidates where the region has fewer loose ones than `min_loose`: the
/// median of a handful says nothing about the facets). The ratio is between lengths of one mesh, so it does not change with
/// the size of the part or with how finely it is meshed.
fn oversized_faces(
    region: &[u32],
    face: &[u32],
    long: &[f64],
    faces: usize,
    min_loose: usize,
    scale: f64,
) -> Vec<bool> {
    let median = |mut edges: Vec<f64>| {
        edges.sort_by(f64::total_cmp);
        edges[edges.len() / 2]
    };
    let mut loose: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
    let mut all: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
    for (t, &r) in region.iter().enumerate().filter(|(_, r)| **r != u32::MAX) {
        all.entry(r).or_default().push(long[t]);
        if face[t] == u32::MAX {
            loose.entry(r).or_default().push(long[t]);
        }
    }
    let typical: BTreeMap<u32, f64> = all
        .into_iter()
        .map(|(r, every)| {
            let own = loose.remove(&r).filter(|l| l.len() >= min_loose);
            (r, median(own.unwrap_or(every)))
        })
        .collect();
    let mut big = vec![false; faces];
    for (t, &r) in region.iter().enumerate().filter(|(_, r)| **r != u32::MAX) {
        if face[t] != u32::MAX && long[t] > scale * typical[&r] {
            big[face[t] as usize] = true;
        }
    }
    big
}

/// The smooth regions of the triangles of `mask`: those joined across the edges that do not bend sharply.
fn smooth_regions(
    topology: &Topology,
    shape: &Shape,
    mask: &[bool],
    options: &StudyOptions,
) -> DisjointSets {
    let cosine = options.crease_degrees.to_radians().cos();
    let mut sets = DisjointSets::new(mask.len());
    for &[a, b] in &topology.edge_triangles {
        if mask[a as usize]
            && mask[b as usize]
            && dot(shape.normals[a as usize], shape.normals[b as usize]) >= cosine
        {
            sets.union(a, b);
        }
    }
    sets
}

/// The flat faces that [`candidates`] counts as facets but that are walls: too long for the facets of their region
/// ([`StudyOptions::max_facet_scale`]). A writer that cannot make a face of a patch tries it again without them.
pub(crate) fn wall_faces(
    analysis: &Analysis,
    topology: &Topology,
    options: &StudyOptions,
) -> Vec<bool> {
    let mesh = analysis.mesh();
    let mask = candidates(analysis, options);
    let mut sets = smooth_regions(topology, &Shape::of(mesh), &mask, options);
    let region: Vec<u32> = (0..mask.len())
        .map(|t| {
            if mask[t] {
                sets.find(t as u32)
            } else {
                u32::MAX
            }
        })
        .collect();
    let face: Vec<u32> = (0..mask.len())
        .map(|t| match analysis.owner(t) {
            Owner::Face(i) => i as u32,
            Owner::Patch(_) => u32::MAX,
        })
        .collect();
    oversized_faces(
        &region,
        &face,
        &longest_edges(mesh),
        analysis.faces().len(),
        options.min_triangles,
        options.max_facet_scale,
    )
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
struct Frontier {
    distance: f64,
    node: u32,
}

impl PartialEq for Frontier {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Frontier {}

impl PartialOrd for Frontier {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Frontier {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .distance
            .total_cmp(&self.distance)
            .then(other.node.cmp(&self.node))
    }
}

/// How far a piece may reach from its seed when a region is cut.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Reach {
    /// In the cost of the cut: crossing a triangle costs one, and bending by a degree costs one.
    Cost(f64),
    /// This fraction of the distance from the first seed to the farthest triangle of the region: the region is cut into
    /// pieces about that much smaller.
    Fraction(f64),
}

/// Cuts a smooth region (triangles in ascending order, joined by the edges that
/// `smooth_neighbours` lists) into pieces by shape; the triangles of every piece, each in
/// ascending order, the pieces in the order of their seeds.
fn cut_by_shape(
    region: &[u32],
    neighbours: &[Vec<(u32, f64)>],
    reach: Reach,
    min_triangles: usize,
) -> Vec<Vec<u32>> {
    let n = region.len();
    let mut distance = vec![f64::INFINITY; n];
    let mut label = vec![u32::MAX; n];
    let mut seeds: Vec<u32> = Vec::new();
    let mut heap: BinaryHeap<Frontier> = BinaryHeap::new();
    let limit = (n / min_triangles.max(1)).max(1);
    let mut seed = 0u32;
    let mut radius = match reach {
        Reach::Cost(radius) => radius,
        Reach::Fraction(_) => f64::INFINITY,
    };
    loop {
        let k = seeds.len() as u32;
        seeds.push(seed);
        distance[seed as usize] = 0.0;
        label[seed as usize] = k;
        heap.push(Frontier {
            distance: 0.0,
            node: seed,
        });
        while let Some(Frontier { distance: d, node }) = heap.pop() {
            if d > distance[node as usize] {
                continue;
            }
            for &(other, w) in &neighbours[node as usize] {
                let nd = d + w;
                if nd < distance[other as usize] {
                    distance[other as usize] = nd;
                    label[other as usize] = k;
                    heap.push(Frontier {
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
        if let (Reach::Fraction(fraction), 1) = (reach, seeds.len()) {
            radius = fraction * far_distance;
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

/// What the cut of a region by shape needs of every triangle of the mesh.
pub(crate) struct Shape {
    normals: Vec<[f64; 3]>,
    centroids: Vec<[f64; 3]>,
}

impl Shape {
    /// The unit normals and the centroids of the triangles of `mesh`.
    pub(crate) fn of(mesh: &Mesh) -> Shape {
        Shape {
            normals: unit_normals(mesh),
            centroids: centroids(mesh),
        }
    }
}

/// Cuts `region` (a smooth region or a piece of one, triangles in ascending order) into pieces by shape, as far as
/// `reach` says; the triangles of every piece in ascending order.
pub(crate) fn cut_region(
    topology: &Topology,
    shape: &Shape,
    region: &[u32],
    options: &StudyOptions,
    reach: Reach,
) -> Vec<Vec<u32>> {
    let cosine = options.crease_degrees.to_radians().cos();
    let (normals, centroid) = (&shape.normals, &shape.centroids);
    // The smooth neighbours of every triangle with the cost of crossing to them.
    let mut lengths: Vec<f64> = Vec::new();
    let mut raw: Vec<Vec<(u32, f64, f64)>> = vec![Vec::new(); region.len()];
    for (i, &t) in region.iter().enumerate() {
        for &(edge, _) in &topology.sides[t as usize] {
            let [x, y] = topology.edge_triangles[edge as usize];
            let other = if x == t { y } else { x };
            let Ok(at) = region.binary_search(&other) else {
                continue;
            };
            if dot(normals[t as usize], normals[other as usize]) < cosine {
                continue;
            }
            let d = norm(sub(centroid[t as usize], centroid[other as usize]));
            let bend = dot(normals[t as usize], normals[other as usize])
                .clamp(-1.0, 1.0)
                .acos()
                .to_degrees();
            raw[i].push((at as u32, d, bend));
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
    cut_by_shape(region, &neighbours, reach, options.min_triangles)
}

/// The pieces of a cut with every flat face of a few triangles (a candidate: the facet of a curved surface) wholly in
/// one of them, the one that holds most of its triangles: a face of the file can be in one patch only. Empty pieces are
/// gone.
pub(crate) fn claim_faces(analysis: &Analysis, pieces: Vec<Vec<u32>>) -> Vec<Vec<u32>> {
    let mut counts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (k, piece) in pieces.iter().enumerate() {
        for &t in piece {
            if let Owner::Face(i) = analysis.owner(t as usize) {
                counts.entry(i).or_insert_with(|| vec![0; pieces.len()])[k] += 1;
            }
        }
    }
    // The first piece on a tie.
    let owner: BTreeMap<usize, usize> = counts
        .iter()
        .map(|(&face, held)| {
            let most = held.iter().copied().max().unwrap_or(0);
            (face, held.iter().position(|&n| n == most).unwrap_or(0))
        })
        .collect();
    let mut claimed: Vec<Vec<u32>> = vec![Vec::new(); pieces.len()];
    for (k, piece) in pieces.iter().enumerate() {
        for &t in piece {
            match analysis.owner(t as usize) {
                Owner::Face(i) => claimed[owner[&i]].push(t),
                Owner::Patch(_) => claimed[k].push(t),
            }
        }
    }
    for piece in &mut claimed {
        piece.sort_unstable();
    }
    claimed.retain(|piece| !piece.is_empty());
    claimed
}

/// The patches of the free-form regions of `analysis`: the smooth region each belongs to and its triangles
/// in ascending order, region by region; the number of candidate triangles and of regions.
pub(crate) fn layout(
    analysis: &Analysis,
    topology: &Topology,
    options: &StudyOptions,
) -> (Vec<(usize, Vec<u32>)>, usize, usize) {
    let mesh = analysis.mesh();
    let mask = candidates(analysis, options);
    let shape = Shape::of(mesh);
    let mut sets = smooth_regions(topology, &shape, &mask, options);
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
    let mut patches = Vec::new();
    for (index, region) in regions.iter().enumerate() {
        let pieces: Vec<Vec<u32>> = if region.len() <= options.max_patch_triangles {
            vec![region.clone()]
        } else {
            let reach = Reach::Cost(options.layout_radius);
            claim_faces(
                analysis,
                cut_region(topology, &shape, region, options, reach),
            )
        };
        patches.extend(
            pieces
                .into_iter()
                .filter(|piece| !piece.is_empty())
                .map(|piece| (index, piece)),
        );
    }
    let candidate_triangles = mask.iter().filter(|&&m| m).count();
    (patches, candidate_triangles, regions.len())
}

/// The plane of every recognised flat face that is no candidate (the facets of a curved surface are no faces to
/// cut against), in the frame of the mesh.
pub(crate) fn plane_faces(analysis: &Analysis, options: &StudyOptions) -> Vec<Option<Plane>> {
    (0..analysis.faces().len())
        .map(|i| {
            (analysis.faces()[i].triangles > options.max_facet_triangles)
                .then(|| plane_of(analysis, i))
                .flatten()
        })
        .collect()
}

/// The plane of face `face` of `analysis` if it is flat, in the frame of the mesh.
pub(crate) fn plane_of(analysis: &Analysis, face: usize) -> Option<Plane> {
    let shift = analysis.mesh().offset;
    match analysis.faces()[face].geometry {
        Geometry::Plane { normal, offset } => Some(Plane {
            point: normal.map(|c| c * (offset - dot(normal, shift))),
            normal,
        }),
        _ => None,
    }
}

/// The flat face across every edge of the outline of `piece` that has one, as a function of the edge (the
/// mesh vertices it runs from and to, in the direction the piece runs along it).
pub(crate) fn faces_across(
    analysis: &Analysis,
    topology: &Topology,
    piece: &[u32],
    planes: &[Option<Plane>],
) -> impl Fn(u32, u32) -> Option<(usize, Plane)> {
    let mesh = analysis.mesh();
    let mut sides: Vec<(u32, u32, usize)> = Vec::new();
    for &t in piece {
        let corners = mesh.triangles[t as usize];
        for (k, &(edge, _)) in topology.sides[t as usize].iter().enumerate() {
            let [x, y] = topology.edge_triangles[edge as usize];
            let other = if x == t { y } else { x };
            if piece.binary_search(&other).is_err()
                && let Owner::Face(i) = analysis.owner(other as usize)
                && planes[i].is_some()
            {
                sides.push((corners[k], corners[(k + 1) % 3], i));
            }
        }
    }
    sides.sort_unstable();
    move |from, to| {
        let at = sides
            .binary_search_by_key(&(from, to), |&(a, b, _)| (a, b))
            .ok()?;
        let face = sides[at].2;
        Some((face, planes[face]?))
    }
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
    let (pieces, candidate_triangles, regions) = layout(analysis, &topology, options);
    let mut totals = SurveyTotals {
        candidate_triangles,
        regions,
        ..SurveyTotals::default()
    };
    let planes = plane_faces(analysis, options);
    // Without the fit the study stops at its first test (fewer triangles than this are not fitted), so no patch is fitted; the
    // layout above has used the real value.
    let fitting = StudyOptions {
        min_triangles: if options.fit_patches {
            options.min_triangles
        } else {
            usize::MAX
        },
        ..*options
    };
    let mut patches = Vec::new();
    for (index, piece) in pieces {
        let faces = faces_of(analysis, &piece);
        totals.candidate_faces += faces;
        let study = {
            let across = faces_across(analysis, &topology, &piece, &planes);
            study_patch_across(mesh, &piece, faces, &fitting, Some(&across))
        };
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
            if let Some(b) = &fit.boundary {
                for (sum, n) in totals
                    .outline_edges
                    .iter_mut()
                    .zip([b.edges, b.cut, b.close, b.tangent, b.failed, b.other])
                {
                    *sum += n;
                }
                totals.curve_points += b.curve_points;
                for (worst, x) in totals.outline_worst.iter_mut().zip([
                    b.chords_max,
                    b.after_max,
                    b.cut_max,
                    b.kept_max,
                    b.other_max,
                ]) {
                    *worst = worst.max(x);
                }
            }
        }
        patches.push(SurveyPatch {
            region: index,
            first_triangle: piece[0],
            bounds: [low, high],
            study,
            triangles: piece,
        });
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
    fn the_outline_of_the_top_of_a_plate_is_cut_where_the_walls_meet_it() {
        // The top meets four walls, which are flat faces with many triangles: every edge of the outline is
        // against a plane. The chords leave the surface by the sag of the facets (1e-2 on this plate); where
        // that is more than the tolerance the edge is a curve, and nothing is left but the ends of the
        // curves, which are mesh vertices.
        let analysis = analysis_of(36, 27);
        let survey = survey(&analysis, &StudyOptions::default()).expect("a survey");
        let t = &survey.totals;
        let [edges, cut, close, tangent, failed, other] = t.outline_edges;
        assert_eq!(edges, 2 * (36 + 27), "{t:?}");
        assert_eq!((tangent, failed, other), (0, 0, 0), "{t:?}");
        assert_eq!(cut + close, edges, "{t:?}");
        assert!(cut >= edges / 2, "{t:?}");
        let [chords, after, curves, kept, elsewhere] = t.outline_worst;
        assert!(chords > 5e-3, "{chords}");
        assert!(
            after < 5e-4 && curves < 5e-4 && kept < 1e-3 && elsewhere == 0.0,
            "{t:?}"
        );
        // About a control point to an edge.
        assert!(t.curve_points >= cut && t.curve_points < 3 * cut, "{t:?}");
        // Every fitted patch has its outline studied, and a study that is not asked for has none.
        assert!(survey.patches.iter().all(|p| match &p.study.outcome {
            Outcome::Fitted(f) => f.boundary.is_some(),
            Outcome::Skipped(_) => true,
        }));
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

    #[test]
    fn a_region_is_cut_into_pieces_by_a_fraction_of_its_reach() {
        let analysis = analysis_of(40, 30);
        let options = StudyOptions::default();
        let topology = Topology::build(analysis.mesh()).expect("a closed mesh");
        let shape = Shape::of(analysis.mesh());
        let (patches, _, _) = layout(&analysis, &topology, &options);
        let (_, region) = patches
            .iter()
            .max_by_key(|(_, p)| p.len())
            .expect("a patch");
        let pieces = cut_region(&topology, &shape, region, &options, Reach::Fraction(0.5));
        assert!(pieces.len() >= 2, "{}", pieces.len());
        // They share the region out: each in ascending order, none in two.
        assert!(pieces.iter().all(|p| p.windows(2).all(|w| w[0] < w[1])));
        let mut all: Vec<u32> = pieces.concat();
        all.sort_unstable();
        assert_eq!(&all, region);
        // A reach longer than the region leaves it whole.
        let whole = cut_region(&topology, &shape, region, &options, Reach::Fraction(1.5));
        assert_eq!(whole.len(), 1);
        assert_eq!(&whole[0], region);
    }

    #[test]
    fn a_flat_face_goes_wholly_to_the_piece_that_holds_most_of_it() {
        let analysis = analysis_of(20, 15);
        let (face, triangles) = (0..analysis.faces().len())
            .map(|i| {
                let t: Vec<u32> = (0..analysis.mesh().triangles.len() as u32)
                    .filter(|&t| matches!(analysis.owner(t as usize), Owner::Face(f) if f == i))
                    .collect();
                (i, t)
            })
            .find(|(_, t)| t.len() >= 4)
            .expect("a face of four triangles");
        // Two against the rest: the rest hold more of it.
        let pieces = vec![triangles[..2].to_vec(), triangles[2..].to_vec()];
        let claimed = claim_faces(&analysis, pieces);
        assert_eq!(claimed.len(), 1, "{face}");
        assert_eq!(claimed[0], triangles);
        // The same number in each: the first piece takes it.
        let even = &triangles[..triangles.len() / 2 * 2];
        let tie = vec![
            even[..even.len() / 2].to_vec(),
            even[even.len() / 2..].to_vec(),
        ];
        let claimed = claim_faces(&analysis, tie);
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0], even);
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

    /// The ratio that a flat face needs over its facets to be a wall.
    fn scale() -> f64 {
        StudyOptions::default().max_facet_scale
    }

    /// Three regions as `oversized_faces` is given them, `k` being the scale: 40 loose facets of edge about one and two flat faces of
    /// two triangles (face 0: edges three quarters of `k` times the facets', face 1: five quarters); 30 loose facets a tenth the
    /// size and a flat face of three quarters of `k` times theirs (face 2); and a region of flat faces alone (faces 3 and 4, one of
    /// them three quarters of `k` times the other).
    fn three_regions(unit: f64, k: f64) -> (Vec<u32>, Vec<u32>, Vec<f64>) {
        let (mut region, mut face, mut long) = (Vec::new(), Vec::new(), Vec::new());
        let mut add = |r: u32, f: u32, l: f64, n: usize| {
            for j in 0..n {
                region.push(r);
                face.push(f);
                long.push(l * (1.0 + 0.1 * (j % 3) as f64 - 0.1) * unit);
            }
        };
        add(0, u32::MAX, 1.0, 40);
        add(0, 0, 0.75 * k, 2);
        add(0, 1, 1.25 * k, 2);
        add(1, u32::MAX, 0.1, 30);
        add(1, 2, 0.075 * k, 2);
        add(2, 3, 2.0, 6);
        add(2, 4, 1.5 * k, 2);
        add(u32::MAX, u32::MAX, 50.0, 3); // not candidates
        (region, face, long)
    }

    #[test]
    fn a_flat_face_longer_than_the_facets_of_its_region_by_the_scale_is_a_wall() {
        let (region, face, long) = three_regions(1.0, scale());
        let big = oversized_faces(&region, &face, &long, 5, 20, scale());
        // Face 1 is over the scale times the facets (a wall), face 0 under it (a facet), face 2 the same under it with the facets
        // of its own region, which are ten times smaller than the others (a facet); the region of flat faces alone has no facets to
        // compare with and goes by the median of its own: the six-triangle face is the typical one, the other is under the scale.
        assert_eq!(big, [false, true, false, false, false], "{big:?}");
        // A ratio just over one turns every face that is longer than the median of its region.
        let all = oversized_faces(&region, &face, &long, 5, 20, 1.2);
        assert_eq!(all, [true, true, true, false, true], "{all:?}");
    }

    #[test]
    fn what_makes_a_flat_face_a_wall_does_not_change_with_the_size_of_the_part() {
        let (region, face, long) = three_regions(1.0, scale());
        let reference = oversized_faces(&region, &face, &long, 5, 20, scale());
        for unit in [0.1, 10.0, 1e-3, 1e3] {
            let (r, f, l) = three_regions(unit, scale());
            assert_eq!(
                oversized_faces(&r, &f, &l, 5, 20, scale()),
                reference,
                "{unit}"
            );
        }
        // A mesh cut twice as fine, the flat faces as they were, makes them walls: the facets are the measure.
        let finer: Vec<f64> = long
            .iter()
            .zip(&face)
            .map(|(&l, &f)| if f == u32::MAX { 0.5 * l } else { l })
            .collect();
        let big = oversized_faces(&region, &face, &finer, 5, 20, scale());
        assert_eq!(big[..3], [true, true, true], "{big:?}");
    }

    #[test]
    fn a_plate_with_no_flat_face_among_its_facets_has_no_wall() {
        let analysis = analysis_of(36, 27);
        let topology = Topology::build(analysis.mesh()).expect("a closed mesh");
        let walls = wall_faces(&analysis, &topology, &StudyOptions::default());
        assert_eq!(walls.len(), analysis.faces().len());
        assert!(!walls.contains(&true));
    }
}
