// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/tests/zone_isolation.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The keep-away of a pour in the IPC-2581 file: after each pour a set of negative polarity takes
//! the tracks, vias and pads of other nets (grown by the clearance of the pour) and the holes that
//! are not plated out of it, as the Gerber files do (`eh3d-phoenix-export/tests/zone_priority.rs`).
//! The board is 20 by 10 mm; the pour `main` (id 30, net N1) runs from x = 2 to 18 mm and from
//! y = 1 to 9 mm on the layer Top, with a clearance of 0.2 mm.

use eh3d_phoenix_board::{
    Board, Component, DrillSlot, Footprint, Id, Layer, LayerKind, Net, Pad, PadCopper, PadNet,
    PadShape, Segment, Side, Track, Via, Zone,
};
use eh3d_phoenix_eagle::xml::{parse, Element, Limits};
use eh3d_phoenix_ipc2581::codes::ZONE_ISOLATION;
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

fn square(x0: f64, x1: f64) -> Vec<Point> {
    vec![p(x0, 1.0), p(x1, 1.0), p(x1, 9.0), p(x0, 9.0)]
}

const TOP: u32 = 1;
const BOTTOM: u32 = 2;
const N1: u32 = 7;
const N2: u32 = 8;

fn board() -> Board {
    let mut b = Board {
        name: "isolation".into(),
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
    b.zones.insert(
        id(30),
        Zone {
            net: id(N1),
            layer: id(TOP),
            outline: square(2.0, 18.0),
            clearance: nm(200_000),
            cutouts: Vec::new(),
        },
    );
    b
}

fn track(b: &mut Board, n: u32, net: u32, width_nm: i64, path: Vec<Segment>) {
    b.tracks.insert(
        id(n),
        Track {
            net: id(net),
            layer: id(TOP),
            width: nm(width_nm),
            path,
        },
    );
}

fn line(from: (f64, f64), to: (f64, f64)) -> Segment {
    Segment::Line {
        start: p(from.0, from.1),
        end: p(to.0, to.1),
    }
}

fn via(b: &mut Board, n: u32, net: u32, at: (f64, f64)) {
    b.vias.insert(
        id(n),
        Via {
            net: id(net),
            at: p(at.0, at.1),
            drill: nm(300_000),
            diameter: nm(600_000),
            from_layer: id(TOP),
            to_layer: id(BOTTOM),
        },
    );
}

/// A part with one pad of its own footprint, at `at` (the pad is at the origin of the footprint).
fn part(
    b: &mut Board,
    n: u32,
    shape: PadShape,
    at: (f64, f64),
    layers: &[u32],
    net: Option<u32>,
) -> Pad {
    let pad = Pad {
        number: "1".into(),
        shape,
        at: p(0.0, 0.0),
        rotation: Udeg::ZERO,
        drill: None,
        layers: layers.iter().map(|l| id(*l)).collect(),
        roundness: 0,
        plated: true,
        slot: None,
        margins: Default::default(),
        copper: None,
    };
    add_part(b, n, pad.clone(), at, net);
    pad
}

fn add_part(b: &mut Board, n: u32, pad: Pad, at: (f64, f64), net: Option<u32>) {
    let mut footprint = Footprint {
        name: format!("FP{n}"),
        pads: Default::default(),
    };
    footprint.pads.insert(id(200 + n), pad);
    b.footprints.insert(id(100 + n), footprint);
    b.components.insert(
        id(300 + n),
        Component {
            refdes: format!("U{n}"),
            value: String::new(),
            symbol: None,
            footprint: id(100 + n),
            at: p(at.0, at.1),
            rotation: Udeg::ZERO,
            side: Side::Top,
        },
    );
    if let Some(net) = net {
        b.pad_nets.push(PadNet {
            component: id(300 + n),
            pad: id(200 + n),
            net: id(net),
        });
        b.pad_nets.sort_by_key(PadNet::pad_ref);
    }
}

fn rect(w_um: i64, h_um: i64) -> PadShape {
    PadShape::Rect {
        width: nm(w_um * 1000),
        height: nm(h_um * 1000),
    }
}

/// An unplated hole of `drill_nm` at `at`, on the layers given, whatever its net.
fn hole(b: &mut Board, n: u32, drill_nm: i64, at: (f64, f64), layers: &[u32], net: Option<u32>) {
    let pad = Pad {
        number: "MH".into(),
        shape: PadShape::Circle {
            diameter: nm(drill_nm + 1_000_000),
        },
        at: p(0.0, 0.0),
        rotation: Udeg::ZERO,
        drill: Some(nm(drill_nm)),
        layers: layers.iter().map(|l| id(*l)).collect(),
        roundness: 0,
        plated: false,
        slot: None,
        margins: Default::default(),
        copper: None,
    };
    add_part(b, n, pad, at, net);
}

fn written(b: &Board, settings: &Ipc2581Settings) -> (Ipc2581, Element) {
    let out = export(b, settings).unwrap();
    let root = parse(&out.xml, &Limits::default()).expect("the file is well formed XML");
    (out, root)
}

fn go(b: &Board) -> (Ipc2581, Element) {
    written(b, &Ipc2581Settings::default())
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

fn top_sets(root: &Element) -> Vec<&Element> {
    layer_sets(root, "Top")
}

fn negative<'a>(sets: &[&'a Element]) -> Vec<&'a Element> {
    sets.iter()
        .copied()
        .filter(|s| s.attr("polarity") == Some("NEGATIVE"))
        .collect()
}

/// The widths of the polylines of a set.
fn widths(set: &Element) -> Vec<String> {
    set.children_named("Features")
        .filter_map(|f| f.child("Polyline"))
        .filter_map(|l| l.child("LineDesc"))
        .map(|d| d.attr("lineWidth").unwrap().to_owned())
        .collect()
}

/// The first primitive of each feature of a set that holds one: its name and its attributes.
fn primitives(set: &Element, name: &str) -> Vec<Vec<(String, String)>> {
    set.children_named("Features")
        .filter_map(|f| f.child(name))
        .map(|e| e.attrs.clone())
        .collect()
}

fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> &'a str {
    attrs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("no attribute {key}"))
}

fn isolation_count(out: &Ipc2581) -> Option<String> {
    out.findings
        .iter()
        .find(|f| f.code == ZONE_ISOLATION)
        .map(|f| f.detail.clone())
}

#[test]
fn a_track_of_another_net_is_kept_away_by_its_width_and_two_clearances() {
    let mut b = board();
    track(&mut b, 40, N2, 250_000, vec![line((5.0, 5.0), (10.0, 5.0))]);
    let (out, root) = go(&b);
    let sets = top_sets(&root);
    // the pour, what it keeps away from, and then the copper of the track, which stays
    assert_eq!(sets.len(), 3);
    assert_eq!(sets[0].attr("net"), Some("N1"));
    assert!(sets[0]
        .child("Features")
        .unwrap()
        .child("Contour")
        .is_some());
    assert_eq!(sets[1].attr("polarity"), Some("NEGATIVE"));
    assert!(sets[1].attr("net").is_none());
    assert_eq!(widths(sets[1]), vec!["0.65"]);
    assert_eq!(sets[2].attr("net"), Some("N2"));
    assert!(sets[2].attr("polarity").is_none());
    assert_eq!(widths(sets[2]), vec!["0.25"]);
    assert_eq!(isolation_count(&out).as_deref(), Some("1 keep-away(s)"));
}

#[test]
fn the_copper_of_the_net_of_the_pour_is_joined_to_it() {
    let mut b = board();
    track(&mut b, 40, N1, 250_000, vec![line((5.0, 5.0), (10.0, 5.0))]);
    via(&mut b, 41, N1, (12.0, 5.0));
    part(&mut b, 1, rect(800, 600), (14.0, 5.0), &[TOP], Some(N1));
    let (out, root) = go(&b);
    let sets = top_sets(&root);
    // one set of the net: the pour, the track, the via and the pad
    assert_eq!(sets.len(), 1);
    assert!(negative(&sets).is_empty());
    assert_eq!(isolation_count(&out), None);
}

#[test]
fn only_what_reaches_the_pour_is_kept_away() {
    // a track 1.5 mm from the edge of the pour (x = 18) is further than half its width plus the
    // clearance (0.325 mm); one 0.3 mm from it is not
    let mut far = board();
    track(
        &mut far,
        40,
        N2,
        250_000,
        vec![line((19.5, 2.0), (19.5, 8.0))],
    );
    let (out, root) = go(&far);
    assert_eq!(top_sets(&root).len(), 2);
    assert!(negative(&top_sets(&root)).is_empty());
    assert_eq!(isolation_count(&out), None);
    let mut near = board();
    track(
        &mut near,
        40,
        N2,
        250_000,
        vec![line((18.3, 2.0), (18.3, 8.0))],
    );
    let (_, root) = go(&near);
    assert_eq!(negative(&top_sets(&root)).len(), 1);
    // a track that crosses the pour with both ends outside it is kept away as well
    let mut across = board();
    track(
        &mut across,
        40,
        N2,
        250_000,
        vec![line((1.0, 5.0), (19.0, 5.0))],
    );
    let (_, root) = go(&across);
    assert_eq!(negative(&top_sets(&root)).len(), 1);
}

#[test]
fn a_clearance_of_zero_still_takes_the_other_net_out_at_its_own_size() {
    let mut b = board();
    b.zones.get_mut(&id(30)).unwrap().clearance = nm(0);
    track(&mut b, 40, N2, 250_000, vec![line((5.0, 5.0), (10.0, 5.0))]);
    via(&mut b, 41, N2, (12.0, 5.0));
    let (out, root) = go(&b);
    let sets = top_sets(&root);
    let keep = negative(&sets);
    assert_eq!(keep.len(), 1);
    assert_eq!(widths(keep[0]), vec!["0.25"]);
    let circles = primitives(keep[0], "Circle");
    assert_eq!(circles.len(), 1);
    assert_eq!(attr(&circles[0], "diameter"), "0.6");
    assert_eq!(isolation_count(&out).as_deref(), Some("2 keep-away(s)"));
    // a negative clearance is the same as zero
    b.zones.get_mut(&id(30)).unwrap().clearance = nm(-100_000);
    let (_, root) = go(&b);
    assert_eq!(widths(negative(&top_sets(&root))[0]), vec!["0.25"]);
}

#[test]
fn a_via_is_kept_away_on_the_layers_it_is_on_and_not_on_the_others() {
    let mut b = board();
    via(&mut b, 41, N2, (10.0, 5.0));
    let (_, root) = go(&b);
    let sets = top_sets(&root);
    let keep = negative(&sets);
    assert_eq!(keep.len(), 1);
    let circles = primitives(keep[0], "Circle");
    // 0.6 mm and two clearances of 0.2 mm
    assert_eq!(attr(&circles[0], "diameter"), "1");
    let at = keep[0]
        .child("Features")
        .unwrap()
        .child("Location")
        .unwrap();
    assert_eq!((at.attr("x"), at.attr("y")), (Some("10"), Some("5")));
    // the pour on the bottom layer keeps the same via away, and a layer without a pour holds none
    let mut both = board();
    both.zones.get_mut(&id(30)).unwrap().layer = id(BOTTOM);
    via(&mut both, 41, N2, (10.0, 5.0));
    let (_, root) = go(&both);
    assert_eq!(negative(&layer_sets(&root, "Bottom")).len(), 1);
    assert!(negative(&top_sets(&root)).is_empty());
    // a via on the net of the pour is not kept away
    let mut same = board();
    via(&mut same, 41, N1, (10.0, 5.0));
    assert!(negative(&top_sets(&go(&same).1)).is_empty());
}

#[test]
fn a_pad_of_another_net_or_of_none_is_kept_away_in_its_own_shape_grown() {
    let mut b = board();
    part(&mut b, 1, rect(800, 600), (6.0, 5.0), &[TOP], Some(N2));
    part(&mut b, 2, rect(800, 600), (10.0, 5.0), &[TOP], None);
    part(
        &mut b,
        3,
        PadShape::Circle {
            diameter: nm(1_600_000),
        },
        (14.0, 5.0),
        &[TOP, BOTTOM],
        Some(N2),
    );
    let (out, root) = go(&b);
    let sets = top_sets(&root);
    let keep = negative(&sets);
    assert_eq!(keep.len(), 1);
    let rects = primitives(keep[0], "RectCenter");
    assert_eq!(rects.len(), 2);
    for r in &rects {
        assert_eq!((attr(r, "width"), attr(r, "height")), ("1.2", "1"));
    }
    let circles = primitives(keep[0], "Circle");
    assert_eq!(circles.len(), 1);
    assert_eq!(attr(&circles[0], "diameter"), "2");
    assert_eq!(isolation_count(&out).as_deref(), Some("3 keep-away(s)"));
    // the pads themselves are written after, as positive copper
    assert!(sets
        .iter()
        .skip(2)
        .all(|s| s.attr("polarity").is_none() && s.children_named("Pad").count() > 0));
}

#[test]
fn a_pad_on_the_other_side_is_not_kept_away_on_this_layer() {
    let mut b = board();
    part(&mut b, 1, rect(800, 600), (6.0, 5.0), &[BOTTOM], Some(N2));
    let (out, root) = go(&b);
    assert!(negative(&top_sets(&root)).is_empty());
    assert_eq!(isolation_count(&out), None);
}

#[test]
fn a_pad_that_is_turned_keeps_its_turn() {
    let mut b = board();
    let mut pad = part(&mut b, 1, rect(1000, 500), (10.0, 5.0), &[TOP], Some(N2));
    pad.rotation = Udeg::new(30_000_000).unwrap();
    b.footprints
        .get_mut(&id(101))
        .unwrap()
        .pads
        .insert(id(201), pad);
    let (_, root) = go(&b);
    let sets = top_sets(&root);
    let feature = negative(&sets)[0].child("Features").unwrap();
    let turn = feature.child("Xform").unwrap();
    assert_eq!(turn.attr("rotation"), Some("30"));
    let r = feature.child("RectCenter").unwrap();
    assert_eq!(
        (r.attr("width"), r.attr("height")),
        (Some("1.4"), Some("0.9"))
    );
    // a pad that is not turned has no Xform
    let mut flat = board();
    part(&mut flat, 1, rect(1000, 500), (10.0, 5.0), &[TOP], Some(N2));
    let (_, root) = go(&flat);
    let sets = top_sets(&root);
    assert!(negative(&sets)[0]
        .child("Features")
        .unwrap()
        .child("Xform")
        .is_none());
}

#[test]
fn a_hole_that_is_not_plated_is_kept_away_whatever_its_net_and_its_layers() {
    let mut b = board();
    // on the layers of the bottom only, on the net of the pour, and with no net
    hole(&mut b, 1, 3_000_000, (6.0, 5.0), &[BOTTOM], Some(N1));
    hole(&mut b, 2, 2_000_000, (12.0, 5.0), &[TOP], None);
    let (out, root) = go(&b);
    let sets = top_sets(&root);
    let keep = negative(&sets);
    assert_eq!(keep.len(), 1);
    let mut diameters: Vec<String> = primitives(keep[0], "Circle")
        .iter()
        .map(|c| attr(c, "diameter").to_owned())
        .collect();
    diameters.sort();
    // the drill and two clearances: 3.4 mm and 2.4 mm
    assert_eq!(diameters, vec!["2.4", "3.4"]);
    assert_eq!(isolation_count(&out).as_deref(), Some("2 keep-away(s)"));
    // a hole outside the pour is not kept away
    let mut outside = board();
    hole(&mut outside, 1, 1_000_000, (19.5, 5.0), &[TOP], None);
    assert!(negative(&top_sets(&go(&outside).1)).is_empty());
}

#[test]
fn the_slot_of_a_hole_that_is_not_plated_is_kept_away_as_long_as_the_slot() {
    let mut b = board();
    hole(&mut b, 1, 1_000_000, (10.0, 5.0), &[TOP], None);
    let pad = {
        let mut pad = b.footprints[&id(101)].pads[&id(201)].clone();
        pad.slot = Some(DrillSlot {
            length: nm(4_000_000),
            upright: false,
        });
        pad
    };
    b.footprints
        .get_mut(&id(101))
        .unwrap()
        .pads
        .insert(id(201), pad);
    let (_, root) = go(&b);
    let sets = top_sets(&root);
    let circles = primitives(negative(&sets)[0], "Circle");
    assert_eq!(attr(&circles[0], "diameter"), "4.4");
}

#[test]
fn a_track_with_an_arc_is_kept_away_with_its_arc() {
    let mut b = board();
    // a quarter arc from (16, 5) to (17, 6) that stays inside the pour
    track(
        &mut b,
        40,
        N2,
        250_000,
        vec![Segment::Arc {
            start: p(16.0, 5.0),
            end: p(17.0, 6.0),
            sweep: Udeg::new(90_000_000).unwrap(),
        }],
    );
    let (_, root) = go(&b);
    let sets = top_sets(&root);
    let keep = negative(&sets);
    assert_eq!(keep.len(), 1);
    let line = keep[0]
        .child("Features")
        .unwrap()
        .child("Polyline")
        .unwrap();
    assert!(line.child("PolyStepCurve").is_some());
    assert_eq!(widths(keep[0]), vec!["0.65"]);
    // the same arc beyond the edge of the pour, further than its keep-away, is not written
    let mut far = board();
    track(
        &mut far,
        40,
        N2,
        250_000,
        vec![Segment::Arc {
            start: p(19.0, 5.0),
            end: p(19.5, 5.5),
            sweep: Udeg::new(90_000_000).unwrap(),
        }],
    );
    assert!(negative(&top_sets(&go(&far).1)).is_empty());
}

#[test]
fn the_tracks_are_not_kept_away_when_the_file_has_none() {
    let mut b = board();
    track(&mut b, 40, N2, 250_000, vec![line((5.0, 5.0), (10.0, 5.0))]);
    via(&mut b, 41, N2, (12.0, 5.0));
    let settings = Ipc2581Settings {
        include_tracks: false,
        ..Ipc2581Settings::default()
    };
    let (out, root) = written(&b, &settings);
    let sets = top_sets(&root);
    let keep = negative(&sets);
    assert_eq!(keep.len(), 1);
    assert!(widths(keep[0]).is_empty());
    assert_eq!(primitives(keep[0], "Circle").len(), 1);
    assert_eq!(isolation_count(&out).as_deref(), Some("1 keep-away(s)"));
}

#[test]
fn no_zones_in_the_file_no_keep_away() {
    let mut b = board();
    track(&mut b, 40, N2, 250_000, vec![line((5.0, 5.0), (10.0, 5.0))]);
    let settings = Ipc2581Settings {
        include_zones: false,
        ..Ipc2581Settings::default()
    };
    let (out, root) = written(&b, &settings);
    assert!(negative(&top_sets(&root)).is_empty());
    assert_eq!(isolation_count(&out), None);
}

#[test]
fn the_pour_the_keep_away_and_the_cut_back_come_in_the_order_of_the_priority() {
    // the pour `low` (N1, 1 to 12 mm) and the pour `high` (N2, 8 to 19 mm) lie over each other and
    // `high` wins; a via of N2 lies in `low` only and a pad of N1 in `high` only
    let mut b = board();
    b.zones.get_mut(&id(30)).unwrap().outline = square(1.0, 12.0);
    b.zones.insert(
        id(34),
        Zone {
            net: id(N2),
            layer: id(TOP),
            outline: square(8.0, 19.0),
            clearance: nm(200_000),
            cutouts: Vec::new(),
        },
    );
    b.set_zone_priority(id(34), 1);
    via(&mut b, 41, N2, (4.0, 5.0));
    part(&mut b, 1, rect(800, 600), (16.0, 5.0), &[TOP], Some(N1));
    let (out, root) = go(&b);
    let sets = top_sets(&root);
    // low, its cut back, its keep-away, high, its keep-away, then the copper
    assert_eq!(sets[0].attr("net"), Some("N1"));
    assert_eq!(sets[1].attr("polarity"), Some("NEGATIVE"));
    assert!(sets[1]
        .child("Features")
        .unwrap()
        .child("Contour")
        .is_some());
    assert_eq!(sets[2].attr("polarity"), Some("NEGATIVE"));
    assert_eq!(primitives(sets[2], "Circle").len(), 1);
    assert_eq!(sets[3].attr("net"), Some("N2"));
    assert!(sets[3].attr("polarity").is_none());
    assert_eq!(sets[4].attr("polarity"), Some("NEGATIVE"));
    assert_eq!(primitives(sets[4], "RectCenter").len(), 1);
    assert!(sets[5..].iter().all(|s| s.attr("polarity").is_none()));
    assert_eq!(isolation_count(&out).as_deref(), Some("2 keep-away(s)"));
}

#[test]
fn a_pad_inside_the_cutout_of_the_pour_is_still_kept_away_and_the_file_is_the_same_each_time() {
    let mut b = board();
    b.zones.get_mut(&id(30)).unwrap().cutouts =
        vec![vec![p(8.0, 3.0), p(12.0, 3.0), p(12.0, 7.0), p(8.0, 7.0)]];
    part(&mut b, 1, rect(800, 600), (10.0, 5.0), &[TOP], Some(N2));
    let (first, root) = go(&b);
    // the keep-away is harmless where the copper is already gone, and always the same
    assert_eq!(negative(&top_sets(&root)).len(), 1);
    assert_eq!(first.xml, go(&b).0.xml);
}

#[test]
fn the_keep_away_set_is_written_as_the_schema_describes_a_set() {
    let mut b = board();
    track(&mut b, 40, N2, 250_000, vec![line((5.0, 5.0), (10.0, 5.0))]);
    via(&mut b, 41, N2, (12.0, 5.0));
    part(&mut b, 1, rect(800, 600), (14.0, 5.0), &[TOP], Some(N2));
    let (out, root) = go(&b);
    let sets = top_sets(&root);
    let keep = negative(&sets);
    assert_eq!(keep.len(), 1);
    // a Set holds Features; a Features holds an optional Xform, then Locations, then one shape
    for feature in keep[0].children.iter() {
        assert_eq!(feature.name, "Features");
        let names: Vec<&str> = feature.children.iter().map(|c| c.name.as_str()).collect();
        let shape = names.last().copied().unwrap();
        assert!(
            ["Polyline", "Circle", "RectCenter"].contains(&shape),
            "{names:?}"
        );
        if let Some(i) = names.iter().position(|n| *n == "Xform") {
            assert_eq!(i, 0, "{names:?}");
        }
    }
    assert!(out.xml.contains("polarity=\"NEGATIVE\""));
}

#[test]
fn a_pad_with_its_own_outline_is_kept_away_by_that_outline() {
    let mut b = board();
    // 1 by 1 mm with its copper 0.5 mm to the right of the position of the pad
    let pad = Pad {
        number: "1".into(),
        shape: rect(1000, 1000),
        at: p(0.0, 0.0),
        rotation: Udeg::ZERO,
        drill: None,
        layers: vec![id(TOP)],
        roundness: 0,
        plated: true,
        slot: None,
        margins: Default::default(),
        copper: Some(PadCopper {
            form: None,
            offset: Some(p(0.5, 0.0)),
        }),
    };
    add_part(&mut b, 50, pad, (8.0, 5.0), Some(N2));
    let (_, root) = go(&b);
    let sets = top_sets(&root);
    let holes = negative(&sets);
    assert_eq!(holes.len(), 1);
    let contour = holes[0]
        .children_named("Features")
        .find_map(|f| f.child("Contour"))
        .expect("the outline of the pad, not a plain rectangle");
    let polygon = contour.child("Polygon").unwrap();
    let xs: Vec<f64> = polygon
        .children
        .iter()
        .map(|c| c.attr("x").unwrap().parse().unwrap())
        .collect();
    let low = xs.iter().copied().fold(f64::MAX, f64::min);
    let high = xs.iter().copied().fold(f64::MIN, f64::max);
    // from 0 to 1 mm, and the clearance of 0.2 mm on each side
    assert!((low + 0.2).abs() < 1e-6, "{low}");
    assert!((high - 1.2).abs() < 1e-6, "{high}");
}
