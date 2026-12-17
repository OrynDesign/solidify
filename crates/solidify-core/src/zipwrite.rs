// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! A small ZIP writer: the counterpart of the reader that 3MF uses, for the few
//! files that the window offers to attach to a report.
//!
//! What it writes is the plain ZIP that every tool reads:
//!
//! - a local header, the data, and at the end the central directory and the
//!   end record; the sizes and the CRC-32 are known before the header is written
//!   (the data is in memory), so there are no data descriptors;
//! - each entry is **deflated** (`miniz_oxide`, level 6) when that makes it smaller
//!   and **stored** otherwise (a 3MF is a ZIP already; an empty file stays empty);
//! - a name that is not ASCII sets the UTF-8 flag (bit 11) of its headers;
//! - the time of every entry is the one given, in UTC, in the two-second steps
//!   that ZIP has (the standard library knows no local time);
//! - no ZIP64: at most 65,534 entries (a count of 65,535 is the sign of ZIP64 in the
//!   end record), and an entry, or the whole archive, below 4 GiB (the caller keeps
//!   what it attaches far below that);
//! - no encryption, no comment, no extra fields;
//! - a name is refused when it is not safe (see [`ZipEntry::name`]) or when another entry
//!   has it already (compared without the case of the letters of ASCII: a folder of Windows
//!   or macOS would keep one of two names that differ only by it); the error says at most the
//!   first characters of a name, so that an absurd name cannot fill a message.
//!
//! [`write_zip`] builds the bytes; [`write_zip_file`] puts them in a file the way
//! the STEP writer does: under a temporary name first, renamed when complete, and
//! never over a file that exists unless it is asked to.

use std::collections::HashSet;
use std::io::{self, Write as _};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use miniz_oxide::deflate::compress_to_vec;

use crate::convert::write_atomically;
use crate::step::format::civil_from_days;
use crate::threemf::zip::crc32;
use crate::{Error, Result};

const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const END_SIGNATURE: u32 = 0x0605_4b50;
/// General purpose flag, bit 11: the names are UTF-8.
const UTF8_NAMES: u16 = 1 << 11;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
/// Version needed to extract: 1.0 for a stored entry, 2.0 for a deflated one.
const VERSION_STORED: u16 = 10;
const VERSION_DEFLATED: u16 = 20;
/// "Made by" 2.0 on MS-DOS (host 0): no Unix permissions are claimed.
const VERSION_MADE_BY: u16 = 20;
/// The deflate level: the usual compromise between speed and size.
const LEVEL: u8 = 6;
/// The most entries an archive without ZIP64 can list (`0xFFFF` in the end record
/// says that the real count is in a ZIP64 record).
const MAX_ENTRIES: usize = 0xFFFE;

/// One file to put in an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntry {
    /// The name inside the archive: `/` separates folders, and there is no leading
    /// `/`, no `\`, no `.` or `..` part and no drive letter.
    pub name: String,
    /// The contents.
    pub data: Vec<u8>,
}

impl ZipEntry {
    /// An entry called `name` with `data` for contents.
    pub fn new(name: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Self {
            name: name.into(),
            data: data.into(),
        }
    }
}

/// A time of the day as ZIP stores it: UTC, in steps of two seconds, from 1980
/// to 2107.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZipTime {
    time: u16,
    date: u16,
}

impl ZipTime {
    /// 1980-01-01 00:00:00, the earliest time ZIP can say (and what a Unix time
    /// before that becomes).
    pub const EARLIEST: ZipTime = ZipTime {
        time: 0,
        date: (1 << 5) | 1,
    };

    /// The time of a Unix time in seconds, in UTC: odd seconds are rounded down,
    /// a time before 1980 becomes 1980-01-01 and one after 2107 becomes the last
    /// moment ZIP can say.
    pub fn from_unix(seconds: u64) -> ZipTime {
        let (year, month, day) = civil_from_days((seconds / 86_400) as i64);
        let mut rest = seconds % 86_400;
        let (year, month, day) = match year {
            ..=1979 => return ZipTime::EARLIEST,
            2108.. => {
                rest = 86_399;
                (2107, 12, 31)
            }
            _ => (year, month, day),
        };
        let time = ((rest / 3600) << 11) | ((rest % 3600 / 60) << 5) | (rest % 60 / 2);
        let date = (((year - 1980) as u64) << 9) | (u64::from(month) << 5) | u64::from(day);
        ZipTime {
            time: time as u16,
            date: date as u16,
        }
    }

    /// The time now (UTC).
    pub fn now() -> ZipTime {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        ZipTime::from_unix(seconds)
    }
}

/// An error for a request the format cannot hold.
fn invalid(what: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, what.into())
}

/// Whether `name` is a safe name for an entry (see [`ZipEntry::name`]).
fn check_name(name: &str) -> io::Result<()> {
    let bad = name.is_empty()
        || name.len() > 0xFFFF
        || name.contains(['\\', '\0'])
        || name.as_bytes().get(1) == Some(&b':')
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if bad {
        return Err(invalid(format!(
            "`{}` is not a name for a ZIP entry",
            shown(name)
        )));
    }
    Ok(())
}

/// How many characters of a name an error may say.
const SHOWN_CHARS: usize = 32;

/// The start of `name` for an error message: at most [`SHOWN_CHARS`] characters, a control
/// character as `?`, and `...` where the rest was left out.
fn shown(name: &str) -> String {
    let mut text: String = name
        .chars()
        .take(SHOWN_CHARS)
        .map(|c| if c.is_control() { '?' } else { c })
        .collect();
    if name.chars().nth(SHOWN_CHARS).is_some() {
        text.push_str("...");
    }
    text
}

fn too_large() -> io::Error {
    invalid("a ZIP archive without ZIP64 holds less than 4 GiB")
}

/// A size or an offset as ZIP stores it (`0xFFFF_FFFF` is the sign of ZIP64).
fn to_u32(number: usize) -> io::Result<u32> {
    u32::try_from(number)
        .ok()
        .filter(|&number| number != u32::MAX)
        .ok_or_else(too_large)
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend(value.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend(value.to_le_bytes());
}

/// The bytes of a ZIP archive that holds `entries`, all with the time `time`.
///
/// Fails (with [`io::ErrorKind::InvalidInput`]) for a name that is not safe or that two
/// entries share, more than 65,534 entries, or anything that would pass 4 GiB.
pub fn write_zip(entries: &[ZipEntry], time: ZipTime) -> io::Result<Vec<u8>> {
    if entries.len() > MAX_ENTRIES {
        return Err(invalid(format!(
            "{} files do not fit in a ZIP archive without ZIP64",
            entries.len()
        )));
    }
    let mut out: Vec<u8> = Vec::new();
    let mut directory: Vec<u8> = Vec::new();
    let mut seen = HashSet::new();
    for entry in entries {
        check_name(&entry.name)?;
        if !seen.insert(entry.name.to_ascii_lowercase()) {
            return Err(invalid(format!(
                "two files are called `{}` in the same ZIP archive",
                shown(&entry.name)
            )));
        }
        let size = to_u32(entry.data.len())?;
        let crc = crc32(&entry.data);
        let packed = (!entry.data.is_empty())
            .then(|| compress_to_vec(&entry.data, LEVEL))
            .filter(|packed| packed.len() < entry.data.len());
        let (method, payload) = match &packed {
            Some(packed) => (DEFLATED, packed.as_slice()),
            None => (STORED, entry.data.as_slice()),
        };
        let compressed = to_u32(payload.len())?;
        let offset = to_u32(out.len())?;
        let flags = if entry.name.is_ascii() { 0 } else { UTF8_NAMES };
        let needed = if method == DEFLATED {
            VERSION_DEFLATED
        } else {
            VERSION_STORED
        };
        let name = entry.name.as_bytes();
        let name_length = name.len() as u16; // checked by `check_name`

        put_u32(&mut out, LOCAL_SIGNATURE);
        put_u16(&mut out, needed);
        put_u16(&mut out, flags);
        put_u16(&mut out, method);
        put_u16(&mut out, time.time);
        put_u16(&mut out, time.date);
        put_u32(&mut out, crc);
        put_u32(&mut out, compressed);
        put_u32(&mut out, size);
        put_u16(&mut out, name_length);
        put_u16(&mut out, 0); // no extra field
        out.extend(name);
        out.extend(payload);

        put_u32(&mut directory, CENTRAL_SIGNATURE);
        put_u16(&mut directory, VERSION_MADE_BY);
        put_u16(&mut directory, needed);
        put_u16(&mut directory, flags);
        put_u16(&mut directory, method);
        put_u16(&mut directory, time.time);
        put_u16(&mut directory, time.date);
        put_u32(&mut directory, crc);
        put_u32(&mut directory, compressed);
        put_u32(&mut directory, size);
        put_u16(&mut directory, name_length);
        put_u16(&mut directory, 0); // extra field
        put_u16(&mut directory, 0); // comment
        put_u16(&mut directory, 0); // disk number
        put_u16(&mut directory, 0); // internal attributes
        put_u32(&mut directory, 0); // external attributes
        put_u32(&mut directory, offset);
        directory.extend(name);
    }
    let directory_offset = to_u32(out.len())?;
    let directory_size = to_u32(directory.len())?;
    out.extend(directory);
    to_u32(out.len())?;

    let count = entries.len() as u16; // checked above
    put_u32(&mut out, END_SIGNATURE);
    put_u16(&mut out, 0); // this disk
    put_u16(&mut out, 0); // the disk of the directory
    put_u16(&mut out, count);
    put_u16(&mut out, count);
    put_u32(&mut out, directory_size);
    put_u32(&mut out, directory_offset);
    put_u16(&mut out, 0); // no comment
    Ok(out)
}

/// Writes the archive of `entries` to `path` and returns its size in bytes.
///
/// The file is written under a temporary name next to it and renamed when it is
/// complete, so a failure never leaves half an archive behind. A file that exists
/// is replaced only when `overwrite` is set (the save dialog has asked already).
pub fn write_zip_file(
    path: &Path,
    entries: &[ZipEntry],
    time: ZipTime,
    overwrite: bool,
) -> Result<u64> {
    if !overwrite && path.exists() {
        return Err(Error::OutputExists(path.to_path_buf()));
    }
    let bytes = write_zip(entries, time).map_err(|error| Error::io(path, error))?;
    write_atomically(path, |writer| writer.write_all(&bytes))?;
    Ok(bytes.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::threemf::zip::Archive;
    use std::path::PathBuf;

    /// 2026-11-11 09:08:07 UTC.
    const WHEN: u64 = 1_794_388_087;

    fn time() -> ZipTime {
        ZipTime::from_unix(WHEN)
    }

    /// Reads `name` back with the reader that 3MF uses (which also checks the CRC-32).
    fn read(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
        let archive = Archive::open(bytes).expect("the reader opens what the writer wrote");
        let entry = archive.find(name)?;
        Some(
            archive
                .read_to_vec(entry, 1 << 30)
                .expect("the entry reads back"),
        )
    }

    /// A reproducible stream that deflate cannot shrink.
    fn noise(length: usize) -> Vec<u8> {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        (0..length)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 32) as u8
            })
            .collect()
    }

    /// A folder of its own that is removed when the test ends, also when it fails.
    struct TempDir(PathBuf);

    impl std::ops::Deref for TempDir {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl AsRef<Path> for TempDir {
        fn as_ref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn unique_dir(tag: &str) -> TempDir {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "solidify_zipwrite_{tag}_{}_{n}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    #[test]
    fn a_small_archive_is_exactly_the_bytes_of_the_format() {
        // One stored entry ("hello" does not shrink), written by hand from the
        // specification: local header, directory, end record. The same bytes are
        // read by Python's `zipfile` and `unzip -t` (checked by hand when this was
        // written).
        let bytes = write_zip(&[ZipEntry::new("a.txt", "hello")], time()).unwrap();
        #[rustfmt::skip]
        let expected: Vec<u8> = vec![
            // local header
            0x50, 0x4b, 0x03, 0x04, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x03, 0x49, 0x6b, 0x5d, // 09:08:06 and 2026-11-11
            0x86, 0xa6, 0x10, 0x36, // CRC-32 of "hello"
            0x05, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00,
            b'a', b'.', b't', b'x', b't',
            b'h', b'e', b'l', b'l', b'o',
            // central directory
            0x50, 0x4b, 0x01, 0x02, 0x14, 0x00, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x03, 0x49, 0x6b, 0x5d,
            0x86, 0xa6, 0x10, 0x36,
            0x05, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x05, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00,
            b'a', b'.', b't', b'x', b't',
            // end of the central directory
            0x50, 0x4b, 0x05, 0x06, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00,
            0x33, 0x00, 0x00, 0x00, 0x28, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        assert_eq!(bytes, expected);
    }

    #[test]
    fn what_is_written_reads_back_with_the_reader_of_3mf() {
        let report = "### What happened\n\nA bore stays as triangles.\n".repeat(40);
        let step = "#1=CARTESIAN_POINT('',(0.,0.,0.));\n".repeat(500);
        let model = noise(50_000);
        let entries = [
            ZipEntry::new("report.md", report.clone()),
            ZipEntry::new("model.stl", model.clone()),
            ZipEntry::new("result.step", step.clone()),
            ZipEntry::new("empty.txt", Vec::<u8>::new()),
        ];
        let bytes = write_zip(&entries, time()).unwrap();
        assert_eq!(read(&bytes, "report.md").unwrap(), report.as_bytes());
        assert_eq!(read(&bytes, "model.stl").unwrap(), model);
        assert_eq!(read(&bytes, "result.step").unwrap(), step.as_bytes());
        assert_eq!(read(&bytes, "empty.txt").unwrap(), b"");
        assert_eq!(read(&bytes, "missing.txt"), None);
        // The end record says how many entries there are.
        let end = bytes.len() - 22;
        assert_eq!(u16::from_le_bytes([bytes[end + 10], bytes[end + 11]]), 4);
    }

    #[test]
    fn an_entry_is_deflated_only_when_that_makes_it_smaller() {
        let text = "a line of a report\n".repeat(200);
        let bytes = write_zip(
            &[
                ZipEntry::new("text.md", text.clone()),
                ZipEntry::new("noise.bin", noise(4_000)),
                ZipEntry::new("empty", Vec::<u8>::new()),
            ],
            time(),
        )
        .unwrap();
        // The method is at byte 8 of each local header; walk the entries by their sizes.
        let mut at = 0;
        let mut methods = Vec::new();
        let mut sizes = Vec::new();
        for _ in 0..3 {
            assert_eq!(&bytes[at..at + 4], &LOCAL_SIGNATURE.to_le_bytes());
            methods.push(u16::from_le_bytes([bytes[at + 8], bytes[at + 9]]));
            let packed = u32::from_le_bytes(bytes[at + 18..at + 22].try_into().unwrap()) as usize;
            let name = u16::from_le_bytes([bytes[at + 26], bytes[at + 27]]) as usize;
            sizes.push(packed);
            at += 30 + name + packed;
        }
        assert_eq!(methods, [DEFLATED, STORED, STORED]);
        // The deflated one really is smaller than the text, the others are as they were.
        assert!(sizes[0] < text.len() / 10, "{sizes:?}");
        assert_eq!(sizes[1..], [4_000, 0]);
    }

    #[test]
    fn names_with_accents_and_cjk_carry_the_utf8_flag_and_read_back() {
        let name = "r\u{e9}sum\u{e9}-\u{65e5}\u{672c}.txt";
        let bytes = write_zip(
            &[ZipEntry::new(name, "x"), ZipEntry::new("plain.txt", "y")],
            time(),
        )
        .unwrap();
        // The flags are at byte 6 of the first local header; the second entry is ASCII.
        assert_eq!(u16::from_le_bytes([bytes[6], bytes[7]]), UTF8_NAMES);
        let second = 30 + name.len() + 1;
        assert_eq!(
            u16::from_le_bytes([bytes[second + 6], bytes[second + 7]]),
            0
        );
        assert_eq!(read(&bytes, name).unwrap(), b"x");
        assert_eq!(read(&bytes, "plain.txt").unwrap(), b"y");
        // The central directory says the same: that is where Explorer, Finder and `unzip`
        // look for the names. Read from the bytes, by the end record.
        assert_eq!(
            central_headers(&bytes)
                .iter()
                .map(|header| (header.name.as_str(), header.flags))
                .collect::<Vec<_>>(),
            [(name, UTF8_NAMES), ("plain.txt", 0)]
        );
    }

    /// A header of the central directory, as the bytes say it.
    struct Central {
        name: String,
        flags: u16,
        method: u16,
        time: u16,
        date: u16,
        needed: u16,
    }

    /// The headers of the central directory of `bytes`, found through the end record.
    fn central_headers(bytes: &[u8]) -> Vec<Central> {
        let word = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let end = bytes.len() - 22;
        assert_eq!(&bytes[end..end + 4], &END_SIGNATURE.to_le_bytes());
        let count = word(end + 10) as usize;
        let mut at = u32::from_le_bytes(bytes[end + 16..end + 20].try_into().unwrap()) as usize;
        let mut found = Vec::new();
        for _ in 0..count {
            assert_eq!(&bytes[at..at + 4], &CENTRAL_SIGNATURE.to_le_bytes());
            let (name, extra, comment) = (word(at + 28) as usize, word(at + 30), word(at + 32));
            found.push(Central {
                name: String::from_utf8(bytes[at + 46..at + 46 + name].to_vec()).unwrap(),
                flags: word(at + 8),
                method: word(at + 10),
                time: word(at + 12),
                date: word(at + 14),
                needed: word(at + 6),
            });
            at += 46 + name + extra as usize + comment as usize;
        }
        assert_eq!(at, end, "the headers end where the end record starts");
        found
    }

    #[test]
    fn the_central_directory_repeats_what_the_local_headers_say() {
        let entries = [
            ZipEntry::new("r\u{e9}sum\u{e9}.txt", "a line\n".repeat(100)),
            ZipEntry::new("noise.bin", noise(500)),
            ZipEntry::new("\u{65e5}\u{672c}/empty", Vec::<u8>::new()),
        ];
        let bytes = write_zip(&entries, time()).unwrap();
        let headers = central_headers(&bytes);
        assert_eq!(headers.len(), 3);
        let flags: Vec<u16> = headers.iter().map(|header| header.flags).collect();
        assert_eq!(flags, [UTF8_NAMES, 0, UTF8_NAMES]);
        let methods: Vec<u16> = headers.iter().map(|header| header.method).collect();
        assert_eq!(methods, [DEFLATED, STORED, STORED]);
        let needed: Vec<u16> = headers.iter().map(|header| header.needed).collect();
        assert_eq!(needed, [VERSION_DEFLATED, VERSION_STORED, VERSION_STORED]);
        // Every header carries the time that was given (09:08:06, 2026-11-11).
        assert!(headers.iter().all(|h| (h.time, h.date) == (0x4903, 0x5d6b)));
        // And each local header says the same of its flags, method and name length.
        let mut at = 0;
        for header in &headers {
            let word =
                |offset: usize| u16::from_le_bytes([bytes[at + offset], bytes[at + offset + 1]]);
            assert_eq!(&bytes[at..at + 4], &LOCAL_SIGNATURE.to_le_bytes());
            assert_eq!((word(6), word(8)), (header.flags, header.method));
            assert_eq!(word(26) as usize, header.name.len());
            let packed = u32::from_le_bytes(bytes[at + 18..at + 22].try_into().unwrap()) as usize;
            at += 30 + header.name.len() + packed;
        }
    }

    #[test]
    fn a_name_that_is_not_safe_is_refused() {
        for name in [
            "",
            "/absolute.txt",
            "../up.txt",
            "a/../b.txt",
            "a//b.txt",
            "./here.txt",
            "back\\slash.txt",
            "C:/drive.txt",
            "nul\0byte.txt",
            "folder/",
        ] {
            let error = write_zip(&[ZipEntry::new(name, "x")], time()).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name:?}");
        }
        // Folders in a name are fine.
        let bytes = write_zip(&[ZipEntry::new("a/b/c.txt", "x")], time()).unwrap();
        assert_eq!(read(&bytes, "a/b/c.txt").unwrap(), b"x");
    }

    #[test]
    fn an_error_says_only_the_start_of_a_name() {
        // A name of 65 KB is refused, and the message is not 65 KB long.
        let huge = "x".repeat(65_536);
        let error = write_zip(&[ZipEntry::new(huge.as_str(), "x")], time()).unwrap_err();
        let said = error.to_string();
        assert!(said.len() < 100, "{} bytes", said.len());
        assert!(said.contains(&"x".repeat(SHOWN_CHARS)) && said.contains("..."));
        assert!(!said.contains(&"x".repeat(SHOWN_CHARS + 1)), "{said}");
        // A short name is said whole, a control character is not written as itself.
        let short = write_zip(&[ZipEntry::new("a\\b.txt", "x")], time()).unwrap_err();
        assert!(short.to_string().contains("`a\\b.txt`"), "{short}");
        let control = write_zip(&[ZipEntry::new("bell\u{7}\0.txt", "x")], time()).unwrap_err();
        assert!(control.to_string().contains("bell??.txt"), "{control}");
        // Multi-byte letters are counted as characters, and never cut in the middle.
        let wide = "\u{65e5}".repeat(40) + "/";
        let error = write_zip(&[ZipEntry::new(wide, "x")], time()).unwrap_err();
        assert!(error.to_string().contains(&"\u{65e5}".repeat(SHOWN_CHARS)));
    }

    #[test]
    fn two_files_with_one_name_are_refused() {
        let twice = [
            ZipEntry::new("report.md", "a"),
            ZipEntry::new("report.md", "b"),
        ];
        let error = write_zip(&twice, time()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains("report.md"), "{error}");
        // A folder that keeps one of two names that differ by the case of a letter.
        let cases = [
            ZipEntry::new("Model.STL", "a"),
            ZipEntry::new("model.stl", "b"),
        ];
        assert!(write_zip(&cases, time()).is_err());
        // Other names, also in a folder, are fine; so are two empty ones with other names.
        let bytes = write_zip(
            &[
                ZipEntry::new("a.txt", "a"),
                ZipEntry::new("b/a.txt", "b"),
                ZipEntry::new("a.txt.bak", ""),
            ],
            time(),
        )
        .unwrap();
        assert_eq!(read(&bytes, "b/a.txt").unwrap(), b"b");
        // The message of a repeated absurd name is short as well.
        let huge = "y".repeat(5_000);
        let both = [
            ZipEntry::new(huge.as_str(), "a"),
            ZipEntry::new(huge.as_str(), "b"),
        ];
        assert!(write_zip(&both, time()).unwrap_err().to_string().len() < 100);
    }

    #[test]
    fn more_entries_than_the_format_lists_are_refused() {
        let many: Vec<ZipEntry> = (0..=MAX_ENTRIES)
            .map(|i| ZipEntry::new(format!("{i}"), Vec::<u8>::new()))
            .collect();
        let error = write_zip(&many, time()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        // The most there can be still works.
        let bytes = write_zip(&many[..MAX_ENTRIES], time()).unwrap();
        assert_eq!(read(&bytes, "65533").unwrap(), b"");
    }

    #[test]
    fn a_file_of_a_megabyte_and_a_half_round_trips() {
        // Far over the 64 KiB pieces that the reader works in, half of it incompressible.
        let mut data = noise(500_000);
        data.extend("ASCII STL line\n".repeat(70_000).bytes()); // 1.05 MB of text
        let bytes = write_zip(&[ZipEntry::new("model.stl", data.clone())], time()).unwrap();
        assert!(bytes.len() < data.len());
        assert_eq!(read(&bytes, "model.stl").unwrap(), data);
    }

    #[test]
    fn an_archive_with_no_entries_is_only_the_end_record() {
        let bytes = write_zip(&[], time()).unwrap();
        assert_eq!(bytes.len(), 22);
        assert!(Archive::open(&bytes).is_ok());
    }

    #[test]
    fn unix_times_become_dos_times() {
        let fields = |t: ZipTime| (t.time, t.date);
        // 09:08:07 is stored as 09:08:06 (steps of two seconds); 2026-11-11.
        assert_eq!(fields(time()), (0x4903, 0x5d6b));
        // Before 1980 is 1980-01-01.
        assert_eq!(ZipTime::from_unix(0), ZipTime::EARLIEST);
        assert_eq!(fields(ZipTime::EARLIEST), (0, 0x0021));
        // 1980-01-01 00:00:00 itself.
        assert_eq!(ZipTime::from_unix(315_532_800), ZipTime::EARLIEST);
        // A moment before it, with hours, minutes and seconds, is also 00:00:00 of that day:
        // 1979-12-31 23:59:59, and 1970-04-11 23:59:59 (it is the time of the day that a
        // clamp done by halves would leave).
        assert_eq!(ZipTime::from_unix(315_532_799), ZipTime::EARLIEST);
        assert_eq!(ZipTime::from_unix(86_400 * 100 + 86_399), ZipTime::EARLIEST);
        assert_eq!(ZipTime::from_unix(1), ZipTime::EARLIEST);
        // The end of a day before a leap day, and the leap day.
        let leap = ZipTime::from_unix(1_709_164_799); // 2024-02-28 23:59:59
        assert_eq!(
            fields(leap),
            ((23 << 11) | (59 << 5) | 29, ((44 << 9) | (2 << 5) | 28))
        );
        let leap_day = ZipTime::from_unix(1_709_164_800); // 2024-02-29 00:00:00
        assert_eq!(fields(leap_day), (0, (44 << 9) | (2 << 5) | 29));
        // After 2107 is the last moment ZIP can say.
        let last = ZipTime::from_unix(5_000_000_000);
        assert_eq!(
            fields(last),
            ((23 << 11) | (59 << 5) | 29, (127 << 9) | (12 << 5) | 31)
        );
    }

    #[test]
    fn a_file_is_written_whole_and_never_over_another_unless_asked() {
        let dir = unique_dir("file");
        let path = dir.join("bundle.zip");
        let entries = [ZipEntry::new("report.md", "# report\n".repeat(30))];

        let size = write_zip_file(&path, &entries, time(), false).unwrap();
        let written = std::fs::read(&path).unwrap();
        assert_eq!(written.len() as u64, size);
        assert_eq!(
            read(&written, "report.md").unwrap(),
            "# report\n".repeat(30).as_bytes()
        );

        // A second write refuses, and leaves the file as it was.
        let error =
            write_zip_file(&path, &[ZipEntry::new("other.md", "x")], time(), false).unwrap_err();
        assert!(matches!(error, Error::OutputExists(_)), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), written);

        // With the permission it replaces it.
        write_zip_file(&path, &[ZipEntry::new("other.md", "x")], time(), true).unwrap();
        assert_eq!(
            read(&std::fs::read(&path).unwrap(), "other.md").unwrap(),
            b"x"
        );

        // No temporary file stays behind, also after a refused name.
        let bad = write_zip_file(
            &dir.join("bad.zip"),
            &[ZipEntry::new("../x", "x")],
            time(),
            false,
        );
        assert!(bad.is_err());
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["bundle.zip"]);
    }

    /// Writes an archive for the tools outside the tests (Python's `zipfile`,
    /// `unzip -t`): `SOLIDIFY_ZIP_OUT=/some/file.zip cargo test -p solidify-core
    /// zipwrite -- --ignored`.
    #[test]
    #[ignore = "writes a file; run with SOLIDIFY_ZIP_OUT set"]
    fn writes_an_archive_for_other_tools() {
        let Some(path) = std::env::var_os("SOLIDIFY_ZIP_OUT").map(PathBuf::from) else {
            println!("skipped: SOLIDIFY_ZIP_OUT not set");
            return;
        };
        let entries = [
            ZipEntry::new(
                "report.md",
                "### What happened\n\nA bore stays as triangles.\n".repeat(40),
            ),
            ZipEntry::new("model.stl", noise(200_000)),
            ZipEntry::new(
                "result.step",
                "#1=CARTESIAN_POINT('',(0.,0.,0.));\n".repeat(2_000),
            ),
            ZipEntry::new(
                "r\u{e9}sum\u{e9}-\u{65e5}\u{672c}.txt",
                "accents and kanji in the name\n",
            ),
            ZipEntry::new("empty.txt", Vec::<u8>::new()),
            ZipEntry::new("folder/inside.txt", "a folder in the name\n"),
        ];
        write_zip_file(&path, &entries, ZipTime::now(), true).unwrap();
    }
}
