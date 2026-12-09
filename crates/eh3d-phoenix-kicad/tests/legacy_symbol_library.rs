// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/tests/legacy_symbol_library.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The symbol libraries of KiCad 5 and before (`.lib`, `EESchema-LIBRARY`) and their descriptions
//! (`.dcm`, `EESchema-DOCLIB`): read into the symbols of the schematic model when the setting
//! `legacy_formats` is on, refused with `PHOENIX-KICAD-018` when it is off. Every file is written
//! by hand for these tests, one record at a time.

use eh3d_phoenix_hub::{Confidence, Hub, Importer};
use eh3d_phoenix_kicad::{
    read_legacy_symbol_docs, read_legacy_symbols, read_symbol_library, sequential_ids,
    KicadImporter, KicadSettings,
};

fn on() -> KicadSettings {
    KicadSettings::parse("legacy_formats = 1").unwrap()
}

/// A resistor with an alias, an op amp of two units with a style of its own for one pin, and a
/// supply symbol with a hidden power pin.
fn library() -> String {
    let lines = [
        "EESchema-LIBRARY Version 2.3",
        "#encoding utf-8",
        "#",
        "DEF R R 0 0 N Y 1 F N",
        "F0 \"R\" 80 0 50 V V C CNN",
        "F1 \"R\" 0 0 50 V V C CNN",
        "ALIAS R_Small R_US",
        "$FPLIST",
        " R_*",
        "$ENDFPLIST",
        "DRAW",
        "S -40 -100 40 100 0 1 10 N",
        "X ~ 1 0 150 50 D 50 50 1 1 P",
        "X ~ 2 0 -150 50 U 50 50 1 1 P",
        "ENDDRAW",
        "ENDDEF",
        "DEF OPA U 0 40 Y Y 2 L N",
        "DRAW",
        "P 4 1 1 10 -200 200 200 0 -200 -200 -200 200 f",
        "X OUT 1 300 0 100 L 50 50 1 1 O",
        "X IN- 2 -300 100 100 R 50 50 1 1 I",
        "X V+ 8 100 300 100 D 50 50 2 1 W",
        "X NC 7 0 0 100 R 50 50 1 2 N NI",
        "ENDDRAW",
        "ENDDEF",
        "DEF +5V #PWR 0 0 Y Y 1 F P",
        "DRAW",
        "X +5V 1 0 0 0 U 50 50 1 1 W N",
        "ENDDRAW",
        "ENDDEF",
        "#End Library",
        "",
    ];
    lines.join("\n")
}

fn docs() -> &'static str {
    "EESchema-DOCLIB  Version 2.0\n#\n$CMP R\nD Resistor\nK R res\nF ~\n$ENDCMP\n#\n$CMP OPA\nD Operational amplifier\n$ENDCMP\n#End Doc Library\n"
}

#[test]
fn the_library_gives_the_symbols_the_aliases_and_the_pins_of_every_unit() {
    let mut ids = sequential_ids().unwrap();
    let lib = read_legacy_symbols(library().as_bytes(), &on(), &mut ids).unwrap();
    assert_eq!(lib.version, "2.3");
    let mut names: Vec<&str> = lib.symbols.values().map(|s| s.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["+5V", "OPA", "R", "R_Small", "R_US"]);
    let opa = lib.symbols.values().find(|s| s.name == "OPA").unwrap();
    // the pins of both units; the pin of the second drawing style is not in the first
    assert_eq!(opa.pins.len(), 3);
    let out = opa.pins.values().find(|p| p.number == "1").unwrap();
    let at = out.at.unwrap();
    assert_eq!((at.x_nm.get(), at.y_nm.get()), (7_620_000, 0));
    // the drawing is counted as left out, once for each drawn symbol
    let lost = lib
        .quality
        .dropped
        .iter()
        .find(|i| i.category == "symbol graphics")
        .map(|i| i.count);
    assert_eq!(lost, Some(2));
    assert!(lib.diagnostics.is_empty(), "{:?}", lib.diagnostics);
}

#[test]
fn the_setting_decides_and_the_reader_of_current_files_never_reads_a_library() {
    let text = library();
    let mut ids = sequential_ids().unwrap();
    let off =
        read_legacy_symbols(text.as_bytes(), &KicadSettings::default(), &mut ids).unwrap_err();
    assert_eq!(off.code.as_deref(), Some("PHOENIX-KICAD-018"));
    assert!(off.message.contains("legacy_formats"), "{}", off.message);
    for settings in [KicadSettings::default(), on()] {
        let e = read_symbol_library(text.as_bytes(), &settings, &mut ids).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-018"));
    }
    let off = read_legacy_symbol_docs(docs().as_bytes(), &KicadSettings::default()).unwrap_err();
    assert_eq!(off.code.as_deref(), Some("PHOENIX-KICAD-018"));
}

#[test]
fn the_importer_reads_both_files_only_with_the_setting_on() {
    for (text, kind) in [
        (library(), "symbol library"),
        (docs().to_owned(), "symbol descriptions"),
    ] {
        let off = KicadImporter::default().import(text.as_bytes());
        assert!(!off.usable);
        assert_eq!(
            off.diagnostics[0].code.as_deref(),
            Some("PHOENIX-KICAD-018")
        );
        let importer = KicadImporter { settings: on() };
        let out = importer.import(text.as_bytes());
        assert!(out.usable, "{kind}: {:?}", out.diagnostics);
        assert_eq!(out.kind, kind);
        assert_eq!(importer.sniff("txt", text.as_bytes()), Confidence::Yes);
    }
    let importer = KicadImporter { settings: on() };
    assert!(importer.extensions().contains(&"lib") && importer.extensions().contains(&"dcm"));
    let mut hub = Hub::new();
    hub.register(Box::new(importer)).unwrap();
    let out = hub.import("parts.lib", library().as_bytes()).unwrap();
    assert!(out.usable);
    let kept = out.quality.kept.iter().find(|i| i.category == "symbols");
    assert_eq!(kept.map(|i| i.count), Some(5));
}

#[test]
fn damaged_libraries_are_read_as_far_as_they_go_and_say_what_is_wrong() {
    let mut ids = sequential_ids().unwrap();
    // a pin that is short is left out and said; the rest is read
    let short = library().replace("X OUT 1 300 0 100 L 50 50 1 1 O", "X OUT 1 300");
    let lib = read_legacy_symbols(short.as_bytes(), &on(), &mut ids).unwrap();
    let opa = lib.symbols.values().find(|s| s.name == "OPA").unwrap();
    assert_eq!(opa.pins.len(), 2);
    assert!(lib
        .diagnostics
        .iter()
        .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-005")));
    // a block that is not closed is left out
    let open = library().replace("ENDDEF\nDEF +5V", "DEF +5V");
    let lib = read_legacy_symbols(open.as_bytes(), &on(), &mut ids).unwrap();
    assert!(lib.symbols.values().all(|s| s.name != "+5V"));
    // a version after 2.4 and a file that is not a library are refused, not guessed
    let newer = library().replace("Version 2.3", "Version 2.5");
    assert!(read_legacy_symbols(newer.as_bytes(), &on(), &mut ids).is_err());
    assert!(read_legacy_symbols(b"(kicad_symbol_lib)", &on(), &mut ids).is_err());
    // the limits of the settings
    let tight = KicadSettings::parse("legacy_formats = 1\nmax_items = 1").unwrap();
    let lib = read_legacy_symbols(library().as_bytes(), &tight, &mut ids).unwrap();
    assert!(lib.symbols.len() <= 3);
    let small = KicadSettings::parse("legacy_formats = 1\nmax_file_bytes = 40").unwrap();
    let e = read_legacy_symbols(library().as_bytes(), &small, &mut ids).unwrap_err();
    assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-002"));
}

#[test]
fn the_descriptions_are_read_by_name() {
    let read = read_legacy_symbol_docs(docs().as_bytes(), &on()).unwrap();
    assert_eq!(read.version, "2.0");
    assert_eq!(read.docs.len(), 2);
    assert_eq!(read.docs[1].name, "OPA");
    assert_eq!(read.docs[1].description, "Operational amplifier");
    assert_eq!(read.docs[0].keywords, "R res");
}

#[test]
fn every_cut_and_damage_with_a_fixed_seed_is_survived() {
    let text = library();
    let bytes = text.as_bytes();
    for cut in 0..=bytes.len() {
        let mut ids = sequential_ids().unwrap();
        let _ = read_legacy_symbols(&bytes[..cut], &on(), &mut ids);
    }
    let mut state = 0xC0FF_EE15_BAD5_EED5u64;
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
        let _ = read_legacy_symbols(&damaged, &on(), &mut ids);
        let _ = read_legacy_symbol_docs(&damaged, &on());
    }
}
