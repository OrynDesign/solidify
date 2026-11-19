// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The card of the Help menu's window: report a problem, send a request or feedback.
//!
//! A modal card over the stage (the dimmed area ignores clicks; Escape or the close button
//! closes it), in the manner of the queue's card. The body scrolls, with a bar that is always
//! there when something is below the fold (the card is small at 860 x 560); the text box has a
//! height of its own and scrolls too; the foot, with what the program promises or what the
//! last action did and the buttons, does not.
//!
//! ```text
//! +----------------------------------------------------------------------+
//! | Report a problem                                         [x Close]   |
//! |  [ Problem with a model | Request for a feature | Other feedback ]   |
//! |  WHAT WENT WRONG                                      [ Clear text ] |
//! |  +----------------------------------------------------------------+  |
//! |  | the text of the person                                         |  |
//! |  +----------------------------------------------------------------+  |
//! |  Input file type [STL v]        Output file type [STEP v]            |
//! |  Operating system [Windows 11 Pro 23H2 (build 22631.4460), x86_64 ]  |
//! |  ATTACH, IF YOU WANT                                                 |
//! |  [ ] The model (STL, 12.4 MB)       [ ] The result (STEP, 1.3 MB)    |
//! |  [x] Add technical details                                           |
//! |  Solidify sends nothing by itself. ...                               |
//! |  [                    Open the issue page                          ] |
//! |  [   Preview   ] [   Copy report   ] [   Save bundle...   ]          |
//! +----------------------------------------------------------------------+
//! ```
//!
//! *Preview* shows, in place of the fields, the text that would leave the computer, the size
//! of the address and what the zip would hold. What a click asks for is returned as an
//! [`Act`] and done after the card is drawn.

use std::path::PathBuf;

use eframe::egui::{
    self, Align, Color32, ComboBox, FontId, Key, Label, Layout, Modifiers, RichText, ScrollArea,
    Sense, Spinner, TextEdit, UiBuilder, pos2, style::ScrollStyle, vec2,
};
use solidify_core::{OutputFormat, human_size};

use super::bundle::{self, Unavailable};
use super::destination::{
    ATTACHMENT_LIMIT, ISSUES_URL, MAX_FILE, MAX_TEXT_CHARS, PRIVATE_EMAIL, URL_BUDGET,
};
use super::report::{InputType, Kind, OutputType, Report, ReportInput, render};
use super::scrub::looks_private;
use super::url::{self, Address};
use super::{Feedback, Note, Page};
use crate::app::{App, file_name};
use crate::i18n::{Lang, Msg};
use crate::icons::Icon;
use crate::queue_view::{choice_width, secondary_button, small_button, tick_box};
use crate::reveal;
use crate::settings::Os;
use crate::theme::{
    BUTTON_HEIGHT, INSPECTOR_RADIUS, Palette, STAGE_MARGIN, TEXT_BODY, TEXT_SMALL, TEXT_TITLE,
    semibold,
};
use crate::widgets::{self, palette};

/// What the body of the card keeps when the notes of the foot are long (a small window, a
/// note of the last action on top of the promise): the notes scroll in what is left.
const MIN_BODY_HEIGHT: f32 = 110.0;
/// The least that the notes of the foot are given.
const MIN_NOTES_HEIGHT: f32 = 48.0;
/// The tallest the box of the text is (about nine lines) before it scrolls inside the body:
/// 6,000 characters of prose are 1,800 points, and the body of the card at 860 x 560 has 245.
const TEXT_BOX_MAX_HEIGHT: f32 = 190.0;
/// The widest the card is.
const CARD_WIDTH: f32 = 640.0;
/// The tallest the card is.
const CARD_MAX_HEIGHT: f32 = 700.0;
const CARD_PADDING: f32 = 24.0;
const HEADER_HEIGHT: f32 = 40.0;
/// Space between the parts of the card.
const GAP: f32 = 12.0;

/// What a click in the card asks for (done after the card is drawn).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Act {
    None,
    Close,
    Page(Page),
    Copy,
    Open,
    Save,
    ChooseFile,
    Reveal(PathBuf),
}

/// A file that could go in the zip: what it is called for the person and whether it can.
struct Attach {
    label: String,
    path: Option<PathBuf>,
    size: Result<u64, Unavailable>,
}

impl Attach {
    fn of(path: &std::path::Path, label: String) -> Self {
        Attach {
            label,
            path: Some(path.to_path_buf()),
            size: bundle::attachable(path),
        }
    }

    fn usable(&self) -> bool {
        self.size.is_ok()
    }
}

/// The model and the result that a report could attach: what the sizes were when they were
/// asked of the disk (when the card opens, when the files change and after each action).
pub(crate) struct Sources {
    model: Option<Attach>,
    result: Option<Attach>,
}

/// The model and the result that [`Sources`] were read for.
pub(crate) type SourcesKey = (Option<PathBuf>, Option<PathBuf>);

impl Sources {
    /// Asks the disk for the sizes of the two files (the result is `None` for a model that is
    /// not the one it belongs to, see `App::result_path_for`).
    pub(crate) fn read((model, result): SourcesKey) -> Sources {
        Sources {
            model: model
                .as_deref()
                .map(|path| Attach::of(path, type_label(path))),
            result: result
                .as_deref()
                .map(|path| Attach::of(path, OutputFormat::ALL[0].name().to_string())),
        }
    }

    pub(crate) fn model_usable(&self) -> bool {
        self.model.as_ref().is_some_and(Attach::usable)
    }

    pub(crate) fn result_usable(&self) -> bool {
        self.result.as_ref().is_some_and(Attach::usable)
    }
}

/// What the text holds that the fonts cannot draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Boxes {
    /// Everything has a glyph.
    None,
    /// Some letters will be drawn as empty boxes (Arabic, Thai, a rare symbol...).
    Other,
    /// Some Chinese or Japanese characters will be (the fonts have a few hundred of them).
    Cjk,
}

/// What the card works out from its state and keeps until that changes (see `mod.rs`): the
/// report, the address that carries it, whether the person's text looks private and which of
/// its characters have no glyph.
pub(crate) struct Derived {
    /// What this was made from.
    input: ReportInput,
    lang: Lang,
    pub(super) report: Report,
    pub(super) address: Address,
    private: bool,
    boxes: Boxes,
    /// The length of the text in characters.
    chars: usize,
}

impl Derived {
    /// Works everything out for `input` (the text of the report and of the address, the check
    /// for paths and the check of the glyphs).
    fn make(ctx: &egui::Context, input: ReportInput, lang: Lang) -> Derived {
        let report = render(&input);
        let address = url::address(
            ISSUES_URL,
            &report.title,
            &report.text,
            &report.cuts,
            URL_BUDGET,
        );
        Derived {
            private: looks_private(&input.text),
            boxes: boxes_in(ctx, &input.text),
            chars: input.text.chars().count(),
            report,
            address,
            input,
            lang,
        }
    }
}

/// The path and the size of a file that is wanted in the zip and can go in it.
fn wanted(wanted: bool, attach: &Option<Attach>) -> Option<(&std::path::Path, u64)> {
    let attach = attach.as_ref().filter(|_| wanted)?;
    Some((attach.path.as_deref()?, *attach.size.as_ref().ok()?))
}

/// Whether a character is drawn, as opposed to being a space, a line break or a mark that
/// has no shape of its own.
fn has_shape(c: char) -> bool {
    !c.is_whitespace()
        && !c.is_control()
        && !matches!(c,
            '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{feff}' | '\u{fe00}'..='\u{fe0f}')
}

/// Which of the characters of `text` the fonts of the box have no glyph for.
fn boxes_in(ctx: &egui::Context, text: &str) -> Boxes {
    let font = FontId::proportional(TEXT_BODY);
    ctx.fonts_mut(|fonts| {
        let mut found = Boxes::None;
        let mut asked = std::collections::HashSet::new();
        for c in text.chars().filter(|&c| has_shape(c)) {
            // Printable ASCII and Latin-1 are in the fonts of the window; the others are asked
            // once each (a text of six thousand characters has a few hundred different ones).
            if (c as u32) < 0x100 || !asked.insert(c) || fonts.has_glyph(&font, c) {
                continue;
            }
            if c as u32 >= 0x2E80 {
                return Boxes::Cjk;
            }
            found = Boxes::Other;
        }
        found
    })
}

/// The name of a file type for the person: the format, or the extension of the file.
fn type_label(path: &std::path::Path) -> String {
    match InputType::from_path(path) {
        InputType::Format(format) => format.name().to_string(),
        InputType::Other => path
            .extension()
            .map(|extension| extension.to_string_lossy().to_uppercase())
            .filter(|extension| !extension.is_empty() && extension.chars().count() <= 5)
            .unwrap_or_else(|| "?".to_string()),
    }
}

fn input_name(lang: Lang, input: InputType) -> &'static str {
    match input {
        InputType::Format(format) => format.name(),
        InputType::Other => lang.t(Msg::FbTypeOther),
    }
}

fn output_name(lang: Lang, output: OutputType) -> &'static str {
    match output {
        OutputType::Format(format) => format.name(),
        OutputType::None => lang.t(Msg::FbTypeNone),
        OutputType::Other => lang.t(Msg::FbTypeOther),
    }
}

/// How a note at the foot of the card is coloured.
#[derive(Clone, Copy)]
enum Tone {
    Soft,
    Ok,
    Warn,
    Error,
}

/// A line at the foot of the card, in the order it is read.
enum Line {
    /// A sentence.
    Text(String, Tone),
    /// A sentence with a spinner before it.
    Busy(String),
    /// The plain address of the issue page, for the person to select.
    Address,
    /// The button that shows the zip in the file manager.
    Reveal(PathBuf),
}

fn tone_color(p: &Palette, tone: Tone) -> Color32 {
    match tone {
        Tone::Soft => p.text_soft,
        Tone::Ok => p.ok,
        Tone::Warn => p.warn,
        Tone::Error => p.error,
    }
}

/// A text that wraps within the available width.
fn paragraph(ui: &mut egui::Ui, text: &str, size: f32, color: Color32) {
    let width = ui.available_width();
    let painter = ui.painter().clone();
    let galley = widgets::wrapped(&painter, text, FontId::proportional(size), color, width);
    let (rect, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    painter.galley(rect.min, galley, color);
}

/// A small label above a field.
fn field_label(ui: &mut egui::Ui, p: &Palette, text: &str) {
    paragraph(ui, text, TEXT_SMALL + 0.5, p.text_faint);
}

impl App {
    /// Draws the card when it is open, and does what was asked of it. Called once a frame,
    /// after the stage, so that it is on top.
    pub(crate) fn feedback_card(&mut self, ctx: &egui::Context) {
        if !self.feedback.open {
            return;
        }
        // The state is out of `self` while the card is drawn, so that what is drawn can
        // change it and `self` (the probes) at the same time.
        let mut fb = std::mem::take(&mut self.feedback);
        fb.poll();
        let chosen = fb.chosen_file.clone();
        if !fb.input_edited
            && let Some(path) = self.model_path(chosen.as_deref())
        {
            fb.input = InputType::from_path(&path);
        }
        // The files: asked of the disk when they are not known for this model and result
        // (the card has just opened, a file was chosen, a conversion ended or an action was
        // done), never at every frame.
        let key = self.sources_key(&fb);
        let sources = match fb.sources.take() {
            Some((known, sources)) if known == key => sources,
            _ => {
                fb.made.files += 1;
                Sources::read(key.clone())
            }
        };
        // What the report is made of is put together at every frame (no disk, a few strings);
        // the work on it is done when it differs from the last frame's.
        let input = self.report_input(&fb, ctx.pixels_per_point(), &sources);
        let derived = match fb.derived.take() {
            Some(known) if known.input == input && known.lang == self.lang => known,
            _ => {
                fb.made.reports += 1;
                Derived::make(ctx, input, self.lang)
            }
        };
        let act = self.feedback_view(ctx, &mut fb, &derived, &sources);
        // After an action the files are looked at again at the next frame.
        let acted = !matches!(act, Act::None);
        let report = acted.then(|| (derived.report.clone(), derived.address.clone()));
        fb.sources = (!acted).then_some((key, sources));
        fb.derived = Some(derived);
        self.feedback = fb;
        if let Some((report, address)) = report {
            self.feedback_act(ctx, act, &report, &address);
        }
    }

    /// Does what a click in the card asked for.
    fn feedback_act(&mut self, ctx: &egui::Context, act: Act, report: &Report, address: &Address) {
        match act {
            Act::None => {}
            Act::Close => self.feedback.open = false,
            Act::Page(page) => self.feedback.page = page,
            Act::Copy => {
                // The title first, on a line of its own: the person has the page open already
                // or will open it, and a title is a box of its own there.
                let text = format!("{}\n\n{}", report.title, report.text);
                self.feedback.note = Note::Copied(text.len());
                ctx.copy_text(text);
            }
            Act::Open => {
                ctx.open_url(egui::OpenUrl::new_tab(&address.url));
                if address.cut {
                    // The page has the first part; the whole report is for the person to paste.
                    ctx.copy_text(report.text.clone());
                }
                self.feedback.note = Note::Opened { cut: address.cut };
            }
            Act::Save => self.request_bundle(ctx),
            Act::ChooseFile => self.request_report_model(ctx),
            Act::Reveal(path) => {
                reveal::reveal(&path);
            }
        }
    }

    fn feedback_view(
        &mut self,
        ctx: &egui::Context,
        fb: &mut Feedback,
        derived: &Derived,
        sources: &Sources,
    ) -> Act {
        let p = Palette::of_context(ctx);
        let lang = self.lang;
        let mut act = Act::None;
        let screen = ctx.content_rect();
        let width = CARD_WIDTH
            .min(screen.width() - 2.0 * STAGE_MARGIN)
            .max(300.0);
        let height = (screen.height() - 2.0 * STAGE_MARGIN).clamp(300.0, CARD_MAX_HEIGHT);

        let title = match (fb.kind, fb.page) {
            (_, Page::Preview) => Msg::FbPreview,
            (Kind::Problem, Page::Form) => Msg::FbTitleProblem,
            (_, Page::Form) => Msg::FbTitleFeedback,
        };
        let modal = egui::Modal::new(egui::Id::new("feedback_card"))
            .backdrop_color(Color32::from_black_alpha(110))
            .frame(egui::Frame::new())
            .show(ctx, |ui| {
                // A bar that takes its own room and is there whenever there is more below:
                // the body is a few hundred points tall, and a floating bar that fades says
                // nothing of what is under the fold.
                ui.style_mut().spacing.scroll = ScrollStyle::solid();
                let (card, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                // The surface of a pop-up, not the glass of the panels: what is under the
                // dimmed area (the inspector, the preview) must not show through the text.
                let radius = egui::CornerRadius::same(INSPECTOR_RADIUS);
                ui.painter()
                    .add(widgets::glass_shadow(p, 0.0).as_shape(card, radius));
                ui.painter().rect(
                    card,
                    radius,
                    p.popup,
                    egui::Stroke::new(1.0, p.glass_stroke),
                    egui::StrokeKind::Inside,
                );
                self.probe("fb_card", card);

                let inner = card.shrink(CARD_PADDING);
                let header =
                    egui::Rect::from_min_size(inner.min, vec2(inner.width(), HEADER_HEIGHT));
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(header)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        egui::Sides::new().height(HEADER_HEIGHT).show(
                            ui,
                            |ui| {
                                ui.label(
                                    RichText::new(lang.t(title))
                                        .font(semibold(TEXT_TITLE))
                                        .color(p.text),
                                );
                            },
                            |ui| {
                                let close =
                                    widgets::tool_button(ui, Icon::Close, lang.t(Msg::FbClose));
                                self.probe("fb_close", close.rect);
                                if close.clicked() {
                                    act = Act::Close;
                                }
                            },
                        );
                    },
                );

                let body =
                    egui::Rect::from_min_max(pos2(inner.left(), header.bottom() + GAP), inner.max);
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(body)
                        .layout(Layout::bottom_up(Align::Min)),
                    |ui| {
                        // Bottom up: the foot first, then the body fills what is left above it.
                        self.feedback_foot(ui, fb, sources, derived, &mut act);
                        ui.add_space(GAP);
                        let area = ui
                            .with_layout(Layout::top_down(Align::Min), |ui| {
                                ScrollArea::vertical()
                                    .id_salt("feedback_body")
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| match fb.page {
                                        Page::Form => {
                                            self.feedback_form(ui, fb, derived, sources, &mut act);
                                        }
                                        Page::Preview => {
                                            self.feedback_preview(ui, derived, sources);
                                        }
                                    })
                                    .inner_rect
                            })
                            .inner;
                        self.probe("fb_body", area);
                    },
                );
            });
        // Escape closes the card (a click on the dimmed area does not: it is no mistake to
        // keep what was written, but it is easy to click there by chance).
        if modal.is_top_modal
            && !modal.any_popup_open
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            act = Act::Close;
        }
        act
    }

    /// The fields.
    fn feedback_form(
        &mut self,
        ui: &mut egui::Ui,
        fb: &mut Feedback,
        derived: &Derived,
        sources: &Sources,
        act: &mut Act,
    ) {
        let (lang, p) = (self.lang, palette(ui));
        let problem = fb.kind == Kind::Problem;
        ui.spacing_mut().item_spacing.y = 6.0;

        self.kind_selector(ui, fb);
        ui.add_space(6.0);

        // What the person writes, and the button that clears it (a person who has opened the
        // page keeps the text, in case the page asks to sign in first).
        let label = match fb.kind {
            Kind::Problem => Msg::FbLabelProblem,
            Kind::Request => Msg::FbLabelRequest,
            Kind::Feedback => Msg::FbLabelFeedback,
        };
        ui.horizontal(|ui| {
            widgets::section_label(ui, lang.t(label));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // A link on the line of the label: it takes no height of its own, so the box
                // does not move when the first letter is typed.
                if !fb.text.is_empty() {
                    let clear = ui
                        .add(
                            Label::new(
                                RichText::new(lang.t(Msg::FbClear))
                                    .size(TEXT_SMALL + 0.5)
                                    .color(p.accent),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    self.probe("fb_clear", clear.rect);
                    if clear.clicked() {
                        fb.text.clear();
                        fb.focus_text = true;
                        // What the last action said is not about this text any more.
                        fb.note = Note::None;
                    }
                }
            });
        });
        // The box is as tall as its text up to a height, and then scrolls inside itself: six
        // thousand characters of prose would be a body of their own.
        let edit = ScrollArea::vertical()
            .id_salt("feedback_text")
            .max_height(TEXT_BOX_MAX_HEIGHT)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.add(
                    TextEdit::multiline(&mut fb.text)
                        .desired_width(f32::INFINITY)
                        .desired_rows(4)
                        .char_limit(MAX_TEXT_CHARS),
                )
            })
            .inner;
        self.probe("fb_text", edit.rect);
        if fb.focus_text {
            edit.request_focus();
            fb.focus_text = false;
        }
        paragraph(
            ui,
            lang.t(Msg::FbAnyLanguage),
            TEXT_SMALL + 0.5,
            p.text_faint,
        );
        // The box takes no more than a limit, and says when it has been reached.
        if derived.chars >= MAX_TEXT_CHARS {
            paragraph(
                ui,
                &lang.tf(Msg::FbTextCut, &[&MAX_TEXT_CHARS.to_string()]),
                TEXT_SMALL + 0.5,
                p.warn,
            );
        }
        // Letters that the fonts cannot draw are boxes on the screen; the text itself is right.
        match derived.boxes {
            Boxes::None => {}
            Boxes::Other => {
                paragraph(ui, lang.t(Msg::FbBoxesAny), TEXT_SMALL + 0.5, p.text_faint);
            }
            Boxes::Cjk => {
                paragraph(ui, lang.t(Msg::FbBoxesHint), TEXT_SMALL + 0.5, p.text_faint);
            }
        }
        if derived.private {
            paragraph(ui, lang.t(Msg::FbLooksPrivate), TEXT_SMALL + 0.5, p.warn);
        }
        ui.add_space(6.0);

        // The types of the files.
        if problem {
            let total = ui.available_width();
            let column = ((total - GAP) / 2.0).max(60.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.vertical(|ui| {
                    ui.set_width(column);
                    field_label(ui, p, lang.t(Msg::FbInputType));
                    ComboBox::from_id_salt("fb_input")
                        .selected_text(input_name(lang, fb.input))
                        .width(column)
                        .show_ui(ui, |ui| {
                            for choice in InputType::options() {
                                let shown = input_name(lang, choice);
                                if ui.selectable_value(&mut fb.input, choice, shown).clicked() {
                                    fb.input_edited = true;
                                }
                            }
                        });
                });
                ui.vertical(|ui| {
                    ui.set_width(column);
                    field_label(ui, p, lang.t(Msg::FbOutputType));
                    ComboBox::from_id_salt("fb_output")
                        .selected_text(output_name(lang, fb.output))
                        .width(column)
                        .show_ui(ui, |ui| {
                            for choice in OutputType::options() {
                                let shown = output_name(lang, choice);
                                ui.selectable_value(&mut fb.output, choice, shown);
                            }
                        });
                });
            });
            ui.add_space(4.0);
        }

        // The system.
        field_label(ui, p, lang.t(Msg::FbSystem));
        let looking = matches!(fb.detect, super::Detect::Running(_));
        let hint = if looking {
            lang.t(Msg::FbSystemLooking)
        } else {
            ""
        };
        let system = ui.add(
            TextEdit::singleline(&mut fb.system)
                .desired_width(f32::INFINITY)
                .char_limit(200)
                .hint_text(hint),
        );
        if system.changed() {
            fb.system_edited = true;
        }
        self.probe("fb_system", system.rect);
        paragraph(
            ui,
            &lang.tf(Msg::FbVersion, &[&super::program_version()]),
            TEXT_SMALL + 0.5,
            p.text_faint,
        );

        if !problem {
            return;
        }
        // What may be attached.
        ui.add_space(GAP);
        widgets::section_label(ui, lang.t(Msg::FbAttach));
        paragraph(ui, lang.t(Msg::FbAttachHow), TEXT_SMALL + 0.5, p.text_faint);
        if self.ticks_fit_in_a_row(ui, sources) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                self.attach_row(ui, fb, sources, act, true);
                self.attach_row(ui, fb, sources, act, false);
            });
        } else {
            self.attach_row(ui, fb, sources, act, true);
            self.attach_row(ui, fb, sources, act, false);
        }
        paragraph(
            ui,
            lang.t(Msg::FbCopiedAsIs),
            TEXT_SMALL + 0.5,
            p.text_faint,
        );
        paragraph(ui, lang.t(Msg::FbPublic), TEXT_SMALL + 0.5, p.text_faint);
        if let Some(address) = PRIVATE_EMAIL {
            paragraph(
                ui,
                &lang.tf(Msg::FbPrivateEmail, &[&address]),
                TEXT_SMALL + 0.5,
                p.text_faint,
            );
        }

        // The technical details: on by default, and what they are is in the preview.
        ui.add_space(6.0);
        let tick = tick_box(ui, p, fb.technical, lang.t(Msg::FbTechnical));
        self.probe("fb_technical", tick.rect);
        if tick.clicked() {
            fb.technical = !fb.technical;
        }
        paragraph(
            ui,
            lang.t(Msg::FbTechnicalHint),
            TEXT_SMALL + 0.5,
            p.text_faint,
        );
    }

    /// The selector of the kind: three segments when they fit, else a list.
    fn kind_selector(&mut self, ui: &mut egui::Ui, fb: &mut Feedback) {
        let (lang, p) = (self.lang, palette(ui));
        let labels = [
            lang.t(Msg::FbKindProblem),
            lang.t(Msg::FbKindRequest),
            lang.t(Msg::FbKindFeedback),
        ];
        let font = FontId::proportional(TEXT_BODY - 0.5);
        let widest = labels
            .iter()
            .map(|label| {
                ui.painter()
                    .layout_no_wrap((*label).to_string(), font.clone(), p.text)
                    .size()
                    .x
            })
            .fold(0.0, f32::max);
        // The segments of `widgets::segmented`: the widest label, 12 points each side, and
        // 3 points around.
        let total = 3.0 * (widest + 24.0) + 6.0;
        let selected = Kind::ALL
            .iter()
            .position(|kind| *kind == fb.kind)
            .unwrap_or(0);
        if total <= ui.available_width() {
            if let Some(i) = widgets::segmented(ui, "fb_kind", &labels, selected) {
                fb.kind = Kind::ALL[i];
            }
        } else {
            ComboBox::from_id_salt("fb_kind_list")
                .selected_text(labels[selected])
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for (kind, label) in Kind::ALL.iter().zip(labels) {
                        ui.selectable_value(&mut fb.kind, *kind, label);
                    }
                });
        }
    }

    /// Whether the ticks of the model and of the result are both there and fit side by side.
    fn ticks_fit_in_a_row(&self, ui: &egui::Ui, sources: &Sources) -> bool {
        let (
            Some(Attach {
                label: a,
                size: Ok(size_a),
                ..
            }),
            Some(Attach {
                label: b,
                size: Ok(size_b),
                ..
            }),
        ) = (&sources.model, &sources.result)
        else {
            return false;
        };
        let lang = self.lang;
        let font = FontId::proportional(TEXT_BODY - 0.5);
        let width = |text: String| {
            ui.painter()
                .layout_no_wrap(text, font.clone(), Color32::WHITE)
                .size()
                .x
        };
        let model = width(lang.tf(Msg::FbModel, &[a, &human_size(*size_a)]));
        let result = width(lang.tf(Msg::FbResult, &[b, &human_size(*size_b)]));
        choice_width(model) + 24.0 + choice_width(result) <= ui.available_width()
    }

    /// The tick for the model (or the result), or why there is none.
    fn attach_row(
        &mut self,
        ui: &mut egui::Ui,
        fb: &mut Feedback,
        sources: &Sources,
        act: &mut Act,
        model: bool,
    ) {
        let (lang, p) = (self.lang, palette(ui));
        let (found, none_text, msg) = if model {
            (&sources.model, Msg::FbNoModel, Msg::FbModel)
        } else {
            (&sources.result, Msg::FbNoResult, Msg::FbResult)
        };
        let attach = if model {
            &mut fb.attach_model
        } else {
            &mut fb.attach_result
        };
        let mut choose = false;
        match found {
            Some(Attach {
                label,
                size: Ok(size),
                ..
            }) => {
                let text = lang.tf(msg, &[label, &human_size(*size)]);
                let tick = tick_box(ui, p, *attach, &text);
                self.probe(if model { "fb_model" } else { "fb_result" }, tick.rect);
                if tick.clicked() {
                    *attach = !*attach;
                }
            }
            Some(Attach { size: Err(why), .. }) => {
                *attach = false;
                let reason = match why {
                    Unavailable::TooLarge(_) => lang.tf(Msg::FbTooBig, &[&human_size(MAX_FILE)]),
                    Unavailable::Missing => lang.t(none_text).to_string(),
                };
                paragraph(ui, &reason, TEXT_BODY - 0.5, p.text_faint);
                choose = model;
            }
            None => {
                *attach = false;
                paragraph(ui, lang.t(none_text), TEXT_BODY - 0.5, p.text_faint);
                choose = model;
            }
        }
        // A model that is not the open one (a queue, a model that was closed).
        if choose || (model && fb.chosen_file.is_some()) {
            let button = small_button(ui, p, lang.t(Msg::FbChooseFile));
            self.probe("fb_choose", button.rect);
            if button.clicked() {
                *act = Act::ChooseFile;
            }
        }
    }

    /// What would leave the computer.
    fn feedback_preview(&mut self, ui: &mut egui::Ui, derived: &Derived, sources: &Sources) {
        let (report, address, input) = (&derived.report, &derived.address, &derived.input);
        let (lang, p) = (self.lang, palette(ui));
        ui.spacing_mut().item_spacing.y = 6.0;
        paragraph(
            ui,
            lang.t(Msg::FbPreviewIntro),
            TEXT_BODY - 0.5,
            p.text_soft,
        );
        paragraph(
            ui,
            &lang.tf(Msg::FbPreviewTitle, &[&report.title]),
            TEXT_BODY,
            p.text,
        );
        // The text as the address will have it: the marker is where it ends when it is cut.
        let shown = if address.cut {
            let (sent, rest) = report.text.split_at(address.included);
            format!(
                "{sent}\n\n{}\n\n{}",
                lang.t(Msg::FbCutMarker),
                rest.trim_start()
            )
        } else {
            report.text.clone()
        };
        let mut view: &str = &shown;
        let rows = if ui.available_height() > 300.0 { 14 } else { 8 };
        let edit = ui.add(
            TextEdit::multiline(&mut view)
                .desired_width(f32::INFINITY)
                .desired_rows(rows)
                .font(FontId::proportional(TEXT_BODY - 1.0)),
        );
        self.probe("fb_preview_text", edit.rect);
        let bytes = |n: usize| n.to_string();
        paragraph(
            ui,
            &lang.tf(
                Msg::FbAddress,
                &[&bytes(address.url.len()), &bytes(URL_BUDGET)],
            ),
            TEXT_SMALL + 0.5,
            p.text_faint,
        );
        if input.model_attached || input.result_attached {
            // What the zip would hold, from the sizes that were read (no disk here).
            let planned = bundle::plan(
                &report.text,
                wanted(input.model_attached, &sources.model),
                wanted(input.result_attached, &sources.result),
            );
            let holds: Vec<String> = planned
                .iter()
                .map(|file| format!("{} {}", file.name, human_size(file.size)))
                .collect();
            paragraph(
                ui,
                &lang.tf(Msg::FbZipHolds, &[&holds.join(", ")]),
                TEXT_SMALL + 0.5,
                p.text_faint,
            );
        }
    }

    /// The foot: what the program promises or what the last action did, and the buttons.
    fn feedback_foot(
        &mut self,
        ui: &mut egui::Ui,
        fb: &mut Feedback,
        sources: &Sources,
        derived: &Derived,
        act: &mut Act,
    ) {
        let input = &derived.input;
        let (lang, p) = (self.lang, palette(ui));
        let width = ui.available_width();
        let problem = fb.kind == Kind::Problem;
        let has_text = !fb.text.trim().is_empty();
        let ticked = (fb.attach_model && sources.model_usable())
            || (fb.attach_result && sources.result_usable());
        let can_save = problem && has_text && ticked && fb.saving.is_none();

        // The three actions that are not the main one.
        let count = if problem { 3 } else { 2 };
        let cell = ((width - GAP * (count as f32 - 1.0)) / count as f32).max(40.0);
        let (row, _) = ui.allocate_exact_size(vec2(width, BUTTON_HEIGHT), Sense::hover());
        let at = |i: usize| {
            egui::Rect::from_min_size(
                pos2(row.min.x + i as f32 * (cell + GAP), row.min.y),
                vec2(cell, BUTTON_HEIGHT),
            )
        };
        let preview_label = match fb.page {
            Page::Form => Msg::FbPreview,
            Page::Preview => Msg::FbBack,
        };
        ui.scope_builder(UiBuilder::new().max_rect(at(0)), |ui| {
            let button = secondary_button(ui, p, lang.t(preview_label), true, false);
            self.probe("fb_preview", button.rect);
            if button.clicked() {
                *act = Act::Page(match fb.page {
                    Page::Form => Page::Preview,
                    Page::Preview => Page::Form,
                });
            }
        });
        ui.scope_builder(UiBuilder::new().max_rect(at(1)), |ui| {
            let button = secondary_button(ui, p, lang.t(Msg::FbCopy), has_text, false);
            self.probe("fb_copy", button.rect);
            if !has_text {
                button.on_hover_text(lang.t(Msg::FbNeedText));
            } else if button.clicked() {
                *act = Act::Copy;
            }
        });
        if problem {
            ui.scope_builder(UiBuilder::new().max_rect(at(2)), |ui| {
                let busy = fb.saving.is_some();
                let button = secondary_button(ui, p, lang.t(Msg::FbSave), can_save, busy);
                self.probe("fb_save", button.rect);
                if can_save {
                    if button.clicked() {
                        *act = Act::Save;
                    }
                } else if !has_text {
                    button.on_hover_text(lang.t(Msg::FbNeedText));
                } else if !busy {
                    button.on_hover_text(lang.t(Msg::FbNeedTick));
                }
            });
        }
        ui.add_space(GAP - 4.0);

        // The main one.
        let open = widgets::primary_button(ui, lang.t(Msg::FbOpen), has_text, false);
        self.probe("fb_open", open.rect);
        if !has_text {
            open.on_hover_text(lang.t(Msg::FbNeedText));
        } else if open.clicked() {
            *act = Act::Open;
        }
        ui.add_space(GAP);

        // What the program promises, or what the last action did, in the order it is read.
        let mut lines: Vec<Line> = Vec::new();
        let note = |text: &str, tone| Line::Text(text.to_string(), tone);
        match &fb.note {
            Note::None => lines.push(note(lang.t(Msg::FbNothingSent), Tone::Soft)),
            Note::Copied(bytes) => lines.push(Line::Text(
                lang.tf(Msg::FbCopied, &[&human_size(*bytes as u64)]),
                Tone::Ok,
            )),
            Note::Opened { cut } => {
                lines.push(note(lang.t(Msg::FbOpened), Tone::Soft));
                lines.push(Line::Address);
                if *cut {
                    lines.push(note(lang.t(Msg::FbCutNote), Tone::Warn));
                }
                if input.model_attached || input.result_attached {
                    lines.push(note(lang.t(Msg::FbAttachReminder), Tone::Soft));
                }
            }
            Note::Saving => lines.push(Line::Busy(lang.t(Msg::FbSaving).to_string())),
            Note::Saved {
                path,
                bytes,
                no_dialog,
            } => {
                lines.push(Line::Text(
                    lang.tf(Msg::FbSaved, &[&file_name(path), &human_size(*bytes)]),
                    Tone::Ok,
                ));
                if *no_dialog {
                    lines.push(note(lang.t(Msg::FbSavedNoDialog), Tone::Warn));
                }
                if *bytes > ATTACHMENT_LIMIT {
                    lines.push(note(lang.t(Msg::FbOverLimit), Tone::Warn));
                }
                lines.push(Line::Reveal(path.clone()));
            }
            Note::SaveFailed(reason) => lines.push(Line::Text(
                lang.tf(Msg::FbSaveFailed, &[reason]),
                Tone::Error,
            )),
        }
        // The notes take the height that they need, and no more than what is left above the
        // buttons once the body has kept a height of its own (a small window, the address and
        // a long note of what was done): they scroll in that.
        let width = ui.available_width();
        let room = (ui.available_height() - MIN_BODY_HEIGHT).max(MIN_NOTES_HEIGHT);
        let needed = lines_height(ui, &lines, width) + 4.0;
        let height = if needed <= room { needed } else { room };
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        self.probe("fb_notes", rect);
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("feedback_notes")
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for line in &lines {
                            match line {
                                Line::Text(text, tone) => {
                                    paragraph(ui, text, TEXT_SMALL + 0.5, tone_color(p, *tone));
                                }
                                Line::Busy(text) => {
                                    ui.horizontal(|ui| {
                                        ui.add(Spinner::new().size(14.0).color(p.text_soft));
                                        ui.label(
                                            RichText::new(text)
                                                .size(TEXT_SMALL + 0.5)
                                                .color(p.text_soft),
                                        );
                                    });
                                }
                                Line::Address => {
                                    ui.add(
                                        Label::new(
                                            RichText::new(ISSUES_URL)
                                                .size(TEXT_SMALL + 0.5)
                                                .color(p.accent),
                                        )
                                        .selectable(true),
                                    );
                                }
                                Line::Reveal(path) => {
                                    let button = small_button(
                                        ui,
                                        p,
                                        lang.t(reveal::menu_label(Os::current())),
                                    );
                                    self.probe("fb_reveal", button.rect);
                                    if button.clicked() {
                                        *act = Act::Reveal(path.clone());
                                    }
                                }
                            }
                            ui.add_space(3.0);
                        }
                    });
            },
        );
    }
}

/// How tall the lines of the foot are when they are drawn `width` wide (without a bar).
fn lines_height(ui: &egui::Ui, lines: &[Line], width: f32) -> f32 {
    let painter = ui.painter();
    lines
        .iter()
        .map(|line| {
            3.0 + match line {
                Line::Text(text, _) => {
                    widgets::wrapped(
                        painter,
                        text,
                        FontId::proportional(TEXT_SMALL + 0.5),
                        Color32::WHITE,
                        width,
                    )
                    .size()
                    .y
                }
                Line::Busy(_) => 18.0,
                Line::Address => 17.0,
                Line::Reveal(_) => 28.0,
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::mpsc;

    use eframe::egui::{OutputCommand, Rect, Theme, Vec2};
    use solidify_core::{ExportReport, InputFormat};

    use super::*;
    use crate::app::tests::{context, frame, frame_with, texts, wait_for, write_cube};
    use crate::app::{ConvertState, Failure, LoadState};
    use crate::dialogs::Outcome;
    use crate::feedback::Detect;
    use crate::feedback::sysinfo::SystemInfo;
    use crate::feedback::testdir::TempDir;
    use crate::fonts::Cjk;

    const BIG: Vec2 = Vec2::new(1100.0, 720.0);
    const SMALL: Vec2 = Vec2::new(860.0, 560.0);
    /// The smallest window that the program lets a person make, about.
    const TINY: Vec2 = Vec2::new(700.0, 480.0);

    fn os() -> SystemInfo {
        SystemInfo {
            text: "Windows 11 Pro 23H2 (build 22631.4460), x86_64".into(),
            details: vec!["Kernel: 6.8.0-45-generic".into()],
        }
    }

    /// A window with a model that is read (a cube in a folder of its own) and the operating
    /// system already found, so that no thread is started.
    fn app_with_model(lang: Lang) -> (App, TempDir) {
        let dir = TempDir::new("feedback");
        let path = write_cube(&dir, "part.stl");
        let model = Arc::new(solidify_core::load(&path).unwrap());
        let mut app = App {
            lang,
            input: Some(path),
            ..App::default()
        };
        app.viewer.set_model(Some(Arc::clone(&model)));
        app.load = LoadState::Loaded(model);
        app.feedback.detect = Detect::Done(os());
        (app, dir)
    }

    /// The report of a conversion that wrote `output`.
    fn export_report(output: PathBuf) -> ExportReport {
        ExportReport {
            output,
            vertices: 8,
            edges: 12,
            faces: 6,
            planar_faces: 6,
            cylindrical_faces: 0,
            conical_faces: 0,
            toroidal_faces: 0,
            spherical_faces: 0,
            extruded_faces: 0,
            nurbs_faces: 0,
            solids: 1,
            voids: 0,
            bytes: 1400,
            max_deviation: 0.0,
            mean_deviation: 0.0,
            warnings: Vec::new(),
        }
    }

    /// What the report is made of for the state of `app`, with the files asked of the disk now.
    fn input_of(app: &App) -> ReportInput {
        let sources = Sources::read(app.sources_key(&app.feedback));
        app.report_input(&app.feedback, 1.0, &sources)
    }

    /// Frames until the card has settled.
    fn settle(ctx: &egui::Context, app: &mut App, size: Vec2) {
        for t in [0.0, 0.1, 0.2] {
            frame(ctx, app, size, t);
        }
    }

    /// Scrolls the body of the card until the middle of the probe `name` is inside it (a
    /// person turns the wheel). What is in the header or in the foot is always in view.
    fn scroll_to(ctx: &egui::Context, app: &mut App, size: Vec2, name: &str, t: &mut f64) {
        const IN_THE_BODY: [&str; 8] = [
            "fb_text",
            "fb_clear",
            "fb_system",
            "fb_model",
            "fb_result",
            "fb_choose",
            "fb_technical",
            "fb_preview_text",
        ];
        if !IN_THE_BODY.contains(&name) {
            return;
        }
        for _ in 0..30 {
            let (body, wanted) = (probe(app, "fb_body"), probe(app, name));
            let below = wanted.center().y > body.bottom();
            let above = wanted.center().y < body.top();
            if !below && !above {
                return;
            }
            let delta = if below { -60.0 } else { 60.0 };
            for _ in 0..2 {
                *t += 0.1;
                frame_with(ctx, app, size, *t, |input| {
                    input.events.push(egui::Event::PointerMoved(body.center()));
                    input.events.push(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, delta),
                        phase: egui::TouchPhase::Move,
                        modifiers: Modifiers::NONE,
                    });
                });
            }
            for _ in 0..3 {
                *t += 0.1;
                frame(ctx, app, size, *t);
            }
        }
        panic!(
            "{name} cannot be brought into the body: {:?} in {:?}",
            probe(app, name),
            probe(app, "fb_body")
        );
    }

    /// Clicks the middle of the probe `name` (after scrolling to it) and returns what the
    /// frames asked of the system (the browser, the clipboard).
    fn click(
        ctx: &egui::Context,
        app: &mut App,
        size: Vec2,
        name: &str,
        t0: f64,
    ) -> Vec<OutputCommand> {
        let mut t = t0.max(ctx.input(|i| i.time) + 0.1);
        scroll_to(ctx, app, size, name, &mut t);
        let pos = probe(app, name).center();
        let mut commands = Vec::new();
        for i in 0..7 {
            let out = frame_with(ctx, app, size, t + i as f64 * 0.1, |input| {
                input.events.push(egui::Event::PointerMoved(pos));
                let button = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                if i == 3 {
                    input.events.push(button(true));
                }
                if i == 4 {
                    input.events.push(button(false));
                }
            });
            commands.extend(out.platform_output.commands);
        }
        commands
    }

    fn probe(app: &App, name: &str) -> Rect {
        app.probes
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("{name} was not drawn"))
            .1
    }

    /// The text of an address as the issue page will show it.
    fn decode(text: &str) -> String {
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' {
                out.push(u8::from_str_radix(&text[i + 1..i + 3], 16).unwrap());
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        String::from_utf8(out).unwrap()
    }

    fn body_of(url: &str) -> String {
        decode(url.split_once("&body=").expect("a body").1)
    }

    /// What is wrong with the texts that the card painted: those that are in `with` and not
    /// in `without` (the same frame with the card closed), so the window under the dimmed
    /// area is not judged. A text that spills out of its clip, or that overlaps another.
    fn card_problems(with: &egui::FullOutput, without: &egui::FullOutput) -> Vec<String> {
        let mut under = texts(without);
        let mut mine = Vec::new();
        for text in texts(with) {
            match under.iter().position(|u| u.2 == text.2 && u.0 == text.0) {
                Some(at) => {
                    under.swap_remove(at);
                }
                None => mine.push(text),
            }
        }
        let mut problems = Vec::new();
        for (rect, clip, text) in &mine {
            if rect.left() < clip.left() - 1.0 || rect.right() > clip.right() + 1.0 {
                problems.push(format!("spills out of {clip:?}: {text:?} at {rect:?}"));
            }
        }
        for (i, (a, clip_a, text_a)) in mine.iter().enumerate() {
            for (b, clip_b, text_b) in &mine[i + 1..] {
                let (a, b) = (a.intersect(*clip_a), b.intersect(*clip_b));
                let both = a.intersect(b);
                if a.is_positive() && b.is_positive() && both.width() > 2.0 && both.height() > 3.0 {
                    problems.push(format!("overlap: {text_a:?} and {text_b:?} at {both:?}"));
                }
            }
        }
        problems
    }

    #[test]
    fn the_card_fits_in_every_language_at_both_sizes_in_each_state() {
        let mut failures = Vec::new();
        for &lang in Lang::ALL {
            let ctx = context(Theme::Dark, Cjk::first_for(lang));
            for size in [TINY, SMALL, BIG] {
                let (mut app, dir) = app_with_model(lang);
                let usual = "The bore on the left stays as hundreds of triangles in Fusion although the bore on the right is one cylinder.\nSecond line of the text.";
                let result = dir.join("part.step");
                std::fs::write(&result, "ISO-10303-21;\n".repeat(50)).unwrap();
                let report = ExportReport {
                    output: result.clone(),
                    vertices: 8,
                    edges: 12,
                    faces: 6,
                    planar_faces: 6,
                    cylindrical_faces: 0,
                    conical_faces: 0,
                    toroidal_faces: 0,
                    spherical_faces: 0,
                    extruded_faces: 0,
                    nurbs_faces: 0,
                    solids: 1,
                    voids: 0,
                    bytes: 700,
                    max_deviation: 0.0,
                    mean_deviation: 0.0,
                    warnings: Vec::new(),
                };
                app.convert = ConvertState::Done(report);
                let saved = dir.join("solidify-report-20261111-090807.zip");
                let notes = [
                    Note::None,
                    Note::Copied(2_400),
                    Note::Opened { cut: true },
                    Note::Saving,
                    Note::Saved {
                        path: saved,
                        bytes: 30 * 1024 * 1024,
                        no_dialog: true,
                    },
                    Note::SaveFailed("Permission denied (os error 13)".into()),
                ];
                // What is written in the box, for the scenarios that are about it: prose as
                // long as the box takes, as long again of Chinese, a box that is full, letters
                // that the fonts have not, and a path.
                let long = "the bore on the left stays as triangles ".repeat(200);
                let cjk = "\u{5de6}\u{5074}\u{306e}\u{7a74}".repeat(1_500);
                let full = "a ".repeat(MAX_TEXT_CHARS / 2);
                let arabic = "\u{645}\u{631}\u{62d}\u{628}\u{627} \u{62a}\u{633}\u{62a}";
                let private = r"It fails on C:\Users\jane\part.stl and on /home/jane/x.stl";
                let mut scenarios: Vec<(String, Kind, Page, Note, bool, &str)> = Vec::new();
                for note in notes {
                    let name = format!("{note:?}");
                    scenarios.push((name, Kind::Problem, Page::Form, note, true, usual));
                }
                scenarios.push((
                    "preview".into(),
                    Kind::Problem,
                    Page::Preview,
                    Note::None,
                    true,
                    usual,
                ));
                scenarios.push((
                    "request".into(),
                    Kind::Request,
                    Page::Form,
                    Note::None,
                    false,
                    usual,
                ));
                scenarios.push((
                    "feedback preview".into(),
                    Kind::Feedback,
                    Page::Preview,
                    Note::None,
                    false,
                    usual,
                ));
                for (name, text, note) in [
                    ("a long text", long.as_str(), Note::Opened { cut: true }),
                    ("a text of Chinese", cjk.as_str(), Note::None),
                    ("a full box", full.as_str(), Note::Copied(9_000)),
                    ("letters with no glyph", arabic, Note::None),
                    ("a path", private, Note::None),
                ] {
                    scenarios.push((name.into(), Kind::Problem, Page::Form, note, true, text));
                }
                scenarios.push((
                    "a long text, preview".into(),
                    Kind::Problem,
                    Page::Preview,
                    Note::None,
                    true,
                    long.as_str(),
                ));
                for (name, kind, page, note, ticked, text) in scenarios {
                    app.feedback.text = text.into();
                    app.open_feedback(&ctx, kind);
                    app.feedback.page = page;
                    app.feedback.note = note;
                    app.feedback.attach_model = ticked;
                    app.feedback.attach_result = ticked;
                    // The window under the card, for the comparison.
                    app.feedback.open = false;
                    frame(&ctx, &mut app, size, 0.0);
                    let under = frame(&ctx, &mut app, size, 0.5);
                    app.feedback.open = true;
                    frame(&ctx, &mut app, size, 1.0);
                    let out = frame(&ctx, &mut app, size, 1.5);
                    for problem in card_problems(&out, &under) {
                        failures.push(format!("{lang:?} {size:?} {name}: {problem}"));
                    }
                    // The card is in the window, the body ends above the main button, and the
                    // three buttons of a row do not touch.
                    let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
                    let card = probe(&app, "fb_card");
                    if !screen.contains_rect(card) {
                        failures.push(format!(
                            "{lang:?} {size:?} {name}: the card {card:?} leaves the window"
                        ));
                    }
                    let (body, open) = (probe(&app, "fb_body"), probe(&app, "fb_open"));
                    if body.bottom() > open.top() + 0.5 {
                        failures.push(format!("{lang:?} {size:?} {name}: the body {body:?} reaches the button {open:?}"));
                    }
                    let mut buttons = vec![probe(&app, "fb_preview"), probe(&app, "fb_copy")];
                    if kind == Kind::Problem {
                        buttons.push(probe(&app, "fb_save"));
                    }
                    for pair in buttons.windows(2) {
                        if pair[0].right() > pair[1].left() {
                            failures
                                .push(format!("{lang:?} {size:?} {name}: buttons touch {pair:?}"));
                        }
                    }
                    if buttons
                        .iter()
                        .chain([&open])
                        .any(|b| !card.contains_rect(*b))
                    {
                        failures.push(format!(
                            "{lang:?} {size:?} {name}: a button leaves the card"
                        ));
                    }
                    if body.height() < 60.0 {
                        failures.push(format!(
                            "{lang:?} {size:?} {name}: no room for the body: {body:?}"
                        ));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn the_labels_of_the_buttons_and_the_kinds_are_not_cut_short() {
        // A label that does not fit its button is ended with an ellipsis: say which.
        let mut cut = Vec::new();
        for &lang in Lang::ALL {
            let ctx = context(Theme::Light, Cjk::first_for(lang));
            let (mut app, _dir) = app_with_model(lang);
            app.feedback.text = "text".into();
            app.open_feedback(&ctx, Kind::Problem);
            frame(&ctx, &mut app, SMALL, 0.0);
            let out = frame(&ctx, &mut app, SMALL, 0.5);
            for text in texts(&out).into_iter().map(|t| t.2) {
                if text.ends_with("...") && text.chars().count() > 3 {
                    // Menu-like labels end in dots on purpose ("Save bundle..."); an ellipsis
                    // made by the painter is one character.
                    continue;
                }
                if text.ends_with('\u{2026}') {
                    cut.push(format!("{lang:?}: {text}"));
                }
            }
        }
        assert!(cut.is_empty(), "{}", cut.join("\n"));
    }

    #[test]
    fn the_help_menu_has_the_two_report_entries_then_about_and_each_report_entry_opens_the_card() {
        // The two entries of the card, a separator and About Solidify... (its card is tested in
        // `about_card.rs`), in every language, all enabled whatever the state.
        for &lang in Lang::ALL {
            let mut app = App {
                lang,
                ..App::default()
            };
            let rows = app.menu_rows(0.0, &[lang.t(Msg::Help)]);
            let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
            assert_eq!(
                labels,
                [
                    lang.t(Msg::MenuReportProblem),
                    lang.t(Msg::MenuSendFeedback),
                    "-",
                    lang.t(Msg::MenuAbout)
                ],
                "{lang:?}"
            );
            // (a separator is no entry: the menu draws it greyed, with the label "-")
            assert!(
                rows.iter()
                    .filter(|row| row.label != "-")
                    .all(|row| row.enabled),
                "{lang:?}"
            );
        }
        // In English, through the menu itself.
        for (entry, kind) in [
            ("Report a problem...", Kind::Problem),
            ("Send a request or feedback...", Kind::Request),
        ] {
            let ctx = context(Theme::Dark, Cjk::Chinese);
            let mut app = App::default();
            app.feedback.detect = Detect::Done(os());
            settle(&ctx, &mut app, BIG);
            assert_eq!(
                app.menu_rows(0.0, &["Help"])
                    .iter()
                    .map(|row| (row.label.as_str(), row.enabled))
                    .collect::<Vec<_>>(),
                [
                    ("Report a problem...", true),
                    ("Send a request or feedback...", true),
                    ("-", false),
                    ("About Solidify...", true)
                ]
            );
            let help = probe(&app, "menu_help").center();
            let mut pos = help;
            let mut out = None;
            for i in 0..7 {
                out = Some(frame_with(
                    &ctx,
                    &mut app,
                    BIG,
                    1.0 + i as f64 * 0.1,
                    |input| {
                        input.events.push(egui::Event::PointerMoved(pos));
                        let button = |pressed| egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        };
                        if i == 3 {
                            input.events.push(button(true));
                        }
                        if i == 4 {
                            input.events.push(button(false));
                        }
                    },
                ));
            }
            let at = texts(&out.unwrap())
                .into_iter()
                .find(|t| t.2.trim() == entry)
                .unwrap_or_else(|| panic!("{entry} is not in the Help menu"))
                .0
                .center();
            pos = at;
            for i in 0..7 {
                frame_with(&ctx, &mut app, BIG, 2.0 + i as f64 * 0.1, |input| {
                    input.events.push(egui::Event::PointerMoved(pos));
                    let button = |pressed| egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    };
                    if i == 3 {
                        input.events.push(button(true));
                    }
                    if i == 4 {
                        input.events.push(button(false));
                    }
                });
            }
            assert!(app.feedback.open, "{entry} opens the card");
            assert_eq!(app.feedback.kind, kind, "{entry}");
            assert_eq!(app.feedback.page, Page::Form);
        }
    }

    #[test]
    fn nothing_is_ticked_when_the_card_opens_and_nothing_is_remembered() {
        let (mut app, dir) = app_with_model(Lang::English);
        let settings = dir.join("settings.txt");
        app.settings_path = Some(settings.clone());
        let ctx = context(Theme::Dark, Cjk::Chinese);

        app.open_feedback(&ctx, Kind::Problem);
        assert!(app.feedback.open);
        assert!(!app.feedback.attach_model && !app.feedback.attach_result);
        assert!(
            app.feedback.technical,
            "the technical details are on by default"
        );
        assert_eq!(app.feedback.input, InputType::Format(InputFormat::Stl));
        settle(&ctx, &mut app, BIG);

        // The person writes, ticks everything, chooses a file and a page, and closes it.
        app.feedback.text = "my text".into();
        app.feedback.attach_model = true;
        app.feedback.attach_result = true;
        app.feedback.technical = false;
        app.feedback.chosen_file = Some(dir.join("other.stl"));
        app.feedback.page = Page::Preview;
        app.feedback.note = Note::Copied(1);
        app.feedback.open = false;
        frame(&ctx, &mut app, BIG, 1.0);

        // Opened again: the text is there, the rest starts over.
        app.open_feedback(&ctx, Kind::Request);
        assert_eq!(app.feedback.text, "my text");
        assert!(!app.feedback.attach_model && !app.feedback.attach_result);
        assert!(app.feedback.technical);
        assert!(app.feedback.chosen_file.is_none());
        assert_eq!(app.feedback.page, Page::Form);
        assert_eq!(app.feedback.note, Note::None);
        assert_eq!(app.feedback.kind, Kind::Request);
        settle(&ctx, &mut app, BIG);

        // Nothing was written anywhere: not the settings, not a report.
        assert!(!settings.exists(), "the settings file was written");
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["part.stl"]);
    }

    #[test]
    fn the_buttons_do_nothing_until_there_is_a_text() {
        let (mut app, _dir) = app_with_model(Lang::English);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.open_feedback(&ctx, Kind::Problem);
        settle(&ctx, &mut app, BIG);
        for (i, name) in ["fb_open", "fb_copy", "fb_save"].into_iter().enumerate() {
            assert!(
                click(&ctx, &mut app, BIG, name, 1.0 + i as f64).is_empty(),
                "{name}"
            );
        }
        assert_eq!(app.feedback.note, Note::None);
        // A text of spaces is none.
        app.feedback.text = "  \n ".into();
        frame(&ctx, &mut app, BIG, 4.5);
        assert!(click(&ctx, &mut app, BIG, "fb_open", 5.0).is_empty());
    }

    #[test]
    fn opening_the_issue_page_asks_for_one_address_with_the_report_and_copies_nothing() {
        let (mut app, _dir) = app_with_model(Lang::English);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.feedback.text =
            "The bore stays as triangles & I tried 100% of it + more \u{e9}\u{5de6}\u{1F4A5}"
                .into();
        app.open_feedback(&ctx, Kind::Problem);
        settle(&ctx, &mut app, BIG);

        let commands = click(&ctx, &mut app, BIG, "fb_open", 1.0);
        let urls: Vec<&str> = commands
            .iter()
            .filter_map(|c| match c {
                OutputCommand::OpenUrl(open) => Some(open.url.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(urls.len(), 1, "{commands:?}");
        assert!(urls[0].starts_with(&format!("{ISSUES_URL}?title=")));
        assert!(urls[0].len() <= URL_BUDGET);
        assert!(
            !commands
                .iter()
                .any(|c| matches!(c, OutputCommand::CopyText(_)))
        );
        assert_eq!(app.feedback.note, Note::Opened { cut: false });

        // What the page gets is the report, whole.
        let input = input_of(&app);
        assert_eq!(body_of(urls[0]), render(&input).text);
        let title = decode(
            urls[0]
                .split_once("?title=")
                .unwrap()
                .1
                .split_once("&body=")
                .unwrap()
                .0,
        );
        assert_eq!(title, render(&input).title);
        assert!(
            body_of(urls[0]).contains("The bore stays as triangles & I tried 100% of it + more")
        );
        // And no path, no file name, no folder of the machine.
        let page = body_of(urls[0]);
        assert!(
            !page.contains("part.stl") && !page.contains("solidify_gui_test"),
            "{page}"
        );
    }

    #[test]
    fn a_report_too_long_for_the_address_is_cut_there_and_copied_whole() {
        let (mut app, _dir) = app_with_model(Lang::English);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.feedback.text = "\u{5de6}\u{5074}\u{306e}\u{7a74}. ".repeat(900);
        app.open_feedback(&ctx, Kind::Problem);
        settle(&ctx, &mut app, BIG);

        let commands = click(&ctx, &mut app, BIG, "fb_open", 1.0);
        let input = input_of(&app);
        let whole = render(&input).text;
        let url = commands
            .iter()
            .find_map(|c| match c {
                OutputCommand::OpenUrl(open) => Some(open.url.clone()),
                _ => None,
            })
            .expect("the page was asked for");
        assert!(url.len() <= URL_BUDGET, "{}", url.len());
        let sent = body_of(&url);
        assert!(
            sent.len() < whole.len() && sent.ends_with(super::url::CUT_NOTE),
            "{}",
            sent.len()
        );
        let copied: Vec<&String> = commands
            .iter()
            .filter_map(|c| match c {
                OutputCommand::CopyText(text) => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(copied, [&whole], "the whole report is on the clipboard");
        assert_eq!(app.feedback.note, Note::Opened { cut: true });
        // The preview shows where it was cut.
        app.feedback.page = Page::Preview;
        frame(&ctx, &mut app, BIG, 3.0);
        let out = frame(&ctx, &mut app, BIG, 3.5);
        let marker = Lang::English.t(Msg::FbCutMarker);
        assert!(
            texts(&out).iter().any(|t| t.2.contains(marker)),
            "the cut marker is shown"
        );
    }

    #[test]
    fn copying_the_report_puts_the_title_and_then_the_text_of_the_preview_on_the_clipboard() {
        let (mut app, _dir) = app_with_model(Lang::English);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.feedback.text = "Something is wrong.".into();
        app.open_feedback(&ctx, Kind::Problem);
        settle(&ctx, &mut app, BIG);
        let commands = click(&ctx, &mut app, BIG, "fb_copy", 1.0);
        let report = render(&input_of(&app));
        // The title is a box of its own on the page: it comes first, on a line of its own,
        // and then the text exactly as the preview shows it.
        let text = format!("{}\n\n{}", report.title, report.text);
        assert_eq!(commands.len(), 1, "{commands:?}");
        assert!(matches!(&commands[0], OutputCommand::CopyText(copied) if *copied == text));
        assert!(text.starts_with("[Problem] Something is wrong.\n\n<details>"));
        assert_eq!(app.feedback.note, Note::Copied(text.len()));
        // The report is English whatever the language of the window.
        assert!(text.contains("### What happened") && text.contains("Input file type: STL"));
    }

    #[test]
    fn the_ticks_the_preview_and_the_close_button_answer_to_clicks() {
        let (mut app, _dir) = app_with_model(Lang::English);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.feedback.text = "Something is wrong.".into();
        app.open_feedback(&ctx, Kind::Problem);
        settle(&ctx, &mut app, BIG);

        // The model can be ticked and unticked, and both ticks are in the report.
        assert!(app.feedback.technical && !app.feedback.attach_model);
        click(&ctx, &mut app, BIG, "fb_model", 1.0);
        assert!(app.feedback.attach_model && !app.feedback.attach_result);
        let text = render(&input_of(&app)).text;
        assert!(
            text.contains("The reporter chose to attach: the model"),
            "{text}"
        );
        click(&ctx, &mut app, BIG, "fb_model", 3.0);
        assert!(!app.feedback.attach_model);

        // Preview, and back.
        click(&ctx, &mut app, BIG, "fb_preview", 4.0);
        assert_eq!(app.feedback.page, Page::Preview);
        let out = frame(&ctx, &mut app, BIG, 5.0);
        let back = Lang::English.t(Msg::FbBack);
        assert!(
            texts(&out).iter().any(|t| t.2.trim() == back),
            "the button says how to go back"
        );
        click(&ctx, &mut app, BIG, "fb_preview", 6.0);
        assert_eq!(app.feedback.page, Page::Form);

        // Close.
        click(&ctx, &mut app, BIG, "fb_close", 7.0);
        assert!(!app.feedback.open);
        assert_eq!(app.feedback.text, "Something is wrong.");
    }

    #[test]
    fn a_dropped_file_is_ignored_while_the_card_is_open() {
        let (mut app, dir) = app_with_model(Lang::English);
        let other = write_cube(&dir, "other.stl");
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.open_feedback(&ctx, Kind::Problem);
        let drop = |input: &mut egui::RawInput| {
            input.dropped_files.push(egui::DroppedFile {
                path: Some(other.clone()),
                ..Default::default()
            });
        };
        frame_with(&ctx, &mut app, BIG, 0.0, drop);
        assert_ne!(app.input.as_deref(), Some(other.as_path()));
        assert!(matches!(app.load, LoadState::Loaded(_)));
        // Closed, the same drop is taken.
        app.feedback.open = false;
        frame_with(&ctx, &mut app, BIG, 1.0, drop);
        assert_eq!(app.input.as_deref(), Some(other.as_path()));
    }

    #[test]
    fn escape_closes_the_card_and_keeps_the_text() {
        let (mut app, _dir) = app_with_model(Lang::English);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.feedback.text = "kept".into();
        app.open_feedback(&ctx, Kind::Problem);
        settle(&ctx, &mut app, BIG);
        frame_with(&ctx, &mut app, BIG, 1.0, |input| {
            input.events.push(egui::Event::Key {
                key: Key::Escape,
                physical_key: Some(Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        });
        assert!(!app.feedback.open);
        assert_eq!(app.feedback.text, "kept");
    }

    #[test]
    fn the_system_line_fills_once_and_keeps_what_the_person_typed() {
        let ctx = context(Theme::Dark, Cjk::Chinese);
        // The lookup is running: the field waits, then has the system.
        let mut app = App::default();
        let (tx, rx) = mpsc::channel();
        app.feedback.detect = Detect::Running(rx);
        app.open_feedback(&ctx, Kind::Problem);
        settle(&ctx, &mut app, BIG);
        assert!(app.feedback.system.is_empty());
        tx.send(os()).unwrap();
        frame(&ctx, &mut app, BIG, 1.0);
        assert_eq!(app.feedback.system, os().text);
        // A second opening does not look again and does not write over it.
        app.feedback.system = "My own words".into();
        app.feedback.system_edited = true;
        app.open_feedback(&ctx, Kind::Problem);
        frame(&ctx, &mut app, BIG, 2.0);
        assert_eq!(app.feedback.system, "My own words");

        // What the person typed before the lookup ended is kept when it ends.
        let mut app = App::default();
        let (tx, rx) = mpsc::channel();
        app.feedback.detect = Detect::Running(rx);
        app.open_feedback(&ctx, Kind::Problem);
        app.feedback.system = "typed first".into();
        app.feedback.system_edited = true;
        tx.send(os()).unwrap();
        frame(&ctx, &mut app, BIG, 0.0);
        assert_eq!(app.feedback.system, "typed first");
        // A lookup that never answers gives "unknown", not a hang.
        let mut app = App::default();
        let (tx, rx) = mpsc::channel::<SystemInfo>();
        app.feedback.detect = Detect::Running(rx);
        drop(tx);
        app.open_feedback(&ctx, Kind::Problem);
        frame(&ctx, &mut app, BIG, 0.0);
        assert!(
            app.feedback.system.contains("version unknown"),
            "{}",
            app.feedback.system
        );
    }

    #[test]
    fn a_model_that_failed_to_read_shows_its_error_and_no_path() {
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let mut app = App {
            input: Some("/home/jane/secret/bracket.stl".into()),
            load: LoadState::Failed(Failure::Error(solidify_core::Error::io(
                "/home/jane/secret/bracket.stl",
                std::io::Error::from(std::io::ErrorKind::PermissionDenied),
            ))),
            ..App::default()
        };
        app.feedback.detect = Detect::Done(os());
        app.feedback.text = "It does not open.".into();
        app.open_feedback(&ctx, Kind::Problem);
        // The type follows the file that failed; the file is gone, so it cannot be attached.
        assert_eq!(app.feedback.input, InputType::Format(InputFormat::Stl));
        let text = render(&input_of(&app)).text;
        assert!(
            text.contains("- Reading the model failed: a file could not be read or written: "),
            "{text}"
        );
        for private in ["jane", "secret", "bracket", "/home"] {
            assert!(!text.contains(private), "{private} in {text}");
        }
        settle(&ctx, &mut app, BIG);
    }

    #[test]
    fn the_hint_about_boxes_comes_exactly_with_the_letters_that_the_fonts_cannot_draw() {
        // What the card says for a text, in a window of this language.
        let hints = |lang: Lang, text: &str| {
            let (mut app, _dir) = app_with_model(lang);
            app.feedback.text = text.into();
            let ctx = context(Theme::Dark, Cjk::first_for(lang));
            app.open_feedback(&ctx, Kind::Problem);
            frame(&ctx, &mut app, BIG, 0.0);
            let out = frame(&ctx, &mut app, BIG, 0.5);
            let shown = texts(&out);
            let has = |wanted: &str| shown.iter().any(|t| t.2.contains(wanted));
            (has(lang.t(Msg::FbBoxesAny)), has(lang.t(Msg::FbBoxesHint)))
        };
        // Plain text, accents, Greek, Cyrillic and a line break: nothing is missing, in any
        // language of the window (the Chinese and Japanese windows said it always before).
        for lang in [Lang::English, Lang::Japanese, Lang::Chinese, Lang::Russian] {
            assert_eq!(
                hints(
                    lang,
                    "Plain text\nwith accents \u{e0}\u{e8} \u{3b1}\u{3b2} \u{43f}\u{440}"
                ),
                (false, false),
                "{lang:?}"
            );
        }
        assert_eq!(hints(Lang::Chinese, ""), (false, false));
        // Arabic, Hebrew, Thai and Hindi are boxes, and the hint says so in general words.
        for text in [
            "\u{645}\u{631}\u{62d}\u{628}\u{627}",
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd}",
            "\u{e2a}\u{e27}\u{e31}\u{e2a}\u{e14}\u{e35}",
            "\u{928}\u{92e}\u{938}\u{94d}\u{924}\u{947}",
        ] {
            assert_eq!(hints(Lang::English, text), (true, false), "{text}");
        }
        // Chinese and Japanese characters that the few hundred of the font do not have: the
        // hint about them. (One that the font has is not a box.)
        assert_eq!(hints(Lang::English, "\u{9f98}\u{9f9c}"), (false, true));
        assert_eq!(hints(Lang::Japanese, "ab \u{9f98}"), (false, true));
    }

    #[test]
    fn a_chosen_model_replaces_the_open_one_in_the_report_without_its_numbers() {
        let (mut app, dir) = app_with_model(Lang::English);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.feedback.text = "x".into();
        app.open_feedback(&ctx, Kind::Problem);
        let with = render(&input_of(&app)).text;
        assert!(with.contains("- Model: ASCII STL, triangles 12"), "{with}");

        let other = dir.join("scan.ply");
        std::fs::write(&other, "ply\n").unwrap();
        app.report_model_chosen(vec![other.clone()]);
        assert_eq!(app.feedback.chosen_file.as_deref(), Some(other.as_path()));
        assert_eq!(app.feedback.input, InputType::Format(InputFormat::Ply));
        assert!(!app.feedback.attach_model);
        let without = render(&input_of(&app)).text;
        assert!(
            !without.contains("- Model:"),
            "the numbers of another model: {without}"
        );
        assert!(!without.contains("Last result"));
        // The person's own choice of a type is kept.
        app.feedback.input = InputType::Other;
        app.feedback.input_edited = true;
        app.report_model_chosen(vec![dir.join("part.stl")]);
        assert_eq!(app.feedback.input, InputType::Other);
    }

    #[test]
    fn the_zip_is_written_with_what_was_ticked_and_its_size_is_told() {
        let (mut app, dir) = app_with_model(Lang::English);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let result = dir.join("part.step");
        std::fs::write(&result, "ISO-10303-21;\n".repeat(100)).unwrap();
        app.convert = ConvertState::Done(ExportReport {
            output: result,
            vertices: 8,
            edges: 12,
            faces: 6,
            planar_faces: 6,
            cylindrical_faces: 0,
            conical_faces: 0,
            toroidal_faces: 0,
            spherical_faces: 0,
            extruded_faces: 0,
            nurbs_faces: 0,
            solids: 1,
            voids: 0,
            bytes: 1400,
            max_deviation: 0.0,
            mean_deviation: 0.0,
            warnings: Vec::new(),
        });
        app.feedback.text = "Something is wrong.".into();
        app.open_feedback(&ctx, Kind::Problem);
        app.feedback.attach_model = true;
        app.feedback.attach_result = true;
        settle(&ctx, &mut app, BIG);

        // The dialog's answer, without a dialog: a name with the extension.
        let destination = dir.join("report.zip");
        app.bundle_dialog_done(
            &ctx,
            Outcome::Path(Some(destination.clone())),
            dir.join("never.zip"),
        );
        assert_eq!(app.feedback.note, Note::Saving);
        wait_for(&ctx, &mut app, BIG, 5.0, |app| {
            app.feedback.saving.is_none()
        });
        let Note::Saved {
            path,
            bytes,
            no_dialog,
        } = app.feedback.note.clone()
        else {
            panic!("saved: {:?}", app.feedback.note);
        };
        assert_eq!((path.as_path(), no_dialog), (destination.as_path(), false));
        let zip = std::fs::read(&destination).unwrap();
        assert_eq!(bytes, zip.len() as u64);
        let has = |name: &str| zip.windows(name.len()).any(|w| w == name.as_bytes());
        assert!(has("report.md") && has("model.stl") && has("result.step"));
        assert!(!has("part.stl") && !has("part.step") && !has("solidify_gui_test"));

        // A name with no extension gets `.zip`, and is not written over a file that exists.
        let plain = dir.join("again");
        app.bundle_dialog_done(
            &ctx,
            Outcome::Path(Some(plain.clone())),
            dir.join("never.zip"),
        );
        wait_for(&ctx, &mut app, BIG, 6.0, |app| {
            app.feedback.saving.is_none()
        });
        assert!(dir.join("again.zip").exists() && !plain.exists());
        app.bundle_dialog_done(&ctx, Outcome::Path(Some(plain)), dir.join("never.zip"));
        wait_for(&ctx, &mut app, BIG, 7.0, |app| {
            app.feedback.saving.is_none()
        });
        assert_eq!(
            app.feedback.note,
            Note::SaveFailed("a file with that name exists".into())
        );

        // No dialog on this computer: it goes where it was suggested, and the card says so.
        let suggested = dir.join("suggested.zip");
        app.bundle_dialog_done(&ctx, Outcome::Unavailable, suggested.clone());
        wait_for(&ctx, &mut app, BIG, 8.0, |app| {
            app.feedback.saving.is_none()
        });
        assert!(
            matches!(
                &app.feedback.note,
                Note::Saved {
                    no_dialog: true,
                    ..
                }
            ),
            "{:?}",
            app.feedback.note
        );
        assert!(suggested.exists());

        // A folder that is not there: the system's words, with no path.
        let nowhere = dir.join("no-such-folder").join("x.zip");
        app.bundle_dialog_done(&ctx, Outcome::Path(Some(nowhere)), dir.join("never.zip"));
        wait_for(&ctx, &mut app, BIG, 9.0, |app| {
            app.feedback.saving.is_none()
        });
        let Note::SaveFailed(reason) = &app.feedback.note else {
            panic!("{:?}", app.feedback.note);
        };
        assert!(
            !reason.contains("no-such-folder") && !reason.contains("solidify_gui_test"),
            "{reason}"
        );
    }

    #[test]
    fn a_frame_works_out_nothing_that_the_frame_before_did_not_have_to() {
        use crate::feedback::Made;
        let (mut app, dir) = app_with_model(Lang::English);
        let result = dir.join("part.step");
        std::fs::write(&result, "ISO-10303-21;\n").unwrap();
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.feedback.text = "The bore stays as triangles.".into();
        app.open_feedback(&ctx, Kind::Problem);
        settle(&ctx, &mut app, BIG);
        // Once, for the card that opened: the report, and the sizes of the files.
        assert_eq!(
            app.feedback.made,
            Made {
                reports: 1,
                files: 1
            }
        );
        // Twenty frames of nothing (the mouse moves, the clock runs): nothing more.
        for i in 0..20 {
            frame_with(&ctx, &mut app, BIG, 1.0 + f64::from(i) * 0.1, |input| {
                input
                    .events
                    .push(egui::Event::PointerMoved(pos2(300.0 + i as f32, 200.0)));
            });
        }
        assert_eq!(
            app.feedback.made,
            Made {
                reports: 1,
                files: 1
            }
        );

        // A letter typed: the report again, and not the disk.
        app.feedback.text.push_str(" More.");
        frame(&ctx, &mut app, BIG, 4.0);
        frame(&ctx, &mut app, BIG, 4.1);
        assert_eq!(
            app.feedback.made,
            Made {
                reports: 2,
                files: 1
            }
        );
        // A tick: the report again, and not the disk.
        app.feedback.attach_model = true;
        frame(&ctx, &mut app, BIG, 4.2);
        frame(&ctx, &mut app, BIG, 4.3);
        assert_eq!(
            app.feedback.made,
            Made {
                reports: 3,
                files: 1
            }
        );
        // Another language: the report again (the texts of the window changed, the card
        // checks its own letters against the fonts again), and not the disk.
        app.lang = Lang::Italian;
        frame(&ctx, &mut app, BIG, 4.4);
        frame(&ctx, &mut app, BIG, 4.5);
        assert_eq!(
            app.feedback.made,
            Made {
                reports: 4,
                files: 1
            }
        );
        // A conversion that ends while the card is open: there is a result now, so the disk is
        // asked for it, and the report has its numbers.
        app.convert = ConvertState::Done(export_report(result.clone()));
        frame(&ctx, &mut app, BIG, 4.6);
        frame(&ctx, &mut app, BIG, 4.7);
        assert_eq!(
            app.feedback.made,
            Made {
                reports: 5,
                files: 2
            }
        );
        // An action (a click on Preview): the disk again, once, and the same report.
        click(&ctx, &mut app, BIG, "fb_preview", 5.0);
        assert_eq!(
            app.feedback.made,
            Made {
                reports: 5,
                files: 3
            }
        );
        for i in 0..5 {
            frame(&ctx, &mut app, BIG, 8.0 + f64::from(i) * 0.1);
        }
        assert_eq!(
            app.feedback.made,
            Made {
                reports: 5,
                files: 3
            }
        );
        // The card opened again starts over.
        app.open_feedback(&ctx, Kind::Problem);
        frame(&ctx, &mut app, BIG, 9.0);
        assert_eq!(
            app.feedback.made,
            Made {
                reports: 6,
                files: 4
            }
        );
    }

    #[test]
    fn a_file_that_goes_while_the_card_is_open_is_noticed_at_the_next_action() {
        let (mut app, dir) = app_with_model(Lang::English);
        let model = app.model_path(None).unwrap();
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.feedback.text = "Something is wrong.".into();
        app.open_feedback(&ctx, Kind::Problem);
        app.feedback.attach_model = true;
        settle(&ctx, &mut app, BIG);
        let attached = |app: &App| {
            app.feedback
                .derived
                .as_ref()
                .expect("the card worked its report out")
                .input
                .model_attached
        };
        assert!(attached(&app));
        std::fs::remove_file(&model).unwrap();
        // The frames do not ask the disk: what was known stays until something is done.
        for i in 0..5 {
            frame(&ctx, &mut app, BIG, 1.0 + f64::from(i) * 0.1);
        }
        assert!(attached(&app));
        assert_eq!(app.feedback.made.files, 1);
        // Preview is an action: the disk is asked, the model is gone, and the tick with it.
        click(&ctx, &mut app, BIG, "fb_preview", 2.0);
        frame(&ctx, &mut app, BIG, 4.0);
        assert!(!attached(&app));
        let text = &app.feedback.derived.as_ref().unwrap().report.text;
        assert!(!text.contains("The reporter chose to attach"), "{text}");
        // Back at the form, the tick of a file that is gone is off.
        click(&ctx, &mut app, BIG, "fb_preview", 5.0);
        frame(&ctx, &mut app, BIG, 8.0);
        assert!(
            !app.feedback.attach_model,
            "a tick on a file that is gone goes off"
        );
        drop(dir);
    }

    #[test]
    fn after_choosing_a_file_the_result_belongs_to_the_open_model_and_to_no_other() {
        let (mut app, dir) = app_with_model(Lang::English);
        let open = app.model_path(None).unwrap();
        let result = dir.join("part.step");
        std::fs::write(&result, "ISO-10303-21;\n".repeat(10)).unwrap();
        app.convert = ConvertState::Done(export_report(result.clone()));
        let other = write_cube(&dir, "other.stl");
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.feedback.text = "Something is wrong.".into();
        app.open_feedback(&ctx, Kind::Problem);
        app.feedback.attach_result = true;
        app.feedback.attach_model = true;
        settle(&ctx, &mut app, BIG);
        let input = input_of(&app);
        assert!(input.result_attached && input.model_attached);
        let report = render(&input).text;
        assert!(report.contains("- Last result: faces 6"), "{report}");

        // Another model is chosen: its zip is its own, and the result of the open one is not
        // in it, not offered, not ticked, and its numbers are not in the report.
        app.report_model_chosen(vec![other.clone()]);
        assert!(!app.feedback.attach_result && !app.feedback.attach_model);
        assert_eq!(app.result_path_for(Some(&other)), None);
        assert_eq!(app.result_path_for(Some(&open)), Some(result.clone()));
        let input = input_of(&app);
        assert!(!input.result_attached && !input.model_attached);
        let report = render(&input).text;
        assert!(
            !report.contains("Last result") && !report.contains("- Model:"),
            "{report}"
        );
        let out = {
            frame(&ctx, &mut app, BIG, 1.0);
            frame(&ctx, &mut app, BIG, 1.5)
        };
        let shown = texts(&out);
        assert!(
            shown
                .iter()
                .any(|t| t.2.contains(Lang::English.t(Msg::FbNoResult))),
            "the card says that there is no result for this model"
        );
        assert!(
            !shown.iter().any(|t| t.2.contains("The result (")),
            "no tick for the result of the other model"
        );
        // The chosen file is the open model itself: it is the same model, and its result.
        app.report_model_chosen(vec![open.clone()]);
        assert!(app.chosen_is_open_model(app.feedback.chosen_file.as_deref()));
        frame(&ctx, &mut app, BIG, 2.0);
        let out = frame(&ctx, &mut app, BIG, 2.5);
        assert!(texts(&out).iter().any(|t| t.2.contains("The result (")));
    }

    #[test]
    fn the_zip_is_never_saved_over_the_model_or_the_result_not_even_a_chosen_one() {
        let (mut app, dir) = app_with_model(Lang::English);
        let open = app.model_path(None).unwrap();
        let result = dir.join("part.step");
        std::fs::write(&result, "ISO-10303-21;\n").unwrap();
        app.convert = ConvertState::Done(export_report(result.clone()));
        let other = write_cube(&dir, "other.stl");
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.feedback.text = "Something is wrong.".into();
        app.open_feedback(&ctx, Kind::Problem);
        // Nothing ticked: the model and the result are still not a place for a zip.
        let before = (
            std::fs::read(&open).unwrap(),
            std::fs::read(&result).unwrap(),
        );
        for (target, what) in [(open.clone(), "the model"), (result.clone(), "the result")] {
            app.feedback.note = Note::None;
            app.bundle_dialog_done(&ctx, Outcome::Path(Some(target)), dir.join("never.zip"));
            assert!(
                app.feedback.saving.is_none(),
                "{what}: nothing is being written"
            );
            let Note::SaveFailed(why) = &app.feedback.note else {
                panic!("{what}: {:?}", app.feedback.note);
            };
            assert_eq!(
                why,
                &format!("the zip would replace {what}: choose another name")
            );
            assert!(!why.contains("part.stl") && !why.contains("part.step"));
        }
        // A model chosen with "Choose a file..." is as much a model.
        app.report_model_chosen(vec![other.clone()]);
        app.bundle_dialog_done(
            &ctx,
            Outcome::Path(Some(other.clone())),
            dir.join("never.zip"),
        );
        assert!(matches!(&app.feedback.note, Note::SaveFailed(why) if why.contains("the model")));
        assert_eq!(
            (
                std::fs::read(&open).unwrap(),
                std::fs::read(&result).unwrap()
            ),
            before
        );
        assert!(std::fs::read(&other).unwrap().starts_with(b"solid"));
        // Another name is saved as usual.
        app.bundle_dialog_done(
            &ctx,
            Outcome::Path(Some(dir.join("ok.zip"))),
            dir.join("never.zip"),
        );
        wait_for(&ctx, &mut app, BIG, 3.0, |app| {
            app.feedback.saving.is_none()
        });
        assert!(
            matches!(&app.feedback.note, Note::Saved { .. }),
            "{:?}",
            app.feedback.note
        );
    }

    #[test]
    fn the_text_stays_after_the_page_is_opened_and_clear_empties_it() {
        let (mut app, _dir) = app_with_model(Lang::English);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        app.open_feedback(&ctx, Kind::Problem);
        settle(&ctx, &mut app, BIG);
        // Nothing to clear yet: no button.
        assert!(!app.probes.iter().any(|(n, _)| *n == "fb_clear"));
        app.feedback.text = "A person who must sign in opens the page twice.".into();
        settle(&ctx, &mut app, BIG);
        click(&ctx, &mut app, BIG, "fb_open", 1.0);
        assert_eq!(app.feedback.note, Note::Opened { cut: false });
        assert_eq!(
            app.feedback.text, "A person who must sign in opens the page twice.",
            "the text stays, for the second time"
        );
        // And once more: the same address.
        let commands = click(&ctx, &mut app, BIG, "fb_open", 3.0);
        assert_eq!(
            commands
                .iter()
                .filter(|c| matches!(c, OutputCommand::OpenUrl(_)))
                .count(),
            1
        );
        // Clear: the box is empty, the note about the page is gone, the box has the keyboard,
        // and the buttons wait for a text again.
        click(&ctx, &mut app, BIG, "fb_clear", 5.0);
        assert!(app.feedback.text.is_empty());
        assert_eq!(app.feedback.note, Note::None);
        frame(&ctx, &mut app, BIG, 7.0);
        assert!(
            !app.probes.iter().any(|(n, _)| *n == "fb_clear"),
            "nothing left to clear"
        );
        assert!(click(&ctx, &mut app, BIG, "fb_open", 8.0).is_empty());
        // The words of the button are the ones of the language.
        for &lang in Lang::ALL {
            assert!(!lang.t(Msg::FbClear).is_empty());
        }
    }

    #[test]
    fn a_box_that_is_full_says_so_and_the_card_keeps_its_layout() {
        let (mut app, _dir) = app_with_model(Lang::English);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let note = Lang::English.tf(Msg::FbTextCut, &[&MAX_TEXT_CHARS.to_string()]);
        assert!(note.contains("6000"), "{note}");
        let shows = |app: &mut App, text: String, t: f64| {
            app.feedback.text = text;
            app.open_feedback(&ctx, Kind::Problem);
            frame(&ctx, app, BIG, t);
            let out = frame(&ctx, app, BIG, t + 0.5);
            texts(&out).iter().any(|shown| shown.2.contains(&note))
        };
        assert!(!shows(&mut app, "a ".repeat(MAX_TEXT_CHARS / 2 - 1), 0.0));
        assert!(shows(&mut app, "a ".repeat(MAX_TEXT_CHARS / 2), 2.0));
        assert!(shows(&mut app, "\u{5de6}".repeat(MAX_TEXT_CHARS), 4.0));
    }

    #[test]
    fn the_hint_about_private_data_comes_with_a_windows_path_and_with_a_unix_path_after_a_quote() {
        let hint = |text: &str| {
            let (mut app, _dir) = app_with_model(Lang::English);
            app.feedback.text = text.into();
            let ctx = context(Theme::Dark, Cjk::Chinese);
            app.open_feedback(&ctx, Kind::Problem);
            frame(&ctx, &mut app, BIG, 0.0);
            let out = frame(&ctx, &mut app, BIG, 0.5);
            let wanted = Lang::English.t(Msg::FbLooksPrivate);
            texts(&out).iter().any(|t| t.2.contains(wanted))
        };
        assert!(hint(r"It fails on C:\Users\x"));
        assert!(hint("It says \"/home/jane/a.stl\" there"));
        assert!(hint("The file '/Users/Jane Doe/a.stl' fails"));
        assert!(hint("Write to jane@example.com"));
        assert!(!hint(
            "The bore on the left stays as triangles, 1/2 and w/o a cylinder"
        ));
        assert!(!hint(""));
    }

    /// Times the frames of the card with texts of the sizes that a person can paste: the number
    /// of milliseconds that a frame takes (a debug build: the numbers are for comparing).
    /// `cargo test -p solidify-gui measures_the_frames -- --ignored --nocapture`.
    #[test]
    #[ignore = "measures time and prints it"]
    fn measures_the_frames_of_the_card() {
        use std::time::Instant;
        let words = "the bore on the left stays as hundreds of triangles in the CAD ".repeat(500);
        let words: String = words.split(' ').take(6_000).collect::<Vec<_>>().join(" ");
        let cjk = "\u{5de6}\u{5074}\u{306e}\u{7a74}\u{3092}\u{78ba}\u{8a8d}".repeat(1_000);
        let cases: [(&str, &str, bool, Page); 6] = [
            ("closed", "", false, Page::Form),
            (
                "open, short",
                "The bore stays as triangles.",
                true,
                Page::Form,
            ),
            ("6,000 words", &words, true, Page::Form),
            ("6,000 CJK", &cjk, true, Page::Form),
            ("preview, words", &words, true, Page::Preview),
            ("preview, CJK", &cjk, true, Page::Preview),
        ];
        for (name, text, open, page) in cases {
            let (mut app, _dir) = app_with_model(Lang::English);
            let ctx = context(Theme::Dark, Cjk::Chinese);
            app.feedback.text = text.into();
            if open {
                app.open_feedback(&ctx, Kind::Problem);
                app.feedback.page = page;
            }
            for i in 0..6 {
                frame(&ctx, &mut app, BIG, i as f64 * 0.1);
            }
            let frames = 30;
            let started = Instant::now();
            for i in 0..frames {
                frame(&ctx, &mut app, BIG, 1.0 + i as f64 * 0.1);
            }
            let each = started.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
            eprintln!("FRAME {name:16} {each:8.2} ms");
        }
        // A person typing in a box that is nearly full: the text changes at every frame.
        for (name, text) in [("typing, words", &words), ("typing, CJK", &cjk)] {
            let (mut app, _dir) = app_with_model(Lang::English);
            let ctx = context(Theme::Dark, Cjk::Chinese);
            app.feedback.text = text.chars().take(5_900).collect();
            app.open_feedback(&ctx, Kind::Problem);
            for i in 0..6 {
                frame(&ctx, &mut app, BIG, i as f64 * 0.1);
            }
            let frames = 30;
            let started = Instant::now();
            for i in 0..frames {
                app.feedback.text.push('x');
                frame(&ctx, &mut app, BIG, 1.0 + f64::from(i) * 0.1);
            }
            let each = started.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
            eprintln!("FRAME {name:16} {each:8.2} ms");
        }
    }
}
