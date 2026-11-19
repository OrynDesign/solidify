// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The welcome of the window: while there is no model the stage shows one large
//! drop area. It is also where the window says it is reading a model and where it
//! says, politely, that a model could not be read. The drop area answers the
//! mouse (it lifts a little) and a model being dragged over the window (it grows
//! and takes the accent colour), with short animations.

use eframe::egui::{
    self, Align, ComboBox, CornerRadius, CursorIcon, Label, Layout, Rect, RichText, Sense, Spinner,
    Stroke, StrokeKind, UiBuilder, Vec2, vec2,
};
use solidify_core::{InputFormat, OutputFormat};

use crate::app::{App, LoadState};
use crate::i18n::Msg;
use crate::icons::{self, Icon};
use crate::theme::{
    CONTROL_HEIGHT, HERO_HEIGHT, HERO_LOGO, HERO_RADIUS, HERO_WIDTH, STAGE_MARGIN, TEXT_BODY,
    TEXT_HEADING, TEXT_SMALL, TEXT_TITLE, semibold,
};
use crate::widgets::{self, palette};

/// Extra height of the card when it has an error to show.
const ERROR_ROOM: f32 = 64.0;
/// How much the card grows while a model is dragged over the window.
const DROP_GROWTH: f32 = 8.0;

impl App {
    /// Draws the drop area in the middle of `stage`; `dropping` says that a model
    /// is being dragged over the window.
    pub(crate) fn hero(&mut self, ui: &mut egui::Ui, stage: Rect, dropping: bool) {
        let ctx = ui.ctx().clone();
        let lang = self.lang;
        let p = palette(ui);
        let busy = matches!(self.load, LoadState::Loading(_));
        let error = match &self.load {
            LoadState::Failed(failure) => Some(failure.text(lang)),
            _ => None,
        };
        let title = if busy {
            self.input
                .as_deref()
                .map(crate::app::file_name)
                .unwrap_or_default()
        } else {
            lang.tf(Msg::DropFileHere, &[&self.input_format])
        };

        let id = ui.id().with("hero");
        let room = 4.0 * STAGE_MARGIN;
        let width = HERO_WIDTH.min(stage.width() - room).max(280.0);
        let tall = HERO_HEIGHT + if error.is_some() { ERROR_ROOM } else { 0.0 };
        let height = tall.min(stage.height() - room).max(240.0);
        let base = Rect::from_center_size(stage.center(), vec2(width, height));

        // The whole card is a button that opens the file dialog; the format
        // selectors added after it sit on top and keep their own clicks.
        let sense = if busy { Sense::hover() } else { Sense::click() };
        let response = ui.interact(base, id, sense);
        let hover = ctx.animate_bool_responsive(id.with("hover"), !busy && response.hovered());
        let drag = ctx.animate_bool_responsive(id.with("drag"), dropping);

        let card = base.expand(DROP_GROWTH * drag);
        let radius = CornerRadius::same(HERO_RADIUS);
        let painter = ui.painter().clone();
        widgets::glass(&painter, p, card, HERO_RADIUS, hover.max(drag));
        if drag > 0.0 {
            painter.rect_filled(card, radius, p.accent_soft.gamma_multiply(drag));
        }
        let outline = if drag > 0.0 {
            Some(Stroke::new(1.0 + 1.5 * drag, p.accent.gamma_multiply(drag)))
        } else if hover > 0.0 {
            Some(Stroke::new(1.0, p.accent.gamma_multiply(0.55 * hover)))
        } else {
            None
        };
        if let Some(stroke) = outline {
            painter.rect_stroke(card, radius, stroke, StrokeKind::Inside);
        }
        if !busy {
            response.clone().on_hover_cursor(CursorIcon::PointingHand);
        }

        let inner = card.shrink2(vec2(28.0, 30.0));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::top_down(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let (slot, _) =
                    ui.allocate_exact_size(vec2(inner.width(), HERO_LOGO), Sense::hover());
                let size = HERO_LOGO * (1.0 + 0.06 * drag);
                let center = slot.center() - vec2(0.0, 6.0 * drag);
                icons::logo(
                    ui.painter(),
                    Rect::from_center_size(center, Vec2::splat(size)),
                    true,
                );
                ui.add_space(14.0);

                if busy {
                    ui.add(
                        Label::new(
                            RichText::new(crate::app::shorten(&title, 34))
                                .font(semibold(TEXT_TITLE))
                                .color(p.text),
                        )
                        .halign(Align::Center),
                    );
                    ui.add_space(8.0);
                    ui.add(Spinner::new().size(22.0).color(p.accent));
                    ui.label(RichText::new(lang.t(Msg::ReadingModel)).color(p.text_soft));
                    return;
                }

                // While a model is dragged over the card the accent is in the wash
                // and the outline; the title keeps the text colour to stay readable.
                ui.add(
                    Label::new(
                        RichText::new(title)
                            .font(semibold(TEXT_HEADING))
                            .color(p.text),
                    )
                    .halign(Align::Center),
                );
                if let Some(error) = error {
                    ui.add_space(4.0);
                    ui.add(Label::new(RichText::new(error).color(p.error)).halign(Align::Center));
                }
                ui.label(
                    RichText::new(lang.t(Msg::OrClickToBrowse))
                        .size(TEXT_BODY)
                        .color(p.text_soft),
                );
                // Several files or a folder open the queue.
                ui.add(
                    Label::new(
                        RichText::new(lang.t(Msg::DropSeveralHint))
                            .size(TEXT_SMALL + 0.5)
                            .color(p.text_faint),
                    )
                    .halign(Align::Center),
                );
            },
        );

        if busy {
            return;
        }
        // From one format to the other.
        let strip = Rect::from_center_size(
            egui::pos2(card.center().x, card.bottom() - 30.0 - CONTROL_HEIGHT / 2.0),
            vec2(260.0, CONTROL_HEIGHT),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(strip)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.add_space((strip.width() - 2.0 * 100.0 - 12.0 * 2.0 - 16.0) / 2.0);
                ComboBox::from_id_salt("input_format")
                    .selected_text(self.input_format.name())
                    .width(100.0)
                    .show_ui(ui, |ui| {
                        for format in InputFormat::ALL {
                            ui.selectable_value(&mut self.input_format, *format, format.name());
                        }
                    });
                let (slot, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                icons::draw(ui.painter(), Icon::Arrow, slot, p.text_faint);
                ComboBox::from_id_salt("output_format")
                    .selected_text(self.output_format.name())
                    .width(100.0)
                    .show_ui(ui, |ui| {
                        for format in OutputFormat::ALL {
                            ui.selectable_value(&mut self.output_format, *format, format.name());
                        }
                    });
            },
        );

        if response.clicked() {
            self.pick_file(&ctx);
        }
    }
}
