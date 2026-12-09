// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_brd.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A check of the boards of KiCad 4 and 5 that are not s-expressions (`.brd`, first line
//! `PCBNEW-BOARD Version 1 date ...`). The board is not read into the model: the file is only
//! checked and counted, to say what it is and whether it is whole.
//!
//! The file is made of blocks, `$GENERAL` ... `$EndGENERAL`, `$SHEETDESCR`, `$SETUP`,
//! `$EQUIPOT` (one for each net), `$NCLASS`, `$MODULE` (one for each footprint, with `$PAD`
//! blocks inside), `$TEXTPCB`, `$DRAWSEGMENT`, `$TRACK` (the records `Po`: a track or a via),
//! `$ZONE` and others, and it ends with the line `$EndBOARD`. The check finds the header, the
//! version and the date, and walks the blocks: each `$End` line must close the block that is
//! open (without regard to the case of the letters, because the older files write `$endXXX` for
//! some blocks), the nesting is limited (`max_depth`), a block that is not closed or a file
//! without `$EndBOARD` is a truncated file, and the blocks are counted by name. From `$GENERAL`
//! it takes the number of layers and the counts the file declares (`Nmodule`, `Nnets`, `Ntrack`,
//! `Ndraw`, `Nzone`); [`LegacyBoardCheck::count_differences`] says which of them differ from what
//! was found, without calling it a finding, because the files of the older program do not always
//! agree with their own counts.
//!
//! The number of blocks and of track records is limited (`max_items`), and so are the length of
//! a line (`legacy_max_line_bytes`) and the size of the file; the text must be UTF-8.

use std::collections::BTreeMap;

use crate::error::KicadError;
use crate::legacy_text::{count, over, strict_text, tokens, LineReader, Notes};
use crate::settings::KicadSettings;

/// How many different names of blocks are counted apart; the rest are counted together.
const MAX_BLOCK_NAMES: usize = 100;

/// The counts that `$GENERAL` declares and that are kept.
const DECLARED_KEYS: [&str; 5] = ["Nmodule", "Nnets", "Ntrack", "Ndraw", "Nzone"];

/// The declared counts that are compared with the blocks found: the footprints and the nets.
/// (`Ntrack` is compared with the track records; `Ndraw` counts all the drawings, not only the
/// `$DRAWSEGMENT` blocks, and `Nzone` counts filled zones, so they are kept and not compared.)
const COMPARED: [(&str, &str); 2] = [("Nmodule", "MODULE"), ("Nnets", "EQUIPOT")];

/// What the check of a board of KiCad 5 or older found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LegacyBoardCheck {
    /// The version after `Version` in the first line (`1`).
    pub version: String,
    /// The date the first line gives, as written.
    pub date: String,
    /// The number of layers (`LayerCount` of `$GENERAL`), when the file says.
    pub layer_count: Option<u32>,
    /// The counts that `$GENERAL` declares, by the name the file gives them.
    pub declared: BTreeMap<String, u64>,
    /// How many blocks of each name there are (the names in capitals).
    pub blocks: BTreeMap<String, usize>,
    /// The records `Po` of the `$TRACK` blocks (tracks and vias).
    pub track_records: usize,
    /// The deepest nesting of blocks.
    pub depth: usize,
    /// What was wrong in the file, in order.
    pub findings: Vec<KicadError>,
    /// The findings that were not listed because of `max_diagnostics`.
    pub suppressed: usize,
}

impl LegacyBoardCheck {
    /// How many blocks of a name there are.
    pub fn block_count(&self, name: &str) -> usize {
        self.blocks.get(name).copied().unwrap_or(0)
    }

    /// The footprints (`$MODULE` blocks).
    pub fn modules(&self) -> usize {
        self.block_count("MODULE")
    }

    /// The nets (`$EQUIPOT` blocks).
    pub fn nets(&self) -> usize {
        self.block_count("EQUIPOT")
    }

    /// The counts that the file declares and that differ from what was found: the name, the
    /// declared value and the value found.
    pub fn count_differences(&self) -> Vec<(String, u64, u64)> {
        let mut out = Vec::new();
        for (key, block) in COMPARED {
            if let Some(declared) = self.declared.get(key) {
                let found = self.block_count(block) as u64;
                if *declared != found {
                    out.push((key.to_owned(), *declared, found));
                }
            }
        }
        if let Some(declared) = self.declared.get("Ntrack") {
            let found = self.track_records as u64;
            if *declared != found {
                out.push(("Ntrack".to_owned(), *declared, found));
            }
        }
        out
    }
}

/// Checks a board of KiCad 5 or older.
pub fn check_legacy_board(
    bytes: &[u8],
    settings: &KicadSettings,
) -> Result<LegacyBoardCheck, KicadError> {
    let text = strict_text(bytes, settings)?;
    let mut reader = LineReader::new(text, settings);
    let header = loop {
        match reader.next_line()? {
            None => break "",
            Some((_, l)) if l.trim().is_empty() => {}
            Some((_, l)) => break l.trim(),
        }
    };
    let head = tokens(header).unwrap_or_default();
    if head.first().map(String::as_str) != Some("PCBNEW-BOARD") {
        return Err(KicadError::NotKicad {
            expected: "a board of KiCad 5 or older (PCBNEW-BOARD)".to_owned(),
            found: "a file that does not start with it".to_owned(),
        });
    }
    let (Some("Version"), Some(version)) = (head.get(1).map(String::as_str), head.get(2)) else {
        return Err(KicadError::NotKicad {
            expected: "a board of KiCad 5 or older (PCBNEW-BOARD Version N)".to_owned(),
            found: "a header with no version".to_owned(),
        });
    };
    let mut notes = Notes::new(settings);
    if version != "1" {
        notes.add(KicadError::Version {
            found: version.chars().take(20).collect(),
            detail: "the version that the tests cover is 1; the file is checked as it is"
                .to_owned(),
        });
    }
    let mut out = LegacyBoardCheck {
        version: version.chars().take(20).collect(),
        date: head
            .iter()
            .skip(3)
            .skip_while(|w| w.as_str() != "date")
            .skip(1)
            .cloned()
            .collect::<Vec<String>>()
            .join(" ")
            .chars()
            .take(100)
            .collect(),
        ..LegacyBoardCheck::default()
    };
    let mut stack: Vec<String> = Vec::new();
    let mut total = 0usize;
    let mut ended = false;
    while let Some((n, raw)) = reader.next_line()? {
        if raw.trim().is_empty() {
            continue;
        }
        if !raw.starts_with('$') {
            match stack.last().map(String::as_str) {
                Some("GENERAL") => {
                    let w = tokens(raw).unwrap_or_default();
                    let key = w.first().map(String::as_str).unwrap_or("");
                    if key == "LayerCount" {
                        match w.get(1).and_then(|v| count(v)) {
                            Some(v) => out.layer_count = Some(v),
                            None => notes.invalid(n, "LayerCount", "not a whole number"),
                        }
                    } else if DECLARED_KEYS.contains(&key) {
                        match w.get(1).and_then(|v| v.parse::<u64>().ok()) {
                            Some(v) => {
                                out.declared.insert(key.to_owned(), v);
                            }
                            None => notes.invalid(n, key, "not a whole number"),
                        }
                    }
                }
                Some("TRACK") if raw.starts_with("Po ") => {
                    out.track_records += 1;
                    if out.track_records > settings.max_items {
                        return Err(over(
                            "the number of track records",
                            out.track_records,
                            settings.max_items,
                            n,
                        ));
                    }
                }
                _ => {}
            }
            continue;
        }
        let word = raw.split_whitespace().next().unwrap_or("$");
        let name = &word[1..];
        let upper: String = name.to_ascii_uppercase().chars().take(40).collect();
        if name
            .as_bytes()
            .get(..3)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"end"))
        {
            let closed = upper[3..].to_owned();
            if closed == "BOARD" {
                ended = true;
                break;
            }
            match stack.pop() {
                Some(top) if top == closed => {}
                Some(top) => {
                    return Err(KicadError::Syntax {
                        line: n,
                        column: 1,
                        reason: format!(
                            "`{}` does not close `${}`",
                            word.chars().take(40).collect::<String>(),
                            top
                        ),
                    })
                }
                None => {
                    return Err(KicadError::Syntax {
                        line: n,
                        column: 1,
                        reason: format!(
                            "`{}` closes no block",
                            word.chars().take(40).collect::<String>()
                        ),
                    })
                }
            }
        } else {
            if upper.is_empty() {
                notes.invalid(n, "block", "a line that is only `$`");
                continue;
            }
            if stack.len() >= settings.max_depth {
                return Err(over(
                    "the nesting of blocks",
                    stack.len() + 1,
                    settings.max_depth,
                    n,
                ));
            }
            total += 1;
            if total > settings.max_items {
                return Err(over("the number of blocks", total, settings.max_items, n));
            }
            let key = if out.blocks.contains_key(&upper) || out.blocks.len() < MAX_BLOCK_NAMES {
                upper.clone()
            } else {
                "(other)".to_owned()
            };
            *out.blocks.entry(key).or_insert(0) += 1;
            stack.push(upper);
            out.depth = out.depth.max(stack.len());
        }
    }
    if !ended {
        return Err(KicadError::Truncated {
            line: reader.line_number(),
            column: 1,
            open: stack.len(),
        });
    }
    if let Some(top) = stack.last() {
        return Err(KicadError::Syntax {
            line: reader.line_number(),
            column: 1,
            reason: format!("`$EndBOARD` comes while `${top}` is still open"),
        });
    }
    out.findings = notes.findings;
    out.suppressed = notes.suppressed;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRD: &str = "PCBNEW-BOARD Version 1 date Fri 05 Oct 2012 08:51:40 AM EDT\n\n# Created by a program\n\n$GENERAL\nencoding utf-8\nLayerCount 2\nNdraw 1\nNtrack 2\nNzone 0\nNmodule 1\nNnets 2\n$EndGENERAL\n\n$SHEETDESCR\nSheet A4 11700 8267\n$EndSHEETDESCR\n\n$EQUIPOT\nNa 0 \"\"\nSt ~\n$EndEQUIPOT\n$EQUIPOT\nNa 1 \"GND\"\nSt ~\n$EndEQUIPOT\n$MODULE demo\nPo 0 0 0 15 4F000000 00000000 ~~\n$PAD\nSh \"1\" R 600 600 0 0 0\n$EndPAD\n$EndMODULE demo\n$DRAWSEGMENT\nPo 0 1 2 3 4 5\n$EndDRAWSEGMENT\n$TRACK\nPo 0 19704 9843 20866 9843 120 -1\nDe 15 0 1 0 C00000\nPo 0 17717 9843 18878 9843 120 -1\nDe 15 0 2 0 C00000\n$EndTRACK\n$ZONE\n$EndZONE\n$CZONE_OUTLINE\n$POLYSCORNERS\n$endPOLYSCORNERS\n$endCZONE_OUTLINE\n$EndBOARD\n";

    fn settings() -> KicadSettings {
        KicadSettings::default()
    }

    #[test]
    fn a_board_is_checked_and_counted() {
        let c = check_legacy_board(BRD.as_bytes(), &settings()).unwrap();
        assert_eq!(c.version, "1");
        assert_eq!(c.date, "Fri 05 Oct 2012 08:51:40 AM EDT");
        assert_eq!(c.layer_count, Some(2));
        assert_eq!(c.modules(), 1);
        assert_eq!(c.nets(), 2);
        assert_eq!(c.block_count("PAD"), 1);
        assert_eq!(c.block_count("TRACK"), 1);
        assert_eq!(c.block_count("CZONE_OUTLINE"), 1);
        assert_eq!(c.block_count("POLYSCORNERS"), 1);
        assert_eq!(c.block_count("NOTHING"), 0);
        assert_eq!(c.track_records, 2);
        assert_eq!(c.depth, 2);
        assert_eq!(c.declared["Nmodule"], 1);
        assert!(
            c.count_differences().is_empty(),
            "{:?}",
            c.count_differences()
        );
        assert!(c.findings.is_empty());
    }

    #[test]
    fn counts_that_differ_are_told_and_are_not_findings() {
        let text = BRD
            .replace("Nmodule 1", "Nmodule 5")
            .replace("Ntrack 2", "Ntrack 9");
        let c = check_legacy_board(text.as_bytes(), &settings()).unwrap();
        assert_eq!(
            c.count_differences(),
            vec![("Nmodule".to_owned(), 5, 1), ("Ntrack".to_owned(), 9, 2)]
        );
        assert!(c.findings.is_empty());
    }

    #[test]
    fn a_byte_order_mark_and_crlf_do_not_matter() {
        let text = format!("\u{feff}{}", BRD.replace('\n', "\r\n"));
        let c = check_legacy_board(text.as_bytes(), &settings()).unwrap();
        assert_eq!(c.modules(), 1);
        assert_eq!(c.layer_count, Some(2));
    }

    #[test]
    fn a_later_version_and_a_bad_layer_count_are_findings() {
        let text = BRD
            .replace("Version 1", "Version 3")
            .replace("LayerCount 2", "LayerCount x");
        let c = check_legacy_board(text.as_bytes(), &settings()).unwrap();
        let codes: Vec<&str> = c.findings.iter().map(KicadError::code).collect();
        assert_eq!(codes, vec!["PHOENIX-KICAD-009", "PHOENIX-KICAD-005"]);
        assert_eq!(c.layer_count, None);
    }

    #[test]
    fn a_bad_header_is_refused() {
        for bytes in [
            &b""[..],
            b"\n",
            b"hello\n",
            b"PCBNEW-BOARD\n$EndBOARD\n",
            b"PCBNEW-BOARD Version\n$EndBOARD\n",
            b"PCBNEW-BOARD Ver 1\n$EndBOARD\n",
            b"(kicad_pcb (version 20221018))",
            b"<eagle version=\"9\"/>",
        ] {
            let e = check_legacy_board(bytes, &settings()).unwrap_err();
            assert_eq!(e.code(), "PHOENIX-KICAD-003", "{bytes:?}");
        }
    }

    #[test]
    fn a_block_closed_by_the_wrong_end_or_by_none_is_a_syntax_error() {
        for text in [
            "PCBNEW-BOARD Version 1\n$MODULE a\n$EndPAD\n$EndBOARD\n",
            "PCBNEW-BOARD Version 1\n$EndMODULE\n$EndBOARD\n",
            "PCBNEW-BOARD Version 1\n$MODULE a\n$EndBOARD\n",
        ] {
            let e = check_legacy_board(text.as_bytes(), &settings()).unwrap_err();
            assert_eq!(e.code(), "PHOENIX-KICAD-001", "{text}");
        }
    }

    #[test]
    fn a_board_cut_anywhere_is_truncated_or_refused() {
        let end = BRD.find("$EndBOARD").unwrap();
        let mut refused = 0;
        for cut in 0..BRD.len() {
            match check_legacy_board(&BRD.as_bytes()[..cut], &settings()) {
                Ok(_) => assert!(
                    cut >= end + "$EndBOARD".len(),
                    "a cut at {cut} was accepted"
                ),
                Err(e) => {
                    assert!(
                        matches!(
                            e.code(),
                            "PHOENIX-KICAD-003" | "PHOENIX-KICAD-004" | "PHOENIX-KICAD-001"
                        ),
                        "{cut}: {e}"
                    );
                    refused += 1;
                }
            }
        }
        assert!(refused > 200);
    }

    #[test]
    fn utf16_and_latin1_are_refused() {
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(BRD.encode_utf16().flat_map(u16::to_le_bytes));
        let latin1: Vec<u8> = BRD
            .replace("a program", "un programa \u{e1}")
            .chars()
            .map(|c| c as u32 as u8)
            .collect();
        for bytes in [&utf16[..], &latin1[..]] {
            assert_eq!(
                check_legacy_board(bytes, &settings()).unwrap_err().code(),
                "PHOENIX-KICAD-012"
            );
        }
    }

    #[test]
    fn the_limits_of_the_settings_are_hard() {
        let deep = KicadSettings {
            max_depth: 1,
            ..settings()
        };
        assert_eq!(
            check_legacy_board(BRD.as_bytes(), &deep)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let few = KicadSettings {
            max_items: 3,
            ..settings()
        };
        assert_eq!(
            check_legacy_board(BRD.as_bytes(), &few).unwrap_err().code(),
            "PHOENIX-KICAD-002"
        );
        let tracks = KicadSettings {
            max_items: 1000,
            ..settings()
        };
        let many = format!(
            "PCBNEW-BOARD Version 1\n$TRACK\n{}$EndTRACK\n$EndBOARD\n",
            "Po 0 1 2 3 4 5 -1\n".repeat(1001)
        );
        assert_eq!(
            check_legacy_board(many.as_bytes(), &tracks)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let short = KicadSettings {
            legacy_max_line_bytes: 30,
            ..settings()
        };
        assert_eq!(
            check_legacy_board(BRD.as_bytes(), &short)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let size = KicadSettings {
            max_file_bytes: 50,
            ..settings()
        };
        assert_eq!(
            check_legacy_board(BRD.as_bytes(), &size)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
    }

    #[test]
    fn many_different_block_names_are_counted_together() {
        let mut text = String::from("PCBNEW-BOARD Version 1\n");
        for i in 0..(MAX_BLOCK_NAMES + 20) {
            text.push_str(&format!("$B{i}\n$EndB{i}\n"));
        }
        text.push_str("$EndBOARD\n");
        let c = check_legacy_board(text.as_bytes(), &settings()).unwrap();
        assert_eq!(c.blocks.len(), MAX_BLOCK_NAMES + 1);
        assert_eq!(c.blocks["(other)"], 20);
    }

    #[test]
    fn hostile_bytes_never_panic() {
        let mut state = 0xA5A5_5A5A_1234_8765u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..3000 {
            let mut bytes = BRD.as_bytes().to_vec();
            for _ in 0..(1 + next() % 4) {
                let at = (next() as usize) % bytes.len();
                match next() % 3 {
                    0 => bytes[at] = (next() >> 16) as u8,
                    1 => {
                        bytes.remove(at);
                    }
                    _ => bytes.insert(at, (next() >> 24) as u8),
                }
            }
            let _ = check_legacy_board(&bytes, &settings());
        }
    }
}
