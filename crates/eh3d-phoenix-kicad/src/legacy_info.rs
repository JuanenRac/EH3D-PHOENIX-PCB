// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_info.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! One entry point for the readers of the older text formats of KiCad that only report: the kind
//! of the file is told from its first bytes (`detect_legacy`) and the reader of that kind is run.
//!
//! The kinds that have a reader here are the schematic (`.sch`, with its sheets), the netlist
//! (`.net`, the s-expression one), the footprint assignments (`.cmp`), the project (`.pro`) and
//! the board (`.brd`, checked and counted only). The libraries (`.lib`, `.dcm`, `.mod`) have
//! their own readers that fill the model when the setting `legacy_formats` is on, and a file of a
//! current format is none of these: both are refused with `PHOENIX-KICAD-003` and the message says
//! where to read them. Nothing here fills a board or a schematic of the model.

use crate::error::KicadError;
use crate::legacy::{detect_legacy, LegacyKind};
use crate::legacy_brd::{check_legacy_board, LegacyBoardCheck};
use crate::legacy_cmp::{read_legacy_assignments, LegacyAssignments};
use crate::legacy_net::{read_legacy_netlist, LegacyNetlist};
use crate::legacy_pro::{read_legacy_project, LegacyProject};
use crate::legacy_sch::{read_legacy_schematic_tree, LegacySchematic};
use crate::legacy_text::strict_text;
use crate::settings::KicadSettings;

/// What a file of the older formats holds, as read by the reader of its kind.
#[derive(Debug, Clone, PartialEq)]
pub enum LegacyInfo {
    /// A schematic with its sheets.
    Schematic(LegacySchematic),
    /// A netlist.
    Netlist(LegacyNetlist),
    /// The footprint assignments of CvPcb.
    Assignments(LegacyAssignments),
    /// A project file.
    Project(LegacyProject),
    /// A board that was checked and counted.
    Board(LegacyBoardCheck),
}

impl LegacyInfo {
    /// The name of the kind, as the command writes it.
    pub fn kind_name(&self) -> &'static str {
        match self {
            LegacyInfo::Schematic(_) => "schematic",
            LegacyInfo::Netlist(_) => "netlist",
            LegacyInfo::Assignments(_) => "assignments",
            LegacyInfo::Project(_) => "project",
            LegacyInfo::Board(_) => "board",
        }
    }

    /// How many findings there are, listed or not.
    pub fn finding_count(&self) -> usize {
        match self {
            LegacyInfo::Schematic(s) => s.finding_count(),
            LegacyInfo::Netlist(n) => n.findings.len() + n.suppressed,
            LegacyInfo::Assignments(a) => a.findings.len() + a.suppressed,
            LegacyInfo::Project(p) => p.findings.len() + p.suppressed,
            LegacyInfo::Board(b) => b.findings.len() + b.suppressed,
        }
    }
}

/// Reads a file of the older text formats of KiCad with the reader of its kind. `root_name` is the
/// name of the file (the sheets below a schematic may not name it again) and `loader` gives the
/// bytes of the sheets that a schematic names.
pub fn read_legacy_info(
    bytes: &[u8],
    root_name: &str,
    settings: &KicadSettings,
    loader: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
) -> Result<LegacyInfo, KicadError> {
    let Some(kind) = detect_legacy(bytes) else {
        // a file in UTF-16, in Latin-1 or too large says so before it is called unknown
        strict_text(bytes, settings)?;
        return Err(KicadError::NotKicad {
            expected: "a file of the older text formats of KiCad (.sch, .net, .cmp, .pro or .brd)"
                .to_owned(),
            found: "a file that starts with none of their first lines".to_owned(),
        });
    };
    match kind {
        LegacyKind::Schematic => Ok(LegacyInfo::Schematic(read_legacy_schematic_tree(
            bytes, root_name, settings, loader,
        )?)),
        LegacyKind::Netlist => Ok(LegacyInfo::Netlist(read_legacy_netlist(bytes, settings)?)),
        LegacyKind::Assignment => Ok(LegacyInfo::Assignments(read_legacy_assignments(
            bytes, settings,
        )?)),
        LegacyKind::Project => Ok(LegacyInfo::Project(read_legacy_project(bytes, settings)?)),
        LegacyKind::Board => Ok(LegacyInfo::Board(check_legacy_board(bytes, settings)?)),
        LegacyKind::SymbolLibrary | LegacyKind::SymbolDocs | LegacyKind::FootprintLibrary => {
            Err(KicadError::NotKicad {
                expected: "a schematic, a netlist, footprint assignments, a project or a board of KiCad 5 or older"
                    .to_owned(),
                found: format!(
                    "{}; the libraries are read into the model by `phoenix kicad-import` when `legacy_formats = 1`",
                    kind.name()
                ),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<LegacyInfo, KicadError> {
        let mut loader = |_: &str| None;
        read_legacy_info(text.as_bytes(), "x", &KicadSettings::default(), &mut loader)
    }

    #[test]
    fn every_kind_goes_to_its_reader() {
        let cases: [(&str, &str); 5] = [
            (
                "EESchema Schematic File Version 4\n$EndSCHEMATC\n",
                "schematic",
            ),
            ("(export (version D) (components) (nets))", "netlist"),
            ("Cmp-Mod V01 Created by CvPcb\nEndListe\n", "assignments"),
            ("update=x\nversion=1\n", "project"),
            ("PCBNEW-BOARD Version 1 date x\n$EndBOARD\n", "board"),
        ];
        for (text, kind) in cases {
            let info = read(text).unwrap();
            assert_eq!(info.kind_name(), kind, "{text}");
            assert_eq!(info.finding_count(), 0, "{text}");
        }
    }

    #[test]
    fn libraries_current_formats_and_other_files_are_refused_with_the_not_kicad_code() {
        for text in [
            "EESchema-LIBRARY Version 2.4\n",
            "EESchema-DOCLIB  Version 2.0\n",
            "PCBNEW-LibModule-V1  01/01/2000\n",
            "(kicad_pcb (version 20221018))",
            "# EESchema Netlist Version 1.1\n(\n",
            "hello",
            "",
        ] {
            let e = read(text).unwrap_err();
            assert_eq!(e.code(), "PHOENIX-KICAD-003", "{text}");
        }
    }

    #[test]
    fn the_encodings_that_are_not_accepted_are_told_before_the_kind() {
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(
            "PCBNEW-BOARD Version 1\n"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        let mut loader = |_: &str| None;
        let settings = KicadSettings::default();
        let e = read_legacy_info(&utf16, "x", &settings, &mut loader).unwrap_err();
        assert_eq!(e.code(), "PHOENIX-KICAD-012");
        let e = read_legacy_info(b"caf\xE9", "x", &settings, &mut loader).unwrap_err();
        assert_eq!(e.code(), "PHOENIX-KICAD-012");
        let small = KicadSettings {
            max_file_bytes: 3,
            ..KicadSettings::default()
        };
        let e = read_legacy_info(b"hello", "x", &small, &mut loader).unwrap_err();
        assert_eq!(e.code(), "PHOENIX-KICAD-002");
    }

    #[test]
    fn a_file_with_findings_counts_them() {
        let info = read("update=x\nversion=1\n[a\nplain\n").unwrap();
        // the open section and the line that is not `key=value`
        assert_eq!(info.finding_count(), 2);
    }
}
