// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The list of faces in the inspector (see `inspect.rs`): what every face became, with its
//! numbers, grouped by kind, and first of all the triangles that no face took.
//!
//! A group has a header (the kind, how many faces, how many triangles) that opens and closes
//! it; the group of the triangles that were not recognised starts open, the others closed.
//! A row is a face with its main number (the radius of a cylinder, the area of a flat
//! face...) and the largest distance of its vertices from the result; clicking it selects the
//! face, which shows all its numbers under the row and, in the 3D view, brightens the face
//! and dims the rest (a second click clears it). The rows are the first few by area (while
//! the shapes are shown) or the worst by deviation (while the deviation is shown): a model
//! with thousands of faces shows the ones that matter, and says how many there are.
//!
//! Lengths use only the symbols that every font of the window has (`R`, `L`, `°`, `²`).

use eframe::egui::{
    self, Align, Color32, CursorIcon, Id, Layout, Rect, Sense, Shape, Stroke, UiBuilder, pos2, vec2,
};
use solidify_core::inspect::{Face, Geometry, Owner};
use solidify_core::{FaceKind, LengthUnit};

use crate::app::App;
use crate::i18n::{Lang, Msg};
use crate::icons::Icon;
use crate::inspect::{Group, Ready, Status, ViewMode, kind_colour};
use crate::inspect_panel::{kind_name, length_text};
use crate::theme::{CONTROL_RADIUS, TEXT_BODY, TEXT_SMALL, semibold};
use crate::widgets;

/// Height of a row of the list.
const ROW_HEIGHT: f32 = 26.0;
/// Height of the header of a group.
const HEADER_HEIGHT: f32 = 28.0;

/// `value` with `digits` significant digits and no trailing zeros: `5`, `4.9987`,
/// `0.00012346`, `1.2346e-5` for a very small one.
pub fn significant(value: f64, digits: usize) -> String {
    if !value.is_finite() {
        return "?".into();
    }
    if value == 0.0 {
        return "0".into();
    }
    let magnitude = value.abs().log10().floor() as i32;
    if magnitude < -4 {
        return format!("{value:.prec$e}", prec = digits - 1);
    }
    let decimals = (digits as i32 - 1 - magnitude).max(0) as usize;
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

/// A component of a direction, with three decimals and never `-0.000`.
fn component(x: f64) -> String {
    let text = format!("{x:.3}");
    if text == "-0.000" {
        "0.000".into()
    } else {
        text
    }
}

/// A direction as `x, y, z`.
fn direction([x, y, z]: [f64; 3]) -> String {
    format!("{}, {}, {}", component(x), component(y), component(z))
}

/// The main number of a face, for the row: what tells it from the others of its kind.
pub fn main_text(lang: Lang, face: &Face, unit: LengthUnit) -> String {
    let u = unit.symbol();
    let n = |x: f64| significant(x, 5);
    match &face.geometry {
        Geometry::Plane { .. } => format!("{} {u}²", n(face.area)),
        Geometry::Cylinder { radius, .. } | Geometry::Sphere { radius, .. } => {
            format!("R {} {u}", n(*radius))
        }
        Geometry::Cone { half_angle, .. } => format!("{}°", n(*half_angle)),
        Geometry::Torus { major, minor, .. } => format!("R {} / r {} {u}", n(*major), n(*minor)),
        Geometry::FreeForm { length, .. } => format!("L {} {u}", n(*length)),
        Geometry::Leftover => format!("{}: {}", lang.t(Msg::RowTriangles), face.triangles),
    }
}

/// All the numbers of a face as rows of label and value, for the selected one.
pub fn detail_rows(lang: Lang, face: &Face, unit: LengthUnit) -> Vec<(&'static str, String)> {
    let u = unit.symbol();
    let n = |x: f64| significant(x, 6);
    let length = |x: f64| format!("{} {u}", n(x));
    let yes_no = |value: bool| lang.t(if value { Msg::Yes } else { Msg::No }).to_string();
    let mut rows: Vec<(&'static str, String)> = Vec::new();
    let mut add = |label: Msg, value: String| rows.push((lang.t(label), value));
    match &face.geometry {
        Geometry::Plane { normal, .. } => add(Msg::RowNormal, direction(*normal)),
        Geometry::Cylinder {
            axis,
            radius,
            length: along,
            concave,
            ..
        } => {
            add(Msg::RowRadius, length(*radius));
            add(Msg::RowLength, length(*along));
            add(Msg::RowAxis, direction(*axis));
            add(Msg::RowConcave, yes_no(*concave));
        }
        Geometry::Cone {
            axis,
            half_angle,
            length: along,
            concave,
            ..
        } => {
            add(Msg::RowHalfAngle, format!("{}°", n(*half_angle)));
            add(Msg::RowLength, length(*along));
            add(Msg::RowAxis, direction(*axis));
            add(Msg::RowConcave, yes_no(*concave));
        }
        Geometry::Torus {
            axis,
            major,
            minor,
            concave,
            ..
        } => {
            add(Msg::RowRingRadius, length(*major));
            add(Msg::RowTubeRadius, length(*minor));
            add(Msg::RowAxis, direction(*axis));
            add(Msg::RowConcave, yes_no(*concave));
        }
        Geometry::Sphere {
            radius, concave, ..
        } => {
            add(Msg::RowRadius, length(*radius));
            add(Msg::RowConcave, yes_no(*concave));
        }
        Geometry::FreeForm {
            axis,
            length: along,
            concave,
            ..
        } => {
            add(Msg::RowLength, length(*along));
            add(Msg::RowAxis, direction(*axis));
            add(Msg::RowConcave, yes_no(*concave));
        }
        Geometry::Leftover => {}
    }
    add(Msg::RowSurfaceArea, format!("{} {u}²", n(face.area)));
    add(Msg::RowTriangles, face.triangles.to_string());
    add(Msg::RowMaxDeviation, length_text(face.max_deviation, unit));
    add(
        Msg::RowMeanDeviation,
        length_text(face.mean_deviation, unit),
    );
    rows
}

impl App {
    /// The list of faces, in the scrolling part of the inspector, while a map is shown and
    /// its analysis is there.
    pub(crate) fn faces_section(&mut self, ui: &mut egui::Ui) {
        let exportable = self.blockers.is_empty();
        let lang = self.lang;
        let by_deviation = self.inspection.mode() == ViewMode::Deviation;
        let selected = self.inspection.selected();
        let unit = self.unit;
        let mut clicked = None;
        let (mut header, mut first_row) = (None, None);
        {
            let Status::Ready(ready) = self.inspection.status(exportable) else {
                return;
            };
            let p = widgets::palette(ui);
            ui.add_space(14.0);
            widgets::section_label(ui, lang.t(Msg::FacesTitle));
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(lang.t(if by_deviation {
                    Msg::SortedWorstFirst
                } else {
                    Msg::SortedLargestFirst
                }))
                .size(TEXT_SMALL)
                .color(p.text_faint),
            );
            ui.add_space(4.0);
            if !ready.groups.iter().any(|g| g.kind == FaceKind::Leftover) {
                widgets::status_row(ui, Icon::Check, p.ok, lang.t(Msg::AllRecognised), p.text);
            }
            for group in &ready.groups {
                let drawn = group_ui(ui, lang, ready, group, by_deviation, selected, unit);
                clicked = drawn.clicked.or(clicked);
                header = header.or(drawn.header);
                first_row = first_row.or(drawn.first_row);
            }
        }
        if let Some(rect) = header {
            self.probe("faces_header", rect);
        }
        if let Some(rect) = first_row {
            self.probe("faces_row", rect);
        }
        if let Some(owner) = clicked {
            self.inspection.toggle(owner);
        }
    }
}

/// The note under a list that shows only `shown` of its `entries` rows.
fn cap_note(lang: Lang, shown: usize, entries: usize) -> Option<String> {
    (entries > shown).then(|| lang.tf(Msg::ListCapped, &[&shown, &entries]))
}

/// What drawing a group tells the list: the row that was clicked, and where the header and
/// the first row are (the tests click on them).
#[derive(Default)]
struct Drawn {
    clicked: Option<Owner>,
    header: Option<Rect>,
    first_row: Option<Rect>,
}

/// One group: its header and, when open, its rows.
fn group_ui(
    ui: &mut egui::Ui,
    lang: Lang,
    ready: &Ready,
    group: &Group,
    by_deviation: bool,
    selected: Option<Owner>,
    unit: LengthUnit,
) -> Drawn {
    let p = widgets::palette(ui);
    let mut drawn = Drawn::default();
    let id = Id::new(("faces_open", group.kind.key()));
    let open = ui
        .data(|d| d.get_temp::<bool>(id))
        .unwrap_or(group.kind == FaceKind::Leftover);

    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEADER_HEIGHT), Sense::click());
    drawn.header = Some(rect);
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
    let painter = ui.painter().clone();
    if hover > 0.0 {
        painter.rect_filled(rect, CONTROL_RADIUS, p.field_hover.gamma_multiply(hover));
    }
    chevron(
        &painter,
        pos2(rect.left() + 10.0, rect.center().y),
        open,
        p.text_soft,
    );
    let swatch =
        Rect::from_center_size(pos2(rect.left() + 30.0, rect.center().y), vec2(12.0, 12.0));
    let [r, g, b] = kind_colour(group.kind);
    painter.rect_filled(swatch, 3.0, Color32::from_rgb(r, g, b));
    let counts = if group.kind == FaceKind::Leftover {
        group.triangles.to_string()
    } else {
        group.faces.to_string()
    };
    let font = semibold(TEXT_BODY - 0.5);
    let counts_galley = painter.layout_no_wrap(counts, font.clone(), p.text);
    painter.galley(
        pos2(
            rect.right() - 6.0 - counts_galley.size().x,
            rect.center().y - counts_galley.size().y / 2.0,
        ),
        counts_galley.clone(),
        p.text,
    );
    let room = rect.width() - 44.0 - counts_galley.size().x - 14.0;
    let name = widgets::truncated(&painter, kind_name(lang, group.kind), font, p.text, room);
    painter.galley(
        pos2(rect.left() + 44.0, rect.center().y - name.size().y / 2.0),
        name,
        p.text,
    );
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let response = if group.kind == FaceKind::Leftover {
        response.on_hover_text(lang.t(Msg::LeftoverHint))
    } else {
        response
    };
    let open = if response.clicked() {
        ui.data_mut(|d| d.insert_temp(id, !open));
        !open
    } else {
        open
    };
    if !open {
        return drawn;
    }

    let rows = if by_deviation {
        &group.by_deviation
    } else {
        &group.by_area
    };
    for &owner in rows {
        let face = ready.analysis.get(owner);
        let chosen = selected == Some(owner);
        let (rect, clicked) = row_ui(ui, lang, face, chosen, unit);
        drawn.first_row.get_or_insert(rect);
        if clicked {
            drawn.clicked = Some(owner);
        }
        if chosen {
            details(ui, lang, face, unit);
        }
    }
    if let Some(text) = cap_note(lang, rows.len(), group.entries) {
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(text)
                .size(TEXT_SMALL)
                .color(p.text_faint),
        );
    }
    ui.add_space(4.0);
    drawn
}

/// A small triangle that points right when closed and down when open.
fn chevron(painter: &egui::Painter, centre: egui::Pos2, open: bool, colour: Color32) {
    let points = if open {
        vec![
            centre + vec2(-4.5, -2.5),
            centre + vec2(4.5, -2.5),
            centre + vec2(0.0, 3.0),
        ]
    } else {
        vec![
            centre + vec2(-2.5, -4.5),
            centre + vec2(-2.5, 4.5),
            centre + vec2(3.0, 0.0),
        ]
    };
    painter.add(Shape::convex_polygon(points, colour, Stroke::NONE));
}

/// One face: its main number on the left and its largest deviation on the right. Returns
/// where it is and whether it was clicked.
fn row_ui(
    ui: &mut egui::Ui,
    lang: Lang,
    face: &Face,
    chosen: bool,
    unit: LengthUnit,
) -> (Rect, bool) {
    let p = widgets::palette(ui);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    if ui.is_rect_visible(rect) {
        let hover =
            ui.ctx()
                .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
        let painter = ui.painter().clone();
        if chosen {
            painter.rect_filled(rect, CONTROL_RADIUS, p.accent_soft);
            painter.rect_stroke(
                rect,
                CONTROL_RADIUS,
                Stroke::new(1.0, p.accent),
                egui::StrokeKind::Inside,
            );
        } else if hover > 0.0 {
            painter.rect_filled(rect, CONTROL_RADIUS, p.field_hover.gamma_multiply(hover));
        }
        let font = egui::FontId::proportional(TEXT_BODY - 0.5);
        let deviation = painter.layout_no_wrap(
            length_text(face.max_deviation, unit),
            egui::FontId::proportional(TEXT_SMALL + 0.5),
            p.text_soft,
        );
        painter.galley(
            pos2(
                rect.right() - 8.0 - deviation.size().x,
                rect.center().y - deviation.size().y / 2.0,
            ),
            deviation.clone(),
            p.text_soft,
        );
        let room = rect.width() - 16.0 - deviation.size().x - 10.0;
        let text = widgets::truncated(&painter, &main_text(lang, face, unit), font, p.text, room);
        painter.galley(
            pos2(rect.left() + 10.0, rect.center().y - text.size().y / 2.0),
            text,
            p.text,
        );
    }
    let clicked = response.on_hover_cursor(CursorIcon::PointingHand).clicked();
    (rect, clicked)
}

/// All the numbers of the selected face, indented under its row.
fn details(ui: &mut egui::Ui, lang: Lang, face: &Face, unit: LengthUnit) {
    let rows = detail_rows(lang, face, unit);
    let indent = 10.0;
    let rect = ui.available_rect_before_wrap();
    let inner = Rect::from_min_max(
        pos2(rect.left() + indent, rect.top()),
        pos2(rect.right() - 4.0, rect.bottom()),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_space(2.0);
            for (label, value) in &rows {
                widgets::value_row(ui, label, value);
            }
            ui.add_space(4.0);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face_of(kind_of: impl Fn(&Face) -> bool, ready: &Ready) -> Face {
        ready
            .analysis
            .faces()
            .iter()
            .find(|f| kind_of(f))
            .cloned()
            .expect("such a face")
    }

    #[test]
    fn numbers_are_shown_with_the_digits_that_mean_something() {
        assert_eq!(significant(5.0, 5), "5");
        assert_eq!(significant(4.99873, 5), "4.9987");
        assert_eq!(significant(12.3456789, 5), "12.346");
        assert_eq!(significant(123456.0, 5), "123456");
        assert_eq!(significant(0.000123456, 5), "0.00012346");
        assert_eq!(significant(1.23456e-6, 5), "1.2346e-6");
        assert_eq!(significant(-2.5, 5), "-2.5");
        assert_eq!(significant(0.0, 5), "0");
        assert_eq!(significant(f64::NAN, 5), "?");
        assert_eq!(component(-0.0001), "0.000");
        assert_eq!(component(-1.0), "-1.000");
        assert_eq!(direction([0.0, 0.0, -1.0]), "0.000, 0.000, -1.000");
    }

    #[test]
    fn a_row_says_what_the_face_is_in_one_number() {
        let pin = crate::inspect::samples::chamfered_pin("list_rows");
        let ready = crate::inspect::computed_ready(&pin, solidify_core::FaceMode::Aligned);
        let cylinder = face_of(|f| f.kind == FaceKind::Cylinder, &ready);
        let cone = face_of(|f| f.kind == FaceKind::Cone, &ready);
        let plane = face_of(|f| f.kind == FaceKind::Plane, &ready);
        let mm = LengthUnit::Millimetre;
        assert_eq!(main_text(Lang::English, &cylinder, mm), "R 5 mm");
        assert_eq!(main_text(Lang::English, &cone, mm), "45°");
        // The cap of radius 4 is a disc.
        let text = main_text(Lang::English, &plane, LengthUnit::Inch);
        assert!(text.ends_with(" in²"), "{text}");
        for &lang in Lang::ALL {
            // Every symbol is one that every font of the window has.
            for face in ready.analysis.faces() {
                let text = main_text(lang, face, mm);
                assert!(
                    text.chars().all(|c| c.is_ascii() || c == '°' || c == '²'),
                    "{lang:?}: {text}"
                );
            }
        }
    }

    #[test]
    fn a_patch_of_leftover_triangles_says_how_many_there_are() {
        let tetra = crate::inspect::samples::tetrahedron("list_patch");
        let ready = crate::inspect::computed_ready(&tetra, solidify_core::FaceMode::Aligned);
        let patch = ready.analysis.get(Owner::Patch(0)).clone();
        assert_eq!(
            main_text(Lang::English, &patch, LengthUnit::Millimetre),
            "Triangles: 4"
        );
        assert_eq!(
            main_text(Lang::German, &patch, LengthUnit::Millimetre),
            "Dreiecke: 4"
        );
        let rows = detail_rows(Lang::English, &patch, LengthUnit::Millimetre);
        let labels: Vec<&str> = rows.iter().map(|r| r.0).collect();
        assert_eq!(
            labels,
            [
                "Surface area",
                "Triangles",
                "Largest deviation",
                "Mean deviation"
            ]
        );
    }

    #[test]
    fn the_details_of_each_kind_list_its_own_numbers() {
        let pin = crate::inspect::samples::chamfered_pin("list_details");
        let ready = crate::inspect::computed_ready(&pin, solidify_core::FaceMode::Aligned);
        let mm = LengthUnit::Millimetre;
        let labels = |face: &Face| -> Vec<&'static str> {
            detail_rows(Lang::English, face, mm)
                .iter()
                .map(|r| r.0)
                .collect()
        };
        let cylinder = face_of(|f| f.kind == FaceKind::Cylinder, &ready);
        assert_eq!(
            labels(&cylinder),
            [
                "Radius",
                "Length",
                "Axis",
                "Concave",
                "Surface area",
                "Triangles",
                "Largest deviation",
                "Mean deviation"
            ]
        );
        let rows = detail_rows(Lang::English, &cylinder, mm);
        assert_eq!(rows[0].1, "5 mm");
        assert_eq!(rows[1].1, "11 mm");
        assert_eq!(rows[2].1, "0.000, 0.000, 1.000");
        assert_eq!(rows[3].1, "no");
        let cone = face_of(|f| f.kind == FaceKind::Cone, &ready);
        assert_eq!(labels(&cone)[0], "Half angle");
        let plane = face_of(|f| f.kind == FaceKind::Plane, &ready);
        assert_eq!(labels(&plane)[0], "Normal");
        // In every language: a label for each row, no placeholder left.
        for &lang in Lang::ALL {
            for face in ready.analysis.faces() {
                for (label, value) in detail_rows(lang, face, mm) {
                    assert!(!label.is_empty() && !value.is_empty(), "{lang:?}");
                    assert!(!label.contains('{') && !value.contains('{'), "{lang:?}");
                }
            }
        }
    }

    #[test]
    fn the_wall_of_a_hole_is_concave_and_the_rim_of_the_plate_is_not() {
        // The countersunk plate: the rim is a cylinder of radius 10, the bore a cylinder of
        // radius 3 and the countersink a cone, both of which are holes.
        let plate = crate::inspect::samples::countersunk_plate("list_concave");
        let ready = crate::inspect::computed_ready(&plate, solidify_core::FaceMode::Aligned);
        let mut cylinders = Vec::new();
        let mut cones = Vec::new();
        for face in ready.analysis.faces() {
            match face.geometry {
                Geometry::Cylinder {
                    radius, concave, ..
                } => cylinders.push((radius.round() as i32, concave)),
                Geometry::Cone { concave, .. } => cones.push(concave),
                _ => {}
            }
        }
        cylinders.sort_unstable();
        assert_eq!(cylinders, [(3, true), (10, false)]);
        assert_eq!(cones, [true]);
        // The detail row says so.
        let bore = ready
            .analysis
            .faces()
            .iter()
            .find(|f| matches!(f.geometry, Geometry::Cylinder { concave: true, .. }))
            .unwrap();
        let rows = detail_rows(Lang::English, bore, LengthUnit::Millimetre);
        assert!(rows.contains(&("Concave", "yes".to_string())), "{rows:?}");
    }

    use crate::fonts::Cjk;
    use crate::inspect::Inspection;
    use crate::inspect::samples::{chamfered_pin, model_of, tetrahedron};
    use crate::inspect_panel::harness::{
        app_with, click, context, frame, text_problems, texts, where_is,
    };
    use eframe::egui::{Theme, vec2};
    use solidify_core::FaceMode;
    use std::sync::Arc;

    /// Opens every group of the list in `ctx`.
    fn open_all(ctx: &egui::Context) {
        for kind in FaceKind::ALL {
            ctx.data_mut(|d| d.insert_temp(Id::new(("faces_open", kind.key())), true));
        }
    }

    #[test]
    fn the_list_fits_in_every_language_and_size_with_a_face_selected() {
        let pin = chamfered_pin("list_fit_pin");
        let tetra = tetrahedron("list_fit_tetra");
        let mut failures = Vec::new();
        for &lang in Lang::ALL {
            let ctx = context(Theme::Light, Cjk::first_for(lang));
            open_all(&ctx);
            for size in [vec2(860.0, 560.0), vec2(1100.0, 720.0)] {
                for (name, model, mode, selected) in [
                    ("pin deviation", &pin, ViewMode::Deviation, Owner::Face(1)),
                    ("pin shapes", &pin, ViewMode::Shapes, Owner::Face(2)),
                    ("tetrahedron", &tetra, ViewMode::Shapes, Owner::Patch(0)),
                ] {
                    let mut inspection = Inspection::computed(model, FaceMode::Aligned, mode);
                    inspection.toggle(selected);
                    let mut app = app_with(lang, model, inspection);
                    frame(&ctx, &mut app, size, 0.0);
                    let out = frame(&ctx, &mut app, size, 0.5);
                    let no_context = lang.t(Msg::ProblemNoContext);
                    for problem in text_problems(&out) {
                        if !problem.contains(no_context) {
                            failures.push(format!("{lang:?} {name} {size:?}: {problem}"));
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn the_unrecognised_triangles_come_first_and_their_absence_is_said() {
        let size = vec2(1100.0, 720.0);
        let ctx = context(Theme::Light, Cjk::first_for(Lang::English));
        let words = |model: &Arc<solidify_core::LoadedModel>| -> Vec<String> {
            let inspection = Inspection::computed(model, FaceMode::Aligned, ViewMode::Shapes);
            let mut app = app_with(Lang::English, model, inspection);
            frame(&ctx, &mut app, size, 0.0);
            let out = frame(&ctx, &mut app, size, 0.5);
            texts(&out).into_iter().map(|t| t.2).collect()
        };
        let tetra = words(&tetrahedron("list_first_tetra"));
        let faces = tetra
            .iter()
            .position(|t| t == "FACES" || t == "Faces")
            .expect("the title");
        let left = tetra
            .iter()
            .rposition(|t| t == "Not recognised")
            .expect("the group");
        assert!(left > faces, "{tetra:?}");
        // The group of the unrecognised triangles starts open: its row is there.
        assert!(tetra.iter().any(|t| t == "Triangles: 4"), "{tetra:?}");
        assert!(
            !tetra.iter().any(|t| t.contains("Every triangle belongs")),
            "{tetra:?}"
        );
        let pin = words(&chamfered_pin("list_first_pin"));
        assert!(
            pin.iter()
                .any(|t| t == "Every triangle belongs to a recognised face."),
            "{pin:?}"
        );
        // The other groups start closed: no row of a cylinder yet, but its header and count.
        assert!(!pin.iter().any(|t| t.starts_with("R 5 ")), "{pin:?}");
    }

    #[test]
    fn clicking_the_header_opens_a_group_and_clicking_a_row_selects_its_face() {
        let pin = chamfered_pin("list_click");
        let inspection = Inspection::computed(&pin, FaceMode::Aligned, ViewMode::Shapes);
        let mut app = app_with(Lang::English, &pin, inspection);
        let ctx = context(Theme::Light, Cjk::first_for(Lang::English));
        let size = vec2(1100.0, 720.0);
        // The first frames install the fonts.
        for t in [0.0, 0.1, 0.2] {
            frame(&ctx, &mut app, size, t);
        }
        assert!(app.probes.iter().any(|(n, _)| *n == "faces_header"));
        assert!(
            app.probes.iter().all(|(n, _)| *n != "faces_row"),
            "closed at first"
        );
        // Open the first group (the flat faces).
        let at = where_is(&app, "faces_header");
        let t = click(&ctx, &mut app, size, at, 1.0);
        frame(&ctx, &mut app, size, t);
        assert!(app.inspection.selected().is_none());
        // Select its first row.
        let at = where_is(&app, "faces_row");
        let t = click(&ctx, &mut app, size, at, t + 0.1);
        let Some(Owner::Face(i)) = app.inspection.selected() else {
            panic!("nothing was selected");
        };
        assert_eq!(
            app.inspection
                .analysis_for(&pin, FaceMode::Aligned)
                .unwrap()
                .faces()[i]
                .kind,
            FaceKind::Plane
        );
        let draw = app.inspection.map_draw().unwrap();
        assert_eq!(draw.highlight, Some(draw.data.range(Owner::Face(i))));
        // The selected face shows all its numbers.
        let out = frame(&ctx, &mut app, size, t + 0.1);
        let all: Vec<String> = texts(&out).into_iter().map(|t| t.2).collect();
        for label in [
            "Normal",
            "Surface area",
            "Largest deviation",
            "Mean deviation",
        ] {
            assert!(all.iter().any(|t| t == label), "{label} in {all:?}");
        }
        // A second click on the row clears the selection.
        let at = where_is(&app, "faces_row");
        click(&ctx, &mut app, size, at, t + 0.2);
        assert!(app.inspection.selected().is_none());
        assert!(app.inspection.map_draw().unwrap().highlight.is_none());
    }

    #[test]
    fn a_long_list_shows_its_first_rows_and_says_how_many_there_are() {
        // A pin with as many flat sides as to need more rows than the list keeps.
        let sides = crate::inspect::LIST_ROWS + 40;
        let ring = |z: f32| -> Vec<[f32; 3]> {
            (0..sides)
                .map(|k| {
                    let a = std::f64::consts::TAU * k as f64 / sides as f64;
                    [(5.0 * a.cos()) as f32, (5.0 * a.sin()) as f32, z]
                })
                .collect()
        };
        let (bottom, top) = (ring(0.0), ring(12.0));
        let mut triangles = Vec::new();
        for k in 0..sides {
            let j = (k + 1) % sides;
            triangles.push([[0., 0., 12.], top[k], top[j]]);
            triangles.push([[0., 0., 0.], bottom[j], bottom[k]]);
            triangles.push([bottom[k], bottom[j], top[j]]);
            triangles.push([bottom[k], top[j], top[k]]);
        }
        let model = model_of("list_long", &triangles);
        let inspection = Inspection::computed(&model, FaceMode::Planar, ViewMode::Shapes);
        let mut app = app_with(Lang::English, &model, inspection);
        // The faces are made the way the window is set to make them.
        app.surfaces = crate::settings::Surfaces::Flat;
        let ctx = context(Theme::Light, Cjk::first_for(Lang::English));
        open_all(&ctx);
        let size = vec2(1100.0, 720.0);
        frame(&ctx, &mut app, size, 0.0);
        let out = frame(&ctx, &mut app, size, 0.5);
        let all: Vec<String> = texts(&out).into_iter().map(|t| t.2).collect();
        let total = sides + 2;
        // The count of the group is that of all its faces, and the list keeps 200 rows of it.
        assert!(all.iter().any(|t| t == &total.to_string()), "{all:?}");
        let Status::Ready(ready) = app.inspection.status(true) else {
            panic!("not ready");
        };
        let planes = ready
            .groups
            .iter()
            .find(|g| g.kind == FaceKind::Plane)
            .unwrap();
        assert_eq!(
            (planes.entries, planes.by_area.len()),
            (total, crate::inspect::LIST_ROWS)
        );
        // The note says so, in every language, with both numbers.
        for &lang in Lang::ALL {
            let note = cap_note(lang, planes.by_area.len(), planes.entries).unwrap();
            assert!(
                note.contains("200") && note.contains(&total.to_string()),
                "{lang:?}: {note}"
            );
            assert!(!note.contains('{'), "{lang:?}: {note}");
        }
        assert_eq!(cap_note(Lang::English, 3, 3), None);
        assert_eq!(
            cap_note(Lang::English, 200, 242).unwrap(),
            "Showing 200 of 242"
        );
    }
}
