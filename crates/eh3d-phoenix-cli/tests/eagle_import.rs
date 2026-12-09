// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/eagle_import.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `eagle-import` on small files written by the test itself.

use eh3d_phoenix_board::Board;
use eh3d_phoenix_cli::run;

const BOARD: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<eagle version="9.6.2"><drawing>
<layers>
<layer number="1" name="Top"/><layer number="16" name="Bottom"/><layer number="20" name="Dimension"/>
</layers>
<board>
<plain>
<wire x1="0" y1="0" x2="20" y2="0" width="0.1" layer="20"/>
<wire x1="20" y1="0" x2="20" y2="10" width="0.1" layer="20"/>
<wire x1="20" y1="10" x2="0" y2="10" width="0.1" layer="20"/>
<wire x1="0" y1="10" x2="0" y2="0" width="0.1" layer="20"/>
</plain>
<libraries><library name="l"><packages><package name="R">
<smd name="1" x="-1" y="0" dx="1" dy="1" layer="1"/>
<smd name="2" x="1" y="0" dx="1" dy="1" layer="1"/>
</package></packages></library></libraries>
<elements>
<element name="R1" library="l" package="R" value="" x="5" y="5"/>
</elements>
<signals><signal name="A"><contactref element="R1" pad="1"/>
<wire x1="4" y1="5" x2="2" y2="5" width="0.25" layer="1"/>
</signal></signals>
</board></drawing></eagle>
"#;

fn call(args: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args, &mut out, &mut err);
    (
        code,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
    )
}

#[test]
fn a_board_is_written_once_and_an_existing_file_is_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("a.brd");
    std::fs::write(&input, BOARD).unwrap();
    let output = dir.path().join("board.json");
    let (input, output_text) = (input.to_str().unwrap(), output.to_str().unwrap());
    let (code, out, err) = call(&["eagle-import", "--to-board", output_text, input]);
    assert_eq!(code, 0, "{out}{err}");
    let board = Board::from_bytes(&std::fs::read(&output).unwrap()).unwrap();
    assert_eq!(board.components.len(), 1);
    assert_eq!(board.outline.len(), 4);
    assert_eq!(board.nets.len(), 1);
    assert_eq!(board.pad_nets.len(), 1);
    assert_eq!(board.tracks.len(), 1);
    let before = std::fs::read(&output).unwrap();
    let (code, _, err) = call(&[
        "eagle-import",
        "--lang",
        "es",
        "--to-board",
        output_text,
        input,
    ]);
    assert_eq!(code, 2);
    assert!(
        err.contains("PHOENIX-EAGLE-025: No se puede escribir"),
        "{err}"
    );
    assert_eq!(std::fs::read(&output).unwrap(), before);
    // the input is never written over
    let (code, _, _) = call(&["eagle-import", "--to-board", input, input]);
    assert_eq!(code, 2);
    assert_eq!(std::fs::read_to_string(input).unwrap(), BOARD);
}

#[test]
fn what_is_not_read_is_listed_and_ends_with_one() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("a.brd");
    let text = BOARD.replace(
        "<plain>",
        "<plain><text x=\"1\" y=\"1\" size=\"1\" layer=\"25\">t</text>",
    );
    std::fs::write(&input, text).unwrap();
    let (code, out, _) = call(&["eagle-import", "--json", input.to_str().unwrap()]);
    assert_eq!(code, 1, "{out}");
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["schema"], "phoenix-eagle-to-board/1");
    assert_eq!(value["partial"], true);
    assert_eq!(value["counts"]["components"], 1);
    assert!(out.contains("PHOENIX-EAGLE-022"), "{out}");
}

#[test]
fn unusable_arguments_and_files_end_with_two_and_a_code() {
    let (code, _, err) = call(&["eagle-import"]);
    assert_eq!(code, 2);
    assert!(err.contains("PHOENIX-EAGLE-024"), "{err}");
    assert!(err.contains("phoenix eagle-import"), "{err}");
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("bad.brd");
    std::fs::write(&input, "not a board").unwrap();
    let output = dir.path().join("board.json");
    let (code, _, err) = call(&[
        "eagle-import",
        "--to-board",
        output.to_str().unwrap(),
        input.to_str().unwrap(),
    ]);
    assert_eq!(code, 2);
    assert!(err.contains("PHOENIX-EAGLE-023"), "{err}");
    assert!(!output.exists());
}
