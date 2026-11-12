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

/// A slab `width` x `depth` x `height` (centred on the origin in x and y, sitting on
/// z = 0) with its vertical edges rounded by `corner` and the edge all round its top
/// rounded (`round`) or chamfered by `edge`. The corners are cut in `corner_steps`
/// parts, a rounded edge in `edge_steps`; a straight side is a single long strip, as
/// a CAD exporter writes it.
pub fn slab_with_top_edge(
    (width, depth, height): (f64, f64, f64),
    corner: f64,
    edge: f64,
    round: bool,
    (corner_steps, edge_steps): (usize, usize),
) -> Vec<Tri> {
    use std::f64::consts::FRAC_PI_2;
    let (hw, hd) = (width / 2.0 - corner, depth / 2.0 - corner);
    // The outline counter-clockwise, with the outward direction at every point.
    let mut outline: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for (k, &(cx, cy)) in [(hw, -hd), (hw, hd), (-hw, hd), (-hw, -hd)]
        .iter()
        .enumerate()
    {
        for step in 0..=corner_steps {
            let angle =
                -FRAC_PI_2 + FRAC_PI_2 * k as f64 + FRAC_PI_2 * step as f64 / corner_steps as f64;
            let (sin, cos) = angle.sin_cos();
            outline.push(([cx + corner * cos, cy + corner * sin], [cos, sin]));
        }
    }
    // The rows of the side: (how far in from the outline, height).
    let mut rows = vec![(0.0, 0.0)];
    if round {
        for j in 0..=edge_steps {
            let angle = FRAC_PI_2 * j as f64 / edge_steps as f64;
            rows.push((
                edge * (1.0 - angle.cos()),
                height - edge + edge * angle.sin(),
            ));
        }
    } else {
        rows.push((0.0, height - edge));
        rows.push((edge, height));
    }
    let at = |i: usize, row: usize| -> [f32; 3] {
        let (p, n) = outline[i % outline.len()];
        let (inset, z) = rows[row];
        [
            (p[0] - n[0] * inset) as f32,
            (p[1] - n[1] * inset) as f32,
            z as f32,
        ]
    };
    let count = outline.len();
    let mut triangles = Vec::new();
    for i in 0..count {
        let j = (i + 1) % count;
        // the bottom, facing down, and the top, facing up
        let centre = |z: f32| [0.0, 0.0, z];
        triangles.push([centre(0.0), at(j, 0), at(i, 0)]);
        triangles.push([
            centre(height as f32),
            at(i, rows.len() - 1),
            at(j, rows.len() - 1),
        ]);
        for row in 0..rows.len() - 1 {
            let (a, b, c, d) = (at(i, row), at(j, row), at(j, row + 1), at(i, row + 1));
            triangles.push([a, b, c]);
            triangles.push([a, c, d]);
        }
    }
    triangles
}

/// A box `width` x `depth` x `height` centred on the origin with every edge rounded by
/// `radius`: six flat faces, twelve strips of a cylinder (one long strip of `steps`
/// facets each) and eight triangular patches of a sphere (`steps` x `steps`
/// triangles each). The corners of a patch are the points of the sphere that the
/// strips next to it end at, so the mesh is closed.
pub fn rounded_box((width, depth, height): (f64, f64, f64), radius: f64, steps: usize) -> Vec<Tri> {
    let inner = [
        width / 2.0 - radius,
        depth / 2.0 - radius,
        height / 2.0 - radius,
    ];
    // The vertex of a corner patch: the direction (i, j, k) normalised, `i + j + k =
    // steps`, scaled by the radius from the corner of the inner box.
    let vertex = |signs: [f64; 3], index: [usize; 3]| -> [f32; 3] {
        let n = (index.iter().map(|&x| (x * x) as f64).sum::<f64>()).sqrt();
        std::array::from_fn(|a| (signs[a] * (inner[a] + radius * index[a] as f64 / n)) as f32)
    };
    let mut triangles: Vec<Tri> = Vec::new();
    let signs_of = |bits: usize| -> [f64; 3] {
        std::array::from_fn(|a| if bits >> a & 1 == 1 { -1.0 } else { 1.0 })
    };
    // the eight patches
    for bits in 0..8 {
        let signs = signs_of(bits);
        let p = |i: usize, j: usize| vertex(signs, [i, j, steps - i - j]);
        for i in 0..steps {
            for j in 0..steps - i {
                triangles.push([p(i, j), p(i + 1, j), p(i, j + 1)]);
                if i + j + 1 < steps {
                    triangles.push([p(i + 1, j), p(i + 1, j + 1), p(i, j + 1)]);
                }
            }
        }
    }
    // the twelve strips: along axis `axis`, between the two corners that differ in its sign
    for axis in 0..3 {
        let (p, q) = ((axis + 1) % 3, (axis + 2) % 3);
        for bits in 0..4 {
            let mut signs = [1.0; 3];
            signs[p] = if bits & 1 == 1 { -1.0 } else { 1.0 };
            signs[q] = if bits & 2 == 2 { -1.0 } else { 1.0 };
            let end = |sign: f64, t: usize| {
                let mut s = signs;
                s[axis] = sign;
                let mut index = [0; 3];
                index[p] = t;
                index[q] = steps - t;
                vertex(s, index)
            };
            for t in 0..steps {
                let (a, b, c, d) = (end(-1.0, t), end(1.0, t), end(1.0, t + 1), end(-1.0, t + 1));
                triangles.push([a, b, c]);
                triangles.push([a, c, d]);
            }
        }
    }
    // the six flat faces, each a rectangle between four corners of the inner box
    for axis in 0..3 {
        let (p, q) = ((axis + 1) % 3, (axis + 2) % 3);
        for sign in [-1.0, 1.0] {
            let corner = |sp: f64, sq: f64| {
                let mut s = [1.0; 3];
                s[axis] = sign;
                s[p] = sp;
                s[q] = sq;
                let mut index = [0; 3];
                index[axis] = steps;
                vertex(s, index)
            };
            let (a, b, c, d) = (
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            );
            triangles.push([a, b, c]);
            triangles.push([a, c, d]);
        }
    }
    // the solid is convex round the origin: every triangle faces away from it
    for t in &mut triangles {
        let [a, b, c] = t.map(|v| v.map(f64::from));
        let n = [
            (b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1]),
            (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]),
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]),
        ];
        let middle: [f64; 3] = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.0);
        if n[0] * middle[0] + n[1] * middle[1] + n[2] * middle[2] < 0.0 {
            t.swap(1, 2);
        }
    }
    triangles
}

/// `n` points of an ellipse with half-axes `a` (along x) and `b` about `centre`, counter-clockwise
/// from the angle `phase`: equal steps of the parameter, so the facets are short where it bends.
pub fn ellipse(n: usize, a: f64, b: f64, centre: [f64; 2], phase: f64) -> Vec<[f32; 2]> {
    (0..n)
        .map(|k| {
            let t = phase + std::f64::consts::TAU * k as f64 / n as f64;
            [
                (centre[0] + a * t.cos()) as f32,
                (centre[1] + b * t.sin()) as f32,
            ]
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

/// The triangles turned about the origin by three angles (radians, about the x axis,
/// then the y axis, then the z axis) and moved by `shift`, with the numbers rounded to
/// `f32` as an exporter writes them: flat faces and round holes of a part that lies
/// in any position, with the noise of the numbers.
pub fn turned(triangles: &[Tri], angles: [f64; 3], shift: [f64; 3]) -> Vec<Tri> {
    let [(sx, cx), (sy, cy), (sz, cz)] = angles.map(f64::sin_cos);
    let turn = |p: [f64; 3]| {
        let (x, y, z) = (p[0], p[1] * cx - p[2] * sx, p[1] * sx + p[2] * cx);
        let (x, z) = (x * cy + z * sy, -x * sy + z * cy);
        let (x, y) = (x * cz - y * sz, x * sz + y * cz);
        [x + shift[0], y + shift[1], z + shift[2]]
    };
    triangles
        .iter()
        .map(|t| t.map(|v| turn(v.map(f64::from)).map(|x| x as f32)))
        .collect()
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
