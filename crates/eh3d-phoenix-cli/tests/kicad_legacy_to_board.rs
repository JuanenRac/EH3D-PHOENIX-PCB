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
    let other: &[u8] = b"Cmp-Mod V01\n\nEndListe\n";
    for (name, bytes) in [("u.brd", &utf16[..]), ("c.brd", cut), ("o.cmp", other)] {
        let input = path_in(dir.path(), name);
        fs::write(&input, bytes).unwrap();
        let (code, _, err) = command(&["kicad-legacy-import", "--to-board", &target, &input]);
        assert_eq!(code, 2, "{name}: {err}");
        assert!(!Path::new(&target).exists(), "{name}");
    }
    let (code, _, _) = command(&["kicad-legacy-import", "--to-board"]);
    assert_eq!(code, 2);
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
#[ignore = "necesita EH3D_CORPUS"]
fn the_old_boards_of_the_private_folder_become_boards_or_are_refused_with_a_code() {
    let Some(root) = std::env::var_os("EH3D_CORPUS").map(PathBuf::from) else {
        eprintln!("SALTADO: EH3D_CORPUS does not name a folder");
        return;
    };
    let mut found = Vec::new();
    boards_under(&root.join("kicad"), 0, &mut found);
    let dir = tempfile::tempdir().unwrap();
    let (mut tried, mut made, mut refused) = (0usize, 0usize, 0usize);
    for (n, path) in found.iter().enumerate() {
        let Ok(bytes) = fs::read(path) else { continue };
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
}
