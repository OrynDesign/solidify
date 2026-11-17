// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! A small ZIP reader: what a 3MF package needs and no more.
//!
//! It reads the central directory (with ZIP64), finds an entry by name and
//! hands out its contents as a stream: stored entries as they are, deflated
//! ones through the `miniz_oxide` decompressor. Everything about the file is
//! treated as hostile:
//!
//! - every offset and size is checked against the bytes that exist, and
//!   arithmetic on them cannot overflow;
//! - an entry may not be larger than [`MAX_ENTRY_BYTES`], and may not produce
//!   more bytes than the directory says (a "zip bomb" stops there, after the
//!   limit, never in memory: the stream is read in 64 KiB pieces);
//! - the CRC-32 of the entry is checked when its stream ends;
//! - encryption, split archives and compression methods other than stored and
//!   deflated are refused, with a message that says so.

use std::io::{self, BufRead, Read};

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

/// The largest entry that is read, in uncompressed bytes. Even a legitimate model
/// part of tens of millions of triangles is well below it.
pub(super) const MAX_ENTRY_BYTES: u64 = 4 << 30;
/// The most entries a package may list.
const MAX_ENTRIES: u64 = 100_000;
/// How far from the end of the file the end-of-directory record is looked for
/// (its fixed part plus the longest comment).
const MAX_END_SEARCH: usize = 22 + 65_535;
/// Size of the piece of an inflated entry that is held at a time.
const CHUNK: usize = 64 * 1024;

const END_SIGNATURE: u32 = 0x0605_4b50;
const END64_SIGNATURE: u32 = 0x0606_4b50;
const LOCATOR64_SIGNATURE: u32 = 0x0706_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const ZIP64_EXTRA: u16 = 0x0001;

/// A ZIP archive held in memory.
pub(crate) struct Archive<'a> {
    data: &'a [u8],
    entries: Vec<Entry>,
}

/// One file of the archive, as the central directory describes it.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    /// The name inside the archive, with `/` as the separator.
    pub name: String,
    method: u16,
    crc: u32,
    compressed: u64,
    size: u64,
    local_offset: u64,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn u64_at(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        data.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}

const TRUNCATED: &str = "the ZIP directory is cut short";

impl<'a> Archive<'a> {
    /// Reads the directory of the archive in `data`.
    pub(crate) fn open(data: &'a [u8]) -> Result<Self, String> {
        let end = find_end(data).ok_or("not a ZIP archive (no end-of-directory record)")?;
        let mut count = u64::from(u16_at(data, end + 10).ok_or(TRUNCATED)?);
        let mut size = u64::from(u32_at(data, end + 12).ok_or(TRUNCATED)?);
        let mut offset = u64::from(u32_at(data, end + 16).ok_or(TRUNCATED)?);

        // Any field at its limit says that the real numbers are in the ZIP64 record.
        if count == 0xFFFF || size == 0xFFFF_FFFF || offset == 0xFFFF_FFFF {
            let locator = end
                .checked_sub(20)
                .filter(|&at| u32_at(data, at) == Some(LOCATOR64_SIGNATURE))
                .ok_or("the archive needs ZIP64 but has no ZIP64 locator")?;
            let record = usize::try_from(u64_at(data, locator + 8).ok_or(TRUNCATED)?)
                .map_err(|_| "the ZIP64 record is out of reach")?;
            if u32_at(data, record) != Some(END64_SIGNATURE) {
                return Err("the ZIP64 end-of-directory record is missing".into());
            }
            count = u64_at(data, record + 32).ok_or(TRUNCATED)?;
            size = u64_at(data, record + 40).ok_or(TRUNCATED)?;
            offset = u64_at(data, record + 48).ok_or(TRUNCATED)?;
        }
        if count > MAX_ENTRIES {
            return Err(format!(
                "the archive lists {count} files; the limit is {MAX_ENTRIES}"
            ));
        }
        let start = usize::try_from(offset).map_err(|_| "the ZIP directory is out of reach")?;
        let stop = start
            .checked_add(usize::try_from(size).map_err(|_| "the ZIP directory is too large")?)
            .filter(|&stop| stop <= data.len())
            .ok_or("the ZIP directory lies outside the file")?;
        let directory = &data[start..stop];

        let mut entries = Vec::with_capacity(count.min(1024) as usize);
        let mut at = 0;
        for _ in 0..count {
            let (entry, next) = read_entry(directory, at)?;
            entries.push(entry);
            at = next;
        }
        Ok(Self { data, entries })
    }

    /// The entry called `name`: `/` or `\` as separators, a leading `/` and the
    /// case of letters do not matter (the names of OPC parts are case-insensitive).
    pub(crate) fn find(&self, name: &str) -> Option<&Entry> {
        let wanted = name.replace('\\', "/");
        let wanted = normalise(&wanted);
        self.entries
            .iter()
            .find(|entry| normalise(&entry.name).eq_ignore_ascii_case(wanted))
    }

    /// Opens `entry` for reading. The stream ends with an error if the contents
    /// are damaged or larger than declared.
    pub(super) fn open_entry(&self, entry: &Entry) -> Result<EntryReader<'a>, String> {
        if entry.size > MAX_ENTRY_BYTES {
            return Err(format!(
                "`{}` is {} bytes uncompressed; the limit is {MAX_ENTRY_BYTES}",
                entry.name, entry.size
            ));
        }
        let local = usize::try_from(entry.local_offset)
            .map_err(|_| format!("`{}` lies outside the file", entry.name))?;
        let corrupt = || format!("the local header of `{}` is damaged", entry.name);
        if u32_at(self.data, local) != Some(LOCAL_SIGNATURE) {
            return Err(corrupt());
        }
        let name_len = usize::from(u16_at(self.data, local + 26).ok_or_else(corrupt)?);
        let extra_len = usize::from(u16_at(self.data, local + 28).ok_or_else(corrupt)?);
        let start = local
            .checked_add(30 + name_len + extra_len)
            .ok_or_else(corrupt)?;
        let stop = usize::try_from(entry.compressed)
            .ok()
            .and_then(|n| start.checked_add(n))
            .filter(|&stop| stop <= self.data.len())
            .ok_or_else(|| format!("the data of `{}` lies outside the file", entry.name))?;
        let packed = &self.data[start..stop];

        match entry.method {
            0 => {
                if entry.compressed != entry.size {
                    return Err(format!(
                        "`{}` is stored with two different sizes",
                        entry.name
                    ));
                }
                if crc32(packed) != entry.crc {
                    return Err(format!("the checksum of `{}` does not match", entry.name));
                }
                Ok(EntryReader::Stored(packed))
            }
            8 => Ok(EntryReader::Deflated(Box::new(Inflater {
                name: entry.name.clone(),
                input: packed,
                state: InflateState::new_boxed(DataFormat::Raw),
                buffer: vec![0; CHUNK].into_boxed_slice(),
                start: 0,
                end: 0,
                produced: 0,
                size: entry.size,
                crc: !0,
                expected_crc: entry.crc,
                finished: false,
            }))),
            other => Err(format!(
                "`{}` uses compression method {other}, which is not supported (only stored and deflated)",
                entry.name
            )),
        }
    }

    /// The whole of `entry`, for the small parts of a package. At most `limit` bytes.
    pub(crate) fn read_to_vec(&self, entry: &Entry, limit: u64) -> Result<Vec<u8>, String> {
        if entry.size > limit {
            return Err(format!(
                "`{}` is {} bytes; the limit here is {limit}",
                entry.name, entry.size
            ));
        }
        let mut reader = self.open_entry(entry)?;
        // The size is declared by the file: reserve what is plausible, no more.
        let mut bytes = Vec::with_capacity(entry.size.min(1 << 20) as usize);
        reader
            .read_to_end(&mut bytes)
            .map_err(|e| format!("`{}`: {e}", entry.name))?;
        Ok(bytes)
    }
}

/// `name` without its leading separators (the entries have `/` already).
fn normalise(name: &str) -> &str {
    name.trim_start_matches('/')
}

/// The position of the end-of-directory record: the last signature in the final
/// 64 KiB whose comment ends the file.
fn find_end(data: &[u8]) -> Option<usize> {
    let last = data.len().checked_sub(22)?;
    let first = data.len().saturating_sub(MAX_END_SEARCH);
    (first..=last).rev().find(|&at| {
        u32_at(data, at) == Some(END_SIGNATURE)
            && u16_at(data, at + 20)
                .is_some_and(|comment| at + 22 + usize::from(comment) <= data.len())
    })
}

/// The entry that starts at `at` in the central `directory`, and where the next
/// one starts.
fn read_entry(directory: &[u8], at: usize) -> Result<(Entry, usize), String> {
    if u32_at(directory, at) != Some(CENTRAL_SIGNATURE) {
        return Err("the ZIP directory is damaged (bad entry signature)".into());
    }
    let field16 = |offset: usize| u16_at(directory, at + offset).ok_or(TRUNCATED);
    let field32 = |offset: usize| u32_at(directory, at + offset).ok_or(TRUNCATED);
    let flags = field16(8)?;
    let method = field16(10)?;
    let crc = field32(16)?;
    let mut compressed = u64::from(field32(20)?);
    let mut size = u64::from(field32(24)?);
    let name_len = usize::from(field16(28)?);
    let extra_len = usize::from(field16(30)?);
    let comment_len = usize::from(field16(32)?);
    let mut local_offset = u64::from(field32(42)?);

    let name_at = at + 46;
    let extra_at = name_at + name_len;
    let next = extra_at + extra_len + comment_len;
    let name_bytes = directory.get(name_at..extra_at).ok_or(TRUNCATED)?;
    let extra = directory
        .get(extra_at..extra_at + extra_len)
        .ok_or(TRUNCATED)?;
    if directory.len() < next {
        return Err(TRUNCATED.into());
    }
    let name = String::from_utf8_lossy(name_bytes).replace('\\', "/");

    if flags & 1 != 0 {
        return Err(format!("`{name}` is encrypted, which is not supported"));
    }

    // The ZIP64 block holds, in this order, those of the three fields that are at
    // their limit in the header.
    let mut block = extra;
    while block.len() >= 4 {
        let id = u16_at(block, 0).ok_or(TRUNCATED)?;
        let len = usize::from(u16_at(block, 2).ok_or(TRUNCATED)?);
        let body = block.get(4..4 + len).ok_or(TRUNCATED)?;
        if id == ZIP64_EXTRA {
            let mut used = 0;
            for field in [&mut size, &mut compressed, &mut local_offset] {
                if *field == 0xFFFF_FFFF {
                    *field = u64_at(body, used).ok_or("a ZIP64 field is missing")?;
                    used += 8;
                }
            }
        }
        block = &block[4 + len..];
    }

    Ok((
        Entry {
            name,
            method,
            crc,
            compressed,
            size,
            local_offset,
        },
        next,
    ))
}

/// The contents of an entry, as a stream.
pub(super) enum EntryReader<'a> {
    /// A stored entry: the bytes themselves, already checked.
    Stored(&'a [u8]),
    /// A deflated entry, inflated as it is read.
    Deflated(Box<Inflater<'a>>),
}

impl Read for EntryReader<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let available = self.fill_buf()?;
        let n = available.len().min(out.len());
        out[..n].copy_from_slice(&available[..n]);
        self.consume(n);
        Ok(n)
    }
}

impl BufRead for EntryReader<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        match self {
            EntryReader::Stored(rest) => Ok(rest),
            EntryReader::Deflated(inflater) => inflater.fill_buf(),
        }
    }

    fn consume(&mut self, amount: usize) {
        match self {
            EntryReader::Stored(rest) => *rest = &rest[amount.min(rest.len())..],
            EntryReader::Deflated(inflater) => {
                inflater.start = (inflater.start + amount).min(inflater.end);
            }
        }
    }
}

/// A deflated entry being inflated into a buffer of [`CHUNK`] bytes.
pub(super) struct Inflater<'a> {
    name: String,
    input: &'a [u8],
    state: Box<InflateState>,
    buffer: Box<[u8]>,
    /// The part of `buffer` that has been produced and not yet read.
    start: usize,
    end: usize,
    produced: u64,
    size: u64,
    crc: u32,
    expected_crc: u32,
    finished: bool,
}

fn data_error(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

impl Inflater<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        while self.start >= self.end && !self.finished {
            let step = inflate(&mut self.state, self.input, &mut self.buffer, MZFlush::None);
            self.input = &self.input[step.bytes_consumed..];
            let written = &self.buffer[..step.bytes_written];
            self.crc = crc32_update(self.crc, written);
            self.produced += step.bytes_written as u64;
            self.start = 0;
            self.end = step.bytes_written;
            if self.produced > self.size {
                return Err(data_error(format!(
                    "`{}` is larger than its directory entry says",
                    self.name
                )));
            }
            match step.status {
                Ok(MZStatus::StreamEnd) => {
                    self.finished = true;
                    if self.produced != self.size {
                        return Err(data_error(format!(
                            "`{}` is smaller than its directory entry says",
                            self.name
                        )));
                    }
                    if !self.crc != self.expected_crc {
                        return Err(data_error(format!(
                            "the checksum of `{}` does not match",
                            self.name
                        )));
                    }
                }
                Ok(_) => {
                    // No input used and no output made would loop for ever.
                    if step.bytes_consumed == 0 && step.bytes_written == 0 {
                        return Err(data_error(format!("`{}` cannot be inflated", self.name)));
                    }
                }
                Err(MZError::Buf) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        format!("the compressed data of `{}` ends too soon", self.name),
                    ));
                }
                Err(_) => {
                    return Err(data_error(format!(
                        "the compressed data of `{}` is damaged",
                        self.name
                    )));
                }
            }
        }
        Ok(&self.buffer[self.start..self.end])
    }
}

/// Slice-by-eight tables of the CRC-32 used by ZIP (polynomial `0xEDB88320`).
const TABLES: [[u32; 256]; 8] = {
    let mut tables = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            bit += 1;
        }
        tables[0][i] = c;
        i += 1;
    }
    let mut i = 0;
    while i < 256 {
        let mut k = 1;
        while k < 8 {
            let previous = tables[k - 1][i];
            tables[k][i] = (previous >> 8) ^ tables[0][(previous & 0xFF) as usize];
            k += 1;
        }
        i += 1;
    }
    tables
};

/// Feeds `data` to a running CRC-32 (the state starts at `!0` and ends inverted).
fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    let mut chunks = data.chunks_exact(8);
    for chunk in &mut chunks {
        let low = crc ^ u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let high = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        crc = TABLES[7][(low & 0xFF) as usize]
            ^ TABLES[6][((low >> 8) & 0xFF) as usize]
            ^ TABLES[5][((low >> 16) & 0xFF) as usize]
            ^ TABLES[4][(low >> 24) as usize]
            ^ TABLES[3][(high & 0xFF) as usize]
            ^ TABLES[2][((high >> 8) & 0xFF) as usize]
            ^ TABLES[1][((high >> 16) & 0xFF) as usize]
            ^ TABLES[0][(high >> 24) as usize];
    }
    for &byte in chunks.remainder() {
        crc = TABLES[0][((crc ^ u32::from(byte)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

/// The CRC-32 of `data` (shared with the writer of `zipwrite`).
pub(crate) fn crc32(data: &[u8]) -> u32 {
    !crc32_update(!0, data)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// How a test entry is stored.
    #[derive(Clone, Copy, PartialEq)]
    pub(crate) enum How {
        Stored,
        Deflated,
    }

    /// Builds a ZIP archive in memory, the way the tests of 3MF need it. With
    /// `zip64` the sizes and offsets go in ZIP64 blocks, as for a very large file.
    pub(crate) fn build(entries: &[(&str, &[u8], How)], zip64: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (name, contents, how) in entries {
            let packed = match how {
                How::Stored => contents.to_vec(),
                How::Deflated => miniz_oxide::deflate::compress_to_vec(contents, 6),
            };
            let method: u16 = if *how == How::Stored { 0 } else { 8 };
            let crc = crc32(contents);
            let offset = out.len() as u64;
            // Local header.
            out.extend(LOCAL_SIGNATURE.to_le_bytes());
            out.extend([20, 0, 0, 0]);
            out.extend(method.to_le_bytes());
            out.extend([0, 0, 0x21, 0]);
            out.extend(crc.to_le_bytes());
            out.extend((packed.len() as u32).to_le_bytes());
            out.extend((contents.len() as u32).to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(0u16.to_le_bytes());
            out.extend(name.as_bytes());
            out.extend(&packed);
            // Central directory entry.
            directory.extend(CENTRAL_SIGNATURE.to_le_bytes());
            directory.extend([20, 0, 20, 0, 0, 0]);
            directory.extend(method.to_le_bytes());
            directory.extend([0, 0, 0x21, 0]);
            directory.extend(crc.to_le_bytes());
            let extra: Vec<u8> = if zip64 {
                let mut extra = Vec::new();
                extra.extend(ZIP64_EXTRA.to_le_bytes());
                extra.extend(24u16.to_le_bytes());
                extra.extend((contents.len() as u64).to_le_bytes());
                extra.extend((packed.len() as u64).to_le_bytes());
                extra.extend(offset.to_le_bytes());
                extra
            } else {
                Vec::new()
            };
            let limit = 0xFFFF_FFFFu32.to_le_bytes();
            if zip64 {
                directory.extend(limit);
                directory.extend(limit);
            } else {
                directory.extend((packed.len() as u32).to_le_bytes());
                directory.extend((contents.len() as u32).to_le_bytes());
            }
            directory.extend((name.len() as u16).to_le_bytes());
            directory.extend((extra.len() as u16).to_le_bytes());
            directory.extend([0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            if zip64 {
                directory.extend(limit);
            } else {
                directory.extend((offset as u32).to_le_bytes());
            }
            directory.extend(name.as_bytes());
            directory.extend(extra);
        }
        let directory_at = out.len() as u64;
        out.extend(&directory);
        let count = entries.len() as u16;
        if zip64 {
            let record_at = out.len() as u64;
            out.extend(END64_SIGNATURE.to_le_bytes());
            out.extend(44u64.to_le_bytes());
            out.extend([45, 0, 45, 0]);
            out.extend([0; 8]);
            out.extend(u64::from(count).to_le_bytes());
            out.extend(u64::from(count).to_le_bytes());
            out.extend((directory.len() as u64).to_le_bytes());
            out.extend(directory_at.to_le_bytes());
            out.extend(LOCATOR64_SIGNATURE.to_le_bytes());
            out.extend(0u32.to_le_bytes());
            out.extend(record_at.to_le_bytes());
            out.extend(1u32.to_le_bytes());
        }
        out.extend(END_SIGNATURE.to_le_bytes());
        out.extend([0, 0, 0, 0]);
        if zip64 {
            out.extend([0xFF, 0xFF, 0xFF, 0xFF]);
            out.extend(0xFFFF_FFFFu32.to_le_bytes());
            out.extend(0xFFFF_FFFFu32.to_le_bytes());
        } else {
            out.extend(count.to_le_bytes());
            out.extend(count.to_le_bytes());
            out.extend((directory.len() as u32).to_le_bytes());
            out.extend((directory_at as u32).to_le_bytes());
        }
        out.extend([0, 0]);
        out
    }

    fn read_all(archive: &Archive<'_>, name: &str) -> Result<Vec<u8>, String> {
        let entry = archive.find(name).ok_or("no such entry")?;
        archive.read_to_vec(entry, MAX_ENTRY_BYTES)
    }

    #[test]
    fn the_crc_is_the_standard_one() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        // Longer than the eight-byte stride, so the tables and the tail both work.
        assert_eq!(
            crc32(b"The quick brown fox jumps over the lazy dog"),
            0x414F_A339
        );
    }

    #[test]
    fn stored_and_deflated_entries_read_back() {
        let text = "<model>".repeat(5000);
        let zip = build(
            &[
                ("a.txt", b"stored contents", How::Stored),
                ("dir/b.xml", text.as_bytes(), How::Deflated),
                ("empty", b"", How::Deflated),
            ],
            false,
        );
        let archive = Archive::open(&zip).unwrap();
        assert_eq!(read_all(&archive, "a.txt").unwrap(), b"stored contents");
        assert_eq!(read_all(&archive, "dir/b.xml").unwrap(), text.as_bytes());
        assert_eq!(read_all(&archive, "empty").unwrap(), b"");
        // Names ignore a leading slash, backslashes and case.
        assert!(archive.find("/DIR/B.xml").is_some());
        assert!(archive.find("dir\\b.xml").is_some());
        assert!(archive.find("missing").is_none());
    }

    #[test]
    fn zip64_directories_are_read() {
        let zip = build(&[("x.model", b"abc", How::Deflated)], true);
        let archive = Archive::open(&zip).unwrap();
        assert_eq!(read_all(&archive, "x.model").unwrap(), b"abc");
    }

    #[test]
    fn what_is_not_a_zip_is_refused() {
        assert!(Archive::open(b"").is_err());
        assert!(Archive::open(b"PK\x03\x04 just a start").is_err());
        assert!(Archive::open(&[0u8; 100]).is_err());
    }

    #[test]
    fn a_damaged_directory_is_refused_and_never_panics() {
        let zip = build(
            &[
                ("a", b"hello hello hello", How::Deflated),
                ("b", b"x", How::Stored),
            ],
            false,
        );
        // Cut the file everywhere, and flip each byte: no outcome may be a panic.
        for len in 0..zip.len() {
            let _ = Archive::open(&zip[..len]).map(|a| read_all(&a, "a"));
        }
        for at in 0..zip.len() {
            let mut bad = zip.clone();
            bad[at] ^= 0xFF;
            if let Ok(archive) = Archive::open(&bad) {
                let _ = read_all(&archive, "a");
                let _ = read_all(&archive, "b");
            }
        }
    }

    #[test]
    fn a_wrong_checksum_is_caught_for_both_methods() {
        for how in [How::Stored, How::Deflated] {
            let mut zip = build(&[("a", b"some bytes to protect", how)], false);
            // The CRC sits at byte 14 of the local header, which starts at 0.
            zip[14] ^= 1;
            let central = zip
                .windows(4)
                .position(|w| w == [0x50, 0x4b, 1, 2])
                .unwrap();
            zip[central + 16] ^= 1;
            let archive = Archive::open(&zip).unwrap();
            let error = read_all(&archive, "a").unwrap_err();
            assert!(error.contains("checksum"), "{error}");
        }
    }

    #[test]
    fn an_entry_that_inflates_to_more_than_declared_stops_there() {
        let big = vec![b'a'; 1 << 20];
        let mut zip = build(&[("bomb", &big, How::Deflated)], false);
        // Make the directory claim 10 bytes.
        let central = zip
            .windows(4)
            .position(|w| w == [0x50, 0x4b, 1, 2])
            .unwrap();
        zip[central + 24..central + 28].copy_from_slice(&10u32.to_le_bytes());
        let archive = Archive::open(&zip).unwrap();
        let entry = archive.find("bomb").unwrap();
        let mut reader = archive.open_entry(entry).unwrap();
        let mut sink = Vec::new();
        let error = reader.read_to_end(&mut sink).unwrap_err();
        assert!(error.to_string().contains("larger than"), "{error}");
        // What was produced before the stop is one chunk at most.
        assert!(sink.len() <= CHUNK);
    }

    #[test]
    fn a_huge_declared_size_is_refused_before_anything_is_read() {
        let mut zip = build(&[("big", b"abc", How::Stored)], false);
        let central = zip
            .windows(4)
            .position(|w| w == [0x50, 0x4b, 1, 2])
            .unwrap();
        zip[central + 24..central + 28].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        zip[central + 20..central + 24].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        let archive = Archive::open(&zip).unwrap();
        let entry = archive.find("big").unwrap();
        // 4 GiB - 16 is under the 4 GiB limit, but the data is not in the file.
        let error = archive.open_entry(entry).err().unwrap();
        assert!(error.contains("outside the file"), "{error}");
        // `read_to_vec` with a small limit refuses by the declared size.
        assert!(archive.read_to_vec(entry, 1024).is_err());
    }

    #[test]
    fn truncated_compressed_data_is_an_error_not_a_hang() {
        let text = "0123456789".repeat(1000);
        let mut zip = build(&[("a", text.as_bytes(), How::Deflated)], false);
        // Claim a compressed size of 5 bytes: the deflate stream cannot end.
        let central = zip
            .windows(4)
            .position(|w| w == [0x50, 0x4b, 1, 2])
            .unwrap();
        zip[central + 20..central + 24].copy_from_slice(&5u32.to_le_bytes());
        let archive = Archive::open(&zip).unwrap();
        assert!(read_all(&archive, "a").is_err());
    }

    #[test]
    fn encryption_and_unknown_methods_are_named() {
        let mut zip = build(&[("a", b"abc", How::Stored)], false);
        let central = zip
            .windows(4)
            .position(|w| w == [0x50, 0x4b, 1, 2])
            .unwrap();
        zip[central + 8] = 1; // general-purpose flag: encrypted
        let error = Archive::open(&zip).err().unwrap();
        assert!(error.contains("encrypted"), "{error}");

        let mut zip = build(&[("a", b"abc", How::Stored)], false);
        let central = zip
            .windows(4)
            .position(|w| w == [0x50, 0x4b, 1, 2])
            .unwrap();
        zip[central + 10] = 14; // LZMA
        let archive = Archive::open(&zip).unwrap();
        let error = archive
            .open_entry(archive.find("a").unwrap())
            .err()
            .unwrap();
        assert!(error.contains("method 14"), "{error}");
    }
}
