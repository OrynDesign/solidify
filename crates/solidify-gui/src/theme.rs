// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The look of the window, in one place: colours of the light and dark themes,
//! sizes, the type scale and the egui style built from them.
//!
//! To change how the window looks, change the numbers here. The theme follows
//! the system (egui's default), so both palettes are always installed. The colours are
//! the Ocean palette of the Solidify brand (`brand/`, `doc/visual-identity.md`).

use std::sync::LazyLock;

use crate::settings::ThemeChoice;

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, Style, TextStyle,
    Theme, Vec2, Visuals,
    style::{ScrollStyle, Selection, WidgetVisuals},
};

// ---------------------------------------------------------------------------
// Sizes (points)
// ---------------------------------------------------------------------------

/// Height of the bar at the top of the window.
pub const TOPBAR_HEIGHT: f32 = 56.0;
/// Space between the floating panels and the edge of the window.
pub const STAGE_MARGIN: f32 = 16.0;

/// The inspector, the floating panel with the model's report and the Convert
/// button: width, space inside, corner radius.
pub const INSPECTOR_WIDTH: f32 = 312.0;
pub const INSPECTOR_PADDING: i8 = 18;
pub const INSPECTOR_RADIUS: u8 = 20;

/// The drop area shown while there is no model.
pub const HERO_WIDTH: f32 = 460.0;
pub const HERO_HEIGHT: f32 = 320.0;
pub const HERO_RADIUS: u8 = 28;
pub const HERO_LOGO: f32 = 100.0;

/// The toolbar floating at the bottom of the 3D view.
pub const TOOLBAR_RADIUS: u8 = 22;
/// Height of the small controls of the toolbar and of the inspector.
pub const CONTROL_HEIGHT: f32 = 32.0;
/// Corner radius of buttons, selectors and the other small controls.
pub const CONTROL_RADIUS: u8 = 10;
/// Height and corner radius of the main button.
pub const BUTTON_HEIGHT: f32 = 46.0;
pub const BUTTON_RADIUS: u8 = 14;
/// Corner radius of menus and pop-ups.
pub const MENU_RADIUS: u8 = 12;

/// Type size of the menus, by depth: the titles of the menu bar, the entries of a
/// drop-down, the entries of a submenu. Each level is smaller than the one that
/// opened it; a deeper submenu stays at the last size.
pub const MENU_TEXT: [f32; 3] = [13.5, 12.5, 10.5];
/// Layout of one entry of a menu: space at the sides and above and below the text,
/// the corner radius of its highlight, the column that holds a check mark, the room
/// of the right-pointing arrow and the least space between a label and that arrow.
pub const MENU_PAD_X: f32 = 10.0;
pub const MENU_PAD_Y: f32 = 4.0;
pub const MENU_ITEM_RADIUS: u8 = 6;
pub const MENU_CHECK_WIDTH: f32 = 18.0;
pub const MENU_ARROW_WIDTH: f32 = 12.0;
pub const MENU_LABEL_GAP: f32 = 24.0;

/// The size of the text of a menu at `level` (0 is the menu bar).
pub fn menu_text(level: usize) -> f32 {
    MENU_TEXT[level.min(MENU_TEXT.len() - 1)]
}

/// Type scale (tuned for Open Sans, which is a little larger than Segoe UI at the
/// same size). Body text is the default; the bold sizes use [`semibold`].
pub const TEXT_SMALL: f32 = 11.5;
pub const TEXT_BODY: f32 = 13.5;
pub const TEXT_TITLE: f32 = 16.5;
pub const TEXT_HEADING: f32 = 21.0;

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

/// Name of the family used for titles and the main button. `fonts.rs` always
/// installs it (as Segoe UI Semibold when the system has it, else the normal
/// stack), so using it can never fail.
pub const SEMIBOLD_FAMILY: &str = "semibold";

static SEMIBOLD: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name(SEMIBOLD_FAMILY.into()));

/// The semibold font at `size` points.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, SEMIBOLD.clone())
}

// ---------------------------------------------------------------------------
// Colours
// ---------------------------------------------------------------------------

/// Every colour of the window, for one theme. The surfaces, the three tones of text and the
/// borders are the neutrals of the brand: near-black greys with a share of cyan in the dark
/// theme, white and a wash of cyan in the light one (the stage is exactly the brand's page
/// gradient). The accent is Ocean Cyan in the depth each theme can carry: itself on the dark
/// surfaces, Ocean Ink on the light ones, because the brand forbids cyan lines and small text on
/// white; the main button is the brand's pill, cyan with Ink text, in both. Orange is not a
/// brand colour: it marks warnings and the back faces of the 3D view. The reason of every
/// number and the contrast of every pair are in `doc/visual-identity.md`; the tests at the
/// foot of this file measure them.
pub struct Palette {
    /// Background of the window and of the top bar.
    pub canvas: Color32,
    /// The stage behind the 3D view, a soft gradient from top to bottom.
    pub stage_top: Color32,
    pub stage_bottom: Color32,
    /// Colour of the model's outer surfaces in the 3D view.
    pub model: [f32; 3],
    /// Floating panels: translucent fill, outline and shadow.
    pub glass: Color32,
    pub glass_stroke: Color32,
    pub shadow: Color32,
    /// Solid surface of menus and pop-ups.
    pub popup: Color32,
    /// Controls at rest (selectors, buttons without emphasis).
    pub field: Color32,
    pub field_hover: Color32,
    /// Thin lines and outlines (decoration: they carry no information of their own).
    pub hairline: Color32,
    /// Primary, secondary and tertiary text.
    pub text: Color32,
    pub text_soft: Color32,
    pub text_faint: Color32,
    /// The colour of marks and lines: the highlighted row of a menu, the knob of a selector,
    /// the progress bar, links, spinners, the outline of the drop highlight and the ring of
    /// the keyboard focus.
    pub accent: Color32,
    /// A light wash of the accent (backgrounds of highlighted things).
    pub accent_soft: Color32,
    /// Text on top of the accent.
    pub on_accent: Color32,
    /// The fill behind selected text. The text on it is [`Palette::text`]: egui paints a
    /// selection with the stroke of `Selection`, which [`configure`] sets to that.
    pub selection: Color32,
    /// The main button, the pill of the brand: its fill at rest and under the pointer, the
    /// text on it and its 1 px outline (the one that makes its edge visible on light
    /// surfaces, where cyan alone has only 2.1 : 1).
    pub button: Color32,
    pub button_hover: Color32,
    pub on_button: Color32,
    pub button_edge: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub error: Color32,
}

impl Palette {
    /// The palette of the theme egui is showing.
    pub fn of(dark: bool) -> &'static Palette {
        if dark { &DARK } else { &LIGHT }
    }

    /// The palette of the theme of `ctx` (for what is drawn outside a [`egui::Ui`],
    /// such as floating areas).
    pub fn of_context(ctx: &egui::Context) -> &'static Palette {
        Self::of(ctx.theme() == Theme::Dark)
    }
}

/// How much of the pill is left under the pointer pressing it, and how much of its colour
/// the button keeps while it is busy (the text on it must still read: see the tests).
pub const BUTTON_PRESSED: f32 = 0.14;
pub const BUTTON_BUSY: f32 = 0.75;

// The Ocean tokens of the brand (`brand/README.md`, `doc/visual-identity.md`).
/// The primary accent. On light surfaces only as a surface with [`INK`] text.
const OCEAN_CYAN: Color32 = rgb(0x1ABFFF);
/// The secondary accent: the far end of the gradient of the mark.
const OCEAN_BLUE: Color32 = rgb(0x3A63FF);
/// Lines and borders on white (3.4 : 1).
const DEEP_CYAN: Color32 = rgb(0x1495C7);
/// Accent text on white (4.6 : 1).
const OCEAN_INK: Color32 = rgb(0x117EA8);
/// Text on cyan fills (9.4 : 1).
const INK: Color32 = rgb(0x0A0A09);

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const fn rgba(hex: u32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, alpha)
}

static LIGHT: Palette = Palette {
    canvas: rgb(0xF5FCFF),
    stage_top: rgb(0xFFFFFF),
    stage_bottom: rgb(0xE1F7FF),
    model: [0.50, 0.54, 0.62],
    glass: rgba(0xFFFFFF, 226),
    glass_stroke: rgba(0x19BBFA, 56),
    shadow: Color32::from_black_alpha(30),
    popup: rgb(0xFFFFFF),
    field: rgb(0xE4EEF2),
    field_hover: rgb(0xD3E3EA),
    hairline: rgba(0x19BBFA, 56),
    text: INK,
    text_soft: rgb(0x34373D),
    text_faint: rgb(0x565B63),
    accent: OCEAN_INK,
    accent_soft: rgba(0x1ABFFF, 46),
    on_accent: rgb(0xFFFFFF),
    selection: OCEAN_CYAN,
    button: OCEAN_CYAN,
    button_hover: rgb(0x12ADEC),
    on_button: INK,
    button_edge: DEEP_CYAN,
    ok: rgb(0x137A3A),
    warn: rgb(0xAD5600),
    error: rgb(0xC62828),
};

static DARK: Palette = Palette {
    canvas: rgb(0x0A0E10),
    stage_top: rgb(0x0E1315),
    stage_bottom: rgb(0x030506),
    model: [0.76, 0.79, 0.85],
    glass: rgba(0x141C1F, 224),
    glass_stroke: rgba(0xFFFFFF, 26),
    shadow: Color32::from_black_alpha(100),
    popup: rgb(0x182126),
    field: rgb(0x1C262B),
    field_hover: rgb(0x26333A),
    hairline: rgba(0xFFFFFF, 26),
    text: rgb(0xFFFFFF),
    text_soft: rgb(0xB0B8BC),
    text_faint: rgb(0x869196),
    accent: OCEAN_CYAN,
    accent_soft: rgba(0x1ABFFF, 40),
    on_accent: INK,
    selection: OCEAN_BLUE,
    button: OCEAN_CYAN,
    button_hover: rgb(0x4DCCFF),
    on_button: INK,
    // The pill has the colour of its fill: on dark surfaces it needs no outline.
    button_edge: OCEAN_CYAN,
    ok: rgb(0x4CC27F),
    warn: rgb(0xFFA45C),
    error: rgb(0xFF6B6B),
};

/// The colour of a mark (the tick, the exclamation mark) drawn on a disc of `background`:
/// the Ink of the brand or white, whichever contrasts more.
pub fn mark_on(background: Color32) -> Color32 {
    if contrast(INK, background) >= contrast(Color32::WHITE, background) {
        INK
    } else {
        Color32::WHITE
    }
}

/// The relative luminance of an opaque colour (WCAG 2.x): the weighted sum of the linear
/// light of its channels.
fn luminance(colour: Color32) -> f64 {
    let linear = |byte: u8| {
        let c = f64::from(byte) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let [r, g, b, _] = colour.to_array();
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// The contrast ratio of two opaque colours (WCAG 2.x): 1 for the same colour, 21 for black
/// and white.
pub(crate) fn contrast(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

// ---------------------------------------------------------------------------
// The egui style
// ---------------------------------------------------------------------------

/// Installs the style for both themes; egui picks the one of the system.
pub fn apply(ctx: &egui::Context) {
    ctx.style_mut_of(Theme::Light, |style| configure(style, false));
    ctx.style_mut_of(Theme::Dark, |style| configure(style, true));
}

/// What egui is told for a choice of look: dark, light, or follow the system.
pub fn preference(choice: ThemeChoice) -> egui::ThemePreference {
    match choice {
        ThemeChoice::Dark => egui::ThemePreference::Dark,
        ThemeChoice::Light => egui::ThemePreference::Light,
        ThemeChoice::System => egui::ThemePreference::System,
    }
}

/// Puts the choice in effect: the colours of the window and the theme of the native
/// title bar (a dark window under a light title bar would look odd).
pub fn set_look(ctx: &egui::Context, choice: ThemeChoice) {
    ctx.set_theme(preference(choice));
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(match choice {
        ThemeChoice::Dark => egui::SystemTheme::Dark,
        ThemeChoice::Light => egui::SystemTheme::Light,
        ThemeChoice::System => egui::SystemTheme::SystemDefault,
    }));
}

/// The colour the OpenGL surface is cleared with before egui draws: the window
/// background, so nothing flashes while the window is resized.
pub fn clear_color(visuals: &Visuals) -> [f32; 4] {
    Palette::of(visuals.dark_mode)
        .canvas
        .to_normalized_gamma_f32()
}

fn configure(style: &mut Style, dark: bool) {
    let p = Palette::of(dark);

    style.text_styles = [
        (TextStyle::Small, FontId::proportional(TEXT_SMALL)),
        (TextStyle::Body, FontId::proportional(TEXT_BODY)),
        (TextStyle::Button, FontId::proportional(TEXT_BODY)),
        (TextStyle::Heading, semibold(TEXT_HEADING)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();

    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size = Vec2::new(36.0, 32.0);
    style.spacing.menu_margin = Margin::same(6);
    style.spacing.window_margin = Margin::same(12);
    style.spacing.scroll = ScrollStyle::floating();
    style.animation_time = 0.15;

    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.panel_fill = p.canvas;
    v.window_fill = p.popup;
    v.window_stroke = Stroke::new(1.0, p.hairline);
    v.window_corner_radius = CornerRadius::same(MENU_RADIUS);
    v.menu_corner_radius = CornerRadius::same(MENU_RADIUS);
    let shadow = Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 110 } else { 46 }),
    };
    v.window_shadow = shadow;
    v.popup_shadow = shadow;
    v.extreme_bg_color = p.field;
    v.faint_bg_color = p.field;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.error;
    v.weak_text_color = Some(p.text_soft);
    // egui paints selected text with the stroke's colour on the fill, and draws the outline
    // of a text field that has the keyboard with that stroke: the colour of the text reads
    // on both fills and shows on the field.
    v.selection = Selection {
        bg_fill: p.selection,
        stroke: Stroke::new(1.0, p.text),
    };
    v.text_cursor.stroke = Stroke::new(2.0, p.accent);

    let widget = |fill: Color32, outline: Stroke| WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: outline,
        corner_radius: CornerRadius::same(CONTROL_RADIUS),
        fg_stroke: Stroke::new(1.0, p.text),
        expansion: 0.0,
    };
    let hairline = Stroke::new(1.0, p.hairline);
    v.widgets.noninteractive = widget(p.canvas, hairline);
    v.widgets.inactive = widget(p.field, Stroke::NONE);
    v.widgets.hovered = widget(p.field_hover, hairline);
    v.widgets.active = widget(p.accent_soft, Stroke::new(1.0, p.accent));
    v.widgets.open = widget(p.field_hover, hairline);

    style.visuals = v;
}

#[cfg(test)]
mod tests {
    //! The numbers are the eyes of whoever cannot see the window: every pair of colours that
    //! the window draws one on the other is measured here, with the contrast ratio of WCAG 2.x
    //! (text 4.5 : 1, faint text and marks 3 : 1), in both themes. Hairlines and the strokes of
    //! panels are decoration (they carry nothing a person needs to read) and are not measured;
    //! `doc/visual-identity.md` lists what each pair came to.

    use super::*;

    /// Body text and what is read as text.
    const BODY: f64 = 4.5;
    /// Faint text (labels and hints that repeat what is near them).
    const FAINT: f64 = 3.0;
    /// Marks, lines, the knob and the edge of a control.
    const GRAPHIC: f64 = 3.0;

    fn both() -> [(&'static str, &'static Palette); 2] {
        [("dark", &DARK), ("light", &LIGHT)]
    }

    fn hex(colour: Color32) -> String {
        let [r, g, b, _] = colour.to_array();
        format!("#{r:02X}{g:02X}{b:02X}")
    }

    /// An opaque colour from the channels (0 to 1) that the shader is given.
    fn opaque(unit: [f32; 3]) -> Color32 {
        let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        Color32::from_rgb(byte(unit[0]), byte(unit[1]), byte(unit[2]))
    }

    /// The surfaces that text and marks sit on, as they look on the screen: a translucent
    /// panel over each end of the stage and over the model (lit, and in the shadow that the
    /// shader gives the faces turned away from the light), the solid ones, and the wash of the
    /// accent on top of a panel.
    fn surfaces(p: &Palette) -> Vec<(&'static str, Color32)> {
        let glass_top = p.stage_top.blend(p.glass);
        vec![
            ("canvas", p.canvas),
            ("glass over the top of the stage", glass_top),
            (
                "glass over the bottom of the stage",
                p.stage_bottom.blend(p.glass),
            ),
            ("glass over the model", opaque(p.model).blend(p.glass)),
            (
                "glass over the model in shadow",
                opaque(p.model.map(|c| c * 0.30)).blend(p.glass),
            ),
            ("popup", p.popup),
            ("field", p.field),
            ("field under the pointer", p.field_hover),
            (
                "glass with the wash of the accent",
                glass_top.blend(p.accent_soft),
            ),
            (
                "popup with the wash of the accent",
                p.popup.blend(p.accent_soft),
            ),
        ]
    }

    /// The surfaces a panel, a card or a menu is: where the main button, a status line or a link
    /// is drawn.
    fn panels(p: &Palette) -> Vec<(&'static str, Color32)> {
        surfaces(p)
            .into_iter()
            .filter(|(name, _)| name.starts_with("glass over the") || *name == "popup")
            .filter(|(name, _)| !name.ends_with("in shadow"))
            .collect()
    }

    #[test]
    fn text_reads_on_every_surface_it_sits_on() {
        for (theme, p) in both() {
            for (surface, under) in surfaces(p) {
                for (tone, text, wanted) in [
                    ("text", p.text, BODY),
                    ("text_soft", p.text_soft, BODY),
                    ("text_faint", p.text_faint, FAINT),
                ] {
                    let ratio = contrast(text, under);
                    assert!(
                        ratio >= wanted,
                        "{theme}: {tone} on {surface} is {ratio:.2} : 1, wanted {wanted}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_status_colours_read_as_text_and_their_marks_as_icons() {
        for (theme, p) in both() {
            for (tone, colour) in [("ok", p.ok), ("warn", p.warn), ("error", p.error)] {
                for (surface, under) in panels(p).into_iter().chain([("canvas", p.canvas)]) {
                    let ratio = contrast(colour, under);
                    assert!(
                        ratio >= BODY,
                        "{theme}: {tone} on {surface} is {ratio:.2} : 1, wanted {BODY}"
                    );
                }
                // The tick and the exclamation mark on the disc and the triangle of that colour.
                let mark = mark_on(colour);
                let ratio = contrast(mark, colour);
                assert!(
                    ratio >= GRAPHIC,
                    "{theme}: the mark on {tone} is {ratio:.2} : 1"
                );
                let other = if mark == INK { Color32::WHITE } else { INK };
                assert!(
                    ratio >= contrast(other, colour),
                    "{theme}: {tone} has the worse mark"
                );
            }
        }
    }

    #[test]
    fn the_accent_shows_on_every_surface_and_carries_its_text() {
        for (theme, p) in both() {
            for (surface, under) in surfaces(p) {
                // Lines, rings, the knob, the progress bar, a spinner.
                let ratio = contrast(p.accent, under);
                assert!(
                    ratio >= GRAPHIC,
                    "{theme}: the accent on {surface} is {ratio:.2} : 1, wanted {GRAPHIC}"
                );
            }
            // Links are text, and they are in cards, on the solid surface of a pop-up.
            let ratio = contrast(p.accent, p.popup);
            assert!(
                ratio >= BODY,
                "{theme}: a link on a popup is {ratio:.2} : 1, wanted {BODY}"
            );
            // The highlighted row of a menu, the knob of a selector, the tick of a check box.
            let ratio = contrast(p.on_accent, p.accent);
            assert!(
                ratio >= BODY,
                "{theme}: text on the accent is {ratio:.2} : 1"
            );
            // Selected text is painted in the colour of the text.
            let ratio = contrast(p.text, p.selection);
            assert!(ratio >= BODY, "{theme}: selected text is {ratio:.2} : 1");
        }
    }

    #[test]
    fn the_main_button_is_the_pill_of_the_brand_in_both_looks() {
        for (theme, p) in both() {
            assert_eq!(p.button, OCEAN_CYAN, "{theme}");
            assert_eq!(p.on_button, INK, "{theme}");
            // The label reads at rest, under the pointer and pressed.
            let pressed = |c: Color32| c.lerp_to_gamma(Color32::BLACK, BUTTON_PRESSED);
            for fill in [
                p.button,
                p.button_hover,
                pressed(p.button),
                pressed(p.button_hover),
            ] {
                let ratio = contrast(p.on_button, fill);
                assert!(
                    ratio >= BODY,
                    "{theme}: the label on {} is {ratio:.2} : 1",
                    hex(fill)
                );
            }
            for (surface, under) in panels(p) {
                // While it is busy the fill is partly the surface.
                let busy = under.blend(p.button.gamma_multiply(BUTTON_BUSY));
                let ratio = contrast(p.on_button, busy);
                assert!(
                    ratio >= BODY,
                    "{theme}: the busy label on {surface} is {ratio:.2} : 1"
                );
                // The edge of the pill against what it sits on (the fill alone is 2.1 : 1 on white).
                let ratio = contrast(p.button_edge, under);
                assert!(
                    ratio >= GRAPHIC,
                    "{theme}: the edge of the button on {surface} is {ratio:.2} : 1, wanted {GRAPHIC}"
                );
            }
        }
    }

    #[test]
    fn the_model_is_legible_on_both_ends_of_the_stage() {
        for (theme, p) in both() {
            let lit = opaque(p.model);
            // At its darkest the shader gives a face 30 % of the colour.
            let shadow = opaque(p.model.map(|c| c * 0.30));
            for (end, stage) in [("top", p.stage_top), ("bottom", p.stage_bottom)] {
                let ratio = contrast(lit, stage);
                assert!(
                    ratio >= GRAPHIC,
                    "{theme}: the lit model on the {end} is {ratio:.2} : 1"
                );
                let ratio = contrast(shadow, stage);
                assert!(
                    ratio >= 1.5,
                    "{theme}: the model in shadow on the {end} is {ratio:.2} : 1"
                );
            }
        }
    }

    #[test]
    fn the_stage_the_text_and_the_borders_are_the_neutrals_of_the_brand() {
        // BRAND.md: the card gradient, the heading (top and bottom of its gradient), the body
        // text and the borders (white at 10 %, `#19BBFA` at 22 %).
        assert_eq!(
            [DARK.stage_top, DARK.stage_bottom].map(hex),
            ["#0E1315", "#030506"]
        );
        assert_eq!(
            [LIGHT.stage_top, LIGHT.stage_bottom].map(hex),
            ["#FFFFFF", "#E1F7FF"]
        );
        assert_eq!(
            [DARK.text, DARK.text_soft, DARK.text_faint].map(hex),
            ["#FFFFFF", "#B0B8BC", "#869196"]
        );
        assert_eq!(
            [LIGHT.text, LIGHT.text_soft, LIGHT.text_faint].map(hex),
            ["#0A0A09", "#34373D", "#565B63"]
        );
        assert_eq!(DARK.glass_stroke, rgba(0xFFFFFF, 26));
        assert_eq!(LIGHT.glass_stroke, rgba(0x19BBFA, 56));
        assert_eq!(DARK.hairline, DARK.glass_stroke);
        assert_eq!(LIGHT.hairline, LIGHT.glass_stroke);
    }

    #[test]
    fn both_themes_define_everything_and_keep_to_their_own_half() {
        for (theme, p) in both() {
            // Naming every field: a new one does not compile here until it is checked.
            let Palette {
                canvas,
                stage_top,
                stage_bottom,
                model,
                glass,
                glass_stroke,
                shadow,
                popup,
                field,
                field_hover,
                hairline,
                text,
                text_soft,
                text_faint,
                accent,
                accent_soft,
                on_accent,
                selection,
                button,
                button_hover,
                on_button,
                button_edge,
                ok,
                warn,
                error,
            } = p;
            let dark = theme == "dark";
            for (what, surface) in [
                ("canvas", canvas),
                ("stage_top", stage_top),
                ("stage_bottom", stage_bottom),
                ("popup", popup),
                ("field", field),
                ("field_hover", field_hover),
            ] {
                let light = luminance(*surface);
                assert!(
                    if dark { light < 0.05 } else { light > 0.6 },
                    "{theme}: {what} has a luminance of {light:.3}"
                );
            }
            for (what, tone) in [
                ("text", text),
                ("text_soft", text_soft),
                ("text_faint", text_faint),
            ] {
                let light = luminance(*tone);
                assert!(
                    if dark { light > 0.2 } else { light < 0.2 },
                    "{theme}: {what} has a luminance of {light:.3}"
                );
            }
            // Opaque where a colour is a solid one, translucent where it lets the surface show.
            for (what, solid) in [
                ("canvas", canvas),
                ("stage_top", stage_top),
                ("stage_bottom", stage_bottom),
                ("popup", popup),
                ("field", field),
                ("field_hover", field_hover),
                ("text", text),
                ("text_soft", text_soft),
                ("text_faint", text_faint),
                ("accent", accent),
                ("on_accent", on_accent),
                ("selection", selection),
                ("button", button),
                ("button_hover", button_hover),
                ("on_button", on_button),
                ("button_edge", button_edge),
                ("ok", ok),
                ("warn", warn),
                ("error", error),
            ] {
                assert_eq!(solid.a(), 255, "{theme}: {what} is not opaque");
            }
            for (what, wash) in [
                ("glass", glass),
                ("glass_stroke", glass_stroke),
                ("shadow", shadow),
                ("hairline", hairline),
                ("accent_soft", accent_soft),
            ] {
                assert!(
                    wash.a() > 0 && wash.a() < 255,
                    "{theme}: {what} should be translucent, its alpha is {}",
                    wash.a()
                );
            }
            assert!(
                model.iter().all(|c| (0.0..=1.0).contains(c)),
                "{theme}: model"
            );
        }
        // Nothing was copied from one theme to the other.
        for (what, a, b) in [
            ("canvas", DARK.canvas, LIGHT.canvas),
            ("popup", DARK.popup, LIGHT.popup),
            ("field", DARK.field, LIGHT.field),
            ("text", DARK.text, LIGHT.text),
            ("accent", DARK.accent, LIGHT.accent),
            ("ok", DARK.ok, LIGHT.ok),
            ("warn", DARK.warn, LIGHT.warn),
            ("error", DARK.error, LIGHT.error),
        ] {
            assert_ne!(a, b, "{what} is the same in both themes");
        }
    }

    #[test]
    fn the_egui_style_of_each_theme_follows_its_palette() {
        let ctx = egui::Context::default();
        apply(&ctx);
        for (theme, p) in [(Theme::Dark, &DARK), (Theme::Light, &LIGHT)] {
            let style = ctx.style_of(theme);
            let v = &style.visuals;
            assert_eq!(v.dark_mode, theme == Theme::Dark);
            assert_eq!(v.panel_fill, p.canvas);
            assert_eq!(v.window_fill, p.popup);
            assert_eq!(v.extreme_bg_color, p.field);
            assert_eq!(v.hyperlink_color, p.accent);
            assert_eq!(v.warn_fg_color, p.warn);
            assert_eq!(v.error_fg_color, p.error);
            // A selection: the fill, and the colour of the text in it (and of the outline of a
            // text field that has the keyboard).
            assert_eq!(v.selection.bg_fill, p.selection);
            assert_eq!(v.selection.stroke.color, p.text);
            assert_eq!(v.text_cursor.stroke.color, p.accent);
            assert_eq!(v.widgets.noninteractive.bg_fill, p.canvas);
            assert_eq!(v.widgets.inactive.bg_fill, p.field);
            assert_eq!(v.widgets.hovered.bg_fill, p.field_hover);
            assert_eq!(v.widgets.active.bg_fill, p.accent_soft);
            assert_eq!(v.widgets.active.bg_stroke.color, p.accent);
            for state in [
                &v.widgets.noninteractive,
                &v.widgets.inactive,
                &v.widgets.hovered,
                &v.widgets.active,
                &v.widgets.open,
            ] {
                assert_eq!(state.fg_stroke.color, p.text);
            }
        }
    }

    #[test]
    fn the_palette_follows_the_theme_and_the_choice_follows_the_preference() {
        assert_eq!(Palette::of(true).canvas, DARK.canvas);
        assert_eq!(Palette::of(false).canvas, LIGHT.canvas);
        let ctx = egui::Context::default();
        for (theme, p) in [
            (Theme::Light, &LIGHT),
            (Theme::Dark, &DARK),
            (Theme::Light, &LIGHT),
        ] {
            ctx.set_theme(theme);
            assert_eq!(Palette::of_context(&ctx).canvas, p.canvas);
        }
        assert_eq!(preference(ThemeChoice::Dark), egui::ThemePreference::Dark);
        assert_eq!(preference(ThemeChoice::Light), egui::ThemePreference::Light);
        assert_eq!(
            preference(ThemeChoice::System),
            egui::ThemePreference::System
        );
        // What the surface is cleared with follows the theme, so nothing flashes on a resize.
        assert_eq!(
            clear_color(&Visuals::dark()),
            DARK.canvas.to_normalized_gamma_f32()
        );
        assert_eq!(
            clear_color(&Visuals::light()),
            LIGHT.canvas.to_normalized_gamma_f32()
        );
    }

    #[test]
    fn the_wcag_helpers_give_the_known_ratios() {
        let (black, white) = (Color32::BLACK, Color32::WHITE);
        assert!((contrast(black, white) - 21.0).abs() < 1e-9);
        assert!((contrast(white, white) - 1.0).abs() < 1e-9);
        // The figures the brand file gives for its tokens (BRAND.md).
        assert!((contrast(OCEAN_CYAN, white) - 2.1).abs() < 0.05);
        assert!((contrast(DEEP_CYAN, white) - 3.4).abs() < 0.05);
        assert!((contrast(OCEAN_INK, white) - 4.6).abs() < 0.05);
        assert!((contrast(INK, OCEAN_CYAN) - 9.4).abs() < 0.05);
    }

    #[test]
    fn a_mark_is_ink_on_a_light_disc_and_white_on_a_dark_one() {
        assert_eq!(mark_on(OCEAN_CYAN), INK);
        assert_eq!(mark_on(Color32::WHITE), INK);
        assert_eq!(mark_on(OCEAN_INK), Color32::WHITE);
        assert_eq!(mark_on(Color32::BLACK), Color32::WHITE);
    }
}
