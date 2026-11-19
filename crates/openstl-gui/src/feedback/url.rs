// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The address that opens the new-issue page with the text in it.
//!
//! `base?title=<t>&body=<b>`, both percent-encoded as RFC 3986 says: letters, digits and
//! `-._~` stay, every other byte of the UTF-8 text becomes `%XX` (a space is `%20`, a plus
//! `%2B`, a newline `%0A`; **never `+` for a space**, so that a literal plus survives). The
//! address has a budget (see `destination::URL_BUDGET`); a report that does not fit is cut,
//! and the cut can only fall between characters, because the cost of each character in the
//! address is counted before it is taken. The cut goes, in this order, to the end of a
//! section (the technical details go first), then to the end of a line of the text, then
//! between two characters; a note says that the text was cut.

/// What ends a text that was cut, in the language of the issue.
pub const CUT_NOTE: &str = "\n\n*(openSTL cut this text here: an address cannot hold more. \
                            The whole report was copied to the clipboard.)*";

/// `text` percent-encoded.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for &byte in text.as_bytes() {
        if is_unreserved(byte) {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[usize::from(byte >> 4)] as char);
            out.push(HEX[usize::from(byte & 15)] as char);
        }
    }
    out
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~".contains(&byte)
}

/// How many bytes `c` takes in an encoded text.
pub fn encoded_len(c: char) -> usize {
    if c.is_ascii() && is_unreserved(c as u8) {
        1
    } else {
        3 * c.len_utf8()
    }
}

/// How many bytes `text` takes once encoded.
pub fn encoded_len_of(text: &str) -> usize {
    text.chars().map(encoded_len).sum()
}

/// An address with the text of a report in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// The whole address.
    pub url: String,
    /// How many bytes of the report are in it: all of them unless it was cut.
    pub included: usize,
    /// Whether the report was cut (and [`CUT_NOTE`] added).
    pub cut: bool,
}

/// The address of the page `base` with `title` and `body`, no longer than `budget` bytes if
/// that can be done. `sections` are the byte offsets in `body` where a section starts, in
/// order: a body that does not fit is cut at the last of them that fits, else in the first
/// section, at the end of a line when there is one near, else between two characters.
pub fn address(base: &str, title: &str, body: &str, sections: &[usize], budget: usize) -> Address {
    let head = format!("{base}?title={}&body=", encode(title));
    let room = budget.saturating_sub(head.len());
    if encoded_len_of(body) <= room {
        return Address {
            url: format!("{head}{}", encode(body)),
            included: body.len(),
            cut: false,
        };
    }

    let room = room.saturating_sub(encoded_len_of(CUT_NOTE));
    let whole_sections = sections
        .iter()
        .rev()
        .copied()
        .filter(|&at| body.is_char_boundary(at))
        .find(|&at| encoded_len_of(&body[..at]) <= room);
    let end = whole_sections.unwrap_or_else(|| longest_prefix(body, room));
    let kept = body[..end].trim_end();
    Address {
        url: format!("{head}{}", encode(&format!("{kept}{CUT_NOTE}"))),
        included: kept.len(),
        cut: true,
    }
}

/// The end of the longest prefix of `text` that takes at most `room` bytes encoded, at the
/// end of a line when there is one among the last quarter of it, else between characters.
fn longest_prefix(text: &str, room: usize) -> usize {
    let mut used = 0;
    let mut end = 0;
    for (at, c) in text.char_indices() {
        used += encoded_len(c);
        if used > room {
            break;
        }
        end = at + c.len_utf8();
    }
    match text[..end].rfind('\n') {
        Some(newline) if newline >= end - end / 4 => newline,
        _ => end,
    }
}

#[cfg(test)]
mod tests {
    use super::super::destination::URL_BUDGET;
    use super::*;

    /// A decoder written for the tests and strict about what the encoder may write: only
    /// unreserved characters and `%XX` with capital hex digits; no `+`, no space.
    fn decode(text: &str) -> String {
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'%' => {
                    let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap();
                    assert!(
                        hex.bytes()
                            .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)),
                        "{hex}"
                    );
                    out.push(u8::from_str_radix(hex, 16).unwrap());
                    i += 3;
                }
                byte => {
                    assert!(
                        is_unreserved(byte),
                        "{:?} must have been encoded",
                        byte as char
                    );
                    out.push(byte);
                    i += 1;
                }
            }
        }
        String::from_utf8(out).unwrap()
    }

    /// The `title` and `body` of an address made by [`address`].
    fn parts(url: &str, base: &str) -> (String, String) {
        let query = url
            .strip_prefix(base)
            .unwrap()
            .strip_prefix("?title=")
            .unwrap();
        let (title, body) = query.split_once("&body=").unwrap();
        (decode(title), decode(body))
    }

    const BASE: &str = "https://github.com/EdoGue/openSTL/issues/new";

    #[test]
    fn every_class_of_character_is_encoded_as_the_standard_says() {
        assert_eq!(encode("AZaz09-._~"), "AZaz09-._~");
        assert_eq!(encode(" "), "%20");
        assert_eq!(encode("+"), "%2B");
        assert_eq!(encode("&"), "%26");
        assert_eq!(encode("#"), "%23");
        assert_eq!(encode("%"), "%25");
        assert_eq!(encode("="), "%3D");
        assert_eq!(encode("\n"), "%0A");
        assert_eq!(encode("\r\n"), "%0D%0A");
        assert_eq!(encode("/?:@"), "%2F%3F%3A%40");
        assert_eq!(encode("\"'<>`"), "%22%27%3C%3E%60");
        // UTF-8: two bytes, three bytes, four bytes.
        assert_eq!(encode("\u{e9}"), "%C3%A9");
        assert_eq!(encode("\u{5de6}"), "%E5%B7%A6");
        assert_eq!(encode("\u{1F4A5}"), "%F0%9F%92%A5");
        assert_eq!(encode(""), "");
    }

    #[test]
    fn the_cost_of_a_character_is_what_it_takes_encoded() {
        for c in [
            'a',
            '-',
            ' ',
            '\n',
            ':',
            '\u{e9}',
            '\u{5de6}',
            '\u{1F4A5}',
            '%',
            '+',
            '~',
        ] {
            assert_eq!(encoded_len(c), encode(&c.to_string()).len(), "{c:?}");
        }
        let text = "line one\nline two: caf\u{e9} \u{65e5}\u{672c} \u{1F4A5}";
        assert_eq!(encoded_len_of(text), encode(text).len());
    }

    #[test]
    fn what_is_encoded_decodes_to_the_same_text() {
        let samples = [
            "plain",
            "with spaces and\nnewlines\r\nand\ttabs",
            "a&b=c#d+e%f?g/h:i@j",
            "caf\u{e9} \u{e0}\u{e8}\u{ec}\u{f2}\u{f9}",
            "\u{5de6}\u{5074}\u{306e}\u{7a74} \u{65e5}\u{672c}\u{8a9e}",
            "\u{1F4A5} crash \u{1F4C4}",
            "`code` <b>html</b> \"quoted\" 'single' \\ back",
            "100% sure + 1",
            "",
        ];
        for text in samples {
            assert_eq!(decode(&encode(text)), text, "{text:?}");
        }
    }

    #[test]
    fn a_report_that_fits_is_not_cut() {
        let body = "### What happened\n\nA bore stays as triangles.\n";
        let a = address(BASE, "[Problem] A bore", body, &[], 6_000);
        assert!(!a.cut);
        assert_eq!(a.included, body.len());
        assert!(
            a.url
                .starts_with("https://github.com/EdoGue/openSTL/issues/new?title=")
        );
        assert!(!a.url.contains(' ') && !a.url.contains('+') && !a.url.contains('\n'));
        assert_eq!(
            parts(&a.url, BASE),
            ("[Problem] A bore".to_string(), body.to_string())
        );
    }

    #[test]
    fn a_body_that_exactly_fills_the_budget_is_not_cut_and_one_more_byte_is() {
        let title = "[Problem] x";
        let head = BASE.len() + "?title=&body=".len() + encode(title).len();
        for budget in [1_000, 4_500] {
            let room = budget - head;
            let fits = "a".repeat(room);
            let a = address(BASE, title, &fits, &[], budget);
            assert!(!a.cut, "{budget}");
            assert_eq!(a.url.len(), budget);
            assert_eq!(a.included, room);
            // One byte more, and it is cut: the note takes its place and the address is
            // still within the budget (and uses it: no byte is wasted by more than a line).
            let over = "a".repeat(room + 1);
            let a = address(BASE, title, &over, &[], budget);
            assert!(a.cut, "{budget}");
            assert_eq!(a.url.len(), budget, "{budget}");
        }
        // Characters of several bytes: the cost of each is what it takes encoded.
        let one = "\u{5de6}"; // 9 bytes in an address
        let room = 9 * 40;
        let a = address(BASE, title, &one.repeat(40), &[], head + room);
        assert!(!a.cut);
        assert_eq!(a.url.len(), head + room);
        let a = address(BASE, title, &one.repeat(41), &[], head + room);
        assert!(a.cut);
        assert!(a.url.len() <= head + room);
    }

    #[test]
    fn a_report_that_is_too_long_drops_the_last_sections_first() {
        let first = "### What happened\n\nThe bore on the left stays as triangles.\n";
        let details = "\n### Details\n\n- Input file type: STL\n";
        let technical = format!(
            "\n### Technical details\n\n{}",
            "- a line of numbers\n".repeat(60)
        );
        let body = format!("{first}{details}{technical}");
        let sections = [first.len(), first.len() + details.len()];

        // Room for the first two parts and the note, not for the technical details.
        let title = "[Problem] x";
        let head = BASE.len() + "?title=&body=".len() + encode(title).len();
        let wanted = encoded_len_of(&format!("{first}{details}")) + encoded_len_of(CUT_NOTE);
        let a = address(BASE, title, &body, &sections, head + wanted + 20);
        assert!(a.cut);
        let (_, text) = parts(&a.url, BASE);
        assert_eq!(
            text,
            format!("{}{CUT_NOTE}", format!("{first}{details}").trim_end())
        );
        assert!(a.url.len() <= head + wanted + 20);

        // Room for the text only: the details go as well.
        let tight = head + encoded_len_of(first.trim_end()) + encoded_len_of(CUT_NOTE) + 5;
        let a = address(BASE, title, &body, &sections, tight);
        let (_, text) = parts(&a.url, BASE);
        assert_eq!(text, format!("{}{CUT_NOTE}", first.trim_end()));
        assert!(a.url.len() <= tight);
    }

    #[test]
    fn a_text_longer_than_the_budget_is_cut_inside_the_text_at_a_line_or_a_character() {
        let line = "the bore stays as triangles\n";
        let body = line.repeat(400);
        let a = address(BASE, "t", &body, &[], 1_500);
        assert!(a.cut);
        assert!(a.url.len() <= 1_500, "{}", a.url.len());
        let (_, text) = parts(&a.url, BASE);
        assert!(text.ends_with(CUT_NOTE));
        let kept = text.strip_suffix(CUT_NOTE).unwrap();
        // The cut fell at the end of a line.
        assert!(kept.ends_with("triangles"), "{kept:?}");
        assert!(body.starts_with(kept));
        assert_eq!(a.included, kept.len());
        // And the room is used: two more lines would not have fitted.
        assert!(a.url.len() + 2 * encoded_len_of(line) > 1_500);
    }

    #[test]
    fn the_cut_never_splits_a_character_whatever_its_size() {
        let samples = [
            "\u{5de6}".repeat(2_000),
            "\u{1F4A5}".repeat(1_000),
            "caf\u{e9} ".repeat(1_200),
            "a\u{5de6}\u{1F4A5}\u{e9} ".repeat(500),
        ];
        for body in &samples {
            for budget in [777, 1_001, 2_048, 3_333] {
                let a = address(BASE, "\u{5de6}\u{1F4A5}", body, &[], budget);
                assert!(a.cut, "{budget}");
                assert!(a.url.len() <= budget, "{budget}: {}", a.url.len());
                // Decoding gives valid UTF-8 (the decoder unwraps it) and a prefix of the text.
                let (_, text) = parts(&a.url, BASE);
                let kept = text.strip_suffix(CUT_NOTE).expect("the note ends the text");
                assert!(body.starts_with(kept), "{budget}");
                assert_eq!(a.included, kept.len());
            }
        }
    }

    #[test]
    fn a_section_offset_inside_a_character_is_ignored() {
        let body = "\u{5de6}".repeat(500);
        let a = address(BASE, "t", &body, &[1, 2, 4, 5], 700);
        assert!(a.cut);
        let (_, text) = parts(&a.url, BASE);
        assert!(body.starts_with(text.strip_suffix(CUT_NOTE).unwrap()));
    }

    /// Writes addresses for a decoder that is not this file's (Python's `urllib.parse`): a
    /// line is `title-hex body-hex address`, the hex being the UTF-8 of what the address must
    /// decode to. `OPENSTL_URL_OUT=/some/file cargo test -p openstl-gui url -- --ignored`.
    #[test]
    #[ignore = "writes a file; run with OPENSTL_URL_OUT set"]
    fn writes_addresses_for_another_decoder() {
        let Some(path) = std::env::var_os("OPENSTL_URL_OUT") else {
            return;
        };
        let hex = |text: &str| -> String { text.bytes().map(|b| format!("{b:02x}")).collect() };
        let long_english =
            "The bore on the left stays as triangles & I tried 100% of it + more.\n".repeat(150);
        let samples = [
            "plain".to_string(),
            "with spaces and\nnewlines\r\nand\ttabs".to_string(),
            "a&b=c#d+e%f?g/h:i@j;k,l".to_string(),
            "caf\u{e9} \u{e0}\u{e8}\u{ec}\u{f2}\u{f9} \u{df}".to_string(),
            "\u{5de6}\u{5074}\u{306e}\u{7a74} \u{65e5}\u{672c}\u{8a9e}".to_string(),
            "\u{1F4A5} crash \u{1F4C4}".to_string(),
            "`code` <b>html</b> \"quoted\" 'single' \\ back".to_string(),
            "100% sure + 1".to_string(),
            "\u{5de6}".repeat(5_000),
            "\u{1F4A5}\u{e9}a ".repeat(2_000),
            long_english,
        ];
        let title = "[Problem] caf\u{e9} \u{5de6} \u{1F4A5} & 100% + #1";
        let mut lines = String::new();
        for body in &samples {
            let a = address(BASE, title, body, &[], URL_BUDGET);
            let expected = if a.cut {
                format!("{}{CUT_NOTE}", &body[..a.included])
            } else {
                body.clone()
            };
            lines.push_str(&format!("{} {} {}\n", hex(title), hex(&expected), a.url));
        }
        std::fs::write(path, lines).unwrap();
    }

    #[test]
    fn the_address_stays_under_the_budget_for_any_title_up_to_its_limit() {
        // A title of 100 emoji is 1,200 bytes of address.
        let title = "\u{1F4A5}".repeat(100);
        let body = "x ".repeat(5_000);
        let a = address(BASE, &title, &body, &[], 6_000);
        assert!(a.cut);
        assert!(a.url.len() <= 6_000, "{}", a.url.len());
        assert_eq!(parts(&a.url, BASE).0, title);
    }
}
