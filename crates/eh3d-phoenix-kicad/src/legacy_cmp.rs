// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_cmp.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The footprint assignments of KiCad 4 and 5 (`.cmp`, written by CvPcb): a file whose first line
//! is `Cmp-Mod V01 Created by CvPcb ...`, then one block for each component,
//!
//! ```text
//! BeginCmp
//! TimeStamp = /5A000001;
//! Reference = R1;
//! ValeurCmp = 10k;
//! IdModule  = Resistor_SMD:R_0603;
//! EndCmp
//! ```
//!
//! and the last line `EndListe`. Each line of a block is `Key = value;`. The reader gives the
//! components with their reference, value, footprint and timestamp, as data for review.
//!
//! A block that is not closed or a file that does not end with `EndListe` is a truncated file; a
//! component without a reference and a reference that two components use are findings; a line that
//! is not known is counted under its name. The number of components is limited
//! (`legacy_max_components`), and so are the length of a line (`legacy_max_line_bytes`) and the
//! size of the file; the text must be UTF-8.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::KicadError;
use crate::legacy_text::{over, strict_text, LineReader, Notes};
use crate::settings::KicadSettings;

/// The version of the header that the tests cover.
const TESTED_VERSION: &str = "01";

/// The footprint assigned to one component.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Assignment {
    /// The reference (`R1`).
    pub reference: String,
    /// The value (`10k`).
    pub value: String,
    /// The footprint (`Library:Name` or just `Name`), empty when none is assigned.
    pub footprint: String,
    /// The timestamp that names the component in the schematic.
    pub timestamp: String,
    /// The line of `BeginCmp`.
    pub line: usize,
}

/// The assignments of a `.cmp` file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LegacyAssignments {
    /// The version after `Cmp-Mod V` (`01`).
    pub version: String,
    /// The rest of the first line (`Created by CvPcb ...`).
    pub created_by: String,
    /// The components in the order of the file.
    pub entries: Vec<Assignment>,
    /// What was wrong in the file, in order.
    pub findings: Vec<KicadError>,
    /// The findings that were not listed because of `max_diagnostics`.
    pub suppressed: usize,
    /// The lines that are not known, by name.
    pub ignored: BTreeMap<String, usize>,
}

impl LegacyAssignments {
    /// The components that have no footprint.
    pub fn unassigned(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.footprint.is_empty())
            .count()
    }

    /// The assignment of a reference.
    pub fn entry(&self, reference: &str) -> Option<&Assignment> {
        self.entries.iter().find(|e| e.reference == reference)
    }
}

/// `key = value;` into the key and the value (without the closing `;`).
fn key_value(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once('=')?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    let value = value.trim();
    Some((key, value.strip_suffix(';').unwrap_or(value).trim()))
}

/// Reads the footprint assignments of KiCad 5 or older.
pub fn read_legacy_assignments(
    bytes: &[u8],
    settings: &KicadSettings,
) -> Result<LegacyAssignments, KicadError> {
    let text = strict_text(bytes, settings)?;
    let mut reader = LineReader::new(text, settings);
    let header = loop {
        match reader.next_line()? {
            None => break "",
            Some((_, l)) if l.trim().is_empty() => {}
            Some((_, l)) => break l.trim(),
        }
    };
    let Some(rest) = header.strip_prefix("Cmp-Mod V") else {
        return Err(KicadError::NotKicad {
            expected: "the footprint assignments of CvPcb (Cmp-Mod V01)".to_owned(),
            found: "a file that does not start with it".to_owned(),
        });
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return Err(KicadError::NotKicad {
            expected: "the footprint assignments of CvPcb (Cmp-Mod V01)".to_owned(),
            found: "a header with no version number".to_owned(),
        });
    }
    let mut notes = Notes::new(settings);
    if digits != TESTED_VERSION {
        notes.add(KicadError::Version {
            found: digits.chars().take(20).collect(),
            detail: format!(
                "the version that the tests cover is {TESTED_VERSION}; the file is read as it is"
            ),
        });
    }
    let mut out = LegacyAssignments {
        version: digits.clone(),
        created_by: rest[digits.len()..].trim().chars().take(200).collect(),
        ..LegacyAssignments::default()
    };
    let mut current: Option<Assignment> = None;
    let mut ended = false;
    while let Some((n, raw)) = reader.next_line()? {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        match line {
            "BeginCmp" => {
                if current.is_some() {
                    return Err(KicadError::Syntax {
                        line: n,
                        column: 1,
                        reason: "a BeginCmp block is not closed before the next one".to_owned(),
                    });
                }
                current = Some(Assignment {
                    line: n,
                    ..Assignment::default()
                });
            }
            "EndCmp" => match current.take() {
                Some(entry) => {
                    if out.entries.len() >= settings.legacy_max_components {
                        return Err(over(
                            "the number of components",
                            out.entries.len() + 1,
                            settings.legacy_max_components,
                            n,
                        ));
                    }
                    out.entries.push(entry);
                }
                None => notes.invalid(n, "EndCmp", "it closes no block"),
            },
            "EndListe" => {
                if current.is_some() {
                    return Err(KicadError::Syntax {
                        line: n,
                        column: 1,
                        reason: "the list ends inside a BeginCmp block".to_owned(),
                    });
                }
                ended = true;
                break;
            }
            _ => match (key_value(line), current.as_mut()) {
                (Some((key, value)), Some(entry)) => match key {
                    "Reference" => entry.reference = value.to_owned(),
                    "ValeurCmp" => entry.value = value.to_owned(),
                    "IdModule" => entry.footprint = value.to_owned(),
                    "TimeStamp" => entry.timestamp = value.to_owned(),
                    other => notes.ignore(other),
                },
                (Some((key, _)), None) => notes.ignore(&format!("{key} (outside a block)")),
                (None, _) => notes.ignore(line.split_whitespace().next().unwrap_or("?")),
            },
        }
    }
    if !ended || current.is_some() {
        return Err(KicadError::Truncated {
            line: reader.line_number(),
            column: 1,
            open: usize::from(current.is_some()),
        });
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for e in &out.entries {
        if e.reference.is_empty() {
            notes.invalid(e.line, "component", "the block has no Reference");
        } else if !seen.insert(e.reference.as_str()) {
            notes.invalid(
                e.line,
                "component",
                &format!(
                    "the reference `{}` is used by more than one block",
                    e.reference.chars().take(40).collect::<String>()
                ),
            );
        }
    }
    out.findings = notes.findings;
    out.suppressed = notes.suppressed;
    out.ignored = notes.ignored;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMP: &str = "Cmp-Mod V01 Created by CvPcb (5.1.6) date = Mon 01 Jan 2000\n\nBeginCmp\nTimeStamp = /5A000001;\nReference = R1;\nValeurCmp = 10k;\nIdModule  = Resistor_SMD:R_0603;\nEndCmp\n\nBeginCmp\nTimeStamp = /5A000002;\nReference = U 2;\nValeurCmp = ATtiny = x;\nIdModule  = ;\nEndCmp\n\nEndListe\n";

    fn settings() -> KicadSettings {
        KicadSettings::default()
    }

    #[test]
    fn the_assignments_are_read() {
        let a = read_legacy_assignments(CMP.as_bytes(), &settings()).unwrap();
        assert_eq!(a.version, "01");
        assert_eq!(
            a.created_by,
            "Created by CvPcb (5.1.6) date = Mon 01 Jan 2000"
        );
        assert_eq!(a.entries.len(), 2);
        let r = a.entry("R1").unwrap();
        assert_eq!(
            (r.value.as_str(), r.footprint.as_str(), r.timestamp.as_str()),
            ("10k", "Resistor_SMD:R_0603", "/5A000001")
        );
        assert_eq!(r.line, 3);
        let u = a.entry("U 2").unwrap();
        assert_eq!((u.value.as_str(), u.footprint.as_str()), ("ATtiny = x", ""));
        assert_eq!(a.unassigned(), 1);
        assert!(a.findings.is_empty());
        assert!(a.ignored.is_empty());
    }

    #[test]
    fn a_byte_order_mark_crlf_and_a_missing_semicolon_are_read() {
        let text = format!("\u{feff}{}", CMP.replace('\n', "\r\n").replace("R1;", "R1"));
        let a = read_legacy_assignments(text.as_bytes(), &settings()).unwrap();
        assert_eq!(a.entries[0].reference, "R1");
        assert!(a.findings.is_empty());
    }

    #[test]
    fn a_repeated_and_a_missing_reference_are_findings_and_other_keys_are_counted() {
        let text = CMP.replace("Reference = U 2;", "Reference = R1;").replace(
            "EndCmp\n\nEndListe",
            "EndCmp\nBeginCmp\nExtra = 1;\nWhat\nEndCmp\nExtra = 2;\nEndListe",
        );
        let a = read_legacy_assignments(text.as_bytes(), &settings()).unwrap();
        let codes: Vec<&str> = a.findings.iter().map(KicadError::code).collect();
        assert_eq!(codes, vec!["PHOENIX-KICAD-005", "PHOENIX-KICAD-005"]);
        assert!(a.findings[0].to_string().contains("more than one"));
        assert!(a.findings[1].to_string().contains("no Reference"));
        assert_eq!(a.ignored["Extra"], 1);
        assert_eq!(a.ignored["What"], 1);
        assert_eq!(a.ignored["Extra (outside a block)"], 1);
    }

    #[test]
    fn a_later_version_is_a_finding() {
        let a = read_legacy_assignments(CMP.replace("V01", "V02").as_bytes(), &settings()).unwrap();
        assert_eq!(a.version, "02");
        assert_eq!(a.findings[0].code(), "PHOENIX-KICAD-009");
    }

    #[test]
    fn a_bad_header_is_refused() {
        for bytes in [
            &b""[..],
            b"\n\n",
            b"hello\n",
            b"Cmp-Mod\n",
            b"Cmp-Mod V\nEndListe\n",
            b"Cmp-Mod Vx\nEndListe\n",
            b"BeginCmp\nEndListe\n",
        ] {
            let e = read_legacy_assignments(bytes, &settings()).unwrap_err();
            assert_eq!(e.code(), "PHOENIX-KICAD-003", "{bytes:?}");
        }
    }

    #[test]
    fn a_file_cut_before_the_end_is_truncated() {
        let end = CMP.find("EndListe").unwrap();
        let mut refused = 0;
        for cut in 0..CMP.len() {
            match read_legacy_assignments(&CMP.as_bytes()[..cut], &settings()) {
                Ok(_) => assert!(cut >= end + "EndListe".len(), "a cut at {cut} was accepted"),
                Err(e) => {
                    assert!(
                        matches!(e.code(), "PHOENIX-KICAD-003" | "PHOENIX-KICAD-004"),
                        "{cut}: {e}"
                    );
                    refused += 1;
                }
            }
        }
        assert!(refused > 100);
    }

    #[test]
    fn blocks_that_are_not_closed_are_errors() {
        for text in [
            "Cmp-Mod V01\nBeginCmp\nBeginCmp\nEndCmp\nEndListe\n",
            "Cmp-Mod V01\nBeginCmp\nReference = R1;\nEndListe\n",
        ] {
            let e = read_legacy_assignments(text.as_bytes(), &settings()).unwrap_err();
            assert_eq!(e.code(), "PHOENIX-KICAD-001", "{text}");
        }
        let stray =
            read_legacy_assignments(b"Cmp-Mod V01\nEndCmp\nEndListe\n", &settings()).unwrap();
        assert_eq!(stray.findings.len(), 1);
    }

    #[test]
    fn utf16_and_latin1_are_refused() {
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(CMP.encode_utf16().flat_map(u16::to_le_bytes));
        let latin1: Vec<u8> = CMP
            .replace("CvPcb", "Cv\u{e9}")
            .chars()
            .map(|c| c as u32 as u8)
            .collect();
        for bytes in [&utf16[..], &latin1[..]] {
            assert_eq!(
                read_legacy_assignments(bytes, &settings())
                    .unwrap_err()
                    .code(),
                "PHOENIX-KICAD-012"
            );
        }
    }

    #[test]
    fn the_limits_of_the_settings_are_hard() {
        let few = KicadSettings {
            legacy_max_components: 1,
            ..settings()
        };
        assert_eq!(
            read_legacy_assignments(CMP.as_bytes(), &few)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let short = KicadSettings {
            legacy_max_line_bytes: 30,
            ..settings()
        };
        assert_eq!(
            read_legacy_assignments(CMP.as_bytes(), &short)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let size = KicadSettings {
            max_file_bytes: 40,
            ..settings()
        };
        assert_eq!(
            read_legacy_assignments(CMP.as_bytes(), &size)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let capped = KicadSettings {
            max_diagnostics: 1,
            ..settings()
        };
        let many = format!("Cmp-Mod V01\n{}EndListe\n", "BeginCmp\nEndCmp\n".repeat(4));
        let a = read_legacy_assignments(many.as_bytes(), &capped).unwrap();
        assert_eq!((a.findings.len(), a.suppressed), (1, 3));
    }

    #[test]
    fn hostile_bytes_never_panic() {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..3000 {
            let mut bytes = CMP.as_bytes().to_vec();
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
            let _ = read_legacy_assignments(&bytes, &settings());
        }
    }
}
