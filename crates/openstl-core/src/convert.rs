//! High-level entry points shared by the command line and the GUI.
//!
//! The flow is always the same: [`load`] a file (read, weld, validate), then
//! [`export`] the loaded model to a CAD format. Loading is separate so a UI can
//! show the validation report before the user decides to convert.

use std::path::{Path, PathBuf};

use crate::stl::{self, StlKind};
use crate::validate::{MeshReport, analyze};
use crate::{Error, InputFormat, Mesh, OutputFormat, Result};

/// A model that has been read and validated.
#[derive(Debug)]
pub struct LoadedModel {
    /// File the model was read from.
    pub path: PathBuf,
    /// Format of that file.
    pub format: InputFormat,
    /// STL flavour, when the input is an STL file.
    pub stl_kind: Option<StlKind>,
    /// Triangles with welded vertices.
    pub mesh: Mesh,
    /// Validation findings.
    pub report: MeshReport,
    /// Non-fatal oddities found while reading.
    pub warnings: Vec<String>,
}

/// Reads and validates `path`, choosing the format from its extension.
pub fn load(path: &Path) -> Result<LoadedModel> {
    let format = InputFormat::from_path(path).ok_or_else(|| {
        let ext = path.extension().map_or_else(
            || "no extension".into(),
            |e| format!("`.{}`", e.to_string_lossy()),
        );
        Error::UnsupportedFormat(format!(
            "{ext}; supported input formats: {}",
            InputFormat::ALL
                .iter()
                .map(|f| f.name())
                .collect::<Vec<_>>()
                .join(", ")
        ))
    })?;
    load_as(path, format)
}

/// Reads and validates `path` as the given `format`, ignoring its extension.
pub fn load_as(path: &Path, format: InputFormat) -> Result<LoadedModel> {
    match format {
        InputFormat::Stl => {
            let parsed = stl::read_file(path)?;
            let report = analyze(&parsed.mesh);
            Ok(LoadedModel {
                path: path.to_path_buf(),
                format,
                stl_kind: Some(parsed.kind),
                mesh: parsed.mesh,
                report,
                warnings: parsed.warnings,
            })
        }
    }
}

/// Writes `model` to `output` in the given CAD `format`.
///
/// Milestone M0 only reads and validates: every export currently returns
/// [`Error::NotImplemented`]. STEP export arrives with milestone M1.
pub fn export(model: &LoadedModel, format: OutputFormat, output: &Path) -> Result<()> {
    let _ = (model, output);
    match format {
        OutputFormat::Step => Err(Error::NotImplemented(
            "STEP export (planned for milestone M1)",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{TempFile, binary_stl, unit_cube};

    #[test]
    fn load_reads_and_validates_a_binary_stl() {
        let file = TempFile::new("cube.stl", &binary_stl("cube", &unit_cube()));
        let model = load(file.path()).unwrap();
        assert_eq!(model.format, InputFormat::Stl);
        assert_eq!(model.stl_kind, Some(StlKind::Binary));
        assert_eq!(model.mesh.triangle_count(), 12);
        assert!(model.report.is_valid_solid());
        assert!(model.warnings.is_empty());
    }

    #[test]
    fn load_accepts_an_uppercase_extension() {
        let file = TempFile::new("CUBE.STL", &binary_stl("", &unit_cube()));
        assert!(load(file.path()).is_ok());
    }

    #[test]
    fn load_rejects_unknown_extensions_and_lists_the_supported_ones() {
        let file = TempFile::new("cube.obj", &binary_stl("", &unit_cube()));
        let msg = load(file.path()).unwrap_err().to_string();
        assert!(msg.contains("`.obj`") && msg.contains("STL"), "{msg}");
    }

    #[test]
    fn load_as_ignores_the_extension() {
        let file = TempFile::new("cube.dat", &binary_stl("", &unit_cube()));
        assert!(load_as(file.path(), InputFormat::Stl).is_ok());
    }

    #[test]
    fn load_reports_a_missing_file() {
        let err = load(Path::new("missing.stl")).unwrap_err();
        assert!(matches!(err, Error::Io { .. }), "{err}");
    }

    #[test]
    fn export_is_not_implemented_in_m0() {
        let file = TempFile::new("m0.stl", &binary_stl("", &unit_cube()));
        let model = load(file.path()).unwrap();
        let err = export(&model, OutputFormat::Step, Path::new("m0.step")).unwrap_err();
        assert!(matches!(err, Error::NotImplemented(_)));
    }
}
