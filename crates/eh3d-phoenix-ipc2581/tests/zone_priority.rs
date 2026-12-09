// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/tests/zone_priority.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Pours of different nets that lie over each other in the IPC-2581 file: the pour of the higher
//! priority keeps its copper and the other is cut back from it with its clearance, by a set of
//! negative polarity; pours of one net are written together, and two pours of different nets with
//! the same priority stop the export. The cases are those of the Gerber files
//! (`eh3d-phoenix-export/tests/zone_priority.rs`): the board is 20 by 10 mm, the pour `low` (id 30,
//! net N1) runs from x = 1 to 12 mm and the pour `high` (id 34, net N2) from x = 8 to 19 mm.

use eh3d_phoenix_board::{Board, Id, Layer, LayerKind, Net, Zone};
use eh3d_phoenix_eagle::xml::{parse, Element, Limits};
use eh3d_phoenix_ipc2581::codes::{ZONES_OVERLAP, ZONES_TOO_CLOSE, ZONE_CUT_BACK};
use eh3d_phoenix_ipc2581::{export, Ipc2581, Ipc2581Settings};
use eh3d_phoenix_model::{Nm, ObjectId, Point};

fn id(n: u16) -> Id {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

fn mm(x: i64, y: i64) -> Point {
    Point::from_nm(x * 1_000_000, y * 1_000_000).unwrap()
}

fn square(x0: i64, x1: i64) -> Vec<Point> {
    vec![mm(x0, 1), mm(x1, 1), mm(x1, 9), mm(x0, 9)]
}

fn board() -> Board {
    let mut b = Board {
        name: "priority".into(),
        outline: vec![mm(0, 0), mm(20, 0), mm(20, 10), mm(0, 10)],
        ..Board::default()
    };
    for (n, name, kind) in [
        (1, "Top", LayerKind::Copper),
        (2, "Bottom", LayerKind::Copper),
        (6, "Outline", LayerKind::Outline),
    ] {
        b.layers.insert(
            id(n),
            Layer {
                name: name.into(),
                kind,
                side: None,
            },
        );
    }
    b.copper_stack = vec![id(1), id(2)];
    b.nets.insert(id(7), Net { name: "N1".into() });
    b.nets.insert(id(8), Net { name: "N2".into() });
    for (zone, net, outline) in [(30, 7, square(1, 12)), (34, 8, square(8, 19))] {
        b.zones.insert(
            id(zone),
            Zone {
                net: id(net),
                layer: id(1),
                outline,
                clearance: Nm::new(200_000).unwrap(),
                cutouts: Vec::new(),
            },
        );
    }
    b
}

fn written(b: &Board) -> (Ipc2581, Element) {
    let out = export(b, &Ipc2581Settings::default()).unwrap();
    let root = parse(&out.xml, &Limits::default()).expect("the file is well formed XML");
    (out, root)
}

/// The sets of the layer Top, in the order of the file.
fn top_sets(root: &Element) -> Vec<&Element> {
    let step = root
        .child("Ecad")
        .unwrap()
        .child("CadData")
        .unwrap()
        .child("Step")
        .unwrap();
    let top = step
        .children_named("LayerFeature")
        .find(|f| f.attr("layerRef") == Some("Top"))
        .expect("the layer Top has features");
    top.children_named("Set").collect()
}

/// The leftmost x of the polygon of the first contour of a set.
fn polygon_left(set: &Element) -> f64 {
    let polygon = set
        .child("Features")
        .unwrap()
        .child("Contour")
        .unwrap()
        .child("Polygon")
        .unwrap();
    polygon
        .children
        .iter()
        .map(|p| p.attr("x").unwrap().parse::<f64>().unwrap())
        .fold(f64::MAX, f64::min)
}

/// The line widths of the polylines of a set.
fn line_widths(set: &Element) -> Vec<String> {
    set.children_named("Features")
        .filter_map(|f| f.child("Polyline"))
        .filter_map(|l| l.child("LineDesc"))
        .map(|d| d.attr("lineWidth").unwrap().to_owned())
        .collect()
}

fn has_cut_back(out: &Ipc2581) -> bool {
    out.findings.iter().any(|f| f.code == ZONE_CUT_BACK)
}

#[test]
fn pours_of_one_net_over_each_other_are_written_together() {
    let mut b = board();
    b.zones.get_mut(&id(34)).unwrap().net = id(7);
    let (out, root) = written(&b);
    let sets = top_sets(&root);
    // one set of the net with the two pours, and nothing of the opposite polarity
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0].attr("net"), Some("N1"));
    assert_eq!(sets[0].children_named("Features").count(), 2);
    assert!(sets.iter().all(|s| s.attr("polarity").is_none()));
    assert!(!has_cut_back(&out));
}

#[test]
fn pours_of_different_nets_with_one_priority_stop_the_export() {
    let b = board();
    let error = export(&b, &Ipc2581Settings::default()).unwrap_err();
    assert_eq!(error.code, ZONES_OVERLAP);
    let text = error.to_string();
    assert!(text.contains("Top"), "{text}");
    // the same when both have a priority, as long as it is the same one
    let mut same = board();
    same.set_zone_priority(id(30), 3);
    same.set_zone_priority(id(34), 3);
    assert!(export(&same, &Ipc2581Settings::default()).is_err());
    // the zones are not in the file when the settings leave them out: nothing to join
    let settings = Ipc2581Settings {
        include_zones: false,
        ..Ipc2581Settings::default()
    };
    assert!(export(&b, &settings).is_ok());
}

#[test]
fn the_pour_of_the_higher_priority_is_not_joined_to_the_other() {
    let mut b = board();
    b.set_zone_priority(id(34), 1);
    let (out, root) = written(&b);
    let sets = top_sets(&root);
    // the pour of the lower priority, what is taken out of it, and then the other pour
    assert_eq!(sets.len(), 3);
    assert_eq!(sets[0].attr("net"), Some("N1"));
    assert!((polygon_left(sets[0]) - 1.0).abs() < 1e-9);
    assert_eq!(sets[1].attr("polarity"), Some("NEGATIVE"));
    assert!(sets[1].attr("net").is_none());
    // the whole outline of the pour that wins (from 8 mm) and a line along its edge of 0.4 mm
    assert!((polygon_left(sets[1]) - 8.0).abs() < 1e-9);
    assert_eq!(line_widths(sets[1]), vec!["0.4"]);
    assert_eq!(sets[2].attr("net"), Some("N2"));
    assert!(sets[2].attr("polarity").is_none());
    assert!(has_cut_back(&out));
}

#[test]
fn the_priority_decides_and_the_order_of_the_ids_does_not() {
    // now the pour with the smaller id wins: the other is written first although its id is larger
    let mut b = board();
    b.set_zone_priority(id(30), 2);
    let (_, root) = written(&b);
    let sets = top_sets(&root);
    assert_eq!(sets.len(), 3);
    assert_eq!(sets[0].attr("net"), Some("N2"));
    assert_eq!(sets[1].attr("polarity"), Some("NEGATIVE"));
    // what is taken out of the pour that starts at 8 mm is the outline of the one from 1 mm
    assert!((polygon_left(sets[1]) - 1.0).abs() < 1e-9);
    assert_eq!(sets[2].attr("net"), Some("N1"));
    // a rank of EAGLE is a negative priority: rank 2 (-1) loses against rank 1 (0)
    let mut ranked = board();
    ranked.set_zone_priority(id(30), -1);
    let (_, root) = written(&ranked);
    let sets = top_sets(&root);
    assert_eq!(sets[0].attr("net"), Some("N1"));
    assert_eq!(sets[2].attr("net"), Some("N2"));
}

#[test]
fn the_larger_of_the_two_clearances_is_kept() {
    let mut b = board();
    b.set_zone_priority(id(34), 1);
    // the pour that wins asks for 0.3 mm: a line of 0.6 mm along its edge
    b.zones.get_mut(&id(34)).unwrap().clearance = Nm::new(300_000).unwrap();
    let (_, root) = written(&b);
    assert_eq!(line_widths(top_sets(&root)[1]), vec!["0.6"]);
    // the pour that loses asks for more: its own
    let mut b = board();
    b.set_zone_priority(id(34), 1);
    b.zones.get_mut(&id(30)).unwrap().clearance = Nm::new(500_000).unwrap();
    let (_, root) = written(&b);
    assert_eq!(line_widths(top_sets(&root)[1]), vec!["1"]);
}

#[test]
fn pours_that_do_not_lie_over_each_other_are_left_as_they_are() {
    let mut b = board();
    b.zones.get_mut(&id(34)).unwrap().outline = square(14, 19);
    b.set_zone_priority(id(34), 1);
    let (out, root) = written(&b);
    let sets = top_sets(&root);
    assert_eq!(sets.len(), 2);
    assert!(sets.iter().all(|s| s.attr("polarity").is_none()));
    assert!(!has_cut_back(&out));
    // and with the same priority they need none
    b.set_zone_priority(id(34), 0);
    assert!(export(&b, &Ipc2581Settings::default()).is_ok());
}

#[test]
fn a_pour_inside_the_cutout_of_another_needs_no_priority() {
    let mut b = board();
    b.zones.get_mut(&id(30)).unwrap().cutouts =
        vec![vec![mm(3, 3), mm(11, 3), mm(11, 7), mm(3, 7)]];
    let inner = b.zones.get_mut(&id(34)).unwrap();
    inner.outline = vec![mm(5, 4), mm(9, 4), mm(9, 6), mm(5, 6)];
    let (out, root) = written(&b);
    assert!(top_sets(&root).iter().all(|s| s.attr("polarity").is_none()));
    assert!(!has_cut_back(&out));
}

#[test]
fn pours_on_different_layers_do_not_fight() {
    let mut b = board();
    b.zones.get_mut(&id(34)).unwrap().layer = id(2);
    let (out, root) = written(&b);
    assert_eq!(top_sets(&root).len(), 1);
    assert!(!has_cut_back(&out));
}

#[test]
fn the_file_is_the_same_each_time() {
    let mut b = board();
    b.set_zone_priority(id(34), 1);
    assert_eq!(written(&b).0.xml, written(&b).0.xml);
}

/// A pour from x0 to x1, in tenths of a millimetre, over the same band as the others.
fn strip(x0: i64, x1: i64) -> Vec<Point> {
    let at = |x: i64, y: i64| Point::from_nm(x * 100_000, y * 1_000_000).unwrap();
    vec![at(x0, 1), at(x1, 1), at(x1, 9), at(x0, 9)]
}

#[test]
fn a_pour_closer_than_the_clearance_is_cut_back_from_the_pour_that_wins() {
    // the pour that wins starts at 12.1 mm, 0.1 mm from the end of the other: less than 0.2 mm
    let mut b = board();
    b.zones.get_mut(&id(34)).unwrap().outline = strip(121, 190);
    b.set_zone_priority(id(34), 1);
    let (out, root) = written(&b);
    let sets = top_sets(&root);
    assert_eq!(sets.len(), 3);
    assert_eq!(sets[1].attr("polarity"), Some("NEGATIVE"));
    assert!((polygon_left(sets[1]) - 12.1).abs() < 1e-9);
    assert_eq!(line_widths(sets[1]), vec!["0.4"]);
    assert!(has_cut_back(&out));
    assert!(!out.findings.iter().any(|f| f.code == ZONES_TOO_CLOSE));
    // the larger of the two clearances decides how near is too near
    let mut b = board();
    b.zones.get_mut(&id(34)).unwrap().outline = strip(124, 190);
    b.set_zone_priority(id(34), 1);
    assert!(!has_cut_back(&written(&b).0));
    b.zones.get_mut(&id(30)).unwrap().clearance = Nm::new(500_000).unwrap();
    let (out, root) = written(&b);
    assert!(has_cut_back(&out));
    assert_eq!(line_widths(top_sets(&root)[1]), vec!["1"]);
}

#[test]
fn a_pour_at_the_clearance_or_farther_is_left_as_it_is() {
    for start in [122, 123, 150] {
        let mut b = board();
        b.zones.get_mut(&id(34)).unwrap().outline = strip(start, 190);
        b.set_zone_priority(id(34), 1);
        let (out, root) = written(&b);
        assert_eq!(top_sets(&root).len(), 2, "{start}");
        assert!(!has_cut_back(&out), "{start}");
        assert!(
            !out.findings.iter().any(|f| f.code == ZONES_TOO_CLOSE),
            "{start}"
        );
    }
}

#[test]
fn pours_closer_than_the_clearance_with_one_priority_are_said_not_stopped() {
    let mut b = board();
    b.zones.get_mut(&id(34)).unwrap().outline = strip(121, 190);
    let (out, root) = written(&b);
    // neither can give way: both are written as they are, and the export says so
    let sets = top_sets(&root);
    assert_eq!(sets.len(), 2);
    assert!(sets.iter().all(|s| s.attr("polarity").is_none()));
    assert!(out.findings.iter().any(|f| f.code == ZONES_TOO_CLOSE));
    // of one net they are one pour as far as the files go, and there is nothing to say
    b.zones.get_mut(&id(34)).unwrap().net = id(7);
    let (out, _) = written(&b);
    assert!(!out.findings.iter().any(|f| f.code == ZONES_TOO_CLOSE));
}
