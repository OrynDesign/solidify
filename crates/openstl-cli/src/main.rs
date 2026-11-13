//! `openstl`: command-line converter.
//!
//! ```text
//! openstl model.stl                 convert next to the input
//! openstl convert model.stl -o out.step --unit mm
//! openstl info model.stl            validation report only
//! ```

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use openstl_core::{
    Error, ExportOptions, FaceMode, InputFormat, LengthUnit, LoadedModel, OutputFormat,
    export_blockers, export_with, format_distance, human_size, repair,
};

/// What the user asked for.
#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Version,
    Info { input: PathBuf },
    Convert(Convert),
}

/// The options of a conversion.
#[derive(Debug, PartialEq)]
struct Convert {
    input: PathBuf,
    output: Option<PathBuf>,
    /// The unit chosen with `--unit`; without it the unit the file declares, if it
    /// does, and millimetres if not.
    unit: Option<LengthUnit>,
    overwrite: bool,
    /// One face per triangle instead of merging the triangles of a plane.
    triangles: bool,
    /// Merge the triangles of a plane but do not recognise cylinders.
    planar: bool,
    /// Recognise shapes but leave them as they were fitted: do not make them
    /// parallel, perpendicular, coaxial or equal in radius.
    shapes: bool,
    /// Do not repair a model that is not a closed solid: refuse it.
    no_repair: bool,
}

/// Why the program stopped.
enum Failure {
    /// The command line is wrong (exit code 2).
    Usage(String),
    /// The command was fine but failed (exit code 1).
    Runtime(String),
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let result = parse(args)
        .map_err(Failure::Usage)
        .and_then(|command| run(command).map_err(Failure::Runtime));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            eprintln!("error: {message}\n\nTry `openstl --help`.");
            ExitCode::from(2)
        }
        Err(Failure::Runtime(message)) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn parse(args: Vec<OsString>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        return Ok(Command::Help);
    };
    match first.to_str() {
        Some("-h" | "--help" | "help") => Ok(Command::Help),
        Some("-V" | "--version") => Ok(Command::Version),
        Some("info") => {
            let input = single_input(args.collect(), "info")?;
            Ok(Command::Info { input })
        }
        Some("convert") => parse_convert(args.collect()),
        Some(flag) if flag.starts_with('-') => Err(format!("unknown option `{flag}`")),
        // Anything else is a file: `openstl model.stl` converts it.
        _ => parse_convert(std::iter::once(first).chain(args).collect()),
    }
}

fn parse_convert(args: Vec<OsString>) -> Result<Command, String> {
    let mut input = None;
    let mut output = None;
    let mut unit = None;
    let mut overwrite = false;
    let mut triangles = false;
    let mut planar = false;
    let mut shapes = false;
    let mut no_repair = false;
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
            Some("--triangles") => triangles = true,
            Some("--planar") => planar = true,
            Some("--shapes") => shapes = true,
            Some("--no-repair") => no_repair = true,
            Some(flag) if flag.starts_with('-') => {
                return Err(format!("unknown option `{flag}`"));
            }
            _ => {
                if input.replace(PathBuf::from(&arg)).is_some() {
                    return Err("only one input file is supported".into());
                }
            }
        }
    }
    let input = input.ok_or("missing input file")?;
    Ok(Command::Convert(Convert {
        input,
        output,
        unit,
        overwrite,
        triangles,
        planar,
        shapes,
        no_repair,
    }))
}

fn single_input(args: Vec<OsString>, command: &str) -> Result<PathBuf, String> {
    let mut args = args.into_iter();
    let input = args
        .next()
        .ok_or_else(|| format!("`{command}` needs an input file"))?;
    if args.next().is_some() {
        return Err(format!("`{command}` takes a single input file"));
    }
    Ok(PathBuf::from(input))
}

fn run(command: Command) -> Result<(), String> {
    match command {
        Command::Help => {
            print!("{}", help());
            Ok(())
        }
        Command::Version => {
            println!("openstl {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Command::Info { input } => {
            let model = openstl_core::load(&input).map_err(|e| e.to_string())?;
            print_report(&model);
            Ok(())
        }
        Command::Convert(convert) => run_convert(convert),
    }
}

fn run_convert(convert: Convert) -> Result<(), String> {
    let model = openstl_core::load(&convert.input).map_err(|e| e.to_string())?;
    println!("{}", summary_line(&model));
    for warning in &model.warnings {
        eprintln!("warning: {warning}");
    }
    // A model that is not a closed solid is repaired first, unless told not to.
    let model = match (!convert.no_repair).then(|| repair(&model)).flatten() {
        Some(done) => {
            for note in done.repairs.warnings() {
                eprintln!("warning: {note}");
            }
            done.model
        }
        None => model,
    };
    let format = OutputFormat::Step;
    let output = convert
        .output
        .unwrap_or_else(|| format.default_output_path(&convert.input, None));
    // What the unit is, and who said so: the user, the file, or nobody.
    let (unit, origin) = match (convert.unit, model.declared_unit) {
        (Some(chosen), Some(declared)) if chosen != declared => {
            eprintln!(
                "warning: --unit {chosen} overrides the unit the file declares ({})",
                declared.name()
            );
            (chosen, Origin::Chosen)
        }
        (Some(chosen), _) => (chosen, Origin::Chosen),
        (None, Some(declared)) => (declared, Origin::Declared),
        (None, None) => (LengthUnit::default(), Origin::Default),
    };
    let options = ExportOptions {
        unit,
        overwrite: convert.overwrite,
    };
    let faces = if convert.triangles {
        FaceMode::Triangles
    } else if convert.planar {
        FaceMode::Planar
    } else if convert.shapes {
        FaceMode::Analytic
    } else {
        FaceMode::Aligned
    };
    let report = export_with(&model, format, &output, &options, faces).map_err(explain)?;
    for warning in &report.warnings {
        eprintln!("warning: {warning}");
    }
    let kinds = [
        (report.planar_faces, "planar"),
        (report.cylindrical_faces, "cylindrical"),
        (report.conical_faces, "conical"),
        (report.toroidal_faces, "toroidal"),
        (report.spherical_faces, "spherical"),
        (report.extruded_faces, "free-form"),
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
    println!(
        "Wrote {}: {} solid(s), {faces}, {} edges, {} vertices, {}",
        report.output.display(),
        report.solids,
        report.edges,
        report.vertices,
        human_size(report.bytes)
    );
    println!(
        "Deviation: {} {unit} at most, {} {unit} on average (distance from the vertices of the {format} to the result).",
        format_distance(report.max_deviation),
        format_distance(report.mean_deviation),
        unit = unit.symbol(),
        format = model.format,
    );
    println!("Units: {} ({}).", unit.name(), origin.explanation());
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
        format!("{} issue(s), see `openstl info`", report.problems().len())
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
    println!("File          : {} ({kind})", model.path.display());
    println!("{}", model.report);
    match model.declared_unit {
        Some(unit) => println!("Unit          : {} (declared by the file)", unit.name()),
        None => println!("Unit          : not declared by the file"),
    }
    for warning in &model.warnings {
        println!("Warning       : {warning}");
    }
    let problems = model.report.problems();
    if problems.is_empty() {
        println!("\nVerdict: valid closed solid.");
    } else {
        println!("\nProblems found:");
        for problem in problems {
            println!("  - {problem}");
        }
    }
    let blockers = export_blockers(model);
    if blockers.is_empty() {
        println!("STEP export: possible.");
        return;
    }
    println!("STEP export: not possible as it is:");
    for blocker in blockers {
        println!("  - {blocker}");
    }
    // What `convert` would do about it (it repairs unless told not to).
    match repair(model) {
        None => println!("Repair: nothing that can be done automatically."),
        Some(done) => {
            println!("Repair (done by `convert`, `--no-repair` turns it off):");
            for note in done.repairs.warnings() {
                println!("  - {note}");
            }
            let left = export_blockers(&done.model);
            if left.is_empty() {
                println!("  Afterwards the STEP export is possible.");
            } else {
                println!("  Still not possible afterwards:");
                for blocker in left {
                    println!("  - {blocker}");
                }
            }
        }
    }
}

fn help() -> String {
    let names = |names: Vec<&str>| names.join(", ");
    format!(
        "openstl {version}\n\
         Convert triangle meshes into CAD files.\n\
         \n\
         USAGE:\n\
         \x20   openstl <INPUT>                        convert INPUT (shorthand for `convert`)\n\
         \x20   openstl convert <INPUT> [OPTIONS]      convert INPUT to a CAD file\n\
         \x20   openstl info <INPUT>                   check a model and print a report\n\
         \x20   openstl --help | --version\n\
         \n\
         CONVERT OPTIONS:\n\
         \x20   -o, --output <FILE>   where to write the result (default: INPUT with the new\n\
         \x20                         extension, next to it)\n\
         \x20   -u, --unit <UNIT>     unit of the coordinates: {units}. Default: the unit the\n\
         \x20                         file declares (3MF does), otherwise mm. An STL has no\n\
         \x20                         unit. The numbers are never scaled, the unit only tells\n\
         \x20                         the CAD tool how to read them\n\
         \x20       --overwrite       replace the output file if it already exists\n\
         \x20       --shapes          recognise flat faces, cylinders, cones, tori and spheres,\n\
         \x20                         but leave them as they were fitted: do not make them\n\
         \x20                         parallel, perpendicular, coaxial or equal in radius\n\
         \x20       --planar          merge the triangles that lie in one plane into a single\n\
         \x20                         face, but do not recognise cylinders (holes, bosses,\n\
         \x20                         fillets stay rings of small flat faces)\n\
         \x20       --triangles       write one face per triangle, merging nothing\n\
         \x20       --no-repair       do not repair a model that is not a closed solid: refuse it\n\
         \n\
         SUPPORTED FORMATS:\n\
         \x20   input : {inputs}\n\
         \x20   output: {outputs} (a solid: flat regions and cylinders become faces, the rest stays triangles)\n\
         \n\
         A model that is not a closed surface is repaired first when that can be done (cracks\n\
         welded, repeated triangles removed, triangles turned to agree, holes closed with triangles\n\
         between their own corners: nothing is added or moved); `openstl info` says what would be\n\
         done and what is left.\n",
        version = env!("CARGO_PKG_VERSION"),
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
            input: input.into(),
            output: None,
            unit: None,
            overwrite: false,
            triangles: false,
            planar: false,
            shapes: false,
            no_repair: false,
        }
    }

    #[test]
    fn no_arguments_shows_help() {
        assert_eq!(parse(args(&[])), Ok(Command::Help));
        assert_eq!(parse(args(&["--help"])), Ok(Command::Help));
        assert_eq!(parse(args(&["-V"])), Ok(Command::Version));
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
    fn planar_asks_for_no_cylinders() {
        assert_eq!(
            parse(args(&["a.stl", "--planar"])),
            Ok(Command::Convert(Convert {
                planar: true,
                ..convert("a.stl")
            }))
        );
    }

    #[test]
    fn shapes_asks_for_recognition_without_alignment() {
        assert_eq!(
            parse(args(&["a.stl", "--shapes"])),
            Ok(Command::Convert(Convert {
                shapes: true,
                ..convert("a.stl")
            }))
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
    fn triangles_asks_for_one_face_per_triangle() {
        assert_eq!(
            parse(args(&["a.stl", "--triangles"])),
            Ok(Command::Convert(Convert {
                triangles: true,
                ..convert("a.stl")
            }))
        );
    }

    #[test]
    fn info_needs_exactly_one_input() {
        assert_eq!(
            parse(args(&["info", "a.stl"])),
            Ok(Command::Info {
                input: "a.stl".into()
            })
        );
        assert!(parse(args(&["info"])).is_err());
        assert!(parse(args(&["info", "a.stl", "b.stl"])).is_err());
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
        assert!(parse(args(&["convert", "a.stl", "b.stl"])).is_err());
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
