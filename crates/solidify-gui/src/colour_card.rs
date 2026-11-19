// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The card where the person picks the colour of the model: Settings > Model colour >
//! Choose a colour... opens it, Close, Escape or the same menu entry again closes it. The
//! design is in `doc/model-colour-design.md`; the colours it works with are `model_colour.rs`.
//!
//! ```text
//! +--------------------------------------+
//! | Model colour               [x Close] |
//! | +----------------------------------+ |
//! | |              (o)                 | |   saturation to the right, value upwards
//! | +----------------------------------+ |
//! | [==========|=======================] |   hue
//! | [##] [ #3D6CF0 ]                       the colour, and a field for its hex
//! |  R [ 61]  G [108]  B [240]             numbers: drag or type
//! | [       Reset to default colour    ] |
//! +--------------------------------------+
//! ```
//!
//! It floats at the top right over the inspector and is **not modal**: the model stays in view,
//! turns with the mouse and changes live while the colour is chosen. There is no OK and no
//! Cancel; Reset is the way back. It is drawn by hand in the look of the window (the picker that
//! egui has is in English only, switches the colour space of the whole window and has no hex
//! field). The mouse over it does not reach the 3D view behind.
//!
//! What is chosen is the colour of a face that looks at the light; the shader makes the other
//! faces darker (down to 30%). The colour is saved when the mouse is let go (or a number or the
//! hex is changed), not at every frame of a drag.

use eframe::egui::{
    self, Align2, Area, Color32, CornerRadius, CursorIcon, DragValue, FontId, Frame, Id, Key,
    Margin, Mesh, Modifiers, Order, Painter, Pos2, Rect, Response, RichText, Sense, Shape, Stroke,
    StrokeKind, TextEdit, Ui, WidgetInfo, WidgetType, pos2, vec2,
};

use crate::app::App;
use crate::i18n::{Lang, Msg};
use crate::icons::Icon;
use crate::model_colour::{Hsv, Rgb};
use crate::theme::{
    CONTROL_HEIGHT, CONTROL_RADIUS, INSPECTOR_PADDING, INSPECTOR_RADIUS, INSPECTOR_WIDTH, Palette,
    STAGE_MARGIN, TEXT_BODY, TEXT_TITLE, TOPBAR_HEIGHT, semibold,
};
use crate::widgets;

/// Height of the square of saturation and value.
const SQUARE_HEIGHT: f32 = 140.0;
/// Height of the bar of hues (its knob is a little taller).
const BAR_HEIGHT: f32 = 16.0;
/// Space between the groups of controls.
const GAP: f32 = 12.0;
/// How many cells the square is cut into along each side. It is drawn as a mesh with a vertex
/// of the right colour at every corner of a cell, and the graphics card blends between them;
/// a few more than egui's own picker uses, so that the diagonal of a cell cannot be seen.
const CELLS: usize = 16;

/// What the card remembers between frames.
#[derive(Default)]
pub(crate) struct ColourCard {
    /// Whether the card is on screen.
    pub(crate) open: bool,
    /// The colour as the picker holds it: hue, saturation and value as the last drag left them.
    /// The bytes of a grey or a black have no hue, and one who drags the square to a corner and
    /// back must find the hue where it was left (see `Hsv::kept_for`).
    hsv: Option<Hsv>,
    /// The text of the hex field while it has the keyboard; otherwise the field shows the colour.
    hex: String,
    /// The colour changed and the settings file does not know yet: it is written when the mouse
    /// is let go, not at every frame of a drag.
    pub(crate) unsaved: bool,
}

impl ColourCard {
    /// Settings > Model colour > Choose a colour...: opens the card, or closes it when it is
    /// open.
    pub(crate) fn toggle(&mut self) {
        self.open = !self.open;
    }
}

/// What a click in the card asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    None,
    Close,
    Reset,
}

/// What one frame of the card did.
struct Outcome {
    act: Act,
    /// The colour chosen this frame (by a drag, the hex or the numbers) and the hue, saturation
    /// and value that the picker now holds for it.
    colour: Option<(Rgb, Hsv)>,
}

impl App {
    /// Draws the card when it is open, and does what was asked of it. Called once a frame, after
    /// the stage, so that it is on top. `menu_was_open` is whether a menu was open when the frame
    /// began: Escape then closes the menu, not the card.
    pub(crate) fn colour_card(&mut self, ctx: &egui::Context, menu_was_open: bool) {
        if !self.colour_card.open {
            // Closed in the middle of a drag, or by Escape: what was changed is still written.
            if self.colour_card.unsaved {
                self.save_settings();
                self.colour_card.unsaved = false;
            }
            return;
        }
        let p = Palette::of_context(ctx);
        // What the card shows: the colour in use, which without a choice is the colour of the
        // look as bytes.
        let current = self.model_colour.unwrap_or_else(|| Rgb::from_unit(p.model));
        let custom = self.model_colour.is_some();
        let lang = self.lang;

        // The state is out of `self` while the card is drawn, so that what is drawn can change
        // it and `self` (the probes) at the same time.
        let mut card = std::mem::take(&mut self.colour_card);
        card.open = true;
        let outcome = card.show(ctx, lang, p, current, custom, &mut |name, rect| {
            self.probe(name, rect);
        });
        match outcome.act {
            Act::None => {}
            Act::Close => card.open = false,
            Act::Reset => {
                self.reset_model_colour();
                card.hsv = None;
                card.unsaved = false;
            }
        }
        if let Some((rgb, hsv)) = outcome.colour {
            card.hsv = Some(hsv);
            if rgb != current {
                self.model_colour = Some(rgb);
                card.unsaved = true;
            }
            // The square and the bar above a field were drawn before it was changed.
            ctx.request_repaint();
        }
        // Escape closes the card, unless a menu, the window of the Help menu, the question of
        // Reset settings..., the About card or a dialog has the key (a click on the 3D view does not close it:
        // the model is being looked at).
        if !menu_was_open
            && !self.feedback.open
            && !self.reset_card.open
            && !self.about_card.open
            && self.dialog.is_none()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            card.open = false;
        }
        // Written once the mouse is let go (a number or a hex that was typed has no mouse).
        if card.unsaved && !ctx.input(|input| input.pointer.any_down()) {
            self.save_settings();
            card.unsaved = false;
        }
        self.colour_card = card;
    }
}

impl ColourCard {
    /// Draws the card with the colour `current` in use (`custom`: one that the person chose, so
    /// that the way back has something to undo) and says what was done in it.
    fn show(
        &mut self,
        ctx: &egui::Context,
        lang: Lang,
        p: &Palette,
        current: Rgb,
        custom: bool,
        probe: &mut dyn FnMut(&'static str, Rect),
    ) -> Outcome {
        // The hue the picker holds, unless the colour was changed by something else.
        let mut hsv = self
            .hsv
            .map_or_else(|| current.hsv(), |held| held.kept_for(current));
        let mut picked: Option<Hsv> = None;
        let mut typed: Option<Rgb> = None;
        let mut act = Act::None;
        let title = lang.t(Msg::MenuModelColour);
        let hex = &mut self.hex;

        let area = Area::new(Id::new("colour_card"))
            .order(Order::Foreground)
            .movable(false)
            // The mouse over the card does not reach the 3D view behind it. The area comes
            // first, so the controls in it are on top of it.
            .sense(Sense::click_and_drag())
            .anchor(
                Align2::RIGHT_TOP,
                vec2(-STAGE_MARGIN, TOPBAR_HEIGHT + STAGE_MARGIN),
            )
            .show(ctx, |ui| {
                // The surface of a pop-up, not the glass of the panels: what is under it (the
                // inspector) must not show through.
                Frame::new()
                    .fill(p.popup)
                    .stroke(Stroke::new(1.0, p.glass_stroke))
                    .corner_radius(INSPECTOR_RADIUS)
                    .shadow(widgets::glass_shadow(p, 0.0))
                    .inner_margin(Margin::same(INSPECTOR_PADDING))
                    .show(ui, |ui| {
                        // The card is as wide as the inspector it floats over, outline included.
                        ui.set_width(INSPECTOR_WIDTH - 2.0 * f32::from(INSPECTOR_PADDING) - 2.0);
                        // The gaps are put in by hand, so the height is known.
                        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);

                        egui::Sides::new()
                            .height(CONTROL_HEIGHT)
                            .shrink_left()
                            .truncate()
                            .show(
                                ui,
                                |ui| {
                                    ui.label(
                                        RichText::new(title)
                                            .font(semibold(TEXT_TITLE))
                                            .color(p.text),
                                    );
                                },
                                |ui| {
                                    let close = widgets::tool_button(
                                        ui,
                                        Icon::Close,
                                        lang.t(Msg::QueueClose),
                                    );
                                    probe("colour_close", close.rect);
                                    if close.clicked() {
                                        act = Act::Close;
                                    }
                                },
                            );
                        ui.add_space(GAP);

                        // The square and the bar are laid out first and painted once this
                        // frame's drag is known, so that they never show the frame before.
                        let width = ui.available_width();
                        let (square, square_response) = ui.allocate_exact_size(
                            vec2(width, SQUARE_HEIGHT),
                            Sense::click_and_drag(),
                        );
                        ui.add_space(GAP);
                        let (bar, bar_response) = ui
                            .allocate_exact_size(vec2(width, BAR_HEIGHT), Sense::click_and_drag());
                        for response in [&square_response, &bar_response] {
                            response.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Other, true, title)
                            });
                        }
                        if let Some(at) = square_response.interact_pointer_pos() {
                            let (s, v) = square_value(square, at);
                            hsv = Hsv { s, v, ..hsv };
                            picked = Some(hsv);
                        }
                        if let Some(at) = bar_response.interact_pointer_pos() {
                            hsv = Hsv {
                                h: bar_value(bar, at),
                                ..hsv
                            };
                            picked = Some(hsv);
                        }
                        if square_response.hovered()
                            || square_response.dragged()
                            || bar_response.hovered()
                            || bar_response.dragged()
                        {
                            ctx.set_cursor_icon(CursorIcon::Crosshair);
                        }
                        paint_square(ui.painter(), p, square, hsv);
                        paint_bar(ui.painter(), p, bar, hsv);
                        probe("colour_square", square);
                        probe("colour_bar", bar);
                        ui.add_space(GAP + 2.0);

                        // What the colour is, in the three ways to say it.
                        let rgb = hsv.rgb();
                        ui.horizontal(|ui| {
                            let (swatch, _) = ui.allocate_exact_size(
                                egui::Vec2::splat(CONTROL_HEIGHT),
                                Sense::hover(),
                            );
                            let [r, g, b] = rgb.0;
                            ui.painter().rect(
                                swatch,
                                CornerRadius::same(CONTROL_RADIUS),
                                Color32::from_rgb(r, g, b),
                                Stroke::new(1.0, p.hairline),
                                StrokeKind::Inside,
                            );
                            probe("colour_swatch", swatch);
                            let id = Id::new("model_colour_hex");
                            // While it has the keyboard the field keeps what is typed; else it
                            // shows the colour (also after a drag, Reset or a bad text).
                            if !ui.memory(|memory| memory.has_focus(id)) {
                                *hex = rgb.hex();
                            }
                            // Red while the text is no colour (and then it changes nothing).
                            let colour = if Rgb::parse(hex).is_some() {
                                p.text
                            } else {
                                p.error
                            };
                            let mut output = TextEdit::singleline(hex)
                                .id(id)
                                .char_limit(9)
                                .text_color(colour)
                                .desired_width(ui.available_width())
                                .show(ui);
                            probe("colour_hex", output.response.rect);
                            if output.response.gained_focus() {
                                // To type a new colour is to replace the old one.
                                let all = egui::text::CCursorRange::select_all(&output.galley);
                                output.state.cursor.set_char_range(Some(all));
                                output.state.store(ctx, output.response.id);
                            }
                            if output.response.changed()
                                && let Some(colour) = Rgb::parse(hex)
                            {
                                typed = Some(colour);
                            }
                        });
                        ui.add_space(GAP - 4.0);
                        ui.horizontal(|ui| {
                            let width = (ui.available_width() - 2.0 * 8.0) / 3.0;
                            for (i, (name, probe_name)) in
                                [("R", "colour_r"), ("G", "colour_g"), ("B", "colour_b")]
                                    .into_iter()
                                    .enumerate()
                            {
                                let mut value = rgb.0[i];
                                let response = ui.add_sized(
                                    [width, CONTROL_HEIGHT],
                                    DragValue::new(&mut value)
                                        .range(0..=255)
                                        .speed(0.6)
                                        .prefix(format!("{name}  ")),
                                );
                                probe(probe_name, response.rect);
                                if value != rgb.0[i] {
                                    let mut changed = rgb;
                                    changed.0[i] = value;
                                    typed = Some(changed);
                                }
                            }
                        });
                        ui.add_space(GAP + 2.0);

                        let reset = reset_button(ui, p, lang.t(Msg::ModelColourReset), custom);
                        probe("colour_reset", reset.rect);
                        if reset.clicked() {
                            act = Act::Reset;
                        }
                    });
            });
        probe("colour_card", area.response.rect);

        let colour = match (typed, picked) {
            // A colour typed has the hue of its bytes, or the held one when the bytes have none.
            (Some(rgb), _) => Some((rgb, hsv.kept_for(rgb))),
            (None, Some(hsv)) => Some((hsv.rgb(), hsv)),
            (None, None) => None,
        };
        Outcome { act, colour }
    }
}

/// The saturation and value that the point `at` of the square stands for: saturation grows to
/// the right and value upwards, and what is outside the square is its nearest edge.
fn square_value(square: Rect, at: Pos2) -> (f32, f32) {
    let s = (at.x - square.left()) / square.width();
    let v = 1.0 - (at.y - square.top()) / square.height();
    (s.clamp(0.0, 1.0), v.clamp(0.0, 1.0))
}

/// Where in the square the colour of saturation `s` and value `v` is.
fn square_point(square: Rect, s: f32, v: f32) -> Pos2 {
    pos2(
        square.left() + s * square.width(),
        square.top() + (1.0 - v) * square.height(),
    )
}

/// The hue that the point `at` of the bar stands for (the ends are red, and what is outside the
/// bar is its nearest end).
fn bar_value(bar: Rect, at: Pos2) -> f32 {
    ((at.x - bar.left()) / bar.width()).clamp(0.0, 1.0)
}

/// Where in the bar hue `h` is (a hue is a fraction of the circle: 1 is 0 again).
fn bar_point(bar: Rect, h: f32) -> Pos2 {
    pos2(bar.left() + h.clamp(0.0, 1.0) * bar.width(), bar.center().y)
}

fn colour32(rgb: Rgb) -> Color32 {
    let [r, g, b] = rgb.0;
    Color32::from_rgb(r, g, b)
}

/// The square of hue `h`: white at the top left, the pure hue at the top right, black below.
fn square_mesh(square: Rect, h: f32) -> Mesh {
    let mut mesh = Mesh::default();
    for row in 0..=CELLS {
        for column in 0..=CELLS {
            let s = column as f32 / CELLS as f32;
            let v = 1.0 - row as f32 / CELLS as f32;
            mesh.colored_vertex(square_point(square, s, v), colour32(Hsv { h, s, v }.rgb()));
        }
    }
    let stride = (CELLS + 1) as u32;
    for row in 0..CELLS as u32 {
        for column in 0..CELLS as u32 {
            let corner = row * stride + column;
            mesh.add_triangle(corner, corner + 1, corner + stride);
            mesh.add_triangle(corner + 1, corner + stride + 1, corner + stride);
        }
    }
    mesh
}

/// The bar of hues: red, yellow, green, cyan, blue, magenta and red again, each pair of
/// neighbours blended in a straight line, which is exactly how a hue runs between them.
fn bar_mesh(bar: Rect) -> Mesh {
    let mut mesh = Mesh::default();
    for stop in 0..=6u32 {
        let h = stop as f32 / 6.0;
        let colour = colour32(Hsv { h, s: 1.0, v: 1.0 }.rgb());
        let x = bar.left() + h * bar.width();
        mesh.colored_vertex(pos2(x, bar.top()), colour);
        mesh.colored_vertex(pos2(x, bar.bottom()), colour);
    }
    for stop in 0..6u32 {
        let top = stop * 2;
        mesh.add_triangle(top, top + 1, top + 2);
        mesh.add_triangle(top + 1, top + 3, top + 2);
    }
    mesh
}

/// The ring that marks a point on a colour, in white with a dark edge so that it shows on any.
fn ring(painter: &Painter, at: Pos2, radius: f32) {
    painter.circle_stroke(
        at,
        radius + 1.0,
        Stroke::new(1.0, Color32::from_black_alpha(150)),
    );
    painter.circle_stroke(at, radius - 0.5, Stroke::new(2.0, Color32::WHITE));
}

fn paint_square(painter: &Painter, p: &Palette, square: Rect, hsv: Hsv) {
    painter.add(Shape::mesh(square_mesh(square, hsv.h)));
    painter.rect_stroke(
        square,
        0.0,
        Stroke::new(1.0, p.hairline),
        StrokeKind::Inside,
    );
    ring(painter, square_point(square, hsv.s, hsv.v), 6.0);
}

fn paint_bar(painter: &Painter, p: &Palette, bar: Rect, hsv: Hsv) {
    painter.add(Shape::mesh(bar_mesh(bar)));
    painter.rect_stroke(bar, 0.0, Stroke::new(1.0, p.hairline), StrokeKind::Inside);
    // The knob wears the hue it stands on.
    let knob = bar_point(bar, hsv.h);
    painter.circle_filled(
        knob,
        BAR_HEIGHT / 2.0 + 1.0,
        colour32(
            Hsv {
                s: 1.0,
                v: 1.0,
                ..hsv
            }
            .rgb(),
        ),
    );
    ring(painter, knob, BAR_HEIGHT / 2.0 + 1.0);
}

/// A button as wide as the space it is given, in the colour of a field, greyed when `enabled`
/// is false.
fn reset_button(ui: &mut Ui, p: &Palette, label: &str, enabled: bool) -> Response {
    let size = vec2(ui.available_width(), CONTROL_HEIGHT);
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
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(CONTROL_RADIUS),
        p.field.lerp_to_gamma(p.field_hover, hover),
        Stroke::new(1.0, p.hairline),
        StrokeKind::Inside,
    );
    let colour = if enabled { p.text } else { p.text_faint };
    let galley = widgets::truncated(
        painter,
        label,
        FontId::proportional(TEXT_BODY - 0.5),
        colour,
        rect.width() - 24.0,
    );
    painter.galley(rect.center() - galley.size() / 2.0, galley, colour);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{context, frame, frame_with, scratch_dir, texts, with_model};
    use crate::fonts::Cjk;
    use crate::settings::Settings;
    use eframe::egui::{Event, LayerId, PointerButton, Theme, Vec2};
    use std::path::PathBuf;

    const BIG: Vec2 = Vec2::new(1100.0, 720.0);
    const SMALL: Vec2 = Vec2::new(860.0, 560.0);
    /// The smallest window that the program lets a person make, about.
    const TINY: Vec2 = Vec2::new(700.0, 480.0);

    fn probe(app: &App, name: &str) -> Rect {
        app.probes
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("{name} was not drawn"))
            .1
    }

    fn drawn(app: &App, name: &str) -> bool {
        app.probes.iter().any(|(n, _)| *n == name)
    }

    /// The window with the card open (as the menu entry leaves it), settled.
    fn opened(lang: Lang, theme: Theme, size: Vec2) -> (egui::Context, App) {
        let ctx = context(theme, Cjk::first_for(lang));
        let mut app = App {
            lang,
            ..App::default()
        };
        app.colour_card.open = true;
        for t in [0.0, 0.1, 0.2] {
            frame(&ctx, &mut app, size, t);
        }
        (ctx, app)
    }

    fn pressed(pos: Pos2) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }
    }

    fn released(pos: Pos2) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    /// One frame for each entry of `script` (the events that happen in it), the clock going on
    /// from `t`; returns the last frame.
    fn play(
        ctx: &egui::Context,
        app: &mut App,
        size: Vec2,
        t: &mut f64,
        script: Vec<Vec<Event>>,
    ) -> egui::FullOutput {
        let mut last = None;
        for events in script {
            *t += 0.1;
            last = Some(frame_with(ctx, app, size, *t, |input| {
                input.events.extend(events);
            }));
        }
        last.expect("a script has a frame")
    }

    /// A click at `pos` (the pointer is there in both frames) and two frames to settle.
    fn click(ctx: &egui::Context, app: &mut App, size: Vec2, t: &mut f64, pos: Pos2) {
        let moved = Event::PointerMoved(pos);
        play(
            ctx,
            app,
            size,
            t,
            vec![
                vec![moved.clone()],
                vec![moved.clone(), pressed(pos)],
                vec![moved.clone(), released(pos)],
                vec![],
                vec![],
            ],
        );
    }

    #[test]
    fn the_card_floats_at_the_top_right_inside_the_window_in_both_sizes() {
        for size in [BIG, SMALL, TINY] {
            let (_ctx, app) = opened(Lang::English, Theme::Dark, size);
            let card = probe(&app, "colour_card");
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            assert!(screen.contains_rect(card), "{size:?}: {card:?}");
            assert!(
                (card.right() - (size.x - STAGE_MARGIN)).abs() < 1.0,
                "{card:?}"
            );
            assert!(
                (card.top() - (TOPBAR_HEIGHT + STAGE_MARGIN)).abs() < 1.0,
                "{card:?}"
            );
            assert!((card.width() - INSPECTOR_WIDTH).abs() < 1.0, "{card:?}");
            // Room for it at the smallest window, with the margin the panels leave.
            assert!(
                card.bottom() <= size.y - STAGE_MARGIN + 1.0,
                "{size:?}: {card:?}"
            );
            assert!(card.height() < 420.0, "{card:?}");
            // Every control is in it, and none sits on another.
            let names = [
                "colour_close",
                "colour_square",
                "colour_bar",
                "colour_swatch",
                "colour_hex",
                "colour_r",
                "colour_g",
                "colour_b",
                "colour_reset",
            ];
            for (i, a) in names.iter().enumerate() {
                assert!(card.contains_rect(probe(&app, a)), "{a} in {card:?}");
                for b in &names[i + 1..] {
                    let both = probe(&app, a).intersect(probe(&app, b));
                    assert!(!both.is_positive(), "{a} and {b} overlap: {both:?}");
                }
            }
        }
    }

    #[test]
    fn the_card_is_in_front_and_the_mouse_over_it_does_not_reach_the_view_behind() {
        let (ctx, app) = opened(Lang::English, Theme::Dark, SMALL);
        let card = probe(&app, "colour_card");
        // Over the card the top layer is the card's, also where it has no control.
        let blank = pos2(card.left() + 3.0, card.center().y);
        assert_eq!(
            ctx.layer_id_at(blank),
            Some(LayerId::new(Order::Foreground, Id::new("colour_card")))
        );
        // Away from it, the card is not in the way.
        assert_ne!(
            ctx.layer_id_at(pos2(40.0, 300.0)),
            Some(LayerId::new(Order::Foreground, Id::new("colour_card")))
        );
    }

    #[test]
    fn the_card_closes_with_its_button_with_escape_and_with_the_menu_entry() {
        let mut t = 1.0;
        // The Close button.
        let (ctx, mut app) = opened(Lang::English, Theme::Dark, BIG);
        let close = probe(&app, "colour_close").center();
        click(&ctx, &mut app, BIG, &mut t, close);
        assert!(!app.colour_card.open);
        assert!(!drawn(&app, "colour_card"));

        // Escape.
        app.colour_card.open = true;
        play(&ctx, &mut app, BIG, &mut t, vec![vec![], vec![]]);
        assert!(drawn(&app, "colour_card"));
        play(
            &ctx,
            &mut app,
            BIG,
            &mut t,
            vec![vec![key(Key::Escape)], vec![]],
        );
        assert!(!app.colour_card.open);

        // The menu entry again.
        app.colour_card.toggle();
        assert!(app.colour_card.open);
        app.colour_card.toggle();
        assert!(!app.colour_card.open);
    }

    #[test]
    fn escape_closes_an_open_menu_and_not_the_card() {
        let mut t = 1.0;
        let (ctx, mut app) = opened(Lang::English, Theme::Dark, BIG);
        let settings = probe(&app, "menu_settings").center();
        click(&ctx, &mut app, BIG, &mut t, settings);
        assert!(egui::Popup::is_any_open(&ctx), "the Settings menu is open");
        play(
            &ctx,
            &mut app,
            BIG,
            &mut t,
            vec![vec![key(Key::Escape)], vec![]],
        );
        assert!(!egui::Popup::is_any_open(&ctx), "Escape closed the menu");
        assert!(app.colour_card.open, "and not the card");
        // Again, with no menu open: now it is the card's.
        play(
            &ctx,
            &mut app,
            BIG,
            &mut t,
            vec![vec![key(Key::Escape)], vec![]],
        );
        assert!(!app.colour_card.open);
    }

    /// The path of a settings file in a folder of this test's own, and the file's text.
    fn settings_in(tag: &str) -> (PathBuf, PathBuf) {
        let dir = scratch_dir(tag);
        (dir.clone(), dir.join("settings.txt"))
    }

    #[test]
    fn a_drag_in_the_square_changes_the_colour_live_and_saves_it_when_the_mouse_is_let_go() {
        let (dir, path) = settings_in("card_drag");
        let (ctx, mut app) = opened(Lang::English, Theme::Dark, BIG);
        app.settings_path = Some(path.clone());
        let mut t = 1.0;
        let square = probe(&app, "colour_square");
        let default = Rgb::from_unit(Palette::of(true).model);
        let hue = default.hsv().h;

        // Pressed inside the square near its top left corner: white, nearly.
        let start = pos2(square.left() + 3.0, square.top() + 3.0);
        play(
            &ctx,
            &mut app,
            BIG,
            &mut t,
            vec![vec![Event::PointerMoved(start)], vec![pressed(start)]],
        );
        let (s, v) = square_value(square, start);
        let expected = Hsv { h: hue, s, v }.rgb();
        assert_eq!(
            app.model_colour,
            Some(expected),
            "the press chooses the colour"
        );

        // Dragged out past the top right corner: full saturation and value of the same hue,
        // whatever the pointer does outside the square.
        let far = pos2(square.right() + 50.0, square.top() - 20.0);
        play(
            &ctx,
            &mut app,
            BIG,
            &mut t,
            vec![vec![Event::PointerMoved(far)]],
        );
        let pure = Hsv {
            h: hue,
            s: 1.0,
            v: 1.0,
        }
        .rgb();
        assert_eq!(
            app.model_colour,
            Some(pure),
            "live, while the mouse is down"
        );
        assert!(
            !path.exists(),
            "nothing is written at every frame of a drag"
        );

        // Let go: the colour is written (once, with the key and no other change).
        play(
            &ctx,
            &mut app,
            BIG,
            &mut t,
            vec![vec![released(far)], vec![]],
        );
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(
            written.contains(&format!("model_colour = {}", pure.hex())),
            "{written}"
        );
        assert_eq!(Settings::load_from(&path).model_colour, Some(pure));
        assert!(!app.colour_card.unsaved);
        // The card shows it: the hex field and the numbers.
        let shown: Vec<String> = texts(&frame(&ctx, &mut app, BIG, t + 0.1))
            .into_iter()
            .map(|t| t.2)
            .collect();
        assert!(shown.iter().any(|text| *text == pure.hex()), "{shown:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_hue_bar_changes_the_hue_and_a_grey_keeps_the_hue_it_was_given() {
        let (ctx, mut app) = opened(Lang::English, Theme::Dark, BIG);
        let mut t = 1.0;
        let (square, bar) = (probe(&app, "colour_square"), probe(&app, "colour_bar"));
        let drag = |app: &mut App, t: &mut f64, from: Pos2, to: Pos2| {
            play(
                &ctx,
                app,
                BIG,
                t,
                vec![
                    vec![Event::PointerMoved(from)],
                    vec![pressed(from)],
                    vec![Event::PointerMoved(to)],
                    vec![released(to)],
                    vec![],
                ],
            );
        };

        // A colour with a hue: the bar turns it (the same saturation and value).
        app.model_colour = Some(Rgb::new(200, 100, 100));
        let before = Rgb::new(200, 100, 100).hsv();
        play(&ctx, &mut app, BIG, &mut t, vec![vec![], vec![]]);
        let middle = pos2(bar.center().x, bar.center().y);
        drag(&mut app, &mut t, middle, middle);
        let cyan = Hsv { h: 0.5, ..before }.rgb();
        assert_eq!(app.model_colour, Some(cyan));

        // A grey has no hue, and the bar still chooses one that the next drag in the square finds.
        app.model_colour = Some(Rgb::new(128, 128, 128));
        play(&ctx, &mut app, BIG, &mut t, vec![vec![], vec![]]);
        let blue = pos2(bar.left() + 2.0 * bar.width() / 3.0, bar.center().y);
        drag(&mut app, &mut t, blue, blue);
        assert_eq!(
            app.model_colour,
            Some(Rgb::new(128, 128, 128)),
            "a grey stays a grey"
        );
        let corner = pos2(square.right() - 1.0, square.top() + 1.0);
        drag(&mut app, &mut t, corner, corner);
        let (s, v) = square_value(square, corner);
        let h = bar_value(bar, blue);
        assert_eq!(app.model_colour, Some(Hsv { h, s, v }.rgb()));
        let rgb = app.model_colour.unwrap();
        assert!(rgb.0[2] > rgb.0[0] && rgb.0[2] > rgb.0[1], "blue: {rgb:?}");
    }

    #[test]
    fn a_hex_that_is_typed_applies_while_it_is_a_colour_and_a_bad_text_changes_nothing() {
        let (dir, path) = settings_in("card_hex");
        let (ctx, mut app) = opened(Lang::English, Theme::Dark, BIG);
        app.settings_path = Some(path.clone());
        let mut t = 1.0;
        let field = probe(&app, "colour_hex").center();
        let card = probe(&app, "colour_card");

        // It shows the colour in use, here that of the look.
        assert_eq!(app.colour_card.hex, "#C2C9D9");
        // A click puts the keyboard in it with all selected; what is typed replaces it.
        click(&ctx, &mut app, BIG, &mut t, field);
        play(
            &ctx,
            &mut app,
            BIG,
            &mut t,
            vec![vec![Event::Text("ff8800".into())], vec![]],
        );
        assert_eq!(app.model_colour, Some(Rgb::new(255, 136, 0)));
        assert_eq!(
            app.colour_card.hex, "ff8800",
            "the field keeps what is typed"
        );
        // Written at once (no mouse is down).
        assert_eq!(
            Settings::load_from(&path).model_colour,
            Some(Rgb::new(255, 136, 0))
        );

        // A text that is no colour changes nothing; the field turns red.
        play(
            &ctx,
            &mut app,
            BIG,
            &mut t,
            vec![vec![Event::Text("zz".into())], vec![]],
        );
        assert_eq!(app.colour_card.hex, "ff8800zz");
        assert_eq!(app.model_colour, Some(Rgb::new(255, 136, 0)));
        // A click elsewhere in the card takes the keyboard away: the field shows the colour again.
        let blank = pos2(card.left() + 3.0, card.center().y);
        click(&ctx, &mut app, BIG, &mut t, blank);
        assert_eq!(app.colour_card.hex, "#FF8800");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_number_that_is_typed_changes_one_channel() {
        let (ctx, mut app) = opened(Lang::English, Theme::Dark, BIG);
        app.model_colour = Some(Rgb::new(61, 108, 240));
        let mut t = 1.0;
        play(&ctx, &mut app, BIG, &mut t, vec![vec![], vec![]]);
        let red = probe(&app, "colour_r").center();
        click(&ctx, &mut app, BIG, &mut t, red);
        play(
            &ctx,
            &mut app,
            BIG,
            &mut t,
            vec![
                vec![Event::Text("200".into())],
                vec![key(Key::Enter)],
                vec![],
                vec![],
            ],
        );
        assert_eq!(app.model_colour, Some(Rgb::new(200, 108, 240)));
    }

    #[test]
    fn reset_to_default_colour_in_the_card_is_the_way_back_and_is_greyed_at_the_default() {
        let (dir, path) = settings_in("card_reset");
        let (ctx, mut app) = opened(Lang::English, Theme::Dark, BIG);
        app.settings_path = Some(path.clone());
        let mut t = 1.0;
        let reset = probe(&app, "colour_reset").center();

        // At the default there is nothing to undo: the click does nothing, writes nothing.
        click(&ctx, &mut app, BIG, &mut t, reset);
        assert_eq!(app.model_colour, None);
        assert!(!path.exists());

        // With a colour chosen, it forgets it, in the window and in the file; the card stays.
        app.model_colour = Some(Rgb::new(255, 136, 0));
        app.save_settings();
        play(&ctx, &mut app, BIG, &mut t, vec![vec![], vec![]]);
        click(&ctx, &mut app, BIG, &mut t, reset);
        assert_eq!(app.model_colour, None);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("colour"));
        assert!(app.colour_card.open);
        // And it shows the default again.
        assert_eq!(app.colour_card.hex, "#C2C9D9");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_look_changes_the_default_in_the_card_and_never_a_colour_that_was_chosen() {
        let size = SMALL;
        for (theme, default) in [(Theme::Dark, "#C2C9D9"), (Theme::Light, "#808A9E")] {
            let (ctx, mut app) = opened(Lang::English, theme, size);
            let shown = |ctx: &egui::Context, app: &mut App, t: f64| -> Vec<String> {
                texts(&frame(ctx, app, size, t))
                    .into_iter()
                    .map(|t| t.2)
                    .collect()
            };
            assert!(
                shown(&ctx, &mut app, 1.0).contains(&default.to_string()),
                "{theme:?}"
            );
            app.model_colour = Some(Rgb::new(255, 136, 0));
            frame(&ctx, &mut app, size, 1.1);
            assert!(
                shown(&ctx, &mut app, 1.2).contains(&"#FF8800".to_string()),
                "{theme:?}"
            );
        }
    }

    /// The texts of a frame that were cut short with an ellipsis: there was no room for them.
    fn elided(out: &egui::FullOutput) -> Vec<String> {
        fn walk(shape: &egui::Shape, found: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) if text.galley.elided => {
                    found.push(text.galley.job.text.clone());
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for clipped in &out.shapes {
            walk(&clipped.shape, &mut found);
        }
        found
    }

    /// The texts of `with` that `without` (the window a moment earlier, with the card closed)
    /// does not have: what the card painted. The window under it is not judged: its texts move
    /// a little from frame to frame (they fade in), and the card covers part of them.
    fn card_texts(
        with: &egui::FullOutput,
        without: &egui::FullOutput,
    ) -> Vec<(Rect, Rect, String)> {
        let under: Vec<String> = texts(without).into_iter().map(|t| t.2).collect();
        texts(with)
            .into_iter()
            .filter(|(_, _, text)| !under.contains(text))
            .collect()
    }

    #[test]
    fn the_card_fits_in_every_language_at_every_size_in_both_looks() {
        let mut failures = Vec::new();
        // Chosen colour or not, the field with a good text or a bad one, a model loaded or not.
        for &lang in Lang::ALL {
            for theme in [Theme::Light, Theme::Dark] {
                let ctx = context(theme, Cjk::first_for(lang));
                for size in [TINY, SMALL, BIG] {
                    for (case, custom, loaded) in [
                        ("default", None, false),
                        ("chosen", Some(Rgb::new(255, 136, 0)), true),
                        ("white", Some(Rgb::new(255, 255, 255)), true),
                    ] {
                        let mut app = if loaded {
                            with_model(lang)
                        } else {
                            App {
                                lang,
                                ..App::default()
                            }
                        };
                        app.model_colour = custom;
                        let mut t = 0.0;
                        let closed = {
                            frame(&ctx, &mut app, size, t);
                            t += 0.1;
                            frame(&ctx, &mut app, size, t)
                        };
                        app.colour_card.open = true;
                        for _ in 0..3 {
                            t += 0.1;
                            frame(&ctx, &mut app, size, t);
                        }
                        t += 0.1;
                        let open = frame(&ctx, &mut app, size, t);
                        let name = format!("{lang:?} {theme:?} {size:?} {case}");
                        let mine = card_texts(&open, &closed);
                        // Nothing of the card is cut short (the title, the button, the label).
                        let cut = elided(&closed);
                        for text in elided(&open) {
                            if !cut.contains(&text) {
                                failures.push(format!("{name}: {text:?} is cut short"));
                            }
                        }
                        if mine.is_empty() {
                            failures.push(format!("{name}: the card painted no text"));
                        }
                        let card = probe(&app, "colour_card");
                        let screen = Rect::from_min_size(Pos2::ZERO, size);
                        if !screen.contains_rect(card) {
                            failures.push(format!("{name}: the card leaves the window: {card:?}"));
                        }
                        for (rect, clip, text) in &mine {
                            if rect.left() < clip.left() - 1.0 || rect.right() > clip.right() + 1.0
                            {
                                failures.push(format!(
                                    "{name}: spills out of {clip:?}: {text:?} at {rect:?}"
                                ));
                            }
                            if !card.expand(1.0).contains_rect(*rect) {
                                failures.push(format!(
                                    "{name}: {text:?} leaves the card: {rect:?} {card:?}"
                                ));
                            }
                        }
                        for (i, (a, clip_a, ta)) in mine.iter().enumerate() {
                            for (b, clip_b, tb) in &mine[i + 1..] {
                                let (a, b) = (a.intersect(*clip_a), b.intersect(*clip_b));
                                let both = a.intersect(b);
                                if a.is_positive()
                                    && b.is_positive()
                                    && both.width() > 2.0
                                    && both.height() > 3.0
                                {
                                    failures.push(format!("{name}: {ta:?} overlaps {tb:?}"));
                                }
                            }
                        }
                        // The title and the labels are the words of the language.
                        let words = [
                            lang.t(Msg::MenuModelColour),
                            lang.t(Msg::QueueClose),
                            lang.t(Msg::ModelColourReset),
                        ];
                        for word in words {
                            if !mine.iter().any(|t| t.2.trim() == word) {
                                failures.push(format!("{name}: {word:?} is not shown"));
                            }
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn the_square_and_the_bar_map_points_to_values_and_back() {
        let square = Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 100.0));
        // The corners: white top left, the pure hue top right, black below.
        assert_eq!(square_value(square, pos2(10.0, 20.0)), (0.0, 1.0));
        assert_eq!(square_value(square, pos2(210.0, 20.0)), (1.0, 1.0));
        assert_eq!(square_value(square, pos2(10.0, 120.0)), (0.0, 0.0));
        assert_eq!(square_value(square, pos2(210.0, 120.0)), (1.0, 0.0));
        // Outside is the nearest edge.
        assert_eq!(square_value(square, pos2(-500.0, 9999.0)), (0.0, 0.0));
        assert_eq!(square_value(square, pos2(9999.0, -500.0)), (1.0, 1.0));
        // Back and forth.
        for (s, v) in [(0.0, 0.0), (0.25, 0.75), (1.0, 0.5), (0.5, 1.0)] {
            let (s2, v2) = square_value(square, square_point(square, s, v));
            assert!((s - s2).abs() < 1e-6 && (v - v2).abs() < 1e-6, "{s} {v}");
        }
        let bar = Rect::from_min_size(pos2(10.0, 200.0), vec2(300.0, 16.0));
        assert_eq!(bar_value(bar, pos2(10.0, 0.0)), 0.0);
        assert_eq!(bar_value(bar, pos2(310.0, 0.0)), 1.0);
        assert_eq!(bar_value(bar, pos2(-100.0, 0.0)), 0.0);
        assert_eq!(bar_value(bar, pos2(5000.0, 0.0)), 1.0);
        for h in [0.0, 0.2, 0.5, 1.0] {
            assert!((bar_value(bar, bar_point(bar, h)) - h).abs() < 1e-6);
        }
        assert_eq!(bar_point(bar, 0.5).y, bar.center().y);
    }

    #[test]
    fn the_meshes_have_the_right_colours_at_their_corners_and_valid_triangles() {
        let square = Rect::from_min_size(pos2(0.0, 0.0), vec2(160.0, 160.0));
        for h in [0.0, 0.3, 2.0 / 3.0, 1.0] {
            let mesh = square_mesh(square, h);
            assert_eq!(mesh.vertices.len(), (CELLS + 1) * (CELLS + 1));
            assert_eq!(mesh.indices.len(), CELLS * CELLS * 6);
            assert!(
                mesh.indices
                    .iter()
                    .all(|&i| (i as usize) < mesh.vertices.len())
            );
            let at = |row: usize, column: usize| mesh.vertices[row * (CELLS + 1) + column];
            // Top left white, top right the pure hue, both bottom corners black.
            assert_eq!(at(0, 0).color, Color32::WHITE);
            assert_eq!(
                at(0, CELLS).color,
                colour32(Hsv { h, s: 1.0, v: 1.0 }.rgb())
            );
            assert_eq!(at(CELLS, 0).color, Color32::BLACK);
            assert_eq!(at(CELLS, CELLS).color, Color32::BLACK);
            // Every vertex is where its colour says it is, inside the square.
            for vertex in &mesh.vertices {
                assert!(square.expand(0.01).contains(vertex.pos), "{vertex:?}");
            }
        }
        let bar = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 16.0));
        let mesh = bar_mesh(bar);
        assert_eq!(mesh.vertices.len(), 14);
        assert_eq!(mesh.indices.len(), 36);
        assert!(
            mesh.indices
                .iter()
                .all(|&i| (i as usize) < mesh.vertices.len())
        );
        // Red at both ends, and the six corners of the colour wheel between.
        let stops: Vec<Color32> = mesh.vertices.iter().step_by(2).map(|v| v.color).collect();
        let [red, yellow, green, cyan, blue, magenta, end] = stops[..] else {
            panic!("seven stops");
        };
        assert_eq!(red, Color32::from_rgb(255, 0, 0));
        assert_eq!(yellow, Color32::from_rgb(255, 255, 0));
        assert_eq!(green, Color32::from_rgb(0, 255, 0));
        assert_eq!(cyan, Color32::from_rgb(0, 255, 255));
        assert_eq!(blue, Color32::from_rgb(0, 0, 255));
        assert_eq!(magenta, Color32::from_rgb(255, 0, 255));
        assert_eq!(end, red);
    }
}
