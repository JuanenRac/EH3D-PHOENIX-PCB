// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/panel.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `panel` on boards written by the tool itself.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eh3d_phoenix_board::{
    Board, Component, Footprint, Layer, LayerKind, Net, OutlineArc, Pad, PadShape, Side, Via,
};
use eh3d_phoenix_cli::run;
use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};

fn id(n: u16) -> ObjectId {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

fn pt(x: i64, y: i64) -> Point {
    Point::from_nm(x, y).unwrap()
}

/// A board of 20 by 10 mm with a top copper layer, an outline and one resistor with a drilled pad.
fn board() -> Board {
    let (top, outline, footprint, resistor) = (id(1), id(2), id(3), id(4));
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
        footprint,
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
            footprint,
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
fn a_dry_run_describes_the_panel_and_writes_nothing() {
    let f = Files::new();
    let json = f.board();
    let (code, out, err) = call(&["panel", json.as_str()]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.starts_with("panel 62.0 mm by 42.0 mm, 2 x 2 boards\n"),
        "{out}"
    );
    assert!(
        out.contains("boards use 30.7% of the area of the panel\n"),
        "{out}"
    );
    assert!(out.contains("file panel_01_top.gbr ("), "{out}");
    assert!(out.contains("file panel_drill_pth.drl ("), "{out}");
    assert!(out.contains("dry run: nothing written"), "{out}");
}

#[test]
fn out_writes_the_layers_of_every_copy_to_a_new_folder() {
    let f = Files::new();
    let json = f.board();
    let folder = f.path("panel");
    let name = folder.to_str().unwrap();
    let (code, out, err) = call(&["panel", "--out", name, json.as_str()]);
    assert_eq!(code, 0, "{err}");
    assert!(out.ends_with("written\n"), "{out}");
    for file in [
        "panel_01_top.gbr",
        "panel_profile.gbr",
        "panel_drill_pth.drl",
        "panel_drill_npth.drl",
        "panel_placement.csv",
        "panel_bom.csv",
    ] {
        assert!(folder.join(file).is_file(), "{file}");
    }
    let placement = std::fs::read_to_string(folder.join("panel_placement.csv")).unwrap();
    assert_eq!(placement.lines().filter(|l| l.contains("AXIAL")).count(), 4);
    // 4 pads of the copies and 3 fiducials on the top copper
    let top = std::fs::read_to_string(folder.join("panel_01_top.gbr")).unwrap();
    assert_eq!(top.matches("D03*").count(), 4 + 3, "{top}");
    // a folder that exists is never written into, and the board is never written
    let (code, _, err) = call(&["panel", "--out", name, json.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-PANEL-008"), "{err}");
    let (code, _, err) = call(&["panel", "--lang", "es", "--out", name, json.as_str()]);
    assert_eq!(code, 1);
    assert!(
        err.contains("El archivo de salida no está permitido"),
        "{err}"
    );
    assert_eq!(std::fs::read(&json).unwrap(), board().to_bytes().unwrap());
}

#[test]
fn a_list_of_boards_is_packed_and_summarised_as_json() {
    let f = Files::new();
    let json = f.board();
    let list = format!("{json},{json}");
    let (code, out, err) = call(&["panel", "--boards", list.as_str()]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.starts_with("panel 62.0 mm by 30.0 mm, 2 boards\n"),
        "{out}"
    );
    assert!(
        out.contains("boards use 21.5% of the area of the panel\n"),
        "{out}"
    );
    let (code, out, err) = call(&["panel", "--json", "--boards", list.as_str()]);
    assert_eq!(code, 0, "{err}");
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["mixed"], true);
    assert_eq!(value["copies"].as_array().unwrap().len(), 2);
    assert_eq!(value["copies"][1]["x_nm"], 32_000_000);
    assert_eq!(value["utilisation_permille"], 215);
}

#[test]
fn the_settings_turn_mirror_and_number_the_copies() {
    let f = Files::new();
    let json = f.board();
    let cfg = f.write(
        "panel.cfg",
        b"columns = 2\nrows = 1\ncopy_rotation_deg = 90\ncopy_mirror = true\ncopy_suffix = true\n",
    );
    let folder = f.path("turned");
    let (code, _, err) = call(&[
        "panel",
        "--config",
        cfg.as_str(),
        "--out",
        folder.to_str().unwrap(),
        json.as_str(),
    ]);
    assert_eq!(code, 0, "{err}");
    let placement = std::fs::read_to_string(folder.join("panel_placement.csv")).unwrap();
    assert!(placement.contains("R1_1"), "{placement}");
    assert!(placement.contains("R1_2"), "{placement}");
    // seen from the other side, the parts are on the bottom
    assert!(placement.contains("bottom"), "{placement}");
}

#[test]
fn a_v_score_line_too_close_to_copper_is_refused() {
    let f = Files::new();
    let cfg = f.write(
        "panel.cfg",
        b"columns = 2\nrows = 1\njoint = v_score\ngap_nm = 0\nframe = none\n",
    );
    let clear = f.board();
    let (code, out, err) = call(&["panel", "--config", cfg.as_str(), clear.as_str()]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("joint: V-score, 1 lines\n"), "{out}");
    // a via on the line between the two columns
    let mut with_via = board();
    with_via.nets.insert(id(9), Net { name: "SIG".into() });
    with_via.vias.insert(
        id(10),
        Via {
            net: id(9),
            at: pt(20_000_000, 5_000_000),
            drill: Nm::new(300_000).unwrap(),
            diameter: Nm::new(600_000).unwrap(),
            from_layer: id(1),
            to_layer: id(1),
        },
    );
    let near = f.write("near.json", &with_via.to_bytes().unwrap());
    let (code, _, err) = call(&["panel", "--config", cfg.as_str(), near.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-PANEL-015"), "{err}");
    // a clearance of 0 turns the check off
    let off = f.write(
        "off.cfg",
        b"columns = 2\nrows = 1\njoint = v_score\ngap_nm = 0\nframe = none\nv_score_clearance_nm = 0\n",
    );
    let (code, _, err) = call(&["panel", "--config", off.as_str(), near.as_str()]);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn arguments_and_boards_that_cannot_be_used_exit_2() {
    let f = Files::new();
    let json = f.board();
    for args in [
        vec!["panel"],
        vec!["panel", "--nonsense", json.as_str()],
        vec!["panel", "--boards", json.as_str(), json.as_str()],
        vec!["panel", "--boards", ",", json.as_str()],
        vec!["panel", "--lang", "xx", json.as_str()],
        vec!["panel", "--columns", "many", json.as_str()],
        vec!["panel", "--columns", "0", json.as_str()],
        vec![
            "panel",
            "--profile",
            "nothing",
            "--profiles",
            "/nonexistent/p.json",
            json.as_str(),
        ],
        vec!["panel", "/nonexistent/board.json"],
    ] {
        let (code, out, err) = call(&args);
        let unread = args.iter().any(|a| a.starts_with("/nonexistent"));
        assert_eq!(code, if unread { 1 } else { 2 }, "{args:?}");
        assert!(out.is_empty(), "{args:?}");
        assert!(!err.is_empty(), "{args:?}");
    }
    // boards that are placed on top of each other
    let cfg = f.write(
        "overlap.cfg",
        b"frame = none\nplace = 0,0,0,0,false\nplace = 0,10000000,0,0,false\n",
    );
    let list = format!("{json},{json}");
    let (code, _, err) = call(&["panel", "--config", cfg.as_str(), "--boards", list.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-PANEL-014"), "{err}");
}

#[test]
fn a_named_template_of_the_settings_is_applied_and_an_unknown_one_is_refused() {
    let f = Files::new();
    let json = f.board();
    let cfg = f.write(
        "panel.cfg",
        b"columns = 1\nrows = 1\n[template strip]\ncolumns = 3\n",
    );
    let (code, out, err) = call(&["panel", "--config", cfg.as_str(), json.as_str()]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(", 1 x 1 boards\n"), "{out}");
    let (code, out, err) = call(&[
        "panel",
        "--config",
        cfg.as_str(),
        "--template",
        "strip",
        json.as_str(),
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(", 3 x 1 boards\n"), "{out}");
    let (code, _, err) = call(&[
        "panel",
        "--config",
        cfg.as_str(),
        "--template",
        "nope",
        json.as_str(),
    ]);
    assert_eq!(code, 2);
    assert!(err.contains("no template nope"), "{err}");
}

fn fab_config() -> String {
    format!("{}/../../config/panel_fab.cfg", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn the_rules_of_a_maker_judge_the_panel_and_the_exit_code_follows_the_errors() {
    let f = Files::new();
    let json = f.board();
    let fab = fab_config();
    let (code, out, err) = call(&[
        "panel",
        "--fab-rules",
        "common",
        "--fab-config",
        &fab,
        json.as_str(),
    ]);
    assert_eq!(code, 1, "{err}");
    assert!(
        out.contains("Panel rules: common (the figures are not verified"),
        "{out}"
    );
    assert!(out.contains("error: PHOENIX-PANEL-025"), "{out}");
    assert!(out.contains("warning: PHOENIX-PANEL-029"), "{out}");
    // the panel is still described
    assert!(out.contains("panel 62.0 mm by 42.0 mm"), "{out}");
    let (code, out, _) = call(&[
        "panel",
        "--fab-rules",
        "common",
        "--fab-config",
        &fab,
        "--lang",
        "pt",
        json.as_str(),
    ]);
    assert_eq!(code, 1);
    assert!(out.contains("Regras de painel: common"), "{out}");
    assert!(
        out.contains("Os furos de rutura não cumprem os limites do fabricante"),
        "{out}"
    );
}

#[test]
fn a_panel_set_to_the_figures_of_the_maker_meets_them() {
    let f = Files::new();
    let json = f.board();
    let fab = fab_config();
    let config = f.write(
        "panel.cfg",
        b"mouse_bite_pitch_nm = 1000000\nmouse_bite_holes = 5\ntab_width_nm = 5000000\ntabs_per_edge = 1\ntooling_hole_diameter_nm = 2000000\n",
    );
    let (code, out, err) = call(&[
        "panel",
        "--config",
        &config,
        "--fab-rules",
        "pcbway",
        "--fab-config",
        &fab,
        json.as_str(),
    ]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert!(out.contains("the panel meets these rules"), "{out}");
}

#[test]
fn a_v_cut_panel_is_judged_by_its_size_and_the_json_carries_the_report() {
    let f = Files::new();
    let json = f.board();
    let fab = fab_config();
    let config = f.write("v.cfg", b"joint = v_score\n");
    let (code, out, err) = call(&[
        "panel",
        "--config",
        &config,
        "--fab-rules",
        "common",
        "--fab-config",
        &fab,
        "--json",
        json.as_str(),
    ]);
    assert_eq!(code, 1, "{err}");
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    let report = &value["fab_rules"];
    assert_eq!(report["rules"], "common");
    assert_eq!(report["verified"], false);
    assert!(report["errors"].as_u64().unwrap() >= 1, "{report}");
    let codes: Vec<&str> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["code"].as_str().unwrap())
        .collect();
    assert!(codes.contains(&"PHOENIX-PANEL-022"), "{codes:?}");
    assert!(!codes.contains(&"PHOENIX-PANEL-024"), "{codes:?}");
}

#[test]
fn the_options_of_the_rules_are_refused_by_name() {
    let f = Files::new();
    let json = f.board();
    let fab = fab_config();
    let (code, _, err) = call(&[
        "panel",
        "--fab-rules",
        "nobody",
        "--fab-config",
        &fab,
        json.as_str(),
    ]);
    assert_eq!(code, 2);
    assert!(
        err.contains("no rules called 'nobody' (the sets are: common, jlcpcb, pcbway)"),
        "{err}"
    );
    let (code, _, err) = call(&["panel", "--fab-config", &fab, json.as_str()]);
    assert_eq!(code, 2);
    assert!(err.contains("--fab-config needs --fab-rules"), "{err}");
    let bad = f.write("bad.cfg", b"[rules a]\nunknown_key = 1\n");
    let (code, _, err) = call(&[
        "panel",
        "--fab-rules",
        "a",
        "--fab-config",
        &bad,
        json.as_str(),
    ]);
    assert_eq!(code, 1);
    assert!(
        err.contains("PHOENIX-PANEL-001") && err.contains("unknown key unknown_key"),
        "{err}"
    );
}

/// The board of `board()` with its four corners rounded at a radius of 2 mm.
fn rounded_board() -> Board {
    let mut b = board();
    b.outline = vec![
        pt(2_000_000, 0),
        pt(18_000_000, 0),
        pt(20_000_000, 2_000_000),
        pt(20_000_000, 8_000_000),
        pt(18_000_000, 10_000_000),
        pt(2_000_000, 10_000_000),
        pt(0, 8_000_000),
        pt(0, 2_000_000),
    ];
    b.outline_arcs = [1, 3, 5, 7]
        .map(|edge| OutlineArc {
            edge,
            sweep: Udeg::new(90_000_000).unwrap(),
        })
        .to_vec();
    b
}

#[test]
fn rounded_corners_are_refused_unless_the_person_asks_for_the_rectangle() {
    let f = Files::new();
    let json = f.write("round.json", &rounded_board().to_bytes().unwrap());
    let (code, out, err) = call(&["panel", json.as_str()]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(err.contains("PHOENIX-PANEL-009"), "{err}");
    assert!(err.contains("--box-rounded-corners"), "{err}");
}

#[test]
fn rounded_corners_are_cut_along_the_rectangle_when_asked_and_the_loss_is_told() {
    let f = Files::new();
    let json = f.write("round.json", &rounded_board().to_bytes().unwrap());
    let folder = f.path("panel");
    let (code, out, err) = call(&[
        "panel",
        "--box-rounded-corners",
        "--out",
        folder.to_str().unwrap(),
        json.as_str(),
    ]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.starts_with("panel 62.0 mm by 42.0 mm, 2 x 2 boards\n"),
        "{out}"
    );
    assert!(
        out.contains("note PHOENIX-PANEL-030: Rounded corners are lost"),
        "{out}"
    );
    assert!(folder.join("panel_profile.gbr").is_file());

    // the same from the settings, in another language
    let settings = f.write("panel.cfg", b"box_rounded_corners = true\n");
    let (code, out, err) = call(&[
        "panel",
        "--config",
        settings.as_str(),
        "--lang",
        "es",
        json.as_str(),
    ]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Las esquinas redondeadas se pierden"), "{out}");
}

#[test]
fn the_rectangle_option_does_not_take_a_board_of_another_shape() {
    let f = Files::new();
    let mut cut = board();
    cut.outline = vec![
        pt(0, 0),
        pt(20_000_000, 0),
        pt(20_000_000, 8_000_000),
        pt(18_000_000, 10_000_000),
        pt(0, 10_000_000),
    ];
    let json = f.write("cut.json", &cut.to_bytes().unwrap());
    let (code, out, err) = call(&["panel", "--box-rounded-corners", json.as_str()]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(err.contains("PHOENIX-PANEL-009"), "{err}");
}

#[test]
fn positions_that_a_single_board_cannot_use_are_told() {
    let f = Files::new();
    let json = f.board();
    let cfg = f.write("place.cfg", b"frame = none\nplace = 0,0,0,0,false\n");
    let (code, out, err) = call(&["panel", "--config", cfg.as_str(), json.as_str()]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("apply only with --boards"), "{out}");
}

#[test]
fn the_json_report_carries_what_the_export_had_to_say() {
    let f = Files::new();
    let json = f.board();
    let (code, out, err) = call(&["panel", "--json", json.as_str()]);
    assert_eq!(code, 0, "{err}");
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(value["messages"].is_array(), "{out}");
}
