// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-rules/tests/creepage.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The clearance and creepage check on small boards made by hand. The tables here are made-up
//! figures to exercise the check; they are not those of any standard. The expected values were
//! worked out by hand from the coordinates (all in nanometres).

use eh3d_phoenix_board::{Board, Id, Layer, LayerKind, Net, Segment, Side, Track};
use eh3d_phoenix_model::{Nm, ObjectId, Point};
use eh3d_phoenix_rules::{
    advanced::codes as dcodes, check_advanced, title, AdvancedConfig, Finding, Lang, Report,
};

const TOP: u32 = 1;
const BOT: u32 = 2;
const MM: i64 = 1_000_000;

fn id(n: u32) -> Id {
    ObjectId::from_parts(1_700_000_000_000, (n & 0xfff) as u16, u64::from(n)).unwrap()
}
fn nm(v: i64) -> Nm {
    Nm::new(v).unwrap()
}
fn pt(x: i64, y: i64) -> Point {
    Point::from_nm(x, y).unwrap()
}

/// A board of 20 mm by 20 mm with two copper layers and two nets, A and B, each with a short
/// vertical track 0.2 mm wide: A at x = 8 mm and B at x = 12 mm, from y = 9 mm to y = 11 mm.
fn board() -> Board {
    let mut b = Board::default();
    for (n, name, side) in [(TOP, "Top", None), (BOT, "Bottom", None::<Side>)] {
        b.layers.insert(
            id(n),
            Layer {
                name: name.into(),
                kind: LayerKind::Copper,
                side,
            },
        );
    }
    b.copper_stack = vec![id(TOP), id(BOT)];
    b.outline = vec![
        pt(0, 0),
        pt(20 * MM, 0),
        pt(20 * MM, 20 * MM),
        pt(0, 20 * MM),
    ];
    for (n, name) in [(10, "A"), (11, "B")] {
        b.nets.insert(id(n), Net { name: name.into() });
    }
    for (n, net, x) in [(20, 10, 8 * MM), (21, 11, 12 * MM)] {
        b.tracks.insert(
            id(n),
            Track {
                net: id(net),
                layer: id(TOP),
                width: nm(200_000),
                path: vec![Segment::Line {
                    start: pt(x, 9 * MM),
                    end: pt(x, 11 * MM),
                }],
            },
        );
    }
    b
}

/// A slot 2 mm wide between the two tracks, from y = 4 mm to y = 16 mm.
fn with_slot(mut b: Board) -> Board {
    b.outline_cutouts = vec![vec![
        pt(9 * MM, 4 * MM),
        pt(11 * MM, 4 * MM),
        pt(11 * MM, 16 * MM),
        pt(9 * MM, 16 * MM),
    ]];
    b
}

fn cfg(extra: &str) -> AdvancedConfig {
    AdvancedConfig::parse(&format!(
        "creepage_level = error\nvoltage.A = 48\nvoltage.B = 0\ncreepage_standard = A made-up table\n{extra}"
    ))
    .unwrap()
}

fn found(report: &Report) -> Vec<&Finding> {
    report
        .confirmed
        .iter()
        .filter(|f| f.rule == "creepage")
        .collect()
}

#[test]
fn nothing_is_judged_without_a_table_and_the_report_says_so() {
    let report = check_advanced(&board(), &cfg(""));
    assert!(found(&report).is_empty());
    assert!(report.inconclusive.iter().any(|f| f
        .detail
        .contains("no table of a standard comes with the program")));
}

#[test]
fn the_built_in_settings_carry_no_table_and_the_check_is_off() {
    let built_in = AdvancedConfig::default();
    assert!(built_in.creepage_level.is_none());
    assert!(built_in.creepage_rows.is_empty());
    assert!(!built_in.creepage_confirmed);
    assert_eq!(built_in.creepage_slot_follow_nm, 0);
}

#[test]
fn creepage_is_the_gap_when_no_slot_is_in_the_way() {
    // the centre lines are 4 mm apart, so the gap is 3.8 mm
    let report = check_advanced(&board(), &cfg("creepage_row = 50 200000 6000000\n"));
    let list = found(&report);
    assert_eq!(list.len(), 1);
    assert_eq!(
        (list[0].measured_nm, list[0].limit_nm),
        (Some(3_800_000), Some(6_000_000))
    );
    assert!(list[0].detail.contains("creepage along the surface"));
    assert!(list[0].detail.contains("48 V"));
    assert!(list[0].detail.contains("A made-up table"));
    assert!(list[0].detail.contains("to be confirmed"));
    // the clearance in the air of the same row is met
    assert_eq!(list.len(), 1);
}

#[test]
fn a_confirmed_table_does_not_say_it_is_to_be_confirmed() {
    let report = check_advanced(
        &board(),
        &cfg("creepage_confirmed = on\ncreepage_row = 50 200000 6000000\n"),
    );
    let list = found(&report);
    assert_eq!(list.len(), 1);
    assert!(!list[0].detail.contains("to be confirmed"));
}

#[test]
fn the_clearance_in_the_air_is_judged_with_the_row_too() {
    let report = check_advanced(&board(), &cfg("creepage_row = 50 5000000 0\n"));
    let list = found(&report);
    assert_eq!(list.len(), 1);
    assert!(list[0].detail.contains("clearance in the air"));
    assert_eq!(
        (list[0].measured_nm, list[0].limit_nm),
        (Some(3_800_000), Some(5_000_000))
    );
}

#[test]
fn a_followed_slot_makes_the_creepage_longer_than_the_gap() {
    let b = with_slot(board());
    // not followed: crossed, the creepage is the gap
    let crossed = check_advanced(&b, &cfg("creepage_row = 50 200000 6000000\n"));
    assert_eq!(found(&crossed).len(), 1);
    // followed: the path goes round an end of the slot, twice sqrt(26) mm and 2 mm between the
    // centre lines, less the 0.2 mm of copper: 11.998039 mm, over the 6 mm that the row asks
    let followed = check_advanced(
        &b,
        &cfg("creepage_slot_follow_nm = 1000000\ncreepage_row = 50 200000 6000000\n"),
    );
    assert!(found(&followed).is_empty());
    assert!(followed.inconclusive.iter().all(|f| f.rule != "creepage"));
    // a row that asks for more than the path gives is a finding with the length of the path
    let longer = check_advanced(
        &b,
        &cfg("creepage_slot_follow_nm = 1000000\ncreepage_row = 50 200000 13000000\n"),
    );
    let list = found(&longer);
    assert_eq!(list.len(), 1);
    let measured = list[0].measured_nm.unwrap();
    assert!((measured - 11_998_039).abs() <= 2, "{measured}");
    assert!(list[0].detail.contains("round the slots"));
}

#[test]
fn a_slot_narrower_than_the_limit_is_crossed() {
    let b = with_slot(board());
    // the slot is 2 mm wide: followed from 2 mm on, so 3 mm crosses it
    let report = check_advanced(
        &b,
        &cfg("creepage_slot_follow_nm = 3000000\ncreepage_row = 50 200000 6000000\n"),
    );
    let list = found(&report);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].measured_nm, Some(3_800_000));
}

#[test]
fn a_voltage_above_the_last_row_is_not_judged() {
    let report = check_advanced(&board(), &cfg("creepage_row = 30 200000 6000000\n"));
    assert!(found(&report).is_empty());
    assert!(report
        .inconclusive
        .iter()
        .any(|f| f.detail.contains("above the last row")));
}

#[test]
fn the_row_is_chosen_by_the_voltage() {
    // 48 V is in the second row, which asks 1 mm: met
    let report = check_advanced(
        &board(),
        &cfg("creepage_row = 30 200000 6000000\ncreepage_row = 60 200000 1000000\n"),
    );
    assert!(found(&report).is_empty());
}

#[test]
fn the_settings_for_the_table_are_strict() {
    for bad in [
        "creepage_row = 50 1 2 3\n",
        "creepage_row = 50 1\n",
        "creepage_row = -1 1 2\n",
        "creepage_row = 50 1 2\ncreepage_row = 40 1 2\n",
        "creepage_confirmed = maybe\n",
        "creepage_slot_follow_nm = -5\n",
        "creepage_level = loud\n",
    ] {
        let err = AdvancedConfig::parse(bad).unwrap_err();
        assert_eq!(err.code, dcodes::CONFIG_INVALID, "{bad}");
    }
    assert!(AdvancedConfig::parse("creepage_standard = a\ncreepage_standard = b\n").is_err());
}

#[test]
fn the_new_code_has_a_title_in_every_language() {
    for lang in [
        Lang::En,
        Lang::Es,
        Lang::De,
        Lang::Fr,
        Lang::It,
        Lang::Ja,
        Lang::Zh,
        Lang::Pt,
    ] {
        let text = title(dcodes::CREEPAGE, lang).unwrap();
        assert!(!text.is_empty());
    }
    assert_ne!(
        title(dcodes::CREEPAGE, Lang::En),
        title(dcodes::CREEPAGE, Lang::Pt)
    );
}
