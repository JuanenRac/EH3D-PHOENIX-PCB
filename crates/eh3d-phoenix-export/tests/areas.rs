// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/tests/areas.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Cutouts and keep-outs of the board in the Gerber files: a route keep-out is cleared out of the
//! pours of its layers, the other keep-outs clear nothing, and an opening is a contour of the
//! outline file. The board is 20 by 10 mm with one pour from x = 1 to 12 mm on the top layer.

use eh3d_parser_gerber::{Operation, Polarity};
use eh3d_phoenix_board::{
    Board, Id, Keepout, KeepoutKind, KeepoutSide, Layer, LayerKind, Net, Zone,
};
use eh3d_phoenix_export::{build, verify, FabSet, FileRole, Profile};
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

fn keepout(kind: KeepoutKind, side: KeepoutSide, outline: Vec<Point>) -> Keepout {
    Keepout {
        kind,
        side,
        height: None,
        outline,
    }
}

fn layer_text(set: &FabSet, layer: Id) -> &str {
    set.files
        .iter()
        .find(|f| matches!(f.role, FileRole::Layer { layer: l, .. } if l == layer))
        .unwrap_or_else(|| panic!("no file for the layer"))
        .text()
}

/// The ends of the lines drawn, each with whether it is of a region and of clear polarity.
fn line_ends(text: &str) -> Vec<(f64, f64, bool, bool)> {
    let (mut out, mut clear, mut region) = (Vec::new(), false, false);
    for command in &eh3d_parser_gerber::parse(text).commands {
        match &command.op {
            Operation::Polarity(p) => clear = matches!(p, Polarity::Clear),
            Operation::RegionStart => region = true,
            Operation::RegionEnd => region = false,
            Operation::Line { to, .. } => out.push((to.x, to.y, region, clear)),
            _ => {}
        }
    }
    out
}

/// The corners of the regions drawn with clear polarity.
fn cleared(text: &str) -> Vec<(f64, f64)> {
    line_ends(text)
        .into_iter()
        .filter(|(_, _, region, clear)| *region && *clear)
        .map(|(x, y, _, _)| (x, y))
        .collect()
}

fn has_point(points: &[(f64, f64)], x: f64, y: f64) -> bool {
    points
        .iter()
        .any(|(a, b)| (a - x).abs() < 1e-6 && (b - y).abs() < 1e-6)
}

#[test]
fn a_route_keep_out_is_cleared_out_of_the_pour_of_its_layer() {
    let mut b = board();
    b.keepouts.push(keepout(
        KeepoutKind::Route,
        KeepoutSide::Top,
        rect(4, 3, 6, 7),
    ));
    let set = build(&b, &Profile::default()).unwrap();
    let text = layer_text(&set, id(1));
    assert!(eh3d_parser_gerber::parse(text).is_clean());
    let points = cleared(text);
    for (x, y) in [(4.0, 3.0), (6.0, 3.0), (6.0, 7.0), (4.0, 7.0)] {
        assert!(has_point(&points, x, y), "{points:?}");
    }
    assert!(verify(&b, &Profile::default(), &set).is_empty());
}

#[test]
fn other_keep_outs_and_those_of_other_layers_clear_nothing() {
    for (kind, side) in [
        (KeepoutKind::Route, KeepoutSide::Bottom),
        (KeepoutKind::Via, KeepoutSide::All),
        (KeepoutKind::Place, KeepoutSide::All),
    ] {
        let mut b = board();
        b.keepouts.push(keepout(kind, side, rect(4, 3, 6, 7)));
        let set = build(&b, &Profile::default()).unwrap();
        assert!(cleared(layer_text(&set, id(1))).is_empty(), "{kind:?}");
    }
    // a route keep-out away from the pour is not written either
    let mut b = board();
    b.keepouts.push(keepout(
        KeepoutKind::Route,
        KeepoutSide::All,
        rect(15, 3, 17, 7),
    ));
    let set = build(&b, &Profile::default()).unwrap();
    assert!(cleared(layer_text(&set, id(1))).is_empty());
}

#[test]
fn an_opening_of_the_board_is_a_contour_of_the_outline_file() {
    let mut b = board();
    b.outline_cutouts.push(rect(14, 3, 17, 7));
    let set = build(&b, &Profile::default()).unwrap();
    let ends: Vec<(f64, f64)> = line_ends(layer_text(&set, id(6)))
        .into_iter()
        .map(|(x, y, _, _)| (x, y))
        .collect();
    for (x, y) in [(14.0, 3.0), (17.0, 3.0), (17.0, 7.0), (14.0, 7.0)] {
        assert!(has_point(&ends, x, y), "{ends:?}");
    }
    // the four sides of the board and the four of the opening
    assert_eq!(ends.len(), 8);
    assert!(verify(&b, &Profile::default(), &set).is_empty());
}
