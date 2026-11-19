// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The panels of the colour maps (see `inspect.rs`): the selector of the view and its
//! legend, floating at the top left of the 3D view where the toolbar and the inspector are
//! not.
//!
//! The legend is the key of what the view shows. For the deviation it is the ramp with its
//! two ends in the unit of the result, and the largest, the mean and the 95th percentile
//! of the distances; for the shapes the colour of each kind of face with how many there
//! are, the triangles that no face took among them (in red, always listed, so that a zero
//! is seen too). While the analysis is made it says so, and when it cannot be made it says
//! why.

use std::sync::Arc;

use eframe::egui::{
    self, Area, Color32, Frame, Id, Label, Margin, Rect, RichText, Sense, Shape, Stroke, Vec2,
    pos2, vec2,
};
use solidify_core::{FaceKind, LengthUnit, format_distance};

use crate::app::{App, LoadState};
use crate::i18n::{Lang, Msg};
use crate::icons::Icon;
use crate::inspect::{RAMP, Ready, Status, ViewMode, kind_colour, ramp};
use crate::overlay::notice_bottom;
use crate::theme::{Palette, STAGE_MARGIN, TEXT_BODY, TEXT_SMALL, semibold};
use crate::widgets;

/// Width of the legend (inside its padding).
const LEGEND_WIDTH: f32 = 236.0;
/// Height of the bar of the ramp.
const BAR_HEIGHT: f32 = 12.0;
/// Height of a row of the legend of the shapes.
const ROW_HEIGHT: f32 = 22.0;

/// The name of a view in `lang`.
pub fn mode_name(lang: Lang, mode: ViewMode) -> &'static str {
    lang.t(match mode {
        ViewMode::Model => Msg::ViewModel,
        ViewMode::Deviation => Msg::ViewDeviation,
        ViewMode::Shapes => Msg::ViewShapes,
    })
}

/// The name of a kind of face in `lang`.
pub fn kind_name(lang: Lang, kind: FaceKind) -> &'static str {
    lang.t(match kind {
        FaceKind::Plane => Msg::KindPlane,
        FaceKind::Cylinder => Msg::KindCylinder,
        FaceKind::Cone => Msg::KindCone,
        FaceKind::Torus => Msg::KindTorus,
        FaceKind::Sphere => Msg::KindSphere,
        FaceKind::FreeForm => Msg::KindFreeForm,
        FaceKind::Leftover => Msg::KindLeftover,
    })
}

/// A distance with its unit: `0.0123 mm`.
pub fn length_text(value: f64, unit: LengthUnit) -> String {
    format!("{} {}", format_distance(value), unit.symbol())
}

fn colour32([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

impl App {
    /// Once a frame, before drawing: gives the inspection the model, the surfaces and
    /// whether the model can be exported, so that it starts, drops or takes in the analysis.
    pub(crate) fn sync_inspection(&mut self, ctx: &egui::Context) {
        let model = match &self.load {
            LoadState::Loaded(model) => Some(Arc::clone(model)),
            _ => None,
        };
        let faces = self.surfaces.mode();
        let exportable = self.blockers.is_empty();
        self.inspection.sync(ctx, model.as_ref(), faces, exportable);
    }

    /// The selector of the view and, under it, the legend of the colours, at the top left
    /// of `free` (the part of the stage that the inspector does not cover).
    pub(crate) fn view_panel(&mut self, ctx: &egui::Context, free: Rect) {
        // A preview that cannot be shown has nothing to colour.
        if self.viewer.has_problem() {
            return;
        }
        let (lang, p) = (self.lang, Palette::of_context(ctx));
        let (unit, mode) = (self.unit, self.inspection.mode());
        let exportable = self.blockers.is_empty();
        let mut chosen = None;
        // A note about a refused drop is at the top of the view for a few seconds: the
        // panel waits below it.
        let below = notice_bottom(ctx).map_or(0.0, |bottom| (bottom + 8.0 - free.top()).max(0.0));
        Area::new(Id::new("view_panel"))
            .movable(false)
            .fixed_pos(free.left_top() + vec2(STAGE_MARGIN, STAGE_MARGIN.max(below)))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let selector = Frame::new()
                    .fill(p.glass)
                    .stroke(Stroke::new(1.0, p.glass_stroke))
                    .corner_radius(crate::theme::TOOLBAR_RADIUS)
                    .shadow(widgets::glass_shadow(p, 0.0))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        let labels = ViewMode::ALL.map(|m| mode_name(lang, m));
                        let current = ViewMode::ALL.iter().position(|m| *m == mode).unwrap_or(0);
                        widgets::segmented(ui, "view_mode", &labels, current)
                    });
                chosen = selector.inner.map(|i| ViewMode::ALL[i]);
                if mode != ViewMode::Model {
                    let card = Frame::new()
                        .fill(p.glass)
                        .stroke(Stroke::new(1.0, p.glass_stroke))
                        .corner_radius(16)
                        .shadow(widgets::glass_shadow(p, 0.0))
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width(LEGEND_WIDTH);
                            legend(
                                ui,
                                lang,
                                mode,
                                self.inspection.status(exportable),
                                unit,
                                self.viewer.map_problem(),
                            );
                        });
                    // The card is in front of the view: the mouse over it must not turn
                    // the model.
                    ui.interact(
                        card.response.rect,
                        ui.id().with("legend"),
                        Sense::click_and_drag(),
                    );
                    self.probe("legend", card.response.rect);
                }
            });
        if let Some(mode) = chosen {
            self.inspection.set_mode(mode);
        }
    }
}

/// What the legend shows for `status`.
fn legend(
    ui: &mut egui::Ui,
    lang: Lang,
    mode: ViewMode,
    status: Status<'_>,
    unit: LengthUnit,
    problem: Option<&str>,
) {
    let p = widgets::palette(ui);
    match status {
        Status::Off => {}
        Status::Blocked => {
            widgets::status_row(
                ui,
                Icon::Warning,
                p.warn,
                lang.t(Msg::ConvertDisabled),
                p.text,
            );
        }
        Status::Working => {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.add(egui::Spinner::new().size(16.0).color(p.accent));
                ui.add(Label::new(
                    RichText::new(lang.t(Msg::Analysing))
                        .size(TEXT_BODY)
                        .color(p.text_soft),
                ));
            });
        }
        Status::Failed(failure) => {
            let text = lang.tf(Msg::AnalysisFailed, &[&failure.text(lang)]);
            widgets::status_row(ui, Icon::Warning, p.error, &text, p.text);
        }
        Status::Ready(ready) => {
            if let Some(problem) = problem {
                let text = lang.tf(Msg::ColoursUnavailable, &[&problem]);
                widgets::status_row(ui, Icon::Warning, p.warn, &text, p.text);
            } else if mode == ViewMode::Deviation {
                deviation_legend(ui, lang, ready, unit);
            } else {
                shapes_legend(ui, lang, ready);
            }
        }
    }
}

/// The ramp with its ends, and the numbers that say how the distances are spread.
fn deviation_legend(ui: &mut egui::Ui, lang: Lang, ready: &Ready, unit: LengthUnit) {
    let p = widgets::palette(ui);
    ui.label(
        RichText::new(lang.t(Msg::LegendDeviation))
            .font(semibold(TEXT_SMALL))
            .color(p.text_faint)
            .extra_letter_spacing(0.6),
    )
    .on_hover_text(lang.t(Msg::DevHint));
    ui.add_space(6.0);
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), BAR_HEIGHT), Sense::hover());
    ramp_bar(ui.painter(), bar);
    ui.painter().rect_stroke(
        bar,
        2.0,
        Stroke::new(1.0, p.hairline),
        egui::StrokeKind::Outside,
    );
    ui.add_space(4.0);
    widgets::value_row(ui, "0", &length_text(ready.scale, unit));
    ui.add_space(8.0);
    let deviation = ready.analysis.deviation();
    let small = |ui: &mut egui::Ui, text: String| {
        ui.add(Label::new(
            RichText::new(text).size(TEXT_BODY - 1.0).color(p.text_soft),
        ));
    };
    small(
        ui,
        lang.tf(Msg::DevLargest, &[&length_text(deviation.max, unit)]),
    );
    small(
        ui,
        lang.tf(Msg::DevMean, &[&length_text(deviation.mean, unit)]),
    );
    small(
        ui,
        lang.tf(Msg::DevP95, &[&length_text(deviation.p95, unit)]),
    );
}

/// The ramp as a strip of colour: one quad between each two stops, which is what the
/// shader does (a straight line between the colours of the stops).
fn ramp_bar(painter: &egui::Painter, rect: Rect) {
    let mut mesh = egui::Mesh::default();
    let stops = RAMP.len();
    for i in 0..stops {
        let x = rect.left() + rect.width() * i as f32 / (stops - 1) as f32;
        let [r, g, b] = ramp(i as f32 / (stops - 1) as f32).map(|c| (c * 255.0).round() as u8);
        let colour = Color32::from_rgb(r, g, b);
        mesh.colored_vertex(pos2(x, rect.top()), colour);
        mesh.colored_vertex(pos2(x, rect.bottom()), colour);
        if i > 0 {
            let at = (i as u32 - 1) * 2;
            mesh.add_triangle(at, at + 1, at + 2);
            mesh.add_triangle(at + 1, at + 3, at + 2);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// The kinds of face, each with its colour and how many there are.
fn shapes_legend(ui: &mut egui::Ui, lang: Lang, ready: &Ready) {
    widgets::section_label(ui, lang.t(Msg::LegendShapes));
    ui.add_space(6.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    for kind in FaceKind::ALL {
        let count = ready.analysis.totals().of(kind).faces;
        // The kinds that are not there are not listed, except the one that matters most.
        if count == 0 && kind != FaceKind::Leftover {
            continue;
        }
        let hint = (kind == FaceKind::Leftover).then(|| lang.t(Msg::LeftoverHint));
        legend_row(
            ui,
            colour32(kind_colour(kind)),
            kind_name(lang, kind),
            &count.to_string(),
            hint,
        );
    }
}

/// A swatch, a name and a count at the end of the row.
fn legend_row(ui: &mut egui::Ui, colour: Color32, name: &str, count: &str, hint: Option<&str>) {
    let p = widgets::palette(ui);
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), ROW_HEIGHT),
        if hint.is_some() {
            Sense::hover()
        } else {
            Sense::empty()
        },
    );
    let painter = ui.painter().clone();
    let swatch =
        Rect::from_center_size(pos2(rect.left() + 7.0, rect.center().y), Vec2::splat(14.0));
    painter.rect_filled(swatch, 4.0, colour);
    painter.rect_stroke(
        swatch,
        4.0,
        Stroke::new(1.0, p.hairline),
        egui::StrokeKind::Inside,
    );
    let font = egui::FontId::proportional(TEXT_BODY - 0.5);
    let count_galley = painter.layout_no_wrap(count.to_string(), font.clone(), p.text);
    painter.galley(
        pos2(
            rect.right() - count_galley.size().x,
            rect.center().y - count_galley.size().y / 2.0,
        ),
        count_galley.clone(),
        p.text,
    );
    let room = rect.width() - 14.0 - 10.0 - count_galley.size().x - 8.0;
    let galley = widgets::truncated(&painter, name, font, p.text, room);
    painter.galley(
        pos2(
            rect.left() + 14.0 + 10.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        p.text,
    );
    if let Some(hint) = hint {
        response.on_hover_text(hint);
    }
}

/// What the tests of the panels draw with: the window without a display, as the tests of
/// `app.rs` do it.
#[cfg(test)]
pub(crate) mod harness {
    use std::sync::Arc;

    use eframe::egui::{self, Pos2, RawInput, Rect, Theme, Vec2};
    use solidify_core::{LoadedModel, export_blockers};

    use crate::app::{App, LoadState};
    use crate::fonts::{self, Cjk};
    use crate::i18n::Lang;
    use crate::inspect::Inspection;
    use crate::theme;

    /// An egui context with the fonts and the look of the window.
    pub fn context(theme: Theme, cjk: Cjk) -> egui::Context {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        ctx.set_theme(theme);
        ctx.set_fonts(fonts::definitions(cjk));
        ctx
    }

    /// One frame of `app` in a window of `size` points.
    pub fn frame(ctx: &egui::Context, app: &mut App, size: Vec2, time: f64) -> egui::FullOutput {
        frame_with(ctx, app, size, time, |_| {})
    }

    /// Like [`frame`], with a chance to add input (the mouse).
    pub fn frame_with(
        ctx: &egui::Context,
        app: &mut App,
        size: Vec2,
        time: f64,
        more_input: impl FnOnce(&mut RawInput),
    ) -> egui::FullOutput {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(time),
            ..Default::default()
        };
        more_input(&mut input);
        let mut frame = eframe::Frame::_new_kittest();
        app.probes.clear();
        ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame))
    }

    /// Where `name` was drawn in the last frame (the middle of its probe).
    pub fn where_is(app: &App, name: &str) -> Pos2 {
        app.probes
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("{name} was not drawn"))
            .1
            .center()
    }

    /// A click at `pos`: the frames of it from time `t0` on, pressed at the fourth and
    /// released at the fifth. Returns the time after them.
    pub fn click(ctx: &egui::Context, app: &mut App, size: Vec2, pos: Pos2, t0: f64) -> f64 {
        for i in 0..7 {
            frame_with(ctx, app, size, t0 + i as f64 * 0.1, |input| {
                input.events.push(egui::Event::PointerMoved(pos));
                let button = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                if i == 3 {
                    input.events.push(button(true));
                }
                if i == 4 {
                    input.events.push(button(false));
                }
            });
        }
        t0 + 0.7
    }

    /// A window that shows `model`, with `inspection` and the reasons it cannot be exported.
    pub fn app_with(lang: Lang, model: &Arc<LoadedModel>, inspection: Inspection) -> App {
        let mut app = App {
            lang,
            blockers: export_blockers(model),
            inspection,
            ..App::default()
        };
        app.viewer.set_model(Some(Arc::clone(model)));
        app.load = LoadState::Loaded(Arc::clone(model));
        app
    }

    /// Every piece of text that was painted: its rectangle, the rectangle it is clipped to,
    /// and the text itself.
    pub fn texts(out: &egui::FullOutput) -> Vec<(Rect, Rect, String)> {
        fn walk(shape: &egui::Shape, clip: Rect, found: &mut Vec<(Rect, Rect, String)>) {
            match shape {
                egui::Shape::Text(text) => found.push((
                    text.galley.rect.translate(text.pos.to_vec2()),
                    clip,
                    text.galley.job.text.clone(),
                )),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, clip, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for clipped in &out.shapes {
            walk(&clipped.shape, clipped.clip_rect, &mut found);
        }
        found
    }

    /// Problems in the text of one frame: text that spills out sideways from where it is
    /// clipped, and texts that overlap each other.
    pub fn text_problems(out: &egui::FullOutput) -> Vec<String> {
        let found = texts(out);
        let mut problems = Vec::new();
        for (rect, clip, text) in &found {
            if rect.left() < clip.left() - 1.0 || rect.right() > clip.right() + 1.0 {
                problems.push(format!("spills out of {clip:?}: {text:?} at {rect:?}"));
            }
        }
        for (i, (a, clip_a, text_a)) in found.iter().enumerate() {
            for (b, clip_b, text_b) in &found[i + 1..] {
                let (a, b) = (a.intersect(*clip_a), b.intersect(*clip_b));
                let both = a.intersect(b);
                if a.is_positive() && b.is_positive() && both.width() > 2.0 && both.height() > 3.0 {
                    problems.push(format!("overlap: {text_a:?} and {text_b:?} at {both:?}"));
                }
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::harness::{app_with, context, frame, text_problems, texts};
    use super::*;
    use crate::app::{ConvertState, Notice};
    use crate::dialogs::{Kind, Outcome};
    use crate::fonts::Cjk;
    use crate::inspect::samples::{chamfered_pin, tetrahedron};
    use crate::inspect::{Inspection, Which};
    use eframe::egui::Theme;
    use solidify_core::{Blocker, FaceMode};

    #[test]
    fn every_view_and_kind_has_a_name_in_every_language_and_they_differ() {
        for &lang in Lang::ALL {
            let modes: Vec<&str> = ViewMode::ALL.iter().map(|&m| mode_name(lang, m)).collect();
            let kinds: Vec<&str> = FaceKind::ALL.iter().map(|&k| kind_name(lang, k)).collect();
            for names in [modes, kinds] {
                assert!(names.iter().all(|n| !n.is_empty()), "{lang:?}");
                let mut unique = names.clone();
                unique.sort_unstable();
                unique.dedup();
                assert_eq!(unique.len(), names.len(), "{lang:?}: {names:?}");
            }
        }
    }

    #[test]
    fn lengths_come_with_their_unit() {
        assert_eq!(length_text(0.0123456, LengthUnit::Millimetre), "0.0123 mm");
        assert_eq!(length_text(12.0, LengthUnit::Inch), "12 in");
        assert_eq!(length_text(0.0, LengthUnit::Metre), "0 m");
        assert_eq!(length_text(3.8e-7, LengthUnit::Centimetre), "3.8e-7 cm");
    }

    /// The panel in a state: a window that shows `model` with the inspection `inspection`.
    fn fit_problems(
        label: &str,
        make: &dyn Fn(Lang) -> crate::app::App,
        failures: &mut Vec<String>,
    ) {
        for &lang in Lang::ALL {
            let ctx = context(Theme::Light, Cjk::first_for(lang));
            for size in [
                eframe::egui::vec2(860.0, 560.0),
                eframe::egui::vec2(1100.0, 720.0),
            ] {
                let mut app = make(lang);
                frame(&ctx, &mut app, size, 0.0);
                let out = frame(&ctx, &mut app, size, 0.5);
                // Without a display there is no OpenGL, and the view says so in the middle of
                // the stage: that is no part of the panel.
                let no_context = lang.t(Msg::ProblemNoContext);
                for problem in text_problems(&out) {
                    if !problem.contains(no_context) {
                        failures.push(format!("{lang:?} {label} {size:?}: {problem}"));
                    }
                }
            }
        }
    }

    #[test]
    fn the_selector_and_the_legend_fit_in_every_language_and_size() {
        let pin = chamfered_pin("panel_fit_pin");
        let tetra = tetrahedron("panel_fit_tetra");
        let mut failures = Vec::new();
        for mode in [ViewMode::Deviation, ViewMode::Shapes] {
            for (name, model) in [("pin", &pin), ("tetrahedron", &tetra)] {
                let label = format!("{name} {mode:?}");
                fit_problems(
                    &label,
                    &|lang| {
                        let inspection = Inspection::computed(model, FaceMode::Aligned, mode);
                        app_with(lang, model, inspection)
                    },
                    &mut failures,
                );
            }
        }
        // While it is made, when it could not be, when the model cannot be exported, and with a
        // note about a refused drop at the top of the view.
        fit_problems(
            "working",
            &|lang| {
                let (inspection, sender) =
                    Inspection::working(&pin, FaceMode::Aligned, ViewMode::Shapes);
                std::mem::forget(sender); // the worker never answers
                app_with(lang, &pin, inspection)
            },
            &mut failures,
        );
        fit_problems(
            "failed",
            &|lang| {
                let inspection = Inspection::failed(&pin, FaceMode::Aligned, ViewMode::Deviation);
                app_with(lang, &pin, inspection)
            },
            &mut failures,
        );
        fit_problems(
            "blocked",
            &|lang| {
                let (inspection, _) =
                    Inspection::working(&pin, FaceMode::Aligned, ViewMode::Deviation);
                let mut app = app_with(lang, &pin, inspection);
                app.blockers = vec![Blocker::BoundaryEdges(1234)];
                app.inspection = Inspection::default();
                app
            },
            &mut failures,
        );
        fit_problems(
            "with a note",
            &|lang| {
                let inspection = Inspection::computed(&pin, FaceMode::Aligned, ViewMode::Deviation);
                let mut app = app_with(lang, &pin, inspection);
                app.notice = Some(Notice::Unsupported("part.step".into()));
                app
            },
            &mut failures,
        );
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn the_legend_of_the_deviation_has_the_scale_and_the_numbers_in_the_unit_of_the_result() {
        let pin = chamfered_pin("panel_texts");
        let inspection = Inspection::computed(&pin, FaceMode::Aligned, ViewMode::Deviation);
        let mut app = app_with(Lang::English, &pin, inspection);
        app.unit = LengthUnit::Inch;
        let ctx = context(Theme::Light, Cjk::first_for(Lang::English));
        frame(&ctx, &mut app, eframe::egui::vec2(1100.0, 720.0), 0.0);
        let out = frame(&ctx, &mut app, eframe::egui::vec2(1100.0, 720.0), 0.5);
        let all: Vec<String> = texts(&out).into_iter().map(|t| t.2).collect();
        let has = |part: &str| all.iter().any(|t| t.contains(part));
        assert!(
            has("DISTANCE FROM THE RESULT") || has("Distance from the result"),
            "{all:?}"
        );
        assert!(
            has("Largest: ") && has("Mean: ") && has("95% of vertices: up to "),
            "{all:?}"
        );
        assert!(
            all.iter().filter(|t| t.ends_with(" in")).count() >= 4,
            "{all:?}"
        );
        assert!(has("Model") && has("Deviation") && has("Shapes"), "{all:?}");
    }

    #[test]
    fn the_legend_of_the_shapes_counts_the_faces_and_always_lists_the_unrecognised() {
        let pin = chamfered_pin("panel_shapes");
        let inspection = Inspection::computed(&pin, FaceMode::Aligned, ViewMode::Shapes);
        let mut app = app_with(Lang::English, &pin, inspection);
        let ctx = context(Theme::Light, Cjk::first_for(Lang::English));
        let size = eframe::egui::vec2(1100.0, 720.0);
        frame(&ctx, &mut app, size, 0.0);
        let out = frame(&ctx, &mut app, size, 0.5);
        let all: Vec<String> = texts(&out).into_iter().map(|t| t.2).collect();
        for name in ["Flat face", "Cylinder", "Cone", "Not recognised"] {
            assert!(all.iter().any(|t| t == name), "{name} in {all:?}");
        }
        // Not there: no torus, no sphere, no free-form wall.
        assert!(
            !all.iter()
                .any(|t| t == "Torus" || t == "Sphere" || t == "Free-form")
        );
        // Two flat faces, one cylinder, one cone, and nothing left over.
        assert!(app.probes.iter().any(|(n, _)| *n == "legend"));
    }

    #[test]
    fn the_plain_model_has_no_legend() {
        let pin = chamfered_pin("panel_plain");
        let inspection = Inspection::computed(&pin, FaceMode::Aligned, ViewMode::Model);
        let mut app = app_with(Lang::English, &pin, inspection);
        let ctx = context(Theme::Dark, Cjk::first_for(Lang::English));
        frame(&ctx, &mut app, eframe::egui::vec2(1100.0, 720.0), 0.0);
        assert!(!app.probes.iter().any(|(n, _)| *n == "legend"));
        assert_eq!(app.inspection.map_draw().unwrap().which, None);
    }

    #[test]
    fn choosing_a_view_in_the_window_starts_the_analysis_and_a_map_is_drawn() {
        let pin = chamfered_pin("panel_choose");
        let mut app = app_with(Lang::English, &pin, Inspection::default());
        let ctx = context(Theme::Light, Cjk::first_for(Lang::English));
        let size = eframe::egui::vec2(1100.0, 720.0);
        frame(&ctx, &mut app, size, 0.0);
        assert!(app.inspection.map_draw().is_none());
        app.inspection.set_mode(ViewMode::Deviation);
        let started = std::time::Instant::now();
        let mut t = 0.1;
        while app.inspection.map_draw().is_none() {
            assert!(
                started.elapsed() < std::time::Duration::from_secs(60),
                "no analysis"
            );
            frame(&ctx, &mut app, size, t);
            t += 0.1;
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(
            app.inspection.map_draw().unwrap().which,
            Some(Which::Deviation)
        );
    }

    #[test]
    fn converting_with_the_analysis_on_screen_writes_the_file_the_conversion_writes() {
        let pin = chamfered_pin("panel_convert");
        let dir = std::env::temp_dir();
        let tag = std::process::id();
        let (from_analysis, direct) = (
            dir.join(format!("solidify_gui_panel_a_{tag}.step")),
            dir.join(format!("solidify_gui_panel_b_{tag}.step")),
        );
        let _ = std::fs::remove_file(&from_analysis);
        let _ = std::fs::remove_file(&direct);
        let ctx = context(Theme::Light, Cjk::first_for(Lang::English));
        let size = eframe::egui::vec2(1100.0, 720.0);
        let mut done = Vec::new();
        for (path, inspection) in [
            (
                &from_analysis,
                Inspection::computed(&pin, FaceMode::Aligned, ViewMode::Shapes),
            ),
            (&direct, Inspection::default()),
        ] {
            let mut app = app_with(Lang::English, &pin, inspection);
            frame(&ctx, &mut app, size, 0.0);
            assert_eq!(
                app.inspection
                    .analysis_for(&pin, FaceMode::Aligned)
                    .is_some(),
                path == &from_analysis
            );
            app.dialog_done(
                &ctx,
                Kind::Save {
                    suggested: path.clone(),
                },
                Outcome::Path(Some(path.clone())),
            );
            let started = std::time::Instant::now();
            let mut t = 0.1;
            let report = loop {
                frame(&ctx, &mut app, size, t);
                t += 0.1;
                match &app.convert {
                    ConvertState::Done(report) => break report.clone(),
                    ConvertState::Failed(_) => panic!("the conversion failed"),
                    _ => {}
                }
                assert!(started.elapsed() < std::time::Duration::from_secs(60));
                std::thread::sleep(std::time::Duration::from_millis(10));
            };
            done.push(report);
        }
        assert_eq!(done[0].faces, done[1].faces);
        assert_eq!(done[0].bytes, done[1].bytes);
        assert_eq!(done[0].max_deviation, done[1].max_deviation);
        // The same file but for the time in its header.
        let body = |path: &std::path::Path| {
            let text = std::fs::read_to_string(path).unwrap();
            text.split_once("DATA;").unwrap().1.to_string()
        };
        // The names differ in the header only (`FILE_NAME` and the part's name come from the model).
        assert_eq!(body(&from_analysis), body(&direct));
        let _ = std::fs::remove_file(&from_analysis);
        let _ = std::fs::remove_file(&direct);
    }
}
