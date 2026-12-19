// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/kicad_relink.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `phoenix kicad-relink`: the footprints of a board replaced by those of a library.

use eh3d_phoenix_cli::run;

fn call(list: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = list.iter().map(|s| s.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn write(dir: &tempfile::TempDir, name: &str, text: &str) -> String {
    let path = dir.path().join(name);
    std::fs::write(&path, text).unwrap();
    path.to_str().unwrap().to_string()
}

const BOARD: &str = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
  (net 0 "") (net 1 "A") (net 2 "B")
  (footprint "Lib:R" (layer "F.Cu") (at 10 10 90) (path "/abc")
    (fp_text reference "R1" (at 0 -2 90) (layer "F.SilkS"))
    (fp_text value "1k" (at 0 2 90) (layer "F.Fab"))
    (pad "1" smd rect (at -1 0 90) (size 1 1) (layers "F.Cu") (net 1 "A"))
    (pad "2" smd rect (at 1 0 90) (size 1 1) (layers "F.Cu") (net 2 "B")))
  (footprint "Lib:J" (layer "F.Cu") (at 30 10)
    (fp_text reference "J1" (at 0 0) (layer "F.SilkS"))
    (pad "3" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net 1 "A")))
  (footprint "Lib:Other" (layer "F.Cu") (at 50 10)
    (fp_text reference "X1" (at 0 0) (layer "F.SilkS")))
)"#;

const MASTER_R: &str = r#"(footprint "R" (version 20221018) (generator pcbnew) (layer "F.Cu")
  (attr smd)
  (fp_text reference "REF**" (at 0 -3) (layer "F.SilkS"))
  (fp_text value "R" (at 0 3) (layer "F.Fab"))
  (pad "1" smd rect (at -2 0) (size 1.5 1.5) (layers "F.Cu"))
  (pad "2" smd rect (at 2 0) (size 1.5 1.5) (layers "F.Cu")))"#;

const MASTER_J: &str = r#"(footprint "J" (version 20221018) (generator pcbnew) (layer "F.Cu")
  (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu")))"#;

#[test]
fn a_footprint_takes_the_pads_of_the_master_and_keeps_its_place_and_nets() {
    let dir = tempfile::tempdir().unwrap();
    let board = write(&dir, "b.kicad_pcb", BOARD);
    write(&dir, "R.kicad_mod", MASTER_R);
    write(&dir, "J.kicad_mod", MASTER_J);
    let out = dir.path().join("new.kicad_pcb");
    let library = dir.path().to_str().unwrap();
    let (code, text, err) = call(&[
        "kicad-relink",
        "--library",
        library,
        "--out",
        out.to_str().unwrap(),
        &board,
    ]);
    assert_eq!(code, 3, "{text}{err}");
    assert!(
        text.contains("1 footprint(s) replaced, 1 refused, 1 without a master"),
        "{text}"
    );
    assert!(err.contains("PHOENIX-KICAD-019"), "{err}");
    assert!(err.contains("no pad 3"), "{err}");
    let written = std::fs::read_to_string(&out).unwrap();
    let flat = written.split_whitespace().collect::<Vec<_>>().join(" ");
    for want in [
        "(at 10 10 90)",
        "(path \"/abc\")",
        "\"R1\"",
        "(size 1.5 1.5)",
        "(at -2 0 90)",
        "(net 2 \"B\")",
        "\"J1\"",
    ] {
        assert!(flat.contains(want), "{want}: {flat}");
    }
    assert!(!flat.contains("REF**"), "{flat}");
    // never over a file that exists
    let (code, ..) = call(&[
        "kicad-relink",
        "--library",
        library,
        "--out",
        out.to_str().unwrap(),
        &board,
    ]);
    assert_eq!(code, 1);
}

#[test]
fn wrong_use_and_a_file_of_another_kind_are_told() {
    assert_eq!(call(&["kicad-relink"]).0, 2);
    assert_eq!(call(&["kicad-relink", "b.kicad_pcb"]).0, 2);
    let dir = tempfile::tempdir().unwrap();
    let master = write(&dir, "R.kicad_mod", MASTER_R);
    let not_a_board = write(&dir, "x.kicad_pcb", MASTER_J);
    let (code, _, err) = call(&["kicad-relink", "--library", &master, &not_a_board]);
    assert_eq!(code, 1, "{err}");
}
