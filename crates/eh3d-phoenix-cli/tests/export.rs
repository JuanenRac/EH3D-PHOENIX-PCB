// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/export.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `export` on boards written by the tool itself.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eh3d_phoenix_board::{Board, Component, Footprint, Layer, LayerKind, Pad, PadShape, Side};
use eh3d_phoenix_cli::run;
use eh3d_phoenix_eagle_board::write_board;
use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};

const PROFILES: &str = include_str!("../../../config/export_profiles.json");

fn id(n: u16) -> ObjectId {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

fn pt(x: i64, y: i64) -> Point {
    Point::from_nm(x, y).unwrap()
}

/// A board with a top copper layer, an outline and one resistor with a drilled pad.
fn board() -> Board {
    let (top, outline, solder, resistor) = (id(1), id(2), id(3), id(4));
    let mut b = Board {
        name: "Cli board".into(),
        outline: vec![
            pt(0, 0),
            pt(20_000_000, 0),
            pt(20_000_000, 10_000_000),
            pt(0, 10_000_000),
        ],
        copper_stack: vec![top],
        ..Board::default()
    };
    b.layers.insert(
        top,
        Layer {
            name: "Top".into(),
            kind: LayerKind::Copper,
            side: None,
        },
    );
    b.layers.insert(
        outline,
        Layer {
            name: "Outline".into(),
            kind: LayerKind::Outline,
            side: None,
        },
    );
    let mut pads = BTreeMap::new();
    pads.insert(
        id(5),
        Pad {
            number: "1".into(),
            shape: PadShape::Circle {
                diameter: Nm::new(1_600_000).unwrap(),
            },
            at: pt(0, 0),
            rotation: Udeg::ZERO,
            drill: Some(Nm::new(800_000).unwrap()),
            layers: vec![top],
            roundness: 0,
            plated: true,
            slot: None,
            margins: Default::default(),
            copper: None,
        },
    );
    b.footprints.insert(
        solder,
        Footprint {
            name: "AXIAL".into(),
            pads,
        },
    );
    b.components.insert(
        resistor,
        Component {
            refdes: "R1".into(),
            value: "1k".into(),
            symbol: None,
            footprint: solder,
            at: pt(10_000_000, 5_000_000),
            rotation: Udeg::ZERO,
            side: Side::Top,
        },
    );
    b
}

struct Files(tempfile::TempDir);

impl Files {
    fn new() -> Files {
        Files(tempfile::tempdir().unwrap())
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> String {
        let path = self.path(name);
        std::fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().to_owned()
    }

    fn board(&self) -> String {
        self.write("board.json", &board().to_bytes().unwrap())
    }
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

#[test]
fn export_writes_the_files_and_the_manifest() {
    let f = Files::new();
    let json = f.board();
    let out_dir = f.path("fab");
    let out_str = out_dir.to_str().unwrap();
    let (code, out, err) = call(&["export", "--out", out_str, json.as_str()]);
    assert_eq!(code, 0, "{err}");
    // two layers, the plated drill file, the placement file, the bill of materials, the manifest
    assert!(out.contains("6 files written"), "{out}");
    for name in [
        "01_top.gbr",
        "02_outline.gbr",
        "drill_pth.drl",
        "placement.csv",
        "bom.csv",
        "manifest.json",
    ] {
        assert!(out_dir.join(name).is_file(), "{name}");
    }
    let placement = std::fs::read_to_string(out_dir.join("placement.csv")).unwrap();
    assert!(
        placement.contains("R1,1k,AXIAL,10.0000,5.0000,0.00,top"),
        "{placement}"
    );
    // the same board gives the same manifest
    let again = f.path("again");
    let (code, _, _) = call(&["export", "--out", again.to_str().unwrap(), json.as_str()]);
    assert_eq!(code, 0);
    assert_eq!(
        std::fs::read(out_dir.join("manifest.json")).unwrap(),
        std::fs::read(again.join("manifest.json")).unwrap()
    );
}

#[test]
fn export_reads_an_eagle_board_too() {
    let f = Files::new();
    let brd = f.write("b.brd", write_board(&board()).text.as_bytes());
    let out_dir = f.path("fab");
    let (code, _, err) = call(&["export", "--out", out_dir.to_str().unwrap(), brd.as_str()]);
    assert_eq!(code, 0, "{err}");
    assert!(out_dir.join("manifest.json").is_file());
}

#[test]
fn export_uses_the_profile_of_the_file() {
    let f = Files::new();
    let json = f.board();
    let profiles = f.write("profiles.json", PROFILES.as_bytes());
    let out_dir = f.path("fab");
    let (code, _, err) = call(&[
        "export",
        "--profiles",
        profiles.as_str(),
        "--profile",
        "jlc-like",
        "--out",
        out_dir.to_str().unwrap(),
        json.as_str(),
    ]);
    assert_eq!(code, 0, "{err}");
    let positions = std::fs::read_to_string(out_dir.join("positions.csv")).unwrap();
    assert!(positions.starts_with("Designator,Val,Package,Mid X,Mid Y,Rotation,Layer\n"));
    assert!(
        positions.contains("R1,1k,AXIAL,10.0000,5.0000,0,Top"),
        "{positions}"
    );
    assert!(out_dir.join("bom_assembly.csv").is_file());
}

#[test]
fn export_can_also_write_a_package() {
    let f = Files::new();
    let json = f.board();
    let package = f.path("board.eh3dproj");
    let fab = f.path("fab");
    let args = [
        "export",
        "--eh3dproj",
        package.to_str().unwrap(),
        "--out",
        fab.to_str().unwrap(),
        json.as_str(),
    ];
    let (code, _, err) = call(&args);
    assert_eq!(code, 0, "{err}");
    let first = std::fs::read(&package).unwrap();
    assert!(first.starts_with(b"PK"));
    // a file that is there is never replaced, so the same call again is refused
    assert_eq!(call(&args).0, 1);
    assert_eq!(std::fs::read(&package).unwrap(), first);
    // the same board in new places gives the very same package
    let again = f.path("again.eh3dproj");
    let fab_again = f.path("fab_again");
    let (code, _, err) = call(&[
        "export",
        "--eh3dproj",
        again.to_str().unwrap(),
        "--out",
        fab_again.to_str().unwrap(),
        json.as_str(),
    ]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(std::fs::read(&again).unwrap(), first);
}

#[test]
fn export_reports_what_cannot_be_used_with_its_code_in_the_chosen_language() {
    let f = Files::new();
    let json = f.board();
    let out_str = f.path("fab").to_str().unwrap().to_owned();
    // a profile that is not in the file
    let (code, _, err) = call(&[
        "export",
        "--profile",
        "nothing",
        "--out",
        out_str.as_str(),
        json.as_str(),
    ]);
    assert_eq!(code, 2);
    assert!(err.contains("PHOENIX-EXPORT-012"), "{err}");
    let (_, _, german) = call(&[
        "export",
        "--profile",
        "nothing",
        "--lang",
        "de",
        "--out",
        out_str.as_str(),
        json.as_str(),
    ]);
    assert!(german.contains("Exportprofil nicht gefunden"), "{german}");
    // a profile file that is not valid
    let bad = f.write(
        "bad.json",
        b"{\"format\": \"phoenix-export/1\", \"profiles\": [{\"name\": \"\"}]}",
    );
    let (code, _, err) = call(&[
        "export",
        "--profiles",
        bad.as_str(),
        "--out",
        out_str.as_str(),
        json.as_str(),
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-EXPORT-011"), "{err}");
    // the output folder cannot be a file
    let blocker = f.write("blocker", b"x");
    let (code, _, err) = call(&["export", "--out", blocker.as_str(), json.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-EXPORT-013"), "{err}");
}

#[test]
fn export_arguments_and_boards_that_cannot_be_used_exit_2() {
    let f = Files::new();
    let json = f.board();
    let out_str = f.path("fab").to_str().unwrap().to_owned();
    let broken = f.write("broken.json", b"not json");
    let missing = f.path("absent.json").to_str().unwrap().to_owned();
    for list in [
        &["export"][..],
        &["export", json.as_str()],
        &["export", "--out", out_str.as_str()],
        &["export", "--out"],
        &[
            "export",
            "--out",
            out_str.as_str(),
            json.as_str(),
            json.as_str(),
        ],
        &[
            "export",
            "--out",
            out_str.as_str(),
            "--lang",
            "xx",
            json.as_str(),
        ],
        &[
            "export",
            "--out",
            out_str.as_str(),
            "--nonsense",
            json.as_str(),
        ],
        &["export", "--out", out_str.as_str(), broken.as_str()],
        &["export", "--out", out_str.as_str(), missing.as_str()],
    ] {
        let (code, out, err) = call(list);
        // a file that cannot be read is work not done, the rest is wrong use
        let unread = [broken.as_str(), missing.as_str()]
            .iter()
            .any(|f| list.contains(f));
        let wanted = if unread { 1 } else { 2 };
        assert_eq!((code, out.is_empty()), (wanted, true), "{list:?}");
        assert!(!err.is_empty(), "{list:?}");
    }
}

#[test]
fn export_names_the_files_as_the_job_of_a_manufacturer_does() {
    let f = Files::new();
    let json = f.board();
    let out_dir = f.path("jlc");
    let (code, out, err) = call(&[
        "export",
        "--profile",
        "jlcpcb-2l-cam",
        "--out",
        out_dir.to_str().unwrap(),
        json.as_str(),
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("6 files written"), "{out}");
    for name in [
        "cli_board.GTL",
        "cli_board.GKO",
        "cli_board.XLN",
        "placement.csv",
        "bom.csv",
        "manifest.json",
    ] {
        assert!(out_dir.join(name).is_file(), "{name}");
    }
    assert!(!out_dir.join("01_top.gbr").exists());
    // a name that no manufacturer has is still refused
    let again = f.path("none");
    let (code, _, _) = call(&[
        "export",
        "--profile",
        "nobody-cam",
        "--out",
        again.to_str().unwrap(),
        json.as_str(),
    ]);
    assert_ne!(code, 0);
}

#[test]
fn export_adds_back_drill_files_only_when_asked() {
    let f = Files::new();
    let json = f.board();
    // a board with one copper layer: the plan says so and adds nothing, and the command still works
    let cfg = f.path("backdrill.cfg");
    std::fs::write(
        &cfg,
        "nets = S\nboard_thickness_nm = 1600000\ncopper_z_nm = 20000\non_export = no\n",
    )
    .unwrap();
    let out_dir = f.path("fab_bd");
    let (code, out, err) = call(&[
        "export",
        "--back-drill",
        cfg.to_str().unwrap(),
        "--out",
        out_dir.to_str().unwrap(),
        json.as_str(),
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("6 files written"), "{out}");
    assert!(err.contains("PHOENIX-EXPORT-031"), "{err}");
    // a settings file that cannot be used is exit 2, and nothing is written
    let bad = f.path("bad.cfg");
    std::fs::write(&bad, "bogus = 1\n").unwrap();
    let other = f.path("fab_bad");
    let (code, _, err) = call(&[
        "export",
        "--back-drill",
        bad.to_str().unwrap(),
        "--out",
        other.to_str().unwrap(),
        json.as_str(),
    ]);
    assert_eq!(code, 1, "{err}");
    assert!(!other.exists());
    // the package does not hold the back drill files, and that is said
    let both = f.path("fab_both");
    let package = f.path("both.eh3dproj");
    let (code, _, err) = call(&[
        "export",
        "--back-drill",
        cfg.to_str().unwrap(),
        "--out",
        both.to_str().unwrap(),
        "--eh3dproj",
        package.to_str().unwrap(),
        json.as_str(),
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("without the back drill files"), "{err}");
    // without the option nothing of the kind is looked for here
    let plain = f.path("fab_plain");
    let (code, out, _) = call(&["export", "--out", plain.to_str().unwrap(), json.as_str()]);
    assert_eq!(code, 0);
    assert!(out.contains("6 files written"), "{out}");
    assert!(!out.contains("backdrill"), "{out}");
}

#[test]
fn corpus_reduce_shrinks_a_file_on_which_a_command_fails_and_tells_only_counts() {
    let f = Files::new();
    let lines: String = (0..30)
        .map(|n| format!("{{\"secret_name_{n}\": {n}.75,\n"))
        .collect();
    let bad = f.write("bad.json", lines.as_bytes());
    let small = f.path("small.json");
    let fab = f.path("fab_reduce");
    let (code, out, err) = call(&[
        "corpus",
        "reduce",
        "--input",
        bad.as_str(),
        "--out",
        small.to_str().unwrap(),
        "--",
        "export",
        "--out",
        fab.to_str().unwrap(),
        "{}",
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(!out.contains("secret_name"), "{out}");
    assert!(out.contains("lines 30 -> 1"), "{out}");
    let reduced = std::fs::read_to_string(&small).unwrap();
    assert_eq!(reduced.lines().count(), 1, "{reduced}");
    // the file written is never replaced
    let (code, _, _) = call(&[
        "corpus",
        "reduce",
        "--input",
        bad.as_str(),
        "--out",
        small.to_str().unwrap(),
        "--",
        "export",
        "--out",
        fab.to_str().unwrap(),
        "{}",
    ]);
    assert_eq!(code, 1);
    // the words follow the language
    let again = f.path("again.json");
    let (code, out, _) = call(&[
        "corpus",
        "reduce",
        "--input",
        bad.as_str(),
        "--out",
        again.to_str().unwrap(),
        "--lang",
        "es",
        "--",
        "export",
        "--out",
        fab.to_str().unwrap(),
        "{}",
    ]);
    assert_eq!(code, 0);
    assert!(out.contains("líneas 30 -> 1"), "{out}");
}

#[test]
fn corpus_reduce_with_an_input_that_does_not_fail_or_bad_arguments() {
    let f = Files::new();
    let good = f.board();
    let fab = f.path("fab_good");
    let small = f.path("never.json");
    let (code, out, _) = call(&[
        "corpus",
        "reduce",
        "--input",
        good.as_str(),
        "--out",
        small.to_str().unwrap(),
        "--",
        "export",
        "--out",
        fab.to_str().unwrap(),
        "{}",
    ]);
    assert_eq!(code, 1, "{out}");
    assert!(!small.exists());
    // no place for the file in the command, no command, a command that is the reducer itself
    for args in [
        vec![
            "corpus",
            "reduce",
            "--input",
            good.as_str(),
            "--out",
            "x",
            "--",
            "check",
        ],
        vec!["corpus", "reduce", "--input", good.as_str(), "--out", "x"],
        vec![
            "corpus",
            "reduce",
            "--input",
            good.as_str(),
            "--out",
            "x",
            "--",
            "corpus",
            "reduce",
            "{}",
        ],
        vec!["corpus", "reduce", "--out", "x", "--", "check", "{}"],
        vec!["corpus", "reduce", "--bogus", "--", "check", "{}"],
    ] {
        let (code, _, _) = call(&args);
        assert_eq!(code, 2, "{args:?}");
    }
}
