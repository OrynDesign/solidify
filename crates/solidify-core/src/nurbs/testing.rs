// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Meshes for the tests of this module (compiled for tests only).

/// A pseudo-random number in `[0, 1)` that depends on nothing but the seed (a 64-bit linear
/// congruential generator), so that a test mesh is the same on every machine and every run.
pub(crate) struct Lcg(pub u64);

impl Lcg {
    pub(crate) fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f64) / (1u64 << 31) as f64
    }
}

/// A grid of `(nx + 1) * (ny + 1)` vertices at the points `f(i / nx, j / ny)`, each quad cut
/// along its shorter diagonal. Vertex `(i, j)` is number `i * (ny + 1) + j`.
pub(crate) fn grid(
    nx: usize,
    ny: usize,
    f: impl Fn(f64, f64) -> [f64; 3],
) -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
    let mut positions = Vec::new();
    for i in 0..=nx {
        for j in 0..=ny {
            positions.push(f(i as f64 / nx as f64, j as f64 / ny as f64));
        }
    }
    let at = |i: usize, j: usize| (i * (ny + 1) + j) as u32;
    let distance = |a: u32, b: u32| {
        let (p, q) = (positions[a as usize], positions[b as usize]);
        (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)
    };
    let mut triangles = Vec::new();
    for i in 0..nx {
        for j in 0..ny {
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
            if distance(a, c) <= distance(b, d) {
                triangles.push([a, b, c]);
                triangles.push([a, c, d]);
            } else {
                triangles.push([a, b, d]);
                triangles.push([b, c, d]);
            }
        }
    }
    (positions, triangles)
}

/// A flat ring of `slices` vertices per circle and `rings + 1` circles from `inner` to `outer`
/// (ring `k` starts at vertex `k * slices`).
pub(crate) fn annulus(
    slices: usize,
    rings: usize,
    inner: f64,
    outer: f64,
) -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
    let mut positions = Vec::new();
    for k in 0..=rings {
        let r = inner + (outer - inner) * k as f64 / rings as f64;
        for s in 0..slices {
            let a = std::f64::consts::TAU * s as f64 / slices as f64;
            positions.push([r * a.cos(), r * a.sin(), 0.0]);
        }
    }
    let at = |k: usize, s: usize| (k * slices + s % slices) as u32;
    let mut triangles = Vec::new();
    for k in 0..rings {
        for s in 0..slices {
            triangles.push([at(k, s), at(k, s + 1), at(k + 1, s)]);
            triangles.push([at(k, s + 1), at(k + 1, s + 1), at(k + 1, s)]);
        }
    }
    (positions, triangles)
}

/// The height of the bump of the test plate at `(x, y)` over a plate of size `(w, h)`: a gentle
/// hill and a ripple, smooth and with no symmetry.
pub(crate) fn bump(x: f64, y: f64, w: f64, h: f64) -> f64 {
    let (u, v) = (x / w, y / h);
    3.0 + 1.6 * (-((u - 0.5).powi(2) * w * w + (v - 0.47).powi(2) * h * h) / 60.0).exp()
        + 0.5 * (x / 4.0).sin() * (y / 5.0).cos()
        + 0.002 * x
}

/// A closed plate `w` by `h` whose top is `z = bump(x, y)` over a grid of nodes moved a little in
/// the plane (`jitter` of a cell), with a flat bottom at `z = 0` and four straight walls: the part
/// a CAD makes of a free-form top, meshed so that every vertex lies on the true surface. The
/// triangles of the solid, in the form the readers give (corners are `f32`).
pub(crate) fn bumped_plate(
    nx: usize,
    ny: usize,
    (w, h): (f64, f64),
    jitter: f64,
    seed: u64,
) -> Vec<[[f32; 3]; 3]> {
    let mut rng = Lcg(seed);
    // Node positions in the plane: the edges of the plate stay straight.
    let mut xy = Vec::new();
    for i in 0..=nx {
        for j in 0..=ny {
            let mut x = w * i as f64 / nx as f64;
            let mut y = h * j as f64 / ny as f64;
            if i > 0 && i < nx {
                x += (rng.next() - 0.5) * jitter * w / nx as f64;
            }
            if j > 0 && j < ny {
                y += (rng.next() - 0.5) * jitter * h / ny as f64;
            }
            xy.push([x, y]);
        }
    }
    let at = |i: usize, j: usize| i * (ny + 1) + j;
    let top = |i: usize, j: usize| {
        let [x, y] = xy[at(i, j)];
        [x as f32, y as f32, bump(x, y, w, h) as f32]
    };
    let bottom = |i: usize, j: usize| {
        let [x, y] = xy[at(i, j)];
        [x as f32, y as f32, 0.0f32]
    };
    let mut all: Vec<[[f32; 3]; 3]> = Vec::new();
    let sq = |p: [f32; 3], q: [f32; 3]| {
        (0..3)
            .map(|k| (f64::from(p[k]) - f64::from(q[k])).powi(2))
            .sum::<f64>()
    };
    // The top first: seen from above the grid runs counter-clockwise, so these point up.
    for i in 0..nx {
        for j in 0..ny {
            let (a, b, c, d) = (top(i, j), top(i + 1, j), top(i + 1, j + 1), top(i, j + 1));
            if sq(a, c) <= sq(b, d) {
                all.push([a, b, c]);
                all.push([a, c, d]);
            } else {
                all.push([a, b, d]);
                all.push([b, c, d]);
            }
        }
    }
    let tops = all.len();
    for i in 0..nx {
        for j in 0..ny {
            let (a, b, c, d) = (
                bottom(i, j),
                bottom(i + 1, j),
                bottom(i + 1, j + 1),
                bottom(i, j + 1),
            );
            if sq(a, c) <= sq(b, d) {
                all.push([a, b, c]);
                all.push([a, c, d]);
            } else {
                all.push([a, b, d]);
                all.push([b, c, d]);
            }
        }
    }
    // The four walls: a quad between each top edge on the outline and the bottom one under it.
    let mut wall = |p: [usize; 2], q: [usize; 2]| {
        let (a, b) = (top(p[0], p[1]), top(q[0], q[1]));
        let (c, d) = (bottom(q[0], q[1]), bottom(p[0], p[1]));
        all.push([a, b, c]);
        all.push([a, c, d]);
    };
    for i in 0..nx {
        wall([i, 0], [i + 1, 0]);
        wall([i + 1, ny], [i, ny]);
    }
    for j in 0..ny {
        wall([nx, j], [nx, j + 1]);
        wall([0, j + 1], [0, j]);
    }
    // The bottom and the walls are flat and square to the axes: turn each so that its normal
    // points away from the middle of the solid.
    let middle = [w as f32 / 2.0, h as f32 / 2.0, 1.5f32];
    for t in &mut all[tops..] {
        let n = [
            (t[1][1] - t[0][1]) * (t[2][2] - t[0][2]) - (t[1][2] - t[0][2]) * (t[2][1] - t[0][1]),
            (t[1][2] - t[0][2]) * (t[2][0] - t[0][0]) - (t[1][0] - t[0][0]) * (t[2][2] - t[0][2]),
            (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]),
        ];
        let c = [
            (t[0][0] + t[1][0] + t[2][0]) / 3.0 - middle[0],
            (t[0][1] + t[1][1] + t[2][1]) / 3.0 - middle[1],
            (t[0][2] + t[1][2] + t[2][2]) / 3.0 - middle[2],
        ];
        if n[0] * c[0] + n[1] * c[1] + n[2] * c[2] < 0.0 {
            t.swap(1, 2);
        }
    }
    all
}

/// A closed block `w` by `h` with a free top (a ripple along each side, which add: the surface has no twist) whose right-hand
/// side is no wall but a flat ramp that goes down from the top to the bottom at `slope` (fall over run): one flat face of `ny + 1`
/// triangles, each many times longer than a cell of the top, that meets the top along a curve (the top ends where it meets the
/// plane of the ramp, so that every vertex of that curve is in the plane): a free-form top that ends in a sloping flat, the way a
/// CAD part does. The triangles of the solid, in the form the readers give (corners are `f32`); the first `2 * nx * ny` are the
/// top's.
pub(crate) fn plate_with_ramp(
    nx: usize,
    ny: usize,
    (w, h): (f64, f64),
    slope: f64,
) -> Vec<[[f32; 3]; 3]> {
    let height = 3.0;
    let surface = |x: f64, y: f64| height + 0.5 * (x / 4.0).sin() + 0.35 * (y / 5.0).cos();
    let ramp = |x: f64| height - slope * (x - w);
    // Where the row at `y` meets the ramp: the top rises less than the ramp falls, so the gap between them has one zero.
    let end = |y: f64| {
        let (mut low, mut high) = (w - 8.0, w + 8.0);
        for _ in 0..60 {
            let mid = 0.5 * (low + high);
            if surface(mid, y) > ramp(mid) {
                high = mid;
            } else {
                low = mid;
            }
        }
        0.5 * (low + high)
    };
    let y_at = |j: usize| h * j as f64 / ny as f64;
    let ends: Vec<f64> = (0..=ny).map(|j| end(y_at(j))).collect();
    let x_at = |i: usize, j: usize| ends[j] * i as f64 / nx as f64;
    let top = |i: usize, j: usize| {
        let (x, y) = (x_at(i, j), y_at(j));
        [x as f32, y as f32, surface(x, y) as f32]
    };
    let bottom = |i: usize, j: usize| [x_at(i, j) as f32, y_at(j) as f32, 0.0f32];
    let foot = w + height / slope;
    let (q0, q1) = ([foot as f32, 0.0, 0.0], [foot as f32, h as f32, 0.0]);
    let sq = |p: [f32; 3], q: [f32; 3]| {
        (0..3)
            .map(|k| (f64::from(p[k]) - f64::from(q[k])).powi(2))
            .sum::<f64>()
    };
    let mut all: Vec<[[f32; 3]; 3]> = Vec::new();
    let quad = |all: &mut Vec<[[f32; 3]; 3]>, a, b, c, d| {
        if sq(a, c) <= sq(b, d) {
            all.extend([[a, b, c], [a, c, d]]);
        } else {
            all.extend([[a, b, d], [b, c, d]]);
        }
    };
    for i in 0..nx {
        for j in 0..ny {
            quad(
                &mut all,
                top(i, j),
                top(i + 1, j),
                top(i + 1, j + 1),
                top(i, j + 1),
            );
        }
    }
    let tops = all.len();
    for i in 0..nx {
        for j in 0..ny {
            quad(
                &mut all,
                bottom(i, j),
                bottom(i + 1, j),
                bottom(i + 1, j + 1),
                bottom(i, j + 1),
            );
        }
    }
    // The ramp and the bottom under it are fans from the foot of the ramp; its sides are triangles in the walls.
    for j in 0..ny {
        all.push([q0, top(nx, j), top(nx, j + 1)]);
        all.push([q0, bottom(nx, j + 1), bottom(nx, j)]);
    }
    all.push([q0, top(nx, ny), q1]);
    all.push([q0, q1, bottom(nx, ny)]);
    all.push([top(nx, 0), bottom(nx, 0), q0]);
    all.push([top(nx, ny), q1, bottom(nx, ny)]);
    for i in 0..nx {
        quad(
            &mut all,
            top(i, 0),
            top(i + 1, 0),
            bottom(i + 1, 0),
            bottom(i, 0),
        );
        quad(
            &mut all,
            top(i + 1, ny),
            top(i, ny),
            bottom(i, ny),
            bottom(i + 1, ny),
        );
    }
    for j in 0..ny {
        quad(
            &mut all,
            top(0, j + 1),
            top(0, j),
            bottom(0, j),
            bottom(0, j + 1),
        );
    }
    // Everything but the top is flat: turn each triangle so that its normal points away from the middle of the solid.
    let middle = [w as f32 / 2.0, h as f32 / 2.0, 1.5f32];
    for t in &mut all[tops..] {
        let sub = |p: [f32; 3], q: [f32; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
        let (u, v) = (sub(t[1], t[0]), sub(t[2], t[0]));
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let out = sub(t[0], middle);
        if n[0] * out[0] + n[1] * out[1] + n[2] * out[2] < 0.0 {
            t.swap(1, 2);
        }
    }
    all
}

/// The mesh of `positions` and `triangles`, with the corners rounded to `f32` as a reader does.
pub(crate) fn mesh_of(positions: &[[f64; 3]], triangles: &[[u32; 3]]) -> crate::Mesh {
    crate::Mesh {
        vertices: positions.iter().map(|p| p.map(|c| c as f32)).collect(),
        triangles: triangles.to_vec(),
        resolution: 0.0,
        offset: [0.0; 3],
    }
}

/// The top of a test plate 40 by 30: a grid of nodes moved a little in the plane (the edges of the plate stay
/// straight), every vertex on the true surface `bump`. Vertex `(i, j)` is number `i * (ny + 1) + j`; the mesh and its
/// number of triangles.
pub(crate) fn plate_top(nx: usize, ny: usize) -> (crate::Mesh, usize) {
    let (positions, triangles) = grid(nx, ny, |u, v| {
        let x = 40.0 * u + 0.35 * (1.0 - (2.0 * u - 1.0).powi(2)) * (17.0 * v + 3.0 * u).sin();
        let y = 30.0 * v + 0.35 * (1.0 - (2.0 * v - 1.0).powi(2)) * (13.0 * u).cos();
        [x, y, bump(x, y, 40.0, 30.0)]
    });
    (mesh_of(&positions, &triangles), triangles.len())
}

/// The height of the top of the rippled block over a block of size `(w, h)`: a ripple along each side and a narrow hill,
/// smooth, with no symmetry and no analytic form (so no recogniser takes it). The ripples add (no term of them has
/// twist), so that a facet of the grid is off the surface by what the turn of the mesh across its edges says; a surface
/// that twists is off its facets by up to three times that, and the check of the sag that the writer makes would take
/// it for a surface that wanders.
pub(crate) fn ripple(x: f64, y: f64, w: f64, h: f64) -> f64 {
    let (u, v) = (x / w, y / h);
    let ridge = 0.6 * (std::f64::consts::TAU * 1.3 * u + 0.4).sin()
        + 0.4 * (std::f64::consts::TAU * 0.9 * v).cos();
    let hill = (-((u - 0.3).powi(2) + (v - 0.6).powi(2)) / 0.03).exp();
    0.25 * w + 0.08 * w * ridge + 0.05 * w * hill
}

/// A closed block `w` by `h` with a flat bottom, four straight walls and the top `z = ripple(x, y)` over a regular grid
/// of `nx` by `ny` cells (each cut along its shorter diagonal): a part with a free-form face and nothing else free-form. The
/// triangles in the form the readers give, with the normals out of the solid.
pub(crate) fn rippled_block(nx: usize, ny: usize, (w, h): (f64, f64)) -> Vec<[[f32; 3]; 3]> {
    let top = |i: usize, j: usize| {
        let (x, y) = (w * i as f64 / nx as f64, h * j as f64 / ny as f64);
        [x as f32, y as f32, ripple(x, y, w, h) as f32]
    };
    let bottom = |i: usize, j: usize| {
        [
            (w * i as f64 / nx as f64) as f32,
            (h * j as f64 / ny as f64) as f32,
            0.0f32,
        ]
    };
    let sq = |p: [f32; 3], q: [f32; 3]| {
        (0..3)
            .map(|k| (f64::from(p[k]) - f64::from(q[k])).powi(2))
            .sum::<f64>()
    };
    let mut all: Vec<[[f32; 3]; 3]> = Vec::new();
    for (corner, up) in [
        (&top as &dyn Fn(usize, usize) -> [f32; 3], true),
        (&bottom, false),
    ] {
        for i in 0..nx {
            for j in 0..ny {
                let (a, b, c, d) = (
                    corner(i, j),
                    corner(i + 1, j),
                    corner(i + 1, j + 1),
                    corner(i, j + 1),
                );
                let cells = if sq(a, c) <= sq(b, d) {
                    [[a, b, c], [a, c, d]]
                } else {
                    [[a, b, d], [b, c, d]]
                };
                for t in cells {
                    // counter-clockwise seen from above: the top faces up; the bottom is turned over
                    all.push(if up { t } else { [t[0], t[2], t[1]] });
                }
            }
        }
    }
    let tops = all.len();
    let mut wall = |p: [usize; 2], q: [usize; 2]| {
        let (a, b) = (top(p[0], p[1]), top(q[0], q[1]));
        let (c, d) = (bottom(q[0], q[1]), bottom(p[0], p[1]));
        all.push([a, b, c]);
        all.push([a, c, d]);
    };
    for i in 0..nx {
        wall([i, 0], [i + 1, 0]);
        wall([i + 1, ny], [i, ny]);
    }
    for j in 0..ny {
        wall([nx, j], [nx, j + 1]);
        wall([0, j + 1], [0, j]);
    }
    // A wall is flat and square to the axes: turn each so that its normal points away from the middle of the block.
    let middle = [w as f32 / 2.0, h as f32 / 2.0, 0.0];
    for t in &mut all[tops..] {
        let sub = |p: [f32; 3], q: [f32; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
        let (u, v) = (sub(t[1], t[0]), sub(t[2], t[0]));
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let out = sub(t[0], middle);
        if n[0] * out[0] + n[1] * out[1] + n[2] * out[2] < 0.0 {
            t.swap(1, 2);
        }
    }
    all
}

/// `triangles` scaled by `scale`, turned by `turn` radians about the axis `axis` (through the origin) and moved by
/// `shift`, in that order, with the corners rounded to `f32` as a reader does.
pub(crate) fn moved(
    triangles: &[[[f32; 3]; 3]],
    scale: f64,
    (axis, turn): ([f64; 3], f64),
    shift: [f64; 3],
) -> Vec<[[f32; 3]; 3]> {
    let length = axis.iter().map(|a| a * a).sum::<f64>().sqrt();
    let k = axis.map(|a| a / length);
    let (sin, cos) = turn.sin_cos();
    let rotate = |p: [f64; 3]| -> [f64; 3] {
        // Rodrigues' formula
        let cross = [
            k[1] * p[2] - k[2] * p[1],
            k[2] * p[0] - k[0] * p[2],
            k[0] * p[1] - k[1] * p[0],
        ];
        let dot = k[0] * p[0] + k[1] * p[1] + k[2] * p[2];
        std::array::from_fn(|i| p[i] * cos + cross[i] * sin + k[i] * dot * (1.0 - cos))
    };
    triangles
        .iter()
        .map(|t| {
            t.map(|corner| {
                let p = rotate(corner.map(|c| f64::from(c) * scale));
                std::array::from_fn(|i| (p[i] + shift[i]) as f32)
            })
        })
        .collect()
}
