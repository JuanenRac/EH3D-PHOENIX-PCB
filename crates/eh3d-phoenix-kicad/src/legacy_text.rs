// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_text.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the readers of the older text formats of KiCad that only report share: the strict decoding
//! of the text, the reading of a file line by line with a limit on the length of a line, the
//! splitting of a line into words with quotes and escapes, and the list of findings with its
//! limit.
//!
//! The text of these files must be UTF-8: a byte order mark is taken off, UTF-16 (with or without
//! a mark) and any other coding are refused with `PHOENIX-KICAD-012`, and so is a file with a NUL
//! byte. Nothing is replaced and nothing is guessed.

use std::collections::BTreeMap;

use crate::error::KicadError;
use crate::settings::KicadSettings;

/// How many different names of lines that are not known are kept apart; the rest are counted
/// together, so that a hostile file cannot make the list grow without end.
const MAX_IGNORED_NAMES: usize = 200;

/// The text of a file, strictly: the size is checked against `max_file_bytes`, a UTF-8 byte order
/// mark is taken off, and a UTF-16 mark, a NUL byte or a byte that is not UTF-8 refuses the file.
pub(crate) fn strict_text<'a>(
    bytes: &'a [u8],
    settings: &KicadSettings,
) -> Result<&'a str, KicadError> {
    if bytes.len() as u64 > settings.max_file_bytes {
        return Err(KicadError::Limit {
            what: "the size of the file in bytes".to_owned(),
            value: bytes.len() as u64,
            limit: settings.max_file_bytes,
            line: 0,
            column: 0,
        });
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return Err(KicadError::Encoding {
            reason: "the file is UTF-16 text, which is not accepted; save it as UTF-8".to_owned(),
        });
    }
    if let Some(at) = bytes.iter().position(|b| *b == 0) {
        return Err(KicadError::Encoding {
            reason: format!(
                "a NUL byte at offset {at}: UTF-16 text without a mark or a binary file is not accepted"
            ),
        });
    }
    std::str::from_utf8(bytes).map_err(|e| KicadError::Encoding {
        reason: format!(
            "the text is not UTF-8 (invalid byte at offset {}); Latin-1 and other codings are not accepted",
            e.valid_up_to()
        ),
    })
}

/// The lines of a text, one at a time, with their numbers (from 1) and the limit on their length.
/// No list of all the lines is built, so a file of newlines costs no memory.
pub(crate) struct LineReader<'a> {
    rest: Option<&'a str>,
    line: usize,
    max_bytes: usize,
}

impl<'a> LineReader<'a> {
    pub(crate) fn new(text: &'a str, settings: &KicadSettings) -> LineReader<'a> {
        LineReader {
            rest: Some(text),
            line: 0,
            max_bytes: settings.legacy_max_line_bytes,
        }
    }

    /// The number of the line read last (0 before the first).
    pub(crate) fn line_number(&self) -> usize {
        self.line
    }

    /// The next line without its end of line, or `None` at the end of the text; a line longer than
    /// the limit is an error.
    pub(crate) fn next_line(&mut self) -> Result<Option<(usize, &'a str)>, KicadError> {
        let Some(text) = self.rest else {
            return Ok(None);
        };
        let line = match text.find('\n') {
            Some(i) => {
                self.rest = Some(&text[i + 1..]);
                &text[..i]
            }
            None => {
                self.rest = None;
                text
            }
        };
        self.line += 1;
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.len() > self.max_bytes {
            return Err(KicadError::Limit {
                what: "the length of a line in bytes".to_owned(),
                value: line.len() as u64,
                limit: self.max_bytes as u64,
                line: self.line,
                column: 0,
            });
        }
        Ok(Some((self.line, line)))
    }
}

/// The words of a line. A double quote opens a text that runs to the next quote (inside a word as
/// well: `Path="/a b"` is the word `Path=/a b`); in a text a backslash takes the next character
/// as it is, so `\"` is a quote and `\\` a backslash. An empty pair of quotes is an empty word.
pub(crate) fn tokens(line: &str) -> Result<Vec<String>, &'static str> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            in_word = true;
            loop {
                match chars.next() {
                    None => return Err("a quoted text is not closed"),
                    Some('"') => break,
                    Some('\\') => match chars.next() {
                        Some(next) => current.push(next),
                        None => return Err("a quoted text is not closed"),
                    },
                    Some(other) => current.push(other),
                }
            }
        } else if c.is_whitespace() {
            if in_word {
                out.push(std::mem::take(&mut current));
                in_word = false;
            }
        } else {
            in_word = true;
            current.push(c);
        }
    }
    if in_word {
        out.push(current);
    }
    Ok(out)
}

/// A whole number of a file, inside the range of an `i32` (every coordinate of these formats is).
pub(crate) fn int(text: &str) -> Option<i64> {
    text.parse::<i32>().ok().map(i64::from)
}

/// A count of a file: a whole number that is not negative.
pub(crate) fn count(text: &str) -> Option<u32> {
    text.parse::<u32>().ok()
}

/// The text of a label or a comment: `\n` is a new line and `\\` a backslash; any other escape is
/// kept as written.
pub(crate) fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The findings of a file (up to `max_diagnostics`) and the lines that were not known, by name.
#[derive(Debug, Default)]
pub(crate) struct Notes {
    max: usize,
    pub(crate) findings: Vec<KicadError>,
    pub(crate) suppressed: usize,
    pub(crate) ignored: BTreeMap<String, usize>,
}

impl Notes {
    pub(crate) fn new(settings: &KicadSettings) -> Notes {
        Notes {
            max: settings.max_diagnostics,
            ..Notes::default()
        }
    }

    /// A finding; past the limit it is only counted.
    pub(crate) fn add(&mut self, error: KicadError) {
        if self.findings.len() < self.max {
            self.findings.push(error);
        } else {
            self.suppressed += 1;
        }
    }

    /// A value that cannot be used.
    pub(crate) fn invalid(&mut self, line: usize, what: &str, reason: &str) {
        self.add(KicadError::InvalidValue {
            line,
            column: 1,
            what: what.to_owned(),
            reason: reason.to_owned(),
        });
    }

    /// A line or a record that is not known: counted under its name, never skipped quietly.
    pub(crate) fn ignore(&mut self, name: &str) {
        let name: String = name.chars().take(40).collect();
        let key = if self.ignored.contains_key(&name) || self.ignored.len() < MAX_IGNORED_NAMES {
            name
        } else {
            "(other)".to_owned()
        };
        *self.ignored.entry(key).or_insert(0) += 1;
    }
}

/// A limit of the settings that a count has passed.
pub(crate) fn over(what: &str, value: usize, limit: usize, line: usize) -> KicadError {
    KicadError::Limit {
        what: what.to_owned(),
        value: value as u64,
        limit: limit as u64,
        line,
        column: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> KicadSettings {
        KicadSettings::default()
    }

    #[test]
    fn a_byte_order_mark_is_taken_off_and_plain_text_passes() {
        assert_eq!(strict_text(b"abc\n", &settings()).unwrap(), "abc\n");
        assert_eq!(strict_text(b"\xEF\xBB\xBFabc", &settings()).unwrap(), "abc");
        assert_eq!(strict_text(b"", &settings()).unwrap(), "");
        assert_eq!(
            strict_text("caf\u{e9} \u{65e5}".as_bytes(), &settings()).unwrap(),
            "caf\u{e9} \u{65e5}"
        );
    }

    #[test]
    fn utf16_latin1_and_nul_are_refused_with_the_encoding_code() {
        let utf16le = [0xFF, 0xFE, b'a', 0];
        let utf16be = [0xFE, 0xFF, 0, b'a'];
        let unmarked = [b'a', 0, b'b', 0];
        let latin1 = b"caf\xE9";
        for bytes in [&utf16le[..], &utf16be[..], &unmarked[..], &latin1[..]] {
            let e = strict_text(bytes, &settings()).unwrap_err();
            assert_eq!(e.code(), "PHOENIX-KICAD-012", "{bytes:?}");
        }
        // a mark of UTF-8 followed by UTF-16 is still refused
        let mixed = [0xEF, 0xBB, 0xBF, 0xFF, 0xFE, b'a', 0];
        assert_eq!(
            strict_text(&mixed, &settings()).unwrap_err().code(),
            "PHOENIX-KICAD-012"
        );
    }

    #[test]
    fn a_file_over_the_size_limit_is_refused() {
        let small = KicadSettings {
            max_file_bytes: 4,
            ..KicadSettings::default()
        };
        assert!(strict_text(b"1234", &small).is_ok());
        let e = strict_text(b"12345", &small).unwrap_err();
        assert_eq!(e.code(), "PHOENIX-KICAD-002");
    }

    #[test]
    fn the_lines_are_numbered_and_cr_is_taken_off() {
        let text = "a\r\nb\n\nc";
        let mut r = LineReader::new(text, &settings());
        let mut seen = Vec::new();
        while let Some((n, l)) = r.next_line().unwrap() {
            seen.push((n, l.to_owned()));
        }
        assert_eq!(
            seen,
            vec![
                (1, "a".to_owned()),
                (2, "b".to_owned()),
                (3, String::new()),
                (4, "c".to_owned())
            ]
        );
        assert_eq!(r.line_number(), 4);
        assert!(r.next_line().unwrap().is_none());
    }

    #[test]
    fn a_line_over_the_limit_is_an_error_with_its_number() {
        let small = KicadSettings {
            legacy_max_line_bytes: 5,
            ..KicadSettings::default()
        };
        let mut r = LineReader::new("abcde\nabcdef\n", &small);
        assert!(r.next_line().unwrap().is_some());
        match r.next_line() {
            Err(KicadError::Limit {
                line, value, limit, ..
            }) => assert_eq!((line, value, limit), (2, 6, 5)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_words_follow_quotes_and_escapes() {
        assert_eq!(tokens("F 0 \"R 1\" H").unwrap(), vec!["F", "0", "R 1", "H"]);
        assert_eq!(tokens("a \"\" b").unwrap(), vec!["a", "", "b"]);
        assert_eq!(
            tokens(r#"F 1 "say \"hi\" \\ now" 50"#).unwrap(),
            vec!["F", "1", "say \"hi\" \\ now", "50"]
        );
        assert_eq!(
            tokens(r#"AR Path="/a b/c" Ref="U1""#).unwrap(),
            vec!["AR", "Path=/a b/c", "Ref=U1"]
        );
        assert!(tokens("").unwrap().is_empty());
        assert!(tokens("   \t ").unwrap().is_empty());
        assert!(tokens("F \"open").is_err());
        assert!(tokens("F \"open\\").is_err());
    }

    #[test]
    fn the_numbers_are_bounded() {
        assert_eq!(int("-12"), Some(-12));
        assert_eq!(int("2147483647"), Some(2_147_483_647));
        assert_eq!(int("2147483648"), None);
        assert_eq!(int("1.5"), None);
        assert_eq!(int(""), None);
        assert_eq!(count("7"), Some(7));
        assert_eq!(count("-1"), None);
    }

    #[test]
    fn the_escapes_of_a_label_are_resolved() {
        assert_eq!(unescape("a\\nb"), "a\nb");
        assert_eq!(unescape("a\\\\b"), "a\\b");
        assert_eq!(unescape("a\\qb"), "a\\qb");
        assert_eq!(unescape("end\\"), "end\\");
    }

    #[test]
    fn the_findings_and_the_unknown_names_are_limited() {
        let small = KicadSettings {
            max_diagnostics: 2,
            ..KicadSettings::default()
        };
        let mut notes = Notes::new(&small);
        for line in 1..=5 {
            notes.invalid(line, "x", "y");
        }
        assert_eq!(notes.findings.len(), 2);
        assert_eq!(notes.suppressed, 3);
        for n in 0..(MAX_IGNORED_NAMES + 50) {
            notes.ignore(&format!("name{n}"));
        }
        assert_eq!(notes.ignored.len(), MAX_IGNORED_NAMES + 1);
        assert_eq!(notes.ignored["(other)"], 50);
        notes.ignore("name0");
        assert_eq!(notes.ignored["name0"], 2);
    }
}
