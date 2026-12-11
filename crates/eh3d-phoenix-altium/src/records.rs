// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/records.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The two kinds of records of the streams of a board.
//!
//! * A **text record** is a 32-bit length (its top byte is a flag) and that many bytes of
//!   `|KEY=VALUE` pairs, ended by a zero.
//! * A **binary record** is one byte that says the kind of object and then a fixed number of
//!   blocks for that kind, each a 32-bit length and its bytes.
//!
//! All numbers are little-endian. Lengths in the file are 1/10000 of a mil (2.54 nm).

use std::collections::BTreeMap;

use crate::codes::{AltiumError, BAD_RECORD, TOO_LARGE};

/// The two bytes at `at`.
pub fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let slice = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

/// The four bytes at `at`.
pub fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// The signed 32-bit number at `at`.
pub fn i32_at(bytes: &[u8], at: usize) -> Option<i32> {
    u32_at(bytes, at).map(|v| i32::from_le_bytes(v.to_le_bytes()))
}

/// The 64-bit float at `at`.
pub fn f64_at(bytes: &[u8], at: usize) -> Option<f64> {
    let slice = bytes.get(at..at.checked_add(8)?)?;
    let mut eight = [0u8; 8];
    eight.copy_from_slice(slice);
    Some(f64::from_le_bytes(eight))
}

fn cut(why: &str) -> AltiumError {
    AltiumError::new(BAD_RECORD, why)
}

/// Bytes of the single-byte code page of the file as text: each byte is the character of the same
/// number (Latin-1).
pub fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|b| char::from(*b)).collect()
}

/// The text of a block that holds one byte of length and then the characters.
pub fn short_string(block: &[u8]) -> String {
    match block.split_first() {
        Some((length, rest)) => latin1(&rest[..usize::from(*length).min(rest.len())]),
        None => String::new(),
    }
}

/// The `KEY=VALUE` pairs of a text record. Keys are kept in upper case. A key that appears twice
/// keeps its first value; a `%UTF8%KEY` pair takes the place of `KEY`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Properties {
    pairs: BTreeMap<String, String>,
}

impl Properties {
    /// Reads the pairs from the bytes of a record.
    pub fn parse(bytes: &[u8]) -> Properties {
        let mut pairs = BTreeMap::new();
        let mut unicode = Vec::new();
        for part in bytes.split(|b| *b == b'|' || *b == 0) {
            let Some(equals) = part.iter().position(|b| *b == b'=') else {
                continue;
            };
            let key = latin1(&part[..equals]).to_ascii_uppercase();
            let value = &part[equals + 1..];
            match key.strip_prefix("%UTF8%") {
                Some(plain) => unicode.push((
                    plain.to_owned(),
                    String::from_utf8_lossy(value).into_owned(),
                )),
                None => {
                    pairs.entry(key).or_insert_with(|| latin1(value));
                }
            }
        }
        pairs.extend(unicode);
        Properties { pairs }
    }

    /// The value of a key.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.pairs.get(key).map(String::as_str)
    }

    /// True when the key says `TRUE`.
    pub fn is_true(&self, key: &str) -> bool {
        self.get(key)
            .is_some_and(|v| v.eq_ignore_ascii_case("TRUE"))
    }

    /// The value of a key as a whole number.
    pub fn integer(&self, key: &str) -> Option<i64> {
        self.get(key)?.trim().parse().ok()
    }

    /// The value of a key as a finite number.
    pub fn number(&self, key: &str) -> Option<f64> {
        self.get(key)?
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
    }

    /// The value of a key as a length in nanometres: a number followed by `mil` or `mm`.
    pub fn length_nm(&self, key: &str) -> Option<i64> {
        let text = self.get(key)?.trim();
        let (digits, scale) = match text.strip_suffix("mil") {
            Some(d) => (d, 25_400.0),
            None => (text.strip_suffix("mm")?, 1_000_000.0),
        };
        let value = digits.trim().parse::<f64>().ok()? * scale;
        (value.is_finite() && value.abs() < 1e15).then(|| value.round() as i64)
    }
}

/// The text records of a stream, at most `most` of them.
pub fn text_records(stream: &[u8], most: usize) -> Result<Vec<Properties>, AltiumError> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < stream.len() {
        let word = u32_at(stream, at).ok_or_else(|| cut("a text record has no whole length"))?;
        let length = (word & 0x00FF_FFFF) as usize;
        let from = at + 4;
        let body = from
            .checked_add(length)
            .and_then(|to| stream.get(from..to))
            .ok_or_else(|| cut("a text record is longer than its stream"))?;
        if out.len() >= most {
            return Err(AltiumError::new(TOO_LARGE, "more records than max_objects"));
        }
        out.push(Properties::parse(body));
        at = from + length;
    }
    Ok(out)
}

/// The binary records of a stream whose records are all of kind `kind` and have `blocks` blocks,
/// at most `most` of them.
pub fn binary_records(
    stream: &[u8],
    kind: u8,
    blocks: usize,
    most: usize,
) -> Result<Vec<Vec<&[u8]>>, AltiumError> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < stream.len() {
        if stream[at] != kind {
            return Err(cut("a binary record is not of the kind of its stream"));
        }
        at += 1;
        let mut record = Vec::with_capacity(blocks);
        for _ in 0..blocks {
            let length =
                u32_at(stream, at).ok_or_else(|| cut("a block has no whole length"))? as usize;
            let from = at + 4;
            let block = from
                .checked_add(length)
                .and_then(|to| stream.get(from..to))
                .ok_or_else(|| cut("a block is longer than its stream"))?;
            record.push(block);
            at = from + length;
        }
        if out.len() >= most {
            return Err(AltiumError::new(TOO_LARGE, "more records than max_objects"));
        }
        out.push(record);
    }
    Ok(out)
}
