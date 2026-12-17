// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Shared helpers for unit tests (compiled only for tests).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::validate::{cross, dot, sub};
use crate::{InputFormat, LoadedModel, MeshBuilder, analyze};

/// The models database (`SOLIDIFY_MODELS`), the file that the integration tests of `tests/` include too.
#[path = "../tests/common/mod.rs"]
pub mod database;

/// A model of the database as the exporter takes it: loaded, and repaired when it needs it.
pub fn database_model(path: &Path) -> LoadedModel {
    let model = crate::load(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    crate::repair(&model).map_or(model, |done| done.model)
}

/// The meshes of the database that make a solid as the exporter takes them (a mesh that cannot be read, is open or
/// encloses no volume is named in a line that says `skipped`: it has no STEP to check), or none.
pub fn solids() -> Vec<PathBuf> {
    let files = database::files(&database::MESHES).unwrap_or_default();
    database::keep(files, |path| {
        let model = crate::load(path).map_err(|e| e.to_string())?;
        let model = crate::repair(&model).map_or(model, |done| done.model);
        crate::solid::prepare(&model)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
}

/// What `check` gives, or the message of the panic with which it stops: the independent reader of the tests stops at a face
/// it cannot read yet and where an edge is off its surface, and a test over the models of the database says that, model
/// by model, instead of ending at the first one.
pub fn or_why_it_stops<T>(check: impl FnOnce() -> T + std::panic::UnwindSafe) -> Result<T, String> {
    std::panic::catch_unwind(check).map_err(|why| {
        let text = why.downcast_ref::<String>().cloned();
        text.or_else(|| why.downcast_ref::<&str>().map(|text| (*text).to_string()))
            .unwrap_or_else(|| "a panic".into())
    })
}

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
            "solidify-test-{}-{}",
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

/// A cube of side 20 turned about a skew axis and moved, so that no face is parallel to a
/// coordinate plane: its faces are only as flat as the digits it is written with.
pub fn tilted_cube() -> Vec<Tri> {
    use crate::validate::{cross, dot};
    let axis = {
        let n = 14.0f64.sqrt();
        [3.0 / n, -1.0 / n, 2.0 / n]
    };
    let (s, c) = (1.1f64.sin(), 1.1f64.cos());
    let turn = |p: [f32; 3]| -> [f32; 3] {
        let p = p.map(f64::from);
        let k = cross(axis, p);
        let d = dot(axis, p);
        [0, 1, 2].map(|i| {
            (p[i] * c + k[i] * s + axis[i] * d * (1.0 - c)) as f32 + 5.0 * (i as f32 + 1.0)
        })
    };
    cube([0.0; 3], 20.0, false)
        .into_iter()
        .map(|t| t.map(turn))
        .collect()
}

/// The triangles as an ASCII STL whose numbers have `digits` significant digits.
pub fn rounded_ascii_stl(triangles: &[Tri], digits: usize) -> String {
    let mut text = String::from("solid x\n");
    for tri in triangles {
        text.push_str("facet normal 0 0 0\nouter loop\n");
        for p in tri {
            let words: Vec<String> = p.iter().map(|c| format!("{:.*e}", digits - 1, c)).collect();
            text.push_str(&format!("vertex {}\n", words.join(" ")));
        }
        text.push_str("endloop\nendfacet\n");
    }
    text.push_str("endsolid x\n");
    text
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

/// A bend of a pipe: the tube of radius `minor` that follows the circle of radius `major` round the z axis for `sweep`
/// radians (`rows` rows of `sides` quads, two triangles each, round the tube), and goes on straight for `leg` at both ends,
/// where a flat disc (a fan of `sides` triangles) closes it: one torus sector between two cylinders.
pub fn pipe_bend(
    major: f64,
    minor: f64,
    sweep: f64,
    leg: f64,
    rows: usize,
    sides: usize,
) -> Vec<Tri> {
    // The point `j` of the ring of the tube at `i` of `rows` along the bend, moved `along` the bend's direction there.
    let at = |i: usize, j: usize, along: f64| -> [f32; 3] {
        let (u, v) = (
            sweep * i as f64 / rows as f64,
            std::f64::consts::TAU * (j % sides) as f64 / sides as f64,
        );
        let ring = major + minor * v.cos();
        [
            (ring * u.cos() - along * u.sin()) as f32,
            (ring * u.sin() + along * u.cos()) as f32,
            (minor * v.sin()) as f32,
        ]
    };
    let mut triangles = Vec::new();
    // The bend and the two legs are strips between rings: (ring, move) at the start and at the end of each.
    let strips = [((0, -leg), (0, 0.0)), ((rows, 0.0), (rows, leg))];
    let mut quads = |(i, along): (usize, f64), (k, onward): (usize, f64)| {
        for j in 0..sides {
            let (a, b, c, d) = (
                at(i, j, along),
                at(k, j, onward),
                at(k, j + 1, onward),
                at(i, j + 1, along),
            );
            triangles.push([a, b, c]);
            triangles.push([a, c, d]);
        }
    };
    for i in 0..rows {
        quads((i, 0.0), (i + 1, 0.0));
    }
    if leg > 0.0 {
        for (from, to) in strips {
            quads(from, to);
        }
    }
    for (i, along, first) in [(0, -leg, true), (rows, leg, false)] {
        let angle = sweep * i as f64 / rows as f64;
        let centre = [
            (major * angle.cos() - along * angle.sin()) as f32,
            (major * angle.sin() + along * angle.cos()) as f32,
            0.0,
        ];
        for j in 0..sides {
            let (p, q) = (at(i, j, along), at(i, j + 1, along));
            triangles.push(if first {
                [centre, p, q]
            } else {
                [centre, q, p]
            });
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

/// A prism over a regular polygon of `sides` sides about the origin (`radius` to its corners) and `height` tall, its top
/// edge rounded by `edge` in `steps` facets: every side of it is a cylinder, a strip of `steps` long thin quads, that ends
/// against the next at a mitre with an axis that turns by a polygon's angle.
pub fn polygon_with_rounded_top(
    sides: usize,
    radius: f64,
    height: f64,
    edge: f64,
    steps: usize,
) -> Vec<Tri> {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    // The rows of a side: (how far in from the wall, height); a polygon moves in along the bisector of its corner.
    let rows: Vec<(f64, f64)> = std::iter::once((0.0, 0.0))
        .chain((0..=steps).map(|j| {
            let angle = FRAC_PI_2 * j as f64 / steps as f64;
            (
                edge * (1.0 - angle.cos()),
                height - edge + edge * angle.sin(),
            )
        }))
        .collect();
    let at = |i: usize, row: usize| -> [f32; 3] {
        let angle = TAU * (i % sides) as f64 / sides as f64;
        let reach = radius - rows[row].0 / (PI / sides as f64).cos();
        [
            (reach * angle.cos()) as f32,
            (reach * angle.sin()) as f32,
            rows[row].1 as f32,
        ]
    };
    let top = rows.len() - 1;
    let mut triangles = Vec::new();
    for i in 0..sides {
        let j = i + 1;
        triangles.push([[0.0, 0.0, 0.0], at(j, 0), at(i, 0)]);
        triangles.push([[0.0, 0.0, height as f32], at(i, top), at(j, top)]);
        for row in 0..top {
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

/// A block `width` x `depth` x `height` standing on the origin with its four top edges rounded by
/// `radius`, each in `steps` facets: where two fillets meet at a corner there is a mitre, an
/// ellipse that the mesh has as a chain of `steps + 1` corners. Every face is a quad of two
/// triangles.
pub fn mitre_block((width, depth, height): (f64, f64, f64), radius: f64, steps: usize) -> Vec<Tri> {
    use std::f64::consts::FRAC_PI_2;
    // Row `k` of the fillets: inset from the walls, at height `z`.
    let rows: Vec<(f64, f64)> = (0..=steps)
        .map(|k| {
            let angle = FRAC_PI_2 * k as f64 / steps as f64;
            let inset = radius * (1.0 - angle.sin());
            let z = height - radius * (1.0 - angle.cos());
            (inset, z)
        })
        .collect();
    // Corner `c` of row `k`, going round the block: the corners of the mitres.
    let corner = |k: usize, c: usize| -> [f64; 3] {
        let (inset, z) = rows[k];
        let x = if c == 1 || c == 2 {
            width - inset
        } else {
            inset
        };
        let y = if c >= 2 { depth - inset } else { inset };
        [x, y, z]
    };
    let mut quads: Vec<[[f64; 3]; 4]> = Vec::new();
    for k in 0..steps {
        for c in 0..4 {
            let next = (c + 1) % 4;
            let (a, b) = (corner(k, c), corner(k, next));
            let (e, f) = (corner(k + 1, next), corner(k + 1, c));
            quads.push([a, b, e, f]);
        }
    }
    quads.push([corner(0, 0), corner(0, 1), corner(0, 2), corner(0, 3)]);
    for c in 0..4 {
        let (a, b) = (corner(steps, c), corner(steps, (c + 1) % 4));
        quads.push([a, b, [b[0], b[1], 0.0], [a[0], a[1], 0.0]]);
    }
    quads.push([
        [0.0, 0.0, 0.0],
        [width, 0.0, 0.0],
        [width, depth, 0.0],
        [0.0, depth, 0.0],
    ]);
    let centre = [width / 2.0, depth / 2.0, height / 2.0];
    let mut triangles = Vec::new();
    for mut q in quads {
        let (a, b, c) = (q[0], q[1], q[2]);
        let n = cross(sub(b, a), sub(c, a));
        let middle: [f64; 3] = std::array::from_fn(|i| (q[0][i] + q[2][i]) / 2.0 - centre[i]);
        if dot(n, middle) < 0.0 {
            q.reverse();
        }
        let at = |p: [f64; 3]| p.map(|x| x as f32);
        triangles.push([at(q[0]), at(q[1]), at(q[2])]);
        triangles.push([at(q[0]), at(q[2]), at(q[3])]);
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

/// A slab whose right wall is an S: a cylinder of radius `r1` that turns the wall by `turn` radians, then one of radius `r2`
/// bending the other way that turns it back (tangent to the first where they meet), between straight walls of length `lead`
/// that continue the S tangentially at both ends. Both arcs are cut in `steps` facets of one angle, as an exporter that
/// bounds the angle does: the node on the inflection is on the chord that joins its two neighbours, so the last facet of the
/// first arc and the first of the second lie in one plane. The caps are strips across the slab, one plane each.
pub fn s_slab(r1: f64, r2: f64, turn: f64, steps: usize, lead: f64, height: f64) -> Vec<Tri> {
    // The right wall from below, the way up turning by the angle `theta` from the vertical: to the right, then back.
    let width = r1 + r2;
    let mut wall: Vec<[f64; 2]> = vec![[width, -lead], [width, 0.0]];
    let mut at = [width, 0.0];
    let mut centre = [width + r1, 0.0];
    for (radius, sign) in [(r1, 1.0), (r2, -1.0)] {
        if sign < 0.0 {
            centre = [at[0] - r2 * turn.cos(), at[1] + r2 * turn.sin()];
        }
        let from = if sign > 0.0 { 0.0 } else { turn };
        for k in 1..=steps {
            let theta = from + sign * turn * k as f64 / steps as f64;
            at = [
                centre[0] - sign * radius * theta.cos(),
                centre[1] + sign * radius * theta.sin(),
            ];
            wall.push(at);
        }
    }
    wall.push([at[0], at[1] + lead]);
    let (z0, z1) = (0.0f32, height as f32);
    let v = |p: [f64; 2], z: f32| [p[0] as f32, p[1] as f32, z];
    // The outline counter-clockwise: the right wall up, then the left wall down through a node at every height.
    let mut outline = wall.clone();
    outline.extend(wall.iter().rev().map(|p| [0.0, p[1]]));
    let mut triangles = Vec::new();
    for i in 0..outline.len() {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        triangles.push([v(a, z0), v(b, z0), v(b, z1)]);
        triangles.push([v(a, z0), v(b, z1), v(a, z1)]);
    }
    for pair in wall.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let quad = |z: f32| [v([0.0, a[1]], z), v(a, z), v(b, z), v([0.0, b[1]], z)];
        let (top, bottom) = (quad(z1), quad(z0));
        triangles.push([top[0], top[1], top[2]]);
        triangles.push([top[0], top[2], top[3]]);
        triangles.push([bottom[0], bottom[2], bottom[1]]);
        triangles.push([bottom[0], bottom[3], bottom[2]]);
    }
    triangles
}

/// A pin of `radius` and `height` standing on z = 0 with a rectangular window cut into its wall from the side: `columns`
/// quads go round it, the window is `2 * half` of them wide (about +x) and runs from `low` to `high` up the wall, and the
/// pocket behind it is `depth` deep from the wall with a flat floor, top, bottom and sides, the way a CAD exporter writes a
/// slot in a bore or a pin. The wall is a cylinder that goes all round with a hole of four edges, two arcs and two lines.
pub fn pin_with_window(
    (radius, height): (f64, f64),
    (columns, half): (usize, usize),
    (low, high): (f64, f64),
    depth: f64,
) -> Vec<Tri> {
    let step = std::f64::consts::TAU / columns as f64;
    // The node at column `i` (taken round, so that the last column meets the first) and height `z`.
    let at = |i: isize, z: f64| -> [f32; 3] {
        let angle = i.rem_euclid(columns as isize) as f64 * step;
        [
            (radius * angle.cos()) as f32,
            (radius * angle.sin()) as f32,
            z as f32,
        ]
    };
    let half = half as isize;
    let rows = [0.0, low, high, height];
    let mut triangles = Vec::new();
    for band in 0..3 {
        for i in 0..columns as isize {
            if band == 1
                && (-half..half).contains(&((i + half).rem_euclid(columns as isize) - half))
            {
                continue; // the window
            }
            let [a, b] = [rows[band], rows[band + 1]];
            let quad = [at(i, a), at(i + 1, a), at(i + 1, b), at(i, b)];
            triangles.push([quad[0], quad[1], quad[2]]);
            triangles.push([quad[0], quad[2], quad[3]]);
        }
    }
    for i in 0..columns as isize {
        triangles.push([[0.0, 0.0, 0.0], at(i + 1, 0.0), at(i, 0.0)]);
        triangles.push([[0.0, 0.0, height as f32], at(i, height), at(i + 1, height)]);
    }
    // The pocket, every face turned into it. The window's corners are nodes of the wall, so that the faces share them.
    let (near, far) = (at(-half, 0.0), at(half, 0.0));
    let floor = f64::from(near[0]) - depth;
    for (z, down) in [(high, true), (low, false)] {
        // the top of the pocket faces down, its bottom up: a fan from one end of the floor over the arc of the wall
        let ends = [
            [floor as f32, near[1], z as f32],
            [floor as f32, far[1], z as f32],
        ];
        let mut outline = vec![ends[0]];
        outline.extend((-half..=half).map(|i| at(i, z)));
        outline.push(ends[1]);
        for k in 1..outline.len() - 1 {
            let t = [outline[0], outline[k], outline[k + 1]];
            triangles.push(if down { [t[0], t[2], t[1]] } else { t });
        }
    }
    let corner = |x: f32, y: f32, z: f64| [x, y, z as f32];
    for (y, node, facing) in [(far[1], far, true), (near[1], near, false)] {
        // the sides of the pocket: the one at +y faces -y, the other +y
        let (p, q, r, s) = (
            corner(floor as f32, y, low),
            corner(node[0], y, low),
            corner(node[0], y, high),
            corner(floor as f32, y, high),
        );
        triangles.extend(if facing {
            [[p, q, r], [p, r, s]]
        } else {
            [[p, r, q], [p, s, r]]
        });
    }
    let (p, q, r, s) = (
        corner(floor as f32, near[1], low),
        corner(floor as f32, far[1], low),
        corner(floor as f32, far[1], high),
        corner(floor as f32, near[1], high),
    );
    triangles.extend([[p, q, r], [p, r, s]]);
    triangles
}

/// A pin of `radius` and `height` standing on z = 0 with a wedge bitten out of its foot: `columns` quads go round it, the
/// bite is `2 * half` of them wide (about +x) and `bite` high, between two planes through the axis with a flat roof, open
/// below. The wall is a cylinder that goes all round, its lower edge running up round the bite (an arc, a line, an arc and a
/// line) and its upper edge a circle: six faces with the roof, the two sides, the top and the base.
pub fn pin_with_bite(
    (radius, height): (f64, f64),
    (columns, half): (usize, usize),
    bite: f64,
) -> Vec<Tri> {
    let step = std::f64::consts::TAU / columns as f64;
    let at = |i: isize, z: f64| -> [f32; 3] {
        let angle = i.rem_euclid(columns as isize) as f64 * step;
        [
            (radius * angle.cos()) as f32,
            (radius * angle.sin()) as f32,
            z as f32,
        ]
    };
    let axis = |z: f64| [0.0, 0.0, z as f32];
    let half = half as isize;
    let in_bite =
        |i: isize| (-half..half).contains(&((i + half).rem_euclid(columns as isize) - half));
    let mut triangles = Vec::new();
    for i in 0..columns as isize {
        for (low, high) in [(0.0, bite), (bite, height)] {
            if low == 0.0 && in_bite(i) {
                continue;
            }
            let quad = [at(i, low), at(i + 1, low), at(i + 1, high), at(i, high)];
            triangles.push([quad[0], quad[1], quad[2]]);
            triangles.push([quad[0], quad[2], quad[3]]);
        }
        triangles.push([axis(height), at(i, height), at(i + 1, height)]);
        // the base, and in the bite its roof: both face down
        let z = if in_bite(i) { bite } else { 0.0 };
        triangles.push([axis(z), at(i + 1, z), at(i, z)]);
    }
    // the sides of the bite, which face into it: the one at +half has the material on its far side
    for (sign, end) in [(true, half), (false, -half)] {
        let (p, q, r, s) = (axis(0.0), at(end, 0.0), at(end, bite), axis(bite));
        triangles.extend(if sign {
            [[p, q, r], [p, r, s]]
        } else {
            [[p, r, q], [p, s, r]]
        });
    }
    triangles
}

/// A pin that goes from `radii.0` at z = 0 to `radii.1` at `height` (a cylinder where they are one, a cone where not) with a
/// wedge bitten out of its foot, about +x, and another out of its head, `apart` columns round from it, like that of
/// `pin_with_bite`: `columns` quads go round it, each bite is `2 * half` of them wide and `bite` high. The wall goes all round
/// and its two loops, a circle that runs up round one bite and one that runs down round the other, have no vertex at the same
/// azimuth: a seam between vertices of the two is a line of the surface at no azimuth. Nine faces with the two roofs, the four
/// sides, the top and the base.
pub fn pin_with_two_bites(
    (radii, height): ((f64, f64), f64),
    (columns, half, apart): (usize, usize, usize),
    bite: f64,
) -> Vec<Tri> {
    let step = std::f64::consts::TAU / columns as f64;
    let at = |i: isize, z: f64| -> [f32; 3] {
        let angle = i.rem_euclid(columns as isize) as f64 * step;
        let r = radii.0 + (radii.1 - radii.0) * z / height;
        [(r * angle.cos()) as f32, (r * angle.sin()) as f32, z as f32]
    };
    let axis = |z: f64| [0.0, 0.0, z as f32];
    let (half, apart, top) = (half as isize, apart as isize, height - bite);
    let in_bite = |i: isize, centre: isize| {
        (-half..half).contains(&((i - centre + half).rem_euclid(columns as isize) - half))
    };
    let mut triangles = Vec::new();
    for i in 0..columns as isize {
        for (low, high, gone) in [
            (0.0, bite, in_bite(i, 0)),
            (bite, top, false),
            (top, height, in_bite(i, apart)),
        ] {
            if gone {
                continue;
            }
            let quad = [at(i, low), at(i + 1, low), at(i + 1, high), at(i, high)];
            triangles.push([quad[0], quad[1], quad[2]]);
            triangles.push([quad[0], quad[2], quad[3]]);
        }
        // the head, and in its bite the roof, face up; the base, and in its bite the roof, face down
        let z = if in_bite(i, apart) { top } else { height };
        triangles.push([axis(z), at(i, z), at(i + 1, z)]);
        let z = if in_bite(i, 0) { bite } else { 0.0 };
        triangles.push([axis(z), at(i + 1, z), at(i, z)]);
    }
    // the sides of each bite, which face into it: the one at the far end has the material on its far side
    for (centre, low, high) in [(0, 0.0, bite), (apart, top, height)] {
        for (sign, end) in [(true, centre + half), (false, centre - half)] {
            let (p, q, r, s) = (axis(low), at(end, low), at(end, high), axis(high));
            triangles.extend(if sign {
                [[p, q, r], [p, r, s]]
            } else {
                [[p, r, q], [p, s, r]]
            });
        }
    }
    triangles
}

/// A pin of `radius` and `height` standing on z = 0 with a V notch down its wall at each of `notches` (degrees about the
/// axis): the mouth `2 * mouth` degrees wide, the bottom `mouth` wide and four fifths of the radius from the axis, the wall
/// `sides` flat facets between the notches: a pin that is round all but for the notches, in as many pieces as there are.
pub fn notched_pin(
    radius: f64,
    height: f64,
    sides: u32,
    (notches, mouth): (&[f64], f64),
) -> Vec<Tri> {
    let at = |degrees: f64, r: f64| {
        let a = degrees.to_radians().rem_euclid(std::f64::consts::TAU);
        (a, [(r * a.cos()) as f32, (r * a.sin()) as f32])
    };
    let mut corners: Vec<(f64, [f32; 2])> = (0..sides)
        .map(|k| at(360.0 * f64::from(k) / f64::from(sides), radius))
        .filter(|(a, _)| {
            !notches.iter().any(|&n| {
                let apart = (a.to_degrees() - n + 180.0).rem_euclid(360.0) - 180.0;
                apart.abs() <= mouth
            })
        })
        .collect();
    for &n in notches {
        corners.extend([
            at(n - mouth, radius),
            at(n - mouth / 2.0, 0.8 * radius),
            at(n + mouth / 2.0, 0.8 * radius),
            at(n + mouth, radius),
        ]);
    }
    corners.sort_by(|a, b| a.0.total_cmp(&b.0));
    let profile: Vec<[f32; 2]> = corners.into_iter().map(|c| c.1).collect();
    prism(&profile, 0.0, height as f32)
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
    triangles
        .iter()
        .map(|t| {
            t.map(|v| {
                let p = turn_by(angles, v.map(f64::from));
                std::array::from_fn(|i| (p[i] + shift[i]) as f32)
            })
        })
        .collect()
}

/// A point or a direction turned about the origin by three angles (radians, about the x axis, then
/// the y axis, then the z axis), as [`turned`] turns the triangles of a part, for the numbers of a
/// surface that goes with them.
pub fn turn_by(angles: [f64; 3], v: [f64; 3]) -> [f64; 3] {
    let [(sx, cx), (sy, cy), (sz, cz)] = angles.map(f64::sin_cos);
    let (x, y, z) = (v[0], v[1] * cx - v[2] * sx, v[1] * sx + v[2] * cx);
    let (x, z) = (x * cy + z * sy, -x * sy + z * cy);
    [x * cz - y * sz, x * sz + y * cz, z]
}

/// The part moved to where a part sits on a printer's plate, a hundred millimetres from the origin on every axis. A
/// part centred on the origin has numbers so fine that its tolerance (four units in the last place of its largest
/// coordinate) is a few millionths of its size, and the corners that an exporter puts on an edge, which are off by a
/// share of the size, are then more than the 14 tolerances that [`crate::precision::boundary_limit`] allows: that
/// limit follows the position of the part as the noise does (the tests of the corners on an edge are here). The cap
/// of the chords of a face that is built does not ([`crate::precision::chord_base`]).
pub fn on_the_plate(triangles: &[Tri]) -> Vec<Tri> {
    turned(triangles, [0.0; 3], [100.0; 3])
}

/// The ways in which a mesh found in the wild is not a closed solid, each as a
/// unit cube that has it: a face missing, one triangle missing, triangles turned
/// the wrong way, a triangle twice, and a crack (the right face moved a millionth
/// away from its neighbours). The repair must fix every one of them, whichever
/// file format the triangles came out of.
pub fn damaged_cubes() -> Vec<(&'static str, Vec<Tri>)> {
    let mut missing_face = unit_cube();
    missing_face.truncate(missing_face.len() - 2); // a whole face is two triangles
    let mut missing_triangle = unit_cube();
    missing_triangle.remove(3);
    let mut flipped = unit_cube();
    for index in [1, 4, 9] {
        flipped[index].swap(1, 2);
    }
    let mut repeated = unit_cube();
    repeated.push(repeated[2]);
    let mut cracked = unit_cube();
    for triangle in &mut cracked {
        if triangle.iter().all(|c| c[0] == 1.0) {
            for corner in triangle.iter_mut() {
                corner[0] = 1.000_001;
            }
        }
    }
    vec![
        ("a missing face", missing_face),
        ("a missing triangle", missing_triangle),
        ("flipped triangles", flipped),
        ("a repeated triangle", repeated),
        ("a crack", cracked),
    ]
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
        declared_unit: None,
        mesh,
        report,
        warnings: Vec::new(),
        object: None,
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

/// Points of a circle about the origin from `from` to `to` (radians), `steps + 1` of them.
fn circle_points(radius: f64, from: f64, to: f64, steps: usize) -> Vec<(f64, f64)> {
    (0..=steps)
        .map(|k| {
            let angle = from + (to - from) * k as f64 / steps as f64;
            (radius * angle.cos(), radius * angle.sin())
        })
        .collect()
}

/// The triangles that join two rows of points of one arc, a lower one and an upper one
/// (counter-clockwise, both from the same angle to the same angle, `(angle, point)`), the
/// way a mesher that samples each row by itself does: neither row has a point where the
/// other has one, so the pairs of triangles are not coplanar.
fn zigzag_strip<P: Copy>(lower: &[(f64, P)], upper: &[(f64, P)]) -> Vec<[P; 3]> {
    let (mut i, mut j) = (0, 0);
    let mut strip = Vec::new();
    while i + 1 < lower.len() || j + 1 < upper.len() {
        let low_next = (i + 1 < lower.len()).then(|| lower[i + 1].0);
        let up_next = (j + 1 < upper.len()).then(|| upper[j + 1].0);
        let advance_lower = match (low_next, up_next) {
            (Some(a), Some(b)) => a <= b,
            (Some(_), None) => true,
            _ => false,
        };
        if advance_lower {
            strip.push([lower[i].1, lower[i + 1].1, upper[j].1]);
            i += 1;
        } else {
            strip.push([lower[i].1, upper[j + 1].1, upper[j].1]);
            j += 1;
        }
    }
    strip
}

/// Turns every triangle of a convex solid so that it faces away from `inside`.
fn face_outwards(triangles: &mut [Tri], inside: [f64; 3]) {
    for t in triangles {
        let [a, b, c] = t.map(|v| v.map(f64::from));
        let n = cross(sub(b, a), sub(c, a));
        let middle: [f64; 3] = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.0);
        if dot(n, sub(middle, inside)) < 0.0 {
            t.swap(1, 2);
        }
    }
}

/// A wedge of a cone (a slice of `angle` radians, its apex `2 * radius` above the origin and its foot a circle of
/// `radius` on z = 0) cut by the plane `z = height + slope * x`, which is no plane square to the axis: the wall is
/// a cone that ends against the cut along an arc of an ellipse, and against the two straight sides, planes through
/// the axis, along lines. `steps` facets of the wall along the arc; each is two coplanar triangles.
pub fn cone_wedge_cut_by_a_tilted_plane(
    (radius, angle, height): (f64, f64, f64),
    slope: f64,
    steps: usize,
) -> Vec<Tri> {
    let apex = 2.0 * radius;
    let p3 = |x: f64, y: f64, z: f64| -> [f32; 3] { [x as f32, y as f32, z as f32] };
    // The generator of the cone at angle `t` meets the plane at the height where the radius of the cone
    // at that height, times the slope, reaches it.
    let rim = |t: f64| {
        let c = slope * radius * t.cos();
        let z = (height + c) / (1.0 + c / apex);
        let rho = radius * (1.0 - z / apex);
        p3(rho * t.cos(), rho * t.sin(), z)
    };
    let foot = |t: f64| p3(radius * t.cos(), radius * t.sin(), 0.0);
    let (origin, axis_top) = (p3(0.0, 0.0, 0.0), p3(0.0, 0.0, height));
    let theta = |k: usize| angle * k as f64 / steps as f64;
    let mut triangles: Vec<Tri> = Vec::new();
    for k in 0..steps {
        let (a, b) = (theta(k), theta(k + 1));
        triangles.push([origin, foot(a), foot(b)]);
        triangles.push([axis_top, rim(a), rim(b)]);
        triangles.push([foot(a), foot(b), rim(b)]);
        triangles.push([foot(a), rim(b), rim(a)]);
    }
    for end in [0.0, angle] {
        triangles.push([origin, foot(end), rim(end)]);
        triangles.push([origin, rim(end), axis_top]);
    }
    let inside = [
        0.3 * radius * (angle / 2.0).cos(),
        0.3 * radius * (angle / 2.0).sin(),
        height / 3.0,
    ];
    face_outwards(&mut triangles, inside);
    triangles
}

/// A circular sector (a slice of a disc: its two straight sides meet at the origin, its arc
/// has `radius`) of `angle` radians, standing on z = 0 and `height` tall, the corners at its
/// ends (where the arc meets a straight side at a right angle) and at the origin sharp.
///
/// With a `chamfer` the edge all round the top is cut by a 45 degree chamfer: a plane along
/// each straight side, a cone along the arc, and where they meet a miter, which is the
/// intersection of a cone and a plane and so is not along the profile of the cone. The facets
/// of the cone zigzag between the row of points on the arc of the wall (`steps.0` parts) and
/// the row on the arc of the rim (`steps.1`), which do not face each other.
///
/// With `zigzag` the wall along the arc is made of triangles that zigzag between rows of
/// points at different angles too, as some exporters write a cylinder: no two of them are
/// coplanar, so the facets are not flat regions.
pub fn sector(
    (radius, angle, height): (f64, f64, f64),
    chamfer: f64,
    steps: (usize, usize),
    zigzag: bool,
) -> Vec<Tri> {
    let foot = height - chamfer;
    let p3 = |p: (f64, f64), z: f64| -> [f32; 3] { [p.0 as f32, p.1 as f32, z as f32] };
    let origin = (0.0, 0.0);
    // The arc of the wall, with the angle of every point.
    let wall: Vec<(f64, (f64, f64))> = circle_points(radius, 0.0, angle, steps.0)
        .into_iter()
        .enumerate()
        .map(|(k, p)| (angle * k as f64 / steps.0 as f64, p))
        .collect();
    let (a, b) = (wall[0].1, wall[steps.0].1);
    let mut triangles: Vec<Tri> = Vec::new();
    let quad = |t: &mut Vec<Tri>, q: [[f32; 3]; 4]| {
        t.push([q[0], q[1], q[2]]);
        t.push([q[0], q[2], q[3]]);
    };

    // The floor, a fan from the origin.
    for k in 0..steps.0 {
        triangles.push([p3(origin, 0.0), p3(wall[k].1, 0.0), p3(wall[k + 1].1, 0.0)]);
    }
    // The wall along the arc.
    if zigzag {
        // Rows at z = 0, half way up and at the foot of the chamfer; the middle one has its
        // points half a step off, and the same ends.
        let middle: Vec<(f64, (f64, f64))> = (0..=steps.0 + 1)
            .map(|k| {
                let t = if k == 0 {
                    0.0
                } else if k == steps.0 + 1 {
                    1.0
                } else {
                    (k as f64 - 0.5) / steps.0 as f64
                };
                (
                    angle * t,
                    (radius * (angle * t).cos(), radius * (angle * t).sin()),
                )
            })
            .collect();
        let rows = [(0.0, &wall), (foot / 2.0, &middle), (foot, &wall)];
        for pair in rows.windows(2) {
            let (low, high) = (pair[0], pair[1]);
            let lower: Vec<_> = low.1.iter().map(|&(t, p)| (t, p3(p, low.0))).collect();
            let upper: Vec<_> = high.1.iter().map(|&(t, p)| (t, p3(p, high.0))).collect();
            triangles.extend(zigzag_strip(&lower, &upper));
        }
    } else {
        for k in 0..steps.0 {
            quad(
                &mut triangles,
                [
                    p3(wall[k].1, 0.0),
                    p3(wall[k + 1].1, 0.0),
                    p3(wall[k + 1].1, foot),
                    p3(wall[k].1, foot),
                ],
            );
        }
    }
    // The two straight sides. In the zigzag wall the end of the arc has a point half way
    // up, which the side has to have too.
    for end in [a, b] {
        let mut column = vec![(0.0, end)];
        if zigzag {
            column.push((foot / 2.0, end));
        }
        column.push((foot, end));
        // a fan from the origin at the bottom
        for pair in column.windows(2) {
            triangles.push([
                p3(origin, 0.0),
                p3(pair[0].1, pair[0].0),
                p3(pair[1].1, pair[1].0),
            ]);
        }
        triangles.push([p3(origin, 0.0), p3(end, foot), p3(origin, foot)]);
    }

    if chamfer <= 0.0 {
        for k in 0..steps.0 {
            triangles.push([
                p3(origin, height),
                p3(wall[k].1, height),
                p3(wall[k + 1].1, height),
            ]);
        }
    } else {
        // The rim: the arc of radius `radius - chamfer` between the points where the lines
        // along the straight sides, `chamfer` in from them, meet it; the apex of the rim is
        // where the two lines meet.
        let inner = radius - chamfer;
        let phi = (chamfer / inner).asin();
        let rim: Vec<(f64, (f64, f64))> = circle_points(inner, phi, angle - phi, steps.1)
            .into_iter()
            .enumerate()
            .map(|(k, p)| (phi + (angle - 2.0 * phi) * k as f64 / steps.1 as f64, p))
            .collect();
        let apex_distance = chamfer / (angle / 2.0).sin();
        let apex = (
            apex_distance * (angle / 2.0).cos(),
            apex_distance * (angle / 2.0).sin(),
        );
        // The cone, between the wall at the foot and the rim.
        let foot_row: Vec<_> = wall.iter().map(|&(t, p)| (t, p3(p, foot))).collect();
        let rim_row: Vec<_> = rim.iter().map(|&(t, p)| (t, p3(p, height))).collect();
        triangles.extend(zigzag_strip(&foot_row, &rim_row));
        // The planes along the straight sides.
        quad(
            &mut triangles,
            [
                p3(origin, foot),
                p3(a, foot),
                p3(rim[0].1, height),
                p3(apex, height),
            ],
        );
        quad(
            &mut triangles,
            [
                p3(b, foot),
                p3(origin, foot),
                p3(apex, height),
                p3(rim[steps.1].1, height),
            ],
        );
        // The top, a fan from the apex of the rim.
        for k in 0..steps.1 {
            triangles.push([
                p3(apex, height),
                p3(rim[k].1, height),
                p3(rim[k + 1].1, height),
            ]);
        }
    }
    let inside = [
        0.35 * radius * (angle / 2.0).cos(),
        0.35 * radius * (angle / 2.0).sin(),
        height / 2.0,
    ];
    face_outwards(&mut triangles, inside);
    triangles
}

/// A circular sector (a slice of a disc: its two straight sides meet at the origin, its arc has
/// `radius`) of `angle` radians, standing on z = 0 and `height` tall, with the edge along its arc
/// rounded by `edge` and the straight sides left square: a wall along the arc (a cylinder), a
/// quarter of a torus on top of it (`steps.1` facets across, `steps.0` along the arc) that ends
/// along the profile against the two flat sides, which are planes through the axis, and a flat
/// top.
pub fn rounded_sector(
    (radius, angle, height): (f64, f64, f64),
    edge: f64,
    steps: (usize, usize),
) -> Vec<Tri> {
    use std::f64::consts::FRAC_PI_2;
    let (columns, rows) = steps;
    let foot = height - edge;
    let p3 = |rho: f64, theta: f64, z: f64| -> [f32; 3] {
        [
            (rho * theta.cos()) as f32,
            (rho * theta.sin()) as f32,
            z as f32,
        ]
    };
    // The rows of the profile of the rounded edge, from the foot of the quarter circle to the rim.
    let profile: Vec<(f64, f64)> = (0..=rows)
        .map(|j| {
            let psi = FRAC_PI_2 * j as f64 / rows as f64;
            (radius - edge + edge * psi.cos(), foot + edge * psi.sin())
        })
        .collect();
    let theta = |k: usize| angle * k as f64 / columns as f64;
    let mut triangles: Vec<Tri> = Vec::new();
    for k in 0..columns {
        let (a, b) = (theta(k), theta(k + 1));
        // the floor, a fan from the origin; the top, a fan from the origin at the top
        triangles.push([p3(0.0, 0.0, 0.0), p3(radius, a, 0.0), p3(radius, b, 0.0)]);
        let rim = profile[rows];
        triangles.push([
            p3(0.0, 0.0, height),
            p3(rim.0, a, rim.1),
            p3(rim.0, b, rim.1),
        ]);
        // the wall along the arc
        let quad = [
            p3(radius, a, 0.0),
            p3(radius, b, 0.0),
            p3(radius, b, foot),
            p3(radius, a, foot),
        ];
        triangles.push([quad[0], quad[1], quad[2]]);
        triangles.push([quad[0], quad[2], quad[3]]);
        // the rounded edge
        for j in 0..rows {
            let (low, high) = (profile[j], profile[j + 1]);
            let quad = [
                p3(low.0, a, low.1),
                p3(low.0, b, low.1),
                p3(high.0, b, high.1),
                p3(high.0, a, high.1),
            ];
            triangles.push([quad[0], quad[1], quad[2]]);
            triangles.push([quad[0], quad[2], quad[3]]);
        }
    }
    // The two straight sides: convex polygons in the planes through the axis, a fan from the
    // bottom of the axis over the foot of the wall, the profile of the rounded edge and the top.
    for end in [0.0, angle] {
        let mut outline = vec![p3(radius, end, 0.0)];
        outline.extend(profile.iter().map(|&(rho, z)| p3(rho, end, z)));
        outline.push(p3(0.0, 0.0, height));
        for pair in outline.windows(2) {
            triangles.push([p3(0.0, 0.0, 0.0), pair[0], pair[1]]);
        }
    }
    let inside = [
        0.35 * radius * (angle / 2.0).cos(),
        0.35 * radius * (angle / 2.0).sin(),
        height / 2.0,
    ];
    face_outwards(&mut triangles, inside);
    triangles
}

/// A block whose upper right corner is a quarter of a cylinder, with its foot cut by two tilted
/// planes that meet in a crease, the wall of the arc written as a zigzag of triangles.
///
/// The footprint is the square `[-side, radius]` in x and y with its corner at `(radius, radius)`
/// rounded by the arc of `radius` about the origin (angles 0 to 90 degrees, tangent to the flats
/// `x = radius` and `y = radius`). The top is flat at `z = height`; the foot is the upper envelope of
/// the planes `z = 1 + x / 2` and `z = 1 + y / 2`, which meet along the line `x = y` and so cut the
/// arc in two arcs of ellipses that meet at 45 degrees (what a rounded wall that ends against two
/// chamfer planes looks like). The wall has `steps.0` points along the arc at the top and `steps.1`
/// at the foot (the point at 45 degrees is one of them, so `steps.1` is even), rows at angles of
/// their own that zigzag, so that no two triangles are coplanar and the facets are no flat
/// regions: the way some exporters write a cylinder. Seven flat faces and one cylinder.
pub fn zigzag_corner_with_creased_foot(dims: (f64, f64, f64), steps: (usize, usize)) -> Vec<Tri> {
    zigzag_corner(dims, steps, [(1.0, 0.5, 0.0), (1.0, 0.0, 0.5)])
}

/// [`zigzag_corner_with_creased_foot`] with the foot made rough: the corners at the foot are moved along the
/// axis by up to `roughness` (a function of their place, so that a corner shared by several triangles
/// moves once), which keeps the corners of the wall on its cylinder and those of the flat sides in their
/// planes, and leaves the triangles of the foot with no plane in common: loose triangles, against which
/// the arc ends in a chain of edges that run up and down (the foot of a bore against its fillet, as in a part
/// with thin fillets).
pub fn zigzag_corner_with_rough_foot(
    dims: (f64, f64, f64),
    steps: (usize, usize),
    roughness: f64,
) -> Vec<Tri> {
    let height = dims.2 as f32;
    let mut triangles = zigzag_corner_with_creased_foot(dims, steps);
    for triangle in &mut triangles {
        for corner in triangle.iter_mut() {
            if corner[2] < height - 1e-4 {
                let (x, y) = (f64::from(corner[0]), f64::from(corner[1]));
                let wobble = (37.0 * x + 91.0 * y).sin() * (13.0 * x - 29.0 * y).cos();
                corner[2] += (roughness * wobble) as f32;
            }
        }
    }
    triangles
}

/// A quarter of a disc of `radius` and `height` whose wall along the arc is a zigzag of triangles (no two
/// coplanar: the way some exporters write a cylinder) and that stands on a skirt that flares out from the
/// foot of the wall, as a fillet does: its row of points at the foot wanders up and down by `rough` along the
/// axis (the wall stays on its cylinder), and the skirt is a ruled strip of quads (two coplanar triangles
/// each, a flat region of two) through one apex, except where the outer corner is moved by 0.04 and
/// the quads either side of it are made of two loose triangles: the arc of the wall ends at the foot in a
/// chain of edges against loose triangles and quads, which is what the foot of a bore of a part with thin
/// fillets has. `steps` are the points of the arc at the top and at the foot (the rows
/// zigzag); the sides are the two planes through the axis, the top is flat.
pub fn zigzag_wedge_on_a_skirt(
    radius: f64,
    height: f64,
    steps: (usize, usize),
    rough: f64,
) -> Vec<Tri> {
    use std::f64::consts::FRAC_PI_2;
    let p3 = |x: f64, y: f64, z: f64| -> [f32; 3] { [x as f32, y as f32, z as f32] };
    let flare = 1.25;
    let apex = 3.0;
    let bottom = -0.75;
    let top_angle = |j: usize| FRAC_PI_2 * j as f64 / steps.0 as f64;
    let foot_angle = |i: usize| FRAC_PI_2 * i as f64 / steps.1 as f64;
    let wobble = |t: f64| rough * (23.0 * t).sin();
    let top: Vec<[f32; 3]> = (0..=steps.0)
        .map(|j| {
            p3(
                radius * top_angle(j).cos(),
                radius * top_angle(j).sin(),
                height,
            )
        })
        .collect();
    let foot: Vec<[f32; 3]> = (0..=steps.1)
        .map(|i| {
            let t = foot_angle(i);
            p3(radius * t.cos(), radius * t.sin(), wobble(t))
        })
        .collect();
    // The outer corners: on the line from the apex through each corner of the foot; every third one
    // is moved off it.
    let outer: Vec<[f32; 3]> = foot
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let (x, y, z) = (f64::from(a[0]), f64::from(a[1]), f64::from(a[2]));
            let moved = if i % 3 == 0 { 0.04 } else { 0.0 };
            p3(flare * x, flare * y, apex + flare * (z - apex) + moved)
        })
        .collect();
    let axis_top = p3(0.0, 0.0, height);
    let axis_bottom = p3(0.0, 0.0, bottom);
    // Every triangle faces the way its part of the surface does (the part is not convex: the skirt
    // faces up and out).
    let mut triangles: Vec<Tri> = Vec::new();
    let mut push = |triangle: Tri, towards: &dyn Fn([f64; 3]) -> [f64; 3]| {
        let [a, b, c] = triangle.map(|v| v.map(f64::from));
        let n = cross(sub(b, a), sub(c, a));
        let middle: [f64; 3] = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.0);
        if dot(n, towards(middle)) < 0.0 {
            triangles.push([triangle[0], triangle[2], triangle[1]]);
        } else {
            triangles.push(triangle);
        }
    };
    let up = |_: [f64; 3]| [0.0, 0.0, 1.0];
    let down = |_: [f64; 3]| [0.0, 0.0, -1.0];
    let round = |m: [f64; 3]| [m[0], m[1], 0.0];
    // The top: a fan.
    for pair in top.windows(2) {
        push([axis_top, pair[0], pair[1]], &up);
    }
    // The wall: the two rows, advancing along whichever has the nearer next point.
    let (mut j, mut i) = (0, 0);
    while j < steps.0 || i < steps.1 {
        let advance_top =
            i == steps.1 || (j < steps.0 && top_angle(j + 1) <= foot_angle(i + 1) + 1e-12);
        if advance_top {
            push([top[j], foot[i], top[j + 1]], &round);
            j += 1;
        } else {
            push([top[j], foot[i], foot[i + 1]], &round);
            i += 1;
        }
    }
    // The skirt (it faces up and out), and the bottom: a fan.
    for k in 0..steps.1 {
        let (a, b, c, d) = (foot[k], foot[k + 1], outer[k + 1], outer[k]);
        push([a, b, c], &up);
        push([a, c, d], &up);
        push([axis_bottom, d, c], &down);
    }
    // The sides, each a polygon in a plane through the axis, in three triangles.
    let (along_x, along_y) = (
        |_: [f64; 3]| [0.0, -1.0, 0.0],
        |_: [f64; 3]| [-1.0, 0.0, 0.0],
    );
    for (side, (t, a, o)) in [
        (
            &along_x as &dyn Fn([f64; 3]) -> [f64; 3],
            (top[0], foot[0], outer[0]),
        ),
        (&along_y, (top[steps.0], foot[steps.1], outer[steps.1])),
    ] {
        push([axis_top, t, a], side);
        push([axis_top, a, axis_bottom], side);
        push([a, o, axis_bottom], side);
    }
    triangles
}

/// As [`zigzag_corner_with_creased_foot`] with a foot that is one tilted plane `z = 1 + x / 2` and
/// a level one, `z = 3`: the arc ends in an arc of an ellipse (for `x > 4`) and then in a circle
/// (a plane perpendicular to the axis), one chain of cut edges across two kinds of plane. They
/// meet at 60 degrees, so `steps.1` should be a multiple of 3 (and even).
pub fn zigzag_corner_with_stepped_foot(dims: (f64, f64, f64), steps: (usize, usize)) -> Vec<Tri> {
    zigzag_corner(dims, steps, [(1.0, 0.5, 0.0), (3.0, 0.0, 0.0)])
}

/// [`zigzag_corner_with_creased_foot`] for a foot that is the upper envelope of two planes, each
/// `z = c + a x + b y` as `(c, a, b)`. The two cut the footprint along a line, which the arc crosses
/// at a point that is a node of the row of the foot.
fn zigzag_corner(
    (side, radius, height): (f64, f64, f64),
    steps: (usize, usize),
    planes: [(f64, f64, f64); 2],
) -> Vec<Tri> {
    use std::f64::consts::FRAC_PI_2;
    let at = |(c, a, b): (f64, f64, f64), x: f64, y: f64| c + a * x + b * y;
    let foot = |x: f64, y: f64| at(planes[0], x, y).max(at(planes[1], x, y));
    // Positive where the first plane is the higher.
    let h = |x: f64, y: f64| at(planes[0], x, y) - at(planes[1], x, y);
    let p3 = |x: f64, y: f64, z: f64| -> [f32; 3] { [x as f32, y as f32, z as f32] };
    // The ends of the arc exactly on the flats (not 5e-16 off them), which the walls there use.
    let on_arc = |t: f64| {
        let (c, s) = (t.cos(), t.sin());
        (
            if c.abs() < 1e-12 { 0.0 } else { radius * c },
            if s.abs() < 1e-12 { 0.0 } else { radius * s },
        )
    };
    // The angle where the planes cross on the arc, a node of the foot row.
    let crease = {
        let (mut lo, mut hi) = (0.0f64, FRAC_PI_2);
        let sign = |t: f64| {
            let (x, y) = on_arc(t);
            h(x, y)
        };
        assert!(
            sign(lo) * sign(hi) < 0.0,
            "the planes must cross on the arc"
        );
        for _ in 0..80 {
            let mid = 0.5 * (lo + hi);
            if sign(mid) * sign(lo) > 0.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    };
    let mut foot_angles: Vec<f64> = (0..=steps.1)
        .map(|k| FRAC_PI_2 * k as f64 / steps.1 as f64)
        .collect();
    match foot_angles.iter().position(|&t| (t - crease).abs() < 1e-9) {
        Some(k) => foot_angles[k] = crease,
        None => {
            let k = foot_angles.partition_point(|&t| t < crease);
            foot_angles.insert(k, crease);
        }
    }
    // The rows of the wall: the top at angles `k / steps.0` of the quarter, the foot at its own.
    let top: Vec<(f64, [f32; 3])> = (0..=steps.0)
        .map(|k| {
            let t = FRAC_PI_2 * k as f64 / steps.0 as f64;
            let (x, y) = on_arc(t);
            (t, p3(x, y, height))
        })
        .collect();
    let low: Vec<(f64, (f64, f64))> = foot_angles.iter().map(|&t| (t, on_arc(t))).collect();
    let low3: Vec<(f64, [f32; 3])> = low
        .iter()
        .map(|&(t, (x, y))| (t, p3(x, y, foot(x, y))))
        .collect();
    let mut triangles: Vec<Tri> = Vec::new();
    triangles.extend(zigzag_strip(&low3, &top));
    // The outline of the footprint counter-clockwise, the straight sides cut where the planes
    // cross on them (the node has to be on the sides too).
    let straight = |from: (f64, f64), to: (f64, f64)| -> Vec<(f64, f64)> {
        let (a, b) = (h(from.0, from.1), h(to.0, to.1));
        let mut points = vec![from];
        if a * b < 0.0 {
            let t = a / (a - b);
            points.push((from.0 + t * (to.0 - from.0), from.1 + t * (to.1 - from.1)));
        }
        points
    };
    let corner = (-side, -side);
    let ends = ((radius, 0.0), (0.0, radius));
    // (the straight stretches, then the arc is added between the second and the third)
    let mut first: Vec<(f64, f64)> = straight(corner, (radius, -side));
    first.extend(straight((radius, -side), ends.0));
    let mut last: Vec<(f64, f64)> = straight(ends.1, (-side, radius));
    last.extend(straight((-side, radius), corner));
    // The outline of the foot and of the top: the straight stretches, the arc, the straight
    // stretches (the arc has both its ends).
    let arc_foot: Vec<(f64, f64)> = low.iter().map(|&(_, p)| p).collect();
    let arc_top: Vec<(f64, f64)> = top.iter().map(|&(t, _)| on_arc(t)).collect();
    let outline = |arc: &[(f64, f64)]| -> Vec<(f64, f64)> {
        let mut o = first.clone();
        o.extend_from_slice(arc);
        o.extend_from_slice(&last[1..]);
        o
    };
    // The top: a fan from the last point (the first side may have a node in the middle of it,
    // and a fan from its start would have a triangle with its three corners on a line).
    let fan = |triangles: &mut Vec<Tri>, points: &[[f32; 3]]| {
        let apex = points[points.len() - 1];
        for pair in points[..points.len() - 1].windows(2) {
            triangles.push([apex, pair[0], pair[1]]);
        }
    };
    let top_outline = outline(&arc_top);
    let top3: Vec<[f32; 3]> = top_outline.iter().map(|&(x, y)| p3(x, y, height)).collect();
    fan(&mut triangles, &top3);
    // The foot: the part where each plane is the higher is one flat face, a fan from its last
    // point (the footprint is convex and the planes cross it along a line).
    let foot_outline = outline(&arc_foot);
    for sign in [1.0, -1.0] {
        let part: Vec<[f32; 3]> = foot_outline
            .iter()
            .filter(|&&(x, y)| sign * h(x, y) > -1e-9)
            .map(|&(x, y)| p3(x, y, foot(x, y)))
            .collect();
        fan(&mut triangles, &part);
    }
    // The flats round the footprint: one quad between the foot and the top for every stretch of
    // the straight sides (the stretches in line are coplanar and one face).
    let mut sides: Vec<(f64, f64)> = first.clone();
    sides.push(ends.0);
    let mut other: Vec<(f64, f64)> = last.clone();
    other.push(corner);
    for list in [sides, other] {
        for w in list.windows(2) {
            let (a, b) = (w[0], w[1]);
            let q = [
                p3(a.0, a.1, foot(a.0, a.1)),
                p3(b.0, b.1, foot(b.0, b.1)),
                p3(b.0, b.1, height),
                p3(a.0, a.1, height),
            ];
            triangles.push([q[0], q[1], q[2]]);
            triangles.push([q[0], q[2], q[3]]);
        }
    }
    face_outwards(&mut triangles, [0.0, 0.0, 0.5 * (height + 1.0)]);
    triangles
}

/// A block with a rounded corner whose arc is cut off lengthwise by a plane that is slightly tilted
/// against the axis, the wall of the arc written as a zigzag of triangles.
///
/// The footprint is the square `[-side, radius]` with its corner at `(radius, radius)` rounded by
/// the arc of `radius` about the origin; the block stands on `z = 0` and is `height` tall. The plane
/// `y = 6 + 0.12 z` (for `radius` 8) cuts the arc off where it is 49 degrees round at the foot and 64
/// at the top, so the arc is bounded by one line along the axis (where it is tangent to the flat
/// `x = radius`), the rings at the top and the foot, and that cut, which is an arc of an ellipse
/// across 4 edges: one closed loop of edges, each against a flat face, none of the ends counted as two.
/// The wall is 5 rows of nodes at heights of their own and angles of their own, so no two triangles
/// are coplanar. Six flat faces and one cylinder.
pub fn zigzag_corner_cut_lengthwise((side, radius, height): (f64, f64, f64)) -> Vec<Tri> {
    use std::f64::consts::FRAC_PI_2;
    let rows = 4usize;
    let (d, t) = (0.75 * radius, 0.015 * radius);
    let p3 = |x: f64, y: f64, z: f64| -> [f32; 3] { [x as f32, y as f32, z as f32] };
    // Height of row `k`, where the cut is (y), and the angle on the arc it meets.
    let z_of = |k: usize| height * k as f64 / rows as f64;
    let y_of = |k: usize| d + t * z_of(k);
    let angle_of = |k: usize| (y_of(k) / radius).asin();
    debug_assert!(angle_of(rows) < FRAC_PI_2);
    let on_arc = |a: f64| {
        let (c, s) = (a.cos(), a.sin());
        (
            if c.abs() < 1e-12 { 0.0 } else { radius * c },
            if s.abs() < 1e-12 { 0.0 } else { radius * s },
        )
    };
    // The nodes of row `k` along the arc, `20 + 3 k` steps, and the cut point as the last one (by
    // construction the node at the end has the y of the cut exactly).
    let row = |k: usize| -> Vec<(f64, [f32; 3])> {
        let n = 20 + 3 * k;
        (0..=n)
            .map(|j| {
                let a = angle_of(k) * j as f64 / n as f64;
                let (x, y) = on_arc(a);
                let y = if j == n { y_of(k) } else { y };
                (a, p3(x, y, z_of(k)))
            })
            .collect()
    };
    let wall_rows: Vec<Vec<(f64, [f32; 3])>> = (0..=rows).map(row).collect();
    let mut triangles: Vec<Tri> = Vec::new();
    for pair in wall_rows.windows(2) {
        triangles.extend(zigzag_strip(&pair[0], &pair[1]));
    }
    let quad = |t: &mut Vec<Tri>, q: [[f32; 3]; 4]| {
        t.push([q[0], q[1], q[2]]);
        t.push([q[0], q[2], q[3]]);
    };
    let fan_last = |t: &mut Vec<Tri>, points: &[[f32; 3]]| {
        let apex = points[points.len() - 1];
        for pair in points[..points.len() - 1].windows(2) {
            t.push([apex, pair[0], pair[1]]);
        }
    };
    // The foot and the top: the footprint cut at the height of the row, a fan from the cut's end
    // on the left side.
    for k in [0, rows] {
        let mut outline: Vec<[f32; 3]> =
            vec![p3(-side, -side, z_of(k)), p3(radius, -side, z_of(k))];
        outline.extend(wall_rows[k].iter().map(|&(_, p)| p));
        outline.push(p3(-side, y_of(k), z_of(k)));
        fan_last(&mut triangles, &outline);
    }
    // The flats along the sides, in strips between the rows so that the nodes of the wall are on
    // their edges too (the strips of one plane are one face).
    for k in 0..rows {
        let (z0, z1) = (z_of(k), z_of(k + 1));
        // x = radius, from the corner to the start of the arc
        quad(
            &mut triangles,
            [
                p3(radius, -side, z0),
                p3(radius, 0.0, z0),
                p3(radius, 0.0, z1),
                p3(radius, -side, z1),
            ],
        );
        // y = -side
        quad(
            &mut triangles,
            [
                p3(-side, -side, z0),
                p3(radius, -side, z0),
                p3(radius, -side, z1),
                p3(-side, -side, z1),
            ],
        );
        // x = -side, up to the cut
        quad(
            &mut triangles,
            [
                p3(-side, -side, z0),
                p3(-side, -side, z1),
                p3(-side, y_of(k + 1), z1),
                p3(-side, y_of(k), z0),
            ],
        );
        // the cut: between the end of row k and of row k + 1 and the left side
        let (a, b) = (
            wall_rows[k].last().unwrap().1,
            wall_rows[k + 1].last().unwrap().1,
        );
        quad(
            &mut triangles,
            [a, b, p3(-side, y_of(k + 1), z1), p3(-side, y_of(k), z0)],
        );
    }
    face_outwards(&mut triangles, [0.0, 0.0, height / 2.0]);
    triangles
}

/// A pin of `radius` and `height` standing on `z = 0` whose arcs of the cylinder are
/// `arcs` (from angle, to angle in degrees, nodes at the top, nodes at the foot), counter-clockwise,
/// with a flat along the chord between one arc and the next. The wall of every arc is a zigzag of
/// triangles (the rows of nodes are not alike), so no two are coplanar and the facets are no flat
/// regions: the way some exporters write a cylinder. The top and the foot are fans round the axis.
pub fn zigzag_pin_with_flats(
    radius: f64,
    height: f64,
    arcs: &[(f64, f64, usize, usize)],
) -> Vec<Tri> {
    let p3 = |a: f64, z: f64| -> [f32; 3] {
        [
            (radius * a.cos()) as f32,
            (radius * a.sin()) as f32,
            z as f32,
        ]
    };
    let rad = f64::to_radians;
    let mut triangles: Vec<Tri> = Vec::new();
    let mut top_outline: Vec<[f32; 3]> = Vec::new();
    let mut foot_outline: Vec<[f32; 3]> = Vec::new();
    for &(from, to, n_top, n_foot) in arcs {
        let (from, to) = (rad(from), rad(to));
        let row = |n: usize, z: f64| -> Vec<(f64, [f32; 3])> {
            (0..=n)
                .map(|k| {
                    let a = from + (to - from) * k as f64 / n as f64;
                    (a, p3(a, z))
                })
                .collect()
        };
        let (top, foot) = (row(n_top, height), row(n_foot, 0.0));
        triangles.extend(zigzag_strip(&foot, &top));
        top_outline.extend(top.iter().map(|&(_, p)| p));
        foot_outline.extend(foot.iter().map(|&(_, p)| p));
    }
    // The flats along the chords: from the end of one arc to the start of the next.
    for (k, arc) in arcs.iter().enumerate() {
        let next = arcs[(k + 1) % arcs.len()].0;
        let (from, mut to) = (rad(arc.1), rad(next));
        if to <= from {
            to += std::f64::consts::TAU;
        }
        let q = [p3(from, 0.0), p3(to, 0.0), p3(to, height), p3(from, height)];
        triangles.push([q[0], q[1], q[2]]);
        triangles.push([q[0], q[2], q[3]]);
    }
    // The top and the foot, convex polygons: a fan round a point of the axis.
    for (outline, z) in [(&top_outline, height), (&foot_outline, 0.0)] {
        let centre = [0.0f32, 0.0, z as f32];
        for k in 0..outline.len() {
            triangles.push([centre, outline[k], outline[(k + 1) % outline.len()]]);
        }
    }
    face_outwards(&mut triangles, [0.0, 0.0, height / 2.0]);
    triangles
}

/// As [`holed_prism`], with the wall of the hole made of triangles that zigzag between
/// rows of points at different angles (at `z0`, half way up and at `z1`), the way some
/// exporters write a cylinder: no two of them are coplanar.
pub fn zigzag_holed_prism(outer: &[[f32; 2]], inner: &[[f32; 2]], z0: f32, z1: f32) -> Vec<Tri> {
    let n = inner.len();
    // Everything of the plain prism that is not the wall of the hole.
    let hole_wall = |t: &Tri| {
        t.iter()
            .all(|v| inner.iter().any(|p| p[0] == v[0] && p[1] == v[1]))
            && t.iter().any(|v| v[2] == z0)
            && t.iter().any(|v| v[2] == z1)
    };
    let mut triangles: Vec<Tri> = holed_prism(outer, inner, z0, z1)
        .into_iter()
        .filter(|t| !hole_wall(t))
        .collect();
    // The angle of every point of the hole, and the points half a step off for the middle.
    let angle = |p: [f32; 2]| f64::from(p[1]).atan2(f64::from(p[0]));
    let radius = f64::from(inner[0][0]).hypot(f64::from(inner[0][1]));
    let at = |t: f64| -> [f32; 2] { [(radius * t.cos()) as f32, (radius * t.sin()) as f32] };
    let step = std::f64::consts::TAU / n as f64;
    let first = angle(inner[0]);
    let ring: Vec<(f64, [f32; 3])> = (0..=n)
        .map(|k| (k as f64 * step, [inner[k % n][0], inner[k % n][1], 0.0]))
        .collect();
    let middle: Vec<(f64, [f32; 3])> = (0..=n)
        .map(|k| {
            let t = (k as f64 - 0.5).max(0.0).min(n as f64) * step;
            let [x, y] = at(first + t);
            let [x, y] = if k == 0 || k == n {
                inner[k % n]
            } else {
                [x, y]
            };
            (t, [x, y, 0.0])
        })
        .collect();
    let level = |row: &[(f64, [f32; 3])], z: f32| -> Vec<(f64, [f32; 3])> {
        row.iter().map(|&(t, p)| (t, [p[0], p[1], z])).collect()
    };
    let rows = [
        level(&ring, z0),
        level(&middle, (z0 + z1) / 2.0),
        level(&ring, z1),
    ];
    for pair in rows.windows(2) {
        for mut t in zigzag_strip(&pair[0], &pair[1]) {
            // the wall of a hole faces the axis
            let [a, b, c] = t.map(|v| v.map(f64::from));
            let n = cross(sub(b, a), sub(c, a));
            let middle = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, 0.0];
            if dot(n, middle) > 0.0 {
                t.swap(1, 2);
            }
            triangles.push(t);
        }
    }
    triangles
}

/// As [`zigzag_holed_prism`] (the hole is a circle of `inner` about the origin), with the rim
/// of the hole cut by a 45 degree `chamfer` at both ends and the wall in `bands` strips: a mesher
/// that samples each row of points by itself writes the bore of a tall part with rows of points
/// at heights that are not the ends of the hole. The rows at the two ends are at the angles of the
/// circle and the rows between them half a step off, so the strips beside the chamfers zigzag
/// (as do the chamfers), no two triangles being coplanar, and the strips between two inner rows
/// are plain flat facets. One strip is all flat facets.
pub fn chamfered_zigzag_holed_prism(
    outer: &[[f32; 2]],
    inner: &[[f32; 2]],
    (z0, z1): (f32, f32),
    chamfer: f32,
    bands: usize,
) -> Vec<Tri> {
    let n = inner.len();
    let radius = f64::from(inner[0][0]).hypot(f64::from(inner[0][1]));
    // The rim: the circle where the chamfer meets the flat face.
    let scale = ((radius + f64::from(chamfer)) / radius) as f32;
    let rim: Vec<[f32; 2]> = inner.iter().map(|p| [p[0] * scale, p[1] * scale]).collect();
    let hole_wall = |t: &Tri| {
        t.iter()
            .all(|v| rim.iter().any(|p| p[0] == v[0] && p[1] == v[1]))
            && t.iter().any(|v| v[2] == z0)
            && t.iter().any(|v| v[2] == z1)
    };
    let mut triangles: Vec<Tri> = holed_prism(outer, &rim, z0, z1)
        .into_iter()
        .filter(|t| !hole_wall(t))
        .collect();
    let step = std::f64::consts::TAU / n as f64;
    let first = f64::from(inner[0][1]).atan2(f64::from(inner[0][0]));
    // A row of points of the circle, and one half a step off (with the same ends).
    let ring = |points: &[[f32; 2]], z: f32| -> Vec<(f64, [f32; 3])> {
        (0..=n)
            .map(|k| (k as f64 * step, [points[k % n][0], points[k % n][1], z]))
            .collect()
    };
    let shifted = |z: f32| -> Vec<(f64, [f32; 3])> {
        (0..=n)
            .map(|k| {
                let t = (k as f64 - 0.5).clamp(0.0, n as f64) * step;
                let [x, y] = if k == 0 || k == n {
                    inner[k % n]
                } else {
                    [
                        (radius * (first + t).cos()) as f32,
                        (radius * (first + t).sin()) as f32,
                    ]
                };
                (t, [x, y, z])
            })
            .collect()
    };
    let (low, high) = (z0 + chamfer, z1 - chamfer);
    let wall: Vec<Vec<(f64, [f32; 3])>> = (0..=bands)
        .map(|j| {
            let z = low + (high - low) * j as f32 / bands as f32;
            if j == 0 || j == bands {
                ring(inner, z)
            } else {
                shifted(z)
            }
        })
        .collect();
    let mut strips: Vec<Vec<[[f32; 3]; 3]>> = wall
        .windows(2)
        .map(|pair| zigzag_strip(&pair[0], &pair[1]))
        .collect();
    // The chamfers, from the first and the last row of the wall to the rim.
    strips.push(zigzag_strip(&wall[0], &ring(&rim, z0)));
    strips.push(zigzag_strip(&wall[bands], &ring(&rim, z1)));
    for strip in strips {
        for mut t in strip {
            // everything in the hole faces the axis
            let [a, b, c] = t.map(|v| v.map(f64::from));
            let normal = cross(sub(b, a), sub(c, a));
            let middle = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, 0.0];
            if dot(normal, middle) > 0.0 {
                t.swap(1, 2);
            }
            triangles.push(t);
        }
    }
    triangles
}

/// Turns the triangle `t` so that it faces away from `inside` (a point on its side of the surface).
fn face_away(mut t: Tri, inside: [f64; 3]) -> Tri {
    let [a, b, c] = t.map(|v| v.map(f64::from));
    let n = cross(sub(b, a), sub(c, a));
    let middle: [f64; 3] = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.0);
    if dot(n, sub(middle, inside)) < 0.0 {
        t.swap(1, 2);
    }
    t
}

/// A pin of `radius` standing on z = 0, `height` tall, with a hole of radius `hole` drilled
/// across it along the x axis at the height `at`, through both walls, meshed the way a CAD
/// exporter writes it: the wall of the pin is tall flat quads except round the two openings,
/// where it is triangles between the corners of the quads and the rim (no two of them coplanar,
/// no corner of their own inside the face); the wall of the hole is a strip of triangles that
/// zigzag between its two rims, which are rows of points at different angles about the axis of
/// the hole (with `staggered` false they are at the same angles, and the wall is a strip of flat
/// quads along the hole). `columns` quads go round the pin (a multiple of 4), `nodes` points go
/// round each rim.
///
/// The rims are the saddle curves where the two cylinders cross, and every corner of the mesh
/// lies on one of the two surfaces (to the noise of `f32`).
pub fn pin_with_cross_hole(
    radius: f64,
    height: f64,
    hole: f64,
    at: f64,
    columns: usize,
    nodes: usize,
    staggered: bool,
) -> Vec<Tri> {
    use std::f64::consts::{PI, TAU};
    /// Points along the vertical edge where a zone meets the quads beside it, so that the
    /// triangles of the zone can reach the rim without crossing the opening.
    const SIDE_NODES: usize = 9;
    let (n, m) = (columns, nodes);
    assert!(n % 4 == 0 && n >= 16 && m >= 6 && hole < radius);
    let step = TAU / n as f64;
    // A point of the pin at the column `j` (its index, so that the corners that columns share
    // are the same numbers) and height `z`.
    let on_pin = |j: usize, z: f64| -> [f32; 3] {
        let theta = (j % n) as f64 * step;
        [
            (radius * theta.cos()) as f32,
            (radius * theta.sin()) as f32,
            z as f32,
        ]
    };
    let side_height = |i: usize| height * (i + 1) as f64 / (SIDE_NODES + 1) as f64;
    let saddle = |side: f64, phi: f64| -> [f32; 3] {
        let y = hole * phi.cos();
        [
            (side * (radius * radius - y * y).sqrt()) as f32,
            y as f32,
            (at + hole * phi.sin()) as f32,
        ]
    };
    // How many columns each side of the centre of an opening its zone takes: the footprint of
    // the hole on the pin, and two more.
    let half = ((hole / radius).asin() / step).ceil() as usize + 2;
    // The far rim has its points half a step off the near one's, or at the same angles.
    let offset = if staggered { 0.5 } else { 0.0 };
    let rims: [Vec<[f32; 3]>; 2] = [
        (0..m)
            .map(|k| saddle(1.0, k as f64 * TAU / m as f64))
            .collect(),
        (0..m)
            .map(|k| saddle(-1.0, (k as f64 + offset) * TAU / m as f64))
            .collect(),
    ];
    let mut triangles: Vec<Tri> = Vec::new();

    // The columns outside the zones are quads from end to end (with more points on the side
    // that a zone is on); the caps are fans.
    let centres = [0usize, n / 2];
    let in_zone = |j: usize| centres.iter().any(|&c| (j + n + half - c) % n < 2 * half);
    // Is column `j` the one beside a zone on its left (the zone ends where the column starts)
    // or on its right?
    let zone_on_left = |j: usize| centres.iter().any(|&c| (c + half) % n == j);
    let zone_on_right = |j: usize| centres.iter().any(|&c| (c + n - half) % n == (j + 1) % n);
    let radial = |t: Tri| {
        let z = t.iter().map(|v| f64::from(v[2])).sum::<f64>() / 3.0;
        face_away(t, [0.0, 0.0, z])
    };
    for j in 0..n {
        if !in_zone(j) {
            let (a, b) = (on_pin(j, 0.0), on_pin(j + 1, 0.0));
            let (c, d) = (on_pin(j + 1, height), on_pin(j, height));
            if zone_on_left(j) {
                // a fan from the far foot over the points up the near side
                let side: Vec<[f32; 3]> =
                    (0..SIDE_NODES).map(|i| on_pin(j, side_height(i))).collect();
                triangles.push(radial([b, c, d]));
                let mut up = vec![d];
                up.extend(side.iter().rev());
                up.push(a);
                for w in up.windows(2) {
                    triangles.push(radial([b, w[0], w[1]]));
                }
            } else if zone_on_right(j) {
                let side: Vec<[f32; 3]> = (0..SIDE_NODES)
                    .map(|i| on_pin(j + 1, side_height(i)))
                    .collect();
                let mut up = vec![b];
                up.extend(side.iter());
                up.push(c);
                for w in up.windows(2) {
                    triangles.push(radial([a, w[0], w[1]]));
                }
                triangles.push(radial([a, c, d]));
            } else {
                triangles.push(radial([a, b, c]));
                triangles.push(radial([a, c, d]));
            }
        }
        triangles.push(face_away(
            [[0.0, 0.0, 0.0], on_pin(j, 0.0), on_pin(j + 1, 0.0)],
            [0.0, 0.0, height],
        ));
        triangles.push(face_away(
            [
                [0.0, 0.0, height as f32],
                on_pin(j, height),
                on_pin(j + 1, height),
            ],
            [0.0, 0.0, 0.0],
        ));
    }

    // Round each opening: the triangles between the boundary of its zone and its rim, merged
    // by their angle about the centre of the opening.
    for (zone, &c) in centres.iter().enumerate() {
        let c_theta = c as f64 * step;
        let polar = |u: f64, z: f64| (z - at).atan2(u);
        // The boundary of the zone: along the foot, up the two sides (with their points) and
        // along the top, in the order of their angle about the centre of the opening.
        let mut outer: Vec<(f64, [f32; 3])> = Vec::new();
        for z in [0.0, height] {
            for k in 0..=2 * half {
                outer.push((
                    polar((k as f64 - half as f64) * step * radius, z),
                    on_pin(c + n + k - half, z),
                ));
            }
        }
        for k in [0, 2 * half] {
            for i in 0..SIDE_NODES {
                let z = side_height(i);
                outer.push((
                    polar((k as f64 - half as f64) * step * radius, z),
                    on_pin(c + n + k - half, z),
                ));
            }
        }
        let rim = &rims[zone];
        let mut inner: Vec<(f64, [f32; 3])> = rim
            .iter()
            .map(|p| {
                let theta = f64::from(p[1]).atan2(f64::from(p[0]));
                let relative = (theta - c_theta + PI).rem_euclid(TAU) - PI;
                (polar(relative * radius, f64::from(p[2])), *p)
            })
            .collect();
        outer.sort_by(|a, b| a.0.total_cmp(&b.0));
        inner.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (first_outer, first_inner) = (outer[0], inner[0]);
        outer.push((first_outer.0 + TAU, first_outer.1));
        inner.push((first_inner.0 + TAU, first_inner.1));
        for t in zigzag_strip(&outer, &inner) {
            triangles.push(radial(t));
        }
    }

    // The wall of the hole, facing its axis.
    let row = |side: usize, offset: f64| -> Vec<(f64, [f32; 3])> {
        let mut row: Vec<(f64, [f32; 3])> = (0..m)
            .map(|k| ((k as f64 + offset) * TAU / m as f64, rims[side][k]))
            .collect();
        row.push((TAU + offset * TAU / m as f64, rims[side][0]));
        row
    };
    for t in zigzag_strip(&row(0, 0.0), &row(1, offset)) {
        let middle: [f64; 3] =
            std::array::from_fn(|i| t.iter().map(|v| f64::from(v[i])).sum::<f64>() / 3.0);
        // the wall faces the axis of the hole
        let on_axis = [middle[0], 0.0, at];
        let [a, b, c] = t.map(|v| v.map(f64::from));
        let normal = cross(sub(b, a), sub(c, a));
        let mut t = t;
        if dot(normal, sub(middle, on_axis)) > 0.0 {
            t.swap(1, 2);
        }
        triangles.push(t);
    }
    triangles
}

/// The pin of `pin_with_window` sliced by the two planes along the axis through the column lines `cut` columns either side of
/// the window: a slab whose wall is two patches of the cylinder, the one with the window in it as a loop of its own (and the
/// pocket behind it) and the other whole, two flat sides and two flat ends. `cut` is more than `half`, and the planes are far
/// enough from the axis that the flat side is no facet of the cylinder (the patches end at least 30 degrees apart).
pub fn pin_slab_with_window(
    (radius, height): (f64, f64),
    (columns, half, cut): (usize, usize, usize),
    (low, high): (f64, f64),
    depth: f64,
) -> Vec<Tri> {
    let (n, step) = (columns, std::f64::consts::TAU / columns as f64);
    assert!(cut > half && std::f64::consts::PI - 2.0 * cut as f64 * step > 0.6);
    let on_pin = |j: usize, z: f64| -> [f32; 3] {
        let angle = (j % n) as f64 * step;
        [
            (radius * angle.cos()) as f32,
            (radius * angle.sin()) as f32,
            z as f32,
        ]
    };
    let half_width = radius * (cut as f64 * step).sin();
    let mut triangles: Vec<Tri> = pin_with_window((radius, height), (n, half), (low, high), depth)
        .into_iter()
        .filter(|t| {
            t.iter()
                .all(|v| f64::from(v[1]).abs() <= half_width * (1.0 + 1e-4))
        })
        .collect();
    let inside = [0.0, 0.0, height / 2.0];
    // The two sides: the plane through the column lines on each side of the pin, a flat end to match them at each end.
    for (a, b) in [(cut, n / 2 - cut), (n / 2 + cut, n - cut)] {
        for z in [0.0, height] {
            let centre = [0.0, 0.0, z as f32];
            triangles.push(face_away([centre, on_pin(a, z), on_pin(b, z)], inside));
        }
        for (z0, z1) in [(0.0, low), (low, high), (high, height)] {
            let [a0, b0, b1, a1] = [on_pin(a, z0), on_pin(b, z0), on_pin(b, z1), on_pin(a, z1)];
            triangles.push(face_away([a0, b0, b1], inside));
            triangles.push(face_away([a0, b1, a1], inside));
        }
    }
    triangles
}

/// A pin of `radius` standing on z = 0 whose top is cut by a plane that is not perpendicular to
/// its axis: `z = top + slope x`. The wall is `sides` quads, the cap a fan in the cutting plane.
pub fn slanted_pin(radius: f64, top: f64, slope: f64, sides: usize) -> Vec<Tri> {
    let step = std::f64::consts::TAU / sides as f64;
    // The corner at column `j`, by its index so that the last column meets the first.
    let point = |j: usize, up: bool| -> [f32; 3] {
        let theta = (j % sides) as f64 * step;
        let (x, y) = (radius * theta.cos(), radius * theta.sin());
        [
            x as f32,
            y as f32,
            if up { top + slope * x } else { 0.0 } as f32,
        ]
    };
    let (bottom, cap) = ([0.0f32, 0.0, 0.0], [0.0f32, 0.0, top as f32]);
    let mut triangles = Vec::new();
    for j in 0..sides {
        let (a, b) = (j, j + 1);
        for t in [
            [point(a, false), point(b, false), point(b, true)],
            [point(a, false), point(b, true), point(a, true)],
            [bottom, point(b, false), point(a, false)],
            [cap, point(a, true), point(b, true)],
        ] {
            triangles.push(face_away(t, [0.0, 0.0, top / 2.0]));
        }
    }
    triangles
}

/// Rows of points of one closed curve at a height: node `k` of `steps` at the parameter
/// `(k + phase) / steps` of a turn, with the first node again at the end (a key a turn on), the
/// form `zigzag_strip` joins.
fn curve_row(
    curve: &dyn Fn(f64) -> [f64; 2],
    steps: usize,
    phase: f64,
    z: f64,
) -> Vec<(f64, [f32; 3])> {
    let at = |t: f64| -> [f32; 3] {
        let [x, y] = curve(t * std::f64::consts::TAU);
        [x as f32, y as f32, z as f32]
    };
    let mut row: Vec<(f64, [f32; 3])> = (0..steps)
        .map(|k| {
            let t = (k as f64 + phase) / steps as f64;
            (t, at(t))
        })
        .collect();
    // closing on the first node's own position, which the weld makes one vertex
    let first = row[0];
    row.push((first.0 + 1.0, first.1));
    row
}

/// A plate from `heights[0]` to the last height whose outline (and the hole in it, if any) is the
/// closed curve `outer(t)` for `t` in a turn, meshed like [`staggered_plate`] (rows of nodes at
/// the heights given, each row with its nodes at parameters of its own, triangles that zigzag
/// from one row to the next and lean) but with the nodes of the hole too, and `steps` nodes a
/// row on the outside. The curves must go counter-clockwise round the origin and be star-shaped
/// about it; the caps are the rows at the first and the last height.
pub fn staggered_ring(
    outer: &dyn Fn(f64) -> [f64; 2],
    hole: Option<&dyn Fn(f64) -> [f64; 2]>,
    steps: usize,
    heights: &[f64],
) -> Vec<Tri> {
    staggered_ring_phased(outer, hole, steps, heights, &|j| (0.37 * j as f64).fract())
}

/// [`staggered_ring`] with the phase of row `j` (the shift of its nodes, in steps) given.
pub fn staggered_ring_phased(
    outer: &dyn Fn(f64) -> [f64; 2],
    hole: Option<&dyn Fn(f64) -> [f64; 2]>,
    steps: usize,
    heights: &[f64],
    phase_of: &dyn Fn(usize) -> f64,
) -> Vec<Tri> {
    let rows_of = |curve: &dyn Fn(f64) -> [f64; 2], steps: usize| -> Vec<Vec<(f64, [f32; 3])>> {
        heights
            .iter()
            .enumerate()
            .map(|(j, &z)| {
                let end = j == 0 || j == heights.len() - 1;
                let phase = if end { 0.0 } else { phase_of(j) };
                curve_row(curve, steps, phase, z)
            })
            .collect()
    };
    let mut triangles: Vec<Tri> = Vec::new();
    let outwards = |t: Tri| {
        let z = t.iter().map(|v| f64::from(v[2])).sum::<f64>() / 3.0;
        face_away(t, [0.0, 0.0, z])
    };
    let towards = |t: Tri| {
        let [a, b, c] = t.map(|v| v.map(f64::from));
        let n = cross(sub(b, a), sub(c, a));
        let middle = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, 0.0];
        let mut t = t;
        if dot(n, middle) > 0.0 {
            t.swap(1, 2);
        }
        t
    };
    let outer_rows = rows_of(outer, steps);
    for pair in outer_rows.windows(2) {
        for t in zigzag_strip(&pair[0], &pair[1]) {
            triangles.push(outwards(t));
        }
    }
    let last = heights.len() - 1;
    let ends = [(0usize, heights[0], -1.0f64), (last, heights[last], 1.0)];
    let hole_steps = (steps * 2 / 3).max(8);
    let hole_rows = hole.map(|h| rows_of(h, hole_steps));
    if let (Some(rows), Some(_)) = (&hole_rows, hole) {
        for pair in rows.windows(2) {
            for t in zigzag_strip(&pair[0], &pair[1]) {
                triangles.push(towards(t));
            }
        }
    }
    // The caps: a fan, or the ring between the two curves, by the angle about the origin.
    let by_angle = |row: &[(f64, [f32; 3])]| -> Vec<(f64, [f32; 3])> {
        let mut keyed: Vec<(f64, [f32; 3])> = row[..row.len() - 1]
            .iter()
            .map(|&(_, p)| {
                (
                    f64::from(p[1])
                        .atan2(f64::from(p[0]))
                        .rem_euclid(std::f64::consts::TAU),
                    p,
                )
            })
            .collect();
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
        let first = keyed[0];
        keyed.push((first.0 + std::f64::consts::TAU, first.1));
        keyed
    };
    for (row, z, side) in ends {
        let outer_ring = by_angle(&outer_rows[row]);
        let flat = |t: Tri| face_away(t, [0.0, 0.0, z - side]);
        match &hole_rows {
            Some(rows) => {
                for t in zigzag_strip(&outer_ring, &by_angle(&rows[row])) {
                    triangles.push(flat(t));
                }
            }
            None => {
                let centre = [0.0f32, 0.0, z as f32];
                for w in outer_ring.windows(2) {
                    triangles.push(flat([centre, w[0].1, w[1].1]));
                }
            }
        }
    }
    triangles
}

/// What [`staggered_tab`] makes.
pub struct Tab {
    pub length: f64,
    pub half: f64,
    pub reach: f64,
    pub height: f64,
    /// Nodes in each row of a curved wall, and the rows.
    pub steps: usize,
    pub rows: usize,
    /// A second curved end at `x = 0`, like the first (otherwise the end is flat).
    pub double: bool,
    /// Nodes along each straight edge of the flat faces, between its ends: a straight wall that
    /// has corners in the middle of a side, as some exporters leave them.
    pub middle: usize,
}

/// A plate with straight sides (`0 <= x <= length`, `|y| <= half`, `height` tall) and an end
/// that is a half of a squircle (`x = length + reach * sqrt(cos)`, `y = half * sqrt(sin)`, with
/// signs, tangent to the sides), its wall meshed like that of [`staggered_ring`] between the
/// two ends of the curve, and the straight walls flat (with the nodes of the rows along the edge
/// they share with the curve).
pub fn staggered_tab(tab: &Tab) -> Vec<Tri> {
    let Tab {
        length,
        half,
        reach,
        height,
        steps,
        rows,
        double,
        middle,
    } = *tab;
    let heights: Vec<f64> = (0..=rows)
        .map(|j| height * j as f64 / rows as f64)
        .collect();
    // Row `j` of a curved wall (the one at `x = length`, or its mirror image about the middle):
    // `steps + 1` nodes from `y = -half` to `y = half`, those between at parameters of the row's
    // own.
    let row = |j: usize, mirrored: bool| -> Vec<(f64, [f32; 3])> {
        let phase = if j == 0 || j == rows {
            0.0
        } else {
            (0.37 * j as f64).fract()
        };
        let z = heights[j] as f32;
        (0..=steps)
            .map(|k| {
                let t = if k == 0 || k == steps {
                    k as f64 / steps as f64
                } else {
                    (k as f64 + phase - 0.5) / steps as f64
                };
                let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * t;
                let (c, s) = (a.cos(), a.sin());
                // (the ends of the curve are exactly on the sides, where `cos` is a rounding
                // error from zero)
                let end = k == 0 || k == steps;
                let x = if end {
                    0.0
                } else {
                    reach * c.signum() * c.abs().sqrt()
                };
                let y = half * s.signum() * s.abs().sqrt();
                let x = if mirrored { -x } else { length + x };
                (t, [x as f32, y as f32, z])
            })
            .collect()
    };
    let curved: Vec<Vec<(f64, [f32; 3])>> = (0..=rows).map(|j| row(j, false)).collect();
    let other: Vec<Vec<(f64, [f32; 3])>> = (0..=rows).map(|j| row(j, true)).collect();
    let centre = |z: f64| [(length / 2.0) as f32, 0.0, z as f32];
    let mut triangles: Vec<Tri> = Vec::new();
    let outwards = |t: Tri| {
        let z = t.iter().map(|v| f64::from(v[2])).sum::<f64>() / 3.0;
        face_away(t, [length / 2.0, 0.0, z])
    };
    let mut walls = vec![&curved];
    if double {
        walls.push(&other);
    }
    for wall in walls {
        for pair in wall.windows(2) {
            for t in zigzag_strip(&pair[0], &pair[1]) {
                triangles.push(outwards(t));
            }
        }
    }
    // The straight sides: columns of nodes at the heights of the rows, at the end that is a curve
    // (the corner nodes of every row run up the edge it shares with the side), at the other end
    // and between them, joined by strips (a fan from the far foot when that end is flat).
    let at = |x: f64, y: f64, z: f64| -> [f32; 3] { [x as f32, y as f32, z as f32] };
    let top = heights[rows];
    let xs: Vec<f64> = (0..=middle + 1)
        .map(|k| length * (1.0 - k as f64 / (middle + 1) as f64))
        .collect();
    for side in [-1.0f64, 1.0] {
        let column = |x: f64| -> Vec<(f64, [f32; 3])> {
            heights
                .iter()
                .map(|&z| (z, at(x, side * half, z)))
                .collect()
        };
        if double || middle > 0 {
            for pair in xs.windows(2) {
                for t in zigzag_strip(&column(pair[0]), &column(pair[1])) {
                    triangles.push(outwards(t));
                }
            }
        } else {
            let foot = at(0.0, side * half, 0.0);
            let mut fan: Vec<[f32; 3]> = column(length).iter().map(|n| n.1).collect();
            fan.push(at(0.0, side * half, top));
            for w in fan.windows(2) {
                triangles.push(outwards([foot, w[0], w[1]]));
            }
        }
    }
    // The flat back wall, if there is one: a quad between each two heights where the sides have
    // a node at each (and one in all when they have not).
    if !double {
        let rises: Vec<(f64, f64)> = if middle > 0 {
            heights.windows(2).map(|w| (w[0], w[1])).collect()
        } else {
            vec![(0.0, top)]
        };
        for (low, high) in rises {
            let (a, b) = (
                [at(0.0, -half, low), at(0.0, half, low)],
                [at(0.0, half, high), at(0.0, -half, high)],
            );
            triangles.push(outwards([a[0], a[1], b[0]]));
            triangles.push(outwards([a[0], b[0], b[1]]));
        }
    }
    // The caps, fans from the middle round the outline: the end at `x = length` from `y = -half`
    // to `y = half`, the side back along `y = half`, the other end (from `y = half` to
    // `y = -half`, or just its corners) and the side along `y = -half`.
    for (j, side) in [(0usize, -1.0f64), (rows, 1.0)] {
        let z = heights[j];
        let along = |y: f64| -> Vec<[f32; 3]> {
            xs[1..xs.len() - 1].iter().map(|&x| at(x, y, z)).collect()
        };
        let mut outline: Vec<[f32; 3]> = curved[j].iter().map(|n| n.1).collect();
        outline.extend(along(half));
        if double {
            outline.extend(other[j].iter().rev().map(|n| n.1));
        } else {
            outline.extend([at(0.0, half, z), at(0.0, -half, z)]);
        }
        outline.extend(along(-half).into_iter().rev());
        for k in 0..outline.len() {
            triangles.push(face_away(
                [centre(z), outline[k], outline[(k + 1) % outline.len()]],
                [length / 2.0, 0.0, z - side],
            ));
        }
    }
    triangles
}

/// A pin of `radius` and `height` standing on z = 0 with a hemisphere on it and `n` facets all
/// round, meshed the way an exporter that samples the dome by itself does: rows of `n` nodes
/// at the angles of the facets and half a facet off, and the rows of the dome one above the
/// other staggered the same way, with a triangle on the top edge of each facet.
///
/// Where `coplanar(k)` is true the apex of that triangle (the first node of the dome above the
/// facet) lies in the plane of the facet `k`, half a facet's width above its top edge: on the
/// sphere, and flat with the facet to the last digit although the sphere is a sag of a
/// thousandth of the radius away from the cylinder there. Where it is false the apex is higher
/// and the triangle leans away from the facet.
pub fn pin_with_staggered_dome(
    n: usize,
    radius: f64,
    height: f64,
    rows: usize,
    coplanar: &dyn Fn(usize) -> bool,
) -> Vec<Tri> {
    let half_step = std::f64::consts::TAU / n as f64 / 2.0;
    domed_pin(n, radius, height, rows, &|k| {
        coplanar(k).then_some(half_step)
    })
}

/// The pin and the dome of [`pin_with_staggered_dome`] and [`pin_with_sliver_dome`]: `first(k)` is
/// the latitude of the first dome node above the facet `k`, or `None` for the apex that leans away.
fn domed_pin(
    n: usize,
    radius: f64,
    height: f64,
    rows: usize,
    first: &dyn Fn(usize) -> Option<f64>,
) -> Vec<Tri> {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let step = TAU / n as f64;
    // Row `m` of the dome (0 is the top edge of the cylinder): node `k` is at the angle
    // `(k + m / 2) step` and the latitude `latitude(m, k)`.
    let latitude = |m: usize, k: usize| -> f64 {
        match m {
            0 => 0.0,
            1 => first(k % n).unwrap_or(2.2 * step / 2.0),
            _ => FRAC_PI_2 * ((m - 1) as f64 / (rows - 1) as f64).max(0.01),
        }
    };
    let at = |m: usize, k: usize| -> [f32; 3] {
        let (angle, phi) = ((k as f64 + m as f64 / 2.0) * step, latitude(m, k));
        [
            (radius * phi.cos() * angle.cos()) as f32,
            (radius * phi.cos() * angle.sin()) as f32,
            (height + radius * phi.sin()) as f32,
        ]
    };
    let foot = |k: usize| -> [f32; 3] {
        let angle = k as f64 * step;
        [
            (radius * angle.cos()) as f32,
            (radius * angle.sin()) as f32,
            0.0,
        ]
    };
    let pole = [0.0, 0.0, (height + radius) as f32];
    let mut triangles: Vec<Tri> = Vec::new();
    for k in 0..n {
        let next = (k + 1) % n;
        // the bottom and the wall
        triangles.push([[0.0; 3], foot(next), foot(k)]);
        triangles.push([foot(k), foot(next), at(0, next)]);
        triangles.push([foot(k), at(0, next), at(0, k)]);
        // the dome: from each row to the next, then to the pole
        for m in 0..rows - 1 {
            triangles.push([at(m, k), at(m, next), at(m + 1, k)]);
            triangles.push([at(m, next), at(m + 1, next), at(m + 1, k)]);
        }
        triangles.push([at(rows - 1, k), at(rows - 1, next), pole]);
    }
    for t in &mut triangles {
        *t = face_away(*t, [0.0, 0.0, (height / 2.0)]);
    }
    triangles
}

/// How far (in steps of the row) the nodes of each row of a staggered wall are from where the
/// first row has them.
pub const STAGGER: [f64; 5] = [0.0, 0.31, 0.62, -0.23, 0.44];

/// A plate on z = 0 whose outline is the closed curve `outline(t)` for `t` from 0 to a turn
/// (about the origin, which it must see all of), with the wall meshed the way OpenCASCADE meshes a
/// wall that is a B-spline surface: rows of nodes at the `heights` (the first and the last are the
/// edges of the flat faces), each row at angles of its own, so that the triangles between two rows
/// zigzag and lean a little from being at right angles to the flat faces. The nodes lie on the
/// outline. `nodes` of them go round each row.
pub fn staggered_plate(
    outline: &dyn Fn(f64) -> [f64; 2],
    heights: &[f64],
    nodes: usize,
) -> Vec<Tri> {
    use std::f64::consts::TAU;
    let step = TAU / nodes as f64;
    let last = heights.len() - 1;
    let rows: Vec<Vec<(f64, [f32; 3])>> = heights
        .iter()
        .enumerate()
        .map(|(j, &z)| {
            let shift = if j == 0 || j == last {
                0.0
            } else {
                STAGGER[j % 5]
            };
            let mut row: Vec<(f64, [f32; 3])> = (0..nodes)
                .map(|k| {
                    let t = (k as f64 + shift) * step;
                    let [x, y] = outline(t);
                    (t, [x as f32, y as f32, z as f32])
                })
                .collect();
            let first = row[0];
            row.push((first.0 + TAU, first.1));
            row
        })
        .collect();
    let mut triangles: Vec<Tri> = Vec::new();
    for pair in rows.windows(2) {
        for t in zigzag_strip(&pair[0], &pair[1]) {
            let z = t.iter().map(|v| f64::from(v[2])).sum::<f64>() / 3.0;
            triangles.push(face_away(t, [0.0, 0.0, z]));
        }
    }
    // The flat faces: a fan round the middle.
    for (row, z, outward) in [
        (&rows[0], heights[0], -1.0),
        (&rows[last], heights[last], 1.0),
    ] {
        for k in 0..nodes {
            let (a, b) = (row[k].1, row[k + 1].1);
            let middle = [0.0f32, 0.0, z as f32];
            triangles.push(face_away([middle, a, b], [0.0, 0.0, z - outward]));
        }
    }
    triangles
}

/// A plate whose outline is the closed curve `outline(t)` for `t` from 0 to a turn (about the
/// origin, which it must see all of) with a wall meshed the way an exporter that is given a
/// loose deflection meshes a B-spline surface: rows of nodes at the heights `rows` gives (the
/// first and the last are the edges of the flat faces), each row with the number of nodes it is
/// given and at angles of its own, and with `jitter` (a fraction of the pitch of the rows, up to
/// about a half) the nodes of the rows between are at heights that are not the same all along
/// the row. The triangles between a row with many nodes and one with few are long (they run
/// across a good part of the curve) and the triangles lean (by as much as the jitter makes
/// them). The nodes of row `j` are `shifts[j % shifts.len()]` of a step along the row from where
/// those of the first row are ([`STAGGER`]: no two rows have them in the same places, and no
/// triangle has a neighbour that is coplanar with it; `&[0.0]`: the same places in every row, and
/// between two rows with as many nodes the triangles are in coplanar pairs, a facet each).
pub fn ragged_plate(
    outline: &dyn Fn(f64) -> [f64; 2],
    rows: &[(f64, usize)],
    jitter: f64,
    shifts: &[f64],
) -> Vec<Tri> {
    use std::f64::consts::TAU;
    let last = rows.len() - 1;
    // a number between -1 and 1 for the node `k` of the row `j`, always the same
    let noise = |j: usize, k: usize| -> f64 {
        (((j * 7919 + k * 104_729 + 13) as f64 * 0.618_033_988_749_895).fract()) * 2.0 - 1.0
    };
    let nodes_of: Vec<Vec<(f64, [f32; 3])>> = rows
        .iter()
        .enumerate()
        .map(|(j, &(z, n))| {
            let edge = j == 0 || j == last;
            let shift = if edge { 0.0 } else { shifts[j % shifts.len()] };
            let pitch = if edge {
                0.0
            } else {
                (rows[j + 1].0 - rows[j - 1].0).abs() / 2.0
            };
            let mut row: Vec<(f64, [f32; 3])> = (0..n)
                .map(|k| {
                    let t = (k as f64 + shift) / n as f64 * TAU;
                    let [x, y] = outline(t);
                    let z = z + jitter * pitch * noise(j, k);
                    (t, [x as f32, y as f32, z as f32])
                })
                .collect();
            let first = row[0];
            row.push((first.0 + TAU, first.1));
            row
        })
        .collect();
    let mut triangles: Vec<Tri> = Vec::new();
    for pair in nodes_of.windows(2) {
        for t in zigzag_strip(&pair[0], &pair[1]) {
            let z = t.iter().map(|v| f64::from(v[2])).sum::<f64>() / 3.0;
            triangles.push(face_away(t, [0.0, 0.0, z]));
        }
    }
    for (row, (z, _), outward) in [
        (&nodes_of[0], rows[0], -1.0),
        (&nodes_of[last], rows[last], 1.0),
    ] {
        for w in row.windows(2) {
            let middle = [0.0f32, 0.0, z as f32];
            triangles.push(face_away([middle, w[0].1, w[1].1], [0.0, 0.0, z - outward]));
        }
    }
    triangles
}

/// A plate on z = 0 shaped like a D: half an ellipse of half-axes `a` (along x) and `b` (along y,
/// from the point `(a, 0)` through `(0, b)` to `(-a, 0)`) and the straight side between its ends.
/// The curved wall is meshed as in [`staggered_plate`] (`nodes` per row, the ends of each row at
/// the ends of the arc), the straight one is a plane with a node at every height of the rows
/// at each end: a part with flat sides and a free-form one, whose outline is no circle.
pub fn staggered_d_plate(a: f64, b: f64, heights: &[f64], nodes: usize) -> Vec<Tri> {
    use std::f64::consts::PI;
    let last = heights.len() - 1;
    let arc = |t: f64| -> [f32; 2] { [(a * t.cos()) as f32, (b * t.sin()) as f32] };
    let rows: Vec<Vec<(f64, [f32; 3])>> = heights
        .iter()
        .enumerate()
        .map(|(j, &z)| {
            let shift = if j == 0 || j == last {
                0.0
            } else {
                STAGGER[j % 5]
            };
            (0..=nodes)
                .map(|k| {
                    // the ends of the arc are fixed
                    let s = if k == 0 || k == nodes { 0.0 } else { shift };
                    let t = (k as f64 + s) * PI / nodes as f64;
                    // the far end is exactly on the axis, where the straight side has its own
                    let [x, y] = if k == nodes { [-a as f32, 0.0] } else { arc(t) };
                    (t, [x, y, z as f32])
                })
                .collect()
        })
        .collect();
    let mut triangles: Vec<Tri> = Vec::new();
    for pair in rows.windows(2) {
        for t in zigzag_strip(&pair[0], &pair[1]) {
            let z = t.iter().map(|v| f64::from(v[2])).sum::<f64>() / 3.0;
            triangles.push(face_away(t, [0.0, 0.0, z]));
        }
    }
    // The straight side: a quad between each two heights.
    for w in heights.windows(2) {
        let p = |x: f64, z: f64| [x as f32, 0.0, z as f32];
        let (z0, z1) = (w[0], w[1]);
        let inside = [0.0, 1.0, (z0 + z1) / 2.0];
        triangles.push(face_away([p(a, z0), p(-a, z0), p(-a, z1)], inside));
        triangles.push(face_away([p(a, z0), p(-a, z1), p(a, z1)], inside));
    }
    // The flat faces: a fan round a point inside.
    for (row, z, outward) in [
        (&rows[0], heights[0], -1.0),
        (&rows[last], heights[last], 1.0),
    ] {
        let middle = [0.0f32, (b / 3.0) as f32, z as f32];
        let mut ring: Vec<[f32; 3]> = row.iter().map(|r| r.1).collect();
        ring.push(ring[0]);
        for w in ring.windows(2) {
            triangles.push(face_away([middle, w[0], w[1]], [0.0, 0.0, z - outward]));
        }
    }
    triangles
}

/// A pin of `radius` and `height` standing on z = 0 with a hemisphere on it, meshed like
/// [`pin_with_staggered_dome`] (`n` facets all round, the dome in `rows` staggered rows), whose
/// first dome triangle above the facets `k` for which `with_sliver(k)` has its apex `sag` outside
/// the plane of the facet: on the sphere, a sliver that is flat with the facet to within `sag` and no more, the
/// way an exporter that meshes a sphere finely leaves the row of nodes next to the circle where
/// it meets a fillet. The other facets have the triangle that leans away from them. With `sag`
/// below the noise of the numbers the sliver is the facet's as far as any rule can tell, above
/// it the sliver is the dome's.
pub fn pin_with_sliver_dome(
    n: usize,
    radius: f64,
    height: f64,
    rows: usize,
    sag: f64,
    with_sliver: &dyn Fn(usize) -> bool,
) -> Vec<Tri> {
    let step = std::f64::consts::TAU / n as f64;
    // The first node above facet `k` is at the middle angle of the facet, so its distance from the
    // plane of the facet (which is `radius * cos(step / 2)` from the axis) is
    // `radius * cos(latitude) - radius * cos(step / 2)`.
    let sliver = ((step / 2.0).cos() + sag / radius).acos();
    domed_pin(n, radius, height, rows, &|k| {
        with_sliver(k).then_some(sliver)
    })
}

/// The triangles with every coordinate rounded to a multiple of `step` (computed in `f64`, then stored as
/// an `f32`): the mesh of a program that rounds its numbers, to a micrometre say, before it writes them,
/// so that every vertex is off the surface it came from by up to half a step on each axis.
pub fn quantised(triangles: &[Tri], step: f64) -> Vec<Tri> {
    triangles
        .iter()
        .map(|t| t.map(|v| v.map(|x| ((f64::from(x) / step).round() * step) as f32)))
        .collect()
}

/// A plate 8 high with a pocket of radius 3 cut 3 deep from its bottom face, beside a hole of radius
/// 1.7 whose lower rim is a 45 degree countersink of 0.4 (the cone goes from radius 2.1 at the bottom
/// face to 1.7). The axes are 4.77 apart, so the cone reaches 0.33 up the wall of the pocket and meets it
/// along a curve of 13 corners that no plane contains: the wall of the pocket is a ring that is part
/// circle at the bottom and part curve of the cone, which is a ring of its own. The wall of the pocket
/// and the cone are triangles that zigzag between rings at other angles (no two coplanar), as an
/// exporter writes them. `noise` moves the corners of the curve off both surfaces (it puts them on its
/// own approximation of the curve, a few ten-thousandths of a millimetre off). The pocket is
/// centred on (-2.385, 0), the hole on (2.385, 0).
pub fn counterbore_beside_countersink(noise: f64) -> Vec<Tri> {
    use std::f64::consts::TAU;
    type Ring = Vec<(f64, [f64; 3])>;
    type Piece = (Vec<[[f64; 3]; 3]>, Box<dyn Fn([f64; 3]) -> [f64; 3]>);
    let (a, b, s) = ([-2.385f64, 0.0], [2.385f64, 0.0], [0.45f64, 0.0]);
    let (ra, rb, r0, rim, top, depth) = (3.0f64, 1.7f64, 2.1f64, 0.4f64, 8.0f64, 3.0f64);
    let about = |c: [f64; 2], p: [f64; 3]| (p[1] - c[1]).atan2(p[0] - c[0]).rem_euclid(TAU);
    let sorted = |c: [f64; 2], mut points: Vec<[f64; 3]>| -> Ring {
        points.sort_by(|p, q| about(c, *p).total_cmp(&about(c, *q)));
        points.into_iter().map(|p| (about(c, p), p)).collect()
    };
    let circle = |c: [f64; 2], r: f64, z: f64, n: usize, phase: f64| -> Vec<[f64; 3]> {
        (0..n)
            .map(|k| {
                let t = phase + TAU * k as f64 / n as f64;
                [c[0] + r * t.cos(), c[1] + r * t.sin(), z]
            })
            .collect()
    };
    // The curve where the cone meets the wall of the pocket, from p1 to p2 (both on the bottom face).
    let half = ((4.77f64 * 4.77 + ra * ra - r0 * r0) / (2.0 * 4.77 * ra)).acos();
    let at_a = |t: f64, z: f64| [a[0] + ra * t.cos(), a[1] + ra * t.sin(), z];
    let (p1, p2) = (at_a(-half, 0.0), at_a(half, 0.0));
    let bump: Vec<[f64; 3]> = (1..12)
        .map(|k| {
            let t = -half + 2.0 * half * f64::from(k) / 12.0;
            let q = at_a(t, 0.0);
            let z = r0 - (q[0] - b[0]).hypot(q[1] - b[1]);
            [q[0] + noise * 0.3, q[1] + noise * 0.2, z + noise * 0.9]
        })
        .collect();
    // Arcs of the two circles on the bottom face, outside each other.
    let arc_a: Vec<[f64; 3]> = (1..60)
        .map(|k| at_a(half + (TAU - 2.0 * half) * f64::from(k) / 60.0, 0.0))
        .collect();
    let (psi1, psi2) = (about(b, p1), about(b, p2));
    let (lo, hi) = (psi1.min(psi2), psi1.max(psi2));
    let arc_b: Vec<[f64; 3]> = (1..40)
        .map(|k| {
            let t = hi + (lo + TAU - hi) * f64::from(k) / 40.0;
            [b[0] + r0 * t.cos(), b[1] + r0 * t.sin(), 0.0]
        })
        .collect();
    let ends = [p1, p2];
    let ring_a_low = sorted(a, [&ends[..], &arc_a, &bump].concat());
    let cone_rim = sorted(b, [&ends[..], &arc_b, &bump].concat());
    let union = sorted(s, [&ends[..], &arc_a, &arc_b].concat());
    let ring_a_top = sorted(a, circle(a, ra, depth, 72, 0.011));
    let ring_b_in = sorted(b, circle(b, rb, rim, 48, 0.0));
    let ring_b_top = sorted(b, circle(b, rb, top, 48, 0.0));
    // The outline of the plate: its points as seen from the middle of the lens (for the bottom face) and
    // from the hole (for the top face).
    let outer = circle(s, 10.0, 0.0, 64, 0.0);
    let outer_low = sorted(s, outer.clone());
    let outer_top: Ring = outer_low
        .iter()
        .map(|&(t, p)| (t, [p[0], p[1], top]))
        .collect();
    let outer_top_b = sorted(b, outer.iter().map(|p| [p[0], p[1], top]).collect());

    // Triangles between two closed rings round one centre, each sorted by angle: the two are walked
    // together, a triangle being made at each step from the edge of the ring that advances and the
    // vertex that the other ring is at.
    let strip = |inner: &Ring, outer: &Ring| -> Vec<[[f64; 3]; 3]> {
        let (ni, no) = (inner.len() as isize, outer.len() as isize);
        let angle = |ring: &Ring, k: isize| {
            let n = ring.len() as isize;
            ring[k.rem_euclid(n) as usize].0 + TAU * k.div_euclid(n) as f64
        };
        let point = |ring: &Ring, k: isize| ring[k.rem_euclid(ring.len() as isize) as usize].1;
        // the outer vertex at or before the first inner one
        let mut j: isize = -1;
        while angle(outer, j + 1) <= angle(inner, 0) {
            j += 1;
        }
        let mut i: isize = 0;
        let mut out = Vec::new();
        for _ in 0..ni + no {
            if angle(inner, i + 1) <= angle(outer, j + 1) {
                out.push([point(inner, i), point(inner, i + 1), point(outer, j)]);
                i += 1;
            } else {
                out.push([point(outer, j), point(outer, j + 1), point(inner, i)]);
                j += 1;
            }
        }
        out
    };
    let quads = |low: &Ring, high: &Ring| -> Vec<[[f64; 3]; 3]> {
        let n = low.len();
        (0..n)
            .flat_map(|i| {
                let j = (i + 1) % n;
                [
                    [low[i].1, low[j].1, high[j].1],
                    [low[i].1, high[j].1, high[i].1],
                ]
            })
            .collect()
    };
    let mut pieces: Vec<Piece> = Vec::new();
    let radial = |c: [f64; 2], sign: f64| -> Box<dyn Fn([f64; 3]) -> [f64; 3]> {
        Box::new(move |p| {
            let (x, y) = (p[0] - c[0], p[1] - c[1]);
            let l = x.hypot(y);
            [sign * x / l, sign * y / l, 0.0]
        })
    };
    let constant = |n: [f64; 3]| -> Box<dyn Fn([f64; 3]) -> [f64; 3]> { Box::new(move |_| n) };
    pieces.push((strip(&union, &outer_low), constant([0.0, 0.0, -1.0])));
    pieces.push((strip(&ring_b_top, &outer_top_b), constant([0.0, 0.0, 1.0])));
    pieces.push((quads(&outer_low, &outer_top), radial(s, 1.0)));
    pieces.push((strip(&ring_a_low, &ring_a_top), radial(a, -1.0)));
    pieces.push((quads(&ring_b_in, &ring_b_top), radial(b, -1.0)));
    let centre = ring_a_top.iter().map(|v| v.1).collect::<Vec<_>>();
    pieces.push((
        (0..centre.len())
            .map(|i| {
                [
                    [a[0], a[1], depth],
                    centre[i],
                    centre[(i + 1) % centre.len()],
                ]
            })
            .collect(),
        constant([0.0, 0.0, -1.0]),
    ));
    // The countersink faces the void: toward its axis and down.
    pieces.push((
        strip(&ring_b_in, &cone_rim),
        Box::new(move |p| {
            let (x, y) = (p[0] - b[0], p[1] - b[1]);
            let l = x.hypot(y);
            [-x / l, -y / l, -1.0]
        }),
    ));
    let mut triangles = Vec::new();
    for (list, wanted) in pieces {
        for t in list {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let middle: [f64; 3] = std::array::from_fn(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
            let flip = dot(n, wanted(middle)) < 0.0;
            let mut f = t.map(|v| v.map(|x| x as f32));
            if flip {
                f.swap(1, 2);
            }
            triangles.push(f);
        }
    }
    triangles
}

/// An OBJ file of boxes, each an object of its own (`o`, and `""` is one without a name) with the
/// eight corners and the six faces of its own; a box is its name, the corner nearest the origin
/// and the three sides.
pub fn boxes(list: &[(Option<&str>, [f64; 3], [f64; 3])]) -> String {
    let mut text = String::new();
    for (k, (name, at, side)) in list.iter().enumerate() {
        text += &format!("o {}\n", name.unwrap_or_default());
        for (x, y, z) in [
            (0, 0, 0),
            (1, 0, 0),
            (1, 1, 0),
            (0, 1, 0),
            (0, 0, 1),
            (1, 0, 1),
            (1, 1, 1),
            (0, 1, 1),
        ] {
            let corner = [x, y, z].map(f64::from);
            text += &format!(
                "v {} {} {}\n",
                at[0] + corner[0] * side[0],
                at[1] + corner[1] * side[1],
                at[2] + corner[2] * side[2]
            );
        }
        for face in [
            "1 4 3 2", "5 6 7 8", "1 2 6 5", "4 8 7 3", "1 5 8 4", "2 3 7 6",
        ] {
            let numbers: Vec<String> = face
                .split(' ')
                .map(|n| (n.parse::<usize>().unwrap() + 8 * k).to_string())
                .collect();
            text += &format!("f {}\n", numbers.join(" "));
        }
    }
    text
}
