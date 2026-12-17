// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! `solidify`: command-line converter.
//!
//! ```text
//! solidify model.stl                 convert next to the input
//! solidify convert model.stl -o out.step --unit mm
//! solidify convert models/ -r --out-dir out      a whole folder
//! solidify info model.stl            validation report only
//! solidify convert model.stl --report faces.json   also write what every face became
//! solidify info model.stl --report faces.csv       the same without converting
//! ```

// What the program prints goes through these, not `println!`: that panics when the
// other end of a pipe has gone (`solidify ... | head -1`, exit code 101 and a backtrace
// hint). A line that cannot be written is dropped and the work goes on, so a batch that
// was started is finished, its summary file is written and the exit code is the one of
// the work. A reader that went away is no error; anything else (a full disk behind
// `> file`) is remembered and said at the end, with exit code 1 (see `main`). They must
// come before `mod batch;`: that module uses them.
macro_rules! out {
    ($($arg:tt)+) => {{
        use std::io::Write as _;
        $crate::wrote(write!(std::io::stdout().lock(), $($arg)+));
    }};
}

macro_rules! outln {
    () => {{
        use std::io::Write as _;
        $crate::wrote(writeln!(std::io::stdout().lock()));
    }};
    ($($arg:tt)+) => {{
        use std::io::Write as _;
        $crate::wrote(writeln!(std::io::stdout().lock(), $($arg)+));
    }};
}

macro_rules! errln {
    ($($arg:tt)+) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr().lock(), $($arg)+);
    }};
}

mod batch;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use solidify_core::inspect::{REPORT_VERSION, report_is_csv};
use solidify_core::nurbs::StudyOptions;
use solidify_core::step::Compact;
use solidify_core::{
    Analysis, Error, ExportOptions, ExportReport, FaceKind, FaceMode, InputFormat, LengthUnit,
    LoadedModel, ObjectFile, Objects, OutputFormat, Warning, analyse_for_nurbs, analyse_with_fit,
    export_blockers, export_together, export_with_fit, format_distance, human_size, prepare,
    repair,
};

/// What the user asked for.
#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Version,
    /// `info`: `output` is never set; the other options matter only with `report`.
    Info(Convert),
    Convert(Convert),
}

/// The options of a conversion (and of the face report that `info` writes).
#[derive(Debug, PartialEq)]
struct Convert {
    /// Files, folders or patterns. One file is a single conversion; anything else, or
    /// any option of `batch`, is a batch (decided in `run_convert`, which can look).
    inputs: Vec<PathBuf>,
    output: Option<PathBuf>,
    /// The unit chosen with `--unit`; without it the unit the file declares, if it
    /// does, and millimetres if not.
    unit: Option<LengthUnit>,
    overwrite: bool,
    /// Do not repair a model that is not a closed solid: refuse it.
    no_repair: bool,
    /// Write every straight edge as a `LINE` and every plane with its reference direction, as the
    /// older versions did, instead of the smaller entities that are the default.
    no_compact: bool,
    /// Replace the free-form patches that fit within this distance (in the unit of the model) by faces on
    /// B-spline surfaces (`convert` of a single model only).
    nurbs: Option<f64>,
    /// With `nurbs`: write only the strips that one ball radius explains, as faces on the surface of their tubes, and
    /// not the patches fitted to their vertices.
    blends: bool,
    /// Where to write what every face became (JSON, or CSV when the name ends in `.csv`).
    report: Option<PathBuf>,
    /// What only a batch has.
    batch: batch::Settings,
}

/// The first error of writing to standard output that was not a reader that went away.
static OUTPUT_ERROR: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// What `out!` and `outln!` do with the result of a write: nothing for a closed pipe, and
/// the first other error is kept.
fn wrote(result: std::io::Result<()>) {
    if let Err(error) = result
        && error.kind() != std::io::ErrorKind::BrokenPipe
    {
        let _ = OUTPUT_ERROR.set(error.to_string());
    }
}

/// Why the program stopped.
enum Failure {
    /// The command line is wrong (exit code 2).
    Usage(String),
    /// The command was fine but failed (exit code 1).
    Runtime(String),
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure::Runtime(message)
    }
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let result = parse(args).map_err(Failure::Usage).and_then(run);
    let code = match result {
        Ok(code) => code,
        Err(Failure::Usage(message)) => {
            errln!("error: {message}\n\nTry `solidify --help`.");
            ExitCode::from(2)
        }
        Err(Failure::Runtime(message)) => {
            errln!("error: {message}");
            ExitCode::FAILURE
        }
    };
    // What was printed must have reached whoever reads it: a table that went to a full
    // disk is not a success.
    if let Some(error) = OUTPUT_ERROR.get() {
        errln!("error: cannot write to standard output: {error}");
        return ExitCode::FAILURE;
    }
    code
}

fn parse(args: Vec<OsString>) -> Result<Command, String> {
    // `convert --help`, `info -h` and `model.stl --help` show the help too, not an error.
    if args
        .iter()
        .any(|arg| matches!(arg.to_str(), Some("-h" | "--help")))
    {
        return Ok(Command::Help);
    }
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Ok(Command::Help);
    };
    match first.to_str() {
        Some("-h" | "--help" | "help") => Ok(Command::Help),
        Some("-V" | "--version") => Ok(Command::Version),
        Some("info") => parse_info(args.collect()),
        Some("convert") => parse_convert(args.collect()).map(Command::Convert),
        Some(flag) if flag.starts_with('-') => Err(format!("unknown option `{flag}`")),
        // Anything else is a file: `solidify model.stl` converts it.
        _ => parse_convert(std::iter::once(first).chain(args).collect()).map(Command::Convert),
    }
}

/// `info` takes the options of `convert` that shape the face report, and only with it.
fn parse_info(args: Vec<OsString>) -> Result<Command, String> {
    let options = parse_convert(args)?;
    if options.inputs.len() > 1 {
        return Err("`info` takes a single input file".into());
    }
    if !options.batch.is_default() {
        return Err("`info` takes a single model and none of the options of a batch".into());
    }
    if options.output.is_some() {
        return Err(
            "`info` writes no model: `-o` is for `convert` (the face report has `--report`)".into(),
        );
    }
    if options.no_compact {
        return Err(
            "`--no-compact` is for `convert`: the face report does not depend on it".into(),
        );
    }
    if options.nurbs.is_some() {
        return Err(
            "`--nurbs` and `--blends` are for `convert`: `info` and the face report do not have them"
                .into(),
        );
    }
    let others = options.unit.is_some() || options.overwrite || options.no_repair;
    if others && options.report.is_none() {
        return Err(
            "`info` takes `--unit`, `--overwrite` and `--no-repair` only together with `--report`"
                .into(),
        );
    }
    Ok(Command::Info(options))
}

fn parse_convert(args: Vec<OsString>) -> Result<Convert, String> {
    let mut inputs = Vec::new();
    let mut batch = batch::Settings::default();
    let mut output = None;
    let mut unit = None;
    let mut overwrite = false;
    let mut no_repair = false;
    let mut no_compact = false;
    let mut nurbs = None;
    let mut blends = false;
    let mut report = None;
    let mut objects_given = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-o" | "--output") => {
                let value = args.next().ok_or("`-o` needs a file name")?;
                if output.replace(PathBuf::from(value)).is_some() {
                    return Err("`-o` given more than once".into());
                }
            }
            Some("-u" | "--unit") => {
                let value = args.next().ok_or_else(|| {
                    format!(
                        "`--unit` needs a unit ({})",
                        LengthUnit::ALL.map(|u| u.symbol()).join(", ")
                    )
                })?;
                let value = value.to_str().ok_or("the unit is not valid text")?;
                if unit.replace(value.parse::<LengthUnit>()?).is_some() {
                    return Err("`--unit` given more than once".into());
                }
            }
            Some("--overwrite") => overwrite = true,
            Some("--no-repair") => no_repair = true,
            Some("--no-compact") => no_compact = true,
            Some(flag) if flag == "--nurbs" || flag.starts_with("--nurbs=") => {
                let tolerance = match flag.strip_prefix("--nurbs=") {
                    None => StudyOptions::default().tolerance,
                    Some(text) => text
                        .parse::<f64>()
                        .ok()
                        .filter(|t| t.is_finite() && *t > 0.0)
                        .ok_or_else(|| {
                            format!("`--nurbs=` needs a distance above zero, such as 0.002, not `{text}`")
                        })?,
                };
                if nurbs.replace(tolerance).is_some() {
                    return Err("`--nurbs` given more than once".into());
                }
            }
            Some("--blends") => blends = true,
            Some("--report") => {
                let value = args.next().ok_or("`--report` needs a file name")?;
                if report.replace(PathBuf::from(value)).is_some() {
                    return Err("`--report` given more than once".into());
                }
            }
            Some("-r" | "--recursive") => batch.recursive = true,
            Some("-q" | "--quiet") => batch.quiet = true,
            Some("--only") => {
                let value = args
                    .next()
                    .ok_or("`--only` needs formats, such as `stl,3mf`")?;
                let value = value.to_str().ok_or("the formats are not valid text")?;
                for format in batch::parse_formats(value)? {
                    if !batch.only.contains(&format) {
                        batch.only.push(format);
                    }
                }
            }
            Some("--out-dir") => {
                let value = args.next().ok_or("`--out-dir` needs a folder")?;
                if batch.out_dir.replace(PathBuf::from(value)).is_some() {
                    return Err("`--out-dir` given more than once".into());
                }
            }
            Some("-j" | "--jobs") => {
                let value = args.next().ok_or("`--jobs` needs a number")?;
                let value = value.to_str().ok_or("the number is not valid text")?;
                if batch.jobs.replace(batch::parse_jobs(value)?).is_some() {
                    return Err("`--jobs` given more than once".into());
                }
            }
            Some("--report-dir") => {
                let value = args.next().ok_or("`--report-dir` needs a folder")?;
                if batch.report_dir.replace(PathBuf::from(value)).is_some() {
                    return Err("`--report-dir` given more than once".into());
                }
            }
            Some("--report-csv") => batch.report_csv = true,
            Some("--objects") => {
                let value = args
                    .next()
                    .ok_or("`--objects` needs `separate` or `together`")?;
                if std::mem::replace(&mut objects_given, true) {
                    return Err("`--objects` given more than once".into());
                }
                match value.to_str() {
                    Some("separate") => batch.separate = true,
                    Some("together") => batch.separate = false,
                    _ => {
                        return Err(format!(
                            "`--objects` needs `separate` or `together`, not `{}`",
                            value.to_string_lossy()
                        ));
                    }
                }
            }
            Some("--summary") => {
                let value = args
                    .next()
                    .ok_or("`--summary` needs a .json or .csv file")?;
                let file = PathBuf::from(value);
                if batch::summary_kind(&file).is_none() {
                    return Err(format!(
                        "`--summary` writes JSON or CSV: the file name must end in .json or .csv, \
                         not `{}`",
                        file.display()
                    ));
                }
                if batch.summary.replace(file).is_some() {
                    return Err("`--summary` given more than once".into());
                }
            }
            Some(flag) if flag.starts_with('-') => {
                return Err(format!("unknown option `{flag}`"));
            }
            _ => inputs.push(PathBuf::from(&arg)),
        }
    }
    if inputs.is_empty() {
        return Err("missing input file".into());
    }
    if batch.report_csv && batch.report_dir.is_none() {
        return Err("`--report-csv` goes with `--report-dir`: it makes the reports CSV".into());
    }
    if report.is_some() && batch.report_dir.is_some() {
        return Err(
            "`--report` is for one model and `--report-dir` for several: use one of them".into(),
        );
    }
    if blends && nurbs.is_none() {
        nurbs = Some(StudyOptions::default().tolerance);
    }
    Ok(Convert {
        inputs,
        batch,
        output,
        unit,
        overwrite,
        no_repair,
        no_compact,
        nurbs,
        blends,
        report,
    })
}

fn run(command: Command) -> Result<ExitCode, Failure> {
    match command {
        Command::Help => {
            out!("{}", help());
            Ok(ExitCode::SUCCESS)
        }
        Command::Version => {
            outln!("solidify {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        Command::Info(options) => run_info(options)
            .map(|()| ExitCode::SUCCESS)
            .map_err(Failure::Runtime),
        Command::Convert(convert) => run_convert(convert),
    }
}

fn run_info(options: Convert) -> Result<(), String> {
    let mut file = load_objects(&options.inputs[0])?;
    if file.objects.len() > 1 {
        return info_objects(&options, &file);
    }
    let model = file.objects.remove(0);
    print_report(&model);
    let Some(report) = &options.report else {
        return Ok(());
    };
    // What `convert` would write: the model repaired if it needs it, in the unit it would use.
    check_report_path(report, &options.inputs[0], &options, None)?;
    let model = repaired(model, &options, false);
    let (unit, _) = choose_unit(options.unit, model.declared_unit);
    let analysis = analyse_with_fit(&model, FACES, FIT).map_err(explain)?;
    let export = ExportOptions {
        unit,
        overwrite: options.overwrite,
        ..ExportOptions::default()
    };
    analysis.write_report(report, &export).map_err(explain)?;
    outln!("{}", report_line(&analysis, report));
    Ok(())
}

/// `info` of a file that holds several objects: what the file says, then each object as a model of
/// its own, with what `convert` could do with it.
fn info_objects(options: &Convert, file: &ObjectFile) -> Result<(), String> {
    if options.report.is_some() {
        return Err(format!(
            "`--report` writes the report of one object, but {} holds {}: \
             `convert --objects separate --report-dir DIR` writes one for each",
            options.inputs[0].display(),
            file.objects.len()
        ));
    }
    for warning in &file.warnings {
        outln!("Warning       : {warning}");
    }
    for model in &file.objects {
        if let Some(info) = &model.object {
            let part = info
                .part_number
                .as_ref()
                .map_or(String::new(), |p| format!(", part number {p}"));
            outln!(
                "\nObject        : {} of {}, {}{part}",
                info.number,
                info.count,
                info.name.as_deref().unwrap_or("(no name)")
            );
        }
        print_report(model);
    }
    Ok(())
}

/// The model repaired when it is not a closed solid, unless told not to. With `announce`
/// the repairs are printed.
fn repaired(model: LoadedModel, options: &Convert, announce: bool) -> LoadedModel {
    match (!options.no_repair).then(|| repair(&model)).flatten() {
        Some(done) => {
            if announce {
                for note in done.repairs.warnings() {
                    errln!("warning: {note}");
                }
            }
            done.model
        }
        None => model,
    }
}

/// The compact entities, unless told not to.
fn compact_of(options: &Convert) -> Compact {
    if options.no_compact {
        Compact::OFF
    } else {
        Compact::default()
    }
}

/// How every conversion makes faces: the shapes recognised and aligned, and the search by fitting for
/// those that no circle leads to. It is the whole recognition, and there is no way to ask for less.
const FACES: FaceMode = FaceMode::Aligned;
const FIT: bool = true;

/// What the unit is, and who said so: the user, the file, or nobody.
fn choose_unit(chosen: Option<LengthUnit>, declared: Option<LengthUnit>) -> (LengthUnit, Origin) {
    match (chosen, declared) {
        (Some(chosen), Some(declared)) if chosen != declared => {
            errln!(
                "warning: --unit {chosen} overrides the unit the file declares ({})",
                declared.name()
            );
            (chosen, Origin::Chosen)
        }
        (Some(chosen), _) => (chosen, Origin::Chosen),
        (None, Some(declared)) => (declared, Origin::Declared),
        (None, None) => (LengthUnit::default(), Origin::Default),
    }
}

/// Stops before any work if the report could not be written afterwards: it must not be the
/// model or the converted file, and not exist unless `--overwrite` says it may be replaced.
fn check_report_path(
    report: &std::path::Path,
    input: &std::path::Path,
    options: &Convert,
    output: Option<&std::path::Path>,
) -> Result<(), String> {
    let same = |a: &std::path::Path, b: &std::path::Path| {
        a == b
            || matches!(
                (std::fs::canonicalize(a), std::fs::canonicalize(b)),
                (Ok(a), Ok(b)) if a == b
            )
    };
    if same(report, input) {
        return Err(format!(
            "the report would replace the model {}; choose another name for `--report`",
            report.display()
        ));
    }
    if output.is_some_and(|output| same(report, output)) {
        return Err(format!(
            "the report and the converted file would both be {}; choose another name for `--report`",
            report.display()
        ));
    }
    solidify_core::convert::check_file_name(report).map_err(|e| e.to_string())?;
    if !options.overwrite && report.exists() {
        return Err(format!(
            "{} already exists; use --overwrite to replace it or choose another name for `--report`",
            report.display()
        ));
    }
    // The folder is not made for a single report (nor for `-o`): say so before the work,
    // not after the STEP file was written.
    if let Some(folder) = report.parent().filter(|p| !p.as_os_str().is_empty())
        && !folder.is_dir()
    {
        return Err(format!(
            "the folder {} of the report does not exist; make it or choose another name for `--report`",
            folder.display()
        ));
    }
    Ok(())
}

/// One line about a face report that was written.
fn report_line(analysis: &Analysis, path: &std::path::Path) -> String {
    let totals = analysis.totals();
    let leftover = totals.of(FaceKind::Leftover);
    let format = if report_is_csv(path) {
        "CSV".to_string()
    } else {
        format!("JSON, version {REPORT_VERSION}")
    };
    let left = if leftover.triangles == 0 {
        "every triangle belongs to a recognised face".to_string()
    } else {
        format!(
            "{} triangles in {} patches were not recognised",
            leftover.triangles, totals.patches
        )
    };
    format!(
        "Face report: {} ({format}): {} recognised faces, {left}.",
        path.display(),
        analysis.faces().len(),
    )
}

/// A single conversion or a batch? One name that is a file (or that is nothing, and
/// then says so) and no option of a batch is a single conversion, with the output,
/// the unit and the messages it always had. Anything else is a batch.
fn is_single(convert: &Convert) -> bool {
    let [input] = convert.inputs.as_slice() else {
        return false;
    };
    convert.batch.is_default()
        && !input.is_dir()
        && (input.exists() || !solidify_core::batch::is_pattern(input))
}

fn run_convert(convert: Convert) -> Result<ExitCode, Failure> {
    if convert.nurbs.is_some() && (!is_single(&convert) || convert.report.is_some()) {
        return Err(Failure::Usage(
            "`--nurbs` and `--blends` are experimental: they are for a single model, with no `--report` and no batch"
                .into(),
        ));
    }
    if is_single(&convert) {
        return run_single(convert).map(|()| ExitCode::SUCCESS);
    }
    if convert.output.is_some() {
        return Err(Failure::Usage(
            if convert.batch.separate {
                "`-o` names a single file, but `--objects separate` writes a file for each object \
                 of a model: use `--out-dir` to choose a folder, or leave `--objects separate` out"
            } else {
                "`-o` names a single file, but several models are being converted: \
                 use `--out-dir` to choose a folder"
            }
            .into(),
        ));
    }
    if convert.report.is_some() {
        return Err(Failure::Usage(
            if convert.batch.separate {
                "`--report` names a single file, but `--objects separate` writes a report for each \
                 object of a model: use `--report-dir` to choose a folder for them"
            } else {
                "`--report` names a single file, but several models are being converted: \
                 use `--report-dir` to choose a folder for one report per model"
            }
            .into(),
        ));
    }
    let options = solidify_core::batch::Options {
        unit: convert.unit,
        faces: FACES,
        repair: !convert.no_repair,
        overwrite: convert.overwrite,
        compact: compact_of(&convert),
        fit: FIT,
        objects: if convert.batch.separate {
            Objects::Separate
        } else {
            Objects::Together
        },
    };
    batch::run(&convert.inputs, &convert.batch, &options).map_err(Failure::Runtime)
}

fn run_single(convert: Convert) -> Result<(), Failure> {
    let input = convert.inputs[0].clone();
    let mut file = load_objects(&input)?;
    if file.objects.len() > 1 {
        return run_objects(&convert, file);
    }
    let model = file.objects.remove(0);
    outln!("{}", summary_line(&model));
    for warning in &model.warnings {
        errln!("warning: {warning}");
    }
    // A model that is not a closed solid is repaired first, unless told not to.
    let model = repaired(model, &convert, true);
    let format = OutputFormat::Step;
    let output = convert
        .output
        .clone()
        .unwrap_or_else(|| format.default_output_path(&input, None));
    if let Some(report) = &convert.report {
        check_report_path(report, &input, &convert, Some(&output))?;
    }
    let (unit, origin) = choose_unit(convert.unit, model.declared_unit);
    let options = ExportOptions {
        unit,
        overwrite: convert.overwrite,
        compact: compact_of(&convert),
    };
    // With a report the faces are recognised once and both the file and the report come
    // from them, so the report is about the file that was written.
    let mut patches = None;
    let (report, analysis) = match &convert.report {
        None if convert.nurbs.is_some() => {
            let analysis = analyse_for_nurbs(&model, FACES, FIT).map_err(explain)?;
            let study = StudyOptions {
                tolerance: convert.nurbs.unwrap_or_default(),
                fit_patches: !convert.blends,
                ..StudyOptions::default()
            };
            let (report, found) = analysis
                .export_nurbs(&output, &options, &study)
                .map_err(explain)?;
            patches = Some(found);
            (report, None)
        }
        None => (
            export_with_fit(&model, format, &output, &options, FACES, FIT).map_err(explain)?,
            None,
        ),
        Some(_) => {
            let analysis = analyse_with_fit(&model, FACES, FIT).map_err(explain)?;
            (
                analysis.export(&output, &options).map_err(explain)?,
                Some(analysis),
            )
        }
    };
    for warning in &report.warnings {
        errln!("warning: {warning}");
    }
    print_written(&report, unit, model.format);
    if let Some(patches) = &patches {
        let unit = unit.symbol();
        outln!(
            "B-spline faces: {} patch(es) of {} triangles, {} face(s) of the mesh, became {} face(s) \
             on surfaces of {} control points, with {} edge(s) on curves where a flat face cuts the \
             surface; every vertex is within {} {unit} of its surface and every edge within {} {unit} \
             (the file declares four times that).",
            patches.replaced,
            patches.triangles,
            patches.faces,
            patches.replaced,
            patches.control_points,
            patches.curves,
            format_distance(patches.vertex_distance),
            format_distance(patches.edge_distance),
        );
        if !patches.blends.is_empty() {
            let radii: Vec<String> = patches.blends.iter().map(|r| format_distance(*r)).collect();
            outln!(
                "{} of them are the blend of a ball of one radius between two faces (radius {unit}: {}), not a fit to the vertices.",
                patches.blends.len(),
                radii.join(", "),
            );
        }
        if patches.fitted > patches.replaced || !patches.kept.is_empty() {
            let kept: Vec<String> = patches
                .kept
                .iter()
                .map(|(why, n, triangles)| format!("{n} {why} ({triangles} triangles)"))
                .collect();
            outln!("Kept as triangles: {}.", kept.join(", "));
        }
    }
    outln!("Units: {} ({}).", unit.name(), origin.explanation());
    if let (Some(path), Some(analysis)) = (&convert.report, &analysis) {
        analysis.write_report(path, &options).map_err(explain)?;
        outln!("{}", report_line(analysis, path));
    }
    Ok(())
}

/// What was written, as the two lines that every conversion ends with: the file and its faces, and how far
/// the result is from the vertices of the model (read as `read_as`).
fn print_written(report: &ExportReport, unit: LengthUnit, read_as: InputFormat) {
    let kinds = [
        (report.planar_faces, "planar"),
        (report.cylindrical_faces, "cylindrical"),
        (report.conical_faces, "conical"),
        (report.toroidal_faces, "toroidal"),
        (report.spherical_faces, "spherical"),
        (report.extruded_faces, "free-form"),
        (report.nurbs_faces, "B-spline"),
    ];
    let named: Vec<String> = kinds
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, name)| format!("{n} {name}"))
        .collect();
    let faces = if named.is_empty() {
        format!("{} faces", report.faces)
    } else {
        format!("{} faces ({})", report.faces, named.join(", "))
    };
    // The cavities are told when there are some; the line of a part without any is as it was.
    let solids = if report.voids > 0 {
        format!("{} solid(s) and {} void(s)", report.solids, report.voids)
    } else {
        format!("{} solid(s)", report.solids)
    };
    outln!(
        "Wrote {}: {solids}, {faces}, {} edges, {} vertices, {}",
        report.output.display(),
        report.edges,
        report.vertices,
        human_size(report.bytes)
    );
    outln!(
        "Deviation: {} {unit} at most, {} {unit} on average (distance from the vertices of the {format} to the result).",
        format_distance(report.max_deviation),
        format_distance(report.mean_deviation),
        unit = unit.symbol(),
        format = read_as,
    );
}

/// `convert` of a file that holds several objects, written as the solids of one file (`--objects
/// separate` is a batch: see `run_convert`): each object is repaired on its own, and all of them
/// are written or none.
fn run_objects(convert: &Convert, file: ObjectFile) -> Result<(), Failure> {
    let input = &convert.inputs[0];
    let count = file.objects.len();
    if convert.nurbs.is_some() {
        return Err(Failure::Usage(format!(
            "`--nurbs` and `--blends` are for a model of one object, but {} holds {count}",
            input.display()
        )));
    }
    if convert.report.is_some() {
        return Err(Failure::Usage(format!(
            "`--report` names a single file, but {} holds {count} objects: \
             `--objects separate --report-dir DIR` writes one report for each",
            input.display()
        )));
    }
    let triangles: usize = file.objects.iter().map(|m| m.report.triangles).sum();
    let open = file
        .objects
        .iter()
        .filter(|m| !m.report.is_valid_solid())
        .count();
    let state = if open == 0 {
        "closed solids".to_string()
    } else {
        format!("{open} with issues, see `solidify info`")
    };
    outln!(
        "Read {}: {count} objects, {triangles} triangles, {state}",
        input.display()
    );
    for warning in &file.warnings {
        errln!("warning: {warning}");
    }
    let models: Vec<LoadedModel> = file
        .objects
        .into_iter()
        .map(|model| {
            let model = repaired(model, convert, false);
            // The repair of an object is said with the object it was about.
            let name = model
                .object
                .as_ref()
                .map(solidify_core::ObjectInfo::display_name);
            for note in &model.warnings {
                errln!("warning: {}: {note}", name.as_deref().unwrap_or_default());
            }
            model
        })
        .collect();
    let output = convert
        .output
        .clone()
        .unwrap_or_else(|| OutputFormat::Step.default_output_path(input, None));
    let (unit, origin) = choose_unit(convert.unit, models[0].declared_unit);
    let options = ExportOptions {
        unit,
        overwrite: convert.overwrite,
        compact: compact_of(convert),
    };
    let report = export_together(&models, OutputFormat::Step, &output, &options, FACES, FIT)
        .map_err(explain)?;
    for warning in &report.warnings {
        // Said below, with the way to the other choice.
        if !matches!(warning, Warning::ObjectsTogether { .. }) {
            errln!("warning: {warning}");
        }
    }
    print_written(&report, unit, models[0].format);
    outln!(
        "Objects: {count} objects written together as {} solid(s) in one file; \
         `--objects separate` writes one file for each.",
        report.solids
    );
    outln!("Units: {} ({}).", unit.name(), origin.explanation());
    Ok(())
}

/// Where the unit of a conversion comes from.
enum Origin {
    /// `--unit` said so.
    Chosen,
    /// The file declares it (3MF).
    Declared,
    /// Nothing did: the default.
    Default,
}

impl Origin {
    fn explanation(&self) -> &'static str {
        match self {
            Origin::Chosen => "chosen with --unit",
            Origin::Declared => "declared by the file; use --unit to change it",
            Origin::Default => "the file declares no unit; use --unit to change it",
        }
    }
}

/// Reads a file as the objects it holds (one for most files); an error that does not say which file
/// it is about (a truncated STL, a 3MF with a feature that is not read...) is given the name of the
/// file, as the one of an I/O error has.
fn load_objects(path: &std::path::Path) -> Result<ObjectFile, String> {
    solidify_core::load_objects(path).map_err(|error| match error {
        Error::Io { .. } => error.to_string(),
        other => format!("{}: {other}", path.display()),
    })
}

/// The error message, with what to do about it where there is something to do.
fn explain(error: Error) -> String {
    match error {
        Error::OutputExists(path) => format!(
            "{} already exists; use --overwrite to replace it or -o to choose another file",
            path.display()
        ),
        other => other.to_string(),
    }
}

fn summary_line(model: &LoadedModel) -> String {
    let report = &model.report;
    let state = if report.is_valid_solid() {
        "closed solid".to_string()
    } else {
        format!("{} issue(s), see `solidify info`", report.problems().len())
    };
    format!(
        "Read {}: {} triangles, {state}",
        model.path.display(),
        report.triangles
    )
}

fn print_report(model: &LoadedModel) {
    let kind = match model.stl_kind {
        Some(kind) => format!("{} {}", kind.name(), model.format),
        None => model.format.to_string(),
    };
    outln!("File          : {} ({kind})", model.path.display());
    outln!("{}", model.report);
    match model.declared_unit {
        Some(unit) => outln!("Unit          : {} (declared by the file)", unit.name()),
        None => outln!("Unit          : not declared by the file"),
    }
    for warning in &model.warnings {
        outln!("Warning       : {warning}");
    }
    let problems = model.report.problems();
    if problems.is_empty() {
        outln!("\nVerdict: valid closed solid.");
    } else {
        outln!("\nProblems found:");
        for problem in problems {
            outln!("  - {problem}");
        }
    }
    let blockers = export_blockers(model);
    if blockers.is_empty() {
        // The solids that the model makes and the cavities in them, when there are cavities.
        if let Ok(solid) = prepare(model)
            && solid.voids() > 0
        {
            outln!(
                "Solids        : {} and {} void(s)",
                solid.solids(),
                solid.voids()
            );
        }
        outln!("STEP export: possible.");
        return;
    }
    outln!("STEP export: not possible as it is:");
    for blocker in blockers {
        outln!("  - {blocker}");
    }
    // What `convert` would do about it (it repairs unless told not to).
    match repair(model) {
        None => outln!("Repair: nothing that can be done automatically."),
        Some(done) => {
            outln!("Repair (done by `convert`, `--no-repair` turns it off):");
            for note in done.repairs.warnings() {
                outln!("  - {note}");
            }
            let left = export_blockers(&done.model);
            if left.is_empty() {
                outln!("  Afterwards the STEP export is possible.");
            } else {
                outln!("  Still not possible afterwards:");
                for blocker in left {
                    outln!("  - {blocker}");
                }
            }
        }
    }
}

fn help() -> String {
    let names = |names: Vec<&str>| names.join(", ");
    format!(
        "solidify {version}\n\
         Convert triangle meshes into CAD files.\n\
         \n\
         USAGE:\n\
         \x20   solidify <INPUT>                        convert INPUT (shorthand for `convert`)\n\
         \x20   solidify convert <INPUT>... [OPTIONS]   convert INPUT to a CAD file; several files,\n\
         \x20                                           folders or patterns convert as a batch\n\
         \x20   solidify info <INPUT>                   check a model and print a report\n\
         \x20   solidify --help | --version\n\
         \n\
         CONVERT OPTIONS:\n\
         \x20   -o, --output <FILE>   where to write the result (default: INPUT with the new\n\
         \x20                         extension, next to it)\n\
         \x20   -u, --unit <UNIT>     unit of the coordinates: {units}. Default: the unit the\n\
         \x20                         file declares (3MF does), otherwise mm. An STL, an OBJ\n\
         \x20                         or a PLY has no unit. The numbers are never scaled, the\n\
         \x20                         unit only tells the CAD tool how to read them\n\
         \x20       --overwrite       replace the output file if it already exists\n\
         \x20       --no-repair       do not repair a model that is not a closed solid: refuse it\n\
         \x20       --no-compact      write every straight edge as a LINE and every plane with its\n\
         \x20                         reference direction, as older versions did\n\
         \x20                         (the file is about a fifth larger; not for `info`)\n\
         \x20       --nurbs[=TOL]     EXPERIMENTAL, off by default: replace the free-form patches of\n\
         \x20                         triangles that a bicubic B-spline surface follows to within TOL\n\
         \x20                         (the distance of every vertex of the model from it, in the unit\n\
         \x20                         of the model; default 0.001) by faces on such surfaces: files\n\
         \x20                         several times smaller, an approximation (the report says how far\n\
         \x20                         every vertex and every edge is from its surface, and the file\n\
         \x20                         declares it). One model at a time, with no --report, not for `info`;\n\
         \x20                         the search for surfaces is that of the plain conversion. Where a flat face\n\
         \x20                         cuts a patch the edge is a B-spline curve; elsewhere it is the straight\n\
         \x20                         edges of the mesh, and a patch that is farther than ten times TOL from its\n\
         \x20                         surface stays triangles\n\
         \x20       --blends          EXPERIMENTAL, off by default: with --nurbs (alone it means --nurbs)\n\
         \x20                         write only the strips between two faces that one ball radius\n\
         \x20                         explains, as faces on the exact surface of the ball's tube, and\n\
         \x20                         leave every other patch as it is in the plain conversion; the\n\
         \x20                         file declares no more uncertainty than the plain one\n\
         \x20       --objects <MODE>  what to do with a file that holds several objects (a 3MF with\n\
         \x20                         several items, an OBJ with several `o` blocks): `together` (the\n\
         \x20                         default) writes one file with a solid for each object, all or\n\
         \x20                         nothing; `separate` writes a file for each object next to one\n\
         \x20                         another (model-object.step, with the name of the object or its\n\
         \x20                         number), and an object that cannot be written does not stop the\n\
         \x20                         others. `separate` is an option of a batch: not with -o or --report\n\
         \x20       --report <FILE>   also write what every face became, for a program to read: JSON\n\
         \x20                         (CSV when FILE ends in .csv). `info` takes it too, with `--unit`,\n\
         \x20                         `--overwrite` and `--no-repair`, and writes the report without\n\
         \x20                         converting. See FACE REPORT below\n\
         \n\
         BATCH OPTIONS (several INPUTs, a folder, a pattern such as \"scans/*.ply\" or any of these):\n\
         \x20   -r, --recursive       go into the subfolders of the folders\n\
         \x20       --only <FORMATS>  which models a folder or a pattern gives: {inputs_lower}\n\
         \x20                         (comma-separated; default: all). A file named on its own is\n\
         \x20                         always taken\n\
         \x20       --out-dir <DIR>   write the results there (made if missing; with -r the\n\
         \x20                         subfolders are copied); default: next to each model\n\
         \x20   -j, --jobs <N>        models converted at a time (1 to 64; default: the number of\n\
         \x20                         cores divided by two, at most 4)\n\
         \x20       --summary <FILE>  also write the results as a .json or .csv file\n\
         \x20   -q, --quiet           no line per model while it runs; the table stays\n\
         \x20       --report-dir <DIR>\n\
         \x20                         also write the face report of every converted model there,\n\
         \x20                         named after its result (part-stl.report.json, with the\n\
         \x20                         subfolders copied as for --out-dir), made from the same faces\n\
         \x20                         as the STEP file; a model that was not converted has none, nor\n\
         \x20                         has a file of several objects written together (with `--objects\n\
         \x20                         separate` each object has one). `--report` is for a single model only\n\
         \x20       --report-csv      the face reports are CSV, not JSON\n\
         \x20   Every model is converted on its own, in the unit it declares or else --unit or mm;\n\
         \x20   one that fails does not stop the others; -o and --report are for a single file only.\n\
         \x20   A result that exists is left alone (--overwrite replaces it). Two models of one name\n\
         \x20   (part.stl, part.3mf) give part-stl.step and part-3mf.step. The exit code is 0 when\n\
         \x20   every model was converted, 1 when not, 2 for a wrong command line.\n\
         \n\
         FACE REPORT:\n\
         \x20   One entry per face of the STEP file: its kind (plane, cylinder, cone, torus,\n\
         \x20   sphere, free-form, leftover), its numbers (radius, axis, half angle, ...), area,\n\
         \x20   triangles, bounds, largest and mean deviation, with the totals and the deviation\n\
         \x20   of the vertices (largest, mean, 95th and 99th percentile). Triangles that no face\n\
         \x20   took are not listed one by one: those that touch along an edge are one entry of\n\
         \x20   the kind `leftover`. Lengths are in the unit of the model (see --unit). The JSON\n\
         \x20   has `\"format\": \"solidify-face-report\"` and a `\"version\"` ({report_version}) that\n\
         \x20   changes only when a key is removed, renamed or changes meaning.\n\
         \n\
         SUPPORTED FORMATS:\n\
         \x20   input : {inputs}\n\
         \x20   output: {outputs} (a solid: flat faces, cylinders, cones, tori, spheres and free-form\n\
         \x20           walls are real faces, with B-spline edges where a cylinder is cut by another\n\
         \x20           cylinder or by a tilted plane; only what no surface explains stays triangles)\n\
         \n\
         A model that is not a closed surface is repaired first when that can be done (cracks\n\
         welded, repeated triangles removed, triangles turned to agree, holes closed with triangles\n\
         between their own corners: nothing is added or moved); `solidify info` says what would be\n\
         done and what is left.\n",
        version = env!("CARGO_PKG_VERSION"),
        report_version = REPORT_VERSION,
        inputs_lower = names(InputFormat::ALL.iter().map(|f| f.extensions()[0]).collect()),
        units = names(LengthUnit::ALL.iter().map(|u| u.symbol()).collect()),
        inputs = names(InputFormat::ALL.iter().map(|f| f.name()).collect()),
        outputs = names(OutputFormat::ALL.iter().map(|f| f.name()).collect()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    fn convert(input: &str) -> Convert {
        Convert {
            inputs: vec![input.into()],
            batch: batch::Settings::default(),
            output: None,
            unit: None,
            overwrite: false,
            no_repair: false,
            no_compact: false,
            nurbs: None,
            blends: false,
            report: None,
        }
    }

    #[test]
    fn no_arguments_shows_help() {
        assert_eq!(parse(args(&[])), Ok(Command::Help));
        assert_eq!(parse(args(&["--help"])), Ok(Command::Help));
        assert_eq!(parse(args(&["-V"])), Ok(Command::Version));
    }

    #[test]
    fn help_is_shown_wherever_it_is_asked_for() {
        for list in [
            &["convert", "--help"][..],
            &["convert", "a.stl", "-h"],
            &["info", "--help"],
            &["info", "a.stl", "-h"],
            &["a.stl", "--help"],
        ] {
            assert_eq!(parse(args(list)), Ok(Command::Help), "{list:?}");
        }
    }

    #[test]
    fn a_bare_file_means_convert_in_the_unit_of_the_file_or_millimetres() {
        assert_eq!(
            parse(args(&["part.stl"])),
            Ok(Command::Convert(convert("part.stl")))
        );
    }

    #[test]
    fn convert_accepts_its_options_in_any_order() {
        let expected = Ok(Command::Convert(Convert {
            output: Some("b.step".into()),
            unit: Some(LengthUnit::Inch),
            overwrite: true,
            ..convert("a.stl")
        }));
        assert_eq!(
            parse(args(&[
                "convert",
                "a.stl",
                "-o",
                "b.step",
                "--unit",
                "in",
                "--overwrite"
            ])),
            expected
        );
        assert_eq!(
            parse(args(&[
                "convert",
                "--overwrite",
                "-u",
                "inch",
                "--output",
                "b.step",
                "a.stl"
            ])),
            expected
        );
        assert_eq!(
            parse(args(&["a.stl", "-o", "b.step", "-u", "IN", "--overwrite"])),
            expected
        );
    }

    #[test]
    fn the_options_that_asked_for_less_recognition_are_unknown_everywhere() {
        for flag in ["--shapes", "--planar", "--triangles", "--no-fit", "--fit"] {
            for line in [
                &["a.stl", flag][..],
                &["convert", "a.stl", flag],
                &["info", "a.stl", "--report", "f.json", flag],
                &[flag, "a.stl"],
            ] {
                assert_eq!(
                    parse(args(line)),
                    Err(format!("unknown option `{flag}`")),
                    "{line:?}"
                );
            }
        }
    }

    #[test]
    fn no_compact_is_asked_for_by_convert_and_refused_by_info() {
        assert_eq!(
            parse(args(&["a.stl", "--no-compact"])),
            Ok(Command::Convert(Convert {
                no_compact: true,
                ..convert("a.stl")
            }))
        );
        assert!(
            !convert("a.stl").no_compact,
            "the compact entities are the default"
        );
        assert_eq!(compact_of(&convert("a.stl")), Compact::default());
        assert_eq!(
            compact_of(&Convert {
                no_compact: true,
                ..convert("a.stl")
            }),
            Compact::OFF
        );
        let refused = parse(args(&[
            "info",
            "a.stl",
            "--report",
            "f.json",
            "--no-compact",
        ]))
        .unwrap_err();
        assert!(
            refused.contains("`--no-compact` is for `convert`"),
            "{refused}"
        );
    }

    #[test]
    fn nurbs_is_asked_for_with_or_without_a_distance_and_refused_by_info() {
        let nurbs = |list: &[&str]| parse(args(list));
        assert_eq!(
            nurbs(&["a.stl", "--nurbs"]),
            Ok(Command::Convert(Convert {
                nurbs: Some(0.001),
                ..convert("a.stl")
            }))
        );
        assert_eq!(
            nurbs(&["a.stl", "--nurbs=0.002"]),
            Ok(Command::Convert(Convert {
                nurbs: Some(0.002),
                ..convert("a.stl")
            }))
        );
        assert_eq!(convert("a.stl").nurbs, None, "off unless asked for");
        for bad in [
            "--nurbs=0",
            "--nurbs=-1",
            "--nurbs=abc",
            "--nurbs=",
            "--nurbs=inf",
        ] {
            let refused = nurbs(&["a.stl", bad]).unwrap_err();
            assert!(
                refused.contains("`--nurbs=` needs a distance above zero"),
                "{refused}"
            );
        }
        let tubes = |list: &[&str], tolerance| {
            assert_eq!(
                nurbs(list),
                Ok(Command::Convert(Convert {
                    nurbs: Some(tolerance),
                    blends: true,
                    ..convert("a.stl")
                }))
            );
        };
        tubes(&["a.stl", "--blends"], 0.001);
        tubes(&["a.stl", "--blends", "--nurbs=0.002"], 0.002);
        let twice = nurbs(&["a.stl", "--nurbs", "--nurbs=0.1"]).unwrap_err();
        assert!(twice.contains("more than once"), "{twice}");
        let refused = nurbs(&["info", "a.stl", "--report", "f.json", "--nurbs"]).unwrap_err();
        assert!(
            refused.contains("`--nurbs` and `--blends` are for `convert`"),
            "{refused}"
        );
    }

    #[test]
    fn no_repair_asks_to_refuse_models_that_are_not_closed() {
        assert_eq!(
            parse(args(&["a.stl", "--no-repair"])),
            Ok(Command::Convert(Convert {
                no_repair: true,
                ..convert("a.stl")
            }))
        );
    }

    #[test]
    fn several_inputs_and_the_options_of_a_batch_are_read_in_any_order() {
        let expected = Ok(Command::Convert(Convert {
            inputs: vec!["a.stl".into(), "dir".into(), "*.ply".into()],
            unit: Some(LengthUnit::Inch),
            batch: batch::Settings {
                recursive: true,
                only: vec![InputFormat::Stl, InputFormat::Obj],
                out_dir: Some("out".into()),
                jobs: Some(3),
                summary: Some("r.csv".into()),
                quiet: true,
                report_dir: Some("rep".into()),
                report_csv: true,
                separate: true,
            },
            ..convert("a.stl")
        }));
        assert_eq!(
            parse(args(&[
                "convert",
                "a.stl",
                "--recursive",
                "dir",
                "--only",
                "stl,obj",
                "--out-dir",
                "out",
                "*.ply",
                "-j",
                "3",
                "--summary",
                "r.csv",
                "-q",
                "--report-dir",
                "rep",
                "--report-csv",
                "--objects",
                "separate",
                "-u",
                "in",
            ])),
            expected
        );
        assert_eq!(
            parse(args(&[
                "a.stl",
                "dir",
                "*.ply",
                "-r",
                "--only",
                "stl",
                "--only",
                "obj",
                "--out-dir",
                "out",
                "--jobs",
                "3",
                "--summary",
                "r.csv",
                "--quiet",
                "--report-csv",
                "--report-dir",
                "rep",
                "--objects",
                "separate",
                "--unit",
                "inch",
            ])),
            expected
        );
    }

    #[test]
    fn a_batch_option_given_twice_or_without_its_value_is_rejected() {
        for list in [
            &["a", "--out-dir"][..],
            &["a", "--out-dir", "x", "--out-dir", "y"],
            &["a", "--jobs"],
            &["a", "--jobs", "0"],
            &["a", "--jobs", "2", "-j", "3"],
            &["a", "--only"],
            &["a", "--only", "dxf"],
            &["a", "--summary"],
            &["a", "--summary", "r.xml"],
            &["a", "--summary", "r.json", "--summary", "r.csv"],
            &["a", "--report-dir"],
            &["a", "--report-dir", "x", "--report-dir", "y"],
            // The CSV is a way of writing the reports of a folder, and a file and a folder
            // cannot both be asked for.
            &["a", "--report-csv"],
            &["a", "--report", "f.json", "--report-dir", "x"],
        ] {
            assert!(parse(args(list)).is_err(), "{list:?}");
        }
    }

    #[test]
    fn one_file_without_batch_options_is_the_single_mode_anything_else_a_batch() {
        let dir = std::env::temp_dir().join(format!("solidify-cli-single-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("exists.stl");
        std::fs::write(&file, b"").unwrap();
        let single = |c: &Convert| is_single(c);
        let one = |path: &str| convert(path);
        assert!(single(&one(file.to_str().unwrap())));
        // A name that is nothing is a single conversion too, which says so.
        assert!(single(&one("nothing-here.stl")));
        // A pattern, a folder, several names, any option of a batch: a batch.
        assert!(!single(&one("nothing-*.stl")));
        assert!(!single(&one(dir.to_str().unwrap())));
        assert!(!single(&Convert {
            inputs: vec![file.clone(), file.clone()],
            ..convert("x")
        }));
        for batch in [
            batch::Settings {
                recursive: true,
                ..Default::default()
            },
            batch::Settings {
                quiet: true,
                ..Default::default()
            },
            batch::Settings {
                out_dir: Some("o".into()),
                ..Default::default()
            },
        ] {
            assert!(!single(&Convert {
                batch,
                ..one(file.to_str().unwrap())
            }));
        }
        // A name that exists wins over its being written like a pattern.
        let odd = dir.join("odd[1].stl");
        std::fs::write(&odd, b"").unwrap();
        assert!(single(&one(odd.to_str().unwrap())));
        let _ = std::fs::remove_file(&odd);
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn info_needs_exactly_one_input() {
        assert_eq!(
            parse(args(&["info", "a.stl"])),
            Ok(Command::Info(convert("a.stl")))
        );
        assert!(parse(args(&["info"])).is_err());
        assert!(parse(args(&["info", "a.stl", "b.stl"])).is_err());
        // Nor the options of a batch.
        for option in [["-r"], ["-q"]] {
            let message = parse(args(&["info", "a.stl", option[0]])).unwrap_err();
            assert!(message.contains("batch"), "{message}");
        }
    }

    #[test]
    fn report_names_the_file_for_what_every_face_became() {
        assert_eq!(
            parse(args(&["convert", "a.stl", "--report", "faces.json"])),
            Ok(Command::Convert(Convert {
                report: Some("faces.json".into()),
                ..convert("a.stl")
            }))
        );
        // The shorthand takes it too.
        assert_eq!(
            parse(args(&["a.stl", "--report", "f.csv", "--overwrite"])),
            Ok(Command::Convert(Convert {
                report: Some("f.csv".into()),
                overwrite: true,
                ..convert("a.stl")
            }))
        );
        assert!(parse(args(&["a.stl", "--report"])).is_err());
        assert!(
            parse(args(&["a.stl", "--report", "x", "--report", "y"]))
                .unwrap_err()
                .contains("more than once")
        );
    }

    #[test]
    fn info_writes_a_report_in_the_unit_it_is_given() {
        assert_eq!(
            parse(args(&[
                "info",
                "a.stl",
                "--report",
                "f.json",
                "--unit",
                "in",
                "--overwrite",
                "--no-repair"
            ])),
            Ok(Command::Info(Convert {
                report: Some("f.json".into()),
                unit: Some(LengthUnit::Inch),
                overwrite: true,
                no_repair: true,
                ..convert("a.stl")
            }))
        );
    }

    #[test]
    fn info_refuses_options_that_only_a_report_could_use() {
        for option in ["--unit=in", "--overwrite", "--no-repair"] {
            let line: Vec<&str> = if option == "--unit=in" {
                vec!["info", "a.stl", "--unit", "in"]
            } else {
                vec!["info", "a.stl", option]
            };
            let message = parse(args(&line)).unwrap_err();
            assert!(
                message.contains("only together with `--report`"),
                "{option}: {message}"
            );
        }
        let message = parse(args(&["info", "a.stl", "-o", "b.step"])).unwrap_err();
        assert!(message.contains("--report"), "{message}");
    }

    #[test]
    fn bad_command_lines_are_rejected() {
        assert!(parse(args(&["--bogus"])).unwrap_err().contains("--bogus"));
        assert!(
            parse(args(&["convert"]))
                .unwrap_err()
                .contains("missing input")
        );
        assert!(parse(args(&["convert", "a.stl", "-o"])).is_err());
        assert!(parse(args(&["a.stl", "-o", "x", "-o", "y"])).is_err());
        assert!(parse(args(&["convert", "a.stl", "--wat"])).is_err());
        assert!(parse(args(&["a.stl", "--unit"])).is_err());
        assert!(parse(args(&["a.stl", "-u", "mm", "-u", "cm"])).is_err());
    }

    #[test]
    fn an_unknown_unit_says_what_is_accepted() {
        let message = parse(args(&["a.stl", "--unit", "furlong"])).unwrap_err();
        assert!(
            message.contains("furlong") && message.contains("um, mm, cm, m, in, ft"),
            "{message}"
        );
    }

    #[test]
    fn an_existing_output_error_suggests_the_way_out() {
        let message = explain(Error::OutputExists("out.step".into()));
        assert!(
            message.contains("--overwrite") && message.contains("-o"),
            "{message}"
        );
    }
}
