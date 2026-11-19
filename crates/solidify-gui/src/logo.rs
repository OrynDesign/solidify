// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The Solidify mark, drawn with the painter.
//!
//! It is the mark of `brand/solidify-mark.svg` (`brand/README.md` says where it comes from):
//! a black rounded tile with a sheen and a flat grey rim; an **S** with a cyan-to-blue gradient
//! (a bar, a bend, a bar, a bend and a bar, the same width all along, flat ends); and behind it,
//! down and to the right, the same S as a wash of cyan with a mesh of triangles inside it and a
//! light outline: what it was, behind what it is now. Nothing is loaded and nothing is redrawn:
//! the numbers and the colours below are the ones of the SVG, in its own units, and the tests
//! read the file and compare (the tile, the 113 triangles, every colour stop, the outline of the
//! S) and look at the colours that come out.
//!
//! The SVG's box is 1048 units wide and starts at (-24, -24). The S, the second S and the mesh
//! are in a group that the file moves by (-23, -23); the numbers here are the group's, as in the
//! file, so that one can be looked for in the other.
//!
//! `detailed` is for sizes from about 64 points up: it draws the mesh. Below that the mesh is
//! noise and the second S is a wash with a heavier outline, the drawing of `solidify-small.svg`.

use std::sync::LazyLock;

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2, vec2};

/// The side of the SVG's box and where it starts, in its units.
const BOX: f32 = 1048.0;
const BOX_START: f32 = -24.0;
/// What the file moves the group of the S by, in x and in y.
const GROUP_SHIFT: f32 = -23.0;

// ---------------------------------------------------------------------------
// The data of the mark
// ---------------------------------------------------------------------------

/// The outline of the tile, in the units of the box (not of the group): 93 points as x, y pairs.
#[rustfmt::skip]
const TILE: [f32; 186] = [
    754.2, 991.7, 749.5, 992.1, 248.6, 992.1, 228.1, 990.1, 212.3, 987.3, 200.2, 984.5,
    175.0, 976.9, 149.0, 965.8, 125.7, 952.7, 111.7, 943.3, 96.6, 932.0, 81.0, 918.5,
    72.6, 910.1, 59.2, 894.8, 47.3, 879.0, 37.1, 863.1, 27.7, 846.4, 20.8, 831.5,
    14.8, 816.6, 10.1, 802.6, 6.2, 788.6, 1.5, 764.4, -0.4, 746.7, -0.4, 248.6,
    2.5, 224.4, 5.5, 209.5, 10.1, 191.8, 19.8, 165.7, 25.8, 152.7, 35.2, 135.9,
    48.4, 116.2, 54.6, 108.0, 64.7, 95.9, 73.1, 87.5, 76.4, 83.5, 80.1, 80.5,
    88.0, 72.6, 103.4, 60.2, 110.8, 54.8, 122.0, 47.3, 143.4, 35.1, 157.1, 28.9,
    171.3, 23.1, 191.8, 16.6, 203.0, 13.8, 223.5, 9.9, 240.2, 8.0, 250.5, 7.9,
    257.0, 7.0, 744.9, 7.0, 749.5, 7.0, 754.2, 7.9, 761.6, 8.0, 770.9, 9.0,
    796.1, 13.6, 813.8, 18.5, 830.5, 24.1, 851.0, 32.9, 872.4, 44.6, 888.5, 54.9,
    900.4, 63.9, 912.5, 74.0, 934.8, 96.4, 944.5, 108.0, 953.6, 120.1, 961.0, 131.3,
    971.1, 148.5, 977.4, 161.1, 984.3, 177.8, 989.9, 194.6, 994.5, 213.2, 997.5, 230.0,
    999.5, 246.7, 999.5, 744.9, 997.5, 763.5, 992.7, 788.6, 989.0, 801.7, 980.6, 825.9,
    977.0, 834.3, 967.6, 852.9, 960.1, 865.9, 948.9, 882.7, 938.0, 896.6, 931.5, 904.1,
    909.7, 925.9, 890.3, 941.3, 873.4, 952.7, 863.1, 958.8, 849.2, 966.2, 838.0, 971.3,
    815.6, 979.7, 796.1, 985.2, 770.9, 990.1,
];

/// The mesh, in the units of the group: 64 vertices as x, y pairs, and 113 triangles of three
/// indices of vertices. The file clips them to the second S.
#[rustfmt::skip]
const MESH_VERTICES: [f32; 128] = [
    249.4, 643.2, 251.9, 806.7, 247.8, 581.1, 266.4, 757.1, 271.7, 420.7, 248.8, 506.1,
    261.5, 253.2, 799.0, 720.7, 838.0, 520.0, 806.0, 803.8, 735.2, 744.6, 763.2, 829.1,
    429.4, 249.0, 646.9, 251.6, 516.7, 259.8, 354.7, 291.5, 528.8, 330.2, 734.6, 288.4,
    820.7, 275.6, 277.2, 328.0, 435.8, 423.7, 501.8, 439.5, 641.7, 361.4, 331.5, 565.9,
    355.2, 813.9, 725.9, 414.3, 763.4, 331.8, 839.2, 440.6, 828.5, 327.2, 406.0, 334.5,
    371.4, 405.4, 588.1, 267.9, 583.0, 435.0, 365.8, 495.6, 428.4, 838.0, 515.1, 824.5,
    333.2, 745.3, 652.2, 815.9, 561.4, 818.2, 489.0, 505.2, 352.3, 343.6, 600.6, 369.9,
    418.2, 509.8, 424.9, 574.7, 414.9, 745.0, 563.2, 515.4, 814.8, 579.4, 745.7, 572.9,
    518.4, 666.4, 483.6, 592.4, 591.3, 608.0, 578.8, 749.5, 523.7, 732.5, 339.4, 678.0,
    657.6, 523.5, 801.0, 669.3, 441.3, 672.4, 678.2, 758.9, 665.2, 681.3, 599.7, 652.5,
    642.7, 581.8, 728.6, 505.0, 645.1, 415.0, 717.6, 659.0,
];
#[rustfmt::skip]
const MESH_TRIANGLES: [u8; 339] = [
    0, 1, 2, 0, 3, 1, 4, 5, 6, 7, 8, 9, 10, 9, 11, 10, 7, 9, 12, 13, 14, 12, 15, 6,
    16, 12, 14, 17, 13, 18, 19, 4, 6, 15, 19, 6, 20, 16, 21, 17, 22, 13, 23, 0, 2, 5, 23, 2,
    3, 24, 1, 25, 26, 27, 26, 28, 27, 22, 26, 25, 26, 22, 17, 28, 26, 18, 26, 17, 18, 29, 12, 16,
    20, 29, 16, 12, 29, 15, 29, 20, 30, 22, 31, 13, 13, 31, 14, 31, 16, 14, 16, 32, 21, 20, 33, 30,
    33, 4, 30, 33, 5, 4, 33, 23, 5, 24, 34, 1, 34, 35, 11, 36, 24, 3, 35, 37, 11, 38, 37, 35,
    39, 20, 21, 40, 29, 30, 29, 40, 15, 40, 19, 15, 4, 40, 30, 19, 40, 4, 31, 41, 16, 41, 31, 22,
    41, 32, 16, 23, 42, 43, 33, 42, 23, 42, 39, 43, 42, 33, 20, 39, 42, 20, 44, 34, 24, 36, 44, 24,
    34, 44, 35, 32, 45, 21, 45, 39, 21, 46, 47, 8, 48, 49, 50, 49, 45, 50, 45, 49, 39, 39, 49, 43,
    51, 37, 38, 44, 52, 35, 51, 52, 48, 52, 38, 35, 52, 51, 38, 53, 44, 36, 53, 23, 43, 23, 53, 0,
    0, 53, 3, 53, 36, 3, 54, 45, 32, 55, 8, 7, 55, 46, 8, 46, 55, 47, 56, 49, 48, 52, 56, 48,
    56, 52, 44, 49, 56, 43, 56, 53, 43, 53, 56, 44, 51, 57, 37, 57, 51, 58, 57, 58, 10, 57, 10, 11,
    37, 57, 11, 51, 59, 58, 59, 48, 50, 59, 51, 48, 45, 60, 50, 54, 60, 45, 60, 59, 50, 59, 60, 58,
    60, 54, 47, 54, 61, 47, 47, 61, 8, 61, 25, 27, 8, 61, 27, 62, 54, 32, 62, 22, 25, 61, 62, 25,
    62, 61, 54, 62, 41, 22, 41, 62, 32, 63, 60, 47, 60, 63, 58, 55, 63, 47, 58, 63, 10, 10, 63, 7,
    63, 55, 7,
];

/// How wide the S is, the radius of its two bends (the line along the middle of the S) and how far
/// the second S is moved from the first, in the units of the group. The line along the S starts at
/// the right end of the top bar and ends at the left end of the bottom bar:
///
/// ```text
/// top bar     (655, 280) to (400, 280)      then a bend about (400, 390) through the left
/// middle bar  (400, 500) to (600, 500)      then a bend about (600, 610) through the right
/// bottom bar  (600, 720) to (345, 720)
/// ```
const S_WIDTH: f32 = 100.0;
const S_HALF: f32 = S_WIDTH / 2.0;
const S_BEND: f32 = 110.0;
const GHOST: f32 = 46.0;

/// The stops of a gradient: where (0 to 1) and the colour.
type Stops<const N: usize> = [(f32, [u8; 3]); N];

/// The sheen of the tile: a radial gradient centred at 30 % of the width of the tile's box and
/// at its top, of a radius of 95 % of its size (`sheen`).
const SHEEN: Stops<4> = [
    (0.0, [0x5E, 0x5F, 0x61]),
    (0.38, [0x2A, 0x2B, 0x2D]),
    (0.8, [0x0A, 0x0A, 0x0A]),
    (1.0, [0x05, 0x05, 0x05]),
];
const SHEEN_CENTRE: [f32; 2] = [0.30, 0.0];
const SHEEN_RADIUS: f32 = 0.95;
/// The rim of the tile: one flat grey, 9 units wide, centred on the outline (`rim`).
const RIM: [u8; 3] = [0x5E, 0x60, 0x66];
const RIM_WIDTH: f32 = 9.0;
/// The Ocean Mist of the wires and of the outline of the second S, and how opaque they are.
const MIST: [u8; 3] = [0x98, 0xE2, 0xFF];
const WIRE_ALPHA: f32 = 0.95;
const OUTLINE_ALPHA: f32 = 0.9;
const WIRE_WIDTH: f32 = 6.0;
const OUTLINE_WIDTH: f32 = 6.0;
/// The first S: a linear gradient from (240, 200) to (700, 800) of the group (`ogl`).
const FACE: Stops<3> = [
    (0.0, MIST),
    (0.45, [0x1A, 0xBF, 0xFF]),
    (1.0, [0x3A, 0x63, 0xFF]),
];
const FACE_FROM: [f32; 2] = [240.0, 200.0];
const FACE_TO: [f32; 2] = [700.0, 800.0];
/// The second S: a linear gradient from (240, 240) to (760, 760) (`ogu`), and how opaque it is
/// with the mesh on it (a fill of 20 % and the 50 % of the triangles, which tile it).
const WASH: Stops<2> = [(0.0, [0x1A, 0xBF, 0xFF]), (1.0, [0x3A, 0x63, 0xFF])];
const WASH_FROM: [f32; 2] = [240.0, 240.0];
const WASH_TO: [f32; 2] = [760.0, 760.0];
const WASH_ALPHA: f32 = 0.6;
/// The outline of the second S when the mesh is not drawn, as wide as in `solidify-small.svg`.
const PLAIN_OUTLINE_WIDTH: f32 = 18.0;

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------

/// Draws the mark in `rect` (a square, or the largest square at its middle).
pub fn paint(painter: &Painter, rect: Rect, detailed: bool) {
    let frame = Frame::of(rect);
    if frame.k <= 0.0 || !frame.k.is_finite() {
        return;
    }
    tile(painter, frame);
    ghost(painter, frame, detailed);
    painter.add(Shape::mesh(s_mesh(frame, 0.0, |at| {
        colour(gradient(&FACE, along(FACE_FROM, FACE_TO, at)), 1.0)
    })));
}

/// Where the units of the SVG are on the screen: the corner of the box and points per unit.
#[derive(Clone, Copy)]
struct Frame {
    start: Pos2,
    k: f32,
}

impl Frame {
    fn of(rect: Rect) -> Self {
        let size = rect.width().min(rect.height());
        Frame {
            start: rect.center() - Vec2::splat(size / 2.0),
            k: size / BOX,
        }
    }

    /// A point of the box.
    fn view(self, p: [f32; 2]) -> Pos2 {
        self.start + vec2(p[0] - BOX_START, p[1] - BOX_START) * self.k
    }

    /// A point of the group of the S.
    fn group(self, p: [f32; 2]) -> Pos2 {
        self.view([p[0] + GROUP_SHIFT, p[1] + GROUP_SHIFT])
    }
}

/// The colour of a gradient at `t` (0 to 1, and beyond it the end colours): a straight line
/// between the stops, in the same colour space as the renderers of the SVG and the painter.
fn gradient<const N: usize>(stops: &Stops<N>, t: f32) -> [f32; 3] {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    for pair in stops.windows(2) {
        let ((t0, c0), (t1, c1)) = (pair[0], pair[1]);
        if t <= t1 {
            let f = (t - t0) / (t1 - t0);
            return std::array::from_fn(|k| {
                f32::from(c0[k]) + (f32::from(c1[k]) - f32::from(c0[k])) * f
            });
        }
    }
    stops[N - 1].1.map(f32::from)
}

/// Where `p` is between `from` and `to` (0 at `from`, 1 at `to`): the position of a point on a
/// linear gradient.
fn along(from: [f32; 2], to: [f32; 2], p: [f32; 2]) -> f32 {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    ((p[0] - from[0]) * dx + (p[1] - from[1]) * dy) / (dx * dx + dy * dy)
}

/// An opaque or translucent colour from channels of 0 to 255.
fn colour(rgb: [f32; 3], alpha: f32) -> Color32 {
    let byte = |c: f32| c.round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(
        byte(rgb[0]),
        byte(rgb[1]),
        byte(rgb[2]),
        byte(alpha * 255.0),
    )
}

fn flat(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

fn mist(alpha: f32) -> Color32 {
    colour(MIST.map(f32::from), alpha)
}

/// The tile: its sheen, a mesh of rings from the middle out to the outline that carries the
/// radial gradient in the colours of its vertices, and the rim over its edge.
fn tile(painter: &Painter, frame: Frame) {
    const RINGS: usize = 8;
    let outline: Vec<[f32; 2]> = TILE.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
    let (low, high) = bounds(&outline);
    let (width, height) = (high[0] - low[0], high[1] - low[1]);
    // The radial gradient of the file is in the units of the box of the tile: a circle of 95 %
    // of its width and height (an ellipse when they differ).
    let sheen_at = |p: [f32; 2]| {
        let u = (p[0] - (low[0] + SHEEN_CENTRE[0] * width)) / (SHEEN_RADIUS * width);
        let v = (p[1] - (low[1] + SHEEN_CENTRE[1] * height)) / (SHEEN_RADIUS * height);
        colour(gradient(&SHEEN, (u * u + v * v).sqrt()), 1.0)
    };
    let n = outline.len() as f32;
    let middle = [
        outline.iter().map(|p| p[0]).sum::<f32>() / n,
        outline.iter().map(|p| p[1]).sum::<f32>() / n,
    ];
    let mut mesh = Mesh::default();
    mesh.colored_vertex(frame.view(middle), sheen_at(middle));
    for ring in 1..=RINGS {
        let s = ring as f32 / RINGS as f32;
        for p in &outline {
            let at = [
                middle[0] + (p[0] - middle[0]) * s,
                middle[1] + (p[1] - middle[1]) * s,
            ];
            mesh.colored_vertex(frame.view(at), sheen_at(at));
        }
    }
    let count = outline.len() as u32;
    for i in 0..count {
        let next = (i + 1) % count;
        mesh.add_triangle(0, 1 + i, 1 + next);
        for ring in 1..RINGS as u32 {
            let (inner, outer) = (1 + (ring - 1) * count, 1 + ring * count);
            mesh.add_triangle(inner + i, outer + i, outer + next);
            mesh.add_triangle(inner + i, outer + next, inner + next);
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::closed_line(
        outline.iter().map(|p| frame.view(*p)).collect(),
        Stroke::new((RIM_WIDTH * frame.k).max(1.0), flat(RIM)),
    ));
}

/// The second S: the wash, the wires of the mesh inside it (when `detailed`) and its outline.
fn ghost(painter: &Painter, frame: Frame, detailed: bool) {
    painter.add(Shape::mesh(s_mesh(frame, GHOST, |at| {
        colour(gradient(&WASH, along(WASH_FROM, WASH_TO, at)), WASH_ALPHA)
    })));
    let (width, least) = if detailed {
        (OUTLINE_WIDTH, 0.8)
    } else {
        (PLAIN_OUTLINE_WIDTH, 1.0)
    };
    if detailed {
        let wire = Stroke::new((WIRE_WIDTH * frame.k).max(0.75), mist(WIRE_ALPHA));
        painter.extend(
            WIRES
                .iter()
                .map(|[a, b]| Shape::line_segment([frame.group(*a), frame.group(*b)], wire)),
        );
    }
    painter.add(Shape::closed_line(
        s_outline(GHOST).iter().map(|p| frame.group(*p)).collect(),
        Stroke::new((width * frame.k).max(least), mist(OUTLINE_ALPHA)),
    ));
}

/// The bounding box of some points.
fn bounds(points: &[[f32; 2]]) -> ([f32; 2], [f32; 2]) {
    let mut low = [f32::INFINITY; 2];
    let mut high = [f32::NEG_INFINITY; 2];
    for p in points {
        for k in 0..2 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    (low, high)
}

// ---------------------------------------------------------------------------
// The S
// ---------------------------------------------------------------------------

/// A place on the line along the middle of the S (in the units of the group) and the unit vector
/// that points to one side of it, the same side all along.
#[derive(Clone, Copy)]
struct Sample {
    at: [f32; 2],
    side: [f32; 2],
}

/// The line along the middle of the S, in samples: the straight bars in steps of at most this
/// many units (a gradient is carried by the colours of the vertices, so a long bar needs some in
/// between), the bends in steps of this many degrees (the chord of a bend is 0.15 units off its
/// arc).
const BAR_STEP: f32 = 40.0;
const BEND_STEP: f32 = 5.0;

static CENTRELINE: LazyLock<Vec<Sample>> = LazyLock::new(|| {
    let mut line = Vec::new();
    bar(&mut line, [655.0, 280.0], [400.0, 280.0]);
    bend(&mut line, [400.0, 390.0], -90.0, -270.0);
    bar(&mut line, [400.0, 500.0], [600.0, 500.0]);
    bend(&mut line, [600.0, 610.0], -90.0, 90.0);
    bar(&mut line, [600.0, 720.0], [345.0, 720.0]);
    // Two pieces meet at a sample that both have.
    line.dedup_by(|later, earlier| {
        (earlier.at[0] - later.at[0]).abs() + (earlier.at[1] - later.at[1]).abs() < 1e-3
    });
    line
});

/// The samples of a straight bar from `a` to `b`.
fn bar(line: &mut Vec<Sample>, a: [f32; 2], b: [f32; 2]) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dy);
    let steps = (length / BAR_STEP).ceil().max(1.0) as usize;
    // The side is the direction turned a quarter: the same rule as in a bend.
    let side = [-dy / length, dx / length];
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        line.push(Sample {
            at: [a[0] + dx * t, a[1] + dy * t],
            side,
        });
    }
}

/// The samples of a bend about `centre` from the angle `from` to the angle `to` (degrees, y down:
/// 0 is to the right, 90 down, -90 up).
fn bend(line: &mut Vec<Sample>, centre: [f32; 2], from: f32, to: f32) {
    let steps = ((to - from).abs() / BEND_STEP).round().max(1.0) as usize;
    // Turning one way the side of a bend points away from its centre, the other way towards it,
    // so that it goes on from the bar before without a turn.
    let outward = if to < from { 1.0 } else { -1.0 };
    for i in 0..=steps {
        let angle = (from + (to - from) * i as f32 / steps as f32).to_radians();
        let (sin, cos) = angle.sin_cos();
        line.push(Sample {
            at: [centre[0] + S_BEND * cos, centre[1] + S_BEND * sin],
            side: [outward * cos, outward * sin],
        });
    }
}

/// The S moved by `offset` in x and y, as a strip of triangles along its line, the colour of
/// every vertex from `colour_at` (the position of the vertex in the units of the group).
fn s_mesh(frame: Frame, offset: f32, colour_at: impl Fn([f32; 2]) -> Color32) -> Mesh {
    let mut mesh = Mesh::default();
    for sample in CENTRELINE.iter() {
        for sign in [1.0, -1.0] {
            let at = [
                sample.at[0] + offset + sign * S_HALF * sample.side[0],
                sample.at[1] + offset + sign * S_HALF * sample.side[1],
            ];
            mesh.colored_vertex(frame.group(at), colour_at(at));
        }
    }
    for i in 0..CENTRELINE.len() as u32 - 1 {
        let a = 2 * i;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    mesh
}

/// The outline of the S moved by `offset`: along one side and back along the other.
fn s_outline(offset: f32) -> Vec<[f32; 2]> {
    let edge = |sign: f32| {
        CENTRELINE.iter().map(move |s| {
            [
                s.at[0] + offset + sign * S_HALF * s.side[0],
                s.at[1] + offset + sign * S_HALF * s.side[1],
            ]
        })
    };
    edge(1.0)
        .chain(edge(-1.0).collect::<Vec<_>>().into_iter().rev())
        .collect()
}

/// How far `p` is from the line along the middle of the S (the S that is not moved): the S is
/// where this is at most half its width (and, past the ends of the bars, it is not: see [`in_s`]).
/// The tests use it to measure the outline of the S against the file's.
#[cfg(test)]
fn from_centreline(p: [f32; 2]) -> f32 {
    let to = |q: [f32; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
    let to_bar = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        to([a[0] + dx * t, a[1] + dy * t])
    };
    // A bend is half a circle, the half on the side `side` (-1 left, 1 right); beyond that half
    // the nearest points are the two ends.
    let to_bend = |c: [f32; 2], side: f32| {
        if (p[0] - c[0]) * side >= 0.0 {
            (to(c) - S_BEND).abs()
        } else {
            to([c[0], c[1] - S_BEND]).min(to([c[0], c[1] + S_BEND]))
        }
    };
    [
        to_bar([655.0, 280.0], [400.0, 280.0]),
        to_bend([400.0, 390.0], -1.0),
        to_bar([400.0, 500.0], [600.0, 500.0]),
        to_bend([600.0, 610.0], 1.0),
        to_bar([600.0, 720.0], [345.0, 720.0]),
    ]
    .into_iter()
    .fold(f32::INFINITY, f32::min)
}

/// Whether `p` is in the S that has not been moved: in a bar (between its two ends, at most half
/// the width from its line) or in a bend (on its side, between its two radii). The ends of the S
/// are flat: past the end of a bar there is nothing, as in the file (a distance from the line
/// would make a round end).
fn in_s(p: [f32; 2]) -> bool {
    let in_bar = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        let along = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (length * length);
        let across = ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / length;
        (0.0..=1.0).contains(&along) && across <= S_HALF
    };
    let in_bend = |c: [f32; 2], side: f32| {
        (p[0] - c[0]) * side >= 0.0 && ((p[0] - c[0]).hypot(p[1] - c[1]) - S_BEND).abs() <= S_HALF
    };
    in_bar([655.0, 280.0], [400.0, 280.0])
        || in_bend([400.0, 390.0], -1.0)
        || in_bar([400.0, 500.0], [600.0, 500.0])
        || in_bend([600.0, 610.0], 1.0)
        || in_bar([600.0, 720.0], [345.0, 720.0])
}

// ---------------------------------------------------------------------------
// The wires of the mesh
// ---------------------------------------------------------------------------

/// A vertex of the mesh, in the units of the group.
fn vertex(i: u8) -> [f32; 2] {
    [
        MESH_VERTICES[2 * usize::from(i)],
        MESH_VERTICES[2 * usize::from(i) + 1],
    ]
}

/// The edges of the mesh, each once, as pairs of the indices of their vertices.
fn mesh_edges() -> Vec<(u8, u8)> {
    let mut edges: Vec<(u8, u8)> = Vec::new();
    for t in MESH_TRIANGLES.chunks_exact(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let edge = (a.min(b), a.max(b));
            if !edges.contains(&edge) {
                edges.push(edge);
            }
        }
    }
    edges
}

/// The edges of the mesh cut to the second S: the file draws the 113 triangles and clips them to
/// it, and the painter cannot clip to a shape, so the cut is made here, once.
static WIRES: LazyLock<Vec<[[f32; 2]; 2]>> = LazyLock::new(|| {
    mesh_edges()
        .into_iter()
        .flat_map(|(a, b)| inside_the_second_s(vertex(a), vertex(b)))
        .collect()
});

/// The parts of the segment from `a` to `b` that are in the second S.
fn inside_the_second_s(a: [f32; 2], b: [f32; 2]) -> Vec<[[f32; 2]; 2]> {
    let at = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let inside = |t: f32| {
        let p = at(t);
        in_s([p[0] - GHOST, p[1] - GHOST])
    };
    // Where, between `t0` (on the side `was`) and `t1`, the segment crosses the outline.
    let crossing = |mut t0: f32, mut t1: f32, was: bool| {
        for _ in 0..24 {
            let middle = (t0 + t1) / 2.0;
            if inside(middle) == was {
                t0 = middle;
            } else {
                t1 = middle;
            }
        }
        (t0 + t1) / 2.0
    };
    let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) / 2.0).ceil().max(1.0) as usize;
    let mut parts = Vec::new();
    let mut was = inside(0.0);
    let mut from = was.then_some(0.0);
    for i in 1..=steps {
        let (t0, t1) = ((i - 1) as f32 / steps as f32, i as f32 / steps as f32);
        let now = inside(t1);
        if now != was {
            let t = crossing(t0, t1, was);
            if now {
                from = Some(t);
            } else if let Some(start) = from.take() {
                parts.push([at(start), at(t)]);
            }
            was = now;
        }
    }
    if let Some(start) = from {
        parts.push([at(start), at(1.0)]);
    }
    parts
}

#[cfg(test)]
mod tests {
    //! The mark is checked against the file it comes from (`brand/solidify-mark.svg`): the
    //! numbers and the colours of this module, and then the pixels that the painter makes of
    //! them, which are drawn into an image by the software rasteriser of `preview.rs`. Nothing
    //! of the window is run and no picture is kept.

    use super::*;
    use crate::preview::{Canvas, Textures, render};
    use eframe::egui::{self, RawInput, pos2};

    const BACKGROUND: [u8; 3] = [200, 210, 220];

    fn mark() -> String {
        std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../brand/solidify-mark.svg"
        ))
        .expect("brand/solidify-mark.svg is in the repository")
    }

    /// The value of the attribute `name` of a tag.
    fn attribute(tag: &str, name: &str) -> Option<String> {
        let key = format!(" {name}=\"");
        let start = tag.find(&key)? + key.len();
        let end = tag[start..].find('"')? + start;
        Some(tag[start..end].to_string())
    }

    /// Every tag `<name ...>` of the file, as text.
    fn tags(text: &str, name: &str) -> Vec<String> {
        let open = format!("<{name} ");
        let mut found = Vec::new();
        let mut rest = text;
        while let Some(i) = rest.find(&open) {
            let end = rest[i..].find('>').expect("a tag ends") + i;
            found.push(rest[i..=end].to_string());
            rest = &rest[end + 1..];
        }
        found
    }

    /// The path of the file that is filled with `fill` (None: the one with no fill at all, the
    /// clip path of the second S), as its points.
    fn path(svg: &str, fill: Option<&str>) -> Vec<[f32; 2]> {
        let paths = tags(svg, "path");
        let found = paths
            .iter()
            .find(|p| attribute(p, "fill").as_deref() == fill)
            .unwrap_or_else(|| panic!("no path filled {fill:?}"));
        attribute(found, "d")
            .unwrap()
            .split(['M', 'L', 'Z'])
            .filter(|piece| !piece.trim().is_empty())
            .map(|piece| {
                let mut numbers = piece.split_whitespace().map(|n| n.parse::<f32>().unwrap());
                [numbers.next().unwrap(), numbers.next().unwrap()]
            })
            .collect()
    }

    /// The stops of the gradient `id` of the file: where, and the colour.
    fn stops(svg: &str, id: &str) -> Vec<(f32, [u8; 3])> {
        let from = svg.find(&format!("id=\"{id}\"")).unwrap();
        let to = svg[from..].find("</").unwrap() + from;
        tags(&svg[from..to], "stop")
            .iter()
            .map(|stop| {
                let hex = attribute(stop, "stop-color").unwrap();
                let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
                (
                    attribute(stop, "offset").unwrap().parse().unwrap(),
                    [byte(1), byte(3), byte(5)],
                )
            })
            .collect()
    }

    /// What a renderer gives at `t` on the stops of the file.
    fn colour_at(stops: &[(f32, [u8; 3])], t: f32) -> [f32; 3] {
        let t = t.clamp(0.0, 1.0);
        for pair in stops.windows(2) {
            let ((t0, c0), (t1, c1)) = (pair[0], pair[1]);
            if t <= t1 {
                let f = (t - t0) / (t1 - t0);
                return std::array::from_fn(|k| {
                    f32::from(c0[k]) + (f32::from(c1[k]) - f32::from(c0[k])) * f
                });
            }
        }
        stops.last().unwrap().1.map(f32::from)
    }

    fn near(a: [f32; 2], b: [f32; 2], within: f32) -> bool {
        (a[0] - b[0]).hypot(a[1] - b[1]) <= within
    }

    fn same_stops(file: &[(f32, [u8; 3])], ours: &[(f32, [u8; 3])]) {
        assert_eq!(file.len(), ours.len());
        for (a, b) in file.iter().zip(ours) {
            assert!(
                (a.0 - b.0).abs() < 1e-6 && a.1 == b.1,
                "{a:?} against {b:?}"
            );
        }
    }

    #[test]
    fn the_tile_the_mesh_and_the_colours_are_the_ones_of_the_file() {
        let svg = mark();
        assert!(svg.contains("viewBox=\"-24 -24 1048 1048\""));
        assert!(svg.contains("translate(-23.0 -23.0)"));

        // The tile: 93 points.
        let tile = path(&svg, Some("url(#sheen)"));
        assert_eq!(tile.len() * 2, TILE.len());
        for (p, q) in tile.iter().zip(TILE.chunks_exact(2)) {
            assert!(near(*p, [q[0], q[1]], 0.05), "{p:?} against {q:?}");
        }

        // The mesh: 113 triangles; the file draws each twice (a fill and a stroke), the same.
        let polygons = tags(&svg, "polygon");
        let wires: Vec<_> = polygons
            .iter()
            .filter(|p| attribute(p, "stroke").as_deref() == Some("#98E2FF"))
            .collect();
        let fills: Vec<_> = polygons
            .iter()
            .filter(|p| attribute(p, "fill").as_deref() == Some("url(#ogu)"))
            .collect();
        assert_eq!(wires.len() * 3, MESH_TRIANGLES.len());
        assert_eq!(
            fills
                .iter()
                .map(|p| attribute(p, "points"))
                .collect::<Vec<_>>(),
            wires
                .iter()
                .map(|p| attribute(p, "points"))
                .collect::<Vec<_>>()
        );
        for (polygon, indices) in wires.iter().zip(MESH_TRIANGLES.chunks_exact(3)) {
            let points = attribute(polygon, "points").unwrap();
            for (corner, index) in points.split_whitespace().zip(indices) {
                let (x, y) = corner.split_once(',').unwrap();
                let i = usize::from(*index);
                let vertex = [MESH_VERTICES[2 * i], MESH_VERTICES[2 * i + 1]];
                assert!(near([x.parse().unwrap(), y.parse().unwrap()], vertex, 0.05));
            }
        }

        // The gradients: stops, and where they start and end.
        same_stops(&stops(&svg, "sheen"), &SHEEN);
        same_stops(&stops(&svg, "ogu"), &WASH);
        same_stops(&stops(&svg, "ogl"), &FACE);
        same_stops(&stops(&svg, "rim"), &[(0.0, RIM), (1.0, RIM)]);
        let number = |id: &str, name: &str| -> f32 {
            let from = svg.find(&format!("id=\"{id}\"")).unwrap();
            let tag = &svg[svg[..from].rfind('<').unwrap()..from + svg[from..].find('>').unwrap()];
            attribute(tag, name).unwrap().parse().unwrap()
        };
        assert_eq!([number("ogl", "x1"), number("ogl", "y1")], FACE_FROM);
        assert_eq!([number("ogl", "x2"), number("ogl", "y2")], FACE_TO);
        assert_eq!([number("ogu", "x1"), number("ogu", "y1")], WASH_FROM);
        assert_eq!([number("ogu", "x2"), number("ogu", "y2")], WASH_TO);
        assert_eq!([number("sheen", "cx"), number("sheen", "cy")], SHEEN_CENTRE);
        assert_eq!(number("sheen", "r"), SHEEN_RADIUS);

        // The widths and the opacities.
        let mist = |tag: &str| attribute(tag, "stroke").as_deref() == Some("#98E2FF");
        let wire = &polygons.iter().find(|p| mist(p)).unwrap().clone();
        assert_eq!(
            attribute(wire, "stroke-width")
                .unwrap()
                .parse::<f32>()
                .unwrap(),
            WIRE_WIDTH
        );
        assert_eq!(
            attribute(wire, "stroke-opacity")
                .unwrap()
                .parse::<f32>()
                .unwrap(),
            WIRE_ALPHA
        );
        let outline = tags(&svg, "path")
            .into_iter()
            .find(|p| mist(p))
            .expect("the outline of the second S");
        assert_eq!(
            attribute(&outline, "stroke-width")
                .unwrap()
                .parse::<f32>()
                .unwrap(),
            OUTLINE_WIDTH
        );
        assert_eq!(
            attribute(&outline, "stroke-opacity")
                .unwrap()
                .parse::<f32>()
                .unwrap(),
            OUTLINE_ALPHA
        );
        let rim = tags(&svg, "path")
            .into_iter()
            .find(|p| attribute(p, "stroke").as_deref() == Some("url(#rim)"))
            .unwrap();
        assert_eq!(
            attribute(&rim, "stroke-width")
                .unwrap()
                .parse::<f32>()
                .unwrap(),
            RIM_WIDTH
        );
        // A fill of 20 % under triangles of 50 % that tile the second S: 60 % where one looks.
        let under = tags(&svg, "path")
            .into_iter()
            .find(|p| attribute(p, "fill").as_deref() == Some("url(#ogu)"))
            .unwrap();
        let (a, b) = (
            attribute(&under, "fill-opacity")
                .unwrap()
                .parse::<f32>()
                .unwrap(),
            attribute(fills[0], "fill-opacity")
                .unwrap()
                .parse::<f32>()
                .unwrap(),
        );
        assert!((1.0 - (1.0 - a) * (1.0 - b) - WASH_ALPHA).abs() < 1e-6);
    }

    fn distance_to_polygon(p: [f32; 2], polygon: &[[f32; 2]]) -> f32 {
        let mut best = f32::INFINITY;
        for i in 0..polygon.len() {
            let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t =
                (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            best = best.min((p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dy * t));
        }
        best
    }

    fn area(polygon: &[[f32; 2]]) -> f32 {
        (0..polygon.len())
            .map(|i| {
                let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f32>()
            .abs()
            / 2.0
    }

    #[test]
    fn the_s_and_the_second_s_are_the_ones_of_the_file() {
        let svg = mark();
        let face = path(&svg, Some("url(#ogl)"));
        let ghost = path(&svg, None);
        // The second S is the first moved by 46 in x and y, point for point.
        assert_eq!(face.len(), ghost.len());
        for (a, b) in face.iter().zip(&ghost) {
            assert!(
                near([a[0] + GHOST, a[1] + GHOST], *b, 0.05),
                "{a:?} against {b:?}"
            );
        }
        // The S of this module (a line with a width) is that outline: every point of the file is
        // on it and every point of it is on the file's, and they enclose the same area.
        let mine = s_outline(0.0);
        for p in &face {
            assert!(distance_to_polygon(*p, &mine) < 0.3, "{p:?} is off the S");
        }
        for p in &mine {
            assert!(
                distance_to_polygon(*p, &face) < 0.3,
                "{p:?} is off the file's S"
            );
        }
        let (ours, theirs) = (area(&mine), area(&face));
        assert!(
            (ours - theirs).abs() / theirs < 0.002,
            "{ours} against {theirs}"
        );
        // Moved: the outline of the second S is the file's second S.
        for p in &s_outline(GHOST) {
            assert!(
                distance_to_polygon(*p, &ghost) < 0.3,
                "{p:?} is off the second S"
            );
        }
        // The S is where the centreline says: the points of the file are at half the width.
        for p in &face {
            assert!((from_centreline(*p) - S_HALF).abs() < 0.3, "{p:?}");
        }
    }

    #[test]
    fn the_wires_are_the_edges_of_the_mesh_cut_to_the_second_s() {
        let length = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let all: f32 = mesh_edges()
            .iter()
            .map(|(a, b)| length(vertex(*a), vertex(*b)))
            .sum();
        assert_eq!(mesh_edges().len(), 176);
        let kept: f32 = WIRES.iter().map(|[a, b]| length(*a, *b)).sum();
        assert!(kept > 0.2 * all && kept < 0.8 * all, "{kept} of {all}");
        // Every wire is in the second S: its middle, and the points a tenth of a unit from its
        // ends (an end is on the outline, where the cut was made).
        let inside = |p: [f32; 2]| in_s([p[0] - GHOST, p[1] - GHOST]);
        for [a, b] in WIRES.iter() {
            let long = length(*a, *b);
            if long < 0.4 {
                continue;
            }
            let at = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            for t in [0.5, 0.1 / long, 1.0 - 0.1 / long] {
                assert!(
                    inside(at(t)),
                    "{:?} is out of the second S ({a:?} to {b:?})",
                    at(t)
                );
            }
        }
    }

    #[test]
    fn the_s_has_flat_ends_and_the_bends_are_half_rings() {
        // The two ends of the S: nothing a little past them, as much as half a width in the bar.
        assert!(in_s([655.0 - 0.1, 280.0]) && !in_s([655.0 + 0.1, 280.0]));
        assert!(in_s([345.0 + 0.1, 720.0]) && !in_s([345.0 - 0.1, 720.0]));
        assert!(in_s([500.0, 280.0 - 49.9]) && !in_s([500.0, 280.0 - 50.1]));
        // A bend is the half ring on its side only.
        assert!(in_s([400.0 - 110.0, 390.0]) && !in_s([400.0 + 110.0, 390.0 - 200.0]));
        assert!(in_s([600.0 + 110.0, 610.0]) && !in_s([600.0 - 110.0, 610.0 + 200.0]));
        // The joints are inside, with no hole between a bar and a bend.
        for joint in [
            [400.0, 280.0],
            [400.0, 500.0],
            [600.0, 500.0],
            [600.0, 720.0],
        ] {
            assert!(in_s(joint), "{joint:?}");
            assert!(in_s([joint[0], joint[1] + 30.0]) || in_s([joint[0], joint[1] - 30.0]));
        }
    }

    #[test]
    fn the_box_of_the_file_fits_the_square_that_is_given() {
        let frame = Frame::of(Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 100.0)));
        // The largest square at the middle of the rectangle.
        assert_eq!(frame.start, pos2(60.0, 20.0));
        assert!((frame.k - 100.0 / BOX).abs() < 1e-9);
        assert!((frame.view([BOX_START, BOX_START]) - frame.start).length() < 1e-4);
        let far = frame.view([BOX_START + BOX, BOX_START + BOX]);
        assert!((far - (frame.start + Vec2::splat(100.0))).length() < 1e-3);
        // The group is the box moved by 23 units.
        assert!((frame.group([0.0, 0.0]) - frame.view([-23.0, -23.0])).length() < 1e-4);
    }

    /// How many vertices the painter's shapes came to.
    fn vertices_of(primitives: &[egui::epaint::ClippedPrimitive]) -> usize {
        primitives
            .iter()
            .map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(mesh) => mesh.vertices.len(),
                egui::epaint::Primitive::Callback(_) => 0,
            })
            .sum()
    }

    /// The mark painted at `size` points, 4 points in from the corner of a picture that has a
    /// background of its own: the pixels that the painter's shapes come to.
    fn painted(size: f32, detailed: bool) -> (Canvas, usize) {
        let ctx = egui::Context::default();
        let screen = Vec2::splat(size + 8.0);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            ..Default::default()
        };
        let rect = Rect::from_min_size(pos2(4.0, 4.0), Vec2::splat(size));
        let out = ctx.run_ui(input, |ui| paint(ui.painter(), rect, detailed));
        let primitives = ctx.tessellate(out.shapes, 1.0);
        let vertices = vertices_of(&primitives);
        let [r, g, b] = BACKGROUND;
        let canvas = render(
            &primitives,
            &Textures::default(),
            screen,
            1.0,
            Color32::from_rgb(r, g, b),
            None,
        );
        (canvas, vertices)
    }

    fn pixel_at(canvas: &Canvas, point: Pos2) -> [u8; 3] {
        canvas.pixel(point.x as usize, point.y as usize)
    }

    fn assert_close(got: [u8; 3], want: [f32; 3], within: f32, what: &str) {
        for k in 0..3 {
            assert!(
                (f32::from(got[k]) - want[k]).abs() <= within,
                "{what}: {got:?} against {:?}",
                want.map(|c| c.round())
            );
        }
    }

    /// `top` over `under`, both channels of 0 to 255, `alpha` of the top one.
    fn over(top: [f32; 3], alpha: f32, under: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|k| top[k] * alpha + under[k] * (1.0 - alpha))
    }

    #[test]
    fn the_painted_mark_has_the_colours_the_file_gives_it_where_it_gives_them() {
        let svg = mark();
        let size = 256.0;
        let frame = Frame::of(Rect::from_min_size(pos2(4.0, 4.0), Vec2::splat(size)));
        let (canvas, _) = painted(size, true);

        // Outside the tile: the background, untouched.
        assert_eq!(pixel_at(&canvas, pos2(5.0, 5.0)), BACKGROUND);

        // The first S, in the middle of its bars and of a bend: the gradient `ogl` of the file.
        let face = stops(&svg, "ogl");
        for g in [
            [527.0, 280.0],
            [470.0, 720.0],
            [655.0, 500.0],
            [300.0, 390.0],
            [500.0, 500.0],
        ] {
            let want = colour_at(&face, along(FACE_FROM, FACE_TO, g));
            assert_close(
                pixel_at(&canvas, frame.group(g)),
                want,
                8.0,
                &format!("the S at {g:?}"),
            );
        }

        // The tile: the sheen of the file where nothing is on it, and the rim at its edge.
        let tile = path(&svg, Some("url(#sheen)"));
        let (low, high) = bounds(&tile);
        let sheen = stops(&svg, "sheen");
        let sheen_at = |p: [f32; 2]| {
            let u = (p[0] - (low[0] + SHEEN_CENTRE[0] * (high[0] - low[0])))
                / (SHEEN_RADIUS * (high[0] - low[0]));
            let v = (p[1] - (low[1] + SHEEN_CENTRE[1] * (high[1] - low[1])))
                / (SHEEN_RADIUS * (high[1] - low[1]));
            colour_at(&sheen, (u * u + v * v).sqrt())
        };
        for p in [
            [100.0, 100.0],
            [150.0, 800.0],
            [850.0, 150.0],
            [900.0, 900.0],
        ] {
            assert_close(
                pixel_at(&canvas, frame.view(p)),
                sheen_at(p),
                6.0,
                &format!("the tile at {p:?}"),
            );
        }
        // The bottom of the tile, on its outline (a point of the file: 500 is between two of them).
        let rim = pixel_at(&canvas, frame.view([500.0, 992.1]));
        assert_close(rim, RIM.map(f32::from), 16.0, "the rim");

        // The second S where the first is not on it and no wire crosses: the wash over the tile.
        let wash = stops(&svg, "ogu");
        let clear_of_wires = |g: [f32; 2]| {
            WIRES.iter().all(|[a, b]| {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let t = (((g[0] - a[0]) * dx + (g[1] - a[1]) * dy) / (dx * dx + dy * dy))
                    .clamp(0.0, 1.0);
                (g[0] - a[0] - dx * t).hypot(g[1] - a[1] - dy * t) > 14.0
            })
        };
        let behind = (780..=806)
            .step_by(2)
            .flat_map(|y| (380..=640).step_by(20).map(move |x| [x as f32, y as f32]))
            .find(|g| {
                from_centreline([g[0] - GHOST, g[1] - GHOST]) < 36.0
                    && from_centreline(*g) > 62.0
                    && clear_of_wires(*g)
            })
            .expect("a point of the second S that the first S and the wires leave alone");
        let under = sheen_at([behind[0] - 23.0, behind[1] - 23.0]);
        let want = over(
            colour_at(&wash, along(WASH_FROM, WASH_TO, behind)),
            WASH_ALPHA,
            under,
        );
        assert_close(
            pixel_at(&canvas, frame.group(behind)),
            want,
            12.0,
            &format!("the wash at {behind:?}"),
        );
    }

    #[test]
    fn nothing_is_painted_past_the_flat_ends_of_the_second_s() {
        // The file clips the mesh to the second S, whose bars end flat: a wire that ran on past
        // the end (a round cut) was seen in the first picture of the window. Past the right end
        // of its top bar, and past the left end of its bottom bar, the tile is as it was.
        let svg = mark();
        let size = 256.0;
        let frame = Frame::of(Rect::from_min_size(pos2(4.0, 4.0), Vec2::splat(size)));
        let (canvas, _) = painted(size, true);
        let tile = path(&svg, Some("url(#sheen)"));
        let (low, high) = bounds(&tile);
        let sheen = stops(&svg, "sheen");
        // Every point of a grid past the ends, outside the outline's own width and outside the
        // first S (whose bottom bar covers the left end down to y = 770).
        let past_the_top_bar = (709..=745)
            .step_by(4)
            .flat_map(|x| (278..=374).step_by(4).map(move |y| [x as f32, y as f32]));
        let past_the_bottom_bar = (347..=383)
            .step_by(4)
            .flat_map(|x| (776..=814).step_by(4).map(move |y| [x as f32, y as f32]));
        let mut checked = 0;
        for beyond in past_the_top_bar.chain(past_the_bottom_bar) {
            let view = [beyond[0] - 23.0, beyond[1] - 23.0];
            let u = (view[0] - (low[0] + SHEEN_CENTRE[0] * (high[0] - low[0])))
                / (SHEEN_RADIUS * (high[0] - low[0]));
            let v = (view[1] - (low[1] + SHEEN_CENTRE[1] * (high[1] - low[1])))
                / (SHEEN_RADIUS * (high[1] - low[1]));
            let want = colour_at(&sheen, (u * u + v * v).sqrt());
            assert_close(
                pixel_at(&canvas, frame.group(beyond)),
                want,
                10.0,
                &format!("past the end of the second S at {beyond:?}"),
            );
            checked += 1;
        }
        assert!(checked > 100, "{checked} points");
    }

    /// Writes the mark painted at a few sizes, for the check against `rsvg-convert` that is made
    /// by hand (`scripts` has nothing to keep: no picture is committed).
    #[test]
    #[ignore = "writes pictures; run with SOLIDIFY_PREVIEW_DIR set"]
    fn render_logo() {
        let Some(dir) = std::env::var_os("SOLIDIFY_PREVIEW_DIR").map(std::path::PathBuf::from)
        else {
            return;
        };
        std::fs::create_dir_all(&dir).unwrap();
        for (size, detailed) in [
            (256.0, true),
            (100.0, true),
            (64.0, true),
            (36.0, false),
            (30.0, false),
            (100.0, false),
        ] {
            let (canvas, _) = painted(size, detailed);
            let name = format!(
                "logo-{}{}.ppm",
                size as u32,
                if detailed { "" } else { "-plain" }
            );
            canvas.save_ppm(&dir.join(name)).unwrap();
        }
    }

    #[test]
    fn the_mesh_is_drawn_when_detailed_and_not_otherwise() {
        let size = 256.0;
        let frame = Frame::of(Rect::from_min_size(pos2(4.0, 4.0), Vec2::splat(size)));
        let (detailed, many) = painted(size, true);
        let (plain, few) = painted(size, false);
        assert!(many > few, "{many} vertices against {few}");
        // The middle of the longest wire is lit with the Mist in the detailed mark and not in the
        // plain one.
        let longest = WIRES
            .iter()
            .max_by(|p, q| {
                let l = |w: &[[f32; 2]; 2]| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]);
                l(p).total_cmp(&l(q))
            })
            .unwrap();
        let middle = [
            (longest[0][0] + longest[1][0]) / 2.0,
            (longest[0][1] + longest[1][1]) / 2.0,
        ];
        let on_it = pixel_at(&detailed, frame.group(middle));
        let beside = pixel_at(&plain, frame.group(middle));
        assert!(on_it[0] > beside[0] + 25, "{on_it:?} against {beside:?}");
        // Everything else is shared: the two marks have the same first S.
        let at = frame.group([527.0, 280.0]);
        assert_eq!(pixel_at(&detailed, at), pixel_at(&plain, at));
    }

    #[test]
    fn nothing_is_drawn_for_a_rectangle_with_no_size() {
        for rect in [
            Rect::from_min_size(pos2(5.0, 5.0), Vec2::ZERO),
            Rect::NOTHING,
        ] {
            let ctx = egui::Context::default();
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(50.0))),
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| paint(ui.painter(), rect, true));
            assert_eq!(vertices_of(&ctx.tessellate(out.shapes, 1.0)), 0);
        }
    }
}
