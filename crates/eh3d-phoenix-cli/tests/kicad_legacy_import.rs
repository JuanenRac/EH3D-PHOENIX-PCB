// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/kicad_legacy_import.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `kicad-legacy-import` on files of KiCad 4 and 5 written by the test itself: a
//! schematic with the sheet it names, a netlist, the footprint assignments, a project and a board,
//! the findings and the exit codes, and the refusals of files that are empty, cut, in UTF-16 or
//! Latin-1, over a limit or of another kind.

use std::fs;
use std::path::Path;

use eh3d_phoenix_cli::run;
use serde_json::Value;

fn command(args: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> String {
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_owned()
}

const TOP: &str = "EESchema Schematic File Version 4\nEELAYER 30 0\nEELAYER END\n$Descr A4 11693 8268\nSheet 1 2\nTitle \"Top\"\n$EndDescr\n$Comp\nL Device:R R1\nU 1 1 5A000001\nP 4000 3000\nF 0 \"R1\" H 4030 3050 50  0000 L CNN\nF 1 \"10k\" H 4030 2950 50  0000 L CNN\nF 2 \"Resistor_SMD:R_0603\" V 3930 3000 50  0001 C CNN\n$EndComp\nWire Wire Line\n\t4000 3150 4000 3350\nConnection ~ 4000 3150\nText Label 3000 3000 0 60 ~ 0\nIN\n$Sheet\nS 6000 3000 800 600\nU 5A00000A\nF0 \"power\" 50\nF1 \"power.sch\" 50\n$EndSheet\n$EndSCHEMATC\n";

const POWER: &str = "EESchema Schematic File Version 4\n$Comp\nL Device:C C1\nU 1 1 5A00000C\nP 1000 1000\nF 0 \"C1\" H 1000 1000 50  0000 L CNN\nF 1 \"100nF\" H 1000 1000 50  0000 L CNN\n$EndComp\n$EndSCHEMATC\n";

const NET: &str = "(export (version D)\n  (design (source top.sch) (tool \"Eeschema\"))\n  (components\n    (comp (ref R1) (value 10k) (footprint Resistor_SMD:R_0603) (libsource (lib Device) (part R)) (sheetpath (names /) (tstamps /)) (tstamp 5A000001)))\n  (nets\n    (net (code 1) (name \"/IN\") (node (ref R1) (pin 1)) (node (ref U9) (pin 2)))))\n";

const CMP: &str = "Cmp-Mod V01 Created by CvPcb (5.1.6)\n\nBeginCmp\nTimeStamp = /5A000001;\nReference = R1;\nValeurCmp = 10k;\nIdModule  = Resistor_SMD:R_0603;\nEndCmp\n\nEndListe\n";

const PRO: &str = "update=Mon 01 Jan 2000\nversion=1\nlast_client=kicad\n[eeschema/libraries]\nLibName1=Device\n[pcbnew]\nversion=1\n";

const BRD: &str = "PCBNEW-BOARD Version 1 date Mon 01 Jan 2000\n$GENERAL\nLayerCount 2\nNmodule 3\n$EndGENERAL\n$MODULE a\n$EndMODULE a\n$EndBOARD\n";

fn json_of(args: &[&str]) -> (i32, Value) {
    let (code, out, err) = command(args);
    assert_eq!(err, "", "{args:?}");
    (code, serde_json::from_str(&out).unwrap())
}

#[test]
fn a_schematic_with_its_sheet_is_reported_as_text_and_as_json() {
    let dir = tempfile::tempdir().unwrap();
    let top = write(dir.path(), "top.sch", TOP.as_bytes());
    write(dir.path(), "power.sch", POWER.as_bytes());
    let before = fs::read_dir(dir.path()).unwrap().count();
    let (code, text, err) = command(&["kicad-legacy-import", &top]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(
        text.contains("schematic: 2 sheet(s), 2 component(s)"),
        "{text}"
    );
    assert!(text.contains("top.sch"), "{text}");
    assert!(text.contains("power.sch as \"power\""), "{text}");
    assert!(text.contains("findings 0:"), "{text}");

    let (code, value) = json_of(&["kicad-legacy-import", "--json", &top]);
    assert_eq!(code, 0);
    assert_eq!(value["schema"], "phoenix-kicad-legacy-import/1");
    assert_eq!(value["kind"], "schematic");
    assert_eq!(value["components"], 2);
    let sheets = value["sheets"].as_array().unwrap();
    assert_eq!(sheets.len(), 2);
    assert_eq!(sheets[0]["title"], "Top");
    assert_eq!(sheets[0]["wires"], 1);
    assert_eq!(sheets[0]["junctions"], 1);
    assert_eq!(sheets[0]["labels"]["local"], 1);
    assert_eq!(sheets[0]["sheet_symbols"], 1);
    assert_eq!(sheets[0]["components"][0]["reference"], "R1");
    assert_eq!(sheets[0]["components"][0]["symbol"], "Device:R");
    assert_eq!(
        sheets[0]["components"][0]["footprint"],
        "Resistor_SMD:R_0603"
    );
    assert_eq!(sheets[1]["file"], "power.sch");
    assert_eq!(sheets[1]["parent"], 0);
    assert_eq!(sheets[1]["depth"], 1);
    assert_eq!(value["findings"].as_array().unwrap().len(), 0);
    // nothing was written
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), before);
}

#[test]
fn a_sheet_that_is_missing_makes_a_finding_and_exit_code_one() {
    let dir = tempfile::tempdir().unwrap();
    let top = write(dir.path(), "top.sch", TOP.as_bytes());
    let (code, text, err) = command(&["kicad-legacy-import", &top]);
    assert_eq!((code, err.as_str()), (1, ""));
    assert!(text.contains("findings 1:"), "{text}");
    assert!(text.contains("power.sch"), "{text}");
    let (code, value) = json_of(&["kicad-legacy-import", "--json", "--lang", "es", &top]);
    assert_eq!(code, 1);
    let findings = value["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["code"], "PHOENIX-KICAD-015");
    assert!(findings[0]["message"]
        .as_str()
        .unwrap()
        .starts_with("Falta un archivo del proyecto"));
    assert_eq!(value["sheets"].as_array().unwrap().len(), 1);
}

#[test]
fn a_sheet_that_names_itself_is_not_entered_again() {
    let dir = tempfile::tempdir().unwrap();
    let text = TOP.replace("power.sch", "top.sch");
    let top = write(dir.path(), "top.sch", text.as_bytes());
    let (code, value) = json_of(&["kicad-legacy-import", "--json", &top]);
    assert_eq!(code, 1);
    assert_eq!(value["sheets"].as_array().unwrap().len(), 1);
    assert!(value["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("not entered again"));
}

#[test]
fn the_netlist_the_assignments_the_project_and_the_board_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let net = write(dir.path(), "a.net", NET.as_bytes());
    let cmp = write(dir.path(), "a.cmp", CMP.as_bytes());
    let pro = write(dir.path(), "a.pro", PRO.as_bytes());
    let brd = write(dir.path(), "a.brd", BRD.as_bytes());

    // the netlist names a part that it does not list: a finding
    let (code, v) = json_of(&["kicad-legacy-import", "--json", &net]);
    assert_eq!(code, 1);
    assert_eq!(v["kind"], "netlist");
    assert_eq!(v["components"].as_array().unwrap().len(), 1);
    assert_eq!(v["components"][0]["footprint"], "Resistor_SMD:R_0603");
    assert_eq!(v["nets"][0]["name"], "/IN");
    assert_eq!(v["nets"][0]["nodes"], 2);
    assert_eq!(v["nodes"], 2);
    assert_eq!(v["findings"][0]["code"], "PHOENIX-KICAD-008");
    let (code, text, _) = command(&["kicad-legacy-import", &net]);
    assert_eq!(code, 1);
    assert!(
        text.contains("netlist (version D): 1 components, 1 nets, 2 nodes"),
        "{text}"
    );

    let (code, v) = json_of(&["kicad-legacy-import", "--json", &cmp]);
    assert_eq!(code, 0);
    assert_eq!(v["kind"], "assignments");
    assert_eq!(v["components"][0]["reference"], "R1");
    assert_eq!(v["unassigned"], 0);

    let (code, v) = json_of(&["kicad-legacy-import", "--json", &pro]);
    assert_eq!(code, 0);
    assert_eq!(v["kind"], "project");
    assert_eq!(v["last_client"], "kicad");
    assert_eq!(v["libraries"][0], "Device");
    assert_eq!(v["pcbnew"], true);
    assert_eq!(v["eeschema"], false);
    let (_, text, _) = command(&["kicad-legacy-import", &pro]);
    assert!(text.contains("[eeschema/libraries]: 1 entries"), "{text}");

    // the board declares three footprints and holds one: told, and not a finding
    let (code, v) = json_of(&["kicad-legacy-import", "--json", &brd]);
    assert_eq!(code, 0);
    assert_eq!(v["kind"], "board");
    assert_eq!(v["layers"], 2);
    assert_eq!(v["modules"], 1);
    assert_eq!(v["count_differences"][0]["count"], "Nmodule");
    assert_eq!(v["count_differences"][0]["declared"], 3);
    assert_eq!(v["count_differences"][0]["found"], 1);
    let (_, text, _) = command(&["kicad-legacy-import", &brd]);
    assert!(
        text.contains("Nmodule: the file declares 3, 1 found"),
        "{text}"
    );
}

#[test]
fn the_text_must_be_utf8_and_a_byte_order_mark_is_taken_off() {
    let dir = tempfile::tempdir().unwrap();
    let mut utf16 = vec![0xFF, 0xFE];
    utf16.extend(CMP.encode_utf16().flat_map(u16::to_le_bytes));
    let a = write(dir.path(), "utf16.cmp", &utf16);
    let latin1 = CMP
        .replace("CvPcb", "Cv\u{e9}")
        .chars()
        .map(|c| c as u32 as u8)
        .collect::<Vec<u8>>();
    let b = write(dir.path(), "latin1.cmp", &latin1);
    for path in [&a, &b] {
        let (code, out, err) = command(&["kicad-legacy-import", path]);
        assert_eq!((code, out.as_str()), (2, ""));
        assert!(err.starts_with("error PHOENIX-KICAD-012: "), "{err}");
        assert!(err.contains("not accepted"), "{err}");
    }
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend(CMP.as_bytes());
    let c = write(dir.path(), "bom.cmp", &bom);
    let (code, v) = json_of(&["kicad-legacy-import", "--json", &c]);
    assert_eq!(code, 0);
    assert_eq!(v["kind"], "assignments");
}

#[test]
fn files_that_are_not_of_the_older_formats_are_refused_with_exit_code_two() {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes) in [
        ("empty.sch", &b""[..]),
        ("blank.pro", b"\n\n"),
        (
            "eagle.sch",
            b"<?xml version=\"1.0\"?><eagle version=\"9.6.2\"/>",
        ),
        ("new.sch", b"(kicad_sch (version 20230121))"),
        (
            "lib.lib",
            b"EESchema-LIBRARY Version 2.4\n#encoding utf-8\n",
        ),
        ("old.net", b"# EESchema Netlist Version 1.1\n(\n"),
        ("hello.txt", b"hello"),
    ] {
        let path = write(dir.path(), name, bytes);
        let (code, out, err) = command(&["kicad-legacy-import", &path]);
        assert_eq!((code, out.as_str()), (2, ""), "{name}");
        assert!(
            err.starts_with("error PHOENIX-KICAD-003: "),
            "{name}: {err}"
        );
    }
    let lib = write(dir.path(), "lib2.lib", b"EESchema-LIBRARY Version 2.4\n");
    let (_, _, err) = command(&["kicad-legacy-import", &lib]);
    assert!(err.contains("kicad-import"), "{err}");
}

#[test]
fn a_file_cut_short_is_refused_with_the_code_of_a_cut_file() {
    let dir = tempfile::tempdir().unwrap();
    let cut = &TOP[..TOP.len() - "$EndSCHEMATC\n".len()];
    let path = write(dir.path(), "cut.sch", cut.as_bytes());
    let (code, out, err) = command(&["kicad-legacy-import", "--lang", "de", &path]);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(
        err.starts_with(
            "error PHOENIX-KICAD-004: Die KiCad-Datei endet, bevor sie vollständig ist"
        ),
        "{err}"
    );
}

#[test]
fn the_limits_come_from_the_settings_file() {
    let dir = tempfile::tempdir().unwrap();
    let top = write(dir.path(), "top.sch", TOP.as_bytes());
    write(dir.path(), "power.sch", POWER.as_bytes());
    for (cfg, what) in [
        ("legacy_max_components = 1\n", "the number of components"),
        ("legacy_max_line_bytes = 10\n", "the length of a line"),
        ("max_file_bytes = 100\n", "the size of the file"),
    ] {
        let config = write(dir.path(), "limits.cfg", cfg.as_bytes());
        let (code, out, err) = command(&["kicad-legacy-import", "--config", &config, &top]);
        assert_eq!((code, out.as_str()), (2, ""), "{cfg}");
        assert!(err.contains(what) || err.contains("limit"), "{cfg}: {err}");
        fs::remove_file(&config).unwrap();
    }
    let one_sheet = write(dir.path(), "sheets.cfg", b"max_sheets = 1\n");
    let (code, value) = json_of(&[
        "kicad-legacy-import",
        "--json",
        "--config",
        &one_sheet,
        &top,
    ]);
    assert_eq!(code, 1);
    assert_eq!(value["sheets"].as_array().unwrap().len(), 1);
    assert!(value["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("the number of sheets"));
    let bad = write(dir.path(), "bad.cfg", b"max_sheets = x\n");
    let (code, out, err) = command(&["kicad-legacy-import", "--config", &bad, &top]);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(err.contains("settings"), "{err}");
    let missing = dir.path().join("none.cfg");
    let (code, _, _) = command(&[
        "kicad-legacy-import",
        "--config",
        missing.to_str().unwrap(),
        &top,
    ]);
    assert_eq!(code, 2);
}

#[test]
fn the_arguments_are_checked() {
    let dir = tempfile::tempdir().unwrap();
    let top = write(dir.path(), "top.sch", TOP.as_bytes());
    let (code, out, err) = command(&["kicad-legacy-import"]);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(err.contains("phoenix kicad-legacy-import"), "{err}");
    for args in [
        vec!["kicad-legacy-import", "--nope", top.as_str()],
        vec!["kicad-legacy-import", "--lang", "xx", top.as_str()],
        vec!["kicad-legacy-import", "--lang"],
        vec!["kicad-legacy-import", "--config"],
        vec!["kicad-legacy-import", top.as_str(), top.as_str()],
    ] {
        let (code, out, err) = command(&args);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}");
        assert!(err.starts_with("error "), "{args:?}: {err}");
    }
    let missing = dir.path().join("missing.sch");
    let (code, out, err) = command(&["kicad-legacy-import", missing.to_str().unwrap()]);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(err.contains("PHOENIX-GBR"), "{err}");
    let (code, _, err) = command(&["kicad-legacy-import", dir.path().to_str().unwrap()]);
    assert_eq!(code, 2);
    assert!(err.contains("is not a file"), "{err}");
}

#[test]
fn hostile_sheet_names_are_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("inner")).unwrap();
    write(dir.path(), "secret.sch", POWER.as_bytes());
    let text = TOP.replace("power.sch", "../secret.sch");
    let path = write(&dir.path().join("inner"), "top.sch", text.as_bytes());
    let (code, value) = json_of(&["kicad-legacy-import", "--json", &path]);
    assert_eq!(code, 1);
    assert_eq!(value["sheets"].as_array().unwrap().len(), 1);
    assert!(value["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("leaves the folder"));
}
