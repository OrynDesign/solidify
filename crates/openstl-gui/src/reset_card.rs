// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The card that asks before the settings are forgotten: Settings > Reset settings... opens it.
//!
//! ```text
//! +----------------------------------------------+
//! |  /!\  Reset settings                         |
//! |  Go back to the defaults (dark look,         |
//! |  English) and forget the recent files?       |
//! |                                              |
//! |  [      Cancel      ] [   Reset settings   ] |
//! +----------------------------------------------+
//! ```
//!
//! It stands where a native message box (`rfd::MessageDialog`, a Yes/No box in the look of the
//! system) stood: that one did not look like the window and, on Linux, needed `zenity`. The card
//! is drawn by hand in the look of the window, like the window of the Help menu (a modal card
//! over the stage; the area around it is dimmed and ignores the pointer, the keyboard focus
//! cannot leave it, and models dropped on the window are not taken while it is open). It needs
//! nothing from the system, so it cannot be missing, and its texts are the ones the native box
//! had (the title, the question) and the *Cancel* of the queue: no new text.
//!
//! What the person can do, and what each does:
//!
//! * **Cancel** or **Escape**: the card closes and nothing is changed.
//! * **Reset settings** (the confirm button): the card closes and the defaults are put in
//!   effect at once (`App::apply_defaults`: the settings file is deleted).
//! * A click on the dimmed area does nothing, as in the Help card: it is easy to click there by
//!   chance and the card asks for a deliberate answer.
//!
//! The keyboard starts on **Cancel**: a question that forgets things is answered by default
//! with the harmless button, so that Enter pressed twice (or held down, as it repeats) while
//! choosing the menu entry cannot reset anything. Tab and the arrow keys move between the two
//! buttons; Enter and Space press the button that has the focus, which shows a ring. The focus
//! never leaves the card: egui sends an arrow key to the nearest control in that direction, and
//! looks at the controls of the window under the dimmed area as well (they give the focus up
//! at once, as they cannot have it), so the card takes it back to the button that had it.
//!
//! Cancel is as wide as its word needs and the confirm button takes the rest of the row, so
//! that the longest words of the 17 languages fit; in a window too narrow even for that, the
//! buttons are stacked, the confirm button on top.

use eframe::egui::{
    self, Color32, FontId, Frame, Id, Key, Margin, Modifiers, Rect, Response, Sense, Stroke,
    UiBuilder, Vec2, pos2, vec2,
};

use crate::app::App;
use crate::i18n::{Lang, Msg};
use crate::icons::{self, Icon};
use crate::queue_view::secondary_button;
use crate::theme::{
    BUTTON_HEIGHT, INSPECTOR_RADIUS, Palette, STAGE_MARGIN, TEXT_BODY, TEXT_TITLE, semibold,
};
use crate::widgets;

/// The widest the card is.
const CARD_WIDTH: f32 = 440.0;
/// The narrowest it is made, in a window that is narrower still.
const CARD_MIN_WIDTH: f32 = 300.0;
/// Space between the edge of the card and what is in it.
const CARD_PADDING: i8 = 24;
/// Space between the parts of the card, and between the two buttons.
const GAP: f32 = 10.0;
/// Side of the warning mark before the title, and the space after it.
const MARK: f32 = 20.0;
const MARK_GAP: f32 = 10.0;
/// The least space between the words of a button and its edge.
const BUTTON_PAD: f32 = 16.0;
/// The least width of the Cancel button.
const CANCEL_MIN_WIDTH: f32 = 100.0;

/// What the card remembers between frames.
#[derive(Default)]
pub(crate) struct ResetCard {
    /// Whether the card is on screen.
    pub(crate) open: bool,
    /// The button that has the keyboard: `None` in the first frame of the card, in which it
    /// goes to *Cancel*.
    held: Option<Id>,
}

impl ResetCard {
    /// Settings > Reset settings...: puts the card on screen.
    pub(crate) fn ask(&mut self) {
        self.open = true;
        self.held = None;
    }
}

/// What the card asks for in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// Nothing happened.
    None,
    /// Cancel or Escape: the card closes, nothing is changed.
    Cancel,
    /// The confirm button: the card closes and the settings are reset.
    Confirm,
}

/// What a frame asks for, from what happened in it: whether the Cancel button was pressed, the
/// confirm button was pressed, and Escape was pressed. A reset is only ever asked by the confirm
/// button, and if something else is asked in the same frame the harmless answer wins.
fn decide(cancel: bool, confirm: bool, escape: bool) -> Act {
    if cancel || escape {
        Act::Cancel
    } else if confirm {
        Act::Confirm
    } else {
        Act::None
    }
}

/// What one frame of the card drew and asked for.
struct Seen {
    act: Act,
    /// Where the card, the Cancel button and the confirm button are (the tests look there).
    card: Rect,
    cancel: Rect,
    confirm: Rect,
}

impl App {
    /// Draws the card when it is open, and does what was asked of it. Called once a frame,
    /// after the stage and the other cards, so that it is on top.
    pub(crate) fn reset_card(&mut self, ctx: &egui::Context) {
        if !self.reset_card.open {
            return;
        }
        let mut held = self.reset_card.held;
        let seen = show(ctx, self.lang, &mut held);
        self.reset_card.held = held;
        self.probe("reset_card", seen.card);
        self.probe("reset_cancel", seen.cancel);
        self.probe("reset_confirm", seen.confirm);
        match seen.act {
            Act::None => {}
            Act::Cancel => self.reset_card.open = false,
            Act::Confirm => {
                self.reset_card.open = false;
                self.apply_defaults(ctx);
            }
        }
    }
}

/// The card in `lang`, over a dimmed window. `held` is the button that has the keyboard (see
/// [`keep_the_focus`]).
fn show(ctx: &egui::Context, lang: Lang, held: &mut Option<Id>) -> Seen {
    let p = Palette::of_context(ctx);
    let screen = ctx.content_rect();
    let width = CARD_WIDTH
        .min(screen.width() - 2.0 * STAGE_MARGIN)
        .max(CARD_MIN_WIDTH);
    // What is inside the padding and the outline.
    let inside = width - 2.0 * (f32::from(CARD_PADDING) + 1.0);

    let modal = egui::Modal::new(Id::new("reset_card"))
        .backdrop_color(Color32::from_black_alpha(110))
        // The surface of a pop-up, not the glass of the panels: what is under the dimmed area
        // must not show through the words.
        .frame(
            Frame::new()
                .fill(p.popup)
                .stroke(Stroke::new(1.0, p.glass_stroke))
                .corner_radius(INSPECTOR_RADIUS)
                .shadow(widgets::glass_shadow(p, 0.0))
                .inner_margin(Margin::same(CARD_PADDING)),
        )
        .show(ctx, |ui| {
            ui.set_width(inside);
            // The gaps are put in by hand.
            ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
            title(ui, p, lang);
            ui.add_space(GAP);
            question(ui, p, lang);
            ui.add_space(GAP * 2.0);
            let (cancel, confirm) = buttons(ui, p, lang);
            keep_the_focus(ui.ctx(), held, &cancel, &confirm);
            (
                cancel.clicked(),
                confirm.clicked(),
                cancel.rect,
                confirm.rect,
            )
        });
    let (cancel_clicked, confirm_clicked, cancel, confirm) = modal.inner;
    // Escape closes the card (a click on the dimmed area does not). A popup that is open has the
    // key first (none is, in this card: the menu has closed by the time it is on screen).
    let escape = modal.is_top_modal
        && !modal.any_popup_open
        && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    Seen {
        act: decide(cancel_clicked, confirm_clicked, escape),
        card: modal.response.rect,
        cancel,
        confirm,
    }
}

/// Keeps the keyboard on the two buttons. In the first frame of the card (`held` is `None`) it
/// goes to *Cancel*; afterwards, a focus that is on neither button (an arrow key sent it to a
/// control of the window behind the dimmed area, which gave it up, or it was lost) goes back to
/// the button that had it. `held` is that button.
fn keep_the_focus(
    ctx: &egui::Context,
    held: &mut Option<Id>,
    cancel: &Response,
    confirm: &Response,
) {
    match ctx.memory(|memory| memory.focused()) {
        Some(id) if id == cancel.id || id == confirm.id => *held = Some(id),
        _ => {
            let back = held.unwrap_or(cancel.id);
            ctx.memory_mut(|memory| memory.request_focus(back));
            *held = Some(back);
            // The ring is drawn by the next frame.
            ctx.request_repaint();
        }
    }
}

/// The warning mark and the title, which wraps in what is left of the line.
fn title(ui: &mut egui::Ui, p: &Palette, lang: Lang) {
    let width = ui.available_width();
    let painter = ui.painter().clone();
    let font = semibold(TEXT_TITLE);
    let galley = widgets::wrapped(
        &painter,
        lang.t(Msg::ResetTitle),
        font.clone(),
        p.text,
        width - MARK - MARK_GAP,
    );
    let line = painter.fonts_mut(|fonts| fonts.row_height(&font));
    let (rect, _) = ui.allocate_exact_size(vec2(width, galley.size().y.max(MARK)), Sense::hover());
    // The mark sits on the first line of the title.
    let mark = Rect::from_center_size(
        pos2(rect.left() + MARK / 2.0, rect.top() + line / 2.0),
        Vec2::splat(MARK),
    );
    icons::draw(&painter, Icon::Warning, mark, p.warn);
    painter.galley(
        pos2(rect.left() + MARK + MARK_GAP, rect.top()),
        galley,
        p.text,
    );
}

/// The question, wrapped across the card.
fn question(ui: &mut egui::Ui, p: &Palette, lang: Lang) {
    let width = ui.available_width();
    let painter = ui.painter().clone();
    let galley = widgets::wrapped(
        &painter,
        lang.t(Msg::ResetQuestion),
        FontId::proportional(TEXT_BODY),
        p.text,
        width,
    );
    let (rect, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    painter.galley(rect.min, galley, p.text);
}

/// The two buttons: *Cancel* as wide as its word needs and the confirm button across the rest
/// of the row, or, when the words of the confirm button do not fit in what is left, one above
/// the other (the confirm button first). Returns their responses, Cancel first.
fn buttons(ui: &mut egui::Ui, p: &Palette, lang: Lang) -> (Response, Response) {
    let (cancel_text, confirm_text) = (lang.t(Msg::QueueCancel), lang.t(Msg::ResetTitle));
    let width = ui.available_width();
    // The width of the words as the buttons set them, and the room they need (the main button
    // does not shorten its label: it must never be given less than this).
    let painter = ui.painter().clone();
    let needs = |text: &str| {
        painter
            .layout_no_wrap(text.to_string(), semibold(TEXT_BODY + 1.0), p.text)
            .size()
            .x
            + 2.0 * BUTTON_PAD
    };
    let cancel_width = needs(cancel_text).max(CANCEL_MIN_WIDTH);
    if width - GAP - cancel_width >= needs(confirm_text) {
        let (row, _) = ui.allocate_exact_size(vec2(width, BUTTON_HEIGHT), Sense::hover());
        let cancel_cell = Rect::from_min_size(row.min, vec2(cancel_width, BUTTON_HEIGHT));
        let confirm_cell = Rect::from_min_max(pos2(cancel_cell.right() + GAP, row.top()), row.max);
        let cancel = ui
            .scope_builder(UiBuilder::new().max_rect(cancel_cell), |ui| {
                secondary_button(ui, p, cancel_text, true, false)
            })
            .inner;
        let confirm = ui
            .scope_builder(UiBuilder::new().max_rect(confirm_cell), |ui| {
                widgets::primary_button(ui, confirm_text, true, false)
            })
            .inner;
        (cancel, confirm)
    } else {
        let confirm = widgets::primary_button(ui, confirm_text, true, false);
        ui.add_space(GAP);
        let cancel = secondary_button(ui, p, cancel_text, true, false);
        (cancel, confirm)
    }
}

#[cfg(test)]
mod tests {
    //! The card is drawn without a display, as the rest of the window is (see the tests of
    //! `app.rs`): egui lays out and paints into shapes in memory, and the frames are given
    //! the clicks and the keys of a person. What a window of the real system does with it
    //! (the look on a screen, the keyboard of Windows, Linux and macOS) has not been seen.

    use std::path::{Path, PathBuf};

    use eframe::egui::{Event, FullOutput, Pos2, RawInput, Theme};

    use super::*;
    use crate::app::LoadState;
    use crate::app::tests::{
        click_in, context, frame_with, rings, scratch_dir, texts, with_model, write_cube,
    };
    use crate::fonts::Cjk;
    use crate::model_colour::Rgb;
    use crate::settings::{Surfaces, ThemeChoice};

    const BIG: Vec2 = Vec2::new(1100.0, 720.0);
    const SMALL: Vec2 = Vec2::new(860.0, 560.0);
    /// Smaller than the window may be made: the card must still fit.
    const TINY: Vec2 = Vec2::new(700.0, 480.0);

    /// A window and the clock of its frames, so that a test reads like what a person does.
    struct Rig {
        ctx: egui::Context,
        app: App,
        size: Vec2,
        time: f64,
    }

    impl Rig {
        fn new(app: App, theme: Theme, size: Vec2) -> Rig {
            let ctx = context(theme, Cjk::first_for(app.lang));
            Rig {
                ctx,
                app,
                size,
                time: 0.0,
            }
        }

        /// A window with settings that a reset would forget, in a file of their own.
        fn customised(dir: &Path, size: Vec2) -> Rig {
            let app = App {
                settings_path: Some(dir.join("settings.txt")),
                ..App::default()
            };
            let mut rig = Rig::new(app, Theme::Dark, size);
            rig.app.set_theme(&rig.ctx, ThemeChoice::Light);
            rig.app.set_language(&rig.ctx, Lang::Italian);
            rig.app.set_surfaces(Surfaces::Triangles);
            rig.app.model_colour = Some(Rgb::new(61, 108, 240));
            rig.app.recent = vec![PathBuf::from("/models/a.stl")];
            rig.app.save_settings();
            rig
        }

        fn frame_with(&mut self, more_input: impl FnOnce(&mut RawInput)) -> FullOutput {
            self.time += 0.1;
            frame_with(&self.ctx, &mut self.app, self.size, self.time, more_input)
        }

        fn frame(&mut self) -> FullOutput {
            self.frame_with(|_| {})
        }

        /// Frames until what was opened has settled.
        fn settle(&mut self) -> FullOutput {
            let mut out = self.frame();
            for _ in 0..3 {
                out = self.frame();
            }
            out
        }

        /// One frame in which `key` is pressed.
        fn press(&mut self, key: Key) -> FullOutput {
            self.frame_with(|input| {
                input.events.push(Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            })
        }

        /// A click at `pos` (seven frames: the pointer arrives, is pressed and let go).
        fn click(&mut self, pos: Pos2) -> FullOutput {
            let out = click_in(&self.ctx, &mut self.app, self.size, pos, self.time + 0.1);
            self.time += 0.7;
            out
        }

        fn probe(&self, name: &str) -> Rect {
            self.app
                .probes
                .iter()
                .find(|(n, _)| *n == name)
                .unwrap_or_else(|| panic!("{name} was not drawn"))
                .1
        }

        fn click_on(&mut self, name: &str) -> FullOutput {
            let at = self.probe(name).center();
            self.click(at)
        }

        fn has_focus(&self) -> bool {
            self.ctx.memory(|memory| memory.focused()).is_some()
        }

        /// Whether the settings are what `customised` made them.
        fn is_customised(&self) -> bool {
            let path = self.app.settings_path.as_deref().unwrap();
            path.exists()
                && self.app.theme == ThemeChoice::Light
                && self.app.lang == Lang::Italian
                && self.app.surfaces == Surfaces::Triangles
                && self.app.model_colour == Some(Rgb::new(61, 108, 240))
                && self.app.recent == [PathBuf::from("/models/a.stl")]
        }

        /// Whether the settings are the defaults and the file is gone.
        fn is_default(&self) -> bool {
            let path = self.app.settings_path.as_deref().unwrap();
            !path.exists()
                && self.app.theme == ThemeChoice::Dark
                && self.app.lang == Lang::English
                && self.app.surfaces == Surfaces::Aligned
                && self.app.model_colour.is_none()
                && self.app.recent.is_empty()
        }
    }

    #[test]
    fn only_the_confirm_button_resets_and_the_harmless_answer_wins_a_tie() {
        assert_eq!(decide(false, false, false), Act::None);
        assert_eq!(decide(true, false, false), Act::Cancel);
        assert_eq!(decide(false, false, true), Act::Cancel);
        assert_eq!(decide(false, true, false), Act::Confirm);
        // Two things in one frame never make a reset.
        assert_eq!(decide(false, true, true), Act::Cancel);
        assert_eq!(decide(true, true, false), Act::Cancel);
        assert_eq!(decide(true, true, true), Act::Cancel);
    }

    #[test]
    fn asking_puts_the_card_on_screen_with_no_native_dialog_and_changes_nothing() {
        let dir = scratch_dir("reset_ask");
        let mut rig = Rig::customised(&dir, BIG);
        let written = std::fs::read_to_string(dir.join("settings.txt")).unwrap();
        assert!(!rig.app.reset_card.open);
        rig.app.reset_settings();
        assert!(rig.app.reset_card.open);
        // The question is the window's own: no native dialog is started, so none can be missing.
        assert!(rig.app.dialog.is_none());
        let out = rig.settle();
        // The texts of the native box: the title, the question, and the Cancel of the queue.
        let lang = Lang::Italian;
        let painted: Vec<String> = texts(&out).into_iter().map(|t| t.2).collect();
        for wanted in [
            lang.t(Msg::ResetTitle),
            lang.t(Msg::ResetQuestion),
            lang.t(Msg::QueueCancel),
        ] {
            assert!(
                painted.iter().any(|t| t == wanted),
                "{wanted:?} is not painted"
            );
        }
        // The title is on the card twice: as the heading and on the confirm button.
        assert_eq!(
            painted
                .iter()
                .filter(|text| *text == lang.t(Msg::ResetTitle))
                .count(),
            2
        );
        // Opening forgets nothing, and the keyboard is in the card.
        assert!(rig.is_customised());
        assert_eq!(
            std::fs::read_to_string(dir.join("settings.txt")).unwrap(),
            written
        );
        assert!(rig.has_focus(), "the keyboard goes to the card");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_forgets_nothing_and_the_confirm_button_resets_at_once() {
        let dir = scratch_dir("reset_buttons");
        let mut rig = Rig::customised(&dir, BIG);

        rig.app.reset_settings();
        rig.settle();
        rig.click_on("reset_cancel");
        assert!(!rig.app.reset_card.open, "Cancel closes the card");
        assert!(rig.is_customised(), "and resets nothing");
        // Closed, it is not drawn.
        rig.frame();
        assert!(rig.app.probes.iter().all(|(n, _)| *n != "reset_card"));

        // Asked again, the confirm button resets: the file is deleted and the defaults are in
        // effect, in the window that is on screen.
        rig.app.reset_settings();
        rig.settle();
        rig.click_on("reset_confirm");
        assert!(
            !rig.app.reset_card.open,
            "the confirm button closes the card"
        );
        assert!(rig.is_default());
        assert_eq!(rig.ctx.theme(), Theme::Dark);
        let out = rig.settle();
        assert!(!out.shapes.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn escape_cancels_and_a_click_on_the_dimmed_area_does_not() {
        let dir = scratch_dir("reset_escape");
        let mut rig = Rig::customised(&dir, BIG);

        rig.app.reset_settings();
        rig.settle();
        // A click far from the card (the dimmed area) leaves the question where it is.
        let card = rig.probe("reset_card");
        let away = Pos2::new(card.left() - 60.0, card.top() - 60.0);
        rig.click(away);
        assert!(rig.app.reset_card.open);
        assert!(rig.is_customised());

        rig.press(Key::Escape);
        assert!(!rig.app.reset_card.open, "Escape closes the card");
        assert!(rig.is_customised(), "and resets nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_keyboard_starts_on_cancel_and_tab_reaches_the_confirm_button() {
        let dir = scratch_dir("reset_keys");
        // Enter, as it comes in the first moments: the harmless button.
        let mut rig = Rig::customised(&dir, BIG);
        rig.app.reset_settings();
        rig.settle();
        rig.press(Key::Enter);
        assert!(!rig.app.reset_card.open);
        assert!(
            rig.is_customised(),
            "Enter on a card that has just opened resets nothing"
        );

        // Tab goes on to the confirm button, and Enter presses it.
        rig.app.reset_settings();
        rig.settle();
        rig.press(Key::Tab);
        rig.frame();
        rig.press(Key::Enter);
        assert!(!rig.app.reset_card.open);
        assert!(rig.is_default(), "Tab, Enter: the confirm button");

        // The focus stays in the card: two tabs come back to Cancel (no control of the window
        // behind the dimmed area is in the way), and Enter cancels.
        let mut rig = Rig::customised(&dir, BIG);
        rig.app.reset_settings();
        rig.settle();
        for _ in 0..2 {
            rig.press(Key::Tab);
            rig.frame();
        }
        rig.press(Key::Enter);
        assert!(!rig.app.reset_card.open);
        assert!(rig.is_customised(), "Tab, Tab, Enter: back on Cancel");

        // Shift+Tab goes the other way round, and from Cancel it comes to the same button.
        let mut rig = Rig::customised(&dir, BIG);
        rig.app.reset_settings();
        rig.settle();
        rig.frame_with(|input| {
            input.events.push(Event::Key {
                key: Key::Tab,
                physical_key: Some(Key::Tab),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::SHIFT,
            });
        });
        rig.frame();
        rig.press(Key::Enter);
        assert!(!rig.app.reset_card.open);
        assert!(rig.is_default(), "Shift+Tab, Enter: the confirm button");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_keyboard_never_leaves_the_card_whatever_arrow_is_pressed() {
        let dir = scratch_dir("reset_arrows");
        let mut rig = Rig::customised(&dir, BIG);
        rig.app.reset_settings();
        rig.settle();
        let focused = |rig: &Rig| rig.ctx.memory(|memory| memory.focused());
        assert!(focused(&rig).is_some() && focused(&rig) == rig.app.reset_card.held);

        // egui sends an arrow key to the nearest control in its direction, and the window under
        // the dimmed area has some (the selector of the input type, for one): the focus that
        // went there is given up by that control at the next frame, and the card takes the
        // keyboard back to a button of its own.
        for key in [
            Key::ArrowDown,
            Key::ArrowUp,
            Key::ArrowRight,
            Key::ArrowDown,
            Key::ArrowLeft,
            Key::ArrowUp,
        ] {
            rig.press(key);
            rig.frame();
            rig.frame();
            assert!(
                focused(&rig).is_some() && focused(&rig) == rig.app.reset_card.held,
                "{key:?} took the keyboard out of the card"
            );
        }
        // Enter is still answered by the card, one way or the other.
        rig.press(Key::Enter);
        assert!(!rig.app.reset_card.open);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_behind_the_card_is_out_of_reach_while_it_is_open() {
        let dir = scratch_dir("reset_modal");
        let other = write_cube(&dir, "other.stl");
        let mut rig = Rig::new(with_model(Lang::English), Theme::Dark, BIG);
        rig.app.reset_settings();
        rig.settle();

        // A menu of the top bar does not open under a click.
        rig.click_on("menu_file");
        assert!(!egui::Popup::is_any_open(&rig.ctx), "the menu stayed shut");
        assert!(rig.app.reset_card.open);

        // A dropped model is not taken, as with the other windows of the program.
        let before = rig.app.input.clone();
        rig.frame_with(|input| {
            input.dropped_files.push(egui::DroppedFile {
                path: Some(other.clone()),
                ..Default::default()
            });
        });
        assert_eq!(rig.app.input, before);
        assert!(matches!(rig.app.load, LoadState::Loaded(_)));

        // Closed, the menu answers again.
        rig.click_on("reset_cancel");
        assert!(!rig.app.reset_card.open);
        rig.click_on("menu_file");
        assert!(egui::Popup::is_any_open(&rig.ctx));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_question_at_a_time() {
        // Not while the window of the Help menu has the window.
        let mut app = App::default();
        app.feedback.open = true;
        app.reset_settings();
        assert!(!app.reset_card.open);
        // Asked twice, it is one card, and it is asked again after an answer.
        let mut app = App::default();
        app.reset_settings();
        app.reset_settings();
        assert!(app.reset_card.open);
    }

    #[test]
    fn escape_closes_the_card_first_and_the_colour_card_behind_it_after() {
        let mut rig = Rig::new(App::default(), Theme::Dark, BIG);
        rig.app.colour_card.open = true;
        rig.settle();
        rig.app.reset_settings();
        rig.settle();
        rig.press(Key::Escape);
        assert!(!rig.app.reset_card.open, "the card in front took the key");
        assert!(rig.app.colour_card.open, "the card behind did not");
        rig.press(Key::Escape);
        assert!(
            !rig.app.colour_card.open,
            "the next Escape is the colour card's"
        );
    }

    /// Clicks Settings and then Reset settings... in the menu, as a person does.
    #[test]
    fn the_menu_entry_opens_the_card_and_escape_closes_it_again() {
        let mut rig = Rig::new(App::default(), Theme::Dark, BIG);
        rig.settle();
        rig.click_on("menu_settings");
        let out = rig.frame();
        let entry = texts(&out)
            .into_iter()
            .find(|text| text.2.trim() == "Reset settings...")
            .expect("the entry is in the Settings menu")
            .0
            .center();
        rig.click(entry);
        assert!(rig.app.reset_card.open, "the entry opens the card");
        assert!(rig.app.dialog.is_none(), "and no native dialog");
        rig.settle();
        // A menu that is still open would take the key: the card must not be stuck behind it.
        rig.press(Key::Escape);
        assert!(!rig.app.reset_card.open);
    }

    #[test]
    fn the_ring_of_the_keyboard_focus_is_on_the_button_that_has_it() {
        let mut rig = Rig::new(App::default(), Theme::Dark, BIG);
        rig.app.reset_settings();
        let out = rig.settle();
        let p = Palette::of_context(&rig.ctx);
        // The keyboard starts on Cancel, and the ring says so...
        assert_eq!(rings(&out, p), [rig.probe("reset_cancel").expand(3.0)]);
        // ...and Tab takes it, and the ring, to the confirm button.
        rig.press(Key::Tab);
        let out = rig.frame();
        assert_eq!(rings(&out, p), [rig.probe("reset_confirm").expand(3.0)]);
    }

    /// The texts that the card painted: those of `with` that `without` (the same window with
    /// the card closed) does not have.
    fn card_texts(with: &FullOutput, without: &FullOutput) -> Vec<(Rect, Rect, String)> {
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
        mine
    }

    /// The texts that were cut short with an ellipsis.
    fn elided(out: &FullOutput) -> Vec<String> {
        fn walk(shape: &egui::Shape, found: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) if text.galley.elided => {
                    found.push(text.galley.job.text.clone());
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for clipped in &out.shapes {
            walk(&clipped.shape, &mut found);
        }
        found
    }

    /// What is wrong with the card of `lang` in a window of `size` (judged on its own: the
    /// window under the dimmed area is left out), and where its two buttons are.
    fn judge(lang: Lang, theme: Theme, size: Vec2) -> (Vec<String>, Rect, Rect) {
        let slack = 1.0;
        let name = format!("{lang:?} {theme:?} {size:?}");
        let app = || App {
            lang,
            ..App::default()
        };
        let mut rig = Rig::new(app(), theme, size);
        let mut closed = Rig::new(app(), theme, size);
        rig.app.reset_settings();
        let with = rig.settle();
        let without = closed.settle();

        let mut failures = Vec::new();
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let (card, cancel, confirm) = (
            rig.probe("reset_card"),
            rig.probe("reset_cancel"),
            rig.probe("reset_confirm"),
        );
        // The card is in the window and in the middle of it.
        let margin = (size.x - card.width()).min(2.0 * STAGE_MARGIN) / 2.0;
        if !screen.shrink(margin - slack).contains_rect(card) {
            failures.push(format!("{name}: the card {card:?} is not in the window"));
        }
        if (card.center() - screen.center()).length() > slack {
            failures.push(format!("{name}: the card {card:?} is not centred"));
        }
        // The buttons are in the card, apart, and wide enough to press.
        for (what, button) in [("Cancel", cancel), ("confirm", confirm)] {
            if !card.contains_rect(button) {
                failures.push(format!("{name}: {what} {button:?} is out of {card:?}"));
            }
            if button.width() < 80.0 || button.height() < 30.0 {
                failures.push(format!("{name}: {what} {button:?} is too small"));
            }
        }
        if cancel.intersects(confirm) {
            failures.push(format!(
                "{name}: the buttons overlap {cancel:?} {confirm:?}"
            ));
        }

        // The words: none cut short, none out of its button or the card, none on another.
        for cut in elided(&with) {
            failures.push(format!("{name}: {cut:?} is cut short"));
        }
        let mine = card_texts(&with, &without);
        for (rect, clip, text) in &mine {
            if rect.left() < clip.left() - slack || rect.right() > clip.right() + slack {
                failures.push(format!("{name}: {text:?} spills out of {clip:?}: {rect:?}"));
            }
            // The words of Cancel are in its button; those of the title that are low in the card
            // are on the confirm button; the rest is in the card.
            let room = if text == lang.t(Msg::QueueCancel) {
                cancel
            } else if text == lang.t(Msg::ResetTitle) && rect.center().y > card.top() + 60.0 {
                confirm
            } else {
                card
            };
            if !room.expand(slack).contains_rect(*rect) {
                failures.push(format!("{name}: {text:?} {rect:?} is out of {room:?}"));
            }
        }
        for (i, (a, _, text_a)) in mine.iter().enumerate() {
            for (b, _, text_b) in &mine[i + 1..] {
                let both = a.intersect(*b);
                if both.width() > 2.0 && both.height() > 3.0 {
                    failures.push(format!("{name}: {text_a:?} overlaps {text_b:?}"));
                }
            }
        }
        // The heading, the question and the two buttons are all there.
        let painted: Vec<&str> = mine.iter().map(|t| t.2.as_str()).collect();
        for wanted in [
            lang.t(Msg::ResetTitle),
            lang.t(Msg::ResetQuestion),
            lang.t(Msg::QueueCancel),
        ] {
            if !painted.contains(&wanted) {
                failures.push(format!("{name}: {wanted:?} is not painted"));
            }
        }
        (failures, cancel, confirm)
    }

    #[test]
    fn the_card_fits_in_every_language_theme_and_size_with_the_buttons_in_one_row() {
        let mut failures = Vec::new();
        for &lang in Lang::ALL {
            for theme in [Theme::Light, Theme::Dark] {
                for size in [TINY, SMALL, BIG] {
                    let (problems, cancel, confirm) = judge(lang, theme, size);
                    failures.extend(problems);
                    // Cancel on the left, the confirm button after it, on the same line: the
                    // words of the 17 languages fit that way at the width of the card.
                    let name = format!("{lang:?} {theme:?} {size:?}");
                    if (cancel.center().y - confirm.center().y).abs() > 1.0
                        || cancel.right() > confirm.left()
                    {
                        failures.push(format!(
                            "{name}: the buttons are not side by side {cancel:?} {confirm:?}"
                        ));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn a_window_too_narrow_for_the_words_stacks_the_buttons_with_the_confirm_button_on_top() {
        // Narrower than the window can be made: the fall-back for the words that do not fit.
        let narrow = Vec2::new(340.0, 560.0);
        let mut failures = Vec::new();
        let mut stacked = Vec::new();
        for &lang in Lang::ALL {
            let (problems, cancel, confirm) = judge(lang, Theme::Dark, narrow);
            failures.extend(problems);
            if cancel.top() >= confirm.bottom() {
                stacked.push(lang);
                if (cancel.center().x - confirm.center().x).abs() > 1.0 {
                    failures.push(format!("{lang:?}: stacked but not aligned"));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        // The long words are the ones that stack (German and French have the longest), and the
        // short ones do not need to.
        assert!(stacked.contains(&Lang::German), "{stacked:?}");
        assert!(stacked.contains(&Lang::French), "{stacked:?}");
        assert!(!stacked.contains(&Lang::Chinese), "{stacked:?}");
    }
}
