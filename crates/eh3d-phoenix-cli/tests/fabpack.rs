// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/fabpack.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands `pnp`, `stencil` and `fabpack` on a board written by the test itself.

use std::fs;
use std::path::Path;

use eh3d_phoenix_board::{Board, Component, Footprint, Id, Layer, LayerKind, Pad, PadShape, Side};
use eh3d_phoenix_cli::run;
use eh3d_phoenix_export::fabpack::verify_pack;
use eh3d_phoenix_export::zipfile::read_zip;
use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};

const MM: i64 = 1_000_000;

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

fn id(n: u32) -> Id {
    ObjectId::from_parts(1_700_000_000_000, (n & 0xfff) as u16, u64::from(n)).unwrap()
}

fn pt(x: i64, y: i64) -> Point {
    Point::from_nm(x, y).unwrap()
}

fn pad(number: &str, x: i64, paste: Id) -> Pad {
    Pad {
        number: number.to_owned(),
        shape: PadShape::Rect {
            width: Nm::new(800_000).unwrap(),
            height: Nm::new(MM).unwrap(),
        },
        at: pt(x, 0),
        rotation: Udeg::new(0).unwrap(),
        drill: None,
        layers: vec![id(1), paste],
        roundness: 0,
        plated: true,
        slot: None,
        margins: Default::default(),
        copper: None,
    }
}

fn component(refdes: &str, footprint: u32, at: (i64, i64), side: Side) -> Component {
    Component {
        refdes: refdes.to_owned(),
        value: "10k".to_owned(),
        symbol: None,
        footprint: id(footprint),
        at: pt(at.0, at.1),
        rotation: Udeg::new(0).unwrap(),
        side,
    }
}

/// A board of 10 mm by 10 mm with a copper layer and a paste layer for each face, R1 and R2 on
/// the top face and C1 on the bottom face.
fn board() -> Board {
    let mut b = Board {
        name: "fab".to_owned(),
        outline: vec![
            pt(0, 0),
            pt(10 * MM, 0),
            pt(10 * MM, 10 * MM),
            pt(0, 10 * MM),
        ],
        ..Board::default()
    };
    for (n, name, kind, side) in [
        (1, "F.Cu", LayerKind::Copper, None),
        (2, "F.Paste", LayerKind::Paste, Some(Side::Top)),
        (3, "B.Paste", LayerKind::Paste, Some(Side::Bottom)),
    ] {
        b.layers.insert(
            id(n),
            Layer {
                name: name.to_owned(),
                kind,
                side,
            },
        );
    }
    for (n, paste) in [(10, id(2)), (11, id(3))] {
        let mut footprint = Footprint {
            name: "R0603".to_owned(),
            pads: Default::default(),
        };
        footprint.pads.insert(id(100), pad("1", -800_000, paste));
        footprint.pads.insert(id(101), pad("2", 900_000, paste));
        b.footprints.insert(id(n), footprint);
    }
    b.components
        .insert(id(20), component("R1", 10, (3 * MM, 3 * MM), Side::Top));
    b.components
        .insert(id(21), component("R2", 10, (6 * MM, 6 * MM), Side::Top));
    b.components
        .insert(id(22), component("C1", 11, (8 * MM, 2 * MM), Side::Bottom));
    b
}

fn write_board(dir: &Path) -> String {
    let path = dir.join("board.json");
    fs::write(&path, board().to_bytes().unwrap()).unwrap();
    path.to_str().unwrap().to_owned()
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_str().unwrap().to_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn pnp_writes_the_centres_of_each_face_to_a_new_folder_only() {
    let dir = tempfile::tempdir().unwrap();
    let board = write_board(dir.path());
    let (code, out, err) = command(&["pnp", board.as_str()]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert!(out.contains("top: 2 part(s), bottom: 1 part(s), left out: 0\n"));
    assert!(out.contains("dry run"));

    let target = dir.path().join("pnp");
    let target = target.to_str().unwrap();
    let (code, out, err) = command(&["pnp", "--dnp", "R2", "--out", target, board.as_str()]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert_eq!(
        names(Path::new(target)),
        vec![
            "pnp_bottom.csv",
            "pnp_bottom.json",
            "pnp_top.csv",
            "pnp_top.json"
        ]
    );
    let top = fs::read_to_string(Path::new(target).join("pnp_top.csv")).unwrap();
    assert_eq!(
        top,
        "Ref,Value,Package,PosX(mm),PosY(mm),Rot(deg),Side\nR1,10k,R0603,3.0500,3.0000,0.00,top\n"
    );
    let bottom = fs::read_to_string(Path::new(target).join("pnp_bottom.csv")).unwrap();
    assert!(bottom.contains("C1,10k,R0603,7.9500,2.0000,0.00,bottom\n"));
    let json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(Path::new(target).join("pnp_top.json")).unwrap())
            .unwrap();
    assert_eq!(json["format"], "phoenix-pnp/1");
    assert_eq!(json["not_fitted"][0], "R2");

    let (code, _, err) = command(&["pnp", "--out", target, board.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-PCBPNP-009"), "{err}");
}

#[test]
fn pnp_writes_one_placement_file_in_the_columns_of_an_assembler() {
    let dir = tempfile::tempdir().unwrap();
    let board = write_board(dir.path());
    let target = dir.path().join("pnp");
    let target = target.to_str().unwrap();
    let (code, out, err) = command(&[
        "pnp",
        "--dnp",
        "R2",
        "--assembler",
        "jlcpcb",
        "--out",
        target,
        board.as_str(),
    ]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert!(out.contains(&format!("written: {target}/pnp_jlcpcb.csv\n")));
    let text = fs::read_to_string(Path::new(target).join("pnp_jlcpcb.csv")).unwrap();
    assert_eq!(
        text,
        "Designator,Mid X,Mid Y,Layer,Rotation\n\
         R1,3.0500mm,3.0000mm,Top,0.00\n\
         C1,7.9500mm,2.0000mm,Bottom,0.00\n"
    );

    // a format of the settings file of the test, and the wrong uses
    let config = dir.path().join("assembler.cfg");
    fs::write(
        &config,
        "placement.mine = Ref=ref|Side=side\ndelimiter = semicolon\n",
    )
    .unwrap();
    let again = dir.path().join("again");
    let again = again.to_str().unwrap();
    let (code, _, err) = command(&[
        "pnp",
        "--assembler",
        "mine",
        "--assembler-config",
        config.to_str().unwrap(),
        "--out",
        again,
        board.as_str(),
    ]);
    assert_eq!((code, err.as_str()), (0, ""));
    let mine = fs::read_to_string(Path::new(again).join("pnp_mine.csv")).unwrap();
    assert_eq!(mine, "Ref;Side\nR1;top\nR2;top\nC1;bottom\n");
    for args in [
        vec!["pnp", "--assembler", "nope", board.as_str()],
        vec!["pnp", "--assembler-config", "x.cfg", board.as_str()],
    ] {
        let (code, _, err) = command(&args);
        assert_eq!(code, 2, "{args:?}");
        assert!(err.contains("PHOENIX-PCBPNP-0"), "{args:?}: {err}");
    }
}

#[test]
fn stencil_writes_the_openings_and_the_report_to_a_new_folder_only() {
    let dir = tempfile::tempdir().unwrap();
    let board = write_board(dir.path());
    let (code, out, err) = command(&["stencil", board.as_str()]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert!(out.contains("openings: 6, split into windows: 0, below a ratio: 0, taken away: 0\n"));

    let target = dir.path().join("stencil");
    let target = target.to_str().unwrap();
    let (code, out, err) = command(&["stencil", "--out", target, board.as_str()]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert_eq!(
        names(Path::new(target)),
        vec![
            "stencil_bottom.gbr",
            "stencil_report.csv",
            "stencil_top.gbr"
        ]
    );
    let top = fs::read_to_string(Path::new(target).join("stencil_top.gbr")).unwrap();
    assert!(top.contains("%TF.FileFunction,Paste,Top*%\n"));
    assert!(top.contains("X2200000Y3000000D03*\n"));

    let (code, _, err) = command(&["stencil", "--out", target, board.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-STENCIL-009"), "{err}");
    let (code, _, err) = command(&["stencil", "--config", "nothing.cfg", board.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-FABPACK-008"), "{err}");
}

#[test]
fn fabpack_writes_a_deterministic_zip_that_reads_back_and_never_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let board = write_board(dir.path());
    let (code, out, err) = command(&["fabpack", board.as_str()]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert!(out.contains("dry run"));
    assert!(out.contains("pnp/pnp_top.csv"));

    let one = dir.path().join("one.zip");
    let two = dir.path().join("two.ZIP");
    for path in [&one, &two] {
        let target = path.to_str().unwrap();
        let (code, out, err) = command(&[
            "fabpack",
            "--panel-boards",
            "4",
            "--out",
            target,
            board.as_str(),
        ]);
        assert_eq!((code, err.as_str()), (0, ""), "{out}");
        assert!(out.contains(&format!("written: {target} (zip file)\n")));
    }
    let bytes = fs::read(&one).unwrap();
    assert_eq!(bytes, fs::read(&two).unwrap());
    let report = verify_pack(&bytes).unwrap();
    assert_eq!(report.board, "fab");
    assert_eq!(report.profile, "generic");
    let entries = read_zip(&bytes).unwrap();
    let names: Vec<&str> = entries.iter().map(|(n, _)| n.as_str()).collect();
    for expected in [
        "bom/bom_assembly.json",
        "bom/bom_board.csv",
        "bom/bom_bottom.csv",
        "bom/bom_top.csv",
        "pnp/pnp_bottom.csv",
        "pnp/pnp_top.json",
        "stencil/stencil_report.csv",
        "stencil/stencil_top.gbr",
        "manifest.json",
    ] {
        assert!(names.contains(&expected), "{expected} in {names:?}");
    }
    assert_eq!(names.last(), Some(&"manifest.json"));
    assert!(names.iter().any(|n| n.starts_with("gerber/")));
    let top_bom = entries
        .iter()
        .find(|(n, _)| n == "bom/bom_top.csv")
        .map(|(_, b)| String::from_utf8(b.clone()).unwrap())
        .unwrap();
    assert!(top_bom.contains("R1 R2,2,8,10k,R0603"), "{top_bom}");

    let (code, _, err) = command(&["fabpack", "--out", one.to_str().unwrap(), board.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-FABPACK-004"), "{err}");
    assert_eq!(fs::read(&one).unwrap(), bytes);

    let folder = dir.path().join("pack");
    let (code, out, err) = command(&["fabpack", "--out", folder.to_str().unwrap(), board.as_str()]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert!(folder.join("manifest.json").is_file());
    assert!(folder.join("pnp").join("pnp_top.csv").is_file());
}

#[test]
fn the_commands_refuse_what_they_cannot_use() {
    for args in [
        vec!["pnp"],
        vec!["stencil"],
        vec!["fabpack"],
        vec!["pnp", "--units", "inch", "b.json"],
        vec!["fabpack", "--panel-boards", "0", "b.json"],
        vec!["stencil", "--lang", "xx", "b.json"],
        vec!["pnp", "missing.json"],
    ] {
        let (code, _, err) = command(&args);
        let wanted = if args.contains(&"missing.json") { 1 } else { 2 };
        assert_eq!(code, wanted, "{args:?}: {err}");
        assert!(!err.is_empty(), "{args:?}");
    }
}

#[test]
fn a_part_given_as_not_fitted_is_out_of_the_bill_too() {
    let dir = tempfile::tempdir().unwrap();
    let board = write_board(dir.path());
    let pack = dir.path().join("pack");
    let pack = pack.to_str().unwrap();
    let (code, out, err) = command(&["fabpack", "--dnp", "R1", "--out", pack, board.as_str()]);
    assert_eq!(code, 0, "{out}{err}");
    let bill = fs::read_to_string(Path::new(pack).join("bom/bom_board.csv")).unwrap();
    assert!(
        bill.lines().any(|l| l.contains("R1") && l.contains("dnp")),
        "{bill}"
    );
    let other = dir.path().join("other");
    let (code, _, err) = command(&[
        "fabpack",
        "--dnp",
        "R99",
        "--out",
        other.to_str().unwrap(),
        board.as_str(),
    ]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("R99"), "{err}");
}

#[test]
fn what_the_reader_of_the_board_leaves_out_is_told_and_ends_with_3() {
    let dir = tempfile::tempdir().unwrap();
    let board = dir.path().join("hatched.brd");
    fs::write(
        &board,
        "<eagle version=\"9.6.2\"><drawing><layers>\
         <layer number=\"1\" name=\"Top\" color=\"4\" fill=\"1\"/>\
         <layer number=\"16\" name=\"Bottom\" color=\"1\" fill=\"1\"/>\
         <layer number=\"20\" name=\"Dimension\" color=\"15\" fill=\"1\"/></layers><board><plain>\
         <wire x1=\"0\" y1=\"0\" x2=\"20\" y2=\"0\" width=\"0\" layer=\"20\"/>\
         <wire x1=\"20\" y1=\"0\" x2=\"20\" y2=\"10\" width=\"0\" layer=\"20\"/>\
         <wire x1=\"20\" y1=\"10\" x2=\"0\" y2=\"10\" width=\"0\" layer=\"20\"/>\
         <wire x1=\"0\" y1=\"10\" x2=\"0\" y2=\"0\" width=\"0\" layer=\"20\"/></plain>\
         <libraries/><elements/><signals><signal name=\"GND\">\
         <polygon width=\"0.2\" layer=\"1\" pour=\"hatch\" isolate=\"0.3\">\
         <vertex x=\"1\" y=\"1\"/><vertex x=\"9\" y=\"1\"/><vertex x=\"9\" y=\"9\"/></polygon>\
         </signal></signals></board></drawing></eagle>",
    )
    .unwrap();
    let out_folder = dir.path().join("files");
    let (code, out, err) = command(&[
        "export",
        "--out",
        out_folder.to_str().unwrap(),
        board.to_str().unwrap(),
    ]);
    assert!(err.contains("hatched"), "{out}{err}");
    assert_eq!(code, 3, "{out}{err}");
}

#[test]
fn pnp_refuses_a_part_given_as_not_fitted_that_the_board_does_not_have() {
    let dir = tempfile::tempdir().unwrap();
    let board = write_board(dir.path());
    let (code, _, err) = command(&["pnp", "--dnp", "R112", board.as_str()]);
    assert_ne!(code, 0, "{err}");
    assert!(err.contains("R112"), "{err}");
}
