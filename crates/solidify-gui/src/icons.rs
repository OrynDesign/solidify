// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The logo and the small icons of the window, drawn with the painter.
//!
//! Nothing is loaded and no icon font is needed: every shape is a few lines or
//! polygons scaled to the rectangle it is given, so the icons are as sharp as the
//! text at any scale. The logo uses the numbers and colours of `doc/logo/solidify-logo.svg`.

use eframe::egui::{Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2, vec2};

/// A small icon, drawn inside a square.
#[derive(Clone, Copy)]
pub enum Icon {
    /// Four corners: frame the whole model.
    Fit,
    /// A tick in a filled circle: all is well.
    Check,
    /// An exclamation mark in a filled triangle: something to know.
    Warning,
    /// A question mark in a circle: help.
    Help,
    /// A cross: dismiss.
    Close,
    /// An arrow pointing right: from one format to the other.
    Arrow,
    /// A check mark on its own: this is the current choice of a menu.
    Tick,
    /// A chevron pointing right: this entry of a menu opens a submenu.
    ChevronRight,
}

/// Draws `icon` in `rect` (a square, normally 14 to 20 points wide) in `color`.
pub fn draw(painter: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let size = rect.width().min(rect.height());
    let rect = Rect::from_center_size(rect.center(), Vec2::splat(size));
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * size;
    let line = Stroke::new((size * 0.11).max(1.0), color);
    let polyline = |points: Vec<Pos2>, stroke: Stroke| {
        painter.add(Shape::line(points, stroke));
    };
    match icon {
        Icon::Fit => {
            for (sx, sy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                // One corner bracket, mirrored into the four corners.
                let mirror =
                    |x: f32, y: f32| at(sx + (1.0 - 2.0 * sx) * x, sy + (1.0 - 2.0 * sy) * y);
                polyline(
                    vec![mirror(0.12, 0.36), mirror(0.12, 0.12), mirror(0.36, 0.12)],
                    line,
                );
            }
        }
        Icon::Check => {
            painter.circle_filled(rect.center(), size * 0.5, color);
            let tick = Stroke::new((size * 0.12).max(1.2), Color32::WHITE);
            polyline(vec![at(0.28, 0.52), at(0.44, 0.67), at(0.73, 0.35)], tick);
        }
        Icon::Warning => {
            let corners = vec![at(0.5, 0.08), at(0.96, 0.88), at(0.04, 0.88)];
            painter.add(Shape::convex_polygon(
                corners,
                color,
                Stroke::new(size * 0.1, color),
            ));
            let mark = Stroke::new((size * 0.11).max(1.2), Color32::WHITE);
            polyline(vec![at(0.5, 0.38), at(0.5, 0.60)], mark);
            painter.circle_filled(at(0.5, 0.74), (size * 0.065).max(0.8), Color32::WHITE);
        }
        Icon::Help => {
            painter.circle_stroke(rect.center(), size * 0.46, line);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "?",
                FontId::proportional(size * 0.68),
                color,
            );
        }
        Icon::Close => {
            polyline(vec![at(0.2, 0.2), at(0.8, 0.8)], line);
            polyline(vec![at(0.8, 0.2), at(0.2, 0.8)], line);
        }
        Icon::Tick => {
            let tick = Stroke::new((size * 0.14).max(1.2), color);
            polyline(vec![at(0.16, 0.54), at(0.40, 0.76), at(0.84, 0.24)], tick);
        }
        Icon::ChevronRight => {
            let chevron = Stroke::new((size * 0.14).max(1.2), color);
            polyline(vec![at(0.34, 0.14), at(0.70, 0.5), at(0.34, 0.86)], chevron);
        }
        Icon::Arrow => {
            polyline(vec![at(0.1, 0.5), at(0.9, 0.5)], line);
            polyline(vec![at(0.58, 0.2), at(0.9, 0.5), at(0.58, 0.8)], line);
        }
    }
}

// ---------------------------------------------------------------------------
// The logo
// ---------------------------------------------------------------------------

// The three faces of the cube, in the 256 x 256 box of the SVG: each is the face
// inset by 3 with rounded corners (four points per corner).
const TOP: [[f32; 2]; 20] = [
    [121.94, 30.96],
    [124.97, 29.65],
    [128.0, 29.21],
    [131.03, 29.65],
    [134.06, 30.96],
    [206.01, 72.5],
    [208.28, 74.25],
    [209.04, 76.0],
    [208.28, 77.75],
    [206.01, 79.5],
    [134.06, 121.04],
    [131.03, 122.35],
    [128.0, 122.79],
    [124.97, 122.35],
    [121.94, 121.04],
    [49.99, 79.5],
    [47.72, 77.75],
    [46.96, 76.0],
    [47.72, 74.25],
    [49.99, 72.5],
];
const RIGHT: [[f32; 2]; 20] = [
    [209.01, 84.7],
    [211.66, 83.6],
    [213.55, 83.82],
    [214.69, 85.35],
    [215.07, 88.2],
    [215.07, 171.27],
    [214.69, 174.55],
    [213.55, 177.39],
    [211.66, 179.8],
    [209.01, 181.77],
    [137.06, 223.3],
    [134.41, 224.4],
    [132.52, 224.18],
    [131.38, 222.65],
    [131.0, 219.8],
    [131.0, 136.73],
    [131.38, 133.45],
    [132.52, 130.61],
    [134.41, 128.2],
    [137.06, 126.23],
];
const LEFT: [[f32; 2]; 20] = [
    [40.93, 88.2],
    [41.31, 85.35],
    [42.45, 83.82],
    [44.34, 83.6],
    [46.99, 84.7],
    [118.94, 126.23],
    [121.59, 128.2],
    [123.48, 130.61],
    [124.62, 133.45],
    [125.0, 136.73],
    [125.0, 219.8],
    [124.62, 222.65],
    [123.48, 224.18],
    [121.59, 224.4],
    [118.94, 223.3],
    [46.99, 181.77],
    [44.34, 179.8],
    [42.45, 177.39],
    [41.31, 174.55],
    [40.93, 171.27],
];
/// The corners of the mesh face (top-left, top-right, bottom-right, bottom-left).
const MESH: [[f32; 2]; 4] = [
    [40.93, 81.2],
    [125.0, 129.73],
    [125.0, 226.8],
    [40.93, 178.27],
];

/// Opaque colour from a hex number.
const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

// The Charcoal blue colourway: a charcoal tile, a white and silver cube, a mesh in
// the blue of the window's accent.
const TILE_COLORS: (Color32, Color32) = (rgb(0x3B3D43), rgb(0x1A1B1E));
const TOP_COLORS: (Color32, Color32) = (rgb(0xFFFFFF), rgb(0xD8DBE0));
const RIGHT_COLORS: (Color32, Color32) = (rgb(0xB5B9C1), rgb(0x787D88));
/// The blue of the mesh: its wires (the middle of their gradient), the vertices
/// (the brand blue itself) and the panel behind them.
const MESH_WIRE: Color32 = rgb(0x7397F7);
const MESH_NODE: Color32 = rgb(0x3D6CF0);
const MESH_PANEL: Color32 = Color32::from_rgba_unmultiplied_const(0x5C, 0x86, 0xFF, 52);
/// The left face of the simple drawing, without the mesh.
const PLAIN_LEFT_COLORS: (Color32, Color32) = (rgb(0xA9C3FF), rgb(0x3D6CF0));

/// The points of a rounded rectangle (the tile), going round clockwise.
fn rounded_rect(rect: Rect, radius: f32) -> Vec<Pos2> {
    const STEPS: usize = 6;
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let corners = [
        (rect.right() - r, rect.top() + r, -90.0_f32),
        (rect.right() - r, rect.bottom() - r, 0.0),
        (rect.left() + r, rect.bottom() - r, 90.0),
        (rect.left() + r, rect.top() + r, 180.0),
    ];
    let mut points = Vec::with_capacity(4 * (STEPS + 1));
    for (cx, cy, start) in corners {
        for i in 0..=STEPS {
            let angle = (start + 90.0 * i as f32 / STEPS as f32).to_radians();
            points.push(Pos2::new(cx + r * angle.cos(), cy + r * angle.sin()));
        }
    }
    points
}

/// Fills the convex polygon `points` with a gradient from `from` to `to`. `toward`
/// is the direction of the gradient in the polygon's own box: (1, 1) goes from
/// corner to corner, (0, 1) from top to bottom.
fn fill_gradient(painter: &Painter, points: &[Pos2], (from, to): (Color32, Color32), toward: Vec2) {
    let bounds = Rect::from_points(points);
    let norm = toward.length_sq();
    let mut mesh = Mesh::default();
    for p in points {
        let u = (p.x - bounds.min.x) / bounds.width().max(1e-3);
        let v = (p.y - bounds.min.y) / bounds.height().max(1e-3);
        let t = ((u * toward.x + v * toward.y) / norm).clamp(0.0, 1.0);
        mesh.colored_vertex(*p, from.lerp_to_gamma(to, t));
    }
    for i in 1..points.len() as u32 - 1 {
        mesh.add_triangle(0, i, i + 1);
    }
    // The flat polygon underneath has soft edges; the gradient covers it.
    painter.add(Shape::convex_polygon(
        points.to_vec(),
        from.lerp_to_gamma(to, 0.5),
        Stroke::NONE,
    ));
    painter.add(Shape::mesh(mesh));
}

/// Draws the logo in `rect` (a square): a charcoal rounded tile with a cube on it
/// whose top and right faces are clean surfaces and whose left face is a triangle
/// mesh. `detailed` draws the mesh and its vertices (from about 80 points up);
/// without it the left face is a plain blue panel with one light diagonal, the
/// drawing that stays readable when small.
pub fn logo(painter: &Painter, rect: Rect, detailed: bool) {
    let size = rect.width().min(rect.height());
    let k = size / 256.0;
    let origin = Rect::from_center_size(rect.center(), Vec2::splat(size)).min;

    // The tile: gradient, a light edge and a soft sheen over its upper half.
    let tile = Rect::from_min_size(origin + vec2(8.0, 8.0) * k, Vec2::splat(240.0 * k));
    let outline = rounded_rect(tile, 56.0 * k);
    fill_gradient(painter, &outline, TILE_COLORS, vec2(0.4, 1.0));
    let sheen = (Color32::from_white_alpha(30), Color32::TRANSPARENT);
    fill_gradient(painter, &outline, sheen, vec2(0.0, 0.5));
    painter.add(Shape::closed_line(
        outline,
        Stroke::new((2.0 * k).max(1.0), Color32::from_white_alpha(30)),
    ));

    // The cube, a little smaller when the mesh is drawn.
    let (scale, lift) = if detailed { (0.72, 2.0) } else { (0.86, 2.0) };
    let ks = k * scale;
    let map = |p: [f32; 2]| {
        origin
            + vec2(
                (128.0 + (p[0] - 128.0) * scale) * k,
                (128.0 + (p[1] - 128.0) * scale + lift) * k,
            )
    };
    let face = |points: &[[f32; 2]], colors: (Color32, Color32), toward: Vec2| {
        let mapped: Vec<Pos2> = points.iter().map(|p| map(*p)).collect();
        fill_gradient(painter, &mapped, colors, toward);
    };
    face(&TOP, TOP_COLORS, vec2(1.0, 1.0));
    face(&RIGHT, RIGHT_COLORS, vec2(0.3, 1.0));

    let [a, b, _, d] = MESH.map(map);
    if !detailed {
        face(&LEFT, PLAIN_LEFT_COLORS, vec2(1.0, 1.0));
        // One light diagonal, kept inside the face.
        let from = a + (b - a) * 0.08 + (d - a) * 0.08;
        let to = a + (b - a) * 0.92 + (d - a) * 0.92;
        painter.line_segment(
            [from, to],
            Stroke::new((9.0 * ks).max(1.0), Color32::from_white_alpha(150)),
        );
        return;
    }

    // The mesh face: a glass panel, a 2 x 2 grid of quads split in triangles.
    painter.add(Shape::convex_polygon(
        LEFT.iter().map(|p| map(*p)).collect(),
        MESH_PANEL,
        Stroke::NONE,
    ));
    let node = |u: f32, v: f32| a + (b - a) * u + (d - a) * v;
    let wire = Stroke::new((4.4 * ks).max(1.0), MESH_WIRE);
    let segment = |p: Pos2, q: Pos2| {
        painter.line_segment([p, q], wire);
    };
    // Outline, cross and the three diagonals of the grid.
    let frame = [
        node(0.0, 0.0),
        node(1.0, 0.0),
        node(1.0, 1.0),
        node(0.0, 1.0),
    ];
    painter.add(Shape::closed_line(frame.to_vec(), wire));
    segment(node(0.0, 0.5), node(1.0, 0.5));
    segment(node(0.5, 0.0), node(0.5, 1.0));
    segment(node(0.0, 0.0), node(1.0, 1.0));
    segment(node(0.5, 0.0), node(1.0, 0.5));
    segment(node(0.0, 0.5), node(0.5, 1.0));
    for j in 0..3 {
        for i in 0..3 {
            let center = node(i as f32 * 0.5, j as f32 * 0.5);
            painter.circle_filled(center, 5.8 * ks, MESH_NODE);
            painter.circle_filled(center, 2.3 * ks, Color32::WHITE);
        }
    }
}
