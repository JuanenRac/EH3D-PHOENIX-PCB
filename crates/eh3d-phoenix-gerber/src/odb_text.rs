// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_text.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The text of a file of an ODB++ job: the checks that every reader of the job makes before it
//! reads a line, so that a compressed file, a text in another coding and a file with control
//! characters are refused the same way everywhere.
//!
//! A UTF-8 byte order mark is taken off. Text in UTF-16 or in another coding (Latin-1) is always
//! refused, and so are a gzip, zip, tar, bzip2, xz or `compress` (`.Z`) file, which are not
//! unpacked here, and a file with a control character other than the tab and the line breaks.

use crate::codes::{GbrError, INPUT_TOO_LARGE, LIMIT_EXCEEDED, ODB_UNSUPPORTED};

fn refuse(what: &str) -> GbrError {
    GbrError::new(ODB_UNSUPPORTED, what)
}

/// The refusal for a file that is a compressed file or an archive, told from its first bytes.
fn magic_refusal(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        Some("a gzip file is not read as text")
    } else if bytes.starts_with(&[0x1f, 0x9d]) {
        Some("a compressed file (.Z) is not read as text")
    } else if bytes.starts_with(b"PK\x03\x04") {
        Some("a zip file is not read as text")
    } else if bytes.len() > 262 && &bytes[257..262] == b"ustar" {
        Some("a tar file is not read as text")
    } else if bytes.starts_with(b"BZh") || bytes.starts_with(&[0xfd, b'7', b'z', b'X', b'Z']) {
        Some("a compressed file is not read as text")
    } else {
        None
    }
}

/// The text of a file, with a UTF-8 byte order mark taken off, or the refusal
/// `PHOENIX-GBR-020` that says why it is not text.
pub(crate) fn decode_text(bytes: &[u8]) -> Result<&str, GbrError> {
    if let Some(what) = magic_refusal(bytes) {
        return Err(refuse(what));
    }
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        return Err(refuse("UTF-16 text is not read; give the file as UTF-8"));
    }
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf][..]).unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| refuse("the file is not UTF-8 text"))?;
    if text
        .chars()
        .any(|c| c.is_control() && !"\t\r\n".contains(c))
    {
        return Err(refuse("the file holds a control character"));
    }
    Ok(text)
}

/// The limits of the readers of the text files of a job (the components, the netlist, the EDA
/// data, the zones and the files of keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OdbTextLimits {
    /// The most bytes of the file.
    pub max_bytes: usize,
    /// The most lines of the file.
    pub max_lines: usize,
    /// The most characters of a line.
    pub max_line_chars: usize,
    /// The most items (components, nets, points, packages, pins, zones or keys).
    pub max_items: usize,
}

impl Default for OdbTextLimits {
    fn default() -> OdbTextLimits {
        OdbTextLimits {
            max_bytes: 128 << 20,
            max_lines: 4_000_000,
            max_line_chars: 4096,
            max_items: 2_000_000,
        }
    }
}

/// The text of a file after the check of its size and of its coding.
pub(crate) fn guard<'a>(bytes: &'a [u8], limits: &OdbTextLimits) -> Result<&'a str, GbrError> {
    if bytes.len() > limits.max_bytes {
        return Err(GbrError::new(
            INPUT_TOO_LARGE,
            format!("the file has more than {} bytes", limits.max_bytes),
        ));
    }
    decode_text(bytes)
}

/// The check of the number of a line and of its length.
pub(crate) fn check_line(limits: &OdbTextLimits, no: usize, raw: &str) -> Result<(), GbrError> {
    if no > limits.max_lines {
        return Err(GbrError::at(
            LIMIT_EXCEEDED,
            no,
            format!("more than {} lines", limits.max_lines),
        ));
    }
    if raw.chars().count() > limits.max_line_chars {
        return Err(GbrError::at(
            LIMIT_EXCEEDED,
            no,
            format!("a line of more than {} characters", limits.max_line_chars),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_and_text_with_a_byte_order_mark_are_read() {
        assert_eq!(decode_text(b"UNITS=MM\n").unwrap(), "UNITS=MM\n");
        assert_eq!(
            decode_text(b"\xef\xbb\xbfUNITS=MM\n").unwrap(),
            "UNITS=MM\n"
        );
        assert_eq!(decode_text(b"").unwrap(), "");
    }

    #[test]
    fn what_is_not_utf8_text_is_refused_with_its_reason() {
        for (bytes, word) in [
            (&b"\x1f\x8b\x08\x00"[..], "gzip"),
            (&b"\x1f\x9d\x90"[..], ".Z"),
            (&b"PK\x03\x04"[..], "zip"),
            (&b"BZh91"[..], "compressed"),
            (&b"\xff\xfeU\x00"[..], "UTF-16"),
            (&b"\xfe\xff\x00U"[..], "UTF-16"),
            (&b"cell \xe9\n"[..], "UTF-8"),
            (&b"a\x00b"[..], "control"),
        ] {
            let e = decode_text(bytes).unwrap_err();
            assert_eq!(e.code, ODB_UNSUPPORTED);
            assert!(e.detail.contains(word), "{bytes:?}: {e}");
        }
        let mut tar = vec![b'a'; 300];
        tar[257..262].copy_from_slice(b"ustar");
        assert!(decode_text(&tar).unwrap_err().detail.contains("tar"));
    }
}
