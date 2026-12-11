// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/settings.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The limits of the reader as a settings text, `config/altium.cfg`: one `key = value` on each
//! line, blank lines and lines that start with `#` are ignored, a missing key keeps its default
//! and an unknown key is refused with its line number.

use crate::codes::{AltiumError, INVALID_SETTINGS};
use crate::Limits;

fn bad(line: usize, reason: impl std::fmt::Display) -> AltiumError {
    AltiumError::new(INVALID_SETTINGS, format!("line {line}: {reason}"))
}

fn whole(value: &str, line: usize, key: &str) -> Result<u64, AltiumError> {
    let parsed: u64 = value
        .parse()
        .map_err(|_| bad(line, format!("{key}: not a whole number")))?;
    if parsed == 0 {
        return Err(bad(line, format!("{key}: must be above zero")));
    }
    Ok(parsed)
}

fn count(value: &str, line: usize, key: &str) -> Result<usize, AltiumError> {
    usize::try_from(whole(value, line, key)?).map_err(|_| bad(line, format!("{key}: too large")))
}

impl Limits {
    /// Reads the limits from a settings text.
    pub fn parse(text: &str) -> Result<Limits, AltiumError> {
        let mut limits = Limits::default();
        for (index, raw) in text.lines().enumerate() {
            let line = index + 1;
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let (key, value) = trimmed
                .split_once('=')
                .ok_or_else(|| bad(line, "expected key = value"))?;
            let (key, value) = (key.trim(), value.trim());
            match key {
                "max_file_bytes" => limits.max_file_bytes = count(value, line, key)?,
                "max_stream_bytes" => limits.max_stream_bytes = count(value, line, key)?,
                "max_entries" => limits.max_entries = count(value, line, key)?,
                "max_objects" => limits.max_objects = count(value, line, key)?,
                "max_points" => limits.max_points = count(value, line, key)?,
                "max_crossing_tests" => limits.max_crossing_tests = whole(value, line, key)?,
                _ => return Err(bad(line, format!("unknown key {key}"))),
            }
        }
        Ok(limits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_settings_text_is_the_default() {
        let text = include_str!("../../../config/altium.cfg");
        assert_eq!(Limits::parse(text), Ok(Limits::default()));
    }

    #[test]
    fn a_key_overrides_its_default_and_the_rest_stay() {
        let l = Limits::parse("# note\n\nmax_file_bytes = 1000\nmax_objects=5\n").unwrap();
        assert_eq!((l.max_file_bytes, l.max_objects), (1000, 5));
        assert_eq!(l.max_points, Limits::default().max_points);
        assert_eq!(Limits::parse(""), Ok(Limits::default()));
    }

    #[test]
    fn every_key_is_read() {
        let l = Limits::parse(
            "max_file_bytes = 1\nmax_stream_bytes = 2\nmax_entries = 3\nmax_objects = 4\nmax_points = 5\nmax_crossing_tests = 6\n",
        )
        .unwrap();
        assert_eq!(
            (
                l.max_file_bytes,
                l.max_stream_bytes,
                l.max_entries,
                l.max_objects,
                l.max_points,
                l.max_crossing_tests
            ),
            (1, 2, 3, 4, 5, 6)
        );
    }

    #[test]
    fn bad_lines_are_refused_with_their_code_and_line() {
        for (text, line) in [
            ("max_objects\n", "line 1:"),
            ("# a\nmax_objects = 0\n", "line 2:"),
            ("\n\nmax_objects = many\n", "line 3:"),
            ("max_objects = -4\n", "line 1:"),
            ("max_file_bytes = 9\nno_such_key = 1\n", "line 2:"),
        ] {
            let e = Limits::parse(text).unwrap_err();
            assert_eq!(e.code, INVALID_SETTINGS, "{text}");
            assert!(e.detail.starts_with(line), "{text}: {}", e.detail);
        }
    }
}
