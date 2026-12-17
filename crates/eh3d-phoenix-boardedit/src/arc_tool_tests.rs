// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-boardedit/src/arc_tool_tests.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the arc tool: taking an edge, the sweep that follows from the pointer, the arc made
//! by the second click as one step of the history, the straight edge again with shift, and what
//! the tool refuses. The board is the fixture: an outline of 60 by 40 millimetres, corners
//! (0, 0), (60, 0), (60, 40) and (0, 40).

use eh3d_phoenix_model::Point;

use crate::arc_tool::{edge_at, sweep_through, ArcEdge};
use crate::edit::BoardEdit;
use crate::settings::BoardEditSettings;
use crate::testutil::{fixture, strict_rules, Fixture};
use crate::tool::{EditState, Tool};

const MM: i64 = 1_000_000;

fn state() -> (Fixture, EditState) {
    let f = fixture();
    let mut s = EditState::new(
        BoardEdit::new(
            f.board.clone(),
            strict_rules(),
            BoardEditSettings::default(),
        )
        .unwrap(),
    );
    s.set_tool(Tool::Arc);
    (f, s)
}

fn pt(x: i64, y: i64) -> Point {
    Point::from_nm(x, y).unwrap()
}

#[test]
fn the_sweep_follows_the_point_the_arc_goes_through() {
    // from (0, 0) to (60, 0): a point 30 mm to the right of the chord (below it, with y up)
    // is a half circle, and one 30 mm to the left is the same half circle the other way
    let (a, b) = (pt(0, 0), pt(60 * MM, 0));
    let half = sweep_through(a, b, pt(30 * MM, -30 * MM)).unwrap();
    assert!((half - 180_000_000).abs() <= 2, "{half}");
    let other = sweep_through(a, b, pt(30 * MM, 30 * MM)).unwrap();
    assert_eq!(other, -half);
    // a quarter circle: the sagitta is r (1 - cos 45 degrees) with r = 30 / sin 45 degrees
    let r = 30.0 / std::f64::consts::FRAC_1_SQRT_2;
    let sagitta = r * (1.0 - std::f64::consts::FRAC_1_SQRT_2);
    let quarter = sweep_through(a, b, pt(30 * MM, -(sagitta * MM as f64).round() as i64)).unwrap();
    assert!((quarter - 90_000_000).abs() <= 1_000, "{quarter}");
}

#[test]
fn no_bend_a_line_and_a_chord_of_no_length_make_no_arc() {
    let (a, b) = (pt(0, 0), pt(60 * MM, 0));
    assert!(sweep_through(a, b, pt(30 * MM, 0)).is_none());
    // under one degree
    assert!(sweep_through(a, b, pt(30 * MM, -2_000)).is_none());
    assert!(sweep_through(a, a, pt(30 * MM, 5 * MM)).is_none());
    // a point far away stays below a full turn
    let far = sweep_through(a, b, pt(30 * MM, -1_000 * MM)).unwrap();
    assert!(far > 0 && far < 360_000_000);
}

#[test]
fn an_edge_is_taken_within_the_tolerance_and_the_nearest_wins() {
    let (f, s) = state();
    let tol = 300_000;
    assert_eq!(
        edge_at(s.board(), f.pt(30, 0), tol),
        Some(ArcEdge {
            cutout: None,
            edge: 0
        })
    );
    assert_eq!(
        edge_at(s.board(), pt(60 * MM + 100_000, 20 * MM), tol),
        Some(ArcEdge {
            cutout: None,
            edge: 1
        })
    );
    assert!(edge_at(s.board(), f.pt(30, 20), tol).is_none());
    assert!(edge_at(s.board(), pt(30 * MM, 2 * tol), tol).is_none());
}

#[test]
fn the_first_click_takes_the_edge_and_the_second_makes_the_arc_in_one_step() {
    let (f, mut s) = state();
    let before = s.board().to_bytes().unwrap();
    s.pointer_pressed(f.pt(30, 0), false);
    assert!(s.error.is_none());
    assert_eq!(
        s.arc_edge,
        Some(ArcEdge {
            cutout: None,
            edge: 0
        })
    );
    // the preview is the arc through the pointer: the pointer below the bottom edge bulges outwards
    let (edge, sweep) = s.arc_preview(f.pt(30, -5)).unwrap();
    assert_eq!(edge.edge, 0);
    assert!(sweep > 0);
    assert!(s.arc_preview(f.pt(30, 0)).is_none());
    s.pointer_pressed(f.pt(30, -5), false);
    assert!(s.error.is_none(), "{:?}", s.error);
    assert!(s.arc_edge.is_none());
    assert_eq!(s.board().outline_arcs.len(), 1);
    assert_eq!(s.board().outline_arcs[0].edge, 0);
    assert_eq!(s.board().outline_arcs[0].sweep.get(), sweep);
    assert!(s.board().outline_arc_problems().is_empty());
    // the corners did not move, and one undo gives the straight edge back
    assert_eq!(s.board().outline.len(), 4);
    assert!(s.undo());
    assert_eq!(s.board().to_bytes().unwrap(), before);
}

#[test]
fn a_second_click_on_the_edge_asks_for_a_bend_and_the_tool_waits() {
    let (f, mut s) = state();
    s.pointer_pressed(f.pt(30, 0), false);
    s.pointer_pressed(f.pt(31, 0), false);
    assert!(s.error.is_some());
    assert!(s.arc_edge.is_some());
    assert!(s.board().outline_arcs.is_empty());
    // a click away from every edge does not take one
    let (f, mut s) = state();
    s.pointer_pressed(f.pt(30, 20), false);
    assert!(s.error.is_some());
    assert!(s.arc_edge.is_none());
}

#[test]
fn shift_makes_an_arc_straight_again_and_refuses_a_straight_edge() {
    let (f, mut s) = state();
    s.pointer_pressed(f.pt(0, 20), true);
    assert!(s.error.is_some(), "a straight edge");
    s.pointer_pressed(f.pt(30, 0), false);
    s.pointer_pressed(f.pt(30, -5), false);
    assert_eq!(s.board().outline_arcs.len(), 1);
    // the arc is taken by its chord, and by the highest point of its curve
    s.pointer_pressed(f.pt(30, 0), true);
    assert!(s.error.is_none(), "{:?}", s.error);
    assert!(s.board().outline_arcs.is_empty());
    s.pointer_pressed(f.pt(30, 0), false);
    s.pointer_pressed(f.pt(30, -20), false);
    assert_eq!(s.board().outline_arcs.len(), 1);
    s.pointer_pressed(f.pt(30, -20), true);
    assert!(s.board().outline_arcs.is_empty());
}

#[test]
fn an_arc_of_an_opening_is_made_the_same_way_and_cancel_drops_the_edge() {
    let f = fixture();
    let mut board = f.board.clone();
    board.outline_cutouts = vec![vec![
        pt(40 * MM, 5 * MM),
        pt(45 * MM, 5 * MM),
        pt(45 * MM, 10 * MM),
        pt(40 * MM, 10 * MM),
    ]];
    let mut s = EditState::new(
        BoardEdit::new(board, strict_rules(), BoardEditSettings::default()).unwrap(),
    );
    s.set_tool(Tool::Arc);
    s.pointer_pressed(f.pt(42, 5), false);
    assert_eq!(
        s.arc_edge,
        Some(ArcEdge {
            cutout: Some(0),
            edge: 0
        })
    );
    s.cancel();
    assert!(s.arc_edge.is_none());
    s.pointer_pressed(pt(42 * MM + 500_000, 5 * MM), false);
    s.pointer_pressed(f.pt(42, 3), false);
    assert!(s.error.is_none(), "{:?}", s.error);
    assert_eq!(s.board().cutout_arcs.len(), 1);
    assert!(s.board().outline_arcs.is_empty());
}

#[test]
fn the_points_of_the_arc_lie_on_its_circle_and_pass_through_the_highest_point() {
    use crate::arc_tool::arc_points;
    let (a, b) = (pt(0, 0), pt(60 * MM, 0));
    // a half circle below the chord: centre (30, 0), radius 30
    let points = arc_points(a, b, 180_000_000, 8).unwrap();
    assert_eq!(points.len(), 9);
    assert_eq!((points[0], points[8]), (a, b));
    for p in &points {
        let d = ((p.x_nm.get() - 30 * MM) as f64).hypot(p.y_nm.get() as f64);
        assert!((d - 30.0 * MM as f64).abs() < 10.0, "{d}");
    }
    assert!(
        points[4].y_nm.get() < -29 * MM,
        "bulges to the right of the chord"
    );
    // the other sign bulges the other way, and a quarter has the sagitta of its sweep
    let up = arc_points(a, b, -90_000_000, 4).unwrap();
    assert!(up[2].y_nm.get() > 0);
    let r = 30.0 / std::f64::consts::FRAC_1_SQRT_2;
    let sagitta = r * (1.0 - std::f64::consts::FRAC_1_SQRT_2);
    assert!((up[2].y_nm.get() as f64 - sagitta * MM as f64).abs() < 10.0);
    assert!(arc_points(a, a, 10_000_000, 4).is_none());
    assert!(arc_points(a, b, 0, 4).is_none());
    assert!(arc_points(a, b, 10_000_000, 0).is_none());
}
