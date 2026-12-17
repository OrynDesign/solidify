// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! `solidify convert` with several models: what is asked, how it runs, what is printed.
//!
//! The work is done by `solidify_core::batch`, which the window uses too; this module
//! reads the options of a batch, prints a line per model as it ends, and the table
//! and the totals at the end (see `doc/design/batch-design.md`).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use solidify_core::batch::{
    self, Entry, Event, FileResult, Input, Job, Options, Selection, Totals, Verdict, Workers,
};
use solidify_core::{InputFormat, format_distance};

/// The options that only a batch has. With none of them and a single file a
/// conversion is a single one, as it always was.
#[derive(Debug, Default, PartialEq)]
pub struct Settings {
    /// Go into the subfolders.
    pub recursive: bool,
    /// The formats that a folder or a pattern gives; empty means all.
    pub only: Vec<InputFormat>,
    /// Where the results go; empty means next to the models.
    pub out_dir: Option<PathBuf>,
    /// How many models are converted at a time; `None` is the default.
    pub jobs: Option<usize>,
    /// A file for the machine-readable summary.
    pub summary: Option<PathBuf>,
    /// No line per model while it runs.
    pub quiet: bool,
    /// A folder for the face reports, one per converted model (see `--report-dir`).
    pub report_dir: Option<PathBuf>,
    /// The face reports are CSV, not JSON.
    pub report_csv: bool,
    /// A file of several objects gives a file for each object (`--objects separate`), not one
    /// file with all of them as solids.
    pub separate: bool,
}

impl Settings {
    /// Whether no option of a batch was given.
    pub fn is_default(&self) -> bool {
        *self == Settings::default()
    }
}

/// The kinds of summary file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryKind {
    Json,
    Csv,
}

/// The kind of summary that `path` asks for, by its extension.
pub fn summary_kind(path: &Path) -> Option<SummaryKind> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "json" => Some(SummaryKind::Json),
        "csv" => Some(SummaryKind::Csv),
        _ => None,
    }
}

/// `stl,3mf`: the formats named, in any case.
pub fn parse_formats(list: &str) -> Result<Vec<InputFormat>, String> {
    let mut formats = Vec::new();
    for word in list.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let format = InputFormat::ALL
            .iter()
            .copied()
            .find(|f| f.extensions().contains(&word.to_ascii_lowercase().as_str()))
            .ok_or_else(|| {
                format!(
                    "`--only` knows {}, not `{word}`",
                    InputFormat::ALL
                        .iter()
                        .map(|f| f.extensions()[0])
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?;
        if !formats.contains(&format) {
            formats.push(format);
        }
    }
    if formats.is_empty() {
        return Err("`--only` needs formats, such as `stl,3mf`".into());
    }
    Ok(formats)
}

/// The number of models converted at a time.
pub fn parse_jobs(text: &str) -> Result<usize, String> {
    match text.trim().parse::<usize>() {
        Ok(n) if (1..=batch::MAX_JOBS).contains(&n) => Ok(n),
        _ => Err(format!(
            "`--jobs` needs a number from 1 to {}, not `{text}`",
            batch::MAX_JOBS
        )),
    }
}

/// Converts what `inputs` name, prints what happens, and says whether all went well:
/// success when every model was converted, failure otherwise.
pub fn run(inputs: &[PathBuf], settings: &Settings, options: &Options) -> Result<ExitCode, String> {
    // A summary that cannot be written is found out before the work, not after it.
    if let Some(file) = &settings.summary
        && file.exists()
        && !options.overwrite
    {
        return Err(format!(
            "{} already exists; use --overwrite to replace it or choose another file",
            file.display()
        ));
    }

    // A folder for the results that is a file would fail every model, after it was read.
    for (option, folder) in [
        ("--out-dir", &settings.out_dir),
        ("--report-dir", &settings.report_dir),
    ] {
        if let Some(folder) = folder
            && folder.exists()
            && !folder.is_dir()
        {
            return Err(format!(
                "`{option}` names {}, which is a file, not a folder",
                folder.display()
            ));
        }
    }

    let selection = Selection {
        recursive: settings.recursive,
        formats: settings.only.clone(),
    };
    let entries = batch::collect(inputs, &selection);
    let models: Vec<Input> = entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Input(input) => Some(input.clone()),
            Entry::Problem(_) => None,
        })
        .collect();
    let outputs = batch::output_paths(&models, settings.out_dir.as_deref());
    // A face report per model, named after its result, in the folder asked for.
    let reports: Vec<Option<PathBuf>> = match &settings.report_dir {
        Some(dir) => batch::report_paths(&models, &outputs, dir, settings.report_csv)
            .into_iter()
            .map(Some)
            .collect(),
        None => vec![None; models.len()],
    };
    let files: Vec<Job> = models
        .iter()
        .zip(outputs)
        .zip(reports)
        .map(|((model, output), report)| Job {
            input: model.path.clone(),
            output,
            report,
        })
        .collect();

    let total = entries.len();
    let done = AtomicUsize::new(0);
    // `outln!`, not `println!`: a closed pipe must not take a worker down.
    let say = |line: &str| outln!("{line}");
    if !settings.quiet {
        for entry in &entries {
            if let Entry::Problem(problem) = entry {
                let result = FileResult::from_problem(problem);
                let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                say(&format!("[{n}/{total}] {}", progress(&result)));
            }
        }
    }
    let workers = Workers {
        jobs: settings.jobs.unwrap_or_else(batch::default_jobs),
        ..Workers::default()
    };
    if !settings.quiet && !files.is_empty() {
        say(&format!(
            "Converting {} at a time.",
            workers.jobs.clamp(1, files.len())
        ));
    }
    let on_event = |event: Event<'_>| {
        if !settings.quiet
            && let Event::Finished { result, .. } = event
        {
            let n = done.fetch_add(1, Ordering::SeqCst) + 1;
            say(&format!("[{n}/{total}] {}", progress(result)));
        }
    };
    let mut ran = batch::run(&files, options, workers, &AtomicBool::new(false), &on_event)
        .into_iter()
        .map(Some)
        .collect::<Vec<_>>();

    // Back in the order that was asked for, with what was not a model where it was.
    let mut next = 0;
    let results: Vec<FileResult> = entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Input(_) => {
                next += 1;
                ran[next - 1].take()
            }
            Entry::Problem(problem) => Some(FileResult::from_problem(problem)),
        })
        .collect();

    if !settings.quiet {
        // What was printed while it ran is set apart from the table.
        outln!();
    }
    out!("{}", table(&results));
    let notices = notices(&results);
    if !notices.is_empty() {
        outln!("\nNotices:");
        out!("{notices}");
    }
    let sum = batch::totals(&results);
    outln!("\n{}", totals_line(&sum));
    if let Some(dir) = &settings.report_dir {
        outln!("{}", reports_line(&results, dir));
    }

    if let Some(file) = &settings.summary {
        let text = match summary_kind(file) {
            Some(SummaryKind::Csv) => batch::to_csv(&results),
            _ => batch::to_json(&results),
        };
        match batch::write_summary(file, &text) {
            Ok(()) => outln!("Summary written to {}.", file.display()),
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(if sum.all_converted() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// The line about a model that has ended.
fn progress(result: &FileResult) -> String {
    let name = result.input.display();
    if !result.parts.is_empty() {
        let ended: Vec<String> = [
            Verdict::Converted,
            Verdict::Exists,
            Verdict::Refused,
            Verdict::Failed,
            Verdict::Cancelled,
        ]
        .into_iter()
        .filter_map(|verdict| {
            let n = result
                .parts
                .iter()
                .filter(|p| p.verdict() == verdict)
                .count();
            (n > 0).then(|| format!("{n} {}", verdict.label()))
        })
        .collect();
        return format!(
            "{name}: {} objects: {}",
            result.parts.len(),
            ended.join(", ")
        );
    }
    match (result.verdict(), &result.report) {
        (Verdict::Converted, Some(report)) => {
            let face_report = result
                .face_report
                .as_ref()
                .map_or(String::new(), |p| format!(", {}", p.display()));
            format!(
                "{name}: converted, {} faces ({} loose) -> {}{face_report}",
                report.faces,
                report.loose_faces(),
                result.output.display()
            )
        }
        (verdict, _) => format!("{name}: {}: {}", verdict.label(), result.reason()),
    }
}

/// The notices of every model that has any, one per line, under the name of the model (and of the
/// object, for a file written as a file each): what was repaired, how many objects were written,
/// and that a unit that was asked for was not used.
fn notices(results: &[FileResult]) -> String {
    let mut out = String::new();
    for row in results
        .iter()
        .flat_map(|r| std::iter::once(r).chain(&r.parts))
    {
        for notice in row.notices() {
            let _ = writeln!(out, "  {}: {notice}", row.label());
        }
    }
    out
}

/// The line about the face reports: how many were written and where, and that a model
/// that was not converted has none.
pub fn reports_line(results: &[FileResult], dir: &Path) -> String {
    let rows: Vec<&FileResult> = results.iter().flat_map(FileResult::rows).collect();
    let written = rows.iter().filter(|r| r.face_report.is_some()).count();
    // A file of several objects written together is converted and has no report: its notice says so.
    let together = rows
        .iter()
        .filter(|r| r.face_report.is_none() && r.objects > 0 && r.verdict() == Verdict::Converted)
        .count();
    let without = rows.len() - written - together;
    let mut line = format!("Face reports: {written} written in {}", dir.display());
    if without > 0 {
        let _ = write!(
            line,
            "; none for the {without} model{} that {} not converted",
            if without == 1 { "" } else { "s" },
            if without == 1 { "was" } else { "were" }
        );
    }
    if together > 0 {
        let _ = write!(
            line,
            "; none for the {together} file{} of several objects written together",
            if together == 1 { "" } else { "s" }
        );
    }
    line.push('.');
    line
}

/// "Batch: 3 files: 1 converted, 1 refused, 1 skipped (result exists)." A file of several
/// objects written as a file each is told with its results: "Batch: 2 files (4 results): ...".
pub fn totals_line(totals: &Totals) -> String {
    let files = totals.files();
    let mut parts = Vec::new();
    for (count, what) in [
        (totals.converted, "converted"),
        (totals.partial, "partial (some objects not written)"),
        (totals.refused, "refused"),
        (totals.failed, "failed"),
        (totals.exists, "skipped (result exists)"),
        (totals.cancelled, "cancelled"),
    ] {
        if count > 0 {
            parts.push(format!("{count} {what}"));
        }
    }
    let results = if totals.results <= files {
        String::new()
    } else {
        format!(" ({} results)", totals.results)
    };
    format!(
        "Batch: {files} file{}{results}: {}.",
        if files == 1 { "" } else { "s" },
        parts.join(", ")
    )
}

/// The longest a file name is written in the table before its beginning is cut.
const NAME_WIDTH: usize = 48;

fn shorten(name: &str) -> String {
    let count = name.chars().count();
    if count <= NAME_WIDTH {
        return name.to_string();
    }
    let tail: String = name.chars().skip(count - (NAME_WIDTH - 3)).collect();
    format!("...{tail}")
}

/// The table of results: a row per result, in the order that was asked for. A table that has a file
/// of several objects has the column `Object` too: the name of the object, or `all N` for the
/// result of the objects written together.
pub fn table(results: &[FileResult]) -> String {
    let rows_of: Vec<&FileResult> = results.iter().flat_map(FileResult::rows).collect();
    let with_objects = rows_of.iter().any(|r| r.objects > 0);
    let mut header = vec!["File"];
    // Numbers are lined up on the right, words on the left.
    let mut right = vec![false];
    if with_objects {
        header.push("Object");
        right.push(false);
    }
    header.extend(["Result", "Faces", "Loose", "Deviation", "Time", "Reason"]);
    right.extend([false, true, true, false, true, false]);
    let rows: Vec<Vec<String>> = rows_of
        .iter()
        .map(|result| {
            let dash = || "-".to_string();
            let (faces, loose, deviation) = match (&result.report, result.unit) {
                (Some(report), Some((unit, _))) => (
                    report.faces.to_string(),
                    report.loose_faces().to_string(),
                    format!(
                        "{} {}",
                        format_distance(report.max_deviation),
                        unit.symbol()
                    ),
                ),
                _ => (dash(), dash(), dash()),
            };
            let mut row = vec![shorten(&result.input.display().to_string())];
            if with_objects {
                row.push(match &result.object {
                    Some(info) => info.display_name(),
                    None if result.objects > 0 => format!("all {}", result.objects),
                    None => dash(),
                });
            }
            row.extend([
                result.verdict().label().to_string(),
                faces,
                loose,
                deviation,
                format!("{:.1}s", result.seconds),
                result.reason(),
            ]);
            row
        })
        .collect();
    let columns = header.len();
    let widths: Vec<usize> = (0..columns)
        .map(|c| {
            rows.iter()
                .map(|row| row[c].chars().count())
                .chain([header[c].chars().count()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cells: Vec<&str>| {
        let mut out = String::new();
        for (c, cell) in cells.iter().enumerate() {
            if c == columns - 1 {
                out.push_str(cell);
            } else if right[c] {
                let _ = write!(out, "{cell:>w$}  ", w = widths[c]);
            } else {
                let _ = write!(out, "{cell:<w$}  ", w = widths[c]);
            }
        }
        out.truncate(out.trim_end().len());
        out.push('\n');
        out
    };
    let mut out = line(header.clone());
    for row in &rows {
        out.push_str(&line(row.iter().map(String::as_str).collect()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use solidify_core::batch::{Problem, ProblemKind};

    #[test]
    fn formats_are_named_by_extension_in_any_case_and_once() {
        assert_eq!(
            parse_formats("STL, 3mf,stl").unwrap(),
            [InputFormat::Stl, InputFormat::ThreeMf]
        );
        assert_eq!(parse_formats("ply").unwrap(), [InputFormat::Ply]);
        let message = parse_formats("stl,dxf").unwrap_err();
        assert!(
            message.contains("dxf") && message.contains("stl, 3mf, obj, ply"),
            "{message}"
        );
        assert!(parse_formats("").is_err());
        assert!(parse_formats(",").is_err());
    }

    #[test]
    fn jobs_are_a_number_from_one_to_the_limit() {
        assert_eq!(parse_jobs("1"), Ok(1));
        assert_eq!(parse_jobs(" 8 "), Ok(8));
        assert_eq!(parse_jobs("64"), Ok(64));
        for bad in ["0", "65", "-1", "two", "", "1.5"] {
            assert!(parse_jobs(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_summary_file_is_json_or_csv_by_its_extension() {
        assert_eq!(summary_kind(Path::new("a.json")), Some(SummaryKind::Json));
        assert_eq!(summary_kind(Path::new("dir/A.CSV")), Some(SummaryKind::Csv));
        assert_eq!(summary_kind(Path::new("a.txt")), None);
        assert_eq!(summary_kind(Path::new("json")), None);
    }

    #[test]
    fn no_option_of_a_batch_is_the_default() {
        assert!(Settings::default().is_default());
        for settings in [
            Settings {
                recursive: true,
                ..Settings::default()
            },
            Settings {
                quiet: true,
                ..Settings::default()
            },
            Settings {
                jobs: Some(2),
                ..Settings::default()
            },
            Settings {
                separate: true,
                ..Settings::default()
            },
        ] {
            assert!(!settings.is_default());
        }
    }

    fn problem(name: &str, kind: ProblemKind) -> FileResult {
        FileResult::from_problem(&Problem {
            argument: name.into(),
            kind,
        })
    }

    #[test]
    fn the_table_has_a_row_per_model_with_dashes_where_there_is_nothing() {
        let results = [
            problem("gone.stl", ProblemKind::Missing),
            problem("notes.txt", ProblemKind::Unsupported),
        ];
        let text = table(&results);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("File "), "{text}");
        assert!(lines[0].contains("Deviation") && lines[0].ends_with("Reason"));
        assert!(lines[1].starts_with("gone.stl"));
        assert!(lines[1].contains("failed") && lines[1].contains("no such file"));
        assert!(lines[2].contains("refused") && lines[2].contains("STL, 3MF, OBJ, PLY"));
        // The columns line up and nothing trails.
        let column = lines[0].find("Result").unwrap();
        assert_eq!(lines[1].find("failed"), Some(column));
        assert_eq!(lines[2].find("refused"), Some(column));
        assert!(lines.iter().all(|l| *l == l.trim_end()));
        assert!(lines[1].contains(" -  "), "{text}");
    }

    #[test]
    fn a_long_name_loses_its_beginning_not_its_end() {
        let name = format!("{}/part.stl", "folder".repeat(20));
        let short = shorten(&name);
        assert_eq!(short.chars().count(), NAME_WIDTH);
        assert!(short.starts_with("...") && short.ends_with("/part.stl"));
        assert_eq!(shorten("part.stl"), "part.stl");
    }

    #[test]
    fn the_line_about_the_face_reports_says_who_has_none() {
        let mut converted = problem("a.stl", ProblemKind::Missing);
        converted.face_report = Some("rep/a.report.json".into());
        let refused = problem("b.dxf", ProblemKind::Unsupported);
        assert_eq!(
            reports_line(std::slice::from_ref(&converted), Path::new("rep")),
            "Face reports: 1 written in rep."
        );
        assert_eq!(
            reports_line(&[converted.clone(), refused.clone()], Path::new("rep")),
            "Face reports: 1 written in rep; none for the 1 model that was not converted."
        );
        assert_eq!(
            reports_line(&[refused.clone(), refused], Path::new("rep")),
            "Face reports: 0 written in rep; none for the 2 models that were not converted."
        );
    }

    #[test]
    fn the_totals_line_counts_only_what_happened() {
        let totals = Totals {
            converted: 5,
            exists: 1,
            refused: 2,
            failed: 0,
            cancelled: 0,
            partial: 0,
            results: 8,
        };
        assert_eq!(
            totals_line(&totals),
            "Batch: 8 files: 5 converted, 2 refused, 1 skipped (result exists)."
        );
        // A file of several objects written as a file each: its results are told too.
        let objects = Totals {
            converted: 1,
            partial: 1,
            results: 5,
            ..Totals::default()
        };
        assert_eq!(
            totals_line(&objects),
            "Batch: 2 files (5 results): 1 converted, 1 partial (some objects not written)."
        );
        let one = Totals {
            converted: 1,
            ..Totals::default()
        };
        assert_eq!(totals_line(&one), "Batch: 1 file: 1 converted.");
    }
}
