// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/tests/zone_priority.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Pours of different nets that lie over each other in the Gerber files: the pour of the higher
//! priority keeps its copper and the other is cut back from it with its clearance, pours of one net
//! are written together, and two pours of different nets with the same priority stop the export.
//! The board is 20 by 10 mm; the numbers are worked out in the comments.

use eh3d_parser_gerber::{Aperture, Operation, Polarity};
use eh3d_phoenix_board::{Board, Id, Layer, LayerKind, Net, Zone};
use eh3d_phoenix_export::{build, verify, ExportError, FabSet, FileRole, Profile};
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

/// Two copper layers (1 top, 2 bottom) and an outline layer (6). The pour `low` (id 30, net N1)
/// runs from x = 1 to 12 mm and the pour `high` (id 34, net N2) from x = 8 to 19 mm, so that they
/// lie over each other from 8 to 12 mm. Both keep 0.2 mm from other copper.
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

fn layer_text(set: &FabSet, layer: Id) -> &str {
    set.files
        .iter()
        .find(|f| matches!(f.role, FileRole::Layer { layer: l, .. } if l == layer))
        .unwrap_or_else(|| panic!("no file for the layer"))
        .text()
}

fn codes_of(set: &FabSet) -> Vec<String> {
    set.diagnostics
        .iter()
        .filter_map(|d| d.code.as_ref().map(|c| c.to_string()))
        .collect()
}

/// The leftmost corner of each region drawn with dark polarity, in the order of the file.
fn dark_region_lefts(text: &str) -> Vec<f64> {
    let (mut out, mut clear, mut region) = (Vec::new(), false, false);
    let mut left = f64::MAX;
    for command in &eh3d_parser_gerber::parse(text).commands {
        match &command.op {
            Operation::Polarity(p) => clear = matches!(p, Polarity::Clear),
            Operation::RegionStart => {
                region = true;
                left = f64::MAX;
            }
            Operation::RegionEnd => {
                region = false;
                if !clear {
                    out.push(left);
                }
            }
            Operation::Line { to, .. } if region => left = left.min(to.x),
            _ => {}
        }
    }
    out
}

/// The corners of the regions drawn with clear polarity.
fn clear_region_points(text: &str) -> Vec<(f64, f64)> {
    let (mut out, mut clear, mut region) = (Vec::new(), false, false);
    for command in &eh3d_parser_gerber::parse(text).commands {
        match &command.op {
            Operation::Polarity(p) => clear = matches!(p, Polarity::Clear),
            Operation::RegionStart => region = true,
            Operation::RegionEnd => region = false,
            Operation::Line { to, .. } if clear && region => out.push((to.x, to.y)),
            _ => {}
        }
    }
    out
}

/// The number of lines and arcs drawn with clear polarity outside the regions.
fn clear_strokes(text: &str) -> usize {
    let (mut strokes, mut clear, mut region) = (0, false, false);
    for command in &eh3d_parser_gerber::parse(text).commands {
        match &command.op {
            Operation::Polarity(p) => clear = matches!(p, Polarity::Clear),
            Operation::RegionStart => region = true,
            Operation::RegionEnd => region = false,
            Operation::Line { .. } | Operation::Arc { .. } if clear && !region => strokes += 1,
            _ => {}
        }
    }
    strokes
}

fn has_pen(text: &str, diameter: f64) -> bool {
    eh3d_parser_gerber::parse(text)
        .apertures
        .values()
        .any(|a| matches!(a, Aperture::Circle { diameter: d, .. } if (*d - diameter).abs() < 1e-9))
}

#[test]
fn pours_of_one_net_over_each_other_are_written_together() {
    let mut b = board();
    b.zones.get_mut(&id(34)).unwrap().net = id(7);
    let set = build(&b, &Profile::default()).unwrap();
    let text = layer_text(&set, id(1));
    assert!(eh3d_parser_gerber::parse(text).is_clean());
    // two regions of dark polarity, nothing cleared and no word about priorities
    assert_eq!(dark_region_lefts(text), vec![1.0, 8.0]);
    assert!(clear_region_points(text).is_empty());
    assert_eq!(clear_strokes(text), 0);
    let codes = codes_of(&set);
    for code in ["PHOENIX-EXPORT-023", "PHOENIX-EXPORT-024"] {
        assert!(!codes.iter().any(|c| c == code), "{code}");
    }
    assert!(verify(&b, &Profile::default(), &set).is_empty());
}

#[test]
fn pours_of_different_nets_with_one_priority_stop_the_export() {
    let b = board();
    let error = build(&b, &Profile::default()).unwrap_err();
    assert!(matches!(error, ExportError::ZonesOverlap { .. }));
    assert_eq!(error.code(), "PHOENIX-EXPORT-023");
    let text = error.to_string();
    assert!(text.contains("Top"), "{text}");
    assert!(text.contains("different nets"), "{text}");
    assert!(text.contains("priorities"), "{text}");
    // the same when both have a priority, as long as it is the same one
    let mut same = board();
    same.set_zone_priority(id(30), 3);
    same.set_zone_priority(id(34), 3);
    assert!(build(&same, &Profile::default()).is_err());
}

#[test]
fn the_pour_of_the_higher_priority_is_not_joined_to_the_other() {
    let mut b = board();
    b.set_zone_priority(id(34), 1);
    let set = build(&b, &Profile::default()).unwrap();
    let text = layer_text(&set, id(1));
    assert!(eh3d_parser_gerber::parse(text).is_clean());
    // the pour of the lower priority first, then the other: the whole outline of the other (from
    // 8 to 19 mm) is cleared out of the first before it is drawn
    assert_eq!(dark_region_lefts(text), vec![1.0, 8.0]);
    let points = clear_region_points(text);
    assert!(!points.is_empty());
    assert!(points.iter().any(|(x, _)| (x - 8.0).abs() < 1e-6));
    // with a keep-away of 0.2 mm each side of its edge, as a line of 0.4 mm along each edge
    assert!(clear_strokes(text) >= 4);
    assert!(has_pen(text, 0.4));
    let codes = codes_of(&set);
    assert!(codes.iter().any(|c| c == "PHOENIX-EXPORT-024"));
    assert!(!codes.iter().any(|c| c == "PHOENIX-EXPORT-023"));
    assert!(!codes.iter().any(|c| c == "PHOENIX-EXPORT-025"));
    assert!(verify(&b, &Profile::default(), &set).is_empty());
}

#[test]
fn the_priority_decides_and_the_order_of_the_ids_does_not() {
    // now the pour with the smaller id wins: the other is drawn first although its id is larger
    let mut b = board();
    b.set_zone_priority(id(30), 2);
    let set = build(&b, &Profile::default()).unwrap();
    let text = layer_text(&set, id(1));
    assert_eq!(dark_region_lefts(text), vec![8.0, 1.0]);
    // what is cleared out of the pour that starts at 8 mm is the outline of the one from 1 to 12
    let points = clear_region_points(text);
    assert!(points.iter().any(|(x, _)| (x - 1.0).abs() < 1e-6));
    assert!(points.iter().any(|(x, _)| (x - 12.0).abs() < 1e-6));
    assert!(verify(&b, &Profile::default(), &set).is_empty());
    // a rank of EAGLE is a negative priority: rank 2 (-1) loses against rank 1 (0)
    let mut ranked = board();
    ranked.set_zone_priority(id(30), -1);
    let set = build(&ranked, &Profile::default()).unwrap();
    assert_eq!(dark_region_lefts(layer_text(&set, id(1))), vec![1.0, 8.0]);
}

#[test]
fn the_larger_of_the_two_clearances_is_kept() {
    let mut b = board();
    b.set_zone_priority(id(34), 1);
    // the pour that wins asks for 0.3 mm: a line of 0.6 mm along its edge
    b.zones.get_mut(&id(34)).unwrap().clearance = Nm::new(300_000).unwrap();
    let set = build(&b, &Profile::default()).unwrap();
    assert!(has_pen(layer_text(&set, id(1)), 0.6));
    // the pour that loses asks for more: its own
    let mut b = board();
    b.set_zone_priority(id(34), 1);
    b.zones.get_mut(&id(30)).unwrap().clearance = Nm::new(500_000).unwrap();
    let set = build(&b, &Profile::default()).unwrap();
    assert!(has_pen(layer_text(&set, id(1)), 1.0));
}

#[test]
fn pours_that_do_not_lie_over_each_other_are_left_as_they_are() {
    let mut b = board();
    b.zones.get_mut(&id(34)).unwrap().outline = square(14, 19);
    b.set_zone_priority(id(34), 1);
    let set = build(&b, &Profile::default()).unwrap();
    let text = layer_text(&set, id(1));
    assert_eq!(dark_region_lefts(text), vec![1.0, 14.0]);
    assert!(clear_region_points(text).is_empty());
    assert_eq!(clear_strokes(text), 0);
    assert!(!codes_of(&set).iter().any(|c| c == "PHOENIX-EXPORT-024"));
    // and with the same priority they need none
    b.set_zone_priority(id(34), 0);
    assert!(build(&b, &Profile::default()).is_ok());
}

#[test]
fn a_pour_inside_the_cutout_of_another_needs_no_priority() {
    let mut b = board();
    b.zones.get_mut(&id(30)).unwrap().cutouts =
        vec![vec![mm(3, 3), mm(11, 3), mm(11, 7), mm(3, 7)]];
    let inner = b.zones.get_mut(&id(34)).unwrap();
    inner.outline = vec![mm(5, 4), mm(9, 4), mm(9, 6), mm(5, 6)];
    let set = build(&b, &Profile::default()).unwrap();
    // the larger pour first, so that its hole takes nothing from the small one
    assert_eq!(dark_region_lefts(layer_text(&set, id(1))), vec![1.0, 5.0]);
    assert!(!codes_of(&set).iter().any(|c| c == "PHOENIX-EXPORT-024"));
}

#[test]
fn a_pour_that_spans_the_arms_of_a_cutout_stops_the_export() {
    // the hole is shaped as a U and every corner of the other pour is in one of its arms, but its
    // long sides cross the copper between them: the two nets would be one
    let mut b = board();
    b.zones.get_mut(&id(30)).unwrap().cutouts = vec![vec![
        mm(3, 2),
        mm(11, 2),
        mm(11, 8),
        mm(8, 8),
        mm(8, 4),
        mm(6, 4),
        mm(6, 8),
        mm(3, 8),
    ]];
    let inner = b.zones.get_mut(&id(34)).unwrap();
    inner.outline = vec![mm(4, 5), mm(10, 5), mm(10, 7), mm(4, 7)];
    let error = build(&b, &Profile::default()).unwrap_err();
    assert_eq!(error.code(), "PHOENIX-EXPORT-023");
}

#[test]
fn a_cutout_of_the_pour_that_wins_is_said_not_to_be_given_back() {
    let mut b = board();
    b.set_zone_priority(id(34), 1);
    // a hole of the pour that wins that reaches into the part that lies over the other
    b.zones.get_mut(&id(34)).unwrap().cutouts =
        vec![vec![mm(9, 3), mm(11, 3), mm(11, 7), mm(9, 7)]];
    let set = build(&b, &Profile::default()).unwrap();
    assert!(codes_of(&set).iter().any(|c| c == "PHOENIX-EXPORT-025"));
    // the pours are still not joined: both outlines are cleared out of the first
    assert!(clear_region_points(layer_text(&set, id(1))).len() >= 4);
}

#[test]
fn pours_on_different_layers_do_not_fight() {
    let mut b = board();
    b.zones.get_mut(&id(34)).unwrap().layer = id(2);
    let set = build(&b, &Profile::default()).unwrap();
    assert_eq!(dark_region_lefts(layer_text(&set, id(1))), vec![1.0]);
    assert_eq!(dark_region_lefts(layer_text(&set, id(2))), vec![8.0]);
}

#[test]
fn the_export_is_the_same_each_time() {
    let mut b = board();
    b.set_zone_priority(id(34), 1);
    let first = build(&b, &Profile::default()).unwrap();
    let second = build(&b, &Profile::default()).unwrap();
    assert_eq!(layer_text(&first, id(1)), layer_text(&second, id(1)));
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
    let set = build(&b, &Profile::default()).unwrap();
    let text = layer_text(&set, id(1));
    assert!(eh3d_parser_gerber::parse(text).is_clean());
    let lefts = dark_region_lefts(text);
    assert!(lefts.len() == 2 && (lefts[0] - 1.0).abs() < 1e-9 && (lefts[1] - 12.1).abs() < 1e-6);
    // the outline of the pour that wins and a line of 0.4 mm along its edge are cleared
    assert!(clear_region_points(text)
        .iter()
        .any(|(x, _)| (x - 12.1).abs() < 1e-6));
    assert!(has_pen(text, 0.4));
    let codes = codes_of(&set);
    assert!(codes.iter().any(|c| c == "PHOENIX-EXPORT-024"));
    assert!(!codes.iter().any(|c| c == "PHOENIX-EXPORT-023"));
    assert!(!codes.iter().any(|c| c == "PHOENIX-EXPORT-026"));
    assert!(verify(&b, &Profile::default(), &set).is_empty());
    // the larger of the two clearances decides how near is too near
    let mut b = board();
    b.zones.get_mut(&id(34)).unwrap().outline = strip(124, 190);
    b.set_zone_priority(id(34), 1);
    let set = build(&b, &Profile::default()).unwrap();
    assert!(!codes_of(&set).iter().any(|c| c == "PHOENIX-EXPORT-024"));
    b.zones.get_mut(&id(30)).unwrap().clearance = Nm::new(500_000).unwrap();
    let set = build(&b, &Profile::default()).unwrap();
    assert!(codes_of(&set).iter().any(|c| c == "PHOENIX-EXPORT-024"));
    assert!(has_pen(layer_text(&set, id(1)), 1.0));
}

#[test]
fn a_pour_at_the_clearance_or_farther_is_left_as_it_is() {
    for start in [122, 123, 150] {
        let mut b = board();
        b.zones.get_mut(&id(34)).unwrap().outline = strip(start, 190);
        b.set_zone_priority(id(34), 1);
        let set = build(&b, &Profile::default()).unwrap();
        let text = layer_text(&set, id(1));
        assert!(clear_region_points(text).is_empty(), "{start}");
        assert_eq!(clear_strokes(text), 0, "{start}");
        let codes = codes_of(&set);
        assert!(!codes.iter().any(|c| c == "PHOENIX-EXPORT-024"), "{start}");
        assert!(!codes.iter().any(|c| c == "PHOENIX-EXPORT-026"), "{start}");
    }
}

#[test]
fn pours_closer_than_the_clearance_with_one_priority_are_said_not_stopped() {
    let mut b = board();
    b.zones.get_mut(&id(34)).unwrap().outline = strip(121, 190);
    let set = build(&b, &Profile::default()).unwrap();
    let text = layer_text(&set, id(1));
    // neither can give way: both are written as they are, and the export says so
    let lefts = dark_region_lefts(text);
    assert!(lefts.len() == 2 && (lefts[0] - 1.0).abs() < 1e-9 && (lefts[1] - 12.1).abs() < 1e-6);
    assert!(clear_region_points(text).is_empty());
    let codes = codes_of(&set);
    assert!(codes.iter().any(|c| c == "PHOENIX-EXPORT-026"));
    assert!(!codes.iter().any(|c| c == "PHOENIX-EXPORT-023"));
    // of one net they are one pour as far as the files go, and there is nothing to say
    b.zones.get_mut(&id(34)).unwrap().net = id(7);
    let set = build(&b, &Profile::default()).unwrap();
    assert!(!codes_of(&set).iter().any(|c| c == "PHOENIX-EXPORT-026"));
}

#[test]
fn a_pour_with_no_clearance_still_keeps_off_the_copper_of_other_nets() {
    use eh3d_phoenix_board::{Segment, Track};
    // one pour of N1 (from 1 to 12 mm) with no clearance, and a track of N2 across it
    let mut b = board();
    b.zones.remove(&id(34));
    b.zones.get_mut(&id(30)).unwrap().clearance = Nm::new(0).unwrap();
    b.tracks.insert(
        id(40),
        Track {
            net: id(8),
            layer: id(1),
            width: Nm::new(250_000).unwrap(),
            path: vec![Segment::Line {
                start: mm(3, 5),
                end: mm(6, 5),
            }],
        },
    );
    let set = build(&b, &Profile::default()).unwrap();
    let text = layer_text(&set, id(1));
    assert!(eh3d_parser_gerber::parse(text).is_clean());
    // the track is cut out of the pour at its own width of 0.25 mm
    assert!(clear_strokes(text) >= 1);
    assert!(has_pen(text, 0.25));
    // a track of the net of the pour is not cut out of it
    b.tracks.get_mut(&id(40)).unwrap().net = id(7);
    let set = build(&b, &Profile::default()).unwrap();
    assert_eq!(clear_strokes(layer_text(&set, id(1))), 0);
}
