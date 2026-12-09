// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_pro.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The project file of KiCad 4 and 5 (`.pro`): an INI text that starts with the lines `update=`
//! and `version=` and then holds one section for each program, `[general]`, `[pcbnew]`,
//! `[eeschema]`, `[eeschema/libraries]` (the libraries of the schematic as `LibName1=power`,
//! `LibName2=device`, ...), `[cvpcb]` and others, each a list of `key=value` lines.
//!
//! The reader gives the lines before the first section (the header), every section with its
//! entries in order, and the list of libraries, as data for review; the values are text, as the
//! file has them. A line without `=` and a section line that is not closed are findings; a
//! comment line starts with `#` or `;`. The number of sections and of entries is limited
//! (`max_items`), and so are the length of a line (`legacy_max_line_bytes`) and the size of the
//! file; the text must be UTF-8.

use std::collections::BTreeMap;

use crate::error::KicadError;
use crate::legacy_text::{over, strict_text, LineReader, Notes};
use crate::settings::KicadSettings;

/// The section of the libraries of the schematic.
const LIBRARIES_SECTION: &str = "eeschema/libraries";

/// One section of the file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProSection {
    /// The name between the brackets.
    pub name: String,
    /// The entries in the order of the file.
    pub entries: Vec<(String, String)>,
    /// The line of the section.
    pub line: usize,
}

impl ProSection {
    /// The value of the first entry with a key.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// A project file of KiCad 5 or older.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LegacyProject {
    /// The entries before the first section.
    pub header: Vec<(String, String)>,
    /// The sections in the order of the file.
    pub sections: Vec<ProSection>,
    /// The libraries of the schematic, in the order of their numbers.
    pub libraries: Vec<String>,
    /// What was wrong in the file, in order.
    pub findings: Vec<KicadError>,
    /// The findings that were not listed because of `max_diagnostics`.
    pub suppressed: usize,
    /// The lines that are not known, by name (none: every line is an entry or a finding).
    pub ignored: BTreeMap<String, usize>,
}

impl LegacyProject {
    /// The value of a header line (`update`, `version`, `last_client`).
    pub fn header_value(&self, key: &str) -> Option<&str> {
        self.header
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// The first section with a name.
    pub fn section(&self, name: &str) -> Option<&ProSection> {
        self.sections.iter().find(|s| s.name == name)
    }

    /// The number of entries of the header and of every section.
    pub fn entry_count(&self) -> usize {
        self.header.len() + self.sections.iter().map(|s| s.entries.len()).sum::<usize>()
    }
}

/// Reads the project file of KiCad 5 or older.
pub fn read_legacy_project(
    bytes: &[u8],
    settings: &KicadSettings,
) -> Result<LegacyProject, KicadError> {
    let text = strict_text(bytes, settings)?;
    let mut reader = LineReader::new(text, settings);
    let mut notes = Notes::new(settings);
    let mut out = LegacyProject::default();
    let mut started = false;
    let mut entries = 0usize;
    while let Some((n, raw)) = reader.next_line()? {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if !started {
            if !line.starts_with("update=") {
                return Err(KicadError::NotKicad {
                    expected: "a project of KiCad 5 or older (a first line `update=`)".to_owned(),
                    found: "a file that does not start with it".to_owned(),
                });
            }
            started = true;
        }
        if line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            match rest.strip_suffix(']') {
                Some(name) => {
                    if out.sections.len() >= settings.max_items {
                        return Err(over(
                            "the number of sections",
                            out.sections.len() + 1,
                            settings.max_items,
                            n,
                        ));
                    }
                    out.sections.push(ProSection {
                        name: name.trim().to_owned(),
                        entries: Vec::new(),
                        line: n,
                    });
                }
                None => notes.invalid(n, "section", "the name is not closed with `]`"),
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            notes.invalid(n, "line", "it is not `key=value`");
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            notes.invalid(n, "line", "the key is empty");
            continue;
        }
        entries += 1;
        if entries > settings.max_items {
            return Err(over(
                "the number of entries",
                entries,
                settings.max_items,
                n,
            ));
        }
        let entry = (key.to_owned(), value.trim().to_owned());
        match out.sections.last_mut() {
            Some(section) => section.entries.push(entry),
            None => out.header.push(entry),
        }
    }
    if !started {
        return Err(KicadError::NotKicad {
            expected: "a project of KiCad 5 or older (a first line `update=`)".to_owned(),
            found: "a file with no lines".to_owned(),
        });
    }
    if out.header_value("version").is_none() {
        notes.add(KicadError::MissingReference {
            what: "the header has no `version=` line".to_owned(),
            line: 1,
        });
    }
    if let Some(section) = out.section(LIBRARIES_SECTION) {
        let mut numbered: Vec<(u64, String)> = Vec::new();
        for (key, value) in &section.entries {
            if let Some(number) = key.strip_prefix("LibName") {
                match number.parse::<u64>() {
                    Ok(number) => numbered.push((number, value.clone())),
                    Err(_) => notes.invalid(
                        section.line,
                        "library",
                        "the number of a LibName is not a number",
                    ),
                }
            }
        }
        numbered.sort_by_key(|(number, _)| *number);
        out.libraries = numbered.into_iter().map(|(_, name)| name).collect();
    }
    out.findings = notes.findings;
    out.suppressed = notes.suppressed;
    out.ignored = notes.ignored;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRO: &str = "update=Mon 01 Jan 2000 00:00:00\nversion=1\nlast_client=kicad\n[general]\nversion=1\nRootSch=\nBoardNm=demo.brd\n[pcbnew]\nversion=1\nLastNetListRead=demo.net\nPadDrill=0.600000000000\n[eeschema]\nversion=1\nLibDir=\n[eeschema/libraries]\nLibName2=device\nLibName10=memory\nLibName1=power\n[cvpcb]\nversion=1\nNetIExt=net\n";

    fn settings() -> KicadSettings {
        KicadSettings::default()
    }

    #[test]
    fn a_project_is_read_with_its_header_sections_and_libraries() {
        let p = read_legacy_project(PRO.as_bytes(), &settings()).unwrap();
        assert_eq!(p.header_value("update"), Some("Mon 01 Jan 2000 00:00:00"));
        assert_eq!(p.header_value("version"), Some("1"));
        assert_eq!(p.header_value("last_client"), Some("kicad"));
        let names: Vec<&str> = p.sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "general",
                "pcbnew",
                "eeschema",
                "eeschema/libraries",
                "cvpcb"
            ]
        );
        assert_eq!(
            p.section("general").unwrap().get("BoardNm"),
            Some("demo.brd")
        );
        assert_eq!(p.section("general").unwrap().get("RootSch"), Some(""));
        assert_eq!(
            p.section("pcbnew").unwrap().get("LastNetListRead"),
            Some("demo.net")
        );
        assert_eq!(p.section("cvpcb").unwrap().line, 19);
        assert_eq!(p.libraries, vec!["power", "device", "memory"]);
        assert_eq!(p.entry_count(), 3 + 3 + 3 + 2 + 3 + 2);
        assert!(p.findings.is_empty());
        assert!(p.section("nothing").is_none());
    }

    #[test]
    fn a_byte_order_mark_crlf_comments_and_blank_lines_are_read() {
        let text = format!(
            "\u{feff}\r\n{}",
            PRO.replace('\n', "\r\n")
                .replace("[pcbnew]", "# a comment\r\n; another\r\n\r\n[pcbnew]")
        );
        let p = read_legacy_project(text.as_bytes(), &settings()).unwrap();
        assert_eq!(p.sections.len(), 5);
        assert!(p.findings.is_empty());
    }

    #[test]
    fn a_value_keeps_its_equals_signs_and_quotes() {
        let p = read_legacy_project(
            b"update=x\nversion=1\n[a]\nk=a=b \"c\"\n  spaced = v \n",
            &settings(),
        )
        .unwrap();
        let a = p.section("a").unwrap();
        assert_eq!(a.get("k"), Some("a=b \"c\""));
        assert_eq!(a.get("spaced"), Some("v"));
    }

    #[test]
    fn lines_that_are_not_entries_are_findings_and_the_rest_is_read() {
        let p = read_legacy_project(
            b"update=x\n[a\nplain line\n=nokey\n[b]\nok=1\nLibName=x\n[eeschema/libraries]\nLibNameX=y\n",
            &settings(),
        )
        .unwrap();
        // an open section, a line without `=`, an empty key, no `version=` line and (for the
        // libraries) a LibName that is not numbered
        let codes: Vec<&str> = p.findings.iter().map(KicadError::code).collect();
        assert_eq!(codes.len(), 5, "{:?}", p.findings);
        assert!(p.findings[0].to_string().contains("not closed"));
        assert!(p.findings.iter().any(|f| f.code() == "PHOENIX-KICAD-008"));
        assert_eq!(p.section("b").unwrap().get("ok"), Some("1"));
        assert!(p.libraries.is_empty());
    }

    #[test]
    fn the_wrong_kind_of_file_is_refused() {
        for bytes in [
            &b""[..],
            b"\n\n",
            b"hello\n",
            b"version=1\nupdate=x\n",
            b"[general]\nupdate=x\n",
            b"(kicad_pro)",
        ] {
            let e = read_legacy_project(bytes, &settings()).unwrap_err();
            assert_eq!(e.code(), "PHOENIX-KICAD-003", "{bytes:?}");
        }
    }

    #[test]
    fn utf16_and_latin1_are_refused() {
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(PRO.encode_utf16().flat_map(u16::to_le_bytes));
        let latin1: Vec<u8> = PRO
            .replace("demo.brd", "d\u{e9}mo.brd")
            .chars()
            .map(|c| c as u32 as u8)
            .collect();
        for bytes in [&utf16[..], &latin1[..]] {
            assert_eq!(
                read_legacy_project(bytes, &settings()).unwrap_err().code(),
                "PHOENIX-KICAD-012"
            );
        }
    }

    #[test]
    fn the_limits_of_the_settings_are_hard() {
        let few = KicadSettings {
            max_items: 4,
            ..settings()
        };
        assert_eq!(
            read_legacy_project(PRO.as_bytes(), &few)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let sections = KicadSettings {
            max_items: 100,
            ..settings()
        };
        let many = format!("update=x\nversion=1\n{}", "[s]\n".repeat(101));
        assert_eq!(
            read_legacy_project(many.as_bytes(), &sections)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let short = KicadSettings {
            legacy_max_line_bytes: 20,
            ..settings()
        };
        match read_legacy_project(PRO.as_bytes(), &short).unwrap_err() {
            KicadError::Limit { line, .. } => assert_eq!(line, 1),
            other => panic!("{other:?}"),
        }
        let size = KicadSettings {
            max_file_bytes: 30,
            ..settings()
        };
        assert_eq!(
            read_legacy_project(PRO.as_bytes(), &size)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
    }

    #[test]
    fn hostile_bytes_never_panic() {
        let mut state = 0x0123_4567_89AB_CDEFu64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..3000 {
            let mut bytes = PRO.as_bytes().to_vec();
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
            let _ = read_legacy_project(&bytes, &settings());
        }
    }
}
