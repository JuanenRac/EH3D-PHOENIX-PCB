// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/tests/mirrored_layers_gates.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The angle of mirrored parts, the copper layers in use, and the libraries and gates of a
//! schematic. The files are written by hand for these tests.

use std::collections::BTreeMap;

use eh3d_phoenix_board::{placed_point, Id};
use eh3d_phoenix_eagle_board::{read_board, read_schematic, write_board};
use eh3d_phoenix_model::ObjectId;

fn ids() -> impl FnMut() -> Id {
    let mut n = 5000u16;
    move || {
        n += 1;
        ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
    }
}

fn board(layers: &str, rules: &str, rot: &str, signals: &str) -> String {
    format!(
        "<eagle version=\"9.6.2\"><drawing><layers>{layers}</layers><board>\
         <libraries><library name=\"l\"><packages><package name=\"P\">\
         <smd name=\"1\" x=\"-1\" y=\"0\" dx=\"1\" dy=\"1\" layer=\"1\"/>\
         <smd name=\"2\" x=\"1\" y=\"0\" dx=\"1\" dy=\"1\" layer=\"1\"/>\
         </package></packages></library></libraries>{rules}\
         <elements><element name=\"R1\" library=\"l\" package=\"P\" x=\"5\" y=\"5\" rot=\"{rot}\"/></elements>\
         <signals>{signals}</signals></board></drawing></eagle>"
    )
}

fn layer(number: u32, active: &str) -> String {
    format!("<layer number=\"{number}\" name=\"L{number}\" color=\"1\" fill=\"1\" active=\"{active}\"/>")
}

/// Where pad 1 of the only part lies, in millimetres.
fn pad_one(text: &str) -> (i64, i64) {
    let read = read_board(text, &mut ids()).unwrap();
    let part = read.board.components.values().next().unwrap();
    let pad = read.board.footprints[&part.footprint]
        .pads
        .values()
        .find(|p| p.number == "1")
        .unwrap();
    let at = placed_point(part.at, pad.at, part.rotation, true).unwrap();
    (at.x_nm.get() / 1_000_000, at.y_nm.get() / 1_000_000)
}

#[test]
fn a_mirrored_part_is_turned_and_then_mirrored() {
    let layers = layer(1, "yes") + &layer(16, "yes");
    // pad 1 at (-1, 0): turned 90 it is at (0, -1), and the mirror leaves it there
    assert_eq!(pad_one(&board(&layers, "", "MR90", "")), (5, 4));
    assert_eq!(pad_one(&board(&layers, "", "MR270", "")), (5, 6));
    let read = read_board(&board(&layers, "", "MR90", ""), &mut ids()).unwrap();
    let written = write_board(&read.board).text;
    assert!(written.contains("rot=\"MR90\""), "{written}");
}

#[test]
fn only_the_copper_layers_in_use_are_read() {
    let all: String = [1, 2, 15, 16].iter().map(|n| layer(*n, "yes")).collect();
    let setup =
        "<designrules name=\"d\"><param name=\"layerSetup\" value=\"(1*16)\"/></designrules>";
    let count = |text: &str| {
        read_board(text, &mut ids())
            .unwrap()
            .board
            .copper_stack
            .len()
    };
    assert_eq!(count(&board(&all, setup, "R0", "")), 2);
    let off = layer(1, "yes") + &layer(2, "no") + &layer(15, "no") + &layer(16, "yes");
    assert_eq!(count(&board(&off, "", "R0", "")), 2);
    // copper on a layer that the setup leaves out is kept and told
    let signal = "<signal name=\"N\"><wire x1=\"0\" y1=\"0\" x2=\"1\" y2=\"0\" width=\"0.2\" layer=\"2\"/></signal>";
    let read = read_board(&board(&all, setup, "R0", signal), &mut ids()).unwrap();
    assert_eq!(read.board.copper_stack.len(), 3);
    assert!(read
        .diagnostics
        .iter()
        .any(|d| d.message.contains("layer setup")));
}

#[test]
fn parts_of_every_library_and_every_gate_are_read() {
    let text = "<eagle version=\"9.6.2\"><drawing><schematic><libraries>\
        <library name=\"a\"><symbols><symbol name=\"R\"><pin name=\"1\" x=\"0\" y=\"0\"/></symbol></symbols>\
        <devicesets><deviceset name=\"R\"><gates><gate name=\"G$1\" symbol=\"R\" x=\"0\" y=\"0\"/></gates>\
        <devices><device name=\"\"/></devices></deviceset></devicesets></library>\
        <library name=\"b\"><symbols><symbol name=\"NAND\"><pin name=\"A\" x=\"0\" y=\"0\"/><pin name=\"O\" x=\"5\" y=\"0\"/></symbol></symbols>\
        <devicesets><deviceset name=\"7400\"><gates><gate name=\"A\" symbol=\"NAND\" x=\"0\" y=\"0\"/>\
        <gate name=\"B\" symbol=\"NAND\" x=\"0\" y=\"9\"/></gates><devices><device name=\"\" package=\"DIL\"><connects>\
        <connect gate=\"A\" pin=\"A\" pad=\"1\"/><connect gate=\"A\" pin=\"O\" pad=\"3\"/>\
        <connect gate=\"B\" pin=\"A\" pad=\"4\"/><connect gate=\"B\" pin=\"O\" pad=\"6\"/>\
        </connects></device></devices></deviceset><deviceset name=\"HOLE\"><gates/>\
        <devices><device name=\"\"/></devices></deviceset></devicesets></library></libraries>\
        <parts><part name=\"R1\" library=\"a\" deviceset=\"R\" device=\"\"/>\
        <part name=\"IC1\" library=\"b\" deviceset=\"7400\" device=\"\"/>\
        <part name=\"X1\" library=\"c\" deviceset=\"NONE\" device=\"\"/>\
        <part name=\"H1\" library=\"b\" deviceset=\"HOLE\" device=\"\"/></parts>\
        <sheets><sheet><nets><net name=\"N1\"><segment><pinref part=\"IC1\" gate=\"A\" pin=\"O\"/></segment></net>\
        <net name=\"N2\"><segment><pinref part=\"IC1\" gate=\"B\" pin=\"O\"/></segment></net></nets></sheet></sheets>\
        </schematic></drawing></eagle>";
    let read = read_schematic(text, &BTreeMap::new(), &mut ids()).unwrap();
    let s = read.schematic;
    assert_eq!(s.parts.len(), 2);
    let pins_of = |name: &str| -> Vec<String> {
        let net = s.nets.values().find(|n| n.name == name).unwrap();
        net.pins
            .iter()
            .map(|p| s.pin_number(*p).unwrap().to_owned())
            .collect()
    };
    assert_eq!(pins_of("N1"), ["3"]);
    assert_eq!(pins_of("N2"), ["6"]);
    assert!(read
        .diagnostics
        .iter()
        .any(|d| d.message.contains("part X1")));
    // a part with nothing to draw is told, and is not a part that was lost
    assert!(!read
        .diagnostics
        .iter()
        .any(|d| d.message.contains("part H1")));
}

#[test]
fn a_turn_that_cannot_be_read_is_refused_and_a_curve_or_a_pad_layer_is_warned() {
    let layers = layer(1, "yes") + &layer(16, "yes");
    let refused = read_board(&board(&layers, "", "R9x", ""), &mut ids()).unwrap_err();
    assert!(refused.message.contains("R9x"), "{}", refused.message);
    let warned = |text: &str, part: &str| {
        read_board(text, &mut ids())
            .unwrap()
            .diagnostics
            .iter()
            .any(|d| d.message.contains(part))
    };
    let wire = "<signal name=\"A\"><wire x1=\"0\" y1=\"0\" x2=\"1\" y2=\"0\" width=\"0.2\" \
                layer=\"1\" curve=\"ten\"/></signal>";
    assert!(warned(
        &board(&layers, "", "R90", wire),
        "curve(s) that cannot be read"
    ));
    let other =
        board(&layers, "", "R90", "").replace("dy=\"1\" layer=\"1\"", "dy=\"1\" layer=\"7\"");
    assert!(warned(&other, "not one of the layers read"));
}
