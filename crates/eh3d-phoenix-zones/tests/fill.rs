// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-zones/tests/fill.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The fill of zones on small boards made by hand, with areas worked out on paper.

use std::collections::BTreeMap;

use eh3d_phoenix_board::{
    Board, Component, Footprint, Id, Keepout, KeepoutKind, KeepoutSide, Layer, LayerKind, Net, Pad,
    PadNet, PadShape, Side, Via, Zone,
};
use eh3d_phoenix_model::{Nm, Point, Udeg};
use eh3d_phoenix_zones::codes::{
    CLEARANCE_VIOLATED, FILL_EMPTY, ISLAND_KEPT, ISLAND_UNCONNECTED, OUTSIDE_OUTLINE, PRIORITY_TIE,
    RELIEF_IMPOSSIBLE, ZONE_FILE_INVALID, ZONE_NOT_FOUND,
};
use eh3d_phoenix_zones::{
    check_fill, fill_board, fill_file_json, fill_json, has_errors, FillReport, IslandAction,
    ZoneFile, ZoneRules, ZoneSettings,
};

const MM: i64 = 1_000_000;

fn id(n: u8) -> Id {
    format!("01890a5d-ac96-7ab2-80e2-4536629c13{n:02x}")
        .parse()
        .unwrap()
}

fn pt(x: i64, y: i64) -> Point {
    Point::from_nm(x, y).unwrap()
}

fn nm(v: i64) -> Nm {
    Nm::new(v).unwrap()
}

fn square(x0: i64, y0: i64, x1: i64, y1: i64) -> Vec<Point> {
    vec![pt(x0, y0), pt(x1, y0), pt(x1, y1), pt(x0, y1)]
}

const LAYER: u8 = 1;
const NET_A: u8 = 2;
const NET_B: u8 = 3;

/// A board of 20 mm by 20 mm with one copper layer and two nets.
fn base_board() -> Board {
    let mut board = Board {
        name: "test".to_owned(),
        outline: square(0, 0, 20 * MM, 20 * MM),
        ..Board::default()
    };
    board.layers.insert(
        id(LAYER),
        Layer {
            name: "F.Cu".to_owned(),
            kind: LayerKind::Copper,
            side: None,
        },
    );
    board.nets.insert(
        id(NET_A),
        Net {
            name: "GND".to_owned(),
        },
    );
    board.nets.insert(
        id(NET_B),
        Net {
            name: "SIG".to_owned(),
        },
    );
    board
}

fn add_zone(board: &mut Board, n: u8, net: u8, outline: Vec<Point>) -> Id {
    let zone = id(n);
    board.zones.insert(
        zone,
        Zone {
            net: id(net),
            layer: id(LAYER),
            outline,
            clearance: nm(200_000),
            cutouts: Vec::new(),
        },
    );
    zone
}

fn add_via(board: &mut Board, n: u8, net: u8, x: i64, y: i64) {
    board.vias.insert(
        id(n),
        Via {
            net: id(net),
            at: pt(x, y),
            drill: nm(300_000),
            diameter: nm(MM),
            from_layer: id(LAYER),
            to_layer: id(LAYER),
        },
    );
}

fn rules() -> ZoneRules {
    ZoneRules {
        min_clearance_nm: 200_000,
        min_edge_clearance_nm: 0,
        min_hole_clearance_nm: 0,
        class_clearance_nm: BTreeMap::new(),
    }
}

fn settings() -> ZoneSettings {
    ZoneSettings {
        keep_unconnected_islands: true,
        min_island_area_nm2: 0,
        ..ZoneSettings::default()
    }
}

fn run(board: &Board) -> FillReport {
    fill_board(board, &rules(), &settings(), None).unwrap()
}

fn inside(polygon: &[[i64; 2]], x: i64, y: i64) -> bool {
    let n = polygon.len();
    (0..n).all(|i| {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        let cross = i128::from(b[0] - a[0]) * i128::from(y - a[1])
            - i128::from(b[1] - a[1]) * i128::from(x - a[0]);
        cross >= 0
    })
}

fn covered(report: &FillReport, x: i64, y: i64) -> bool {
    report
        .fill
        .zones
        .iter()
        .flat_map(|z| z.polygons.iter())
        .any(|p| inside(p, x, y))
}

fn covered_in(report: &FillReport, zone: Id, x: i64, y: i64) -> bool {
    report
        .fill
        .zones
        .iter()
        .filter(|z| z.zone == zone)
        .flat_map(|z| z.polygons.iter())
        .any(|p| inside(p, x, y))
}

#[test]
fn a_zone_alone_is_filled_with_its_own_outline() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    let report = run(&board);
    assert_eq!(report.fill.zones.len(), 1);
    let zone = &report.fill.zones[0];
    assert_eq!(
        zone.polygons,
        vec![vec![
            [MM, MM],
            [19 * MM, MM],
            [19 * MM, 19 * MM],
            [MM, 19 * MM]
        ]]
    );
    assert_eq!(zone.area_nm2, 324_000_000_000_000);
    assert_eq!(report.stats[0].islands_kept, 1);
    assert!(report.findings.is_empty(), "{:?}", report.findings);
}

#[test]
fn a_via_of_another_net_leaves_a_hole_that_keeps_the_clearance() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    add_via(&mut board, 20, NET_B, 10 * MM, 10 * MM);
    let report = run(&board);
    let zone = &report.fill.zones[0];
    // the hole holds a circle of 0.7 mm radius and is a polygon around it
    let hole = 324_000_000_000_000 - zone.area_nm2;
    assert!(
        hole > 1_500_000_000_000 && hole < 1_600_000_000_000,
        "{hole}"
    );
    assert!(!covered(&report, 10 * MM, 10 * MM));
    assert!(!covered(&report, 10 * MM + 650_000, 10 * MM));
    assert!(covered(&report, 10 * MM + 800_000, 10 * MM));
    assert!(covered(&report, 2 * MM, 2 * MM));
    // measured again against the board, the fill breaks no rule
    let findings = check_fill(&board, &rules(), &settings(), &report.fill).unwrap();
    assert!(!has_errors(&findings), "{findings:?}");
}

#[test]
fn the_same_board_gives_the_same_bytes() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    add_via(&mut board, 20, NET_B, 10 * MM, 10 * MM);
    add_via(&mut board, 21, NET_B, 5 * MM, 12 * MM);
    let first = run(&board);
    let second = run(&board);
    assert_eq!(first, second);
    assert_eq!(fill_json(&first), fill_json(&second));
    assert_eq!(fill_file_json(&first), fill_file_json(&second));
}

#[test]
fn a_fill_that_covers_a_via_is_found_by_the_check() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    add_via(&mut board, 20, NET_B, 10 * MM, 10 * MM);
    let mut report = run(&board);
    report.fill.zones[0].polygons = vec![vec![
        [MM, MM],
        [19 * MM, MM],
        [19 * MM, 19 * MM],
        [MM, 19 * MM],
    ]];
    let findings = check_fill(&board, &rules(), &settings(), &report.fill).unwrap();
    assert!(
        findings.iter().any(|f| f.code == CLEARANCE_VIOLATED),
        "{findings:?}"
    );
    assert!(has_errors(&findings));
}

#[test]
fn a_fill_outside_the_zone_is_found_by_the_check() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    let mut report = run(&board);
    report.fill.zones[0].polygons = vec![vec![
        [MM, MM],
        [25 * MM, MM],
        [25 * MM, 19 * MM],
        [MM, 19 * MM],
    ]];
    let findings = check_fill(&board, &rules(), &settings(), &report.fill).unwrap();
    assert!(
        findings.iter().any(|f| f.code == OUTSIDE_OUTLINE),
        "{findings:?}"
    );
}

#[test]
fn a_fill_for_another_board_is_refused() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    let mut report = run(&board);
    report.fill.board = "other".to_owned();
    assert!(check_fill(&board, &rules(), &settings(), &report.fill).is_err());
}

#[test]
fn an_l_shaped_zone_keeps_its_whole_area() {
    let mut board = base_board();
    let l = vec![
        pt(MM, MM),
        pt(3 * MM, MM),
        pt(3 * MM, 2 * MM),
        pt(2 * MM, 2 * MM),
        pt(2 * MM, 3 * MM),
        pt(MM, 3 * MM),
    ];
    add_zone(&mut board, 10, NET_A, l);
    let report = run(&board);
    let zone = &report.fill.zones[0];
    assert_eq!(zone.area_nm2, 3_000_000_000_000);
    assert!(zone.polygons.len() > 1);
    assert_eq!(report.stats[0].islands_kept, 1);
}

#[test]
fn the_zone_of_the_higher_priority_is_filled_first_and_the_other_keeps_away() {
    let mut board = base_board();
    let low = add_zone(&mut board, 10, NET_A, square(MM, MM, 11 * MM, 11 * MM));
    let high = add_zone(
        &mut board,
        11,
        NET_B,
        square(6 * MM, 6 * MM, 16 * MM, 16 * MM),
    );
    let text = format!(
        "{{\"format\":\"phoenix-zones/1\",\"zones\":[{{\"zone\":\"{high}\",\"priority\":1}}]}}"
    );
    let file = ZoneFile::from_json(&text).unwrap();
    let report = fill_board(&board, &rules(), &settings(), Some(&file)).unwrap();
    let area = |zone: Id| {
        report
            .fill
            .zones
            .iter()
            .find(|z| z.zone == zone)
            .map(|z| z.area_nm2)
            .unwrap()
    };
    assert_eq!(area(high), 100_000_000_000_000);
    // the low zone loses the square of 5 mm and a strip of 0.2 mm around it, with a rounded corner
    let low_area = area(low);
    assert!(
        low_area > 72_900_000_000_000 && low_area < 73_000_000_000_000,
        "{low_area}"
    );
    assert!(!covered_in(&report, low, 9 * MM, 9 * MM));
    assert!(!covered_in(&report, low, 5_900_000, 9 * MM));
    assert!(covered_in(&report, low, 3 * MM, 3 * MM));
    assert!(covered_in(&report, high, 9 * MM, 9 * MM));
    let findings = check_fill(&board, &rules(), &settings(), &report.fill).unwrap();
    assert!(!has_errors(&findings), "{findings:?}");
}

#[test]
fn the_priority_of_the_board_is_used_when_the_zone_file_gives_none() {
    let mut board = base_board();
    let low = add_zone(&mut board, 10, NET_A, square(MM, MM, 11 * MM, 11 * MM));
    let high = add_zone(
        &mut board,
        11,
        NET_B,
        square(6 * MM, 6 * MM, 16 * MM, 16 * MM),
    );
    board.set_zone_priority(high, 1);
    let report = run(&board);
    assert!(
        !report.findings.iter().any(|f| f.code == PRIORITY_TIE),
        "{:?}",
        report.findings
    );
    assert!(!covered_in(&report, low, 9 * MM, 9 * MM));
    assert!(covered_in(&report, high, 9 * MM, 9 * MM));
    assert!(covered_in(&report, low, 3 * MM, 3 * MM));
}

#[test]
fn two_zones_of_different_nets_with_the_same_priority_that_overlap_are_a_warning() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 11 * MM, 11 * MM));
    add_zone(
        &mut board,
        11,
        NET_B,
        square(6 * MM, 6 * MM, 16 * MM, 16 * MM),
    );
    let report = run(&board);
    assert!(
        report.findings.iter().any(|f| f.code == PRIORITY_TIE),
        "{:?}",
        report.findings
    );
}

#[test]
fn zones_of_different_nets_with_the_same_priority_never_share_copper() {
    let mut board = base_board();
    let a = add_zone(&mut board, 10, NET_A, square(MM, MM, 11 * MM, 11 * MM));
    let b = add_zone(
        &mut board,
        11,
        NET_B,
        square(6 * MM, 6 * MM, 16 * MM, 16 * MM),
    );
    let report = run(&board);
    // the area both ask for gets no copper, the rest of each is poured
    assert!(!covered(&report, 8 * MM, 8 * MM));
    assert!(covered_in(&report, a, 3 * MM, 3 * MM));
    assert!(covered_in(&report, b, 14 * MM, 14 * MM));
    let findings = check_fill(&board, &rules(), &settings(), &report.fill).unwrap();
    assert!(!has_errors(&findings), "{findings:?}");
}

#[test]
fn the_holes_of_a_zone_in_the_board_get_no_copper_and_may_hold_another_zone() {
    let mut board = base_board();
    let outer = add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    board.zones.get_mut(&outer).unwrap().cutouts = vec![square(5 * MM, 5 * MM, 15 * MM, 15 * MM)];
    let report = run(&board);
    assert!(!covered(&report, 10 * MM, 10 * MM));
    assert!(covered_in(&report, outer, 3 * MM, 3 * MM));
    let inner = add_zone(
        &mut board,
        11,
        NET_B,
        square(7 * MM, 7 * MM, 13 * MM, 13 * MM),
    );
    let report = run(&board);
    assert!(covered_in(&report, inner, 10 * MM, 10 * MM));
    assert!(covered_in(&report, outer, 3 * MM, 3 * MM));
    let findings = check_fill(&board, &rules(), &settings(), &report.fill).unwrap();
    assert!(!has_errors(&findings), "{findings:?}");
}

#[test]
fn the_check_finds_two_fills_of_different_nets_over_each_other() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 11 * MM, 11 * MM));
    add_zone(
        &mut board,
        11,
        NET_B,
        square(6 * MM, 6 * MM, 16 * MM, 16 * MM),
    );
    let mut report = run(&board);
    // copper of each zone over the area of the other, as an older fill file could hold it
    for filled in &mut report.fill.zones {
        let zone = &board.zones[&filled.zone];
        filled.polygons = vec![zone
            .outline
            .iter()
            .map(|p| [p.x_nm.get(), p.y_nm.get()])
            .collect()];
    }
    let findings = check_fill(&board, &rules(), &settings(), &report.fill).unwrap();
    assert!(
        findings
            .iter()
            .any(|f| f.code == CLEARANCE_VIOLATED && f.detail.starts_with("the fill of zone")),
        "{findings:?}"
    );
}

#[test]
fn a_zone_named_in_the_file_but_not_on_the_board_stops_the_fill() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    let ghost = id(99);
    let text = format!("{{\"format\":\"phoenix-zones/1\",\"zones\":[{{\"zone\":\"{ghost}\"}}]}}");
    let file = ZoneFile::from_json(&text).unwrap();
    let error = fill_board(&board, &rules(), &settings(), Some(&file)).unwrap_err();
    assert_eq!(error.code, ZONE_NOT_FOUND);
}

#[test]
fn a_zone_that_is_swallowed_by_copper_of_another_net_is_empty() {
    let mut board = base_board();
    add_zone(
        &mut board,
        10,
        NET_A,
        square(9_600_000, 9_600_000, 10_400_000, 10_400_000),
    );
    add_via(&mut board, 20, NET_B, 10 * MM, 10 * MM);
    let report = run(&board);
    assert!(report.fill.zones[0].polygons.is_empty());
    assert!(report.findings.iter().any(|f| f.code == FILL_EMPTY));
}

/// A footprint with one round pad of 1 mm, a component of the net on it and the net of the pad.
fn add_pad_of_a(board: &mut Board, x: i64, y: i64) {
    let footprint = id(30);
    let pad = id(31);
    let component = id(32);
    let mut pads = BTreeMap::new();
    pads.insert(
        pad,
        Pad {
            number: "1".to_owned(),
            shape: PadShape::Circle { diameter: nm(MM) },
            at: pt(0, 0),
            rotation: Udeg::ZERO,
            drill: None,
            layers: vec![id(LAYER)],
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
            name: "round".to_owned(),
            pads,
        },
    );
    board.components.insert(
        component,
        Component {
            refdes: "C1".to_owned(),
            value: "1u".to_owned(),
            symbol: None,
            footprint,
            at: pt(x, y),
            rotation: Udeg::ZERO,
            side: Side::Top,
        },
    );
    board.pad_nets.push(PadNet {
        component,
        pad,
        net: id(NET_A),
    });
}

#[test]
fn a_pad_of_the_net_gets_a_thermal_relief_with_four_spokes() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    add_pad_of_a(&mut board, 10 * MM, 10 * MM);
    // the zone is joined to the pad, so the default of dropping loose islands applies
    let strict = ZoneSettings::default();
    let report = fill_board(&board, &rules(), &strict, None).unwrap();
    assert!(report.fill.zones[0].polygons.len() > 1);
    // along an axis the copper runs up to the pad: that is a spoke
    assert!(covered(&report, 10 * MM + 600_000, 10 * MM));
    assert!(covered(&report, 10 * MM, 10 * MM - 600_000));
    // on the diagonal, inside the ring, there is a gap
    assert!(!covered(&report, 10 * MM + 400_000, 10 * MM + 400_000));
    assert!(!covered(&report, 10 * MM - 400_000, 10 * MM + 400_000));
    // outside the ring the copper is whole again
    assert!(covered(&report, 10 * MM + 900_000, 10 * MM + 900_000));
    assert!(report.findings.is_empty(), "{:?}", report.findings);
}

#[test]
fn a_solid_connection_leaves_no_gap_around_the_pad() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    add_pad_of_a(&mut board, 10 * MM, 10 * MM);
    let text = format!(
        "{{\"format\":\"phoenix-zones/1\",\"zones\":[{{\"zone\":\"{}\",\"connection\":\"solid\"}}]}}",
        id(10)
    );
    let file = ZoneFile::from_json(&text).unwrap();
    let report = fill_board(&board, &rules(), &settings(), Some(&file)).unwrap();
    assert_eq!(report.fill.zones[0].polygons.len(), 1);
    assert!(covered(&report, 10 * MM + 400_000, 10 * MM + 400_000));
}

#[test]
fn a_pad_that_is_not_joined_is_kept_apart_like_other_copper() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    add_pad_of_a(&mut board, 10 * MM, 10 * MM);
    let text = format!(
        "{{\"format\":\"phoenix-zones/1\",\"zones\":[{{\"zone\":\"{}\",\"connection\":\"none\"}}]}}",
        id(10)
    );
    let file = ZoneFile::from_json(&text).unwrap();
    let report = fill_board(&board, &rules(), &settings(), Some(&file)).unwrap();
    assert!(!covered(&report, 10 * MM + 600_000, 10 * MM));
    assert!(covered(&report, 10 * MM + 800_000, 10 * MM));
}

#[test]
fn an_island_with_no_copper_of_the_net_is_dropped_unless_asked_to_keep() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    let strict = ZoneSettings {
        min_island_area_nm2: 0,
        ..ZoneSettings::default()
    };
    let report = fill_board(&board, &rules(), &strict, None).unwrap();
    assert!(report.fill.zones[0].polygons.is_empty());
    assert_eq!(report.stats[0].islands_removed, 1);
    assert!(report.findings.iter().any(|f| f.code == FILL_EMPTY));
}

#[test]
fn a_cutout_of_the_zone_file_is_kept_away_from() {
    let mut board = base_board();
    let zone = add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    let text = format!(
        "{{\"format\":\"phoenix-zones/1\",\"zones\":[{{\"zone\":\"{zone}\",\"cutouts\":[[[8000000,8000000],[12000000,8000000],[12000000,12000000],[8000000,12000000]]]}}]}}"
    );
    let file = ZoneFile::from_json(&text).unwrap();
    let report = fill_board(&board, &rules(), &settings(), Some(&file)).unwrap();
    assert!(!covered(&report, 10 * MM, 10 * MM));
    assert!(covered(&report, 6 * MM, 10 * MM));
    assert!(covered(&report, 14 * MM, 10 * MM));
    // 18 mm by 18 mm less the hole of 4 mm by 4 mm
    assert_eq!(report.fill.zones[0].area_nm2, 308_000_000_000_000);
    assert!(report.findings.is_empty(), "{:?}", report.findings);
    let findings = check_fill(&board, &rules(), &settings(), &report.fill).unwrap();
    assert!(!has_errors(&findings), "{findings:?}");
}

#[test]
fn a_cutout_that_is_not_a_polygon_stops_the_fill_of_that_zone() {
    let mut board = base_board();
    let zone = add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    let text = format!(
        "{{\"format\":\"phoenix-zones/1\",\"zones\":[{{\"zone\":\"{zone}\",\"cutouts\":[[[8000000,8000000],[12000000,8000000],[16000000,8000000]]]}}]}}"
    );
    let file = ZoneFile::from_json(&text).unwrap();
    let report = fill_board(&board, &rules(), &settings(), Some(&file)).unwrap();
    assert!(report.fill.zones.is_empty());
    assert!(has_errors(&report.findings));
    let two = format!(
        "{{\"format\":\"phoenix-zones/1\",\"zones\":[{{\"zone\":\"{zone}\",\"cutouts\":[[[1,1],[2,2]]]}}]}}"
    );
    assert_eq!(
        ZoneFile::from_json(&two).unwrap_err().code,
        ZONE_FILE_INVALID
    );
    let spokes = format!(
        "{{\"format\":\"phoenix-zones/1\",\"zones\":[{{\"zone\":\"{zone}\",\"thermal_spokes\":3}}]}}"
    );
    assert_eq!(
        ZoneFile::from_json(&spokes).unwrap_err().code,
        ZONE_FILE_INVALID
    );
}

#[test]
fn a_zone_of_the_file_has_its_own_thermal_relief() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    add_pad_of_a(&mut board, 10 * MM, 10 * MM);
    let text = format!(
        "{{\"format\":\"phoenix-zones/1\",\"zones\":[{{\"zone\":\"{}\",\"thermal_spokes\":2}}]}}",
        id(10)
    );
    let file = ZoneFile::from_json(&text).unwrap();
    let strict = ZoneSettings::default();
    let report = fill_board(&board, &rules(), &strict, Some(&file)).unwrap();
    // two spokes along x: the copper runs up to the pad along x and not along y
    assert!(covered(&report, 10 * MM + 600_000, 10 * MM));
    assert!(!covered(&report, 10 * MM, 10 * MM - 600_000));
    // spokes wider than the ring: the relief cannot be made and the pad is joined solid
    let wide = format!(
        "{{\"format\":\"phoenix-zones/1\",\"zones\":[{{\"zone\":\"{}\",\"thermal_spoke_width_nm\":10000000}}]}}",
        id(10)
    );
    let file = ZoneFile::from_json(&wide).unwrap();
    let report = fill_board(&board, &rules(), &strict, Some(&file)).unwrap();
    assert!(report.findings.iter().any(|f| f.code == RELIEF_IMPOSSIBLE));
    assert!(covered(&report, 10 * MM + 400_000, 10 * MM + 400_000));
}

#[test]
fn an_island_with_no_copper_of_the_net_is_kept_with_a_warning_that_gives_its_place() {
    let mut board = base_board();
    let zone = add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    let warn = ZoneSettings {
        min_island_area_nm2: 0,
        unconnected_island_action: IslandAction::Warn,
        ..ZoneSettings::default()
    };
    let report = fill_board(&board, &rules(), &warn, None).unwrap();
    // the whole zone stays: 18 mm by 18 mm
    assert_eq!(report.fill.zones[0].area_nm2, 324_000_000_000_000);
    assert_eq!(report.stats[0].islands_kept, 1);
    assert_eq!(report.stats[0].islands_removed, 0);
    let kept: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.code == ISLAND_KEPT)
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].zone, Some(zone));
    // the mean of the four corners of the square is its centre, (10 mm, 10 mm)
    assert!(
        kept[0].detail.contains("(10000000, 10000000)"),
        "{}",
        kept[0].detail
    );
    assert!(kept[0].detail.contains("324000000000000 square nm"));
    // the check warns about the same island, and the other two actions say what they did
    let findings = check_fill(&board, &rules(), &warn, &report.fill).unwrap();
    assert!(findings.iter().any(|f| f.code == ISLAND_UNCONNECTED));
    let keep = ZoneSettings {
        unconnected_island_action: IslandAction::Keep,
        ..warn.clone()
    };
    let report = fill_board(&board, &rules(), &keep, None).unwrap();
    assert!(report.findings.iter().all(|f| f.code != ISLAND_KEPT));
    assert_eq!(report.fill.zones[0].area_nm2, 324_000_000_000_000);
    let findings = check_fill(&board, &rules(), &keep, &report.fill).unwrap();
    assert!(findings.iter().all(|f| f.code != ISLAND_UNCONNECTED));
}

#[test]
fn an_arc_in_the_outline_of_the_board_is_kept_away_from_by_the_fill() {
    use eh3d_phoenix_board::OutlineArc;
    let mut board = base_board();
    // the bottom edge, from (0, 0) to (20, 0), is an arc turned clockwise by 180 degrees: a half
    // circle of radius 10 mm about (10, 0) that bulges into the board up to (10, 10), so the part
    // of the square under the arc is not board
    board.outline_arcs = vec![OutlineArc {
        edge: 0,
        sweep: Udeg::new(-180_000_000).unwrap(),
    }];
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    let rules = ZoneRules {
        min_edge_clearance_nm: 500_000,
        ..rules()
    };
    let report = fill_board(&board, &rules, &settings(), None).unwrap();
    // inside the half circle (5 mm and 9.8 mm above the middle of the old edge): no copper
    assert!(!covered(&report, 10 * MM, 5 * MM));
    assert!(!covered(&report, 10 * MM, 9 * MM + 800_000));
    // on the board but 0.3 mm from the arc, closer than the 0.5 mm of the edge clearance
    assert!(!covered(&report, 10 * MM, 10 * MM + 300_000));
    // 0.6 mm from the arc and far from the other edges: copper
    assert!(covered(&report, 10 * MM, 10 * MM + 600_000));
    assert!(covered(&report, 10 * MM, 15 * MM));
    assert!(covered(&report, 18 * MM, 18 * MM));
    // the fill that was made keeps the clearance to the edge it was made with
    let findings = check_fill(&board, &rules, &settings(), &report.fill).unwrap();
    assert!(!has_errors(&findings), "{findings:?}");
}

#[test]
fn a_hole_that_is_not_plated_is_kept_away_from_whatever_its_pad_says() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    // a mounting hole of 2 mm whose pad is on no layer, in the middle of the pour
    let mut pads = BTreeMap::new();
    pads.insert(
        id(41),
        Pad {
            number: "1".to_owned(),
            shape: PadShape::Circle {
                diameter: nm(2 * MM),
            },
            at: pt(0, 0),
            rotation: Udeg::ZERO,
            drill: Some(nm(2 * MM)),
            layers: Vec::new(),
            roundness: 0,
            plated: false,
            slot: None,
            margins: Default::default(),
            copper: None,
        },
    );
    board.footprints.insert(
        id(40),
        Footprint {
            name: "HOLE".to_owned(),
            pads,
        },
    );
    board.components.insert(
        id(42),
        Component {
            refdes: "H1".to_owned(),
            value: String::new(),
            symbol: None,
            footprint: id(40),
            at: pt(10 * MM, 10 * MM),
            rotation: Udeg::ZERO,
            side: Side::Top,
        },
    );
    let report = run(&board);
    // the wall is 1 mm from the middle and the clearance 0.2 mm
    assert!(!covered(&report, 10 * MM, 10 * MM));
    assert!(!covered(&report, 11 * MM + 150_000, 10 * MM));
    assert!(covered(&report, 11 * MM + 400_000, 10 * MM));
    let findings = check_fill(&board, &rules(), &settings(), &report.fill).unwrap();
    assert!(!has_errors(&findings), "{findings:?}");
    // the rule of the holes asks for more
    let wider = ZoneRules {
        min_hole_clearance_nm: 500_000,
        ..rules()
    };
    let report_wider = fill_board(&board, &wider, &settings(), None).unwrap();
    assert!(!covered(&report_wider, 11 * MM + 400_000, 10 * MM));
    assert!(covered(&report_wider, 11 * MM + 800_000, 10 * MM));
    // and the first fill breaks it
    let findings = check_fill(&board, &wider, &settings(), &report.fill).unwrap();
    assert!(has_errors(&findings), "{findings:?}");
}

#[test]
fn the_openings_of_the_board_and_the_route_keep_outs_take_the_copper_out() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    let before = run(&board);
    assert!(covered(&before, 4 * MM, 4 * MM) && covered(&before, 14 * MM, 14 * MM));

    board.push_cutout(square(3 * MM, 3 * MM, 5 * MM, 5 * MM), &[]);
    board.keepouts.push(Keepout {
        kind: KeepoutKind::Route,
        side: KeepoutSide::All,
        height: None,
        outline: square(13 * MM, 13 * MM, 15 * MM, 15 * MM),
    });
    let report = run(&board);
    assert!(!covered(&report, 4 * MM, 4 * MM));
    assert!(!covered(&report, 14 * MM, 14 * MM));
    assert!(covered(&report, 9 * MM, 9 * MM));
    let checked = check_fill(&board, &rules(), &settings(), &report.fill).unwrap();
    assert!(!has_errors(&checked), "{checked:?}");

    // a fill made before they were there is refused now
    let old = check_fill(&board, &rules(), &settings(), &before.fill).unwrap();
    assert!(old.iter().any(|f| f.code == CLEARANCE_VIOLATED), "{old:?}");

    // a via keep-out and a placement keep-out leave the pour as it is
    board.outline_cutouts.clear();
    board.keepouts[0].kind = KeepoutKind::Via;
    assert_eq!(run(&board).fill, before.fill);
}

/// A footprint with one round pad of 1 mm on the layer, a component with it and the net of its
/// pad.
fn add_round_pad(board: &mut Board, n: u8, net: u8, x: i64, y: i64, drill: Option<i64>) {
    let footprint = id(n);
    let pad = id(n + 1);
    let component = id(n + 2);
    let mut pads = BTreeMap::new();
    pads.insert(
        pad,
        Pad {
            number: "1".to_owned(),
            shape: PadShape::Circle { diameter: nm(MM) },
            at: pt(0, 0),
            rotation: Udeg::ZERO,
            drill: drill.map(nm),
            layers: vec![id(LAYER)],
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
            name: "ONE".to_owned(),
            pads,
        },
    );
    board.components.insert(
        component,
        Component {
            refdes: format!("P{n}"),
            value: "x".to_owned(),
            symbol: None,
            footprint,
            at: pt(x, y),
            rotation: Udeg::ZERO,
            side: Side::Top,
        },
    );
    board.pad_nets.push(PadNet {
        component,
        pad,
        net: id(net),
    });
    board.pad_nets.sort_by_key(PadNet::pad_ref);
}

#[test]
fn a_plane_cut_in_two_by_a_track_of_another_net_is_told() {
    let mut board = base_board();
    add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    add_round_pad(&mut board, 40, NET_A, 4 * MM, 10 * MM, None);
    add_round_pad(&mut board, 50, NET_A, 16 * MM, 10 * MM, None);
    let split = |findings: &[eh3d_phoenix_zones::codes::Finding]| {
        findings.iter().any(|f| f.code == "PHOENIX-ZONE-021")
    };
    let whole = run(&board);
    assert!(!split(&whole.findings), "{:?}", whole.findings);
    board.tracks.insert(
        id(60),
        eh3d_phoenix_board::Track {
            net: id(NET_B),
            layer: id(LAYER),
            width: nm(500_000),
            path: vec![eh3d_phoenix_board::Segment::Line {
                start: pt(10 * MM, 500_000),
                end: pt(10 * MM, 19_500_000),
            }],
        },
    );
    let report = run(&board);
    assert!(split(&report.findings), "{:?}", report.findings);
    let checked = check_fill(&board, &rules(), &settings(), &report.fill).unwrap();
    assert!(split(&checked), "{checked:?}");
}

#[test]
fn a_zone_in_the_cutout_of_a_zone_of_higher_priority_keeps_its_copper() {
    let mut board = base_board();
    let outer = add_zone(&mut board, 10, NET_A, square(MM, MM, 19 * MM, 19 * MM));
    board.zones.get_mut(&outer).unwrap().cutouts = vec![square(5 * MM, 5 * MM, 15 * MM, 15 * MM)];
    let inner = add_zone(
        &mut board,
        11,
        NET_B,
        square(7 * MM, 7 * MM, 13 * MM, 13 * MM),
    );
    board.set_zone_priority(outer, 1);
    let report = run(&board);
    assert!(covered_in(&report, inner, 10 * MM, 10 * MM));
    assert!(!covered_in(&report, outer, 10 * MM, 10 * MM));
}

#[test]
fn a_plated_hole_is_kept_away_from_on_a_layer_where_its_pad_has_no_ring() {
    let mut board = base_board();
    board.layers.insert(
        id(4),
        Layer {
            name: "In1.Cu".to_owned(),
            kind: LayerKind::Copper,
            side: None,
        },
    );
    let plane = add_zone(&mut board, 10, NET_B, square(MM, MM, 19 * MM, 19 * MM));
    board.zones.get_mut(&plane).unwrap().layer = id(4);
    add_round_pad(&mut board, 40, NET_A, 10 * MM, 10 * MM, Some(600_000));
    let report = run(&board);
    assert!(covered_in(&report, plane, 3 * MM, 3 * MM));
    assert!(!covered_in(&report, plane, 10 * MM, 10 * MM));
}
