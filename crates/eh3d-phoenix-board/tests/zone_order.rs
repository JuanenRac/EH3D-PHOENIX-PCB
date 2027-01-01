// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-board/tests/zone_order.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The order of the pours of a layer and which of them win, also over a pour that does not lie over
//! another but is closer than the larger of the two clearances.

use eh3d_phoenix_board::zone_order::{keep_away_reaches, pour_order, pours_too_close};
use eh3d_phoenix_board::{Board, Id, Zone};
use eh3d_phoenix_model::{Nm, ObjectId, Point};

fn id(n: u16) -> Id {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

/// A square of 4 mm with its left edge at `x` tenths of a millimetre.
fn zone(net: u16, x: i64, clearance_nm: i64) -> Zone {
    let at = |dx: i64, y: i64| Point::from_nm((x + dx) * 100_000, y * 1_000_000).unwrap();
    Zone {
        net: id(net),
        layer: id(1),
        outline: vec![at(0, 0), at(40, 0), at(40, 4), at(0, 4)],
        clearance: Nm::new(clearance_nm).unwrap(),
        cutouts: Vec::new(),
    }
}

fn pair(gap_tenths: i64, clearance_nm: i64) -> (Zone, Zone) {
    (
        zone(2, 0, clearance_nm),
        zone(3, 40 + gap_tenths, clearance_nm),
    )
}

#[test]
fn a_pour_within_the_clearance_of_another_net_is_cut_back_from_the_one_that_wins() {
    let (a, b) = pair(1, 200_000);
    let mut board = Board::default();
    board.set_zone_priority(id(11), 1);
    let placed = pour_order(&board, vec![(id(10), &a), (id(11), &b)]).unwrap();
    assert_eq!(placed.len(), 2);
    assert_eq!(placed[0].0, id(10));
    assert_eq!(placed[0].2.len(), 1);
    assert!(placed[1].2.is_empty());
    // the other way round: the pour with the smaller id wins
    board.set_zone_priority(id(11), -1);
    let placed = pour_order(&board, vec![(id(10), &a), (id(11), &b)]).unwrap();
    assert_eq!(placed[0].0, id(11));
    assert_eq!(placed[1].0, id(10));
}

#[test]
fn a_pour_at_the_clearance_or_beyond_is_not_cut_back() {
    let mut board = Board::default();
    board.set_zone_priority(id(11), 1);
    for gap in [2, 3, 50] {
        let (a, b) = pair(gap, 200_000);
        let placed = pour_order(&board, vec![(id(10), &a), (id(11), &b)]).unwrap();
        assert!(placed.iter().all(|p| p.2.is_empty()), "{gap}");
    }
    // a clearance of zero never makes two pours near
    let (a, b) = pair(1, 0);
    let placed = pour_order(&board, vec![(id(10), &a), (id(11), &b)]).unwrap();
    assert!(placed.iter().all(|p| p.2.is_empty()));
}

#[test]
fn pours_of_one_priority_that_are_near_are_listed_and_not_refused() {
    let board = Board::default();
    let (a, b) = pair(1, 200_000);
    let both = vec![(id(10), &a), (id(11), &b)];
    assert!(pour_order(&board, both.clone()).is_ok());
    assert_eq!(pours_too_close(&board, &both), vec![(id(10), id(11))]);
    // of one net, far apart, or of different priorities they are not listed
    let (c, d) = pair(5, 200_000);
    assert!(pours_too_close(&board, &[(id(10), &c), (id(11), &d)]).is_empty());
    let same_net = zone(2, 41, 200_000);
    assert!(pours_too_close(&board, &[(id(10), &a), (id(11), &same_net)]).is_empty());
    let mut ranked = Board::default();
    ranked.set_zone_priority(id(11), 1);
    assert!(pours_too_close(&ranked, &both).is_empty());
}

fn mm_point(x: i64, y: i64) -> Point {
    Point::from_nm(x * 100_000, y * 100_000).unwrap()
}

/// A square from (0, 0) to (40, 40) in tenths of a millimetre.
fn square_ring() -> Vec<Point> {
    vec![
        mm_point(0, 0),
        mm_point(40, 0),
        mm_point(40, 40),
        mm_point(0, 40),
    ]
}

#[test]
fn a_keep_away_reaches_a_pour_when_an_end_is_inside_or_the_piece_crosses_it() {
    let ring = square_ring();
    let inside = mm_point(20, 20);
    assert!(keep_away_reaches(&ring, inside, inside, 0));
    // one end inside, the other outside
    assert!(keep_away_reaches(&ring, inside, mm_point(80, 20), 0));
    // both ends outside, the piece across the pour
    assert!(keep_away_reaches(
        &ring,
        mm_point(-10, 20),
        mm_point(50, 20),
        0
    ));
}

#[test]
fn a_keep_away_reaches_a_pour_only_within_its_radius_of_the_border() {
    let ring = square_ring();
    let beside = mm_point(45, 20);
    // 0.5 mm from the border at x = 4 mm
    assert!(!keep_away_reaches(&ring, beside, beside, 400_000));
    assert!(keep_away_reaches(&ring, beside, beside, 500_000));
    assert!(keep_away_reaches(&ring, beside, beside, 600_000));
    // a negative radius is none
    assert!(!keep_away_reaches(&ring, beside, beside, -1));
    // a piece beside the border, parallel to it, is judged along its whole length
    assert!(keep_away_reaches(
        &ring,
        mm_point(45, 5),
        mm_point(45, 35),
        500_000
    ));
    assert!(!keep_away_reaches(
        &ring,
        mm_point(46, 5),
        mm_point(46, 35),
        500_000
    ));
}

#[test]
fn a_keep_away_never_reaches_a_pour_that_has_no_area() {
    let line = vec![mm_point(0, 0), mm_point(40, 0)];
    let at = mm_point(20, 0);
    assert!(!keep_away_reaches(&line, at, at, 1_000_000));
    assert!(!keep_away_reaches(&[], at, at, 1_000_000));
}

#[test]
fn a_pour_too_close_to_the_edge_of_a_cutout_of_one_of_another_priority_is_listed() {
    let mut board = Board::default();
    board.set_zone_priority(id(10), 1);
    // 0.05 mm inside a cutout of the winning pour, which asks for 0.2 mm
    let at = |x: i64, y: i64| Point::from_nm(x, y).unwrap();
    let ring = |x0: i64, y0: i64, x1: i64, y1: i64| {
        vec![at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)]
    };
    let mut outer = zone(2, 0, 200_000);
    outer.outline = ring(0, 0, 10_000_000, 10_000_000);
    outer.cutouts = vec![ring(2_000_000, 2_000_000, 8_000_000, 8_000_000)];
    let mut inner = zone(3, 0, 200_000);
    inner.outline = ring(2_050_000, 3_000_000, 6_000_000, 7_000_000);
    let both = [(id(10), &outer), (id(11), &inner)];
    assert_eq!(pours_too_close(&board, &both), vec![(id(10), id(11))]);
}

#[test]
fn pours_over_each_other_with_one_priority_are_still_refused() {
    let board = Board::default();
    let a = zone(2, 0, 200_000);
    let b = zone(3, 20, 200_000);
    let error = pour_order(&board, vec![(id(10), &a), (id(11), &b)]).unwrap_err();
    assert!(error.contains("priority 0"), "{error}");
}
