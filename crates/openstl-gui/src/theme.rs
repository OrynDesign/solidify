// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The look of the window, in one place: colours of the light and dark themes,
//! sizes, the type scale and the egui style built from them.
//!
//! To change how the window looks, change the numbers here. The theme follows
//! the system (egui's default), so both palettes are always installed.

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

/// Every colour of the window, for one theme. The neutrals are the charcoal of the
/// logo's tile (dark theme) and the white and silver of its cube (light theme); the
/// one brand colour is the blue of the logo's mesh, [`BRAND_BLUE`], the same in both
/// themes. Orange is not a brand colour: it marks warnings and the back faces of the
/// 3D view.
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
    /// Thin lines and outlines.
    pub hairline: Color32,
    /// Primary, secondary and tertiary text.
    pub text: Color32,
    pub text_soft: Color32,
    pub text_faint: Color32,
    /// The main colour: the primary button, the selection, the drop highlight.
    pub accent: Color32,
    pub accent_hover: Color32,
    /// A light wash of the accent (backgrounds of highlighted things).
    pub accent_soft: Color32,
    /// Text on top of the accent.
    pub on_accent: Color32,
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

/// The blue of the logo's mesh: the accent of both themes. White text on it reads at
/// 4.6 : 1.
const BRAND_BLUE: Color32 = rgb(0x3D6CF0);

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const fn rgba(hex: u32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, alpha)
}

static LIGHT: Palette = Palette {
    canvas: rgb(0xF1F2F4),
    stage_top: rgb(0xFAFAFB),
    stage_bottom: rgb(0xDEE0E4),
    model: [0.50, 0.54, 0.62],
    glass: rgba(0xFFFFFF, 226),
    glass_stroke: rgba(0x14161A, 26),
    shadow: Color32::from_black_alpha(30),
    popup: rgb(0xFFFFFF),
    field: rgb(0xE6E8EB),
    field_hover: rgb(0xD9DCE0),
    hairline: rgba(0x14161A, 28),
    text: rgb(0x17181B),
    text_soft: rgb(0x50545B),
    text_faint: rgb(0x666A72),
    accent: BRAND_BLUE,
    accent_hover: rgb(0x3462E0),
    accent_soft: rgba(0x3D6CF0, 34),
    on_accent: rgb(0xFFFFFF),
    ok: rgb(0x1F9D55),
    warn: rgb(0xD9731A),
    error: rgb(0xD13B3B),
};

static DARK: Palette = Palette {
    canvas: rgb(0x17181B),
    stage_top: rgb(0x2B2D32),
    stage_bottom: rgb(0x101113),
    model: [0.76, 0.79, 0.85],
    glass: rgba(0x202226, 224),
    glass_stroke: rgba(0xFFFFFF, 28),
    shadow: Color32::from_black_alpha(100),
    popup: rgb(0x2A2C31),
    field: rgb(0x2D2F34),
    field_hover: rgb(0x393C42),
    hairline: rgba(0xFFFFFF, 30),
    text: rgb(0xECEDEF),
    text_soft: rgb(0xA9ACB3),
    text_faint: rgb(0x8F9299),
    accent: BRAND_BLUE,
    accent_hover: rgb(0x3462E0),
    accent_soft: rgba(0x3D6CF0, 44),
    on_accent: rgb(0xFFFFFF),
    ok: rgb(0x4CC27F),
    warn: rgb(0xFFA45C),
    error: rgb(0xFF6B6B),
};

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
    v.selection = Selection {
        bg_fill: p.accent,
        stroke: Stroke::new(1.0, p.on_accent),
    };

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
