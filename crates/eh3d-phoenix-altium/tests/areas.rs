// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/tests/areas.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The areas of a board document that take copper away: openings of a pour and keep-outs.

use eh3d_phoenix_altium::pcb::{
    Common, PcbDoc, PcbPolygon, PcbRegion, Vertex, BOTTOM, TOP,
};
use eh3d_phoenix_altium::to_board::to_board;
use eh3d_phoenix_altium::Limits;

const MM: i64 = 1_000_000;

fn square(x: i64, y: i64, side: i64) -> Vec<(i64, i64)> {
    vec![
        (x * MM, y * MM),
        ((x + side) * MM, y * MM),
        ((x + side) * MM, (y + side) * MM),
        (x * MM, (y + side) * MM),
    ]
}

fn region(layer: u8, keepout: bool, kind: i64, outline: Vec<(i64, i64)>) -> PcbRegion {
    PcbRegion {
        common: Common {
            layer,
            keepout,
            net: None,
            in_pour: false,
            component: None,
        },
        kind,
        board_cutout: false,
        outline,
        holes: Vec::new(),
    }
}

#[test]
fn an_opening_of_a_pour_stays_and_a_keep_out_is_kept() {
    let edge = |ring: Vec<(i64, i64)>| {
        ring.into_iter()
            .map(|at| Vertex { at, arc: None })
            .collect::<Vec<_>>()
    };
    let doc = PcbDoc {
        copper: vec![TOP, BOTTOM],
        outline: edge(square(0, 0, 100)),
        nets: vec!["GND".to_owned()],
        polygons: vec![PcbPolygon {
            layer: Some(TOP),
            net: Some(0),
            keepout: false,
            hatched: false,
            order: 0,
            outline: edge(square(10, 10, 50)),
        }],
        regions: vec![
            region(TOP, false, 1, square(20, 20, 5)),
            region(BOTTOM, true, 0, square(70, 70, 5)),
        ],
        ..PcbDoc::default()
    };
    let import = to_board(&doc, "areas", &Limits::default()).unwrap();
    assert_eq!(import.board.zones.len(), 1);
    let zone = import.board.zones.values().next().unwrap();
    assert_eq!(zone.cutouts.len(), 1);
    assert_eq!(import.board.keepouts.len(), 1);
}
