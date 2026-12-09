// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/tests/silk_texts.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The texts and the package drawings on the silkscreen, and the ends of an outline that miss by
//! a hair, with small files written by the test.

use eh3d_phoenix_board::{Id, SilkItem};
use eh3d_phoenix_eagle_board::{read_board, read_board_with_limits, EagleLimits, ReadBoard};
use eh3d_phoenix_model::ObjectId;

fn file(plain: &str, packages: &str, elements: &str) -> String {
    format!(
        "<eagle version=\"9.6.2\"><drawing><layers>\
         <layer number=\"1\" name=\"Top\"/><layer number=\"16\" name=\"Bottom\"/>\
         <layer number=\"20\" name=\"Dimension\"/><layer number=\"21\" name=\"tPlace\"/>\
         <layer number=\"22\" name=\"bPlace\"/></layers><board><plain>{plain}</plain>\
         <libraries><library name=\"l\"><packages><package name=\"P\">{packages}</package>\
         </packages></library></libraries><elements>{elements}</elements><signals/>\
         </board></drawing></eagle>"
    )
}

fn ids() -> impl FnMut() -> Id {
    let mut n = 5000u16;
    move || -> Id {
        n += 1;
        ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
    }
}

fn texts(read: &ReadBoard) -> Vec<(String, i64, i64, i64)> {
    let mut out: Vec<(String, i64, i64, i64)> = read
        .board
        .silkscreen
        .values()
        .filter_map(|item| match item {
            SilkItem::Text {
                text, at, rotation, ..
            } => Some((text.clone(), at.x_nm.get(), at.y_nm.get(), rotation.get())),
            SilkItem::Stroke { .. } => None,
        })
        .collect();
    out.sort();
    out
}

#[test]
fn a_text_of_the_board_on_a_silkscreen_layer_is_read_where_its_alignment_puts_it() {
    // "AB" 6 mm high is 9 mm wide
    let plain = "<text x=\"20\" y=\"10\" size=\"6\" layer=\"21\" align=\"center\">AB</text>\
                 <text x=\"20\" y=\"30\" size=\"6\" layer=\"21\" rot=\"R180\">AB</text>";
    let made = read_board(&file(plain, "", ""), &mut ids()).unwrap();
    assert_eq!(
        texts(&made),
        vec![
            ("AB".to_owned(), 11_000_000, 24_000_000, 0),
            ("AB".to_owned(), 15_500_000, 7_000_000, 0),
        ]
    );
}

#[test]
fn the_silkscreen_of_the_packages_is_read_only_when_asked() {
    let package = "<smd name=\"1\" x=\"0\" y=\"0\" dx=\"1\" dy=\"1\" layer=\"1\"/>\
                   <wire x1=\"0\" y1=\"1\" x2=\"2\" y2=\"1\" width=\"0.2\" layer=\"21\"/>\
                   <text x=\"0\" y=\"2\" size=\"1\" layer=\"25\">&gt;NAME</text>";
    let elements = "<element name=\"R1\" library=\"l\" package=\"P\" x=\"10\" y=\"10\"/>";
    let text = file("", package, elements);
    let plain = read_board(&text, &mut ids()).unwrap();
    assert!(plain.board.silkscreen.is_empty());
    let asked = EagleLimits {
        package_silk: true,
        ..EagleLimits::default()
    };
    let made = read_board_with_limits(&text, &mut ids(), &asked).unwrap();
    assert_eq!(made.board.silkscreen.len(), 2);
    assert_eq!(
        texts(&made),
        vec![("R1".to_owned(), 10_000_000, 12_000_000, 0)]
    );
}

#[test]
fn an_outline_whose_ends_miss_by_a_few_nanometres_closes() {
    let wire = |x1: &str, y1: &str, x2: &str, y2: &str| {
        format!("<wire x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\" width=\"0\" layer=\"20\"/>")
    };
    let plain = [
        wire("0", "0", "20", "0"),
        wire("20.000011", "0", "20", "10"),
        wire("20", "10", "0", "10"),
        wire("0", "10", "0", "0.009"),
    ]
    .concat();
    let made = read_board(&file(&plain, "", ""), &mut ids()).unwrap();
    assert_eq!(made.board.outline.len(), 4);
    assert!(made
        .diagnostics
        .iter()
        .any(|d| d.message.contains("outline_join_tolerance_nm")));
}
