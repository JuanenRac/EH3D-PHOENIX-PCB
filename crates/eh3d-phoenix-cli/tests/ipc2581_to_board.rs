// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/ipc2581_to_board.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! `ipc2581 --read FILE --to-board FILE`: the exit codes and that nothing is replaced.

use std::fs;

use eh3d_phoenix_cli::run;

const FILE: &str = r#"<IPC-2581 revision="C"><Ecad name="e"><CadHeader units="MILLIMETER"/><CadData>
<Layer name="TOP" layerFunction="SIGNAL" side="TOP" polarity="POSITIVE"/>
<Step name="s"><Profile><Polygon><PolyBegin x="0" y="0"/><PolyStepSegment x="20" y="0"/><PolyStepSegment x="20" y="10"/><PolyStepSegment x="0" y="0"/></Polygon></Profile>
<LayerFeature layerRef="TOP"><Set net="A"><Features><Line startX="1" startY="1" endX="9" endY="1"><LineDesc lineWidth="0.25"/></Line></Features></Set></LayerFeature>
</Step></CadData></Ecad></IPC-2581>"#;

fn command(args: &[&str]) -> (i32, String) {
    let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args, &mut out, &mut err);
    out.extend(err);
    (code, String::from_utf8(out).unwrap())
}

#[test]
fn a_board_is_written_once_and_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.xml");
    fs::write(&input, FILE).unwrap();
    let input = input.to_str().unwrap();
    let board = dir.path().join("board.json");
    let board_path = board.to_str().unwrap();
    let (code, text) = command(&["ipc2581", "--read", input, "--to-board", board_path]);
    assert_eq!(code, 0, "{text}");
    let written = fs::read(&board).unwrap();
    let (code, text) = command(&["ipc2581", "--read", input, "--to-board", board_path]);
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("PHOENIX-IPC2581-004"), "{text}");
    assert_eq!(fs::read(&board).unwrap(), written);
}

#[test]
fn something_left_out_is_exit_3_and_a_file_with_no_profile_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.xml");
    let board = dir.path().join("board.json");
    let board_path = board.to_str().unwrap();
    fs::write(
        &input,
        FILE.replace("lineWidth=\"0.25\"", "lineWidth=\"0\""),
    )
    .unwrap();
    let args = [
        "ipc2581",
        "--read",
        input.to_str().unwrap(),
        "--to-board",
        board_path,
    ];
    let (code, text) = command(&args);
    assert_eq!(code, 3, "{text}");
    assert!(text.contains("PHOENIX-IPC2581-023"), "{text}");
    fs::remove_file(&board).unwrap();
    fs::write(&input, FILE.replace("Profile>", "Other>")).unwrap();
    let (code, text) = command(&args);
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("PHOENIX-IPC2581-022"), "{text}");
    assert!(!board.exists());
    let (code, _) = command(&["ipc2581", "--to-board", board_path, "x.json"]);
    assert_eq!(code, 2);
}
