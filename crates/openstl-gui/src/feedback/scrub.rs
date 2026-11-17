// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Cleaning a text before it leaves the program: a file path is replaced by `<path>`, and
//! what an error quotes from a file is left out.
//!
//! The report is built from data, so no path should get in; this is the last gate for the
//! strings that come from elsewhere (the text of an error, a notice, what the system said),
//! and the test of the text that the person typed. Taking too much is safe, leaving a first
//! name behind is not, so a path runs to the end of the line:
//!
//! | Shape | Example |
//! |---|---|
//! | Windows drive, either slash, or drive-relative | `C:\Users\Jane Doe\a.stl`, `D:/models/part.3mf`, `C:Users\jane` |
//! | rooted, relative and environment | `\Users\jane\a.stl`, `\Device\HarddiskVolume3\x`, `..\x`, `.\x`, `%USERPROFILE%\x`, `$HOME/x`, `${HOME}/x`, `$env:USERPROFILE\x` |
//! | UNC and device paths, also doubled as a debug print shows them | `\\nas\share\a.stl`, `//nas/share/a.stl`, `\\?\C:\Users\x\a.stl`, `\\\\nas\\share\\x` |
//! | Linux and macOS | `/home/jane/a.stl`, `/Users/Jane Doe/My Models/a.stl`, `/tmp/x`, `/SECRET.stl`, `./x`, `../x`, `host:/home/x` |
//! | the home folder, `file:` | `~/a.stl`, `~jane/a.stl`, `file:///home/x/a.stl`, `file:/home/x` |
//!
//! A path starts at the beginning of the text or after any character that is not a letter,
//! a digit, `/`, `.` or `:` (a space, a quote, a bracket, `=`, `,`, `;`, `|`, `@`, a zero-width
//! character...), and also after a colon (`read:/home/x`, `host:~/x`; not `//host/share`, so
//! that `https://github.com/x` stays). So `and/or`, `1/2`, `W/m`, `3D/Objects/part.model`,
//! `+/-0.1mm` and a lone `/` stay as they are. It ends at the end of the line, at a `"`, `<`,
//! `>`, `|`, `*` or `?` (none can be in a Windows path), or at a colon followed by a space or
//! the end ("C:\a\b.stl: Access is denied").
//!
//! What a path is is decided from the characters around its start and up to the first
//! separator, never from what comes after the path (a path takes spaces with it, and a
//! decision that looked beyond would change when the path is gone): one pass is stable, and
//! [`scrub`] still repeats until nothing changes. A single name is not told from a word
//! (`/x`, `a:b`, `~5/6` stay), but a root folder (`/tmp`) and a name with an extension
//! (`/SECRET.stl`) are.
//!
//! [`redact_quoted`] is for the error messages of the readers, which quote the word of the
//! file that they cannot read: `invalid number `SECRETNAME``.

/// What a path becomes.
pub const PLACEHOLDER: &str = "<path>";

/// What the word of a file becomes in an error message.
pub const REDACTED: &str = "...";

/// The first folders of a Unix path, for a path that has only one part (`/tmp`).
const ROOTS: [&str; 20] = [
    "home", "Users", "root", "tmp", "var", "mnt", "Volumes", "private", "media", "opt", "srv",
    "run", "usr", "etc", "proc", "sys", "dev", "bin", "lib", "nix",
];

/// How many times a text is cleaned again after a change: one is enough (see above), the
/// others are a net.
const MAX_PASSES: usize = 4;

/// `text` with every file path replaced by [`PLACEHOLDER`].
pub fn scrub(text: &str) -> String {
    let Some(mut current) = pass(text) else {
        return text.to_string();
    };
    for _ in 1..MAX_PASSES {
        match pass(&current) {
            Some(next) => current = next,
            None => break,
        }
    }
    current
}

/// Whether `text` holds a path that [`scrub`] would take out, or an e-mail address: a
/// reason to ask the person to look at it again.
pub fn looks_private(text: &str) -> bool {
    pass(text).is_some() || has_email(text)
}

/// One cleaning of `text`: `None` when there was no path in it.
fn pass(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut copied = 0;
    let mut previous: Option<char> = None;
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        if let Some(length) = path_at(rest, previous) {
            out.push_str(&text[copied..at]);
            out.push_str(PLACEHOLDER);
            at += length;
            copied = at;
            previous = text[..at].chars().next_back();
            continue;
        }
        if c == '\\' && (boundary(previous) || previous == Some(':')) {
            // No path starts here, and the characters before it were no obstacle, so none
            // starts in the run of backslashes that this one begins (a run is a path or it is
            // not, as a whole): a long run is not looked at again from every backslash.
            let run = rest.bytes().take_while(|&byte| byte == b'\\').count();
            at += run;
            previous = Some('\\');
            continue;
        }
        previous = Some(c);
        at += c.len_utf8();
    }
    if copied == 0 {
        return None;
    }
    out.push_str(&text[copied..]);
    Some(out)
}

/// Whether the character before a path lets one start: anything that is not a letter, a
/// digit, `/`, `.` or `:`.
fn boundary(previous: Option<char>) -> bool {
    previous.is_none_or(|c| !(c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | ':')))
}

/// If a path starts at the beginning of `rest`, the length of it in bytes.
fn path_at(rest: &str, previous: Option<char>) -> Option<usize> {
    let first = rest.chars().next()?;
    // After a colon a path may start too (`read:/home/x`), but not `//host/share`: that is
    // what an address looks like (`https://github.com/x`).
    let strict = boundary(previous);
    let loose = strict || previous == Some(':');
    let starts = match first {
        '/' => (strict && is_slashed_unc(rest)) || (loose && is_unix(rest)),
        '\\' => loose && is_backslashed(rest),
        '~' => loose && is_home(rest),
        '$' | '%' => loose && is_variable(rest),
        '.' => loose && is_dot(rest),
        c if c.is_ascii_alphabetic() => {
            // A drive letter is not the end of a word (`https://` is not `s:/`).
            (previous.is_none_or(|p| !p.is_ascii_alphanumeric()) && is_drive(rest))
                || (loose && is_file_uri(rest))
        }
        _ => false,
    };
    starts.then(|| path_end(rest))
}

/// A character that ends a path: none can be in a Windows path, and they are what sets a
/// path apart in a sentence.
fn is_stop(c: char) -> bool {
    matches!(c, '\n' | '\r' | '"' | '<' | '>' | '|' | '*' | '?')
}

/// A character of a name between two separators.
fn in_name(c: char) -> bool {
    !c.is_whitespace() && !is_stop(c) && c != '/' && c != '\\'
}

/// The length in bytes of the name at the start of `text`.
fn name_len(text: &str) -> usize {
    text.find(|c: char| !in_name(c)).unwrap_or(text.len())
}

/// Whether the text begins with something that is not white space: a path needs a name after
/// its start.
fn then_text(text: &str) -> bool {
    text.chars().next().is_some_and(|c| !c.is_whitespace())
}

/// A name that has an extension (`SECRET.stl`, `part.3mf`): a letter in the name before the
/// last point, two to five letters and digits after it, at least one a letter (`-0.1` and
/// `1.5mm` are numbers).
fn has_extension(name: &str) -> bool {
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    stem.chars().any(char::is_alphabetic)
        && (2..=5).contains(&extension.len())
        && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
        && extension.bytes().any(|byte| byte.is_ascii_alphabetic())
}

/// `C:\x` or `C:/x` (something after the slash), or `C:name\x`: a drive letter and a path.
fn is_drive(rest: &str) -> bool {
    let bytes = rest.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return false;
    }
    let after = &rest[2..];
    match after.chars().next() {
        Some('\\' | '/') => then_text(&after[1..]),
        // A name and then a slash: `C:Users\jane`, but not `a:b`.
        Some(c) if in_name(c) && c != ':' => {
            let length = after
                .find(|c: char| !in_name(c) || c == ':')
                .unwrap_or(after.len());
            matches!(after[length..].chars().next(), Some('\\' | '/'))
                && then_text(&after[length + 1..])
        }
        _ => false,
    }
}

/// `\\server\share`, `\\?\C:\`, `\\.\pipe`, the same doubled (`\\\\server\\share`), and
/// `\Users\jane` or `\Device\HarddiskVolume3` (a name of two characters or more, a backslash
/// and something): not an escape sequence such as `\n`.
fn is_backslashed(rest: &str) -> bool {
    let slashes = rest.bytes().take_while(|&byte| byte == b'\\').count();
    let after = &rest[slashes..];
    if slashes >= 2 {
        return then_text(after);
    }
    let length = name_len(after).min(after.find(':').unwrap_or(after.len()));
    after[..length].chars().count() >= 2
        && after[length..].starts_with('\\')
        && then_text(&after[length + 1..])
}

/// `//server/share` (something after the share).
fn is_slashed_unc(rest: &str) -> bool {
    let Some(after) = rest.strip_prefix("//") else {
        return false;
    };
    let length = name_len(after);
    length > 0 && after[length..].starts_with('/') && then_text(&after[length + 1..])
}

/// `/home/jane/a.stl`: a slash and a name, then another part; or a slash and one name that is
/// a well-known first folder (`/tmp`) or has an extension (`/SECRET.stl`), up to a space, a
/// closing bracket, a quotation mark or a colon.
fn is_unix(rest: &str) -> bool {
    let Some(after) = rest.strip_prefix('/') else {
        return false;
    };
    let length = name_len(after);
    if length == 0 {
        return false;
    }
    match after[length..].chars().next() {
        Some('/') => true,
        // A name followed by white space, a stop character or a backslash (a path may start
        // there, and be taken out): the same whatever comes after.
        _ => {
            // The name ends at the end of the word or at the first closing bracket, quotation
            // mark, comma or colon. A point at its end is not part of it only when nothing that
            // could be taken out of the text comes next (a drive letter may follow a point).
            let word = &after[..length];
            let end = word
                .find([':', ')', ']', '}', '\'', '`', ',', ';'])
                .unwrap_or(length);
            let mut name = &word[..end];
            if end < length
                || after[length..]
                    .chars()
                    .next()
                    .is_none_or(char::is_whitespace)
            {
                name = name.trim_end_matches('.');
            }
            ROOTS.contains(&name) || has_extension(name)
        }
    }
}

/// `./x`, `../x`, `.\x` and `..\x` (something after the slash).
fn is_dot(rest: &str) -> bool {
    [rest.strip_prefix(".."), rest.strip_prefix('.')]
        .into_iter()
        .flatten()
        .any(|after| after.starts_with(['/', '\\']) && then_text(&after[1..]))
}

/// `file:` and a slash: `file:///home/x`, `file:/home/x`, `file://server/share`.
fn is_file_uri(rest: &str) -> bool {
    rest.get(..5)
        .is_some_and(|start| start.eq_ignore_ascii_case("file:"))
        && rest[5..].starts_with('/')
}

/// `~/` or `~name/` (also `~+/`, `~-/` and the backslash): the home folder. A name starts
/// with a letter, so `~5/6` is a fraction.
fn is_home(rest: &str) -> bool {
    let Some(after) = rest.strip_prefix('~') else {
        return false;
    };
    let name: usize = match after.chars().next() {
        Some('/' | '\\') => 0,
        Some('+' | '-') => 1,
        Some(c) if c.is_alphabetic() || c == '_' => after
            .find(|c: char| !(c.is_alphanumeric() || "._-".contains(c)))
            .unwrap_or(after.len()),
        _ => return false,
    };
    after[name..].starts_with(['/', '\\'])
}

/// The length of the name of a variable at the start of `text`: letters, digits and `_`,
/// not starting with a digit.
fn variable_len(text: &str) -> usize {
    let mut chars = text.char_indices();
    match chars.next() {
        Some((_, c)) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return 0,
    }
    chars
        .find(|&(_, c)| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(text.len(), |(at, _)| at)
}

/// `%USERPROFILE%\x`, `$HOME/x`, `${HOME}/x`, `$env:USERPROFILE\x`: what the variable names
/// is the folder of a person, and what follows is inside it.
fn is_variable(rest: &str) -> bool {
    let after = if let Some(braced) = rest.strip_prefix("${") {
        let length = variable_len(braced);
        (length > 0 && braced[length..].starts_with('}')).then(|| &braced[length + 1..])
    } else if let Some(plain) = rest.strip_prefix('$') {
        let plain = match plain.get(..4) {
            Some(start) if start.eq_ignore_ascii_case("env:") => &plain[4..],
            _ => plain,
        };
        let length = variable_len(plain);
        (length > 0).then(|| &plain[length..])
    } else if let Some(percent) = rest.strip_prefix('%') {
        let length = variable_len(percent);
        (length > 0 && percent[length..].starts_with('%')).then(|| &percent[length + 1..])
    } else {
        None
    };
    after.is_some_and(|after| after.starts_with(['/', '\\']))
}

/// Where the path that starts at the beginning of `rest` ends: the length in bytes.
fn path_end(rest: &str) -> usize {
    // `\\?\` and `\\.\` (also doubled) have a character that would end any other path.
    let floor = {
        let slashes = rest.bytes().take_while(|&byte| byte == b'\\').count();
        if slashes >= 2 && matches!(rest.as_bytes().get(slashes), Some(b'?' | b'.')) {
            let after = slashes + 1;
            after
                + rest[after..]
                    .bytes()
                    .take_while(|&byte| byte == b'\\')
                    .count()
        } else {
            1
        }
    };
    let mut end = 0;
    let mut chars = rest.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let stops = match c {
            _ if is_stop(c) => true,
            // A colon that ends the path says what is wrong with it; one inside it (a
            // drive letter, `file://`) is followed by something else.
            ':' => chars.peek().is_none_or(|&(_, next)| next.is_whitespace()),
            _ => false,
        };
        if stops && at >= floor {
            return at;
        }
        end = at + c.len_utf8();
    }
    end
}

/// Words that the readers write themselves between backticks (`the file has no `vertex`
/// element`): they are not the file's.
const OWN_WORDS: &[&str] = &[
    "vertex",
    "face",
    "format",
    "model",
    "build",
    "<build>",
    "id",
    "objectid",
    "tristrips",
    "x",
    "y",
    "z",
    "version",
    "v1",
    "v2",
    "v3",
];

/// `text`, an error message of a reader, without the words of the file that it quotes: what
/// is between backticks (but a word the reader wrote itself, such as `vertex`) or between
/// apostrophes becomes [`REDACTED`], and so does the name of an element of a PLY file that is
/// not `vertex` or `face` (`in secret 4 (line 9)`).
///
/// A reader says `invalid number `SECRETNAME``, `the package has no part `3D/SECRET.model``
/// or `the required extension `http://example.org/jane``, and the report must not carry any
/// of those words. What cannot be told is cut: an opening backtick with no closing one cuts
/// the rest of the text.
pub fn redact_quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find(['`', '\'']) {
        let quote = rest[open..].chars().next().unwrap_or('`');
        let before = rest[..open].chars().next_back();
        let after = &rest[open + 1..];
        if quote == '\'' && !(before.is_none_or(|c| !c.is_alphanumeric()) && then_text(after)) {
            // An apostrophe inside a word (`doesn't`), or one that opens nothing.
            out.push_str(&rest[..=open]);
            rest = after;
            continue;
        }
        out.push_str(&rest[..=open]);
        match closing_quote(after, quote) {
            Some(close) => {
                let inner = &after[..close];
                let own = quote == '`' && OWN_WORDS.contains(&inner.trim());
                out.push_str(if own { inner } else { REDACTED });
                out.push(quote);
                rest = &after[close + 1..];
            }
            None if quote == '`' => {
                // Not closed: the word may run to the end (a message that was cut short).
                out.push_str(REDACTED);
                rest = "";
            }
            None => rest = after,
        }
    }
    out.push_str(rest);
    redact_element(&out)
}

/// The position of the quote that closes a quotation that starts at the beginning of `text`:
/// the first one that no letter or digit follows (a quote inside a word is part of it).
fn closing_quote(text: &str, quote: char) -> Option<usize> {
    let mut from = 0;
    while let Some(found) = text[from..].find(quote) {
        let at = from + found;
        if text[at + 1..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric())
        {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// `, in NAME 4 (line 9)` or `(byte 9)` of a PLY reader: NAME is the name that the file gave
/// to an element, unless it is `vertex` or `face`.
fn redact_element(text: &str) -> String {
    const IN: &str = ", in ";
    let Some(start) = text.find(IN) else {
        return text.to_string();
    };
    let head = start + IN.len();
    let Some(end) = text[head..].find(" (").map(|at| head + at) else {
        return text.to_string();
    };
    let mut words = text[head..end].split(' ');
    match (words.next(), words.next(), words.next()) {
        (Some(name), Some(number), None)
            if !matches!(name, "vertex" | "face")
                && !number.is_empty()
                && number.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            format!("{}an element {number}{}", &text[..head], &text[end..])
        }
        _ => text.to_string(),
    }
}

/// Whether some word of `text` is an e-mail address (`name@host.tld`).
fn has_email(text: &str) -> bool {
    text.split(|c: char| c.is_whitespace() || "<>()[]{},;:\"'`".contains(c))
        .any(|word| {
            let word = word.trim_end_matches(['.', '!', '?']);
            let Some((local, domain)) = word.split_once('@') else {
                return false;
            };
            let parts: Vec<&str> = domain.split('.').collect();
            !local.is_empty()
                && !domain.contains('@')
                && parts.len() >= 2
                && parts.iter().all(|part| !part.is_empty())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cases(pairs: &[(&str, &str)]) {
        for (before, after) in pairs {
            assert_eq!(scrub(before), *after, "{before:?}");
        }
    }

    #[test]
    fn windows_paths_go_whatever_the_slash_and_the_spaces() {
        cases(&[
            (
                r"C:\Users\Jane Doe\Desktop\a.stl: Access is denied",
                "<path>: Access is denied",
            ),
            ("D:/models/x y/part.3mf", "<path>"),
            (r"cannot read c:\a\b.stl", "cannot read <path>"),
            (r"C:\Users\O'Brien\a.stl", "<path>"),
            // Both paths of a line are taken with what lies between them.
            (r"copy C:\a\b.stl to D:\c", "copy <path>"),
            // The end of the line ends the path; the next line is left alone.
            ("C:\\a\\b.stl\nnext line", "<path>\nnext line"),
            // A quote ends it.
            (
                r#"opened "C:\a\b.stl" and left"#,
                r#"opened "<path>" and left"#,
            ),
            // The drive without a slash, the rooted and the relative forms, and what a debug
            // print makes of a backslash.
            (r"C:Users\jane\a.stl", "<path>"),
            (r"\Users\jane\a.stl", "<path>"),
            (r"\Device\HarddiskVolume3\Users\jane", "<path>"),
            (r"..\jane\y\a.stl", "<path>"),
            (r".\jane\a.stl", "<path>"),
            (r"C:\\Users\\jane\\a.stl", "<path>"),
            (r"%USERPROFILE%\jane\a.stl", "<path>"),
            (r"$env:USERPROFILE\jane\a.stl", "<path>"),
        ]);
    }

    #[test]
    fn unc_and_device_paths_go() {
        cases(&[
            (r"\\nas\share\jobs\a.stl", "<path>"),
            (r"\\?\C:\Users\x\a.stl", "<path>"),
            (r"\\.\pipe\name: broken", "<path>: broken"),
            (
                r"error at \\server\share\x: not found",
                "error at <path>: not found",
            ),
            ("//nas/share/jane/a.stl", "<path>"),
            (r"\\\\nas\\share\\jane\\a.stl", "<path>"),
            (r"\\\\?\\C:\\Users\\jane\\a.stl", "<path>"),
            (r"\\.\GLOBALROOT\Device\HarddiskVolume3\jane", "<path>"),
        ]);
    }

    #[test]
    fn linux_paths_go() {
        cases(&[
            ("/home/jane/models/a.stl", "<path>"),
            (
                "/tmp/x/a.stl: No such file or directory (os error 2)",
                "<path>: No such file or directory (os error 2)",
            ),
            ("/mnt/c/Users/x/a.stl", "<path>"),
            ("read (/home/jane/a.stl)", "read (<path>"),
            ("--out-dir=/var/tmp/out", "--out-dir=<path>"),
            ("in /tmp", "in <path>"),
            ("a model in /home", "a model in <path>"),
            ("/proc/sys/kernel/osrelease unreadable", "<path>"),
            // A name with an extension stands alone; so do the relative forms and scp.
            ("opened /SECRET.stl", "opened <path>"),
            ("./jane/a.stl", "<path>"),
            ("../jane/a.stl", "<path>"),
            ("./SECRET.stl", "<path>"),
            ("copy host:/home/jane/a.stl", "copy host:<path>"),
            ("read:/home/jane/a.stl", "read:<path>"),
            ("$HOME/jane/a.stl", "<path>"),
            ("${HOME}/jane/a.stl", "<path>"),
        ]);
    }

    #[test]
    fn macos_paths_go() {
        cases(&[
            ("/Users/Jane Doe/My Models/a.stl", "<path>"),
            ("/Volumes/Disk/a.stl: busy", "<path>: busy"),
            ("/private/var/folders/x/y", "<path>"),
            (
                "/Applications/openSTL.app/Contents/MacOS/openstl-gui",
                "<path>",
            ),
        ]);
    }

    #[test]
    fn the_home_folder_and_file_uris_go() {
        cases(&[
            ("~/a.stl", "<path>"),
            ("~jane/models/a.stl", "<path>"),
            ("see ~/Documents/x.stl", "see <path>"),
            ("file:///home/x/a.stl", "<path>"),
            ("FILE:///C:/Users/x/a.stl", "<path>"),
            ("file:/home/x/a.stl", "<path>"),
            ("file://server/share/jane/a.stl", "<path>"),
            ("host:~/jane/a.stl", "host:<path>"),
            (r"~\jane\a.stl", "<path>"),
            ("~+/jane/a.stl", "<path>"),
        ]);
    }

    #[test]
    fn a_path_starts_after_anything_that_is_not_a_letter_a_digit_or_a_point() {
        // The characters that a sentence puts before a path.
        for before in [
            "[", "{", "<", "(", "|", "@", "=", ",", ";", "\"", "'", "`", "\t", " ", "\u{a0}",
            "\u{200b}", "\u{202e}", "-", "_", "+", ">", "\u{65e5}", "!", "#", "&", ":",
        ] {
            for path in [
                "/home/jane/a.stl",
                "~/jane/a.stl",
                r"C:\Users\jane\a.stl",
                r"\\nas\share\jane",
                "file:///home/jane/a.stl",
            ] {
                let text = format!("failed {before}{path}");
                assert!(!scrub(&text).contains("jane"), "{text:?}");
            }
        }
        // Not after a letter, a digit, a slash or a point.
        for text in ["a/b/c", "1/2/3", "x./y/z", "a.b/c.d/e", "12/home/x"] {
            assert_eq!(scrub(text), text, "{text:?}");
        }
    }

    #[test]
    fn what_is_not_a_path_stays() {
        for text in [
            "and/or",
            "1/2",
            "W/m",
            "3D/Objects/part.model",
            "read 12 of 40 KB",
            "a lone / here",
            "/",
            "13/11/2026",
            "x86_64/aarch64",
            "STL/3MF/OBJ/PLY",
            "https://github.com/EdoGue/openSTL/issues/new",
            "a https://x.org/y link",
            "2092 triangles / 1046 vertices",
            "</details>",
            "see <b>bold</b> text",
            "[Version 10.0.22631.4460]",
            "boundary edges: 12, non-manifold edges: 0",
            "version: 0.1.0 (ab12cd3)",
            "C is a letter, C: alone",
            "",
            // What the brief of the reviewer asked to keep, and the one that was damaged
            // before: a fraction, a drive with nothing after it.
            "~5/6",
            "A:/",
            "+/-0.1mm",
            "tolerance +/-0.1 mm",
            "/x y",
            "/x",
            "/* c */",
            "// comment",
            "a //b",
            "$10/month",
            "50% /yr",
            "5 / 3",
            "a:b",
        ] {
            assert_eq!(scrub(text), text, "{text:?}");
        }
    }

    /// Strings that a person or a program writes and that are not paths, from the review of
    /// the privacy of the report (`b:/x`, a drive path that `B:/x` could be, is not here).
    const NOT_PATHS: &[&str] = &[
        "and/or",
        "3D/Objects/part.model",
        "1/2",
        "km/h",
        "TCP/IP",
        "w/o",
        "2026/11/13",
        "13/11/2026",
        "version 0.1.0 (ab12cd3)",
        "0.1.0 (ab12cd3-dirty)",
        "read 12 of 40 KB",
        "a lone / here",
        "/",
        "50/50",
        "I/O",
        "24/7",
        "A/B test",
        "N/A",
        "+/-0.1",
        "x/y/z axes",
        "STL / OBJ / PLY / 3MF",
        "input/output",
        "1.5 mm/s",
        "faces: 60 / 12 / 3",
        "NVIDIA GeForce RTX 3060/PCIe/SSE2",
        "Debian GNU/Linux 12 (bookworm)",
        "Mesa Intel(R) UHD Graphics 620 (CML GT2)",
        "4.6.0 NVIDIA 535.129.03",
        "llvmpipe (LLVM 15.0.7, 256 bits)",
        "AMD Radeon RX 580 Series (polaris10, LLVM 15.0.7, DRM 3.49, 6.1.0-18-amd64)",
        "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)",
        "https://github.com/EdoGue/openSTL/issues/new",
        "http://localhost:8080/x/y",
        "ftp://a/b/c",
        "mailto:a@b.c",
        "12:30",
        "a:b",
        "e.g. x/y",
        "w/ and w/o",
        "c/o John",
        "Tx/Rx",
        "AC/DC",
        "R/W",
        "$10/month",
        "10 km/h",
        "1/2 inch",
        "m/s^2",
        "kg/m3",
        "W/m",
        "rev. 3/4",
        "3/4\"",
        "(a/b)",
        "[a/b]",
        "\"a/b\"",
        "x=a/b",
        "x,a/b",
        "dir/file.txt",
        "src/main.rs",
        "a.b/c.d",
        "scale 1:1/2",
        "N/mm2",
        "key: value/other",
        "5 / 3",
        "pct%/yr",
        "~ 5",
        "~5/6",
        "5~/6",
        "100~/200",
        "C:",
        "C: alone",
        "A:/",
        "10:30/11:00",
        "Q&A/FAQ",
        "CAD/CAM",
        "R&D/QA",
        "e/E",
        "I/we",
        "he/she",
        "his/her",
        "yes/no",
        "on/off",
        "true/false",
        "0/1",
        "-1/+1",
        "x/",
        "/x",
        "/x y",
        "a //b",
        "// comment",
        "/* c */",
        "a / b / c",
        "STL/3MF",
        "Windows/Linux/macOS",
        "bores: 4/6",
        "1.0/2.0",
        "2.5D/3D",
        "model.stl/step",
        "width/height",
    ];

    #[test]
    fn the_strings_of_the_review_that_are_not_paths_stay() {
        for &text in NOT_PATHS {
            assert_eq!(scrub(text), text, "{text:?}");
            if !text.contains('@') {
                assert!(!looks_private(text), "{text:?}");
            }
        }
        // The one that is left: `b:/x` is a path on the drive B.
        assert_eq!(scrub("b:/x"), "<path>");
    }

    /// What may stand in front of a path in a sentence.
    const CONTEXTS: &[(&str, &str, &str)] = &[
        ("alone", "", ""),
        (
            "after space",
            "cannot open ",
            ": Permission denied (os error 13)",
        ),
        ("after colon and space", "error: ", ""),
        ("double quoted", "opened \"", "\" and left"),
        ("single quoted", "opened '", "' and left"),
        ("backticks", "opened `", "` ok"),
        ("parentheses", "read (", ")"),
        ("brackets", "read [", "]"),
        ("braces", "read {", "}"),
        ("angle", "read <", ">"),
        ("equals", "--out-dir=", ""),
        ("colon, no space", "path:", ""),
        ("comma", "files a.stl,", ",b.stl"),
        ("semicolon", "x;", ""),
        ("link target", "[a](", ")"),
        ("link text", "[", "](http://x)"),
        ("pipe", "a|", ""),
        ("zero-width", "\u{200b}", ""),
        ("right-to-left override", "\u{202e}", ""),
        ("no-break space", "x\u{a0}", ""),
        ("tab", "x\t", ""),
        ("arrow", "-> ", ""),
        ("at sign", "user@", ""),
        ("two on a line", "from /home/other/a.stl to ", ""),
        ("line then more", "", "\nnext line"),
        ("CRLF then more", "", "\r\nnext"),
        ("full stop", "see ", "."),
    ];

    #[test]
    fn a_name_in_any_shape_of_path_does_not_survive_in_any_sentence() {
        // The shapes of the privacy review of the report, each with a name inside.
        let shapes: &[(&str, &str)] = &[
            (
                "Windows drive, backslash",
                r"C:\Users\SECRETNAME\Desktop\a.stl",
            ),
            ("Windows drive, slash", "C:/Users/SECRETNAME/Desktop/a.stl"),
            (
                "Windows drive, spaces",
                r"C:\Users\Jane SECRETNAME\My Models\a b.stl",
            ),
            (
                "Windows drive, accents",
                "C:\\Users\\Zo\u{eb} SECRETNAME-M\u{fc}ller\\Documenti\\a.stl",
            ),
            ("Windows 8.3", r"C:\Users\SECRET~1\PROGRA~1\x.stl"),
            ("Windows lower case", r"c:\users\SECRETNAME\a.stl"),
            ("UNC", r"\\nas\share\SECRETNAME\a.stl"),
            ("UNC, slashes", "//nas/share/SECRETNAME/a.stl"),
            ("verbatim", r"\\?\C:\Users\SECRETNAME\a.stl"),
            ("verbatim UNC", r"\\?\UNC\server\share\SECRETNAME\a.stl"),
            ("pipe", r"\\.\pipe\SECRETNAME"),
            ("device drive", r"\\.\C:\Users\SECRETNAME\a.stl"),
            (
                "global root",
                r"\\.\GLOBALROOT\Device\HarddiskVolume3\Users\SECRETNAME\a.stl",
            ),
            ("NT path", r"\Device\HarddiskVolume3\Users\SECRETNAME\a.stl"),
            ("rooted, no drive", r"\Users\SECRETNAME\a.stl"),
            ("relative, up", r"..\SECRETNAME\y\a.stl"),
            ("relative, here", r".\SECRETNAME\y\a.stl"),
            ("drive-relative", r"C:SECRETNAME\a.stl"),
            ("file URI, Windows", "file:///C:/Users/SECRETNAME/a.stl"),
            ("file URI, UNC", "file://server/share/SECRETNAME/a.stl"),
            ("debug print, drive", r"C:\\Users\\SECRETNAME\\a.stl"),
            ("debug print, UNC", r"\\\\nas\\share\\SECRETNAME\\a.stl"),
            ("variable, then name", r"%USERPROFILE%\SECRETNAME\a.stl"),
            ("mixed slashes", r"C:\Users/SECRETNAME\Desktop/a.stl"),
            ("Linux home", "/home/SECRETNAME/models/a.stl"),
            ("Linux root", "/root/SECRETNAME/a.stl"),
            ("Linux tmp", "/tmp/SECRETNAME/a.stl"),
            ("Linux run", "/run/user/1000/SECRETNAME/a.stl"),
            ("Linux media", "/media/SECRETNAME/disk/a.stl"),
            ("one part, extension", "/SECRETNAME.stl"),
            ("two parts", "/data/SECRETNAME.stl"),
            ("macOS", "/Users/SECRETNAME/a.stl"),
            ("macOS, spaces", "/Users/Jane SECRETNAME/My Models/a.stl"),
            ("macOS volumes", "/Volumes/SECRETNAME/a.stl"),
            ("MSYS", "/c/Users/SECRETNAME/a.stl"),
            ("Cygwin", "/cygdrive/c/Users/SECRETNAME/a.stl"),
            ("WSL", "/mnt/c/Users/SECRETNAME/a.stl"),
            ("home", "~/SECRETNAME/a.stl"),
            ("home of a user", "~SECRETNAME/a.stl"),
            ("working directory", "~+/SECRETNAME/a.stl"),
            ("file URI", "file:///home/SECRETNAME/a.stl"),
            ("file URI, one slash", "file:/home/SECRETNAME/a.stl"),
            ("variable", "$HOME/SECRETNAME/a.stl"),
            ("variable, braces", "${HOME}/SECRETNAME/a.stl"),
            ("here", "./SECRETNAME/a.stl"),
        ];
        let mut left = Vec::new();
        for &(shape, path) in shapes {
            for &(context, before, after) in CONTEXTS {
                // `path://nas/...` is what an address looks like: it stays.
                if shape == "UNC, slashes" && context == "colon, no space" {
                    continue;
                }
                let text = format!("{before}{path}{after}");
                if scrub(&text).contains("SECRET") {
                    left.push(format!("{shape} / {context}: {text:?}"));
                }
            }
        }
        assert!(left.is_empty(), "{} left:\n{}", left.len(), left.join("\n"));
        // Up to a point: no name to tell a plain word from (`relative bare`).
        assert_eq!(scrub("SECRETNAME/models/a.stl"), "SECRETNAME/models/a.stl");
    }

    #[test]
    fn a_path_in_the_middle_of_other_text_leaves_the_rest_of_the_text() {
        assert_eq!(
            scrub("first line\nfailed: /home/jane/a.stl\nlast line"),
            "first line\nfailed: <path>\nlast line"
        );
        assert_eq!(
            scrub("caf\u{e9} /home/j\u{fc}rgen/a.stl"),
            "caf\u{e9} <path>"
        );
        // Several lines, several paths.
        assert_eq!(scrub("C:\\a\\x.stl\n/home/b/y.stl"), "<path>\n<path>");
    }

    /// A reproducible stream of numbers.
    struct Random(u64);

    impl Random {
        fn below(&mut self, limit: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % limit as u64) as usize
        }
    }

    /// Pieces of text that make or break paths.
    const TOKENS: &[&str] = &[
        "/",
        "//",
        "\\",
        "\\\\",
        ":",
        "C:",
        "c:\\",
        "D:/",
        "~",
        "~/",
        "~user/",
        " ",
        "  ",
        "\n",
        "\r\n",
        "\r",
        "\t",
        "\"",
        "'",
        "`",
        "<",
        ">",
        "|",
        "*",
        "?",
        "(",
        ")",
        "[",
        "]",
        "{",
        "}",
        "=",
        ",",
        ";",
        "home",
        "Users",
        "tmp",
        "mnt",
        "a",
        "b.stl",
        "x y",
        "\u{e9}",
        "\u{fc}",
        "\u{65e5}\u{672c}",
        "\u{200b}",
        "\u{202e}",
        "\u{feff}",
        "\0",
        "\u{7}",
        "file://",
        "FILE:///",
        "\\\\?\\",
        "\\\\.\\",
        "..",
        ".",
        "@",
        "\u{1f600}",
        "\u{1f468}\u{200d}\u{1f469}",
        "e\u{301}",
        "\u{2028}",
        "\u{85}",
        "\u{a0}",
        "https://",
        "x.org",
        ".com",
        "%",
        "$",
        "-",
        "_",
        "+",
        "!",
        "#",
        "&",
        "0",
        "12",
        "of",
        "KB",
        "<path>",
        "SECRETNAME",
        "\u{10ffff}",
        "\u{fffd}",
        "${",
        "%USERPROFILE%",
        "$HOME",
        "./",
        "../",
        ".\\",
        "..\\",
    ];

    fn soup(random: &mut Random) -> String {
        let length = random.below(24);
        (0..length)
            .map(|_| TOKENS[random.below(TOKENS.len())])
            .collect()
    }

    #[test]
    fn scrubbing_twice_changes_nothing_and_one_pass_is_enough() {
        for text in [
            r"C:\Users\x\a.stl: no",
            "/home/x/a.stl",
            "~/x",
            "plain text",
            r"\\nas\share",
        ] {
            let once = scrub(text);
            assert_eq!(scrub(&once), once, "{text:?}");
        }
        // The soups that a reviewer found not stable (a path that took the white space that
        // ended the word before it), and a million more like them.
        for text in [
            "/]c:\\\\mnt\u{85}file://of,C:<path>\0!?FILE:///SECRETNAME\\\\\\\\.\\",
            "{ \u{feff}\u{85}home\u{a0}/e\u{301}*:c:\\\\\\\\\\\\.\\\\\u{85}\u{a0}\0<*mntD:/x y ",
            "/\u{7};\\\\\u{7}  *\u{65e5}\u{672c}\u{1f600}b.stl])/  ",
        ] {
            let once = scrub(text);
            assert_eq!(scrub(&once), once, "{text:?}");
            assert_eq!(pass(&once), None, "{text:?}");
        }
        let mut random = Random(0x9E37_79B9_7F4A_7C15);
        let count = std::env::var("OPENSTL_SCRUB_SOUPS")
            .ok()
            .and_then(|count| count.parse().ok())
            .unwrap_or(20_000);
        for _ in 0..count {
            let text = soup(&mut random);
            let first = pass(&text);
            if let Some(once) = first {
                // The first pass already leaves nothing to find, and the text has no path
                // left that the second would take.
                assert_eq!(pass(&once), None, "{text:?} -> {once:?}");
                assert_eq!(scrub(&once), once, "{text:?}");
            }
            // A text with none of the characters of a path is not touched.
            if !text.contains(['/', '\\', '~', '$', '%', '.', ':']) {
                assert_eq!(scrub(&text), text, "{text:?}");
            }
        }
    }

    #[test]
    fn a_long_text_takes_a_time_that_follows_its_length() {
        let started = std::time::Instant::now();
        for text in [
            "\\".repeat(200_000),
            "/".repeat(200_000),
            "/a ".repeat(60_000),
            "~a ".repeat(60_000),
            "C:".repeat(100_000),
            "${a".repeat(60_000),
            "%a".repeat(100_000),
            "..".repeat(100_000),
            "x C:\\".repeat(40_000),
            format!("/home/{}", "a b/".repeat(50_000)),
            "plain text with spaces. ".repeat(40_000),
        ] {
            let _ = scrub(&text);
            let _ = looks_private(&text);
        }
        // A quadratic cost would be minutes; this is a few tenths of a second even in debug.
        assert!(
            started.elapsed() < std::time::Duration::from_secs(20),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_text_that_holds_a_path_or_an_address_asks_to_be_looked_at_again() {
        for text in [
            r"it fails with C:\Users\jane\a.stl",
            "the file /home/jane/a.stl fails",
            "write to jane@example.com please",
            "(jane.doe@mail.example.org)",
            "contact: jane@example.com.",
            // A path after a quote, and the folder of a person.
            "it says \"/home/jane/a.stl\" there",
            "'/Users/Jane Doe/a.stl'",
            r"C:\Users\x",
            "in \"/tmp/x/y\"",
            "~/Documents/a.stl",
        ] {
            assert!(looks_private(text), "{text:?}");
        }
        for text in [
            "the bore stays as triangles",
            "I use openSTL 0.1.0 on Windows 11",
            "@mention and a@b are not addresses",
            "a/b and 1/2 are not paths",
            "https://github.com/EdoGue/openSTL",
            "",
        ] {
            assert!(!looks_private(text), "{text:?}");
        }
    }

    #[test]
    fn what_a_reader_quotes_from_a_file_is_left_out() {
        let cases = [
            (
                "invalid STL file: line 6: invalid number `SECRETNAME_in_file`",
                "invalid STL file: line 6: invalid number `...`",
            ),
            (
                "the package has no part `3D/SECRETNAME.model`",
                "the package has no part `...`",
            ),
            (
                "the required extension `http://secret.example.org/jane`",
                "the required extension `...`",
            ),
            (
                "line 4: `SECRETTYPE` is not a PLY number type",
                "line 4: `...` is not a PLY number type",
            ),
            // The words that the reader wrote itself stay.
            (
                "the file has no `vertex` element",
                "the file has no `vertex` element",
            ),
            (
                "a vertex lacks `x`, `y` or `z`",
                "a vertex lacks `x`, `y` or `z`",
            ),
            (
                "the root element is `SECRETNAME`, not `model`",
                "the root element is `...`, not `model`",
            ),
            // A word with a backtick inside, a name with spaces, and a quotation not closed.
            (
                "invalid number `SECRET`NAME` here",
                "invalid number `...` here",
            ),
            (
                "the transform `1 0 0 SECRET NAME` has fewer than 12 numbers",
                "the transform `...` has fewer than 12 numbers",
            ),
            ("cut short `SECRETNAME", "cut short `..."),
            // Apostrophes: the namespace errors of the XML reader, and plain English.
            (
                "unknown namespace prefix 'SECRETNAME'",
                "unknown namespace prefix '...'",
            ),
            (
                "the file doesn't hold what it's said to",
                "the file doesn't hold what it's said to",
            ),
            // The name of an element of a PLY file, in the words of the reader.
            (
                "the file ends too soon, in SECRETELEMENT 4 (line 9)",
                "the file ends too soon, in an element 4 (line 9)",
            ),
            (
                "`SECRETNAME` is not a number, in SECRETELEMENT 4 (byte 9)",
                "`...` is not a number, in an element 4 (byte 9)",
            ),
            (
                "the file ends too soon, in vertex 4 (line 9)",
                "the file ends too soon, in vertex 4 (line 9)",
            ),
            (
                "the file ends too soon, in face 12 (byte 90)",
                "the file ends too soon, in face 12 (byte 90)",
            ),
            (
                "no quotes at all: 12 triangles",
                "no quotes at all: 12 triangles",
            ),
            ("", ""),
        ];
        for (before, after) in cases {
            assert_eq!(redact_quoted(before), after, "{before:?}");
        }
    }
}
