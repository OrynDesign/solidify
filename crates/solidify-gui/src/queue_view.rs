// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Drawing the queue (see `queue.rs` for what it is): a card in place of the drop
//! area, with a row for each model, and at its foot what depends on where the batch
//! is:
//!
//! ```text
//! +----------------------------------------------------------------------+
//! | Models: 12                                              [x Close]    |
//! |  o part-1.stl     waiting                                            |
//! |  o bracket.3mf    converting...                                      |
//! |  v gear.obj       Done. Faces: 51. Deviation: up to 3.7e-6 mm.       |
//! |  ! broken.stl     Refused: Boundary edges: 3. The surface has holes. |
//! |  ! twin.ply       Not converted: twin.step already exists            |
//! |                                                                      |
//! |  RESULTS                                          (before)           |
//! |  (o) Next to each model                                              |
//! |  ( ) In a folder   [Choose folder...]  /home/me/out                  |
//! |  Units [millimetres v]   [ ] Replace results that exist              |
//! |  A file that declares its unit keeps it.                             |
//! |  [                        Convert all                              ] |
//! |                                                                      |
//! |  ==========----------   Done: 4 of 12      Cancelling...  (running)  |
//! |  [                          Cancel                                 ] |
//! |                                                                      |
//! |  ====================                                    (at the end) |
//! |  Converted: 9. Refused: 2. Not converted: 1.                         |
//! |  [   Show in folder   ] [                Close                     ] |
//! +----------------------------------------------------------------------+
//! ```
//!
//! The rows scroll (only the ones in view are laid out, so a folder of a thousand
//! models is as light as one of ten). A row that is too long for its line ends in an
//! ellipsis; the whole text is in its tooltip.

use eframe::egui::{
    self, Align, Color32, ComboBox, CornerRadius, CursorIcon, FontId, Layout, Rect, Response,
    ScrollArea, Sense, Spinner, Stroke, StrokeKind, UiBuilder, Vec2, WidgetInfo, WidgetType, pos2,
    vec2,
};
use solidify_core::batch::Status;
use solidify_core::{Error, LengthUnit, format_distance};

use crate::app::{App, file_name, shorten};
use crate::i18n::{Lang, Msg};
use crate::icons::{self, Icon};
use crate::queue::{Counts, Item, Queue, State};
use crate::reveal;
use crate::settings::Os;
use crate::theme::{
    BUTTON_HEIGHT, BUTTON_RADIUS, CONTROL_HEIGHT, CONTROL_RADIUS, INSPECTOR_RADIUS, Palette,
    STAGE_MARGIN, TEXT_BODY, TEXT_SMALL, TEXT_TITLE, semibold,
};
use crate::widgets::{self, palette};

/// The widest the card is.
const CARD_WIDTH: f32 = 760.0;
const CARD_PADDING: f32 = 24.0;
const HEADER_HEIGHT: f32 = 40.0;
/// Height of a row of the list.
const ROW_HEIGHT: f32 = 46.0;
/// Space between the parts of the card.
const GAP: f32 = 12.0;
/// The column of the state icons.
const ICON_SLOT: f32 = 22.0;
const BAR_HEIGHT: f32 = 8.0;
/// Height of a radio button or a tick box.
const CHOICE_HEIGHT: f32 = 26.0;
/// Width of the box of the units.
const UNIT_WIDTH: f32 = 190.0;

/// How a line of a row is coloured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Faint,
    Soft,
    Ok,
    Warn,
    Error,
}

/// What a row says about its model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) text: String,
    pub(crate) tone: Tone,
    /// What the repair and the export had to say, one note each (for the tooltip).
    pub(crate) notes: Vec<String>,
}

/// Why a model was refused or could not be read, on one line, in `lang`.
fn reason(lang: Lang, error: &Error) -> String {
    match error {
        Error::Unsuitable(blockers) => blockers
            .iter()
            .map(|blocker| lang.blocker(blocker))
            .collect::<Vec<_>>()
            .join(" "),
        other => lang.error(other).replace('\n', " "),
    }
}

/// What the row of `item` says, in `lang`.
pub(crate) fn describe(lang: Lang, item: &Item) -> Line {
    let line = |text: String, tone| Line {
        text,
        tone,
        notes: Vec::new(),
    };
    match &item.state {
        State::Waiting => line(lang.t(Msg::QueueWaiting).to_string(), Tone::Faint),
        State::Converting => line(lang.t(Msg::QueueConverting).to_string(), Tone::Soft),
        State::Skipped(_) => {
            let supported: Vec<_> = solidify_core::InputFormat::ALL
                .iter()
                .map(|f| f.name())
                .collect();
            let why = lang.tf(Msg::QueueNotAModel, &[&supported.join(", ")]);
            line(lang.tf(Msg::QueueRefused, &[&why]), Tone::Error)
        }
        State::Stopped => line(
            lang.tf(Msg::QueueRefused, &[&lang.t(Msg::ErrWorkerStopped)]),
            Tone::Error,
        ),
        State::Done(result) => match &result.status {
            Status::Converted => {
                let faces = result.report.as_ref().map_or(0, |r| r.faces);
                let voids = result.report.as_ref().map_or(0, |r| r.voids);
                let deviation = result.report.as_ref().map_or(0.0, |r| r.max_deviation);
                let unit = result.unit.map_or("", |(unit, _)| unit.symbol());
                let length = format!("{} {unit}", format_distance(deviation));
                Line {
                    // A model with cavities says how many (the line of one without is as it was).
                    text: if voids > 0 {
                        lang.tf(Msg::QueueDoneVoids, &[&faces, &voids, &length])
                    } else {
                        lang.tf(Msg::QueueDone, &[&faces, &length])
                    },
                    tone: Tone::Ok,
                    notes: result
                        .warnings
                        .iter()
                        .map(|w| lang.tf(Msg::NoteLine, &[&lang.warning(w)]))
                        .collect(),
                }
            }
            Status::Exists => {
                let exists = lang.tf(Msg::ErrOutputExists, &[&file_name(result.existing_path())]);
                line(lang.tf(Msg::QueueNotConverted, &[&exists]), Tone::Warn)
            }
            Status::Failed(error) => line(
                lang.tf(Msg::QueueRefused, &[&reason(lang, error)]),
                Tone::Error,
            ),
            Status::Cancelled => line(lang.t(Msg::QueueCancelled).to_string(), Tone::Faint),
        },
    }
}

/// The line that sums the batch up once it is over.
pub(crate) fn summary(lang: Lang, counts: &Counts) -> String {
    lang.tf(
        Msg::QueueSummary,
        &[&counts.converted, &counts.refused, &counts.not_converted],
    )
}

fn tone_color(p: &Palette, tone: Tone) -> Color32 {
    match tone {
        Tone::Faint => p.text_faint,
        Tone::Soft => p.text_soft,
        Tone::Ok => p.text_soft,
        Tone::Warn => p.warn,
        Tone::Error => p.error,
    }
}

/// What a click in the card asks for (done after the card is drawn).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Act {
    None,
    Close,
    Start,
    Cancel,
    PickFolder,
    Reveal,
}

impl App {
    /// Draws the queue in the middle of `stage`; `dropping` says that something is
    /// being dragged over the window.
    pub(crate) fn queue_view(&mut self, ui: &mut egui::Ui, stage: Rect, dropping: bool) {
        // The queue is out of `self` while it is drawn, so that what is drawn can
        // change it and `self` (the unit, the probes) at the same time.
        let Some(mut queue) = self.queue.take() else {
            return;
        };
        let (lang, p) = (self.lang, palette(ui));
        let mut act = Act::None;

        let width = CARD_WIDTH
            .min(stage.width() - 2.0 * STAGE_MARGIN)
            .max(300.0);
        let height = (stage.height() - 2.0 * STAGE_MARGIN).max(300.0);
        let card = Rect::from_center_size(stage.center(), vec2(width, height));
        let painter = ui.painter().clone();
        widgets::glass(&painter, p, card, INSPECTOR_RADIUS, 0.0);
        if dropping && !queue.is_running() {
            painter.rect_stroke(
                card,
                CornerRadius::same(INSPECTOR_RADIUS),
                Stroke::new(2.0, p.accent),
                StrokeKind::Inside,
            );
        }
        self.probe("queue", card);

        let inner = card.shrink(CARD_PADDING);
        let header = Rect::from_min_size(inner.min, vec2(inner.width(), HEADER_HEIGHT));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(header)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                egui::Sides::new().height(HEADER_HEIGHT).show(
                    ui,
                    |ui| {
                        let title = lang.tf(Msg::QueueTitle, &[&queue.items.len()]);
                        ui.label(
                            egui::RichText::new(title)
                                .font(semibold(TEXT_TITLE))
                                .color(p.text),
                        );
                    },
                    |ui| {
                        // A batch that is running is not closed, only cancelled.
                        if !queue.is_running() {
                            let close =
                                widgets::tool_button(ui, Icon::Close, lang.t(Msg::QueueClose));
                            self.probe("queue_close", close.rect);
                            if close.clicked() {
                                act = Act::Close;
                            }
                        }
                    },
                );
            },
        );

        let body = Rect::from_min_max(pos2(inner.left(), header.bottom() + GAP), inner.max);
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(body)
                .layout(Layout::bottom_up(Align::Min)),
            |ui| {
                // Bottom up: the foot first, then the rows fill what is left above it.
                self.queue_foot(ui, &mut queue, &mut act);
                ui.add_space(GAP);
                let rows = ui
                    .with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ScrollArea::vertical()
                            .id_salt("queue_rows")
                            .auto_shrink([false, false])
                            .show_rows(ui, ROW_HEIGHT, queue.items.len(), |ui, range| {
                                for item in &queue.items[range] {
                                    draw_row(ui, p, lang, item);
                                }
                            })
                            .inner_rect
                    })
                    .inner;
                self.probe("queue_rows", rows);
            },
        );

        self.queue = Some(queue);
        let ctx = ui.ctx().clone();
        match act {
            Act::None => {}
            Act::Close => self.queue = None,
            Act::Start => self.start_queue(&ctx),
            Act::Cancel => {
                if let Some(queue) = &mut self.queue {
                    queue.cancel();
                }
            }
            Act::PickFolder => self.pick_destination(&ctx),
            Act::Reveal => {
                let now = ctx.input(|i| i.time);
                if let Some(path) = self.reveal_target(now) {
                    reveal::reveal(&path);
                }
            }
        }
    }

    /// The foot of the card, laid out from the bottom up.
    fn queue_foot(&mut self, ui: &mut egui::Ui, queue: &mut Queue, act: &mut Act) {
        let (lang, p) = (self.lang, palette(ui));
        let width = ui.available_width();
        let painter = ui.painter().clone();

        if queue.is_ready() {
            let enabled = queue.can_start();
            let button = widgets::primary_button(ui, lang.t(Msg::QueueConvertAll), enabled, false);
            self.probe("queue_convert", button.rect);
            if button.clicked() {
                *act = Act::Start;
            }
            ui.add_space(GAP);

            // Whether the units and the tick box fit side by side.
            let font = FontId::proportional(TEXT_BODY - 0.5);
            let width_of = |text: &str| {
                painter
                    .layout_no_wrap(text.to_string(), font.clone(), p.text)
                    .size()
                    .x
            };
            let side_by_side = width_of(lang.t(Msg::Units))
                + 8.0
                + UNIT_WIDTH
                + 28.0
                + choice_width(width_of(lang.t(Msg::QueueReplace)))
                <= width;

            let note = widgets::wrapped(
                &painter,
                lang.t(Msg::QueueUnitsKeep),
                FontId::proportional(TEXT_SMALL + 0.5),
                p.text_faint,
                width,
            );
            let (rect, _) = ui.allocate_exact_size(vec2(width, note.size().y), Sense::hover());
            painter.galley(rect.min, note, p.text_faint);
            ui.add_space(6.0);

            if !side_by_side {
                let replace = tick_box(ui, p, queue.overwrite, lang.t(Msg::QueueReplace));
                if replace.clicked() {
                    queue.overwrite = !queue.overwrite;
                }
                ui.add_space(4.0);
            }
            widgets::row(
                ui,
                CONTROL_HEIGHT,
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        egui::RichText::new(lang.t(Msg::Units))
                            .size(TEXT_BODY - 0.5)
                            .color(p.text_soft),
                    );
                    let before = self.unit;
                    ComboBox::from_id_salt("queue_unit")
                        .selected_text(lang.unit(self.unit))
                        .width(UNIT_WIDTH)
                        .show_ui(ui, |ui| {
                            for unit in LengthUnit::ALL {
                                ui.selectable_value(&mut self.unit, unit, lang.unit(unit));
                            }
                        });
                    if self.unit != before {
                        self.unit_from_file = false; // now it is the user's choice
                    }
                    if side_by_side {
                        ui.add_space(20.0);
                        let replace = tick_box(ui, p, queue.overwrite, lang.t(Msg::QueueReplace));
                        if replace.clicked() {
                            queue.overwrite = !queue.overwrite;
                        }
                    }
                },
            );
            ui.add_space(8.0);

            // Where the results go: next to the models, or in one folder. The two
            // choices share a line when they fit, and have a line each when not.
            let one_line = choice_width(width_of(lang.t(Msg::QueueNextToModels)))
                + choice_width(width_of(lang.t(Msg::QueueInFolder)))
                + width_of(lang.t(Msg::QueueChooseFolder))
                + 24.0
                + 3.0 * 10.0
                + 80.0
                <= width;
            if one_line {
                destination_row(ui, p, lang, queue, act, true);
            } else {
                destination_row(ui, p, lang, queue, act, false);
                let next_to = radio(
                    ui,
                    p,
                    queue.destination.is_none(),
                    lang.t(Msg::QueueNextToModels),
                );
                if next_to.clicked() {
                    queue.destination = None;
                }
            }
            ui.add_space(8.0);
            widgets::section_label(ui, lang.t(Msg::QueueResults));
            return;
        }

        let counts = queue.counts();
        if queue.is_running() {
            let cancelling = queue.cancelling();
            let label = lang.t(if cancelling {
                Msg::QueueCancelling
            } else {
                Msg::QueueCancel
            });
            let cancel = secondary_button(ui, p, label, !cancelling, cancelling);
            self.probe("queue_cancel", cancel.rect);
            if cancel.clicked() {
                *act = Act::Cancel;
            }
            ui.add_space(GAP);
            let progress = lang.tf(Msg::QueueProgress, &[&counts.ended, &counts.runnable]);
            widgets::row(ui, 20.0, Layout::left_to_right(Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(progress)
                        .size(TEXT_BODY)
                        .color(p.text_soft),
                );
            });
            ui.add_space(6.0);
            progress_bar(ui, p, counts.ended, counts.runnable);
            return;
        }

        // Over.
        let half = ((width - GAP) / 2.0).max(40.0);
        let (row, _) = ui.allocate_exact_size(vec2(width, BUTTON_HEIGHT), Sense::hover());
        let left = Rect::from_min_size(row.min, vec2(half, BUTTON_HEIGHT));
        let right = Rect::from_min_size(
            pos2(row.min.x + half + GAP, row.min.y),
            vec2(half, BUTTON_HEIGHT),
        );
        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            let show = secondary_button(
                ui,
                p,
                lang.t(reveal::menu_label(Os::current())),
                queue.reveal_target().is_some(),
                false,
            );
            self.probe("queue_show", show.rect);
            if show.clicked() {
                *act = Act::Reveal;
            }
        });
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            let close = widgets::primary_button(ui, lang.t(Msg::QueueClose), true, false);
            self.probe("queue_close_bottom", close.rect);
            if close.clicked() {
                *act = Act::Close;
            }
        });
        ui.add_space(GAP);
        let text = summary(lang, &counts);
        let galley = widgets::wrapped(
            &painter,
            &text,
            FontId::proportional(TEXT_BODY),
            p.text,
            width,
        );
        let (rect, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
        painter.galley(rect.min, galley, p.text);
        ui.add_space(8.0);
        progress_bar(ui, p, counts.ended, counts.runnable);
    }
}

/// The line of the choice of where the results go: "In a folder", the button that
/// chooses it and the folder chosen; with `with_next_to` also "Next to each model"
/// before them.
fn destination_row(
    ui: &mut egui::Ui,
    p: &Palette,
    lang: Lang,
    queue: &mut Queue,
    act: &mut Act,
    with_next_to: bool,
) {
    let painter = ui.painter().clone();
    let folder = queue.destination.clone();
    widgets::row(
        ui,
        CHOICE_HEIGHT + 4.0,
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if with_next_to {
                let next_to = radio(ui, p, folder.is_none(), lang.t(Msg::QueueNextToModels));
                if next_to.clicked() {
                    queue.destination = None;
                }
            }
            let in_folder = radio(ui, p, folder.is_some(), lang.t(Msg::QueueInFolder));
            // Choosing "In a folder" asks which one, unless one was chosen.
            if in_folder.clicked() && folder.is_none() {
                *act = Act::PickFolder;
            }
            let choose = small_button(ui, p, lang.t(Msg::QueueChooseFolder));
            if choose.clicked() {
                *act = Act::PickFolder;
            }
            if let Some(folder) = &folder {
                let room = ui.available_width();
                let name = widgets::truncated(
                    &painter,
                    &shorten(&folder.display().to_string(), 48),
                    FontId::proportional(TEXT_BODY - 1.0),
                    p.text_faint,
                    room,
                );
                let (rect, _) = ui.allocate_exact_size(name.size(), Sense::hover());
                painter.galley(rect.min, name, p.text_faint);
            }
        },
    );
}

/// A bar that is `done` of `total` full.
fn progress_bar(ui: &mut egui::Ui, p: &Palette, done: usize, total: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), BAR_HEIGHT), Sense::hover());
    let radius = CornerRadius::same((BAR_HEIGHT / 2.0) as u8);
    ui.painter().rect_filled(rect, radius, p.field);
    let fraction = if total == 0 {
        1.0
    } else {
        (done as f32 / total as f32).clamp(0.0, 1.0)
    };
    if fraction > 0.0 {
        let filled = Rect::from_min_size(rect.min, vec2(rect.width() * fraction, BAR_HEIGHT));
        ui.painter().rect_filled(filled, radius, p.accent);
    }
}

/// One row of the list: the state, the name, and what became of it.
fn draw_row(ui: &mut egui::Ui, p: &Palette, lang: Lang, item: &Item) {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::hover());
    let painter = ui.painter().clone();
    let line = describe(lang, item);
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, p.hairline),
    );

    let slot = Rect::from_center_size(
        pos2(rect.left() + ICON_SLOT / 2.0 + 2.0, rect.center().y),
        Vec2::splat(18.0),
    );
    match &item.state {
        State::Waiting => {
            painter.circle_stroke(slot.center(), 5.0, Stroke::new(1.5, p.text_faint));
        }
        State::Converting => Spinner::new().size(16.0).color(p.accent).paint_at(ui, slot),
        State::Done(_) if line.tone == Tone::Ok => icons::draw(&painter, Icon::Check, slot, p.ok),
        State::Done(_) if line.tone == Tone::Warn => {
            icons::draw(&painter, Icon::Warning, slot, p.warn);
        }
        State::Done(_) if line.tone == Tone::Faint => {
            painter.hline(
                slot.center().x - 4.0..=slot.center().x + 4.0,
                slot.center().y,
                Stroke::new(1.5, p.text_faint),
            );
        }
        State::Done(_) | State::Skipped(_) | State::Stopped => {
            icons::draw(&painter, Icon::Warning, slot, p.error);
        }
    }

    let left = rect.left() + ICON_SLOT + 14.0;
    let room = (rect.right() - 6.0 - left).max(20.0);
    let name = widgets::truncated(
        &painter,
        &file_name(&item.path),
        semibold(TEXT_BODY),
        p.text,
        room,
    );
    let color = tone_color(p, line.tone);
    let status = widgets::truncated(
        &painter,
        &line.text,
        FontId::proportional(TEXT_SMALL + 0.5),
        color,
        room,
    );
    let block = name.size().y + 2.0 + status.size().y;
    let top = rect.center().y - block / 2.0;
    let status_top = top + name.size().y + 2.0;
    painter.galley(pos2(left, top), name, p.text);
    painter.galley(pos2(left, status_top), status, color);

    let mut tip = format!("{}\n{}", item.path.display(), line.text);
    for note in &line.notes {
        tip.push('\n');
        tip.push_str(note);
    }
    response.on_hover_text(shorten(&tip, 700));
}

/// Width of a radio button or a tick box with a label of this width.
pub(crate) fn choice_width(label: f32) -> f32 {
    16.0 + 8.0 + label + 4.0
}

/// A radio button with its label.
fn radio(ui: &mut egui::Ui, p: &Palette, selected: bool, label: &str) -> Response {
    choice(ui, p, selected, label, true)
}

/// A tick box with its label.
pub(crate) fn tick_box(ui: &mut egui::Ui, p: &Palette, checked: bool, label: &str) -> Response {
    choice(ui, p, checked, label, false)
}

fn choice(ui: &mut egui::Ui, p: &Palette, on: bool, label: &str, round: bool) -> Response {
    let font = FontId::proportional(TEXT_BODY - 0.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, p.text);
    let size = vec2(choice_width(galley.size().x), CHOICE_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, label));
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
    let painter = ui.painter();
    let mark = Rect::from_center_size(pos2(rect.left() + 8.0, rect.center().y), Vec2::splat(16.0));
    let outline = p.text_faint.lerp_to_gamma(p.text_soft, hover);
    if round {
        painter.circle_stroke(mark.center(), 7.5, Stroke::new(1.5, outline));
        if on {
            painter.circle_filled(mark.center(), 4.0, p.accent);
        }
    } else {
        let radius = CornerRadius::same(4);
        if on {
            painter.rect_filled(mark, radius, p.accent);
            icons::draw(painter, Icon::Tick, mark.shrink(2.0), p.on_accent);
        } else {
            painter.rect_stroke(mark, radius, Stroke::new(1.5, outline), StrokeKind::Inside);
        }
    }
    painter.galley(
        pos2(mark.right() + 8.0, rect.center().y - galley.size().y / 2.0),
        galley,
        p.text,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A flat button as wide as its label needs.
pub(crate) fn small_button(ui: &mut egui::Ui, p: &Palette, label: &str) -> Response {
    let font = FontId::proportional(TEXT_BODY - 0.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, p.text);
    let size = vec2(galley.size().x + 24.0, CONTROL_HEIGHT - 4.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(CONTROL_RADIUS),
        p.field.lerp_to_gamma(p.field_hover, hover),
        Stroke::new(1.0, p.hairline),
        StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() / 2.0, galley, p.text);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A button as wide as the space it is given, in the colour of a field: the
/// counterpart of the primary button for what is not the main thing to do.
pub(crate) fn secondary_button(
    ui: &mut egui::Ui,
    p: &Palette,
    label: &str,
    enabled: bool,
    busy: bool,
) -> Response {
    let size = vec2(ui.available_width(), BUTTON_HEIGHT);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        enabled && response.hovered(),
        0.12,
    );
    let painter = ui.painter().clone();
    painter.rect(
        rect,
        CornerRadius::same(BUTTON_RADIUS),
        p.field.lerp_to_gamma(p.field_hover, hover),
        Stroke::new(1.0, p.hairline),
        StrokeKind::Inside,
    );
    // The ring of the keyboard focus, as the main button has it (a button of this kind that has
    // the focus, and the card of `reset_card.rs` gives it to one, must show which).
    if response.has_focus() {
        widgets::focus_ring(&painter, p, rect, BUTTON_RADIUS);
    }
    let color = if enabled { p.text } else { p.text_faint };
    let spinner = if busy { 16.0 + 8.0 } else { 0.0 };
    let galley = widgets::truncated(
        &painter,
        label,
        semibold(TEXT_BODY + 1.0),
        color,
        rect.width() - 24.0 - spinner,
    );
    let left = rect.center().x - (galley.size().x + spinner) / 2.0;
    painter.galley(
        pos2(left + spinner, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    if busy {
        let spot = Rect::from_center_size(pos2(left + 8.0, rect.center().y), Vec2::splat(16.0));
        Spinner::new().size(16.0).color(color).paint_at(ui, spot);
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    //! The queue is drawn without a display, as the rest of the window is (see the
    //! tests of `app.rs`): in every language, in both looks, at the smallest and a
    //! large size, in each state of a batch, with the long names and the long reasons
    //! that real files have. The flows are run with real files and real workers.

    use super::*;
    use crate::app::tests::{
        click_on, context, contrast_of_texts, frame, frame_with, rings, scratch_dir, text_problems,
        wait_for, write_cube,
    };
    use crate::app::{LoadState, Notice};
    use crate::dialogs::{Kind, Outcome};
    use crate::fonts::Cjk;
    use crate::queue::{Force, Skip};
    use eframe::egui::{RawInput, Theme};
    use solidify_core::Blocker;
    use solidify_core::batch::{self, FileResult};
    use std::path::{Path, PathBuf};

    const SMALL: Vec2 = Vec2::new(860.0, 560.0);
    const LARGE: Vec2 = Vec2::new(1100.0, 720.0);

    /// A real conversion of a cube, to build the other results from.
    fn converted(dir: &Path) -> FileResult {
        let model = write_cube(dir, "converted.stl");
        batch::convert_file(
            &model,
            &dir.join("converted.step"),
            &batch::Options::default(),
        )
    }

    /// One row of every state, with names and reasons as long as real ones.
    fn sample_items(dir: &Path) -> Vec<Item> {
        let good = converted(dir);
        assert!(matches!(good.status, Status::Converted));
        let with = |name: &str, status: Status| {
            let mut result = good.clone();
            result.input = PathBuf::from(name);
            result.output = PathBuf::from(name).with_extension("step");
            result.status = status;
            if !matches!(result.status, Status::Converted) {
                result.report = None;
            }
            State::Done(Box::new(result))
        };
        let long = "a-rather-long-name-of-a-part-exported-from-a-cad-program-v12-final-final.stl";
        let items = vec![
            (long, State::Waiting),
            ("bracket.3mf", State::Converting),
            ("gear.obj", with("gear.obj", Status::Converted)),
            (
                "broken.stl",
                with(
                    "broken.stl",
                    Status::Failed(Error::Unsuitable(vec![
                        Blocker::BoundaryEdges(1234),
                        Blocker::InwardShells {
                            inward: 3,
                            total: 8,
                        },
                        Blocker::Topology("a long detail of what failed inside".into()),
                    ])),
                ),
            ),
            ("twin.ply", with("twin.ply", Status::Exists)),
            (
                "two.obj",
                with(
                    "two.obj",
                    Status::Failed(Error::SeveralObjects {
                        format: solidify_core::InputFormat::Obj,
                        found: 2,
                    }),
                ),
            ),
            (
                "junk.stl",
                with(
                    "junk.stl",
                    Status::Failed(Error::invalid(
                        solidify_core::InputFormat::Stl,
                        "unexpected end of file at line 12",
                    )),
                ),
            ),
            ("late.stl", with("late.stl", Status::Cancelled)),
            ("notes.txt", State::Skipped(Skip::NotAModel)),
            ("lost.stl", State::Stopped),
        ];
        items
            .into_iter()
            .map(|(name, state)| Item {
                path: dir.join(name),
                state,
            })
            .collect()
    }

    fn app_with(lang: Lang, items: Vec<Item>, phase: Force) -> App {
        let mut queue = Queue::new(items);
        queue.force(phase);
        App {
            lang,
            queue: Some(queue),
            ..App::default()
        }
    }

    #[test]
    fn every_text_of_the_queue_reads_on_what_is_under_it_in_both_looks() {
        // The check boxes, the progress bar and the tones of the rows (ok, warning, error) in each
        // phase of a batch: what the audit of `app.rs` measures on the other screens.
        let dir = scratch_dir("queue_contrast");
        let items = sample_items(&dir);
        let mut all = Vec::new();
        for theme in [Theme::Dark, Theme::Light] {
            for (phase, name) in [
                (Force::Ready, "queue ready"),
                (Force::Running { cancelling: false }, "queue running"),
                (Force::Finished, "queue finished"),
            ] {
                let mut app = app_with(Lang::English, items.clone(), phase);
                all.extend(contrast_of_texts(
                    name,
                    theme,
                    &mut app,
                    LARGE,
                    &|_: usize, _: &mut RawInput| {},
                    None,
                ));
            }
        }
        assert!(all.len() > 150, "only {} texts were looked at", all.len());
        let failures: Vec<String> = all
            .iter()
            .filter(|(ratio, limit, _)| ratio < limit)
            .map(|(ratio, limit, what)| format!("{ratio:.2} : 1, wanted {limit}  {what}"))
            .collect();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_row_says_what_became_of_its_model_in_every_language() {
        let dir = scratch_dir("queue_rows");
        let items = sample_items(&dir);
        for &lang in Lang::ALL {
            for item in &items {
                let line = describe(lang, item);
                assert!(!line.text.is_empty());
                assert!(!line.text.contains(['{', '}']), "{lang:?}: {}", line.text);
                assert!(!line.text.contains('\n'), "{lang:?}: one line per row");
                for note in &line.notes {
                    assert!(!note.contains(['{', '}']), "{lang:?}: {note}");
                }
            }
        }
        // In English, what each one says.
        let text = |i: usize| describe(Lang::English, &items[i]);
        assert_eq!(text(0).text, "waiting");
        assert_eq!(text(1).text, "converting...");
        assert_eq!(
            (text(2).text.as_str(), text(2).tone),
            ("Done. Faces: 6. Deviation: up to 0 mm.", Tone::Ok)
        );
        let refused = text(3);
        assert_eq!(refused.tone, Tone::Error);
        assert!(refused.text.starts_with("Refused: Boundary edges: 1234."));
        assert!(
            refused
                .text
                .contains("Shells facing inwards that lie inside no solid: 3 of 8.")
        );
        assert!(refused.text.contains("a long detail of what failed inside"));
        assert_eq!(
            (text(4).text.as_str(), text(4).tone),
            ("Not converted: twin.step already exists", Tone::Warn)
        );
        assert!(text(5).text.contains("several objects (found: 2)"));
        assert!(
            text(6)
                .text
                .starts_with("Refused: This is not a valid STL file")
        );
        assert_eq!(text(7).text, "cancelled");
        assert!(
            text(8)
                .text
                .starts_with("Refused: not a supported model file (supported: STL, 3MF, OBJ, PLY)")
        );
        assert!(text(9).text.starts_with("Refused: The background task"));
        // The unit of a converted file is the one it was written in.
        let mut inches = items[2].clone();
        if let State::Done(result) = &mut inches.state {
            result.unit = Some((LengthUnit::Inch, batch::UnitSource::Declared));
            result
                .warnings
                .push(solidify_core::Warning::FlippedTriangles(4));
        }
        let line = describe(Lang::English, &inches);
        assert!(line.text.ends_with(" in."), "{}", line.text);
        assert_eq!(line.notes.len(), 1);
        assert!(line.notes[0].starts_with("Note: Repair:"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_summary_names_the_three_counts() {
        let counts = Counts {
            rows: 12,
            runnable: 11,
            ended: 11,
            converted: 9,
            refused: 2,
            not_converted: 1,
        };
        assert_eq!(
            summary(Lang::English, &counts),
            "Converted: 9. Refused: 2. Not converted: 1."
        );
        for &lang in Lang::ALL {
            let text = summary(lang, &counts);
            assert!(
                text.contains('9') && text.contains('2') && text.contains('1'),
                "{text}"
            );
            assert!(!text.contains('{'));
        }
    }

    #[test]
    fn a_model_with_cavities_says_how_many_on_its_row_in_every_language() {
        let dir = scratch_dir("queue_voids");
        let items = sample_items(&dir);
        let mut hollow = items[2].clone();
        if let State::Done(result) = &mut hollow.state {
            result
                .report
                .as_mut()
                .expect("a converted model has its report")
                .voids = 2;
        }
        assert_eq!(
            describe(Lang::English, &hollow).text,
            "Done. Faces: 6. Voids: 2. Deviation: up to 0 mm."
        );
        // Without cavities the row is what it was.
        assert_eq!(
            describe(Lang::English, &items[2]).text,
            "Done. Faces: 6. Deviation: up to 0 mm."
        );
        for &lang in Lang::ALL {
            let line = describe(lang, &hollow);
            assert!(!line.text.contains(['{', '}']), "{lang:?}: {}", line.text);
            assert!(line.text.contains('2'), "{lang:?}: {}", line.text);
            assert_ne!(line.text, describe(lang, &items[2]).text, "{lang:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_queue_fits_in_every_language_in_every_state_and_size() {
        let dir = scratch_dir("queue_fit");
        let items = sample_items(&dir);
        let mut failures = Vec::new();
        for &lang in Lang::ALL {
            let ctx = context(Theme::Light, Cjk::first_for(lang));
            // The window is never narrower than SMALL; the narrow one is for the card
            // that has to give way to what the window allows.
            for size in [SMALL, LARGE, Vec2::new(620.0, 560.0)] {
                for (name, phase) in [
                    ("ready", Force::Ready),
                    ("running", Force::Running { cancelling: false }),
                    ("cancelling", Force::Running { cancelling: true }),
                    ("finished", Force::Finished),
                ] {
                    let mut app = app_with(lang, items.clone(), phase);
                    // A folder chosen for the results, with a long name.
                    if let Some(queue) = &mut app.queue {
                        queue.destination = Some(PathBuf::from(
                            "/home/someone/projects/a-folder-with-a-long-name/results/2026",
                        ));
                    }
                    frame(&ctx, &mut app, size, 0.0);
                    let out = frame(&ctx, &mut app, size, 0.5);
                    for problem in text_problems(&out) {
                        failures.push(format!("{lang:?} {name} {size:?}: {problem}"));
                    }
                    // The pieces are where they should be.
                    let probe =
                        |what: &str| app.probes.iter().find(|(n, _)| *n == what).map(|(_, r)| *r);
                    let card = probe("queue").unwrap();
                    let rows = probe("queue_rows").unwrap();
                    if !card.contains_rect(rows) {
                        failures.push(format!("{lang:?} {name} {size:?}: rows outside the card"));
                    }
                    if rows.height() < 2.0 * ROW_HEIGHT {
                        failures.push(format!(
                            "{lang:?} {name} {size:?}: the rows have only {} points",
                            rows.height()
                        ));
                    }
                    let button = match name {
                        "ready" => probe("queue_convert"),
                        "finished" => probe("queue_close_bottom"),
                        _ => probe("queue_cancel"),
                    }
                    .unwrap_or_else(|| panic!("{name}: no main button"));
                    if !card.contains_rect(button) || button.top() < rows.bottom() {
                        failures.push(format!(
                            "{lang:?} {name} {size:?}: button {button:?} rows {rows:?} card {card:?}"
                        ));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_queue_draws_in_both_looks_and_a_thousand_rows_are_not_all_laid_out() {
        let dir = scratch_dir("queue_many");
        let many: Vec<Item> = (0..1000)
            .map(|k| Item {
                path: dir.join(format!("part-{k:04}.stl")),
                state: State::Waiting,
            })
            .collect();
        for theme in [Theme::Light, Theme::Dark] {
            let ctx = context(theme, Cjk::Chinese);
            let mut app = app_with(Lang::English, many.clone(), Force::Ready);
            frame(&ctx, &mut app, SMALL, 0.0);
            let out = frame(&ctx, &mut app, SMALL, 0.5);
            let shown = crate::app::tests::texts(&out)
                .iter()
                .filter(|(_, _, text)| text.starts_with("part-"))
                .count();
            assert!(
                (1..=40).contains(&shown),
                "{shown} names laid out for a thousand rows"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A frame with files dropped on the window.
    fn drop_on(ctx: &egui::Context, app: &mut App, time: f64, paths: &[&Path]) {
        let paths: Vec<PathBuf> = paths.iter().map(|p| p.to_path_buf()).collect();
        frame_with(ctx, app, SMALL, time, |input: &mut RawInput| {
            for path in paths {
                input.dropped_files.push(egui::DroppedFile {
                    path: Some(path),
                    ..Default::default()
                });
            }
        });
    }

    #[test]
    fn several_files_or_a_folder_with_several_models_open_the_queue_and_one_file_does_not() {
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let dir = scratch_dir("queue_drop");
        let a = write_cube(&dir, "a.stl");
        let b = write_cube(&dir, "b.stl");
        std::fs::create_dir_all(dir.join("many")).unwrap();
        std::fs::create_dir_all(dir.join("one")).unwrap();
        let c = write_cube(&dir.join("many"), "c.stl");
        write_cube(&dir.join("many"), "d.stl");
        write_cube(&dir.join("one"), "only.stl");
        std::fs::create_dir_all(dir.join("none/sub")).unwrap();
        write_cube(&dir.join("none/sub"), "deep.stl");
        let notes = dir.join("notes.txt");
        std::fs::write(&notes, "hi").unwrap();
        let mut app = App::default();

        // Two files: a queue, and no single model.
        drop_on(&ctx, &mut app, 0.0, &[&a, &b]);
        assert_eq!(app.queue.as_ref().map(|q| q.items.len()), Some(2));
        assert!(app.input.is_none() && matches!(app.load, LoadState::Idle));
        assert!(app.queue.as_ref().is_some_and(Queue::is_ready));

        // One file: the queue gives way to the model, as before.
        drop_on(&ctx, &mut app, 0.1, &[&c]);
        assert!(app.queue.is_none());
        assert_eq!(app.input.as_deref(), Some(c.as_path()));
        wait_for(&ctx, &mut app, SMALL, 1.0, |a| {
            matches!(a.load, LoadState::Loaded(_))
        });

        // A folder with several models: a queue of them, the model closed.
        drop_on(&ctx, &mut app, 2.0, &[&dir.join("many")]);
        assert_eq!(app.queue.as_ref().map(|q| q.items.len()), Some(2));
        assert!(app.input.is_none() && matches!(app.load, LoadState::Idle));

        // A folder with one model is that model.
        drop_on(&ctx, &mut app, 3.0, &[&dir.join("one")]);
        assert!(app.queue.is_none());
        assert_eq!(
            app.input.as_deref(),
            Some(dir.join("one/only.stl").as_path())
        );
        assert!(app.notice.is_none());

        // A folder with none says so, and says that the subfolders are not taken;
        // what was open stays open.
        drop_on(&ctx, &mut app, 4.0, &[&dir.join("none")]);
        assert!(matches!(app.notice, Some(Notice::NoModels(_))));
        assert!(app.queue.is_none());
        assert_eq!(
            app.input.as_deref(),
            Some(dir.join("one/only.stl").as_path())
        );
        let text = app.notice.as_ref().unwrap().text(Lang::English);
        assert!(
            text.contains("none") && text.contains("subfolders"),
            "{text}"
        );

        // A file that is not a model next to two that are: a refused row.
        drop_on(&ctx, &mut app, 5.0, &[&a, &notes, &b]);
        let queue = app.queue.as_ref().expect("a queue");
        assert_eq!(queue.items.len(), 3);
        assert!(matches!(
            queue.items[1].state,
            State::Skipped(Skip::NotAModel)
        ));
        assert!(app.notice.is_none());

        // A file that is not a model, alone: the note of old, nothing else changes.
        app.queue = None;
        drop_on(&ctx, &mut app, 6.0, &[&notes]);
        assert!(matches!(app.notice, Some(Notice::Unsupported(_))));
        assert!(app.queue.is_none());

        // Several that are not models: the note, no queue.
        app.notice = None;
        drop_on(&ctx, &mut app, 7.0, &[&notes, &dir.join("missing.dxf")]);
        assert!(matches!(app.notice, Some(Notice::Unsupported(_))));
        assert!(app.queue.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn several_files_chosen_in_the_import_dialog_open_the_queue() {
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let dir = scratch_dir("queue_import");
        let files = vec![write_cube(&dir, "a.stl"), write_cube(&dir, "b.stl")];
        let mut app = App::default();
        app.dialog_done(&ctx, Kind::Open, Outcome::Paths(Some(files.clone())));
        assert_eq!(app.queue.as_ref().map(|q| q.items.len()), Some(2));

        // One chosen file is the model, a cancelled dialog changes nothing.
        let mut app = App::default();
        app.dialog_done(&ctx, Kind::Open, Outcome::Paths(Some(files[..1].to_vec())));
        assert!(app.queue.is_none());
        assert_eq!(app.input.as_deref(), Some(files[0].as_path()));
        app.dialog_done(&ctx, Kind::Open, Outcome::Paths(None));
        assert_eq!(app.input.as_deref(), Some(files[0].as_path()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn convert_all_runs_every_row_and_the_end_screen_closes_the_queue() {
        let dir = scratch_dir("queue_run");
        let files: Vec<PathBuf> = ["a.stl", "b.stl", "c.stl"]
            .iter()
            .map(|n| write_cube(&dir, n))
            .collect();
        std::fs::write(dir.join("c.step"), "mine").unwrap();
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let mut app = App::default();
        app.accept_many(&ctx, files);
        for t in [0.0, 0.1, 0.2] {
            frame(&ctx, &mut app, SMALL, t);
        }

        // Convert all.
        let (ctx, _) = click_on(Theme::Dark, &mut app, SMALL, "queue_convert");
        wait_for(&ctx, &mut app, SMALL, 10.0, |a| {
            a.queue.as_ref().is_some_and(Queue::is_finished)
        });
        assert!(dir.join("a.step").is_file() && dir.join("b.step").is_file());
        assert_eq!(std::fs::read(dir.join("c.step")).unwrap(), b"mine");
        let queue = app.queue.as_ref().unwrap();
        let counts = queue.counts();
        assert_eq!((counts.converted, counts.not_converted), (2, 1));

        // The end screen has the buttons, the second closes the queue; while it ran
        // the menus did not offer to leave.
        for t in [20.0, 20.1, 20.2] {
            frame(&ctx, &mut app, SMALL, t);
        }
        for name in ["queue_show", "queue_close_bottom"] {
            assert!(app.probes.iter().any(|(n, _)| *n == name), "{name}");
        }
        click_on(Theme::Dark, &mut app, SMALL, "queue_close_bottom");
        assert!(app.queue.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_running_queue_ignores_drops_and_cannot_be_closed_or_left() {
        let dir = scratch_dir("queue_busy");
        let a = write_cube(&dir, "a.stl");
        let b = write_cube(&dir, "b.stl");
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let mut app = app_with(
            Lang::English,
            sample_items(&dir),
            Force::Running { cancelling: false },
        );
        let before = app.queue.as_ref().unwrap().items.len();

        drop_on(&ctx, &mut app, 0.0, &[&a, &b]);
        drop_on(&ctx, &mut app, 0.1, &[&a]);
        assert_eq!(app.queue.as_ref().map(|q| q.items.len()), Some(before));
        assert!(app.input.is_none());
        app.close_model();
        assert!(
            app.queue.is_some(),
            "a running queue is cancelled, not closed"
        );
        let rows = app.menu_rows(0.0, &["File"]);
        let enabled = |label: &str| {
            rows.iter()
                .find(|r| r.label == label)
                .unwrap_or_else(|| panic!("no {label}"))
                .enabled
        };
        assert!(!enabled("Import...") && !enabled("Close model") && !enabled("Exit"));
        // The shortcut of a Mac does not open the dialog either.
        app.pick_file(&ctx);
        assert!(app.dialog.is_none());

        // Once it is over, everything is back.
        app.queue.as_mut().unwrap().force(Force::Finished);
        let rows = app.menu_rows(0.0, &["File"]);
        let enabled = |label: &str| rows.iter().find(|r| r.label == label).unwrap().enabled;
        assert!(enabled("Import...") && enabled("Close model") && enabled("Exit"));
        assert!(!enabled("Export as STEP..."));
        app.close_model();
        assert!(app.queue.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_running_queue_is_not_abandoned_by_a_recent_file() {
        use crate::app::tests::{click_in, texts};
        let dir = scratch_dir("queue_recent");
        let there = write_cube(&dir, "there.stl");
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let mut app = app_with(
            Lang::English,
            sample_items(&dir),
            Force::Running { cancelling: false },
        );
        app.recent = vec![there];
        let rows_before = app.queue.as_ref().unwrap().items.len();

        // A click on the recent model, through the real menu, leaves the queue where it
        // was: opening the model would drop the queue, whose workers would go on writing
        // files that nothing shows and nothing can cancel.
        frame(&ctx, &mut app, LARGE, 0.0);
        frame(&ctx, &mut app, LARGE, 0.1);
        let file = app
            .probes
            .iter()
            .find(|(n, _)| *n == "menu_file")
            .unwrap()
            .1
            .center();
        let out = click_in(&ctx, &mut app, LARGE, file, 1.0);
        let recent = texts(&out)
            .into_iter()
            .find(|t| t.2.trim() == "Open Recent")
            .expect("Open Recent is in the File menu")
            .0
            .center();
        let out = click_in(&ctx, &mut app, LARGE, recent, 2.0);
        let entry = texts(&out)
            .into_iter()
            .find(|t| t.2.trim() == "there.stl")
            .expect("the file is listed")
            .0
            .center();
        click_in(&ctx, &mut app, LARGE, entry, 3.0);
        let queue = app.queue.as_ref().expect("the queue is still there");
        assert!(queue.is_running());
        assert_eq!(queue.items.len(), rows_before);
        assert!(app.input.is_none());
        assert!(matches!(app.load, LoadState::Idle));

        // The entry is greyed while the queue runs, and back once it is over.
        let enabled = |app: &mut App| {
            let rows = app.menu_rows(0.0, &["File", "Open Recent"]);
            rows.iter()
                .find(|r| r.label == "there.stl")
                .unwrap()
                .enabled
        };
        assert!(!enabled(&mut app));
        app.queue.as_mut().unwrap().force(Force::Finished);
        assert!(enabled(&mut app));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_folder_for_the_results_comes_from_its_dialog_and_a_missing_dialog_says_so() {
        let dir = scratch_dir("queue_dest");
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let items = sample_items(&dir);
        let mut app = app_with(Lang::English, items, Force::Ready);
        let out = dir.join("results");
        app.dialog_done(&ctx, Kind::Destination, Outcome::Path(Some(out.clone())));
        assert_eq!(
            app.queue.as_ref().unwrap().destination.as_deref(),
            Some(out.as_path())
        );
        // It is shown in the card.
        frame(&ctx, &mut app, SMALL, 0.0);
        let shown = crate::app::tests::texts(&frame(&ctx, &mut app, SMALL, 0.5));
        assert!(shown.iter().any(|(_, _, t)| t.contains("results")));

        // Cancelled: nothing changes. No dialog at all: a note, the models' own folders.
        app.dialog_done(&ctx, Kind::Destination, Outcome::Path(None));
        assert_eq!(
            app.queue.as_ref().unwrap().destination.as_deref(),
            Some(out.as_path())
        );
        app.queue.as_mut().unwrap().destination = None;
        app.dialog_done(&ctx, Kind::Destination, Outcome::Unavailable);
        assert!(matches!(app.notice, Some(Notice::NoFolderDialog)));
        assert!(app.queue.as_ref().unwrap().destination.is_none());

        // The folder cannot be changed while the batch runs.
        app.queue
            .as_mut()
            .unwrap()
            .force(Force::Running { cancelling: false });
        app.dialog_done(&ctx, Kind::Destination, Outcome::Path(Some(dir.clone())));
        assert!(app.queue.as_ref().unwrap().destination.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_notices_of_the_queue_fit_in_every_language() {
        let mut failures = Vec::new();
        for &lang in Lang::ALL {
            let ctx = context(Theme::Dark, Cjk::first_for(lang));
            for size in [SMALL, LARGE] {
                for notice in [
                    Notice::NoModels("a-folder-with-a-rather-long-name".into()),
                    Notice::NoFolderDialog,
                ] {
                    let name = format!("{:?}", std::mem::discriminant(&notice));
                    let mut welcome = App {
                        lang,
                        notice: Some(match &notice {
                            Notice::NoModels(n) => Notice::NoModels(n.clone()),
                            _ => Notice::NoFolderDialog,
                        }),
                        ..App::default()
                    };
                    let mut queue = app_with(lang, Vec::new(), Force::Ready);
                    queue.notice = Some(notice);
                    for (state, app) in [("welcome", &mut welcome), ("queue", &mut queue)] {
                        frame(&ctx, app, size, 0.0);
                        let out = frame(&ctx, app, size, 0.5);
                        for problem in text_problems(&out) {
                            failures.push(format!("{lang:?} {state} {name} {size:?}: {problem}"));
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn a_secondary_button_that_has_the_keyboard_focus_wears_the_ring_of_the_main_one() {
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let p = Palette::of_context(&ctx);
        let mut button = Rect::NOTHING;
        let mut draw = |time: f64, ask_for_focus: bool| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, SMALL)),
                time: Some(time),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                let response = secondary_button(ui, p, "Cancel", true, false);
                if ask_for_focus {
                    response.request_focus();
                }
                button = response.rect;
            })
        };
        // The first frame installs the fonts: look at the second, and at the one after the
        // keyboard was given to the button.
        draw(0.0, false);
        let before = draw(0.1, false);
        assert!(rings(&before, p).is_empty(), "no ring without the focus");
        draw(0.2, true);
        let after = draw(0.3, false);
        assert_eq!(
            rings(&after, p),
            [button.expand(3.0)],
            "the ring is drawn around the button that has the focus"
        );
    }
}
