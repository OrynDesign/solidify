//! The native dialogs (open, save, question), run so that the window does not freeze.
//!
//! `rfd` shows a dialog and returns when it is closed. Called on the UI thread that
//! stops the event loop for as long as the dialog is open. Windows does not mind
//! (its dialog has a message loop of its own, and the window is frozen there as it
//! always was). On Linux a desktop that pings a window and gets no answer for a few
//! seconds offers to kill it. So on Linux and the BSDs the dialog runs on a thread
//! of its own and the window polls for the answer, like it does for reading and
//! converting a model; the window shows a light veil and ignores the pointer while
//! the dialog is open. Everywhere else the dialog runs where it always did and the
//! answer is there when the call returns.
//!
//! `rfd` cannot tell "cancelled" from "there is no dialog at all": without a desktop
//! portal and without `zenity` it logs an error and returns "cancelled". The program
//! installs a logger that notices that error, so the window can say so
//! ([`Outcome::Unavailable`]) instead of doing nothing.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui;

/// Which dialog is open, with what its answer will be used for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Choosing one model or several.
    Open,
    /// Choosing the folder where the results of a queue go.
    Destination,
    /// Choosing where to save the result; `suggested` is where it goes when there is
    /// no dialog to ask.
    Save { suggested: PathBuf },
    /// Asking whether to reset the settings.
    Reset,
    /// Choosing where to save the zip of a report; `suggested` is where it goes when there is
    /// no dialog to ask.
    Bundle { suggested: PathBuf },
    /// Choosing the model that a report attaches (one that is not the open one).
    ReportModel,
}

/// A dialog, ready to be shown.
pub(crate) enum Job {
    Open(rfd::FileDialog),
    Folder(rfd::FileDialog),
    Save(rfd::FileDialog),
    Reset(rfd::MessageDialog),
}

/// How a dialog ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The files chosen to open (one or more), or `None` if the dialog was cancelled.
    Paths(Option<Vec<PathBuf>>),
    /// The file or the folder chosen, or `None` if the dialog was cancelled.
    Path(Option<PathBuf>),
    /// The answer to a question.
    Answer(bool),
    /// The system has no dialog to show (no portal, no `zenity`).
    Unavailable,
}

/// A dialog that is open.
pub(crate) struct Pending {
    pub(crate) kind: Kind,
    answer: Receiver<Outcome>,
}

impl Pending {
    /// The outcome, once there is one.
    pub(crate) fn poll(&self) -> Option<Outcome> {
        match self.answer.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(TryRecvError::Empty) => None,
            // The thread of the dialog ended without an answer.
            Err(TryRecvError::Disconnected) => Some(Outcome::Unavailable),
        }
    }
}

/// A dialog that is open and an answer to send it, for the tests of the window.
#[cfg(test)]
pub(crate) fn open_for_tests(kind: Kind) -> (mpsc::Sender<Outcome>, Pending) {
    let (tx, answer) = mpsc::channel();
    (tx, Pending { kind, answer })
}

/// Set by the logger when `rfd` reports that it could not show a dialog.
static FAILED: AtomicBool = AtomicBool::new(false);

/// Shows the dialog of `job`: on a thread of its own where that is needed (see the
/// top of this file), else right here.
pub(crate) fn start(ctx: &egui::Context, kind: Kind, job: Job) -> Pending {
    let (tx, answer) = mpsc::channel();
    if cfg!(xdg) {
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(run(job));
            ctx.request_repaint();
        });
    } else {
        let _ = tx.send(run(job));
    }
    Pending { kind, answer }
}

fn run(job: Job) -> Outcome {
    FAILED.store(false, Ordering::SeqCst);
    let outcome = match job {
        Job::Open(dialog) => Outcome::Paths(dialog.pick_files()),
        Job::Folder(dialog) => Outcome::Path(dialog.pick_folder()),
        Job::Save(dialog) => Outcome::Path(dialog.save_file()),
        Job::Reset(dialog) => Outcome::Answer(dialog.show() == rfd::MessageDialogResult::Yes),
    };
    judge(outcome, FAILED.load(Ordering::SeqCst))
}

/// A dialog that came back empty-handed after `rfd` reported a failure never
/// opened.
fn judge(outcome: Outcome, failed: bool) -> Outcome {
    match outcome {
        Outcome::Path(None) | Outcome::Paths(None) | Outcome::Answer(false) if failed => {
            Outcome::Unavailable
        }
        other => other,
    }
}

/// Whether a record of the log says that `rfd` could not show a dialog: it tries the
/// desktop portal first and `zenity` after it, and only the failure of `zenity`
/// ("Failed to pick file with zenity: ...", "Failed to open zenity dialog: ...") means
/// that nothing is left. (Its other error, "libdbus-1.so not found", is followed by
/// `zenity`, which may well work.)
#[cfg_attr(not(xdg), allow(dead_code))]
fn is_dialog_failure(level: log::Level, target: &str, message: &str) -> bool {
    level == log::Level::Error && target.starts_with("rfd") && message.contains("zenity")
}

/// Prints the warnings and errors of the libraries (eframe, glutin, rfd...) on the
/// console, where the person who starts the program from a terminal can read them,
/// and remembers a failure of `rfd`.
#[cfg_attr(not(xdg), allow(dead_code))]
struct Diagnostics;

impl log::Log for Diagnostics {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        if is_dialog_failure(record.level(), record.target(), &record.args().to_string()) {
            FAILED.store(true, Ordering::SeqCst);
        }
        eprintln!("openstl-gui: {}: {}", record.target(), record.args());
    }

    fn flush(&self) {}
}

/// Installs the logger. Only the Linux and BSD builds use it: Windows and macOS
/// show their own dialogs, which cannot be missing.
#[cfg(xdg)]
pub(crate) fn install_diagnostics() {
    if log::set_logger(&Diagnostics).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use log::Level;

    #[test]
    fn only_the_failure_of_zenity_means_the_dialog_never_opened() {
        let rfd = "rfd::backend::xdg_desktop_portal";
        assert!(is_dialog_failure(
            Level::Error,
            rfd,
            "Failed to pick file with zenity: No such file or directory (os error 2)"
        ));
        assert!(is_dialog_failure(
            Level::Error,
            rfd,
            "Failed to open zenity dialog: No such file or directory (os error 2)"
        ));
        // The portal is missing but zenity is next: not yet a failure.
        assert!(!is_dialog_failure(
            Level::Error,
            "rfd::backend::xdg_desktop_portal::portal::libdbus",
            "Can't connect to a portal: libdbus-1.so not found"
        ));
        assert!(!is_dialog_failure(
            Level::Warn,
            rfd,
            "Using zenity fallback"
        ));
        assert!(!is_dialog_failure(
            Level::Error,
            "eframe::native::run",
            "zenity"
        ));
    }

    #[test]
    fn an_empty_answer_after_a_failure_is_no_dialog_and_a_real_answer_stays() {
        assert_eq!(judge(Outcome::Path(None), true), Outcome::Unavailable);
        assert_eq!(judge(Outcome::Paths(None), true), Outcome::Unavailable);
        assert_eq!(judge(Outcome::Paths(None), false), Outcome::Paths(None));
        let several = vec![PathBuf::from("/tmp/a.stl"), PathBuf::from("/tmp/b.obj")];
        assert_eq!(
            judge(Outcome::Paths(Some(several.clone())), true),
            Outcome::Paths(Some(several))
        );
        assert_eq!(judge(Outcome::Answer(false), true), Outcome::Unavailable);
        assert_eq!(judge(Outcome::Path(None), false), Outcome::Path(None));
        assert_eq!(judge(Outcome::Answer(false), false), Outcome::Answer(false));
        let file = PathBuf::from("/tmp/a.stl");
        assert_eq!(
            judge(Outcome::Path(Some(file.clone())), true),
            Outcome::Path(Some(file))
        );
        assert_eq!(judge(Outcome::Answer(true), true), Outcome::Answer(true));
    }

    #[test]
    fn a_dialog_whose_thread_vanished_is_reported_as_missing() {
        let (tx, answer) = mpsc::channel::<Outcome>();
        let pending = Pending {
            kind: Kind::Open,
            answer,
        };
        assert_eq!(pending.poll(), None);
        tx.send(Outcome::Paths(None)).unwrap();
        assert_eq!(pending.poll(), Some(Outcome::Paths(None)));
        drop(tx);
        assert_eq!(pending.poll(), Some(Outcome::Unavailable));
    }
}
