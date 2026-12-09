// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/tests/legacy_readers.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The readers of the older text formats of KiCad that only report (`.sch`, `.net`, `.cmp`, `.pro`,
//! `.brd`), through the single entry point `read_legacy_info`. Every file is written by hand in
//! this test. The last test reads a private collection of real files when the variable
//! `EH3D_CORPUS` names it, and is ignored otherwise.

use std::collections::BTreeMap;

use eh3d_phoenix_kicad::{read_legacy_info, KicadSettings, LegacyInfo};

fn settings() -> KicadSettings {
    KicadSettings::default()
}

const TOP: &str = "EESchema Schematic File Version 4\nEELAYER 30 0\nEELAYER END\n$Descr A4 11693 8268\nencoding utf-8\nSheet 1 2\nTitle \"Demo \\\"top\\\"\"\nDate \"\"\nRev \"A\"\nComp \"\"\nComment1 \"\"\n$EndDescr\n$Comp\nL Device:R R1\nU 1 1 5A000001\nP 4000 3000\nF 0 \"R1\" H 4030 3050 50  0000 L CNN\nF 1 \"10k\" H 4030 2950 50  0000 L CNN\nF 2 \"Resistor_SMD:R_0603\" V 3930 3000 50  0001 C CNN\nF 3 \"~\" H 4000 3000 50  0001 C CNN\n\t1    4000 3000\n\t1    0    0    -1  \n$EndComp\n$Comp\nL power:GND #PWR01\nU 1 1 5A000009\nP 4000 3500\nF 0 \"#PWR01\" H 4000 3250 50  0001 C CNN\nF 1 \"GND\" H 4005 3327 50  0000 C CNN\n\t1    4000 3500\n\t1    0    0    -1  \n$EndComp\nWire Wire Line\n\t4000 3150 4000 3350\nConnection ~ 4000 3150\nText Label 3000 3000 0 60 ~ 0\nIN\nText GLabel 2500 3000 2 50 Input ~ 0\nSDA\n$Sheet\nS 6000 3000 800 600\nU 5A00000A\nF0 \"power\" 50\nF1 \"power.sch\" 50\nF2 \"VIN\" I L 6000 3100 50 \n$EndSheet\n$Sheet\nS 7000 3000 800 600\nU 5A00000B\nF0 \"again\" 50\nF1 \"power.sch\" 50\n$EndSheet\n$EndSCHEMATC\n";

const POWER: &str = "EESchema Schematic File Version 4\nEELAYER 30 0\nEELAYER END\n$Descr A4 11693 8268\nSheet 2 2\nTitle \"Power\"\n$EndDescr\n$Comp\nL Device:C C1\nU 1 1 5A00000C\nP 1000 1000\nF 0 \"C1\" H 1000 1000 50  0000 L CNN\nF 1 \"100nF\" H 1000 1000 50  0000 L CNN\nF 2 \"\" H 1000 1000 50  0001 C CNN\n$EndComp\nText HLabel 900 1000 0 50 Input ~ 0\nVIN\n$EndSCHEMATC\n";

const NET: &str = "(export (version D)\n  (design (source top.sch) (tool \"Eeschema\"))\n  (components\n    (comp (ref R1) (value 10k) (footprint Resistor_SMD:R_0603) (libsource (lib Device) (part R)) (sheetpath (names /) (tstamps /)) (tstamp 5A000001))\n    (comp (ref C1) (value 100nF) (libsource (lib Device) (part C)) (sheetpath (names /power/) (tstamps /5A00000A/)) (tstamp 5A00000C)))\n  (nets\n    (net (code 1) (name \"/IN\") (node (ref R1) (pin 1)))\n    (net (code 2) (name VIN) (node (ref C1) (pin 1)))))\n";

const CMP: &str = "Cmp-Mod V01 Created by CvPcb (5.1.6) date = Mon 01 Jan 2000\n\nBeginCmp\nTimeStamp = /5A000001;\nReference = R1;\nValeurCmp = 10k;\nIdModule  = Resistor_SMD:R_0603;\nEndCmp\n\nBeginCmp\nTimeStamp = /5A00000A/5A00000C;\nReference = C1;\nValeurCmp = 100nF;\nIdModule  = ;\nEndCmp\n\nEndListe\n";

const PRO: &str = "update=Mon 01 Jan 2000 00:00:00\nversion=1\nlast_client=kicad\n[general]\nversion=1\nBoardNm=demo.brd\n[pcbnew]\nversion=1\nLastNetListRead=demo.net\n[eeschema]\nversion=1\n[eeschema/libraries]\nLibName1=Device\nLibName2=power\n";

const BRD: &str = "PCBNEW-BOARD Version 1 date Mon 01 Jan 2000\n\n$GENERAL\nencoding utf-8\nLayerCount 2\nNmodule 1\nNnets 2\n$EndGENERAL\n$EQUIPOT\nNa 0 \"\"\n$EndEQUIPOT\n$EQUIPOT\nNa 1 \"GND\"\n$EndEQUIPOT\n$MODULE R_0603\n$PAD\n$EndPAD\n$EndMODULE R_0603\n$TRACK\nPo 0 1 2 3 4 5 -1\nDe 15 0 1 0 C00000\n$EndTRACK\n$EndBOARD\n";

fn read(text: &str) -> Result<LegacyInfo, eh3d_phoenix_kicad::KicadError> {
    let mut loader = |name: &str| (name == "power.sch").then(|| POWER.as_bytes().to_vec());
    read_legacy_info(text.as_bytes(), "top.sch", &settings(), &mut loader)
}

#[test]
fn the_five_files_of_one_project_agree_with_each_other() {
    let LegacyInfo::Schematic(sch) = read(TOP).unwrap() else {
        panic!("not a schematic");
    };
    // the first sheet and the sheet below it, used twice
    assert_eq!(sch.sheets.len(), 3);
    assert_eq!(sch.component_count(), 4);
    assert_eq!(sch.sheets[0].title, "Demo \"top\"");
    assert_eq!(sch.sheets[1].name, "power");
    assert_eq!(sch.sheets[2].name, "again");
    assert_eq!(sch.finding_count(), 0, "{:?}", sch.findings);

    let LegacyInfo::Netlist(net) = read(NET).unwrap() else {
        panic!("not a netlist");
    };
    let LegacyInfo::Assignments(cmp) = read(CMP).unwrap() else {
        panic!("not assignments");
    };
    let LegacyInfo::Project(pro) = read(PRO).unwrap() else {
        panic!("not a project");
    };
    let LegacyInfo::Board(brd) = read(BRD).unwrap() else {
        panic!("not a board");
    };

    // every reference of the netlist and of the assignments is a symbol of the schematic
    let in_schematic: Vec<&str> = sch
        .sheets
        .iter()
        .flat_map(|s| s.components.iter())
        .filter(|c| !c.is_power())
        .map(|c| c.reference.as_str())
        .collect();
    for c in &net.components {
        assert!(
            in_schematic.contains(&c.reference.as_str()),
            "{}",
            c.reference
        );
        assert_eq!(cmp.entry(&c.reference).unwrap().value, c.value);
    }
    assert_eq!(net.components.len(), cmp.entries.len());
    assert_eq!(
        net.component("R1").unwrap().footprint,
        cmp.entry("R1").unwrap().footprint
    );
    assert_eq!(cmp.unassigned(), 1);
    assert_eq!(pro.libraries, vec!["Device", "power"]);
    assert_eq!(
        pro.section("pcbnew").unwrap().get("LastNetListRead"),
        Some("demo.net")
    );
    assert_eq!(brd.modules(), 1);
    assert_eq!(brd.nets(), 2);
    assert!(brd.count_differences().is_empty());
    assert_eq!(net.nets.len(), 2);
}

#[test]
fn the_kind_is_told_from_the_first_lines_and_not_from_the_name() {
    for (text, kind) in [
        (TOP, "schematic"),
        (NET, "netlist"),
        (CMP, "assignments"),
        (PRO, "project"),
        (BRD, "board"),
    ] {
        assert_eq!(read(text).unwrap().kind_name(), kind);
    }
}

#[test]
fn a_cycle_of_sheets_the_hostile_names_and_a_deep_chain_are_findings_and_never_loops() {
    let sheet = |files: &[&str]| {
        let mut text = String::from("EESchema Schematic File Version 4\n");
        for f in files {
            text.push_str(&format!(
                "$Sheet\nS 1 1 2 2\nU 1\nF0 \"x\" 50\nF1 \"{f}\" 50\n$EndSheet\n"
            ));
        }
        text.push_str("$EndSCHEMATC\n");
        text
    };
    // a.sch -> b.sch -> a.sch, and a name that leaves the folder, and one with a drive
    let files: BTreeMap<&str, String> = BTreeMap::from([
        ("a.sch", sheet(&["b.sch", "../x.sch", "C:/x.sch", "/x.sch"])),
        ("b.sch", sheet(&["a.sch", "top.sch"])),
    ]);
    let mut loader = |name: &str| files.get(name).map(|t| t.clone().into_bytes());
    let root = sheet(&["a.sch"]);
    let info = read_legacy_info(root.as_bytes(), "top.sch", &settings(), &mut loader).unwrap();
    let LegacyInfo::Schematic(t) = info else {
        panic!("not a schematic");
    };
    assert_eq!(t.sheets.len(), 3);
    let texts: Vec<String> = t
        .sheets
        .iter()
        .flat_map(|s| s.findings.iter())
        .chain(t.findings.iter())
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        texts
            .iter()
            .filter(|m| m.contains("not entered again"))
            .count(),
        2,
        "{texts:?}"
    );
    assert_eq!(
        texts
            .iter()
            .filter(|m| m.contains("leaves the folder"))
            .count(),
        3,
        "{texts:?}"
    );
}

#[test]
fn the_text_encodings_that_are_not_accepted_are_refused_for_every_kind() {
    for text in [TOP, NET, CMP, PRO, BRD] {
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let mut loader = |_: &str| None;
        let e = read_legacy_info(&utf16, "x", &settings(), &mut loader).unwrap_err();
        assert_eq!(e.code(), "PHOENIX-KICAD-012");
        // Latin-1: the same text with a byte that is not UTF-8 in a comment-like place
        let mut latin1 = text.as_bytes().to_vec();
        latin1.extend_from_slice(b"\n\xE9\n");
        let e = read_legacy_info(&latin1, "x", &settings(), &mut loader).unwrap_err();
        assert_eq!(e.code(), "PHOENIX-KICAD-012");
        // a byte order mark in front is taken off
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(text.as_bytes());
        assert!(read_legacy_info(&bom, "x", &settings(), &mut loader).is_ok());
    }
}

#[test]
fn every_kind_is_refused_when_it_is_cut_at_any_byte_and_never_panics() {
    for text in [TOP, NET, CMP, BRD] {
        let bytes = text.as_bytes();
        let mut refused = 0usize;
        for cut in 0..bytes.len() - 1 {
            let mut loader = |name: &str| (name == "power.sch").then(|| POWER.as_bytes().to_vec());
            match read_legacy_info(&bytes[..cut], "top.sch", &settings(), &mut loader) {
                Ok(_) => {
                    // only a text whose last bytes are blanks can still be whole
                    assert!(text[cut..].trim().is_empty(), "{cut}");
                }
                Err(_) => refused += 1,
            }
        }
        assert!(refused > bytes.len() / 2);
    }
}

#[test]
fn the_limits_are_hard_for_every_kind() {
    let tiny = KicadSettings {
        max_file_bytes: 20,
        ..settings()
    };
    let lines = KicadSettings {
        legacy_max_line_bytes: 12,
        ..settings()
    };
    let none = KicadSettings {
        legacy_max_components: 1,
        ..settings()
    };
    for text in [TOP, NET, CMP, PRO, BRD] {
        let mut loader = |name: &str| (name == "power.sch").then(|| POWER.as_bytes().to_vec());
        for s in [&tiny, &lines] {
            let e = read_legacy_info(text.as_bytes(), "top.sch", s, &mut loader);
            // the s-expression netlist has no lines of its own
            if text.starts_with("(export") && s.legacy_max_line_bytes == 12 {
                continue;
            }
            assert_eq!(
                e.unwrap_err().code(),
                "PHOENIX-KICAD-002",
                "{}",
                &text[..10]
            );
        }
    }
    let mut loader = |name: &str| (name == "power.sch").then(|| POWER.as_bytes().to_vec());
    for text in [TOP, NET, CMP] {
        let e = read_legacy_info(text.as_bytes(), "top.sch", &none, &mut loader).unwrap_err();
        assert_eq!(e.code(), "PHOENIX-KICAD-002");
    }
}

/// A short hash of the bytes of a file, so that a report names a file without naming it.
fn short_hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:08x}", h >> 32)
}

/// A schematic that stops before its last line, `$EndSCHEMATC`: refusing it as truncated is right.
fn is_cut_schematic(bytes: &[u8]) -> bool {
    bytes.starts_with(b"EESchema Schematic File Version")
        && !bytes
            .split(|b| *b == b'\n')
            .any(|line| line.trim_ascii_end() == b"$EndSCHEMATC")
}

#[test]
fn a_schematic_that_holds_only_its_first_line_is_truncated() {
    let text = "EESchema Schematic File Version 4\n";
    let e = read(text).unwrap_err();
    assert_eq!(e.code(), "PHOENIX-KICAD-004");
    assert!(is_cut_schematic(text.as_bytes()));
    assert!(!is_cut_schematic(POWER.as_bytes()));
    assert!(!is_cut_schematic(POWER.replace('\n', "\r\n").as_bytes()));
}

fn collect(folder: &std::path::Path, depth: usize, out: &mut Vec<std::path::PathBuf>) {
    let Ok(read) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth < 10 {
                collect(&path, depth + 1, out);
            }
        } else if path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "sch" | "net" | "cmp" | "pro" | "brd"
            )
        }) {
            out.push(path);
        }
        if out.len() >= 20_000 {
            return;
        }
    }
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn the_private_collection_is_read_without_a_panic_and_with_known_refusals_only() {
    // the workflow of the private samples sets EH3D_CORPUS_REQUIRED: there a missing folder is a failure
    let required = std::env::var_os("EH3D_CORPUS_REQUIRED").is_some();
    let Some(root) = std::env::var_os("EH3D_CORPUS") else {
        assert!(
            !required,
            "EH3D_CORPUS is not set and EH3D_CORPUS_REQUIRED is"
        );
        println!("SKIPPED: EH3D_CORPUS is not set");
        return;
    };
    let root = std::path::PathBuf::from(root);
    if !root.is_dir() {
        assert!(!required, "EH3D_CORPUS does not name a folder");
        println!("SKIPPED: EH3D_CORPUS does not name a folder");
        return;
    }
    let mut files = Vec::new();
    collect(&root, 0, &mut files);
    files.sort();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut unexpected: Vec<String> = Vec::new();
    for path in &files {
        let Ok(meta) = std::fs::metadata(path) else {
            continue;
        };
        if meta.len() > 32 * 1024 * 1024 {
            *counts.entry("too big for the test".to_owned()).or_insert(0) += 1;
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else {
            *counts.entry("could not be read".to_owned()).or_insert(0) += 1;
            unexpected.push("a file could not be read".to_owned());
            continue;
        };
        let folder = path
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        let mut loader = |name: &str| {
            if !eh3d_phoenix_kicad::is_safe_relative_name(name) {
                return None;
            }
            std::fs::read(folder.join(name.replace('\\', "/"))).ok()
        };
        let root_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let result = read_legacy_info(&bytes, root_name, &settings(), &mut loader);
        let label = match &result {
            Ok(info) => format!("read {}", info.kind_name()),
            Err(e) => e.code().to_owned(),
        };
        *counts.entry(label).or_insert(0) += 1;
        if let Ok(info) = &result {
            if info.finding_count() > 0 {
                *counts.entry("read with findings".to_owned()).or_insert(0) += 1;
            }
        }
        // refusals that are expected: another program's file with the same extension, text in
        // Latin-1 or UTF-16, which the owner decided to refuse, and a schematic that really is cut
        if let Err(e) = &result {
            let cut = e.code() == "PHOENIX-KICAD-004" && is_cut_schematic(&bytes);
            if !cut && !matches!(e.code(), "PHOENIX-KICAD-003" | "PHOENIX-KICAD-012") {
                unexpected.push(format!("{} {}", e.code(), short_hash(&bytes)));
            }
        }
    }
    println!("files looked at: {}", files.len());
    for (label, n) in &counts {
        println!("  {label}: {n}");
    }
    // a folder with no file of these kinds proves nothing: the test fails
    assert!(
        !files.is_empty(),
        "no file of the older formats was found in the private folder"
    );
    assert!(
        unexpected.is_empty(),
        "refused for a reason that is not expected: {}",
        unexpected.join(", ")
    );
}
