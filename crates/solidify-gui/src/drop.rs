// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Decides what a dropped (or picked) path means for the converter, and what the
//! file dialogs offer.
//!
//! Only models are dropped: the destination of the result is chosen in the save
//! dialog when converting. The rules are kept apart from the window so they can be
//! tested without one.

use std::path::Path;

use solidify_core::{InputFormat, LengthUnit};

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

/// The input formats in the order of the filters of the file dialog: `first`, which
/// the dialog opens on (the one the selector shows), and then every other one.
pub fn dialog_filters(first: InputFormat) -> Vec<InputFormat> {
    std::iter::once(first)
        .chain(InputFormat::ALL.iter().copied().filter(|&f| f != first))
        .collect()
}

/// What the file dialog that chooses a model is given: for each input format, in the
/// order of [`dialog_filters`], its name and its extensions as [`dialog_extensions`]
/// writes them. Whatever the system, a file of any supported format is listed
/// whatever the case of its name.
pub fn dialog_filter_list(first: InputFormat) -> Vec<(&'static str, Vec<String>)> {
    dialog_filters(first)
        .into_iter()
        .map(|format| (format.name(), dialog_extensions(format.extensions())))
        .collect()
}

/// The unit to show after a model has been read, and whether it comes from the file.
///
/// A file that declares a unit chooses it, even over the user's own choice (the file
/// is the likelier truth, and the unit stays one click away). A file that declares
/// none leaves the user's choice alone, but gives up a unit that the previous file
/// had chosen: that one was never the user's.
pub fn unit_after_reading(
    current: LengthUnit,
    from_file: bool,
    declared: Option<LengthUnit>,
) -> (LengthUnit, bool) {
    match declared {
        Some(unit) => (unit, true),
        None if from_file => (LengthUnit::default(), false),
        None => (current, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `3mf` as `3mf`, `stl` as `Stl`.
    fn capitalised(word: &str) -> String {
        let mut chars = word.chars();
        chars
            .next()
            .map(|first| first.to_uppercase().chain(chars).collect())
            .unwrap_or_default()
    }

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
    fn a_3mf_file_is_an_input_whatever_its_case() {
        assert_eq!(
            classify(Path::new("dir/part.3mf")),
            DropKind::Input(InputFormat::ThreeMf)
        );
        assert_eq!(
            classify(Path::new("PART.3MF")),
            DropKind::Input(InputFormat::ThreeMf)
        );
    }

    #[test]
    fn an_obj_file_is_an_input_whatever_its_case() {
        assert_eq!(
            classify(Path::new("dir/part.obj")),
            DropKind::Input(InputFormat::Obj)
        );
        assert_eq!(
            classify(Path::new("PART.OBJ")),
            DropKind::Input(InputFormat::Obj)
        );
    }

    #[test]
    fn a_ply_file_is_an_input_whatever_its_case() {
        assert_eq!(
            classify(Path::new("dir/part.ply")),
            DropKind::Input(InputFormat::Ply)
        );
        assert_eq!(
            classify(Path::new("PART.PLY")),
            DropKind::Input(InputFormat::Ply)
        );
    }

    #[test]
    fn folders_are_not_models() {
        assert_eq!(classify(&std::env::temp_dir()), DropKind::Folder);
    }

    #[test]
    fn other_files_are_refused_and_so_is_the_output_format() {
        assert_eq!(classify(Path::new("dir/model.dxf")), DropKind::Unsupported);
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

    #[test]
    fn the_file_dialog_opens_on_the_selected_format_and_offers_all_the_others() {
        for &selected in InputFormat::ALL {
            let filters = dialog_filters(selected);
            assert_eq!(filters[0], selected);
            assert_eq!(filters.len(), InputFormat::ALL.len());
            for format in InputFormat::ALL {
                assert_eq!(filters.iter().filter(|f| *f == format).count(), 1);
            }
        }
        // The others follow in their usual order.
        let rest: Vec<_> = InputFormat::ALL
            .iter()
            .copied()
            .filter(|&f| f != InputFormat::ThreeMf)
            .collect();
        assert_eq!(dialog_filters(InputFormat::ThreeMf)[1..], rest);
    }

    #[test]
    fn the_dialog_lists_every_supported_extension_in_both_cases_whatever_the_system() {
        for &selected in InputFormat::ALL {
            let filters = dialog_filter_list(selected);
            // The first filter is the selected format's.
            assert_eq!(filters[0].0, selected.name());
            for &format in InputFormat::ALL {
                let (_, extensions) = filters
                    .iter()
                    .find(|(name, _)| *name == format.name())
                    .unwrap_or_else(|| panic!("{format} has no filter"));
                for extension in format.extensions() {
                    assert!(extensions.contains(&extension.to_string()), "{extension}");
                    assert!(
                        extensions.contains(&extension.to_uppercase()),
                        "{extension}"
                    );
                }
            }
        }
        // The dialogs of Linux match `*.3mf` letter by letter, so the capitals are
        // there for the files of Windows programs; those of macOS need no dot.
        let filters = dialog_filter_list(InputFormat::ThreeMf);
        assert_eq!(
            filters[0],
            ("3MF", vec!["3mf".to_string(), "3MF".to_string()])
        );
        assert!(
            filters
                .iter()
                .all(|(_, e)| e.iter().all(|x| !x.starts_with('.') && !x.contains('*')))
        );
    }

    #[test]
    fn every_supported_file_is_an_input_on_every_system_whatever_its_name() {
        // What a Finder drop, a Windows path or a Linux argument can look like: the
        // extension decides, in any case, after any dots, in any folder.
        for &format in InputFormat::ALL {
            for extension in format.extensions() {
                for name in [
                    format!("part.{extension}"),
                    format!("PART.{}", extension.to_uppercase()),
                    format!("Part.{}", capitalised(extension)),
                    format!("my.model.v2.{extension}"),
                    format!("a name with spaces.{extension}"),
                    format!("naïve-\u{4e2d}\u{6587}.{extension}"),
                    format!("C:\\models\\part.{extension}"),
                    format!("/Users/me/Desktop/part.{extension}"),
                    format!(".{extension}"),
                ] {
                    let kind = classify(Path::new(&name));
                    // A file called just `.stl` has no extension, only a name.
                    if name == format!(".{extension}") {
                        assert_eq!(kind, DropKind::Unsupported, "{name}");
                    } else {
                        assert_eq!(kind, DropKind::Input(format), "{name}");
                    }
                }
            }
        }
        // A double extension is judged by the last one; a model is not recognised
        // by what comes before.
        assert_eq!(
            classify(Path::new("a.3mf.stl")),
            DropKind::Input(InputFormat::Stl)
        );
        assert_eq!(classify(Path::new("a.stl.bak")), DropKind::Unsupported);
        assert_eq!(classify(Path::new("a.stl ")), DropKind::Unsupported);
    }

    #[test]
    fn the_linux_desktop_entry_offers_every_input_format_to_the_file_manager() {
        // The file manager of Linux opens a file with Solidify only if the desktop
        // entry names its type. The `match` has no wildcard: a new format does not
        // compile until it is named here, and then it has to be in the entry. Each
        // format lists the type of newer systems and, where older ones differ, theirs.
        let entry = include_str!("../assets/linux/solidify.desktop");
        let mime = entry
            .lines()
            .find_map(|line| line.strip_prefix("MimeType="))
            .expect("the entry has a MimeType line");
        let types: Vec<&str> = mime.split(';').filter(|t| !t.is_empty()).collect();
        // `%F`, not `%f`: when several files are chosen the file manager hands them
        // all over, and the program opens its queue.
        assert!(
            entry
                .lines()
                .any(|l| l.starts_with("Exec=") && l.ends_with(" %F")),
            "the entry passes all the files that were chosen"
        );
        for &format in InputFormat::ALL {
            let wanted: &[&str] = match format {
                InputFormat::Stl => &["model/stl", "model/x.stl-binary", "model/x.stl-ascii"],
                InputFormat::ThreeMf => &["model/3mf", "application/vnd.ms-3mfdocument"],
                InputFormat::Obj => &["model/obj", "application/x-tgif"],
                InputFormat::Ply => &["application/x-ply"],
            };
            for wanted in wanted {
                assert!(
                    types.contains(wanted),
                    "{format}: {wanted} is not in {types:?}"
                );
            }
            assert!(
                entry
                    .lines()
                    .any(|l| l.starts_with("Keywords=") && l.contains(format.name())),
                "{format} is not among the keywords"
            );
        }
    }

    #[test]
    fn a_declared_unit_is_chosen_and_remembered_as_the_file_s() {
        // Even over a unit the user chose.
        assert_eq!(
            unit_after_reading(LengthUnit::Centimetre, false, Some(LengthUnit::Inch)),
            (LengthUnit::Inch, true)
        );
        assert_eq!(
            unit_after_reading(LengthUnit::Inch, true, Some(LengthUnit::Micrometre)),
            (LengthUnit::Micrometre, true)
        );
    }

    #[test]
    fn a_file_with_no_unit_keeps_the_users_choice_but_not_the_previous_files() {
        assert_eq!(
            unit_after_reading(LengthUnit::Metre, false, None),
            (LengthUnit::Metre, false)
        );
        assert_eq!(
            unit_after_reading(LengthUnit::Inch, true, None),
            (LengthUnit::Millimetre, false)
        );
    }
}
