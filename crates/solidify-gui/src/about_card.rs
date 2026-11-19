// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The card of Help > About Solidify...: the name and the version, the copyright, the short
//! notice of the GNU General Public License, two addresses and a line that points to `NOTICE`.
//!
//! ```text
//! +----------------------------------------------------+
//! |  About Solidify                                    |
//! |  Solidify 0.1.0 (ab12cd3)                          |
//! |  Copyright (c) 2026 Edoardo Guerra                 |
//! |                                                    |
//! |  This program is free software: ...                |
//! |  This program is distributed in the hope ...       |
//! |  You should have received a copy ...               |
//! |                                                    |
//! |  GNU General Public License, version 3             |
//! |  https://www.gnu.org/licenses/gpl-3.0.html         |
//! |  Source code and project page                      |
//! |  https://github.com/OrynDesign/Solidify            |
//! |                                                    |
//! |  The file NOTICE ... has the additional terms ...  |
//! |  [                    Close                      ] |
//! +----------------------------------------------------+
//! ```
//!
//! It is drawn like the card of `reset_card.rs` and the window of the Help menu: a modal card
//! over the stage, the area around it dimmed and deaf to the pointer, the keyboard focus cannot
//! leave it, and models dropped on the window are not taken while it is open. What it says is
//! made by `about.rs` (English in every language; only the title is translated, and the
//! *Close* button is the one of the Help window: no other new text).
//!
//! What the person can do:
//!
//! * **Close** or **Escape**: the card closes. A click on the dimmed area does nothing.
//! * Click an address, or reach it with Tab and press Enter or Space: the browser opens it
//!   (`Context::open_url`, as the Help window opens the issue page). The address is written on
//!   the card, so that it can be read and typed without a browser.
//!
//! The keyboard starts on **Close**; Tab and the arrow keys move between it and the two
//! addresses, and the focus never leaves the card (see [`keep_the_focus`]). On a window that is
//! too low for the whole text the body scrolls and the *Close* button stays in view.

use eframe::egui::style::ScrollStyle;
use eframe::egui::{
    self, Color32, CursorIcon, FontId, Frame, Id, Key, Margin, Modifiers, Rect, Response,
    ScrollArea, Sense, Stroke, WidgetInfo, WidgetType, pos2, vec2,
};

use crate::about::{self, About, Link};
use crate::app::App;
use crate::feedback;
use crate::i18n::{Lang, Msg};
use crate::icons;
use crate::theme::{
    BUTTON_HEIGHT, INSPECTOR_RADIUS, Palette, STAGE_MARGIN, TEXT_BODY, TEXT_SMALL, TEXT_TITLE,
    semibold,
};
use crate::widgets;

/// The widest the card is.
const CARD_WIDTH: f32 = 560.0;
/// The narrowest it is made, in a window that is narrower still.
const CARD_MIN_WIDTH: f32 = 300.0;
/// Space between the edge of the card and what is in it.
const CARD_PADDING: i8 = 24;
/// Space between the parts of the card.
const GAP: f32 = 10.0;
/// The mark at the left of the title, and the space between it and the title.
const LOGO: f32 = 34.0;
const LOGO_GAP: f32 = 12.0;

/// What the card remembers between frames.
#[derive(Default)]
pub(crate) struct AboutCard {
    /// Whether the card is on screen.
    pub(crate) open: bool,
    /// The control that has the keyboard: `None` in the first frame of the card, in which it
    /// goes to *Close*.
    held: Option<Id>,
}

impl AboutCard {
    /// Help > About Solidify...: puts the card on screen.
    pub(crate) fn show_it(&mut self) {
        self.open = true;
        self.held = None;
    }
}

/// What the card asks for in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// Nothing happened.
    None,
    /// Close or Escape: the card closes.
    Close,
    /// An address was clicked, or pressed with the keyboard: the browser opens it.
    Open(&'static str),
}

/// What a frame asks for: the card closes when the Close button or Escape is pressed (and that
/// wins over an address pressed in the same frame), otherwise the address that was pressed opens.
fn decide(close: bool, escape: bool, address: Option<&'static str>) -> Act {
    if close || escape {
        Act::Close
    } else if let Some(url) = address {
        Act::Open(url)
    } else {
        Act::None
    }
}

/// What one frame of the card drew and asked for.
struct Seen {
    act: Act,
    /// Where the card and its controls are (the tests look there).
    card: Rect,
    close: Rect,
    licence: Rect,
    source: Rect,
}

impl App {
    /// Draws the card when it is open, and does what was asked of it. Called once a frame,
    /// after the stage and the other cards, so that it is on top.
    pub(crate) fn about_card(&mut self, ctx: &egui::Context) {
        if !self.about_card.open {
            return;
        }
        let mut held = self.about_card.held;
        let words = about::about(&feedback::program_version());
        let seen = show(ctx, self.lang, &words, &mut held);
        self.about_card.held = held;
        self.probe("about_card", seen.card);
        self.probe("about_close", seen.close);
        self.probe("about_licence", seen.licence);
        self.probe("about_source", seen.source);
        match seen.act {
            Act::None => {}
            Act::Close => self.about_card.open = false,
            Act::Open(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
        }
    }

    /// Help > About Solidify...: opens the card. Not while a dialog or the window of the Help
    /// menu is open: one thing at a time.
    pub(crate) fn open_about(&mut self) {
        if self.dialog.is_some() || self.feedback.open || self.reset_card.open {
            return;
        }
        self.about_card.show_it();
    }
}

/// The card in `lang`, over a dimmed window. `held` is the control that has the keyboard (see
/// [`keep_the_focus`]).
fn show(ctx: &egui::Context, lang: Lang, words: &About, held: &mut Option<Id>) -> Seen {
    let p = Palette::of_context(ctx);
    let screen = ctx.content_rect();
    let width = CARD_WIDTH
        .min(screen.width() - 2.0 * STAGE_MARGIN)
        .max(CARD_MIN_WIDTH);
    // What is inside the padding and the outline.
    let inside = width - 2.0 * (f32::from(CARD_PADDING) + 1.0);
    // The room for the body: what the window leaves, less the padding, the title, the button
    // and the gaps around them.
    let title_height = (TEXT_TITLE * 1.5).max(LOGO);
    let body_room = (screen.height()
        - 2.0 * STAGE_MARGIN
        - 2.0 * (f32::from(CARD_PADDING) + 1.0)
        - title_height
        - BUTTON_HEIGHT
        - 3.0 * GAP)
        .max(80.0);

    let modal = egui::Modal::new(Id::new("about_card"))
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
            // A bar that takes its own room, so that it is plain that there is more below.
            ui.style_mut().spacing.scroll = ScrollStyle::solid();
            let width = ui.available_width();
            let painter = ui.painter().clone();
            // The mark, and the title beside it.
            let galley = widgets::wrapped(
                &painter,
                lang.t(Msg::AboutTitle),
                semibold(TEXT_TITLE),
                p.text,
                width - LOGO - LOGO_GAP,
            );
            let (rect, _) =
                ui.allocate_exact_size(vec2(width, galley.size().y.max(LOGO)), Sense::hover());
            icons::logo(
                &painter,
                Rect::from_min_size(rect.min, vec2(LOGO, LOGO)),
                false,
            );
            let text_at = pos2(
                rect.left() + LOGO + LOGO_GAP,
                rect.center().y - galley.size().y / 2.0,
            );
            painter.galley(text_at, galley, p.text);
            ui.add_space(GAP);

            let (licence, source) = ScrollArea::vertical()
                .max_height(body_room)
                .auto_shrink([false, true])
                .show(ui, |ui| body(ui, p, words))
                .inner;
            ui.add_space(GAP * 2.0);
            let close = widgets::primary_button(ui, lang.t(Msg::FbClose), true, false);
            keep_the_focus(ui.ctx(), held, &[&close, &licence, &source]);
            (close.clicked(), close.rect, licence, source)
        });
    let (close_clicked, close, licence, source) = modal.inner;
    // Escape closes the card (a click on the dimmed area does not). A popup that is open has the
    // key first (none is, in this card: the menu has closed by the time it is on screen).
    let escape = modal.is_top_modal
        && !modal.any_popup_open
        && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    let address = [(&licence, words.licence), (&source, words.source)]
        .into_iter()
        .find_map(|(response, link)| response.clicked().then_some(link.url));
    Seen {
        act: decide(close_clicked, escape, address),
        card: modal.response.rect,
        close,
        licence: licence.rect,
        source: source.rect,
    }
}

/// Keeps the keyboard on the controls of the card. In the first frame (`held` is `None`) it goes
/// to the first of them, *Close*; afterwards, a focus that is on none of them (an arrow key sent
/// it to a control of the window behind the dimmed area, which gave it up, or it was lost) goes
/// back to the control that had it. `held` is that control.
fn keep_the_focus(ctx: &egui::Context, held: &mut Option<Id>, controls: &[&Response]) {
    match ctx.memory(|memory| memory.focused()) {
        Some(id) if controls.iter().any(|control| control.id == id) => *held = Some(id),
        _ => {
            let back = held.unwrap_or(controls[0].id);
            ctx.memory_mut(|memory| memory.request_focus(back));
            *held = Some(back);
            // The ring is drawn by the next frame.
            ctx.request_repaint();
        }
    }
}

/// A text that wraps across the card.
fn paragraph(ui: &mut egui::Ui, text: &str, size: f32, color: Color32, bold: bool) {
    let width = ui.available_width();
    let painter = ui.painter().clone();
    let font = if bold {
        semibold(size)
    } else {
        FontId::proportional(size)
    };
    let galley = widgets::wrapped(&painter, text, font, color, width);
    let (rect, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    painter.galley(rect.min, galley, color);
}

/// The scrolling part of the card. Returns the responses of the two addresses.
fn body(ui: &mut egui::Ui, p: &Palette, words: &About) -> (Response, Response) {
    paragraph(ui, &words.heading, TEXT_BODY + 1.0, p.text, true);
    ui.add_space(2.0);
    paragraph(ui, words.copyright, TEXT_BODY, p.text_soft, false);
    paragraph(ui, words.attribution, TEXT_BODY, p.text_soft, false);
    paragraph(ui, words.spdx, TEXT_SMALL + 0.5, p.text_faint, false);
    ui.add_space(GAP * 1.5);
    for (i, text) in words.notice.iter().enumerate() {
        if i > 0 {
            ui.add_space(GAP / 2.0);
        }
        paragraph(ui, text, TEXT_SMALL + 1.0, p.text_soft, false);
    }
    ui.add_space(GAP * 1.5);
    let licence = link(ui, p, &words.licence);
    ui.add_space(GAP);
    let source = link(ui, p, &words.source);
    ui.add_space(GAP * 1.5);
    paragraph(ui, words.more, TEXT_SMALL + 0.5, p.text_faint, false);
    (licence, source)
}

/// What an address is, in small type, and the address under it in the colour of the accent:
/// underlined while the pointer is on it or the keyboard is, with the ring of the focus.
fn link(ui: &mut egui::Ui, p: &Palette, link: &Link) -> Response {
    paragraph(ui, link.what, TEXT_SMALL + 0.5, p.text_faint, false);
    let width = ui.available_width();
    let painter = ui.painter().clone();
    let galley = widgets::wrapped(
        &painter,
        link.url,
        FontId::proportional(TEXT_BODY),
        p.accent,
        width,
    );
    // The target is the words, not the whole line: a click in the empty part of the line is no
    // click on the address.
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, link.url));
    if response.has_focus() {
        widgets::focus_ring(&painter, p, rect, 4);
    }
    painter.galley(rect.min, galley, p.accent);
    if response.hovered() || response.has_focus() {
        painter.hline(
            rect.x_range(),
            rect.bottom() - 1.0,
            Stroke::new(1.0, p.accent),
        );
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    //! The card is drawn without a display, as the rest of the window is (see the tests of
    //! `app.rs`): egui lays out and paints into shapes in memory, and the frames are given the
    //! clicks and the keys of a person. What a window of the real system does with it (the look
    //! on a screen, the keyboard of Windows, Linux and macOS, the browser that opens) has not
    //! been seen: the card was never on a screen.

    use eframe::egui::{Event, FullOutput, OutputCommand, Pos2, RawInput, Theme, Vec2};

    use super::*;
    use crate::app::LoadState;
    use crate::app::tests::{
        context, frame_with, rings, scratch_dir, texts, with_model, write_cube,
    };
    use crate::fonts::Cjk;

    const BIG: Vec2 = Vec2::new(1100.0, 720.0);
    /// The smallest window the program can be made (`with_min_inner_size`).
    const SMALL: Vec2 = Vec2::new(860.0, 560.0);
    /// Smaller than the window may be made: the card must still fit and keep its button.
    const TINY: Vec2 = Vec2::new(700.0, 400.0);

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

        fn open(size: Vec2) -> Rig {
            let mut rig = Rig::new(App::default(), Theme::Dark, size);
            rig.app.open_about();
            rig.settle();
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

        /// A click at `pos` (seven frames: the pointer arrives, is pressed and let go), and
        /// what the frames asked of the system (the browser).
        fn click(&mut self, pos: Pos2) -> Vec<OutputCommand> {
            let mut commands = Vec::new();
            for i in 0..7 {
                let out = self.frame_with(|input| {
                    input.events.push(Event::PointerMoved(pos));
                    let button = |pressed| Event::PointerButton {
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

        fn probe(&self, name: &str) -> Rect {
            self.app
                .probes
                .iter()
                .find(|(n, _)| *n == name)
                .unwrap_or_else(|| panic!("{name} was not drawn"))
                .1
        }

        fn click_on(&mut self, name: &str) -> Vec<OutputCommand> {
            let at = self.probe(name).center();
            self.click(at)
        }

        fn focused(&self) -> Option<Id> {
            self.ctx.memory(|memory| memory.focused())
        }
    }

    /// The addresses that a set of commands asked the browser to open.
    fn opened(commands: &[OutputCommand]) -> Vec<&str> {
        commands
            .iter()
            .filter_map(|command| match command {
                OutputCommand::OpenUrl(open) => Some(open.url.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn what_a_frame_asks_for_follows_the_buttons_and_close_wins() {
        assert_eq!(decide(false, false, None), Act::None);
        assert_eq!(decide(true, false, None), Act::Close);
        assert_eq!(decide(false, true, None), Act::Close);
        assert_eq!(decide(false, false, Some("a")), Act::Open("a"));
        assert_eq!(decide(true, false, Some("a")), Act::Close);
        assert_eq!(decide(false, true, Some("a")), Act::Close);
    }

    #[test]
    fn opening_puts_the_card_on_screen_with_its_words_and_the_keyboard_in_it() {
        let mut rig = Rig::new(
            App {
                lang: Lang::Italian,
                ..App::default()
            },
            Theme::Dark,
            BIG,
        );
        assert!(!rig.app.about_card.open);
        rig.app.open_about();
        assert!(rig.app.about_card.open);
        let out = rig.settle();
        let words = about::about(&feedback::program_version());
        let painted: Vec<String> = texts(&out).into_iter().map(|t| t.2).collect();
        // The title and the button are the window's own texts, in the language of the window;
        // everything else is the English of the licence.
        let mut wanted = vec![
            Lang::Italian.t(Msg::AboutTitle).to_string(),
            Lang::Italian.t(Msg::FbClose).to_string(),
            words.heading.clone(),
            words.copyright.to_string(),
            words.attribution.to_string(),
            words.spdx.to_string(),
            words.licence.what.to_string(),
            words.licence.url.to_string(),
            words.source.what.to_string(),
            words.source.url.to_string(),
            words.more.to_string(),
        ];
        wanted.extend(words.notice.iter().map(|text| text.to_string()));
        for text in &wanted {
            assert!(painted.contains(text), "{text:?} is not painted");
        }
        assert!(painted.iter().any(|t| t.starts_with("Solidify 0.1.0")));
        assert!(painted.iter().any(|t| t.contains("WITHOUT ANY WARRANTY")));
        // The keyboard is in the card, on its button, and the ring says so.
        assert!(rig.focused().is_some());
        let p = Palette::of_context(&rig.ctx);
        assert_eq!(rings(&out, p), [rig.probe("about_close").expand(3.0)]);
        // No native dialog is started: the card needs nothing from the system.
        assert!(rig.app.dialog.is_none());
    }

    #[test]
    fn the_card_says_the_licence_in_english_in_every_language() {
        for &lang in Lang::ALL {
            let mut rig = Rig::new(
                App {
                    lang,
                    ..App::default()
                },
                Theme::Light,
                BIG,
            );
            rig.app.open_about();
            let out = rig.settle();
            let painted: Vec<String> = texts(&out).into_iter().map(|t| t.2).collect();
            let words = about::about(&feedback::program_version());
            for text in words.notice {
                assert!(painted.iter().any(|t| t == text), "{lang:?}: {text:?}");
            }
            assert!(
                painted.iter().any(|t| t == lang.t(Msg::AboutTitle)),
                "{lang:?}"
            );
        }
    }

    #[test]
    fn close_and_escape_close_the_card_and_a_click_on_the_dimmed_area_does_not() {
        let mut rig = Rig::open(BIG);
        // A click far from the card (the dimmed area) leaves it where it is.
        let card = rig.probe("about_card");
        rig.click(Pos2::new(card.left() - 60.0, card.top() - 60.0));
        assert!(rig.app.about_card.open);

        rig.click_on("about_close");
        assert!(!rig.app.about_card.open, "Close closes the card");
        // Closed, it is not drawn.
        rig.frame();
        assert!(rig.app.probes.iter().all(|(n, _)| *n != "about_card"));

        rig.app.open_about();
        rig.settle();
        rig.press(Key::Escape);
        assert!(!rig.app.about_card.open, "Escape closes the card");
    }

    #[test]
    fn the_keyboard_starts_on_close_and_never_leaves_the_card() {
        // Enter, as it comes in the first moments: the button, which closes the card.
        let mut rig = Rig::open(BIG);
        let close = rig.focused();
        assert!(close.is_some() && close == rig.app.about_card.held);
        rig.press(Key::Enter);
        assert!(!rig.app.about_card.open);

        // Tab goes to the two addresses and comes back to the button, whatever is behind.
        let mut rig = Rig::open(BIG);
        let mut seen = vec![rig.focused()];
        for _ in 0..3 {
            rig.press(Key::Tab);
            rig.frame();
            seen.push(rig.focused());
        }
        assert!(seen.iter().all(Option::is_some), "{seen:?}");
        assert_eq!(seen[0], seen[3], "three tabs come back to Close: {seen:?}");
        assert!(seen[1] != seen[0] && seen[2] != seen[0] && seen[1] != seen[2]);
        assert!(rig.app.about_card.open);

        // The arrow keys of egui go to the nearest control, also under the dimmed area: the card
        // takes the keyboard back.
        let mut rig = Rig::open(BIG);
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
                rig.focused().is_some() && rig.focused() == rig.app.about_card.held,
                "{key:?} took the keyboard out of the card"
            );
        }
    }

    #[test]
    fn an_address_opens_in_the_browser_and_the_card_stays() {
        let words = about::about("x");
        let mut rig = Rig::open(BIG);
        let commands = rig.click_on("about_licence");
        assert_eq!(opened(&commands), [words.licence.url]);
        assert!(rig.app.about_card.open, "the card stays");
        let commands = rig.click_on("about_source");
        assert_eq!(opened(&commands), [words.source.url]);
        assert!(rig.app.about_card.open);

        // The keyboard does the same: Tab to the first address, Enter.
        let mut rig = Rig::open(BIG);
        rig.press(Key::Tab);
        rig.frame();
        let out = rig.press(Key::Enter);
        assert_eq!(opened(&out.platform_output.commands), [words.licence.url]);
        assert!(rig.app.about_card.open);
        // A click on the card but not on an address opens nothing.
        let card = rig.probe("about_card");
        let commands = rig.click(Pos2::new(card.center().x, card.top() + 12.0));
        assert!(opened(&commands).is_empty());
    }

    #[test]
    fn the_two_addresses_are_the_licence_page_and_the_repository() {
        let mut rig = Rig::open(BIG);
        let licence = opened(&rig.click_on("about_licence"))
            .first()
            .map(|u| u.to_string());
        let source = opened(&rig.click_on("about_source"))
            .first()
            .map(|u| u.to_string());
        assert_eq!(
            licence.as_deref(),
            Some("https://www.gnu.org/licenses/gpl-3.0.html")
        );
        assert_eq!(source.as_deref(), Some(env!("CARGO_PKG_REPOSITORY")));
    }

    #[test]
    fn what_is_behind_the_card_is_out_of_reach_while_it_is_open() {
        let dir = scratch_dir("about_modal");
        let other = write_cube(&dir, "other.stl");
        let mut rig = Rig::new(with_model(Lang::English), Theme::Dark, BIG);
        rig.app.open_about();
        rig.settle();

        // A menu of the top bar does not open under a click.
        rig.click_on("menu_file");
        assert!(!egui::Popup::is_any_open(&rig.ctx), "the menu stayed shut");
        assert!(rig.app.about_card.open);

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
        rig.click_on("about_close");
        assert!(!rig.app.about_card.open);
        rig.click_on("menu_file");
        assert!(egui::Popup::is_any_open(&rig.ctx));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_thing_at_a_time() {
        // Not while the window of the Help menu or the question of the reset has the window.
        let mut app = App::default();
        app.feedback.open = true;
        app.open_about();
        assert!(!app.about_card.open);
        let mut app = App::default();
        app.reset_settings();
        app.open_about();
        assert!(!app.about_card.open);
        // And the question of the reset is not asked over the card.
        let mut app = App::default();
        app.open_about();
        app.reset_settings();
        assert!(!app.reset_card.open);
        // Asked twice, it is one card.
        app.open_about();
        assert!(app.about_card.open);
    }

    #[test]
    fn escape_closes_the_card_first_and_the_colour_card_behind_it_after() {
        let mut rig = Rig::new(App::default(), Theme::Dark, BIG);
        rig.app.colour_card.open = true;
        rig.settle();
        rig.app.open_about();
        rig.settle();
        rig.press(Key::Escape);
        assert!(!rig.app.about_card.open, "the card in front took the key");
        assert!(rig.app.colour_card.open, "the card behind did not");
        rig.press(Key::Escape);
        assert!(
            !rig.app.colour_card.open,
            "the next Escape is the colour card's"
        );
    }

    /// Clicks Help and then About Solidify... in the menu, as a person does.
    #[test]
    fn the_last_entry_of_the_help_menu_opens_the_card_and_escape_closes_it_again() {
        let mut rig = Rig::new(App::default(), Theme::Dark, BIG);
        rig.settle();
        rig.click_on("menu_help");
        let out = rig.frame();
        let rows: Vec<(Rect, String)> = texts(&out)
            .into_iter()
            .map(|t| (t.0, t.2))
            .filter(|(_, text)| {
                text.ends_with("...") && text != "Import..." && text != "Reset settings..."
            })
            .collect();
        let last = rows.last().expect("the Help menu has entries");
        assert_eq!(
            last.1.trim(),
            "About Solidify...",
            "the entry is the last of the menu"
        );
        let at = last.0.center();
        rig.click(at);
        assert!(rig.app.about_card.open, "the entry opens the card");
        assert!(rig.app.dialog.is_none(), "and no native dialog");
        rig.settle();
        // A menu that is still open would take the key: the card must not be stuck behind it.
        rig.press(Key::Escape);
        assert!(!rig.app.about_card.open);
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

    /// What is wrong with the card of `lang` in a window of `size` (judged on its own: the
    /// window under the dimmed area is left out).
    fn judge(lang: Lang, theme: Theme, size: Vec2) -> Vec<String> {
        let slack = 1.0;
        let name = format!("{lang:?} {theme:?} {size:?}");
        let app = || App {
            lang,
            ..App::default()
        };
        let mut rig = Rig::new(app(), theme, size);
        let mut closed = Rig::new(app(), theme, size);
        rig.app.open_about();
        let out = rig.settle();
        let without = closed.settle();
        let mut failures = Vec::new();
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let (card, close) = (rig.probe("about_card"), rig.probe("about_close"));
        // The card is in the window and in the middle of it.
        if !screen.expand(slack).contains_rect(card) {
            failures.push(format!("{name}: the card {card:?} is not in the window"));
        }
        if (card.center() - screen.center()).length() > slack {
            failures.push(format!("{name}: the card {card:?} is not centred"));
        }
        // The button is in the card, wide enough to press, and in view whatever the window.
        if !card.contains_rect(close) || close.width() < 80.0 || close.height() < 30.0 {
            failures.push(format!(
                "{name}: Close {close:?} is out of {card:?} or too small"
            ));
        }
        if !screen.contains_rect(close) {
            failures.push(format!("{name}: Close {close:?} is out of the window"));
        }
        // The words: none cut short, none out of the card sideways, none on another.
        let mine = card_texts(&out, &without);
        for (rect, clip, text) in &mine {
            if rect.left() < card.left() - slack || rect.right() > card.right() + slack {
                failures.push(format!("{name}: {text:?} spills out of the card: {rect:?}"));
            }
            // What is shown is inside what clips it (the scrolled part is cut, not drawn on).
            let shown = rect.intersect(*clip);
            if shown.is_positive() && !card.expand(slack).contains_rect(shown) {
                failures.push(format!("{name}: {text:?} shows out of the card: {shown:?}"));
            }
        }
        for (i, (a, clip_a, text_a)) in mine.iter().enumerate() {
            for (b, clip_b, text_b) in &mine[i + 1..] {
                let both = a.intersect(*clip_a).intersect(b.intersect(*clip_b));
                if both.width() > 2.0 && both.height() > 3.0 {
                    failures.push(format!("{name}: {text_a:?} overlaps {text_b:?}"));
                }
            }
        }
        // The title is painted at the top, in the language of the window.
        if !mine.iter().any(|t| t.2 == lang.t(Msg::AboutTitle)) {
            failures.push(format!("{name}: the title is not painted"));
        }
        failures
    }

    #[test]
    fn the_card_fits_in_every_language_theme_and_size_and_keeps_its_button_in_view() {
        let mut failures = Vec::new();
        for &lang in Lang::ALL {
            for theme in [Theme::Light, Theme::Dark] {
                for size in [TINY, SMALL, BIG] {
                    failures.extend(judge(lang, theme, size));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn in_the_smallest_window_the_whole_text_is_there_without_scrolling() {
        // The card is built for the smallest window of the program: a card that needed a bar
        // there would hide the licence behind a scroll.
        let mut rig = Rig::open(SMALL);
        let card = rig.probe("about_card");
        let out = rig.frame();
        let words = about::about(&feedback::program_version());
        let more = texts(&out)
            .into_iter()
            .find(|t| t.2 == words.more)
            .expect("the last paragraph is painted");
        assert!(
            card.contains_rect(more.0) && more.1.contains_rect(more.0),
            "{:?} is cut by {:?} in {card:?}",
            more.0,
            more.1
        );
    }
}
