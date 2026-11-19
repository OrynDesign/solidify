// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The bar at the top of the window. At the left: the logo and name, then the
//! menus; at the right: the tagline.
//!
//! The menus are described as data and drawn by `menu.rs` (drop-downs in the
//! manner of macOS: an arrow for an entry with options of its own, a check mark
//! for the current option, a disabled entry greyed, smaller type at each level):
//!
//! ```text
//! File      Import...                       a plain action (one model or several)
//!           Open Recent >   bracket.stl     the last 8 files, then "Clear menu"
//!           ----------
//!           Export as STEP...               the same as the Convert button
//!           Show in folder                  the saved STEP, else the loaded model
//!           ----------
//!           Close model
//!           Exit
//! Settings  Theme >         Dark mode       the current choice has a check mark
//!                           Light mode
//!                           PC mode         (follow the computer)
//!           Language >      English, Italiano...
//!           Surfaces >      Recognise and align shapes   (the default) shapes, then
//!                                                  parallel, perpendicular, coaxial
//!                           Recognise shapes       flat faces, cylinders, as fitted
//!                           Merge flat faces       cylinders stay small flat faces
//!                           One face per triangle
//!           Model colour >  [#] Choose a colour...   a swatch of the colour in use; opens the
//!                                                    card of `colour_card.rs`
//!                               Reset to default colour   greyed while it is the default
//!           ----------
//!           Reset settings...
//! Help      Report a problem...             the window of `feedback/`, a problem selected
//!           Send a request or feedback...   the same window, a request selected
//!           ----------
//!           About Solidify...               the card of `about_card.rs`: version, copyright, licence
//! ```
//!
//! The look, the language, the surfaces, the colour of the model (if one was chosen) and the
//! recent files are remembered between runs (see `settings.rs`). To add a menu, an entry or an option, add it to
//! `App::menus` and say what it does in the `match` of [`App::top_bar`].

use eframe::egui::{self, Color32, RichText, Sense, Vec2};

use crate::app::{App, ConvertState, LoadState, file_name, shorten};
use crate::feedback::report::Kind as ReportKind;
use crate::i18n::{Lang, Msg};
use crate::icons;
use crate::menu::{self, Entry, Menu};
use crate::model_colour::Rgb;
use crate::queue::Queue;
use crate::reveal;
use crate::settings::{Os, Surfaces, ThemeChoice};
use crate::theme::{Palette, TEXT_TITLE, TOPBAR_HEIGHT, semibold};
use crate::widgets::palette;

/// Side of the logo in the bar.
const LOGO_SIZE: f32 = 30.0;
/// Space between the name and the menus.
const MENU_GAP: f32 = 14.0;
/// The longest file name shown in Open Recent, in characters (a longer one is
/// shortened in the middle; its tooltip has the whole path).
const RECENT_NAME_CHARS: usize = 36;

/// What the menus can ask the window to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuAction {
    /// File > Import...
    Import,
    /// File > Open Recent > the file at this place of the list.
    OpenRecent(usize),
    /// File > Open Recent > Clear menu.
    ClearRecent,
    /// File > Export as STEP...
    Export,
    /// File > Show in folder.
    ShowInFolder,
    /// File > Close model.
    CloseModel,
    /// File > Exit.
    Exit,
    /// Settings > Theme > one of the looks.
    Theme(ThemeChoice),
    /// Settings > Language > one of the languages.
    Language(Lang),
    /// Settings > Surfaces > one of the ways to make faces.
    Surfaces(Surfaces),
    /// Settings > Model colour > Choose a colour...
    ChooseModelColour,
    /// Settings > Model colour > Reset to default colour.
    ResetModelColour,
    /// Settings > Reset settings... (opens the card that asks: `reset_card.rs`).
    Reset,
    /// Help > Report a problem...
    ReportProblem,
    /// Help > Send a request or feedback...
    SendFeedback,
    /// Help > About Solidify... (the card of `about_card.rs`).
    About,
}

impl App {
    /// The menus of the bar, in the language and the state of the moment; `palette` is that of
    /// the look in use (the swatch of the model colour is its colour when none was chosen).
    fn menus(&mut self, now: f64, palette: &Palette) -> Vec<Menu<MenuAction>> {
        let lang = self.lang;

        // A queue that is running is writing files, as a conversion is.
        let queue_running = self.queue.as_ref().is_some_and(Queue::is_running);
        let converting = matches!(self.convert, ConvertState::Running(_));
        // What is being written is not given up for another model: Import and the recent
        // models wait, as Close model and Exit do.
        let writing = self.is_writing();

        // Open Recent: the file names, with the whole path as a tooltip. A file that
        // is gone stays in the list, greyed and disabled, so that the list does not
        // change under the hand. While a queue runs they are all greyed: opening one
        // would drop the queue, whose workers would go on writing files that nothing
        // shows or can cancel (and one that converts a model would lose its answer).
        let mut recent: Vec<Entry<MenuAction>> = Vec::new();
        let paths = self.recent.clone();
        for (i, path) in paths.iter().enumerate() {
            let exists = self.existence.exists(now, path);
            recent.push(
                Entry::action(
                    shorten(&file_name(path), RECENT_NAME_CHARS),
                    MenuAction::OpenRecent(i),
                )
                .enabled(exists && !writing)
                .hint(path.display().to_string()),
            );
        }
        if recent.is_empty() {
            recent.push(
                Entry::action(lang.t(Msg::RecentEmpty), MenuAction::ClearRecent).enabled(false),
            );
        } else {
            recent.push(Entry::Separator);
            recent.push(Entry::action(
                lang.t(Msg::ClearRecent),
                MenuAction::ClearRecent,
            ));
        }

        let loaded = matches!(self.load, LoadState::Loaded(_));
        let can_export = loaded && self.blockers.is_empty() && !converting;
        let can_reveal = self.reveal_target(now).is_some();
        let can_close = !converting
            && !queue_running
            && (!matches!(self.load, LoadState::Idle) || self.queue.is_some());
        let export_label = lang.tf(Msg::MenuExport, &[&self.output_format.name()]);

        // The swatch shows the colour the model has: the one chosen, else that of the look.
        let [red, green, blue] = self
            .model_colour
            .unwrap_or_else(|| Rgb::from_unit(palette.model))
            .0;
        let swatch = Color32::from_rgb(red, green, blue);
        let look =
            |label, choice| Entry::choice(label, self.theme == choice, MenuAction::Theme(choice));
        let surface = |label, choice| {
            Entry::choice(label, self.surfaces == choice, MenuAction::Surfaces(choice))
        };
        vec![
            Menu {
                title: lang.t(Msg::MenuFile),
                entries: vec![
                    Entry::action(lang.t(Msg::MenuImport), MenuAction::Import).enabled(!writing),
                    Entry::submenu(lang.t(Msg::MenuRecent), recent),
                    Entry::Separator,
                    Entry::action(export_label, MenuAction::Export).enabled(can_export),
                    Entry::action(
                        lang.t(reveal::menu_label(Os::current())),
                        MenuAction::ShowInFolder,
                    )
                    .enabled(can_reveal),
                    Entry::Separator,
                    Entry::action(lang.t(Msg::MenuClose), MenuAction::CloseModel)
                        .enabled(can_close),
                    // A conversion in progress is writing a file: leaving now could
                    // leave a temporary one behind.
                    Entry::action(lang.t(Msg::MenuExit), MenuAction::Exit)
                        .enabled(!converting && !queue_running),
                ],
            },
            Menu {
                title: lang.t(Msg::MenuSettings),
                entries: vec![
                    Entry::submenu(
                        lang.t(Msg::MenuTheme),
                        vec![
                            look(lang.t(Msg::ThemeDark), ThemeChoice::Dark),
                            look(lang.t(Msg::ThemeLight), ThemeChoice::Light),
                            look(lang.t(Msg::ThemeSystem), ThemeChoice::System),
                        ],
                    ),
                    Entry::submenu(
                        lang.t(Msg::Language),
                        Lang::ALL
                            .iter()
                            .map(|&other| {
                                Entry::choice(
                                    other.native_name(),
                                    other == self.lang,
                                    MenuAction::Language(other),
                                )
                            })
                            .collect(),
                    ),
                    Entry::submenu(
                        lang.t(Msg::MenuSurfaces),
                        vec![
                            surface(lang.t(Msg::SurfacesAligned), Surfaces::Aligned),
                            surface(lang.t(Msg::SurfacesShapes), Surfaces::Shapes),
                            surface(lang.t(Msg::SurfacesMerge), Surfaces::Flat),
                            surface(lang.t(Msg::SurfacesTriangles), Surfaces::Triangles),
                        ],
                    ),
                    Entry::submenu(
                        lang.t(Msg::MenuModelColour),
                        vec![
                            Entry::action(
                                lang.t(Msg::ModelColourChoose),
                                MenuAction::ChooseModelColour,
                            )
                            .swatch(swatch),
                            Entry::action(
                                lang.t(Msg::ModelColourReset),
                                MenuAction::ResetModelColour,
                            )
                            .enabled(self.model_colour.is_some()),
                        ],
                    ),
                    Entry::Separator,
                    Entry::action(lang.t(Msg::MenuReset), MenuAction::Reset),
                ],
            },
            Menu {
                title: lang.t(Msg::Help),
                entries: vec![
                    Entry::action(lang.t(Msg::MenuReportProblem), MenuAction::ReportProblem),
                    Entry::action(lang.t(Msg::MenuSendFeedback), MenuAction::SendFeedback),
                    Entry::Separator,
                    Entry::action(lang.t(Msg::MenuAbout), MenuAction::About),
                ],
            },
        ]
    }

    pub(crate) fn top_bar(&mut self, ui: &mut egui::Ui) {
        let (lang, p) = (self.lang, palette(ui));
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let menus = self.menus(now, p);
        let (bar, ()) = egui::Sides::new().height(TOPBAR_HEIGHT).show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (slot, _) = ui.allocate_exact_size(Vec2::splat(LOGO_SIZE), Sense::hover());
                icons::logo(ui.painter(), slot, false);
                ui.label(
                    RichText::new("Solidify")
                        .font(semibold(TEXT_TITLE))
                        .color(p.text),
                );
                ui.add_space(MENU_GAP - ui.spacing().item_spacing.x);
                menu::bar(ui, &menus)
            },
            |ui| {
                ui.label(RichText::new(lang.t(Msg::Subtitle)).color(p.text_faint));
            },
        );
        match bar.picked {
            Some(MenuAction::Import) => self.pick_file(&ctx),
            Some(MenuAction::OpenRecent(i)) => {
                // Through `accept_many`, which leaves a queue that is running alone.
                if let Some(path) = self.recent.get(i).cloned() {
                    self.accept_many(&ctx, vec![path]);
                }
            }
            Some(MenuAction::ClearRecent) => self.clear_recent(),
            Some(MenuAction::Export) => self.request_convert(&ctx),
            Some(MenuAction::ShowInFolder) => {
                if let Some(path) = self.reveal_target(now) {
                    reveal::reveal(&path);
                }
            }
            Some(MenuAction::CloseModel) => self.close_model(),
            Some(MenuAction::Exit) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Some(MenuAction::Theme(choice)) => self.set_theme(&ctx, choice),
            Some(MenuAction::Language(lang)) => self.set_language(&ctx, lang),
            Some(MenuAction::Surfaces(surfaces)) => self.set_surfaces(surfaces),
            Some(MenuAction::ChooseModelColour) => self.colour_card.toggle(),
            Some(MenuAction::ResetModelColour) => self.reset_model_colour(),
            Some(MenuAction::Reset) => self.reset_settings(),
            Some(MenuAction::ReportProblem) => self.open_feedback(&ctx, ReportKind::Problem),
            Some(MenuAction::SendFeedback) => self.open_feedback(&ctx, ReportKind::Request),
            Some(MenuAction::About) => self.open_about(),
            None => {}
        }
        for (name, rect) in ["menu_file", "menu_settings", "menu_help"]
            .into_iter()
            .zip(bar.titles)
        {
            self.probe(name, rect);
        }
    }
}

/// One line of a menu, as the tests see it (a separator has the label "-").
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub label: String,
    pub enabled: bool,
    pub checked: bool,
    pub hint: Option<String>,
    pub swatch: Option<Color32>,
}

#[cfg(test)]
impl Row {
    fn of<A>(entry: &Entry<A>) -> Row {
        let (label, enabled, checked, hint, swatch) = match entry {
            Entry::Action {
                label,
                enabled,
                hint,
                swatch,
                ..
            } => (label.to_string(), *enabled, false, hint.clone(), *swatch),
            Entry::Choice { label, checked, .. } => (label.to_string(), true, *checked, None, None),
            Entry::Submenu { label, .. } => (label.to_string(), true, false, None, None),
            Entry::Separator => ("-".to_string(), false, false, None, None),
        };
        Row {
            label,
            enabled,
            checked,
            hint,
            swatch,
        }
    }
}

#[cfg(test)]
impl App {
    /// The lines of the menu reached by `path`: the title of a menu, then the
    /// labels of the entries that open submenus (`["File", "Open Recent"]`).
    pub(crate) fn menu_rows(&mut self, now: f64, path: &[&str]) -> Vec<Row> {
        let (title, rest) = path.split_first().expect("a menu title");
        // The look the window would have: PC mode counts as dark here (nothing asks the computer).
        let palette = Palette::of(self.theme != ThemeChoice::Light);
        let menu = self
            .menus(now, palette)
            .into_iter()
            .find(|menu| menu.title == *title)
            .unwrap_or_else(|| panic!("no menu {title:?}"));
        let mut list = menu.entries;
        for label in rest {
            let entry = list
                .into_iter()
                .find(|entry| entry.label() == Some(*label))
                .unwrap_or_else(|| panic!("no entry {label:?}"));
            let Entry::Submenu { entries, .. } = entry else {
                panic!("{label:?} opens no submenu");
            };
            list = entries;
        }
        list.iter().map(Row::of).collect()
    }
}
