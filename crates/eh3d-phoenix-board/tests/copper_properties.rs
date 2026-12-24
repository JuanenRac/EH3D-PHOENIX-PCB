// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-board/tests/copper_properties.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A corpus of synthetic copper made from fixed seeds, and the properties of the checks of pours
//! on it. Every pour is a set of whole cells of 1 mm (a row of columns of different heights, with
//! or without a hole of the same kind strictly inside), so that what is right is known without
//! any geometry: two pours touch when a cell of one and a cell of the other are the same or
//! neighbours, corners included, and their distance is the least distance between two cells.

#[allow(dead_code)]
mod common;

use std::collections::BTreeSet;

use common::Rng;
use eh3d_phoenix_board::{
    pours_in_conflict,
    rules::{RuleSet, ZONES_OVERLAP},
    zone_order::pours_too_close,
    zones_overlap, Board, Id, Layer, LayerKind, Net, Zone,
};
use eh3d_phoenix_model::{Nm, ObjectId, Point};

/// The clearance of every pour, in millimetres.
const REACH: f64 = 1.5;
const PAIRS: u64 = 3000;

type Cell = (i64, i64);

/// Columns of one millimetre that stand on one base line.
struct Columns {
    x: i64,
    y: i64,
    heights: Vec<i64>,
}

impl Columns {
    fn random(
        rng: &mut Rng,
        x: (i64, i64),
        y: (i64, i64),
        w: (i64, i64),
        h: (i64, i64),
    ) -> Columns {
        let width = rng.range(w.0, w.1);
        Columns {
            x: rng.range(x.0, x.1),
            y: rng.range(y.0, y.1),
            heights: (0..width).map(|_| rng.range(h.0, h.1)).collect(),
        }
    }

    fn cells(&self) -> BTreeSet<Cell> {
        let mut out = BTreeSet::new();
        for (i, h) in self.heights.iter().enumerate() {
            for j in 0..*h {
                out.insert((self.x + i as i64, self.y + j));
            }
        }
        out
    }

    /// The corners of the border, in millimetres.
    fn ring(&self) -> Vec<Cell> {
        let mut out = vec![(self.x, self.y)];
        for (i, h) in self.heights.iter().enumerate() {
            out.push((self.x + i as i64, self.y + h));
            out.push((self.x + i as i64 + 1, self.y + h));
        }
        out.push((self.x + self.heights.len() as i64, self.y));
        out.dedup();
        out
    }
}

struct Pour {
    ring: Vec<Cell>,
    holes: Vec<Vec<Cell>>,
    cells: BTreeSet<Cell>,
}

/// A hole strictly inside `outer`: every cell of it and every neighbour of that cell is a cell of
/// the outer columns, so that the edges of the two never meet.
fn hole_in(rng: &mut Rng, outer: &Columns) -> Option<Columns> {
    let cells = outer.cells();
    let w = outer.heights.len() as i64;
    (0..40).find_map(|_| {
        let hole = Columns::random(
            rng,
            (outer.x + 1, outer.x + w - 3),
            (outer.y + 1, outer.y + 2),
            (3, w - 2),
            (2, 9),
        );
        let inside = hole
            .cells()
            .iter()
            .all(|&(x, y)| (-1..=1).all(|dx| (-1..=1).all(|dy| cells.contains(&(x + dx, y + dy)))));
        inside.then_some(hole)
    })
}

fn pour(rng: &mut Rng, outer: Columns, with_hole: bool) -> Pour {
    let hole = if with_hole {
        hole_in(rng, &outer)
    } else {
        None
    };
    let mut cells = outer.cells();
    for c in hole.iter().flat_map(Columns::cells) {
        cells.remove(&c);
    }
    Pour {
        ring: outer.ring(),
        holes: hole.iter().map(Columns::ring).collect(),
        cells,
    }
}

/// Two pours: a large one, most of the time with a hole, and a small one that is often put where
/// the hole is.
fn pair(seed: u64) -> (Pour, Pour) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let outer = Columns::random(&mut rng, (0, 3), (0, 3), (8, 14), (7, 13));
    let with_hole = rng.below(4) != 0;
    let a = pour(&mut rng, outer, with_hole);
    let small = match a.holes.first() {
        Some(hole) if rng.below(3) != 0 => {
            let (x, y) = hole[0];
            Columns::random(&mut rng, (x + 1, x + 2), (y + 1, y + 1), (1, 2), (1, 2))
        }
        _ => Columns::random(&mut rng, (0, 24), (0, 22), (1, 6), (1, 6)),
    };
    let b = pour(&mut rng, small, false);
    (a, b)
}

/// The least distance between a cell of one pour and a cell of the other, in millimetres.
fn distance(a: &Pour, b: &Pour) -> f64 {
    let mut least = f64::MAX;
    for &(ax, ay) in &a.cells {
        for &(bx, by) in &b.cells {
            let dx = ((ax - bx).abs() - 1).max(0) as f64;
            let dy = ((ay - by).abs() - 1).max(0) as f64;
            least = least.min(dx.hypot(dy));
        }
    }
    least
}

fn id(n: u16) -> Id {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

/// How a copy of a pour is written: the same copper, said another way.
#[derive(Clone, Copy)]
struct View {
    turn: bool,
    mirror: bool,
    shift: (i64, i64),
    start: usize,
    reverse: bool,
}

const PLAIN: View = View {
    turn: false,
    mirror: false,
    shift: (0, 0),
    start: 0,
    reverse: false,
};

impl View {
    fn ring(self, ring: &[Cell]) -> Vec<Point> {
        let mut out: Vec<Point> = ring
            .iter()
            .map(|&(x, y)| {
                let (x, y) = if self.turn { (-y, x) } else { (x, y) };
                let x = if self.mirror { -x } else { x };
                Point::from_nm(
                    (x + self.shift.0) * 1_000_000,
                    (y + self.shift.1) * 1_000_000,
                )
                .unwrap()
            })
            .collect();
        let n = out.len();
        out.rotate_left(self.start % n);
        if self.reverse {
            out.reverse();
        }
        out
    }

    fn zone(self, pour: &Pour, net: u16) -> Zone {
        Zone {
            net: id(net),
            layer: id(1),
            outline: self.ring(&pour.ring),
            clearance: Nm::new((REACH * 1_000_000.0) as i64).unwrap(),
            cutouts: pour.holes.iter().map(|h| self.ring(h)).collect(),
        }
    }
}

fn board(a: Zone, b: Zone) -> Board {
    let mut out = Board {
        name: "copper".into(),
        ..Board::default()
    };
    out.layers.insert(
        id(1),
        Layer {
            name: "Top".into(),
            kind: LayerKind::Copper,
            side: None,
        },
    );
    out.nets.insert(id(2), Net { name: "A".into() });
    out.nets.insert(id(3), Net { name: "B".into() });
    out.zones.insert(id(10), a);
    out.zones.insert(id(11), b);
    out
}

fn too_close(b: &Board) -> usize {
    let zones: Vec<(Id, &Zone)> = b.zones.iter().map(|(i, z)| (*i, z)).collect();
    pours_too_close(b, &zones).len()
}

#[test]
fn the_checks_of_pours_give_the_answer_of_the_cells_on_every_pair() {
    let (rules, diagnostics) = RuleSet::parse("min_clearance = 0.1\n");
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let (mut touching, mut in_hole, mut near, mut apart) = (0, 0, 0, 0);
    for seed in 0..PAIRS {
        let (a, b) = pair(seed);
        let gap = distance(&a, &b);
        let touch = gap == 0.0;
        let (za, zb) = (PLAIN.zone(&a, 2), PLAIN.zone(&b, 3));
        assert_eq!(zones_overlap(&za, &zb), touch, "seed {seed}");
        assert_eq!(zones_overlap(&zb, &za), touch, "seed {seed}, exchanged");
        let made = board(za, zb);
        assert_eq!(
            pours_in_conflict(&made, 10_000_000),
            usize::from(touch),
            "seed {seed}"
        );
        let found = made.check_rules(&rules);
        let overlaps = found
            .confirmed
            .iter()
            .filter(|d| d.code.as_deref() == Some(ZONES_OVERLAP))
            .count();
        assert_eq!(overlaps, usize::from(touch), "seed {seed}");
        let close = !touch && gap < REACH;
        assert_eq!(
            too_close(&made),
            usize::from(close),
            "seed {seed}, gap {gap}"
        );
        // one net is one pour, and two priorities settle the pair
        let mut one_net = made.clone();
        one_net.zones.get_mut(&id(11)).unwrap().net = id(2);
        assert_eq!(pours_in_conflict(&one_net, 10_000_000), 0, "seed {seed}");
        assert_eq!(too_close(&one_net), 0, "seed {seed}");
        let mut ranked = made;
        ranked.set_zone_priority(id(11), 1);
        assert_eq!(pours_in_conflict(&ranked, 10_000_000), 0, "seed {seed}");

        // apart from the copper only because of the hole
        let mut filled = PLAIN.zone(&a, 2);
        filled.cutouts.clear();
        let inside_hole = !touch && zones_overlap(&filled, &PLAIN.zone(&b, 3));

        touching += usize::from(touch);
        in_hole += usize::from(inside_hole);
        near += usize::from(close);
        apart += usize::from(!touch && !close);
    }
    // the corpus holds enough of every case for the comparison to say something
    assert!(touching > 300, "{touching}");
    assert!(in_hole > 100, "{in_hole}");
    assert!(near > 100, "{near}");
    assert!(apart > 300, "{apart}");
}

#[test]
fn moving_turning_mirroring_and_renumbering_the_corners_change_no_answer() {
    for seed in 0..PAIRS {
        let (a, b) = pair(seed);
        let mut rng = Rng(seed.wrapping_add(7).wrapping_mul(0xD6E8_FEB8_6659_FD93) | 1);
        let plain = board(PLAIN.zone(&a, 2), PLAIN.zone(&b, 3));
        let want = (pours_in_conflict(&plain, 10_000_000), too_close(&plain));
        let view = View {
            turn: rng.below(2) == 0,
            mirror: rng.below(2) == 0,
            shift: (rng.range(-500, 500), rng.range(-500, 500)),
            start: rng.below(24) as usize,
            reverse: rng.below(2) == 0,
        };
        let moved = board(view.zone(&a, 2), view.zone(&b, 3));
        let got = (pours_in_conflict(&moved, 10_000_000), too_close(&moved));
        assert_eq!(got, want, "seed {seed}");
    }
}
