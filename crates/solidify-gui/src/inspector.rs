// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The inspector: a slim floating panel at the right of the 3D view that holds
//! everything about the loaded model. What scrolls, top to bottom: which file,
//! whether it can be exported (and why not), its measurements, what the check
//! found. What stays in view at the foot of the panel: the output settings and
//! the Convert button, with the result of the last conversion above them.

use std::sync::Arc;

use eframe::egui::{
    self, Align, ComboBox, CursorIcon, Label, Layout, Popup, PopupCloseBehavior, Rect, RectAlign,
    Response, RichText, ScrollArea, Sense, Stroke, UiBuilder, Vec2, vec2,
};
use solidify_core::{
    LengthUnit, LoadedModel, MeshReport, OutputFormat, StlKind, format_distance, format_number,
    human_size,
};

use crate::app::{App, ConvertState, LoadState, file_name, shorten};
use crate::i18n::{Lang, Msg};
use crate::icons::{self, Icon};
use crate::theme::{
    CONTROL_HEIGHT, CONTROL_RADIUS, INSPECTOR_PADDING, INSPECTOR_RADIUS, Palette, TEXT_BODY,
    TEXT_SMALL, semibold,
};
use crate::widgets::{self, palette};

/// Height of the clickable file card at the top of the panel.
const FILE_CARD_HEIGHT: f32 = 56.0;
/// Space between the groups of rows.
const GROUP_GAP: f32 = 14.0;
/// What the scrolling body keeps at the least when the card of the result is tall: the
/// file card and the first lines under it.
const MIN_BODY_HEIGHT: f32 = FILE_CARD_HEIGHT + 64.0;
/// The least height of the card of the result: a line and its padding.
const MIN_CARD_HEIGHT: f32 = 64.0;
/// Width of the selector of the output format; the units take the rest of the row.
const FORMAT_WIDTH: f32 = 92.0;
/// Width of the text in the popover of the question mark.
const HELP_WIDTH: f32 = 290.0;

impl App {
    /// Draws the inspector inside `rect`.
    pub(crate) fn inspector(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = palette(ui);
        // The panel is in front of the 3D view: the mouse over it must not turn
        // the model.
        ui.interact(rect, ui.id().with("inspector"), Sense::click_and_drag());
        widgets::glass(ui.painter(), p, rect, INSPECTOR_RADIUS, 0.0);

        let inner = rect.shrink(f32::from(INSPECTOR_PADDING));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::bottom_up(Align::Min)),
            |ui| {
                // Bottom up: the foot of the panel first, then what is left over
                // above it is the scrolling body.
                self.inspector_foot(ui);
                ui.add_space(GROUP_GAP);
                let body = ui
                    .with_layout(Layout::top_down(Align::Min), |ui| {
                        ScrollArea::vertical()
                            .id_salt("inspector_body")
                            .auto_shrink([false, false])
                            .show(ui, |ui| self.inspector_body(ui))
                            .inner_rect
                    })
                    .inner;
                self.probe("body", body);
            },
        );
    }

    /// The scrolling part: file, whether it can be exported, measurements, check.
    fn inspector_body(&mut self, ui: &mut egui::Ui) {
        let LoadState::Loaded(model) = &self.load else {
            return;
        };
        let model = Arc::clone(model);
        let (lang, p) = (self.lang, palette(ui));
        ui.spacing_mut().item_spacing.y = 4.0;

        self.file_card(ui, &model);

        // Whether the model can be exported comes first: it is what the person
        // most wants to know, and when it cannot, why.
        ui.add_space(GROUP_GAP);
        widgets::section_label(ui, lang.t(Msg::StepExport));
        ui.add_space(2.0);
        if self.blockers.is_empty() {
            widgets::status_row(ui, Icon::Check, p.ok, lang.t(Msg::ExportReady), p.text);
        } else {
            widgets::status_row(ui, Icon::Warning, p.warn, lang.t(Msg::ExportNotYet), p.text);
            for blocker in &self.blockers {
                widgets::bullet_row(ui, p.warn, &lang.blocker(blocker), p.text_soft);
            }
        }

        // What every face became, while a map is shown.
        self.faces_section(ui);
        ui.add_space(GROUP_GAP);
        widgets::hairline(ui);
        ui.add_space(GROUP_GAP - 6.0);
        report_rows(ui, lang, &model.report);
        let note = match model.declared_unit {
            Some(unit) => lang.tf(Msg::UnitDeclaredNote, &[&lang.unit(unit)]),
            None => lang.t(Msg::NoUnitsNote).to_string(),
        };
        widgets::centered_text(
            ui,
            &format!("({note})"),
            egui::FontId::proportional(TEXT_SMALL),
            p.text_faint,
        );

        // What the check found.
        ui.add_space(GROUP_GAP - 4.0);
        for warning in &model.warnings {
            let text = lang.tf(Msg::WarningLine, &[&lang.warning(warning)]);
            widgets::status_row(ui, Icon::Warning, p.warn, &text, p.text);
        }
        let issues = model.report.issues();
        if issues.is_empty() {
            widgets::status_row(ui, Icon::Check, p.ok, lang.t(Msg::ValidClosedSolid), p.text);
        } else {
            for issue in &issues {
                widgets::status_row(ui, Icon::Warning, p.warn, &lang.issue(issue), p.text);
            }
        }
        ui.add_space(4.0);
    }

    /// The card with the name of the model; clicking it chooses another one.
    fn file_card(&mut self, ui: &mut egui::Ui, model: &Arc<LoadedModel>) {
        let (lang, p) = (self.lang, palette(ui));
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), FILE_CARD_HEIGHT), Sense::click());
        let hover =
            ui.ctx()
                .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
        let painter = ui.painter().clone();
        let radius = egui::CornerRadius::same(CONTROL_RADIUS + 2);
        painter.rect(
            rect,
            radius,
            p.field.gamma_multiply(0.6 + 0.4 * hover),
            Stroke::new(1.0, p.hairline.gamma_multiply(hover)),
            egui::StrokeKind::Inside,
        );

        let tile = Rect::from_center_size(
            egui::pos2(rect.left() + 12.0 + 18.0, rect.center().y),
            Vec2::splat(36.0),
        );
        icons::logo(&painter, tile, false);

        let kind = match model.stl_kind {
            Some(StlKind::Binary) => lang.t(Msg::BinaryStl),
            Some(StlKind::Ascii) => lang.t(Msg::AsciiStl),
            None => model.format.name(),
        };
        let text_left = tile.right() + 12.0;
        let room = rect.right() - 12.0 - text_left;
        let name = widgets::truncated(
            &painter,
            &file_name(&model.path),
            semibold(TEXT_BODY + 1.0),
            p.text,
            room,
        );
        let sub = widgets::truncated(
            &painter,
            kind,
            egui::FontId::proportional(TEXT_SMALL + 0.5),
            p.text_soft,
            room,
        );
        let block = name.size().y + 2.0 + sub.size().y;
        let top = rect.center().y - block / 2.0;
        let sub_top = top + name.size().y + 2.0;
        painter.galley(egui::pos2(text_left, top), name, p.text);
        painter.galley(egui::pos2(text_left, sub_top), sub, p.text_soft);

        let tip = format!(
            "{}\n{}",
            model.path.display(),
            lang.t(Msg::ClickToChooseAnother)
        );
        let response = response
            .on_hover_text(shorten(&tip, 400))
            .on_hover_cursor(CursorIcon::PointingHand);
        if response.clicked() {
            let ctx = ui.ctx().clone();
            self.pick_file(&ctx);
        }
    }

    /// The foot of the panel, laid out from the bottom up: the Convert button, the
    /// output settings above it, and above those the result of the last conversion.
    fn inspector_foot(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let loaded = matches!(self.load, LoadState::Loaded(_));
        let running = matches!(self.convert, ConvertState::Running(_));
        let blocked = !self.blockers.is_empty();
        let ready = loaded && !blocked && !running;

        let label = lang.t(if running {
            Msg::Converting
        } else {
            Msg::Convert
        });
        let mut response = widgets::primary_button(ui, label, ready, running);
        if loaded && blocked {
            response = response.on_hover_text(lang.t(Msg::ConvertDisabled));
        } else if ready {
            response = response.on_hover_text(lang.t(Msg::ChooseWhereToSave));
        }
        self.probe("convert", response.rect);
        if response.clicked() {
            let ctx = ui.ctx().clone();
            self.request_convert(&ctx);
        }

        ui.add_space(12.0);
        self.output_settings(ui);
        self.conversion_result(ui, lang);
    }

    /// The format and the units of the result, side by side, under a small heading.
    fn output_settings(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let before = self.unit;
        widgets::row(
            ui,
            CONTROL_HEIGHT,
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ComboBox::from_id_salt("output_format")
                    .selected_text(self.output_format.name())
                    .width(FORMAT_WIDTH)
                    .show_ui(ui, |ui| {
                        for format in OutputFormat::ALL {
                            ui.selectable_value(&mut self.output_format, *format, format.name());
                        }
                    });
                let rest = ui.available_width();
                ComboBox::from_id_salt("unit")
                    .selected_text(lang.unit(self.unit))
                    .width(rest)
                    .show_ui(ui, |ui| {
                        for unit in LengthUnit::ALL {
                            ui.selectable_value(&mut self.unit, unit, lang.unit(unit));
                        }
                    });
            },
        );
        if self.unit != before {
            self.convert = ConvertState::Idle;
            self.unit_from_file = false; // now it is the user's choice
        }
        ui.add_space(4.0);
        widgets::row(ui, 20.0, Layout::left_to_right(Align::Center), |ui| {
            egui::Sides::new().height(20.0).show(
                ui,
                |ui| widgets::section_label(ui, lang.t(Msg::Output)),
                |ui| {
                    let help = widgets::help_button(ui, lang.t(Msg::Help));
                    self.probe("help", help.rect);
                    output_help(&help, lang, self.output_format);
                },
            );
        });
    }

    /// The result of the last conversion, as a small card above the button.
    fn conversion_result(&self, ui: &mut egui::Ui, lang: Lang) {
        let p = palette(ui);
        let (icon, color, text, notes) = match &self.convert {
            ConvertState::Done(report) => {
                let text = lang.tf(
                    Msg::SavedTo,
                    &[
                        &report.output.display(),
                        &report.faces,
                        &human_size(report.bytes),
                    ],
                );
                // Merged flat faces and curved faces are worth a line of their own
                // (none when every triangle is a face).
                let mut notes: Vec<String> = Vec::new();
                if report.planar_faces > 0 {
                    notes.push(lang.tf(Msg::FlatFaces, &[&report.planar_faces]));
                }
                if report.curved_faces() > 0 {
                    notes.push(lang.tf(Msg::CurvedFaces, &[&report.curved_faces()]));
                }
                // The cavities of a solid are worth a line when there are some (and the number
                // of solids with it: a hollow part is one).
                if report.voids > 0 {
                    notes.push(lang.tf(Msg::SolidsVoids, &[&report.solids, &report.voids]));
                }
                // How far the result is from the vertices of the model, in the unit
                // the file was written in.
                let unit = self.unit.symbol();
                let length = |value: f64| format!("{} {unit}", format_distance(value));
                notes.push(lang.tf(
                    Msg::Deviation,
                    &[
                        &length(report.max_deviation),
                        &length(report.mean_deviation),
                    ],
                ));
                notes.extend(
                    report
                        .warnings
                        .iter()
                        .map(|warning| lang.tf(Msg::NoteLine, &[&lang.warning(warning)])),
                );
                (Icon::Check, p.ok, text, notes)
            }
            ConvertState::Failed(failure) => {
                (Icon::Warning, p.error, failure.text(lang), Vec::new())
            }
            _ => return,
        };
        ui.add_space(10.0);

        // Measure the card first: a frame laid out from the bottom up would not
        // hug the button, an exactly allocated rectangle does.
        let pad = 12.0;
        let width = ui.available_width();
        let painter = ui.painter().clone();
        let mut inner = widgets::status_row_height(&painter, &text, width - 2.0 * pad);
        for note in &notes {
            inner += 4.0 + widgets::bullet_row_height(&painter, note, width - 2.0 * pad);
        }
        // The card grows with its notes (a repair adds one for each thing it did, and a
        // path is long) and the foot is laid out before the body, so a card taller than
        // what the panel can spare would run over the file card at the top: past that
        // height the notes scroll.
        let spare = (ui.available_height() - MIN_BODY_HEIGHT).max(MIN_CARD_HEIGHT);
        let height = (inner + 2.0 * pad).min(spare);
        let scrolls = height < inner + 2.0 * pad;
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        painter.rect(
            rect,
            egui::CornerRadius::same(CONTROL_RADIUS + 4),
            color.gamma_multiply(0.12),
            Stroke::new(1.0, color.gamma_multiply(0.35)),
            egui::StrokeKind::Inside,
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect.shrink(pad))
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                let rows = |ui: &mut egui::Ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    widgets::status_row(ui, icon, color, &text, p.text);
                    for note in &notes {
                        ui.add_space(4.0);
                        widgets::bullet_row(ui, p.text_faint, note, p.text_soft);
                    }
                };
                if scrolls {
                    ScrollArea::vertical()
                        .id_salt("result_notes")
                        .auto_shrink([false, false])
                        .show(ui, rows);
                } else {
                    rows(ui);
                }
            },
        );
    }
}

/// The popover of the question mark: what the output settings are for. It opens
/// under the mark when there is room, above it when there is not (the mark sits near
/// the foot of the window), and closes with a click anywhere else or with Escape.
fn output_help(button: &Response, lang: Lang, format: OutputFormat) {
    let p = Palette::of_context(&button.ctx);
    Popup::from_toggle_button_response(button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .align(RectAlign::BOTTOM_END)
        .gap(8.0)
        .show(|ui| {
            ui.set_width(HELP_WIDTH);
            ui.spacing_mut().item_spacing.y = 4.0;
            let section = |ui: &mut egui::Ui, title: &str, paragraphs: &[&str]| {
                ui.label(RichText::new(title).font(semibold(TEXT_BODY)).color(p.text));
                for paragraph in paragraphs {
                    ui.add(Label::new(
                        RichText::new(*paragraph)
                            .size(TEXT_BODY - 1.0)
                            .color(p.text_soft),
                    ));
                }
            };
            section(ui, format.name(), &[lang.t(Msg::HelpStep)]);
            ui.add_space(8.0);
            section(
                ui,
                lang.t(Msg::Units),
                &[lang.t(Msg::UnitsHelp), lang.t(Msg::UnitsDefault)],
            );
            ui.add_space(8.0);
            section(ui, lang.t(Msg::Convert), &[lang.t(Msg::ChooseWhereToSave)]);
        });
}

/// The measurements of the model as rows of label and value.
fn report_rows(ui: &mut egui::Ui, lang: Lang, report: &MeshReport) {
    let [x, y, z] = report.size();
    let size = format!(
        "{} × {} × {}",
        format_number(x),
        format_number(y),
        format_number(z)
    );
    let yes_no = |value: bool| lang.t(if value { Msg::Yes } else { Msg::No });
    let orientation = lang.t(if report.is_consistently_oriented() {
        Msg::OrientationConsistent
    } else {
        Msg::OrientationInconsistent
    });
    let mut row = |label: Msg, value: &str| widgets::value_row(ui, lang.t(label), value);
    row(Msg::RowTriangles, &report.triangles.to_string());
    row(Msg::RowVertices, &report.vertices.to_string());
    row(Msg::RowBoundingBox, &size);
    row(Msg::RowSurfaceArea, &format_number(report.surface_area));
    row(Msg::RowVolume, &format_number(report.signed_volume));
    row(Msg::RowShells, &report.shells.to_string());
    row(Msg::RowWatertight, yes_no(report.is_closed()));
    row(Msg::RowOrientation, orientation);
}
