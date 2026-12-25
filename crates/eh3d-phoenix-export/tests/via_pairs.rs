// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/tests/via_pairs.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Boards of four and six layers routed with blind and buried vias between listed pairs of layers:
//! the router takes the listed pair (and a through via without one), the rules and the capability
//! profile find nothing wrong, each pair has its drill file, and the Specctra files carry the pairs.

use std::collections::BTreeMap;

use eh3d_phoenix_board::{
    Board, Component, Footprint, Id, Layer, LayerKind, Net, Pad, PadNet, PadShape, Side, Via,
};
use eh3d_phoenix_export::{build, verify, FileRole, Profile};
use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};
use eh3d_phoenix_route::{
    export_dsn, import_ses, route, Element, Mode, RouteRequest, RouteSettings, RuleContext,
};
use eh3d_phoenix_rules::{check_board, dfm_findings, DfmProfile, RuleValues, Severity};

fn id(n: u16) -> Id {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

fn mm(x: i64, y: i64) -> Point {
    Point::from_nm(x * 1_000_000, y * 1_000_000).unwrap()
}

/// A board of 30 by 30 mm with `layers` copper layers (ids from 1) and one net for each entry of
/// `ends`, with a pad on the first layer of the entry at the left and one on the second at the
/// right.
fn board(layers: u16, ends: &[(u16, u16)]) -> Board {
    let mut b = Board {
        name: "pairs".into(),
        outline: vec![mm(0, 0), mm(30, 0), mm(30, 30), mm(0, 30)],
        ..Board::default()
    };
    for n in 1..=layers {
        b.layers.insert(
            id(n),
            Layer {
                name: format!("L{n}"),
                kind: LayerKind::Copper,
                side: None,
            },
        );
        b.copper_stack.push(id(n));
    }
    let mut pads = BTreeMap::new();
    for (i, (from, to)) in ends.iter().enumerate() {
        let i = i as u16;
        let net = id(100 + i);
        b.nets.insert(
            net,
            Net {
                name: format!("N{i}"),
            },
        );
        for (end, (layer, x)) in [(*from, 5), (*to, 25)].into_iter().enumerate() {
            let pad = id(200 + 2 * i + end as u16);
            pads.insert(
                pad,
                Pad {
                    number: format!("{}", 2 * i + end as u16 + 1),
                    shape: PadShape::Circle {
                        diameter: Nm::new(800_000).unwrap(),
                    },
                    at: mm(x, 5 + 7 * i64::from(i)),
                    rotation: Udeg::ZERO,
                    drill: None,
                    layers: vec![id(layer)],
                    roundness: 0,
                    plated: true,
                    slot: None,
                    margins: Default::default(),
                    copper: None,
                },
            );
            b.pad_nets.push(PadNet {
                component: id(300),
                pad,
                net,
            });
        }
    }
    b.pad_nets.sort_by_key(|p| p.pad_ref());
    b.footprints.insert(
        id(301),
        Footprint {
            name: "F".into(),
            pads,
        },
    );
    b.components.insert(
        id(300),
        Component {
            refdes: "U1".into(),
            value: String::new(),
            symbol: None,
            footprint: id(301),
            at: mm(0, 0),
            rotation: Udeg::ZERO,
            side: Side::Top,
        },
    );
    b
}

/// The rules the boards are routed and checked with.
fn rules() -> RuleContext {
    let nm = |v: i64| Nm::new(v).unwrap();
    RuleContext {
        rules: RuleValues {
            min_track_width: nm(200_000),
            min_clearance: nm(150_000),
            min_drill: nm(100_000),
            min_via_diameter: nm(300_000),
            min_annular_ring: nm(100_000),
            min_drill_spacing: nm(200_000),
            min_edge_clearance: nm(250_000),
            ..RuleValues::default()
        },
        ..RuleContext::default()
    }
}

/// Routes every net of the board, one after the other.
fn route_all(b: &mut Board, settings: &RouteSettings, nets: usize) -> Vec<Via> {
    let ctx = rules();
    let mut next = 1000_u16;
    let mut vias = Vec::new();
    for i in 0..nets {
        let pad = |end: usize| Element::PadName {
            refdes: "U1".into(),
            number: (2 * i + end + 1).to_string(),
        };
        let request = RouteRequest {
            from: pad(0),
            to: pad(1),
            layer: None,
            mode: Mode::Around,
        };
        let plan = route(b, &ctx, settings, &request, &mut || {
            next += 1;
            id(next)
        })
        .unwrap_or_else(|e| panic!("net {i}: {e:?}"));
        assert!(plan.complete);
        vias.extend(plan.vias.iter().map(|(_, v)| v.clone()));
        b.apply(&plan.operation).unwrap();
    }
    vias
}

fn spans(b: &Board, vias: &[Via]) -> Vec<(usize, usize)> {
    vias.iter()
        .map(|v| {
            let (lo, hi) = b.via_span(v).unwrap();
            (lo + 1, hi + 1)
        })
        .collect()
}

fn check(b: &Board, profile_lines: &str, files: &[&str]) {
    let ctx = rules();
    let errors: Vec<_> = check_board(b, &ctx.rules)
        .confirmed
        .into_iter()
        .filter(|f| f.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let profile = DfmProfile::parse(&format!("verified = true\n{profile_lines}")).unwrap();
    let dfm = dfm_findings(b, &profile);
    assert!(dfm.confirmed.is_empty(), "{:?}", dfm.confirmed);
    let set = build(b, &Profile::default()).unwrap();
    let written: Vec<&str> = set
        .files
        .iter()
        .filter(|f| matches!(f.role, FileRole::DrillSpan { .. }))
        .map(|f| f.path.as_str())
        .collect();
    assert_eq!(written, files);
    let findings = verify(b, &Profile::default(), &set);
    assert!(findings.is_empty(), "{findings:?}");
}

fn with_pairs(pairs: &str) -> RouteSettings {
    RouteSettings::parse(pairs).unwrap()
}

#[test]
fn without_listed_pairs_every_via_is_a_through_via() {
    let mut b = board(4, &[(1, 2)]);
    let vias = route_all(&mut b, &RouteSettings::default(), 1);
    assert_eq!(spans(&b, &vias), vec![(1, 4)]);
    check(&b, "forbid_blind_vias = true\n", &[]);
}

#[test]
fn a_board_of_four_layers_takes_blind_and_buried_vias() {
    let lines = "via_pair = 1-2\nvia_pair = 2-3\nvia_pair = 3-4\n";
    let mut b = board(4, &[(1, 2), (2, 3), (4, 3), (1, 4)]);
    let vias = route_all(&mut b, &with_pairs(lines), 4);
    assert_eq!(spans(&b, &vias), vec![(1, 2), (2, 3), (3, 4), (1, 4)]);
    check(
        &b,
        lines,
        &[
            "layers/drill_pth_blind_1-2.drl",
            "layers/drill_pth_blind_3-4.drl",
            "layers/drill_pth_buried_2-3.drl",
        ],
    );
    // a profile that offers one pair only refuses the two others
    let profile = DfmProfile::parse("verified = true\nvia_pair = 1-2\n").unwrap();
    assert_eq!(dfm_findings(&b, &profile).confirmed.len(), 2);
}

#[test]
fn a_board_of_six_layers_takes_pairs_with_their_own_sizes() {
    let lines = "via_pair = 1-2,100000,350000\nvia_pair = 3-4\nvia_pair = 5-6\n";
    let settings = with_pairs(lines);
    let mut b = board(6, &[(1, 2), (3, 4), (6, 5), (1, 6)]);
    let vias = route_all(&mut b, &settings, 4);
    assert_eq!(spans(&b, &vias), vec![(1, 2), (3, 4), (5, 6), (1, 6)]);
    assert_eq!(vias[0].drill.get(), 100_000);
    assert_eq!(vias[0].diameter.get(), 350_000);
    assert_eq!(vias[3].drill.get(), 300_000);
    check(
        &b,
        lines,
        &[
            "layers/drill_pth_blind_1-2.drl",
            "layers/drill_pth_blind_5-6.drl",
            "layers/drill_pth_buried_3-4.drl",
        ],
    );

    // the design file has a padstack for each pair, with copper on its layers only
    let ctx = RuleContext::default();
    let dsn = export_dsn(&b, &ctx, &settings).unwrap().text;
    let start = dsn.find("(padstack \"Via_350000_100000_1-2_nm\"").unwrap();
    let stack = &dsn[start..start + dsn[start..].find("(attach off)").unwrap()];
    assert!(stack.contains(" L1 ") && stack.contains(" L2 ") && !stack.contains(" L3 "));
    assert!(dsn.contains("(via \"Via_600000_300000_3-4_nm\")"));
    assert!(dsn.contains("(via Via_600000_300000_nm)"));

    // and a session that answers with one of them gives a via of those layers
    let session = "(session s (routes (resolution um 1000) (network_out (net N1 \
                   (via Via_600000_300000_3-4_nm 15000000 25000000)))))";
    let mut next = 2000_u16;
    let plan = import_ses(&b, &ctx, &settings, session, &mut || {
        next += 1;
        id(next)
    })
    .unwrap();
    let mut after = b.clone();
    plan.apply(&mut after).unwrap();
    let added: Vec<Via> = after
        .vias
        .iter()
        .filter(|(key, _)| !b.vias.contains_key(key))
        .map(|(_, v)| v.clone())
        .collect();
    assert_eq!(spans(&after, &added), vec![(3, 4)]);
}

#[test]
fn a_larger_clearance_of_a_zone_is_asked_of_the_autorouter() {
    let mut b = board(4, &[(1, 4)]);
    let ctx = RuleContext::default();
    let settings = RouteSettings::default();
    let plain = export_dsn(&b, &ctx, &settings).unwrap().text;
    assert!(!plain.contains("area_wire"));
    b.zones.insert(
        id(900),
        eh3d_phoenix_board::Zone {
            net: id(100),
            layer: id(2),
            outline: vec![mm(1, 1), mm(29, 1), mm(29, 29)],
            clearance: Nm::new(700_000).unwrap(),
            cutouts: Vec::new(),
        },
    );
    let dsn = export_dsn(&b, &ctx, &settings).unwrap();
    assert!(dsn
        .text
        .contains("(clearance 701000 (type area_wire area_via))"));
    assert!(dsn.notes.iter().any(|n| n.contains("701000")));
}
