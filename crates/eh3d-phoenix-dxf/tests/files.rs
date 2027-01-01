// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-dxf/tests/files.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The reader, the chaining and the writer on the small drawings of `tests/dxf`, written by hand
//! with the results worked out by hand: a plate of four loose lines with a gap of 4 micrometres,
//! a hole and a text; a plate with four mounting holes made by inserts of one block; and a
//! stadium in inches with arcs written as bulges.

use eh3d_phoenix_dxf::codes::{
    ARCS_APPROXIMATED, CHAIN_OPEN, CUTOUT_NOT_KEPT, DUPLICATE_DROPPED, ENTITY_UNSUPPORTED,
    NO_CONTOUR, UNIT_UNKNOWN,
};
use eh3d_phoenix_dxf::geom::{bounds, twice_area};
use eh3d_phoenix_dxf::{extract_outline, read_dxf, write_dxf, DxfSettings, Seg, Shape};

const MM: i64 = 1_000_000;

const PLATE_LINES: &str = include_str!("../../../tests/dxf/plate_lines.dxf");
const PLATE_BLOCKS: &str = include_str!("../../../tests/dxf/plate_blocks.dxf");
const STADIUM: &str = include_str!("../../../tests/dxf/stadium_inches.dxf");

fn area_mm2(poly: &[(i64, i64)]) -> f64 {
    twice_area(poly).abs() as f64 / 2.0 / (MM as f64 * MM as f64)
}

#[test]
fn four_lines_with_a_gap_of_4_micrometres_make_the_plate_and_the_hole_is_listed() {
    let settings = DxfSettings::default();
    let read = read_dxf(PLATE_LINES, &settings).unwrap();
    assert_eq!(read.unit_mm, 1.0);
    assert_eq!(read.counts.get("LINE"), Some(&4));
    assert_eq!(read.counts.get("CIRCLE"), Some(&1));
    assert_eq!(read.counts.get("TEXT"), Some(&1));
    // no unit in the file, and a text that is not read
    let codes: Vec<&str> = read.report.findings.iter().map(|f| f.code).collect();
    assert_eq!(codes, vec![UNIT_UNKNOWN, ENTITY_UNSUPPORTED]);
    assert_eq!(
        read.report.findings[1].detail,
        "1 left out, on the layers NOTES"
    );

    let found = extract_outline(
        &read.drawing,
        Some("edge"),
        settings.join_tolerance_nm,
        &settings,
    );
    let exterior = found.exterior.clone().unwrap();
    assert_eq!(
        exterior,
        vec![(0, 0), (50 * MM, 0), (50 * MM, 30 * MM), (0, 30 * MM)]
    );
    assert_eq!(
        twice_area(&exterior),
        3000 * i128::from(MM) * i128::from(MM)
    );
    assert_eq!(found.holes.len(), 1);
    // a circle of radius 1.6 mm: 8.042 mm2, a little less as a polygon
    let hole = area_mm2(&found.holes[0]);
    assert!(hole > 7.95 && hole < 8.05, "{hole}");
    let codes: Vec<&str> = found.report.findings.iter().map(|f| f.code).collect();
    assert_eq!(codes, vec![CUTOUT_NOT_KEPT, ARCS_APPROXIMATED]);
    assert_eq!(
        (
            found.stats.pieces,
            found.stats.chains,
            found.stats.contours,
            found.stats.open_chains,
            found.stats.duplicates,
            found.stats.arcs_approximated
        ),
        (5, 1, 2, 0, 0, 1)
    );
}

#[test]
fn with_a_tolerance_below_the_gap_the_plate_is_lost_and_the_report_says_so() {
    let settings = DxfSettings::default();
    let read = read_dxf(PLATE_LINES, &settings).unwrap();
    let found = extract_outline(&read.drawing, Some("EDGE"), 1_000, &settings);
    // the chain of lines stays open; the only closed contour is the hole
    assert_eq!(found.stats.open_chains, 1);
    let taken = area_mm2(&found.exterior.unwrap());
    assert!(taken > 7.95 && taken < 8.05, "{taken}");
    // the hole is not the board: the open plate is an error, not a warning
    assert!(found.report.has_error());
    let codes: Vec<&str> = found.report.findings.iter().map(|f| f.code).collect();
    assert_eq!(codes, vec![CHAIN_OPEN, ARCS_APPROXIMATED]);
    assert!(found.report.findings[0]
        .detail
        .starts_with("4 pieces from (0.000, 0.000) mm to (0.004, 0.000) mm"));
}

#[test]
fn the_four_inserts_of_one_block_are_four_holes_of_1_5_mm_at_their_places() {
    let settings = DxfSettings::default();
    let read = read_dxf(PLATE_BLOCKS, &settings).unwrap();
    assert!(
        read.report.findings.is_empty(),
        "{:?}",
        read.report.findings
    );
    assert_eq!(read.counts.get("INSERT"), Some(&4));
    assert_eq!(read.counts.get("CIRCLE"), Some(&1));
    assert_eq!(read.counts.get("LWPOLYLINE"), Some(&1));
    assert_eq!(read.drawing.entities.len(), 5);
    let circles: Vec<_> = read
        .drawing
        .entities
        .iter()
        .filter_map(|e| match &e.shape {
            Shape::Circle { centre, radius } => Some((e.layer.as_str(), *centre, *radius)),
            _ => None,
        })
        .collect();
    assert_eq!(
        circles,
        vec![
            ("EDGE", (5 * MM, 5 * MM), 1_500_000),
            ("EDGE", (45 * MM, 5 * MM), 1_500_000),
            ("EDGE", (5 * MM, 25 * MM), 1_500_000),
            ("EDGE", (45 * MM, 25 * MM), 1_500_000),
        ]
    );
    let found = extract_outline(&read.drawing, None, settings.join_tolerance_nm, &settings);
    assert_eq!(
        twice_area(&found.exterior.unwrap()),
        3000 * i128::from(MM) * i128::from(MM)
    );
    assert_eq!(found.holes.len(), 4);
    for hole in &found.holes {
        // the polygon of a circle: all corners on it and the middle of the corners at its centre
        let n = hole.len() as i64;
        let centre = (
            hole.iter().map(|p| p.0).sum::<i64>() / n,
            hole.iter().map(|p| p.1).sum::<i64>() / n,
        );
        assert!(
            [(5, 5), (45, 5), (5, 25), (45, 25)]
                .iter()
                .any(|(x, y)| (centre.0 - x * MM).abs() < 100 && (centre.1 - y * MM).abs() < 100),
            "{centre:?}"
        );
        for p in hole {
            let r = ((p.0 - centre.0) as f64).hypot((p.1 - centre.1) as f64);
            assert!((r - 1_500_000.0).abs() < 200.0, "{r}");
        }
    }
    let codes: Vec<&str> = found.report.findings.iter().map(|f| f.code).collect();
    assert_eq!(codes, vec![CUTOUT_NOT_KEPT, ARCS_APPROXIMATED]);
    assert!(found.report.findings[0].detail.starts_with("4 cutouts"));
}

#[test]
fn a_stadium_in_inches_keeps_its_arcs_as_pieces_with_a_sweep_and_has_the_area_worked_out() {
    let settings = DxfSettings::default();
    let read = read_dxf(STADIUM, &settings).unwrap();
    assert_eq!(read.unit_mm, 25.4);
    assert!(read.report.findings.is_empty());
    let Shape::Path { segs, closed } = &read.drawing.entities[0].shape else {
        panic!("not a path");
    };
    assert!(*closed);
    assert_eq!(
        segs,
        &vec![
            Seg::line((0, 0), (50_800_000, 0)),
            Seg {
                a: (50_800_000, 0),
                b: (50_800_000, 25_400_000),
                sweep_udeg: 180_000_000
            },
            Seg::line((50_800_000, 25_400_000), (0, 25_400_000)),
            Seg {
                a: (0, 25_400_000),
                b: (0, 0),
                sweep_udeg: 180_000_000
            },
        ]
    );
    let found = extract_outline(&read.drawing, None, settings.join_tolerance_nm, &settings);
    let exterior = found.exterior.unwrap();
    // 2 by 1 inch and two half circles of radius half an inch: 2.7854 square inches
    let area = area_mm2(&exterior);
    assert!((area - 1797.03).abs() < 1.0, "{area}");
    let (low, high) = bounds(&exterior);
    assert!((low.0 + 12_700_000).abs() <= 5_000, "{low:?}");
    assert!((high.0 - 63_500_000).abs() <= 5_000, "{high:?}");
    assert_eq!((low.1, high.1), (0, 25_400_000));
    assert_eq!(found.stats.arcs_approximated, 2);
    assert!(found.holes.is_empty());
    let codes: Vec<&str> = found.report.findings.iter().map(|f| f.code).collect();
    assert_eq!(codes, vec![ARCS_APPROXIMATED]);
}

#[test]
fn what_is_read_and_written_and_read_again_is_the_same_drawing() {
    let settings = DxfSettings::default();
    for text in [PLATE_LINES, PLATE_BLOCKS, STADIUM] {
        let first = read_dxf(text, &settings).unwrap();
        let written = write_dxf(&first.drawing);
        let second = read_dxf(&written, &settings).unwrap();
        assert_eq!(first.drawing, second.drawing);
        // a drawing the suite wrote has its unit, so there is no finding about it
        assert!(
            second.report.findings.is_empty(),
            "{:?}",
            second.report.findings
        );
        assert_eq!(written, write_dxf(&second.drawing));
    }
}

const STADIUM_HOLES: &str = include_str!("../../../tests/dxf/stadium_holes.dxf");
const EMPTY_ENTITIES: &str = include_str!("../../../tests/dxf/empty_entities.dxf");
const REPEATED_LINE: &str = include_str!("../../../tests/dxf/rectangle_repeated_line.dxf");

#[test]
fn a_stadium_with_a_round_hole_and_a_square_hole_has_the_areas_worked_out() {
    let settings = DxfSettings::default();
    let read = read_dxf(STADIUM_HOLES, &settings).unwrap();
    assert_eq!(read.unit_mm, 1.0);
    assert_eq!(read.counts.get("LWPOLYLINE"), Some(&2));
    assert_eq!(read.counts.get("CIRCLE"), Some(&1));
    assert!(read.report.findings.is_empty());
    assert_eq!(read.drawing.entities.len(), 3);
    let found = extract_outline(
        &read.drawing,
        Some("edge"),
        settings.join_tolerance_nm,
        &settings,
    );
    // 40 by 20 mm and two half circles of radius 10 mm: 800 + 314.159 = 1114.159 mm2, a little
    // less as a polygon whose corners lie on the arcs
    let outline = area_mm2(&found.exterior.unwrap());
    assert!(outline > 1113.5 && outline < 1114.16, "{outline}");
    assert_eq!(found.holes.len(), 2);
    // the holes come largest first: a circle of radius 4 mm (50.265 mm2) and a rectangle 4 by 3 mm
    let round = area_mm2(&found.holes[0]);
    assert!(round > 50.0 && round < 50.27, "{round}");
    assert!((area_mm2(&found.holes[1]) - 12.0).abs() < 1e-9);
    assert_eq!(
        (
            found.stats.pieces,
            found.stats.chains,
            found.stats.contours,
            found.stats.open_chains,
            found.stats.duplicates,
            found.stats.arcs_approximated
        ),
        (9, 0, 3, 0, 0, 3)
    );
    let codes: Vec<&str> = found.report.findings.iter().map(|f| f.code).collect();
    assert_eq!(codes, vec![CUTOUT_NOT_KEPT, ARCS_APPROXIMATED]);
    assert!(found.report.findings[0].detail.starts_with("2 cutouts"));
}

#[test]
fn a_drawing_with_nothing_in_its_entities_is_read_and_has_no_contour() {
    let settings = DxfSettings::default();
    let read = read_dxf(EMPTY_ENTITIES, &settings).unwrap();
    assert_eq!(read.unit_mm, 1.0);
    assert!(read.drawing.entities.is_empty());
    assert!(read.counts.is_empty());
    assert!(read.report.findings.is_empty());
    let found = extract_outline(&read.drawing, Some("EDGE"), 10_000, &settings);
    assert_eq!(found.exterior, None);
    assert!(found.holes.is_empty());
    assert_eq!(
        (
            found.stats.pieces,
            found.stats.chains,
            found.stats.contours,
            found.stats.open_chains,
            found.stats.duplicates,
            found.stats.arcs_approximated
        ),
        (0, 0, 0, 0, 0, 0)
    );
    let codes: Vec<&str> = found.report.findings.iter().map(|f| f.code).collect();
    assert_eq!(codes, vec![NO_CONTOUR]);
    assert_eq!(
        found.report.findings[0].detail,
        "no closed contour on the layer EDGE"
    );
}

/// A plate of 40 by 20 mm, a circle of the paper space, a circle on a layer that is off and a
/// circle drawn looking from below, whose `x` is the other way round.
const HIDDEN_AND_MIRRORED: &str = "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n0\nLAYER\n2\nOLD\n70\n0\n62\n-7\n0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\nEDGE\n90\n4\n70\n1\n10\n0\n20\n0\n10\n40\n20\n0\n10\n40\n20\n20\n10\n0\n20\n20\n0\nCIRCLE\n8\nEDGE\n67\n1\n10\n100\n20\n100\n40\n50\n0\nCIRCLE\n8\nOLD\n10\n200\n20\n200\n40\n50\n0\nCIRCLE\n8\nEDGE\n10\n-10\n20\n10\n40\n2\n230\n-1\n0\nENDSEC\n0\nEOF\n";

#[test]
fn what_is_hidden_is_not_the_board_and_a_mirrored_circle_is_where_it_is_seen() {
    let settings = DxfSettings::default();
    let read = read_dxf(HIDDEN_AND_MIRRORED, &settings).unwrap();
    let circles: Vec<_> = read
        .drawing
        .entities
        .iter()
        .filter_map(|e| match &e.shape {
            Shape::Circle { centre, radius } => Some((*centre, *radius)),
            _ => None,
        })
        .collect();
    assert_eq!(circles, vec![((10 * MM, 10 * MM), 2 * MM)]);
    assert_eq!(read.drawing.entities.len(), 2);
    assert!(read
        .report
        .findings
        .iter()
        .any(|f| f.code == ENTITY_UNSUPPORTED));
}

#[test]
fn a_line_drawn_twice_is_dropped_and_an_open_polyline_is_listed() {
    let settings = DxfSettings::default();
    let read = read_dxf(REPEATED_LINE, &settings).unwrap();
    assert_eq!(read.counts.get("LINE"), Some(&5));
    assert_eq!(read.counts.get("LWPOLYLINE"), Some(&1));
    let found = extract_outline(
        &read.drawing,
        Some("EDGE"),
        settings.join_tolerance_nm,
        &settings,
    );
    let exterior = found.exterior.unwrap();
    assert_eq!(
        exterior,
        vec![(0, 0), (40 * MM, 0), (40 * MM, 20 * MM), (0, 20 * MM)]
    );
    // the fifth line goes from (40, 20) to (40, 0), the second one backwards
    assert_eq!(
        (
            found.stats.pieces,
            found.stats.chains,
            found.stats.contours,
            found.stats.open_chains,
            found.stats.duplicates,
            found.stats.arcs_approximated
        ),
        (7, 2, 1, 1, 1, 0)
    );
    let codes: Vec<&str> = found.report.findings.iter().map(|f| f.code).collect();
    assert_eq!(codes, vec![CHAIN_OPEN, DUPLICATE_DROPPED]);
    assert!(found.report.findings[0]
        .detail
        .starts_with("2 pieces from (100.000, 100.000) mm to (110.000, 110.000) mm"));
    assert!(found.holes.is_empty());
}
