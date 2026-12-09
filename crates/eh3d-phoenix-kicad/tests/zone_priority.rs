// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/tests/zone_priority.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The priority of the zones of a KiCad board: it is read into the model (a higher number wins),
//! zones of different nets and the same priority over each other are warned about, and the
//! priority is written back. The boards are written by hand for these tests.

use eh3d_diagnostic::Severity;
use eh3d_phoenix_board::{Board, Id};
use eh3d_phoenix_kicad::{read_pcb, write_pcb, KicadSettings, ReadPcb, WriteSettings};
use eh3d_phoenix_model::ObjectId;

fn ids() -> impl FnMut() -> Id {
    let mut n = 5000u16;
    move || {
        n += 1;
        ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
    }
}

fn read_text(text: &str) -> ReadPcb {
    read_pcb(text.as_bytes(), &KicadSettings::default(), &mut ids()).unwrap()
}

fn read(body: &str) -> ReadPcb {
    read_text(&format!(
        "(kicad_pcb (version 20221018) (generator pcbnew)\
         (layers (0 \"F.Cu\" signal) (31 \"B.Cu\" signal) (44 \"Edge.Cuts\" user))\
         (net 1 \"A\") (net 2 \"B\") {body})"
    ))
}

fn warned(read: &ReadPcb, what: &str) -> bool {
    read.diagnostics
        .iter()
        .any(|d| d.severity == Severity::Warning && d.message.contains(what))
}

/// A square zone of `net` from `x0` to `x1` with a line for the priority (or nothing).
fn zone(net: u8, x0: u32, x1: u32, priority: &str) -> String {
    format!(
        "(zone (net {net}) (layer \"F.Cu\") {priority} (connect_pads (clearance 0.2))\
         (polygon (pts (xy {x0} 0) (xy {x1} 0) (xy {x1} 20) (xy {x0} 20))))"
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
fn the_priority_of_a_zone_is_read_and_a_higher_number_wins() {
    let read = read(&format!(
        "{}{}",
        zone(1, 0, 12, ""),
        zone(2, 8, 20, "(priority 3)")
    ));
    assert_eq!(priority_of(&read.board, "A"), 0);
    assert_eq!(priority_of(&read.board, "B"), 3);
    // they lie over each other but one wins: nothing to warn of
    assert!(!warned(&read, "lying over each other"));
}

#[test]
fn zones_of_different_nets_and_one_priority_are_warned_about() {
    let none = read(&format!("{}{}", zone(1, 0, 12, ""), zone(2, 8, 20, "")));
    assert!(warned(&none, "same priority lying over each other"));
    assert!(warned(&none, "priorities differ"));
    let same = read(&format!(
        "{}{}",
        zone(1, 0, 12, "(priority 2)"),
        zone(2, 8, 20, "(priority 2)")
    ));
    assert!(warned(&same, "lying over each other"));
}

#[test]
fn zones_of_one_net_or_apart_need_no_priority() {
    let one_net = read(&format!("{}{}", zone(1, 0, 12, ""), zone(1, 8, 20, "")));
    assert!(!warned(&one_net, "lying over each other"));
    let apart = read(&format!("{}{}", zone(1, 0, 5, ""), zone(2, 8, 20, "")));
    assert!(!warned(&apart, "lying over each other"));
}

#[test]
fn the_priority_is_written_back_and_never_negative() {
    let first = read(&format!(
        "{}{}",
        zone(1, 0, 12, "(priority 1)"),
        zone(2, 8, 20, "(priority 4)")
    ));
    let mut files = write_pcb(&first.board, &WriteSettings::default()).files;
    let text = files.remove(0).text;
    // the lowest of the board is 0 and is not written, the other is 3 above it
    assert_eq!(text.matches("(priority").count(), 1, "{text}");
    assert!(text.contains("(priority 3)"), "{text}");
    let again = read_text(&text);
    assert_eq!(priority_of(&again.board, "A"), 0);
    assert_eq!(priority_of(&again.board, "B"), 3);
    // a board with no priority writes none
    let plain = read(&format!("{}{}", zone(1, 0, 5, ""), zone(2, 8, 20, "")));
    let text = write_pcb(&plain.board, &WriteSettings::default())
        .files
        .remove(0)
        .text;
    assert!(!text.contains("(priority"), "{text}");
}

#[test]
fn a_negative_priority_of_the_model_is_written_from_zero() {
    // a rank of EAGLE is a priority below 0: KiCad has no negative priority
    let mut board = read(&format!("{}{}", zone(1, 0, 12, ""), zone(2, 8, 20, ""))).board;
    let ids: Vec<Id> = board.zones.keys().copied().collect();
    board.set_zone_priority(ids[0], -1);
    let text = write_pcb(&board, &WriteSettings::default())
        .files
        .remove(0)
        .text;
    assert_eq!(text.matches("(priority 1)").count(), 1, "{text}");
}
