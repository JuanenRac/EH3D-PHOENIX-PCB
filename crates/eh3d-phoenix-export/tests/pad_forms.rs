// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/tests/pad_forms.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Pads with a form or an offset of their own, the relief a zone says, and the copper that the
//! clearing cuts off inside a pour. The numbers are worked out by hand in the comments.

use std::collections::BTreeMap;

use eh3d_phoenix_board::{
    Board, Component, Footprint, Id, Layer, LayerKind, Net, Pad, PadCopper, PadForm, PadNet,
    PadShape, Segment, Side, Track, Zone, ZoneConnection, ZoneRelief,
};
use eh3d_phoenix_export::{build, verify, FabSet, FileRole, Profile};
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

fn rect(width: i64, height: i64) -> PadShape {
    PadShape::Rect {
        width: nm(width * 1_000),
        height: nm(height * 1_000),
    }
}

fn pad(shape: PadShape, copper: Option<PadCopper>) -> Pad {
    Pad {
        number: "1".into(),
        shape,
        at: um(0, 0),
        rotation: Udeg::ZERO,
        drill: None,
        layers: vec![id(1)],
        roundness: 0,
        plated: true,
        slot: None,
        margins: Default::default(),
        copper,
    }
}

fn board() -> Board {
    let mut b = Board {
        name: "forms".into(),
        outline: vec![um(0, 0), um(20_000, 0), um(20_000, 10_000), um(0, 10_000)],
        ..Board::default()
    };
    b.layers.insert(
        id(1),
        Layer {
            name: "Top".into(),
            kind: LayerKind::Copper,
            side: None,
        },
    );
    b.nets.insert(id(7), Net { name: "N1".into() });
    b.nets.insert(id(8), Net { name: "N2".into() });
    b
}

/// A part with one pad at `(x, y)` micrometres on the net `net`.
fn place(b: &mut Board, n: u16, pad: Pad, x: i64, y: i64, side: Side, net: u16) {
    let mut pads = BTreeMap::new();
    pads.insert(id(n + 1), pad);
    b.footprints.insert(
        id(n + 2),
        Footprint {
            name: format!("F{n}"),
            pads,
        },
    );
    b.components.insert(
        id(n),
        Component {
            refdes: format!("P{n}"),
            value: String::new(),
            symbol: None,
            footprint: id(n + 2),
            at: um(x, y),
            rotation: Udeg::ZERO,
            side,
        },
    );
    b.pad_nets.push(PadNet {
        component: id(n),
        pad: id(n + 1),
        net: id(net),
    });
    b.pad_nets.sort_by_key(|p| p.pad_ref());
}

fn copper_text(set: &FabSet) -> &str {
    set.files
        .iter()
        .find(|f| matches!(f.role, FileRole::Layer { layer, .. } if layer == id(1)))
        .unwrap()
        .text()
}

fn regions(text: &str) -> usize {
    text.lines().filter(|l| l.starts_with("G36")).count()
}

fn octagon() -> Option<PadCopper> {
    Some(PadCopper {
        form: Some(PadForm::Octagon),
        offset: None,
    })
}

#[test]
fn a_board_without_the_new_fields_reads_and_writes_as_before() {
    let mut b = board();
    place(
        &mut b,
        100,
        pad(rect(1_000, 1_000), None),
        5_000,
        5_000,
        Side::Top,
        7,
    );
    let bytes = b.to_bytes().unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert!(!text.contains("copper\":{") && !text.contains("zone_reliefs"));
    assert_eq!(Board::from_bytes(&bytes).unwrap(), b);
}

#[test]
fn the_new_fields_go_to_the_file_and_back() {
    let mut b = board();
    let forms = [
        PadForm::Chamfered {
            ratio: 400,
            corners: 3,
        },
        PadForm::Octagon,
        PadForm::Trapezoid {
            dx: nm(200_000),
            dy: Nm::ZERO,
        },
        PadForm::Custom {
            points: vec![um(-500, -500), um(500, -500), um(0, 500)],
        },
    ];
    for (i, form) in forms.into_iter().enumerate() {
        let copper = Some(PadCopper {
            form: Some(form),
            offset: Some(um(100, 0)),
        });
        let n = 100 + 10 * i as u16;
        place(
            &mut b,
            n,
            pad(rect(1_000, 1_000), copper),
            3_000,
            5_000,
            Side::Top,
            7,
        );
    }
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
    b.set_zone_relief(
        id(50),
        ZoneRelief {
            connection: Some(ZoneConnection::Thermal),
            thermal_gap: Some(nm(300_000)),
            spoke_width: Some(nm(250_000)),
            spokes: Some(2),
        },
    );
    assert!(b.is_consistent(), "{:?}", b.validate());
    let again = Board::from_bytes(&b.to_bytes().unwrap()).unwrap();
    assert_eq!(again, b);
}

#[test]
fn the_room_and_the_ring_follow_the_copper() {
    // copper 2 x 1 mm moved 0.5 mm right of a 0.6 mm hole: from x -0.5 to 1.5
    let mut p = pad(
        rect(2_000, 1_000),
        Some(PadCopper {
            form: None,
            offset: Some(um(500, 0)),
        }),
    );
    p.drill = Some(nm(600_000));
    assert_eq!(p.envelope(), rect(3_000, 1_000));
    // the narrowest copper is above and below the hole: 0.5 - 0.3 = 0.2 mm, twice
    assert_eq!(p.ring2_nm(), Some(400_000));
    // a hole out of the copper has no ring at all
    p.copper = Some(PadCopper {
        form: None,
        offset: Some(um(2_000, 0)),
    });
    assert_eq!(p.ring2_nm(), Some(-600_000));
}

#[test]
fn a_formed_pad_is_a_region_and_is_mirrored_on_the_bottom() {
    let mut b = board();
    let corner = Some(PadCopper {
        form: Some(PadForm::Chamfered {
            ratio: 500,
            corners: 1,
        }),
        offset: Some(um(1_000, 0)),
    });
    place(
        &mut b,
        100,
        pad(rect(1_000, 1_000), corner.clone()),
        5_000,
        5_000,
        Side::Top,
        7,
    );
    let set = build(&b, &Profile::default()).unwrap();
    let text = copper_text(&set);
    assert_eq!(regions(text), 1);
    // the copper runs from x 5.5 to 6.5 and its cut corner starts at (5.75, 5.5)
    assert!(text.contains("X5750000Y5500000"), "{text}");
    assert!(verify(&b, &Profile::default(), &set).is_empty());
    b.components.get_mut(&id(100)).unwrap().side = Side::Bottom;
    let set = build(&b, &Profile::default()).unwrap();
    // mirrored: from x 3.5 to 4.5, the cut corner now at the top right
    assert!(copper_text(&set).contains("X4250000Y5500000"));
}

fn poured() -> Board {
    let mut b = board();
    b.zones.insert(
        id(50),
        Zone {
            net: id(7),
            layer: id(1),
            outline: vec![
                um(1_000, 1_000),
                um(19_000, 1_000),
                um(19_000, 9_000),
                um(1_000, 9_000),
            ],
            clearance: nm(200_000),
            cutouts: Vec::new(),
        },
    );
    b
}

#[test]
fn the_relief_that_a_zone_says_is_cleared_around_its_pads() {
    let mut b = poured();
    place(
        &mut b,
        100,
        pad(rect(1_000, 1_000), octagon()),
        5_000,
        5_000,
        Side::Top,
        7,
    );
    let plain = build(&b, &Profile::default()).unwrap();
    // the zone and the pad
    assert_eq!(regions(copper_text(&plain)), 2);
    b.set_zone_relief(
        id(50),
        ZoneRelief {
            connection: Some(ZoneConnection::Thermal),
            ..ZoneRelief::default()
        },
    );
    let relieved = build(&b, &Profile::default()).unwrap();
    // four gaps around the pad
    assert_eq!(regions(copper_text(&relieved)), 6);
    assert!(verify(&b, &Profile::default(), &relieved).is_empty());
}

/// A pour of N1 with a pad of N1 on the left and a track of N2 across it from edge to edge.
fn split() -> Board {
    let mut b = poured();
    place(
        &mut b,
        100,
        pad(rect(1_000, 1_000), None),
        4_000,
        5_000,
        Side::Top,
        7,
    );
    b.tracks.insert(
        id(60),
        Track {
            net: id(8),
            layer: id(1),
            width: nm(500_000),
            path: vec![Segment::Line {
                start: um(10_000, 0),
                end: um(10_000, 10_000),
            }],
        },
    );
    b
}

#[test]
fn copper_cut_off_from_its_net_is_cleared_only_when_asked() {
    let b = split();
    let mut profile = Profile::default();
    let before = build(&b, &profile).unwrap();
    profile.gerber.zone_cut_island_removal = true;
    let after = build(&b, &profile).unwrap();
    assert!(regions(copper_text(&after)) > regions(copper_text(&before)));
    assert!(verify(&b, &profile, &after).is_empty());
    let found = |set: &FabSet| {
        set.diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-EXPORT-027"))
    };
    assert!(found(&after) && !found(&before));
    // with copper of the net on both sides nothing is cut off
    let mut both = split();
    place(
        &mut both,
        110,
        pad(rect(1_000, 1_000), None),
        16_000,
        5_000,
        Side::Top,
        7,
    );
    let set = build(&both, &profile).unwrap();
    assert!(!found(&set));
}
