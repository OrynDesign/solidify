//! Menus in the manner of macOS, as a small reusable structure.
//!
//! A menu is described as data and drawn by [`bar`]. This is the pattern for every
//! menu of the window, now and later:
//!
//! - a **title** in the bar opens a list;
//! - an entry that is a plain action ([`Entry::Action`]) has no arrow; it can be
//!   disabled (greyed, it does nothing) and can have a tooltip, which is how a
//!   recent file shows its whole path;
//! - an entry that has options of its own ([`Entry::Submenu`]) shows a
//!   right-pointing arrow and opens a submenu beside it, as soon as the pointer is
//!   on it;
//! - the current option of a group ([`Entry::Choice`]) carries a check mark at the
//!   left, and every entry of that list is indented to leave room for it;
//! - a [`Entry::Separator`] draws a thin line between groups;
//! - a menu without entries is only a title that opens nothing (egui would open an
//!   empty box).
//!
//! The type gets smaller at each level (see `theme::MENU_TEXT`): the titles of the
//! bar, then the entries of a drop-down, then the entries of a submenu. The entry
//! under the pointer, and the one whose submenu is open, is highlighted with the
//! accent colour as in macOS.
//!
//! The menus do not change the window: [`bar`] reports which action was chosen.
//! Opening, hovering and closing (a click outside, Escape) are egui's own.

use std::borrow::Cow;

use eframe::egui::containers::menu::{MenuState, SubMenu};
use eframe::egui::{
    self, Button, CornerRadius, FontId, Response, RichText, Sense, Ui, WidgetInfo, WidgetType,
    pos2, vec2,
};

use crate::icons::{self, Icon};
use crate::theme::{
    MENU_ARROW_WIDTH, MENU_CHECK_WIDTH, MENU_ITEM_RADIUS, MENU_LABEL_GAP, MENU_PAD_X, MENU_PAD_Y,
    menu_text,
};
use crate::widgets::palette;

/// The text of an entry: a fixed text (the translations) or one made on the spot
/// (a file name, "Export as STEP...").
pub type Label = Cow<'static, str>;

/// An entry of a menu; `A` is what the window is told when it is chosen.
pub enum Entry<A> {
    /// A plain action: no arrow, no check mark.
    Action {
        label: Label,
        action: A,
        enabled: bool,
        /// Shown when the pointer rests on the entry.
        hint: Option<String>,
    },
    /// One option of a group, with a check mark when it is the current one.
    Choice {
        label: Label,
        checked: bool,
        action: A,
    },
    /// An entry with options of its own: it shows an arrow and opens a submenu.
    Submenu {
        label: Label,
        entries: Vec<Entry<A>>,
    },
    /// A thin line between two groups of entries.
    Separator,
}

impl<A> Entry<A> {
    /// A plain action, enabled and without a tooltip.
    pub fn action(label: impl Into<Label>, action: A) -> Self {
        Entry::Action {
            label: label.into(),
            action,
            enabled: true,
            hint: None,
        }
    }

    /// One option of a group; `checked` marks the current one.
    pub fn choice(label: impl Into<Label>, checked: bool, action: A) -> Self {
        Entry::Choice {
            label: label.into(),
            checked,
            action,
        }
    }

    /// An entry that opens a submenu.
    pub fn submenu(label: impl Into<Label>, entries: Vec<Entry<A>>) -> Self {
        Entry::Submenu {
            label: label.into(),
            entries,
        }
    }

    /// Enables or disables a plain action (other entries are left as they are).
    pub fn enabled(mut self, on: bool) -> Self {
        if let Entry::Action { enabled, .. } = &mut self {
            *enabled = on;
        }
        self
    }

    /// Gives a plain action a tooltip.
    pub fn hint(mut self, text: impl Into<String>) -> Self {
        if let Entry::Action { hint, .. } = &mut self {
            *hint = Some(text.into());
        }
        self
    }

    /// The text of the entry (`None` for a separator).
    pub fn label(&self) -> Option<&str> {
        match self {
            Entry::Action { label, .. }
            | Entry::Choice { label, .. }
            | Entry::Submenu { label, .. } => Some(label),
            Entry::Separator => None,
        }
    }
}

/// A title of the menu bar and the list it opens.
pub struct Menu<A> {
    pub title: &'static str,
    pub entries: Vec<Entry<A>>,
}

/// What one frame of the menu bar reports.
pub struct Bar<A> {
    /// The action that was chosen this frame, if any.
    pub picked: Option<A>,
    /// Where the titles are, in order (the tests click there).
    pub titles: Vec<egui::Rect>,
}

/// Draws the menu bar in `ui` (the left part of the top bar) and its menus.
pub fn bar<A: Copy>(ui: &mut Ui, menus: &[Menu<A>]) -> Bar<A> {
    let p = palette(ui);
    let mut picked = None;
    let mut titles = Vec::with_capacity(menus.len());
    egui::MenuBar::new()
        .style(|style: &mut egui::Style| {
            egui::containers::menu::menu_style(style);
            style.spacing.button_padding = vec2(MENU_PAD_X, 5.0);
            style.spacing.item_spacing.x = 2.0;
        })
        .ui(ui, |ui| {
            for menu in menus {
                let title = RichText::new(menu.title).size(menu_text(0)).color(p.text);
                let rect = if menu.entries.is_empty() {
                    ui.add(Button::new(title)).rect
                } else {
                    ui.menu_button(title, |ui| entries(ui, &menu.entries, 1, &mut picked))
                        .response
                        .rect
                };
                titles.push(rect);
            }
        });
    Bar { picked, titles }
}

/// The entries of one list, at depth `level` (1 for a drop-down).
fn entries<A: Copy>(ui: &mut Ui, list: &[Entry<A>], level: usize, picked: &mut Option<A>) {
    let font = FontId::proportional(menu_text(level));
    let has_checks = list.iter().any(|e| matches!(e, Entry::Choice { .. }));
    let has_arrows = list.iter().any(|e| matches!(e, Entry::Submenu { .. }));

    // Every entry of a list is as wide as the widest, so the highlight is a clean bar.
    let color = palette(ui).text;
    let widest = list
        .iter()
        .filter_map(Entry::label)
        .map(|label| {
            ui.painter()
                .layout_no_wrap(label.to_string(), font.clone(), color)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    let width = 2.0 * MENU_PAD_X
        + if has_checks { MENU_CHECK_WIDTH } else { 0.0 }
        + widest
        + if has_arrows {
            MENU_LABEL_GAP + MENU_ARROW_WIDTH
        } else {
            0.0
        };
    ui.set_width(width);
    // The entries touch each other, as in macOS: the padding is inside them.
    ui.spacing_mut().item_spacing.y = 0.0;

    let slot = Slot {
        level,
        has_checks,
        has_arrows,
    };
    for entry in list {
        match entry {
            Entry::Separator => separator(ui),
            Entry::Action {
                label,
                action,
                enabled,
                hint,
            } => {
                let mut response = item(ui, &slot, label, None, false, *enabled);
                if let Some(hint) = hint {
                    response = response.on_hover_text(hint);
                }
                if *enabled && response.clicked() {
                    *picked = Some(*action);
                }
            }
            Entry::Choice {
                label,
                checked,
                action,
            } => {
                if item(ui, &slot, label, Some(*checked), false, true).clicked() {
                    *picked = Some(*action);
                }
            }
            Entry::Submenu {
                label,
                entries: sub,
            } => {
                let response = item(ui, &slot, label, None, true, true);
                SubMenu::new().show(ui, &response, |ui| entries(ui, sub, level + 1, picked));
            }
        }
    }
}

/// How the entries of one list are laid out.
struct Slot {
    level: usize,
    has_checks: bool,
    has_arrows: bool,
}

/// One entry: highlight, check mark column, label and arrow. `checked` is `Some`
/// for an option of a group; `arrow` for an entry that opens a submenu; a disabled
/// entry is greyed and does not react.
fn item(
    ui: &mut Ui,
    slot: &Slot,
    label: &str,
    checked: Option<bool>,
    arrow: bool,
    enabled: bool,
) -> Response {
    let p = palette(ui);
    let font = FontId::proportional(menu_text(slot.level));
    let line = ui.painter().fonts_mut(|fonts| fonts.row_height(&font));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), line + 2.0 * MENU_PAD_Y), sense);
    response.widget_info(|| match checked {
        Some(on) => WidgetInfo::selected(WidgetType::SelectableLabel, enabled, on, label),
        None => WidgetInfo::labeled(WidgetType::Button, enabled, label),
    });

    // Highlighted under the pointer, and while its own submenu is open.
    let open = arrow
        && MenuState::from_ui(ui, |state, _| {
            state.open_item == Some(SubMenu::id_from_widget_id(response.id))
        });
    let active = enabled && (response.hovered() || open);
    let color = if !enabled {
        p.text_faint
    } else if active {
        p.on_accent
    } else {
        p.text
    };

    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, CornerRadius::same(MENU_ITEM_RADIUS), p.accent);
    }
    let mut left = rect.left() + MENU_PAD_X;
    if slot.has_checks {
        if checked == Some(true) {
            let mark = egui::Rect::from_center_size(
                pos2(left + MENU_CHECK_WIDTH / 2.0 - 2.0, rect.center().y),
                vec2(line * 0.8, line * 0.8),
            );
            icons::draw(painter, Icon::Tick, mark, color);
        }
        left += MENU_CHECK_WIDTH;
    }
    let galley = painter.layout_no_wrap(label.to_string(), font, color);
    painter.galley(
        pos2(left, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    if slot.has_arrows && arrow {
        let mark = egui::Rect::from_center_size(
            pos2(
                rect.right() - MENU_PAD_X - MENU_ARROW_WIDTH / 2.0,
                rect.center().y,
            ),
            vec2(line * 0.8, line * 0.8),
        );
        icons::draw(painter, Icon::ChevronRight, mark, color);
    }
    response
}

/// A thin line between two groups.
fn separator(ui: &mut Ui) {
    let p = palette(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    let y = rect.center().y;
    ui.painter().hline(
        rect.left() + MENU_PAD_X..=rect.right() - MENU_PAD_X,
        y,
        egui::Stroke::new(1.0, p.hairline),
    );
}
