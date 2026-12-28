// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/tests/via_spans.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The Gerber and drill files keep every via on its own layers: a pad and a clearing only on the
//! layers it spans, one hole in the drill file of its span and in no other, and nothing at all
//! when the board does not say which layers a via joins (a wrong file would be a short or an open
//! connection). The board is 30 by 10 mm with four copper layers, a through via at x = 5 mm, a
//! blind 1-2 at 10 mm, a buried 2-3 at 15 mm and a blind 3-4 at 20 mm, all of net `V`, and a pour
//! of net `P` on every layer.

use std::collections::BTreeSet;

use eh3d_parser_gerber::{Operation, Polarity};
use eh3d_phoenix_board::{Board, Id, Layer, LayerKind, Net, Via, Zone};
use eh3d_phoenix_export::camjob::{write_job, JobContent, JobFile};
use eh3d_phoenix_export::{build, verify, ExportError, FileRole, Profile};
use eh3d_phoenix_model::{Nm, ObjectId, Point};

fn id(n: u16) -> Id {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

fn mm(x: i64, y: i64) -> Point {
    Point::from_nm(x * 1_000_000, y * 1_000_000).unwrap()
}

/// The vias: x in millimetres and the layers joined, from 1.
const VIAS: [(i64, u16, u16); 4] = [(5, 1, 4), (10, 1, 2), (15, 2, 3), (20, 3, 4)];

fn board() -> Board {
    let mut b = Board {
        name: "spans".into(),
        outline: vec![mm(0, 0), mm(30, 0), mm(30, 10), mm(0, 10)],
        ..Board::default()
    };
    b.nets.insert(id(50), Net { name: "V".into() });
    b.nets.insert(id(51), Net { name: "P".into() });
    for n in 1..=4 {
        b.layers.insert(
            id(n),
            Layer {
                name: format!("L{n}"),
                kind: LayerKind::Copper,
                side: None,
            },
        );
        b.copper_stack.push(id(n));
        b.zones.insert(
            id(60 + n),
            Zone {
                net: id(51),
                layer: id(n),
                outline: vec![mm(1, 1), mm(29, 1), mm(29, 9), mm(1, 9)],
                clearance: Nm::new(200_000).unwrap(),
                cutouts: Vec::new(),
            },
        );
    }
    for (i, (x, from, to)) in VIAS.iter().enumerate() {
        b.vias.insert(
            id(100 + i as u16),
            Via {
                net: id(50),
                at: mm(*x, 5),
                drill: Nm::new(300_000).unwrap(),
                diameter: Nm::new(600_000).unwrap(),
                from_layer: id(*from),
                to_layer: id(*to),
            },
        );
    }
    b
}

/// The x of every flash of a Gerber text, in millimetres: the dark ones and the clear ones.
fn flashes(text: &str) -> (BTreeSet<i64>, BTreeSet<i64>) {
    let read = eh3d_parser_gerber::parse(text);
    assert!(read.is_clean());
    let (mut dark, mut clear) = (BTreeSet::new(), BTreeSet::new());
    let mut clearing = false;
    for command in &read.commands {
        match &command.op {
            Operation::Polarity(p) => clearing = matches!(p, Polarity::Clear),
            Operation::Flash { at } => {
                let x = at.x.round() as i64;
                if clearing {
                    clear.insert(x);
                } else {
                    dark.insert(x);
                }
            }
            _ => {}
        }
    }
    (dark, clear)
}

/// The x of every hole of an Excellon text, in millimetres.
fn holes(text: &str) -> Vec<i64> {
    let read = eh3d_parser_excellon::parse(text);
    assert!(read.is_clean());
    read.drills.iter().map(|h| h.at.x.round() as i64).collect()
}

/// What the copper layer `n` (from 1) must hold: the vias that span it.
fn spanning(n: u16) -> BTreeSet<i64> {
    VIAS.iter()
        .filter(|(_, from, to)| (*from..=*to).contains(&n))
        .map(|(x, _, _)| *x)
        .collect()
}

#[test]
fn every_copper_layer_has_pads_and_clearings_of_the_vias_that_span_it_only() {
    let b = board();
    let set = build(&b, &Profile::default()).unwrap();
    for n in 1..=4 {
        let file = set
            .files
            .iter()
            .find(|f| matches!(f.role, FileRole::Layer { layer, .. } if layer == id(n)))
            .unwrap();
        let (dark, clear) = flashes(file.text());
        assert_eq!(dark, spanning(n), "pads of layer {n}");
        assert_eq!(clear, spanning(n), "clearings of layer {n}");
    }
    assert!(verify(&b, &Profile::default(), &set).is_empty());
}

#[test]
fn every_via_is_drilled_once_in_the_file_of_its_span() {
    let set = build(&board(), &Profile::default()).unwrap();
    let drills: Vec<(&str, Vec<i64>)> = set
        .files
        .iter()
        .filter(|f| {
            matches!(
                f.role,
                FileRole::Drill { .. } | FileRole::DrillSpan { .. } | FileRole::DrillMixed
            )
        })
        .map(|f| (f.path.as_str(), holes(f.text())))
        .collect();
    assert_eq!(
        drills,
        vec![
            ("layers/drill_pth.drl", vec![5]),
            ("layers/drill_pth_blind_1-2.drl", vec![10]),
            ("layers/drill_pth_blind_3-4.drl", vec![20]),
            ("layers/drill_pth_buried_2-3.drl", vec![15]),
        ]
    );
}

#[test]
fn an_output_job_writes_the_drill_files_of_the_blind_and_buried_vias_too() {
    let drill = |name: &str, plated: bool, non_plated: bool| JobFile {
        name: name.into(),
        content: JobContent::Drill { plated, non_plated },
    };
    let done = write_job(
        &board(),
        &Profile::default(),
        &[drill("d.drd", true, false), drill("m.drd", true, true)],
    )
    .unwrap();
    let written: Vec<(&str, Vec<i64>)> = done
        .files
        .iter()
        .map(|f| {
            let text = std::str::from_utf8(&f.bytes).unwrap();
            (f.name.as_str(), holes(text))
        })
        .collect();
    assert_eq!(
        written,
        vec![
            ("d.drd", vec![5]),
            ("d_blind_1-2.drd", vec![10]),
            ("d_blind_3-4.drd", vec![20]),
            ("d_buried_2-3.drd", vec![15]),
            ("m.drd", vec![5]),
        ]
    );
    // a name of the job that a span file needs is refused, never written over
    let clash = write_job(
        &board(),
        &Profile::default(),
        &[
            drill("d_blind_1-2.drd", false, true),
            drill("d.drd", true, false),
        ],
    );
    assert!(matches!(clash, Err(ExportError::Profile(_))));
}

#[test]
fn nothing_is_written_when_the_layers_of_a_via_cannot_be_told() {
    let mut without_stack = board();
    without_stack.copper_stack.clear();
    let mut short_stack = board();
    short_stack.copper_stack.remove(2);
    let mut one_layer_via = board();
    one_layer_via.vias.get_mut(&id(101)).unwrap().to_layer = id(1);
    let mut unknown_end = board();
    unknown_end.vias.get_mut(&id(101)).unwrap().to_layer = id(9);
    for b in [without_stack, short_stack, one_layer_via, unknown_end] {
        let error = build(&b, &Profile::default()).unwrap_err();
        assert!(matches!(error, ExportError::ViaLayers(_)), "{error}");
        assert_eq!(error.code(), "PHOENIX-EXPORT-034");
        let job = [JobFile {
            name: "d.drd".into(),
            content: JobContent::Drill {
                plated: true,
                non_plated: false,
            },
        }];
        let error = write_job(&b, &Profile::default(), &job).unwrap_err();
        assert_eq!(error.code(), "PHOENIX-EXPORT-034");
    }
    // a board of two layers needs no stack-up: every via goes through it
    let mut two = board();
    two.copper_stack.clear();
    two.layers.remove(&id(3));
    two.layers.remove(&id(4));
    two.zones.clear();
    two.vias.retain(|key, _| *key == id(101));
    assert!(build(&two, &Profile::default()).is_ok());
}
