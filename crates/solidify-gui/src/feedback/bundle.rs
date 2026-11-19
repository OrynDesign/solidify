// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The zip that a person attaches to the issue: which files go in it, and writing it.
//!
//! `solidify-report-YYYYMMDD-HHMMSS.zip` (UTC: the standard library has no local time) holds,
//! in this order, `report.md` (exactly the text of the preview) and, **only if the person
//! ticked them**, `model.<ext>` (a copy of the model's file, byte for byte) and
//! `result.<ext>` (a copy of the STEP file the last conversion wrote). The names inside are
//! fixed: the original file name is never written, and no path. The writer is
//! `solidify_core::zipwrite`. The files are read into memory when the zip is made, so a file
//! over [`MAX_FILE`] is not offered.

use std::fs;
use std::path::Path;

use solidify_core::Error;
use solidify_core::step::format::timestamp;
use solidify_core::zipwrite::{ZipEntry, ZipTime, write_zip_file};

use super::destination::MAX_FILE;
use super::scrub::scrub;

/// The name of the report inside the zip.
pub const REPORT_NAME: &str = "report.md";

/// Why a file cannot go in the zip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unavailable {
    /// It is not there (any more), or it is not a file.
    Missing,
    /// It is larger than the window puts in a zip, with its size in bytes.
    TooLarge(u64),
}

/// The size of `path` if it can go in the zip.
pub fn attachable(path: &Path) -> Result<u64, Unavailable> {
    attachable_up_to(path, MAX_FILE)
}

fn attachable_up_to(path: &Path, largest: u64) -> Result<u64, Unavailable> {
    let metadata = fs::metadata(path).map_err(|_| Unavailable::Missing)?;
    if !metadata.is_file() {
        return Err(Unavailable::Missing);
    }
    match metadata.len() {
        size if size > largest => Err(Unavailable::TooLarge(size)),
        size => Ok(size),
    }
}

/// The name of a file inside the zip: `stem.ext`, with the extension of `path` when it is
/// short and plain (letters and digits), else `fallback`.
fn entry_name(stem: &str, path: &Path, fallback: &str) -> String {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|extension| {
            !extension.is_empty()
                && extension.len() <= 5
                && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
        .unwrap_or_else(|| fallback.to_string());
    format!("{stem}.{extension}")
}

/// The name of the model inside the zip (`model.stl`).
pub fn model_entry_name(path: &Path) -> String {
    entry_name("model", path, "bin")
}

/// The name of the result inside the zip (`result.step`).
pub fn result_entry_name(path: &Path) -> String {
    entry_name("result", path, "step")
}

/// A file of the zip, for the preview: its name inside and its size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    /// The name inside the zip.
    pub name: String,
    /// The size before compression, in bytes.
    pub size: u64,
}

/// What the zip would hold: the report and the files that can be attached, each with its path
/// and the size that was read from the disk (this asks nothing of the disk: it is called
/// from a frame).
pub fn plan(
    report: &str,
    model: Option<(&Path, u64)>,
    result: Option<(&Path, u64)>,
) -> Vec<Planned> {
    let mut files = vec![Planned {
        name: REPORT_NAME.to_string(),
        size: report.len() as u64,
    }];
    if let Some((path, size)) = model {
        files.push(Planned {
            name: model_entry_name(path),
            size,
        });
    }
    if let Some((path, size)) = result {
        files.push(Planned {
            name: result_entry_name(path),
            size,
        });
    }
    files
}

/// The name that the save dialog suggests, for the moment `unix_seconds` (UTC).
pub fn file_name(unix_seconds: u64) -> String {
    // `2026-11-11T09:08:07` becomes `20261111-090807`.
    let moment: String = timestamp(unix_seconds)
        .chars()
        .filter(|c| *c != '-' && *c != ':')
        .map(|c| if c == 'T' { '-' } else { c })
        .collect();
    format!("solidify-report-{moment}.zip")
}

/// The name that the save dialog suggests now.
pub fn file_name_now() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    file_name(seconds)
}

/// Why the zip could not be made, in English and with no path in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BundleError {
    /// A file could not be read.
    Read {
        /// "the model" or "the result".
        what: &'static str,
        /// What the system said.
        reason: String,
    },
    /// A file is over the limit, or gone.
    Unavailable {
        /// "the model" or "the result".
        what: &'static str,
        /// Why.
        why: Unavailable,
    },
    /// The zip would be written over the model or the result that it holds a copy of.
    WouldReplace {
        /// "the model" or "the result".
        what: &'static str,
    },
    /// The zip could not be written.
    Write(String),
}

impl std::fmt::Display for BundleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BundleError::Read { what, reason } => write!(f, "{what} could not be read: {reason}"),
            BundleError::Unavailable {
                what,
                why: Unavailable::Missing,
            } => write!(f, "{what} is not there any more"),
            BundleError::Unavailable {
                what,
                why: Unavailable::TooLarge(_),
            } => write!(f, "{what} is too large to attach"),
            BundleError::WouldReplace { what } => {
                write!(f, "the zip would replace {what}: choose another name")
            }
            BundleError::Write(reason) => f.write_str(reason),
        }
    }
}

/// The entries of the zip: the report, then the files that were asked for.
fn entries(
    report: &str,
    model: Option<&Path>,
    result: Option<&Path>,
) -> Result<Vec<ZipEntry>, BundleError> {
    let mut entries = vec![ZipEntry::new(REPORT_NAME, report)];
    let files = [
        (model, "the model", model.map(model_entry_name)),
        (result, "the result", result.map(result_entry_name)),
    ];
    for (path, what, name) in files {
        let (Some(path), Some(name)) = (path, name) else {
            continue;
        };
        attachable(path).map_err(|why| BundleError::Unavailable { what, why })?;
        let data = fs::read(path).map_err(|error| BundleError::Read {
            what,
            reason: error.to_string(),
        })?;
        entries.push(ZipEntry::new(name, data));
    }
    Ok(entries)
}

/// Whether `a` and `b` are the same file (the same path once links and `..` are resolved;
/// a file that is not there is not the same as another).
fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Which of the two files `destination` is, if one of them: "the model" or "the result".
pub fn would_replace(
    destination: &Path,
    model: Option<&Path>,
    result: Option<&Path>,
) -> Option<&'static str> {
    [(model, "the model"), (result, "the result")]
        .into_iter()
        .find(|(path, _)| path.is_some_and(|path| same_file(destination, path)))
        .map(|(_, what)| what)
}

/// Writes the zip to `destination` and returns its size. A file that exists is replaced only
/// when `overwrite` is set, and never when it is the model or the result that the zip holds
/// (the dialog asks about replacing a file, and a person who says yes to that has not
/// said yes to losing the model). Runs on a thread of its own: it reads the files.
pub fn save(
    destination: &Path,
    report: &str,
    model: Option<&Path>,
    result: Option<&Path>,
    overwrite: bool,
) -> Result<u64, BundleError> {
    if let Some(what) = would_replace(destination, model, result) {
        return Err(BundleError::WouldReplace { what });
    }
    let entries = entries(report, model, result)?;
    write_zip_file(destination, &entries, ZipTime::now(), overwrite).map_err(|error| {
        BundleError::Write(match error {
            Error::Io { source, .. } => source.to_string(),
            Error::OutputExists(_) => "a file with that name exists".to_string(),
            other => scrub(&other.to_string()),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A folder of its own that is removed when the test ends, also when it fails.
    struct TempDir(PathBuf);

    impl std::ops::Deref for TempDir {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn unique_dir(tag: &str) -> TempDir {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "solidify_gui_bundle_{tag}_{}_{n}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    /// A reproducible stream that deflate cannot shrink, so that it is stored as it is.
    fn noise(length: usize) -> Vec<u8> {
        let mut state = 0x2545_F491_4F6C_DD1D_u64;
        (0..length)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 24) as u8
            })
            .collect()
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle)
    }

    #[test]
    fn the_names_inside_the_zip_are_fixed_and_say_nothing_of_the_original() {
        assert_eq!(
            model_entry_name(Path::new("/home/jane/My Models/bracket-final.STL")),
            "model.stl"
        );
        assert_eq!(model_entry_name(Path::new("a/b.3mf")), "model.3mf");
        assert_eq!(model_entry_name(Path::new("noextension")), "model.bin");
        assert_eq!(model_entry_name(Path::new("x.longextension")), "model.bin");
        assert_eq!(model_entry_name(Path::new("x.s t")), "model.bin");
        assert_eq!(model_entry_name(Path::new("x.\u{5de6}")), "model.bin");
        assert_eq!(
            result_entry_name(Path::new("C:\\out\\bracket.step")),
            "result.step"
        );
        assert_eq!(
            result_entry_name(Path::new("out/bracket.STP")),
            "result.stp"
        );
        assert_eq!(result_entry_name(Path::new("out/bracket")), "result.step");
    }

    #[test]
    fn the_name_of_the_zip_is_the_date_and_the_time_in_utc() {
        assert_eq!(
            file_name(1_794_388_087),
            "solidify-report-20261111-090807.zip"
        );
        assert_eq!(file_name(0), "solidify-report-19700101-000000.zip");
        assert!(file_name_now().starts_with("solidify-report-20"));
        assert!(file_name_now().ends_with(".zip"));
    }

    #[test]
    fn a_file_can_be_attached_when_it_is_there_and_not_too_large() {
        let dir = unique_dir("attachable");
        let file = dir.join("model.stl");
        fs::write(&file, vec![0u8; 1000]).unwrap();
        assert_eq!(attachable(&file), Ok(1000));
        assert_eq!(attachable_up_to(&file, 1000), Ok(1000));
        assert_eq!(
            attachable_up_to(&file, 999),
            Err(Unavailable::TooLarge(1000))
        );
        assert_eq!(attachable(&dir.join("gone.stl")), Err(Unavailable::Missing));
        // A folder is not a file.
        assert_eq!(attachable(&dir), Err(Unavailable::Missing));
    }

    #[test]
    fn the_plan_lists_the_report_and_what_can_be_attached() {
        let model = Path::new("/home/jane/secret-name.stl");
        let result = Path::new("C:\\Users\\jane\\secret-name.step");
        let report = "### What happened\n";

        let nothing = plan(report, None, None);
        assert_eq!(
            nothing,
            [Planned {
                name: "report.md".into(),
                size: report.len() as u64
            }]
        );
        let both = plan(report, Some((model, 5000)), Some((result, 13)));
        let names: Vec<&str> = both.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["report.md", "model.stl", "result.step"]);
        assert_eq!(both[1].size, 5000);
        assert_eq!(both[2].size, 13);
        // Only what was given: no name of the original in what is planned.
        let only_result = plan(report, None, Some((result, 13)));
        assert_eq!(only_result.len(), 2);
        assert!(!both.iter().any(|p| p.name.contains("secret")));
    }

    #[test]
    fn the_zip_holds_the_files_that_were_ticked_and_no_name_or_path() {
        let dir = unique_dir("save");
        let model = dir.join("secret-name.stl");
        let model_bytes = noise(20_000);
        fs::write(&model, &model_bytes).unwrap();
        let result = dir.join("secret-name.step");
        fs::write(&result, "ISO-10303-21;\n".repeat(200)).unwrap();
        let report = "### What happened\n\nA bore stays as triangles.\n";

        // Only the model: report.md and model.stl.
        let zip = dir.join("one.zip");
        let size = save(&zip, report, Some(&model), None, false).unwrap();
        let bytes = fs::read(&zip).unwrap();
        assert_eq!(bytes.len() as u64, size);
        assert!(bytes.starts_with(b"PK\x03\x04"));
        assert!(contains(&bytes, b"report.md") && contains(&bytes, b"model.stl"));
        assert!(!contains(&bytes, b"result."));
        // The model is in the zip byte for byte (noise is stored, not deflated).
        assert!(contains(&bytes, &model_bytes));
        for private in ["secret-name", "solidify_gui_bundle", "home", "Users"] {
            assert!(!contains(&bytes, private.as_bytes()), "{private}");
        }

        // Neither: only the report.
        let alone = dir.join("alone.zip");
        save(&alone, report, None, None, false).unwrap();
        let bytes = fs::read(&alone).unwrap();
        assert!(contains(&bytes, b"report.md"));
        assert!(!contains(&bytes, b"model.") && !contains(&bytes, b"result."));

        // Both, in that order.
        let both = dir.join("both.zip");
        save(&both, report, Some(&model), Some(&result), false).unwrap();
        let bytes = fs::read(&both).unwrap();
        let at = |name: &str| {
            bytes
                .windows(name.len())
                .position(|w| w == name.as_bytes())
                .unwrap()
        };
        assert!(at("report.md") < at("model.stl") && at("model.stl") < at("result.step"));
    }

    #[test]
    fn a_zip_is_never_written_over_the_model_or_the_result_that_it_holds() {
        let dir = unique_dir("same");
        let model = dir.join("m.stl");
        let result = dir.join("r.step");
        fs::write(&model, "solid model").unwrap();
        fs::write(&result, "ISO-10303-21;").unwrap();
        // The dialog has asked about replacing the file and been told yes: still refused.
        let error = save(&model, "r", Some(&model), None, true).unwrap_err();
        assert_eq!(error, BundleError::WouldReplace { what: "the model" });
        assert_eq!(
            error.to_string(),
            "the zip would replace the model: choose another name"
        );
        let error = save(&result, "r", Some(&model), Some(&result), true).unwrap_err();
        assert_eq!(error, BundleError::WouldReplace { what: "the result" });
        // Neither was touched, also when the model is not even ticked for the zip.
        assert_eq!(fs::read_to_string(&model).unwrap(), "solid model");
        assert_eq!(fs::read_to_string(&result).unwrap(), "ISO-10303-21;");
        // The same file by another way (`..` and a folder that is there) is the same file.
        let detour = dir.join("sub").join("..").join("m.stl");
        fs::create_dir_all(dir.join("sub")).unwrap();
        assert!(save(&detour, "r", Some(&model), None, true).is_err());
        assert_eq!(fs::read_to_string(&model).unwrap(), "solid model");
        // Another file, also one that exists, is replaced when it is allowed.
        let other = dir.join("old.zip");
        fs::write(&other, "old").unwrap();
        save(&other, "r", Some(&model), Some(&result), true).unwrap();
        assert!(fs::read(&other).unwrap().starts_with(b"PK"));
        // A copy of the model that is not the model is another file.
        let copy = dir.join("copy.stl");
        fs::write(&copy, "solid model").unwrap();
        assert!(save(&copy, "r", Some(&model), None, true).is_ok());
    }

    #[test]
    fn a_zip_never_replaces_a_file_unless_asked_and_failures_are_worded_without_a_path() {
        let dir = unique_dir("refuse");
        let model = dir.join("m.stl");
        fs::write(&model, "solid").unwrap();
        let zip = dir.join("bundle.zip");
        save(&zip, "r", None, None, false).unwrap();
        let first = fs::read(&zip).unwrap();

        let error = save(&zip, "other", None, None, false).unwrap_err();
        assert_eq!(
            error,
            BundleError::Write("a file with that name exists".into())
        );
        assert_eq!(fs::read(&zip).unwrap(), first);
        save(&zip, "other", None, None, true).unwrap();
        assert_ne!(fs::read(&zip).unwrap(), first);

        // A model that is gone, or too large for the window.
        let gone = save(
            &dir.join("g.zip"),
            "r",
            Some(&dir.join("gone.stl")),
            None,
            false,
        )
        .unwrap_err();
        assert_eq!(
            gone,
            BundleError::Unavailable {
                what: "the model",
                why: Unavailable::Missing
            }
        );
        assert_eq!(gone.to_string(), "the model is not there any more");
        assert!(!dir.join("g.zip").exists());
        let large = BundleError::Unavailable {
            what: "the result",
            why: Unavailable::TooLarge(1),
        };
        assert_eq!(large.to_string(), "the result is too large to attach");

        // A folder that does not exist: the system's own words, with no path.
        let nowhere = dir.join("no-such-folder").join("x.zip");
        let error = save(&nowhere, "r", Some(&model), None, false).unwrap_err();
        let BundleError::Write(reason) = error else {
            panic!("a write error");
        };
        assert!(
            !reason.contains("no-such-folder") && !reason.contains(&*dir.to_string_lossy()),
            "{reason}"
        );
    }
}
