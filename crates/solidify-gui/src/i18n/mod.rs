// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The languages of the window.
//!
//! Every text the window shows is a [`Msg`]. Each language is a module of
//! [`langs`] with one exhaustive `match` over all of them, so a translation that
//! is missing does not compile. A text with values uses numbered placeholders
//! (`{0}`, `{1}`...) that a language may reorder, and it is worded as
//! "label: value" so that no sentence depends on the plural rules of a language.
//! The window asks for its texts every time it draws, so changing the [`Lang`]
//! changes everything at once.
//!
//! The details that the library produces for a developer (what is wrong inside
//! an STL file, the log of the OpenGL compiler...) are not translated: they are
//! shown as they are, after the translated sentence that introduces them.
//!
//! Nothing here touches the window, so the module is tested on every platform.

use std::fmt::{Display, Write as _};

use solidify_core::{Blocker, Error, Issue, LengthUnit, Warning};

mod langs;
mod msg;

pub use msg::Msg;

/// Defines the text of every message for one language (see `langs`).
macro_rules! translations {
    ($($id:ident => $text:literal,)*) => {
        /// The text of `msg` in this language.
        pub fn text(msg: $crate::i18n::Msg) -> &'static str {
            match msg {
                $($crate::i18n::Msg::$id => $text,)*
            }
        }
    };
}
use translations;

/// Lists the languages once: the variant, its name in its own language (what the
/// selector shows) and the module that holds its texts.
macro_rules! languages {
    ($($(#[$attr:meta])* $variant:ident: $name:literal, $module:ident;)*) => {
        /// A language the window can speak. The window starts in English.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub enum Lang {
            $($(#[$attr])* $variant,)*
        }

        impl Lang {
            /// Every language, in the order of the selector.
            pub const ALL: &'static [Lang] = &[$(Lang::$variant,)*];

            /// The name of the language in that language.
            pub fn native_name(self) -> &'static str {
                match self {
                    $(Lang::$variant => $name,)*
                }
            }

            /// The text of `msg` in this language.
            pub fn t(self, msg: Msg) -> &'static str {
                match self {
                    $(Lang::$variant => langs::$module::text(msg),)*
                }
            }

            /// The short code of the language (`en`, `it`...: the name of its
            /// module), which is how it is written in the settings file.
            pub fn code(self) -> &'static str {
                match self {
                    $(Lang::$variant => stringify!($module),)*
                }
            }

            /// The language with this code (see [`Lang::code`]), if there is one.
            pub fn from_code(code: &str) -> Option<Lang> {
                Lang::ALL.iter().copied().find(|lang| lang.code() == code)
            }
        }
    };
}

languages! {
    #[default]
    English: "English", en;
    Italian: "Italiano", it;
    French: "Français", fr;
    German: "Deutsch", de;
    Spanish: "Español", es;
    Portuguese: "Português", pt;
    Dutch: "Nederlands", nl;
    Polish: "Polski", pl;
    Swedish: "Svenska", sv;
    Czech: "Čeština", cs;
    Greek: "Ελληνικά", el;
    Romanian: "Română", ro;
    Hungarian: "Magyar", hu;
    Ukrainian: "Українська", uk;
    Russian: "Русский", ru;
    Chinese: "简体中文", zh;
    Japanese: "日本語", ja;
}

impl Lang {
    /// The text of `msg` with its `{0}`, `{1}`... replaced by `args`.
    pub fn tf(self, msg: Msg, args: &[&dyn Display]) -> String {
        fill(self.t(msg), args)
    }

    /// The name of a unit of length (`millimetres`, `inches`...).
    pub fn unit(self, unit: LengthUnit) -> &'static str {
        self.t(match unit {
            LengthUnit::Micrometre => Msg::UnitMicrometres,
            LengthUnit::Millimetre => Msg::UnitMillimetres,
            LengthUnit::Centimetre => Msg::UnitCentimetres,
            LengthUnit::Metre => Msg::UnitMetres,
            LengthUnit::Inch => Msg::UnitInches,
            LengthUnit::Foot => Msg::UnitFeet,
        })
    }

    /// A defect found in the model, as a sentence.
    pub fn issue(self, issue: &Issue) -> String {
        match issue {
            Issue::BoundaryEdges(n) => self.tf(Msg::IssueBoundaryEdges, &[n]),
            Issue::NonManifoldEdges(n) => self.tf(Msg::IssueNonManifoldEdges, &[n]),
            Issue::InconsistentEdges(n) => self.tf(Msg::IssueInconsistentEdges, &[n]),
            Issue::Inverted => self.t(Msg::IssueInverted).to_string(),
            Issue::DegenerateTriangles(n) => self.tf(Msg::IssueDegenerateTriangles, &[n]),
        }
    }

    /// A reason why the model cannot be exported yet, as a sentence.
    pub fn blocker(self, blocker: &Blocker) -> String {
        match blocker {
            Blocker::BoundaryEdges(n) => self.tf(Msg::BlockBoundaryEdges, &[n]),
            Blocker::NonManifoldEdges(n) => self.tf(Msg::BlockNonManifoldEdges, &[n]),
            Blocker::InconsistentEdges(n) => self.tf(Msg::BlockInconsistentEdges, &[n]),
            Blocker::DegenerateTriangles(n) => self.tf(Msg::BlockDegenerateTriangles, &[n]),
            Blocker::NoTriangles => self.t(Msg::BlockNoTriangles).to_string(),
            Blocker::InwardShells { inward, total } => {
                self.tf(Msg::BlockInwardShells, &[inward, total])
            }
            Blocker::FlatShells { flat, total } => self.tf(Msg::BlockFlatShells, &[flat, total]),
            Blocker::Topology(detail) => self.tf(Msg::BlockTopology, &[detail]),
        }
    }

    /// Something worth telling the user that did not stop the work, as a sentence.
    pub fn warning(self, warning: &Warning) -> String {
        match warning {
            Warning::TrailingBytes(n) => self.tf(Msg::WarnTrailingBytes, &[n]),
            Warning::TurnedInsideOut => self.t(Msg::WarnTurnedInsideOut).to_string(),
            Warning::DroppedTriangles(n) => self.tf(Msg::WarnDroppedTriangles, &[n]),
            Warning::WeldedVertices(n) => self.tf(Msg::WarnWeldedVertices, &[n]),
            Warning::RemovedDegenerateTriangles(n) => self.tf(Msg::WarnRemovedDegenerate, &[n]),
            Warning::RemovedDuplicateTriangles(n) => self.tf(Msg::WarnRemovedDuplicates, &[n]),
            Warning::FlippedTriangles(n) => self.tf(Msg::WarnFlippedTriangles, &[n]),
            Warning::FilledHoles { holes, triangles } => {
                self.tf(Msg::WarnFilledHoles, &[holes, triangles])
            }
            Warning::SkippedObjects(n) => self.tf(Msg::WarnSkippedObjects, &[n]),
            Warning::TriangleCountFromSize { declared, found } => {
                self.tf(Msg::WarnCountFromSize, &[declared, found])
            }
            // The window converts files of one object (it does not ask for several), so these
            // cannot come up: the library's own words will do.
            Warning::EmptyObjects(_) | Warning::ObjectsTogether { .. } => warning.to_string(),
        }
    }

    /// An error of the library, as text for the user (several lines when a model
    /// cannot be exported for several reasons).
    pub fn error(self, error: &Error) -> String {
        match error {
            Error::Io { path, source } => self.tf(Msg::ErrCannotAccess, &[&path.display(), source]),
            Error::InvalidFile { format, detail } => {
                self.tf(Msg::ErrInvalidFile, &[format, detail])
            }
            Error::SeveralObjects { format, found } => {
                self.tf(Msg::ErrSeveralObjects, &[format, found])
            }
            Error::UnsupportedFeature { format, feature } => {
                self.tf(Msg::ErrUnsupportedFeature, &[format, feature])
            }
            Error::Unsuitable(blockers) => {
                let mut text = self.t(Msg::ErrUnsuitable).to_string();
                for blocker in blockers {
                    text.push_str("\n- ");
                    text.push_str(&self.blocker(blocker));
                }
                text
            }
            Error::OutputExists(path) => self.tf(Msg::ErrOutputExists, &[&path.display()]),
            Error::OutputIsInput(path) => self.tf(Msg::ErrOutputIsInput, &[&path.display()]),
            // The window checks the format before reading and only offers formats
            // that exist, so these cannot come up: the library's own words will do.
            Error::UnsupportedFormat(_) | Error::NotImplemented(_) => error.to_string(),
        }
    }
}

/// Replaces `{0}`, `{1}`... in `template` by the matching entries of `args`.
///
/// A placeholder may appear several times or not at all. Whatever is not a
/// placeholder with an argument (a lone `{`, `{}`, `{7}` with fewer arguments)
/// stays as written.
pub fn fill(template: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16 * args.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let argument = tail.find('}').and_then(|end| {
            let digits = &tail[1..end];
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some((args.get(digits.parse::<usize>().ok()?)?, end))
        });
        match argument {
            Some((arg, end)) => {
                // Writing into a `String` cannot fail.
                let _ = write!(out, "{arg}");
                rest = &tail[end + 1..];
            }
            None => {
                out.push('{');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::io;

    use solidify_core::InputFormat;

    use super::*;

    /// The numbers inside `{...}`, sorted, without repeats.
    fn placeholders(text: &str) -> Vec<usize> {
        let mut found = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let tail = &rest[start + 1..];
            let end = tail.find('}').expect("a `{` without its `}`");
            found.push(tail[..end].parse().expect("a placeholder is a number"));
            rest = &tail[end + 1..];
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    #[test]
    fn fill_replaces_numbered_placeholders_in_any_order() {
        assert_eq!(fill("{1} before {0}", &[&"a", &2]), "2 before a");
        assert_eq!(fill("no placeholders", &[&1]), "no placeholders");
        assert_eq!(fill("{0}", &[&"only"]), "only");
        assert_eq!(fill("`{0}` è {1}!", &[&"x", &7]), "`x` è 7!");
        assert_eq!(fill("{0} and {0}", &[&3]), "3 and 3");
    }

    #[test]
    fn fill_leaves_alone_what_is_not_a_placeholder_with_an_argument() {
        assert_eq!(fill("{2}", &[&1]), "{2}");
        assert_eq!(fill("{}", &[&1]), "{}");
        assert_eq!(fill("{+0}", &[&1]), "{+0}");
        assert_eq!(fill("{a}", &[&1]), "{a}");
        assert_eq!(fill("open { and {0}", &[&1]), "open { and 1");
        assert_eq!(fill("end {", &[&1]), "end {");
        assert_eq!(fill("{{0}}", &[&1]), "{1}");
    }

    #[test]
    fn languages_are_listed_once_and_named_differently() {
        let names: HashSet<_> = Lang::ALL.iter().map(|l| l.native_name()).collect();
        assert_eq!(names.len(), Lang::ALL.len());
        assert_eq!(Lang::ALL.len(), 17);
        assert_eq!(Lang::ALL[0], Lang::English);
        assert_eq!(Lang::default(), Lang::English);
    }

    #[test]
    fn languages_have_distinct_codes_that_find_them_again() {
        let codes: HashSet<_> = Lang::ALL.iter().map(|l| l.code()).collect();
        assert_eq!(codes.len(), Lang::ALL.len());
        for &lang in Lang::ALL {
            assert_eq!(Lang::from_code(lang.code()), Some(lang));
        }
        assert_eq!(Lang::English.code(), "en");
        assert_eq!(Lang::from_code("xx"), None);
        assert_eq!(Lang::from_code(""), None);
    }

    #[test]
    fn every_message_keeps_its_placeholders_in_every_language() {
        for &msg in Msg::ALL {
            let wanted = placeholders(Lang::English.t(msg));
            for &lang in Lang::ALL {
                assert_eq!(
                    placeholders(lang.t(msg)),
                    wanted,
                    "{msg:?} in {}",
                    lang.native_name()
                );
            }
        }
    }

    #[test]
    fn no_message_is_empty_or_padded() {
        for &lang in Lang::ALL {
            for &msg in Msg::ALL {
                let text = lang.t(msg);
                assert!(!text.is_empty(), "{msg:?} is empty in {lang:?}");
                assert_eq!(text, text.trim(), "{msg:?} is padded in {lang:?}");
            }
        }
    }

    #[test]
    fn translations_are_not_copies_of_english() {
        // Some words really are the same (`ASCII STL`, `Volume`); a table that is
        // mostly English was never translated.
        for &lang in Lang::ALL.iter().filter(|l| **l != Lang::English) {
            let copies = Msg::ALL
                .iter()
                .filter(|m| lang.t(**m) == Lang::English.t(**m))
                .count();
            assert!(
                copies * 10 < Msg::ALL.len(),
                "{lang:?} repeats English in {copies} of {} messages",
                Msg::ALL.len()
            );
        }
    }

    #[test]
    fn english_unit_names_are_those_of_the_library() {
        for unit in LengthUnit::ALL {
            assert_eq!(Lang::English.unit(unit), unit.name());
        }
    }

    #[test]
    fn the_note_about_a_declared_unit_names_the_unit_in_every_language() {
        for &lang in Lang::ALL {
            for unit in LengthUnit::ALL {
                let note = lang.tf(Msg::UnitDeclaredNote, &[&lang.unit(unit)]);
                assert!(note.contains(lang.unit(unit)), "{lang:?}: {note}");
                assert!(!note.contains('{'), "{lang:?}: {note}");
            }
        }
    }

    #[test]
    fn descriptions_show_every_number_and_leave_no_placeholder() {
        let issues = [
            Issue::BoundaryEdges(1234),
            Issue::NonManifoldEdges(1234),
            Issue::InconsistentEdges(1234),
            Issue::DegenerateTriangles(1234),
        ];
        let blockers = [
            Blocker::BoundaryEdges(1234),
            Blocker::NonManifoldEdges(1234),
            Blocker::InconsistentEdges(1234),
            Blocker::DegenerateTriangles(1234),
        ];
        let warnings = [
            Warning::TrailingBytes(1234),
            Warning::DroppedTriangles(1234),
            Warning::WeldedVertices(1234),
            Warning::RemovedDegenerateTriangles(1234),
            Warning::RemovedDuplicateTriangles(1234),
            Warning::FlippedTriangles(1234),
            Warning::SkippedObjects(1234),
        ];
        for &lang in Lang::ALL {
            let sentences = issues
                .iter()
                .map(|i| lang.issue(i))
                .chain(blockers.iter().map(|b| lang.blocker(b)))
                .chain(warnings.iter().map(|w| lang.warning(w)));
            for text in sentences {
                assert!(text.contains("1234"), "{lang:?}: {text}");
                assert!(!text.contains(['{', '}']), "{lang:?}: {text}");
            }

            let streamed = lang.warning(&Warning::TriangleCountFromSize {
                declared: 7,
                found: 1234,
            });
            assert!(
                streamed.contains('7') && streamed.contains("1234"),
                "{streamed}"
            );
            assert!(!streamed.contains(['{', '}']), "{streamed}");

            let holes = lang.warning(&Warning::FilledHoles {
                holes: 7,
                triangles: 1234,
            });
            assert!(holes.contains('7') && holes.contains("1234"), "{holes}");
            assert!(!holes.contains(['{', '}']), "{holes}");

            let shells = lang.blocker(&Blocker::InwardShells {
                inward: 3,
                total: 8,
            });
            assert!(shells.contains('3') && shells.contains('8'), "{shells}");
            let flat = lang.blocker(&Blocker::FlatShells { flat: 5, total: 9 });
            assert!(flat.contains('5') && flat.contains('9'), "{flat}");
            assert!(
                lang.blocker(&Blocker::Topology("detail".into()))
                    .contains("detail")
            );

            for text in [
                lang.issue(&Issue::Inverted),
                lang.blocker(&Blocker::NoTriangles),
                lang.warning(&Warning::TurnedInsideOut),
            ] {
                assert!(!text.is_empty() && !text.contains('{'), "{lang:?}: {text}");
            }
        }
    }

    #[test]
    fn errors_are_described_with_their_details() {
        for &lang in Lang::ALL {
            let io = lang.error(&Error::io("a/model.stl", io::Error::other("boom")));
            assert!(io.contains("model.stl") && io.contains("boom"), "{io}");

            let invalid = lang.error(&Error::invalid(InputFormat::ThreeMf, "too short"));
            assert!(
                invalid.contains("too short") && invalid.contains("3MF"),
                "{invalid}"
            );

            let several = lang.error(&Error::SeveralObjects {
                format: InputFormat::ThreeMf,
                found: 17,
            });
            assert!(
                several.contains("17") && several.contains("3MF"),
                "{several}"
            );
            assert!(!several.contains('{'), "{several}");

            let unsupported = lang.error(&Error::UnsupportedFeature {
                format: InputFormat::ThreeMf,
                feature: "beam lattices".into(),
            });
            assert!(
                unsupported.contains("beam lattices") && unsupported.contains("3MF"),
                "{unsupported}"
            );

            let exists = lang.error(&Error::OutputExists("out.step".into()));
            assert!(exists.contains("out.step"), "{exists}");
            let same = lang.error(&Error::OutputIsInput("in.stl".into()));
            assert!(same.contains("in.stl"), "{same}");

            let unsuitable = lang.error(&Error::Unsuitable(vec![
                Blocker::NoTriangles,
                Blocker::BoundaryEdges(42),
            ]));
            let lines: Vec<_> = unsuitable.lines().collect();
            assert_eq!(lines.len(), 3, "{unsuitable}");
            assert!(lines[1].starts_with("- ") && lines[2].contains("42"));
        }
    }

    #[test]
    fn errors_that_cannot_come_up_keep_the_library_wording() {
        let unsupported = Error::UnsupportedFormat("obj".into());
        assert_eq!(Lang::Italian.error(&unsupported), unsupported.to_string());
        let planned = Error::NotImplemented("hole repair");
        assert_eq!(Lang::Japanese.error(&planned), planned.to_string());
    }
}
