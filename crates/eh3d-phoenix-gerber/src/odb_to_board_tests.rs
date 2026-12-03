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

const PROFILE: &str = "UNITS=MM\nS P 0\nOB 0 0 I\nOS 40 0\nOS 40 20\nOS 0 20\nOS 0 0\nOE\nSE\n";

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

fn job_of(files: &[(&str, String)]) -> OdbJobData {
    read_odb_job(&tar(files), None, &OdbJobLimits::default()).unwrap()
}

fn replaced(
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
fn errors(board: &Board) -> usize {
    board
        .validate()
        .iter()
        .filter(|d| matches!(d.severity, eh3d_diagnostic::Severity::Error))
        .count()
}

fn convert(job: &OdbJobData) -> crate::odb_to_board::OdbBoard {
    odb_job_to_board(job, &OdbBoardLimits::default()).unwrap()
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
    assert!(has("a pad of a copper layer: 2"), "{text:?}");
    assert!(has("a line with a clear polarity: 1"), "{text:?}");
    assert!(
        has("a record of a layer of a mask, a paste, a drawing or a route: 1"),
        "{text:?}"
    );
    assert!(
        has("a hole that is not a via of a board with two copper layers: 1"),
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
    assert!(made.board.outline.len() > 100);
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
        if limits.max_components == 0 {
            // the job has no components: nothing to refuse
            assert!(result.is_ok());
        } else {
            assert_eq!(result.unwrap_err().code, LIMIT_EXCEEDED);
        }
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
            height: 500_000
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
