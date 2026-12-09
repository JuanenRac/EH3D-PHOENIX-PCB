// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The older text formats of KiCad (version 5 and before), which are not s-expressions and which
//! the readers of this crate do not read.
//!
//! KiCad 4 and 5 wrote boards (`.brd`), schematics (`.sch`), symbol libraries (`.lib` and `.dcm`),
//! footprint libraries (`.mod`), projects (`.pro`), netlists (`.net`) and footprint assignments
//! (`.cmp`) in line-based text of their own. Reading one of them as an s-expression gave a syntax
//! error that said nothing about the cause. This module finds them from their first bytes, so that
//! the readers can refuse them with one clear finding (`PHOENIX-KICAD-018`) that names the kind of
//! file and says how to get one the readers can read. Nothing here reads past the first lines of a
//! file, and nothing is guessed: a file that matches none of the markers is left to the readers.

use crate::error::KicadError;
use crate::settings::KicadSettings;

/// A kind of file of the older formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LegacyKind {
    /// A board of KiCad 4 and before: `PCBNEW-BOARD`.
    Board,
    /// A schematic sheet of KiCad 5 and before: `EESchema Schematic File Version`.
    Schematic,
    /// A symbol library of KiCad 5 and before: `EESchema-LIBRARY Version`.
    SymbolLibrary,
    /// The descriptions of a symbol library of KiCad 5 and before: `EESchema-DOCLIB`.
    SymbolDocs,
    /// A library of footprints of KiCad 5 and before: `PCBNEW-LibModule-V`.
    FootprintLibrary,
    /// A project of KiCad 5 and before: lines `update=` and `version=`.
    Project,
    /// A netlist, the old text one or the s-expression one: `# EESchema Netlist Version` or
    /// `(export`.
    Netlist,
    /// The footprint assignments of the old CvPcb: `Cmp-Mod V01`.
    Assignment,
}

/// Every kind, in the order of the documentation.
pub const ALL: [LegacyKind; 8] = [
    LegacyKind::Board,
    LegacyKind::Schematic,
    LegacyKind::SymbolLibrary,
    LegacyKind::SymbolDocs,
    LegacyKind::FootprintLibrary,
    LegacyKind::Project,
    LegacyKind::Netlist,
    LegacyKind::Assignment,
];

/// How many bytes at the start of a file are looked at.
pub const HEAD_BYTES: usize = 4096;

impl LegacyKind {
    /// Whether this crate has a reader for the kind. A readable kind is read only when the
    /// setting `legacy_formats` is on; the others are always refused.
    pub fn readable(self) -> bool {
        matches!(
            self,
            LegacyKind::FootprintLibrary | LegacyKind::SymbolLibrary | LegacyKind::SymbolDocs
        )
    }

    /// What the file is, as the finding says it.
    pub fn name(self) -> &'static str {
        match self {
            LegacyKind::Board => "a board of KiCad 4 or older (.brd)",
            LegacyKind::Schematic => "a schematic of KiCad 5 or older (.sch)",
            LegacyKind::SymbolLibrary => "a symbol library of KiCad 5 or older (.lib)",
            LegacyKind::SymbolDocs => {
                "the descriptions of a symbol library of KiCad 5 or older (.dcm)"
            }
            LegacyKind::FootprintLibrary => "a footprint library of KiCad 5 or older (.mod)",
            LegacyKind::Project => "a project of KiCad 5 or older (.pro)",
            LegacyKind::Netlist => "a netlist (.net)",
            LegacyKind::Assignment => "the footprint assignments of CvPcb (.cmp)",
        }
    }

    /// What to do to get a file the readers can read.
    pub fn hint(self) -> &'static str {
        match self {
            LegacyKind::Board => {
                "open it in KiCad 6 or later and save it, then read the .kicad_pcb file it writes"
            }
            LegacyKind::Schematic => {
                "open it in KiCad 6 or later and save it, then read the .kicad_sch file it writes"
            }
            LegacyKind::SymbolLibrary => {
                "open it in KiCad 6 or later and migrate the library, then read the .kicad_sym file it writes"
            }
            LegacyKind::FootprintLibrary => {
                "open it in KiCad 6 or later and migrate the library, then read the .kicad_mod files it writes"
            }
            LegacyKind::Project => {
                "open it in KiCad 6 or later and save it, then read the .kicad_pro file it writes"
            }
            LegacyKind::SymbolDocs | LegacyKind::Netlist | LegacyKind::Assignment => {
                "it holds no drawing and is not read; read the schematic or the board it belongs to"
            }
        }
    }
}

/// The refusal of a file of an older format by a reader that does not read it as such: for a
/// kind that has a reader it says how to turn the reader on, or that the file is read as what it
/// is and not as a single file of a current kind.
pub(crate) fn refusal(kind: LegacyKind, settings: &KicadSettings) -> KicadError {
    let hint = if !kind.readable() {
        kind.hint().to_owned()
    } else if settings.legacy_formats {
        format!(
            "{}; it is read as what it is, by the reader of its own kind, not as a file of a current kind",
            kind.hint()
        )
    } else {
        format!(
            "{}; or set `legacy_formats = 1` in the settings to read it as it is",
            kind.hint()
        )
    };
    KicadError::LegacyFormat {
        kind: kind.name().to_owned(),
        hint,
    }
}

fn skip_blank(head: &[u8]) -> &[u8] {
    let head = head.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(head);
    let start = head
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(head.len());
    &head[start..]
}

fn has_line_start(head: &[u8], needle: &[u8]) -> bool {
    head.split(|b| *b == b'\n')
        .any(|line| line.strip_suffix(b"\r").unwrap_or(line).starts_with(needle))
}

/// The older format a file is in, from its first bytes, or `None` when it is none of them (a
/// current file, another format or no format at all).
pub fn detect_legacy(head: &[u8]) -> Option<LegacyKind> {
    let head = &head[..head.len().min(HEAD_BYTES)];
    let rest = skip_blank(head);
    let starts = |marker: &[u8]| rest.starts_with(marker);
    if starts(b"PCBNEW-BOARD") {
        return Some(LegacyKind::Board);
    }
    if starts(b"PCBNEW-LibModule-V") {
        return Some(LegacyKind::FootprintLibrary);
    }
    if starts(b"EESchema Schematic File Version") {
        return Some(LegacyKind::Schematic);
    }
    if starts(b"EESchema-LIBRARY Version") {
        return Some(LegacyKind::SymbolLibrary);
    }
    if starts(b"EESchema-DOCLIB") {
        return Some(LegacyKind::SymbolDocs);
    }
    if starts(b"# EESchema Netlist Version") {
        return Some(LegacyKind::Netlist);
    }
    if starts(b"Cmp-Mod V") {
        return Some(LegacyKind::Assignment);
    }
    if starts(b"update=") && has_line_start(rest, b"version=") {
        return Some(LegacyKind::Project);
    }
    if let Some(after) = rest.strip_prefix(b"(") {
        let after = skip_blank(after);
        let word_end = after
            .iter()
            .position(|b| b.is_ascii_whitespace() || *b == b'(' || *b == b')')
            .unwrap_or(after.len());
        if &after[..word_end] == b"export" {
            return Some(LegacyKind::Netlist);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARKERS: [(&str, LegacyKind); 9] = [
        (
            "PCBNEW-BOARD Version 1 date 01/01/2000\n",
            LegacyKind::Board,
        ),
        (
            "PCBNEW-LibModule-V1  01/01/2000\n",
            LegacyKind::FootprintLibrary,
        ),
        (
            "EESchema Schematic File Version 4\nEELAYER 30 0\n",
            LegacyKind::Schematic,
        ),
        (
            "EESchema-LIBRARY Version 2.4\n#encoding utf-8\n",
            LegacyKind::SymbolLibrary,
        ),
        ("EESchema-DOCLIB  Version 2.0\n", LegacyKind::SymbolDocs),
        ("# EESchema Netlist Version 1.1\n(\n", LegacyKind::Netlist),
        ("(export (version D)\n  (design)\n)", LegacyKind::Netlist),
        ("Cmp-Mod V01 Created by CvPcb\n", LegacyKind::Assignment),
        (
            "update=Mon 01 Jan 2000\nversion=1\nlast_client=kicad\n",
            LegacyKind::Project,
        ),
    ];

    #[test]
    fn every_older_format_is_found_from_its_first_line() {
        for (text, kind) in MARKERS {
            assert_eq!(detect_legacy(text.as_bytes()), Some(kind), "{text:?}");
        }
        let found: std::collections::BTreeSet<LegacyKind> =
            MARKERS.iter().map(|(_, k)| *k).collect();
        assert_eq!(found.len(), ALL.len());
    }

    #[test]
    fn a_byte_order_mark_blank_lines_and_crlf_do_not_hide_the_format() {
        for (text, kind) in MARKERS {
            let with_bom = format!("\u{feff}\r\n\r\n  {}", text.replace('\n', "\r\n"));
            assert_eq!(detect_legacy(with_bom.as_bytes()), Some(kind), "{text:?}");
        }
        assert_eq!(
            detect_legacy(b"( export (version D))"),
            Some(LegacyKind::Netlist)
        );
    }

    #[test]
    fn the_current_formats_and_other_files_are_not_older_formats() {
        for text in [
            "(kicad_pcb (version 20221018))",
            "(kicad_sch (version 20230121))",
            "(kicad_symbol_lib (version 20220914))",
            "(footprint \"A\" (version 20221018))",
            "(module A (layer F.Cu))",
            "{\"meta\": {\"version\": 1}}",
            "<?xml version=\"1.0\"?><eagle version=\"9.6.2\"/>",
            "(exported_thing)",
            "(export_not (version D))",
            "update=",
            "update=Mon\nnothing=here\n",
            "pcbnew-board",
            "PCBNEW",
            "EESchema",
            "# EESchema",
            "hello",
            "",
            "   ",
            "(",
        ] {
            assert_eq!(detect_legacy(text.as_bytes()), None, "{text:?}");
        }
    }

    #[test]
    fn a_marker_later_in_the_file_is_not_a_marker() {
        for (text, _) in MARKERS {
            let later = format!("(kicad_pcb (version 20221018))\n{text}");
            assert_eq!(detect_legacy(later.as_bytes()), None, "{text:?}");
            let comment = format!("; {text}");
            assert_eq!(detect_legacy(comment.as_bytes()), None, "{text:?}");
        }
    }

    #[test]
    fn a_marker_cut_short_is_not_a_marker() {
        for (text, _) in MARKERS {
            let first_line = text.lines().next().unwrap_or("");
            let marker = first_line.split_whitespace().next().unwrap_or("");
            for cut in 0..marker.len().saturating_sub(1) {
                let part = &marker.as_bytes()[..cut];
                assert_eq!(detect_legacy(part), None, "{part:?}");
            }
        }
    }

    #[test]
    fn the_names_and_hints_are_filled_and_all_different() {
        let names: std::collections::BTreeSet<&str> = ALL.iter().map(|k| k.name()).collect();
        assert_eq!(names.len(), ALL.len());
        for kind in ALL {
            assert!(!kind.name().is_empty());
            assert!(!kind.hint().is_empty());
            assert!(kind.name().is_ascii() && kind.hint().is_ascii());
        }
    }

    /// A small generator with a fixed seed, so that the tests below repeat.
    struct Xorshift(u64);

    impl Xorshift {
        fn step(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
    }

    #[test]
    fn hostile_bytes_never_panic_and_are_never_an_older_format_by_chance() {
        let mut rng = Xorshift(0x9E37_79B9_7F4A_7C15);
        for _ in 0..4000 {
            let len = (rng.step() % 200) as usize;
            let bytes: Vec<u8> = (0..len).map(|_| (rng.step() >> 24) as u8).collect();
            // random bytes hit a marker only by an astronomical chance
            assert_eq!(detect_legacy(&bytes), None);
        }
        // a marker with random damage: either it is still found (damage after the marker) or not,
        // and it never panics
        for (text, kind) in MARKERS {
            for _ in 0..300 {
                let mut bytes = text.as_bytes().to_vec();
                let at = (rng.step() as usize) % bytes.len();
                bytes[at] = (rng.step() >> 16) as u8;
                if let Some(found) = detect_legacy(&bytes) {
                    assert_eq!(found, kind, "{bytes:?}");
                }
            }
        }
        // a very large head is only looked at up to the limit
        let mut big = vec![b' '; HEAD_BYTES * 2];
        big.extend_from_slice(b"PCBNEW-BOARD");
        assert_eq!(detect_legacy(&big), None);
    }
}
