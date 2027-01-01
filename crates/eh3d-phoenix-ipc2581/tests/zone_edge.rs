// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/tests/zone_edge.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The pull-back of the pours from the board edge in the IPC-2581 file: with `zone_edge_clearance_nm`
//! above zero, a set of negative polarity along the outline (its arcs kept) and along each opening,
//! as wide as twice the distance, comes after the pours of each layer, as the Gerber files do
//! (`eh3d-phoenix-export/src/gerber.rs`). The board is 20 by 10 mm with a pour `main` (net N1) on the
//! layer Top that runs from x = 2 to 18 mm and from y = 1 to 9 mm. No viewer of the format has
//! opened these files; the tests read the XML that is written.

use eh3d_phoenix_board::{
    Board, Component, Footprint, Id, Layer, LayerKind, Net, OutlineArc, Segment, Side, TieCopper,
    Track, Zone,
};
use eh3d_phoenix_eagle::xml::{parse, Element, Limits};
use eh3d_phoenix_ipc2581::codes::{Severity, LEFT_OUT, ZONE_EDGE_PULL_BACK};
use eh3d_phoenix_ipc2581::{export, Ipc2581, Ipc2581Settings};
use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};

fn id(n: u32) -> Id {
    ObjectId::from_parts(1_700_000_000_000, (n & 0xfff) as u16, u64::from(n)).unwrap()
}

fn nm(v: i64) -> Nm {
    Nm::new(v).unwrap()
}

/// A point from millimetres.
fn p(x: f64, y: f64) -> Point {
    Point::from_nm((x * 1e6).round() as i64, (y * 1e6).round() as i64).unwrap()
}

const TOP: u32 = 1;
const BOTTOM: u32 = 2;
const N1: u32 = 7;
const N2: u32 = 8;

fn board() -> Board {
    let mut b = Board {
        name: "edge".into(),
        outline: vec![p(0.0, 0.0), p(20.0, 0.0), p(20.0, 10.0), p(0.0, 10.0)],
        ..Board::default()
    };
    for (n, name, kind) in [
        (TOP, "Top", LayerKind::Copper),
        (BOTTOM, "Bottom", LayerKind::Copper),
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
    b.copper_stack = vec![id(TOP), id(BOTTOM)];
    b.nets.insert(id(N1), Net { name: "N1".into() });
    b.nets.insert(id(N2), Net { name: "N2".into() });
    pour(&mut b, 30, TOP, N1);
    b
}

fn pour(b: &mut Board, n: u32, layer: u32, net: u32) {
    b.zones.insert(
        id(n),
        Zone {
            net: id(net),
            layer: id(layer),
            outline: vec![p(2.0, 1.0), p(18.0, 1.0), p(18.0, 9.0), p(2.0, 9.0)],
            clearance: nm(200_000),
            cutouts: Vec::new(),
        },
    );
}

fn edge(distance_nm: i64) -> Ipc2581Settings {
    Ipc2581Settings {
        zone_edge_clearance_nm: distance_nm,
        ..Ipc2581Settings::default()
    }
}

fn written(b: &Board, settings: &Ipc2581Settings) -> (Ipc2581, Element) {
    let out = export(b, settings).unwrap();
    let root = parse(&out.xml, &Limits::default()).expect("the file is well formed XML");
    (out, root)
}

fn layer_sets<'a>(root: &'a Element, name: &str) -> Vec<&'a Element> {
    let step = root
        .child("Ecad")
        .unwrap()
        .child("CadData")
        .unwrap()
        .child("Step")
        .unwrap();
    step.children_named("LayerFeature")
        .find(|f| f.attr("layerRef") == Some(name))
        .map(|f| f.children_named("Set").collect())
        .unwrap_or_default()
}

fn is_negative(set: &Element) -> bool {
    set.attr("polarity") == Some("NEGATIVE")
}

/// The line drawn along the edge: the polylines of a set, each with the number of its steps and the
/// width of its line.
fn lines(set: &Element) -> Vec<(usize, String)> {
    set.children_named("Features")
        .filter_map(|f| f.child("Polyline"))
        .map(|l| {
            let steps = l
                .children
                .iter()
                .filter(|c| c.name.starts_with("PolyStep"))
                .count();
            let width = l.child("LineDesc").unwrap().attr("lineWidth").unwrap();
            (steps, width.to_owned())
        })
        .collect()
}

fn detail(out: &Ipc2581, code: &str) -> Option<String> {
    out.findings
        .iter()
        .find(|f| f.code == code)
        .map(|f| f.detail.clone())
}

#[test]
fn without_a_distance_the_pour_is_written_up_to_the_edge_as_before() {
    let (out, root) = written(&board(), &Ipc2581Settings::default());
    let sets = layer_sets(&root, "Top");
    assert_eq!(sets.len(), 1);
    assert!(!is_negative(sets[0]));
    assert_eq!(detail(&out, ZONE_EDGE_PULL_BACK), None);
    let left = detail(&out, LEFT_OUT).unwrap();
    assert!(left.contains("the pull-back from the board edge"), "{left}");
}

#[test]
fn a_distance_writes_a_strip_along_the_outline_twice_as_wide_after_the_pour() {
    let (out, root) = written(&board(), &edge(300_000));
    let sets = layer_sets(&root, "Top");
    assert_eq!(sets.len(), 2);
    assert_eq!(sets[0].attr("net"), Some("N1"));
    assert!(sets[0]
        .child("Features")
        .unwrap()
        .child("Contour")
        .is_some());
    assert!(is_negative(sets[1]));
    assert!(sets[1].attr("net").is_none());
    // the outline has four corners: a begin, four steps (the last back to the first corner)
    assert_eq!(lines(sets[1]), vec![(4, "0.6".to_owned())]);
    let begin = sets[1]
        .child("Features")
        .unwrap()
        .child("Polyline")
        .unwrap()
        .child("PolyBegin")
        .unwrap();
    assert_eq!((begin.attr("x"), begin.attr("y")), (Some("0"), Some("0")));
    assert_eq!(
        detail(&out, ZONE_EDGE_PULL_BACK).as_deref(),
        Some("1 layer(s)")
    );
}

#[test]
fn the_left_out_note_stops_naming_the_pull_back_when_it_is_written() {
    let (out, _) = written(&board(), &edge(300_000));
    let left = detail(&out, LEFT_OUT).unwrap();
    assert!(!left.contains("pull-back"), "{left}");
    assert!(
        left.contains("the thermal reliefs and the islands of the zones"),
        "{left}"
    );
}

#[test]
fn only_the_layers_that_have_a_pour_get_the_strip() {
    let mut b = board();
    let (out, root) = written(&b, &edge(300_000));
    assert!(layer_sets(&root, "Bottom").is_empty());
    assert_eq!(
        detail(&out, ZONE_EDGE_PULL_BACK).as_deref(),
        Some("1 layer(s)")
    );
    pour(&mut b, 31, BOTTOM, N2);
    let (out, root) = written(&b, &edge(300_000));
    let bottom = layer_sets(&root, "Bottom");
    assert_eq!(bottom.len(), 2);
    assert!(is_negative(bottom[1]));
    assert_eq!(
        detail(&out, ZONE_EDGE_PULL_BACK).as_deref(),
        Some("2 layer(s)")
    );
}

#[test]
fn a_board_without_pours_or_without_zones_in_the_file_has_no_strip() {
    let mut b = board();
    b.zones.clear();
    let (out, root) = written(&b, &edge(300_000));
    assert!(layer_sets(&root, "Top").is_empty());
    assert_eq!(detail(&out, ZONE_EDGE_PULL_BACK), None);
    let settings = Ipc2581Settings {
        include_zones: false,
        ..edge(300_000)
    };
    let (out, root) = written(&board(), &settings);
    assert!(layer_sets(&root, "Top").is_empty());
    assert_eq!(detail(&out, ZONE_EDGE_PULL_BACK), None);
}

#[test]
fn each_opening_of_the_board_gets_its_own_line() {
    let mut b = board();
    b.outline_cutouts = vec![
        vec![p(8.0, 4.0), p(12.0, 4.0), p(12.0, 6.0), p(8.0, 6.0)],
        // a cutout with fewer than three corners has no edge to keep away from
        vec![p(14.0, 4.0), p(15.0, 4.0)],
    ];
    let (_, root) = written(&b, &edge(250_000));
    let sets = layer_sets(&root, "Top");
    assert_eq!(
        lines(sets[1]),
        vec![(4, "0.5".to_owned()), (4, "0.5".to_owned())]
    );
}

#[test]
fn an_arc_of_the_outline_stays_an_arc_in_the_strip() {
    let mut b = board();
    b.outline_arcs = vec![OutlineArc {
        edge: 1,
        sweep: Udeg::new(180_000_000).unwrap(),
    }];
    let (_, root) = written(&b, &edge(300_000));
    let sets = layer_sets(&root, "Top");
    let polyline = sets[1]
        .child("Features")
        .unwrap()
        .child("Polyline")
        .unwrap();
    let curves: Vec<&Element> = polyline.children_named("PolyStepCurve").collect();
    assert_eq!(curves.len(), 1);
    assert_eq!(curves[0].attr("centerX"), Some("20"));
    assert_eq!(curves[0].attr("centerY"), Some("5"));
    assert_eq!(polyline.children_named("PolyStepSegment").count(), 3);
}

#[test]
fn the_strip_comes_before_the_copper_of_the_board_so_the_copper_stays() {
    let mut b = board();
    b.tracks.insert(
        id(40),
        Track {
            net: id(N2),
            layer: id(TOP),
            width: nm(250_000),
            path: vec![Segment::Line {
                start: p(5.0, 5.0),
                end: p(10.0, 5.0),
            }],
        },
    );
    let (_, root) = written(&b, &edge(300_000));
    let sets = layer_sets(&root, "Top");
    // the pour, what it keeps away from, the edge, and then the track
    assert_eq!(sets.len(), 4);
    assert_eq!(sets[0].attr("net"), Some("N1"));
    assert!(is_negative(sets[1]));
    assert!(is_negative(sets[2]));
    assert_eq!(lines(sets[2]).len(), 1);
    assert_eq!(sets[3].attr("net"), Some("N2"));
    assert!(!is_negative(sets[3]));
}

#[test]
fn the_same_board_and_settings_give_the_same_bytes() {
    let b = board();
    let first = export(&b, &edge(300_000)).unwrap();
    let second = export(&b, &edge(300_000)).unwrap();
    assert_eq!(first.xml, second.xml);
}

#[test]
fn the_copper_of_a_net_tie_that_is_not_written_is_warned_about() {
    let mut b = board();
    b.footprints.insert(
        id(40),
        Footprint {
            name: "TIE".into(),
            pads: Default::default(),
        },
    );
    b.components.insert(
        id(41),
        Component {
            refdes: "NT1".into(),
            value: "tie".into(),
            symbol: None,
            footprint: id(40),
            at: p(10.0, 5.0),
            rotation: Udeg::ZERO,
            side: Side::Top,
        },
    );
    b.set_tie_copper(
        id(40),
        vec![TieCopper {
            layer: id(TOP),
            points: vec![p(-0.5, 0.0), p(0.5, 0.0)],
            width: nm(300_000),
            filled: false,
        }],
    );
    let (out, _) = written(&b, &Ipc2581Settings::default());
    assert!(out.findings.iter().any(|f| f.code == LEFT_OUT
        && f.severity == Severity::Warning
        && f.detail.contains("net ties")));
}
