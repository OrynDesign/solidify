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
