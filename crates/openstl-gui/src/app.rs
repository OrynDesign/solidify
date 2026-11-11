//! The converter window.
//!
//! Layout: a header with the language selector, an *Input* zone and an *Output*
//! block (format and units) side by side, the 3D preview of the loaded model
//! below them, its validation report in a panel on the right and a *Convert*
//! button at the bottom. Dropping a file anywhere in the window selects the
//! model, and so does clicking the Input zone. *Convert* opens the native save
//! dialog, where the user chooses the folder and the name of the STEP file.
//!
//! Every text comes from [`crate::i18n`] and is looked up each time the window
//! is drawn, from state that holds data (a [`Notice`], a [`Failure`], the
//! blockers) rather than sentences: changing the language changes every text at
//! once, including those already on screen.
//!
//! Reading and converting run on worker threads so the window never freezes on
//! big models.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Layout, RichText, Sense, Stroke, StrokeKind,
    Vec2,
};
use openstl_core::{
    Blocker, Error, ExportOptions, ExportReport, InputFormat, LengthUnit, LoadedModel, MeshReport,
    OutputFormat, StlKind, export_blockers, format_number, human_size,
};

use crate::drop::{DropKind, classify};
use crate::fonts::{self, Cjk};
use crate::i18n::{Lang, Msg};
use crate::viewer::Viewer;

const ZONE_HEIGHT: f32 = 84.0;
const OK_COLOR: Color32 = Color32::from_rgb(70, 170, 90);
/// Drawn before the language selector, so it can be found in any language.
const LANGUAGE_ICON: &str = "🌐";
/// Tall enough to list every language without scrolling.
const LANGUAGE_LIST_HEIGHT: f32 = 420.0;

/// Opens the window; `initial` pre-selects the input file.
pub fn run(initial: Option<PathBuf>) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("openSTL")
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([860.0, 560.0])
            .with_drag_and_drop(true),
        // The 3D preview needs a depth buffer; multisampling smooths its edges.
        depth_buffer: 24,
        multisampling: 4,
        ..Default::default()
    };
    eframe::run_native(
        "openSTL",
        options,
        Box::new(move |cc| {
            let mut app = App::default();
            cc.egui_ctx
                .set_fonts(fonts::definitions(Cjk::first_for(app.lang)));
            if let Some(path) = initial {
                app.accept(&cc.egui_ctx, path);
            }
            Ok(Box::new(app))
        }),
    )
}

/// Why reading or converting did not work.
enum Failure {
    /// The library could not do it, or refused to.
    Error(Error),
    /// The worker thread ended without an answer.
    WorkerStopped,
}

impl Failure {
    fn text(&self, lang: Lang) -> String {
        match self {
            Failure::Error(error) => lang.error(error),
            Failure::WorkerStopped => lang.t(Msg::ErrWorkerStopped).to_string(),
        }
    }
}

/// Progress of reading the selected model.
#[derive(Default)]
enum LoadState {
    #[default]
    Idle,
    /// The model, and what stands in the way of exporting it (empty if nothing).
    Loading(Receiver<Result<(LoadedModel, Vec<Blocker>), Error>>),
    Loaded(Arc<LoadedModel>),
    Failed(Failure),
}

/// Progress of the conversion.
#[derive(Default)]
enum ConvertState {
    #[default]
    Idle,
    Running(Receiver<Result<ExportReport, Error>>),
    Done(ExportReport),
    Failed(Failure),
}

struct App {
    /// The language of every text of the window.
    lang: Lang,
    input_format: InputFormat,
    output_format: OutputFormat,
    /// What the numbers of the STL mean (an STL has no unit).
    unit: LengthUnit,
    input: Option<PathBuf>,
    /// Folder of the last file saved, where the next save dialog starts.
    last_save_dir: Option<PathBuf>,
    load: LoadState,
    /// Why the loaded model cannot be exported yet; empty when it can.
    blockers: Vec<Blocker>,
    convert: ConvertState,
    /// Why the last dropped item was ignored.
    notice: Option<Notice>,
    /// 3D preview of the loaded model.
    viewer: Viewer,
}

impl Default for App {
    fn default() -> Self {
        Self {
            lang: Lang::default(),
            input_format: InputFormat::ALL[0],
            output_format: OutputFormat::ALL[0],
            unit: LengthUnit::default(),
            input: None,
            last_save_dir: None,
            load: LoadState::Idle,
            blockers: Vec::new(),
            convert: ConvertState::Idle,
            notice: None,
            viewer: Viewer::default(),
        }
    }
}

impl App {
    /// Uses a dropped or picked path as the model to convert.
    fn accept(&mut self, ctx: &egui::Context, path: PathBuf) {
        match classify(&path) {
            DropKind::Input(format) => {
                self.notice = None;
                self.input_format = format;
                self.convert = ConvertState::Idle;
                self.input = Some(path.clone());
                self.viewer.set_model(None);
                self.blockers.clear();
                self.load = LoadState::Loading(spawn(ctx, move || {
                    openstl_core::load(&path).map(|model| {
                        let blockers = export_blockers(&model);
                        (model, blockers)
                    })
                }));
            }
            DropKind::Folder => self.notice = Some(Notice::Folder(file_name(&path))),
            DropKind::Unsupported => self.notice = Some(Notice::Unsupported(file_name(&path))),
        }
    }

    /// Switches every text of the window to `lang`. The CJK fonts are always
    /// loaded; only their order changes, and only between Japanese and the rest.
    fn set_language(&mut self, ctx: &egui::Context, lang: Lang) {
        if Cjk::first_for(lang) != Cjk::first_for(self.lang) {
            // New fonts apply from the next pass: make sure there is one now.
            ctx.set_fonts(fonts::definitions(Cjk::first_for(lang)));
            ctx.request_repaint();
        }
        self.lang = lang;
    }

    /// The Convert button: asks where to save the file and under what name, then
    /// converts. Cancelling the dialog does nothing.
    fn request_convert(&mut self, ctx: &egui::Context) {
        let LoadState::Loaded(model) = &self.load else {
            return;
        };
        let suggested = self.output_format.default_output_path(&model.path, None);
        let start_in = self
            .last_save_dir
            .clone()
            .or_else(|| model.path.parent().map(Path::to_path_buf));

        let mut dialog = rfd::FileDialog::new()
            .set_title(self.lang.t(Msg::SaveDialogTitle))
            .add_filter(
                self.lang.t(Msg::StepFilesFilter),
                self.output_format.extensions(),
            )
            .set_file_name(file_name(&suggested));
        if let Some(dir) = start_in.filter(|d| d.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(chosen) = dialog.save_file() else {
            return;
        };

        // The dialog has already asked about replacing an existing file. If the
        // name had no extension (not every system adds it) one is added, and then
        // the file that results was not confirmed: do not replace it silently.
        let output = self.output_format.ensure_extension(&chosen);
        let confirmed = output == chosen;
        self.last_save_dir = output.parent().map(Path::to_path_buf);
        self.start_convert(ctx, output, confirmed);
    }

    fn start_convert(&mut self, ctx: &egui::Context, output: PathBuf, overwrite: bool) {
        let LoadState::Loaded(model) = &self.load else {
            return;
        };
        let (model, format) = (Arc::clone(model), self.output_format);
        let options = ExportOptions {
            unit: self.unit,
            overwrite,
        };
        self.convert = ConvertState::Running(spawn(ctx, move || {
            openstl_core::export(&model, format, &output, &options)
        }));
    }

    /// Collects the results of finished worker threads.
    fn poll(&mut self) {
        if let LoadState::Loading(rx) = &self.load {
            match rx.try_recv() {
                Ok(Ok((model, blockers))) => {
                    self.blockers = blockers;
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
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll();

        // Dropped files are models.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        for path in dropped {
            self.accept(&ctx, path);
        }

        // Highlight the Input zone for a model being dragged over the window (also
        // when the OS hides the path).
        let hovered: Vec<Option<PathBuf>> =
            ctx.input(|i| i.raw.hovered_files.iter().map(|f| f.path.clone()).collect());
        let hovers = |wanted: fn(&DropKind) -> bool| {
            hovered.iter().any(|p| match p {
                Some(p) => wanted(&classify(p)),
                None => true,
            })
        };
        let hover_input = hovers(|k| matches!(k, DropKind::Input(_)));

        egui::Panel::top("header").show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.heading("openSTL");
                ui.label(RichText::new(self.lang.t(Msg::Subtitle)).weak());
                self.language_selector(ui, &ctx);
            });
            ui.add_space(6.0);
        });

        egui::Panel::bottom("footer").show(ui, |ui| {
            ui.add_space(8.0);
            self.footer(ui, &ctx);
            ui.add_space(8.0);
        });

        egui::Panel::right("report")
            .resizable(true)
            .default_size(290.0)
            .show(ui, |ui| {
                ui.add_space(8.0);
                egui::ScrollArea::vertical().show(ui, |ui| self.report(ui));
            });

        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(notice) = &self.notice {
                ui.colored_label(ui.visuals().warn_fg_color, notice.text(self.lang));
                ui.add_space(4.0);
            }
            ui.columns(2, |columns| {
                self.input_zone(&mut columns[0], &ctx, hover_input);
                self.output_block(&mut columns[1]);
            });
            ui.add_space(8.0);
            self.viewer
                .show(ui, frame.gl().map(|gl| gl.as_ref()), self.lang);
        });
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl) = gl {
            self.viewer.destroy(gl);
        }
    }
}

impl App {
    /// The language selector at the right end of the header. Every language is
    /// named in itself, so it can be found whatever the current one is.
    fn language_selector(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut chosen = self.lang;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Right to left: the selector first, then the icon on its left.
            egui::ComboBox::from_id_salt("language")
                .selected_text(self.lang.native_name())
                .height(LANGUAGE_LIST_HEIGHT)
                .show_ui(ui, |ui| {
                    for &lang in Lang::ALL {
                        ui.selectable_value(&mut chosen, lang, lang.native_name());
                    }
                })
                .response
                .on_hover_text(self.lang.t(Msg::Language));
            ui.label(LANGUAGE_ICON);
        });
        if chosen != self.lang {
            self.set_language(ctx, chosen);
        }
    }

    fn input_zone(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, highlight: bool) {
        let lang = self.lang;
        ui.label(RichText::new(lang.t(Msg::Input)).strong());
        egui::ComboBox::from_id_salt("input_format")
            .selected_text(self.input_format.name())
            .show_ui(ui, |ui| {
                for format in InputFormat::ALL {
                    ui.selectable_value(&mut self.input_format, *format, format.name());
                }
            });
        ui.add_space(6.0);

        let (title, detail) = match &self.input {
            Some(path) => (
                shorten(&file_name(path), 34),
                lang.t(Msg::ClickToChooseAnother).to_string(),
            ),
            None => (
                lang.tf(Msg::DropFileHere, &[&self.input_format]),
                lang.t(Msg::OrClickToBrowse).to_string(),
            ),
        };
        let mut response = drop_zone(ui, highlight, &title, &detail);
        if let Some(path) = &self.input {
            response = response.on_hover_text(path.display().to_string());
        }
        if response.clicked() {
            let picked = rfd::FileDialog::new()
                .set_title(lang.t(Msg::ChooseModelTitle))
                .add_filter(self.input_format.name(), self.input_format.extensions())
                .pick_file();
            if let Some(path) = picked {
                self.accept(ctx, path);
            }
        }
    }

    /// The output format and units. There is nothing to drop here: where the file
    /// goes is chosen when converting.
    fn output_block(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        ui.label(RichText::new(lang.t(Msg::Output)).strong());
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("output_format")
                .selected_text(self.output_format.name())
                .show_ui(ui, |ui| {
                    for format in OutputFormat::ALL {
                        ui.selectable_value(&mut self.output_format, *format, format.name());
                    }
                });
            ui.label(lang.t(Msg::UnitsLabel));
            let before = self.unit;
            egui::ComboBox::from_id_salt("unit")
                .selected_text(lang.unit(self.unit))
                .show_ui(ui, |ui| {
                    for unit in LengthUnit::ALL {
                        ui.selectable_value(&mut self.unit, unit, lang.unit(unit));
                    }
                })
                .response
                .on_hover_text(lang.t(Msg::UnitsHelp));
            if self.unit != before {
                self.convert = ConvertState::Idle;
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new(lang.t(Msg::ChooseWhereToSave)).weak());
    }

    fn report(&self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let warn = ui.visuals().warn_fg_color;
        match &self.load {
            LoadState::Idle => {
                ui.label(RichText::new(lang.t(Msg::NoModelYet)).weak());
            }
            LoadState::Loading(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(lang.t(Msg::ReadingModel));
                });
            }
            LoadState::Failed(failure) => {
                ui.colored_label(ui.visuals().error_fg_color, failure.text(lang));
            }
            LoadState::Loaded(model) => {
                let kind = match model.stl_kind {
                    Some(StlKind::Binary) => lang.t(Msg::BinaryStl),
                    Some(StlKind::Ascii) => lang.t(Msg::AsciiStl),
                    None => model.format.name(),
                };
                ui.label(RichText::new(kind).strong());
                report_table(ui, lang, &model.report);
                ui.add_space(4.0);
                for warning in &model.warnings {
                    let text = lang.tf(Msg::WarningLine, &[&lang.warning(warning)]);
                    ui.colored_label(warn, text);
                }
                let issues = model.report.issues();
                if issues.is_empty() {
                    ui.colored_label(OK_COLOR, lang.t(Msg::ValidClosedSolid));
                } else {
                    for issue in &issues {
                        ui.colored_label(warn, format!("- {}", lang.issue(issue)));
                    }
                }
                ui.add_space(6.0);
                ui.label(RichText::new(lang.t(Msg::StepExport)).strong());
                if self.blockers.is_empty() {
                    ui.colored_label(OK_COLOR, lang.t(Msg::ExportReady));
                } else {
                    ui.colored_label(warn, lang.t(Msg::ExportNotYet));
                    for blocker in &self.blockers {
                        ui.colored_label(warn, format!("- {}", lang.blocker(blocker)));
                    }
                }
            }
        }
    }

    fn footer(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let lang = self.lang;
        let mut convert_clicked = false;
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let loaded = matches!(self.load, LoadState::Loaded(_));
                let running = matches!(self.convert, ConvertState::Running(_));
                let ready = loaded && self.blockers.is_empty() && !running;
                let button = egui::Button::new(RichText::new(lang.t(Msg::Convert)).size(16.0))
                    .min_size(Vec2::new(140.0, 34.0));
                let mut response = ui.add_enabled(ready, button);
                if loaded && !self.blockers.is_empty() {
                    response = response.on_disabled_hover_text(lang.t(Msg::ConvertDisabled));
                }
                convert_clicked = response.clicked();

                match &self.convert {
                    ConvertState::Idle => {}
                    ConvertState::Running(_) => {
                        ui.spinner();
                        ui.label(lang.t(Msg::Converting));
                    }
                    ConvertState::Done(report) => {
                        let text = lang.tf(
                            Msg::SavedTo,
                            &[
                                &report.output.display(),
                                &report.faces,
                                &human_size(report.bytes),
                            ],
                        );
                        ui.colored_label(OK_COLOR, text);
                    }
                    ConvertState::Failed(failure) => {
                        ui.colored_label(ui.visuals().error_fg_color, failure.text(lang));
                    }
                }
            });
            if let ConvertState::Done(report) = &self.convert {
                for warning in &report.warnings {
                    let text = lang.tf(Msg::NoteLine, &[&lang.warning(warning)]);
                    ui.colored_label(ui.visuals().warn_fg_color, text);
                }
            }
        });

        if convert_clicked {
            self.request_convert(ctx);
        }
    }
}

/// The measurements of the model as a table of label and value.
fn report_table(ui: &mut egui::Ui, lang: Lang, report: &MeshReport) {
    let [x, y, z] = report.size();
    let size = format!(
        "{} × {} × {}",
        format_number(x),
        format_number(y),
        format_number(z)
    );
    let yes_no = |value: bool| lang.t(if value { Msg::Yes } else { Msg::No });
    let orientation = lang.t(if report.is_consistently_oriented() {
        Msg::OrientationConsistent
    } else {
        Msg::OrientationInconsistent
    });

    egui::Grid::new("model_report")
        .num_columns(2)
        .spacing([14.0, 4.0])
        .show(ui, |ui| {
            let mut row = |label: Msg, value: &str| {
                ui.label(RichText::new(lang.t(label)).weak());
                ui.label(value);
                ui.end_row();
            };
            row(Msg::RowTriangles, &report.triangles.to_string());
            row(Msg::RowVertices, &report.vertices.to_string());
            row(Msg::RowBoundingBox, &size);
            row(Msg::RowSurfaceArea, &format_number(report.surface_area));
            row(Msg::RowVolume, &format_number(report.signed_volume));
            row(Msg::RowShells, &report.shells.to_string());
            row(Msg::RowWatertight, yes_no(report.is_closed()));
            row(Msg::RowOrientation, orientation);
        });
    ui.label(RichText::new(format!("({})", lang.t(Msg::NoUnitsNote))).weak());
}

/// Why a dropped item was ignored.
enum Notice {
    /// A folder was dropped.
    Folder(String),
    /// A file that is not a supported model was dropped.
    Unsupported(String),
}

impl Notice {
    fn text(&self, lang: Lang) -> String {
        match self {
            Notice::Folder(name) => lang.tf(Msg::NoticeFolder, &[name]),
            Notice::Unsupported(name) => {
                let supported: Vec<_> = InputFormat::ALL.iter().map(|f| f.name()).collect();
                lang.tf(Msg::NoticeUnsupported, &[name, &supported.join(", ")])
            }
        }
    }
}

/// A large clickable rectangle with a title and a hint, highlighted while a
/// suitable item is being dragged over the window.
fn drop_zone(ui: &mut egui::Ui, highlight: bool, title: &str, detail: &str) -> egui::Response {
    let size = Vec2::new(ui.available_width(), ZONE_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let visuals = ui.visuals();
    let active = highlight || response.hovered();
    let accent = visuals.selection.bg_fill;
    let (fill, stroke) = if active {
        (accent.gamma_multiply(0.25), Stroke::new(2.0, accent))
    } else {
        (
            visuals.extreme_bg_color,
            Stroke::new(1.5, visuals.widgets.noninteractive.bg_stroke.color),
        )
    };
    let painter = ui.painter();
    painter.rect(rect, 8.0, fill, stroke, StrokeKind::Inside);
    painter.text(
        rect.center() - Vec2::new(0.0, 12.0),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(18.0),
        visuals.strong_text_color(),
    );
    painter.text(
        rect.center() + Vec2::new(0.0, 14.0),
        Align2::CENTER_CENTER,
        detail,
        FontId::proportional(13.0),
        visuals.weak_text_color(),
    );
    response
}

/// Runs `job` on a new thread and wakes the UI when it finishes.
fn spawn<T: Send + 'static>(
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

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Shortens `text` to at most `max` characters, keeping its start and end.
fn shorten(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let keep = max.saturating_sub(3);
    let head: String = chars[..keep / 2 + keep % 2].iter().collect();
    let tail: String = chars[chars.len() - keep / 2..].iter().collect();
    format!("{head}...{tail}")
}
