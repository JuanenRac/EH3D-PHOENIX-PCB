// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/boardedit.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `boardedit` on files written by the tests: a dry run, a new output file, the
//! refusals, the rules and the JSON report.

use std::path::Path;

use eh3d_phoenix_board::{Board, Layer, LayerKind, Net, Segment, Side, Track};
use eh3d_phoenix_cli::run;
use eh3d_phoenix_model::{Nm, ObjectId, Point};
use serde_json::json;

fn id(n: u16) -> ObjectId {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

fn pt(x_mm: i64, y_mm: i64) -> Point {
    Point::from_nm(x_mm * 1_000_000, y_mm * 1_000_000).unwrap()
}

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

/// A board with two copper layers, two nets and one track of the signal net along y = 10 mm.
fn board() -> Board {
    let mut board = Board {
        name: "T".to_owned(),
        ..Board::default()
    };
    for (n, name, side) in [(1, "Top", Side::Top), (2, "Bottom", Side::Bottom)] {
        board.layers.insert(
            id(n),
            Layer {
                name: name.to_owned(),
                kind: LayerKind::Copper,
                side: Some(side),
            },
        );
    }
    board.copper_stack = vec![id(1), id(2)];
    for (n, name) in [(10, "SIG"), (11, "GND")] {
        board.nets.insert(
            id(n),
            Net {
                name: name.to_owned(),
            },
        );
    }
    board.tracks.insert(
        id(40),
        Track {
            net: id(10),
            layer: id(1),
            width: Nm::new(250_000).unwrap(),
            path: vec![Segment::Line {
                start: pt(10, 10),
                end: pt(30, 10),
            }],
        },
    );
    board
}

struct Files {
    dir: tempfile::TempDir,
    board: String,
}

fn files() -> Files {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("in.json");
    std::fs::write(&path, board().to_bytes().unwrap()).unwrap();
    Files {
        board: path.to_str().unwrap().to_owned(),
        dir,
    }
}

fn write(dir: &Path, name: &str, text: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path.to_str().unwrap().to_owned()
}

fn route_gnd(points: &[(i64, i64)]) -> serde_json::Value {
    json!({
        "op": "route",
        "net": id(11).to_string(),
        "layer": id(1).to_string(),
        "points": points
            .iter()
            .map(|(x, y)| json!({"x_nm": x * 1_000_000, "y_nm": y * 1_000_000}))
            .collect::<Vec<_>>(),
        "shape": "orthogonal",
        "horizontal_first": true,
    })
}

fn ops_file(f: &Files, ops: &[serde_json::Value]) -> String {
    write(f.dir.path(), "ops.json", &json!(ops).to_string())
}

#[test]
fn without_out_nothing_is_written_and_the_report_says_what_changed() {
    let f = files();
    let ops = ops_file(&f, &[route_gnd(&[(5, 14), (15, 14)])]);
    let (code, out, err) = call(&["boardedit", "--apply", &ops, &f.board]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("operations applied: 1"), "{out}");
    assert!(out.contains("tracks: 1 -> 2"), "{out}");
    assert!(out.contains("dry run"), "{out}");
    assert_eq!(std::fs::read_dir(f.dir.path()).unwrap().count(), 2);
}

#[test]
fn out_writes_a_new_board_that_is_read_back_and_never_a_file_that_exists() {
    let f = files();
    let ops = ops_file(&f, &[route_gnd(&[(5, 14), (15, 14)])]);
    let out_path = f.dir.path().join("out.json");
    let out_str = out_path.to_str().unwrap();
    let (code, out, err) = call(&["boardedit", "--apply", &ops, "--out", out_str, &f.board]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("written:"), "{out}");
    let written = Board::from_bytes(&std::fs::read(&out_path).unwrap()).unwrap();
    assert_eq!(written.tracks.len(), 2);
    // the input is as it was
    let input = Board::from_bytes(&std::fs::read(&f.board).unwrap()).unwrap();
    assert_eq!(input.tracks.len(), 1);
    // a second run, the input as the output and a format that is not written are refused
    for target in [out_str, f.board.as_str(), "x.txt"] {
        let (code, _, err) = call(&["boardedit", "--apply", &ops, "--out", target, &f.board]);
        assert_eq!(code, 1, "{target}");
        assert!(err.contains("PHOENIX-BEDIT-003"), "{err}");
    }
}

#[test]
fn a_refused_operation_names_its_number_and_writes_nothing() {
    let f = files();
    let missing = json!({"op": "delete_track", "track": id(99).to_string()});
    let ops = ops_file(&f, &[route_gnd(&[(5, 14), (15, 14)]), missing]);
    let out_path = f.dir.path().join("out.json");
    let (code, _, err) = call(&[
        "boardedit",
        "--apply",
        &ops,
        "--out",
        out_path.to_str().unwrap(),
        &f.board,
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-BEDIT-004"), "{err}");
    assert!(err.contains("operation 2 was refused"), "{err}");
    assert!(!out_path.exists());
}

#[test]
fn an_operation_that_adds_a_rule_error_is_refused_unless_it_is_forced() {
    let f = files();
    let rules = write(
        f.dir.path(),
        "rules.json",
        r#"{"format":"phoenix-rules/1","rules":{"min_clearance_nm":200000}}"#,
    );
    let across = route_gnd(&[(20, 8), (20, 12)]);
    let ops = ops_file(&f, std::slice::from_ref(&across));
    let (code, _, err) = call(&["boardedit", "--rules", &rules, "--apply", &ops, &f.board]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-BEDIT-005"), "{err}");
    let forced = json!({"op": "forced", "with": across});
    let ops = ops_file(&f, &[forced]);
    let (code, out, err) = call(&[
        "boardedit",
        "--rules",
        &rules,
        "--json",
        "--apply",
        &ops,
        &f.board,
    ]);
    assert_eq!(code, 1, "{err}");
    let value: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(value["schema"], "phoenix-boardedit/1");
    assert_eq!(value["result"]["forced"], 1);
    assert!(value["rule_errors"].as_u64().unwrap() > 0);
    assert!(value["written"].is_null());
}

#[test]
fn route_shove_pushes_the_neighbour_and_the_report_says_which_track_moved() {
    let f = files();
    let rules = write(
        f.dir.path(),
        "rules.json",
        r#"{"format":"phoenix-rules/1","rules":{"min_clearance_nm":200000}}"#,
    );
    let shove = json!({
        "op": "route_shove",
        "net": id(11).to_string(),
        "layer": id(1).to_string(),
        "points": [
            {"x_nm": 15_000_000, "y_nm": 10_300_000},
            {"x_nm": 25_000_000, "y_nm": 10_300_000},
        ],
        "shape": "orthogonal",
        "horizontal_first": true,
    });
    let ops = ops_file(&f, &[shove]);
    let out_path = f.dir.path().join("pushed.json");
    let (code, out, err) = call(&[
        "boardedit",
        "--rules",
        &rules,
        "--apply",
        &ops,
        "--out",
        out_path.to_str().unwrap(),
        &f.board,
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("shove: 1 track(s) moved"), "{out}");
    assert!(out.contains("tracks: 1 -> 2"), "{out}");
    let written = Board::from_bytes(&std::fs::read(&out_path).unwrap()).unwrap();
    match written.tracks[&id(40)].path.as_slice() {
        [Segment::Line { start, end }] => {
            assert_eq!(start.y_nm.get(), 10_000_000 - 151_001);
            assert_eq!(end.y_nm.get(), 10_000_000 - 151_001);
        }
        other => panic!("{other:?}"),
    }
    // a push that cannot be done is refused with its code and writes nothing
    let across = json!({
        "op": "route_shove",
        "net": id(11).to_string(),
        "layer": id(1).to_string(),
        "points": [
            {"x_nm": 20_000_000, "y_nm": 5_000_000},
            {"x_nm": 20_000_000, "y_nm": 15_000_000},
        ],
        "shape": "orthogonal",
    });
    let ops = ops_file(&f, &[across]);
    let refused = f.dir.path().join("refused.json");
    let (code, _, err) = call(&[
        "boardedit",
        "--rules",
        &rules,
        "--apply",
        &ops,
        "--out",
        refused.to_str().unwrap(),
        &f.board,
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-SHOVE-005"), "{err}");
    assert!(!refused.exists());
}

#[test]
fn round_corners_puts_native_arcs_in_the_track() {
    let f = files();
    let ops = ops_file(
        &f,
        &[
            route_gnd(&[(5, 14), (15, 14), (15, 24)]),
            json!({"op": "round_corners", "net": id(11).to_string(), "radius_nm": 2_000_000}),
        ],
    );
    let out_path = f.dir.path().join("round.json");
    let (code, out, err) = call(&[
        "boardedit",
        "--apply",
        &ops,
        "--out",
        out_path.to_str().unwrap(),
        &f.board,
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("arc: 1 corner(s) rounded"), "{out}");
    let written = Board::from_bytes(&std::fs::read(&out_path).unwrap()).unwrap();
    let gnd = written.tracks.values().find(|t| t.net == id(11)).unwrap();
    assert_eq!(gnd.path.len(), 3);
    assert!(matches!(gnd.path[1], Segment::Arc { .. }));
    // a radius below the smallest one is refused with its code
    let small = ops_file(
        &f,
        &[
            route_gnd(&[(5, 14), (15, 14), (15, 24)]),
            json!({"op": "round_corners", "net": id(11).to_string(), "radius_nm": 1000}),
        ],
    );
    let (code, _, err) = call(&["boardedit", "--apply", &small, &f.board]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-ARC-001"), "{err}");
}

#[test]
fn the_arguments_are_checked() {
    let f = files();
    let ops = ops_file(&f, &[]);
    for args in [
        vec!["boardedit"],
        vec!["boardedit", "--apply", &ops],
        vec!["boardedit", "--bogus", &f.board],
        vec!["boardedit", "--lang", "xx", "--apply", &ops, &f.board],
    ] {
        let (code, _, err) = call(&args);
        assert_eq!(code, 2, "{args:?}");
        assert!(!err.is_empty());
    }
    let bad = write(f.dir.path(), "bad.json", "{}");
    let (code, _, err) = call(&["boardedit", "--apply", &bad, &f.board]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-BEDIT-002"), "{err}");
}

/// An `outline2d` of the programs of enclosures: 40 by 30 mm, one cutout and one keep-out.
fn enclosure_outline() -> String {
    let square = |x0: i64, y0: i64, x1: i64, y1: i64| {
        let nm = |v: i64| v * 1_000_000;
        json!([
            [nm(x0), nm(y0)],
            [nm(x1), nm(y0)],
            [nm(x1), nm(y1)],
            [nm(x0), nm(y1)]
        ])
    };
    json!({
        "artifact": "outline2d",
        "version": 2,
        "units": "nm",
        "outline": square(0, 0, 40, 30),
        "cutouts": [square(32, 20, 36, 24)],
        "keepouts": [{"kind": "route", "side": "top", "outline": square(4, 20, 8, 24)}],
    })
    .to_string()
}

#[test]
fn take_outline_brings_the_outline_cutouts_and_keep_outs_of_a_file() {
    let f = files();
    let outline = write(f.dir.path(), "outline2d.json", &enclosure_outline());
    let out_path = f.dir.path().join("out.json");
    let out_name = out_path.to_str().unwrap();
    let (code, out, err) = call(&[
        "boardedit",
        "--take-outline",
        &outline,
        "--out",
        out_name,
        "--json",
        &f.board,
    ]);
    assert_eq!(code, 0, "{err}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        report["outline_taken"],
        json!({
            "outline_replaced": true,
            "cutouts_added": 1,
            "cutouts_only_on_board": 0,
            "keepouts_added": 1,
            "keepouts_only_on_board": 0,
        })
    );
    let written = Board::from_bytes(&std::fs::read(&out_path).unwrap()).unwrap();
    assert_eq!(written.outline.len(), 4);
    assert_eq!(written.outline_cutouts.len(), 1);
    assert_eq!(written.keepouts.len(), 1);

    // taking the same file again changes nothing
    let (code, out, err) = call(&["boardedit", "--take-outline", &outline, out_name]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("outline taken: outline replaced no, cutouts added 0"),
        "{out}"
    );
}

#[test]
fn take_outline_refuses_what_is_not_an_outline() {
    let f = files();
    let bad = write(f.dir.path(), "outline2d.json", "{}");
    let out_path = f.dir.path().join("out.json");
    let (code, _, err) = call(&[
        "boardedit",
        "--take-outline",
        &bad,
        "--out",
        out_path.to_str().unwrap(),
        &f.board,
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("cannot take the outline of"), "{err}");
    assert!(!out_path.exists());

    // a project of the suite with nothing from the programs of enclosures
    let outline = write(f.dir.path(), "good.json", &enclosure_outline());
    let project = f.dir.path().join("p.eh3d");
    let project = project.to_str().unwrap();
    let (code, _, err) = call(&[
        "boardedit",
        "--take-outline",
        &outline,
        "--out",
        project,
        &f.board,
    ]);
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = call(&["boardedit", "--take-outline", project, &f.board]);
    assert_eq!(code, 1);
    assert!(err.contains("has no cad/board/outline2d.json"), "{err}");
}

#[test]
fn what_an_eagle_file_cannot_hold_is_told_and_ends_with_3() {
    let f = files();
    let mut kept = board();
    kept.keepouts.push(eh3d_phoenix_board::Keepout {
        kind: eh3d_phoenix_board::KeepoutKind::Route,
        side: eh3d_phoenix_board::KeepoutSide::All,
        height: None,
        outline: vec![pt(50, 50), pt(60, 50), pt(60, 60)],
    });
    std::fs::write(&f.board, kept.to_bytes().unwrap()).unwrap();
    let ops = ops_file(&f, &[route_gnd(&[(5, 14), (15, 14)])]);
    let out_path = f.dir.path().join("out.brd");
    let out_str = out_path.to_str().unwrap();
    let (code, _, err) = call(&["boardedit", "--apply", &ops, "--out", out_str, &f.board]);
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("warning:"), "{err}");
    assert!(out_path.is_file());
}
