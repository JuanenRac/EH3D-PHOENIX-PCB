// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-boardedit/src/outline_arc_edit_tests.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the operation `outline_arc`: an edge of the outline or of an opening becomes an arc
//! and a straight edge again, what is refused, undo and redo, and the file of operations.

use eh3d_phoenix_model::Point;

use crate::edit::BoardEdit;
use crate::ops::EditOp;
use crate::settings::BoardEditSettings;
use crate::testutil::{fixture, strict_rules};

const MM: i64 = 1_000_000;

fn editor() -> BoardEdit {
    BoardEdit::new(
        fixture().board,
        strict_rules(),
        BoardEditSettings::default(),
    )
    .unwrap()
}

fn arc(cutout: Option<u32>, edge: u32, sweep: Option<i64>) -> EditOp {
    EditOp::OutlineArc {
        cutout,
        edge,
        sweep_udeg: sweep,
    }
}

#[test]
fn an_edge_of_the_outline_becomes_an_arc_and_one_undo_gives_the_straight_edge_back() {
    let mut e = editor();
    let before = e.board().to_bytes().unwrap();
    e.apply(&arc(None, 1, Some(20_000_000))).unwrap();
    assert_eq!(e.board().outline_arcs.len(), 1);
    assert_eq!(e.board().outline_arcs[0].edge, 1);
    assert!(e.board().outline_arc_problems().is_empty());
    assert!(e.undo());
    assert_eq!(e.board().to_bytes().unwrap(), before);
    assert!(e.redo());
    assert_eq!(e.board().outline_arcs.len(), 1);
}

#[test]
fn a_second_arc_on_the_same_edge_replaces_the_first_and_no_sweep_makes_it_straight() {
    let mut e = editor();
    e.apply(&arc(None, 1, Some(20_000_000))).unwrap();
    e.apply(&arc(None, 1, Some(-20_000_000))).unwrap();
    assert_eq!(e.board().outline_arcs.len(), 1);
    assert_eq!(e.board().outline_arcs[0].sweep.get(), -20_000_000);
    e.apply(&arc(None, 1, None)).unwrap();
    assert!(e.board().outline_arcs.is_empty());
}

#[test]
fn an_edge_that_is_not_there_a_zero_sweep_a_full_turn_and_no_change_are_refused() {
    let mut e = editor();
    assert!(e.apply(&arc(None, 9, Some(10_000_000))).is_err());
    assert!(e.apply(&arc(None, 0, Some(0))).is_err());
    assert!(e.apply(&arc(None, 0, Some(360_000_000))).is_err());
    assert!(e.apply(&arc(None, 0, None)).is_err());
    assert!(e.apply(&arc(Some(0), 0, Some(10_000_000))).is_err());
    assert!(e.board().outline_arcs.is_empty());
}

#[test]
fn an_edge_of_an_opening_becomes_an_arc_without_moving_its_corners() {
    let e = editor();
    let hole = vec![
        Point::from_nm(40 * MM, 5 * MM).unwrap(),
        Point::from_nm(45 * MM, 5 * MM).unwrap(),
        Point::from_nm(45 * MM, 10 * MM).unwrap(),
        Point::from_nm(40 * MM, 10 * MM).unwrap(),
    ];
    let mut board = e.board().clone();
    board.outline_cutouts = vec![hole.clone()];
    let mut e = BoardEdit::new(board, strict_rules(), BoardEditSettings::default()).unwrap();
    e.apply(&arc(Some(0), 2, Some(90_000_000))).unwrap();
    assert_eq!(e.board().cutout_arcs.len(), 1);
    assert_eq!(e.board().cutout_arcs[0].edge, 2);
    assert_eq!(e.board().outline_cutouts, vec![hole]);
    assert!(e.board().outline_arc_problems().is_empty());
    e.apply(&arc(Some(0), 2, None)).unwrap();
    assert!(e.board().cutout_arcs.is_empty());
}

#[test]
fn the_operation_is_read_from_the_file_of_operations() {
    let op: EditOp =
        serde_json::from_str(r#"{"op":"outline_arc","edge":2,"sweep_udeg":45000000}"#).unwrap();
    assert_eq!(op, arc(None, 2, Some(45_000_000)));
    let straight: EditOp = serde_json::from_str(r#"{"op":"outline_arc","edge":2}"#).unwrap();
    assert_eq!(straight, arc(None, 2, None));
}
