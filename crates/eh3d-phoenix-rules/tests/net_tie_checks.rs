// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-rules/tests/net_tie_checks.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The checks of clearance by class, of isolation by voltage and of creepage know the net ties:
//! two pads that a tie of one part joins on purpose are not judged against each other, and a
//! third pad of the same part still is. Boards made by hand; no real design.

use std::collections::BTreeMap;

use eh3d_phoenix_board::{
    Board, Component, Footprint, Id, Layer, LayerKind, Net, Pad, PadNet, PadShape, Segment, Side,
    TieCopper, Track,
};
use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};
use eh3d_phoenix_rules::{
    analyse_board, check_advanced, check_board, check_classes, AdvancedConfig, NetClass,
    NetClasses, Report, RuleValues,
};

const TOP: u32 = 1;
const MM: i64 = 1_000_000;

fn id(n: u32) -> Id {
    ObjectId::from_parts(1_700_000_000_000, (n & 0xfff) as u16, u64::from(n)).unwrap()
}
fn nm(v: i64) -> Nm {
    Nm::new(v).unwrap()
}
fn pt(x: i64, y: i64) -> Point {
    Point::from_nm(x, y).unwrap()
}

/// One part with three round pads of 1 mm in a row, 1.3 mm between centres (0.3 mm between the
/// copper), on the nets A, B and C. The footprint is `id(40)`.
fn board() -> Board {
    let mut b = Board::default();
    b.layers.insert(
        id(TOP),
        Layer {
            name: "Top".into(),
            kind: LayerKind::Copper,
            side: None,
        },
    );
    b.copper_stack = vec![id(TOP)];
    b.outline = vec![
        pt(0, 0),
        pt(30 * MM, 0),
        pt(30 * MM, 20 * MM),
        pt(0, 20 * MM),
    ];
    let mut pads = BTreeMap::new();
    let mut pad_nets = Vec::new();
    for (i, (number, name)) in [("1", "A"), ("2", "B"), ("3", "C")].into_iter().enumerate() {
        let net = id(10 + i as u32);
        b.nets.insert(net, Net { name: name.into() });
        let pid = id(41 + i as u32);
        pads.insert(
            pid,
            Pad {
                number: number.into(),
                shape: PadShape::Circle { diameter: nm(MM) },
                at: pt(10 * MM + (i as i64) * 1_300_000, 10 * MM),
                rotation: Udeg::ZERO,
                drill: None,
                layers: vec![id(TOP)],
                roundness: 0,
                plated: true,
                slot: None,
                margins: Default::default(),
                copper: None,
            },
        );
        pad_nets.push(PadNet {
            component: id(43),
            pad: pid,
            net,
        });
    }
    b.footprints.insert(
        id(40),
        Footprint {
            name: "NT".into(),
            pads,
        },
    );
    b.components.insert(
        id(43),
        Component {
            refdes: "U1".into(),
            value: "x".into(),
            symbol: None,
            footprint: id(40),
            at: pt(0, 0),
            rotation: Udeg::ZERO,
            side: Side::Top,
        },
    );
    pad_nets.sort_by_key(|p| p.pad_ref());
    b.pad_nets = pad_nets;
    b
}

fn tied(mut b: Board) -> Board {
    b.set_net_ties(id(40), vec![vec!["1".into(), "2".into()]]);
    b
}

fn classes() -> NetClasses {
    let mut c = NetClass {
        name: "all".into(),
        nets: vec!["A".into(), "B".into(), "C".into()],
        min_track_width: Nm::ZERO,
        min_clearance: nm(500_000),
        min_via_diameter: Nm::ZERO,
        min_via_drill: Nm::ZERO,
    };
    c.min_clearance = nm(500_000);
    NetClasses::new(vec![c]).unwrap()
}

fn pairs_of(report: &Report, rule: &str) -> Vec<String> {
    report
        .confirmed
        .iter()
        .filter(|f| f.rule == rule)
        .map(|f| f.location.clone())
        .collect()
}

fn between(list: &[String], a: &str, b: &str) -> bool {
    list.iter().any(|l| l.contains(a) && l.contains(b))
}

#[test]
fn the_clearance_of_a_class_does_not_judge_the_pads_of_a_net_tie_against_each_other() {
    let general = nm(200_000);
    let loose = pairs_of(
        &check_classes(&board(), &classes(), general),
        "class_clearance",
    );
    assert!(between(&loose, "U1 pad 1", "U1 pad 2"), "{loose:?}");
    assert!(between(&loose, "U1 pad 2", "U1 pad 3"), "{loose:?}");

    let ties = pairs_of(
        &check_classes(&tied(board()), &classes(), general),
        "class_clearance",
    );
    assert!(!between(&ties, "U1 pad 1", "U1 pad 2"), "{ties:?}");
    // the third pad of the same part is not in the tie: it is still judged
    assert!(between(&ties, "U1 pad 2", "U1 pad 3"), "{ties:?}");
}

#[test]
fn the_general_clearance_does_not_judge_the_pads_of_a_net_tie_against_each_other() {
    // the pads are 0.3 mm apart, under this limit
    let rules = RuleValues {
        min_clearance: nm(500_000),
        ..RuleValues::default()
    };
    let loose = pairs_of(&check_board(&board(), &rules), "copper_clearance");
    assert!(between(&loose, "U1 pad 1", "U1 pad 2"), "{loose:?}");
    let ties = pairs_of(&check_board(&tied(board()), &rules), "copper_clearance");
    assert!(!between(&ties, "U1 pad 1", "U1 pad 2"), "{ties:?}");
    assert!(between(&ties, "U1 pad 2", "U1 pad 3"), "{ties:?}");
}

fn volts(extra: &str) -> AdvancedConfig {
    AdvancedConfig::parse(&format!(
        "voltage.A = 48\nvoltage.B = 0\nvoltage.C = 100\n{extra}"
    ))
    .unwrap()
}

#[test]
fn the_isolation_by_voltage_does_not_judge_the_pads_of_a_net_tie_against_each_other() {
    let cfg = volts("isolation_level = error\n");
    let loose = pairs_of(&check_advanced(&board(), &cfg), "isolation");
    assert!(between(&loose, "U1 pad 1", "U1 pad 2"), "{loose:?}");
    let ties = pairs_of(&check_advanced(&tied(board()), &cfg), "isolation");
    assert!(!between(&ties, "U1 pad 1", "U1 pad 2"), "{ties:?}");
    assert!(between(&ties, "U1 pad 2", "U1 pad 3"), "{ties:?}");
}

#[test]
fn the_creepage_does_not_judge_the_pads_of_a_net_tie_against_each_other() {
    let cfg = volts(
        "creepage_level = error\ncreepage_standard = A made-up table\ncreepage_row = 150 200000 6000000\n",
    );
    let loose = pairs_of(&check_advanced(&board(), &cfg), "creepage");
    assert!(between(&loose, "U1 pad 1", "U1 pad 2"), "{loose:?}");
    let ties = pairs_of(&check_advanced(&tied(board()), &cfg), "creepage");
    assert!(!between(&ties, "U1 pad 1", "U1 pad 2"), "{ties:?}");
    assert!(between(&ties, "U1 pad 2", "U1 pad 3"), "{ties:?}");
}

#[test]
fn a_tie_that_names_other_pads_changes_nothing() {
    let mut b = board();
    b.net_ties
        .insert(id(40), vec![vec!["1".into(), "9".into()]]);
    let cfg = volts("isolation_level = error\n");
    let found = pairs_of(&check_advanced(&b, &cfg), "isolation");
    assert!(between(&found, "U1 pad 1", "U1 pad 2"), "{found:?}");
}

fn strip(from: Point, to: Point) -> TieCopper {
    TieCopper {
        layer: id(TOP),
        points: vec![from, to],
        width: nm(400_000),
        filled: false,
    }
}

fn track(b: &mut Board, n: u32, net: u32, from: Point, to: Point, width: i64) {
    b.tracks.insert(
        id(n),
        Track {
            net: id(net),
            layer: id(TOP),
            width: nm(width),
            path: vec![Segment::Line {
                start: from,
                end: to,
            }],
        },
    );
}

fn lines(report: &Report, rule: &str) -> usize {
    report.confirmed.iter().filter(|f| f.rule == rule).count()
}

#[test]
fn a_bridge_joins_the_pads_of_an_open_tie() {
    let open = analyse_board(&tied(board()), Nm::ZERO);
    assert_eq!(lines(&open, "net_tie_open"), 1);
    let mut b = tied(board());
    b.set_tie_copper(
        id(40),
        vec![strip(pt(10 * MM, 10 * MM), pt(11_300_000, 10 * MM))],
    );
    assert!(b.is_consistent(), "{:?}", b.validate());
    let joined = analyse_board(&b, Nm::ZERO);
    assert_eq!(lines(&joined, "net_tie_open"), 0);
    assert_eq!(lines(&joined, "copper_short"), 0);
}

#[test]
fn copper_of_another_net_on_a_bridge_is_a_short() {
    let mut b = tied(board());
    b.set_tie_copper(
        id(40),
        vec![strip(pt(10 * MM, 10 * MM), pt(11_300_000, 10 * MM))],
    );
    // a track of net C across the middle of the strip
    track(
        &mut b,
        60,
        12,
        pt(10_650_000, 9 * MM),
        pt(10_650_000, 11 * MM),
        100_000,
    );
    let report = analyse_board(&b, Nm::ZERO);
    assert!(
        report
            .confirmed
            .iter()
            .any(|f| f.rule == "copper_short" && f.location.contains("bridge of U1")),
        "{:?}",
        report.confirmed
    );
}

/// The tied board with a bridge of 0.4 mm from pad 1 to pad 2, along y = 10 mm.
fn bridged() -> Board {
    let mut b = tied(board());
    b.set_tie_copper(
        id(40),
        vec![strip(pt(10 * MM, 10 * MM), pt(11_300_000, 10 * MM))],
    );
    b
}

/// A second part, U2, with one round pad under the middle of the bridge: a surface pad on the net
/// given, or a hole that is not plated.
fn add_u2(b: &mut Board, at: Point, diameter: i64, net: u32, npth: bool) {
    let mut pads = BTreeMap::new();
    pads.insert(
        id(72),
        Pad {
            number: "1".into(),
            shape: PadShape::Circle {
                diameter: nm(diameter),
            },
            at,
            rotation: Udeg::ZERO,
            drill: npth.then(|| nm(diameter)),
            layers: vec![id(TOP)],
            roundness: 0,
            plated: !npth,
            slot: None,
            margins: Default::default(),
            copper: None,
        },
    );
    b.footprints.insert(
        id(70),
        Footprint {
            name: "ONE".into(),
            pads,
        },
    );
    b.components.insert(
        id(71),
        Component {
            refdes: "U2".into(),
            value: "x".into(),
            symbol: None,
            footprint: id(70),
            at: pt(0, 0),
            rotation: Udeg::ZERO,
            side: Side::Top,
        },
    );
    if !npth {
        b.pad_nets.push(PadNet {
            component: id(71),
            pad: id(72),
            net: id(net),
        });
        b.pad_nets.sort_by_key(|p| p.pad_ref());
    }
}

/// The measured values of the findings of a rule that name both things.
fn gaps(report: &Report, rule: &str, a: &str, b: &str) -> Vec<Option<i64>> {
    report
        .confirmed
        .iter()
        .filter(|f| f.rule == rule && f.location.contains(a) && f.location.contains(b))
        .map(|f| f.measured_nm)
        .collect()
}

#[test]
fn a_pad_of_another_net_keeps_the_clearance_from_a_bridge() {
    let rules = |limit: i64| RuleValues {
        min_clearance: nm(limit),
        ..RuleValues::default()
    };
    // 0.3 mm between the pad of U2 (net C) and the bridge
    let mut b = bridged();
    add_u2(&mut b, pt(10_650_000, 10_700_000), 400_000, 12, false);
    let near = check_board(&b, &rules(350_000));
    assert_eq!(
        gaps(&near, "copper_clearance", "U2 pad 1", "bridge of U1"),
        vec![Some(300_000)]
    );
    let enough = check_board(&b, &rules(300_000));
    assert!(gaps(&enough, "copper_clearance", "U2 pad 1", "bridge of U1").is_empty());
    // a pad on a net of the tie is not judged against its bridge
    let mut same = bridged();
    add_u2(&mut same, pt(10_650_000, 10_700_000), 400_000, 10, false);
    let same = check_board(&same, &rules(350_000));
    assert!(gaps(&same, "copper_clearance", "U2 pad 1", "bridge of U1").is_empty());
    // the third pad of the part of the tie is 0.6 mm from the end of the bridge
    let third = check_board(&bridged(), &rules(700_000));
    assert_eq!(
        gaps(&third, "copper_clearance", "U1 pad 3", "bridge of U1"),
        vec![Some(600_000)]
    );
    assert!(gaps(&third, "copper_clearance", "U1 pad 1", "bridge of U1").is_empty());
}

#[test]
fn two_bridges_of_different_nets_keep_their_clearance() {
    let mut b = bridged();
    // the same part again 0.8 mm below, with no net: its bridge is 0.4 mm from the first one
    b.components.insert(
        id(44),
        Component {
            refdes: "U3".into(),
            value: "x".into(),
            symbol: None,
            footprint: id(40),
            at: pt(0, 800_000),
            rotation: Udeg::ZERO,
            side: Side::Top,
        },
    );
    let rules = RuleValues {
        min_clearance: nm(500_000),
        ..RuleValues::default()
    };
    let report = check_board(&b, &rules);
    assert_eq!(
        gaps(&report, "copper_clearance", "bridge of U1", "bridge of U3"),
        vec![Some(400_000)]
    );
}

#[test]
fn a_bridge_keeps_away_from_the_edge_and_from_holes_that_are_not_plated() {
    let mut b = bridged();
    // the lower edge of the board 0.4 mm from the bridge
    b.outline = vec![
        pt(0, 9_400_000),
        pt(30 * MM, 9_400_000),
        pt(30 * MM, 20 * MM),
        pt(0, 20 * MM),
    ];
    // a hole of 0.6 mm whose wall is 0.5 mm from the bridge
    add_u2(&mut b, pt(10_650_000, 11 * MM), 600_000, 12, true);
    let rules = RuleValues {
        min_edge_clearance: nm(500_000),
        min_hole_clearance: nm(600_000),
        ..RuleValues::default()
    };
    let report = check_board(&b, &rules);
    assert_eq!(
        gaps(&report, "edge_clearance", "bridge of U1", "bridge of U1"),
        vec![Some(400_000)]
    );
    assert_eq!(
        gaps(&report, "hole_clearance", "bridge of U1", "U2 pad 1"),
        vec![Some(500_000)]
    );
}

#[test]
fn the_clearance_of_a_class_judges_a_bridge_against_other_nets_only() {
    let general = nm(200_000);
    let mut b = bridged();
    add_u2(&mut b, pt(10_650_000, 10_700_000), 400_000, 12, false);
    let report = check_classes(&b, &classes(), general);
    assert_eq!(
        gaps(&report, "class_clearance", "bridge of U1", "U2 pad 1"),
        vec![Some(300_000)]
    );
    let found = pairs_of(&report, "class_clearance");
    assert!(!between(&found, "bridge of U1", "U1 pad 1"), "{found:?}");
    assert!(!between(&found, "bridge of U1", "U1 pad 2"), "{found:?}");

    let mut same = bridged();
    add_u2(&mut same, pt(10_650_000, 10_700_000), 400_000, 10, false);
    let found = pairs_of(
        &check_classes(&same, &classes(), general),
        "class_clearance",
    );
    assert!(!between(&found, "bridge of U1", "U2 pad 1"), "{found:?}");
}

#[test]
fn a_track_that_leads_into_a_tie_is_not_judged_against_the_other_pad_of_it() {
    let general = nm(200_000);
    let mut b = board();
    // 0.8 mm wide, from the centre of pad 1: 0.4 mm from the copper of pad 2, under the 0.5 mm
    // of the class
    track(
        &mut b,
        61,
        10,
        pt(10 * MM, 10 * MM),
        pt(10 * MM, 14 * MM),
        800_000,
    );
    let loose = pairs_of(&check_classes(&b, &classes(), general), "class_clearance");
    assert!(between(&loose, "track", "U1 pad 2"), "{loose:?}");
    let ties = pairs_of(
        &check_classes(&tied(b.clone()), &classes(), general),
        "class_clearance",
    );
    assert!(!between(&ties, "track", "U1 pad 2"), "{ties:?}");
    // the same track when it does not touch pad 1 is judged as any other
    let mut away = board();
    track(
        &mut away,
        61,
        10,
        pt(11_300_000, 11_300_000),
        pt(11_300_000, 14 * MM),
        800_000,
    );
    let judged = pairs_of(
        &check_classes(&tied(away), &classes(), general),
        "class_clearance",
    );
    assert!(between(&judged, "track", "U1 pad 2"), "{judged:?}");
}
