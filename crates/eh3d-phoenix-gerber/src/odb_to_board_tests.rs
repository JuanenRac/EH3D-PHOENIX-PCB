// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_to_board_tests.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The conversion of an ODB++ job into a board, on jobs that the tests write themselves.

use eh3d_phoenix_board::{Board, LayerKind, PadShape, Segment, Side, SilkItem};
use eh3d_phoenix_model::Nm;

use crate::codes::{
    Severity, COORDINATE_RANGE, LIMIT_EXCEEDED, ODB_BOARD_LAYER, ODB_BOARD_OUTLINE,
    ODB_BOARD_SKIPPED, ODB_BOARD_SYMBOL, ODB_UNSUPPORTED,
};
use crate::odb_features::OdbSymbolShape;
use crate::odb_job::{read_odb_job, OdbJobData, OdbJobLimits};
use crate::odb_to_board::{odb_job_to_board, pad_symbol, OdbBoardLimits, NO_NET};

fn header(path: &str, size: usize) -> [u8; 512] {
    let mut h = [0u8; 512];
    h[..path.len()].copy_from_slice(path.as_bytes());
    h[100..107].copy_from_slice(b"0000644");
    h[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
    h[156] = b'0';
    h[257..262].copy_from_slice(b"ustar");
    h[148..156].copy_from_slice(b"        ");
    let sum: u64 = h.iter().map(|b| u64::from(*b)).sum();
    h[148..155].copy_from_slice(format!("{sum:07o}").as_bytes());
    h[155] = 0;
    h
}

fn tar(files: &[(&str, String)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (path, text) in files {
        out.extend(header(path, text.len()));
        out.extend(text.as_bytes());
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.extend([0u8; 1024]);
    out
}

const MATRIX: &str = "STEP {\n COL=1\n NAME=pcb\n}\n\
LAYER {\n ROW=1\n CONTEXT=BOARD\n TYPE=SILK_SCREEN\n NAME=silk\n}\n\
LAYER {\n ROW=2\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=top\n}\n\
LAYER {\n ROW=3\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=bottom\n}\n\
LAYER {\n ROW=4\n CONTEXT=BOARD\n TYPE=DRILL\n NAME=drill\n}\n\
LAYER {\n ROW=5\n CONTEXT=BOARD\n TYPE=DOCUMENT\n NAME=doc\n}\n";

pub(crate) const PROFILE: &str =
    "UNITS=MM\nS P 0\nOB 0 0 I\nOS 40 0\nOS 40 20\nOS 0 20\nOS 0 0\nOE\nSE\n";

const TOP: &str = "UNITS=MM\n$0 r150\n$1 s200\n$2 r600\nL 1 1 5 1 0 P 0\nL 5 1 5 4 0 P 0\nL 5 4 6 4 1 P 0\nP 3 3 2 P 0 0\nP 10 10 0 P 0 0\nS P 0\nOB 20 5 I\nOS 30 5\nOS 30 15\nOS 20 15\nOS 20 5\nOE\nOB 22 7 H\nOS 24 7\nOS 24 9\nOS 22 9\nOS 22 7\nOE\nSE\n";

const BOTTOM: &str = "UNITS=MM\n$0 r150\nL 2 2 8 2 0 P 0\nL 3 3 4 3 0 N 0\n";

const DRILL: &str = "UNITS=MM\n$0 r300\n$1 r800\nP 3 3 0 P 0 0\nP 7 3 1 P 0 0\n";

const TOOLS: &str = "UNITS=MM\nTOOLS {\n NUM=1\n TYPE=VIA\n DRILL_SIZE=300\n}\nTOOLS {\n NUM=2\n TYPE=PLATED\n DRILL_SIZE=800\n}\n";

const SILK: &str = "UNITS=MM\n$0 r120\nL 1 1 2 1 0 P 0\nL 2 1 2 2 0 P 0\n";

const DOC: &str = "UNITS=MM\n$0 r100\nL 0 0 1 1 0 P 0\n";

fn files() -> Vec<(&'static str, String)> {
    let f = |p: &'static str, t: &str| (p, t.to_owned());
    vec![
        f("job/matrix/matrix", MATRIX),
        f("job/misc/info", "JOB_NAME=demo\nUNITS=MM\n"),
        f("job/steps/pcb/stephdr", "UNITS=MM\n"),
        f("job/steps/pcb/profile", PROFILE),
        f("job/steps/pcb/layers/silk/features", SILK),
        f("job/steps/pcb/layers/top/features", TOP),
        f("job/steps/pcb/layers/bottom/features", BOTTOM),
        f("job/steps/pcb/layers/drill/features", DRILL),
        f("job/steps/pcb/layers/drill/tools", TOOLS),
        f("job/steps/pcb/layers/doc/features", DOC),
    ]
}

pub(crate) fn job_of(files: &[(&str, String)]) -> OdbJobData {
    read_odb_job(&tar(files), None, &OdbJobLimits::default()).unwrap()
}

pub(crate) fn replaced(
    files: Vec<(&'static str, String)>,
    path: &str,
    text: &str,
) -> Vec<(&'static str, String)> {
    files
        .into_iter()
        .map(|(p, t)| {
            if p.ends_with(path) {
                (p, text.to_owned())
            } else {
                (p, t)
            }
        })
        .collect()
}

fn mm(v: i64) -> i64 {
    v * 1_000_000
}

/// How many errors the checks of the model find in a board.
pub(crate) fn errors(board: &Board) -> usize {
    board
        .validate()
        .iter()
        .filter(|d| matches!(d.severity, eh3d_diagnostic::Severity::Error))
        .count()
}

pub(crate) fn convert(job: &OdbJobData) -> crate::odb_to_board::OdbBoard {
    odb_job_to_board(job, &OdbBoardLimits::default()).unwrap()
}

#[test]
fn a_segment_of_length_zero_in_the_profile_adds_no_corner() {
    let profile = "UNITS=MM\nS P 0\nOB 0 0 I\nOS 0 0\nOS 40 0\nOS 40 0\nOS 40 20\nOS 0 20\nOS 0 0\nOS 0 0\nOE\nSE\n";
    let made = convert(&job_of(&replaced(files(), "pcb/profile", profile)));
    assert_eq!(made.board.outline.len(), 4);
    assert_eq!(errors(&made.board), 0);
}

#[test]
fn a_pad_of_a_user_symbol_is_the_rectangle_that_holds_it() {
    // the symbol reaches from -0.1 to 0.3 mm in x and from -0.1 to 0.1 mm in y
    let symbol = "UNITS=MM\nS P 0\nOB -0.1 -0.1 I\nOS -0.1 0.1\nOS 0.3 0.1\nOS 0.3 -0.1\nOS -0.1 -0.1\nOE\nSE\n";
    let top = "UNITS=MM\n$0 my_pad\nP 10 10 0 P 0 0\n";
    let mut list = replaced(files(), "top/features", top);
    list.push(("job/symbols/my_pad/features", symbol.to_owned()));
    let job = job_of(&list);
    assert!(job.symbols.contains_key("my_pad"));
    let made = convert(&job);
    assert_eq!(errors(&made.board), 0);
    let pad = made
        .board
        .footprints
        .values()
        .flat_map(|f| f.pads.values())
        .find(|p| matches!(p.shape, PadShape::Rect { .. }))
        .unwrap();
    assert_eq!(
        pad.shape,
        PadShape::Rect {
            width: Nm::new(400_000).unwrap(),
            height: Nm::new(200_000).unwrap(),
        }
    );
    // the middle of the symbol is 0.1 mm right of the place of the record
    assert_eq!((pad.at.x_nm.get(), pad.at.y_nm.get()), (100_000, 0));
}

#[test]
fn a_surface_that_joins_its_hole_with_a_cut_is_a_zone_with_a_cutout() {
    let top = "UNITS=MM\nS P 0\nOB 0 0 I\nOS 10 0\nOS 10 10\nOS 0 10\nOS 0 0\nOS 2 2\nOS 2 4\nOS 4 4\nOS 4 2\nOS 2 2\nOS 0 0\nOE\nSE\n";
    let made = convert(&job_of(&replaced(files(), "top/features", top)));
    assert_eq!(errors(&made.board), 0);
    assert_eq!(made.board.zones.len(), 1);
    let zone = made.board.zones.values().next().unwrap();
    assert_eq!(zone.outline.len(), 4);
    assert_eq!(zone.cutouts.len(), 1);
    assert_eq!(zone.cutouts[0].len(), 4);
}

#[test]
fn a_job_with_two_copper_layers_becomes_a_board() {
    let made = convert(&job_of(&files()));
    let board = &made.board;
    assert_eq!(board.name, "demo");
    // the layers of the matrix in its order: the legend, the two copper layers and the drawing
    let kinds: Vec<(&str, LayerKind, Option<Side>)> = board
        .layers
        .values()
        .map(|l| (l.name.as_str(), l.kind, l.side))
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("silk", LayerKind::Silkscreen, Some(Side::Top)),
            ("top", LayerKind::Copper, None),
            ("bottom", LayerKind::Copper, None),
            ("doc", LayerKind::Documentation, None),
        ]
    );
    assert_eq!(board.copper_stack.len(), 2);
    let names: Vec<&str> = board
        .copper_stack
        .iter()
        .map(|id| board.layers[id].name.as_str())
        .collect();
    assert_eq!(names, vec!["top", "bottom"]);
    // the outline, from the profile
    let corners: Vec<(i64, i64)> = board
        .outline
        .iter()
        .map(|p| (p.x_nm.get(), p.y_nm.get()))
        .collect();
    assert_eq!(
        corners,
        vec![(0, 0), (mm(40), 0), (mm(40), mm(20)), (0, mm(20))]
    );
    // the first two lines meet and have a width: one track; the square one is another
    let mut tracks: Vec<(String, i64, usize)> = board
        .tracks
        .values()
        .map(|t| {
            (
                board.layers[&t.layer].name.clone(),
                t.width.get(),
                t.path.len(),
            )
        })
        .collect();
    tracks.sort();
    assert_eq!(
        tracks,
        vec![
            ("bottom".to_owned(), 150_000, 1),
            ("top".to_owned(), 150_000, 2),
            ("top".to_owned(), 200_000, 1),
        ]
    );
    // a surface with a hole: a zone with a cutout
    assert_eq!(board.zones.len(), 1);
    let zone = board.zones.values().next().unwrap();
    assert_eq!(zone.outline.len(), 4);
    assert_eq!(zone.cutouts.len(), 1);
    assert_eq!(zone.clearance.get(), 200_000);
    // the hole of the tool that is a via is a via, with the pad of the top layer; the plated one is not
    assert_eq!(board.vias.len(), 1);
    let via = board.vias.values().next().unwrap();
    assert_eq!((via.at.x_nm.get(), via.at.y_nm.get()), (mm(3), mm(3)));
    assert_eq!((via.drill.get(), via.diameter.get()), (300_000, 600_000));
    assert_eq!(board.layers[&via.from_layer].name, "top");
    assert_eq!(board.layers[&via.to_layer].name, "bottom");
    // the legend
    assert_eq!(board.silkscreen.len(), 1);
    match board.silkscreen.values().next().unwrap() {
        SilkItem::Stroke { width, path, .. } => {
            assert_eq!(width.get(), 120_000);
            assert_eq!(path.len(), 2);
        }
        other => panic!("{other:?}"),
    }
    // every track, via and zone has the net that says that the net is not known
    assert_eq!(board.nets.len(), 1);
    assert_eq!(board.nets.values().next().unwrap().name, NO_NET);
    assert_eq!(errors(board), 0);
    assert_eq!(made.counts.tracks, 3);
    assert_eq!(made.counts.vias, 1);
    assert_eq!(made.counts.copper_layers, 2);
    assert_eq!(made.counts.outline_corners, 4);
}

#[test]
fn what_is_left_out_is_counted_in_the_notes() {
    let made = convert(&job_of(&files()));
    assert!(made.is_partial());
    let text: Vec<String> = made.notes.iter().map(|n| n.detail.clone()).collect();
    let has = |needle: &str| text.iter().any(|t| t.contains(needle));
    // the pad of the via is the pad of the via; the other pad and the plated hole are parts
    let mut parts: Vec<&str> = made
        .board
        .components
        .values()
        .map(|c| c.refdes.as_str())
        .collect();
    parts.sort_unstable();
    assert_eq!(parts, vec!["ODBH1", "ODBP1"]);
    assert!(has("a line with a clear polarity: 1"), "{text:?}");
    assert!(
        has("a record of a layer of a mask, a paste, a drawing or a route: 1"),
        "{text:?}"
    );
    assert!(has("a line drawn with a square symbol"), "{text:?}");
    assert!(made
        .notes
        .iter()
        .filter(|n| n.code == ODB_BOARD_SKIPPED)
        .all(|n| n.severity != Severity::Error));
    // the square symbol is only an approximation: a note below a warning
    let square = made
        .notes
        .iter()
        .find(|n| n.detail.contains("square symbol"))
        .unwrap();
    assert_eq!(square.severity, Severity::Info);
}

#[test]
fn the_same_job_gives_the_same_bytes_and_the_board_reads_back() {
    let job = job_of(&files());
    let a = convert(&job).board.to_bytes().unwrap();
    let b = convert(&job).board.to_bytes().unwrap();
    assert_eq!(a, b);
    let back = Board::from_bytes(&a).unwrap();
    assert_eq!(back, convert(&job).board);
    assert_eq!(back.to_bytes().unwrap(), a);
}

#[test]
fn arcs_of_the_profile_and_of_a_track_keep_their_sweep() {
    let profile = "UNITS=MM\nS P 0\nOB 0 0 I\nOS 10 0\nOC 20 10 10 10 N\nOS 0 10\nOS 0 0\nOE\nSE\n";
    let top = "UNITS=MM\n$0 r150\nA 0 10 10 0 0 0 0 P 0 Y\n";
    let f = replaced(replaced(files(), "profile", profile), "top/features", top);
    let made = convert(&job_of(&f));
    let board = &made.board;
    assert_eq!(board.outline.len(), 4);
    assert_eq!(board.outline_arcs.len(), 1);
    assert_eq!(board.outline_arcs[0].edge, 1);
    assert!((board.outline_arcs[0].sweep.get() - 90_000_000).abs() <= 1);
    let arc = board
        .tracks
        .values()
        .find_map(|t| match t.path[0] {
            Segment::Arc { sweep, .. } => Some(sweep.get()),
            Segment::Line { .. } => None,
        })
        .unwrap();
    assert!((arc + 90_000_000).abs() <= 1, "{arc}");
    assert_eq!(errors(board), 0);
}

#[test]
fn arcs_of_a_surface_are_cut_into_straight_pieces() {
    let top = "UNITS=MM\n$0 r150\nS P 0\nOB 10 0 I\nOC 10 0 0 0 N\nOE\nSE\n";
    let f = replaced(files(), "top/features", top);
    let made = convert(&job_of(&f));
    let zone = made.board.zones.values().next().unwrap();
    // a circle of 10 mm radius cut at 5 microns: many corners, all on the circle
    assert!(zone.outline.len() > 50, "{}", zone.outline.len());
    for p in &zone.outline {
        let r = ((p.x_nm.get() as f64).powi(2) + (p.y_nm.get() as f64).powi(2)).sqrt();
        assert!((r - 10_000_000.0).abs() < 10.0, "{r}");
    }
}

#[test]
fn a_profile_that_is_a_circle_gives_the_polygon_of_its_arc() {
    let profile = "UNITS=MM\nS P 0\nOB 10 0 I\nOC 10 0 0 0 N\nOE\nSE\n";
    let made = convert(&job_of(&replaced(files(), "profile", profile)));
    assert!(made.board.outline.len() > 50);
    assert!(made.board.outline_arcs.is_empty());
}

#[test]
fn a_symbol_with_no_shape_is_refused_or_skipped_by_the_setting() {
    let top = "UNITS=MM\n$0 hex120\nL 1 1 5 1 0 P 0\n";
    let job = job_of(&replaced(files(), "top/features", top));
    let e = odb_job_to_board(&job, &OdbBoardLimits::default()).unwrap_err();
    assert_eq!(e.code, ODB_BOARD_SYMBOL);
    assert!(
        e.detail.contains("hex120") && e.detail.contains("top"),
        "{}",
        e.detail
    );
    let lenient = OdbBoardLimits {
        skip_unknown_symbols: true,
        ..OdbBoardLimits::default()
    };
    let made = odb_job_to_board(&job, &lenient).unwrap();
    assert!(made
        .board
        .tracks
        .values()
        .all(|t| made.board.layers[&t.layer].name == "bottom"));
    assert!(made.notes.iter().any(|n| n
        .detail
        .contains("a symbol that has no shape in the board: 1")));
}

#[test]
fn a_symbol_the_header_does_not_define_is_a_finding_and_the_layer_is_left_out() {
    let top = "UNITS=MM\nL 1 1 5 1 7 P 0\n";
    let job = job_of(&replaced(files(), "top/features", top));
    assert_eq!(job.findings.len(), 1);
    let made = convert(&job);
    assert!(made
        .board
        .tracks
        .values()
        .all(|t| made.board.layers[&t.layer].name == "bottom"));
    assert!(made.notes.iter().any(
        |n| n.code == ODB_UNSUPPORTED && n.detail.starts_with("steps/pcb/layers/top/features")
    ));
    assert!(made.is_partial());
}

#[test]
fn a_coordinate_that_is_not_a_number_never_reaches_the_board() {
    // the reader refuses the number, the profile is a finding, and with no profile there is no board
    for bad in ["nan", "inf", "-inf", "1e400", "NaN"] {
        let profile = format!("UNITS=MM\nS P 0\nOB 0 0 I\nOS {bad} 0\nOS 40 20\nOE\nSE\n");
        let job = job_of(&replaced(files(), "profile", &profile));
        assert!(job.step.profile.is_none(), "{bad}");
        assert_eq!(job.findings[0].error.code, ODB_UNSUPPORTED, "{bad}");
        let e = odb_job_to_board(&job, &OdbBoardLimits::default()).unwrap_err();
        assert_eq!(e.code, ODB_BOARD_OUTLINE, "{bad}");
    }
    // in a layer of copper only that layer is left out
    for bad in ["nan", "inf"] {
        let top = format!("UNITS=MM\n$0 r150\nL 1 {bad} 5 1 0 P 0\n");
        let job = job_of(&replaced(files(), "top/features", &top));
        let made = convert(&job);
        assert!(made
            .board
            .tracks
            .values()
            .all(|t| made.board.layers[&t.layer].name == "bottom"));
    }
}

#[test]
fn a_coordinate_outside_the_range_of_the_model_is_refused() {
    let mut job = job_of(&files());
    let features = job.step.layers[1].features.as_mut().unwrap();
    if let crate::odb_features::OdbFeature::Line { end, .. } = &mut features.features[0] {
        end.x = 1 << 40;
    }
    let e = odb_job_to_board(&job, &OdbBoardLimits::default()).unwrap_err();
    assert_eq!(e.code, COORDINATE_RANGE);
    // the limit of the settings is lower than the range of the model
    let tight = OdbBoardLimits {
        coordinate_limit_nm: mm(30),
        ..OdbBoardLimits::default()
    };
    let e = odb_job_to_board(&job_of(&files()), &tight).unwrap_err();
    assert_eq!(e.code, COORDINATE_RANGE);
}

#[test]
fn the_limits_on_records_symbols_and_points_are_kept() {
    let job = job_of(&files());
    for limits in [
        OdbBoardLimits {
            max_features: 5,
            ..OdbBoardLimits::default()
        },
        OdbBoardLimits {
            max_symbols: 2,
            ..OdbBoardLimits::default()
        },
        OdbBoardLimits {
            max_components: 0,
            ..OdbBoardLimits::default()
        },
    ] {
        let result = odb_job_to_board(&job, &limits);
        assert_eq!(result.unwrap_err().code, LIMIT_EXCEEDED);
    }
    // the polygons that arcs are cut into are limited too
    let top = "UNITS=MM\n$0 r150\nS P 0\nOB 10 0 I\nOC 10 0 0 0 N\nOE\nSE\n";
    let circle = job_of(&replaced(files(), "top/features", top));
    let few = OdbBoardLimits {
        max_features: 40,
        ..OdbBoardLimits::default()
    };
    assert_eq!(
        odb_job_to_board(&circle, &few).unwrap_err().code,
        LIMIT_EXCEEDED
    );
    // a limit of one piece for an arc never panics
    let one = OdbBoardLimits {
        arc_max_segments: 1,
        ..OdbBoardLimits::default()
    };
    assert!(odb_job_to_board(&circle, &one).is_ok());
    let zero = OdbBoardLimits {
        arc_max_segments: 0,
        ..OdbBoardLimits::default()
    };
    assert!(odb_job_to_board(&circle, &zero).is_ok());
}

#[test]
fn a_layer_of_the_step_that_the_matrix_does_not_have_is_refused() {
    let mut job = job_of(&files());
    job.step.layers.pop();
    assert_eq!(
        odb_job_to_board(&job, &OdbBoardLimits::default())
            .unwrap_err()
            .code,
        ODB_BOARD_LAYER
    );
    let mut job = job_of(&files());
    job.step.layers[1].name = "elsewhere".to_owned();
    assert_eq!(
        odb_job_to_board(&job, &OdbBoardLimits::default())
            .unwrap_err()
            .code,
        ODB_BOARD_LAYER
    );
}

#[test]
fn a_step_without_a_usable_profile_is_refused() {
    let mut job = job_of(&files());
    job.step.profile = None;
    let code = |job: &OdbJobData| {
        odb_job_to_board(job, &OdbBoardLimits::default())
            .unwrap_err()
            .code
    };
    assert_eq!(code(&job), ODB_BOARD_OUTLINE);
    // an island of two points
    let two = "UNITS=MM\nS P 0\nOB 0 0 I\nOS 40 0\nOE\nSE\n";
    assert_eq!(
        code(&job_of(&replaced(files(), "profile", two))),
        ODB_BOARD_OUTLINE
    );
    // only a hole
    let hole = "UNITS=MM\nS P 0\nOB 0 0 H\nOS 4 0\nOS 4 4\nOE\nSE\n";
    assert_eq!(
        code(&job_of(&replaced(files(), "profile", hole))),
        ODB_BOARD_OUTLINE
    );
    // a profile that has no surface
    let none = "UNITS=MM\n$0 r10\nL 0 0 1 1 0 P 0\n";
    assert_eq!(
        code(&job_of(&replaced(files(), "profile", none))),
        ODB_BOARD_OUTLINE
    );
}

#[test]
fn a_second_island_and_the_zones_of_a_rigid_flex_job_are_notes() {
    let profile = "UNITS=MM\nS P 0\nOB 0 0 I\nOS 40 0\nOS 40 20\nOS 0 20\nOE\nOB 50 0 I\nOS 60 0\nOS 60 5\nOE\nSE\n";
    let mut f = replaced(files(), "profile", profile);
    f.push((
        "job/steps/pcb/zones",
        "UNITS=MM\nZONE rigid\nLYR 2\nS P 0\nOB 0 0 I\nOS 20 0\nOS 20 20\nOE\nSE\n".to_owned(),
    ));
    let made = convert(&job_of(&f));
    let text: Vec<String> = made.notes.iter().map(|n| n.detail.clone()).collect();
    assert!(
        text.iter()
            .any(|t| t.contains("an island of the profile after the first one: 1")),
        "{text:?}"
    );
    assert!(
        text.iter()
            .any(|t| t.contains("a zone of a rigid-flex job")),
        "{text:?}"
    );
    assert_eq!(made.board.outline.len(), 4);
}

#[test]
fn a_negative_layer_and_a_layer_outside_the_board_are_not_drawn() {
    let matrix = MATRIX
        .replace("NAME=bottom\n", "NAME=bottom\n POLARITY=NEGATIVE\n")
        .replace(
            "CONTEXT=BOARD\n TYPE=DOCUMENT",
            "CONTEXT=MISC\n TYPE=DOCUMENT",
        );
    let f = replaced(files(), "matrix/matrix", &matrix);
    let made = convert(&job_of(&f));
    assert!(made
        .board
        .tracks
        .values()
        .all(|t| made.board.layers[&t.layer].name == "top"));
    assert_eq!(made.board.layers.len(), 3);
    let text: Vec<String> = made.notes.iter().map(|n| n.detail.clone()).collect();
    assert!(
        text.iter()
            .any(|t| t.contains("a negative layer (a plane)")),
        "{text:?}"
    );
    assert!(
        text.iter()
            .any(|t| t.contains("a layer that is not part of the board")),
        "{text:?}"
    );
}

#[test]
fn a_board_with_one_copper_layer_has_no_vias_and_a_job_with_no_copper_has_no_stack() {
    let one = MATRIX.replace(
        "LAYER {\n ROW=3\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=bottom\n}\n",
        "",
    );
    let made = convert(&job_of(&replaced(files(), "matrix/matrix", &one)));
    assert!(made.board.vias.is_empty());
    assert_eq!(made.board.copper_stack.len(), 1);
    let none = MATRIX
        .replace("TYPE=SIGNAL\n NAME=top", "TYPE=DOCUMENT\n NAME=top")
        .replace("TYPE=SIGNAL\n NAME=bottom", "TYPE=DOCUMENT\n NAME=bottom");
    let made = convert(&job_of(&replaced(files(), "matrix/matrix", &none)));
    assert!(made.board.copper_stack.is_empty());
    assert!(made.board.vias.is_empty());
}

#[test]
fn a_drill_layer_with_a_slot_and_two_drill_layers_are_noted() {
    let drill = "UNITS=MM\n$0 r300\nP 3 3 0 P 0 0\nL 1 1 2 1 0 P 0\n";
    let matrix =
        format!("{MATRIX}LAYER {{\n ROW=6\n CONTEXT=BOARD\n TYPE=DRILL\n NAME=drill2\n}}\n");
    let mut f = replaced(
        replaced(files(), "layers/drill/features", drill),
        "matrix/matrix",
        &matrix,
    );
    f.push(("job/steps/pcb/layers/drill2/features", drill.to_owned()));
    f.push(("job/steps/pcb/layers/drill2/tools", TOOLS.to_owned()));
    let made = convert(&job_of(&f));
    let text: Vec<String> = made.notes.iter().map(|n| n.detail.clone()).collect();
    assert!(
        text.iter()
            .any(|t| t.contains("a slot of a drill layer: 2")),
        "{text:?}"
    );
    assert!(
        text.iter()
            .any(|t| t.contains("the span of a drill layer is not read")),
        "{text:?}"
    );
    assert_eq!(made.board.vias.len(), 2);
}

#[test]
fn a_via_without_a_pad_gets_the_ring_of_the_settings() {
    let top = "UNITS=MM\n$0 r150\nL 1 1 5 1 0 P 0\n";
    let made = convert(&job_of(&replaced(files(), "top/features", top)));
    let via = made.board.vias.values().next().unwrap();
    assert_eq!(via.diameter.get(), 300_000 + 2 * 150_000);
    // the copper that is not in the job is listed and warned about
    let ring = made.added_rings.iter().find(|r| r.of == "via").unwrap();
    assert_eq!((ring.drill, ring.diameter), (via.drill, via.diameter));
    assert_eq!(ring.at, via.at);
    assert!(made.is_partial());
    assert!(made.notes.iter().any(|n| n
        .message(eh3d_phoenix_rules::Lang::En)
        .contains("added by the program")));
    let wide = OdbBoardLimits {
        via_ring_nm: 100_000,
        ..OdbBoardLimits::default()
    };
    let made = odb_job_to_board(&job_of(&replaced(files(), "top/features", top)), &wide).unwrap();
    assert_eq!(
        made.board.vias.values().next().unwrap().diameter.get(),
        500_000
    );
}

#[test]
fn the_symbols_of_the_pads_have_their_shapes() {
    let nm = |v: i64| Nm::new(v).unwrap();
    let shape = |s: OdbSymbolShape| pad_symbol(&s, 1_000).map(|p| (p.shape, p.approximation));
    assert_eq!(
        shape(OdbSymbolShape::Round { diameter: 600_000 }),
        Some((
            PadShape::Circle {
                diameter: nm(600_000)
            },
            None
        ))
    );
    assert_eq!(
        shape(OdbSymbolShape::Square { side: 500_000 }),
        Some((
            PadShape::Rect {
                width: nm(500_000),
                height: nm(500_000)
            },
            None
        ))
    );
    assert_eq!(
        shape(OdbSymbolShape::Rect {
            width: 900_000,
            height: 500_000,
            radius: 0
        }),
        Some((
            PadShape::Rect {
                width: nm(900_000),
                height: nm(500_000)
            },
            None
        ))
    );
    assert_eq!(
        shape(OdbSymbolShape::Oval {
            width: 900_000,
            height: 500_000
        }),
        Some((
            PadShape::Oblong {
                width: nm(900_000),
                height: nm(500_000)
            },
            None
        ))
    );
    let donut = shape(OdbSymbolShape::Donut {
        outer: 800_000,
        inner: 400_000,
    })
    .unwrap();
    assert_eq!(
        donut.0,
        PadShape::Circle {
            diameter: nm(800_000)
        }
    );
    assert!(donut.1.is_some());
    assert_eq!(
        shape(OdbSymbolShape::Diamond {
            width: 1,
            height: 1
        }),
        None
    );
    // thermal symbols: the outer size, in microns here
    let thermal = |name: &str| shape(OdbSymbolShape::Other(name.to_owned()));
    assert_eq!(
        thermal("thr1000x600x45x4x200").unwrap().0,
        PadShape::Circle {
            diameter: nm(1_000_000)
        }
    );
    assert_eq!(
        thermal("ths1000x600x45x4x200").unwrap().0,
        PadShape::Circle {
            diameter: nm(1_000_000)
        }
    );
    assert_eq!(
        thermal("s_thr1000x600x45x4x200").unwrap().0,
        PadShape::Rect {
            width: nm(1_000_000),
            height: nm(1_000_000)
        }
    );
    assert_eq!(
        thermal("s_ths1000x600x45x4x200").unwrap().0,
        PadShape::Rect {
            width: nm(1_000_000),
            height: nm(1_000_000)
        }
    );
    assert_eq!(
        thermal("rc_ths1200x800x0x4x200x100").unwrap().0,
        PadShape::Rect {
            width: nm(1_200_000),
            height: nm(800_000)
        }
    );
    assert_eq!(
        thermal("o_ths1200x800x0x4x200x100").unwrap().0,
        PadShape::Oblong {
            width: nm(1_200_000),
            height: nm(800_000)
        }
    );
    for unknown in ["hex120", "thr", "thrx", "thr0x0", "rc_ths100", "star5", ""] {
        assert!(thermal(unknown).is_none(), "{unknown}");
    }
    // sizes outside the range of the model have no shape
    assert!(shape(OdbSymbolShape::Round { diameter: 1 << 40 }).is_none());
}

#[test]
fn damage_at_random_never_panics() {
    // a fixed seed: every cut of the top layer, and a byte of the profile changed at each place
    let base = files();
    let top = TOP.as_bytes();
    for cut in 0..top.len() {
        let text = String::from_utf8_lossy(&top[..cut]).into_owned();
        let job = job_of(&replaced(base.clone(), "top/features", &text));
        let _ = odb_job_to_board(&job, &OdbBoardLimits::default());
    }
    let mut seed: u64 = 0x5eed_0dbb;
    for _ in 0..200 {
        let mut bytes = PROFILE.as_bytes().to_vec();
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let at = (seed >> 33) as usize % bytes.len();
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        bytes[at] = b" 0123456789-.NYIHPSOBCE\n"[(seed >> 33) as usize % 24];
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let job = job_of(&replaced(base.clone(), "profile", &text));
        let _ = odb_job_to_board(&job, &OdbBoardLimits::default());
    }
}

// ---- components, footprints, pads and nets ----

const PARTS_MATRIX: &str = "STEP {\n COL=1\n NAME=pcb\n}\n\
LAYER {\n ROW=1\n CONTEXT=BOARD\n TYPE=COMPONENT\n NAME=comp_top\n}\n\
LAYER {\n ROW=2\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=top\n}\n\
LAYER {\n ROW=3\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=bottom\n}\n\
LAYER {\n ROW=4\n CONTEXT=BOARD\n TYPE=COMPONENT\n NAME=comp_bot\n}\n\
LAYER {\n ROW=5\n CONTEXT=BOARD\n TYPE=DRILL\n NAME=drill\n}\n";

const PARTS_TOP: &str = "UNITS=MM\n$0 r150\n$1 r1000\n$2 rect1200x800\nL 5 5 9 5 0 P 0\nP 10 10 2 P 0 0\nP 12 10 2 P 0 0\nP 20 10 1 P 0 0\n";

const PARTS_BOTTOM: &str = "UNITS=MM\n$0 r1000\nP 20 10 0 P 0 0\nP 30 10 0 P 0 0\n";

pub(crate) fn parts_files() -> Vec<(&'static str, String)> {
    let f = |p: &'static str, t: &str| (p, t.to_owned());
    vec![
        f("job/matrix/matrix", PARTS_MATRIX),
        f("job/misc/info", "JOB_NAME=parts\nUNITS=MM\n"),
        f("job/steps/pcb/stephdr", "UNITS=MM\n"),
        f("job/steps/pcb/profile", PROFILE),
        f("job/steps/pcb/layers/top/features", PARTS_TOP),
        f("job/steps/pcb/layers/bottom/features", PARTS_BOTTOM),
        f("job/steps/pcb/layers/drill/features", "UNITS=MM\n$0 r600\nP 20 10 0 P 0 0\n"),
        f(
            "job/steps/pcb/layers/drill/tools",
            "UNITS=MM\nTOOLS {\n NUM=1\n TYPE=PLATED\n DRILL_SIZE=600\n}\n",
        ),
        f(
            "job/steps/pcb/layers/comp_top/components",
            "UNITS=MM\nCMP 0 11 10 0 N R1 10k\nTOP 0 10 10 0 N 0 0 1\nTOP 1 12 10 0 N 1 0 2\nCMP 1 20 10 0 N J1 Conn\nTOP 0 20 10 0 N 0 0 1\n",
        ),
        f(
            "job/steps/pcb/layers/comp_bot/components",
            "UNITS=MM\nCMP 2 30 10 0 M C1 100n\nTOP 0 30 10 0 M 1 0 1\n",
        ),
        f(
            "job/steps/pcb/eda/data",
            "UNITS=MM\nLYR top bottom\nNET GND\nSNT TOP T 0 0\nNET VCC\nSNT TOP T 0 0\nPKG R0603 1 0 0 1 1\nPIN 1 S 0 0 0 E S\nPKG HDR 1 0 0 1 1\nPIN 1 T 0 0 0 E T\nPKG C0603 1 0 0 1 1\nPIN 1 S 0 0 0 E S\n",
        ),
        f(
            "job/steps/pcb/netlists/cadnet/netlist",
            "UNITS=MM\n$0 GND\n$1 VCC\n0 0.1 10 10 T e e\n1 0.1 12 10 T e e\n",
        ),
    ]
}

/// The place of a pad on the board, by the rules of the model.
fn pad_at(board: &Board, component: &str, number: &str) -> (i64, i64) {
    let (cid, c) = board
        .components
        .iter()
        .find(|(_, c)| c.refdes == component)
        .unwrap();
    let pads = &board.footprints[&c.footprint].pads;
    let (pid, _) = pads.iter().find(|(_, p)| p.number == number).unwrap();
    let p = eh3d_phoenix_board::connectivity::pad_position(
        board,
        eh3d_phoenix_board::PadRef {
            component: *cid,
            pad: *pid,
        },
    )
    .unwrap();
    (p.x_nm.get(), p.y_nm.get())
}

fn net_name_of(board: &Board, component: &str, number: &str) -> Option<String> {
    let (cid, c) = board
        .components
        .iter()
        .find(|(_, c)| c.refdes == component)
        .unwrap();
    let (pid, _) = board.footprints[&c.footprint]
        .pads
        .iter()
        .find(|(_, p)| p.number == number)
        .unwrap();
    board
        .pad_nets
        .iter()
        .find(|n| n.component == *cid && n.pad == *pid)
        .map(|n| board.nets[&n.net].name.clone())
}

#[test]
fn two_components_with_pads_hole_and_nets_become_parts() {
    let made = convert(&job_of(&parts_files()));
    let board = &made.board;
    assert_eq!(errors(board), 0);
    assert_eq!(board.components.len(), 3, "{:?}", made.notes);
    let find = |name: &str| {
        board
            .components
            .values()
            .find(|c| c.refdes == name)
            .unwrap()
    };
    let r1 = find("R1");
    assert_eq!((r1.value.as_str(), r1.side), ("10k", Side::Top));
    assert_eq!(board.footprints[&r1.footprint].name, "R0603");
    assert_eq!((r1.at.x_nm.get(), r1.at.y_nm.get()), (mm(11), mm(10)));
    let c1 = find("C1");
    assert_eq!(c1.side, Side::Bottom);
    assert_eq!(board.footprints[&c1.footprint].name, "C0603");
    // the pads: shape, hole and layers
    let r1_pads: Vec<_> = board.footprints[&r1.footprint].pads.values().collect();
    assert_eq!(r1_pads.len(), 2);
    assert!(r1_pads.iter().all(|p| p.shape
        == PadShape::Rect {
            width: Nm::new(1_200_000).unwrap(),
            height: Nm::new(800_000).unwrap()
        }
        && p.drill.is_none()
        && p.layers.len() == 1));
    let j1 = find("J1");
    let j1_pad = board.footprints[&j1.footprint]
        .pads
        .values()
        .next()
        .unwrap();
    assert_eq!(j1_pad.drill.map(Nm::get), Some(600_000));
    assert!(j1_pad.plated);
    assert_eq!(j1_pad.layers.len(), 2);
    assert_eq!(
        j1_pad.shape,
        PadShape::Circle {
            diameter: Nm::new(1_000_000).unwrap()
        }
    );
    // the pads lie on their toeprints
    assert_eq!(pad_at(board, "R1", "1"), (mm(10), mm(10)));
    assert_eq!(pad_at(board, "R1", "2"), (mm(12), mm(10)));
    assert_eq!(pad_at(board, "J1", "1"), (mm(20), mm(10)));
    assert_eq!(pad_at(board, "C1", "1"), (mm(30), mm(10)));
    // the nets of the pads, from the list of nets
    assert_eq!(net_name_of(board, "R1", "1").as_deref(), Some("GND"));
    assert_eq!(net_name_of(board, "R1", "2").as_deref(), Some("VCC"));
    assert_eq!(net_name_of(board, "J1", "1").as_deref(), Some("GND"));
    assert_eq!(net_name_of(board, "C1", "1").as_deref(), Some("VCC"));
    assert_eq!(board.pad_nets.len(), 4);
    assert_eq!(board.nets.len(), 3);
    // no pad is left over: nothing is a free part
    assert!(board
        .components
        .values()
        .all(|c| !c.refdes.starts_with("ODB")));
    assert_eq!(made.counts.components, 3);
    assert_eq!(made.counts.footprints, 3);
    assert_eq!(made.counts.pads, 4);
    assert_eq!(made.counts.pad_nets, 4);
    assert!(!made.notes.iter().any(|n| n.detail.contains("toeprint")));
}

#[test]
fn a_turned_component_keeps_its_pads_on_the_toeprints() {
    for turn in ["0", "90", "45", "30.5", "270", "180"] {
        for mirror in ["N", "M"] {
            let comp_top = format!(
                "UNITS=MM\nCMP 0 11 10 {turn} {mirror} R1 10k\nTOP 0 10 10 0 N 0 0 1\nTOP 1 12 10 0 N 1 0 2\nCMP 1 20 10 0 N J1 Conn\nTOP 0 20 10 0 N 0 0 1\n"
            );
            let comp_bot =
                format!("UNITS=MM\nCMP 2 30 10 {turn} M C1 100n\nTOP 0 30 10 0 M 1 0 1\n");
            let f = replaced(
                replaced(parts_files(), "comp_top/components", &comp_top),
                "comp_bot/components",
                &comp_bot,
            );
            let made = convert(&job_of(&f));
            let b = &made.board;
            for (c, n, at) in [
                ("R1", "1", (mm(10), mm(10))),
                ("R1", "2", (mm(12), mm(10))),
                ("J1", "1", (mm(20), mm(10))),
                ("C1", "1", (mm(30), mm(10))),
            ] {
                let got = pad_at(b, c, n);
                assert!(
                    (got.0 - at.0).abs() <= 2 && (got.1 - at.1).abs() <= 2,
                    "{turn} {mirror} {c}.{n}: {got:?}"
                );
            }
            assert_eq!(errors(b), 0, "{turn} {mirror}");
        }
    }
}

#[test]
fn a_rotated_flash_gives_a_turned_pad_and_equal_footprints_are_shared() {
    // two resistors with the same package and the same pads share one footprint
    let comp_top = "UNITS=MM\nCMP 0 11 10 0 N R1 10k\nTOP 0 10 10 0 N 0 0 1\nTOP 1 12 10 0 N 1 0 2\nCMP 0 111 10 0 N R2 10k\nTOP 0 110 10 0 N 0 0 1\nTOP 1 112 10 0 N 1 0 2\n";
    let top = "UNITS=MM\n$0 rect1200x800\nP 10 10 0 P 0 0\nP 12 10 0 P 0 0\nP 110 10 0 P 0 0\nP 112 10 0 P 0 0\n";
    let f = replaced(
        replaced(parts_files(), "comp_top/components", comp_top),
        "top/features",
        top,
    );
    let made = convert(&job_of(&f));
    let r = |n: &str| {
        made.board
            .components
            .values()
            .find(|c| c.refdes == n)
            .unwrap()
            .footprint
    };
    assert_eq!(r("R1"), r("R2"));
    assert_eq!(made.board.footprints.len(), 3);
    // a pad flashed with a turn of 90 degrees is turned on the board
    let top = "UNITS=MM\n$0 rect1200x800\nP 10 10 0 P 0 1\nP 12 10 0 P 0 0\n";
    let comp_top =
        "UNITS=MM\nCMP 0 11 10 0 N R1 10k\nTOP 0 10 10 0 N 0 0 1\nTOP 1 12 10 0 N 1 0 2\n";
    let f = replaced(
        replaced(parts_files(), "comp_top/components", comp_top),
        "top/features",
        top,
    );
    let made = convert(&job_of(&f));
    let fp = &made
        .board
        .footprints
        .values()
        .find(|f| f.name == "R0603")
        .unwrap();
    let mut turns: Vec<i64> = fp.pads.values().map(|p| p.rotation.get()).collect();
    turns.sort_unstable();
    assert_eq!(turns, vec![0, 270_000_000]);
}

#[test]
fn a_pad_or_a_hole_that_belongs_to_no_component_is_a_part_of_its_own() {
    let top = "UNITS=MM\n$0 r1000\n$1 r150\nP 50 5 0 P 0 0\nP 60 5 1 P 0 0\n";
    let comp_top = "UNITS=MM\n";
    let drill = "UNITS=MM\n$0 r600\n$1 r3000\nP 50 5 0 P 0 0\nP 70 15 1 P 0 0\n";
    let tools = "UNITS=MM\nTOOLS {\n NUM=1\n TYPE=PLATED\n DRILL_SIZE=600\n}\nTOOLS {\n NUM=2\n TYPE=NON_PLATED\n DRILL_SIZE=3000\n}\n";
    let f = replaced(
        replaced(
            replaced(
                replaced(parts_files(), "top/features", top),
                "comp_top/components",
                comp_top,
            ),
            "drill/features",
            drill,
        ),
        "drill/tools",
        tools,
    );
    let made = convert(&job_of(&f));
    let b = &made.board;
    let mut names: Vec<&str> = b.components.values().map(|c| c.refdes.as_str()).collect();
    names.sort_unstable();
    // C1 stays; two flashes with no component; the plated hole belongs to the first flash, the
    // other hole is a part with a hole that is not plated
    assert_eq!(names, vec!["C1", "ODBH1", "ODBP1", "ODBP2", "ODBP3"]);
    let hole = b.components.values().find(|c| c.refdes == "ODBH1").unwrap();
    let pad = b.footprints[&hole.footprint].pads.values().next().unwrap();
    assert_eq!(pad.drill.map(Nm::get), Some(3_000_000));
    assert!(!pad.plated);
    let with_hole = b
        .footprints
        .values()
        .flat_map(|f| f.pads.values())
        .filter(|p| p.drill == Some(Nm::new(600_000).unwrap()))
        .count();
    assert_eq!(with_hole, 1);
    assert_eq!(errors(b), 0);
    // the setting leaves them out, counted
    let off = OdbBoardLimits {
        free_pads_as_parts: false,
        ..OdbBoardLimits::default()
    };
    let made = odb_job_to_board(&job_of(&f), &off).unwrap();
    assert!(made
        .board
        .components
        .values()
        .all(|c| !c.refdes.starts_with("ODB")));
    let text: Vec<String> = made.notes.iter().map(|n| n.detail.clone()).collect();
    assert!(
        text.iter()
            .any(|t| t.contains("a pad that belongs to no component: 3")),
        "{text:?}"
    );
    assert!(
        text.iter()
            .any(|t| t.contains("a hole that belongs to no pad: 1")),
        "{text:?}"
    );
}

#[test]
fn a_toeprint_with_no_pad_and_a_pad_with_no_shape_are_noted_or_refused() {
    // R1 has no flash at its second toeprint
    let top = "UNITS=MM\n$0 rect1200x800\nP 10 10 0 P 0 0\nP 20 10 0 P 0 0\n";
    let made = convert(&job_of(&replaced(parts_files(), "top/features", top)));
    assert!(made.notes.iter().any(|n| n
        .detail
        .contains("a toeprint with no pad on the copper layers: 1")));
    let r1 = made
        .board
        .components
        .values()
        .find(|c| c.refdes == "R1")
        .unwrap();
    assert_eq!(made.board.footprints[&r1.footprint].pads.len(), 1);
    // a flash with a symbol that has no shape never refuses the board: a small pad, listed
    let top = "UNITS=MM\n$0 hex120\nP 10 10 0 P 0 0\n";
    let made = convert(&job_of(&replaced(parts_files(), "top/features", top)));
    assert!(made.is_partial());
    assert!(made
        .notes
        .iter()
        .any(|n| n.code == ODB_BOARD_SYMBOL && n.severity == crate::codes::Severity::Warning));
    let pad = &made.approximated_pads[0];
    assert_eq!(
        (
            pad.reference.as_str(),
            pad.pad.as_str(),
            pad.symbol.as_str()
        ),
        ("R1", "1", "hex120")
    );
    assert_eq!(pad.shape, "a small circle");
    let r1 = made
        .board
        .components
        .values()
        .find(|c| c.refdes == "R1")
        .unwrap();
    assert_eq!(
        made.board.footprints[&r1.footprint]
            .pads
            .values()
            .next()
            .unwrap()
            .shape,
        PadShape::Circle {
            diameter: Nm::new(100_000).unwrap()
        }
    );
}

#[test]
fn a_mirrored_record_is_turned_first_and_mirrored_then() {
    // a pad of 1.2 by 0.8 turned 30 degrees clockwise and mirrored lies 30 degrees
    // counter-clockwise
    let top = "UNITS=MM\n$0 rect1200x800\nP 10 10 0 P 0 9 30\nP 12 10 0 P 0 8 30\n";
    let made = convert(&job_of(&replaced(parts_files(), "top/features", top)));
    let r1 = made
        .board
        .components
        .values()
        .find(|c| c.refdes == "R1")
        .unwrap();
    let mut turns: Vec<i64> = made.board.footprints[&r1.footprint]
        .pads
        .values()
        .map(|p| p.rotation.get())
        .collect();
    turns.sort_unstable();
    assert_eq!(turns, vec![30_000_000, 330_000_000]);
}

/// The turn of C1, a component of the bottom turned 90 degrees, with two pins at the given places
/// on the board and the package pins at -1 and 1 mm in y.
fn bottom_turn(first: &str, second: &str) -> i64 {
    let comp = format!(
        "UNITS=MM\nCMP 0 30 10 90 N C1 100n\nTOP 0 {first} 0 N 1 0 1\nTOP 1 {second} 0 N 0 0 2\n"
    );
    let eda =
        "UNITS=MM\nNET GND\nNET VCC\nPKG C 1 0 0 1 1\nPIN 1 S 0 -1 0 E S\nPIN 2 S 0 1 0 E S\n";
    let bottom = format!("UNITS=MM\n$0 r500\nP {first} 0 P 0 0\nP {second} 0 P 0 0\n");
    let f = replaced(
        replaced(
            replaced(parts_files(), "comp_bot/components", &comp),
            "eda/data",
            eda,
        ),
        "bottom/features",
        &bottom,
    );
    let made = convert(&job_of(&f));
    let first: Vec<&str> = first.split(' ').collect();
    let at = (first[0].parse().unwrap(), first[1].parse().unwrap());
    assert_eq!(pad_at(&made.board, "C1", "1"), (mm(at.0), mm(at.1)));
    made.board
        .components
        .values()
        .find(|c| c.refdes == "C1")
        .unwrap()
        .rotation
        .get()
}

#[test]
fn a_component_of_the_bottom_is_turned_as_its_pins_say() {
    // turned clockwise and then mirrored: pin 1 at (0, -1) goes to (-1, 0) and then to (1, 0)
    assert_eq!(bottom_turn("31 10", "29 10"), 90_000_000);
    // a package stored already mirrored is only turned
    assert_eq!(bottom_turn("29 10", "31 10"), 270_000_000);
}

#[test]
fn a_toeprint_written_a_few_nanometres_off_its_pad_takes_it() {
    let comp = "UNITS=MM\nCMP 0 11 10 0 N R1 10k\nTOP 0 10.000002 9.999999 0 N 0 0 1\nTOP 1 12 10.0000013 0 N 1 0 2\nCMP 1 20 10 0 N J1 Conn\nTOP 0 20.000001 10 0 N 0 0 1\n";
    let made = convert(&job_of(&replaced(
        parts_files(),
        "comp_top/components",
        comp,
    )));
    assert_eq!(errors(&made.board), 0);
    // no pad is left over as a part of its own, and the hole is found
    assert_eq!(made.board.components.len(), 3, "{:?}", made.notes);
    assert_eq!(pad_at(&made.board, "R1", "1"), (10_000_002, 9_999_999));
    let j1 = made
        .board
        .components
        .values()
        .find(|c| c.refdes == "J1")
        .unwrap();
    assert!(made.board.footprints[&j1.footprint]
        .pads
        .values()
        .all(|p| p.drill.is_some()));
}

#[test]
fn the_net_of_the_unconnected_pins_is_no_net() {
    let eda =
        "UNITS=MM\nLYR top bottom\nNET $NONE$\nNET VCC\nPKG R0603 1 0 0 1 1\nPIN 1 S 0 0 0 E S\n";
    let made = convert(&job_of(&replaced(parts_files(), "eda/data", eda)));
    assert_eq!(net_name_of(&made.board, "R1", "1"), None);
    assert!(made.board.nets.values().all(|n| n.name != "$NONE$"));
}

#[test]
fn a_surface_that_crosses_itself_is_left_out_with_a_note() {
    let top = "UNITS=MM\nS P 0\nOB 0 0 I\nOS 10 10\nOS 10 0\nOS 0 8\nOS 0 0\nOE\nSE\n";
    let made = convert(&job_of(&replaced(files(), "top/features", top)));
    assert_eq!(errors(&made.board), 0);
    assert!(made.board.zones.is_empty());
    assert!(made
        .notes
        .iter()
        .any(|n| n.detail.contains("crosses itself: 1")));
}

#[test]
fn a_loop_of_a_few_nanometres_in_the_outline_is_merged() {
    // the third and fourth points step back by 200 nm and cross the edge before them
    let profile = "UNITS=MM\nS P 0\nOB 0 0 I\nOS 40 0\nOS 40.0004 0\nOS 40.0002 0.0001\nOS 40.0002 -0.0001\nOS 40 20\nOS 0 20\nOS 0 0\nOE\nSE\n";
    let made = convert(&job_of(&replaced(files(), "pcb/profile", profile)));
    assert_eq!(errors(&made.board), 0);
    assert_eq!(made.board.outline.len(), 4);
}

#[test]
fn inner_copper_listed_after_the_bottom_is_put_before_it() {
    let matrix = "STEP {\n COL=1\n NAME=pcb\n}\n\
LAYER {\n ROW=1\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=top\n}\n\
LAYER {\n ROW=2\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=bottom\n}\n\
LAYER {\n ROW=3\n CONTEXT=BOARD\n TYPE=SOLDER_MASK\n NAME=mask_low\n}\n\
LAYER {\n ROW=4\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=mid1\n}\n\
LAYER {\n ROW=5\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=mid2\n}\n";
    let made = convert(&job_of(&replaced(files(), "matrix/matrix", matrix)));
    let names: Vec<&str> = made
        .board
        .copper_stack
        .iter()
        .map(|id| made.board.layers[id].name.as_str())
        .collect();
    assert_eq!(names, vec!["top", "mid1", "mid2", "bottom"]);
    let mask = made
        .board
        .layers
        .values()
        .find(|l| l.name == "mask_low")
        .unwrap();
    assert_eq!(mask.side, Some(Side::Bottom));
}

#[test]
fn nets_come_from_the_netlist_when_the_job_has_no_eda_nets_and_a_net_out_of_range_is_none() {
    let eda = "UNITS=MM\nLYR top bottom\nPKG R0603 1 0 0 1 1\nPIN 1 S 0 0 0 E S\nPKG HDR 1 0 0 1 1\nPIN 1 T 0 0 0 E T\nPKG C0603 1 0 0 1 1\nPIN 1 S 0 0 0 E S\n";
    let made = convert(&job_of(&replaced(parts_files(), "eda/data", eda)));
    assert_eq!(net_name_of(&made.board, "R1", "1").as_deref(), Some("GND"));
    assert_eq!(net_name_of(&made.board, "R1", "2").as_deref(), Some("VCC"));
    // a toeprint that names a net the job does not have is not on a net
    let comp = "UNITS=MM\nCMP 0 11 10 0 N R1 10k\nTOP 0 10 10 0 N 77 0 1\nTOP 1 12 10 0 N 4294967295 0 2\n";
    let made = convert(&job_of(&replaced(
        parts_files(),
        "comp_top/components",
        comp,
    )));
    assert_eq!(net_name_of(&made.board, "R1", "1"), None);
    assert_eq!(net_name_of(&made.board, "R1", "2"), None);
}

#[test]
fn the_same_reference_twice_is_renamed_and_the_components_are_limited() {
    let comp = "UNITS=MM\nCMP 0 11 10 0 N R1 10k\nTOP 0 10 10 0 N 0 0 1\nCMP 0 11 10 0 N R1 10k\nTOP 0 12 10 0 N 0 0 1\n";
    let job = job_of(&replaced(parts_files(), "comp_top/components", comp));
    let made = convert(&job);
    let mut names: Vec<&str> = made
        .board
        .components
        .values()
        .map(|c| c.refdes.as_str())
        .collect();
    names.sort_unstable();
    assert!(
        names.contains(&"R1") && names.contains(&"R1#2"),
        "{names:?}"
    );
    assert_eq!(errors(&made.board), 0);
    let few = OdbBoardLimits {
        max_components: 2,
        ..OdbBoardLimits::default()
    };
    assert_eq!(
        odb_job_to_board(&job_of(&parts_files()), &few)
            .unwrap_err()
            .code,
        LIMIT_EXCEEDED
    );
}

#[test]
fn the_parts_come_out_the_same_every_time() {
    let job = job_of(&parts_files());
    let a = convert(&job).board.to_bytes().unwrap();
    assert_eq!(a, convert(&job).board.to_bytes().unwrap());
    assert_eq!(Board::from_bytes(&a).unwrap().to_bytes().unwrap(), a);
}

/// True when a note of the conversion says `words`.
fn said(made: &crate::odb_to_board::OdbBoard, words: &str) -> bool {
    made.notes.iter().any(|n| n.detail.contains(words))
}

#[test]
fn a_record_of_a_drill_layer_that_makes_no_hole_is_said() {
    // a line drawn with a square symbol is neither a hole nor a round slot
    let drill = "UNITS=MM\n$0 r300\n$1 s200\nP 3 3 0 P 0 0\nL 5 5 8 5 1 P 0\n";
    let made = convert(&job_of(&replaced(files(), "drill/features", drill)));
    assert!(
        said(&made, "not a round hole or a round slot"),
        "{:?}",
        made.notes
    );
}

#[test]
fn a_hole_size_shared_by_tools_of_two_kinds_is_said() {
    let tools = "UNITS=MM\nTOOLS {\n NUM=1\n TYPE=VIA\n DRILL_SIZE=300\n}\nTOOLS {\n NUM=2\n TYPE=PLATED\n DRILL_SIZE=300\n}\n";
    let made = convert(&job_of(&replaced(files(), "drill/tools", tools)));
    assert!(
        said(&made, "drill tools of different kinds"),
        "{:?}",
        made.notes
    );
}

#[test]
fn a_via_takes_the_ring_of_a_pad_on_any_of_its_layers() {
    let top = "UNITS=MM\n$0 r150\nL 1 1 5 1 0 P 0\n";
    let bottom = "UNITS=MM\n$0 r600\nP 3 3 0 P 0 0\n";
    let list = replaced(
        replaced(files(), "top/features", top),
        "bottom/features",
        bottom,
    );
    let made = convert(&job_of(&list));
    let via = made.board.vias.values().next().unwrap();
    assert_eq!(via.diameter.get(), 600_000);
    assert!(made.added_rings.iter().all(|r| r.of != "via"));
}

#[test]
fn two_pads_at_one_place_of_a_layer_are_said() {
    let top = TOP.replace("P 10 10 0 P 0 0\n", "P 10 10 0 P 0 0\nP 10 10 1 P 0 0\n");
    let made = convert(&job_of(&replaced(files(), "top/features", &top)));
    assert!(said(&made, "on top of another pad"), "{:?}", made.notes);
}

#[test]
fn a_step_that_repeats_other_steps_is_said() {
    let header = "UNITS=MM\nSTEP-REPEAT {\n NAME=unit\n X=0\n Y=0\n DX=10\n DY=10\n NX=2\n NY=1\n ANGLE=0\n MIRROR=NO\n}\n";
    let made = convert(&job_of(&replaced(files(), "pcb/stephdr", header)));
    assert!(
        said(&made, "repeats other steps (unit)"),
        "{:?}",
        made.notes
    );
    assert!(made.is_partial());
}
