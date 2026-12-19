// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_to_board_nets_tests.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The nets of the copper of a converted ODB++ job, found by contact, on jobs that the tests write
//! themselves: two nets (`GND` and `VCC`) with pads, and copper that touches them or does not.

use eh3d_phoenix_board::Board;

use crate::codes::{ODB_BOARD_NET_SHORT, ODB_BOARD_NET_STOPPED};
use crate::odb_job::OdbJobData;
use crate::odb_to_board::{odb_job_to_board, OdbBoard, OdbBoardLimits, NO_NET};
use crate::odb_to_board_tests::{convert, errors, job_of, parts_files, replaced, PROFILE};

/// The top layer of the job with the parts: the pads of R1 (`GND` and `VCC`) and of J1 (`GND`),
/// then what the test adds. The line symbol is `$0` (0.15 mm).
fn top_with(extra: &str) -> String {
    format!("UNITS=MM\n$0 r150\n$1 r1000\n$2 rect1200x800\nP 10 10 2 P 0 0\nP 12 10 2 P 0 0\nP 20 10 1 P 0 0\n{extra}")
}

/// The bottom layer: the pads of J1 (`GND`) and of C1 (`VCC`), then what the test adds. The line
/// symbol is `$1` (0.15 mm).
fn bottom_with(extra: &str) -> String {
    format!("UNITS=MM\n$0 r1000\n$1 r150\nP 20 10 0 P 0 0\nP 30 10 0 P 0 0\n{extra}")
}

fn files_with(top: &str, bottom: &str) -> Vec<(&'static str, String)> {
    replaced(
        replaced(parts_files(), "top/features", top),
        "bottom/features",
        bottom,
    )
}

fn job_with(top: &str, bottom: &str) -> OdbJobData {
    job_of(&files_with(top, bottom))
}

/// The layer and the net of each track, in order.
fn track_nets(board: &Board) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = board
        .tracks
        .values()
        .map(|t| {
            (
                board.layers[&t.layer].name.clone(),
                board.nets[&t.net].name.clone(),
            )
        })
        .collect();
    out.sort();
    out
}

fn pair(layer: &str, net: &str) -> (String, String) {
    (layer.to_owned(), net.to_owned())
}

fn zone_nets(board: &Board) -> Vec<String> {
    board
        .zones
        .values()
        .map(|z| board.nets[&z.net].name.clone())
        .collect()
}

fn details(made: &OdbBoard, code: &str) -> Vec<String> {
    made.notes
        .iter()
        .filter(|n| n.code == code)
        .map(|n| n.detail.clone())
        .collect()
}

fn with_limits(job: &OdbJobData, lim: &OdbBoardLimits) -> OdbBoard {
    odb_job_to_board(job, lim).unwrap()
}

#[test]
fn a_track_takes_the_net_of_the_pad_it_touches_and_copper_that_touches_nothing_has_none() {
    let top = top_with("L 10 10 10 6 0 P 0\nL 10 6 15 6 0 P 0\nL 35 15 36 15 0 P 0\n");
    let made = convert(&job_with(&top, &bottom_with("")));
    let b = &made.board;
    assert_eq!(errors(b), 0);
    assert_eq!(track_nets(b), vec![pair("top", "GND"), pair("top", NO_NET)]);
    assert_eq!(made.counts.tracks_on_nets, 1);
    assert_eq!(made.counts.net_conflicts, 0);
    assert!(details(&made, ODB_BOARD_NET_SHORT).is_empty());
    assert!(details(&made, ODB_BOARD_NET_STOPPED).is_empty());
}

#[test]
fn when_every_piece_has_a_net_the_net_for_the_unknown_is_not_made() {
    let top = top_with("L 10 10 10 6 0 P 0\nL 12 10 12 6 0 P 0\n");
    let made = convert(&job_with(&top, &bottom_with("")));
    assert_eq!(
        track_nets(&made.board),
        vec![pair("top", "GND"), pair("top", "VCC")]
    );
    assert!(made.board.nets.values().all(|n| n.name != NO_NET));
    assert_eq!(made.board.nets.len(), 2);
}

#[test]
fn a_track_between_two_pads_of_one_net_keeps_that_net() {
    let top = top_with("L 10 10 10 6 0 P 0\nL 10 6 20 6 0 P 0\nL 20 6 20 10 0 P 0\n");
    let made = convert(&job_with(&top, &bottom_with("")));
    assert_eq!(track_nets(&made.board), vec![pair("top", "GND")]);
    assert_eq!(made.counts.net_conflicts, 0);
}

#[test]
fn a_track_that_touches_the_pads_of_two_nets_is_left_without_a_net_and_reported() {
    let top = top_with("L 10 10 12 10 0 P 0\n");
    let made = convert(&job_with(&top, &bottom_with("")));
    assert_eq!(track_nets(&made.board), vec![pair("top", NO_NET)]);
    assert_eq!(made.counts.net_conflicts, 1);
    assert_eq!(made.counts.tracks_on_nets, 0);
    let text = details(&made, ODB_BOARD_NET_SHORT);
    assert_eq!(text.len(), 1, "{text:?}");
    assert!(
        text[0].contains("GND") && text[0].contains("VCC"),
        "{text:?}"
    );
    assert!(text[0].contains("1 tracks"), "{text:?}");
    assert!(text[0].contains("near ("), "{text:?}");
    assert!(made.is_partial());
}

#[test]
fn a_zone_that_touches_two_nets_and_what_touches_the_zone_are_left_without_a_net() {
    let zone = "S P 0\nOB 8 8 I\nOS 14 8\nOS 14 12\nOS 8 12\nOS 8 8\nOE\nSE\n";
    let top = top_with(&format!("{zone}L 13 11 13.5 11 0 P 0\n"));
    let made = convert(&job_with(&top, &bottom_with("")));
    let b = &made.board;
    assert_eq!(zone_nets(b), vec![NO_NET.to_owned()]);
    assert_eq!(track_nets(b), vec![pair("top", NO_NET)]);
    assert_eq!(made.counts.net_conflicts, 1);
    assert_eq!(made.counts.zones_on_nets, 0);
    let text = details(&made, ODB_BOARD_NET_SHORT);
    assert_eq!(text.len(), 1, "{text:?}");
    assert!(text[0].contains("1 zones"), "{text:?}");
    assert_eq!(errors(b), 0);
}

#[test]
fn a_zone_that_touches_one_net_takes_it_and_a_cutout_keeps_a_pad_out() {
    // the zone covers the pad of GND only
    let small = "S P 0\nOB 8 8 I\nOS 11 8\nOS 11 12\nOS 8 12\nOS 8 8\nOE\nSE\n";
    let made = convert(&job_with(&top_with(small), &bottom_with("")));
    assert_eq!(zone_nets(&made.board), vec!["GND".to_owned()]);
    assert_eq!(made.counts.zones_on_nets, 1);
    // the pad of GND lies in a hole of the zone, the pad of VCC on its copper
    let holed = "S P 0\nOB 8 8 I\nOS 12 8\nOS 12 12\nOS 8 12\nOS 8 8\nOE\nOB 9 9 H\nOS 11 9\nOS 11 11\nOS 9 11\nOS 9 9\nOE\nSE\n";
    let made = convert(&job_with(&top_with(holed), &bottom_with("")));
    assert_eq!(zone_nets(&made.board), vec!["VCC".to_owned()]);
    assert_eq!(made.counts.net_conflicts, 0);
}

#[test]
fn copper_that_only_meets_the_cut_corner_of_a_rounded_pad_does_not_touch_it() {
    // the corner of a sharp rectangle 1.2 x 0.8 mm about (12, 10) is at (12.6, 10.4)
    let zone =
        "S P 0\nOB 12.55 10.35 I\nOS 14 10.35\nOS 14 12\nOS 12.55 12\nOS 12.55 10.35\nOE\nSE\n";
    let sharp = convert(&job_with(&top_with(zone), &bottom_with("")));
    assert_eq!(zone_nets(&sharp.board), vec!["VCC".to_owned()]);
    let round = top_with(zone).replace("rect1200x800", "rect1200x800xr400");
    let made = convert(&job_with(&round, &bottom_with("")));
    assert_eq!(zone_nets(&made.board), vec![NO_NET.to_owned()]);
    assert!(made
        .board
        .footprints
        .values()
        .flat_map(|f| f.pads.values())
        .any(|p| p.roundness == 1000));
}

#[test]
fn copper_on_another_layer_does_not_touch_a_pad_that_is_not_on_it() {
    // the pads of R1 are on the top layer only
    let zone = "S P 0\nOB 8 8 I\nOS 14 8\nOS 14 12\nOS 8 12\nOS 8 8\nOE\nSE\nL 10 10 10 6 1 P 0\n";
    let made = convert(&job_with(&top_with(""), &bottom_with(zone)));
    assert_eq!(zone_nets(&made.board), vec![NO_NET.to_owned()]);
    assert_eq!(track_nets(&made.board), vec![pair("bottom", NO_NET)]);
    assert_eq!(made.counts.net_conflicts, 0);
}

#[test]
fn the_hole_of_a_pad_joins_the_copper_of_both_layers() {
    // J1 (GND) is on both layers: a track of the bottom layer from it has its net
    let made = convert(&job_with(
        &top_with(""),
        &bottom_with("L 20 10 20 15 1 P 0\nL 30 10 30 15 1 P 0\n"),
    ));
    assert_eq!(
        track_nets(&made.board),
        vec![pair("bottom", "GND"), pair("bottom", "VCC")]
    );
}

#[test]
fn a_via_carries_the_net_from_one_layer_to_the_other() {
    let top = top_with("L 10 10 10 6 0 P 0\n");
    let bottom = bottom_with("L 10 6 14 6 1 P 0\n");
    let drill = "UNITS=MM\n$0 r600\n$1 r300\nP 20 10 0 P 0 0\nP 10 6 1 P 0 0\nP 25 15 1 P 0 0\n";
    let tools = "UNITS=MM\nTOOLS {\n NUM=1\n TYPE=PLATED\n DRILL_SIZE=600\n}\nTOOLS {\n NUM=2\n TYPE=VIA\n DRILL_SIZE=300\n}\n";
    let f = replaced(
        replaced(files_with(&top, &bottom), "drill/features", drill),
        "drill/tools",
        tools,
    );
    let made = convert(&job_of(&f));
    let b = &made.board;
    assert_eq!(errors(b), 0);
    assert_eq!(
        track_nets(b),
        vec![pair("bottom", "GND"), pair("top", "GND")]
    );
    let net_at = |x: i64| {
        b.vias
            .values()
            .find(|v| v.at.x_nm.get() == x * 1_000_000)
            .map(|v| b.nets[&v.net].name.clone())
    };
    assert_eq!(net_at(10).as_deref(), Some("GND"));
    assert_eq!(net_at(25).as_deref(), Some(NO_NET));
    assert_eq!(made.counts.vias_on_nets, 1);
    assert_eq!(made.counts.tracks_on_nets, 2);
}

const NET4_MATRIX: &str = "STEP {\n COL=1\n NAME=pcb\n}\n\
LAYER {\n ROW=1\n CONTEXT=BOARD\n TYPE=COMPONENT\n NAME=comp_top\n}\n\
LAYER {\n ROW=2\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=top\n}\n\
LAYER {\n ROW=3\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=in1\n}\n\
LAYER {\n ROW=4\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=in2\n}\n\
LAYER {\n ROW=5\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=bottom\n}\n\
LAYER {\n ROW=6\n CONTEXT=BOARD\n TYPE=DRILL\n NAME=blind\n START_NAME=top\n END_NAME=in1\n}\n\
LAYER {\n ROW=7\n CONTEXT=BOARD\n TYPE=DRILL\n NAME=through\n}\n";

fn net4_files() -> Vec<(&'static str, String)> {
    let f = |p: &'static str, t: &str| (p, t.to_owned());
    let tools = "UNITS=MM\nTOOLS {\n NUM=1\n TYPE=VIA\n DRILL_SIZE=300\n}\n";
    vec![
        f("job/matrix/matrix", NET4_MATRIX),
        f("job/misc/info", "JOB_NAME=net4\nUNITS=MM\n"),
        f("job/steps/pcb/stephdr", "UNITS=MM\n"),
        f("job/steps/pcb/profile", PROFILE),
        f(
            "job/steps/pcb/layers/top/features",
            "UNITS=MM\n$0 r150\n$1 rect1200x800\nP 10 10 1 P 0 0\nP 12 10 1 P 0 0\nL 10 10 10 6 0 P 0\n",
        ),
        f(
            "job/steps/pcb/layers/in1/features",
            "UNITS=MM\n$0 r150\nL 10 6 16 6 0 P 0\n",
        ),
        f(
            "job/steps/pcb/layers/in2/features",
            "UNITS=MM\n$0 r150\nL 10 6 10 3 0 P 0\n",
        ),
        f(
            "job/steps/pcb/layers/bottom/features",
            "UNITS=MM\n$0 r150\nL 33 3 34 3 0 P 0\n",
        ),
        f(
            "job/steps/pcb/layers/blind/features",
            "UNITS=MM\n$0 r300\nP 10 6 0 P 0 0\n",
        ),
        f("job/steps/pcb/layers/blind/tools", tools),
        f(
            "job/steps/pcb/layers/through/features",
            "UNITS=MM\n$0 r300\nP 30 5 0 P 0 0\n",
        ),
        f("job/steps/pcb/layers/through/tools", tools),
        f(
            "job/steps/pcb/layers/comp_top/components",
            "UNITS=MM\nCMP 0 11 10 0 N R1 10k\nTOP 0 10 10 0 N 0 0 1\nTOP 1 12 10 0 N 1 0 2\n",
        ),
        f(
            "job/steps/pcb/eda/data",
            "UNITS=MM\nLYR top bottom\nNET GND\nSNT TOP T 0 0\nNET VCC\nSNT TOP T 0 0\nPKG R0603 1 0 0 1 1\nPIN 1 S 0 0 0 E S\n",
        ),
    ]
}

#[test]
fn a_blind_via_keeps_the_span_of_its_drill_layer_and_reaches_only_those_layers() {
    let made = convert(&job_of(&net4_files()));
    let b = &made.board;
    assert_eq!(errors(b), 0);
    assert_eq!(b.copper_stack.len(), 4);
    let mut spans: Vec<(i64, &str, &str)> = b
        .vias
        .values()
        .map(|v| {
            (
                v.at.x_nm.get(),
                b.layers[&v.from_layer].name.as_str(),
                b.layers[&v.to_layer].name.as_str(),
            )
        })
        .collect();
    spans.sort_unstable();
    assert_eq!(
        spans,
        vec![(10_000_000, "top", "in1"), (30_000_000, "top", "bottom")]
    );
    // the blind via joins the top track to the track of the first inner layer, and no further
    assert_eq!(
        track_nets(b),
        vec![
            pair("bottom", NO_NET),
            pair("in1", "GND"),
            pair("in2", NO_NET),
            pair("top", "GND"),
        ]
    );
    let text: Vec<String> = made.notes.iter().map(|n| n.detail.clone()).collect();
    assert!(
        text.iter()
            .any(|t| t.contains("a blind or buried via takes the span of its drill layer: 1")),
        "{text:?}"
    );
}

#[test]
fn a_span_that_names_a_layer_the_board_does_not_have_gives_a_via_through_the_stack() {
    let matrix = NET4_MATRIX.replace("END_NAME=in1", "END_NAME=nowhere");
    let f = replaced(net4_files(), "matrix/matrix", &matrix);
    let made = convert(&job_of(&f));
    let b = &made.board;
    assert!(b.vias.values().all(|v| {
        b.layers[&v.from_layer].name == "top" && b.layers[&v.to_layer].name == "bottom"
    }));
    // the same layer at both ends is no span either
    let matrix = NET4_MATRIX.replace("END_NAME=in1", "END_NAME=top");
    let f = replaced(net4_files(), "matrix/matrix", &matrix);
    let made = convert(&job_of(&f));
    let b = &made.board;
    assert!(b
        .vias
        .values()
        .all(|v| b.layers[&v.to_layer].name == "bottom"));
}

#[test]
fn a_rotated_pad_is_touched_where_it_is_on_the_board() {
    let base = "UNITS=MM\n$0 r150\n$1 r1000\n$2 rect1200x800\nP 12 10 2 P 0 0\nP 20 10 1 P 0 0\n";
    let line = "L 10 10.5 10 15 0 P 0\n";
    // turned a quarter of a turn, the pad reaches 0.6 mm above its centre: the track touches it
    let turned = format!("{base}P 10 10 2 P 0 1\n{line}");
    let made = convert(&job_with(&turned, &bottom_with("")));
    assert_eq!(track_nets(&made.board), vec![pair("top", "GND")]);
    // not turned, it reaches 0.4 mm: the track stops short of it by more than the tolerance
    let flat = format!("{base}P 10 10 2 P 0 0\n{line}");
    let made = convert(&job_with(&flat, &bottom_with("")));
    assert_eq!(track_nets(&made.board), vec![pair("top", NO_NET)]);
}

#[test]
fn an_arc_of_a_track_carries_the_net_through_its_pieces() {
    let top = top_with("A 10 10 14 6 14 10 0 P 0 N\nL 14 6 18 6 0 P 0\n");
    let made = convert(&job_with(&top, &bottom_with("")));
    assert_eq!(track_nets(&made.board), vec![pair("top", "GND")]);
}

#[test]
fn the_tolerance_decides_whether_a_track_that_stops_short_touches() {
    // the end of the track is 25 micrometres from the pad
    let top = top_with("L 10 9.5 10 6 0 P 0\n");
    let job = job_with(&top, &bottom_with(""));
    let made = convert(&job);
    assert_eq!(track_nets(&made.board), vec![pair("top", NO_NET)]);
    let loose = OdbBoardLimits {
        net_tolerance_nm: 30_000,
        ..OdbBoardLimits::default()
    };
    let made = with_limits(&job, &loose);
    assert_eq!(track_nets(&made.board), vec![pair("top", "GND")]);
}

#[test]
fn a_limit_stops_the_inference_and_every_piece_stays_without_a_net() {
    let job = job_with(&top_with("L 10 10 10 6 0 P 0\n"), &bottom_with(""));
    let d = OdbBoardLimits::default();
    for lim in [
        OdbBoardLimits {
            net_max_objects: 1,
            ..d
        },
        OdbBoardLimits {
            net_max_contacts: 0,
            ..d
        },
        OdbBoardLimits {
            net_max_steps: 1,
            ..d
        },
    ] {
        let made = with_limits(&job, &lim);
        assert_eq!(track_nets(&made.board), vec![pair("top", NO_NET)]);
        let text = details(&made, ODB_BOARD_NET_STOPPED);
        assert_eq!(text.len(), 1, "{text:?}");
        assert_eq!(made.counts.tracks_on_nets, 0);
        assert!(made.is_partial());
        assert_eq!(errors(&made.board), 0);
    }
    // with the switch off nothing is tried and nothing is said
    let off = OdbBoardLimits {
        infer_nets: false,
        ..d
    };
    let made = with_limits(&job, &off);
    assert_eq!(track_nets(&made.board), vec![pair("top", NO_NET)]);
    assert!(details(&made, ODB_BOARD_NET_STOPPED).is_empty());
    assert!(details(&made, ODB_BOARD_NET_SHORT).is_empty());
}

#[test]
fn the_sets_finished_before_a_limit_keep_their_net() {
    // two tracks far apart, each on its own pad: the second contact is past the limit
    let top = top_with("L 10 10 10 6 0 P 0\nL 20 10 20 6 0 P 0\n");
    let job = job_with(&top, &bottom_with(""));
    assert_eq!(
        track_nets(&convert(&job).board),
        vec![pair("top", "GND"), pair("top", "GND")]
    );
    let one = OdbBoardLimits {
        net_max_contacts: 1,
        ..OdbBoardLimits::default()
    };
    let made = with_limits(&job, &one);
    assert_eq!(
        track_nets(&made.board),
        vec![pair("top", "GND"), pair("top", NO_NET)]
    );
    assert_eq!(details(&made, ODB_BOARD_NET_STOPPED).len(), 1);
    assert!(made.is_partial());
    assert_eq!(errors(&made.board), 0);
}

#[test]
fn a_job_with_no_copper_to_name_has_nothing_to_infer() {
    // pads with nets but no track, via or zone
    let made = convert(&job_with(&top_with(""), &bottom_with("")));
    assert_eq!(made.counts.tracks_on_nets, 0);
    assert_eq!(made.counts.net_conflicts, 0);
    assert!(details(&made, ODB_BOARD_NET_STOPPED).is_empty());
}

#[test]
fn the_nets_come_out_the_same_every_time() {
    let top = top_with("L 10 10 10 6 0 P 0\nL 10 10 12 10 0 P 0\nL 35 15 36 15 0 P 0\n");
    let job = job_with(&top, &bottom_with("L 20 10 20 15 1 P 0\n"));
    let a = convert(&job).board.to_bytes().unwrap();
    assert_eq!(a, convert(&job).board.to_bytes().unwrap());
    assert_eq!(Board::from_bytes(&a).unwrap().to_bytes().unwrap(), a);
}

#[test]
fn random_copper_never_panics_and_comes_out_the_same_every_time() {
    // a fixed seed: lines and squares of copper in random places over the pads
    let mut seed: u64 = 0x0c0f_fee0;
    let mut next = |m: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % m
    };
    for _ in 0..30 {
        let mut extra = String::new();
        for _ in 0..25 {
            let (x1, y1, x2, y2) = (next(36), next(16), next(36), next(16));
            extra.push_str(&format!("L {x1} {y1} {x2} {y2} 0 P 0\n"));
        }
        if next(2) == 0 {
            let (x, y) = (next(30), next(12));
            extra.push_str(&format!(
                "S P 0\nOB {x} {y} I\nOS {} {y}\nOS {} {}\nOS {x} {}\nOS {x} {y}\nOE\nSE\n",
                x + 4,
                x + 4,
                y + 4,
                y + 4
            ));
        }
        let job = job_with(&top_with(&extra), &bottom_with(""));
        let Ok(a) = odb_job_to_board(&job, &OdbBoardLimits::default()) else {
            continue;
        };
        let b = odb_job_to_board(&job, &OdbBoardLimits::default()).unwrap();
        assert_eq!(a.board.to_bytes().unwrap(), b.board.to_bytes().unwrap());
        assert_eq!(a.notes, b.notes);
        for t in a.board.tracks.values() {
            assert!(a.board.nets.contains_key(&t.net));
        }
        for z in a.board.zones.values() {
            assert!(a.board.nets.contains_key(&z.net));
        }
    }
}
