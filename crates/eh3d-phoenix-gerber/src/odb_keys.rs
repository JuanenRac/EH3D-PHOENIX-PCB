// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_keys.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader of the `KEY=VALUE` files of an ODB++ job: the information of the job
//! (`misc/info`), the header of a step (`steps/<step>/stephdr`) and the list of attributes of a
//! layer (`steps/<step>/layers/<layer>/attrlist`).
//!
//! A line that is empty or starts with `#` is skipped. A block `NAME { ... }` (the repeats of a
//! step) is skipped with everything in it. Every other line must be `KEY=VALUE`; the key is
//! kept as it was written and is looked for in any case, the value is trimmed and may be empty.
//! The reader refuses with `PHOENIX-GBR-020` and the line a line that is not `KEY=VALUE`, a closing
//! brace with no block and a block that is not closed. A file over the limits is
//! `PHOENIX-GBR-002` or `PHOENIX-GBR-003`; text in another coding than UTF-8, compressed files and
//! files with a control character are refused as in the other readers of a job.

use crate::codes::{GbrError, ODB_UNSUPPORTED};
use crate::odb_text::{check_line, guard, OdbTextLimits};

/// The keys of a file, in the order of the file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OdbKeys {
    /// The keys and their values, as written.
    pub entries: Vec<(String, String)>,
}

impl OdbKeys {
    /// The value of a key (the last one when it is given twice), looked for in any case.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .rev()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
}

/// Reads a file of keys.
pub fn parse_keys(bytes: &[u8], limits: &OdbTextLimits) -> Result<OdbKeys, GbrError> {
    let text = guard(bytes, limits)?;
    let mut keys = OdbKeys::default();
    let mut depth = 0usize;
    for (index, raw) in text.lines().enumerate() {
        let no = index + 1;
        check_line(limits, no, raw)?;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.ends_with('{') {
            depth += 1;
        } else if line == "}" {
            if depth == 0 {
                return Err(GbrError::at(
                    ODB_UNSUPPORTED,
                    no,
                    "a closing brace with no block",
                ));
            }
            depth -= 1;
        } else if depth > 0 {
            continue;
        } else if let Some((key, value)) = line.split_once('=') {
            if keys.entries.len() >= limits.max_items {
                return Err(GbrError::at(
                    crate::codes::LIMIT_EXCEEDED,
                    no,
                    format!("more than {} keys", limits.max_items),
                ));
            }
            keys.entries
                .push((key.trim().to_owned(), value.trim().to_owned()));
        } else {
            return Err(GbrError::at(
                ODB_UNSUPPORTED,
                no,
                "a line that is not KEY=VALUE",
            ));
        }
    }
    if depth > 0 {
        return Err(GbrError::at(
            ODB_UNSUPPORTED,
            0,
            "a block is not closed before the end of the file",
        ));
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::{INPUT_TOO_LARGE, LIMIT_EXCEEDED};

    const INFO: &str = "JOB_NAME=job\nUNITS=MM\nODB_VERSION_MAJOR=8\n# a comment\n\n.flipped_of =\n.comment=two words = and more\n";

    fn parse(text: &str) -> Result<OdbKeys, GbrError> {
        parse_keys(text.as_bytes(), &OdbTextLimits::default())
    }

    #[test]
    fn the_keys_are_read_and_looked_for_in_any_case() {
        let k = parse(INFO).unwrap();
        assert_eq!(k.entries.len(), 5);
        assert_eq!(k.get("job_name"), Some("job"));
        assert_eq!(k.get("UNITS"), Some("MM"));
        assert_eq!(k.get(".flipped_of"), Some(""));
        assert_eq!(k.get(".comment"), Some("two words = and more"));
        assert_eq!(k.get("missing"), None);
        let twice = parse("A=1\nA=2\n").unwrap();
        assert_eq!(twice.get("a"), Some("2"));
    }

    #[test]
    fn a_block_is_skipped_with_what_is_in_it() {
        let k = parse("UNITS=INCH\nSTEP-REPEAT {\n  NAME=pcb\n  NX=2\n}\nX_DATUM=1.5\n").unwrap();
        assert_eq!(k.entries.len(), 2);
        assert_eq!(k.get("X_DATUM"), Some("1.5"));
        assert_eq!(k.get("NX"), None);
    }

    #[test]
    fn what_is_not_key_value_is_refused_with_its_line() {
        for (text, line, word) in [
            ("UNITS=MM\njust words\n", 2, "KEY=VALUE"),
            ("}\n", 1, "closing"),
            ("A {\nB=1\n", 0, "not closed"),
        ] {
            let e = parse(text).unwrap_err();
            assert_eq!(e.code, ODB_UNSUPPORTED, "{text}");
            assert_eq!(e.line, line, "{text}: {e}");
            assert!(e.detail.contains(word), "{text}: {e}");
        }
        for bytes in [
            &b"\x1f\x8b\x08"[..],
            &b"\xff\xfeA\x00"[..],
            &b"A=\xe9\n"[..],
        ] {
            let e = parse_keys(bytes, &OdbTextLimits::default()).unwrap_err();
            assert_eq!(e.code, ODB_UNSUPPORTED);
        }
    }

    #[test]
    fn the_limits_are_kept() {
        let small = |f: fn(&mut OdbTextLimits)| {
            let mut l = OdbTextLimits::default();
            f(&mut l);
            parse_keys(INFO.as_bytes(), &l).unwrap_err().code
        };
        assert_eq!(small(|l| l.max_bytes = 10), INPUT_TOO_LARGE);
        assert_eq!(small(|l| l.max_lines = 2), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_line_chars = 8), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_items = 2), LIMIT_EXCEEDED);
    }
}
