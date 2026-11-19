// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The logo and the small icons of the window, drawn with the painter.
//!
//! Nothing is loaded and no icon font is needed: every shape is a few lines or
//! polygons scaled to the rectangle it is given, so the icons are as sharp as the
//! text at any scale. The logo is the mark of `brand/solidify-mark.svg`, in `logo.rs`.

use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2, vec2};

use crate::theme::mark_on;

/// A small icon, drawn inside a square.
#[derive(Clone, Copy)]
pub enum Icon {
    /// Four corners: frame the whole model.
    Fit,
    /// A tick in a filled circle: all is well. The mark is white or Ink, whichever contrasts more
    /// with the colour of the disc.
    Check,
    /// An exclamation mark in a filled triangle: something to know (the mark as above).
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
            let tick = Stroke::new((size * 0.12).max(1.2), mark_on(color));
            polyline(vec![at(0.28, 0.52), at(0.44, 0.67), at(0.73, 0.35)], tick);
        }
        Icon::Warning => {
            let corners = vec![at(0.5, 0.08), at(0.96, 0.88), at(0.04, 0.88)];
            painter.add(Shape::convex_polygon(
                corners,
                color,
                Stroke::new(size * 0.1, color),
            ));
            let mark_colour = mark_on(color);
            let mark = Stroke::new((size * 0.11).max(1.2), mark_colour);
            polyline(vec![at(0.5, 0.38), at(0.5, 0.60)], mark);
            painter.circle_filled(at(0.5, 0.74), (size * 0.065).max(0.8), mark_colour);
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

/// Draws the logo in `rect` (a square): the mark of the brand, painted by [`crate::logo`]. With
/// `detailed` (from about 64 points up) the mesh behind the S is drawn too; without it the
/// second S is a plain wash, the drawing that stays readable when small.
pub fn logo(painter: &Painter, rect: Rect, detailed: bool) {
    crate::logo::paint(painter, rect, detailed);
}
