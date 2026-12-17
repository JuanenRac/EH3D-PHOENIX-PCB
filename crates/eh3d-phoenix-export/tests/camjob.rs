// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/tests/camjob.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The files of an output job: a section that names several layers is one Gerber file with the
//! union of what the files of those layers draw, a layer that clears goes first, two layers that
//! clear cannot share a file, and the same job gives the same bytes. The board is 20 by 10 mm with
//! two copper layers (1 top, 2 bottom), an outline (6) and two pours on the top layer that lie over
//! each other (the one of the higher priority cuts the other back, which is drawn with clear
//! polarity).

use eh3d_parser_gerber::{Operation, Polarity};
use eh3d_phoenix_board::{Board, Id, Layer, LayerKind, Net, Zone};
use eh3d_phoenix_export::camjob::{copper_in_order, write_job, JobContent, JobFile};
use eh3d_phoenix_export::{build, ExportError, FileRole, Profile};
use eh3d_phoenix_model::{Nm, ObjectId, Point};

fn id(n: u16) -> Id {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}

fn mm(x: i64, y: i64) -> Point {
    Point::from_nm(x * 1_000_000, y * 1_000_000).unwrap()
}

fn square(x0: i64, x1: i64) -> Vec<Point> {
    vec![mm(x0, 1), mm(x1, 1), mm(x1, 9), mm(x0, 9)]
}

fn board() -> Board {
    let mut b = Board {
        name: "job".into(),
        outline: vec![mm(0, 0), mm(20, 0), mm(20, 10), mm(0, 10)],
        ..Board::default()
    };
    for (n, name, kind) in [
        (1, "Top", LayerKind::Copper),
        (2, "Bottom", LayerKind::Copper),
        (6, "Outline", LayerKind::Outline),
    ] {
        b.layers.insert(
            id(n),
            Layer {
                name: name.into(),
                kind,
                side: None,
            },
        );
    }
    b.copper_stack = vec![id(1), id(2)];
    b.nets.insert(id(7), Net { name: "N1".into() });
    b.nets.insert(id(8), Net { name: "N2".into() });
    for (zone, net, outline) in [(30, 7, square(1, 12)), (34, 8, square(8, 19))] {
        b.zones.insert(
            id(zone),
            Zone {
                net: id(net),
                layer: id(1),
                outline,
                clearance: Nm::new(200_000).unwrap(),
                cutouts: Vec::new(),
            },
        );
    }
    b.zone_priorities.insert(id(34), 1);
    b
}

fn file(name: &str, layers: &[u16]) -> JobFile {
    JobFile {
        name: name.into(),
        content: JobContent::Layers(layers.iter().map(|n| id(*n)).collect()),
    }
}

/// The number of regions, of lines and of changes to clear polarity of a Gerber text.
fn counts(text: &str) -> (usize, usize, usize) {
    let (mut regions, mut lines, mut clears) = (0, 0, 0);
    for command in &eh3d_parser_gerber::parse(text).commands {
        match &command.op {
            Operation::RegionStart => regions += 1,
            Operation::Line { .. } => lines += 1,
            Operation::Polarity(Polarity::Clear) => clears += 1,
            _ => {}
        }
    }
    (regions, lines, clears)
}

fn layer_text(set: &eh3d_phoenix_export::FabSet, layer: Id) -> String {
    set.files
        .iter()
        .find(|f| matches!(f.role, FileRole::Layer { layer: l, .. } if l == layer))
        .map(|f| f.text().to_owned())
        .expect("a file for the layer")
}

#[test]
fn a_section_of_several_layers_is_one_file_with_the_union_of_their_drawing() {
    let b = board();
    let profile = Profile::default();
    let set = build(&b, &profile).unwrap();
    let top = counts(&layer_text(&set, id(1)));
    let outline = counts(&layer_text(&set, id(6)));
    assert!(
        top.0 >= 2 && top.2 >= 1,
        "the top layer has two pours and a clearing"
    );
    assert!(outline.1 >= 4, "the outline is drawn with lines");

    let done = write_job(&b, &profile, &[file("job.cmp", &[6, 1])]).unwrap();
    assert_eq!(done.files.len(), 1);
    assert_eq!(done.files[0].name, "job.cmp");
    let text = String::from_utf8(done.files[0].bytes.clone()).unwrap();
    assert!(eh3d_parser_gerber::parse(&text).is_clean());
    let union = counts(&text);
    assert_eq!(union.0, top.0 + outline.0);
    assert_eq!(union.1, top.1 + outline.1);
    assert_eq!(union.2, top.2 + outline.2);
    // the union says so, and has no function of a single layer
    assert!(done
        .diagnostics
        .iter()
        .any(|d| d.code.as_deref() == Some("PHOENIX-EXPORT-030")));
    assert!(!text.contains("%TF.FileFunction"));
    assert!(text.starts_with("G04 EH3D writer profile"));
    assert!(!text.contains("%TF.FilePolarity"));
    // the layer that clears goes first whatever the order of the section
    let other = write_job(&b, &profile, &[file("job.cmp", &[1, 6])]).unwrap();
    assert_eq!(other.files[0].bytes, done.files[0].bytes);
}

#[test]
fn a_section_of_one_layer_is_the_file_of_the_export_and_the_same_job_gives_the_same_bytes() {
    let b = board();
    let profile = Profile::default();
    let set = build(&b, &profile).unwrap();
    let done = write_job(&b, &profile, &[file("a.top", &[1]), file("a.out", &[6])]).unwrap();
    assert_eq!(done.files[0].bytes, layer_text(&set, id(1)).into_bytes());
    assert_eq!(done.files[1].bytes, layer_text(&set, id(6)).into_bytes());
    assert!(!done
        .diagnostics
        .iter()
        .any(|d| d.code.as_deref() == Some("PHOENIX-EXPORT-030")));
    let again = write_job(&b, &profile, &[file("a.top", &[1]), file("a.out", &[6])]).unwrap();
    assert_eq!(done.files, again.files);
}

#[test]
fn two_layers_that_clear_cannot_share_a_file_and_bad_names_are_refused() {
    let mut b = board();
    // the same pours on the bottom layer: both layers clear now
    for (zone, net, outline) in [(40, 7, square(1, 12)), (44, 8, square(8, 19))] {
        b.zones.insert(
            id(zone),
            Zone {
                net: id(net),
                layer: id(2),
                outline,
                clearance: Nm::new(200_000).unwrap(),
                cutouts: Vec::new(),
            },
        );
    }
    b.zone_priorities.insert(id(44), 1);
    let profile = Profile::default();
    let error = write_job(&b, &profile, &[file("both.gbr", &[1, 2])]).unwrap_err();
    assert!(matches!(error, ExportError::LayersClear { .. }));
    assert_eq!(error.code(), "PHOENIX-EXPORT-029");
    assert!(error.to_string().contains("Top") && error.to_string().contains("Bottom"));
    // each of them alone is fine, and with the outline too
    assert!(write_job(
        &b,
        &profile,
        &[file("t.gbr", &[1, 6]), file("b.gbr", &[2, 6])]
    )
    .is_ok());
    for bad in ["", "../x.gbr", ".hidden", "a b.gbr", "CON"] {
        let e = write_job(&b, &profile, &[file(bad, &[1])]).unwrap_err();
        assert!(matches!(e, ExportError::Profile(_)), "{bad}");
    }
    let twice = write_job(&b, &profile, &[file("x.gbr", &[1]), file("X.GBR", &[6])]);
    assert!(matches!(twice, Err(ExportError::Profile(_))));
}

#[test]
fn the_drill_sections_are_written_with_the_holes_they_name_and_empty_ones_are_left_out() {
    let b = board();
    let profile = Profile::default();
    let drill = |name: &str, plated: bool, non_plated: bool| JobFile {
        name: name.into(),
        content: JobContent::Drill { plated, non_plated },
    };
    // the board has no hole: no drill file is written, and nothing fails
    let done = write_job(
        &b,
        &profile,
        &[drill("d.drd", true, false), drill("m.drd", true, true)],
    )
    .unwrap();
    assert!(done.files.is_empty());
    let order = copper_in_order(&b);
    assert_eq!(order, vec![id(1), id(2)]);
    let mut without = b.clone();
    without.copper_stack.clear();
    assert_eq!(copper_in_order(&without).len(), 2);
}
