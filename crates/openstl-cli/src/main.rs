//! `openstl`: command-line converter.
//!
//! ```text
//! openstl model.stl                 convert next to the input
//! openstl convert model.stl -o out.step
//! openstl info model.stl            validation report only
//! ```

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use openstl_core::{InputFormat, LoadedModel, OutputFormat};

/// What the user asked for.
#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Version,
    Info {
        input: PathBuf,
    },
    Convert {
        input: PathBuf,
        output: Option<PathBuf>,
    },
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
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-o" | "--output") => {
                let value = args.next().ok_or("`-o` needs a file name")?;
                if output.replace(PathBuf::from(value)).is_some() {
                    return Err("`-o` given more than once".into());
                }
            }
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
    Ok(Command::Convert { input, output })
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
        Command::Convert { input, output } => {
            let model = openstl_core::load(&input).map_err(|e| e.to_string())?;
            println!("{}", summary_line(&model));
            for warning in &model.warnings {
                eprintln!("warning: {warning}");
            }
            let format = OutputFormat::Step;
            let output = output.unwrap_or_else(|| format.default_output_path(&input, None));
            openstl_core::export(&model, format, &output).map_err(|e| e.to_string())?;
            println!("Wrote {}", output.display());
            Ok(())
        }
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
    let kind = model.stl_kind.map_or("", |k| k.name());
    println!(
        "File          : {} ({kind} {})",
        model.path.display(),
        model.format
    );
    println!("{}", model.report);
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
}

fn help() -> String {
    let names = |names: Vec<&str>| names.join(", ");
    format!(
        "openstl {version}\n\
         Convert triangle meshes into CAD files.\n\
         \n\
         USAGE:\n\
         \x20   openstl <INPUT>                        convert INPUT (shorthand for `convert`)\n\
         \x20   openstl convert <INPUT> [-o <OUTPUT>]  convert INPUT; OUTPUT defaults to INPUT\n\
         \x20                                          with the new extension, next to it\n\
         \x20   openstl info <INPUT>                   check a model and print a report\n\
         \x20   openstl --help | --version\n\
         \n\
         SUPPORTED FORMATS:\n\
         \x20   input : {inputs}\n\
         \x20   output: {outputs} (writer not available yet: planned for milestone M1)\n",
        version = env!("CARGO_PKG_VERSION"),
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

    #[test]
    fn no_arguments_shows_help() {
        assert_eq!(parse(args(&[])), Ok(Command::Help));
        assert_eq!(parse(args(&["--help"])), Ok(Command::Help));
        assert_eq!(parse(args(&["-V"])), Ok(Command::Version));
    }

    #[test]
    fn a_bare_file_means_convert() {
        assert_eq!(
            parse(args(&["part.stl"])),
            Ok(Command::Convert {
                input: "part.stl".into(),
                output: None
            })
        );
    }

    #[test]
    fn convert_accepts_an_output_before_or_after_the_input() {
        let expected = Ok(Command::Convert {
            input: "a.stl".into(),
            output: Some("b.step".into()),
        });
        assert_eq!(parse(args(&["convert", "a.stl", "-o", "b.step"])), expected);
        assert_eq!(
            parse(args(&["convert", "--output", "b.step", "a.stl"])),
            expected
        );
        assert_eq!(parse(args(&["a.stl", "-o", "b.step"])), expected);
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
    }
}
