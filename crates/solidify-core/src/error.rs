// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Error type shared by the whole library.

use std::fmt;
use std::io;
use std::path::PathBuf;

use crate::format::InputFormat;
use crate::solid::Blocker;

/// Convenient result alias used across the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong while reading, checking or converting a model.
#[derive(Debug)]
pub enum Error {
    /// A file could not be read or written.
    Io {
        /// File the operation was working on.
        path: PathBuf,
        /// Underlying operating-system error.
        source: io::Error,
    },
    /// The data is not a valid file of this format.
    InvalidFile {
        /// The format the file was read as.
        format: InputFormat,
        /// What is wrong with it, in English, for a developer.
        detail: String,
    },
    /// The file is valid but uses something Solidify cannot read yet.
    UnsupportedFeature {
        /// The format the file was read as.
        format: InputFormat,
        /// What it uses, in English.
        feature: String,
    },
    /// The file holds more than one object, and Solidify converts one per file.
    SeveralObjects {
        /// The format the file was read as.
        format: InputFormat,
        /// How many objects were found.
        found: usize,
    },
    /// The file extension or format is not supported.
    UnsupportedFormat(String),
    /// The requested feature is planned but not implemented yet.
    NotImplemented(&'static str),
    /// The model cannot be exported as a solid; each entry says why.
    Unsuitable(Vec<Blocker>),
    /// The output file already exists and overwriting was not requested.
    OutputExists(PathBuf),
    /// The output file would replace the input file.
    OutputIsInput(PathBuf),
}

/// A copy that says the same: an I/O error is rebuilt with its kind and its text (the
/// operating system's own code is not kept), which is all that is ever shown.
impl Clone for Error {
    fn clone(&self) -> Self {
        match self {
            Error::Io { path, source } => Error::Io {
                path: path.clone(),
                source: io::Error::new(source.kind(), source.to_string()),
            },
            Error::InvalidFile { format, detail } => Error::InvalidFile {
                format: *format,
                detail: detail.clone(),
            },
            Error::UnsupportedFeature { format, feature } => Error::UnsupportedFeature {
                format: *format,
                feature: feature.clone(),
            },
            Error::SeveralObjects { format, found } => Error::SeveralObjects {
                format: *format,
                found: *found,
            },
            Error::UnsupportedFormat(what) => Error::UnsupportedFormat(what.clone()),
            Error::NotImplemented(what) => Error::NotImplemented(what),
            Error::Unsuitable(blockers) => Error::Unsuitable(blockers.clone()),
            Error::OutputExists(path) => Error::OutputExists(path.clone()),
            Error::OutputIsInput(path) => Error::OutputIsInput(path.clone()),
        }
    }
}

impl Error {
    /// A file of `format` that is not valid, and why.
    pub fn invalid(format: InputFormat, detail: impl Into<String>) -> Self {
        Error::InvalidFile {
            format,
            detail: detail.into(),
        }
    }

    /// Wraps an I/O error together with the path it refers to.
    pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Error::Io {
            path: path.into(),
            source,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Error::InvalidFile { format, detail } => {
                write!(f, "invalid {format} file: {detail}")
            }
            Error::UnsupportedFeature { format, feature } => {
                write!(
                    f,
                    "this {format} file uses {feature}, which is not supported yet"
                )
            }
            Error::SeveralObjects { format, found } => write!(
                f,
                "this {format} file holds {found} objects; Solidify converts a single object \
                 per file and does not support several yet"
            ),
            Error::UnsupportedFormat(msg) => write!(f, "unsupported format: {msg}"),
            Error::NotImplemented(what) => write!(f, "not implemented yet: {what}"),
            Error::Unsuitable(reasons) => {
                write!(f, "this model cannot be exported as a solid yet:")?;
                reasons.iter().try_for_each(|r| write!(f, "\n  - {r}"))
            }
            Error::OutputExists(path) => write!(f, "{} already exists", path.display()),
            Error::OutputIsInput(path) => {
                write!(
                    f,
                    "the output would overwrite the input file {}",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_includes_path_for_io_errors() {
        let err = Error::io(
            "model.stl",
            io::Error::new(io::ErrorKind::NotFound, "missing"),
        );
        assert_eq!(err.to_string(), "model.stl: missing");
    }

    #[test]
    fn a_copy_of_an_error_says_the_same() {
        let errors = [
            Error::io("a.stl", io::Error::new(io::ErrorKind::NotFound, "gone")),
            Error::invalid(InputFormat::Obj, "line 3"),
            Error::UnsupportedFeature {
                format: InputFormat::ThreeMf,
                feature: "beams".into(),
            },
            Error::SeveralObjects {
                format: InputFormat::Ply,
                found: 2,
            },
            Error::UnsupportedFormat("dxf".into()),
            Error::NotImplemented("x"),
            Error::Unsuitable(vec![Blocker::NoTriangles, Blocker::BoundaryEdges(4)]),
            Error::OutputExists("a.step".into()),
            Error::OutputIsInput("a.stl".into()),
        ];
        for error in errors {
            assert_eq!(error.clone().to_string(), error.to_string());
        }
        let os = Error::io("b.stl", io::Error::from_raw_os_error(2));
        assert_eq!(os.clone().to_string(), os.to_string());
    }

    #[test]
    fn io_error_exposes_its_source() {
        use std::error::Error as _;
        let err = Error::io("a.stl", io::Error::other("boom"));
        assert!(err.source().is_some());
        assert!(Error::NotImplemented("x").source().is_none());
    }
}
