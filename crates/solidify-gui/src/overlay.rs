// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! What floats over the stage: the toolbar of the 3D view, the hint about the
//! mouse, the highlight shown while a model is dragged over a loaded window and
//! the note about a refused drop. Each one fades in and out.

use eframe::egui::{
    self, Align2, Area, FontId, Frame, Id, Margin, Rect, Stroke, StrokeKind, Vec2, vec2,
};
use solidify_view::UpAxis;

use crate::app::App;
use crate::i18n::Msg;
use crate::icons::{self, Icon};
use crate::theme::{
    CONTROL_HEIGHT, Palette, STAGE_MARGIN, TEXT_BODY, TEXT_SMALL, TOOLBAR_RADIUS, TOPBAR_HEIGHT,
    semibold,
};
use crate::viewer::axis_name;
use crate::widgets::{self, palette};

/// How long a note about a refused drop stays, in seconds.
pub const NOTICE_SECONDS: f64 = 8.0;
/// Height of the toolbar: its controls and the space around them.
const TOOLBAR_HEIGHT: f32 = 44.0;

/// Where the bottom of the note about a refused drop was in the last frame (it is left out
/// of the memory when there is no note): what else floats at the top of the view (the
/// selector of the colours) keeps below it.
pub(crate) fn notice_bottom(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|d| d.get_temp::<f32>(Id::new("notice_bottom")))
}

impl App {
    /// The toolbar floating at the bottom of the 3D view, centred in `free` (the
    /// part of the stage the inspector does not cover) whose middle is `shift`
    /// points from the middle of the window.
    pub(crate) fn toolbar(&mut self, ctx: &egui::Context, shift: f32) {
        let (lang, p) = (self.lang, Palette::of_context(ctx));
        Area::new(Id::new("toolbar"))
            .movable(false)
            .anchor(Align2::CENTER_BOTTOM, vec2(shift, -STAGE_MARGIN))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.glass)
                    .stroke(Stroke::new(1.0, p.glass_stroke))
                    .corner_radius(TOOLBAR_RADIUS)
                    .shadow(widgets::glass_shadow(p, 0.0))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if widgets::tool_button(ui, Icon::Fit, lang.t(Msg::Fit))
                                .on_hover_text(lang.t(Msg::FitHint))
                                .clicked()
                            {
                                self.viewer.fit();
                            }
                            let labels = UpAxis::ALL.map(|axis| axis_name(lang, axis));
                            let current = UpAxis::ALL
                                .iter()
                                .position(|axis| *axis == self.viewer.up_axis())
                                .unwrap_or(0);
                            if let Some(chosen) =
                                widgets::segmented(ui, "up_axis", &labels, current)
                            {
                                self.viewer.set_up_axis(UpAxis::ALL[chosen]);
                            }
                        });
                    });
            });
    }

    /// The mouse controls, written over the view until the user first moves the
    /// camera, then faded away.
    pub(crate) fn controls_hint(&self, ui: &egui::Ui, free: Rect) {
        let p = palette(ui);
        let shown =
            ui.ctx()
                .animate_bool_with_time(Id::new("controls_hint"), !self.viewer.touched(), 0.5);
        if shown <= 0.0 {
            return;
        }
        let mut painter = ui.painter().clone();
        painter.set_opacity(shown);
        // Its bottom edge sits just above the toolbar, whatever its number of lines.
        let at = egui::pos2(
            free.center().x,
            free.bottom() - STAGE_MARGIN - TOOLBAR_HEIGHT - 10.0,
        );
        widgets::pill_text(
            &painter,
            p,
            (at, Align2::CENTER_BOTTOM),
            self.lang.t(Msg::ControlsHint),
            FontId::proportional(TEXT_SMALL + 0.5),
            p.text_soft,
            free.width() - 2.0 * STAGE_MARGIN,
        );
    }

    /// While a model is dragged over a window that already shows one: a wash of
    /// the accent colour, an outline and what to do.
    pub(crate) fn drop_overlay(&self, ui: &egui::Ui, stage: Rect, free: Rect, dropping: bool) {
        let p = palette(ui);
        let shown = ui
            .ctx()
            .animate_bool_responsive(Id::new("drop_overlay"), dropping);
        if shown <= 0.0 {
            return;
        }
        let mut painter = ui.painter().clone();
        painter.set_opacity(shown);
        painter.rect_filled(stage, 0.0, p.accent_soft);
        painter.rect_stroke(
            stage.shrink(12.0),
            24.0,
            Stroke::new(2.5, p.accent),
            StrokeKind::Inside,
        );
        let text = self.lang.tf(Msg::DropFileHere, &[&self.input_format]);
        widgets::pill_text(
            &painter,
            p,
            (free.center(), Align2::CENTER_CENTER),
            &text,
            semibold(TEXT_BODY + 3.0),
            // The wash and the outline carry the accent; the words stay readable.
            p.text,
            free.width() - 2.0 * STAGE_MARGIN,
        );
    }

    /// The note about a refused drop (a folder, a file that is not a model): a
    /// small pill under the top bar, centred in `free` (what no panel covers), gone
    /// after a few seconds or when closed.
    pub(crate) fn notice_toast(&mut self, ctx: &egui::Context, free: Rect) {
        ctx.data_mut(|d| d.remove::<f32>(Id::new("notice_bottom")));
        let Some(notice) = &self.notice else { return };
        let age = ctx.input(|i| i.time) - self.notice_since;
        if age >= NOTICE_SECONDS {
            self.notice = None;
            return;
        }
        ctx.request_repaint_after_secs((NOTICE_SECONDS - age) as f32);

        let (lang, p) = (self.lang, Palette::of_context(ctx));
        let text = notice.text(lang);
        let mut close = false;
        let shown = Area::new(Id::new("notice"))
            .movable(false)
            .anchor(
                Align2::CENTER_TOP,
                vec2(
                    free.center().x - ctx.content_rect().center().x,
                    TOPBAR_HEIGHT + 14.0,
                ),
            )
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.popup)
                    .stroke(Stroke::new(1.0, p.hairline))
                    .corner_radius(16)
                    .shadow(widgets::glass_shadow(p, 0.0))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width((free.width() - 2.0 * STAGE_MARGIN).clamp(200.0, 520.0));
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let (slot, _) =
                                ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                            icons::draw(ui.painter(), Icon::Warning, slot, p.warn);
                            // A long note wraps in what is left of the row after the
                            // close button (the notes about dialogs are long).
                            let room = (ui.available_width()
                                - CONTROL_HEIGHT
                                - ui.spacing().item_spacing.x)
                                .max(60.0);
                            ui.scope(|ui| {
                                ui.set_max_width(room);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(text).size(TEXT_BODY).color(p.text),
                                    )
                                    .wrap(),
                                );
                            });
                            if widgets::icon_button(ui, Icon::Close, "x").clicked() {
                                close = true;
                            }
                        });
                    });
            });
        let bottom = shown.response.rect.bottom();
        ctx.data_mut(|d| d.insert_temp(Id::new("notice_bottom"), bottom));
        if close {
            self.notice = None;
        }
    }
}
