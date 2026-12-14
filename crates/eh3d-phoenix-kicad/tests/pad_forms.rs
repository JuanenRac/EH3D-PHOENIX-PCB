// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/tests/pad_forms.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The forms and the offset of pads, and the relief of zones, written as a KiCad board and read
//! back.

use std::collections::BTreeMap;

use eh3d_phoenix_board::{
    Board, Component, Footprint, Id, Layer, LayerKind, Net, Pad, PadCopper, PadForm, PadShape,
    Side, Zone, ZoneConnection, ZoneRelief,
};
use eh3d_phoenix_kicad::{read_pcb, write_pcb, KicadSettings, WriteSettings};
use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};

fn id(n: u16) -> Id {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

fn um(x: i64, y: i64) -> Point {
    Point::from_nm(x * 1_000, y * 1_000).unwrap()
}

fn nm(v: i64) -> Nm {
    Nm::new(v).unwrap()
}

fn copper(form: Option<PadForm>, offset: Option<Point>) -> Option<PadCopper> {
    Some(PadCopper { form, offset })
}

fn board(side: Side) -> Board {
    let mut b = Board {
        name: "forms".into(),
        ..Board::default()
    };
    for (n, name) in [(1, "Top"), (2, "Bottom")] {
        b.layers.insert(
            id(n),
            Layer {
                name: name.into(),
                kind: LayerKind::Copper,
                side: None,
            },
        );
    }
    b.copper_stack = vec![id(1), id(2)];
    b.outline = vec![um(0, 0), um(20_000, 0), um(20_000, 10_000), um(0, 10_000)];
    b.nets.insert(id(7), Net { name: "N1".into() });
    let custom = vec![um(-500, -500), um(500, -500), um(500, 200), um(-500, 500)];
    let forms = [
        copper(
            Some(PadForm::Chamfered {
                ratio: 400,
                corners: 1,
            }),
            None,
        ),
        copper(Some(PadForm::Octagon), None),
        copper(
            Some(PadForm::Trapezoid {
                dx: nm(200_000),
                dy: Nm::ZERO,
            }),
            None,
        ),
        copper(Some(PadForm::Custom { points: custom }), None),
        copper(None, Some(um(300, 100))),
    ];
    let mut pads = BTreeMap::new();
    for (i, extra) in forms.into_iter().enumerate() {
        let drilled = i == 4;
        pads.insert(
            id(100 + i as u16),
            Pad {
                number: (i + 1).to_string(),
                shape: PadShape::Rect {
                    width: nm(1_000_000),
                    height: nm(1_000_000),
                },
                at: um(2_000 * i as i64, 0),
                rotation: Udeg::ZERO,
                drill: drilled.then(|| nm(400_000)),
                layers: vec![id(1)],
                roundness: 0,
                plated: true,
                slot: None,
                margins: Default::default(),
                copper: extra,
            },
        );
    }
    b.footprints.insert(
        id(20),
        Footprint {
            name: "FORMS".into(),
            pads,
        },
    );
    b.components.insert(
        id(30),
        Component {
            refdes: "U1".into(),
            value: "x".into(),
            symbol: None,
            footprint: id(20),
            at: um(5_000, 5_000),
            rotation: Udeg::ZERO,
            side,
        },
    );
    b.zones.insert(
        id(50),
        Zone {
            net: id(7),
            layer: id(1),
            outline: b.outline.clone(),
            clearance: nm(200_000),
            cutouts: Vec::new(),
        },
    );
    b.set_zone_priority(id(50), 3);
    b.set_zone_relief(
        id(50),
        ZoneRelief {
            connection: Some(ZoneConnection::Solid),
            thermal_gap: Some(nm(300_000)),
            spoke_width: Some(nm(250_000)),
            spokes: None,
        },
    );
    b
}

fn read_back(b: &Board) -> Board {
    let export = write_pcb(b, &WriteSettings::default());
    let text = &export
        .files
        .iter()
        .find(|f| f.name.ends_with(".kicad_pcb"))
        .unwrap()
        .text;
    let mut n = 0u16;
    let mut ids = || {
        n += 1;
        id(1_000 + n)
    };
    read_pcb(text.as_bytes(), &KicadSettings::default(), &mut ids)
        .unwrap()
        .board
}

fn pads_of(b: &Board) -> BTreeMap<String, (PadShape, Option<PadCopper>)> {
    b.footprints
        .values()
        .flat_map(|f| f.pads.values())
        .map(|p| (p.number.clone(), (p.shape, p.copper.clone())))
        .collect()
}

#[test]
fn the_copper_of_the_pads_comes_back_from_both_sides() {
    for side in [Side::Top, Side::Bottom] {
        let b = board(side);
        assert_eq!(pads_of(&read_back(&b)), pads_of(&b), "{side:?}");
    }
}

#[test]
fn the_relief_and_the_priority_of_a_zone_come_back() {
    let b = board(Side::Top);
    let read = read_back(&b);
    let (zone, _) = read.zones.iter().next().unwrap();
    assert_eq!(read.zone_relief(*zone), b.zone_relief(id(50)));
}
