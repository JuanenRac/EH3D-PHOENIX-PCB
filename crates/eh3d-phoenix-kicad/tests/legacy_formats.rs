// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/tests/legacy_formats.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The older formats of KiCad (version 5 and before). The files that are not s-expressions are
//! refused by every reader with `PHOENIX-KICAD-018`, never read as something else; the boards and
//! footprints that are s-expressions of the older generation (the words `module` and the numbered
//! layer table, no quotes) are read with a finding about their version. Every file is written by
//! hand for these tests.

use eh3d_diagnostic::{Diagnostic, Severity};
use eh3d_phoenix_board::Id;
use eh3d_phoenix_hub::Importer;
use eh3d_phoenix_kicad::{
    detect_legacy, read_footprint, read_pcb, read_schematic, read_symbol_library, title,
    KicadImporter, KicadSettings, Language, LegacyKind,
};
use eh3d_phoenix_model::ObjectId;

const CODE: &str = "PHOENIX-KICAD-018";

fn ids() -> impl FnMut() -> Id {
    let mut n = 9000u16;
    move || {
        n += 1;
        ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
    }
}

/// The first line of each older format, with a second line of the kind that follows it.
const FILES: [(&str, LegacyKind); 8] = [
    (
        "PCBNEW-BOARD Version 1 date 01/01/2000 00:00:00\n\n$GENERAL\nencoding utf-8\n$EndGENERAL\n",
        LegacyKind::Board,
    ),
    (
        "EESchema Schematic File Version 2\nLIBS:power\nEELAYER 25 0\nEELAYER END\n",
        LegacyKind::Schematic,
    ),
    (
        "EESchema-LIBRARY Version 2.3\n#encoding utf-8\n#\n# R\n#\nDEF R R 0 0 N Y 1 F N\n",
        LegacyKind::SymbolLibrary,
    ),
    (
        "PCBNEW-LibModule-V1  01/01/2000 00:00:00\n# encoding utf-8\n$INDEX\n",
        LegacyKind::FootprintLibrary,
    ),
    (
        "EESchema-DOCLIB  Version 2.0\n#\n$CMP R\nD A resistor\n$ENDCMP\n",
        LegacyKind::SymbolDocs,
    ),
    (
        "update=Mon 01 Jan 2000\nversion=1\nlast_client=kicad\n[general]\nversion=1\n",
        LegacyKind::Project,
    ),
    (
        "# EESchema Netlist Version 1.1 created  01/01/2000\n(\n ( /5A000001 R1 R 10k\n",
        LegacyKind::Netlist,
    ),
    (
        "Cmp-Mod V01 Created by CvPcb (5.1.6) date 01/01/2000\n\nBeginCmp\nEndCmp\n",
        LegacyKind::Assignment,
    ),
];

fn is_refused(d: &Diagnostic) -> bool {
    d.code.as_deref() == Some(CODE) && d.severity == Severity::Error
}

#[test]
fn every_reader_refuses_every_older_format_with_one_clear_finding() {
    let s = KicadSettings::default();
    for (text, kind) in FILES {
        assert_eq!(detect_legacy(text.as_bytes()), Some(kind));
        let bytes = text.as_bytes();
        let failures = [
            read_pcb(bytes, &s, &mut ids()).err(),
            read_schematic(bytes, &s, &mut ids()).err(),
            read_symbol_library(bytes, &s, &mut ids()).err(),
            read_footprint(bytes, &s, &mut ids()).err(),
        ];
        for failure in failures {
            let d = failure.unwrap_or_else(|| panic!("{kind:?} was read"));
            assert!(is_refused(&d), "{kind:?}: {d:?}");
            assert!(d.message.contains(kind.name()), "{}", d.message);
            assert!(d.message.contains(kind.hint()), "{}", d.message);
        }
        let out = KicadImporter::default().import(bytes);
        assert!(!out.usable, "{kind:?}");
        assert!(is_refused(&out.diagnostics[0]), "{kind:?}");
    }
}

#[test]
fn the_finding_has_a_title_in_every_language() {
    let languages = [
        Language::En,
        Language::Es,
        Language::De,
        Language::Fr,
        Language::It,
        Language::Ja,
        Language::Zh,
        Language::Pt,
    ];
    let mut seen = std::collections::BTreeSet::new();
    for language in languages {
        let text = title(CODE, language).expect("a title");
        assert!(!text.is_empty());
        seen.insert(text);
    }
    assert_eq!(seen.len(), 8);
}

#[test]
fn a_byte_order_mark_and_a_file_with_the_marker_alone_are_still_refused() {
    let s = KicadSettings::default();
    for text in [
        "\u{feff}PCBNEW-BOARD",
        "\r\n\r\nEESchema-LIBRARY Version 2.4",
    ] {
        let d = read_pcb(text.as_bytes(), &s, &mut ids()).err().unwrap();
        assert!(is_refused(&d), "{text:?}");
    }
}

#[test]
fn the_marker_with_random_text_after_it_is_always_refused_and_never_panics() {
    let s = KicadSettings::default();
    let mut state = 0xD1B5_4A32_192F_E3C7u64;
    let mut step = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for round in 0..600 {
        let (text, _) = FILES[round % FILES.len()];
        let mut bytes = text.as_bytes().to_vec();
        let extra = (step() % 300) as usize;
        for _ in 0..extra {
            bytes.push((step() >> 20) as u8);
        }
        let reader = round % 4;
        let failure = match reader {
            0 => read_pcb(&bytes, &s, &mut ids()).err(),
            1 => read_schematic(&bytes, &s, &mut ids()).err(),
            2 => read_symbol_library(&bytes, &s, &mut ids()).err(),
            _ => read_footprint(&bytes, &s, &mut ids()).err(),
        };
        let d = failure.expect("an older format was read");
        assert!(is_refused(&d), "{d:?}");
        let out = KicadImporter::default().import(&bytes);
        assert!(!out.usable);
    }
}

/// A board as KiCad 5 wrote it: the words `module` and `host`, a numbered layer table with no
/// quotes, a net class in the board and the angle of the arc of the outline.
const BOARD_V5: &str = "(kicad_pcb (version 20171130) (host pcbnew 5.1.6)
  (general (thickness 1.6) (drawings 4) (tracks 1) (zones 0) (modules 1) (nets 2))
  (page A4)
  (layers
    (0 F.Cu signal)
    (31 B.Cu signal)
    (36 B.SilkS user)
    (37 F.SilkS user)
    (38 B.Mask user)
    (39 F.Mask user)
    (44 Edge.Cuts user)
  )
  (setup (last_trace_width 0.25) (trace_clearance 0.2) (zone_clearance 0.508))
  (net 0 \"\")
  (net 1 GND)
  (net_class Default \"This is the default net class.\" (clearance 0.2) (trace_width 0.25) (via_dia 0.8) (via_drill 0.4) (add_net GND))
  (module Resistor_SMD:R_0603 (layer F.Cu) (tedit 5B301BBE) (tstamp 5F000001) (at 20 10 90)
    (fp_text reference R1 (at 0 -1.43 90) (layer F.SilkS) (effects (font (size 1 1) (thickness 0.15))))
    (fp_text value 10k (at 0 1.43 90) (layer F.Fab) (effects (font (size 1 1) (thickness 0.15))))
    (pad 1 smd rect (at -0.825 0 90) (size 0.8 0.95) (layers F.Cu F.Paste F.Mask) (net 1 GND))
    (pad 2 smd rect (at 0.825 0 90) (size 0.8 0.95) (layers F.Cu F.Paste F.Mask)))
  (gr_line (start 0 0) (end 50 0) (angle 90) (layer Edge.Cuts) (width 0.15))
  (gr_line (start 50 0) (end 50 30) (angle 90) (layer Edge.Cuts) (width 0.15))
  (gr_line (start 50 30) (end 0 30) (angle 90) (layer Edge.Cuts) (width 0.15))
  (gr_line (start 0 30) (end 0 0) (angle 90) (layer Edge.Cuts) (width 0.15))
  (segment (start 20 10) (end 30 10) (width 0.25) (layer F.Cu) (net 1))
  (via (at 30 10) (size 0.8) (drill 0.4) (layers F.Cu B.Cu) (net 1))
  (zone (net 1) (net_name GND) (layer B.Cu) (tstamp 5F000002) (hatch edge 0.508)
    (connect_pads (clearance 0.508))
    (min_thickness 0.254)
    (fill yes (arc_segments 16) (thermal_gap 0.508) (thermal_bridge_width 0.508))
    (polygon (pts (xy 1 1) (xy 49 1) (xy 49 29) (xy 1 29)))
  )
)";

fn version_warning(diagnostics: &[Diagnostic]) -> Option<&Diagnostic> {
    diagnostics
        .iter()
        .find(|d| d.code.as_deref() == Some("PHOENIX-KICAD-009"))
}

#[test]
fn a_board_of_kicad_5_is_read_and_the_finding_names_its_version() {
    let s = KicadSettings::default();
    let read = read_pcb(BOARD_V5.as_bytes(), &s, &mut ids()).unwrap();
    assert_eq!(read.version, "20171130");
    let b = &read.board;
    assert_eq!(b.components.len(), 1);
    assert_eq!(b.footprints.len(), 1);
    assert_eq!(b.tracks.len(), 1);
    assert_eq!(b.vias.len(), 1);
    assert_eq!(b.zones.len(), 1);
    let refdes: Vec<&str> = b.components.values().map(|c| c.refdes.as_str()).collect();
    assert_eq!(refdes, ["R1"]);
    let d = version_warning(&read.diagnostics).expect("a finding about the version");
    assert_eq!(d.severity, Severity::Warning);
    assert!(d.message.contains("20171130"), "{}", d.message);
    assert!(d.message.contains("older"), "{}", d.message);
}

#[test]
fn the_boards_of_kicad_4_and_5_say_they_are_older_and_a_missing_version_says_so() {
    let s = KicadSettings::default();
    for (head, found) in [
        ("(kicad_pcb (version 3) (host pcbnew 4.0.7)", "3"),
        ("(kicad_pcb (version 4) (host pcbnew 4.0.7)", "4"),
        (
            "(kicad_pcb (version 20171130) (host pcbnew 5.1.6)",
            "20171130",
        ),
        ("(kicad_pcb (host pcbnew 4.0.7)", "none"),
        ("(kicad_pcb (version old)", "old"),
    ] {
        let text = format!("{head} (layers (0 F.Cu signal) (31 B.Cu signal)))");
        let read = read_pcb(text.as_bytes(), &s, &mut ids()).unwrap();
        let d = version_warning(&read.diagnostics).unwrap_or_else(|| panic!("{head}"));
        assert_eq!(d.severity, Severity::Warning, "{head}");
        assert!(d.message.contains(found), "{head}: {}", d.message);
    }
}

#[test]
fn a_footprint_of_kicad_5_without_a_version_is_read_with_a_finding_that_says_why() {
    let s = KicadSettings::default();
    let text = "(module R_0603 (layer F.Cu) (tedit 5A02FE80)
  (descr \"Resistor SMD 0603\")
  (tags \"resistor\")
  (attr smd)
  (fp_text reference REF** (at 0 -1.43) (layer F.SilkS) (effects (font (size 1 1) (thickness 0.15))))
  (fp_text value R_0603 (at 0 1.43) (layer F.Fab) (effects (font (size 1 1) (thickness 0.15))))
  (pad 1 smd rect (at -0.825 0) (size 0.8 0.95) (layers F.Cu F.Paste F.Mask))
  (pad 2 smd rect (at 0.825 0) (size 0.8 0.95) (layers F.Cu F.Paste F.Mask))
  (model ${KISYS3DMOD}/R_0603.wrl (at (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0))))";
    let read = read_footprint(text.as_bytes(), &s, &mut ids()).unwrap();
    assert_eq!(read.footprint.pads.len(), 2);
    let d = version_warning(&read.diagnostics).expect("a finding about the version");
    assert_eq!(d.severity, Severity::Warning);
    assert!(d.message.contains("module"), "{}", d.message);
    assert!(d.message.contains("no version"), "{}", d.message);
}

#[test]
fn a_board_of_kicad_5_cut_at_every_byte_never_panics() {
    let s = KicadSettings::default();
    let bytes = BOARD_V5.as_bytes();
    for cut in 0..bytes.len() {
        // a cut in the middle of a character gives bytes that are not UTF-8, which is also read
        let _ = read_pcb(&bytes[..cut], &s, &mut ids());
    }
}
