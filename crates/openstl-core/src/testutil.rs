//! Shared helpers for unit tests (compiled only for tests).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::{InputFormat, LoadedModel, MeshBuilder, analyze};

/// A triangle given by its three corners.
pub type Tri = [[f32; 3]; 3];

/// A file in the temporary directory that is deleted when dropped.
///
/// Every instance lives in its own folder (process id + counter), so tests
/// running in parallel never clash and the file name can be chosen freely.
pub struct TempFile {
    dir: PathBuf,
    path: PathBuf,
}

impl TempFile {
    /// Creates `name` with the given contents.
    pub fn new(name: &str, contents: &[u8]) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "openstl-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, contents).unwrap();
        Self { dir, path }
    }

    /// Location of the file.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Serialises triangles as a binary STL (zero normals, zero attributes).
pub fn binary_stl(header: &str, triangles: &[[[f32; 3]; 3]]) -> Vec<u8> {
    let mut out = vec![0u8; 80];
    out[..header.len()].copy_from_slice(header.as_bytes());
    out.extend_from_slice(&(triangles.len() as u32).to_le_bytes());
    for tri in triangles {
        out.extend_from_slice(&[0u8; 12]);
        for coord in tri.iter().flatten() {
            out.extend_from_slice(&coord.to_le_bytes());
        }
        out.extend_from_slice(&[0u8; 2]);
    }
    out
}

/// Serialises triangles as an ASCII STL.
pub fn ascii_stl(name: &str, triangles: &[[[f32; 3]; 3]]) -> String {
    let mut out = format!("solid {name}\n");
    for tri in triangles {
        out.push_str("  facet normal 0 0 0\n    outer loop\n");
        for [x, y, z] in tri {
            out.push_str(&format!("      vertex {x} {y} {z}\n"));
        }
        out.push_str("    endloop\n  endfacet\n");
    }
    out.push_str(&format!("endsolid {name}\n"));
    out
}

/// The six faces of the unit cube `[0, 1]^3` as counter-clockwise quads seen
/// from outside, with the direction each one faces.
const CUBE_FACES: [([i32; 3], [[f32; 3]; 4]); 6] = [
    // -Z
    (
        [0, 0, -1],
        [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]],
    ),
    // +Z
    (
        [0, 0, 1],
        [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]],
    ),
    // -Y
    (
        [0, -1, 0],
        [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]],
    ),
    // +Y
    (
        [0, 1, 0],
        [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]],
    ),
    // -X
    (
        [-1, 0, 0],
        [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]],
    ),
    // +X
    (
        [1, 0, 0],
        [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]],
    ),
];

/// Twelve outward-facing triangles of the unit cube `[0, 1]^3`.
///
/// Each face is a counter-clockwise quad seen from outside, split in two
/// triangles, so the cube is closed, manifold and has volume `1`.
pub fn unit_cube() -> Vec<[[f32; 3]; 3]> {
    CUBE_FACES
        .iter()
        .flat_map(|(_, q)| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]])
        .collect()
}

/// The boundary of a set of cubes of edge `size` placed on an integer grid: every
/// side of a cell that has no neighbour is a quad of two outward-facing
/// triangles, and neighbouring quads share exact vertices, so a large flat face
/// is made of many coplanar triangles. Cells must not touch another one only
/// along an edge or at a corner (that would not be a manifold).
pub fn voxels(cells: &[[i32; 3]], size: f32) -> Vec<Tri> {
    let occupied: std::collections::HashSet<[i32; 3]> = cells.iter().copied().collect();
    let mut triangles = Vec::new();
    for cell in cells {
        for (direction, quad) in &CUBE_FACES {
            let next = [
                cell[0] + direction[0],
                cell[1] + direction[1],
                cell[2] + direction[2],
            ];
            if occupied.contains(&next) {
                continue;
            }
            let corner = |c: [f32; 3]| -> [f32; 3] {
                std::array::from_fn(|i| (cell[i] as f32 + c[i]) * size)
            };
            let q = quad.map(corner);
            triangles.push([q[0], q[1], q[2]]);
            triangles.push([q[0], q[2], q[3]]);
        }
    }
    triangles
}

/// `n` points of a regular polygon (a circle tessellated as a CAD exporter does),
/// counter-clockwise, computed in `f64` and stored as `f32`.
pub fn polygon(n: usize, radius: f64, centre: [f64; 2], phase: f64) -> Vec<[f32; 2]> {
    (0..n)
        .map(|k| {
            let angle = phase + std::f64::consts::TAU * k as f64 / n as f64;
            [
                (centre[0] + radius * angle.cos()) as f32,
                (centre[1] + radius * angle.sin()) as f32,
            ]
        })
        .collect()
}

/// A square of side `side` with its upper right corner rounded by a quarter
/// circle of `radius` cut in `steps` parts, counter-clockwise.
pub fn rounded_square(side: f64, radius: f64, steps: usize) -> Vec<[f32; 2]> {
    let c = side - radius;
    let mut profile = vec![[0.0, 0.0], [side as f32, 0.0]];
    for k in 0..=steps {
        let angle = std::f64::consts::FRAC_PI_2 * k as f64 / steps as f64;
        profile.push([
            (c + radius * angle.cos()) as f32,
            (c + radius * angle.sin()) as f32,
        ]);
    }
    profile.push([0.0, side as f32]);
    profile
}

/// A closed solid of revolution about the z axis. `profile` lists points
/// (distance from the axis, height) counter-clockwise, the solid on the left of the
/// way they are listed; a segment along the axis is not written, so the profile may
/// end on the axis and close itself there. `sides` flat facets go round the axis:
/// a quad (two triangles) for a segment between two points off the axis, one
/// triangle where it ends on the axis.
pub fn revolution(profile: &[(f64, f64)], sides: usize) -> Vec<Tri> {
    let point = |p: (f64, f64), i: usize| -> [f32; 3] {
        let angle = std::f64::consts::TAU * i as f64 / sides as f64;
        [
            (p.0 * angle.cos()) as f32,
            (p.0 * angle.sin()) as f32,
            p.1 as f32,
        ]
    };
    let mut triangles = Vec::new();
    for k in 0..profile.len() {
        let (p, q) = (profile[k], profile[(k + 1) % profile.len()]);
        let (p_on_axis, q_on_axis) = (p.0 == 0.0, q.0 == 0.0);
        if p_on_axis && q_on_axis {
            continue;
        }
        for i in 0..sides {
            let j = (i + 1) % sides;
            let (a, b, c, d) = (point(p, i), point(p, j), point(q, j), point(q, i));
            if p_on_axis {
                triangles.push([a, c, d]);
            } else if q_on_axis {
                triangles.push([a, b, c]);
            } else {
                triangles.push([a, b, c]);
                triangles.push([a, c, d]);
            }
        }
    }
    triangles
}

/// `steps + 1` points of an arc of a circle in the profile plane, from one angle to
/// another (radians).
pub fn arc(centre: (f64, f64), radius: f64, from: f64, to: f64, steps: usize) -> Vec<(f64, f64)> {
    (0..=steps)
        .map(|k| {
            let angle = from + (to - from) * k as f64 / steps as f64;
            // A point meant to be on the axis (or at the origin) is exactly there.
            let clean = |x: f64| if x.abs() < 1e-12 { 0.0 } else { x };
            (
                clean(centre.0 + radius * angle.cos()),
                clean(centre.1 + radius * angle.sin()),
            )
        })
        .collect()
}

/// A convex profile (counter-clockwise) extruded from `z0` to `z1`: the caps are
/// fans round their centre, every side is a quad of two triangles.
pub fn prism(profile: &[[f32; 2]], z0: f32, z1: f32) -> Vec<Tri> {
    let n = profile.len();
    let centre = [
        profile.iter().map(|p| p[0]).sum::<f32>() / n as f32,
        profile.iter().map(|p| p[1]).sum::<f32>() / n as f32,
    ];
    let at = |p: [f32; 2], z: f32| [p[0], p[1], z];
    let mut triangles = Vec::new();
    for i in 0..n {
        let (a, b) = (profile[i], profile[(i + 1) % n]);
        triangles.push([at(centre, z1), at(a, z1), at(b, z1)]);
        triangles.push([at(centre, z0), at(b, z0), at(a, z0)]);
        triangles.push([at(a, z0), at(b, z0), at(b, z1)]);
        triangles.push([at(a, z0), at(b, z1), at(a, z1)]);
    }
    triangles
}

/// A plate from `z0` to `z1` with a hole: `outer` and `inner` have the same
/// number of points and run counter-clockwise, point `i` of one facing point `i`
/// of the other, so the faces are rings of flat quads.
pub fn holed_prism(outer: &[[f32; 2]], inner: &[[f32; 2]], z0: f32, z1: f32) -> Vec<Tri> {
    assert_eq!(outer.len(), inner.len());
    let n = outer.len();
    let at = |p: [f32; 2], z: f32| [p[0], p[1], z];
    let mut triangles = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        let (o0, o1, i0, i1) = (outer[i], outer[j], inner[i], inner[j]);
        // top and bottom: the quad o0 o1 i1 i0
        triangles.push([at(o0, z1), at(o1, z1), at(i1, z1)]);
        triangles.push([at(o0, z1), at(i1, z1), at(i0, z1)]);
        triangles.push([at(o0, z0), at(i1, z0), at(o1, z0)]);
        triangles.push([at(o0, z0), at(i0, z0), at(i1, z0)]);
        // outer wall, facing out
        triangles.push([at(o0, z0), at(o1, z0), at(o1, z1)]);
        triangles.push([at(o0, z0), at(o1, z1), at(o0, z1)]);
        // wall of the hole, facing the axis
        triangles.push([at(i0, z0), at(i0, z1), at(i1, z1)]);
        triangles.push([at(i0, z0), at(i1, z1), at(i1, z0)]);
    }
    triangles
}

/// The outline of a square of half-side `half` round the origin, counter-clockwise
/// from its lower right corner, each side cut in `per_side` equal parts, and a
/// circle of `radius` with a point facing each of them.
pub fn square_with_round_hole(
    half: f64,
    per_side: usize,
    radius: f64,
) -> (Vec<[f32; 2]>, Vec<[f32; 2]>) {
    let corners = [[half, -half], [half, half], [-half, half], [-half, -half]];
    let mut outer = Vec::new();
    for side in 0..4 {
        let (a, b) = (corners[side], corners[(side + 1) % 4]);
        for k in 0..per_side {
            let t = k as f64 / per_side as f64;
            outer.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    let inner = outer
        .iter()
        .map(|p| {
            let angle = p[1].atan2(p[0]);
            [(radius * angle.cos()) as f32, (radius * angle.sin()) as f32]
        })
        .collect();
    (
        outer.iter().map(|p| [p[0] as f32, p[1] as f32]).collect(),
        inner,
    )
}

/// A loaded model (mesh plus report) built from triangles, as if read from a file.
pub fn model_of(triangles: &[Tri]) -> LoadedModel {
    let mut builder = MeshBuilder::new();
    for t in triangles {
        builder.push_triangle(*t);
    }
    let mesh = builder.finish();
    let report = analyze(&mesh);
    LoadedModel {
        path: PathBuf::from("test.stl"),
        format: InputFormat::Stl,
        stl_kind: None,
        mesh,
        report,
        warnings: Vec::new(),
    }
}

/// A cube of the given edge length at `corner`, optionally turned inside out.
pub fn cube(corner: [f32; 3], size: f32, inside_out: bool) -> Vec<Tri> {
    unit_cube()
        .into_iter()
        .map(|t| {
            let t: Tri = t.map(|v| std::array::from_fn(|i| corner[i] + v[i] * size));
            if inside_out { [t[0], t[2], t[1]] } else { t }
        })
        .collect()
}

/// A closed sphere around the origin (poles on the Z axis), made of
/// `2 * slices * (stacks - 1)` outward-facing triangles that share exact vertices.
pub fn uv_sphere(stacks: usize, slices: usize, radius: f32) -> Vec<Tri> {
    use std::f64::consts::PI;
    let vertex = |i: usize, j: usize| -> [f32; 3] {
        if i == 0 {
            return [0.0, 0.0, radius];
        }
        if i == stacks {
            return [0.0, 0.0, -radius];
        }
        let theta = PI * i as f64 / stacks as f64;
        let phi = 2.0 * PI * (j % slices) as f64 / slices as f64;
        let r = f64::from(radius);
        [
            (r * theta.sin() * phi.cos()) as f32,
            (r * theta.sin() * phi.sin()) as f32,
            (r * theta.cos()) as f32,
        ]
    };
    let mut triangles = Vec::new();
    for i in 0..stacks {
        for j in 0..slices {
            let (a, b, c, d) = (
                vertex(i, j),
                vertex(i + 1, j),
                vertex(i + 1, j + 1),
                vertex(i, j + 1),
            );
            if i != stacks - 1 {
                triangles.push([a, b, c]);
            }
            if i != 0 {
                triangles.push([a, c, d]);
            }
        }
    }
    triangles
}
