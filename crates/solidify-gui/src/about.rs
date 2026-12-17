// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! What the About card says (Help > About Solidify...): the name and the version, the copyright
//! line, the short notice that the GNU General Public License asks an interactive program to
//! show, and the two addresses.
//!
//! The words are made here, by one pure function, and drawn by `about_card.rs`, so that a test
//! can read them without a window. **They are in English in every language**: the notice is the
//! wording that the Free Software Foundation gives for it, and the licence is not translated by
//! the program (only the menu entry and the title of the card are, see `Msg::MenuAbout` and
//! `Msg::AboutTitle`).
//!
//! The notice follows section 0 of the licence ("Appropriate Legal Notices": an appropriate
//! copyright notice, that there is no warranty, that the program may be conveyed under the
//! licence, and how to see a copy) and the short notice of "How to Apply These Terms to Your New
//! Programs". `NOTICE` (a file of the repository and of the archives) holds the few additional
//! terms and the list of third-party material, and asks that the copyright notices of this card
//! be preserved.

/// The name of the program, as the title line of the card shows it.
pub(crate) const NAME: &str = "Solidify";
/// The copyright line, the same as the first line of every source file.
pub(crate) const COPYRIGHT: &str = "Copyright (c) 2026 Edoardo Guerra";
/// The attribution of the author, as `NOTICE` says it. Section 7(b) of the licence is used there to
/// ask that it is kept: it stays on this card in every copy and modified version.
pub(crate) const ATTRIBUTION: &str = "Original architecture and design by Edoardo Guerra.";
/// The SPDX identifier of the licence, as the second line of every source file says it.
pub(crate) const SPDX: &str = "SPDX-License-Identifier: GPL-3.0-or-later";
/// The licence text on the website of the Free Software Foundation.
pub(crate) const LICENCE_URL: &str = "https://www.gnu.org/licenses/gpl-3.0.html";
/// Where the source code and the project page are: the `repository` of `Cargo.toml`, so that the
/// address is written in one place of the manifest (the name of the repository is an assumption
/// until the repository exists).
pub(crate) const SOURCE_URL: &str = env!("CARGO_PKG_REPOSITORY");

/// An address the card shows and opens in the browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Link {
    /// What it is, in English.
    pub(crate) what: &'static str,
    pub(crate) url: &'static str,
}

/// What the card shows, from the top: the name with the version, the copyright, the notice (one
/// paragraph each), the addresses and the line that points to `NOTICE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct About {
    /// `Solidify 0.1.0 (ab12cd3)`.
    pub(crate) heading: String,
    pub(crate) copyright: &'static str,
    /// The attribution of the author, under the copyright line.
    pub(crate) attribution: &'static str,
    /// The licence by its SPDX identifier, under the copyright line.
    pub(crate) spdx: &'static str,
    /// The standard notice: free software, no warranty, a copy of the licence.
    pub(crate) notice: [&'static str; 3],
    pub(crate) licence: Link,
    pub(crate) source: Link,
    /// Where the additional terms and the third-party notices are.
    pub(crate) more: &'static str,
}

/// The card's words for a program of version `version` (the line that the Help card builds:
/// `0.1.0 (ab12cd3)`).
pub(crate) fn about(version: &str) -> About {
    About {
        heading: format!("{NAME} {version}"),
        copyright: COPYRIGHT,
        attribution: ATTRIBUTION,
        spdx: SPDX,
        notice: [
            "This program is free software: you can redistribute it and/or modify it under the \
             terms of the GNU General Public License as published by the Free Software \
             Foundation, either version 3 of the License, or (at your option) any later version.",
            "This program is distributed in the hope that it will be useful, but WITHOUT ANY \
             WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A \
             PARTICULAR PURPOSE. See the GNU General Public License for more details.",
            "You should have received a copy of the GNU General Public License along with this \
             program. If not, see the address below.",
        ],
        licence: Link {
            what: "GNU General Public License, version 3",
            url: LICENCE_URL,
        },
        source: Link {
            what: "Source code and project page",
            url: SOURCE_URL,
        },
        // One line: the card must show all its text in the smallest window without scrolling.
        more: "See NOTICE (additional terms) and THIRD-PARTY-NOTICES.txt (third-party licences).",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_heading_is_the_name_and_the_version_line() {
        assert_eq!(about("0.1.0 (ab12cd3)").heading, "Solidify 0.1.0 (ab12cd3)");
        assert_eq!(about("0.1.0").heading, "Solidify 0.1.0");
    }

    #[test]
    fn the_copyright_line_is_the_one_of_the_source_files() {
        assert_eq!(about("1").copyright, "Copyright (c) 2026 Edoardo Guerra");
    }

    #[test]
    fn the_attribution_is_the_line_of_the_notice_file() {
        assert_eq!(
            about("1").attribution,
            "Original architecture and design by Edoardo Guerra."
        );
    }

    #[test]
    fn the_card_and_the_notice_file_say_the_same_things() {
        // `NOTICE` asks that the notices of the About card are kept (section 7(b)): the card
        // must say what the file says.
        let notice = include_str!("../../../NOTICE");
        let card = about("1");
        for line in [card.copyright, card.attribution, "GPL-3.0-or-later"] {
            assert!(notice.contains(line), "NOTICE does not say {line:?}");
        }
        assert!(notice.contains(card.source.url));
    }

    #[test]
    fn the_notice_says_free_software_gpl_3_or_later_and_no_warranty() {
        let text = about("1").notice.join("\n");
        assert!(text.contains("free software"));
        assert!(text.contains("GNU General Public License"));
        assert!(
            text.contains("either version 3 of the License, or (at your option) any later version")
        );
        assert!(text.contains("WITHOUT ANY WARRANTY"));
        assert!(text.contains("MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE"));
        // The short notice of the licence has three paragraphs.
        assert_eq!(about("1").notice.len(), 3);
    }

    #[test]
    fn the_spdx_name_is_the_one_of_the_source_headers() {
        assert_eq!(about("1").spdx, "SPDX-License-Identifier: GPL-3.0-or-later");
        // ... and the card shows the licence by name and by address as well.
        assert!(
            about("1")
                .licence
                .what
                .contains("GNU General Public License")
        );
    }

    #[test]
    fn the_two_addresses_are_the_licence_page_and_the_repository() {
        let card = about("1");
        assert_eq!(
            card.licence.url,
            "https://www.gnu.org/licenses/gpl-3.0.html"
        );
        // The repository of the manifest: on GitHub, and not the old address of the project.
        assert_eq!(card.source.url, env!("CARGO_PKG_REPOSITORY"));
        assert!(card.source.url.starts_with("https://github.com/"));
        assert!(card.source.url.ends_with("/Solidify"));
        assert!(card.licence.url.starts_with("https://"));
    }

    #[test]
    fn a_line_points_to_notice_and_the_third_party_notices() {
        let more = about("1").more;
        assert!(more.contains("NOTICE"));
        assert!(more.contains("third-party"));
        // The name of the file that the packages carry (scripts/package_windows.py and the others).
        assert!(more.contains("THIRD-PARTY-NOTICES.txt"));
    }

    #[test]
    fn the_words_are_plain_ascii_so_that_every_language_can_draw_them() {
        let card = about("0.1.0 (ab12cd3-dirty)");
        let mut all = vec![
            card.heading.as_str(),
            card.copyright,
            card.attribution,
            card.spdx,
            card.more,
        ];
        all.extend(card.notice);
        all.extend([
            card.licence.what,
            card.licence.url,
            card.source.what,
            card.source.url,
        ]);
        for text in all {
            assert!(text.is_ascii(), "{text}");
        }
    }
}
