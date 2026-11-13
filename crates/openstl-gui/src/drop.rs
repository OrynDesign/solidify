//! Decides what a dropped (or picked) path means for the converter, and what the
//! file dialogs offer.
//!
//! Only models are dropped: the destination of the result is chosen in the save
//! dialog when converting. The rules are kept apart from the window so they can be
//! tested without one.

use std::path::Path;

use openstl_core::InputFormat;

/// What a path should be used for.
#[derive(Debug, PartialEq, Eq)]
pub enum DropKind {
    /// A model file in a supported input format.
    Input(InputFormat),
    /// A folder: it cannot be converted.
    Folder,
    /// A file in a format the converter cannot read (a STEP file, for instance).
    Unsupported,
}

/// Classifies `path`: files are inputs by extension, anything else is refused.
pub fn classify(path: &Path) -> DropKind {
    if path.is_dir() {
        return DropKind::Folder;
    }
    match InputFormat::from_path(path) {
        Some(format) => DropKind::Input(format),
        None => DropKind::Unsupported,
    }
}

/// The extensions a file dialog filters by, each as written and in capitals.
///
/// The dialogs of Linux match a pattern such as `*.stl` letter by letter, so a
/// file called `PART.STL` (what many CAD programs write on Windows) would not be
/// listed; the dialogs of Windows ignore the case anyway, so nothing changes there.
pub fn dialog_extensions(extensions: &[&str]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for extension in extensions {
        for variant in [extension.to_string(), extension.to_uppercase()] {
            if !all.contains(&variant) {
                all.push(variant);
            }
        }
    }
    all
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
    fn folders_are_not_models() {
        assert_eq!(classify(&std::env::temp_dir()), DropKind::Folder);
    }

    #[test]
    fn other_files_are_refused_and_so_is_the_output_format() {
        assert_eq!(classify(Path::new("dir/model.obj")), DropKind::Unsupported);
        // A STEP file is what the converter writes, never what it reads.
        assert_eq!(classify(Path::new("result.step")), DropKind::Unsupported);
        assert_eq!(classify(Path::new("noextension")), DropKind::Unsupported);
    }

    #[test]
    fn the_dialogs_list_both_cases_of_every_extension_once() {
        assert_eq!(dialog_extensions(&["stl"]), ["stl", "STL"]);
        assert_eq!(
            dialog_extensions(&["step", "stp"]),
            ["step", "STEP", "stp", "STP"]
        );
        // Nothing is repeated when an extension is already in capitals.
        assert_eq!(dialog_extensions(&["STL", "3mf"]), ["STL", "3mf", "3MF"]);
    }
}
