// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/tests/outline_holes.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader on outlines drawn in any order and with curves, on the holes of the board and on two
//! libraries of one name, with small files written by the test.

use eh3d_phoenix_board::Id;
use eh3d_phoenix_eagle_board::{read_board, write_board, ReadBoard};
use eh3d_phoenix_model::ObjectId;

fn read(plain: &str, libraries: &str, elements: &str) -> ReadBoard {
    let text = format!(
        "<eagle version=\"9.6.2\"><drawing><layers>\
         <layer number=\"1\" name=\"Top\"/><layer number=\"16\" name=\"Bottom\"/>\
         <layer number=\"20\" name=\"Dimension\"/></layers><board><plain>{plain}</plain>\
         <libraries>{libraries}</libraries><elements>{elements}</elements><signals/>\
         </board></drawing></eagle>"
    );
    let mut n = 3000u16;
    let mut ids = move || -> Id {
        n += 1;
        ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
    };
    read_board(&text, &mut ids).unwrap()
}

fn wire(x1: i32, y1: i32, x2: i32, y2: i32, extra: &str) -> String {
    format!(
        "<wire x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\" width=\"0\" layer=\"20\"{extra}/>"
    )
}

#[test]
fn a_curved_outline_drawn_out_of_order_keeps_its_arc_and_its_round_opening() {
    // the right side is a bulge, drawn from its upper end down: the other way round
    let plain = [
        wire(0, 0, 20, 0, ""),
        wire(0, 10, 0, 0, ""),
        wire(20, 10, 20, 0, " curve=\"-90\""),
        wire(0, 10, 20, 10, ""),
        "<circle x=\"5\" y=\"5\" radius=\"2\" width=\"0\" layer=\"20\"/>".to_owned(),
    ]
    .concat();
    let board = read(&plain, "", "").board;
    assert_eq!(board.outline.len(), 4);
    assert_eq!(board.outline_arcs.len(), 1);
    // walked from the lower end up, the arc turns the other way than it is written
    assert_eq!(board.outline_arcs[0].sweep.get(), 90_000_000);
    assert_eq!(board.outline_arcs[0].edge, 1);
    assert_eq!(board.outline_cutouts.len(), 1);
    // the round opening keeps its arcs: four quarter turns
    assert_eq!(board.outline_cutouts[0].len(), 4);
    assert_eq!(board.cutout_arcs.len(), 4);
}

#[test]
fn keep_out_areas_are_said_not_to_be_written_to_an_eagle_board() {
    use eh3d_phoenix_board::{Keepout, KeepoutKind, KeepoutSide};
    use eh3d_phoenix_model::Point;
    let plain = [
        wire(0, 0, 20, 0, ""),
        wire(20, 0, 20, 10, ""),
        wire(20, 10, 0, 10, ""),
        wire(0, 10, 0, 0, ""),
    ]
    .concat();
    let mut board = read(&plain, "", "").board;
    let said = |board: &eh3d_phoenix_board::Board| {
        write_board(board)
            .diagnostics
            .iter()
            .any(|d| d.message.contains("keep-out area"))
    };
    assert!(!said(&board));
    let at = |x, y| Point::from_nm(x, y).unwrap();
    for kind in [KeepoutKind::Route, KeepoutKind::Via] {
        board.keepouts.push(Keepout {
            kind,
            side: KeepoutSide::All,
            height: None,
            outline: vec![at(0, 0), at(1_000_000, 0), at(1_000_000, 1_000_000)],
        });
    }
    let written = write_board(&board);
    assert!(written
        .diagnostics
        .iter()
        .any(|d| d.message.contains("2 keep-out area(s) are not written")));
}

#[test]
fn a_hole_of_the_board_is_a_part_with_one_hole_that_is_not_plated() {
    let plain = "<hole x=\"3\" y=\"3\" drill=\"3.2\"/><hole x=\"7\" y=\"3\" drill=\"3.2\"/>";
    let made = read(plain, "", "");
    let board = made.board;
    assert_eq!(board.components.len(), 2);
    assert_eq!(board.footprints.len(), 1);
    let pad = board
        .footprints
        .values()
        .flat_map(|f| f.pads.values())
        .next()
        .unwrap();
    assert!(!pad.plated);
    assert_eq!(pad.drill.unwrap().get(), 3_200_000);
    let mut names: Vec<&str> = board
        .components
        .values()
        .map(|c| c.refdes.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["EAGLEH1", "EAGLEH2"]);
    assert!(made
        .diagnostics
        .iter()
        .any(|d| d.message.contains("EAGLEH")));
}

#[test]
fn a_text_of_a_names_layer_goes_to_the_silkscreen_of_its_side() {
    let text = "<eagle version=\"9.6.2\"><drawing><layers>\
        <layer number=\"21\" name=\"tPlace\"/><layer number=\"22\" name=\"bPlace\"/>\
        <layer number=\"25\" name=\"tNames\"/><layer number=\"26\" name=\"bNames\"/></layers>\
        <board><plain>\
        <text x=\"1\" y=\"1\" size=\"1\" layer=\"25\">TOP</text>\
        <text x=\"1\" y=\"3\" size=\"1\" layer=\"26\" rot=\"MR0\">BOTTOM</text>\
        </plain><libraries/><elements/><signals/></board></drawing></eagle>";
    let mut n = 4000u16;
    let mut ids = move || -> Id {
        n += 1;
        ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
    };
    let board = read_board(text, &mut ids).unwrap().board;
    assert_eq!(board.silkscreen.len(), 2);
}

#[test]
fn two_libraries_of_one_name_are_told_apart_by_their_urn() {
    let library = |urn: &str, dx: &str| {
        format!(
            "<library name=\"r\" urn=\"{urn}\"><packages><package name=\"P\">\
             <smd name=\"1\" x=\"0\" y=\"0\" dx=\"{dx}\" dy=\"1\" layer=\"1\"/>\
             </package></packages></library>"
        )
    };
    let element = |name: &str, urn: &str| {
        format!("<element name=\"{name}\" library=\"r\" library_urn=\"{urn}\" package=\"P\" x=\"1\" y=\"1\"/>")
    };
    let board = read(
        "",
        &format!("{}{}", library("u:1", "1"), library("u:2", "2")),
        &format!("{}{}", element("A", "u:1"), element("B", "u:2")),
    )
    .board;
    assert_eq!(board.footprints.len(), 2);
    let of = |refdes: &str| {
        let part = board
            .components
            .values()
            .find(|c| c.refdes == refdes)
            .unwrap();
        part.footprint
    };
    assert_ne!(of("A"), of("B"));
}
