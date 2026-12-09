// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-board/tests/zone_priority.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The priority of the zones: it is part of the saved board, a board without priorities is written
//! as before, and only pours of different nets and the same priority count as lying over each
//! other.

use eh3d_phoenix_board::{
    pours_in_conflict, zones_overlap, Board, Id, Layer, LayerKind, Net, Zone,
};
use eh3d_phoenix_model::{Nm, ObjectId, Point};

fn id(n: u16) -> Id {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

fn pt(x: i64, y: i64) -> Point {
    Point::from_nm(x * 1_000_000, y * 1_000_000).unwrap()
}

fn zone(net: u16, x0: i64, x1: i64) -> Zone {
    Zone {
        net: id(net),
        layer: id(1),
        outline: vec![pt(x0, 0), pt(x1, 0), pt(x1, 10), pt(x0, 10)],
        clearance: Nm::new(200_000).unwrap(),
        cutouts: Vec::new(),
    }
}

/// Two pours of nets 2 and 3 from 0 to 6 mm and from 4 to 10 mm.
fn board() -> Board {
    let mut b = Board {
        name: "priority".into(),
        ..Board::default()
    };
    b.layers.insert(
        id(1),
        Layer {
            name: "Top".into(),
            kind: LayerKind::Copper,
            side: None,
        },
    );
    b.nets.insert(id(2), Net { name: "A".into() });
    b.nets.insert(id(3), Net { name: "B".into() });
    b.zones.insert(id(10), zone(2, 0, 6));
    b.zones.insert(id(11), zone(3, 4, 10));
    b
}

#[test]
fn a_board_without_priorities_is_written_as_before() {
    let b = board();
    assert!(b.zone_priorities.is_empty());
    let text = String::from_utf8(b.to_bytes().unwrap()).unwrap();
    assert!(!text.contains("zone_priorities"), "{text}");
    assert_eq!(b.zone_priority(id(10)), 0);
    // a priority of 0 is no entry
    let mut c = b.clone();
    c.set_zone_priority(id(10), 0);
    assert!(c.zone_priorities.is_empty());
}

#[test]
fn the_priorities_are_saved_and_read_back() {
    let mut b = board();
    b.set_zone_priority(id(11), 2);
    b.set_zone_priority(id(10), -1);
    let bytes = b.to_bytes().unwrap();
    assert!(String::from_utf8(bytes.clone())
        .unwrap()
        .contains("zone_priorities"));
    let back = Board::from_bytes(&bytes).unwrap();
    assert_eq!(back, b);
    assert_eq!(back.zone_priority(id(11)), 2);
    assert_eq!(back.zone_priority(id(10)), -1);
    // and a priority taken back to 0 goes away
    let mut c = back;
    c.set_zone_priority(id(11), 0);
    assert_eq!(c.zone_priorities.len(), 1);
}

#[test]
fn two_pours_of_different_nets_and_one_priority_lie_over_each_other() {
    let b = board();
    assert_eq!(pours_in_conflict(&b, 1_000_000), 1);
    let mut same = board();
    same.set_zone_priority(id(10), 4);
    same.set_zone_priority(id(11), 4);
    assert_eq!(pours_in_conflict(&same, 1_000_000), 1);
}

#[test]
fn different_priorities_settle_the_pair() {
    let mut b = board();
    b.set_zone_priority(id(11), 1);
    assert_eq!(pours_in_conflict(&b, 1_000_000), 0);
}

#[test]
fn pours_of_one_net_or_far_apart_are_no_pair() {
    let mut b = board();
    b.zones.get_mut(&id(11)).unwrap().net = id(2);
    assert_eq!(pours_in_conflict(&b, 1_000_000), 0);
    let mut apart = board();
    apart.zones.get_mut(&id(11)).unwrap().outline =
        vec![pt(7, 0), pt(10, 0), pt(10, 10), pt(7, 10)];
    assert_eq!(pours_in_conflict(&apart, 1_000_000), 0);
}

#[test]
fn a_pour_wholly_in_a_cutout_of_another_is_no_pair() {
    let a = zone(2, 0, 10);
    let mut big = a.clone();
    big.cutouts = vec![vec![pt(2, 2), pt(8, 2), pt(8, 8), pt(2, 8)]];
    let mut small = zone(3, 3, 5);
    small.outline = vec![pt(3, 3), pt(5, 3), pt(5, 5), pt(3, 5)];
    assert!(zones_overlap(&a, &small));
    assert!(!zones_overlap(&big, &small));
    assert!(!zones_overlap(&small, &big));
}

#[test]
fn crossing_and_enclosing_pours_overlap_and_a_point_of_contact_decides_nothing_alone() {
    // crossing edges
    assert!(zones_overlap(&zone(2, 0, 6), &zone(3, 4, 10)));
    // one inside the other
    let mut inner = zone(3, 0, 1);
    inner.outline = vec![pt(1, 1), pt(2, 1), pt(2, 2), pt(1, 2)];
    assert!(zones_overlap(&zone(2, 0, 10), &inner));
    // apart
    assert!(!zones_overlap(&zone(2, 0, 3), &zone(3, 5, 10)));
    // an outline that is not a polygon holds nothing
    let mut line = zone(3, 0, 1);
    line.outline = vec![pt(1, 1), pt(2, 1)];
    assert!(!zones_overlap(&zone(2, 0, 10), &line));
}
