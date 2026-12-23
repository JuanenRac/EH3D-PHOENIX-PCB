// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/libedit.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands `libedit` and `footprint` on libraries written by the tests: a dry run, a new
//! output file with the copy of the original, the refusals and the JSON report.

use std::fs;
use std::path::Path;

use eh3d_phoenix_cli::run;

const LIBRARY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE eagle SYSTEM "eagle.dtd">
<eagle version="9.6.2">
<drawing>
<settings/>
<layers>
<layer number="1" name="Top" color="4" fill="1" visible="yes" active="yes"/>
<layer number="21" name="tPlace" color="7" fill="1" visible="yes" active="yes"/>
</layers>
<library>
<packages>
<package name="R0603">
<smd name="1" x="-0.8" y="0" dx="0.8" dy="0.9" layer="1"/>
<smd name="2" x="0.8" y="0" dx="0.8" dy="0.9" layer="1"/>
<text x="0" y="1.2" size="1" layer="25">&gt;NAME</text>
<text x="0" y="-1.2" size="1" layer="27">&gt;VALUE</text>
</package>
</packages>
<symbols>
<symbol name="R">
<pin name="1" x="-5.08" y="0" length="short" direction="pas"/>
<pin name="2" x="5.08" y="0" length="short" direction="pas" rot="R180"/>
</symbol>
</symbols>
<devicesets>
<deviceset name="R" prefix="R">
<gates>
<gate name="G$1" symbol="R" x="0" y="0"/>
</gates>
<devices>
<device name="0603" package="R0603">
<connects>
<connect gate="G$1" pin="1" pad="1"/>
<connect gate="G$1" pin="2" pad="2"/>
</connects>
</device>
</devices>
</deviceset>
</devicesets>
</library>
</drawing>
</eagle>
"#;

fn call(list: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = list.iter().map(|s| (*s).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn path_of(dir: &Path, name: &str) -> String {
    dir.join(name).to_string_lossy().into_owned()
}

fn setup() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let library = path_of(dir.path(), "in.lbr");
    fs::write(&library, LIBRARY).unwrap();
    (dir, library)
}

#[test]
fn a_library_is_checked_and_nothing_is_written_without_out() {
    let (dir, library) = setup();
    let (code, out, err) = call(&["libedit", &library]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("1 footprints, 1 symbols, 1 device sets"),
        "{out}"
    );
    assert!(out.contains("0 errors, 0 warnings"), "{out}");
    assert!(out.contains("dry run: nothing was written"));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn operations_make_a_new_library_with_a_copy_of_the_original() {
    let (dir, library) = setup();
    let ops = path_of(dir.path(), "ops.json");
    fs::write(
        &ops,
        r#"[
          {"op":"create_package","name":"HDR1X2"},
          {"op":"add_item","target":{"kind":"package","name":"HDR1X2"},
           "item":{"type":"pad","name":"1","drill":1000000,"diameter":1700000,"shape":"square"}},
          {"op":"add_item","target":{"kind":"package","name":"HDR1X2"},
           "item":{"type":"pad","name":"2","x":2540000,"drill":1000000,"diameter":1700000}}
        ]"#,
    )
    .unwrap();
    let out_path = path_of(dir.path(), "out.lbr");
    let (code, out, err) = call(&["libedit", "--apply", &ops, "--out", &out_path, &library]);
    assert_eq!(code, 0, "{err}\n{out}");
    assert!(out.contains("operation 3: add pad to HDR1X2"), "{out}");
    assert!(out.contains("the file was read back and is the same library"));
    let written = fs::read_to_string(&out_path).unwrap();
    assert!(written.contains("<package name=\"HDR1X2\">"));
    assert!(written.contains("shape=\"square\""));
    // the original is as it was, and a copy of it is next to the new file
    assert_eq!(fs::read_to_string(&library).unwrap(), LIBRARY);
    let backups: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("in.backup-"))
        .collect();
    assert_eq!(backups.len(), 1);
    // a second run does not replace the file that exists
    let (code, _, err) = call(&["libedit", "--apply", &ops, "--out", &out_path, &library]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-LIB-025"), "{err}");
}

#[test]
fn copies_and_moves_of_several_items_make_a_library_that_reads_back() {
    let (dir, library) = setup();
    let ops = path_of(dir.path(), "ops.json");
    fs::write(
        &ops,
        r#"[
          {"op":"copy_package","from":"R0603","to":"R0603_ALT"},
          {"op":"copy_symbol","from":"R","to":"R_ALT"},
          {"op":"copy_device_set","from":"R","to":"R_ALT"},
          {"op":"create_package","name":"PAIR"},
          {"op":"copy_items","from":{"kind":"package","name":"R0603"},"indices":[0,1],
           "to":{"kind":"package","name":"PAIR"},"dx":1000000},
          {"op":"move_items","target":{"kind":"package","name":"R0603_ALT"},"indices":[0,1],
           "dx":0,"dy":500000},
          {"op":"set_items_layer","target":{"kind":"package","name":"R0603_ALT"},
           "indices":[2,3],"layer":26}
        ]"#,
    )
    .unwrap();
    let out_path = path_of(dir.path(), "out.lbr");
    let (code, out, err) = call(&["libedit", "--apply", &ops, "--out", &out_path, &library]);
    assert_eq!(code, 0, "{err}\n{out}");
    assert!(
        out.contains("operation 1: copy footprint R0603 to R0603_ALT"),
        "{out}"
    );
    assert!(
        out.contains("operation 5: copy 2 items of R0603 to PAIR"),
        "{out}"
    );
    assert!(
        out.contains("operation 6: move 2 items of R0603_ALT"),
        "{out}"
    );
    assert!(
        out.contains("operation 7: set the layer of 2 items of R0603_ALT"),
        "{out}"
    );
    assert!(out.contains("the file was read back and is the same library"));
    let written = fs::read_to_string(&out_path).unwrap();
    assert!(written.contains("<package name=\"R0603_ALT\">"));
    assert!(written.contains("<symbol name=\"R_ALT\">"));
    assert!(written.contains("<deviceset name=\"R_ALT\""));
    // the pads copied into PAIR are 1 mm to the right of the pads they come from (-0.8 and 0.8)
    assert!(written.contains("x=\"0.2\""), "{written}");
    assert!(written.contains("x=\"1.8\""), "{written}");
    assert_eq!(fs::read_to_string(&library).unwrap(), LIBRARY);
}

#[test]
fn the_input_is_never_written_over() {
    let (_dir, library) = setup();
    let (code, _, err) = call(&["libedit", "--out", &library, &library]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-LIB-025"), "{err}");
    assert_eq!(fs::read_to_string(&library).unwrap(), LIBRARY);
}

#[test]
fn an_operation_that_is_refused_names_its_number_and_changes_nothing() {
    let (dir, library) = setup();
    let ops = path_of(dir.path(), "ops.json");
    fs::write(
        &ops,
        r#"[{"op":"create_package","name":"A"},{"op":"create_package","name":"R0603"}]"#,
    )
    .unwrap();
    let out_path = path_of(dir.path(), "out.lbr");
    let (code, _, err) = call(&["libedit", "--apply", &ops, "--out", &out_path, &library]);
    assert_eq!(code, 1);
    assert!(err.contains("operation 2"), "{err}");
    assert!(err.contains("PHOENIX-LIB-022"), "{err}");
    assert!(!Path::new(&out_path).exists());
}

#[test]
fn findings_with_an_error_exit_1_and_the_language_is_chosen() {
    let (dir, library) = setup();
    let ops = path_of(dir.path(), "ops.json");
    fs::write(
        &ops,
        r#"[{"op":"add_item","target":{"kind":"package","name":"R0603"},
            "item":{"type":"smd","name":"1","dx":500000,"dy":500000}}]"#,
    )
    .unwrap();
    let (code, out, _) = call(&["libedit", "--apply", &ops, "--lang", "es", &library]);
    assert_eq!(code, 1);
    assert!(out.contains("PHOENIX-LIB-003"), "{out}");
    assert!(
        out.contains("Pads de una huella con el mismo nombre"),
        "{out}"
    );
}

#[test]
fn the_json_report_holds_the_operations_and_the_check() {
    let (dir, library) = setup();
    let ops = path_of(dir.path(), "ops.json");
    fs::write(
        &ops,
        r#"{"operations":[{"op":"create_symbol","name":"NEW"}]}"#,
    )
    .unwrap();
    let (code, out, err) = call(&["libedit", "--json", "--apply", &ops, &library]);
    assert_eq!(code, 0, "{err}");
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(json["operations"][0], "create symbol NEW");
    assert_eq!(json["check"]["symbols"], 2);
    assert!(json["written"].is_null());
}

#[test]
fn a_plan_of_the_sanitizer_is_shown_and_never_applied() {
    let (dir, library) = setup();
    let plan = path_of(dir.path(), "plan.json");
    fs::write(
        &plan,
        r#"{"format":"phoenix-sanitize-plan/1","groups":[
          {"id":"P001","kind":"package","keep":{"library":"master.lbr","name":"R0603_M"},
           "replace":[{"library":"sub/in.lbr","name":"R0603","score":100,"exact":true,"turned":false}],
           "review":[]}]}"#,
    )
    .unwrap();
    let (code, out, err) = call(&["libedit", "--plan", &plan, &library]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("1 steps for this library, none applied"),
        "{out}"
    );
    assert!(
        out.contains("package R0603 -> R0603_M of master.lbr"),
        "{out}"
    );
}

#[test]
fn bad_arguments_and_files_exit_2() {
    let (dir, library) = setup();
    for list in [
        vec!["libedit"],
        vec!["libedit", "--nothing", &library],
        vec!["libedit", "--apply"],
        vec!["libedit", "--lang", "xx", &library],
        vec!["libedit", "/no/such/file.lbr"],
        vec!["libedit", &library, &library],
    ] {
        let (code, _, err) = call(&list);
        let wanted = if list.contains(&"/no/such/file.lbr") {
            1
        } else {
            2
        };
        assert_eq!(code, wanted, "{list:?}: {err}");
        assert!(err.contains("PHOENIX-LIB-0"), "{list:?}: {err}");
    }
    let board = path_of(dir.path(), "board.brd");
    fs::write(
        &board,
        "<?xml version=\"1.0\"?><eagle version=\"9.6.2\"><drawing><board/></drawing></eagle>",
    )
    .unwrap();
    let (code, _, err) = call(&["libedit", &board]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-LIB-020"), "{err}");
}

#[test]
fn a_footprint_is_made_from_parameters_and_written_only_on_request() {
    let dir = tempfile::tempdir().unwrap();
    let (code, out, err) = call(&["footprint", "soic", "--param", "pins=8"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("footprint SOIC8_N"), "{out}");
    assert!(out.contains("prototype"), "{out}");
    assert!(out.contains("dry run: nothing was written"));
    let target = path_of(dir.path(), "soic.lbr");
    let (code, out, err) = call(&["footprint", "soic", "--param", "pins=8", "--out", &target]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("written:"), "{out}");
    let (code, out, _) = call(&["libedit", &target]);
    assert_eq!(code, 0);
    assert!(out.contains("1 footprints"), "{out}");
    // a library to start from is copied, the name of the new footprint must be free and a file
    // that exists stays as it is
    let first = path_of(dir.path(), "first.lbr");
    let (code, _, err) = call(&["footprint", "chip", "--param", "size=0603", "--out", &first]);
    assert_eq!(code, 0, "{err}");
    let before = fs::read(&first).unwrap();
    let second = path_of(dir.path(), "second.lbr");
    let (code, _, err) = call(&[
        "footprint",
        "chip",
        "--param",
        "size=0603",
        "--into",
        &first,
        "--out",
        &second,
    ]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("PHOENIX-LIB-022"), "{err}");
    let (code, _, err) = call(&[
        "footprint",
        "chip",
        "--param",
        "size=0805",
        "--into",
        &first,
        "--out",
        &second,
    ]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(fs::read(&first).unwrap(), before);
    let (code, out, _) = call(&["libedit", &second]);
    assert_eq!(code, 0);
    assert!(out.contains("2 footprints"), "{out}");
    let (code, _, err) = call(&[
        "footprint",
        "chip",
        "--param",
        "size=0402",
        "--out",
        &second,
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-LIB-025"), "{err}");
}

#[test]
fn a_footprint_that_cannot_be_made_exits_2_and_the_json_lists_the_pads() {
    let (code, _, err) = call(&["footprint", "soic", "--param", "pins=7"]);
    assert_eq!(code, 2);
    assert!(err.contains("PHOENIX-LIB-028"), "{err}");
    let (code, _, err) = call(&["footprint", "capacitor"]);
    assert_eq!(code, 2);
    assert!(err.contains("PHOENIX-LIB-028"), "{err}");
    let (code, _, err) = call(&["footprint"]);
    assert_eq!(code, 2);
    assert!(err.contains("PHOENIX-LIB-031"), "{err}");
    let (code, _, err) = call(&["footprint", "chip", "--param", "size"]);
    assert_eq!(code, 2);
    assert!(err.contains("PHOENIX-LIB-031"), "{err}");
    let (code, out, _) = call(&["footprint", "--json", "chip", "--param", "size=0603"]);
    assert_eq!(code, 0);
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(json["name"], "CHIP_0603");
    assert_eq!(json["pads"].as_array().unwrap().len(), 2);
    assert_eq!(json["pads"][0]["type"], "smd");
    assert!(json["findings"].as_array().unwrap().is_empty());
}

/// The library of the tests with pad 1 of R0603 moved by 0.1 mm and a footprint C0603 more.
fn newer_library() -> String {
    LIBRARY
        .replace(r#"<smd name="1" x="-0.8""#, r#"<smd name="1" x="-0.7""#)
        .replace(
            "</packages>",
            "<package name=\"C0603\">\n<smd name=\"1\" x=\"-0.8\" y=\"0\" dx=\"0.8\" dy=\"0.9\" layer=\"1\"/>\n<text x=\"0\" y=\"1.2\" size=\"1\" layer=\"25\">&gt;NAME</text>\n<text x=\"0\" y=\"-1.2\" size=\"1\" layer=\"27\">&gt;VALUE</text>\n</package>\n</packages>",
        )
}

#[test]
fn a_library_compared_with_itself_is_the_same_and_nothing_is_written() {
    let (dir, library) = setup();
    let (code, out, err) = call(&["libedit", "--compare", &library, &library]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(out.contains("Footprints with the same pads: 1\n"), "{out}");
    assert!(
        out.ends_with("The libraries have the same footprints with the same pads\n"),
        "{out}"
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn two_libraries_that_differ_are_listed_in_each_language_and_exit_1() {
    let (dir, library) = setup();
    let newer = path_of(dir.path(), "new.lbr");
    fs::write(&newer, newer_library()).unwrap();
    let (code, out, err) = call(&["libedit", "--compare", &newer, &library]);
    assert_eq!((code, err.as_str()), (1, ""));
    assert!(
        out.contains("Footprints only in the new library: 1\n  C0603\n"),
        "{out}"
    );
    assert!(
        out.contains("Footprints only in the old library: 0\n"),
        "{out}"
    );
    assert!(
        out.contains("  R0603\n    pad 1 moved from (-800000, 0) to (-700000, 0)\n"),
        "{out}"
    );
    assert!(out.ends_with("The libraries differ\n"), "{out}");
    let mut seen = Vec::new();
    for tag in ["en", "es", "de", "fr", "it", "ja", "zh", "pt"] {
        let (code, text, _) = call(&["libedit", "--compare", &newer, "--lang", tag, &library]);
        assert_eq!(code, 1, "{tag}");
        assert!(
            text.contains("C0603") && text.contains("pad 1 moved"),
            "{text}"
        );
        assert!(!seen.contains(&text), "{tag} repeats a text");
        seen.push(text);
    }
    let (_, es, _) = call(&["libedit", "--compare", &newer, "--lang", "es", &library]);
    assert!(
        es.contains("Huellas solo en la biblioteca nueva: 1\n"),
        "{es}"
    );
    // the same comparison gives the same bytes, and the other way round swaps added and removed
    assert_eq!(call(&["libedit", "--compare", &newer, &library]).1, out);
    let (code, back, _) = call(&["libedit", "--compare", &library, &newer]);
    assert_eq!(code, 1);
    assert!(
        back.contains("Footprints only in the old library: 1\n  C0603\n"),
        "{back}"
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn the_tolerance_of_the_settings_hides_a_small_shift_and_the_json_has_a_format() {
    let (dir, library) = setup();
    let newer = path_of(dir.path(), "new.lbr");
    fs::write(&newer, newer_library()).unwrap();
    let config = path_of(dir.path(), "tolerant.cfg");
    fs::write(&config, "compare_tolerance_nm = 100000\n").unwrap();
    let (code, out, _) = call(&[
        "libedit",
        "--compare",
        &newer,
        "--config",
        &config,
        &library,
    ]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("Footprints with other pads: 0\n"), "{out}");
    assert!(!out.contains("moved"), "{out}");
    let (code, out, err) = call(&["libedit", "--compare", &newer, "--json", &library]);
    assert_eq!((code, err.as_str()), (1, ""));
    let json: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(json["format"], "phoenix-libcompare/1");
    assert_eq!(json["same"], false);
    assert_eq!(json["added"][0], "C0603");
    assert_eq!(json["changed"][0]["name"], "R0603");
    assert_eq!(json["unchanged"], 0);
    let (code, _, err) = call(&[
        "libedit",
        "--compare",
        &library,
        "--config",
        &path_of(dir.path(), "no.cfg"),
        &library,
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-LIB-020"), "{err}");
}

#[test]
fn a_comparison_takes_no_edit_and_both_libraries() {
    let (dir, library) = setup();
    let out_file = path_of(dir.path(), "out.lbr");
    for list in [
        vec![
            "libedit",
            "--compare",
            &library,
            "--out",
            &out_file,
            &library,
        ],
        vec![
            "libedit",
            "--compare",
            &library,
            "--apply",
            &library,
            &library,
        ],
        vec![
            "libedit",
            "--compare",
            &library,
            "--plan",
            &library,
            &library,
        ],
        vec!["libedit", "--compare"],
        vec!["libedit", "--compare", &library],
        vec!["libedit", "--compare", "/no/such/file.lbr", &library],
    ] {
        let (code, out, err) = call(&list);
        let wanted = if list.contains(&"/no/such/file.lbr") {
            1
        } else {
            2
        };
        assert_eq!((code, out.as_str()), (wanted, ""), "{list:?}");
        assert!(err.contains("PHOENIX-LIB-0"), "{list:?}: {err}");
    }
    assert!(!Path::new(&out_file).exists());
}

#[test]
fn a_box_symbol_from_csv_and_its_device_are_made_saved_and_listed() {
    let (dir, library) = setup();
    let pins = path_of(dir.path(), "pins.csv");
    fs::write(
        &pins,
        "name,side,direction\n1,left,in\n2,right,out\nGND,bottom,pwr\n",
    )
    .unwrap();
    let out_file = path_of(dir.path(), "out.lbr");
    let (code, out, err) = call(&[
        "libedit",
        "--symbol",
        &format!("BOX={pins}"),
        "--device",
        "PART=BOX:R0603:IC",
        "--out",
        &out_file,
        &library,
    ]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("create box symbol BOX"), "{out}");
    assert!(
        out.contains("device set PART: pins without a pad: GND"),
        "{out}"
    );
    let (code, table, err) = call(&["libedit", "--pin-table", "PART", &out_file]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        table,
        "device,gate,pin,direction,pad\n,G$1,1,in,1\n,G$1,2,out,2\n,G$1,GND,pwr,\n"
    );
    // the comparison tells the new symbol and the new device set
    let (code, out, _) = call(&["libedit", "--compare", &out_file, &library]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("Symbols only in the new library: 1\n  BOX"),
        "{out}"
    );
    assert!(
        out.contains("Device sets only in the new library: 1\n  PART"),
        "{out}"
    );
}

#[test]
fn the_options_of_symbols_and_devices_refuse_what_is_not_understood() {
    let (dir, library) = setup();
    // 2 is wrong use, 1 is an operation that cannot be made
    for (expected, args) in [
        (2, vec!["--symbol", "BOX"]),
        (2, vec!["--device", "PART"]),
        (2, vec!["--device", "PART=R"]),
        (2, vec!["--device", "PART=R:R0603:U:more"]),
        (1, vec!["--device", "R=R:R0603"]),
        (1, vec!["--device", "PART=NO:R0603"]),
        (1, vec!["--pin-table", "NO"]),
        (2, vec!["--pin-table", "R", "--json"]),
    ] {
        let mut all = vec!["libedit"];
        all.extend(&args);
        all.push(&library);
        let (code, _, err) = call(&all);
        assert_eq!(code, expected, "{args:?} {err}");
    }
    let bad = path_of(dir.path(), "bad.csv");
    fs::write(&bad, "A,middle\n").unwrap();
    let (code, _, err) = call(&["libedit", "--symbol", &format!("X={bad}"), &library]);
    assert_eq!(code, 1);
    assert!(
        err.contains("PHOENIX-LIB-027") && err.contains("line 1"),
        "{err}"
    );
}

const SYMBOLS: &str = r#"(kicad_symbol_lib (version 20231120) (generator "kicad_symbol_editor")
  (symbol "R" (in_bom yes) (on_board yes)
    (property "Reference" "R" (at 2.032 0 90) (effects (font (size 1.27 1.27))))
    (property "Value" "R" (at -2.032 0 90) (effects (font (size 1.27 1.27))))
    (property "Datasheet" "made-up.pdf" (at 0 0 0) (effects (font (size 1.27 1.27)) hide))
    (symbol "R_1_1"
      (pin passive line (at 0 3.81 270) (length 1.27) (name "~") (number "1"))
      (pin passive line (at 0 -3.81 90) (length 1.27) (name "~") (number "2")))))
"#;

#[test]
fn a_kicad_symbol_library_is_edited_and_written_as_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let input = path_of(dir.path(), "in.kicad_sym");
    fs::write(&input, SYMBOLS).unwrap();
    let pins = path_of(dir.path(), "pins.csv");
    fs::write(&pins, "A,left,in\nY,right,out\n").unwrap();
    let out = path_of(dir.path(), "out.kicad_sym");
    let symbol = format!("BUF={pins}");
    let (code, shown, errors) = call(&["libedit", "--symbol", &symbol, "--out", &out, &input]);
    // the checks of the library may warn; the file is written either way
    assert!(code == 0 || code == 1, "{errors}");
    assert!(shown.contains("written:"), "{shown}\n{errors}");
    let text = fs::read_to_string(&out).unwrap();
    assert!(text.starts_with("(kicad_symbol_lib"), "{text}");
    assert!(
        text.contains("made-up.pdf") && text.contains("\"BUF\""),
        "{text}"
    );
    assert_eq!(fs::read_to_string(&input).unwrap(), SYMBOLS);
    // the same symbols as an EAGLE library, and back
    let lbr = path_of(dir.path(), "out.lbr");
    let (_, shown, errors) = call(&["libedit", "--out", &lbr, &out]);
    assert!(shown.contains("written:"), "{shown}\n{errors}");
    let again = path_of(dir.path(), "again.kicad_sym");
    let (_, shown, errors) = call(&["libedit", "--out", &again, &lbr]);
    assert!(shown.contains("written:"), "{shown}\n{errors}");
    assert!(fs::read_to_string(&again)
        .unwrap()
        .contains("(pin input line"));
}
