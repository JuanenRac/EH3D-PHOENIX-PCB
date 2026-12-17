// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/kicad_legacy_to_board.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! `kicad-legacy-import --to-board` on boards of KiCad 4 and 5 written by the test itself: the
//! board that is written, the exit codes and the refusals. The test of the private folder of
//! samples is ignored and says nothing of the files it reads.

use std::fs;
use std::path::{Path, PathBuf};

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

fn path_in(dir: &Path, name: &str) -> String {
    dir.join(name).to_str().unwrap().to_owned()
}

const WHOLE: &str = "PCBNEW-BOARD Version 1 date Mon 01 Jan 2000\n$GENERAL\nUnits mm\nLayerCount 2\n$EndGENERAL\n$EQUIPOT\nNa 1 \"GND\"\n$EndEQUIPOT\n$TRACK\nPo 0 1 1 5 1 0.25 -1\nDe 15 0 1 0 0\n$EndTRACK\n$EndBOARD\n";

#[test]
fn a_board_is_written_and_the_report_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let input = path_in(dir.path(), "a.brd");
    fs::write(&input, WHOLE).unwrap();
    let target = path_in(dir.path(), "board.json");
    let (code, out, err) = command(&[
        "kicad-legacy-import",
        "--json",
        "--to-board",
        &target,
        &input,
    ]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let value: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["board"]["schema"], "phoenix-kicad-legacy-to-board/1");
    assert_eq!(value["board"]["partial"], false);
    assert_eq!(value["board"]["unit"], "mm");
    assert_eq!(value["board"]["kept"]["tracks"], 1);
    let board: Value = serde_json::from_str(&fs::read_to_string(&target).unwrap()).unwrap();
    assert_eq!(board["tracks"].as_object().unwrap().len(), 1);

    // an existing file is never replaced
    let before = fs::read(&target).unwrap();
    let (code, _, err) = command(&["kicad-legacy-import", "--to-board", &target, &input]);
    assert_eq!(code, 2);
    assert!(err.contains("already exists"), "{err}");
    assert_eq!(fs::read(&target).unwrap(), before);
    // nor is the input written over
    let (code, _, _) = command(&["kicad-legacy-import", "--to-board", &input, &input]);
    assert_eq!(code, 2);
    assert_eq!(fs::read_to_string(&input).unwrap(), WHOLE);
}

#[test]
fn what_is_left_out_makes_the_exit_code_one() {
    let dir = tempfile::tempdir().unwrap();
    let input = path_in(dir.path(), "a.brd");
    let text = WHOLE.replace("$TRACK", "$TEXTPCB\nTe \"x\"\n$EndTEXTPCB\n$TRACK");
    fs::write(&input, text).unwrap();
    let target = path_in(dir.path(), "board.json");
    let (code, out, _) = command(&[
        "kicad-legacy-import",
        "--lang",
        "es",
        "--to-board",
        &target,
        &input,
    ]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("not in the board: 1"), "{out}");
    assert!(Path::new(&target).is_file());
}

#[test]
fn unusable_inputs_write_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let target = path_in(dir.path(), "board.json");
    let mut utf16 = vec![0xFF, 0xFE];
    utf16.extend(WHOLE.encode_utf16().flat_map(u16::to_le_bytes));
    let cut = &WHOLE.as_bytes()[..WHOLE.len() / 2];
    let other: &[u8] = b"update=Mon 01 Jan 2000\nversion=1\nlast_client=kicad\n";
    for (name, bytes) in [("u.brd", &utf16[..]), ("c.brd", cut), ("o.pro", other)] {
        let input = path_in(dir.path(), name);
        fs::write(&input, bytes).unwrap();
        let (code, _, err) = command(&["kicad-legacy-import", "--to-board", &target, &input]);
        assert_eq!(code, 2, "{name}: {err}");
        assert!(!Path::new(&target).exists(), "{name}");
    }
    let (code, _, _) = command(&["kicad-legacy-import", "--to-board"]);
    assert_eq!(code, 2);
}

const NET: &str = "(export (version D)\n  (components\n    (comp (ref R1) (value 10k) (footprint Lib:OLD))\n    (comp (ref R2) (value 1k) (footprint Lib:NONE)))\n  (nets\n    (net (code 1) (name \"/IN\") (node (ref R1) (pin 1)) (node (ref R2) (pin 1)))))\n";

const CMP: &str = "Cmp-Mod V01 Created by CvPcb\n\nBeginCmp\nTimeStamp = /1;\nReference = R1;\nValeurCmp = 10k;\nIdModule  = Lib:R_0603;\nEndCmp\n\nEndListe\n";

const MOD: &str = "PCBNEW-LibModule-V1  Mon 01 Jan 2000\n$INDEX\nR_0603\n$EndINDEX\n$MODULE R_0603\nPo 0 0 0 15 00000000 00000000 ~~\nLi R_0603\nT0 0 0 600 600 0 120 N V 21 N \"R**\"\nT1 0 0 600 600 0 120 N V 21 N \"V\"\n$PAD\nSh \"1\" R 300 300 0 0 0\nDr 0 0 0\nAt SMD N 00888000\nNe 0 \"\"\nPo -300 0\n$EndPAD\n$EndMODULE R_0603\n$EndLIBRARY\n";

#[test]
fn a_netlist_gives_components_pads_and_nets_and_says_what_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let [net, cmp, library, target] =
        ["a.net", "a.cmp", "a.mod", "board.json"].map(|n| path_in(dir.path(), n));
    fs::write(&net, NET).unwrap();
    fs::write(&cmp, CMP).unwrap();
    fs::write(&library, MOD).unwrap();
    let (code, out, err) = command(&[
        "kicad-legacy-import",
        "--json",
        "--cmp",
        &cmp,
        "--footprints",
        &library,
        "--to-board",
        &target,
        &net,
    ]);
    assert_eq!((code, err.as_str()), (1, ""), "{out}");
    let value: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["board"]["kept"]["components"], 2);
    assert_eq!(value["board"]["kept"]["pad nets"], 1);
    assert_eq!(value["board"]["dropped"]["pins with no pad"], 1);
    assert!(Path::new(&target).is_file());

    // the companions are only for --to-board, and a .brd holds its own footprints
    let (code, _, _) = command(&["kicad-legacy-import", "--cmp", &cmp, &net]);
    assert_eq!(code, 2);
    let brd = path_in(dir.path(), "a.brd");
    fs::write(&brd, WHOLE).unwrap();
    let other = path_in(dir.path(), "other.json");
    let (code, _, _) = command(&[
        "kicad-legacy-import",
        "--footprints",
        &library,
        "--to-board",
        &other,
        &brd,
    ]);
    assert_eq!(code, 2);
    assert!(!Path::new(&other).exists());
}

const SCH: &str = "EESchema Schematic File Version 4\n$Comp\nL Device:R R1\nU 1 1 A1\nP 1000 1000\n\t1    1000 1000\n\t1    0    0    -1\nF 2 \"Lib:R_0603\" H 0 0 50 0001 C CNN\n$EndComp\n$Comp\nL Device:R R2\nU 1 1 A2\nP 3000 1000\n\t1    3000 1000\n\t1    0    0    -1\nF 2 \"Lib:R_0603\" H 0 0 50 0001 C CNN\n$EndComp\nWire Wire Line\n\t1000 850 3000 850\nText GLabel 2000 850 0 50 Input ~ 0\nSIG\n$EndSCHEMATC\n";

const SYMBOLS: &str = "EESchema-LIBRARY Version 2.4\nDEF Device_R R 0 0 N Y 1 F N\nDRAW\nX ~ 1 0 150 50 D 50 50 1 1 P\nX ~ 2 0 -150 50 U 50 50 1 1 P\nENDDRAW\nENDDEF\n#End Library\n";

const LBR: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<eagle version=\"9.6.2\"><drawing><layers><layer number=\"1\" name=\"Top\" color=\"4\" fill=\"1\" visible=\"yes\" active=\"yes\"/></layers><library><packages><package name=\"R_0603\"><smd name=\"1\" x=\"-0.8\" y=\"0\" dx=\"0.8\" dy=\"0.9\" layer=\"1\"/><smd name=\"2\" x=\"0.8\" y=\"0\" dx=\"0.8\" dy=\"0.9\" layer=\"1\"/></package></packages><symbols/><devicesets/></library></drawing></eagle>\n";

#[test]
fn the_nets_of_a_schematic_reach_a_board_with_pads_of_an_eagle_library() {
    let dir = tempfile::tempdir().unwrap();
    let [sch, symbols, library, target] =
        ["a.sch", "a-cache.lib", "a.lbr", "board.json"].map(|n| path_in(dir.path(), n));
    fs::write(&sch, SCH).unwrap();
    fs::write(&symbols, SYMBOLS).unwrap();
    fs::write(&library, LBR).unwrap();
    // the nets alone: nothing is written and nothing is left apart
    let (code, out, err) = command(&["kicad-legacy-import", "--json", "--symbols", &symbols, &sch]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let value: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["computed"]["nets"][0]["name"], "SIG");
    assert_eq!(
        value["computed"]["nets"][0]["pins"],
        serde_json::json!(["R1.1", "R2.1"])
    );

    let (code, out, err) = command(&[
        "kicad-legacy-import",
        "--json",
        "--symbols",
        &symbols,
        "--lbr",
        &library,
        "--to-board",
        &target,
        &sch,
    ]);
    // there is no outline, so the board is not whole
    assert_eq!((code, err.as_str()), (1, ""), "{out}");
    let value: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["board"]["kept"]["components"], 2);
    assert_eq!(value["board"]["kept"]["pad nets"], 2);
    assert_eq!(value["board"]["kept"]["nets"], 1);

    // the options say what they need
    let (code, _, _) = command(&["kicad-legacy-import", "--lbr", &library, &sch]);
    assert_eq!(code, 2);
    let net = path_in(dir.path(), "a.net");
    fs::write(&net, NET).unwrap();
    let (code, _, err) = command(&["kicad-legacy-import", "--symbols", &symbols, &net]);
    assert_eq!(code, 2, "{err}");
    let other = path_in(dir.path(), "other.json");
    let (code, _, err) = command(&[
        "kicad-legacy-import",
        "--lbr",
        &symbols,
        "--to-board",
        &other,
        &sch,
    ]);
    assert_eq!(code, 2, "{err}");
    assert!(!Path::new(&other).exists());
}

/// The `.brd` files of a folder and of the folders inside it.
fn boards_under(folder: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && depth < 8 {
            boards_under(&path, depth + 1, out);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("brd"))
        {
            out.push(path);
        }
    }
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn the_old_boards_of_the_private_folder_become_boards_or_are_refused_with_a_code() {
    let Some(root) = std::env::var_os("EH3D_CORPUS").map(PathBuf::from) else {
        // the workflow of the private samples sets EH3D_CORPUS_REQUIRED: there a missing folder is a failure
        assert!(
            std::env::var_os("EH3D_CORPUS_REQUIRED").is_none(),
            "EH3D_CORPUS is not set and EH3D_CORPUS_REQUIRED is"
        );
        eprintln!("SKIPPED: EH3D_CORPUS does not name a folder");
        return;
    };
    let mut found = Vec::new();
    boards_under(&root.join("kicad"), 0, &mut found);
    let dir = tempfile::tempdir().unwrap();
    let (mut tried, mut made, mut refused, mut unreadable) = (0usize, 0usize, 0usize, 0usize);
    for (n, path) in found.iter().enumerate() {
        let Ok(bytes) = fs::read(path) else {
            unreadable += 1;
            continue;
        };
        if !bytes.starts_with(b"PCBNEW-BOARD") {
            continue;
        }
        tried += 1;
        let target = path_in(dir.path(), &format!("{n}.json"));
        let input = path.to_string_lossy().into_owned();
        let (code, _, err) = command(&["kicad-legacy-import", "--to-board", &target, &input]);
        if code == 2 {
            refused += 1;
            assert!(err.contains("PHOENIX-"), "sample {n} refused with no code");
        } else {
            made += 1;
        }
    }
    eprintln!("boards of the older format: {tried} tried, {made} made, {refused} refused");
    // a folder with no board of the older format, or a file that cannot be read, proves nothing: the test fails
    assert_eq!(
        unreadable, 0,
        "{unreadable} files of the private folder could not be read"
    );
    assert!(
        tried > 0,
        "no board of the older format was read, the folder kicad holds none"
    );
}

#[test]
fn the_net_classes_of_a_board_are_written_as_a_rule_file() {
    let dir = tempfile::tempdir().unwrap();
    let input = path_in(dir.path(), "a.brd");
    let classes = "$NCLASS\nName \"Default\"\nClearance 0.2\nTrackWidth 0.25\nViaDia 0.8\nViaDrill 0.4\nAddNet \"GND\"\n$EndNCLASS\n$NCLASS\nName \"Power\"\nClearance 0.3\nTrackWidth 0.5\nAddNet \"VCC\"\n$EndNCLASS\n";
    fs::write(
        &input,
        WHOLE.replace("$EQUIPOT", &format!("{classes}$EQUIPOT")),
    )
    .unwrap();
    let board = path_in(dir.path(), "board.json");
    let rules = path_in(dir.path(), "rules.json");
    let (code, out, err) = command(&[
        "kicad-legacy-import",
        "--to-board",
        &board,
        "--rules",
        &rules,
        &input,
    ]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert!(out.contains("1 net classes listed"), "{out}");
    let written = fs::read_to_string(&rules).unwrap();
    let file = eh3d_phoenix_rules::RuleFile::from_json(&written).unwrap();
    assert_eq!(file.values.min_track_width.get(), 250_000);
    assert_eq!(file.classes.classes()[0].name, "Power");
    assert_eq!(file.classes.classes()[0].nets, ["VCC"]);
    // an existing rule file is never replaced, and --rules needs --to-board
    let (code, _, err) = command(&[
        "kicad-legacy-import",
        "--to-board",
        &path_in(dir.path(), "other.json"),
        "--rules",
        &rules,
        &input,
    ]);
    assert_eq!(code, 2, "{err}");
    let (code, _, _) = command(&["kicad-legacy-import", "--rules", &rules, &input]);
    assert_eq!(code, 2);
}

const SCH_LIB: &str = "EESchema-LIBRARY Version 2.4\nDEF R R 0 0 N Y 1 F N\nDRAW\nX ~ 1 0 150 50 D 50 50 1 1 P\nX ~ 2 0 -150 50 U 50 50 1 1 P\nENDDRAW\nENDDEF\n#End Library\n";

fn sch_component(reference: &str, x: i64) -> String {
    format!(
        "$Comp\nL Device:R {reference}\nU 1 1 {reference}\nP {x} 1000\nF 0 \"{reference}\" H {x} 1000 50 0000 C CNN\nF 1 \"1k\" H {x} 1000 50 0000 C CNN\n\t1    {x} 1000\n\t1    0    0    -1\n$EndComp\n"
    )
}

#[test]
fn a_schematic_is_written_into_the_design_model() {
    let dir = tempfile::tempdir().unwrap();
    let text = format!(
        "EESchema Schematic File Version 4\n{}{}Wire Wire Line\n\t1000 850 3000 850\n$EndSCHEMATC\n",
        sch_component("R1", 1000),
        sch_component("R2", 3000)
    );
    let input = path_in(dir.path(), "a.sch");
    fs::write(&input, text).unwrap();
    let lib = path_in(dir.path(), "a.lib");
    fs::write(&lib, SCH_LIB).unwrap();
    let target = path_in(dir.path(), "schematic.json");
    let (code, out, err) = command(&[
        "kicad-legacy-import",
        "--json",
        "--symbols",
        &lib,
        "--to-schematic",
        &target,
        &input,
    ]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let report: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        report["schematic"]["schema"],
        "phoenix-kicad-legacy-to-schematic/1"
    );
    assert_eq!(report["schematic"]["kept"]["parts"], 2);
    let model: Value = serde_json::from_str(&fs::read_to_string(&target).unwrap()).unwrap();
    assert_eq!(model["parts"].as_object().unwrap().len(), 2);
    assert_eq!(model["nets"].as_object().unwrap().len(), 1);
    // an existing file is never replaced
    let (code, _, err) = command(&["kicad-legacy-import", "--to-schematic", &target, &input]);
    assert_eq!(code, 2);
    assert!(
        err.contains("already exists") || err.contains("exists"),
        "{err}"
    );
    // without the libraries there are no nets, which is said and gives exit code 1
    let other = path_in(dir.path(), "no_nets.json");
    let (code, out, _) = command(&["kicad-legacy-import", "--to-schematic", &other, &input]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("no nets: give the symbol libraries"), "{out}");
    // a board is refused
    let brd = path_in(dir.path(), "b.brd");
    fs::write(&brd, WHOLE).unwrap();
    let (code, _, _) = command(&[
        "kicad-legacy-import",
        "--to-schematic",
        &path_in(dir.path(), "x.json"),
        &brd,
    ]);
    assert_eq!(code, 2);
}

#[test]
fn a_netlist_is_written_as_a_schematic_with_its_nets() {
    let dir = tempfile::tempdir().unwrap();
    let input = path_in(dir.path(), "a.net");
    fs::write(&input, NET).unwrap();
    let target = path_in(dir.path(), "schematic.json");
    let (code, out, err) = command(&[
        "kicad-legacy-import",
        "--json",
        "--to-schematic",
        &target,
        &input,
    ]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let report: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["schematic"]["kept"]["parts"], 2);
    assert_eq!(report["schematic"]["kept"]["nets"], 1);
    let model: Value = serde_json::from_str(&fs::read_to_string(&target).unwrap()).unwrap();
    assert_eq!(model["parts"].as_object().unwrap().len(), 2);
    let nets = model["nets"].as_object().unwrap();
    assert_eq!(nets.len(), 1);
    let net = nets.values().next().unwrap();
    assert_eq!(net["name"], "/IN");
    assert_eq!(net["pins"].as_array().unwrap().len(), 2);
    // an existing file is never replaced
    let (code, _, _) = command(&["kicad-legacy-import", "--to-schematic", &target, &input]);
    assert_eq!(code, 2);
    // a netlist needs no symbol library: nothing says the nets are missing
    let again = path_in(dir.path(), "again.json");
    let (code, out, _) = command(&["kicad-legacy-import", "--to-schematic", &again, &input]);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("no nets"), "{out}");
}
