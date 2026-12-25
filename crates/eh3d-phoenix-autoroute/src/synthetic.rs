// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-autoroute/src/synthetic.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Synthetic boards made from fixed formulas, the same on every computer: pads on a lattice, nets of
//! two to four pads that lie near each other, a part of the pads through the board. The tests of the
//! quality of the autorouter and the comparison of routers use them. They are not real designs.

use std::collections::{BTreeMap, BTreeSet};

use eh3d_phoenix_board::{
    Board, Component, Footprint, Id, Layer, LayerKind, Net, Pad, PadNet, PadShape, Side,
};
use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};
use eh3d_phoenix_route::RuleContext;
use eh3d_phoenix_rules::RuleValues;

/// A small generator of numbers, the same on every computer.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n.max(1)
    }
}

fn fixed(nm: i64) -> Nm {
    Nm::new(nm).expect("a small constant length")
}

fn id(n: u32) -> Id {
    ObjectId::from_parts(1_700_000_000_000, (n & 0xfff) as u16, u64::from(n))
        .expect("a fixed time and a small number make an id")
}

/// One board of the set: its size, the pitch of the lattice of its pads, its nets and its seed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Case {
    /// The name of the board.
    pub name: &'static str,
    /// The width in millimetres.
    pub width_mm: i64,
    /// The height in millimetres.
    pub height_mm: i64,
    /// The distance between two places of the lattice, in nanometres.
    pub pitch_nm: i64,
    /// How many nets are asked for.
    pub nets: usize,
    /// The seed of the generator.
    pub seed: u64,
}

/// The boards of the set.
pub const CASES: [Case; 4] = [
    Case {
        name: "small",
        width_mm: 30,
        height_mm: 30,
        pitch_nm: 2_500_000,
        nets: 40,
        seed: 11,
    },
    Case {
        name: "medium",
        width_mm: 50,
        height_mm: 50,
        pitch_nm: 2_500_000,
        nets: 110,
        seed: 23,
    },
    Case {
        name: "dense",
        width_mm: 40,
        height_mm: 40,
        pitch_nm: 2_000_000,
        nets: 130,
        seed: 37,
    },
    Case {
        name: "large",
        width_mm: 90,
        height_mm: 70,
        pitch_nm: 2_500_000,
        nets: 320,
        seed: 41,
    },
];

/// The board of a case: one pad on some places of the lattice, each net with two to four pads
/// within a few places of each other.
pub fn board_of(case: &Case) -> Board {
    let (top, bottom, smd, thru, smd_pad, thru_pad) =
        (id(1), id(2), id(10), id(11), id(12), id(13));
    let mut board = Board {
        name: case.name.to_owned(),
        ..Board::default()
    };
    let (w, h) = (case.width_mm * 1_000_000, case.height_mm * 1_000_000);
    let pt = |x: i64, y: i64| Point::from_nm(x, y).expect("inside the range of a board");
    board.outline = vec![pt(0, 0), pt(w, 0), pt(w, h), pt(0, h)];
    for (layer, name, side) in [(top, "Top", Side::Top), (bottom, "Bottom", Side::Bottom)] {
        board.layers.insert(
            layer,
            Layer {
                name: name.to_owned(),
                kind: LayerKind::Copper,
                side: Some(side),
            },
        );
    }
    board.copper_stack = vec![top, bottom];
    for (footprint, pad, layers, drill) in [
        (smd, smd_pad, vec![top], None),
        (thru, thru_pad, vec![top, bottom], Some(fixed(400_000))),
    ] {
        let mut pads = BTreeMap::new();
        pads.insert(
            pad,
            Pad {
                number: "1".to_owned(),
                shape: PadShape::Circle {
                    diameter: fixed(900_000),
                },
                at: pt(0, 0),
                rotation: Udeg::ZERO,
                drill,
                layers,
                roundness: 0,
                plated: true,
                slot: None,
                margins: Default::default(),
                copper: None,
            },
        );
        board.footprints.insert(
            footprint,
            Footprint {
                name: "P".to_owned(),
                pads,
            },
        );
    }
    let columns = (w - 2_000_000) / case.pitch_nm + 1;
    let rows = (h - 2_000_000) / case.pitch_nm + 1;
    let mut rng = Lcg(case.seed);
    let mut used: BTreeSet<(i64, i64)> = BTreeSet::new();
    let mut next = 1000_u32;
    let mut made = 0_usize;
    let mut tries = 0_usize;
    while made < case.nets && tries < case.nets * 50 {
        tries += 1;
        let first = (
            rng.below(columns as u64) as i64,
            rng.below(rows as u64) as i64,
        );
        if used.contains(&first) {
            continue;
        }
        let want = match rng.below(10) {
            0 => 4,
            1 | 2 => 3,
            _ => 2,
        };
        let mut places = vec![first];
        for _ in 0..40 {
            if places.len() == want {
                break;
            }
            let near = (
                first.0 + rng.below(13) as i64 - 6,
                first.1 + rng.below(13) as i64 - 6,
            );
            if near.0 < 0
                || near.1 < 0
                || near.0 >= columns
                || near.1 >= rows
                || used.contains(&near)
                || places.contains(&near)
            {
                continue;
            }
            places.push(near);
        }
        if places.len() < 2 {
            continue;
        }
        next += 1;
        let net = id(next);
        board.nets.insert(
            net,
            Net {
                name: format!("N{made}"),
            },
        );
        made += 1;
        for place in places {
            used.insert(place);
            next += 1;
            let component = id(next);
            let through = rng.below(10) < 3;
            let (footprint, pad) = if through {
                (thru, thru_pad)
            } else {
                (smd, smd_pad)
            };
            board.components.insert(
                component,
                Component {
                    refdes: format!("P{next}"),
                    value: "x".to_owned(),
                    symbol: None,
                    footprint,
                    at: pt(
                        1_000_000 + place.0 * case.pitch_nm,
                        1_000_000 + place.1 * case.pitch_nm,
                    ),
                    rotation: Udeg::ZERO,
                    side: Side::Top,
                },
            );
            board.pad_nets.push(PadNet {
                component,
                pad,
                net,
            });
        }
    }
    board.pad_nets.sort_by_key(PadNet::pad_ref);
    board
}

/// The rules the boards of the set are routed with.
pub fn rules() -> RuleContext {
    RuleContext {
        rules: RuleValues {
            min_clearance: fixed(200_000),
            min_track_width: fixed(150_000),
            min_edge_clearance: fixed(250_000),
            ..RuleValues::default()
        },
        classes: Default::default(),
    }
}
