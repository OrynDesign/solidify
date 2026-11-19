// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Mesh validation: the facts a CAD converter needs before it can trust a mesh.
//!
//! [`analyze`] derives connectivity from the welded [`Mesh`] and reports size,
//! area, volume and every topological defect that would stop the mesh from
//! becoming a valid solid (holes, flipped triangles, non-manifold edges...).

use std::fmt;

use crate::Mesh;

/// A triangle is numerically degenerate when its area is below this fraction
/// of the square of its longest edge (about the precision of an `f32`).
pub(crate) const DEGENERATE_RATIO: f64 = 1e-7;

/// Findings about a mesh, produced by [`analyze`].
#[derive(Debug, Clone, PartialEq)]
pub struct MeshReport {
    /// Number of triangles.
    pub triangles: usize,
    /// Number of unique (welded) vertices.
    pub vertices: usize,
    /// Triangles with a repeated corner or numerically zero area.
    pub degenerate_triangles: usize,
    /// Smallest corner of the bounding box.
    pub bounds_min: [f64; 3],
    /// Largest corner of the bounding box.
    pub bounds_max: [f64; 3],
    /// Total surface area.
    pub surface_area: f64,
    /// Enclosed volume, positive when the normals point outward.
    /// Only meaningful for a closed mesh.
    pub signed_volume: f64,
    /// Edges used by a single triangle: the surface has holes there.
    pub boundary_edges: usize,
    /// Edges shared by more than two triangles.
    pub non_manifold_edges: usize,
    /// Edges whose two triangles run along it in the same direction, meaning
    /// one of them is flipped.
    pub inconsistent_edges: usize,
    /// Number of separate edge-connected pieces.
    pub shells: usize,
}

impl MeshReport {
    /// Bounding box extent along X, Y and Z.
    pub fn size(&self) -> [f64; 3] {
        std::array::from_fn(|i| self.bounds_max[i] - self.bounds_min[i])
    }

    /// True when every edge is shared by exactly two triangles.
    pub fn is_closed(&self) -> bool {
        self.boundary_edges == 0 && self.non_manifold_edges == 0
    }

    /// True when neighbouring triangles agree on which side is "outside".
    pub fn is_consistently_oriented(&self) -> bool {
        self.inconsistent_edges == 0
    }

    /// True when the mesh is closed and consistent but the normals point inward.
    pub fn is_inverted(&self) -> bool {
        self.is_closed() && self.is_consistently_oriented() && self.signed_volume < 0.0
    }

    /// True when the mesh bounds a well-defined solid.
    pub fn is_valid_solid(&self) -> bool {
        self.is_closed() && self.is_consistently_oriented() && self.signed_volume > 0.0
    }

    /// Everything wrong with the mesh, as data a user interface can word in any
    /// language (empty when fine).
    pub fn issues(&self) -> Vec<Issue> {
        let mut out = Vec::new();
        if self.boundary_edges > 0 {
            out.push(Issue::BoundaryEdges(self.boundary_edges));
        }
        if self.non_manifold_edges > 0 {
            out.push(Issue::NonManifoldEdges(self.non_manifold_edges));
        }
        if self.inconsistent_edges > 0 {
            out.push(Issue::InconsistentEdges(self.inconsistent_edges));
        }
        if self.is_inverted() {
            out.push(Issue::Inverted);
        }
        if self.degenerate_triangles > 0 {
            out.push(Issue::DegenerateTriangles(self.degenerate_triangles));
        }
        out
    }

    /// [`issues`](Self::issues) as English sentences (empty when fine).
    pub fn problems(&self) -> Vec<String> {
        self.issues().iter().map(ToString::to_string).collect()
    }
}

/// A defect found in a mesh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Issue {
    /// Edges used by a single triangle: the surface has holes.
    BoundaryEdges(usize),
    /// Edges shared by more than two triangles.
    NonManifoldEdges(usize),
    /// Edges whose two triangles run along them the same way: flipped triangles.
    InconsistentEdges(usize),
    /// The mesh is closed and consistent but its normals point inward.
    Inverted,
    /// Triangles with a repeated corner or numerically zero area.
    DegenerateTriangles(usize),
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Issue::BoundaryEdges(n) => write!(
                f,
                "{n} boundary edges: the surface has holes and is not watertight"
            ),
            Issue::NonManifoldEdges(n) => {
                write!(
                    f,
                    "{n} non-manifold edges shared by more than two triangles"
                )
            }
            Issue::InconsistentEdges(n) => write!(
                f,
                "{n} edges with inconsistent orientation: some triangles are flipped"
            ),
            Issue::Inverted => f.write_str("normals point inward (the volume is negative)"),
            Issue::DegenerateTriangles(n) => write!(f, "{n} degenerate triangles (zero area)"),
        }
    }
}

impl fmt::Display for MeshReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [x, y, z] = self.size();
        writeln!(f, "Triangles     : {}", self.triangles)?;
        writeln!(f, "Vertices      : {}", self.vertices)?;
        writeln!(
            f,
            "Bounding box  : {} x {} x {} (in the units of the file)",
            format_number(x),
            format_number(y),
            format_number(z)
        )?;
        writeln!(f, "Surface area  : {}", format_number(self.surface_area))?;
        writeln!(f, "Volume        : {}", format_number(self.signed_volume))?;
        writeln!(f, "Shells        : {}", self.shells)?;
        writeln!(
            f,
            "Watertight    : {}",
            if self.is_closed() { "yes" } else { "no" }
        )?;
        write!(
            f,
            "Orientation   : {}",
            if self.is_consistently_oriented() {
                "consistent"
            } else {
                "inconsistent"
            }
        )
    }
}

/// Formats a number with up to six decimals and no trailing zeros, as the
/// report does (`2.5`, `12`, `0.333333`).
pub fn format_number(value: f64) -> String {
    let s = format!("{value:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// One use of an undirected edge by a triangle.
#[derive(Clone, Copy)]
struct EdgeUse {
    /// `(low vertex << 32) | high vertex`.
    key: u64,
    triangle: u32,
    /// True when the triangle runs from the low vertex to the high one.
    forward: bool,
}

/// Analyses `mesh` and reports its size and topological defects.
pub fn analyze(mesh: &Mesh) -> MeshReport {
    let (bounds_min, bounds_max) = bounds(mesh);
    // Work relative to the centre of the box: the volume formula adds up terms
    // of size (distance from origin)^3, which would cancel catastrophically for
    // a model far from the origin.
    let origin: [f64; 3] = std::array::from_fn(|i| (bounds_min[i] + bounds_max[i]) * 0.5);

    let mut report = MeshReport {
        triangles: mesh.triangle_count(),
        vertices: mesh.vertex_count(),
        degenerate_triangles: 0,
        bounds_min,
        bounds_max,
        surface_area: 0.0,
        signed_volume: 0.0,
        boundary_edges: 0,
        non_manifold_edges: 0,
        inconsistent_edges: 0,
        shells: 0,
    };

    let mut edges: Vec<EdgeUse> = Vec::with_capacity(mesh.triangles.len() * 3);
    let mut volume6 = 0.0;
    for (index, &[a, b, c]) in mesh.triangles.iter().enumerate() {
        let collapsed = a == b || b == c || c == a;
        let p = [a, b, c].map(|i| mesh.vertices[i as usize].map(f64::from));

        let (u, v) = (sub(p[1], p[0]), sub(p[2], p[0]));
        let cross_len = norm(cross(u, v));
        let longest2 = dot(u, u).max(dot(v, v)).max({
            let w = sub(p[2], p[1]);
            dot(w, w)
        });
        report.surface_area += 0.5 * cross_len;
        let (pa, pb, pc) = (sub(p[0], origin), sub(p[1], origin), sub(p[2], origin));
        volume6 += dot(pa, cross(pb, pc));

        if collapsed || cross_len <= DEGENERATE_RATIO * longest2 {
            report.degenerate_triangles += 1;
        }
        if collapsed {
            continue; // not a real face: it contributes no edges
        }
        for (from, to) in [(a, b), (b, c), (c, a)] {
            let (low, high, forward) = if from < to {
                (from, to, true)
            } else {
                (to, from, false)
            };
            edges.push(EdgeUse {
                key: (u64::from(low) << 32) | u64::from(high),
                triangle: index as u32,
                forward,
            });
        }
    }
    report.signed_volume = volume6 / 6.0;

    // Group the uses of each edge and join the triangles that share one.
    edges.sort_unstable_by_key(|e| e.key);
    let mut shells = DisjointSets::new(mesh.triangles.len());
    for group in edges.chunk_by(|x, y| x.key == y.key) {
        match group {
            [_] => report.boundary_edges += 1,
            [first, second] => {
                if first.forward == second.forward {
                    report.inconsistent_edges += 1;
                }
                shells.union(first.triangle, second.triangle);
            }
            [first, rest @ ..] => {
                report.non_manifold_edges += 1;
                for other in rest {
                    shells.union(first.triangle, other.triangle);
                }
            }
            [] => unreachable!("chunk_by never yields empty groups"),
        }
    }
    report.shells = mesh
        .triangles
        .iter()
        .enumerate()
        .filter(|&(i, &[a, b, c])| a != b && b != c && c != a && shells.find(i as u32) == i as u32)
        .count();
    report
}

fn bounds(mesh: &Mesh) -> ([f64; 3], [f64; 3]) {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for vertex in &mesh.vertices {
        for axis in 0..3 {
            let c = f64::from(vertex[axis]);
            min[axis] = min[axis].min(c);
            max[axis] = max[axis].max(c);
        }
    }
    if mesh.vertices.is_empty() {
        return ([0.0; 3], [0.0; 3]);
    }
    (min, max)
}

pub(crate) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// Union-find with path halving.
pub(crate) struct DisjointSets {
    parent: Vec<u32>,
}

impl DisjointSets {
    pub(crate) fn new(len: usize) -> Self {
        Self {
            parent: (0..len as u32).collect(),
        }
    }

    pub(crate) fn find(&mut self, mut x: u32) -> u32 {
        while self.parent[x as usize] != x {
            let grandparent = self.parent[self.parent[x as usize] as usize];
            self.parent[x as usize] = grandparent;
            x = grandparent;
        }
        x
    }

    pub(crate) fn union(&mut self, a: u32, b: u32) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.parent[rb as usize] = ra;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MeshBuilder;
    use crate::testutil::unit_cube;

    type Tri = [[f32; 3]; 3];

    fn mesh_of(triangles: &[Tri]) -> Mesh {
        let mut b = MeshBuilder::new();
        for t in triangles {
            b.push_triangle(*t);
        }
        b.finish()
    }

    fn shifted(tris: &[Tri], by: [f32; 3]) -> Vec<Tri> {
        tris.iter()
            .map(|t| t.map(|v| [v[0] + by[0], v[1] + by[1], v[2] + by[2]]))
            .collect()
    }

    #[test]
    fn unit_cube_is_a_valid_solid() {
        let r = analyze(&mesh_of(&unit_cube()));
        assert_eq!((r.triangles, r.vertices, r.shells), (12, 8, 1));
        assert!(r.is_closed() && r.is_consistently_oriented() && r.is_valid_solid());
        assert!((r.signed_volume - 1.0).abs() < 1e-12);
        assert!((r.surface_area - 6.0).abs() < 1e-12);
        assert_eq!(r.size(), [1.0, 1.0, 1.0]);
        assert_eq!(r.degenerate_triangles, 0);
        assert!(r.problems().is_empty());
    }

    #[test]
    fn volume_is_exact_far_from_the_origin() {
        let far = shifted(&unit_cube(), [1.0e6, -2.0e6, 3.0e6]);
        let r = analyze(&mesh_of(&far));
        assert!((r.signed_volume - 1.0).abs() < 1e-9, "{}", r.signed_volume);
    }

    #[test]
    fn inverted_cube_is_detected() {
        let flipped: Vec<Tri> = unit_cube().iter().map(|t| [t[0], t[2], t[1]]).collect();
        let r = analyze(&mesh_of(&flipped));
        assert!(r.is_closed() && r.is_consistently_oriented());
        assert!(r.is_inverted() && !r.is_valid_solid());
        assert!((r.signed_volume + 1.0).abs() < 1e-12);
        assert!(r.problems().iter().any(|p| p.contains("inward")));
    }

    #[test]
    fn missing_face_shows_up_as_boundary_edges() {
        let mut tris = unit_cube();
        tris.truncate(10); // drop the two triangles of the last face
        let r = analyze(&mesh_of(&tris));
        assert_eq!(r.boundary_edges, 4);
        assert!(!r.is_closed() && !r.is_valid_solid());
        assert!(r.problems()[0].contains("holes"));
    }

    #[test]
    fn one_flipped_triangle_breaks_orientation_but_not_closure() {
        let mut tris = unit_cube();
        tris[0] = [tris[0][0], tris[0][2], tris[0][1]];
        let r = analyze(&mesh_of(&tris));
        assert!(r.is_closed());
        assert_eq!(r.inconsistent_edges, 3);
        assert!(!r.is_consistently_oriented() && !r.is_valid_solid());
    }

    #[test]
    fn separate_cubes_count_as_two_shells() {
        let mut tris = unit_cube();
        tris.extend(shifted(&unit_cube(), [5.0, 0.0, 0.0]));
        let r = analyze(&mesh_of(&tris));
        assert_eq!((r.shells, r.vertices, r.triangles), (2, 16, 24));
        assert!((r.signed_volume - 2.0).abs() < 1e-12);
    }

    #[test]
    fn three_triangles_on_one_edge_are_non_manifold() {
        let tris: [Tri; 3] = [
            [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            [[0., 0., 0.], [1., 0., 0.], [0., -1., 0.]],
            [[0., 0., 0.], [1., 0., 0.], [0., 0., 1.]],
        ];
        let r = analyze(&mesh_of(&tris));
        assert_eq!(r.non_manifold_edges, 1);
        assert_eq!(r.boundary_edges, 6);
        assert_eq!(r.shells, 1);
    }

    #[test]
    fn degenerate_triangles_are_counted() {
        let mut tris = unit_cube();
        tris.push([[9., 9., 9.], [9., 9., 9.], [10., 9., 9.]]); // repeated corner
        tris.push([[20., 0., 0.], [21., 0., 0.], [22., 0., 0.]]); // collinear
        let r = analyze(&mesh_of(&tris));
        assert_eq!(r.degenerate_triangles, 2);
        assert!(r.problems().iter().any(|p| p.contains("degenerate")));
        // The collapsed triangle has no edges and the collinear one is its own shell.
        assert_eq!(r.shells, 2);
    }

    #[test]
    fn empty_mesh_does_not_panic() {
        let r = analyze(&Mesh::default());
        assert_eq!((r.triangles, r.vertices, r.shells), (0, 0, 0));
        assert_eq!(r.size(), [0.0; 3]);
    }

    #[test]
    fn display_summarises_the_mesh() {
        let text = analyze(&mesh_of(&unit_cube())).to_string();
        assert!(text.contains("Triangles     : 12"), "{text}");
        assert!(text.contains("1 x 1 x 1"), "{text}");
        assert!(text.contains("Watertight    : yes"), "{text}");
        assert!(text.contains("Volume        : 1\n"), "{text}");
    }

    #[test]
    fn issues_are_data_and_problems_are_their_english_sentences() {
        let mut open = unit_cube();
        open.truncate(10);
        let report = analyze(&mesh_of(&open));
        assert_eq!(report.issues(), [Issue::BoundaryEdges(4)]);
        assert_eq!(report.problems(), [Issue::BoundaryEdges(4).to_string()]);

        let flipped: Vec<Tri> = unit_cube().iter().map(|t| [t[0], t[2], t[1]]).collect();
        assert_eq!(analyze(&mesh_of(&flipped)).issues(), [Issue::Inverted]);

        let mut one_flipped = unit_cube();
        one_flipped[0] = [one_flipped[0][0], one_flipped[0][2], one_flipped[0][1]];
        assert_eq!(
            analyze(&mesh_of(&one_flipped)).issues(),
            [Issue::InconsistentEdges(3)]
        );
        assert!(analyze(&mesh_of(&unit_cube())).issues().is_empty());
    }

    #[test]
    fn numbers_are_trimmed_like_the_report_prints_them() {
        assert_eq!(format_number(2.5), "2.5");
        assert_eq!(format_number(12.0), "12");
        assert_eq!(format_number(1.0 / 3.0), "0.333333");
        assert_eq!(format_number(0.0), "0");
    }
}
