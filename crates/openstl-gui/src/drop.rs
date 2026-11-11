//! Decides what a dropped (or picked) path means for the converter.
//!
//! The window does not rely on *where* a file lands: a file is the model to
//! convert and a folder is the destination. That keeps dropping robust and is
//! easy to test without a window.

use std::path::Path;

use openstl_core::InputFormat;

/// What a path should be used for.
#[derive(Debug, PartialEq, Eq)]
pub enum DropKind {
    /// A model file in a supported input format.
    Input(InputFormat),
    /// A folder to write the result into.
    OutputFolder,
    /// Something the converter cannot use, with the reason to show the user.
    Unsupported(String),
}

/// Classifies `path`: folders are destinations, files are inputs by extension.
pub fn classify(path: &Path) -> DropKind {
    if path.is_dir() {
        return DropKind::OutputFolder;
    }
    match InputFormat::from_path(path) {
        Some(format) => DropKind::Input(format),
        None => {
            let supported: Vec<_> = InputFormat::ALL.iter().map(|f| f.name()).collect();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            DropKind::Unsupported(format!(
                "`{name}` is not a supported input file (supported: {})",
                supported.join(", ")
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stl_files_are_inputs_whatever_their_case() {
        assert_eq!(
            classify(Path::new("part.stl")),
            DropKind::Input(InputFormat::Stl)
        );
        assert_eq!(
            classify(Path::new("PART.STL")),
            DropKind::Input(InputFormat::Stl)
        );
    }

    #[test]
    fn folders_are_output_destinations() {
        assert_eq!(classify(&std::env::temp_dir()), DropKind::OutputFolder);
    }

    #[test]
    fn other_files_are_rejected_with_a_reason() {
        let DropKind::Unsupported(reason) = classify(Path::new("dir/model.obj")) else {
            panic!("an .obj file must not be accepted");
        };
        assert!(
            reason.contains("`model.obj`") && reason.contains("STL"),
            "{reason}"
        );
    }
}
