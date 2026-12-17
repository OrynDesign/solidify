// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Batch conversion: many models in one go, for the command line and the window.
//!
//! Everything about a batch that is not drawing or printing is here, so that the two
//! cannot disagree (see `doc/design/batch-design.md`):
//!
//! 1. [`collect`] turns what the user gave (files, folders, glob patterns) into the
//!    list of models, and says what could not be used;
//! 2. [`output_paths`] gives every model the name of its result, so that two models
//!    never get the same one;
//! 3. [`convert_job`] converts one model on its own: load, repair, unit, export, the
//!    face report if one is asked for, time. It never panics out and its failure
//!    concerns nobody else;
//! 4. [`run`] converts the list with a few worker threads, within a memory budget,
//!    and stops taking new files when asked to;
//! 5. [`totals`], [`to_json`] and [`to_csv`] sum up what happened.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Instant;

use crate::inspect::quoted;
use crate::objects::object_stems;
use crate::step::Compact;
use crate::{
    Error, ExportOptions, ExportReport, FaceMode, InputFormat, LengthUnit, LoadedModel, ObjectInfo,
    Objects, OutputFormat, Warning, analyse_with_fit, export_together, export_with_fit, load,
    load_objects, repair,
};

/// The most files converted at the same time, whatever is asked.
pub const MAX_JOBS: usize = 64;
/// The default budget of estimated memory, in bytes (see [`estimated_memory`]).
pub const DEFAULT_MEMORY_BUDGET: u64 = 2 << 30;
/// Stack of a worker: the recognition of shapes recurses a little.
const WORKER_STACK: usize = 16 << 20;
/// What a conversion needs besides its model, in bytes, for the estimate.
const BASE_MEMORY: u64 = 32 << 20;

/// How many files are converted at the same time when nobody says: at most four,
/// and at most half the cores (the machine may be shared), at least one.
pub fn default_jobs() -> usize {
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    (cores / 2).clamp(1, 4)
}

// --- Finding the files --------------------------------------------------------------

/// Which files a folder or a glob pattern gives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    /// Go into the subfolders.
    pub recursive: bool,
    /// The formats wanted; empty means every input format. A file named by itself
    /// is taken whatever its format, as long as it is one Solidify reads.
    pub formats: Vec<InputFormat>,
}

impl Selection {
    /// The format of `path` if its extension is one that is wanted.
    fn wants(&self, path: &Path) -> Option<InputFormat> {
        let format = InputFormat::from_path(path)?;
        (self.formats.is_empty() || self.formats.contains(&format)).then_some(format)
    }
}

/// A model to convert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    /// The file.
    pub path: PathBuf,
    /// The folder it was found in, when it came from a folder (or a glob that matched
    /// one): the part of its path below that folder is what `--out-dir` copies.
    pub root: Option<PathBuf>,
}

/// Why something that was asked for gives no model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProblemKind {
    /// There is no such file.
    Missing,
    /// A glob pattern that matches no model.
    NoMatch,
    /// A folder without a model in it.
    EmptyFolder,
    /// A file that is not in a format Solidify reads.
    Unsupported,
    /// A folder that could not be read (the system's words).
    Unreadable(String),
}

/// Something that was asked for and cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// What the user gave: the file, the folder or the pattern.
    pub argument: PathBuf,
    /// What is wrong with it.
    pub kind: ProblemKind,
}

impl Problem {
    /// The problem in English, on one line.
    pub fn reason(&self) -> String {
        match &self.kind {
            ProblemKind::Missing => "no such file".into(),
            ProblemKind::NoMatch => "no model matches the pattern".into(),
            ProblemKind::EmptyFolder => "no model in the folder".into(),
            ProblemKind::Unsupported => format!(
                "not a supported input format (supported: {})",
                InputFormat::ALL
                    .iter()
                    .map(|f| f.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            ProblemKind::Unreadable(why) => format!("cannot read the folder: {why}"),
        }
    }
}

/// One of the things that were asked for: a model, or why there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A model to convert.
    Input(Input),
    /// Something that gave no model.
    Problem(Problem),
}

/// Turns what the user gave into the list of models, in the order given (the files
/// of a folder or a glob sorted by name), each file once.
pub fn collect(arguments: &[PathBuf], selection: &Selection) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for argument in arguments {
        let mut found: Vec<Input> = Vec::new();
        let mut problems: Vec<Problem> = Vec::new();
        if argument.is_dir() {
            scan(argument, argument, selection, &mut found, &mut problems);
            if found.is_empty() && problems.is_empty() {
                problems.push(Problem {
                    argument: argument.clone(),
                    kind: ProblemKind::EmptyFolder,
                });
            }
        } else if argument.exists() {
            if InputFormat::from_path(argument).is_some() {
                found.push(Input {
                    path: argument.clone(),
                    root: None,
                });
            } else {
                problems.push(Problem {
                    argument: argument.clone(),
                    kind: ProblemKind::Unsupported,
                });
            }
        } else if has_wildcard(&argument.to_string_lossy()) {
            for matched in expand_glob(argument) {
                if matched.is_dir() {
                    scan(&matched, &matched, selection, &mut found, &mut problems);
                } else if selection.wants(&matched).is_some() {
                    found.push(Input {
                        path: matched,
                        root: None,
                    });
                }
            }
            if found.is_empty() && problems.is_empty() {
                problems.push(Problem {
                    argument: argument.clone(),
                    kind: ProblemKind::NoMatch,
                });
            }
        } else {
            problems.push(Problem {
                argument: argument.clone(),
                kind: ProblemKind::Missing,
            });
        }
        for input in found {
            let key = fs::canonicalize(&input.path).unwrap_or_else(|_| input.path.clone());
            if seen.insert(key) {
                entries.push(Entry::Input(input));
            }
        }
        entries.extend(problems.into_iter().map(Entry::Problem));
    }
    entries
}

/// The models in `dir` (and below it when the selection is recursive), sorted by
/// name; entries whose name starts with a dot are skipped, and links to folders are
/// not followed.
fn scan(
    dir: &Path,
    root: &Path,
    selection: &Selection,
    found: &mut Vec<Input>,
    problems: &mut Vec<Problem>,
) {
    let listing = match fs::read_dir(dir) {
        Ok(listing) => listing,
        Err(error) => {
            problems.push(Problem {
                argument: dir.to_path_buf(),
                kind: ProblemKind::Unreadable(error.to_string()),
            });
            return;
        }
    };
    let mut names: Vec<_> = listing
        .filter_map(|entry| entry.ok())
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .collect();
    names.sort_by_key(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        (name.to_lowercase(), name)
    });
    for entry in names {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if selection.recursive {
                scan(&path, root, selection, found, problems);
            }
        } else if (kind.is_file() || (kind.is_symlink() && path.is_file()))
            && selection.wants(&path).is_some()
        {
            found.push(Input {
                path,
                root: Some(root.to_path_buf()),
            });
        }
    }
}

fn has_wildcard(text: &str) -> bool {
    text.contains(['*', '?', '['])
}

/// Whether `path` is written as a glob pattern (it has `*`, `?` or `[`). Whether it
/// is taken for one is another matter: a name that exists never is.
pub fn is_pattern(path: &Path) -> bool {
    has_wildcard(&path.to_string_lossy())
}

/// The files and folders that the glob `pattern` matches, in order. `*` and `?` and
/// `[abc]`, `[a-c]`, `[!abc]` work in every component of the path, `**` stands for
/// any number of folders (none included), case does not matter, and an entry whose
/// name starts with a dot is only matched by a component that starts with a dot.
pub fn expand_glob(pattern: &Path) -> Vec<PathBuf> {
    let mut base = PathBuf::new();
    let mut parts: Vec<String> = Vec::new();
    for component in pattern.components() {
        match component {
            Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
            other => {
                // A drive, the root, `.` and `..` are not patterns; once a pattern has
                // started they are just part of what follows (rare: `a/*/../b`).
                if parts.is_empty() {
                    base.push(other.as_os_str());
                } else {
                    parts.push(other.as_os_str().to_string_lossy().into_owned());
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(&base, &parts, &mut out);
    out
}

fn walk(dir: &Path, parts: &[String], out: &mut Vec<PathBuf>) {
    let Some((first, rest)) = parts.split_first() else {
        out.push(dir.to_path_buf());
        return;
    };
    let read = |dir: &Path| -> Vec<(String, PathBuf)> {
        let target = if dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            dir
        };
        let Ok(listing) = fs::read_dir(target) else {
            return Vec::new();
        };
        let mut names: Vec<(String, PathBuf)> = listing
            .filter_map(|e| e.ok())
            .map(|e| {
                (
                    e.file_name().to_string_lossy().into_owned(),
                    dir.join(e.file_name()),
                )
            })
            .collect();
        names.sort_by_key(|(name, _)| (name.to_lowercase(), name.clone()));
        names
    };
    if first == "**" {
        walk(dir, rest, out);
        for (name, path) in read(dir) {
            if !name.starts_with('.') && path.is_dir() {
                // Not through a link that points to a folder: it may lead back.
                let is_link = fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink());
                if !is_link {
                    walk(&path, parts, out);
                }
            }
        }
    } else if has_wildcard(first) {
        for (name, path) in read(dir) {
            if name.starts_with('.') && !first.starts_with('.') {
                continue;
            }
            if !matches(first, &name) {
                continue;
            }
            if rest.is_empty() {
                out.push(path);
            } else if path.is_dir() {
                walk(&path, rest, out);
            }
        }
    } else {
        let next = dir.join(first);
        if rest.is_empty() {
            if next.exists() {
                out.push(next);
            }
        } else if next.is_dir() {
            walk(&next, rest, out);
        }
    }
}

/// Whether `name` matches the glob `pattern` (one path component), without regard to
/// case.
fn matches(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut pi, mut ni) = (0, 0);
    // Where the last `*` was, and where in the name it has been made to stop.
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        let step = match p.get(pi) {
            Some('*') => {
                star = Some((pi, ni));
                pi += 1;
                continue;
            }
            Some('?') => Some(pi + 1),
            Some('[') => class(&p, pi, n[ni]),
            Some(&c) if c == n[ni] => Some(pi + 1),
            _ => None,
        };
        match step {
            Some(next) => {
                pi = next;
                ni += 1;
            }
            None => match star {
                Some((star_at, from)) => {
                    pi = star_at + 1;
                    ni = from + 1;
                    star = Some((star_at, from + 1));
                }
                None => return false,
            },
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

/// If the character class that starts at `p[at]` (`[abc]`, `[a-c]`, `[!abc]`) holds
/// `c`, the index after it. A `[` with no `]` is an ordinary character.
fn class(p: &[char], at: usize, c: char) -> Option<usize> {
    let close = p[at + 1..]
        .iter()
        .position(|&x| x == ']')
        .map(|k| at + 1 + k);
    let Some(close) = close.filter(|&k| k > at + 1) else {
        return (c == '[').then_some(at + 1);
    };
    let (negated, mut i) = match p.get(at + 1) {
        Some('!' | '^') => (true, at + 2),
        _ => (false, at + 1),
    };
    let mut hit = false;
    while i < close {
        if i + 2 < close && p[i + 1] == '-' {
            hit |= (p[i]..=p[i + 2]).contains(&c);
            i += 3;
        } else {
            hit |= p[i] == c;
            i += 1;
        }
    }
    (hit != negated).then_some(close + 1)
}

// --- Naming the results --------------------------------------------------------------

/// The name of the result of every input, in the order of `inputs`.
///
/// A result goes next to its input, or in `out_dir` (a model that a folder gave keeps
/// its subfolders there). When two models would get one name (`part.stl` and
/// `part.3mf` both give `part.step`) every model of the group keeps its format in its
/// name: `part-stl.step`, `part-3mf.step`; and when names still collide (two folders
/// into one `out_dir`) the later ones get `-2`, `-3`... Names are compared without
/// regard to case. Nothing is ever named like another, so nothing is overwritten by a
/// sibling.
pub fn output_paths(inputs: &[Input], out_dir: Option<&Path>) -> Vec<PathBuf> {
    let extension = OutputFormat::Step.extension();
    let directory = |input: &Input| -> PathBuf {
        match out_dir {
            None => input
                .path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default(),
            Some(out) => match &input.root {
                Some(root) => {
                    let below = input
                        .path
                        .strip_prefix(root)
                        .ok()
                        .and_then(Path::parent)
                        .unwrap_or(Path::new(""));
                    out.join(below)
                }
                None => out.to_path_buf(),
            },
        }
    };
    // The name is kept as the system has it (not every file name is text).
    let named = |input: &Input, stem: Option<&std::ffi::OsStr>, suffix: String| -> PathBuf {
        let mut name = stem
            .or_else(|| input.path.file_stem())
            .unwrap_or_default()
            .to_os_string();
        name.push(suffix);
        directory(input).join(name)
    };
    let key = |path: &Path| path.to_string_lossy().to_lowercase();

    let mut paths: Vec<PathBuf> = inputs
        .iter()
        .map(|i| named(i, None, format!(".{extension}")))
        .collect();

    // Two models, one name: each keeps its format in the name.
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, path) in paths.iter().enumerate() {
        groups.entry(key(path)).or_default().push(i);
    }
    for group in groups.values().filter(|g| g.len() > 1) {
        for &i in group {
            let format = inputs[i]
                .path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_else(|| "model".into());
            paths[i] = named(&inputs[i], None, format!("-{format}.{extension}"));
        }
    }

    // Still the same name: the later ones are numbered.
    let mut taken = HashSet::new();
    for (i, path) in paths.iter_mut().enumerate() {
        let base = path.file_stem().map(std::ffi::OsStr::to_os_string);
        let mut candidate = path.clone();
        let mut number = 2;
        while !taken.insert(key(&candidate)) {
            candidate = named(
                &inputs[i],
                base.as_deref(),
                format!("-{number}.{extension}"),
            );
            number += 1;
        }
        *path = candidate;
    }
    paths
}

/// Where the face report of each model goes (see [`Job::report`]): in `dir` (a model
/// that a folder gave keeps its subfolders there, as for the results), named after its
/// result (`part-stl.step` has `part-stl.report.json`, or `.report.csv` with `csv`).
/// Two reports that would be one get `-2`, `-3`..., and nothing is named like another,
/// without regard to case. `outputs` are the names that [`output_paths`] gave.
pub fn report_paths(inputs: &[Input], outputs: &[PathBuf], dir: &Path, csv: bool) -> Vec<PathBuf> {
    let extension = if csv { "report.csv" } else { "report.json" };
    let mut taken = HashSet::new();
    inputs
        .iter()
        .zip(outputs)
        .map(|(input, output)| {
            let below = match &input.root {
                Some(root) => input
                    .path
                    .strip_prefix(root)
                    .ok()
                    .and_then(Path::parent)
                    .unwrap_or(Path::new("")),
                None => Path::new(""),
            };
            let folder = dir.join(below);
            let stem = output.file_stem().unwrap_or_default().to_os_string();
            let named = |suffix: String| {
                let mut name = stem.clone();
                name.push(suffix);
                folder.join(name)
            };
            let mut candidate = named(format!(".{extension}"));
            let mut number = 2;
            while !taken.insert(candidate.to_string_lossy().to_lowercase()) {
                candidate = named(format!("-{number}.{extension}"));
                number += 1;
            }
            candidate
        })
        .collect()
}

// --- Converting one file --------------------------------------------------------------

/// What every file of a batch is converted with.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// The unit of the files that declare none; `None` is millimetres, said by nobody.
    pub unit: Option<LengthUnit>,
    /// How triangles become faces.
    pub faces: FaceMode,
    /// Repair a model that is not a closed solid.
    pub repair: bool,
    /// Replace results that exist.
    pub overwrite: bool,
    /// How the straight edges and the planes are written (see [`ExportOptions::compact`]).
    pub compact: Compact,
    /// Look for the surfaces that no circle leads to by fitting (see
    /// [`export_with_fit`](crate::export_with_fit)).
    pub fit: bool,
    /// What to do with a file that holds several objects (see [`Objects`]): by default it is
    /// refused, as it always was.
    pub objects: Objects,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            unit: None,
            faces: FaceMode::default(),
            repair: true,
            overwrite: false,
            compact: Compact::default(),
            fit: crate::fit::BY_DEFAULT,
            objects: Objects::One,
        }
    }
}

/// A model of a batch: where it is, where its result goes, and where its face report
/// goes when one is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// The model.
    pub input: PathBuf,
    /// The STEP file.
    pub output: PathBuf,
    /// The face report (JSON, or CSV when the name ends in `.csv`; see
    /// [`crate::inspect::report_is_csv`]): then the file and the report are made from
    /// the same [`analyse`](crate::analyse), so the report is about the file that was written.
    pub report: Option<PathBuf>,
}

impl Job {
    /// A model and its result, without a report.
    pub fn new(input: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        Job {
            input: input.into(),
            output: output.into(),
            report: None,
        }
    }
}

/// Where the unit of a file came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitSource {
    /// The file declares it (3MF).
    Declared,
    /// The user chose it, for a file that declares none.
    Chosen,
    /// Nobody said: millimetres.
    Default,
}

impl UnitSource {
    /// A word for tables.
    pub fn label(self) -> &'static str {
        match self {
            UnitSource::Declared => "declared",
            UnitSource::Chosen => "chosen",
            UnitSource::Default => "default",
        }
    }
}

/// How the conversion of a file ended.
#[derive(Debug, Clone)]
pub enum Status {
    /// The result was written.
    Converted,
    /// Not converted: its result exists and replacing it was not asked for.
    Exists,
    /// Not converted: the model was refused or could not be read, or something went
    /// wrong when writing.
    Failed(Error),
    /// Not started: the batch was cancelled first.
    Cancelled,
}

/// Status of a file in one word, for tables and counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Written.
    Converted,
    /// Its result exists.
    Exists,
    /// The model was understood and cannot be converted: not a closed solid that
    /// can be repaired, several objects, a feature that is not supported, a format
    /// that is not read.
    Refused,
    /// The file could not be read, or the result could not be written.
    Failed,
    /// Cancelled before it started.
    Cancelled,
}

impl Verdict {
    /// The word of a table.
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Converted => "converted",
            Verdict::Exists => "exists",
            Verdict::Refused => "refused",
            Verdict::Failed => "failed",
            Verdict::Cancelled => "cancelled",
        }
    }
}

/// What became of one file.
#[derive(Debug, Clone)]
pub struct FileResult {
    /// The model.
    pub input: PathBuf,
    /// Where its result goes (or went).
    pub output: PathBuf,
    /// How it ended.
    pub status: Status,
    /// The format it was read as, once it was.
    pub format: Option<InputFormat>,
    /// The unit of the result and who said so, once it was decided.
    pub unit: Option<(LengthUnit, UnitSource)>,
    /// The unit that was asked for and not used: in a batch a file keeps the unit it
    /// declares (a 3MF in inches with `--unit mm` is written in inches). See
    /// [`FileResult::unit_notice`].
    pub ignored_unit: Option<LengthUnit>,
    /// Triangles of the model as read (before a repair).
    pub triangles: usize,
    /// What the reader, the repair and the export had to say.
    pub warnings: Vec<Warning>,
    /// What was written, for a converted file.
    pub report: Option<ExportReport>,
    /// The face report that was written; none when none was asked for, and none for a
    /// model that was not converted.
    pub face_report: Option<PathBuf>,
    /// The file that stopped it, for a model that was not converted because that file
    /// exists (its result, or its face report): see [`FileResult::existing_path`].
    pub existing: Option<PathBuf>,
    /// Seconds it took, from the first byte read to the last written.
    pub seconds: f64,
    /// Which object of its file this is the result of: one of the parts of a file that holds
    /// several objects and is written as a file each (`--objects separate`).
    pub object: Option<ObjectInfo>,
    /// How many objects the file holds, when it holds several (0 for a file of one): the result
    /// of all of them in one file (`--objects together`), or the parts of it that are one each.
    pub objects: usize,
    /// For a file of several objects that is written as a file each, the result of each object
    /// in the order of the file; this result then stands for the file as a whole and writes
    /// nothing itself. Empty otherwise. See [`FileResult::rows`].
    pub parts: Vec<FileResult>,
    /// What there is to say about the objects of the file besides what [`FileResult::warnings`]
    /// say, as sentences (which object a repair was about, how many were written).
    pub notes: Vec<String>,
}

impl FileResult {
    fn new(input: &Path, output: &Path, status: Status) -> Self {
        FileResult {
            input: input.to_path_buf(),
            output: output.to_path_buf(),
            status,
            format: None,
            unit: None,
            ignored_unit: None,
            triangles: 0,
            warnings: Vec::new(),
            report: None,
            face_report: None,
            existing: None,
            seconds: 0.0,
            object: None,
            objects: 0,
            parts: Vec::new(),
            notes: Vec::new(),
        }
    }

    /// The results that make a row each in a table or a summary: those of the objects for a file
    /// written as a file each, this one otherwise.
    pub fn rows(&self) -> Vec<&FileResult> {
        if self.parts.is_empty() {
            vec![self]
        } else {
            self.parts.iter().collect()
        }
    }

    /// Whether some of the objects of the file were written and some were not.
    pub fn is_partial(&self) -> bool {
        let written = self
            .parts
            .iter()
            .filter(|p| p.verdict() == Verdict::Converted)
            .count();
        written > 0 && written < self.parts.len()
    }

    /// The model, and the object of it when it is the result of one: `plate.3mf (gear)`, with
    /// the number of the object when the file gives it no name.
    pub fn label(&self) -> String {
        match &self.object {
            Some(info) => format!("{} ({})", self.input.display(), info.display_name()),
            None => self.input.display().to_string(),
        }
    }

    /// The file that exists and kept the model from being converted: its result, or
    /// its face report.
    pub fn existing_path(&self) -> &Path {
        self.existing.as_deref().unwrap_or(&self.output)
    }

    /// The result of something that was asked for and gave no model.
    pub fn from_problem(problem: &Problem) -> Self {
        let error = match &problem.kind {
            ProblemKind::Unsupported => Error::UnsupportedFormat(problem.reason()),
            _ => Error::io(
                &problem.argument,
                io::Error::new(io::ErrorKind::NotFound, problem.reason()),
            ),
        };
        FileResult::new(&problem.argument, Path::new(""), Status::Failed(error))
    }

    /// The sentence that says that the unit that was asked for was not used, in English, for
    /// the notices of a table and the summary: `--unit mm ignored: the file declares inches`.
    /// None when the unit asked for was used, or none was asked for.
    pub fn unit_notice(&self) -> Option<String> {
        let ignored = self.ignored_unit?;
        let (declared, _) = self.unit?;
        Some(format!(
            "--unit {} ignored: the file declares {}",
            ignored.symbol(),
            declared.name()
        ))
    }

    /// What there is to say about this model besides how it ended: what the reader, the
    /// repair and the export said, and then the unit notice.
    pub fn notices(&self) -> Vec<String> {
        self.warnings
            .iter()
            .map(ToString::to_string)
            .chain(self.notes.iter().cloned())
            .chain(self.unit_notice())
            .collect()
    }

    /// Whether the model was understood and refused, as opposed to not read.
    pub fn verdict(&self) -> Verdict {
        match &self.status {
            Status::Converted => Verdict::Converted,
            Status::Exists => Verdict::Exists,
            Status::Cancelled => Verdict::Cancelled,
            Status::Failed(
                Error::Unsuitable(_)
                | Error::SeveralObjects { .. }
                | Error::UnsupportedFeature { .. }
                | Error::UnsupportedFormat(_),
            ) => Verdict::Refused,
            Status::Failed(_) => Verdict::Failed,
        }
    }

    /// Why the file was not converted, in English on one line (empty for a converted
    /// file).
    pub fn reason(&self) -> String {
        match &self.status {
            Status::Converted => String::new(),
            Status::Exists => format!(
                "{} already exists (use --overwrite to replace it)",
                self.existing_path().display()
            ),
            Status::Cancelled => "cancelled before it started".into(),
            Status::Failed(Error::UnsupportedFormat(what)) => what.clone(),
            Status::Failed(Error::Unsuitable(blockers)) => blockers
                .iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join("; "),
            Status::Failed(error) => error.to_string().replace('\n', " "),
        }
    }
}

/// Converts one model into `output`, on its own: reads it, repairs it unless told
/// not to, gives it a unit, writes the result. A result that exists is left alone
/// (checked before the model is read) unless `options.overwrite`. Whatever goes
/// wrong is in the result: nothing is thrown, nobody else is concerned.
pub fn convert_file(input: &Path, output: &Path, options: &Options) -> FileResult {
    convert_job(&Job::new(input, output), options)
}

/// [`convert_file`] for a [`Job`]: with a face report when the job has a place for it.
/// Then neither the file nor the report is replaced unless `options.overwrite`, and
/// both are made from one [`analyse`](crate::analyse) (the faces are recognised once, and the report
/// says what the file holds).
pub fn convert_job(job: &Job, options: &Options) -> FileResult {
    let started = Instant::now();
    let mut result = FileResult::new(&job.input, &job.output, Status::Converted);
    result.status = convert_into(&mut result, job, options);
    result.seconds = started.elapsed().as_secs_f64();
    result
}

/// The first of the result and its face report that exists, unless a result may be replaced.
fn first_existing(output: &Path, report: Option<&Path>, options: &Options) -> Option<PathBuf> {
    if options.overwrite {
        return None;
    }
    std::iter::once(output)
        .chain(report)
        .find(|p| p.exists())
        .map(Path::to_path_buf)
}

/// Whether the name of the result and of its face report can be one (see [`check_file_name`]).
fn check_names(output: &Path, report: Option<&Path>) -> Result<(), Error> {
    std::iter::once(output)
        .chain(report)
        .try_for_each(crate::convert::check_file_name)
}

fn convert_into(result: &mut FileResult, job: &Job, options: &Options) -> Status {
    let (input, output) = (&job.input, &job.output);
    // The name of the face report is longer than the one of the result (`.report.json`,
    // against `.step`): with a model of 245 characters the result can be written and the
    // report cannot, and the result would be there without it. Nothing is written then.
    if let Err(error) = check_names(output, job.report.as_deref()) {
        return Status::Failed(error);
    }
    // `separate` names the results of a file after the objects it holds: they are looked for
    // when the file is read.
    if options.objects != Objects::Separate
        && let Some(path) = first_existing(output, job.report.as_deref(), options)
    {
        result.existing = Some(path);
        return Status::Exists;
    }
    let mut models = match options.objects {
        Objects::One => match load(input) {
            Ok(model) => vec![model],
            Err(error) => return Status::Failed(error),
        },
        Objects::Together | Objects::Separate => match load_objects(input) {
            Ok(file) => {
                result.warnings = file.warnings;
                file.objects
            }
            Err(error) => return Status::Failed(error),
        },
    };
    let single = models.len() == 1;
    result.format = Some(models[0].format);
    result.triangles = models.iter().map(|m| m.mesh.triangle_count()).sum();
    if single {
        result.warnings = models[0].warnings.clone();
    }
    for model in &mut models {
        if let Some(done) = options.repair.then(|| repair(model)).flatten() {
            *model = done.model;
            if single {
                result.warnings = model.warnings.clone();
            }
        }
    }
    let (unit, source) = match (models[0].declared_unit, options.unit) {
        (Some(declared), chosen) => {
            // The file keeps its unit; if another one was asked for, the result says so.
            result.ignored_unit = chosen.filter(|chosen| *chosen != declared);
            (declared, UnitSource::Declared)
        }
        (None, Some(chosen)) => (chosen, UnitSource::Chosen),
        (None, None) => (LengthUnit::default(), UnitSource::Default),
    };
    result.unit = Some((unit, source));
    if single
        && options.objects == Objects::Separate
        && let Some(path) = first_existing(output, job.report.as_deref(), options)
    {
        result.existing = Some(path);
        return Status::Exists;
    }
    for path in std::iter::once(output).chain(&job.report) {
        if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty())
            && let Err(error) = fs::create_dir_all(folder)
        {
            return Status::Failed(Error::io(folder, error));
        }
    }
    let export = ExportOptions {
        unit,
        overwrite: options.overwrite,
        compact: options.compact,
    };
    match models.as_slice() {
        [model] => write_one(
            result,
            model,
            output,
            job.report.as_deref(),
            &export,
            options,
        ),
        _ if options.objects == Objects::Together => {
            write_together(result, &models, job, &export, options)
        }
        _ => write_separate(result, &models, job, &export, options),
    }
}

/// Writes the result of one model, and its face report if `report` is a place for one: the file
/// and the report are made from the same faces.
fn write_one(
    result: &mut FileResult,
    model: &LoadedModel,
    output: &Path,
    report: Option<&Path>,
    export: &ExportOptions,
    options: &Options,
) -> Status {
    let made = match report {
        None => export_with_fit(
            model,
            OutputFormat::Step,
            output,
            export,
            options.faces,
            options.fit,
        )
        .map(|report| (report, None)),
        Some(_) => analyse_with_fit(model, options.faces, options.fit).and_then(|analysis| {
            let report = analysis.export(output, export)?;
            Ok((report, Some(analysis)))
        }),
    };
    let analysis = match made {
        Ok((report, analysis)) => {
            result.warnings.extend(report.warnings.iter().cloned());
            result.report = Some(report);
            analysis
        }
        Err(Error::OutputExists(path)) => {
            result.existing = Some(path);
            return Status::Exists;
        }
        Err(error) => return Status::Failed(error),
    };
    // The file is there; the report comes from the same faces.
    if let (Some(path), Some(analysis)) = (report, analysis) {
        match analysis.write_report(path, export) {
            Ok(()) => result.face_report = Some(path.to_path_buf()),
            Err(error) => return Status::Failed(error),
        }
    }
    Status::Converted
}

/// The objects of a file as the solids of the one result (`--objects together`): all or nothing.
/// A face report is about one object, and the file holds several: there is none.
fn write_together(
    result: &mut FileResult,
    models: &[LoadedModel],
    job: &Job,
    export: &ExportOptions,
    options: &Options,
) -> Status {
    result.objects = models.len();
    for model in models {
        for warning in &model.warnings {
            let name = model
                .object
                .as_ref()
                .map_or_else(String::new, ObjectInfo::display_name);
            result.notes.push(format!("{name}: {warning}"));
        }
    }
    match export_together(
        models,
        OutputFormat::Step,
        &job.output,
        export,
        options.faces,
        options.fit,
    ) {
        Ok(report) => {
            result.warnings.extend(report.warnings.iter().cloned());
            result.report = Some(report);
        }
        Err(Error::OutputExists(path)) => {
            result.existing = Some(path);
            return Status::Exists;
        }
        Err(error) => return Status::Failed(error),
    }
    if job.report.is_some() {
        result.notes.push(
            "no face report: the file holds several objects written together \
             (--objects separate writes one for each object)"
                .into(),
        );
    }
    Status::Converted
}

/// The objects of a file as a result each (`--objects separate`), next to one another: an object
/// that cannot be written does not stop the others, and the result of the file is that of the
/// first that was not (written, or none).
fn write_separate(
    result: &mut FileResult,
    models: &[LoadedModel],
    job: &Job,
    export: &ExportOptions,
    options: &Options,
) -> Status {
    let names: Vec<Option<String>> = models
        .iter()
        .map(|m| m.object.as_ref().and_then(|o| o.name.clone()))
        .collect();
    result.objects = models.len();
    for (model, stem) in models.iter().zip(object_stems(&names)) {
        let started = Instant::now();
        let output = beside(&job.output, &stem);
        let report = job.report.as_deref().map(|r| report_beside(r, &output));
        let mut part = FileResult::new(&job.input, &output, Status::Converted);
        part.format = result.format;
        part.unit = result.unit;
        part.triangles = model.mesh.triangle_count();
        part.warnings = model.warnings.clone();
        part.object = model.object.clone();
        part.objects = models.len();
        part.status = match check_names(&output, report.as_deref()) {
            Err(error) => Status::Failed(error),
            Ok(()) => match first_existing(&output, report.as_deref(), options) {
                Some(path) => {
                    part.existing = Some(path);
                    Status::Exists
                }
                None => write_one(
                    &mut part,
                    model,
                    &output,
                    report.as_deref(),
                    export,
                    options,
                ),
            },
        };
        part.seconds = started.elapsed().as_secs_f64();
        result.parts.push(part);
    }
    let written = result
        .parts
        .iter()
        .filter(|p| p.verdict() == Verdict::Converted)
        .count();
    let total = models.len();
    result.notes.push(if written == total {
        format!("{total} objects written as separate files (--objects together writes one file)")
    } else {
        format!("{total} objects, {written} written as separate files")
    });
    match result
        .parts
        .iter()
        .find(|p| p.verdict() != Verdict::Converted)
    {
        Some(first) => {
            result.existing = first.existing.clone();
            first.status.clone()
        }
        None => Status::Converted,
    }
}

/// The result of an object next to `output`, the result of its file: `plate.step` has
/// `plate-gear.step`.
fn beside(output: &Path, stem: &str) -> PathBuf {
    let mut name = output.file_stem().unwrap_or_default().to_os_string();
    name.push(format!("-{stem}."));
    name.push(OutputFormat::Step.extension());
    output.with_file_name(name)
}

/// The face report of an object, in the folder and in the form of the report of its file, named
/// after the result of the object.
fn report_beside(report: &Path, output: &Path) -> PathBuf {
    let extension = if crate::inspect::report_is_csv(report) {
        "report.csv"
    } else {
        "report.json"
    };
    let mut name = output.file_stem().unwrap_or_default().to_os_string();
    name.push(format!(".{extension}"));
    report.with_file_name(name)
}

// --- Converting all -------------------------------------------------------------------

/// How many workers, and how much memory they may use together.
#[derive(Debug, Clone, Copy)]
pub struct Workers {
    /// Files converted at the same time (1 to [`MAX_JOBS`]).
    pub jobs: usize,
    /// The sum of the estimates ([`estimated_memory`]) of the files being converted
    /// may not exceed this, unless a single file is being converted.
    pub memory_budget: u64,
}

impl Default for Workers {
    fn default() -> Self {
        Workers {
            jobs: default_jobs(),
            memory_budget: DEFAULT_MEMORY_BUDGET,
        }
    }
}

/// What happens during a run.
#[derive(Debug)]
pub enum Event<'a> {
    /// A worker starts the file at this place of the list.
    Started {
        /// The place in the list given to [`run`].
        index: usize,
    },
    /// The file at this place of the list is done (or was cancelled).
    Finished {
        /// The place in the list given to [`run`].
        index: usize,
        /// What became of it.
        result: &'a FileResult,
    },
}

/// A rough estimate of the peak memory, in bytes, of converting `path`: about eight
/// times the size of an STL, OBJ or PLY file (a 100 MB STL of two million triangles
/// measured 800 MB), forty times the size of a zipped 3MF, and 32 MiB besides. With a
/// face report (`with_report`) the faces are kept to write it, which takes about
/// 60 % more (the same file measured 1.27 GB): thirteen and sixty-five times.
pub fn estimated_memory(path: &Path, with_report: bool) -> u64 {
    let bytes = fs::metadata(path).map_or(0, |m| m.len());
    let factor = match (InputFormat::from_path(path), with_report) {
        (Some(InputFormat::ThreeMf), false) => 40,
        (Some(InputFormat::ThreeMf), true) => 65,
        (_, false) => 8,
        (_, true) => 13,
    };
    BASE_MEMORY.saturating_add(bytes.saturating_mul(factor))
}

/// What the workers share.
struct Queue {
    next: usize,
    in_flight: u64,
}

/// Converts `jobs` (each a model and where its result goes) with `workers`, in the
/// order of the list: a worker takes the next file when the estimated memory of the
/// files being converted plus its own fits the budget, or when it is the only one.
/// When `cancel` is set no new file is started (the ones being converted finish) and
/// the others end as [`Status::Cancelled`]. `on_event` is called from the workers,
/// for every file that is started once when it starts and once when it ends, and for
/// every file that is not started because of the cancellation once, as ended. The
/// results are in the order of the list.
pub fn run(
    jobs: &[Job],
    options: &Options,
    workers: Workers,
    cancel: &AtomicBool,
    on_event: &(dyn Fn(Event<'_>) + Sync),
) -> Vec<FileResult> {
    let total = jobs.len();
    let weights: Vec<u64> = jobs
        .iter()
        .map(|job| estimated_memory(&job.input, job.report.is_some()))
        .collect();
    let queue = Mutex::new(Queue {
        next: 0,
        in_flight: 0,
    });
    let changed = Condvar::new();
    let results: Mutex<Vec<Option<FileResult>>> = Mutex::new((0..total).map(|_| None).collect());
    let budget = workers.memory_budget;

    let work = || {
        loop {
            let (index, weight) = {
                let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if queue.next >= total || cancel.load(Ordering::SeqCst) {
                        return;
                    }
                    let weight = weights[queue.next];
                    if queue.in_flight == 0 || queue.in_flight.saturating_add(weight) <= budget {
                        let index = queue.next;
                        queue.next += 1;
                        queue.in_flight += weight;
                        break (index, weight);
                    }
                    queue = changed.wait(queue).unwrap_or_else(|e| e.into_inner());
                }
            };
            let job = &jobs[index];
            on_event(Event::Started { index });
            // A bug in the conversion of one file must not end the batch.
            let result = catch_unwind(AssertUnwindSafe(|| convert_job(job, options)))
                .unwrap_or_else(|panic| {
                    let message = panic
                        .downcast_ref::<&str>()
                        .map(|s| (*s).to_string())
                        .or_else(|| panic.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "unknown".into());
                    FileResult::new(
                        &job.input,
                        &job.output,
                        Status::Failed(Error::io(
                            &job.input,
                            io::Error::other(format!("internal error: {message}")),
                        )),
                    )
                });
            on_event(Event::Finished {
                index,
                result: &result,
            });
            results.lock().unwrap_or_else(|e| e.into_inner())[index] = Some(result);
            queue.lock().unwrap_or_else(|e| e.into_inner()).in_flight -= weight;
            changed.notify_all();
        }
    };

    let threads = workers.jobs.clamp(1, MAX_JOBS).min(total.max(1));
    std::thread::scope(|scope| {
        for _ in 1..threads {
            // A thread that cannot be made is not fatal: the others do the work.
            let _ = std::thread::Builder::new()
                .stack_size(WORKER_STACK)
                .spawn_scoped(scope, work);
        }
        work();
    });

    let mut results = results.into_inner().unwrap_or_else(|e| e.into_inner());
    for (index, slot) in results.iter_mut().enumerate() {
        if slot.is_none() {
            let job = &jobs[index];
            let result = FileResult::new(&job.input, &job.output, Status::Cancelled);
            on_event(Event::Finished {
                index,
                result: &result,
            });
            *slot = Some(result);
        }
    }
    results.into_iter().flatten().collect()
}

// --- Summing up -----------------------------------------------------------------------

/// How many files ended each way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    /// Written.
    pub converted: usize,
    /// Left alone because the result exists.
    pub exists: usize,
    /// Understood and refused.
    pub refused: usize,
    /// Not read, or not written.
    pub failed: usize,
    /// Never started.
    pub cancelled: usize,
    /// Files of several objects of which some were written and some were not (each of them
    /// counted here and in none of the others).
    pub partial: usize,
    /// The results there are: a file of several objects that is written as a file each has one
    /// for each object, any other file has one.
    pub results: usize,
}

impl Totals {
    /// How many files there were.
    pub fn files(&self) -> usize {
        self.converted + self.exists + self.refused + self.failed + self.cancelled + self.partial
    }

    /// Whether every file was converted (and there was at least one).
    pub fn all_converted(&self) -> bool {
        self.files() > 0 && self.converted == self.files()
    }
}

/// Counts how the files ended.
pub fn totals(results: &[FileResult]) -> Totals {
    let mut totals = Totals::default();
    for result in results {
        totals.results += result.rows().len();
        if result.is_partial() {
            totals.partial += 1;
            continue;
        }
        match result.verdict() {
            Verdict::Converted => totals.converted += 1,
            Verdict::Exists => totals.exists += 1,
            Verdict::Refused => totals.refused += 1,
            Verdict::Failed => totals.failed += 1,
            Verdict::Cancelled => totals.cancelled += 1,
        }
    }
    totals
}

/// The names of the columns of the machine-readable summary, in order.
pub const COLUMNS: [&str; 22] = [
    "file",
    "output",
    "face_report",
    "format",
    "result",
    "reason",
    "unit",
    "unit_source",
    "triangles",
    "faces",
    "planar_faces",
    "curved_faces",
    "loose_faces",
    "solids",
    "max_deviation",
    "mean_deviation",
    "output_bytes",
    "seconds",
    "notes",
    "object",
    "object_number",
    "objects",
];

/// One value of the summary.
enum Cell {
    Text(String),
    Number(f64),
    Count(usize),
    Empty,
}

/// The values of `result`, in the order of [`COLUMNS`].
fn cells(result: &FileResult) -> Vec<Cell> {
    let report = result.report.as_ref();
    let count = |value: Option<usize>| value.map_or(Cell::Empty, Cell::Count);
    vec![
        Cell::Text(result.input.display().to_string()),
        if result.output.as_os_str().is_empty() {
            Cell::Empty
        } else {
            Cell::Text(result.output.display().to_string())
        },
        result
            .face_report
            .as_ref()
            .map_or(Cell::Empty, |p| Cell::Text(p.display().to_string())),
        result
            .format
            .map_or(Cell::Empty, |f| Cell::Text(f.name().into())),
        Cell::Text(result.verdict().label().into()),
        Cell::Text(result.reason()),
        result
            .unit
            .map_or(Cell::Empty, |(u, _)| Cell::Text(u.symbol().into())),
        result
            .unit
            .map_or(Cell::Empty, |(_, s)| Cell::Text(s.label().into())),
        Cell::Count(result.triangles),
        count(report.map(|r| r.faces)),
        count(report.map(|r| r.planar_faces)),
        count(report.map(|r| r.curved_faces())),
        count(report.map(|r| r.loose_faces())),
        count(report.map(|r| r.solids)),
        report.map_or(Cell::Empty, |r| Cell::Number(r.max_deviation)),
        report.map_or(Cell::Empty, |r| Cell::Number(r.mean_deviation)),
        report.map_or(Cell::Empty, |r| Cell::Count(r.bytes as usize)),
        Cell::Number(result.seconds),
        Cell::Text(result.notices().join("; ")),
        result
            .object
            .as_ref()
            .and_then(|o| o.name.clone())
            .map_or(Cell::Empty, Cell::Text),
        result
            .object
            .as_ref()
            .map_or(Cell::Empty, |o| Cell::Count(o.number)),
        count((result.objects > 0).then_some(result.objects)),
    ]
}

/// Writes a summary (the text of [`to_json`] or [`to_csv`]) to `path`, with the folders it
/// needs, through a temporary file that is renamed when it is complete: the file is whole
/// or it is not there (a full disk used to leave it cut). One that exists is replaced.
///
/// # Errors
/// The folder or the file could not be made or written.
pub fn write_summary(path: &Path, text: &str) -> Result<(), Error> {
    if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(folder).map_err(|e| Error::io(folder, e))?;
    }
    crate::convert::write_atomically(path, |writer| io::Write::write_all(writer, text.as_bytes()))
}

/// The summary as JSON: `{"files": [{"file": ..., "result": ...}, ...], "totals": {...}}`, a row
/// for each result (see [`FileResult::rows`]).
pub fn to_json(results: &[FileResult]) -> String {
    let mut out = String::from("{\n  \"files\": [");
    for (i, result) in results.iter().flat_map(FileResult::rows).enumerate() {
        out.push_str(if i == 0 { "\n    {" } else { ",\n    {" });
        for (k, (name, cell)) in COLUMNS.iter().zip(cells(result)).enumerate() {
            if k > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "\"{name}\": ");
            match cell {
                Cell::Text(text) => out.push_str(&quoted(&text)),
                Cell::Number(n) if n.is_finite() => {
                    let _ = write!(out, "{n}");
                }
                Cell::Number(_) | Cell::Empty => out.push_str("null"),
                Cell::Count(n) => {
                    let _ = write!(out, "{n}");
                }
            }
        }
        out.push('}');
    }
    let t = totals(results);
    let _ = write!(
        out,
        "\n  ],\n  \"totals\": {{\"files\": {}, \"converted\": {}, \"exists\": {}, \"refused\": {}, \
         \"failed\": {}, \"cancelled\": {}, \"partial\": {}, \"results\": {}}}\n}}\n",
        t.files(),
        t.converted,
        t.exists,
        t.refused,
        t.failed,
        t.cancelled,
        t.partial,
        t.results
    );
    out
}

/// The summary as CSV (a header row, then a row per result; fields with a comma, a
/// quote or a line break are quoted).
pub fn to_csv(results: &[FileResult]) -> String {
    let mut out = COLUMNS.join(",");
    out.push('\n');
    for result in results.iter().flat_map(FileResult::rows) {
        let row: Vec<String> = cells(result)
            .into_iter()
            .map(|cell| match cell {
                Cell::Text(text) => csv_field(&text),
                Cell::Number(n) if n.is_finite() => n.to_string(),
                Cell::Number(_) | Cell::Empty => String::new(),
                Cell::Count(n) => n.to_string(),
            })
            .collect();
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests;
