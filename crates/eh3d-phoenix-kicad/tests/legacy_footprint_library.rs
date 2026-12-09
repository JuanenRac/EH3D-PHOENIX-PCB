// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/tests/legacy_footprint_library.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The footprint libraries of KiCad 5 and before (`.mod`, `PCBNEW-LibModule-V1`): read into the
//! footprints of the board model when the setting `legacy_formats` is on, refused with
//! `PHOENIX-KICAD-018` when it is off. Every file is written by hand for these tests, one record
//! at a time.

use eh3d_phoenix_board::PadShape;
use eh3d_phoenix_hub::{Confidence, Importer};
use eh3d_phoenix_kicad::{
    read_footprint, read_legacy_footprints, sequential_ids, KicadImporter, KicadSettings,
};

fn on() -> KicadSettings {
    KicadSettings::parse("legacy_formats = 1").unwrap()
}

/// Two footprints: a through-hole one with a round pad, a rectangle, a trapezoid and a hole that
/// is not plated, and a surface one on the back of the board with a pad that is turned.
fn library() -> String {
    let lines = [
        "PCBNEW-LibModule-V1  Mon 01 Jan 2001 00:00:00 AM UTC",
        "# encoding utf-8",
        "Units mm",
        "$INDEX",
        "HEADER",
        "BACK",
        "$EndINDEX",
        "$MODULE HEADER",
        "Po 0 0 0 15 00000000 00000000 ~~",
        "Li HEADER",
        "T0 0 -2 1 1 0 0.15 N V 21 N \"REF**\"",
        "T1 0 2 1 1 0 0.15 N V 21 N \"HEADER\"",
        "DS -1 -1 1 -1 0.15 21",
        "DP 0 0 0 0 3 0.1 21",
        "Dl -1 -1",
        "Dl 1 -1",
        "Dl 0 1",
        "$PAD",
        "Sh \"1\" C 1.6 1.6 0 0 0",
        "Dr 0.8 0 0",
        "At STD N 00E0FFFF",
        "Ne 0 \"\"",
        "Po 0 0",
        "$EndPAD",
        "$PAD",
        "Sh \"2\" R 1.6 1.6 0 0 0",
        "Dr 0.8 0 0",
        "At STD N 00E0FFFF",
        "Ne 0 \"\"",
        "Po 2.54 0",
        "$EndPAD",
        "$PAD",
        "Sh \"3\" T 2 1 0.4 0 0",
        "Dr 0 0 0",
        "At SMD N 00888000",
        "Ne 0 \"\"",
        "Po 5.08 0",
        "$EndPAD",
        "$PAD",
        "Sh \"\" C 3 3 0 0 0",
        "Dr 3 0 0",
        "At HOLE N 00E0FFFF",
        "Ne 0 \"\"",
        "Po 0 5",
        "$EndPAD",
        "$EndMODULE HEADER",
        "$MODULE BACK",
        "Po 0 0 0 0 00000000 00000000 ~~",
        "At VIRTUAL",
        "T0 0 0 1 1 0 0.15 N V 21 N \"REF**\"",
        "$PAD",
        "Sh \"A\" R 2 1 0 0 450",
        "Dr 0 0 0",
        "At SMD N 00440001",
        "Ne 0 \"\"",
        "Po 0 0",
        ".LocalClearance 0.3",
        "$EndPAD",
        "$EndMODULE BACK",
        "$EndLIBRARY",
        "",
    ];
    lines.join("\n")
}

#[test]
fn the_library_gives_each_footprint_with_its_pads() {
    let mut ids = sequential_ids().unwrap();
    let lib = read_legacy_footprints(library().as_bytes(), &on(), &mut ids).unwrap();
    assert_eq!(lib.unit, "mm");
    assert_eq!(lib.footprints.len(), 2);
    let header = &lib.footprints[0];
    assert_eq!(header.footprint.name, "HEADER");
    assert_eq!(header.footprint.pads.len(), 4);
    let pad = |n: &str| {
        header
            .footprint
            .pads
            .values()
            .find(|p| p.number == n)
            .unwrap()
    };
    assert!(matches!(pad("1").shape, PadShape::Circle { .. }));
    assert_eq!(pad("1").drill.map(|d| d.get()), Some(800_000));
    assert!(pad("1").plated);
    assert!(matches!(pad("2").shape, PadShape::Rect { .. }));
    assert_eq!(pad("2").at.x_nm.get(), 2_540_000);
    // the trapezoid is read as the rectangle inside it (the second size is shorter by 0.4)
    match pad("3").shape {
        PadShape::Rect { width, height } => {
            assert_eq!((width.get(), height.get()), (2_000_000, 600_000));
        }
        ref other => panic!("{other:?}"),
    }
    let hole = pad("");
    assert!(!hole.plated && hole.is_npth());
    assert_eq!(hole.at.y_nm.get(), -5_000_000);
    let back = &lib.footprints[1];
    assert_eq!(back.footprint.pads.len(), 1);
    let a = back.footprint.pads.values().next().unwrap();
    assert_eq!(a.rotation.get(), 45_000_000);
    // the copper layer of bit 0, the back paste and the back mask
    assert_eq!(a.layers.len(), 3);
    // the polygon, the line and the 3D-less drawing are counted as left out
    let lost = header
        .quality
        .dropped
        .iter()
        .find(|i| i.category == "footprint graphics, texts and 3D models")
        .map(|i| i.count);
    assert_eq!(lost, Some(2));
    // the clearance of the pad and the part that is not fitted are warnings
    let warnings: Vec<&str> = lib
        .diagnostics
        .iter()
        .filter(|d| d.code.as_deref() == Some("PHOENIX-KICAD-007"))
        .map(|d| d.message.as_str())
        .collect();
    assert!(
        warnings.iter().any(|m| m.contains("clearance")),
        "{warnings:?}"
    );
    assert!(
        warnings.iter().any(|m| m.contains("not fitted")),
        "{warnings:?}"
    );
}

#[test]
fn the_setting_decides_and_the_default_refuses() {
    let text = library();
    let mut ids = sequential_ids().unwrap();
    let off =
        read_legacy_footprints(text.as_bytes(), &KicadSettings::default(), &mut ids).unwrap_err();
    assert_eq!(off.code.as_deref(), Some("PHOENIX-KICAD-018"));
    assert!(off.message.contains("legacy_formats"), "{}", off.message);
    // the reader of a single footprint never reads a library, with the setting on or off
    for settings in [KicadSettings::default(), on()] {
        let e = read_footprint(text.as_bytes(), &settings, &mut ids).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-018"));
    }
    assert!(KicadSettings::parse("legacy_formats = 2").is_err());
}

#[test]
fn the_importer_reads_the_library_only_with_the_setting_on() {
    let text = library();
    let off = KicadImporter::default().import(text.as_bytes());
    assert!(!off.usable);
    assert_eq!(
        off.diagnostics[0].code.as_deref(),
        Some("PHOENIX-KICAD-018")
    );
    let importer = KicadImporter { settings: on() };
    let out = importer.import(text.as_bytes());
    assert!(out.usable, "{:?}", out.diagnostics);
    assert_eq!(out.kind, "footprint library");
    assert_eq!(out.version, "1");
    let kept = out.quality.kept.iter().find(|i| i.category == "footprints");
    assert_eq!(kept.map(|i| i.count), Some(2));
    assert!(importer.extensions().contains(&"mod"));
    assert_eq!(importer.sniff("mod", text.as_bytes()), Confidence::Yes);
    assert_eq!(importer.sniff("txt", b"hello"), Confidence::No);
}

#[test]
fn a_damaged_library_is_read_as_far_as_it_goes_and_says_what_is_wrong() {
    let mut ids = sequential_ids().unwrap();
    let broken = library().replace("Sh \"2\" R 1.6 1.6 0 0 0", "Sh \"2\" R 1.6");
    let lib = read_legacy_footprints(broken.as_bytes(), &on(), &mut ids).unwrap();
    assert_eq!(lib.footprints[0].footprint.pads.len(), 3);
    assert!(lib
        .diagnostics
        .iter()
        .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-005")));
    let lost = lib
        .quality
        .dropped
        .iter()
        .find(|i| i.category == "pads that could not be read");
    assert_eq!(lost.map(|i| i.count), Some(1));
    // a unit that is not read refuses the whole file: every length would be wrong
    let inches = library().replace("Units mm", "Units inches");
    assert!(read_legacy_footprints(inches.as_bytes(), &on(), &mut ids).is_err());
    // a size that does not fit the model and a position that is not a number
    let huge = library().replace("Po 2.54 0", "Po 99999999999 0");
    let lib = read_legacy_footprints(huge.as_bytes(), &on(), &mut ids).unwrap();
    assert_eq!(lib.footprints[0].footprint.pads.len(), 3);
}

#[test]
fn units_default_to_decimils() {
    let mut ids = sequential_ids().unwrap();
    let text = library()
        .replace("Units mm\n", "")
        .replace("1.6 1.6", "63 63");
    let lib = read_legacy_footprints(text.as_bytes(), &on(), &mut ids).unwrap();
    assert_eq!(lib.unit, "decimil");
    let pad = lib.footprints[0]
        .footprint
        .pads
        .values()
        .find(|p| p.number == "1")
        .unwrap();
    match pad.shape {
        PadShape::Circle { diameter } => assert_eq!(diameter.get(), 63 * 2540),
        ref other => panic!("{other:?}"),
    }
}

#[test]
fn every_cut_and_random_damage_is_survived_with_a_fixed_seed() {
    let text = library();
    let bytes = text.as_bytes();
    for cut in 0..=bytes.len() {
        let mut ids = sequential_ids().unwrap();
        let _ = read_legacy_footprints(&bytes[..cut], &on(), &mut ids);
    }
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut step = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..800 {
        let mut damaged = bytes.to_vec();
        for _ in 0..(step() % 8 + 1) {
            let at = (step() as usize) % damaged.len();
            damaged[at] = (step() >> 24) as u8;
        }
        let mut ids = sequential_ids().unwrap();
        let _ = read_legacy_footprints(&damaged, &on(), &mut ids);
    }
}

#[test]
fn limits_of_the_settings_are_kept() {
    let mut ids = sequential_ids().unwrap();
    let tight = KicadSettings::parse("legacy_formats = 1\nmax_items = 1").unwrap();
    let lib = read_legacy_footprints(library().as_bytes(), &tight, &mut ids).unwrap();
    assert_eq!(lib.footprints.len(), 1);
    assert!(lib
        .diagnostics
        .iter()
        .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-002")));
    let small = KicadSettings::parse("legacy_formats = 1\nmax_file_bytes = 40").unwrap();
    let e = read_legacy_footprints(library().as_bytes(), &small, &mut ids).unwrap_err();
    assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-002"));
}

#[test]
fn a_footprint_of_kicad_5_as_an_s_expression_reads_like_the_new_ones() {
    let text = "(module Part (layer F.Cu) (tedit 5A02FE80)
  (attr smd virtual)
  (fp_text reference REF** (at 0 0) (layer F.SilkS))
  (fp_arc (start 0 0) (end 1 0) (angle 90) (layer F.SilkS) (width 0.12))
  (pad 1 smd rect (at -1 0) (size 1 1) (layers F.Cu F.Paste F.Mask) (solder_paste_ratio -0.1))
  (pad 2 thru_hole oval (at 1 0 90) (size 1 2) (drill oval 0.6 1.2) (layers *.Cu *.Mask))
  (pad 3 connect rect (at 3 0) (size 1 1) (layers F.Cu)))";
    let mut ids = sequential_ids().unwrap();
    let read = read_footprint(text.as_bytes(), &KicadSettings::default(), &mut ids).unwrap();
    assert_eq!(read.footprint.pads.len(), 3);
    assert!(read
        .diagnostics
        .iter()
        .any(|d| d.message.contains("not fitted")));
    let two = read
        .footprint
        .pads
        .values()
        .find(|p| p.number == "2")
        .unwrap();
    assert_eq!(two.rotation.get(), 90_000_000);
    assert!(two.long_slot().is_some());
}
