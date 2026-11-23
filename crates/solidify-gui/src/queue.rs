// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The queue: what the window does when several models, or a folder, are dropped.
//!
//! One file is what it always was (it opens in the 3D view). Several files, or a
//! folder with several models, open a list of rows in place of the drop area. The
//! person chooses where the results go and the unit of the files that declare none,
//! then *Convert all* hands the list to `solidify_core::batch`, the engine that the
//! command line uses too: a few worker threads, a memory budget, every file on its
//! own, a failure never stops the others. The window's thread only draws and polls
//! the events that the workers send, so a batch never freezes it.
//!
//! This file has no drawing code: the state of the queue and what moves it are here,
//! and `queue_view.rs` draws it. Everything is tested without a window (the tests
//! convert real files), except the few lines that wake the window up.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use solidify_core::LengthUnit;
use solidify_core::batch::{
    self, Entry, Event, FileResult, Input, Options, Selection, Verdict, Workers,
};

use crate::app::{App, ConvertState, LoadState, Notice, file_name};
use crate::dialogs::{Job, Kind};
use crate::drop::{DropKind, classify, unit_after_reading};
use crate::i18n::Msg;
use crate::settings::Surfaces;

/// Why a row is not converted, from the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Skip {
    /// Not a file that Solidify reads (or not a file at all).
    NotAModel,
}

/// Where a row is.
#[derive(Debug, Clone)]
pub(crate) enum State {
    /// Not started.
    Waiting,
    /// A worker has it.
    Converting,
    /// Ended: converted, refused, not converted because its result exists, or
    /// cancelled before it started.
    Done(Box<FileResult>),
    /// Never going to be converted.
    Skipped(Skip),
    /// The worker that had it ended without an answer.
    Stopped,
}

/// A row: a model and where it is.
#[derive(Debug, Clone)]
pub(crate) struct Item {
    pub(crate) path: PathBuf,
    pub(crate) state: State,
}

/// What was dropped, as rows.
#[derive(Debug, Default)]
pub(crate) struct Gathered {
    /// The rows, in the order given (the models of a folder sorted by name), each
    /// file once.
    pub(crate) items: Vec<Item>,
    /// The folders that hold no model.
    pub(crate) empty_folders: Vec<PathBuf>,
}

impl Gathered {
    /// The rows that are models.
    pub(crate) fn models(&self) -> impl Iterator<Item = &Item> {
        self.items
            .iter()
            .filter(|item| !matches!(item.state, State::Skipped(_)))
    }
}

/// Turns the dropped paths into rows: a model is a row, a folder gives the models in
/// it (not those of its subfolders, which can be dropped on their own), and a file
/// that is not a model is a row that is refused from the start.
pub(crate) fn gather(paths: &[PathBuf]) -> Gathered {
    let mut found = Gathered::default();
    let mut seen = HashSet::new();
    let mut add = |found: &mut Gathered, path: PathBuf, state: State| {
        let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if seen.insert(key) {
            found.items.push(Item { path, state });
        }
    };
    for path in paths {
        match classify(path) {
            DropKind::Input(_) => add(&mut found, path.clone(), State::Waiting),
            DropKind::Folder => {
                let mut any = false;
                for entry in batch::collect(std::slice::from_ref(path), &Selection::default()) {
                    if let Entry::Input(input) = entry {
                        any = true;
                        add(&mut found, input.path, State::Waiting);
                    }
                }
                if !any {
                    found.empty_folders.push(path.clone());
                }
            }
            DropKind::Unsupported => {
                add(&mut found, path.clone(), State::Skipped(Skip::NotAModel));
            }
        }
    }
    found
}

/// The phases that [`Queue::force`] can put a queue in.
#[cfg(test)]
pub(crate) enum Force {
    Ready,
    Running { cancelling: bool },
    Finished,
}

/// What the workers tell the window.
enum Update {
    Started(usize),
    Finished(usize, Box<FileResult>),
    /// Every file is accounted for.
    Over,
}

/// A batch in progress.
struct Run {
    events: Receiver<Update>,
    cancel: Arc<AtomicBool>,
    /// The row of each file the workers were given.
    rows: Vec<usize>,
}

enum Phase {
    /// The rows are shown and the options can be chosen.
    Ready,
    Running(Run),
    /// Over: the rows say how each ended.
    Finished,
}

/// What a batch is converted with, from the window.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Settings {
    /// The unit of the models that declare none.
    pub(crate) unit: LengthUnit,
    /// How the faces are made.
    pub(crate) surfaces: Surfaces,
}

/// How the rows ended, in numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    /// All the rows.
    pub(crate) rows: usize,
    /// The rows that are converted (all but those that are refused from the start).
    pub(crate) runnable: usize,
    /// Of those, the ones that have ended.
    pub(crate) ended: usize,
    /// Converted.
    pub(crate) converted: usize,
    /// Refused: not a model, damaged, several objects, not a closed solid.
    pub(crate) refused: usize,
    /// Not converted: the result exists, or cancelled.
    pub(crate) not_converted: usize,
}

/// The queue of the window.
pub(crate) struct Queue {
    pub(crate) items: Vec<Item>,
    /// The folder for the results; `None`: next to each model.
    pub(crate) destination: Option<PathBuf>,
    /// Replace results that exist.
    pub(crate) overwrite: bool,
    phase: Phase,
}

impl Queue {
    pub(crate) fn new(items: Vec<Item>) -> Self {
        Queue {
            items,
            destination: None,
            overwrite: false,
            phase: Phase::Ready,
        }
    }

    pub(crate) fn is_ready(&self) -> bool {
        matches!(self.phase, Phase::Ready)
    }

    pub(crate) fn is_running(&self) -> bool {
        matches!(self.phase, Phase::Running(_))
    }

    #[cfg(test)]
    pub(crate) fn is_finished(&self) -> bool {
        matches!(self.phase, Phase::Finished)
    }

    /// Puts the queue in a phase without any worker, to look at how it is drawn.
    #[cfg(test)]
    pub(crate) fn force(&mut self, phase: Force) {
        self.phase = match phase {
            Force::Ready => Phase::Ready,
            Force::Finished => Phase::Finished,
            Force::Running { cancelling } => {
                // A run whose workers never say anything and never end.
                let (tx, events) = mpsc::channel::<Update>();
                std::mem::forget(tx);
                Phase::Running(Run {
                    events,
                    cancel: Arc::new(AtomicBool::new(cancelling)),
                    rows: Vec::new(),
                })
            }
        };
    }

    /// Whether *Cancel* has been pressed and the files under way are being finished.
    pub(crate) fn cancelling(&self) -> bool {
        matches!(&self.phase, Phase::Running(run) if run.cancel.load(Ordering::SeqCst))
    }

    /// Whether there is something to convert.
    pub(crate) fn can_start(&self) -> bool {
        self.is_ready()
            && self
                .items
                .iter()
                .any(|item| matches!(item.state, State::Waiting))
    }

    /// Starts converting the rows that wait, with the workers and the memory budget
    /// of the command line. `wake` is called, from a worker, whenever something
    /// changed, so that the window draws it.
    pub(crate) fn start(&mut self, settings: Settings, wake: Arc<dyn Fn() + Send + Sync>) {
        self.start_with(
            settings,
            Workers::default(),
            Arc::new(AtomicBool::new(false)),
            wake,
        );
    }

    /// [`Queue::start`] with the workers and the flag that cancels chosen by the
    /// caller (the tests).
    pub(crate) fn start_with(
        &mut self,
        settings: Settings,
        workers: Workers,
        cancel: Arc<AtomicBool>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) {
        if !self.can_start() {
            return;
        }
        let rows: Vec<usize> = (0..self.items.len())
            .filter(|&i| matches!(self.items[i].state, State::Waiting))
            .collect();
        let inputs: Vec<Input> = rows
            .iter()
            .map(|&i| Input {
                path: self.items[i].path.clone(),
                root: None,
            })
            .collect();
        let outputs = batch::output_paths(&inputs, self.destination.as_deref());
        // The window asks for no face report: its faces are already on screen when it
        // converts one model, and a queue is not inspected.
        let files: Vec<batch::Job> = inputs
            .into_iter()
            .zip(outputs)
            .map(|(input, output)| batch::Job::new(input.path, output))
            .collect();
        let options = Options {
            unit: Some(settings.unit),
            faces: settings.surfaces.mode(),
            repair: true,
            overwrite: self.overwrite,
            ..Options::default()
        };

        let (tx, events) = mpsc::channel();
        let flag = Arc::clone(&cancel);
        let spawned = thread::Builder::new().name("batch".into()).spawn(move || {
            let on_event = |event: Event<'_>| {
                let update = match event {
                    Event::Started { index } => Update::Started(index),
                    Event::Finished { index, result } => {
                        Update::Finished(index, Box::new(result.clone()))
                    }
                };
                let _ = tx.send(update);
                wake();
            };
            batch::run(&files, &options, workers, &flag, &on_event);
            let _ = tx.send(Update::Over);
            wake();
        });
        match spawned {
            Ok(_) => {
                self.phase = Phase::Running(Run {
                    events,
                    cancel,
                    rows,
                });
            }
            Err(_) => {
                for &i in &rows {
                    self.items[i].state = State::Stopped;
                }
                self.phase = Phase::Finished;
            }
        }
    }

    /// Stops taking new files: the ones being converted finish (a file is never cut
    /// in the middle), the others end as cancelled.
    pub(crate) fn cancel(&mut self) {
        if let Phase::Running(run) = &self.phase {
            run.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Stops the batch because the window is being closed: no new file is started, and the
    /// ones under way get until `deadline` to finish (a file is never cut in the middle: it
    /// is written under a temporary name and moved into place at the end). What the ones that
    /// did not finish have left is for the caller to remove (`App::stop_work`).
    pub(crate) fn stop(&mut self, deadline: Instant) {
        self.cancel();
        while self.is_running() {
            self.poll();
            if !self.is_running() || Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Takes in what the workers have sent. Returns whether something changed.
    pub(crate) fn poll(&mut self) -> bool {
        let Phase::Running(run) = &mut self.phase else {
            return false;
        };
        let mut changed = false;
        let mut over = false;
        loop {
            match run.events.try_recv() {
                Ok(Update::Started(index)) => {
                    if let Some(&row) = run.rows.get(index) {
                        self.items[row].state = State::Converting;
                        changed = true;
                    }
                }
                Ok(Update::Finished(index, result)) => {
                    if let Some(&row) = run.rows.get(index) {
                        self.items[row].state = State::Done(result);
                        changed = true;
                    }
                }
                Ok(Update::Over) => {
                    over = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                // The thread ended without saying it was over.
                Err(TryRecvError::Disconnected) => {
                    over = true;
                    break;
                }
            }
        }
        if over {
            for &row in &run.rows {
                if matches!(self.items[row].state, State::Waiting | State::Converting) {
                    self.items[row].state = State::Stopped;
                }
            }
            self.phase = Phase::Finished;
            changed = true;
        }
        changed
    }

    /// How the rows stand.
    pub(crate) fn counts(&self) -> Counts {
        let mut counts = Counts {
            rows: self.items.len(),
            ..Counts::default()
        };
        for item in &self.items {
            match &item.state {
                State::Skipped(_) => counts.refused += 1,
                State::Waiting | State::Converting => counts.runnable += 1,
                State::Stopped => {
                    counts.runnable += 1;
                    counts.ended += 1;
                    counts.refused += 1;
                }
                State::Done(result) => {
                    counts.runnable += 1;
                    counts.ended += 1;
                    match result.verdict() {
                        Verdict::Converted => counts.converted += 1,
                        Verdict::Refused | Verdict::Failed => counts.refused += 1,
                        Verdict::Exists | Verdict::Cancelled => counts.not_converted += 1,
                    }
                }
            }
        }
        counts
    }

    /// The file that *Show in folder* shows: the first result that was written, else
    /// the first one that was already there.
    pub(crate) fn reveal_target(&self) -> Option<PathBuf> {
        let result = |wanted: Verdict| {
            self.items.iter().find_map(|item| match &item.state {
                State::Done(result) if result.verdict() == wanted => Some(result.output.clone()),
                _ => None,
            })
        };
        result(Verdict::Converted).or_else(|| result(Verdict::Exists))
    }

    /// The folder the results are going to, as far as it is known: the one chosen,
    /// else the folder of the first model.
    pub(crate) fn destination_hint(&self) -> Option<PathBuf> {
        self.destination.clone().or_else(|| {
            self.items
                .iter()
                .find(|item| !matches!(item.state, State::Skipped(_)))
                .and_then(|item| item.path.parent().map(Path::to_path_buf))
        })
    }
}

impl App {
    /// Uses what was dropped, picked or handed over by the system: one file is the
    /// model to convert, as it always was; several files, or a folder, are a queue
    /// (a folder that holds one model is that model, a folder that holds none says
    /// so). A queue that is running, or a conversion, is not interrupted.
    pub(crate) fn accept_many(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if self.is_writing() {
            return;
        }
        if let [path] = paths.as_slice()
            && !path.is_dir()
        {
            self.accept(ctx, path.clone());
            return;
        }
        let found = gather(&paths);
        // What cannot be used gets its note, unless a queue shows it as a row.
        let note = found
            .items
            .iter()
            .rfind(|item| matches!(item.state, State::Skipped(_)))
            .map(|item| Notice::Unsupported(file_name(&item.path)))
            .or_else(|| {
                found
                    .empty_folders
                    .last()
                    .map(|folder| Notice::NoModels(file_name(folder)))
            });
        match found.models().count() {
            0 => {}
            1 => {
                let path = found.models().next().map(|item| item.path.clone());
                if let Some(path) = path {
                    self.accept(ctx, path);
                }
            }
            // The rows say it themselves: no note on top of them.
            _ => return self.open_queue(found.items),
        }
        if let Some(note) = note {
            self.refuse(ctx, note);
        }
    }

    /// Replaces the model, if any, by the queue.
    fn open_queue(&mut self, items: Vec<Item>) {
        self.notice = None;
        self.viewer.set_model(None);
        self.load = LoadState::Idle;
        self.convert = ConvertState::Idle;
        self.blockers.clear();
        self.input = None;
        // A unit that the last model declared was never the user's own.
        (self.unit, self.unit_from_file) = unit_after_reading(self.unit, self.unit_from_file, None);
        self.queue = Some(Queue::new(items));
    }

    /// *Convert all*.
    pub(crate) fn start_queue(&mut self, ctx: &egui::Context) {
        let settings = Settings {
            unit: self.unit,
            surfaces: self.surfaces,
        };
        if let Some(queue) = &mut self.queue {
            let ctx = ctx.clone();
            queue.start(settings, Arc::new(move || ctx.request_repaint()));
        }
    }

    /// Takes in what the workers of the queue have sent (once per frame).
    pub(crate) fn poll_queue(&mut self) {
        if let Some(queue) = &mut self.queue {
            queue.poll();
        }
    }

    /// The dialog that chooses the folder for the results.
    pub(crate) fn pick_destination(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() {
            return;
        }
        let Some(queue) = &self.queue else {
            return;
        };
        let mut dialog = rfd::FileDialog::new().set_title(self.lang.t(Msg::QueueFolderDialogTitle));
        if let Some(folder) = self.results_dialog_start(queue.destination_hint()) {
            dialog = dialog.set_directory(folder);
        }
        self.begin_dialog(ctx, Kind::Destination, Job::Folder(dialog));
    }

    /// The folder chosen for the results.
    pub(crate) fn set_destination(&mut self, folder: PathBuf) {
        if let Some(queue) = &mut self.queue
            && queue.is_ready()
        {
            queue.destination = Some(folder.clone());
            self.remember_save_dir(Some(&folder));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// A folder in the temporary directory, removed when dropped.
    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "solidify-queue-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Dir(path)
        }

        fn file(&self, relative: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, bytes).unwrap();
            path
        }

        fn at(&self, relative: &str) -> PathBuf {
            self.0.join(relative)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The unit cube as a binary STL (12 triangles).
    fn stl_cube() -> Vec<u8> {
        let faces: [[[f32; 3]; 4]; 6] = [
            [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]],
            [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]],
            [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]],
            [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]],
            [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]],
            [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]],
        ];
        let mut bytes = vec![0u8; 80];
        bytes.extend_from_slice(&12u32.to_le_bytes());
        for q in faces {
            for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                bytes.extend_from_slice(&[0u8; 12]);
                for c in t.iter().flatten() {
                    bytes.extend_from_slice(&c.to_le_bytes());
                }
                bytes.extend_from_slice(&[0u8; 2]);
            }
        }
        bytes
    }

    /// `objects` cubes as an OBJ, one `o` object each (more than one is refused).
    fn obj_cubes(objects: usize) -> String {
        let mut text = String::new();
        for k in 0..objects {
            text += &format!("o cube{k}\n");
            for corner in 0..8usize {
                let (y, z) = ((corner >> 1) & 1, corner >> 2);
                text += &format!("v {} {y} {z}\n", ((corner & 1) ^ y) + 3 * k);
            }
            for face in [
                [1, 4, 3, 2],
                [5, 6, 7, 8],
                [1, 2, 6, 5],
                [4, 8, 7, 3],
                [1, 5, 8, 4],
                [2, 3, 7, 6],
            ] {
                let ids: Vec<String> = face.iter().map(|i| (i + 8 * k).to_string()).collect();
                text += &format!("f {}\n", ids.join(" "));
            }
        }
        text
    }

    /// A cube with one face missing: open, and mended by the repair.
    fn open_obj() -> String {
        let all = obj_cubes(1);
        let mut lines: Vec<&str> = all.lines().collect();
        lines.pop();
        lines.join("\n") + "\n"
    }

    fn settings() -> Settings {
        Settings {
            unit: LengthUnit::Millimetre,
            surfaces: Surfaces::default(),
        }
    }

    fn quiet() -> Arc<dyn Fn() + Send + Sync> {
        Arc::new(|| {})
    }

    /// Polls until the queue is over (it must be, within the time given).
    fn finish(queue: &mut Queue) {
        let started = Instant::now();
        while !queue.is_finished() {
            queue.poll();
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "the queue never ended"
            );
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn rows(paths: &[PathBuf]) -> Vec<Item> {
        gather(paths).items
    }

    fn state_of<'a>(queue: &'a Queue, name: &str) -> &'a State {
        &queue
            .items
            .iter()
            .find(|item| file_name(&item.path) == name)
            .unwrap_or_else(|| panic!("no row {name}"))
            .state
    }

    fn verdict_of(queue: &Queue, name: &str) -> Verdict {
        match state_of(queue, name) {
            State::Done(result) => result.verdict(),
            other => panic!("{name} is {other:?}"),
        }
    }

    #[test]
    fn a_folder_gives_its_models_and_what_is_not_a_model_is_a_refused_row() {
        let dir = Dir::new();
        let a = dir.file("a.stl", b"");
        let b = dir.file("b.OBJ", b"");
        let notes = dir.file("notes.txt", b"");
        dir.file("sub/deep.ply", b"");
        dir.file(".hidden.stl", b"");
        let folder = gather(std::slice::from_ref(&dir.0));
        let names: Vec<String> = folder.items.iter().map(|i| file_name(&i.path)).collect();
        assert_eq!(names, ["a.stl", "b.OBJ"]);
        assert!(folder.empty_folders.is_empty());

        let mixed = gather(&[notes.clone(), b.clone(), a.clone(), dir.at("missing.dxf")]);
        let states: Vec<bool> = mixed
            .items
            .iter()
            .map(|i| matches!(i.state, State::Skipped(Skip::NotAModel)))
            .collect();
        assert_eq!(states, [true, false, false, true]);
        assert_eq!(mixed.models().count(), 2);
    }

    #[test]
    fn a_folder_without_models_is_reported_and_a_file_given_twice_is_one_row() {
        let dir = Dir::new();
        dir.file("readme.md", b"");
        dir.file("sub/a.stl", b"");
        let found = gather(std::slice::from_ref(&dir.0));
        assert!(found.items.is_empty());
        assert_eq!(found.empty_folders, std::slice::from_ref(&dir.0));

        let a = dir.file("sub/a.stl", b"");
        let found = gather(&[a.clone(), a, dir.at("sub")]);
        assert_eq!(found.items.len(), 1);
    }

    #[test]
    fn a_batch_of_every_format_runs_row_by_row_and_each_row_ends_on_its_own() {
        let dir = Dir::new();
        let files = [
            dir.file("a.stl", &stl_cube()),
            dir.file("b.obj", obj_cubes(1).as_bytes()),
            dir.file("open.obj", open_obj().as_bytes()),
            dir.file("two.obj", obj_cubes(2).as_bytes()),
            dir.file("junk.stl", b"not a mesh"),
            dir.file("old.stl", &stl_cube()),
            dir.file("notes.txt", b"hello"),
        ];
        dir.file("old.step", b"precious");
        let mut queue = Queue::new(rows(&files));
        assert!(queue.is_ready() && queue.can_start());
        queue.start(settings(), quiet());
        assert!(queue.is_running() && !queue.can_start());
        finish(&mut queue);

        assert_eq!(verdict_of(&queue, "a.stl"), Verdict::Converted);
        assert_eq!(verdict_of(&queue, "b.obj"), Verdict::Converted);
        assert_eq!(verdict_of(&queue, "open.obj"), Verdict::Converted);
        assert_eq!(verdict_of(&queue, "two.obj"), Verdict::Refused);
        assert_eq!(verdict_of(&queue, "junk.stl"), Verdict::Failed);
        assert_eq!(verdict_of(&queue, "old.stl"), Verdict::Exists);
        assert!(matches!(
            state_of(&queue, "notes.txt"),
            State::Skipped(Skip::NotAModel)
        ));
        assert!(dir.at("a.step").is_file() && dir.at("b.step").is_file());
        assert!(dir.at("open.step").is_file());
        assert!(!dir.at("two.step").exists() && !dir.at("junk.step").exists());
        assert_eq!(std::fs::read(dir.at("old.step")).unwrap(), b"precious");

        let counts = queue.counts();
        assert_eq!(
            counts,
            Counts {
                rows: 7,
                runnable: 6,
                ended: 6,
                converted: 3,
                refused: 3,
                not_converted: 1,
            }
        );
        // The repair of the open one is in its row, for the tooltip.
        let State::Done(open) = state_of(&queue, "open.obj") else {
            panic!("not done");
        };
        assert!(!open.warnings.is_empty());
        assert!(queue.reveal_target().is_some_and(|p| p.is_file()));
    }

    #[test]
    fn the_results_go_where_they_were_told_to_and_existing_ones_are_replaced_on_request() {
        let dir = Dir::new();
        let files = [
            dir.file("models/a.stl", &stl_cube()),
            dir.file("models/b.obj", obj_cubes(1).as_bytes()),
            dir.file("more/a.stl", &stl_cube()),
        ];
        let mut queue = Queue::new(rows(&files));
        queue.destination = Some(dir.at("out"));
        queue.start(settings(), quiet());
        finish(&mut queue);
        // Two models called `a`: neither is lost.
        assert!(dir.at("out/a-stl.step").is_file());
        assert!(dir.at("out/a-stl-2.step").is_file());
        assert!(dir.at("out/b.step").is_file());
        assert!(!dir.at("models/b.step").exists());
        assert!(queue.counts().converted == 3);

        // Again: they exist now. Without the tick nothing is replaced.
        let mut again = Queue::new(rows(&files));
        again.destination = Some(dir.at("out"));
        again.start(settings(), quiet());
        finish(&mut again);
        assert_eq!(again.counts().not_converted, 3);
        assert_eq!(again.counts().converted, 0);

        let mut replace = Queue::new(rows(&files));
        replace.destination = Some(dir.at("out"));
        replace.overwrite = true;
        replace.start(settings(), quiet());
        finish(&mut replace);
        assert_eq!(replace.counts().converted, 3);
    }

    #[test]
    fn the_queue_follows_the_default_of_the_library_for_fitting() {
        use solidify_core::{ExportOptions, FaceMode, OutputFormat, export_with, export_with_fit};
        // A real model that fitting makes lighter: 76 faces with it, 91 without.
        let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../samples/real-world/model-g.stl");
        let dir = Dir::new();
        let file = dir.file("model-g.stl", &std::fs::read(sample).unwrap());
        let mut queue = Queue::new(rows(std::slice::from_ref(&file)));
        queue.start(settings(), quiet());
        finish(&mut queue);
        let State::Done(result) = state_of(&queue, "model-g.stl") else {
            panic!("not done");
        };
        let faces = result.report.as_ref().expect("converted").faces;
        let model = solidify_core::load(&file).unwrap();
        let (step, options) = (dir.at("library.step"), ExportOptions::default());
        let by_default = export_with(
            &model,
            OutputFormat::Step,
            &step,
            &options,
            FaceMode::Aligned,
        );
        assert_eq!(faces, by_default.unwrap().faces);
        let options = ExportOptions {
            overwrite: true,
            ..options
        };
        let without = export_with_fit(
            &model,
            OutputFormat::Step,
            &step,
            &options,
            FaceMode::Aligned,
            false,
        );
        let without = without.unwrap().faces;
        assert!(faces < without, "{faces} faces against {without}");
    }

    #[test]
    fn the_unit_chosen_is_for_the_models_that_declare_none() {
        let dir = Dir::new();
        let file = dir.file("a.stl", &stl_cube());
        let mut queue = Queue::new(rows(&[file]));
        queue.start(
            Settings {
                unit: LengthUnit::Inch,
                surfaces: Surfaces::Triangles,
            },
            quiet(),
        );
        finish(&mut queue);
        let State::Done(result) = state_of(&queue, "a.stl") else {
            panic!("not done");
        };
        assert_eq!(result.unit.map(|(unit, _)| unit), Some(LengthUnit::Inch));
        // The surfaces of the window apply: one face per triangle.
        assert_eq!(result.report.as_ref().map(|r| r.faces), Some(12));
        let step = std::fs::read_to_string(dir.at("a.step")).unwrap();
        assert!(step.contains("INCH"));
    }

    #[test]
    fn cancelling_lets_the_file_under_way_finish_and_ends_the_others_as_cancelled() {
        let dir = Dir::new();
        let files: Vec<PathBuf> = (0..6)
            .map(|k| dir.file(&format!("cube{k}.stl"), &stl_cube()))
            .collect();
        let mut queue = Queue::new(rows(&files));
        let cancel = Arc::new(AtomicBool::new(false));
        // The first file to start is the last that does: the flag is set as the
        // worker announces it.
        let announced = Arc::new(AtomicUsize::new(0));
        let wake: Arc<dyn Fn() + Send + Sync> = {
            let (cancel, announced) = (Arc::clone(&cancel), Arc::clone(&announced));
            Arc::new(move || {
                if announced.fetch_add(1, Ordering::SeqCst) == 0 {
                    cancel.store(true, Ordering::SeqCst);
                }
            })
        };
        queue.start_with(
            settings(),
            Workers {
                jobs: 1,
                memory_budget: batch::DEFAULT_MEMORY_BUDGET,
            },
            cancel,
            wake,
        );
        finish(&mut queue);
        assert_eq!(verdict_of(&queue, "cube0.stl"), Verdict::Converted);
        for k in 1..6 {
            assert_eq!(
                verdict_of(&queue, &format!("cube{k}.stl")),
                Verdict::Cancelled
            );
            assert!(!dir.at(&format!("cube{k}.step")).exists());
        }
        let counts = queue.counts();
        assert_eq!((counts.converted, counts.not_converted), (1, 5));
        assert_eq!(counts.ended, counts.runnable);
    }

    #[test]
    fn cancel_asks_the_workers_to_stop() {
        let dir = Dir::new();
        let mut queue = Queue::new(rows(&[dir.file("a.stl", &stl_cube())]));
        queue.cancel(); // nothing is running: nothing happens
        assert!(!queue.cancelling());
        queue.start(settings(), quiet());
        queue.cancel();
        assert!(queue.cancelling());
        finish(&mut queue);
        assert!(!queue.cancelling());
        // Whatever came of the one file, it ended (converted or cancelled).
        assert_eq!(queue.counts().ended, 1);
    }

    /// A queue whose run has not ended and says nothing: `a.stl` is under way, `b.stl` not
    /// started. The sender is the workers.
    fn running_without_workers(dir: &Dir) -> (Queue, mpsc::Sender<Update>) {
        let mut queue = Queue::new(rows(&[
            dir.file("a.stl", &stl_cube()),
            dir.file("b.stl", &stl_cube()),
        ]));
        queue.items[0].state = State::Converting;
        let (workers, events) = mpsc::channel();
        queue.phase = Phase::Running(Run {
            events,
            cancel: Arc::new(AtomicBool::new(false)),
            rows: vec![0, 1],
        });
        (queue, workers)
    }

    #[test]
    fn a_queue_that_is_stopped_is_told_so_and_the_files_under_way_get_a_moment() {
        let dir = Dir::new();
        let (mut queue, _workers) = running_without_workers(&dir);
        let started = Instant::now();
        queue.stop(started + Duration::from_millis(150));
        let took = started.elapsed();
        assert!(queue.cancelling(), "no new file is started");
        assert!(
            took >= Duration::from_millis(140),
            "the file under way had its moment: {took:?}"
        );
        assert!(took < Duration::from_secs(10), "and no more: {took:?}");
        // It goes on running, for the caller to end the process: nothing is made up about
        // the rows that did not end.
        assert!(queue.is_running());
        assert!(matches!(queue.items[0].state, State::Converting));
        assert!(matches!(queue.items[1].state, State::Waiting));
    }

    #[test]
    fn a_queue_that_ends_within_the_moment_is_not_waited_for_longer_and_loses_nothing() {
        let dir = Dir::new();
        let (mut queue, workers) = running_without_workers(&dir);
        let result = dir.file("a.step", b"a result that is complete");
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(60));
            let _ = workers.send(Update::Over);
        });
        let started = Instant::now();
        queue.stop(started + Duration::from_secs(20));
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "it did not wait for the end of the moment"
        );
        assert!(queue.is_finished());
        assert!(result.exists());
    }

    #[test]
    fn stopping_a_queue_that_is_not_running_does_nothing() {
        let dir = Dir::new();
        let mut queue = Queue::new(rows(&[dir.file("a.stl", &stl_cube())]));
        let started = Instant::now();
        queue.stop(started + Duration::from_secs(20));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(queue.is_ready() && !queue.cancelling());
    }

    #[test]
    fn nothing_starts_without_a_model_or_twice() {
        let dir = Dir::new();
        let only_notes = rows(&[dir.file("notes.txt", b"")]);
        let mut queue = Queue::new(only_notes);
        assert!(!queue.can_start());
        queue.start(settings(), quiet());
        assert!(queue.is_ready());

        let mut queue = Queue::new(rows(&[dir.file("a.stl", &stl_cube())]));
        queue.start(settings(), quiet());
        finish(&mut queue);
        assert!(!queue.can_start());
        queue.start(settings(), quiet());
        assert!(queue.is_finished());
        assert!(!queue.poll());
    }

    #[test]
    fn a_worker_that_vanishes_leaves_its_rows_stopped_not_waiting_for_ever() {
        let dir = Dir::new();
        let mut queue = Queue::new(rows(&[
            dir.file("a.stl", &stl_cube()),
            dir.file("b.stl", &stl_cube()),
        ]));
        // A run whose thread ended without a word.
        let (tx, events) = mpsc::channel::<Update>();
        drop(tx);
        queue.phase = Phase::Running(Run {
            events,
            cancel: Arc::new(AtomicBool::new(false)),
            rows: vec![0, 1],
        });
        assert!(queue.poll());
        assert!(queue.is_finished());
        assert!(
            queue
                .items
                .iter()
                .all(|item| matches!(item.state, State::Stopped))
        );
        let counts = queue.counts();
        assert_eq!((counts.ended, counts.refused), (2, 2));
    }

    #[test]
    fn the_folder_chosen_for_the_results_is_where_the_next_queue_starts_too() {
        use crate::dialogs::Outcome;
        let dir = Dir::new();
        let a = dir.file("a/a.stl", &stl_cube());
        let b = dir.file("b/b.stl", &stl_cube());
        let (out, other) = (dir.at("out"), dir.at("other"));
        std::fs::create_dir_all(&out).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let file = dir.at("config/settings.txt");
        let ctx = egui::Context::default();
        let mut app = App {
            queue: Some(Queue::new(rows(&[a]))),
            settings_path: Some(file.clone()),
            ..App::default()
        };
        // Where the dialog of the folder starts, as `pick_destination` asks for it.
        let start = |app: &App| app.results_dialog_start(app.queue.as_ref()?.destination_hint());
        let saved = || crate::settings::Settings::load_from(&file).last_save_dir;

        // Nothing chosen yet: the folder of the first model.
        assert_eq!(start(&app), Some(dir.at("a")));
        // A cancelled dialog changes nothing; a folder chosen is remembered, on disk too.
        app.dialog_done(&ctx, Kind::Destination, Outcome::Path(None));
        assert_eq!((start(&app), saved()), (Some(dir.at("a")), None));
        app.dialog_done(&ctx, Kind::Destination, Outcome::Path(Some(out.clone())));
        assert_eq!(
            (start(&app), saved()),
            (Some(out.clone()), Some(out.clone()))
        );
        // A new queue, with models from elsewhere, starts there and not in their folder; so does
        // the queue after its own choice was cleared (back to the results beside the models).
        app.queue = Some(Queue::new(rows(&[b])));
        assert!(app.queue.as_ref().unwrap().destination.is_none());
        assert_eq!(start(&app), Some(out.clone()));
        // The folder cannot be changed while the batch runs, and then nothing is remembered.
        app.queue
            .as_mut()
            .unwrap()
            .force(Force::Running { cancelling: false });
        app.dialog_done(&ctx, Kind::Destination, Outcome::Path(Some(other)));
        assert_eq!((start(&app), saved()), (Some(out.clone()), Some(out)));
    }

    #[test]
    fn the_destination_hint_is_the_chosen_folder_else_the_folder_of_the_first_model() {
        let dir = Dir::new();
        let notes = dir.file("x/notes.txt", b"");
        let a = dir.file("a/a.stl", &stl_cube());
        let b = dir.file("b/b.stl", &stl_cube());
        let mut queue = Queue::new(rows(&[notes, a, b]));
        assert_eq!(queue.destination_hint(), Some(dir.at("a")));
        queue.destination = Some(dir.at("out"));
        assert_eq!(queue.destination_hint(), Some(dir.at("out")));
    }
}
