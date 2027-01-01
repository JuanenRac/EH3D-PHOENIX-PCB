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

/// Relinks a board against masters written into one folder; the text written and what was said.
fn relinked(board: &str, masters: &[(&str, &str)]) -> (i32, String, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let board = write(&dir, "b.kicad_pcb", board);
    for (name, text) in masters {
        write(&dir, &format!("{name}.kicad_mod"), text);
    }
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
    let written = std::fs::read_to_string(&out).unwrap_or_default();
    let flat = written.split_whitespace().collect::<Vec<_>>().join(" ");
    (code, text, err, flat)
}

const BOTTOM_BOARD: &str = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
  (net 0 "") (net 1 "A") (net 2 "B")
  (footprint "Lib:R" (layer "B.Cu") (at 10 10 90)
    (fp_text reference "R1" (at 0 -2 90) (layer "B.SilkS") (effects (font (size 1 1))))
    (pad "1" smd rect (at -1 0 90) (size 1 1) (layers "B.Cu") (net 1 "A"))
    (pad "2" smd rect (at 1 0 90) (size 1 1) (layers "B.Cu") (net 2 "B")))
)"#;

const MASTER_R_LINE: &str = r#"(footprint "R" (version 20221018) (generator pcbnew) (layer "F.Cu")
  (fp_text reference "REF**" (at 0 -3) (layer "F.SilkS") (effects (font (size 1 1))))
  (fp_line (start -1 1) (end 2 3) (layer "F.SilkS") (width 0.1))
  (fp_text user "X" (at 0 3) (layer "F.Fab") (effects (font (size 1 1))))
  (pad "1" smd rect (at -2 0) (size 1.5 1.5) (layers "F.Cu" "F.Mask"))
  (pad "2" smd rect (at 2 0 30) (size 1.5 1.5) (layers "F.Cu")))"#;

#[test]
fn a_footprint_on_the_bottom_takes_the_master_mirrored_and_keeps_its_nets() {
    let (code, text, err, flat) = relinked(BOTTOM_BOARD, &[("R", MASTER_R_LINE)]);
    assert_eq!(code, 0, "{text}{err}");
    assert!(text.contains("mirrored for the bottom side"), "{text}");
    for want in [
        "(layer \"B.Cu\") (at 10 10 90)",
        // y negated (pad 1 stays on its side), the turn of the footprint minus the own turn
        "(pad \"1\" smd rect (at -2 0 90) (size 1.5 1.5) (layers \"B.Cu\" \"B.Mask\") (net 1 \"A\")",
        "(at 2 0 60)",
        "(net 2 \"B\")",
        "(start -1 -1) (end 2 -3) (layer \"B.SilkS\")",
        "(fp_text user \"X\" (at 0 -3 270)",
        "(layer \"B.Fab\") (effects (font (size 1 1) ) (justify mirror) )",
    ] {
        assert!(flat.contains(want), "{want}: {flat}");
    }
    assert!(
        !flat.contains("F.SilkS") && !flat.contains("REF**"),
        "{flat}"
    );
}

const ZONE_BOARD: &str = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
  (net 0 "") (net 1 "A")
  (footprint "Lib:Z" (layer "F.Cu") (at 5 5) (uuid "fp")
    (fp_line (start 0 0) (end 1 0) (layer "F.SilkS") (uuid "l1"))
    (fp_line (start 0 1) (end 1 1) (layer "F.SilkS") (uuid "l2"))
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net 1 "A") (uuid "p1"))
    (zone (net 0) (net_name "") (layer "F.Cu") (uuid "z1") (polygon (pts (xy 5 5) (xy 6 5) (xy 6 6))))
    (group "g" (id "gid") (members "l1" "l2" "gone")))
  (footprint "Lib:G" (layer "F.Cu") (at 20 5) (uuid "fp2")
    (fp_line (start 0 0) (end 1 0) (layer "F.SilkS") (uuid "m1"))
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net 1 "A") (uuid "p2"))
    (group "h" (id "hid") (members "gone1" "gone2")))
)"#;

const MASTER_Z: &str = r#"(footprint "Z" (version 20221018) (generator pcbnew) (layer "F.Cu")
  (fp_line (start 0 0) (end 2 0) (layer "F.SilkS") (uuid "x1"))
  (pad "1" smd rect (at 0 0) (size 2 2) (layers "F.Cu") (uuid "xp"))
  (zone (net 0) (net_name "") (layer "F.Cu") (uuid "xz") (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1))))
  (group "mg" (id "mgid") (members "x1")))"#;

const MASTER_G: &str = r#"(footprint "G" (version 20221018) (generator pcbnew) (layer "F.Cu")
  (fp_line (start 0 0) (end 3 0) (layer "F.SilkS") (uuid "y1"))
  (pad "1" smd rect (at 0 0) (size 2 2) (layers "F.Cu") (uuid "yp")))"#;

#[test]
fn a_footprint_with_a_zone_or_a_group_is_replaced_and_what_is_left_is_said() {
    let (code, text, err, flat) = relinked(ZONE_BOARD, &[("Z", MASTER_Z), ("G", MASTER_G)]);
    assert_eq!(code, 0, "{text}{err}");
    // the zone of the board stays and the one of the master is not copied
    assert!(flat.contains("(uuid \"z1\")"), "{flat}");
    assert!(!flat.contains("\"xz\""), "{flat}");
    assert!(
        text.contains("1 zone(s) of the footprint kept as drawn"),
        "{text}"
    );
    assert!(
        text.contains("1 zone(s) of the master not copied"),
        "{text}"
    );
    assert!(
        text.contains("1 group(s) of the master not copied"),
        "{text}"
    );
    // the new drawing takes the identifier of the old one in the same place; the group keeps the
    // members that exist
    assert!(
        flat.contains("(end 2 0) (layer \"F.SilkS\") (uuid \"l1\")"),
        "{flat}"
    );
    assert!(flat.contains("(members \"l1\")"), "{flat}");
    assert!(text.contains("the group g lost 2 member(s)"), "{text}");
    // a group none of whose members is left is left out, and said
    assert!(!flat.contains("\"hid\""), "{flat}");
    assert!(text.contains("the group h was left out"), "{text}");
    assert!(flat.contains("(net 1 \"A\")"), "{flat}");
}

#[test]
fn the_net_classes_of_the_rule_file_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    let board = write(&dir, "b.kicad_pcb", BOARD);
    write(&dir, "R.kicad_mod", MASTER_R);
    write(&dir, "J.kicad_mod", MASTER_J);
    let library = dir.path().to_str().unwrap();
    let before = |rules: &str| -> usize {
        let (_, text, err) = call(&[
            "kicad-relink",
            "--library",
            library,
            "--rules",
            rules,
            &board,
        ]);
        text.split("rule errors: ")
            .nth(1)
            .and_then(|rest| rest.split(" before").next())
            .and_then(|count| count.parse().ok())
            .unwrap_or_else(|| panic!("{text}{err}"))
    };
    let plain = write(
        &dir,
        "plain.json",
        r#"{"format":"phoenix-rules/1","rules":{}}"#,
    );
    // the pads of the resistor are 1 mm apart before the change, under the 1.5 mm of the class
    let classes = write(
        &dir,
        "classes.json",
        r#"{"format":"phoenix-rules/2","rules":{},
            "classes":[{"name":"a","nets":["A"],"min_clearance_nm":1500000}]}"#,
    );
    assert!(before(&classes) > before(&plain));
}
