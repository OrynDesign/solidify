// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Where a report goes, and the limits that depend on it: the one place that knows the
//! destination, so that moving the project or giving a private address is a one-line change.

/// The page that opens a new issue of the project (a plain Markdown issue: GitHub fills the
/// box with `title` and `body` from the address, which it does not do for an issue form).
/// It is made from the one repository address of the workspace `Cargo.toml`.
pub const ISSUES_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new");

/// A private address to send a model to, for what must not be published (an issue of a public
/// repository is public). `None` until the maintainer gives one.
pub const PRIVATE_EMAIL: Option<&str> = None;

/// How long the whole address may be, in bytes.
///
/// GitHub refuses an address of about 8 KB (HTTP 414), but a person who is not signed in, or
/// whose session has expired, is sent to the login page with the whole address inside the
/// address of that page, encoded once more: measured against a public repository, the text
/// of the address is kept after the login up to 5,710 bytes, lost from 5,749 (the login
/// page then forgets where to go back to), an error from 6,990 and a refusal from 8,200; a
/// text in Chinese or Japanese, which an address makes three times as long and the login
/// page twice again, fails near 4,800. This is what stays clear of all of those: a typical
/// report is 1.5 to 3.3 KB, and a description of more than about 2,500 characters is cut in
/// the address (the whole report is copied, and the card says so).
pub const URL_BUDGET: usize = 4_500;

/// The largest attachment of an issue on GitHub (25 MB, as its documentation says).
pub const ATTACHMENT_LIMIT: u64 = 25 * 1024 * 1024;

/// The largest file the window puts in a zip: it is read into memory, and a zip of that size
/// is past the limit above anyway.
pub const MAX_FILE: u64 = 128 * 1024 * 1024;

/// How many characters of the person's own text go in a report.
pub const MAX_TEXT_CHARS: usize = 6_000;

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers that what the card promises and what a person can do rest on: a change is
    /// meant, not by chance, so it breaks this test and says what else to look at.
    #[test]
    fn the_numbers_and_the_address_that_the_rest_rests_on_are_pinned() {
        // The page of the project (the only place that a report goes to): the repository
        // address of `Cargo.toml` and the path of a new issue.
        assert_eq!(
            ISSUES_URL.strip_suffix("/issues/new"),
            Some(env!("CARGO_PKG_REPOSITORY"))
        );
        assert!(ISSUES_URL.starts_with("https://github.com/"));
        // Under the 5,710 bytes that GitHub keeps through a login, and under the 4,800 at
        // which a text of Chinese or Japanese fails there.
        assert_eq!(URL_BUDGET, 4_500);
        // The person's own text, in characters (the box takes no more).
        assert_eq!(MAX_TEXT_CHARS, 6_000);
        // What GitHub says an attachment may be, and what the window puts in a zip.
        assert_eq!(ATTACHMENT_LIMIT, 25 * 1024 * 1024);
        assert_eq!(MAX_FILE, 128 * 1024 * 1024);
        // No private address until the maintainer gives one (the card then shows it).
        assert_eq!(PRIVATE_EMAIL, None);
        // The text of a long report is cut in the address and whole on the clipboard: the
        // budget is a few thousand bytes, the text a few thousand characters.
        const { assert!(URL_BUDGET < MAX_TEXT_CHARS * 3) };
        const { assert!(ISSUES_URL.len() + 100 < URL_BUDGET) };
    }
}
