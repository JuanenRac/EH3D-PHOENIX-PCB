// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/tests/areas.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Cutouts and keep-outs of the board in the IPC-2581 file: an opening is a `Cutout` of the
//! profile, a route keep-out is a set of negative polarity after the pours of its layers, and the
//! other keep-outs add nothing. The board is 20 by 10 mm with one pour from x = 1 to 12 mm.

use eh3d_phoenix_board::{
    Board, Id, Keepout, KeepoutKind, KeepoutSide, Layer, LayerKind, Net, Zone,
};
use eh3d_phoenix_eagle::xml::{parse, Element, Limits};
use eh3d_phoenix_ipc2581::{export, Ipc2581Settings};
use eh3d_phoenix_model::{Nm, ObjectId, Point};

fn id(n: u16) -> Id {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

fn mm(x: i64, y: i64) -> Point {
    Point::from_nm(x * 1_000_000, y * 1_000_000).unwrap()
}

fn rect(x0: i64, y0: i64, x1: i64, y1: i64) -> Vec<Point> {
    vec![mm(x0, y0), mm(x1, y0), mm(x1, y1), mm(x0, y1)]
}

fn board() -> Board {
    let mut b = Board {
        name: "areas".into(),
        outline: rect(0, 0, 20, 10),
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
    b.zones.insert(
        id(30),
        Zone {
            net: id(7),
            layer: id(1),
            outline: rect(1, 1, 12, 9),
            clearance: Nm::new(200_000).unwrap(),
            cutouts: Vec::new(),
        },
    );
    b
}

fn step(b: &Board) -> Element {
    let out = export(b, &Ipc2581Settings::default()).unwrap();
    let root = parse(&out.xml, &Limits::default()).expect("the file is well formed XML");
    root.child("Ecad")
        .unwrap()
        .child("CadData")
        .unwrap()
        .child("Step")
        .unwrap()
        .clone()
}

/// The sets of negative polarity of the layer Top.
fn negative(step: &Element) -> Vec<&Element> {
    step.children_named("LayerFeature")
        .filter(|f| f.attr("layerRef") == Some("Top"))
        .flat_map(|f| f.children_named("Set"))
        .filter(|s| s.attr("polarity") == Some("NEGATIVE"))
        .collect()
}

/// The smallest x and y of the points of a ring.
fn lower_corner(ring: &Element) -> (f64, f64) {
    let least = |name: &str| {
        ring.children
            .iter()
            .filter_map(|p| p.attr(name))
            .map(|v| v.parse::<f64>().unwrap())
            .fold(f64::MAX, f64::min)
    };
    (least("x"), least("y"))
}

#[test]
fn an_opening_of_the_board_is_a_cutout_of_the_profile() {
    let mut b = board();
    b.outline_cutouts.push(rect(14, 3, 17, 7));
    let step = step(&b);
    let profile = step.child("Profile").unwrap();
    let cutouts: Vec<&Element> = profile.children_named("Cutout").collect();
    assert_eq!(cutouts.len(), 1);
    assert_eq!(lower_corner(cutouts[0]), (14.0, 3.0));
}

#[test]
fn a_route_keep_out_is_taken_out_of_the_pour_of_its_layer() {
    let mut b = board();
    b.keepouts.push(Keepout {
        kind: KeepoutKind::Route,
        side: KeepoutSide::Top,
        height: None,
        outline: rect(4, 3, 6, 7),
    });
    let step = step(&b);
    let sets = negative(&step);
    assert_eq!(sets.len(), 1);
    let polygon = sets[0]
        .child("Features")
        .unwrap()
        .child("Contour")
        .unwrap()
        .child("Polygon")
        .unwrap();
    assert_eq!(lower_corner(polygon), (4.0, 3.0));
}

#[test]
fn other_keep_outs_add_nothing() {
    for (kind, side) in [
        (KeepoutKind::Route, KeepoutSide::Bottom),
        (KeepoutKind::Via, KeepoutSide::All),
        (KeepoutKind::Place, KeepoutSide::All),
    ] {
        let mut b = board();
        b.keepouts.push(Keepout {
            kind,
            side,
            height: None,
            outline: rect(4, 3, 6, 7),
        });
        assert!(negative(&step(&b)).is_empty(), "{kind:?}");
    }
}
