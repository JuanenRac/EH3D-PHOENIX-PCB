// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/tests/openings_sides.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! What of an EAGLE board changes the fabrication files: the side of mirrored parts, the mask and
//! paste openings, the shapes of the design rules, the pours and what is not applied. The files
//! are written by hand for these tests.

use eh3d_phoenix_board::{Id, Pad, PadShape};
use eh3d_phoenix_eagle_board::{
    read_board, read_board_with_limits, write_board, EagleLimits, ReadBoard,
};
use eh3d_phoenix_model::ObjectId;

fn ids() -> impl FnMut() -> Id {
    let mut n = 3000u16;
    move || {
        n += 1;
        ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
    }
}

fn read(text: &str) -> ReadBoard {
    read_board(text, &mut ids()).unwrap()
}

fn mm(v: f64) -> i64 {
    (v * 1_000_000.0).round() as i64
}

fn messages(read: &ReadBoard) -> Vec<&str> {
    read.diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect()
}

fn said(read: &ReadBoard, what: &str) -> bool {
    messages(read).iter().any(|m| m.contains(what))
}

/// A board with the outer, mask and paste layers and the given parts of the file.
fn file(rules: &str, package: &str, elements: &str, signals: &str, plain: &str) -> String {
    let layers: String = [1, 16, 20, 29, 30, 31, 32]
        .iter()
        .map(|n| format!("<layer number=\"{n}\" name=\"L{n}\"/>"))
        .collect();
    format!(
        "<eagle version=\"9.6.2\"><drawing><layers>{layers}</layers><board><plain>{plain}</plain>\
         <libraries><library name=\"lib\"><packages><package name=\"P\">{package}</package>\
         </packages></library></libraries>{rules}<elements>{elements}</elements>\
         <signals>{signals}</signals></board></drawing></eagle>"
    )
}

fn rules_of(params: &[(&str, &str)]) -> String {
    let params: String = params
        .iter()
        .map(|(n, v)| format!("<param name=\"{n}\" value=\"{v}\"/>"))
        .collect();
    format!("<designrules name=\"d\">{params}</designrules>")
}

const PART: &str = "<element name=\"U1\" library=\"lib\" package=\"P\" x=\"5\" y=\"5\"/>";

/// The names (`L<n>`) of the layers of the pad `number` of the footprint of `refdes`.
fn pad_on(read: &ReadBoard, refdes: &str, number: &str) -> Vec<String> {
    let board = &read.board;
    let component = board
        .components
        .values()
        .find(|c| c.refdes == refdes)
        .unwrap();
    let mut names: Vec<String> = board.footprints[&component.footprint]
        .pads
        .values()
        .find(|p| p.number == number)
        .unwrap()
        .layers
        .iter()
        .map(|l| board.layers[l].name.clone())
        .collect();
    names.sort();
    names
}

fn pad_of<'a>(read: &'a ReadBoard, number: &str) -> &'a Pad {
    read.board
        .footprints
        .values()
        .flat_map(|f| f.pads.values())
        .find(|p| p.number == number)
        .unwrap()
}

#[test]
fn pads_open_the_mask_and_the_paste_of_their_side_unless_the_file_closes_them() {
    let package = "<smd name=\"1\" x=\"0\" y=\"0\" dx=\"1\" dy=\"1\" layer=\"1\"/>\
        <smd name=\"2\" x=\"2\" y=\"0\" dx=\"1\" dy=\"1\" layer=\"1\" stop=\"no\"/>\
        <smd name=\"3\" x=\"4\" y=\"0\" dx=\"1\" dy=\"1\" layer=\"1\" cream=\"no\"/>\
        <pad name=\"4\" x=\"6\" y=\"0\" drill=\"0.8\" diameter=\"1.6\"/>\
        <pad name=\"5\" x=\"8\" y=\"0\" drill=\"0.8\" diameter=\"1.6\" stop=\"no\"/>";
    let elements = "<element name=\"U1\" library=\"lib\" package=\"P\" x=\"5\" y=\"5\"/>\
        <element name=\"U2\" library=\"lib\" package=\"P\" x=\"5\" y=\"9\" rot=\"MR0\"/>";
    let first = read(&file("", package, elements, "", ""));
    assert_eq!(pad_on(&first, "U1", "1"), ["L1", "L29", "L31"]);
    assert_eq!(pad_on(&first, "U1", "2"), ["L1", "L31"]);
    assert_eq!(pad_on(&first, "U1", "3"), ["L1", "L29"]);
    assert_eq!(pad_on(&first, "U1", "4"), ["L1", "L16", "L29", "L30"]);
    assert_eq!(pad_on(&first, "U1", "5"), ["L1", "L16"]);
    // the mirrored part lies on the other side
    assert_eq!(pad_on(&first, "U2", "1"), ["L16", "L30", "L32"]);
    assert_eq!(pad_on(&first, "U2", "2"), ["L16", "L32"]);
    assert_eq!(pad_on(&first, "U2", "4"), ["L1", "L16", "L29", "L30"]);
    // written and read back, every pad opens the same layers
    let written = write_board(&first.board).text;
    // the package of the file is written once, as its library holds it
    assert_eq!(written.matches("<package ").count(), 1, "{written}");
    let again = read(&written);
    for refdes in ["U1", "U2"] {
        for number in ["1", "2", "3", "4", "5"] {
            assert_eq!(
                pad_on(&again, refdes, number).len(),
                pad_on(&first, refdes, number).len(),
                "{refdes}.{number}"
            );
        }
    }
}

#[test]
fn the_shapes_of_the_design_rules_never_give_a_side_more_copper() {
    let package = "<pad name=\"1\" x=\"0\" y=\"0\" drill=\"0.8\" diameter=\"1.6\" first=\"yes\"/>\
        <pad name=\"2\" x=\"3\" y=\"0\" drill=\"0.8\" diameter=\"1.6\" shape=\"square\"/>";
    let shapes = |params: &[(&str, &str)]| {
        let read = read(&file(&rules_of(params), package, PART, "", ""));
        let one = matches!(pad_of(&read, "1").shape, PadShape::Rect { .. });
        let two = matches!(pad_of(&read, "2").shape, PadShape::Rect { .. });
        (
            one,
            two,
            said(&read, "differs between the top and the bottom"),
        )
    };
    assert_eq!(shapes(&[]), (false, true, false));
    assert_eq!(
        shapes(&[("psTop", "0"), ("psBottom", "0")]),
        (true, true, false)
    );
    assert_eq!(
        shapes(&[("psTop", "1"), ("psBottom", "-1")]),
        (false, false, true)
    );
    // only the pad marked as the first one takes the shape of psFirst
    assert_eq!(shapes(&[("psFirst", "0")]), (true, true, false));
}

#[test]
fn the_frames_of_the_rules_make_the_openings_smaller_and_not_larger() {
    let package = "<smd name=\"1\" x=\"0\" y=\"0\" dx=\"1\" dy=\"2\" layer=\"1\"/>";
    let rules = rules_of(&[
        ("mlMinCreamFrame", "0.05mm"),
        ("mlMaxCreamFrame", "0.05mm"),
        ("mlMinStopFrame", "0mil"),
        ("mlMaxStopFrame", "0mil"),
    ]);
    let tight = read(&file(&rules, package, PART, "", ""));
    let margins = pad_of(&tight, "1").margins;
    assert_eq!(margins.paste.map(|m| m.get()), Some(-50_000));
    assert_eq!(margins.mask.map(|m| m.get()), Some(0));
    // the usual frames are wider than the expansion of the profile: left to it
    let usual = rules_of(&[("mlMinStopFrame", "4mil"), ("mlMaxStopFrame", "4mil")]);
    let usual = read(&file(&usual, package, PART, "", ""));
    assert!(pad_of(&usual, "1").margins.is_empty());
}

const SQUARE: &str = "<vertex x=\"1\" y=\"1\"/><vertex x=\"19\" y=\"1\"/>\
    <vertex x=\"19\" y=\"19\"/><vertex x=\"1\" y=\"19\"/>";

#[test]
fn a_cutout_pour_is_no_copper_and_a_hatched_one_is_not_filled() {
    let signals = format!(
        "<signal name=\"GND\"><polygon width=\"0\" layer=\"1\">{SQUARE}</polygon>\
         <polygon width=\"0\" layer=\"1\" pour=\"cutout\"><vertex x=\"3\" y=\"3\"/>\
         <vertex x=\"5\" y=\"3\"/><vertex x=\"5\" y=\"5\"/></polygon>\
         <polygon width=\"0\" layer=\"16\" pour=\"hatch\">{SQUARE}</polygon></signal>"
    );
    let plain = "<polygon width=\"0\" layer=\"1\" pour=\"cutout\"><vertex x=\"8\" y=\"8\"/>\
        <vertex x=\"9\" y=\"8\"/><vertex x=\"9\" y=\"9\"/></polygon>";
    let text = file("", "", "", &signals, plain);
    let by_default = read(&text);
    assert_eq!(by_default.board.zones.len(), 1);
    let zone = by_default.board.zones.values().next().unwrap();
    assert_eq!(zone.cutouts.len(), 2);
    assert!(said(&by_default, "1 hatched pour(s) left out"));
    let solid = EagleLimits {
        hatched_pours_solid: true,
        ..EagleLimits::default()
    };
    let solid = read_board_with_limits(&text, &mut ids(), &solid).unwrap();
    assert_eq!(solid.board.zones.len(), 2);
    assert!(said(&solid, "read as solid copper"));
}

#[test]
fn a_pour_keeps_the_distance_of_the_rules_and_follows_its_curves() {
    let signals = format!(
        "<signal name=\"A\" class=\"1\"><polygon width=\"0\" layer=\"1\" isolate=\"0.1\">\
         <vertex x=\"1\" y=\"1\" curve=\"90\"/><vertex x=\"19\" y=\"1\"/>\
         <vertex x=\"19\" y=\"19\"/></polygon></signal>\
         <signal name=\"B\"><polygon width=\"0\" layer=\"1\">{SQUARE}</polygon></signal>"
    );
    let outline: String = [
        (0, 0, 20, 0),
        (20, 0, 20, 20),
        (20, 20, 0, 20),
        (0, 20, 0, 0),
    ]
    .iter()
    .map(|(a, b, c, d)| {
        format!("<wire x1=\"{a}\" y1=\"{b}\" x2=\"{c}\" y2=\"{d}\" width=\"0\" layer=\"20\"/>")
    })
    .collect();
    let rules = format!(
        "<classes><class number=\"1\" name=\"hv\"><clearance class=\"0\" value=\"0.5\"/></class>\
         </classes>{}",
        rules_of(&[("mdWireWire", "8mil"), ("mdCopperDimension", "2mm")])
    );
    let read = read(&file(&rules, "", "", &signals, &outline));
    assert!(read
        .board
        .zones
        .values()
        .all(|z| z.clearance.get() == mm(0.5)));
    assert!(read.board.zones.values().any(|z| z.outline.len() > 4));
    assert!(said(&read, "lie over each other"));
    assert!(said(&read, "2 pour(s) reach nearer the board edge"));
}

#[test]
fn what_changes_the_files_and_is_not_applied_is_said() {
    let element = "<element name=\"U1\" library=\"lib\" package=\"P\" x=\"5\" y=\"5\" \
        populate=\"no\"/>";
    let signals = "<signal name=\"A\"><via x=\"1\" y=\"1\" extent=\"1-16\" drill=\"1\" \
        diameter=\"1.6\" shape=\"square\" alwaysstop=\"yes\"/></signal>";
    let plain = "<rectangle x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\" layer=\"1\"/>\
        <circle x=\"3\" y=\"3\" radius=\"1\" width=\"0\" layer=\"41\"/>";
    let package = "<smd name=\"1\" x=\"0\" y=\"0\" dx=\"1\" dy=\"1\" layer=\"1\" \
        thermals=\"no\"/>";
    let rules = rules_of(&[("srRoundness", "0.5")]);
    let read = read(&file(&rules, package, element, signals, plain));
    for what in [
        "not to be fitted",
        "square or octagon via(s)",
        "opens in the solder mask",
        "drawing(s) on copper",
        "cutout(s) not applied",
        "without a thermal relief",
        "rounding of the design rules",
    ] {
        assert!(said(&read, what), "{what}: {:?}", messages(&read));
    }
}
