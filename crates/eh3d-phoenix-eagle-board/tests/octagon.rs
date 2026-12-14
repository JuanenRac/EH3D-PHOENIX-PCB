// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/tests/octagon.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! An octagon pad of an EAGLE package is read as an octagon and written as one again.

use std::collections::BTreeMap;

use eh3d_phoenix_board::{
    Board, Component, Footprint, Id, Layer, LayerKind, Pad, PadCopper, PadForm, PadShape, Side,
};
use eh3d_phoenix_eagle_board::{read_board, write_board};
use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};

fn id(n: u16) -> Id {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

#[test]
fn an_octagon_pad_goes_out_and_comes_back() {
    let origin = Point::from_nm(0, 0).unwrap();
    let side = Nm::new(2_000_000).unwrap();
    let mut b = Board::default();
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
    let mut pads = BTreeMap::new();
    pads.insert(
        id(11),
        Pad {
            number: "1".into(),
            shape: PadShape::Rect {
                width: side,
                height: side,
            },
            at: origin,
            rotation: Udeg::ZERO,
            drill: Some(Nm::new(1_000_000).unwrap()),
            layers: vec![id(1), id(2)],
            roundness: 0,
            plated: true,
            slot: None,
            margins: Default::default(),
            copper: Some(PadCopper {
                form: Some(PadForm::Octagon),
                offset: None,
            }),
        },
    );
    b.footprints.insert(
        id(20),
        Footprint {
            name: "OCT".into(),
            pads,
        },
    );
    b.components.insert(
        id(30),
        Component {
            refdes: "J1".into(),
            value: "x".into(),
            symbol: None,
            footprint: id(20),
            at: Point::from_nm(5_000_000, 5_000_000).unwrap(),
            rotation: Udeg::ZERO,
            side: Side::Top,
        },
    );
    let text = write_board(&b).text;
    assert!(text.contains("shape=\"octagon\""), "{text}");
    let mut n = 0u16;
    let mut ids = || {
        n += 1;
        id(1_000 + n)
    };
    let read = read_board(&text, &mut ids).unwrap().board;
    let pad = read
        .footprints
        .values()
        .flat_map(|f| f.pads.values())
        .next()
        .unwrap();
    assert_eq!(pad.copper.as_ref().unwrap().form, Some(PadForm::Octagon));
}
