// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/tests/round_trip.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A board of the model written as an IPC-2581 file, read again and turned back into a board, and
//! the places where the file follows the schema of revision C.

use std::collections::BTreeSet;

use eh3d_phoenix_board::connectivity::pad_position;
use eh3d_phoenix_board::{
    Board, Component, Footprint, Id, Layer, LayerKind, Net, Pad, PadNet, PadRef, PadShape, Segment,
    Side, SilkItem, Track, Via, Zone,
};
use eh3d_phoenix_eagle::xml::{parse, Element, Limits};
use eh3d_phoenix_ipc2581::codes::LEFT_OUT;
use eh3d_phoenix_ipc2581::{
    export, read_str, to_board, BoardOptions, Ipc2581, Ipc2581Settings, ReadOptions,
};
use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};

const MM: i64 = 1_000_000;

fn id(n: u32) -> Id {
    ObjectId::from_parts(1_700_000_000_000, (n & 0xfff) as u16, u64::from(n)).unwrap()
}

fn pt(x: i64, y: i64) -> Point {
    Point::from_nm(x, y).unwrap()
}

fn nm(v: i64) -> Nm {
    Nm::new(v).unwrap()
}

fn turn(udeg: i64) -> Udeg {
    Udeg::new(udeg).unwrap()
}

fn pad(number: &str, shape: PadShape, at: Point, drill: Option<i64>, layers: &[Id]) -> Pad {
    Pad {
        number: number.into(),
        shape,
        at,
        rotation: Udeg::ZERO,
        drill: drill.map(nm),
        layers: layers.to_vec(),
        roundness: 0,
        plated: true,
        slot: None,
        margins: Default::default(),
        copper: None,
    }
}

/// Two copper layers and a silkscreen; a resistor on each side (one turned), a through-hole pin, a
/// track, a via, a zone, a stroke and a text of the silkscreen, and a net with no pin.
fn board() -> Board {
    let (top, bottom, silk) = (id(1), id(2), id(3));
    let mut b = Board {
        name: "trip".into(),
        outline: vec![
            pt(0, 0),
            pt(20 * MM, 0),
            pt(20 * MM, 10 * MM),
            pt(0, 10 * MM),
        ],
        copper_stack: vec![top, bottom],
        ..Board::default()
    };
    for (n, name, kind, side) in [
        (top, "Top", LayerKind::Copper, None),
        (bottom, "Bottom", LayerKind::Copper, None),
        (silk, "Silk", LayerKind::Silkscreen, Some(Side::Top)),
    ] {
        b.layers.insert(
            n,
            Layer {
                name: name.into(),
                kind,
                side,
            },
        );
    }
    for (n, name) in [(5, "GND"), (6, "SIG"), (7, "UNUSED")] {
        b.nets.insert(id(n), Net { name: name.into() });
    }
    let rect = PadShape::Rect {
        width: nm(800_000),
        height: nm(600_000),
    };
    let mut resistor = Footprint {
        name: "R_0603".into(),
        pads: Default::default(),
    };
    let mut first = pad("1", rect, pt(-800_000, 0), None, &[top]);
    first.rotation = turn(30_000_000);
    resistor.pads.insert(id(11), first);
    resistor
        .pads
        .insert(id(12), pad("2", rect, pt(800_000, 0), None, &[top]));
    b.footprints.insert(id(10), resistor);
    let mut pin = Footprint {
        name: "PIN".into(),
        pads: Default::default(),
    };
    let round = PadShape::Circle {
        diameter: nm(1_600_000),
    };
    pin.pads.insert(
        id(14),
        pad("1", round, pt(0, 0), Some(900_000), &[top, bottom]),
    );
    b.footprints.insert(id(13), pin);
    for (n, refdes, value, fp, x, y, angle, side) in [
        (20, "R1", "10k", 10, 5, 5, 90_000_000, Side::Top),
        (21, "R2", "10k", 10, 15, 5, 90_000_000, Side::Bottom),
        (22, "J1", "CONN", 13, 10, 8, 0, Side::Top),
    ] {
        b.components.insert(
            id(n),
            Component {
                refdes: refdes.into(),
                value: value.into(),
                symbol: None,
                footprint: id(fp),
                at: pt(x * MM, y * MM),
                rotation: turn(angle),
                side,
            },
        );
    }
    for (component, pad_id, net) in [
        (20, 11, 6),
        (20, 12, 5),
        (21, 11, 6),
        (21, 12, 5),
        (22, 14, 5),
    ] {
        b.pad_nets.push(PadNet {
            component: id(component),
            pad: id(pad_id),
            net: id(net),
        });
    }
    b.pad_nets.sort_by_key(PadNet::pad_ref);
    b.tracks.insert(
        id(30),
        Track {
            net: id(6),
            layer: top,
            width: nm(250_000),
            path: vec![Segment::Line {
                start: pt(5 * MM, 5 * MM),
                end: pt(10 * MM, 5 * MM),
            }],
        },
    );
    b.vias.insert(
        id(31),
        Via {
            net: id(6),
            at: pt(8 * MM, 2 * MM),
            drill: nm(300_000),
            diameter: nm(600_000),
            from_layer: top,
            to_layer: bottom,
        },
    );
    b.zones.insert(
        id(32),
        Zone {
            net: id(5),
            layer: bottom,
            outline: vec![
                pt(MM, MM),
                pt(19 * MM, MM),
                pt(19 * MM, 9 * MM),
                pt(MM, 9 * MM),
            ],
            clearance: nm(200_000),
            cutouts: Vec::new(),
        },
    );
    b.silkscreen.insert(
        id(40),
        SilkItem::Stroke {
            layer: silk,
            width: nm(150_000),
            path: vec![Segment::Line {
                start: pt(2 * MM, 7 * MM),
                end: pt(4 * MM, 7 * MM),
            }],
        },
    );
    b.silkscreen.insert(
        id(41),
        SilkItem::Text {
            layer: silk,
            at: pt(2 * MM, 8 * MM),
            text: "R1".into(),
            height: nm(MM),
            stroke: nm(120_000),
            rotation: Udeg::ZERO,
            mirrored: false,
        },
    );
    b
}

fn written() -> Ipc2581 {
    export(&board(), &Ipc2581Settings::default()).unwrap()
}

fn back(out: &Ipc2581) -> Board {
    let doc = read_str(&out.xml, &ReadOptions::default()).unwrap();
    to_board(&doc, &BoardOptions::default()).unwrap().board
}

/// Every pad as its part, number, place on the board, turn on the board, shape, hole and net.
fn pads(b: &Board) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (component_id, c) in &b.components {
        for (pad_id, p) in &b.footprints[&c.footprint].pads {
            let at = PadRef {
                component: *component_id,
                pad: *pad_id,
            };
            let place = pad_position(b, at).unwrap();
            let net = b.net_of(at).map(|n| b.nets[&n].name.clone());
            found.insert(format!(
                "{} {} {:?} {} {:?} {:?} {:?}",
                c.refdes,
                p.number,
                (place.x_nm.get(), place.y_nm.get()),
                c.pad_angle_udeg(p.rotation),
                p.shape,
                p.drill,
                net
            ));
        }
    }
    found
}

fn parts(b: &Board) -> BTreeSet<String> {
    b.components
        .values()
        .map(|c| {
            format!(
                "{} {} {:?} {} {:?}",
                c.refdes,
                c.value,
                (c.at.x_nm.get(), c.at.y_nm.get()),
                c.rotation.get(),
                c.side
            )
        })
        .collect()
}

fn legend(b: &Board) -> BTreeSet<String> {
    b.silkscreen
        .values()
        .flat_map(|item| {
            let drawn = item.drawn().unwrap();
            let width = drawn.width.get();
            drawn
                .pieces
                .into_iter()
                .map(move |s| format!("{width} {s:?}"))
        })
        .collect()
}

#[test]
fn the_parts_pads_and_nets_come_back() {
    let (a, b) = (board(), back(&written()));
    assert_eq!(parts(&b), parts(&a));
    assert_eq!(pads(&b), pads(&a));
}

#[test]
fn the_outline_copper_and_legend_come_back() {
    let (a, b) = (board(), back(&written()));
    assert_eq!(b.outline, a.outline);
    let net = |board: &Board, n: Id| board.nets[&n].name.clone();
    let tracks = |board: &Board| -> Vec<(String, i64, Vec<Segment>)> {
        board
            .tracks
            .values()
            .map(|t| (net(board, t.net), t.width.get(), t.path.clone()))
            .collect()
    };
    assert_eq!(tracks(&b), tracks(&a));
    let vias = |board: &Board| -> Vec<(String, Point, i64, i64)> {
        board
            .vias
            .values()
            .map(|v| (net(board, v.net), v.at, v.drill.get(), v.diameter.get()))
            .collect()
    };
    assert_eq!(vias(&b), vias(&a));
    let zones = |board: &Board| -> Vec<(String, Vec<Point>)> {
        board
            .zones
            .values()
            .map(|z| (net(board, z.net), z.outline.clone()))
            .collect()
    };
    assert_eq!(zones(&b), zones(&a));
    assert_eq!(legend(&b), legend(&a));
}

#[test]
fn the_silkscreen_can_be_left_out_and_is_then_said() {
    let settings = Ipc2581Settings {
        include_silkscreen: false,
        ..Ipc2581Settings::default()
    };
    let out = export(&board(), &settings).unwrap();
    assert!(back(&out).silkscreen.is_empty());
    let said = out.findings.iter().find(|f| f.code == LEFT_OUT).unwrap();
    assert!(
        said.detail.contains("2 silkscreen items"),
        "{}",
        said.detail
    );
    let whole = written();
    let said = whole.findings.iter().find(|f| f.code == LEFT_OUT).unwrap();
    assert!(!said.detail.contains("silkscreen"), "{}", said.detail);
}

fn children(e: &Element) -> Vec<&str> {
    e.children.iter().map(|c| c.name.as_str()).collect()
}

#[test]
fn the_elements_that_the_schema_requires_are_there_and_in_order() {
    let out = written();
    let root = parse(&out.xml, &Limits::default()).unwrap();
    let header = root.child("LogisticHeader").unwrap();
    assert_eq!(children(header), ["Role", "Enterprise", "Person"]);
    let software = root
        .child("HistoryRecord")
        .and_then(|h| h.child("FileRevision"))
        .and_then(|f| f.child("SoftwarePackage"))
        .unwrap();
    assert_eq!(children(software), ["Certification"]);
    for item in root.child("Bom").unwrap().children_named("BomItem") {
        assert_eq!(children(item).last(), Some(&"Characteristics"));
    }
    let step = root
        .child("Ecad")
        .and_then(|e| e.child("CadData"))
        .and_then(|c| c.child("Step"))
        .unwrap();
    // the order of a step in the schema
    let order = [
        "PadStackDef",
        "Datum",
        "Profile",
        "Package",
        "Component",
        "LogicalNet",
        "LayerFeature",
    ];
    let places: Vec<usize> = step
        .children
        .iter()
        .map(|c| order.iter().position(|n| *n == c.name).unwrap())
        .collect();
    assert!(places.windows(2).all(|w| w[0] <= w[1]), "{places:?}");
    for def in step.children_named("PadStackDef") {
        for pad_def in def.children_named("PadstackPadDef") {
            assert_eq!(children(pad_def), ["Location", "StandardPrimitiveRef"]);
        }
    }
    for package in step.children_named("Package") {
        assert_eq!(package.attr("pinOneOrientation"), Some("OTHER"));
        let outline = package.child("Outline").unwrap();
        assert_eq!(children(outline), ["Polygon", "LineDesc"]);
        for pin in package.children_named("Pin") {
            assert!(matches!(pin.attr("type"), Some("THRU" | "SURFACE")));
        }
    }
    for component in step.children_named("Component") {
        assert!(component.attr("part").is_some_and(|p| !p.is_empty()));
    }
    // a net with no pin is not listed, and no layer feature is empty
    for net in step.children_named("LogicalNet") {
        assert!(net.child("PinRef").is_some(), "{:?}", net.attr("name"));
    }
    for feature in step.children_named("LayerFeature") {
        assert!(feature.child("Set").is_some());
    }
}

#[test]
fn the_numbers_of_the_bill_are_the_values_unless_two_lines_share_one() {
    let mut b = board();
    // the same value on another footprint
    b.components.get_mut(&id(22)).unwrap().value = "10k".into();
    let out = export(&b, &Ipc2581Settings::default()).unwrap();
    let root = parse(&out.xml, &Limits::default()).unwrap();
    let numbers: Vec<&str> = root
        .child("Bom")
        .unwrap()
        .children_named("BomItem")
        .map(|i| i.attr("OEMDesignNumberRef").unwrap())
        .collect();
    assert_eq!(numbers, ["10k_PIN", "10k_R_0603"]);
    // without the bill the parts still have their numbers
    let settings = Ipc2581Settings {
        include_bom: false,
        ..Ipc2581Settings::default()
    };
    let out = export(&b, &settings).unwrap();
    assert!(out.xml.contains("part=\"10k_R_0603\""));
}

#[test]
fn a_pad_with_its_copper_to_one_side_is_written_with_its_own_outline() {
    let mut b = board();
    let square = PadShape::Rect {
        width: nm(MM),
        height: nm(MM),
    };
    let mut pad = b.footprints[&id(10)].pads[&id(12)].clone();
    pad.shape = square;
    pad.copper = Some(eh3d_phoenix_board::PadCopper {
        form: None,
        offset: Some(pt(MM, 0)),
    });
    let drawn = pad.copper_ring();
    b.footprints
        .get_mut(&id(10))
        .unwrap()
        .pads
        .insert(id(12), pad);
    let out = export(&b, &Ipc2581Settings::default()).unwrap();
    // the box about the hole would be three times as wide as the copper
    assert!(!out.xml.contains("R_3x1"), "{}", out.xml);
    assert!(out.xml.contains("<Contour>"), "{}", out.xml);
    let read = back(&out);
    let found = read
        .footprints
        .values()
        .flat_map(|f| f.pads.values())
        .find(|p| p.copper.is_some())
        .expect("the pad keeps its outline");
    let points = |ring: &[Point]| -> BTreeSet<(i64, i64)> {
        ring.iter().map(|p| (p.x_nm.get(), p.y_nm.get())).collect()
    };
    assert_eq!(points(&found.copper_ring()), points(&drawn));
}
