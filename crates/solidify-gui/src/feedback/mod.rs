// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Reporting a problem and sending feedback (the Help menu). The design, the format of the
//! report and the privacy rules are in `doc/design/feedback-design.md`.
//!
//! The program does no networking: it writes a report, opens the browser on the project's
//! GitHub *new issue* page with the text in the address, and offers a zip that the person
//! attaches there by hand. What needs no window is in the modules below and is tested on
//! every system; this file holds the state of the window and what it does with the
//! application, and `view.rs` draws it.
//!
//! | Module | What it does |
//! |---|---|
//! | `destination` | the one place that knows where a report goes, and the limits |
//! | `scrub` | replaces file paths in a text, and says whether a text holds one |
//! | `report` | the text of the report, its machine-readable block and its title |
//! | `url` | percent-encoding and the address that is under the budget |
//! | `sysinfo` | the operating system, read with the standard library only |
//! | `bundle` | which files go in the zip and writing it |
//! | `view` | the card |
//!
//! **What is remembered.** The text of the person lives in memory until the program ends
//! (closing the card by mistake does not lose it, and neither does opening the issue page: a
//! person who has to sign in opens it again; there is a button to clear it); the kind, the
//! ticks and the choice of a file are reset every time the card opens; nothing goes to
//! `settings.txt` or to any other file but the zip that the person saves.
//!
//! **What is worked out, and when.** The report, its address, the check for paths and for
//! letters that the fonts cannot draw, and the sizes of the files that could be attached are
//! kept in the state of the card and made again only when what they come from changes (the
//! text, a tick, the model, the result, the language) or when the person acts: a frame of the
//! card does no disk access and no work on the text that it did not do the frame before.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui;
use solidify_core::Error;

use crate::app::{App, ConvertState, Failure, LoadState, spawn};
use crate::dialogs::{Job, Outcome};
use crate::drop::dialog_filter_list;
use crate::i18n::Msg;

pub(crate) mod bundle;
pub(crate) mod destination;
pub(crate) mod report;
pub(crate) mod scrub;
pub(crate) mod sysinfo;
#[cfg(test)]
mod testdir;
pub(crate) mod url;
mod view;

use bundle::BundleError;
use report::{
    Graphics, InputType, Kind, ModelFacts, OutputType, ReportInput, ResultDone, ResultFacts,
    Technical, UnitFact,
};
use sysinfo::SystemInfo;
use view::{Derived, Sources, SourcesKey};

/// Which page of the card is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    /// The fields.
    #[default]
    Form,
    /// What would leave the computer.
    Preview,
}

/// The lookup of the operating system (once per run, on a thread of its own).
#[derive(Default)]
pub(crate) enum Detect {
    #[default]
    NotStarted,
    Running(Receiver<SystemInfo>),
    Done(SystemInfo),
}

/// What the person last did, shown at the foot of the card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Note {
    /// Nothing: the promise that the program sends nothing is shown.
    #[default]
    None,
    /// The report was copied (its size in bytes).
    Copied(usize),
    /// The issue page was sent to the browser; whether the report was cut.
    Opened { cut: bool },
    /// The zip is being written.
    Saving,
    /// The zip is written.
    Saved {
        path: PathBuf,
        bytes: u64,
        /// There was no dialog to ask where, so it went next to the model.
        no_dialog: bool,
    },
    /// The zip could not be written (what the system said, with no path).
    SaveFailed(String),
}

/// What a thread that writes the zip says when it ends.
pub(crate) struct Saved {
    path: PathBuf,
    result: Result<u64, BundleError>,
    no_dialog: bool,
}

/// The window of the Help menu.
pub(crate) struct Feedback {
    /// Whether the card is on screen.
    pub(crate) open: bool,
    /// What the report is about.
    pub(crate) kind: Kind,
    /// Which page is shown.
    pub(crate) page: Page,
    /// What the person wrote: kept until the program ends.
    pub(crate) text: String,
    /// The type of the model; follows the open model until the person chooses one.
    pub(crate) input: InputType,
    pub(crate) input_edited: bool,
    /// The type of the result.
    pub(crate) output: OutputType,
    /// The operating system line; filled in when the lookup ends, unless it was typed.
    pub(crate) system: String,
    pub(crate) system_edited: bool,
    /// Whether the technical details are in the report (on by default).
    pub(crate) technical: bool,
    /// Whether the model and the result go in the zip (off by default, reset at every opening).
    pub(crate) attach_model: bool,
    pub(crate) attach_result: bool,
    /// A model that is not the open one, chosen with "Choose a file...".
    pub(crate) chosen_file: Option<PathBuf>,
    /// What OpenGL says about itself, read once.
    pub(crate) graphics: Option<Graphics>,
    pub(crate) detect: Detect,
    /// The zip being written.
    pub(crate) saving: Option<Receiver<Saved>>,
    /// What the person last did.
    pub(crate) note: Note,
    /// The text box takes the keyboard when the card opens (and after Clear).
    pub(crate) focus_text: bool,
    /// What was worked out from the state (see the module's note), until it changes.
    pub(crate) derived: Option<Derived>,
    /// The files that could be attached, and what they were read for.
    pub(crate) sources: Option<(SourcesKey, Sources)>,
    /// How many times each of the two was made (the tests count them: a frame must not).
    pub(crate) made: Made,
}

/// How often the card worked something out, for the tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Made {
    /// The report, its address and what is checked in the text.
    pub(crate) reports: u32,
    /// The sizes of the files, asked of the disk.
    pub(crate) files: u32,
}

impl Default for Feedback {
    fn default() -> Self {
        Self {
            open: false,
            kind: Kind::Problem,
            page: Page::Form,
            text: String::new(),
            input: InputType::Other,
            input_edited: false,
            output: OutputType::Format(solidify_core::OutputFormat::ALL[0]),
            system: String::new(),
            system_edited: false,
            technical: true,
            attach_model: false,
            attach_result: false,
            chosen_file: None,
            graphics: None,
            detect: Detect::NotStarted,
            saving: None,
            note: Note::None,
            focus_text: false,
            derived: None,
            sources: None,
            made: Made::default(),
        }
    }
}

impl Feedback {
    /// Reads what OpenGL says about itself, once, when there is a context.
    pub(crate) fn read_graphics(&mut self, gl: &eframe::glow::Context) {
        if self.graphics.is_none() {
            let [vendor, renderer, version] = crate::viewer::gl_strings(gl);
            self.graphics = Some(Graphics {
                vendor,
                renderer,
                version,
            });
        }
    }

    /// Collects what the threads say: the operating system, and the zip.
    pub(crate) fn poll(&mut self) {
        if let Detect::Running(rx) = &self.detect {
            let found = match rx.try_recv() {
                Ok(info) => Some(info),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(SystemInfo::unknown()),
            };
            if let Some(info) = found {
                self.detect = Detect::Done(info);
                self.fill_system();
            }
        }
        if let Some(rx) = &self.saving {
            let done = match rx.try_recv() {
                Ok(done) => Some(done),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Saved {
                    path: PathBuf::new(),
                    result: Err(BundleError::Write("the writing thread stopped".into())),
                    no_dialog: false,
                }),
            };
            if let Some(done) = done {
                self.saving = None;
                self.note = match done.result {
                    Ok(bytes) => Note::Saved {
                        path: done.path,
                        bytes,
                        no_dialog: done.no_dialog,
                    },
                    Err(error) => Note::SaveFailed(error.to_string()),
                };
            }
        }
    }

    /// Puts what the lookup found in the operating system line, unless the person has
    /// written there.
    fn fill_system(&mut self) {
        if let Detect::Done(info) = &self.detect
            && !self.system_edited
            && self.system.trim().is_empty()
        {
            self.system = info.text.clone();
        }
    }
}

/// The version of the program for a report: `0.1.0 (ab12cd3)`, `0.1.0 (ab12cd3-dirty)` for a
/// build with changes that are not committed, or just `0.1.0` when the commit is not known
/// (`build.rs` runs `git`; a build from a tarball has none).
pub(crate) fn program_version() -> String {
    version_line(env!("CARGO_PKG_VERSION"), env!("SOLIDIFY_GIT"))
}

fn version_line(version: &str, commit: &str) -> String {
    if commit.is_empty() || commit == "unknown" {
        version.to_string()
    } else {
        format!("{version} ({commit})")
    }
}

/// What an error says in the report: only its kind, for the ones that carry a path; for a
/// file that is not valid, what the reader says without the words of the file that it quotes
/// (`invalid number `...``): a name, a part of a package or an address in the model is not
/// the maintainer's business and may be somebody's.
fn error_text(error: &Error) -> String {
    match error {
        Error::Io { source, .. } => format!("a file could not be read or written: {source}"),
        Error::OutputExists(_) => "the output file exists".to_string(),
        Error::OutputIsInput(_) => "the output would replace the model".to_string(),
        Error::InvalidFile { format, detail } => {
            Error::invalid(*format, scrub::redact_quoted(detail)).to_string()
        }
        Error::UnsupportedFeature { format, feature } => Error::UnsupportedFeature {
            format: *format,
            feature: scrub::redact_quoted(feature),
        }
        .to_string(),
        // The text after the last dot of the name of the file.
        Error::UnsupportedFormat(_) => "unsupported format".to_string(),
        other => other.to_string(),
    }
}

fn failure_text(failure: &Failure) -> String {
    match failure {
        Failure::Error(error) => error_text(error),
        Failure::WorkerStopped => "the worker thread stopped without an answer".to_string(),
    }
}

impl App {
    /// Help > Report a problem... and Help > Send a request or feedback...: opens the card
    /// with `kind` selected. The ticks, the choice of a file and the last action start over;
    /// the text, the operating system line and the lookup stay.
    pub(crate) fn open_feedback(&mut self, ctx: &egui::Context, kind: Kind) {
        // With no model open the type is not known: "Other / not sure" says so, and a
        // default of STL would be taken for an answer.
        let input = self
            .model_path(None)
            .map_or(InputType::Other, |path| InputType::from_path(&path));
        let output = OutputType::Format(self.output_format);
        let fb = &mut self.feedback;
        fb.open = true;
        fb.kind = kind;
        fb.page = Page::Form;
        fb.technical = true;
        fb.attach_model = false;
        fb.attach_result = false;
        fb.chosen_file = None;
        fb.input = input;
        fb.input_edited = false;
        fb.output = output;
        fb.note = Note::None;
        fb.focus_text = true;
        // What was worked out is made again for this opening (the files may have changed).
        fb.derived = None;
        fb.sources = None;
        if matches!(fb.detect, Detect::NotStarted) {
            fb.detect = Detect::Running(spawn(ctx, sysinfo::detect));
        }
        fb.fill_system();
    }

    /// The model that a report is about: the one that was chosen, else the open one, else
    /// the one that was being read or failed to be (`App::input`).
    pub(crate) fn model_path(&self, chosen: Option<&Path>) -> Option<PathBuf> {
        chosen.map(Path::to_path_buf).or_else(|| match &self.load {
            LoadState::Loaded(model) => Some(model.path.clone()),
            _ => self.input.clone(),
        })
    }

    /// The file the last conversion wrote.
    pub(crate) fn result_path(&self) -> Option<PathBuf> {
        match &self.convert {
            ConvertState::Done(report) => Some(report.output.clone()),
            _ => None,
        }
    }

    /// Whether what a report says of "the model" is the open one: no file was chosen, or the
    /// one that was is the open model itself. The result and the numbers of the last
    /// conversion belong to the open model and to no other.
    pub(crate) fn chosen_is_open_model(&self, chosen: Option<&Path>) -> bool {
        chosen.is_none_or(|chosen| self.model_path(None).as_deref() == Some(chosen))
    }

    /// The result that a report may attach for the model it is about: the last conversion's,
    /// when that model is the open one.
    pub(crate) fn result_path_for(&self, chosen: Option<&Path>) -> Option<PathBuf> {
        if self.chosen_is_open_model(chosen) {
            self.result_path()
        } else {
            None
        }
    }

    /// What `Sources` are read for.
    pub(crate) fn sources_key(&self, fb: &Feedback) -> SourcesKey {
        let chosen = fb.chosen_file.as_deref();
        (self.model_path(chosen), self.result_path_for(chosen))
    }

    /// Everything of the report that the window knows. `fb` is the state of the card,
    /// `scale` the display scale and `sources` what could be attached (the disk is not asked
    /// here: this is made at every frame).
    pub(crate) fn report_input(&self, fb: &Feedback, scale: f32, sources: &Sources) -> ReportInput {
        let problem = fb.kind == Kind::Problem;
        let own = self.chosen_is_open_model(fb.chosen_file.as_deref());
        let loaded = match &self.load {
            LoadState::Loaded(model) if own => Some(model),
            _ => None,
        };
        let technical = (problem && fb.technical).then(|| Technical {
            language: self.lang.code().to_string(),
            surfaces: Some(self.surfaces),
            unit: Some(UnitFact {
                unit: self.unit,
                declared_by_file: self.unit_from_file,
            }),
            scale: Some(scale),
            model: loaded.map(|model| ModelFacts::of(model)),
            read_error: match &self.load {
                LoadState::Failed(failure) if own => Some(failure_text(failure)),
                _ => None,
            },
            blockers: if own && loaded.is_some() {
                self.blockers.iter().map(ToString::to_string).collect()
            } else {
                Vec::new()
            },
            notices: loaded
                .map(|model| model.warnings.iter().map(ToString::to_string).collect())
                .unwrap_or_default(),
            result: match &self.convert {
                _ if !own => ResultFacts::None,
                ConvertState::Done(report) => ResultFacts::Done(ResultDone::of(report, self.unit)),
                ConvertState::Failed(failure) => ResultFacts::Failed(failure_text(failure)),
                _ => ResultFacts::None,
            },
            system_details: match &fb.detect {
                Detect::Done(info) => info.details.clone(),
                _ => Vec::new(),
            },
            graphics: fb.graphics.clone(),
        });
        ReportInput {
            kind: fb.kind,
            text: fb.text.clone(),
            input: problem.then_some(fb.input),
            output: problem.then_some(fb.output),
            system: fb.system.clone(),
            version: program_version(),
            os: std::env::consts::OS.to_string(),
            technical,
            model_attached: problem && fb.attach_model && sources.model_usable(),
            result_attached: problem && fb.attach_result && sources.result_usable(),
        }
    }

    /// "Save bundle...": asks where to save the zip.
    pub(crate) fn request_bundle(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() || self.feedback.saving.is_some() {
            return;
        }
        let name = bundle::file_name_now();
        let model = self.model_path(self.feedback.chosen_file.as_deref());
        let folder = self
            .last_save_dir
            .clone()
            .or_else(|| {
                model
                    .as_deref()
                    .and_then(Path::parent)
                    .map(Path::to_path_buf)
            })
            .filter(|folder| folder.is_dir());
        let suggested = folder.clone().unwrap_or_default().join(&name);
        let mut dialog = rfd::FileDialog::new()
            .set_title(self.lang.t(Msg::FbSaveDialogTitle))
            .add_filter(
                self.lang.t(Msg::FbZipFilter),
                &crate::drop::dialog_extensions(&["zip"]),
            )
            .set_file_name(name);
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        self.begin_dialog(
            ctx,
            crate::dialogs::Kind::Bundle { suggested },
            Job::Save(dialog),
        );
    }

    /// The answer of the save dialog (`chosen`, or `suggested` when there was no dialog).
    pub(crate) fn bundle_dialog_done(
        &mut self,
        ctx: &egui::Context,
        outcome: Outcome,
        suggested: PathBuf,
    ) {
        let (path, no_dialog, confirmed) = match outcome {
            Outcome::Path(Some(chosen)) => {
                // The dialog asked about replacing a file; a name it did not see (no
                // extension: one is added) was not asked about.
                let named = chosen.extension().is_some();
                let path = if named {
                    chosen.clone()
                } else {
                    let mut with = chosen.into_os_string();
                    with.push(".zip");
                    PathBuf::from(with)
                };
                (path, false, named)
            }
            Outcome::Unavailable => (suggested, true, false),
            _ => return,
        };
        // An action: the files are looked at again, and the report is made from the state as it
        // is now (what was written in the box while the dialog was open is in it).
        let key = self.sources_key(&self.feedback);
        let sources = Sources::read(key.clone());
        self.feedback.made.files += 1;
        self.feedback.sources = None;
        let input = self.report_input(&self.feedback, ctx.pixels_per_point(), &sources);
        let text = report::render(&input).text;
        let (model_path, result_path) = key;
        // The zip is never written over the model or the result (the dialog asked about
        // replacing a file, which is not the same as losing one of these).
        if let Some(what) =
            bundle::would_replace(&path, model_path.as_deref(), result_path.as_deref())
        {
            self.feedback.note = Note::SaveFailed(BundleError::WouldReplace { what }.to_string());
            return;
        }
        let model = input.model_attached.then_some(model_path).flatten();
        let result = input.result_attached.then_some(result_path).flatten();
        self.feedback.note = Note::Saving;
        self.feedback.saving = Some(spawn(ctx, move || {
            let result = bundle::save(&path, &text, model.as_deref(), result.as_deref(), confirmed);
            Saved {
                path,
                result,
                no_dialog,
            }
        }));
    }

    /// "Choose a file...": asks for the model that the report attaches.
    pub(crate) fn request_report_model(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() {
            return;
        }
        let mut dialog = rfd::FileDialog::new().set_title(self.lang.t(Msg::ChooseModelTitle));
        for (name, extensions) in dialog_filter_list(self.input_format) {
            dialog = dialog.add_filter(name, &extensions);
        }
        self.begin_dialog(ctx, crate::dialogs::Kind::ReportModel, Job::Open(dialog));
    }

    /// The answer of the dialog that chooses a model: the first file.
    pub(crate) fn report_model_chosen(&mut self, paths: Vec<PathBuf>) {
        if let Some(path) = paths.into_iter().next() {
            let fb = &mut self.feedback;
            if !fb.input_edited {
                fb.input = InputType::from_path(&path);
            }
            fb.chosen_file = Some(path);
            fb.attach_model = false;
            fb.attach_result = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use solidify_core::InputFormat;

    #[test]
    fn the_version_names_the_commit_when_it_is_known() {
        assert_eq!(version_line("0.1.0", "ab12cd3"), "0.1.0 (ab12cd3)");
        assert_eq!(
            version_line("0.1.0", "ab12cd3-dirty"),
            "0.1.0 (ab12cd3-dirty)"
        );
        assert_eq!(version_line("0.1.0", "unknown"), "0.1.0");
        assert_eq!(version_line("0.1.0", ""), "0.1.0");
        // This build: the crate's version first, whatever git said.
        assert!(program_version().starts_with(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn an_error_that_carries_a_path_is_told_by_its_kind() {
        let io = Error::io(
            "/home/jane/secret.stl",
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        );
        let text = error_text(&io);
        assert!(
            text.starts_with("a file could not be read or written: "),
            "{text}"
        );
        assert!(!text.contains("jane") && !text.contains("secret"), "{text}");
        assert_eq!(
            error_text(&Error::OutputExists("/home/jane/out.step".into())),
            "the output file exists"
        );
        assert_eq!(
            error_text(&Error::OutputIsInput("C:\\Users\\jane\\a.stl".into())),
            "the output would replace the model"
        );
        // The others have no path.
        let invalid = Error::invalid(InputFormat::Obj, "line 3: not a number");
        assert_eq!(error_text(&invalid), invalid.to_string());
        assert_eq!(
            failure_text(&Failure::WorkerStopped),
            "the worker thread stopped without an answer"
        );
    }

    #[test]
    fn the_state_starts_closed_and_off() {
        let fb = Feedback::default();
        assert!(!fb.open);
        assert!(fb.technical, "the technical details are on by default");
        assert!(!fb.attach_model && !fb.attach_result && fb.chosen_file.is_none());
        assert_eq!(fb.kind, Kind::Problem);
        assert_eq!(fb.page, Page::Form);
        assert!(fb.text.is_empty() && fb.system.is_empty());
        assert_eq!(fb.note, Note::None);
    }

    #[test]
    fn the_promises_of_the_card_say_what_the_program_does() {
        use super::destination::ATTACHMENT_LIMIT;
        let en = |msg| Lang::English.t(msg);
        // What reaches GitHub, and when: the whole text, in the address, as the page opens.
        let nothing = en(Msg::FbNothingSent);
        for phrase in [
            "opening the issue page puts the whole text in the address",
            "GitHub receives it as soon as the page opens",
            "even if you never press Submit",
            "To keep it private until you decide, use Copy report",
            "You need a GitHub account",
        ] {
            assert!(nothing.contains(phrase), "{phrase:?} is not in {nothing:?}");
        }
        assert!(
            nothing.contains(en(Msg::FbCopy)),
            "it names the button as the button says it"
        );
        // The rest of what is said before and after.
        let public = en(Msg::FbPublic);
        assert!(
            public.contains("GitHub") && public.contains("public"),
            "{public}"
        );
        assert!(public.contains("anyone can download"), "{public}");
        let as_is = en(Msg::FbCopiedAsIs);
        assert!(
            as_is.contains("copied as it is") && as_is.contains("names"),
            "{as_is}"
        );
        let any = en(Msg::FbAnyLanguage);
        assert!(
            any.contains("private data") && any.contains("preview"),
            "{any}"
        );
        let intro = en(Msg::FbPreviewIntro);
        assert!(
            intro.contains("everything") && intro.contains("leave your computer"),
            "{intro}"
        );
        let opened = en(Msg::FbOpened);
        assert!(
            opened.contains("If GitHub asks you to sign in, press the button again afterwards"),
            "{opened}"
        );
        assert!(opened.contains("open this address yourself"), "{opened}");
        let cut = en(Msg::FbCutNote);
        assert!(cut.contains("clipboard") && cut.contains("paste"), "{cut}");
        let over = en(Msg::FbOverLimit);
        assert!(over.contains("25 MB") && over.contains("GitHub"), "{over}");
        assert_eq!(ATTACHMENT_LIMIT, 25 * 1024 * 1024);
        // In every language: the promise names GitHub, the button of GitHub and the button of
        // the card (the placeholders of every text are checked by the tests of the texts).
        for &lang in Lang::ALL {
            let said = lang.t(Msg::FbNothingSent);
            assert!(
                said.contains("GitHub") && said.contains("Submit"),
                "{lang:?}: {said}"
            );
            assert!(said.contains(lang.t(Msg::FbCopy)), "{lang:?}: {said}");
            assert!(lang.t(Msg::FbOpened).contains("GitHub"), "{lang:?}");
            assert!(lang.t(Msg::FbPublic).contains("GitHub"), "{lang:?}");
        }
    }

    /// What `load` says of a file that cannot be read, in the words of the report.
    fn said_of(dir: &std::path::Path, name: &str, bytes: &[u8]) -> (String, String) {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let Err(error) = solidify_core::load(&path) else {
            panic!("{name} is not valid");
        };
        (error.to_string(), error_text(&error))
    }

    #[test]
    fn what_a_reader_says_of_a_file_that_it_cannot_read_has_none_of_the_words_of_the_file() {
        use solidify_core::zipwrite::{ZipEntry, ZipTime, write_zip};
        let dir = testdir::TempDir::new("reader_errors");
        let types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>";
        let rels = |target: &str| {
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"{target}\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>"
            )
        };
        // A 3MF whose package has no part of the name that it points to.
        let missing_part = write_zip(
            &[
                ZipEntry::new("[Content_Types].xml", types),
                ZipEntry::new("_rels/.rels", rels("/3D/SECRETNAME_in_file.model")),
            ],
            ZipTime::EARLIEST,
        )
        .unwrap();
        // A 3MF whose model asks for an extension by an address of its own.
        let model = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><model unit=\"millimeter\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\" xmlns:x=\"http://secret.example.org/SECRETNAME_in_file\" requiredextensions=\"x\"><resources/><build/></model>";
        let extension = write_zip(
            &[
                ZipEntry::new("[Content_Types].xml", types),
                ZipEntry::new("_rels/.rels", rels("/3D/3dmodel.model")),
                ZipEntry::new("3D/3dmodel.model", model),
            ],
            ZipTime::EARLIEST,
        )
        .unwrap();
        let cases = [
            // An ASCII STL with a word where a number goes.
            said_of(
                &dir,
                "ascii.stl",
                b"solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 SECRETNAME_in_file 0\n\
                  vertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid x\n",
            ),
            // An OBJ with a word as the index of a corner.
            said_of(
                &dir,
                "word.obj",
                b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 SECRETNAME_in_file\n",
            ),
            // A PLY with a type that is not one, and one with a made-up element that ends too soon.
            said_of(
                &dir,
                "type.ply",
                b"ply\nformat ascii 1.0\nelement vertex 1\nproperty SECRETNAME_in_file x\nend_header\n0\n",
            ),
            said_of(
                &dir,
                "element.ply",
                b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\n\
                  property float z\nelement face 1\nproperty list uchar int vertex_indices\n\
                  element SECRETNAME_in_file 2\nproperty float height\nend_header\n\
                  0 0 0\n1 0 0\n0 1 0\n3 0 1 2\n1.5\n",
            ),
            said_of(&dir, "part.3mf", &missing_part),
            said_of(&dir, "extension.3mf", &extension),
        ];
        for (raw, redacted) in &cases {
            // The test is not empty: the reader does say the word of the file...
            assert!(
                raw.contains("SECRETNAME_in_file") || raw.contains("secret.example.org"),
                "{raw}"
            );
            // ...and the report does not, and still says what is wrong.
            assert!(
                !redacted.contains("SECRET") && !redacted.contains("secret"),
                "{redacted}"
            );
            assert!(
                redacted.starts_with("invalid ") || redacted.starts_with("this "),
                "{redacted}"
            );
        }
        assert_eq!(cases[0].1, "invalid STL file: line 4: invalid number `...`");
        assert_eq!(
            cases[1].1,
            "invalid OBJ file: line 4: `...` is not a vertex index"
        );
        assert_eq!(
            cases[2].1,
            "invalid PLY file: line 4: `...` is not a PLY number type"
        );
        assert!(cases[3].1.contains("in an element 1 ("), "{}", cases[3].1);
        assert_eq!(
            cases[4].1,
            "invalid 3MF file: the package has no part `...`"
        );
        // The whole text of what a person's file cannot do is in the report, too: through the
        // same function as the technical lines.
        assert_eq!(
            error_text(&Error::UnsupportedFormat("SECRETNAME".into())),
            "unsupported format"
        );
    }
}
