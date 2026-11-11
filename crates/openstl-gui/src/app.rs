//! The converter window.
//!
//! Layout: an *Input* zone and an *Output* zone side by side, the 3D preview of
//! the loaded model below them, its validation report in a panel on the right
//! and a *Convert* button at the bottom. Dropping a file anywhere in the window
//! selects the model, dropping a folder selects the destination; clicking a zone
//! opens the native file or folder dialog.
//!
//! Reading and converting run on worker threads so the window never freezes on
//! big models.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use openstl_core::{
    ExportOptions, ExportReport, InputFormat, LengthUnit, LoadedModel, OutputFormat,
    export_blockers, human_size,
};

use crate::drop::{DropKind, classify};
use crate::viewer::Viewer;

const ZONE_HEIGHT: f32 = 84.0;
const OK_COLOR: Color32 = Color32::from_rgb(70, 170, 90);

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
            if let Some(path) = initial {
                app.accept(&cc.egui_ctx, path);
            }
            Ok(Box::new(app))
        }),
    )
}

/// Progress of reading the selected model.
#[derive(Default)]
enum LoadState {
    #[default]
    Idle,
    /// The model, and what stands in the way of exporting it (empty if nothing).
    Loading(Receiver<Result<(LoadedModel, Vec<String>), String>>),
    Loaded(Arc<LoadedModel>),
    Failed(String),
}

/// Progress of the conversion.
#[derive(Default)]
enum ConvertState {
    #[default]
    Idle,
    /// The output file exists: waiting for the user to decide.
    ConfirmOverwrite(PathBuf),
    Running(Receiver<Result<ExportReport, String>>),
    Done(ExportReport),
    Failed(String),
}

struct App {
    input_format: InputFormat,
    output_format: OutputFormat,
    /// What the numbers of the STL mean (an STL has no unit).
    unit: LengthUnit,
    input: Option<PathBuf>,
    output_dir: Option<PathBuf>,
    load: LoadState,
    /// Why the loaded model cannot be exported yet; empty when it can.
    blockers: Vec<String>,
    convert: ConvertState,
    /// Why the last dropped item was ignored.
    notice: Option<String>,
    /// 3D preview of the loaded model.
    viewer: Viewer,
}

impl Default for App {
    fn default() -> Self {
        Self {
            input_format: InputFormat::ALL[0],
            output_format: OutputFormat::ALL[0],
            unit: LengthUnit::default(),
            input: None,
            output_dir: None,
            load: LoadState::Idle,
            blockers: Vec::new(),
            convert: ConvertState::Idle,
            notice: None,
            viewer: Viewer::default(),
        }
    }
}

impl App {
    /// Uses a dropped or picked path as the model (file) or destination (folder).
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
                    openstl_core::load(&path)
                        .map(|model| {
                            let blockers = export_blockers(&model);
                            (model, blockers)
                        })
                        .map_err(|e| e.to_string())
                }));
            }
            DropKind::OutputFolder => {
                self.notice = None;
                self.convert = ConvertState::Idle;
                self.output_dir = Some(path);
            }
            DropKind::Unsupported(reason) => self.notice = Some(reason),
        }
    }

    /// Where the converted file will be written.
    fn output_path(&self) -> Option<PathBuf> {
        let input = self.input.as_deref()?;
        Some(
            self.output_format
                .default_output_path(input, self.output_dir.as_deref()),
        )
    }

    /// The Convert button: asks first when the output file already exists.
    fn request_convert(&mut self, ctx: &egui::Context) {
        match self.output_path() {
            Some(path) if path.exists() => self.convert = ConvertState::ConfirmOverwrite(path),
            Some(_) => self.start_convert(ctx, false),
            None => {}
        }
    }

    fn start_convert(&mut self, ctx: &egui::Context, overwrite: bool) {
        let (LoadState::Loaded(model), Some(output)) = (&self.load, self.output_path()) else {
            return;
        };
        let (model, format) = (Arc::clone(model), self.output_format);
        let options = ExportOptions {
            unit: self.unit,
            overwrite,
        };
        self.convert = ConvertState::Running(spawn(ctx, move || {
            openstl_core::export(&model, format, &output, &options).map_err(|e| e.to_string())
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
                Ok(Err(message)) => self.load = LoadState::Failed(message),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.load = LoadState::Failed("the reader stopped unexpectedly".into());
                }
            }
        }
        if let ConvertState::Running(rx) = &self.convert {
            match rx.try_recv() {
                Ok(Ok(report)) => self.convert = ConvertState::Done(report),
                Ok(Err(message)) => self.convert = ConvertState::Failed(message),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.convert =
                        ConvertState::Failed("the converter stopped unexpectedly".into());
                }
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll();

        // Dropped items: files are models, folders are destinations.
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

        // Highlight the zone a hovering item would go to (both if the OS hides the path).
        let hovered: Vec<Option<PathBuf>> =
            ctx.input(|i| i.raw.hovered_files.iter().map(|f| f.path.clone()).collect());
        let hovers = |wanted: fn(&DropKind) -> bool| {
            hovered.iter().any(|p| match p {
                Some(p) => wanted(&classify(p)),
                None => true,
            })
        };
        let hover_input = hovers(|k| matches!(k, DropKind::Input(_)));
        let hover_output = hovers(|k| matches!(k, DropKind::OutputFolder));

        egui::Panel::top("header").show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.heading("openSTL");
                ui.label(RichText::new("mesh to CAD converter").weak());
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
                ui.colored_label(ui.visuals().warn_fg_color, notice);
                ui.add_space(4.0);
            }
            ui.columns(2, |columns| {
                self.input_zone(&mut columns[0], &ctx, hover_input);
                self.output_zone(&mut columns[1], &ctx, hover_output);
            });
            ui.add_space(8.0);
            self.viewer.show(ui, frame.gl().map(|gl| gl.as_ref()));
        });
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl) = gl {
            self.viewer.destroy(gl);
        }
    }
}

impl App {
    fn input_zone(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, highlight: bool) {
        ui.label(RichText::new("INPUT").strong());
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
                "click to choose another file".to_string(),
            ),
            None => (
                format!("Drop a {} file here", self.input_format),
                "or click to browse".to_string(),
            ),
        };
        let mut response = drop_zone(ui, highlight, &title, &detail);
        if let Some(path) = &self.input {
            response = response.on_hover_text(path.display().to_string());
        }
        if response.clicked() {
            let picked = rfd::FileDialog::new()
                .set_title("Choose a model")
                .add_filter(self.input_format.name(), self.input_format.extensions())
                .pick_file();
            if let Some(path) = picked {
                self.accept(ctx, path);
            }
        }
    }

    fn output_zone(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, highlight: bool) {
        ui.label(RichText::new("OUTPUT").strong());
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("output_format")
                .selected_text(self.output_format.name())
                .show_ui(ui, |ui| {
                    for format in OutputFormat::ALL {
                        ui.selectable_value(&mut self.output_format, *format, format.name());
                    }
                });
            ui.label("units:");
            let before = self.unit;
            egui::ComboBox::from_id_salt("unit")
                .selected_text(self.unit.name())
                .show_ui(ui, |ui| {
                    for unit in LengthUnit::ALL {
                        ui.selectable_value(&mut self.unit, unit, unit.name());
                    }
                })
                .response
                .on_hover_text(
                    "An STL has no unit: say what its numbers mean. They are never scaled; \
                     the unit only tells the CAD tool how to read them.",
                );
            if self.unit != before {
                self.convert = ConvertState::Idle;
            }
        });
        ui.add_space(6.0);

        let (title, detail) = match &self.output_dir {
            Some(dir) => (
                shorten(&file_name(dir), 34),
                "click to choose another folder".to_string(),
            ),
            None => (
                "Drop a folder here".to_string(),
                "or click to choose where to save".to_string(),
            ),
        };
        let mut response = drop_zone(ui, highlight, &title, &detail);
        if let Some(dir) = &self.output_dir {
            response = response.on_hover_text(dir.display().to_string());
        }
        // `&&` short-circuits: the dialog only opens when the zone was clicked.
        if response.clicked()
            && let Some(dir) = rfd::FileDialog::new()
                .set_title("Choose the destination folder")
                .pick_folder()
        {
            self.accept(ctx, dir);
        }

        ui.horizontal(|ui| {
            match self.output_path() {
                Some(path) => {
                    ui.label(
                        RichText::new(format!("Result: {}", shorten(&file_name(&path), 28))).weak(),
                    )
                    .on_hover_text(path.display().to_string());
                }
                None => {
                    ui.label(RichText::new("Saved next to the input file").weak());
                }
            }
            if self.output_dir.is_some() && ui.small_button("reset").clicked() {
                self.output_dir = None;
                self.convert = ConvertState::Idle;
            }
        });
    }

    fn report(&self, ui: &mut egui::Ui) {
        match &self.load {
            LoadState::Idle => {
                ui.label(RichText::new("No model selected yet.").weak());
            }
            LoadState::Loading(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading and checking the model...");
                });
            }
            LoadState::Failed(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            LoadState::Loaded(model) => {
                let kind = model.stl_kind.map_or("", |k| k.name());
                ui.label(RichText::new(format!("{kind} {} model", model.format)).strong());
                ui.monospace(model.report.to_string());
                ui.add_space(4.0);
                for warning in &model.warnings {
                    ui.colored_label(ui.visuals().warn_fg_color, format!("Warning: {warning}"));
                }
                let problems = model.report.problems();
                if problems.is_empty() {
                    ui.colored_label(OK_COLOR, "Valid closed solid.");
                } else {
                    for problem in problems {
                        ui.colored_label(ui.visuals().warn_fg_color, format!("- {problem}"));
                    }
                }
                ui.add_space(6.0);
                ui.label(RichText::new("STEP export").strong());
                if self.blockers.is_empty() {
                    ui.colored_label(OK_COLOR, "Ready: it can be exported as a solid.");
                } else {
                    ui.colored_label(ui.visuals().warn_fg_color, "Not possible yet:");
                    for blocker in &self.blockers {
                        ui.colored_label(ui.visuals().warn_fg_color, format!("- {blocker}"));
                    }
                }
            }
        }
    }

    fn footer(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        /// What the user decided about an existing output file.
        enum Answer {
            Replace,
            Cancel,
        }
        let mut answer = None;
        let mut convert_clicked = false;
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let loaded = matches!(self.load, LoadState::Loaded(_));
                let waiting = matches!(
                    self.convert,
                    ConvertState::Running(_) | ConvertState::ConfirmOverwrite(_)
                );
                let ready = loaded && self.blockers.is_empty() && !waiting;
                let button = egui::Button::new(RichText::new("Convert").size(16.0))
                    .min_size(Vec2::new(140.0, 34.0));
                let mut response = ui.add_enabled(ready, button);
                if loaded && !self.blockers.is_empty() {
                    response = response.on_disabled_hover_text(
                        "This model cannot be exported yet: see the report.",
                    );
                }
                convert_clicked = response.clicked();

                match &self.convert {
                    ConvertState::Idle => {}
                    ConvertState::ConfirmOverwrite(path) => {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!("{} already exists.", file_name(path)),
                        );
                        if ui.button("Replace").clicked() {
                            answer = Some(Answer::Replace);
                        }
                        if ui.button("Cancel").clicked() {
                            answer = Some(Answer::Cancel);
                        }
                    }
                    ConvertState::Running(_) => {
                        ui.spinner();
                        ui.label("Converting...");
                    }
                    ConvertState::Done(report) => {
                        ui.colored_label(
                            OK_COLOR,
                            format!(
                                "Saved {} ({} faces, {})",
                                report.output.display(),
                                report.faces,
                                human_size(report.bytes)
                            ),
                        );
                    }
                    ConvertState::Failed(message) => {
                        ui.colored_label(ui.visuals().error_fg_color, message);
                    }
                }
            });
            if let ConvertState::Done(report) = &self.convert {
                for warning in &report.warnings {
                    ui.colored_label(ui.visuals().warn_fg_color, format!("Note: {warning}"));
                }
            }
        });

        if convert_clicked {
            self.request_convert(ctx);
        }
        match answer {
            Some(Answer::Replace) => self.start_convert(ctx, true),
            Some(Answer::Cancel) => self.convert = ConvertState::Idle,
            None => {}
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
