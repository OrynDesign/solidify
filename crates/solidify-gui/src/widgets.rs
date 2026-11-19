// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Building blocks of the window: the main button, a segmented control, rows of
//! the inspector and the helpers that paint gradients, shadows and glass.
//!
//! They are drawn by hand with the painter (egui's own widgets look like tools,
//! these look like an app) and only use the colours and sizes of [`crate::theme`].

use std::sync::Arc;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Galley, Label, Layout, Mesh, Painter,
    Popup, Pos2, Rect, Response, RichText, Sense, Shadow, Shape, Spinner, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo, WidgetType, pos2, text::LayoutJob, vec2,
};

use crate::icons::{self, Icon};
use crate::theme::{
    BUTTON_BUSY, BUTTON_HEIGHT, BUTTON_PRESSED, BUTTON_RADIUS, CONTROL_HEIGHT, CONTROL_RADIUS,
    Palette, TEXT_BODY, TEXT_SMALL, semibold,
};

/// The palette of the theme `ui` is drawn in.
pub fn palette(ui: &Ui) -> &'static Palette {
    Palette::of(ui.visuals().dark_mode)
}

/// Fills `rect` with a gradient from `top` to `bottom`.
pub fn vertical_gradient(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// The soft shadow of a floating panel; `lift` (0 to 1) makes it deeper, for a
/// panel that is being pointed at.
pub fn glass_shadow(p: &Palette, lift: f32) -> Shadow {
    Shadow {
        offset: [0, (8.0 + 4.0 * lift) as i8],
        blur: (32.0 + 8.0 * lift) as u8,
        spread: 0,
        color: p.shadow,
    }
}

/// A floating panel: soft shadow, translucent fill and a hairline outline.
pub fn glass(painter: &Painter, p: &Palette, rect: Rect, radius: u8, lift: f32) {
    let radius = CornerRadius::same(radius);
    painter.add(glass_shadow(p, lift).as_shape(rect, radius));
    painter.rect(
        rect,
        radius,
        p.glass,
        Stroke::new(1.0, p.glass_stroke),
        StrokeKind::Inside,
    );
}

/// The ring that shows which control has the keyboard focus, in the accent (at least 3 : 1
/// against every surface in both themes: see the tests of `theme.rs`).
pub(crate) fn focus_ring(painter: &Painter, p: &Palette, rect: Rect, radius: u8) {
    painter.rect_stroke(
        rect.expand(3.0),
        CornerRadius::same(radius.saturating_add(3)),
        Stroke::new(2.0, p.accent),
        StrokeKind::Outside,
    );
}

/// The main button: as wide as the space it is given, the pill of the brand (cyan with Ink
/// text, and a 1 px outline that shows its edge on light surfaces). While `busy` it shows a
/// spinner before the label and cannot be pressed.
pub fn primary_button(ui: &mut Ui, label: &str, enabled: bool, busy: bool) -> Response {
    let p = palette(ui);
    let size = Vec2::new(ui.available_width(), BUTTON_HEIGHT);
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
    let pressed = enabled && response.is_pointer_button_down_on();
    let fill = match (enabled, busy) {
        (true, _) => {
            let color = p.button.lerp_to_gamma(p.button_hover, hover);
            if pressed {
                color.lerp_to_gamma(Color32::BLACK, BUTTON_PRESSED)
            } else {
                color
            }
        }
        (false, true) => p.button.gamma_multiply(BUTTON_BUSY),
        (false, false) => p.field,
    };
    let text_color = if enabled || busy {
        p.on_button
    } else {
        p.text_faint
    };

    let painter = ui.painter();
    let radius = CornerRadius::same(BUTTON_RADIUS);
    if enabled {
        let glow = Shadow {
            offset: [0, 5],
            blur: 16,
            spread: 0,
            color: p.button.gamma_multiply(0.30 + 0.15 * hover),
        };
        painter.add(glow.as_shape(rect, radius));
    }
    painter.rect_filled(rect, radius, fill);
    if enabled || busy {
        let edge = if busy {
            p.button_edge.gamma_multiply(BUTTON_BUSY)
        } else {
            p.button_edge
        };
        painter.rect_stroke(rect, radius, Stroke::new(1.0, edge), StrokeKind::Inside);
    }
    if response.has_focus() {
        focus_ring(painter, p, rect, BUTTON_RADIUS);
    }

    let galley = painter.layout_no_wrap(label.to_string(), semibold(TEXT_BODY + 1.0), text_color);
    let spinner = if busy { 16.0 + 8.0 } else { 0.0 };
    let left = rect.center().x - (galley.size().x + spinner) / 2.0;
    let text_pos = pos2(left + spinner, rect.center().y - galley.size().y / 2.0);
    painter.galley(text_pos, galley, text_color);
    if busy {
        let spot = Rect::from_center_size(pos2(left + 8.0, rect.center().y), Vec2::splat(16.0));
        Spinner::new()
            .size(16.0)
            .color(text_color)
            .paint_at(ui, spot);
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A flat button with an icon and a label, for the toolbar.
pub fn tool_button(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let p = palette(ui);
    let font = FontId::proportional(TEXT_BODY - 0.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, p.text);
    let (icon_size, gap, pad) = (16.0, 7.0, 11.0);
    let size = Vec2::new(
        pad * 2.0 + icon_size + gap + galley.size().x,
        CONTROL_HEIGHT,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));

    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
    let painter = ui.painter();
    let radius = CornerRadius::same(CONTROL_RADIUS);
    let fill = if response.is_pointer_button_down_on() {
        p.field_hover
    } else {
        p.field_hover.gamma_multiply(hover)
    };
    painter.rect_filled(rect, radius, fill);
    if response.has_focus() {
        focus_ring(painter, p, rect, CONTROL_RADIUS);
    }
    let icon_rect = Rect::from_center_size(
        pos2(rect.left() + pad + icon_size / 2.0, rect.center().y),
        Vec2::splat(icon_size),
    );
    icons::draw(painter, icon, icon_rect, p.text_soft);
    painter.galley(
        pos2(
            icon_rect.right() + gap,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        p.text,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A round flat button with only an icon.
pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    let p = palette(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(CONTROL_HEIGHT), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    let hover =
        ui.ctx()
            .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
    let painter = ui.painter();
    painter.circle_filled(
        rect.center(),
        rect.width() / 2.0,
        p.field_hover.gamma_multiply(hover),
    );
    if response.has_focus() {
        focus_ring(painter, p, rect, (CONTROL_HEIGHT / 2.0) as u8);
    }
    icons::draw(
        painter,
        icon,
        Rect::from_center_size(rect.center(), Vec2::splat(16.0)),
        p.text_soft,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A control that picks one of a few labels, with a knob that slides to the
/// choice. Returns the index that was clicked, if any.
pub fn segmented(ui: &mut Ui, id_salt: &str, labels: &[&str], selected: usize) -> Option<usize> {
    let p = palette(ui);
    let font = FontId::proportional(TEXT_BODY - 0.5);
    let galleys: Vec<_> = labels
        .iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap((*label).to_string(), font.clone(), p.text)
        })
        .collect();
    let widest = galleys.iter().map(|g| g.size().x).fold(0.0, f32::max);
    let (pad, inset) = (12.0, 3.0);
    let segment = Vec2::new(widest + 2.0 * pad, CONTROL_HEIGHT - 2.0 * inset);
    let total = Vec2::new(
        segment.x * labels.len() as f32 + 2.0 * inset,
        CONTROL_HEIGHT,
    );
    let (rect, _) = ui.allocate_exact_size(total, Sense::hover());
    let id = ui.make_persistent_id(id_salt);

    let position = ui
        .ctx()
        .animate_value_with_time(id.with("knob"), selected as f32, 0.16);
    let segment_rect = |i: f32| {
        Rect::from_min_size(
            pos2(rect.left() + inset + segment.x * i, rect.top() + inset),
            segment,
        )
    };

    let radius = CornerRadius::same(CONTROL_RADIUS);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, p.field);
    let knob = segment_rect(position);
    painter.rect(
        knob,
        CornerRadius::same(CONTROL_RADIUS - 3),
        p.accent,
        Stroke::NONE,
        StrokeKind::Inside,
    );

    let mut clicked = None;
    for (i, galley) in galleys.into_iter().enumerate() {
        let cell = segment_rect(i as f32);
        let response = ui.interact(cell, id.with(i), Sense::click());
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::SelectableLabel, true, i == selected, labels[i])
        });
        if response.clicked() {
            clicked = Some(i);
        }
        // The label under the knob is in the text of the accent (what reads on it), the others
        // in the text colour. The colour has to be an override: a galley keeps the colour it was
        // laid out in and only takes the one given to `galley` where it has none, so the label
        // used to stay in the text colour whatever was under it (white on the cyan knob of the
        // dark look, 2.1 : 1).
        let on = (1.0 - (position - i as f32).abs()).clamp(0.0, 1.0);
        let color = p.text.lerp_to_gamma(p.on_accent, on);
        ui.painter().galley_with_override_text_color(
            cell.center() - galley.size() / 2.0,
            galley,
            color,
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
    }
    clicked
}

/// A small heading above a group of rows.
pub fn section_label(ui: &mut Ui, text: &str) {
    let p = palette(ui);
    ui.label(
        RichText::new(text)
            .font(semibold(TEXT_SMALL))
            .color(p.text_faint)
            .extra_letter_spacing(0.6),
    );
}

/// A thin line across the available width.
pub fn hairline(ui: &mut Ui) {
    let p = palette(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, p.hairline);
}

/// A label on the left and its value on the right, on one line (the label wraps
/// if a language needs more room than there is).
pub fn value_row(ui: &mut Ui, label: &str, value: &str) {
    let p = palette(ui);
    let width = ui.available_width();
    let painter = ui.painter().clone();
    let value_galley = painter.layout_no_wrap(
        value.to_string(),
        FontId::proportional(TEXT_BODY - 0.5),
        p.text,
    );
    let label_room = (width - value_galley.size().x - 12.0).max(40.0);
    let label_galley = painter.layout(
        label.to_string(),
        FontId::proportional(TEXT_BODY - 0.5),
        p.text_soft,
        label_room,
    );
    let height = label_galley.size().y.max(value_galley.size().y) + 5.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    painter.galley(
        pos2(rect.left(), rect.center().y - label_galley.size().y / 2.0),
        label_galley,
        p.text_soft,
    );
    painter.galley(
        pos2(
            rect.right() - value_galley.size().x,
            rect.center().y - value_galley.size().y / 2.0,
        ),
        value_galley,
        p.text,
    );
}

/// `text` laid out within `width`. Lines break between words; a word too long for
/// a line (a path, say) is broken where it can, after a dash or a backslash first.
pub fn wrapped(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> Arc<Galley> {
    let job = LayoutJob::simple(text.to_string(), font, color, width.max(20.0));
    painter.layout_job(job)
}

/// `text` on one line, ending in an ellipsis if it does not fit in `width`.
pub fn truncated(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_string(), font, color, width.max(20.0));
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    painter.layout_job(job)
}

/// Geometry of [`status_row`]: icon size, gap, and the font of the text.
const STATUS_ICON: f32 = 16.0;
const STATUS_GAP: f32 = 9.0;

fn status_font() -> FontId {
    FontId::proportional(TEXT_BODY - 0.5)
}

/// Height of a [`status_row`] with `text` in `width`.
pub fn status_row_height(painter: &Painter, text: &str, width: f32) -> f32 {
    let room = width - STATUS_ICON - STATUS_GAP;
    let galley = wrapped(painter, text, status_font(), Color32::WHITE, room);
    galley.size().y.max(STATUS_ICON)
}

/// An icon followed by a text that wraps within the available width.
pub fn status_row(ui: &mut Ui, icon: Icon, color: Color32, text: &str, text_color: Color32) {
    let width = ui.available_width();
    let font = status_font();
    let painter = ui.painter().clone();
    let line = painter.fonts_mut(|fonts| fonts.row_height(&font));
    let room = width - STATUS_ICON - STATUS_GAP;
    let galley = wrapped(&painter, text, font, text_color, room);
    let height = galley.size().y.max(STATUS_ICON);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let icon_rect = Rect::from_center_size(
        pos2(rect.left() + STATUS_ICON / 2.0, rect.top() + line / 2.0),
        Vec2::splat(STATUS_ICON),
    );
    icons::draw(&painter, icon, icon_rect, color);
    painter.galley(
        pos2(rect.left() + STATUS_ICON + STATUS_GAP, rect.top()),
        galley,
        text_color,
    );
}

/// Geometry of [`bullet_row`].
const BULLET_INDENT: f32 = 6.0;
const BULLET_GAP: f32 = 9.0;

fn bullet_font() -> FontId {
    FontId::proportional(TEXT_BODY - 1.0)
}

/// Height of a [`bullet_row`] with `text` in `width`.
pub fn bullet_row_height(painter: &Painter, text: &str, width: f32) -> f32 {
    let room = width - BULLET_INDENT - BULLET_GAP - 4.0;
    wrapped(painter, text, bullet_font(), Color32::WHITE, room)
        .size()
        .y
}

/// A small dot followed by a text that wraps (one reason in a list).
pub fn bullet_row(ui: &mut Ui, color: Color32, text: &str, text_color: Color32) {
    let width = ui.available_width();
    let font = bullet_font();
    let painter = ui.painter().clone();
    let line = painter.fonts_mut(|fonts| fonts.row_height(&font));
    let room = width - BULLET_INDENT - BULLET_GAP - 4.0;
    let galley = wrapped(&painter, text, font, text_color, room);
    let (rect, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    painter.circle_filled(
        pos2(rect.left() + BULLET_INDENT, rect.top() + line / 2.0),
        2.0,
        color,
    );
    painter.galley(
        pos2(rect.left() + BULLET_INDENT + BULLET_GAP, rect.top()),
        galley,
        text_color,
    );
}

/// `text` centred on its own line(s) across the available width.
pub fn centered_text(ui: &mut Ui, text: &str, font: FontId, color: Color32) {
    let width = ui.available_width();
    let height = wrapped(ui.painter(), text, font.clone(), color, width)
        .size()
        .y;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Center)),
        |ui| {
            ui.add(Label::new(RichText::new(text).font(font).color(color)).halign(Align::Center));
        },
    );
}

/// Draws `text` in a pill of glass that floats over the view, placed on `pos` by
/// `anchor`, at most `max_width` wide (the text wraps).
pub fn pill_text(
    painter: &Painter,
    p: &Palette,
    (pos, anchor): (Pos2, Align2),
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) {
    let galley = wrapped(painter, text, font, color, max_width - 36.0);
    let rect = anchor.anchor_size(pos, galley.size() + vec2(36.0, 20.0));
    let radius = (rect.height() / 2.0).min(18.0) as u8;
    glass(painter, p, rect, radius, 0.0);
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
}

/// A row of `height` across the available width with its own layout, placed
/// exactly where the next widget would go (also in a layout that fills upwards,
/// where a container would be put at the top of the free space).
pub fn row<R>(ui: &mut Ui, height: f32, layout: Layout, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), add)
        .inner
}

/// A small question mark button. It has a tooltip with `name`; what a click does
/// is up to the caller (the inspector opens a popover from its response, and the
/// mark takes the accent colour while that popover is open).
pub fn help_button(ui: &mut Ui, name: &str) -> Response {
    let p = palette(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response));
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        response.hovered() || open,
        0.12,
    );
    let color = p.text_faint.lerp_to_gamma(p.text_soft, hover);
    let color = if open { p.accent } else { color };
    icons::draw(ui.painter(), Icon::Help, rect, color);
    response
        .on_hover_text(name)
        .on_hover_cursor(CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    //! What the widgets draw, read from the shapes they hand to the painter: the colour a label is
    //! painted in and the colour of what is under it, not the fields of the palette that they
    //! were meant to come from (a label of the segmented control was laid out in the text colour
    //! and "painted" in the colour of the accent's text, which the painter ignored).

    use super::*;
    use crate::app::tests::{context, painted_texts};
    use crate::fonts::Cjk;
    use crate::i18n::Lang;
    use crate::theme::contrast;
    use eframe::egui::{FullOutput, RawInput, Theme};

    /// Runs `add` in three frames of a window in the look `theme` (the animations are at rest in
    /// the last) and returns the last.
    fn drawn(theme: Theme, add: impl Fn(&mut Ui)) -> FullOutput {
        let ctx = context(theme, Cjk::first_for(Lang::English));
        let mut out = None;
        for i in 0..3 {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420.0, 200.0))),
                time: Some(f64::from(i) * 0.1),
                ..Default::default()
            };
            out = Some(ctx.run_ui(input, |ui| add(ui)));
        }
        out.unwrap()
    }

    /// The filled rectangles of a frame, in the order they were painted.
    fn fills(out: &FullOutput) -> Vec<(Rect, Color32)> {
        fn walk(shape: &Shape, found: &mut Vec<(Rect, Color32)>) {
            match shape {
                Shape::Rect(rect) if rect.fill != Color32::TRANSPARENT => {
                    found.push((rect.rect, rect.fill));
                }
                Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for clipped in &out.shapes {
            walk(&clipped.shape, &mut found);
        }
        found
    }

    #[test]
    fn every_label_of_the_segmented_control_reads_on_what_is_under_it() {
        let labels = ["Model", "Deviation", "Shapes"];
        for theme in [Theme::Dark, Theme::Light] {
            let p = Palette::of(theme == Theme::Dark);
            for selected in 0..labels.len() {
                let out = drawn(theme, |ui| {
                    segmented(ui, "choice", &labels, selected);
                });
                let (fills, texts) = (fills(&out), painted_texts(&out));
                for (i, label) in labels.iter().enumerate() {
                    let (rect, _, colour, _) = texts
                        .iter()
                        .find(|t| t.3 == *label)
                        .unwrap_or_else(|| panic!("{label} is not painted"));
                    // What is under the middle of the label: the last fill painted there.
                    let (_, under) = fills
                        .iter()
                        .rev()
                        .find(|(r, _)| r.contains(rect.center()))
                        .unwrap_or_else(|| panic!("nothing is under {label}"));
                    // The knob is under the selected label, the track under the others.
                    assert_eq!(
                        *under,
                        if i == selected { p.accent } else { p.field },
                        "{label}"
                    );
                    let ratio = contrast(*colour, *under);
                    assert!(
                        ratio >= 4.5,
                        "{theme:?}: {label} (the choice is {selected}) is painted in {colour:?} on {under:?}: {ratio:.2} : 1"
                    );
                }
            }
        }
    }

    #[test]
    fn the_label_of_the_main_button_reads_on_its_fill_and_while_it_is_not_pressable() {
        for theme in [Theme::Dark, Theme::Light] {
            let p = Palette::of(theme == Theme::Dark);
            for (enabled, busy) in [(true, false), (true, true), (false, false)] {
                let out = drawn(theme, |ui| {
                    primary_button(ui, "Convert", enabled, busy);
                });
                let (fills, texts) = (fills(&out), painted_texts(&out));
                let (rect, _, colour, _) =
                    texts.iter().find(|t| t.3 == "Convert").expect("the label");
                let (_, under) = fills
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(rect.center()))
                    .unwrap();
                // The busy fill is translucent in the real window; over the card it is lighter,
                // and the label must still read: the weaker case is on the darker surface.
                let ratio = contrast(*colour, *under);
                assert!(
                    ratio >= if enabled { 4.5 } else { 3.0 },
                    "{theme:?}, enabled {enabled}, busy {busy}: {colour:?} on {under:?} is {ratio:.2} : 1"
                );
                if enabled && !busy {
                    assert_eq!(*under, p.button);
                }
            }
        }
    }
}
