// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/tests/zone_rank.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The rank of the pours of an EAGLE board: it is read as the priority of the zone (rank 1 wins),
//! two pours of different signals with one rank are warned about, and the priority is written back
//! as a rank. The files are written by hand for these tests.

use eh3d_phoenix_board::{Board, Id};
use eh3d_phoenix_eagle_board::{read_board, write_board, ReadBoard};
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

fn said(read: &ReadBoard, what: &str) -> bool {
    read.diagnostics.iter().any(|d| d.message.contains(what))
}

/// A board with two copper layers and the given signals.
fn file(signals: &str) -> String {
    format!(
        "<eagle version=\"9.6.2\"><drawing><layers><layer number=\"1\" name=\"Top\"/>\
         <layer number=\"16\" name=\"Bottom\"/><layer number=\"20\" name=\"Dimension\"/></layers>\
         <board><plain/><libraries/><elements/><signals>{signals}</signals></board></drawing></eagle>"
    )
}

/// A square pour from `x0` to `x1` on the top layer with the given extra attributes.
fn pour(name: &str, x0: u32, x1: u32, rank: &str) -> String {
    format!(
        "<signal name=\"{name}\"><polygon width=\"0\" layer=\"1\" isolate=\"0.2\"{rank}>\
         <vertex x=\"{x0}\" y=\"1\"/><vertex x=\"{x1}\" y=\"1\"/><vertex x=\"{x1}\" y=\"9\"/>\
         <vertex x=\"{x0}\" y=\"9\"/></polygon></signal>"
    )
}

fn priority_of(board: &Board, net_name: &str) -> i32 {
    let net = board
        .nets
        .iter()
        .find(|(_, n)| n.name == net_name)
        .map(|(id, _)| *id)
        .unwrap();
    let (zone, _) = board.zones.iter().find(|(_, z)| z.net == net).unwrap();
    board.zone_priority(*zone)
}

#[test]
fn the_rank_of_a_pour_is_its_priority_and_rank_one_wins() {
    let signals = format!(
        "{}{}{}",
        pour("A", 1, 12, ""),
        pour("B", 8, 19, " rank=\"2\""),
        pour("C", 30, 40, " rank=\"6\"")
    );
    let read = read(&file(&signals));
    // rank 1 is the default and the pour that keeps its copper
    assert_eq!(priority_of(&read.board, "A"), 0);
    assert_eq!(priority_of(&read.board, "B"), -1);
    assert_eq!(priority_of(&read.board, "C"), -5);
    // the pair lies over each other but one wins: nothing to warn of
    assert!(!said(&read, "lie over each other"));
}

#[test]
fn a_rank_outside_one_to_six_is_read_as_the_nearest() {
    let signals = format!(
        "{}{}",
        pour("A", 1, 12, " rank=\"0\""),
        pour("B", 20, 30, " rank=\"9\"")
    );
    let read = read(&file(&signals));
    assert_eq!(priority_of(&read.board, "A"), 0);
    assert_eq!(priority_of(&read.board, "B"), -5);
}

#[test]
fn two_pours_of_different_signals_with_one_rank_are_warned_about() {
    let signals = format!("{}{}", pour("A", 1, 12, ""), pour("B", 8, 19, ""));
    let read = read(&file(&signals));
    assert!(said(&read, "same rank lie over each other"));
    assert!(said(&read, "stops until the ranks differ") || said(&read, "ranks differ"));
    // the same rank given in the file is the same rank
    let signals = format!(
        "{}{}",
        pour("A", 1, 12, " rank=\"3\""),
        pour("B", 8, 19, " rank=\"3\"")
    );
    assert!(said(&read_of(&signals), "lie over each other"));
}

fn read_of(signals: &str) -> ReadBoard {
    read(&file(signals))
}

#[test]
fn pours_of_one_signal_or_apart_need_no_rank() {
    let same = "<signal name=\"A\"><polygon width=\"0\" layer=\"1\" isolate=\"0.2\">\
        <vertex x=\"1\" y=\"1\"/><vertex x=\"12\" y=\"1\"/><vertex x=\"12\" y=\"9\"/>\
        <vertex x=\"1\" y=\"9\"/></polygon><polygon width=\"0\" layer=\"1\" isolate=\"0.2\">\
        <vertex x=\"8\" y=\"1\"/><vertex x=\"19\" y=\"1\"/><vertex x=\"19\" y=\"9\"/>\
        <vertex x=\"8\" y=\"9\"/></polygon></signal>";
    assert!(!said(&read_of(same), "lie over each other"));
    let apart = format!("{}{}", pour("A", 1, 5, ""), pour("B", 8, 19, ""));
    assert!(!said(&read_of(&apart), "lie over each other"));
}

#[test]
fn the_priority_is_written_back_as_a_rank() {
    let signals = format!(
        "{}{}",
        pour("A", 1, 12, ""),
        pour("B", 8, 19, " rank=\"2\"")
    );
    let first = read(&file(&signals));
    let written = write_board(&first.board).text;
    assert_eq!(written.matches("rank=\"2\"").count(), 1, "{written}");
    assert_eq!(written.matches("rank=").count(), 1, "{written}");
    let again = read(&written);
    assert_eq!(priority_of(&again.board, "A"), 0);
    assert_eq!(priority_of(&again.board, "B"), -1);
}

#[test]
fn a_priority_that_has_no_rank_is_written_as_the_nearest_with_a_warning() {
    let signals = format!("{}{}", pour("A", 1, 12, ""), pour("B", 8, 19, ""));
    let mut board = read(&file(&signals)).board;
    let zone = *board
        .zones
        .iter()
        .find(|(_, z)| z.net != board.zones.values().next().unwrap().net)
        .map(|(id, _)| id)
        .unwrap();
    // a winner above rank 1 and a loser below rank 6
    board.set_zone_priority(zone, 4);
    let written = write_board(&board);
    assert!(!written.text.contains("rank="), "{}", written.text);
    assert!(written
        .diagnostics
        .iter()
        .any(|d| d.message.contains("outside the six ranks")));
    board.set_zone_priority(zone, -9);
    let written = write_board(&board);
    assert!(written.text.contains("rank=\"6\""), "{}", written.text);
}
