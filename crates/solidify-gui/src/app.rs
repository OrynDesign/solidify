// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The converter window.
//!
//! One calm flow: drop a model, see it large in the 3D view, read what the
//! check found in the inspector, press *Convert*. Until there is a model the
//! stage shows a single drop area (`hero.rs`); afterwards it shows the 3D preview
//! (`viewer.rs`) with a slim floating inspector (`inspector.rs`) and a toolbar
//! (`overlay.rs`) over it. The top bar (`topbar.rs`) has the name and the menus
//! (File, Settings with the language, Help). Dropping a file anywhere in the window selects the model,
//! and so does clicking the drop area or the file card. *Convert* opens the native
//! save dialog, where the user chooses the folder and the name of the STEP file.
//!
//! This file holds the state, the worker threads and the frame. The look (colours,
//! sizes) is in `theme.rs` and the building blocks in `widgets.rs` and `icons.rs`.
//!
//! Every text comes from [`crate::i18n`] and is looked up each time the window
//! is drawn, from state that holds data (a [`Notice`], a [`Failure`], the
//! blockers) rather than sentences: changing the language changes every text at
//! once, including those already on screen.
//!
//! Reading and converting run on worker threads so the window never freezes on
//! big models.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, IconData, Margin, Sense, pos2};
use solidify_core::{
    Blocker, Error, ExportOptions, ExportReport, InputFormat, LengthUnit, LoadedModel,
    OutputFormat, export_blockers, export_with, repair,
};

use crate::about_card::AboutCard;
use crate::colour_card::ColourCard;
use crate::desktop_theme::Follower;
use crate::dialogs::{self, Job, Kind, Outcome, Pending};
use crate::drop::{DropKind, classify, dialog_extensions, dialog_filter_list, unit_after_reading};
use crate::feedback::Feedback;
use crate::fonts::{self, Cjk};
use crate::i18n::{Lang, Msg};
use crate::inspect::Inspection;
use crate::model_colour::{self, PlainColours, Rgb};
use crate::queue::Queue;
use crate::reset_card::ResetCard;
use crate::settings::{self, Settings, Surfaces, ThemeChoice};
use crate::theme::{self, INSPECTOR_WIDTH, STAGE_MARGIN, TOPBAR_HEIGHT};
use crate::viewer::{View, Viewer};
use crate::widgets::{self, palette};

/// How long a look at which files exist stays valid, in seconds (the menus ask
/// every frame; the disk is asked this often).
const EXISTENCE_SECONDS: f64 = 2.0;
/// How long closing the window waits for a conversion or a queue that is writing, at most
/// (see [`App::stop_work`]).
const EXIT_WAIT: Duration = Duration::from_secs(3);
/// The icon of the window (the small drawing of the logo, 64 x 64 raw RGBA).
const WINDOW_ICON: &[u8] = include_bytes!("../assets/icons/window-64.rgba");
const WINDOW_ICON_SIZE: u32 = 64;
const _: () = assert!(WINDOW_ICON.len() == (WINDOW_ICON_SIZE * WINDOW_ICON_SIZE * 4) as usize);
/// The name the desktops of Linux and the BSDs know the window by: the class of the
/// X11 window and the application id of the Wayland one. It is the name of the
/// desktop entry (`solidify.desktop`, see `assets/linux/`), which is what gives the
/// window its icon in the dock and the task switcher.
#[cfg(xdg)]
const APP_ID: &str = "solidify";

/// The icon given to the window: the small drawing of the logo, except inside a macOS
/// `.app` bundle, where the Dock must keep the sharp icon of the bundle (an empty icon
/// is what eframe takes for "none").
fn window_icon() -> IconData {
    if crate::macos::bundle_supplies_icon() {
        return IconData::default();
    }
    IconData {
        rgba: WINDOW_ICON.to_vec(),
        width: WINDOW_ICON_SIZE,
        height: WINDOW_ICON_SIZE,
    }
}

/// Opens the window; `initial` pre-selects the input file, or opens the queue when
/// there are several (the files that were dropped on the program's icon, or that the
/// file manager opened it with). The look, the language,
/// the surfaces, the last folder for the results and the recent files of the last run come
/// back from the settings file (see `settings.rs`); without one the window is dark and
/// English, merges flat faces, shows the model in the colour of the look and has no recent
/// files.
pub fn run(initial: Vec<PathBuf>) -> eframe::Result {
    let settings_path = settings::path();
    let saved = settings_path
        .as_deref()
        .map(Settings::load_from)
        .unwrap_or_default();
    let viewport = egui::ViewportBuilder::default()
        .with_title("Solidify")
        .with_inner_size([1100.0, 720.0])
        .with_min_inner_size([860.0, 560.0])
        .with_icon(window_icon())
        .with_drag_and_drop(true);
    #[cfg(xdg)]
    let viewport = viewport.with_app_id(APP_ID);
    #[cfg_attr(not(any(xdg, target_os = "macos", windows)), allow(unused_mut))]
    let mut options = eframe::NativeOptions {
        viewport,
        // The 3D preview needs a depth buffer; multisampling smooths its edges.
        depth_buffer: 24,
        multisampling: 4,
        ..Default::default()
    };
    // Linux and the BSDs: X11 or Wayland, and less multisampling after a failure.
    #[cfg(xdg)]
    crate::session::configure(&mut options);
    // macOS: less multisampling after a failure.
    #[cfg(target_os = "macos")]
    crate::session::configure_mac(&mut options);
    // Windows: the same.
    #[cfg(windows)]
    crate::session::configure_windows(&mut options);
    eframe::run_native(
        "Solidify",
        options,
        Box::new(move |cc| {
            let mut app = App::from_settings(saved, settings_path);
            theme::apply(&cc.egui_ctx);
            crate::macos::attach(&cc.egui_ctx);
            if app.follow_desktop && app.theme == ThemeChoice::System {
                // The first frame already has the look of the desktop.
                app.desktop_look.begin(&cc.egui_ctx);
            }
            theme::set_look(&cc.egui_ctx, app.theme);
            cc.egui_ctx
                .set_fonts(fonts::definitions(Cjk::first_for(app.lang)));
            if !initial.is_empty() {
                app.accept_many(&cc.egui_ctx, initial);
            }
            Ok(Box::new(app))
        }),
    )
}

/// Why reading or converting did not work.
pub(crate) enum Failure {
    /// The library could not do it, or refused to.
    Error(Error),
    /// The worker thread ended without an answer.
    WorkerStopped,
}

impl Failure {
    pub(crate) fn text(&self, lang: Lang) -> String {
        match self {
            Failure::Error(error) => lang.error(error),
            Failure::WorkerStopped => lang.t(Msg::ErrWorkerStopped).to_string(),
        }
    }
}

/// Progress of reading the selected model.
#[derive(Default)]
pub(crate) enum LoadState {
    #[default]
    Idle,
    /// The model, and what stands in the way of exporting it (empty if nothing).
    Loading(Receiver<Result<(LoadedModel, Vec<Blocker>), Error>>),
    Loaded(Arc<LoadedModel>),
    Failed(Failure),
}

/// Progress of the conversion.
#[derive(Default)]
pub(crate) enum ConvertState {
    #[default]
    Idle,
    Running(Receiver<Result<ExportReport, Error>>),
    Done(ExportReport),
    Failed(Failure),
}

pub(crate) struct App {
    /// The language of every text of the window.
    pub(crate) lang: Lang,
    /// The look: dark, light, or the same as the computer.
    pub(crate) theme: ThemeChoice,
    /// How triangles become faces when converting.
    pub(crate) surfaces: Surfaces,
    /// The colour the person chose for the model (Settings > Model colour), the same in both
    /// looks. `None` is no choice: the model has the colour of the look, as it always had, and
    /// nothing is remembered (see `model_colour.rs`).
    pub(crate) model_colour: Option<Rgb>,
    /// The files opened last, the most recent first.
    pub(crate) recent: Vec<PathBuf>,
    /// Which of the files the menus mention still exist.
    pub(crate) existence: Existence,
    /// Where the settings are remembered (`None`: nowhere, as in the tests, which
    /// must not touch the settings of the person running them).
    pub(crate) settings_path: Option<PathBuf>,
    pub(crate) input_format: InputFormat,
    pub(crate) output_format: OutputFormat,
    /// What the numbers of the model mean: the unit of the file when it declares one
    /// (3MF), otherwise what the user chose (an STL has no unit).
    pub(crate) unit: LengthUnit,
    /// Whether `unit` was set by the file that is open and not chosen by the user.
    pub(crate) unit_from_file: bool,
    pub(crate) input: Option<PathBuf>,
    /// The several models that were dropped, being converted one after the other
    /// (see `queue.rs`); then there is no single model.
    pub(crate) queue: Option<Queue>,
    /// The folder the person last chose for the results (the Save dialog of one model, the
    /// folder of a queue), remembered between runs: where the next dialog about results starts,
    /// before the folder of the model (see [`App::results_dialog_start`]). It never decides
    /// where results go when nothing is chosen.
    pub(crate) last_save_dir: Option<PathBuf>,
    /// How long closing the window waits for what is being written (a field so that the
    /// tests do not wait three seconds).
    pub(crate) exit_wait: Duration,
    /// What removes the temporary files of the writes that did not end, when the window is
    /// closed: the library's own, which works on every write of the process. The tests have a
    /// stand-in, because their conversions run side by side and the real one would cut them.
    pub(crate) remove_unfinished: Box<dyn Fn() -> usize>,
    pub(crate) load: LoadState,
    /// Why the loaded model cannot be exported yet; empty when it can.
    pub(crate) blockers: Vec<Blocker>,
    pub(crate) convert: ConvertState,
    /// Why the last dropped item was ignored, and when (egui's clock, in seconds).
    pub(crate) notice: Option<Notice>,
    pub(crate) notice_since: f64,
    /// The native dialog that is open, if any (see `dialogs.rs`).
    pub(crate) dialog: Option<Pending>,
    /// Whether "PC mode" asks the desktop for its look (Linux and the BSDs, where
    /// winit cannot tell it); see `desktop_theme.rs`.
    pub(crate) follow_desktop: bool,
    pub(crate) desktop_look: Follower,
    /// 3D preview of the loaded model.
    pub(crate) viewer: Viewer,
    /// The colour maps of the preview and the analysis they come from (`inspect.rs`).
    pub(crate) inspection: Inspection,
    /// The window of the Help menu: report a problem, send feedback (`feedback/`).
    pub(crate) feedback: Feedback,
    /// The card that picks the colour of the model (`colour_card.rs`).
    pub(crate) colour_card: ColourCard,
    /// The card that asks before the settings are reset (`reset_card.rs`).
    pub(crate) reset_card: ResetCard,
    /// The card of Help > About Solidify... (`about_card.rs`).
    pub(crate) about_card: AboutCard,
    /// Where things were drawn in the last frame, for the tests of the layout.
    #[cfg(test)]
    pub(crate) probes: Vec<(&'static str, egui::Rect)>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            lang: Lang::default(),
            theme: ThemeChoice::default(),
            surfaces: Surfaces::default(),
            model_colour: None,
            recent: Vec::new(),
            existence: Existence::default(),
            settings_path: None,
            input_format: InputFormat::ALL[0],
            output_format: OutputFormat::ALL[0],
            unit: LengthUnit::default(),
            unit_from_file: false,
            input: None,
            queue: None,
            last_save_dir: None,
            exit_wait: EXIT_WAIT,
            remove_unfinished: Box::new(solidify_core::remove_unfinished_temporary_files),
            load: LoadState::Idle,
            blockers: Vec::new(),
            convert: ConvertState::Idle,
            notice: None,
            notice_since: 0.0,
            dialog: None,
            follow_desktop: false,
            desktop_look: Follower::default(),
            viewer: Viewer::default(),
            inspection: Inspection::default(),
            feedback: Feedback::default(),
            colour_card: ColourCard::default(),
            reset_card: ResetCard::default(),
            about_card: AboutCard::default(),
            #[cfg(test)]
            probes: Vec::new(),
        }
    }
}

impl App {
    /// The window as the settings of the last run left it (the defaults for what they do not
    /// say), and where to remember the next choices.
    pub(crate) fn from_settings(saved: Settings, settings_path: Option<PathBuf>) -> Self {
        App {
            lang: saved.language,
            theme: saved.theme,
            surfaces: saved.surfaces,
            model_colour: saved.model_colour,
            last_save_dir: saved.last_save_dir,
            recent: saved.recent,
            settings_path,
            follow_desktop: cfg!(xdg),
            ..App::default()
        }
    }

    /// Records where `name` was drawn (only the tests look at it).
    #[cfg(test)]
    pub(crate) fn probe(&mut self, name: &'static str, rect: egui::Rect) {
        self.probes.push((name, rect));
    }

    #[cfg(not(test))]
    #[inline(always)]
    pub(crate) fn probe(&mut self, _name: &'static str, _rect: egui::Rect) {}

    /// Uses the paths that the system opened with the program (Finder, the Dock, `open`:
    /// a Mac only) as dropped files are used: one is the model, several are a queue, an
    /// unsupported file gets its note.
    pub(crate) fn accept_opened(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.accept_many(ctx, paths);
        }
    }

    /// Uses a dropped or picked path as the model to convert.
    pub(crate) fn accept(&mut self, ctx: &egui::Context, path: PathBuf) {
        match classify(&path) {
            DropKind::Input(format) => {
                self.notice = None;
                self.queue = None;
                self.input_format = format;
                self.convert = ConvertState::Idle;
                self.input = Some(path.clone());
                self.viewer.set_model(None);
                self.blockers.clear();
                self.load = LoadState::Loading(spawn(ctx, move || read_model(&path)));
            }
            DropKind::Folder => self.refuse(ctx, Notice::Folder(file_name(&path))),
            DropKind::Unsupported => self.refuse(ctx, Notice::Unsupported(file_name(&path))),
        }
    }

    pub(crate) fn refuse(&mut self, ctx: &egui::Context, notice: Notice) {
        self.notice = Some(notice);
        self.notice_since = ctx.input(|i| i.time);
    }

    /// The file dialog that chooses a model. It opens on the files of the input format
    /// the selector shows; the other supported formats are the filters after it.
    pub(crate) fn pick_file(&mut self, ctx: &egui::Context) {
        // Not while something is being written: its answer would be ignored (Import is greyed).
        if self.dialog.is_some() || self.is_writing() {
            return;
        }
        let mut dialog = rfd::FileDialog::new().set_title(self.lang.t(Msg::ChooseModelTitle));
        for (name, extensions) in dialog_filter_list(self.input_format) {
            dialog = dialog.add_filter(name, &extensions);
        }
        self.begin_dialog(ctx, Kind::Open, Job::Open(dialog));
    }

    /// Shows a dialog (see `dialogs.rs`: on Linux the window goes on while it is
    /// open) and acts on its answer when it comes, which on the other systems is
    /// before this returns.
    pub(crate) fn begin_dialog(&mut self, ctx: &egui::Context, kind: Kind, job: Job) {
        self.dialog = Some(dialogs::start(ctx, kind, job));
        // The next frame draws the veil, also when nothing else asks for one.
        ctx.request_repaint();
        self.poll_dialog(ctx);
    }

    /// Acts on the answer of the open dialog, if it has come.
    pub(crate) fn poll_dialog(&mut self, ctx: &egui::Context) {
        let Some(outcome) = self.dialog.as_ref().and_then(Pending::poll) else {
            return;
        };
        if let Some(pending) = self.dialog.take() {
            self.dialog_done(ctx, pending.kind, outcome);
        }
    }

    /// What each dialog is for, once it is closed.
    pub(crate) fn dialog_done(&mut self, ctx: &egui::Context, kind: Kind, outcome: Outcome) {
        match (kind, outcome) {
            (Kind::Open, Outcome::Paths(Some(paths))) => self.accept_many(ctx, paths),
            (Kind::Destination, Outcome::Path(Some(folder))) => self.set_destination(folder),
            (Kind::Save { .. }, Outcome::Path(Some(chosen))) => {
                // The dialog has already asked about replacing an existing file. If
                // the name had no extension (not every system adds it) one is added,
                // and then the file that results was not confirmed: do not replace
                // it silently.
                let output = self.output_format.ensure_extension(&chosen);
                let confirmed = output == chosen;
                self.remember_save_dir(output.parent());
                self.start_convert(ctx, output, confirmed);
            }
            (
                Kind::Bundle { suggested },
                outcome @ (Outcome::Path(Some(_)) | Outcome::Unavailable),
            ) => {
                self.bundle_dialog_done(ctx, outcome, suggested);
            }
            (Kind::ReportModel, Outcome::Paths(Some(paths))) => self.report_model_chosen(paths),
            // No dialog on this computer: say so. The result goes where the dialog
            // would have suggested (never over a file that is there).
            (Kind::Open, Outcome::Unavailable) => self.refuse(ctx, Notice::NoOpenDialog),
            (Kind::Destination, Outcome::Unavailable) => self.refuse(ctx, Notice::NoFolderDialog),
            (Kind::Save { suggested }, Outcome::Unavailable) => {
                self.refuse(ctx, Notice::NoSaveDialog);
                self.remember_save_dir(suggested.parent());
                self.start_convert(ctx, suggested, false);
            }
            // Cancelled.
            _ => {}
        }
    }

    /// Switches every text of the window to `lang` and remembers it. The CJK fonts
    /// are always loaded; only their order changes, and only between Japanese and
    /// the rest.
    pub(crate) fn set_language(&mut self, ctx: &egui::Context, lang: Lang) {
        self.apply_language(ctx, lang);
        self.save_settings();
    }

    /// [`App::set_language`] without writing the settings.
    fn apply_language(&mut self, ctx: &egui::Context, lang: Lang) {
        if Cjk::first_for(lang) != Cjk::first_for(self.lang) {
            // New fonts apply from the next pass: make sure there is one now.
            ctx.set_fonts(fonts::definitions(Cjk::first_for(lang)));
            ctx.request_repaint();
        }
        self.lang = lang;
    }

    /// Chooses how triangles become faces, and remembers it.
    pub(crate) fn set_surfaces(&mut self, surfaces: Surfaces) {
        self.surfaces = surfaces;
        self.save_settings();
    }

    /// Puts a look in effect (the colours of the window and the title bar) and
    /// remembers it.
    pub(crate) fn set_theme(&mut self, ctx: &egui::Context, choice: ThemeChoice) {
        self.theme = choice;
        theme::set_look(ctx, choice);
        self.desktop_look.ask_now();
        self.save_settings();
    }

    /// Writes what the window remembers (the look, the language, the surfaces, the colour of
    /// the model if one was chosen, the last folder for the results, the recent files) to the
    /// settings file, if there is one (silently: a settings file that cannot be written is not a
    /// reason to bother anyone).
    pub(crate) fn save_settings(&self) {
        if let Some(path) = &self.settings_path {
            Settings {
                theme: self.theme,
                language: self.lang,
                surfaces: self.surfaces,
                model_colour: self.model_colour,
                last_save_dir: self.last_save_dir.clone(),
                recent: self.recent.clone(),
            }
            .save_to(path);
        }
    }

    /// The colours the plain 3D view gives its program in the look of `palette`: the colour of
    /// the look for the model unless the person chose one, and always the orange of the
    /// surfaces seen from behind (see `model_colour::plain_colours`).
    pub(crate) fn plain_colours(&self, palette: &theme::Palette) -> PlainColours {
        model_colour::plain_colours(palette.model, self.model_colour)
    }

    /// Settings > Model colour > Reset to default colour: the model has the colour of the look
    /// again, which is what it had before there was a choice, and the file forgets the choice.
    pub(crate) fn reset_model_colour(&mut self) {
        self.model_colour = None;
        self.save_settings();
    }

    /// Settings > Reset settings...: opens the card that asks (`reset_card.rs`: a card of the
    /// window, not a native box). After a yes it forgets everything that was remembered (the
    /// file is deleted) and puts the defaults in effect at once: dark look, English, flat faces
    /// merged, the model in the colour of the look, no recent files. Not while a dialog or the
    /// window of the Help menu is open: one question at a time.
    pub(crate) fn reset_settings(&mut self) {
        if self.dialog.is_some() || self.feedback.open || self.about_card.open {
            return;
        }
        self.reset_card.ask();
    }

    /// The part of the reset that follows a yes (tested without the card).
    pub(crate) fn apply_defaults(&mut self, ctx: &egui::Context) {
        if let Some(path) = &self.settings_path {
            let _ = std::fs::remove_file(path);
        }
        let defaults = Settings::default();
        self.theme = defaults.theme;
        theme::set_look(ctx, self.theme);
        self.apply_language(ctx, defaults.language);
        self.surfaces = defaults.surfaces;
        self.model_colour = defaults.model_colour;
        self.last_save_dir = defaults.last_save_dir;
        self.recent = defaults.recent;
    }

    /// `dir` is where the results were just sent: the next dialog about results starts there,
    /// also in the next run. `None` (a path with no folder) changes nothing.
    pub(crate) fn remember_save_dir(&mut self, dir: Option<&Path>) {
        if let Some(dir) = dir {
            self.last_save_dir = Some(dir.to_path_buf());
            self.save_settings();
        }
    }

    /// Where a dialog about results starts: the last folder chosen for them, else `fallback`
    /// (the folder of the model). A folder that is gone is skipped, as the fallback is when it
    /// is gone too: the dialog then starts where the system puts it.
    pub(crate) fn results_dialog_start(&self, fallback: Option<PathBuf>) -> Option<PathBuf> {
        let usable = |dir: &PathBuf| dir.is_dir();
        self.last_save_dir
            .clone()
            .filter(usable)
            .or_else(|| fallback.filter(usable))
    }

    /// File > Open Recent > Clear menu.
    pub(crate) fn clear_recent(&mut self) {
        self.recent.clear();
        self.save_settings();
    }

    /// File > Close model: back to the welcome screen. Reading a model can be
    /// cancelled this way (its result is simply dropped); it is not offered while a
    /// conversion is writing a file.
    pub(crate) fn close_model(&mut self) {
        if self.is_writing() {
            return;
        }
        self.queue = None;
        self.viewer.set_model(None);
        self.load = LoadState::Idle;
        self.convert = ConvertState::Idle;
        self.blockers.clear();
        self.input = None;
    }

    /// Whether a conversion or a queue is writing files. What is being written is not given up
    /// for another model (Import, Open Recent and dropped files wait, as Close model and Exit
    /// do): the model would go, the answer of the conversion with it, and the file would be
    /// written all the same with nothing to show for it.
    pub(crate) fn is_writing(&self) -> bool {
        matches!(self.convert, ConvertState::Running(_))
            || self.queue.as_ref().is_some_and(Queue::is_running)
    }

    /// The window is being closed while a conversion or a queue may be writing. A queue is
    /// told to start no new file, and the files under way get [`App::exit_wait`] to finish (a
    /// file is never cut in the middle: it is written under a temporary name and moved into
    /// place at the end). A single conversion cannot be told anything, so it is waited for the
    /// same time. Then the library is asked to remove the temporary files of the writes that
    /// did not end (`remove_unfinished_temporary_files`: it notes them, since their names
    /// cannot be guessed from here): the program ends now, and a half-written file must not stay
    /// beside the model (it is hidden on Linux and macOS, and shows on Windows). A write that
    /// is cut off this way fails when it comes to move its file into place and leaves nothing;
    /// one that ended has left nothing noted.
    pub(crate) fn stop_work(&mut self) {
        let deadline = Instant::now() + self.exit_wait;
        if let Some(queue) = &mut self.queue {
            queue.stop(deadline);
        }
        if let ConvertState::Running(rx) = &self.convert {
            // Its answer, if it comes in time, is of no use: the window is closing.
            let _ = rx.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        }
        (self.remove_unfinished)();
    }

    /// What File > Show in folder reveals: the STEP saved by the last successful
    /// conversion, otherwise the loaded model; `None` if neither is there (anymore).
    /// With a queue: the first result it wrote.
    pub(crate) fn reveal_target(&mut self, now: f64) -> Option<PathBuf> {
        if let Some(queue) = &self.queue {
            // With a queue: the first result that was written (or was there).
            return queue
                .reveal_target()
                .filter(|path| self.existence.exists(now, path));
        }
        let converted = match &self.convert {
            ConvertState::Done(report) => Some(report.output.clone()),
            _ => None,
        };
        let model = match &self.load {
            LoadState::Loaded(model) => Some(model.path.clone()),
            _ => None,
        };
        converted
            .into_iter()
            .chain(model)
            .find(|path| self.existence.exists(now, path))
    }

    /// The Convert button: asks where to save the file and under what name, then
    /// converts. Cancelling the dialog does nothing.
    pub(crate) fn request_convert(&mut self, ctx: &egui::Context) {
        let LoadState::Loaded(model) = &self.load else {
            return;
        };
        if self.dialog.is_some() {
            return;
        }
        let suggested = self.output_format.default_output_path(&model.path, None);
        let start_in = self.results_dialog_start(model.path.parent().map(Path::to_path_buf));

        let mut dialog = rfd::FileDialog::new()
            .set_title(self.lang.t(Msg::SaveDialogTitle))
            .add_filter(
                self.lang.t(Msg::StepFilesFilter),
                &dialog_extensions(self.output_format.extensions()),
            )
            .set_file_name(file_name(&suggested));
        if let Some(dir) = start_in {
            dialog = dialog.set_directory(dir);
        }
        self.begin_dialog(ctx, Kind::Save { suggested }, Job::Save(dialog));
    }

    fn start_convert(&mut self, ctx: &egui::Context, output: PathBuf, overwrite: bool) {
        let LoadState::Loaded(model) = &self.load else {
            return;
        };
        let (model, format) = (Arc::clone(model), self.output_format);
        let options = ExportOptions {
            unit: self.unit,
            overwrite,
            ..ExportOptions::default()
        };
        let faces = self.surfaces.mode();
        // The faces on screen, when there are some for these surfaces, are the faces that
        // are written: the file is made from them and nothing is recognised twice.
        let analysis = self.inspection.analysis_for(&model, faces);
        self.convert = ConvertState::Running(spawn(ctx, move || match analysis {
            Some(analysis) => analysis.export(&output, &options),
            None => export_with(&model, format, &output, &options, faces),
        }));
    }

    /// A model has been read: the unit it declares becomes the unit of the result; when
    /// it declares none, what a previous file had chosen for it is given up (the
    /// user's own choice is kept).
    fn preselect_unit(&mut self, declared: Option<LengthUnit>) {
        (self.unit, self.unit_from_file) =
            unit_after_reading(self.unit, self.unit_from_file, declared);
    }

    /// Collects the results of finished worker threads.
    fn poll(&mut self) {
        if let LoadState::Loading(rx) = &self.load {
            match rx.try_recv() {
                Ok(Ok((model, blockers))) => {
                    self.blockers = blockers;
                    self.preselect_unit(model.declared_unit);
                    settings::remember(&mut self.recent, &settings::absolute(&model.path));
                    self.save_settings();
                    let model = Arc::new(model);
                    self.viewer.set_model(Some(Arc::clone(&model)));
                    self.load = LoadState::Loaded(model);
                }
                Ok(Err(error)) => self.load = LoadState::Failed(Failure::Error(error)),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.load = LoadState::Failed(Failure::WorkerStopped);
                }
            }
        }
        if let ConvertState::Running(rx) = &self.convert {
            match rx.try_recv() {
                Ok(Ok(report)) => self.convert = ConvertState::Done(report),
                Ok(Err(error)) => self.convert = ConvertState::Failed(Failure::Error(error)),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.convert = ConvertState::Failed(Failure::WorkerStopped);
                }
            }
        }
    }

    /// One frame of the window. `gl` is the OpenGL context of the 3D view (`None`
    /// when there is none, which the view then says).
    fn draw(&mut self, ui: &mut egui::Ui, gl: Option<&eframe::glow::Context>) {
        let ctx = ui.ctx().clone();
        self.poll();
        if let Some(gl) = gl {
            self.feedback.read_graphics(gl);
        }
        self.sync_inspection(&ctx);
        self.poll_queue();
        self.poll_dialog(&ctx);
        if self.follow_desktop && self.theme == ThemeChoice::System {
            self.desktop_look.update(&ctx);
        }

        // Dropped files are models (not while a dialog is open: its answer is
        // about the model that was there when it was asked; not while the report
        // window is open either: it is about the model that is there; nor while the
        // card that asks about the reset is open, nor the About card: they have the window's
        // attention).
        let waiting = self.dialog.is_some();
        let modal = waiting || self.feedback.open || self.reset_card.open || self.about_card.open;
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !modal && !dropped.is_empty() {
            self.accept_many(&ctx, dropped);
        }
        // Files the system opened (Finder, the Dock: a Mac only), the same way.
        if !modal {
            self.accept_opened(&ctx, crate::macos::take());
        }
        #[cfg(target_os = "macos")]
        if !self.feedback.open && !self.reset_card.open && !self.about_card.open {
            self.mac_shortcuts(&ctx);
        }
        let dropping = !modal && dragging_a_model(&ctx);
        // Escape belongs to a menu that is open (which closes by itself before the card looks).
        let menu_was_open = egui::Popup::is_any_open(&ctx);

        let p = palette(ui);
        egui::Panel::top("top_bar")
            .exact_size(TOPBAR_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(p.canvas)
                    .inner_margin(Margin::symmetric(18, 0)),
            )
            .show(ui, |ui| self.top_bar(ui));

        let free = egui::CentralPanel::no_frame()
            .show(ui, |ui| {
                let stage = ui.max_rect();
                self.stage(ui, stage, gl, dropping)
            })
            .inner;
        self.notice_toast(&ctx, free);
        // The card that picks the colour of the model floats over the stage and the inspector,
        // under the window of the Help menu.
        self.colour_card(&ctx, menu_was_open);
        // The window of the Help menu, over everything but the veil of a dialog.
        self.feedback_card(&ctx);
        // The question of Reset settings..., over the rest as well (it is never open together
        // with the window of the Help menu: the menus are out of reach while either is).
        self.reset_card(&ctx);
        // The About card, the same: a modal card over the rest, and only one at a time.
        self.about_card(&ctx);
        if waiting {
            dialog_veil(&ctx);
        }
    }

    /// The area under the top bar: the drop area, or the model with its panels.
    /// Returns the part of it that no panel covers.
    fn stage(
        &mut self,
        ui: &mut egui::Ui,
        stage: egui::Rect,
        gl: Option<&eframe::glow::Context>,
        dropping: bool,
    ) -> egui::Rect {
        let p = palette(ui);
        widgets::vertical_gradient(ui.painter(), stage, p.stage_top, p.stage_bottom);
        if self.queue.is_some() {
            self.queue_view(ui, stage, dropping);
            return stage;
        }
        if !matches!(self.load, LoadState::Loaded(_)) {
            self.hero(ui, stage, dropping);
            return stage;
        }

        // The inspector floats at the right; the model is framed in what is left.
        let width = INSPECTOR_WIDTH.min(stage.width() * 0.5);
        let inspector = egui::Rect::from_min_max(
            pos2(
                stage.right() - STAGE_MARGIN - width,
                stage.top() + STAGE_MARGIN,
            ),
            pos2(stage.right() - STAGE_MARGIN, stage.bottom() - STAGE_MARGIN),
        );
        let free = egui::Rect::from_min_max(
            stage.min,
            pos2(inspector.left() - STAGE_MARGIN, stage.max.y),
        );
        let response = ui.interact(stage, ui.id().with("stage"), Sense::click_and_drag());
        let view = View {
            rect: stage,
            free,
            response: &response,
            palette: p,
            colours: self.plain_colours(p),
            map: self.inspection.map_draw(),
        };
        self.viewer.show(ui, &view, gl, self.lang);
        self.inspector(ui, inspector);
        self.controls_hint(ui, free);
        self.drop_overlay(ui, stage, free, dropping);
        let ctx = ui.ctx().clone();
        self.toolbar(&ctx, free.center().x - stage.center().x);
        self.view_panel(&ctx, free);
        self.probe("stage", stage);
        self.probe("inspector", inspector);
        free
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.draw(ui, frame.gl().map(|gl| gl.as_ref()));
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        theme::clear_color(visuals)
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        // A colour changed in the last moment is remembered (the mouse was still down).
        if self.colour_card.unsaved {
            self.save_settings();
        }
        self.stop_work();
        if let Some(gl) = gl {
            self.viewer.destroy(gl);
        }
    }
}

/// Whether a model, or a folder that may hold some, is being dragged over the window
/// (also when the system hides the path, in which case it is assumed to be one).
fn dragging_a_model(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        i.raw.hovered_files.iter().any(|file| match &file.path {
            Some(path) => matches!(classify(path), DropKind::Input(_) | DropKind::Folder),
            None => true,
        })
    })
}

/// A light veil over the whole window while a dialog is open: it shows that the
/// window waits and keeps the pointer from reaching what is under it.
fn dialog_veil(ctx: &egui::Context) {
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::new("dialog_veil"))
        .movable(false)
        .order(egui::Order::Tooltip)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter()
                .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(64));
        });
}

/// Why a dropped item was ignored, or why a dialog could not be shown.
pub(crate) enum Notice {
    /// A folder was given where a single model is needed (dropped folders go through
    /// `accept_many`, which takes their models).
    Folder(String),
    /// A folder with no model in it was dropped.
    NoModels(String),
    /// A file that is not a supported model was dropped.
    Unsupported(String),
    /// There is no dialog to choose a model (Linux: no portal and no `zenity`).
    NoOpenDialog,
    /// There is no dialog to choose where to save; the result went next to the model.
    NoSaveDialog,
    /// There is no dialog to choose a folder; the results go next to the models.
    NoFolderDialog,
}

impl Notice {
    pub(crate) fn text(&self, lang: Lang) -> String {
        match self {
            Notice::Folder(name) => lang.tf(Msg::NoticeFolder, &[name]),
            Notice::Unsupported(name) => {
                let supported: Vec<_> = InputFormat::ALL.iter().map(|f| f.name()).collect();
                lang.tf(Msg::NoticeUnsupported, &[name, &supported.join(", ")])
            }
            Notice::NoOpenDialog => lang.t(Msg::NoticeNoOpenDialog).to_string(),
            Notice::NoSaveDialog => lang.t(Msg::NoticeNoSaveDialog).to_string(),
            Notice::NoModels(name) => lang.tf(Msg::NoticeNoModels, &[name]),
            Notice::NoFolderDialog => lang.t(Msg::NoticeNoFolderDialog).to_string(),
        }
    }
}

/// Runs `job` on a new thread and wakes the UI when it finishes.
pub(crate) fn spawn<T: Send + 'static>(
    ctx: &egui::Context,
    job: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    thread::spawn(move || {
        let _ = tx.send(job());
        ctx.request_repaint();
    });
    rx
}

/// What the window's reading thread does with a model file: reads it (whatever the
/// format), repairs it when it is not a closed solid and can be mended (what was done
/// is among its warnings, and the unit the file declares goes with it), and says what
/// still stands in the way of exporting it.
pub(crate) fn read_model(path: &Path) -> Result<(LoadedModel, Vec<Blocker>), Error> {
    solidify_core::load(path).map(|model| {
        let model = repair(&model).map_or(model, |done| done.model);
        let blockers = export_blockers(&model);
        (model, blockers)
    })
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Which files exist, as the menus need to know (every frame): the disk is asked
/// at most every [`EXISTENCE_SECONDS`].
#[derive(Default)]
pub(crate) struct Existence {
    checked_at: f64,
    known: HashMap<PathBuf, bool>,
}

impl Existence {
    pub(crate) fn exists(&mut self, now: f64, path: &Path) -> bool {
        if !(0.0..=EXISTENCE_SECONDS).contains(&(now - self.checked_at)) {
            self.known.clear();
            self.checked_at = now;
        }
        *self
            .known
            .entry(path.to_path_buf())
            .or_insert_with(|| path.exists())
    }
}

/// Shortens `text` to at most `max` characters, keeping its start and end.
pub(crate) fn shorten(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let keep = max.saturating_sub(3);
    let head: String = chars[..keep / 2 + keep % 2].iter().collect();
    let tail: String = chars[chars.len() - keep / 2..].iter().collect();
    format!("{head}...{tail}")
}

#[cfg(test)]
pub(crate) mod tests {
    //! The window is drawn without a display: egui lays out and paints into
    //! shapes in memory, which is enough to catch panics (an unregistered font
    //! family, a bad layout) and to check where things end up, in every language,
    //! theme and window size. The 3D view needs OpenGL and is not part of this.

    use super::*;
    use crate::inspect::samples::{pin_triangles, sphere_triangles};
    use crate::theme::Palette;
    use eframe::egui::{Key, Modifiers, OutputCommand, Pos2, RawInput, Rect, Theme, Vec2};
    use solidify_core::Warning;

    /// One frame of `app` in a window of `size` points.
    pub(crate) fn frame(
        ctx: &egui::Context,
        app: &mut App,
        size: Vec2,
        time: f64,
    ) -> egui::FullOutput {
        frame_with(ctx, app, size, time, |_| {})
    }

    /// The first frames of `app`: the first installs the fonts, the next ones let it settle.
    pub(crate) fn settle(ctx: &egui::Context, app: &mut App, size: Vec2) {
        for t in [0.0, 0.1, 0.2] {
            frame(ctx, app, size, t);
        }
    }

    /// Like [`frame`], with a chance to add input (the mouse, a file being dragged).
    pub(crate) fn frame_with(
        ctx: &egui::Context,
        app: &mut App,
        size: Vec2,
        time: f64,
        more_input: impl FnOnce(&mut RawInput),
    ) -> egui::FullOutput {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(time),
            ..Default::default()
        };
        more_input(&mut input);
        let mut frame = eframe::Frame::_new_kittest();
        app.probes.clear();
        ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame))
    }

    /// Input that moves the pointer to `pos` and clicks there: pressed at frame 3,
    /// released at frame 4 (the frames are numbered from 0 by the caller).
    fn click_at(pos: Pos2) -> impl Fn(usize, &mut RawInput) {
        click_at_frame(pos, 3)
    }

    /// Like [`click_at`], pressed at frame `press` and released at the next one.
    fn click_at_frame(pos: Pos2, press: usize) -> impl Fn(usize, &mut RawInput) {
        move |i, input| {
            input.events.push(egui::Event::PointerMoved(pos));
            if i == press {
                input.events.push(pointer_button(pos, true));
            }
            if i == press + 1 {
                input.events.push(pointer_button(pos, false));
            }
        }
    }

    /// The primary button of the mouse going down or up at `pos`.
    pub(crate) fn pointer_button(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// `key` going down, with `modifiers` held.
    pub(crate) fn key_event(key: Key, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// Where `name` was drawn in the last frame of `app` (the probe of it).
    pub(crate) fn probe(app: &App, name: &str) -> Rect {
        app.probes
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("{name} was not drawn"))
            .1
    }

    /// Where `name` is drawn once `app` has settled (the middle of its probe).
    pub(crate) fn where_is(theme: Theme, app: &mut App, size: Vec2, name: &str) -> Pos2 {
        let ctx = context(theme, Cjk::first_for(app.lang));
        settle(&ctx, app, size);
        probe(app, name).center()
    }

    /// The frames of a click at `pos` in `ctx`, from time `t0` on, as each of them came out.
    pub(crate) fn click_frames(
        ctx: &egui::Context,
        app: &mut App,
        size: Vec2,
        pos: Pos2,
        t0: f64,
    ) -> Vec<egui::FullOutput> {
        let click = click_at(pos);
        (0..7)
            .map(|i| frame_with(ctx, app, size, t0 + i as f64 * 0.1, |input| click(i, input)))
            .collect()
    }

    /// The frames of a click at `pos` in `ctx`, from time `t0` on; the last frame
    /// shows the result.
    pub(crate) fn click_in(
        ctx: &egui::Context,
        app: &mut App,
        size: Vec2,
        pos: Pos2,
        t0: f64,
    ) -> egui::FullOutput {
        click_frames(ctx, app, size, pos, t0).pop().unwrap()
    }

    /// A click on `name`, in a context of its own.
    pub(crate) fn click_on(
        theme: Theme,
        app: &mut App,
        size: Vec2,
        name: &str,
    ) -> (egui::Context, egui::FullOutput) {
        let pos = where_is(theme, app, size, name);
        let ctx = context(theme, Cjk::first_for(app.lang));
        let out = click_in(&ctx, app, size, pos, 0.0);
        (ctx, out)
    }

    pub(crate) fn context(theme: Theme, cjk: Cjk) -> egui::Context {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        ctx.set_theme(theme);
        ctx.set_fonts(fonts::definitions(cjk));
        ctx
    }

    /// A closed model (a tetrahedron) read from a file, as the window would.
    fn tetrahedron() -> (LoadedModel, Vec<Blocker>) {
        let stl = "solid t\n\
            facet normal 0 0 -1\nouter loop\nvertex 0 0 0\nvertex 0 1 0\nvertex 1 0 0\nendloop\nendfacet\n\
            facet normal 0 -1 0\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 0 1\nendloop\nendfacet\n\
            facet normal -1 0 0\nouter loop\nvertex 0 0 0\nvertex 0 0 1\nvertex 0 1 0\nendloop\nendfacet\n\
            facet normal 1 1 1\nouter loop\nvertex 1 0 0\nvertex 0 1 0\nvertex 0 0 1\nendloop\nendfacet\n\
            endsolid t\n";
        // One file per call: the tests run in parallel.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("solidify_gui_test_{}_{n}.stl", std::process::id()));
        std::fs::write(&path, stl).unwrap();
        let model = solidify_core::load(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let blockers = export_blockers(&model);
        (model, blockers)
    }

    pub(crate) fn with_model(lang: Lang) -> App {
        let (model, blockers) = tetrahedron();
        let mut app = App {
            lang,
            blockers,
            ..App::default()
        };
        let model = Arc::new(model);
        app.viewer.set_model(Some(Arc::clone(&model)));
        app.load = LoadState::Loaded(model);
        app
    }

    #[test]
    fn every_language_draws_in_both_themes_and_sizes() {
        for theme in [Theme::Light, Theme::Dark] {
            for &lang in Lang::ALL {
                let ctx = context(theme, Cjk::first_for(lang));
                for (i, size) in [Vec2::new(1100.0, 720.0), Vec2::new(860.0, 560.0)]
                    .into_iter()
                    .enumerate()
                {
                    // Both the welcome and a loaded model, with a note about a
                    // refused drop on top.
                    let mut welcome = App {
                        lang,
                        ..App::default()
                    };
                    let mut loaded = with_model(lang);
                    loaded.notice = Some(Notice::Folder("models".into()));
                    for app in [&mut welcome, &mut loaded] {
                        // The first pass installs the fonts, the next ones draw.
                        for pass in 0..2 {
                            let t = (i * 2 + pass) as f64 * 0.016;
                            let out = frame(&ctx, app, size, t);
                            assert!(!out.shapes.is_empty(), "{lang:?} {theme:?} {size:?}");
                        }
                    }
                }
            }
        }
    }

    /// Calls `visit` with every shape a frame painted (the groups opened) and the rectangle
    /// it is clipped to.
    pub(crate) fn visit_shapes(out: &egui::FullOutput, mut visit: impl FnMut(&egui::Shape, Rect)) {
        fn walk(shape: &egui::Shape, clip: Rect, visit: &mut impl FnMut(&egui::Shape, Rect)) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, clip, visit)),
                _ => visit(shape, clip),
            }
        }
        for clipped in &out.shapes {
            walk(&clipped.shape, clipped.clip_rect, &mut visit);
        }
    }

    /// Every piece of text that was painted: its rectangle, the rectangle it is
    /// clipped to, and the text itself.
    pub(crate) fn texts(out: &egui::FullOutput) -> Vec<(Rect, Rect, String)> {
        painted_texts(out)
            .into_iter()
            .map(|(rect, clip, _, text)| (rect, clip, text))
            .collect()
    }

    /// Every piece of text that was painted, with the colour it is painted in: its rectangle, the
    /// rectangle it is clipped to, that colour and the text. A galley keeps the colour it was laid
    /// out in (the painter's own colour only fills in where there is none), unless the painter
    /// overrides it; this is the colour that ends up on the screen.
    pub(crate) fn painted_texts(
        out: &egui::FullOutput,
    ) -> Vec<(Rect, Rect, egui::Color32, String)> {
        let mut found = Vec::new();
        visit_shapes(out, |shape, clip| {
            if let egui::Shape::Text(text) = shape {
                let laid_out = text
                    .galley
                    .job
                    .sections
                    .first()
                    .map_or(egui::Color32::PLACEHOLDER, |s| s.format.color);
                let colour =
                    text.override_text_color
                        .unwrap_or(if laid_out == egui::Color32::PLACEHOLDER {
                            text.fallback_color
                        } else {
                            laid_out
                        });
                found.push((
                    text.galley.rect.translate(text.pos.to_vec2()),
                    clip,
                    colour,
                    text.galley.job.text.clone(),
                ));
            }
        });
        found
    }

    /// The texts of a frame that were cut short with an ellipsis: there was no room for them.
    pub(crate) fn elided(out: &egui::FullOutput) -> Vec<String> {
        let mut found = Vec::new();
        visit_shapes(out, |shape, _| match shape {
            egui::Shape::Text(text) if text.galley.elided => {
                found.push(text.galley.job.text.clone());
            }
            _ => {}
        });
        found
    }

    /// The rings of the keyboard focus that a frame painted: the strokes of two points in the
    /// accent, outside the control, that `widgets::focus_ring` draws around it.
    pub(crate) fn rings(out: &egui::FullOutput, p: &Palette) -> Vec<Rect> {
        let mut found = Vec::new();
        visit_shapes(out, |shape, _| match shape {
            egui::Shape::Rect(rect)
                if rect.stroke.width == 2.0
                    && rect.stroke.color == p.accent
                    && rect.stroke_kind == egui::StrokeKind::Outside =>
            {
                found.push(rect.rect);
            }
            _ => {}
        });
        found
    }

    /// Problems in the text of one frame: text that spills out sideways from where
    /// it is clipped, and texts that overlap each other.
    pub(crate) fn text_problems(out: &egui::FullOutput) -> Vec<String> {
        problems_of(&texts(out))
    }

    /// Like [`text_problems`], for the texts `found` (see [`texts`]).
    pub(crate) fn problems_of(found: &[(Rect, Rect, String)]) -> Vec<String> {
        let mut problems = Vec::new();
        for (rect, clip, text) in found {
            if rect.left() < clip.left() - 1.0 || rect.right() > clip.right() + 1.0 {
                problems.push(format!("spills out of {clip:?}: {text:?} at {rect:?}"));
            }
        }
        for (i, (a, clip_a, text_a)) in found.iter().enumerate() {
            for (b, clip_b, text_b) in &found[i + 1..] {
                // Only what is really visible can collide.
                let (a, b) = (a.intersect(*clip_a), b.intersect(*clip_b));
                let both = a.intersect(b);
                if a.is_positive() && b.is_positive() && both.width() > 2.0 && both.height() > 3.0 {
                    problems.push(format!("overlap: {text_a:?} and {text_b:?} at {both:?}"));
                }
            }
        }
        problems
    }

    /// The texts that a card painted: those of `with` that `without` (the same window with the
    /// card closed) does not have.
    pub(crate) fn card_texts(
        with: &egui::FullOutput,
        without: &egui::FullOutput,
    ) -> Vec<(Rect, Rect, String)> {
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

    /// The addresses that a set of commands asked the browser to open.
    pub(crate) fn opened(commands: &[OutputCommand]) -> Vec<&str> {
        commands
            .iter()
            .filter_map(|command| match command {
                OutputCommand::OpenUrl(open) => Some(open.url.as_str()),
                _ => None,
            })
            .collect()
    }

    /// A window and the clock of its frames, so that a test reads like what a person does.
    pub(crate) struct Rig {
        pub(crate) ctx: egui::Context,
        pub(crate) app: App,
        size: Vec2,
        time: f64,
    }

    impl Rig {
        pub(crate) fn new(app: App, theme: Theme, size: Vec2) -> Rig {
            let ctx = context(theme, Cjk::first_for(app.lang));
            Rig {
                ctx,
                app,
                size,
                time: 0.0,
            }
        }

        pub(crate) fn frame_with(
            &mut self,
            more_input: impl FnOnce(&mut RawInput),
        ) -> egui::FullOutput {
            self.time += 0.1;
            frame_with(&self.ctx, &mut self.app, self.size, self.time, more_input)
        }

        pub(crate) fn frame(&mut self) -> egui::FullOutput {
            self.frame_with(|_| {})
        }

        /// Frames until what was opened has settled.
        pub(crate) fn settle(&mut self) -> egui::FullOutput {
            let mut out = self.frame();
            for _ in 0..3 {
                out = self.frame();
            }
            out
        }

        /// One frame in which `key` is pressed.
        pub(crate) fn press(&mut self, key: Key) -> egui::FullOutput {
            self.frame_with(|input| input.events.push(key_event(key, Modifiers::NONE)))
        }

        /// A click at `pos` (seven frames: the pointer arrives, is pressed and let go), and
        /// what the frames asked of the system (the browser).
        pub(crate) fn click(&mut self, pos: Pos2) -> Vec<OutputCommand> {
            let frames = click_frames(&self.ctx, &mut self.app, self.size, pos, self.time + 0.1);
            self.time += 0.7;
            frames
                .into_iter()
                .flat_map(|out| out.platform_output.commands)
                .collect()
        }

        pub(crate) fn probe(&self, name: &str) -> Rect {
            probe(&self.app, name)
        }

        pub(crate) fn click_on(&mut self, name: &str) -> Vec<OutputCommand> {
            let at = self.probe(name).center();
            self.click(at)
        }
    }

    /// What a conversion of a damaged model with a long path ends with: every kind of
    /// face and as many notes as a repair gives.
    fn long_report() -> ExportReport {
        ExportReport {
            output: PathBuf::from(
                r"C:\Users\someone-with-a-long-name\Documents\Models\A long-named part exported from a CAD program (v12).step",
            ),
            vertices: 123_456,
            edges: 234_567,
            faces: 12_345,
            planar_faces: 1_234,
            cylindrical_faces: 123,
            conical_faces: 12,
            toroidal_faces: 3,
            spherical_faces: 4,
            extruded_faces: 5,
            nurbs_faces: 0,
            solids: 4,
            voids: 12,
            bytes: 123_456_789,
            max_deviation: 0.000_123_4,
            mean_deviation: 0.000_012_3,
            warnings: vec![
                Warning::TurnedInsideOut,
                Warning::WeldedVertices(12_345),
                Warning::RemovedDegenerateTriangles(12_345),
                Warning::RemovedDuplicateTriangles(12_345),
                Warning::FlippedTriangles(12_345),
                Warning::FilledHoles {
                    holes: 12,
                    triangles: 345,
                },
            ],
        }
    }

    #[test]
    fn the_result_card_of_a_repaired_model_fits_in_every_language_and_size() {
        // The card has a note for each thing the repair did, and the foot of the
        // inspector is laid out before the body: a card taller than the panel can spare
        // must scroll, not run over the file card at the top.
        let mut failures = Vec::new();
        for theme in [Theme::Light, Theme::Dark] {
            for &lang in Lang::ALL {
                let ctx = context(theme, Cjk::first_for(lang));
                for size in [Vec2::new(860.0, 560.0), Vec2::new(1100.0, 720.0)] {
                    let mut app = with_model(lang);
                    app.convert = ConvertState::Done(long_report());
                    frame(&ctx, &mut app, size, 0.0);
                    let out = frame(&ctx, &mut app, size, 0.5);
                    for problem in text_problems(&out) {
                        failures.push(format!("{lang:?} {theme:?} {size:?}: {problem}"));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn the_result_card_counts_solids_and_cavities_only_when_there_are_cavities() {
        let ctx = context(Theme::Light, Cjk::first_for(Lang::English));
        let size = Vec2::new(1100.0, 720.0);
        let mut hollow = with_model(Lang::English);
        hollow.convert = ConvertState::Done(long_report());
        frame(&ctx, &mut hollow, size, 0.0);
        let said = |app: &mut App, t: f64| {
            texts(&frame(&ctx, app, size, t))
                .into_iter()
                .any(|text| text.2.contains("Solids: 4. Voids: 12."))
        };
        assert!(said(&mut hollow, 0.5), "the card says what is hollow");
        // One solid and no cavity: nothing is said (the card is what it was).
        let mut plain = with_model(Lang::English);
        plain.convert = ConvertState::Done(ExportReport {
            solids: 1,
            voids: 0,
            ..long_report()
        });
        frame(&ctx, &mut plain, size, 1.0);
        assert!(!said(&mut plain, 1.5));
    }

    #[test]
    fn no_text_spills_out_or_overlaps_in_any_language() {
        // A model that cannot be exported, so the list of reasons is on screen too.
        let open_model = || {
            let mut app = with_model(Lang::English);
            app.blockers = vec![
                Blocker::BoundaryEdges(1234),
                Blocker::InwardShells {
                    inward: 3,
                    total: 8,
                },
                Blocker::Topology("a long detail of what failed inside".into()),
            ];
            app
        };
        let mut failures = Vec::new();
        for &lang in Lang::ALL {
            let ctx = context(Theme::Light, Cjk::first_for(lang));
            for size in [Vec2::new(860.0, 560.0), Vec2::new(1100.0, 720.0)] {
                let mut welcome = App::default();
                let mut loading_failed = App {
                    load: LoadState::Failed(Failure::Error(Error::invalid(
                        InputFormat::Stl,
                        "unexpected end of file at line 12",
                    ))),
                    ..App::default()
                };
                let mut loaded = with_model(lang);
                let mut blocked = open_model();
                for app in [&mut welcome, &mut loading_failed, &mut loaded, &mut blocked] {
                    app.lang = lang;
                }
                loaded.notice = Some(Notice::Unsupported("part.step".into()));
                loaded.convert = ConvertState::Failed(Failure::WorkerStopped);
                for (name, app) in [
                    ("welcome", &mut welcome),
                    ("failed", &mut loading_failed),
                    ("loaded", &mut loaded),
                    ("blocked", &mut blocked),
                ] {
                    frame(&ctx, app, size, 0.0);
                    let out = frame(&ctx, app, size, 0.5);
                    for problem in text_problems(&out) {
                        failures.push(format!("{lang:?} {name} {size:?}: {problem}"));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{}",
            failures.join(
                "
"
            )
        );
    }

    /// Draws a set of screens into pictures (PPM files) in the folder named by
    /// `SOLIDIFY_PREVIEW_DIR`, to look at the layout without opening the window.
    /// It needs no display; the 3D view is a disc standing for the model.
    #[test]
    #[ignore = "writes pictures; run with SOLIDIFY_PREVIEW_DIR set"]
    fn render_previews() {
        use crate::preview::{ModelMarker, Textures, render};
        use std::path::PathBuf;

        let Some(dir) = std::env::var_os("SOLIDIFY_PREVIEW_DIR").map(PathBuf::from) else {
            return;
        };
        std::fs::create_dir_all(&dir).unwrap();

        // Settles the animations (about a second of frames), then saves the last.
        let shoot = |name: &str,
                     theme: Theme,
                     app: &mut App,
                     size: Vec2,
                     more: &dyn Fn(usize, &mut RawInput)| {
            let ctx = context(theme, Cjk::first_for(app.lang));
            let mut textures = Textures::default();
            let mut last = None;
            for i in 0..14 {
                let t = i as f64 * 0.1;
                let out = frame_with(&ctx, app, size, t, |input| more(i, input));
                textures.update(&out.textures_delta);
                if i == 13 {
                    last = Some(out);
                }
            }
            let out = last.unwrap();
            let primitives = ctx.tessellate(out.shapes, 1.0);
            let palette = Palette::of(theme == Theme::Dark);
            let marker = app
                .probes
                .iter()
                .find(|(n, _)| *n == "stage")
                .zip(app.probes.iter().find(|(n, _)| *n == "inspector"))
                .map(|((_, stage), (_, inspector))| {
                    let free_right = inspector.left() - STAGE_MARGIN;
                    ModelMarker {
                        center: pos2((stage.left() + free_right) / 2.0, stage.center().y),
                        radius: 120.0,
                        color: palette.model,
                    }
                });
            let canvas = render(
                &primitives,
                &textures,
                size,
                1.0,
                palette.canvas,
                marker.as_ref(),
            );
            canvas.save_ppm(&dir.join(format!("{name}.ppm"))).unwrap();
        };

        let big = Vec2::new(1100.0, 720.0);
        let small = Vec2::new(860.0, 560.0);
        let none = |_: usize, _: &mut RawInput| {};
        let dragging = |_: usize, input: &mut RawInput| {
            input.hovered_files.push(egui::HoveredFile {
                path: Some(PathBuf::from("part.stl")),
                ..Default::default()
            });
        };
        let pointer_on_card = |_: usize, input: &mut RawInput| {
            input
                .events
                .push(egui::Event::PointerMoved(pos2(550.0, 400.0)));
        };

        for (theme, tag) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
            shoot(
                &format!("welcome-{tag}"),
                theme,
                &mut App::default(),
                big,
                &none,
            );
            shoot(
                &format!("welcome-hover-{tag}"),
                theme,
                &mut App::default(),
                big,
                &pointer_on_card,
            );
            shoot(
                &format!("welcome-drag-{tag}"),
                theme,
                &mut App::default(),
                big,
                &dragging,
            );
            shoot(
                &format!("loaded-{tag}"),
                theme,
                &mut with_model(Lang::English),
                big,
                &none,
            );
        }

        let mut app = with_model(Lang::English);
        app.blockers = vec![
            Blocker::BoundaryEdges(1234),
            Blocker::InwardShells {
                inward: 3,
                total: 8,
            },
        ];
        shoot("loaded-blocked-light", Theme::Light, &mut app, big, &none);

        let mut app = with_model(Lang::English);
        app.notice = Some(Notice::Unsupported("part.step".into()));
        app.notice_since = 0.0;
        shoot("loaded-notice-light", Theme::Light, &mut app, big, &none);

        let mut app = with_model(Lang::English);
        shoot("loaded-drag-light", Theme::Light, &mut app, big, &dragging);

        let mut app = with_model(Lang::English);
        let out_path = dir.join("converted.step");
        if let LoadState::Loaded(model) = &app.load {
            let options = ExportOptions {
                unit: LengthUnit::default(),
                overwrite: true,
                ..ExportOptions::default()
            };
            let report =
                solidify_core::export(model, OutputFormat::Step, &out_path, &options).unwrap();
            app.convert = ConvertState::Done(report);
        }
        shoot("loaded-done-light", Theme::Light, &mut app, big, &none);

        let mut app = with_model(Lang::English);
        app.convert = ConvertState::Failed(Failure::Error(Error::OutputExists(
            "C:/models/part.step".into(),
        )));
        shoot("loaded-failed-dark", Theme::Dark, &mut app, big, &none);

        let mut app = App {
            input: Some("C:/models/bracket.stl".into()),
            ..App::default()
        };
        let (_keep_open, rx) = std::sync::mpsc::channel();
        app.load = LoadState::Loading(rx);
        shoot("loading-light", Theme::Light, &mut app, big, &none);

        let mut app = App {
            load: LoadState::Failed(Failure::Error(Error::invalid(
                InputFormat::Stl,
                "unexpected end of file at line 12",
            ))),
            ..App::default()
        };
        shoot("failed-light", Theme::Light, &mut app, big, &none);

        for (lang, tag) in [
            (Lang::German, "de"),
            (Lang::Japanese, "ja"),
            (Lang::Greek, "el"),
        ] {
            shoot(
                &format!("loaded-small-{tag}"),
                Theme::Light,
                &mut with_model(lang),
                small,
                &none,
            );
        }
        let mut app = App {
            lang: Lang::German,
            ..App::default()
        };
        shoot("welcome-small-de", Theme::Dark, &mut app, small, &none);

        // The Theme submenu: Settings is clicked, then Theme.
        for (name, theme, lang, size) in [
            ("menu-theme-dark", Theme::Dark, Lang::English, big),
            ("menu-theme-light", Theme::Light, Lang::English, big),
            ("menu-theme-small-el-dark", Theme::Dark, Lang::Greek, small),
        ] {
            let mut app = App {
                lang,
                ..App::default()
            };
            let settings = where_is(theme, &mut app, size, "menu_settings");
            let ctx = context(theme, Cjk::first_for(lang));
            let out = click_in(&ctx, &mut app, size, settings, 0.0);
            let theme_entry = texts(&out)
                .into_iter()
                .find(|t| t.2.trim() == lang.t(Msg::MenuTheme))
                .expect("the Theme entry is shown")
                .0
                .center();
            let script = move |i: usize, input: &mut RawInput| {
                let (pos, press) = if i < 7 {
                    (settings, 3)
                } else {
                    (theme_entry, 9)
                };
                click_at_frame(pos, press)(i, input);
            };
            shoot(name, theme, &mut app, size, &script);
        }

        // Menus and the popover of the question mark, opened by a click.
        for (name, theme, lang, size, target, welcome) in [
            (
                "menu-file-light",
                Theme::Light,
                Lang::English,
                big,
                "menu_file",
                true,
            ),
            (
                "menu-settings-dark",
                Theme::Dark,
                Lang::English,
                big,
                "menu_settings",
                false,
            ),
            (
                "menu-help-light",
                Theme::Light,
                Lang::English,
                big,
                "menu_help",
                true,
            ),
            (
                "help-popover-light",
                Theme::Light,
                Lang::English,
                big,
                "help",
                false,
            ),
            (
                "help-popover-small-de-dark",
                Theme::Dark,
                Lang::German,
                small,
                "help",
                false,
            ),
            (
                "help-popover-small-ja-light",
                Theme::Light,
                Lang::Japanese,
                small,
                "help",
                false,
            ),
        ] {
            let mut app = if welcome {
                App {
                    lang,
                    ..App::default()
                }
            } else {
                with_model(lang)
            };
            let pos = where_is(theme, &mut app, size, target);
            shoot(name, theme, &mut app, size, &click_at(pos));
        }

        // The menus in use: files in the recent list, and each submenu open (the
        // click that opens the menu is at frame 3, the one that opens its entry
        // at frame 9; the parent entry is found from a first run).
        let recent_dir = dir.join("recent-files");
        std::fs::create_dir_all(&recent_dir).unwrap();
        let recent: Vec<PathBuf> = ["bracket.stl", "gear-housing-v3.stl", "gone.stl"]
            .iter()
            .map(|name| {
                let path = recent_dir.join(name);
                if *name != "gone.stl" {
                    std::fs::write(&path, "x").unwrap();
                }
                path
            })
            .collect();
        for (name, theme, lang, size, probe, parent) in [
            (
                "menu-recent-light",
                Theme::Light,
                Lang::English,
                big,
                "menu_file",
                Msg::MenuRecent,
            ),
            (
                "menu-language-dark",
                Theme::Dark,
                Lang::English,
                big,
                "menu_settings",
                Msg::Language,
            ),
            (
                "menu-language-small-ja-light",
                Theme::Light,
                Lang::Japanese,
                small,
                "menu_settings",
                Msg::Language,
            ),
            (
                "menu-language-small-ru-dark",
                Theme::Dark,
                Lang::Russian,
                small,
                "menu_settings",
                Msg::Language,
            ),
            (
                "menu-surfaces-light",
                Theme::Light,
                Lang::English,
                big,
                "menu_settings",
                Msg::MenuSurfaces,
            ),
            (
                "menu-surfaces-small-de-dark",
                Theme::Dark,
                Lang::German,
                small,
                "menu_settings",
                Msg::MenuSurfaces,
            ),
        ] {
            let mut app = with_model(lang);
            app.recent = recent.clone();
            let title = where_is(theme, &mut app, size, probe);
            let ctx = context(theme, Cjk::first_for(lang));
            let out = click_in(&ctx, &mut app, size, title, 0.0);
            let entry = texts(&out)
                .into_iter()
                .find(|t| t.2.trim() == lang.t(parent))
                .expect("the entry is shown")
                .0
                .center();
            let script = move |i: usize, input: &mut RawInput| {
                let (pos, press) = if i < 7 { (title, 3) } else { (entry, 9) };
                click_at_frame(pos, press)(i, input);
            };
            shoot(name, theme, &mut app, size, &script);
        }

        // A cube converted with flat faces merged: the result says how many.
        let cube = solidify_core::load(&write_cube(&recent_dir, "cube.stl")).unwrap();
        let mut app = App {
            blockers: export_blockers(&cube),
            ..App::default()
        };
        let cube = Arc::new(cube);
        app.viewer.set_model(Some(Arc::clone(&cube)));
        let options = ExportOptions {
            unit: LengthUnit::default(),
            overwrite: true,
            ..ExportOptions::default()
        };
        let step = dir.join("cube.step");
        let report = solidify_core::export(&cube, OutputFormat::Step, &step, &options).unwrap();
        app.load = LoadState::Loaded(cube);
        app.convert = ConvertState::Done(report);
        shoot("loaded-done-flat-light", Theme::Light, &mut app, big, &none);
        shoot(
            "loaded-done-flat-small-de-dark",
            Theme::Dark,
            &mut App {
                lang: Lang::German,
                ..app
            },
            small,
            &none,
        );

        // The cards that float over the window: About, the colour of the model and the question
        // of Reset settings, in both looks (the window under them is a loaded model).
        for (tag, theme) in [("dark", Theme::Dark), ("light", Theme::Light)] {
            let mut app = with_model(Lang::English);
            app.open_about();
            shoot(&format!("about-{tag}"), theme, &mut app, big, &none);
            let mut app = with_model(Lang::English);
            app.colour_card.toggle();
            shoot(&format!("colour-card-{tag}"), theme, &mut app, big, &none);
            let mut app = with_model(Lang::English);
            app.reset_settings();
            shoot(&format!("reset-card-{tag}"), theme, &mut app, big, &none);
        }
    }

    /// Every text that `app` paints in a window of `size` in the look `theme`, against what is
    /// under it: the colour the text is painted in (read from the shapes, so it is the colour that
    /// ends up on the screen and not the one a widget meant to use) and the colour that fills its
    /// rectangle (the most frequent colour of the pixels of the software picture of the frame,
    /// which has the real glass, fills and gradients). Returns `(ratio, what)` for each text;
    /// `only_in` keeps the texts inside a probe (the card of a modal, whose window behind it
    /// is dimmed), `script` is the input of each of the 14 frames.
    pub(crate) fn contrast_of_texts(
        name: &str,
        theme: Theme,
        app: &mut App,
        size: Vec2,
        script: &dyn Fn(usize, &mut RawInput),
        only_in: Option<&str>,
    ) -> Vec<(f64, f64, String)> {
        use crate::preview::{Textures, render};
        use std::collections::HashMap;

        let ctx = context(theme, Cjk::first_for(app.lang));
        let mut textures = Textures::default();
        let mut last = None;
        for i in 0..14 {
            let out = frame_with(&ctx, app, size, i as f64 * 0.1, |input| script(i, input));
            textures.update(&out.textures_delta);
            last = Some(out);
        }
        let out = last.unwrap();
        // The texts in the order they were painted, each with the solid rectangles painted after
        // it: a text that one of them covers (the inspector under a card, a label under a button)
        // is not on the screen.
        let painted = painted_texts(&out);
        let (mut texts, mut solid_after) = (0, Vec::new());
        visit_shapes(&out, |shape, _| match shape {
            egui::Shape::Text(_) => texts += 1,
            egui::Shape::Rect(rect) if rect.fill.a() == 255 => solid_after.push((texts, rect.rect)),
            _ => {}
        });
        let card = only_in.map(|name| probe(app, name));
        let canvas = render(
            &ctx.tessellate(out.shapes, 1.0),
            &textures,
            size,
            1.0,
            Palette::of(theme == Theme::Dark).canvas,
            None,
        );
        let mut found = Vec::new();
        for (index, (rect, clip, colour, text)) in painted.into_iter().enumerate() {
            let shown = rect.intersect(clip).shrink(1.0);
            if text.trim().is_empty() || shown.width() < 3.0 || shown.height() < 5.0 {
                continue;
            }
            // Painted over by a solid rectangle: not on the screen.
            if solid_after
                .iter()
                .any(|(after, cover)| *after > index && cover.contains_rect(shown))
            {
                continue;
            }
            if card.is_some_and(|card| !card.expand(1.0).contains_rect(rect)) {
                continue;
            }
            let mut count: HashMap<[u8; 3], usize> = HashMap::new();
            for y in shown.top() as usize..shown.bottom() as usize {
                for x in shown.left() as usize..shown.right() as usize {
                    if x < canvas.width && y < canvas.height {
                        *count.entry(canvas.pixel(x, y)).or_default() += 1;
                    }
                }
            }
            let Some((under, _)) = count.into_iter().max_by_key(|(c, n)| (*n, *c)) else {
                continue;
            };
            let under = egui::Color32::from_rgb(under[0], under[1], under[2]);
            // What the text really is on the screen: the painted colour over what is under it.
            let ink = under.blend(colour);
            // Faint text is held to 3 : 1, everything else to 4.5 : 1.
            let limit = if colour == Palette::of(theme == Theme::Dark).text_faint {
                3.0
            } else {
                4.5
            };
            found.push((
                crate::theme::contrast(ink, under),
                limit,
                format!("{name} {theme:?}: {text:?} at {rect:?} is {ink:?} on {under:?}"),
            ));
        }
        found
    }

    #[test]
    fn every_text_the_window_paints_reads_on_what_is_under_it_in_both_looks() {
        let small = Vec2::new(860.0, 560.0);
        let none = |_: usize, _: &mut RawInput| {};
        let dragging = |_: usize, input: &mut RawInput| {
            input.hovered_files.push(egui::HoveredFile {
                path: Some(PathBuf::from("part.stl")),
                ..Default::default()
            });
        };
        let mut all: Vec<(f64, f64, String)> = Vec::new();
        for theme in [Theme::Dark, Theme::Light] {
            // The window with nothing, with a file over it, with a model, and with what it can say.
            let mut app = App::default();
            all.extend(contrast_of_texts(
                "welcome", theme, &mut app, small, &none, None,
            ));
            let mut app = App::default();
            all.extend(contrast_of_texts(
                "welcome, file over it",
                theme,
                &mut app,
                small,
                &dragging,
                None,
            ));
            let mut app = with_model(Lang::English);
            all.extend(contrast_of_texts(
                "loaded", theme, &mut app, small, &none, None,
            ));
            let mut app = with_model(Lang::English);
            app.blockers = vec![
                Blocker::BoundaryEdges(1234),
                Blocker::InwardShells {
                    inward: 3,
                    total: 8,
                },
            ];
            all.extend(contrast_of_texts(
                "blocked", theme, &mut app, small, &none, None,
            ));
            let mut app = with_model(Lang::English);
            app.notice = Some(Notice::Unsupported("part.step".into()));
            app.notice_since = 0.0;
            all.extend(contrast_of_texts(
                "notice", theme, &mut app, small, &none, None,
            ));
            let mut app = with_model(Lang::English);
            app.convert = ConvertState::Failed(Failure::Error(Error::OutputExists(
                "C:/models/part.step".into(),
            )));
            all.extend(contrast_of_texts(
                "convert failed",
                theme,
                &mut app,
                small,
                &none,
                None,
            ));
            let mut app = with_model(Lang::English);
            app.colour_card.toggle();
            all.extend(contrast_of_texts(
                "colour card",
                theme,
                &mut app,
                small,
                &none,
                None,
            ));
            let mut app = with_model(Lang::English);
            app.open_about();
            all.extend(contrast_of_texts(
                "about card",
                theme,
                &mut app,
                small,
                &none,
                Some("about_card"),
            ));
            let mut app = with_model(Lang::English);
            app.reset_settings();
            all.extend(contrast_of_texts(
                "reset card",
                theme,
                &mut app,
                small,
                &none,
                Some("reset_card"),
            ));
            // A menu open with its first entry under the pointer: the highlighted row.
            let mut app = App::default();
            let settings = where_is(theme, &mut app, small, "menu_settings");
            let ctx = context(theme, Cjk::first_for(app.lang));
            let out = click_in(&ctx, &mut app, small, settings, 0.0);
            let theme_entry = texts(&out)
                .into_iter()
                .find(|t| t.2.trim() == Lang::English.t(Msg::MenuTheme))
                .expect("the Theme entry is shown")
                .0
                .center();
            let script = move |i: usize, input: &mut RawInput| {
                let (pos, press) = if i < 7 {
                    (settings, 3)
                } else {
                    (theme_entry, 9)
                };
                click_at_frame(pos, press)(i, input);
            };
            all.extend(contrast_of_texts(
                "menu", theme, &mut app, small, &script, None,
            ));
        }
        // What the audit saw: it must have looked at the words of every kind of screen.
        assert!(all.len() > 300, "only {} texts were looked at", all.len());
        for word in [
            "Convert",
            "Model",
            "Z up",
            "Close",
            "Theme",
            "Reset settings",
        ] {
            assert!(
                all.iter().any(|t| t.2.contains(&format!("{word:?}"))),
                "{word} was not looked at"
            );
        }
        // The weakest, for whoever reads the output of the test.
        let mut weakest: Vec<_> = all.iter().collect();
        weakest.sort_by(|a, b| (a.0 / a.1).total_cmp(&(b.0 / b.1)));
        for (ratio, limit, what) in weakest.iter().take(8) {
            eprintln!("{ratio:5.2} : 1 (limit {limit})  {what}");
        }
        let failures: Vec<String> = all
            .iter()
            .filter(|(ratio, limit, _)| ratio < limit)
            .map(|(ratio, limit, what)| format!("{ratio:.2} : 1, wanted {limit}  {what}"))
            .collect();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    /// Texts that are on screen in `after` and were not in `before`: what a popover
    /// or a menu added.
    fn added_texts(
        before: &egui::FullOutput,
        after: &egui::FullOutput,
    ) -> Vec<(Rect, Rect, String)> {
        let seen: Vec<String> = texts(before).into_iter().map(|t| t.2).collect();
        texts(after)
            .into_iter()
            .filter(|(_, _, text)| !seen.contains(text))
            .collect()
    }

    #[test]
    fn the_help_popover_opens_on_a_click_and_its_text_fits_in_every_language() {
        let mut failures = Vec::new();
        for &lang in Lang::ALL {
            for size in [Vec2::new(860.0, 560.0), Vec2::new(1100.0, 720.0)] {
                let mut app = with_model(lang);
                let ctx = context(Theme::Light, Cjk::first_for(lang));
                frame(&ctx, &mut app, size, 0.0);
                let before = frame(&ctx, &mut app, size, 0.1);
                let (_, after) = click_on(Theme::Light, &mut app, size, "help");
                let added = added_texts(&before, &after);
                // The three paragraphs and the two other titles are there.
                let wanted = [
                    lang.t(Msg::HelpStep),
                    lang.t(Msg::UnitsHelp),
                    lang.t(Msg::UnitsDefault),
                    lang.t(Msg::ChooseWhereToSave),
                ];
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                for want in wanted {
                    let found = added.iter().find(|(_, _, text)| text.trim() == want);
                    match found {
                        None => failures.push(format!("{lang:?} {size:?}: {want:?} is not shown")),
                        Some((rect, _, _)) if !screen.contains_rect(*rect) => {
                            failures.push(format!(
                                "{lang:?} {size:?}: {want:?} leaves the window: {rect:?}"
                            ));
                        }
                        Some(_) => {}
                    }
                }
                // No two of the new texts overlap.
                for (i, (a, _, ta)) in added.iter().enumerate() {
                    for (b, _, tb) in &added[i + 1..] {
                        let both = a.intersect(*b);
                        if both.width() > 2.0 && both.height() > 3.0 {
                            failures.push(format!("{lang:?} {size:?}: {ta:?} overlaps {tb:?}"));
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn the_menus_open_and_the_theme_can_be_chosen_in_the_submenu() {
        let size = Vec2::new(1100.0, 720.0);
        let mut app = App::default();
        // A window that starts dark: that is the default.
        assert_eq!(app.theme, ThemeChoice::Dark);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        frame(&ctx, &mut app, size, 0.0);
        let before = frame(&ctx, &mut app, size, 0.1);
        let english = |msg| Lang::English.t(msg);

        // File shows Import... (a plain action).
        let pos = probe(&app, "menu_file").center();
        let out = click_in(&ctx, &mut app, size, pos, 1.0);
        let added = added_texts(&before, &out);
        assert!(added.iter().any(|t| t.2.trim() == english(Msg::MenuImport)));
        // A click elsewhere closes it again.
        click_in(&ctx, &mut app, size, pos2(500.0, 600.0), 2.0);

        // Settings shows Theme, an entry with options of its own: the options
        // appear in a submenu once Theme is chosen, not before.
        let mut t0 = 3.0;
        let mut choose = |app: &mut App, want: Msg| {
            let pos = probe(app, "menu_settings").center();
            let out = click_in(&ctx, app, size, pos, t0);
            let names: Vec<String> = texts(&out).into_iter().map(|t| t.2).collect();
            assert!(names.iter().any(|t| t.trim() == english(Msg::MenuTheme)));
            assert!(!names.iter().any(|t| t.trim() == english(Msg::ThemeLight)));
            let theme = texts(&out)
                .into_iter()
                .find(|t| t.2.trim() == english(Msg::MenuTheme))
                .unwrap();
            let out = click_in(&ctx, app, size, theme.0.center(), t0 + 1.0);
            let item = texts(&out)
                .into_iter()
                .find(|t| t.2.trim() == english(want))
                .expect("the option is shown in the submenu");
            click_in(&ctx, app, size, item.0.center(), t0 + 2.0);
            t0 += 3.0;
        };

        // Light and dark switch the window whatever the system says.
        choose(&mut app, Msg::ThemeLight);
        assert_eq!((app.theme, ctx.theme()), (ThemeChoice::Light, Theme::Light));
        choose(&mut app, Msg::ThemeDark);
        assert_eq!((app.theme, ctx.theme()), (ThemeChoice::Dark, Theme::Dark));
        // PC mode hands the choice back to the computer.
        choose(&mut app, Msg::ThemeSystem);
        assert_eq!(app.theme, ThemeChoice::System);
        assert_eq!(
            ctx.options(|options| options.theme_preference),
            egui::ThemePreference::System
        );
    }

    #[test]
    fn the_choices_are_saved_and_come_back() {
        let dir = scratch_dir("settings");
        let path = dir.join("settings.txt");
        let ctx = context(Theme::Dark, Cjk::Chinese);

        let mut app = App {
            settings_path: Some(path.clone()),
            ..App::default()
        };
        assert!(!path.exists(), "nothing is written before a choice");
        app.set_theme(&ctx, ThemeChoice::System);
        app.set_language(&ctx, Lang::Italian);
        app.set_surfaces(Surfaces::Triangles);
        app.recent = vec![PathBuf::from("/models/Bracket.stl")];
        app.save_settings();
        assert_eq!(
            Settings::load_from(&path),
            Settings {
                theme: ThemeChoice::System,
                language: Lang::Italian,
                surfaces: Surfaces::Triangles,
                recent: vec![PathBuf::from("/models/Bracket.stl")],
                ..Settings::default()
            }
        );

        // Without a settings file (the tests, a system with no home folder) nothing
        // is written anywhere and nothing fails.
        let mut nowhere = App::default();
        nowhere.set_theme(&ctx, ThemeChoice::Light);
        nowhere.set_language(&ctx, Lang::German);
        nowhere.set_surfaces(Surfaces::Flat);
        assert_eq!(Settings::load_from(&path).language, Lang::Italian);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reset_settings_forgets_the_file_and_applies_the_defaults_at_once() {
        let dir = scratch_dir("reset");
        let path = dir.join("settings.txt");
        let ctx = context(Theme::Light, Cjk::Japanese);
        let mut app = App {
            settings_path: Some(path.clone()),
            ..App::default()
        };
        app.set_theme(&ctx, ThemeChoice::Light);
        app.set_language(&ctx, Lang::Japanese);
        app.set_surfaces(Surfaces::Triangles);
        app.model_colour = Some(Rgb::new(61, 108, 240));
        app.last_save_dir = Some(PathBuf::from("/models/results"));
        app.recent = vec![PathBuf::from("/models/a.stl")];
        app.save_settings();
        assert!(path.exists());

        app.apply_defaults(&ctx);
        assert!(!path.exists(), "the settings file is deleted");
        assert_eq!(app.theme, ThemeChoice::Dark);
        assert_eq!(ctx.theme(), Theme::Dark);
        assert_eq!(app.lang, Lang::English);
        assert_eq!(app.surfaces, Surfaces::Aligned);
        assert_eq!(
            app.model_colour, None,
            "the model has the colour of the look again"
        );
        assert_eq!(app.last_save_dir, None, "the last folder is forgotten too");
        assert!(app.recent.is_empty());
        // The window goes on working in the language it fell back to.
        frame(&ctx, &mut app, Vec2::new(860.0, 560.0), 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_last_folder_for_the_results_is_remembered_and_comes_back() {
        let dir = scratch_dir("save_dir");
        let path = dir.join("settings.txt");
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let results = dir.join("results");
        std::fs::create_dir_all(&results).unwrap();
        let save = || Kind::Save {
            suggested: dir.join("cube.step"),
        };
        let mut app = App {
            settings_path: Some(path.clone()),
            ..App::default()
        };
        app.save_settings();
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("last_save_dir")
        );

        // A cancelled dialog remembers nothing; a chosen file remembers its folder, on disk too.
        app.dialog_done(&ctx, save(), Outcome::Path(None));
        assert_eq!(app.last_save_dir, None);
        app.dialog_done(&ctx, save(), Outcome::Path(Some(results.join("a.step"))));
        assert_eq!(app.last_save_dir.as_deref(), Some(results.as_path()));
        assert_eq!(
            Settings::load_from(&path).last_save_dir.as_deref(),
            Some(results.as_path())
        );
        // The next run starts with it, and the other settings do not lose it.
        app.set_surfaces(Surfaces::Flat);
        let next = App::from_settings(Settings::load_from(&path), Some(path.clone()));
        assert_eq!(next.last_save_dir.as_deref(), Some(results.as_path()));
        assert_eq!(next.surfaces, Surfaces::Flat);
        // A file with no such line (a run of the older kind): no folder, and no trouble.
        let older = App::from_settings(Settings::parse("theme = light\n"), None);
        assert_eq!(older.last_save_dir, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_dialogs_about_results_start_in_the_last_folder_then_the_folder_of_the_model() {
        let dir = scratch_dir("save_start");
        let (models, results) = (dir.join("models"), dir.join("results"));
        std::fs::create_dir_all(&models).unwrap();
        std::fs::create_dir_all(&results).unwrap();
        let gone = dir.join("gone");
        let mut app = App::default();

        // Nothing chosen yet: the folder of the model (and nowhere if that is not a folder).
        assert_eq!(
            app.results_dialog_start(Some(models.clone())),
            Some(models.clone())
        );
        assert_eq!(app.results_dialog_start(Some(gone.clone())), None);
        assert_eq!(app.results_dialog_start(None), None);
        // A folder chosen comes first, whatever the model is.
        app.remember_save_dir(Some(&results));
        assert_eq!(
            app.results_dialog_start(Some(models.clone())),
            Some(results.clone())
        );
        assert_eq!(app.results_dialog_start(None), Some(results.clone()));
        // A path with no folder in it forgets nothing.
        app.remember_save_dir(None);
        assert_eq!(app.last_save_dir.as_deref(), Some(results.as_path()));
        // When the folder is gone at the time of use, it is skipped (and it is not changed).
        app.remember_save_dir(Some(&gone));
        assert_eq!(
            app.results_dialog_start(Some(models.clone())),
            Some(models.clone())
        );
        assert_eq!(app.results_dialog_start(Some(gone.clone())), None);
        assert_eq!(app.last_save_dir.as_deref(), Some(gone.as_path()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_colour_of_the_model_is_remembered_and_comes_back() {
        let dir = scratch_dir("model_colour");
        let path = dir.join("settings.txt");
        let blue = Rgb::new(61, 108, 240);
        let written = |path: &Path| std::fs::read_to_string(path).unwrap();

        // No choice: nothing about it is written, so the file stays what it always was.
        let mut app = App {
            settings_path: Some(path.clone()),
            ..App::default()
        };
        app.save_settings();
        assert!(!written(&path).contains("colour"));
        // A choice is written (a changed theme or language does not lose it), and the next run
        // starts with it.
        app.model_colour = Some(blue);
        app.set_surfaces(Surfaces::Flat);
        assert!(written(&path).contains("model_colour = #3D6CF0"));
        let mut next = App::from_settings(Settings::load_from(&path), Some(path.clone()));
        assert_eq!(next.model_colour, Some(blue));
        assert_eq!(next.surfaces, Surfaces::Flat);
        // Without it (reset) the file forgets the choice and the rest stays.
        next.model_colour = None;
        next.save_settings();
        assert!(!written(&path).contains("colour"));
        assert_eq!(Settings::load_from(&path).surfaces, Surfaces::Flat);

        // A value that is no colour, a missing key and a file of the older kind: the default.
        for text in [
            "model_colour = red\n",
            "model_colour = #12345\n",
            "model_colour =\n",
            "theme = light\n",
            "",
        ] {
            let app = App::from_settings(Settings::parse(text), None);
            assert_eq!(app.model_colour, None, "{text:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_model_has_the_colour_of_the_look_until_one_is_chosen() {
        let bits = |colour: [f32; 3]| colour.map(f32::to_bits);
        let orange = Rgb::new(255, 136, 0);
        let mut app = App::default();
        for dark in [true, false] {
            let palette = Palette::of(dark);
            let plain = app.plain_colours(palette);
            // What the window has always drawn, bit for bit.
            assert_eq!(bits(plain.front), bits(palette.model), "dark: {dark}");
            assert_eq!(
                bits(plain.back),
                bits(crate::viewer::BACK_COLOR),
                "dark: {dark}"
            );
        }
        app.model_colour = Some(orange);
        for dark in [true, false] {
            let plain = app.plain_colours(Palette::of(dark));
            // The same colour in both looks; the surfaces seen from behind are not touched.
            assert_eq!(bits(plain.front), bits(orange.unit()), "dark: {dark}");
            assert_eq!(
                bits(plain.back),
                bits(crate::viewer::BACK_COLOR),
                "dark: {dark}"
            );
        }
    }

    /// A folder of this test's own, empty.
    pub(crate) fn scratch_dir(tag: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "solidify_gui_test_{tag}_{}_{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The text of an ASCII STL of a unit cube: 12 triangles that make 6 flat faces.
    fn cube_stl() -> String {
        // Each quad, seen from outside, counterclockwise.
        let quads = [
            ([0, 0, -1], [[0, 0, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0]]),
            ([0, 0, 1], [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]]),
            ([0, -1, 0], [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]]),
            ([0, 1, 0], [[0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]]),
            ([-1, 0, 0], [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]]),
            ([1, 0, 0], [[1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]]),
        ];
        let mut stl = String::from("solid cube\n");
        for (n, q) in quads {
            for tri in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                stl += &format!("facet normal {} {} {}\nouter loop\n", n[0], n[1], n[2]);
                for v in tri {
                    stl += &format!("vertex {} {} {}\n", v[0], v[1], v[2]);
                }
                stl += "endloop\nendfacet\n";
            }
        }
        stl + "endsolid cube\n"
    }

    /// Writes the cube into `dir` and returns its path.
    pub(crate) fn write_cube(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, cube_stl()).unwrap();
        path
    }

    /// Writes `triangles` as a binary STL into `dir` and returns its path.
    fn write_binary_stl(dir: &Path, name: &str, triangles: &[[[f32; 3]; 3]]) -> PathBuf {
        let mut bytes = vec![0u8; 80];
        bytes.extend_from_slice(&(triangles.len() as u32).to_le_bytes());
        for triangle in triangles {
            bytes.extend_from_slice(&[0u8; 12]);
            for coordinate in triangle.iter().flatten() {
                bytes.extend_from_slice(&coordinate.to_le_bytes());
            }
            bytes.extend_from_slice(&[0u8; 2]);
        }
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// Frames of `app` until `done` holds (a worker thread has finished).
    pub(crate) fn wait_for(
        ctx: &egui::Context,
        app: &mut App,
        size: Vec2,
        t0: f64,
        done: impl Fn(&App) -> bool,
    ) {
        for i in 0..400 {
            frame(ctx, app, size, t0 + i as f64 * 0.01);
            if done(app) {
                return;
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the worker did not finish in four seconds");
    }

    fn row<'a>(rows: &'a [crate::topbar::Row], label: &str) -> &'a crate::topbar::Row {
        rows.iter()
            .find(|row| row.label == label)
            .unwrap_or_else(|| panic!("no entry {label:?} in {rows:?}"))
    }

    #[test]
    fn the_file_menu_offers_what_can_be_done_in_each_state() {
        let english = |msg| Lang::English.t(msg);
        let enabled = |app: &mut App| {
            let rows = app.menu_rows(0.0, &["File"]);
            [
                Msg::MenuImport,
                Msg::MenuExit,
                Msg::MenuClose,
                crate::reveal::menu_label(crate::settings::Os::current()),
            ]
            .map(|msg| row(&rows, english(msg)).enabled)
            .into_iter()
            .chain([row(&rows, "Export as STEP...").enabled])
            .collect::<Vec<_>>()
        };
        // [Import, Exit, Close model, Show in folder, Export]

        // Nothing loaded: only Import and Exit.
        assert_eq!(
            enabled(&mut App::default()),
            [true, true, false, false, false]
        );

        // A model is loaded (its file is on disk): everything, but for the case
        // where the file is gone, and the model cannot be exported.
        let mut app = with_model(Lang::English);
        let LoadState::Loaded(model) = &app.load else {
            unreachable!()
        };
        let model_path = model.path.clone();
        std::fs::write(&model_path, "solid x\nendsolid x\n").unwrap();
        assert_eq!(enabled(&mut app), [true, true, true, true, true]);
        app.blockers = vec![Blocker::BoundaryEdges(1)];
        assert_eq!(enabled(&mut app), [true, true, true, true, false]);
        app.blockers.clear();

        // While a file is being written: no import (the model would go, and the answer with
        // it), no export, no closing, no leaving.
        let (_keep_open, rx) = mpsc::channel();
        app.convert = ConvertState::Running(rx);
        assert_eq!(enabled(&mut app), [false, false, false, true, false]);
        app.convert = ConvertState::Idle;

        // While a model is being read: it can be closed (that cancels it).
        let (_keep_open, rx) = mpsc::channel();
        let mut loading = App {
            load: LoadState::Loading(rx),
            ..App::default()
        };
        assert_eq!(enabled(&mut loading), [true, true, true, false, false]);

        // The model's file disappeared: nothing to show (after the cache expires).
        std::fs::remove_file(&model_path).unwrap();
        assert!(!app.menu_rows(10.0, &["File"]).is_empty());
        assert!(!row(&app.menu_rows(10.0, &["File"]), "Show in folder").enabled);

        // The label follows the output format.
        let rows = app.menu_rows(10.0, &["File"]);
        assert!(rows.iter().any(|r| r.label == "Export as STEP..."));
    }

    #[test]
    fn show_in_folder_prefers_the_saved_step_then_the_model() {
        let dir = scratch_dir("reveal");
        let model_path = write_cube(&dir, "cube.stl");
        let (model, blockers) = {
            let model = solidify_core::load(&model_path).unwrap();
            let blockers = export_blockers(&model);
            (model, blockers)
        };
        let mut app = App {
            blockers,
            ..App::default()
        };
        assert_eq!(app.reveal_target(0.0), None);
        app.load = LoadState::Loaded(Arc::new(model));
        assert_eq!(app.reveal_target(0.0), Some(model_path.clone()));

        // After a conversion: the STEP file.
        let output = dir.join("cube.step");
        let LoadState::Loaded(model) = &app.load else {
            unreachable!()
        };
        let options = ExportOptions {
            unit: LengthUnit::default(),
            overwrite: true,
            ..ExportOptions::default()
        };
        let report = solidify_core::export(model, OutputFormat::Step, &output, &options).unwrap();
        app.convert = ConvertState::Done(report);
        assert_eq!(app.reveal_target(0.0), Some(output.clone()));

        // The STEP file was moved away: the model is shown (the check is cached for
        // a moment, so time must pass first).
        std::fs::remove_file(&output).unwrap();
        assert_eq!(app.reveal_target(10.0), Some(model_path.clone()));
        std::fs::remove_file(&model_path).unwrap();
        assert_eq!(app.reveal_target(20.0), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Reads `model` the way the window does, by handing it to the polling.
    fn receive(app: &mut App, model: LoadedModel) {
        let (tx, rx) = mpsc::channel();
        let blockers = export_blockers(&model);
        tx.send(Ok((model, blockers))).unwrap();
        app.load = LoadState::Loading(rx);
        app.poll();
        assert!(matches!(app.load, LoadState::Loaded(_)));
    }

    #[test]
    fn a_model_given_by_a_relative_path_is_remembered_by_its_whole_path() {
        // `solidify-gui part.stl` typed in a terminal: the recent list must find the model
        // again when the program is started later from another folder.
        let mut app = App::default();
        let (mut model, _) = tetrahedron();
        model.path = PathBuf::from("part.stl");
        receive(&mut app, model);
        let remembered = &app.recent[0];
        assert!(remembered.is_absolute(), "{remembered:?}");
        assert_eq!(
            remembered,
            &std::env::current_dir().unwrap().join("part.stl")
        );
        // A path that is whole already is left as it is.
        let there = std::env::temp_dir().join("there.stl");
        let (mut model, _) = tetrahedron();
        model.path = there.clone();
        receive(&mut app, model);
        assert_eq!(app.recent[0], there);
        assert_eq!(app.recent.len(), 2);
    }

    #[test]
    fn reading_a_model_that_declares_a_unit_selects_that_unit() {
        let mut app = App {
            unit: LengthUnit::Centimetre, // chosen by the user
            ..App::default()
        };
        let (mut model, _) = tetrahedron();
        model.declared_unit = Some(LengthUnit::Inch);
        receive(&mut app, model);
        assert_eq!((app.unit, app.unit_from_file), (LengthUnit::Inch, true));
        // A file that declares nothing gives up what the other one chose.
        let (model, _) = tetrahedron();
        receive(&mut app, model);
        assert_eq!(
            (app.unit, app.unit_from_file),
            (LengthUnit::Millimetre, false)
        );
    }

    /// The faces of the unit cube as quads of corner numbers (1 to 8), seen from outside.
    const CUBE_QUADS: [[usize; 4]; 6] = [
        [1, 4, 3, 2],
        [5, 6, 7, 8],
        [1, 2, 6, 5],
        [4, 8, 7, 3],
        [1, 5, 8, 4],
        [2, 3, 7, 6],
    ];

    /// The corner `n` (1 to 8) of the cube of edge `edge`.
    fn cube_corner(n: usize, edge: u32) -> [u32; 3] {
        let [x, y, z] = [
            [0, 0, 0],
            [1, 0, 0],
            [1, 1, 0],
            [0, 1, 0],
            [0, 0, 1],
            [1, 0, 1],
            [1, 1, 1],
            [0, 1, 1],
        ][n - 1];
        [x * edge, y * edge, z * edge]
    }

    /// An OBJ of the cube with only the first `kept` of its six faces: an open model.
    pub(crate) fn write_obj_cube(dir: &Path, name: &str, kept: usize) -> PathBuf {
        let mut text = String::new();
        for n in 1..=8 {
            let [x, y, z] = cube_corner(n, 1);
            text += &format!("v {x} {y} {z}\n");
        }
        for quad in &CUBE_QUADS[..kept] {
            text += &format!("f {} {} {} {}\n", quad[0], quad[1], quad[2], quad[3]);
        }
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    /// A 3MF of the cube of edge 2 in `unit`, with only the first `kept` of its six faces.
    /// The package is a ZIP of stored entries, written here.
    pub(crate) fn write_3mf_cube(dir: &Path, name: &str, unit: &str, kept: usize) -> PathBuf {
        let mut mesh = String::from("<mesh><vertices>");
        for n in 1..=8 {
            let [x, y, z] = cube_corner(n, 2);
            mesh += &format!(r#"<vertex x="{x}" y="{y}" z="{z}"/>"#);
        }
        mesh += "</vertices><triangles>";
        for q in &CUBE_QUADS[..kept] {
            for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                mesh += &format!(
                    r#"<triangle v1="{}" v2="{}" v3="{}"/>"#,
                    t[0] - 1,
                    t[1] - 1,
                    t[2] - 1
                );
            }
        }
        mesh += "</triangles></mesh>";
        let model = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><model unit="{unit}" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"><resources><object id="1" type="model">{mesh}</object></resources><build><item objectid="1"/></build></model>"#
        );
        let rels = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="r0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#;
        let crc = |data: &[u8]| -> u32 {
            let mut crc = !0u32;
            for &byte in data {
                crc ^= u32::from(byte);
                for _ in 0..8 {
                    crc = if crc & 1 != 0 {
                        0xEDB8_8320 ^ (crc >> 1)
                    } else {
                        crc >> 1
                    };
                }
            }
            !crc
        };
        let (mut out, mut directory) = (Vec::new(), Vec::new());
        let entries = [
            ("_rels/.rels", rels.as_bytes()),
            ("3D/3dmodel.model", model.as_bytes()),
        ];
        for (entry, data) in entries {
            let (offset, sum, size) = (
                out.len() as u32,
                crc(data),
                (data.len() as u32).to_le_bytes(),
            );
            out.extend([0x50, 0x4b, 3, 4, 20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
            out.extend(sum.to_le_bytes());
            out.extend(size);
            out.extend(size);
            out.extend((entry.len() as u16).to_le_bytes());
            out.extend([0, 0]);
            out.extend(entry.as_bytes());
            out.extend(data);
            directory.extend([0x50, 0x4b, 1, 2, 20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
            directory.extend(sum.to_le_bytes());
            directory.extend(size);
            directory.extend(size);
            directory.extend((entry.len() as u16).to_le_bytes());
            directory.extend([0u8; 12]);
            directory.extend(offset.to_le_bytes());
            directory.extend(entry.as_bytes());
        }
        let at = out.len() as u32;
        out.extend(&directory);
        out.extend([0x50, 0x4b, 5, 6, 0, 0, 0, 0, 2, 0, 2, 0]);
        out.extend((directory.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        let path = dir.join(name);
        std::fs::write(&path, out).unwrap();
        path
    }

    #[test]
    fn the_reading_thread_repairs_an_open_obj_and_leaves_the_notice_in_the_model() {
        let dir = scratch_dir("open_obj");
        let (closed, blockers) = read_model(&write_obj_cube(&dir, "closed.obj", 6)).unwrap();
        assert!(blockers.is_empty() && closed.warnings.is_empty());

        let (model, blockers) = read_model(&write_obj_cube(&dir, "open.obj", 5)).unwrap();
        assert_eq!(model.format, InputFormat::Obj);
        assert!(blockers.is_empty(), "{blockers:?}");
        assert_eq!(
            model.warnings,
            [Warning::FilledHoles {
                holes: 1,
                triangles: 2
            }]
        );
        assert!(model.report.is_valid_solid());
        // The notice reaches the user in every language.
        for &lang in Lang::ALL {
            let text = lang.warning(&model.warnings[0]);
            assert!(
                text.contains('1') && text.contains('2') && !text.contains('{'),
                "{text}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A PLY of the cube with only the first `kept` of its six faces, as text or as
    /// little-endian binary (double coordinates, a colour that is not wanted).
    pub(crate) fn write_ply_cube(dir: &Path, name: &str, binary: bool, kept: usize) -> PathBuf {
        let format = if binary {
            "binary_little_endian"
        } else {
            "ascii"
        };
        let mut bytes = format!(
            "ply\nformat {format} 1.0\nelement vertex 8\nproperty double x\nproperty double y\n\
             property double z\nproperty uchar red\nelement face {kept}\n\
             property list uchar int vertex_indices\nend_header\n"
        )
        .into_bytes();
        for n in 1..=8 {
            let [x, y, z] = cube_corner(n, 1).map(f64::from);
            if binary {
                for v in [x, y, z] {
                    bytes.extend(v.to_le_bytes());
                }
                bytes.push(9);
            } else {
                bytes.extend(format!("{x} {y} {z} 9\n").into_bytes());
            }
        }
        for quad in &CUBE_QUADS[..kept] {
            if binary {
                bytes.push(4);
                for c in quad {
                    bytes.extend((*c as i32 - 1).to_le_bytes());
                }
            } else {
                bytes.extend(
                    format!(
                        "4 {} {} {} {}\n",
                        quad[0] - 1,
                        quad[1] - 1,
                        quad[2] - 1,
                        quad[3] - 1
                    )
                    .into_bytes(),
                );
            }
        }
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn the_reading_thread_reads_a_ply_in_text_or_binary_and_repairs_it() {
        let dir = scratch_dir("ply");
        for binary in [false, true] {
            let (model, blockers) =
                read_model(&write_ply_cube(&dir, "closed.ply", binary, 6)).unwrap();
            assert_eq!(model.format, InputFormat::Ply);
            assert!(blockers.is_empty() && model.warnings.is_empty(), "{binary}");
            assert_eq!(model.declared_unit, None);

            let (model, blockers) =
                read_model(&write_ply_cube(&dir, "open.ply", binary, 5)).unwrap();
            assert!(blockers.is_empty(), "{binary}: {blockers:?}");
            assert_eq!(
                model.warnings,
                [Warning::FilledHoles {
                    holes: 1,
                    triangles: 2
                }]
            );
        }
        // A point cloud is refused in the language of the window, naming the format.
        let cloud = dir.join("cloud.ply");
        std::fs::write(
            &cloud,
            "ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\nproperty float y\n\
             property float z\nend_header\n0 0 0\n",
        )
        .unwrap();
        let error = read_model(&cloud).unwrap_err();
        for &lang in Lang::ALL {
            let text = lang.error(&error);
            assert!(
                text.contains("PLY") && text.contains("point cloud"),
                "{text}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_3mf_that_is_repaired_still_selects_the_unit_it_declares() {
        let dir = scratch_dir("open_3mf");
        let (model, blockers) = read_model(&write_3mf_cube(&dir, "open.3mf", "inch", 5)).unwrap();
        assert_eq!(model.format, InputFormat::ThreeMf);
        assert!(blockers.is_empty(), "{blockers:?}");
        assert!(matches!(
            model.warnings[..],
            [Warning::FilledHoles { holes: 1, .. }]
        ));
        assert_eq!(model.declared_unit, Some(LengthUnit::Inch));

        // What the window does with it: the unit of the file becomes the unit of the
        // result, over what the user had chosen.
        let mut app = App {
            unit: LengthUnit::Centimetre,
            ..App::default()
        };
        receive(&mut app, model);
        assert_eq!((app.unit, app.unit_from_file), (LengthUnit::Inch, true));
        let LoadState::Loaded(loaded) = &app.load else {
            panic!("a loaded model")
        };
        assert!(app.blockers.is_empty() && loaded.report.is_valid_solid());
        // The file that is not a model at all is a failure to read, with the format said.
        let bad = dir.join("bad.3mf");
        std::fs::write(&bad, b"not a package").unwrap();
        let error = read_model(&bad).unwrap_err();
        assert!(Lang::English.error(&error).contains("3MF"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn close_model_goes_back_to_the_welcome_screen_unless_a_file_is_being_written() {
        // A loaded model: back to the beginning.
        let mut app = with_model(Lang::English);
        app.input = Some("part.stl".into());
        app.convert = ConvertState::Failed(Failure::WorkerStopped);
        app.close_model();
        assert!(matches!(app.load, LoadState::Idle));
        assert!(matches!(app.convert, ConvertState::Idle));
        assert!(app.input.is_none() && app.blockers.is_empty());

        // A model being read: closing cancels it (the answer is dropped).
        let (tx, rx) = mpsc::channel();
        let mut app = App {
            load: LoadState::Loading(rx),
            ..App::default()
        };
        app.close_model();
        assert!(matches!(app.load, LoadState::Idle));
        assert!(
            tx.send(Err(Error::invalid(InputFormat::Stl, "late")))
                .is_err()
        );

        // A file being written: nothing happens.
        let mut app = with_model(Lang::English);
        let (_keep_open, rx) = mpsc::channel();
        app.convert = ConvertState::Running(rx);
        app.close_model();
        assert!(matches!(app.load, LoadState::Loaded(_)));
        assert!(matches!(app.convert, ConvertState::Running(_)));
    }

    /// Stands for `solidify_core::remove_unfinished_temporary_files` in the tests that close the
    /// window: the real one removes the temporary files of EVERY write of the process, and the
    /// tests run side by side (it would cut the conversions of the others). The stand-in removes
    /// `leftovers` and counts how many times it was asked.
    fn stand_in(
        leftovers: Vec<PathBuf>,
    ) -> (Box<dyn Fn() -> usize>, Arc<std::sync::atomic::AtomicUsize>) {
        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&asked);
        let remove = move || {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            leftovers
                .iter()
                .filter(|path| std::fs::remove_file(path).is_ok())
                .count()
        };
        (Box::new(remove), asked)
    }

    #[test]
    fn closing_the_window_gives_a_conversion_a_moment_and_then_has_what_it_left_removed() {
        let dir = scratch_dir("exit_waits");
        // What a write that is under way has made.
        let partial = dir.join(".part.step.1-0.solidify-tmp");
        std::fs::write(&partial, b"half a STEP file").unwrap();
        let (remove, asked) = stand_in(vec![partial.clone()]);
        // The conversion never answers.
        let (_worker, rx) = mpsc::channel();
        let mut app = App {
            convert: ConvertState::Running(rx),
            exit_wait: Duration::from_millis(200),
            remove_unfinished: remove,
            ..App::default()
        };
        let started = Instant::now();
        eframe::App::on_exit(&mut app, None);
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(190), "it waited: {took:?}");
        assert!(took < Duration::from_secs(10), "and no longer: {took:?}");
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(!partial.exists(), "the half-written file is gone");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_the_window_does_not_cut_a_conversion_that_ends_in_the_moment() {
        let dir = scratch_dir("exit_finishes");
        let output = dir.join("part.step");
        let partial = dir.join(".part.step.1-0.solidify-tmp");
        std::fs::write(&partial, b"all of a STEP file").unwrap();
        // The cleanup would remove the temporary file if it came before the end of the write:
        // the write would then fail when it moves the file into place.
        let (remove, asked) = stand_in(vec![partial.clone()]);
        let (worker, rx) = mpsc::channel();
        let (moved_from, moved_to, report) = (partial.clone(), output.clone(), long_report());
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(60));
            // The end of a write: the file moves into place, then the answer is sent.
            std::fs::rename(&moved_from, &moved_to).unwrap();
            let _ = worker.send(Ok(report));
        });
        let mut app = App {
            convert: ConvertState::Running(rx),
            exit_wait: Duration::from_secs(20),
            remove_unfinished: remove,
            ..App::default()
        };
        let started = Instant::now();
        eframe::App::on_exit(&mut app, None);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "it did not wait the whole moment"
        );
        assert_eq!(
            std::fs::read(&output).unwrap(),
            b"all of a STEP file",
            "the result is in place and whole"
        );
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_the_window_tells_a_running_queue_to_stop() {
        use crate::queue::Force;
        let mut queue = Queue::new(Vec::new());
        queue.force(Force::Running { cancelling: false });
        let (remove, asked) = stand_in(Vec::new());
        let mut app = App {
            queue: Some(queue),
            exit_wait: Duration::from_millis(100),
            remove_unfinished: remove,
            ..App::default()
        };
        assert!(!app.queue.as_ref().unwrap().cancelling());
        let started = Instant::now();
        eframe::App::on_exit(&mut app, None);
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(started.elapsed() >= Duration::from_millis(90));
        assert!(app.queue.as_ref().unwrap().cancelling());
    }

    /// The variable that tells a test that is run alone (see [`alone`]) where to work.
    const ALONE: &str = "SOLIDIFY_GUI_TEST_ALONE";

    /// Runs the ignored test `name` of this program in a process of its own, with `dir` for it
    /// to work in. What it does (closing the window, with the real cleanup of the library)
    /// cuts every write of its process, and the other tests run side by side in this one.
    fn alone(name: &str, dir: &Path) {
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--ignored", "--test-threads=1"])
            .env(ALONE, dir)
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{name} failed in a process of its own:\n{}\n{}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
    }

    #[test]
    fn closing_the_window_in_the_middle_of_a_real_conversion_leaves_no_temporary_file() {
        let dir = scratch_dir("exit_real");
        alone(
            "app::tests::the_conversion_that_the_closing_of_the_window_cuts_off",
            &dir,
        );
        // Nothing of the conversion is left: not its temporary file, and no result.
        let left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name != "sphere.stl")
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Half of the test above, in the process of its own that [`alone`] makes for it: starts the
    /// conversion of a sphere of 80,000 triangles, waits until the write is under way (its
    /// temporary file is there), and closes the window with the library's real cleanup.
    #[test]
    #[ignore = "run by closing_the_window_in_the_middle_of_a_real_conversion_leaves_no_temporary_file, in a process of its own"]
    fn the_conversion_that_the_closing_of_the_window_cuts_off() {
        let Some(dir) = std::env::var_os(ALONE).map(PathBuf::from) else {
            return;
        };
        let sphere = sphere_triangles(160, 250);
        let model = solidify_core::load(&write_binary_stl(&dir, "sphere.stl", &sphere)).unwrap();
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let mut app = App {
            blockers: export_blockers(&model),
            exit_wait: Duration::from_millis(20),
            ..App::default()
        };
        app.load = LoadState::Loaded(Arc::new(model));
        let output = dir.join("sphere.step");
        app.start_convert(&ctx, output.clone(), true);

        let hidden = || -> Vec<String> {
            std::fs::read_dir(&dir)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|name| name.contains("solidify-tmp"))
                .collect()
        };
        let started = Instant::now();
        while hidden().is_empty() {
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "the conversion never began to write"
            );
            thread::sleep(Duration::from_millis(2));
        }
        assert!(matches!(app.convert, ConvertState::Running(_)));
        eframe::App::on_exit(&mut app, None);
        assert_eq!(hidden(), Vec::<String>::new(), "the temporary file is gone");
        assert!(!output.exists());
    }

    #[test]
    fn a_conversion_that_is_running_is_not_given_up_for_another_model() {
        let dir = scratch_dir("busy_convert");
        let other = write_cube(&dir, "other.stl");
        let size = Vec2::new(1100.0, 720.0);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let mut app = with_model(Lang::English);
        app.recent = vec![other.clone()];
        let enabled = |app: &mut App, path: &[&str], label: &str| {
            let rows = app.menu_rows(0.0, path);
            rows.iter().find(|r| r.label == label).unwrap().enabled
        };
        assert!(enabled(&mut app, &["File"], "Import..."));
        assert!(enabled(&mut app, &["File", "Open Recent"], "other.stl"));

        // The conversion is under way (it never answers here).
        let (_worker, rx) = mpsc::channel();
        app.convert = ConvertState::Running(rx);
        assert!(!enabled(&mut app, &["File"], "Import..."));
        assert!(!enabled(&mut app, &["File", "Open Recent"], "other.stl"));
        // The file card and the shortcut of a Mac do not open the dialog either.
        app.pick_file(&ctx);
        assert!(app.dialog.is_none());
        // A dropped file is not taken: the model, and the conversion with it, stay.
        let drop = |input: &mut egui::RawInput| {
            input.dropped_files.push(egui::DroppedFile {
                path: Some(other.clone()),
                ..Default::default()
            });
        };
        frame_with(&ctx, &mut app, size, 0.0, drop);
        frame(&ctx, &mut app, size, 0.1);
        assert!(app.input.is_none(), "the dropped file was not taken");
        assert!(matches!(app.convert, ConvertState::Running(_)));
        assert!(matches!(app.load, LoadState::Loaded(_)));
        // Opening a recent model, as the menu does, is left alone the same way.
        app.accept_many(&ctx, vec![other.clone()]);
        assert!(app.input.is_none());

        // Once it has ended everything is back.
        app.convert = ConvertState::Idle;
        assert!(enabled(&mut app, &["File"], "Import..."));
        assert!(enabled(&mut app, &["File", "Open Recent"], "other.stl"));
        frame_with(&ctx, &mut app, size, 1.0, drop);
        assert_eq!(app.input.as_deref(), Some(other.as_path()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_settings_menu_lists_the_looks_the_languages_and_the_surfaces() {
        let mut app = App::default();
        let settings = app.menu_rows(0.0, &["Settings"]);
        let labels: Vec<_> = settings.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Theme",
                "Language",
                "Surfaces",
                "Model colour",
                "-",
                "Reset settings..."
            ]
        );

        // The look: dark is the current one at first.
        let looks = app.menu_rows(0.0, &["Settings", "Theme"]);
        let checked: Vec<_> = looks.iter().filter(|r| r.checked).collect();
        assert_eq!(looks.len(), 3);
        assert_eq!(checked.len(), 1);
        assert_eq!(checked[0].label, "Dark mode");

        // Every language in its own name, the current one checked.
        let languages = app.menu_rows(0.0, &["Settings", "Language"]);
        let names: Vec<_> = languages.iter().map(|r| r.label.as_str()).collect();
        let wanted: Vec<_> = Lang::ALL.iter().map(|l| l.native_name()).collect();
        assert_eq!(names, wanted);
        assert_eq!(languages.len(), 17);
        assert_eq!(
            languages.iter().filter(|r| r.checked).count(),
            1,
            "{languages:?}"
        );
        assert!(row(&languages, "English").checked);

        // Surfaces: recognising the shapes and aligning them is the default.
        let surfaces = app.menu_rows(0.0, &["Settings", "Surfaces"]);
        assert_eq!(surfaces.len(), 4);
        assert!(row(&surfaces, "Recognise and align shapes").checked);
        assert!(!row(&surfaces, "Recognise shapes").checked);
        assert!(!row(&surfaces, "Merge flat faces").checked);
        assert!(!row(&surfaces, "One face per triangle").checked);
        app.surfaces = Surfaces::Triangles;
        let surfaces = app.menu_rows(0.0, &["Settings", "Surfaces"]);
        assert!(row(&surfaces, "One face per triangle").checked);
        assert!(!row(&surfaces, "Recognise and align shapes").checked);
        assert!(!row(&surfaces, "Recognise shapes").checked);
        assert!(!row(&surfaces, "Merge flat faces").checked);
    }

    #[test]
    fn the_model_colour_menu_shows_the_colour_in_use_and_the_way_back_to_the_default() {
        let swatch_of = |rows: &[crate::topbar::Row]| row(rows, "Choose a colour...").swatch;
        let (dark_default, light_default) = (
            egui::Color32::from_rgb(0xC2, 0xC9, 0xD9),
            egui::Color32::from_rgb(0x80, 0x8A, 0x9E),
        );
        let mut app = App::default();
        let path = ["Settings", "Model colour"];

        // At first: no choice. The swatch is the colour of the look and the way back is greyed.
        let rows = app.menu_rows(0.0, &path);
        let labels: Vec<_> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Choose a colour...", "Reset to default colour"]);
        assert_eq!(swatch_of(&rows), Some(dark_default));
        assert!(row(&rows, "Choose a colour...").enabled);
        assert!(!row(&rows, "Reset to default colour").enabled);
        assert_eq!(row(&rows, "Reset to default colour").swatch, None);
        // The colour of the default follows the look.
        app.theme = ThemeChoice::Light;
        assert_eq!(swatch_of(&app.menu_rows(0.0, &path)), Some(light_default));

        // A colour chosen is what the swatch shows, in either look, and the way back is open.
        app.model_colour = Some(Rgb::new(255, 136, 0));
        for theme in [ThemeChoice::Light, ThemeChoice::Dark, ThemeChoice::System] {
            app.theme = theme;
            let rows = app.menu_rows(0.0, &path);
            assert_eq!(swatch_of(&rows), Some(egui::Color32::from_rgb(255, 136, 0)));
            assert!(row(&rows, "Reset to default colour").enabled, "{theme:?}");
        }
        // And back: the default again, greyed.
        app.reset_model_colour();
        let rows = app.menu_rows(0.0, &path);
        assert_eq!(swatch_of(&rows), Some(dark_default));
        assert!(!row(&rows, "Reset to default colour").enabled);
    }

    #[test]
    fn open_recent_shows_names_tooltips_and_missing_files() {
        let dir = scratch_dir("recent_rows");
        let there = write_cube(&dir, "there.stl");
        let gone = dir.join("gone.stl");
        let long = write_cube(&dir, &format!("{}.stl", "a-very-long-name-".repeat(5)));
        let mut app = App::default();

        // Nothing yet: one entry that says so and cannot be chosen.
        let rows = app.menu_rows(0.0, &["File", "Open Recent"]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].label, "No recent files");
        assert!(!rows[0].enabled);

        app.recent = vec![there.clone(), gone.clone(), long.clone()];
        let rows = app.menu_rows(0.0, &["File", "Open Recent"]);
        let labels: Vec<_> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(rows.len(), 5, "{labels:?}");
        assert_eq!(rows[0].label, "there.stl");
        assert_eq!(rows[1].label, "gone.stl");
        assert_eq!(rows[3].label, "-");
        assert_eq!(rows[4].label, "Clear menu");
        // The whole path is the tooltip; a file that is gone stays but is greyed.
        assert_eq!(rows[0].hint, Some(there.display().to_string()));
        assert!(rows[0].enabled);
        assert_eq!(rows[1].hint, Some(gone.display().to_string()));
        assert!(!rows[1].enabled);
        assert!(rows[4].enabled);
        // A long name is shortened for the menu, whole in the tooltip.
        assert!(rows[2].label.chars().count() <= 36 && rows[2].label.contains("..."));
        assert_eq!(rows[2].hint, Some(long.display().to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_recent_file_opens_from_the_menu_is_remembered_and_the_list_clears() {
        let dir = scratch_dir("recent_click");
        let there = write_cube(&dir, "there.stl");
        let settings_path = dir.join("settings.txt");
        let size = Vec2::new(1100.0, 720.0);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let mut app = App {
            settings_path: Some(settings_path.clone()),
            recent: vec![dir.join("gone.stl"), there.clone()],
            ..App::default()
        };
        frame(&ctx, &mut app, size, 0.0);
        frame(&ctx, &mut app, size, 0.1);

        // File > Open Recent > there.stl
        let file = probe(&app, "menu_file").center();
        let out = click_in(&ctx, &mut app, size, file, 1.0);
        let recent = texts(&out)
            .into_iter()
            .find(|t| t.2.trim() == "Open Recent")
            .expect("Open Recent is in the File menu")
            .0
            .center();
        let out = click_in(&ctx, &mut app, size, recent, 2.0);
        let entry = texts(&out)
            .into_iter()
            .find(|t| t.2.trim() == "there.stl")
            .expect("the file is listed")
            .0
            .center();
        click_in(&ctx, &mut app, size, entry, 3.0);
        assert!(
            matches!(app.load, LoadState::Loading(_) | LoadState::Loaded(_)),
            "the file is being read"
        );
        wait_for(&ctx, &mut app, size, 4.0, |app| {
            matches!(app.load, LoadState::Loaded(_))
        });
        assert_eq!(app.input.as_deref(), Some(there.as_path()));
        // It moved to the top of the list, and the file has it.
        assert_eq!(app.recent[0], there);
        assert_eq!(Settings::load_from(&settings_path).recent[0], there);

        // File > Open Recent > Clear menu empties it, in the file too.
        let out = click_in(&ctx, &mut app, size, file, 10.0);
        let recent = texts(&out)
            .into_iter()
            .find(|t| t.2.trim() == "Open Recent")
            .unwrap()
            .0
            .center();
        let out = click_in(&ctx, &mut app, size, recent, 11.0);
        let clear = texts(&out)
            .into_iter()
            .find(|t| t.2.trim() == "Clear menu")
            .expect("Clear menu is listed")
            .0
            .center();
        click_in(&ctx, &mut app, size, clear, 12.0);
        assert!(app.recent.is_empty());
        assert!(Settings::load_from(&settings_path).recent.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_surfaces_choice_decides_how_the_faces_are_made() {
        let dir = scratch_dir("surfaces");
        let model_path = write_cube(&dir, "cube.stl");
        let size = Vec2::new(1100.0, 720.0);
        let ctx = context(Theme::Light, Cjk::Chinese);
        for (surfaces, faces, flat) in [
            (Surfaces::Aligned, 6, 6),
            (Surfaces::Shapes, 6, 6),
            (Surfaces::Flat, 6, 6),
            (Surfaces::Triangles, 12, 0),
        ] {
            let model = solidify_core::load(&model_path).unwrap();
            let mut app = App {
                surfaces,
                blockers: export_blockers(&model),
                ..App::default()
            };
            assert!(app.blockers.is_empty(), "the cube can be exported");
            app.load = LoadState::Loaded(Arc::new(model));
            let output = dir.join(format!("cube-{surfaces:?}.step"));
            app.start_convert(&ctx, output.clone(), true);
            wait_for(&ctx, &mut app, size, 0.0, |app| {
                matches!(app.convert, ConvertState::Done(_) | ConvertState::Failed(_))
            });
            let ConvertState::Done(report) = &app.convert else {
                panic!("the conversion failed");
            };
            assert_eq!(
                (report.faces, report.planar_faces),
                (faces, flat),
                "{surfaces:?}"
            );
            // The result card says how many flat faces there are, only if there are.
            let out = frame(&ctx, &mut app, size, 10.0);
            let shown = texts(&out);
            let flat_note = shown.iter().any(|t| t.2.contains("Flat faces: 6"));
            assert_eq!(flat_note, flat == 6, "{surfaces:?}");
            assert_eq!(
                shown.iter().any(|t| t.2.contains("Flat faces")),
                flat > 0,
                "{surfaces:?}"
            );
            // And how far the faces are from the vertices, whichever way they were made
            // (a cube of whole numbers: nothing moved).
            assert!(
                shown
                    .iter()
                    .any(|t| t.2.contains("Deviation: up to 0 mm, mean 0 mm")),
                "{surfaces:?}: {shown:?}"
            );
            assert!(
                text_problems(&out).is_empty(),
                "{surfaces:?}: {:?}",
                text_problems(&out)
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recognising_shapes_makes_a_round_pin_a_cylinder_and_the_card_says_so() {
        let dir = scratch_dir("shapes");
        let model_path = write_binary_stl(&dir, "pin.stl", &pin_triangles(48));
        let size = Vec2::new(1100.0, 720.0);
        let ctx = context(Theme::Light, Cjk::Chinese);
        // (choice, faces, flat faces, cylindrical faces)
        for (surfaces, faces, flat, round) in [
            (Surfaces::Aligned, 3, 2, 1),
            (Surfaces::Shapes, 3, 2, 1),
            (Surfaces::Flat, 50, 50, 0),
            (Surfaces::Triangles, 192, 0, 0),
        ] {
            let model = solidify_core::load(&model_path).unwrap();
            let mut app = App {
                surfaces,
                blockers: export_blockers(&model),
                ..App::default()
            };
            assert!(app.blockers.is_empty(), "the pin can be exported");
            app.load = LoadState::Loaded(Arc::new(model));
            let output = dir.join(format!("pin-{surfaces:?}.step"));
            app.start_convert(&ctx, output.clone(), true);
            wait_for(&ctx, &mut app, size, 0.0, |app| {
                matches!(app.convert, ConvertState::Done(_) | ConvertState::Failed(_))
            });
            let ConvertState::Done(report) = &app.convert else {
                panic!("the conversion failed");
            };
            assert_eq!(
                (report.faces, report.planar_faces, report.curved_faces()),
                (faces, flat, round),
                "{surfaces:?}"
            );
            let text = std::fs::read_to_string(&output).unwrap();
            assert_eq!(
                text.contains("CYLINDRICAL_SURFACE"),
                round > 0,
                "{surfaces:?}"
            );
            // The result card names the curved faces, only if there are.
            let out = frame(&ctx, &mut app, size, 10.0);
            let shown = texts(&out);
            assert_eq!(
                shown.iter().any(|t| t.2.contains("Curved faces: 1")),
                round > 0,
                "{surfaces:?}"
            );
            assert!(
                text_problems(&out).is_empty(),
                "{surfaces:?}: {:?}",
                text_problems(&out)
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn choosing_in_the_settings_menu_changes_and_saves_the_language_and_the_surfaces() {
        let dir = scratch_dir("choose");
        let settings_path = dir.join("settings.txt");
        let size = Vec2::new(1100.0, 720.0);
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let mut app = App {
            settings_path: Some(settings_path.clone()),
            ..App::default()
        };
        frame(&ctx, &mut app, size, 0.0);
        frame(&ctx, &mut app, size, 0.1);
        let settings = probe(&app, "menu_settings").center();

        let mut t0 = 1.0;
        let mut choose = |app: &mut App, parent: &str, entry: &str| {
            let out = click_in(&ctx, app, size, settings, t0);
            let parent = texts(&out)
                .into_iter()
                .find(|t| t.2.trim() == parent)
                .unwrap_or_else(|| panic!("no {parent:?} in the Settings menu"))
                .0
                .center();
            let out = click_in(&ctx, app, size, parent, t0 + 1.0);
            let entry = texts(&out)
                .into_iter()
                .find(|t| t.2.trim() == entry)
                .unwrap_or_else(|| panic!("no {entry:?} in the submenu"))
                .0
                .center();
            click_in(&ctx, app, size, entry, t0 + 2.0);
            t0 += 3.0;
        };

        choose(&mut app, "Surfaces", "One face per triangle");
        assert_eq!(app.surfaces, Surfaces::Triangles);
        assert_eq!(
            Settings::load_from(&settings_path).surfaces,
            Surfaces::Triangles
        );
        // A language with its own font, by its own name.
        choose(&mut app, "Language", "日本語");
        assert_eq!(app.lang, Lang::Japanese);
        assert_eq!(Settings::load_from(&settings_path).language, Lang::Japanese);
        // The menus now speak it: the title is Japanese.
        assert_eq!(
            app.menu_rows(0.0, &["設定"]).len(),
            6,
            "the Settings menu is titled 設定"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Chooses `entry` in the submenu `parent` of Settings, as clicks do, in a window of its own
    /// (egui remembers which submenu was open: the same one twice in a row would close it).
    fn choose_in_a_new_window(app: &mut App, size: Vec2, parent: &str, entry: &str) {
        let ctx = context(Theme::Dark, Cjk::first_for(app.lang));
        frame(&ctx, app, size, 0.0);
        frame(&ctx, app, size, 0.1);
        let settings = probe(app, "menu_settings").center();
        let out = click_in(&ctx, app, size, settings, 1.0);
        // The leftmost: the card of the model colour, when it is open, has the same title.
        let parent = texts(&out)
            .into_iter()
            .filter(|t| t.2.trim() == parent)
            .min_by(|a, b| a.0.left().total_cmp(&b.0.left()))
            .unwrap_or_else(|| panic!("no {parent:?} in the Settings menu"))
            .0
            .center();
        let out = click_in(&ctx, app, size, parent, 2.0);
        let entry = texts(&out)
            .into_iter()
            .find(|t| t.2.trim() == entry)
            .unwrap_or_else(|| panic!("no {entry:?} in the submenu"))
            .0
            .center();
        click_in(&ctx, app, size, entry, 3.0);
    }

    #[test]
    fn choosing_in_the_model_colour_menu_opens_the_card_and_goes_back_to_the_default() {
        let dir = scratch_dir("choose_colour");
        let settings_path = dir.join("settings.txt");
        let size = Vec2::new(1100.0, 720.0);
        let mut app = App {
            settings_path: Some(settings_path.clone()),
            surfaces: Surfaces::Flat,
            ..App::default()
        };

        // Choose a colour... opens the card; chosen again, it closes it.
        assert!(!app.colour_card.open);
        choose_in_a_new_window(&mut app, size, "Model colour", "Choose a colour...");
        assert!(app.colour_card.open);
        choose_in_a_new_window(&mut app, size, "Model colour", "Choose a colour...");
        assert!(!app.colour_card.open);

        // Reset to default colour is greyed while the default is in use: a click changes nothing.
        choose_in_a_new_window(&mut app, size, "Model colour", "Reset to default colour");
        assert_eq!(app.model_colour, None);
        assert!(!settings_path.exists(), "nothing was written");

        // With a colour chosen it forgets it, in the window and in the file; the rest stays.
        app.model_colour = Some(Rgb::new(255, 136, 0));
        app.save_settings();
        let text = std::fs::read_to_string(&settings_path).unwrap();
        assert!(text.contains("model_colour = #FF8800"), "{text}");
        choose_in_a_new_window(&mut app, size, "Model colour", "Reset to default colour");
        assert_eq!(app.model_colour, None);
        let saved = Settings::load_from(&settings_path);
        assert_eq!(saved.model_colour, None);
        assert_eq!(saved.surfaces, Surfaces::Flat);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_menus_and_their_submenus_fit_in_every_language() {
        // The tightest window. A model is loaded and the list of recent files has
        // a short name, a gone file and a very long name.
        let size = Vec2::new(860.0, 560.0);
        let dir = scratch_dir("menus_fit");
        let there = write_cube(&dir, "part.stl");
        let long_name = format!("{}.stl", "a-very-long-file-name-".repeat(6));
        let long = write_cube(&dir, &long_name);
        let recent = vec![there, dir.join("gone.stl"), long];
        let recent_names = [
            "part.stl".to_string(),
            "gone.stl".to_string(),
            shorten(&long_name, 36),
        ];

        let mut failures = Vec::new();
        for &lang in Lang::ALL {
            let export = lang.tf(Msg::MenuExport, &[&OutputFormat::ALL[0].name()]);
            let t = |msg| lang.t(msg).to_string();
            // (what is opened, what must be seen)
            let scenarios: Vec<(&str, &str, Option<String>, Vec<String>)> = vec![
                (
                    "File",
                    "menu_file",
                    None,
                    vec![
                        t(Msg::MenuImport),
                        t(Msg::MenuRecent),
                        export,
                        t(crate::reveal::menu_label(crate::settings::Os::current())),
                        t(Msg::MenuClose),
                        t(Msg::MenuExit),
                    ],
                ),
                (
                    "File > Open Recent",
                    "menu_file",
                    Some(t(Msg::MenuRecent)),
                    recent_names
                        .iter()
                        .cloned()
                        .chain([t(Msg::ClearRecent), t(Msg::MenuRecent)])
                        .collect(),
                ),
                (
                    "Settings",
                    "menu_settings",
                    None,
                    vec![
                        t(Msg::MenuTheme),
                        t(Msg::Language),
                        t(Msg::MenuSurfaces),
                        t(Msg::MenuModelColour),
                        t(Msg::MenuReset),
                    ],
                ),
                (
                    "Settings > Theme",
                    "menu_settings",
                    Some(t(Msg::MenuTheme)),
                    vec![
                        t(Msg::ThemeDark),
                        t(Msg::ThemeLight),
                        t(Msg::ThemeSystem),
                        t(Msg::MenuTheme),
                    ],
                ),
                (
                    "Settings > Language",
                    "menu_settings",
                    Some(t(Msg::Language)),
                    Lang::ALL
                        .iter()
                        .map(|l| l.native_name().to_string())
                        .chain([t(Msg::Language)])
                        .collect(),
                ),
                (
                    "Settings > Surfaces",
                    "menu_settings",
                    Some(t(Msg::MenuSurfaces)),
                    vec![
                        t(Msg::SurfacesShapes),
                        t(Msg::SurfacesMerge),
                        t(Msg::SurfacesTriangles),
                        t(Msg::MenuSurfaces),
                    ],
                ),
                (
                    "Settings > Model colour",
                    "menu_settings",
                    Some(t(Msg::MenuModelColour)),
                    vec![
                        t(Msg::ModelColourChoose),
                        t(Msg::ModelColourReset),
                        t(Msg::MenuModelColour),
                    ],
                ),
            ];
            for (name, target, parent, wanted) in scenarios {
                let mut app = with_model(lang);
                app.recent = recent.clone();
                let ctx = context(Theme::Dark, Cjk::first_for(lang));
                frame(&ctx, &mut app, size, 0.0);
                let before = frame(&ctx, &mut app, size, 0.1);
                let pos = probe(&app, target).center();
                let mut out = click_in(&ctx, &mut app, size, pos, 1.0);
                if let Some(parent) = &parent {
                    let entry = texts(&out)
                        .into_iter()
                        .find(|t| t.2.trim() == parent)
                        .unwrap_or_else(|| panic!("{lang:?} {name}: no {parent:?}"));
                    out = click_in(&ctx, &mut app, size, entry.0.center(), 2.0);
                }
                let added = added_texts(&before, &out);
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                for want in &wanted {
                    match added.iter().find(|t| t.2.trim() == want) {
                        None => failures.push(format!("{lang:?} {name}: {want:?} is not shown")),
                        Some((rect, _, _)) if !screen.contains_rect(*rect) => failures.push(
                            format!("{lang:?} {name}: {want:?} leaves the window: {rect:?}"),
                        ),
                        Some(_) => {}
                    }
                }
                for (i, (a, _, ta)) in added.iter().enumerate() {
                    for (b, _, tb) in &added[i + 1..] {
                        let both = a.intersect(*b);
                        if both.width() > 2.0 && both.height() > 3.0 {
                            failures.push(format!("{lang:?} {name}: {ta:?} overlaps {tb:?}"));
                        }
                    }
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn the_inspector_floats_inside_the_stage_with_the_button_at_its_foot() {
        let ctx = context(Theme::Light, Cjk::Chinese);
        let size = Vec2::new(860.0, 560.0);
        let mut app = with_model(Lang::English);
        for pass in 0..3 {
            frame(&ctx, &mut app, size, pass as f64 * 0.016);
        }
        let probe = |name| app.probes.iter().find(|(n, _)| *n == name).map(|(_, r)| *r);
        let (stage, inspector) = (probe("stage").unwrap(), probe("inspector").unwrap());
        assert!(stage.contains_rect(inspector), "{stage:?} {inspector:?}");
        assert!(inspector.width() <= INSPECTOR_WIDTH + 0.5);
        let button = probe("convert").expect("the Convert button is drawn");
        assert!(inspector.contains_rect(button), "{inspector:?} {button:?}");
        // Under the button there is only the padding and a caption of up to
        // three lines.
        assert!(
            button.bottom() > inspector.bottom() - 100.0,
            "the button is at the foot of the panel: {inspector:?} {button:?}"
        );
        let body = probe("body").expect("the scrolling body is drawn");
        assert!(body.bottom() <= button.top(), "{body:?} {button:?}");
    }

    #[test]
    fn a_dialog_that_cannot_be_shown_is_said_and_a_save_goes_next_to_the_model() {
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let size = Vec2::new(1100.0, 720.0);
        let notice_is = |app: &App, wanted: &str| {
            let text = app.notice.as_ref().map(|n| n.text(Lang::English));
            let wanted = Lang::English.t(match wanted {
                "open" => Msg::NoticeNoOpenDialog,
                _ => Msg::NoticeNoSaveDialog,
            });
            text.as_deref() == Some(wanted)
        };

        // No dialog to choose a model: a notice, no change. (The question of Reset settings
        // is a card of the window and needs no dialog: see `reset_card.rs`.)
        let mut app = App::default();
        app.dialog_done(&ctx, Kind::Open, Outcome::Unavailable);
        assert!(notice_is(&app, "open"));
        assert!(matches!(app.load, LoadState::Idle));
        // A cancelled dialog does nothing, not even a notice.
        app.notice = None;
        app.dialog_done(&ctx, Kind::Open, Outcome::Paths(None));
        app.dialog_done(
            &ctx,
            Kind::Save {
                suggested: "x.step".into(),
            },
            Outcome::Path(None),
        );
        assert!(app.notice.is_none());
        assert!(matches!(app.convert, ConvertState::Idle));

        // No save dialog: the STEP file is written where the dialog would have
        // suggested, and a file that is there is not replaced.
        let dir = scratch_dir("nosave");
        let cube = write_cube(&dir, "cube.stl");
        app.accept(&ctx, cube);
        wait_for(&ctx, &mut app, size, 0.0, |a| {
            matches!(a.load, LoadState::Loaded(_))
        });
        let suggested = dir.join("cube.step");
        let kind = || Kind::Save {
            suggested: suggested.clone(),
        };
        app.dialog_done(&ctx, kind(), Outcome::Unavailable);
        assert!(notice_is(&app, "save"));
        wait_for(&ctx, &mut app, size, 10.0, |a| {
            matches!(a.convert, ConvertState::Done(_))
        });
        assert!(suggested.exists());
        assert_eq!(app.last_save_dir.as_deref(), Some(dir.as_path()));
        app.dialog_done(&ctx, kind(), Outcome::Unavailable);
        wait_for(&ctx, &mut app, size, 20.0, |a| {
            matches!(a.convert, ConvertState::Failed(_))
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn while_a_dialog_is_open_the_window_goes_on_and_ignores_drops() {
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let size = Vec2::new(1100.0, 720.0);
        let dir = scratch_dir("veil");
        let cube = write_cube(&dir, "cube.stl");
        let mut app = App::default();
        let (answer, pending) = dialogs::open_for_tests(Kind::Open);
        app.dialog = Some(pending);

        // It draws (with the veil) and a dropped model is not taken.
        let drop = |input: &mut RawInput| {
            input.dropped_files.push(egui::DroppedFile {
                path: Some(cube.clone()),
                ..Default::default()
            });
        };
        let out = frame_with(&ctx, &mut app, size, 0.0, drop);
        assert!(!out.shapes.is_empty());
        assert!(app.dialog.is_some());
        assert!(matches!(app.load, LoadState::Idle));
        assert!(app.input.is_none());

        // A second dialog is not started on top of the first, and the question of Reset
        // settings is not asked while a dialog has the window's attention.
        app.pick_file(&ctx);
        app.reset_settings();
        assert!(matches!(
            app.dialog.as_ref().map(|d| &d.kind),
            Some(Kind::Open)
        ));
        assert!(!app.reset_card.open);

        // The answer closes it and, for a chosen file, loads it.
        answer
            .send(Outcome::Paths(Some(vec![cube.clone()])))
            .unwrap();
        wait_for(&ctx, &mut app, size, 1.0, |a| {
            matches!(a.load, LoadState::Loaded(_))
        });
        assert!(app.dialog.is_none());
        assert_eq!(app.input.as_deref(), Some(cube.as_path()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_dialog_notices_fit_in_every_language() {
        let mut failures = Vec::new();
        for &lang in Lang::ALL {
            let ctx = context(Theme::Dark, Cjk::first_for(lang));
            for size in [Vec2::new(860.0, 560.0), Vec2::new(1100.0, 720.0)] {
                for notice in [Notice::NoOpenDialog, Notice::NoSaveDialog] {
                    let name = format!("{:?}", std::mem::discriminant(&notice));
                    let mut welcome = App {
                        lang,
                        notice: Some(notice),
                        ..App::default()
                    };
                    let mut loaded = with_model(lang);
                    loaded.notice = Some(match welcome.notice {
                        Some(Notice::NoOpenDialog) => Notice::NoOpenDialog,
                        _ => Notice::NoSaveDialog,
                    });
                    for (state, app) in [("welcome", &mut welcome), ("loaded", &mut loaded)] {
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
    fn pc_mode_follows_the_look_the_desktop_reports() {
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let size = Vec2::new(1100.0, 720.0);
        let mut app = App::default();
        app.set_theme(&ctx, ThemeChoice::System);
        frame(&ctx, &mut app, size, 0.0);
        // winit tells nothing on Linux: egui falls back to dark until it is told.
        assert_eq!(ctx.theme(), Theme::Dark);
        crate::desktop_theme::apply(&ctx, crate::desktop_theme::Look::Light);
        frame(&ctx, &mut app, size, 0.1);
        assert_eq!(ctx.theme(), Theme::Light);
        crate::desktop_theme::apply(&ctx, crate::desktop_theme::Look::Dark);
        frame(&ctx, &mut app, size, 0.2);
        assert_eq!(ctx.theme(), Theme::Dark);
        // The choice of a fixed look is not touched by what the desktop says.
        app.set_theme(&ctx, ThemeChoice::Light);
        crate::desktop_theme::apply(&ctx, crate::desktop_theme::Look::Dark);
        frame(&ctx, &mut app, size, 0.3);
        assert_eq!(ctx.theme(), Theme::Light);
    }

    #[test]
    fn a_model_that_the_system_hands_over_is_taken_like_a_dropped_one() {
        // What Finder, the Dock or `open` give the program on a Mac: any supported
        // format, in any case, and an unsupported file gets its note.
        let ctx = context(Theme::Dark, Cjk::Chinese);
        let size = Vec2::new(1100.0, 720.0);
        let dir = scratch_dir("handed_over");
        let stl = write_cube(&dir, "a.stl");
        let obj = write_obj_cube(&dir, "b.OBJ", 6);
        let threemf = write_3mf_cube(&dir, "c.3mf", "millimeter", 6);
        let mut app = App::default();
        for (path, format) in [
            (&stl, InputFormat::Stl),
            (&obj, InputFormat::Obj),
            (&threemf, InputFormat::ThreeMf),
        ] {
            app.accept_opened(&ctx, vec![path.clone()]);
            assert_eq!(app.input.as_deref(), Some(path.as_path()));
            assert_eq!(app.input_format, format);
            wait_for(&ctx, &mut app, size, 0.0, |a| {
                matches!(a.load, LoadState::Loaded(_))
            });
            assert!(app.notice.is_none(), "{path:?}");
        }

        // Several at once (Finder gives them all in one go) are a queue, in place of
        // the model that was open; one file after it is the model again.
        app.accept_opened(&ctx, vec![stl.clone(), obj.clone()]);
        assert_eq!(app.queue.as_ref().map(|q| q.items.len()), Some(2));
        assert!(app.input.is_none() && matches!(app.load, LoadState::Idle));
        app.accept_opened(&ctx, vec![obj.clone()]);
        assert!(app.queue.is_none());
        assert_eq!(app.input.as_deref(), Some(obj.as_path()));
        wait_for(&ctx, &mut app, size, 10.0, |a| {
            matches!(a.load, LoadState::Loaded(_))
        });
        // A file the program does not read is refused with a note and leaves the model
        // where it was.
        let other = dir.join("d.dxf");
        std::fs::write(&other, "0\nSECTION\n").unwrap();
        app.accept_opened(&ctx, vec![other]);
        assert!(matches!(app.notice, Some(Notice::Unsupported(_))));
        assert_eq!(app.input.as_deref(), Some(obj.as_path()));
        assert!(matches!(app.load, LoadState::Loaded(_)));
        // The note names the formats that are read, all of them.
        let text = app.notice.as_ref().unwrap().text(Lang::English);
        for format in InputFormat::ALL {
            assert!(text.contains(format.name()), "{text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
