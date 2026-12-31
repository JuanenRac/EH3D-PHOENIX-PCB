// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/tests/excellon.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands of drill files whose coordinates are not simply a hole.

use eh3d_phoenix_gerber::{parse_drill, ImportSettings};

fn holes(body: &str) -> (usize, Vec<String>) {
    let text = format!("M48\nMETRIC,TZ\nT01C0.3\n%\n{body}M30\n");
    let file = parse_drill(&text, &ImportSettings::default()).unwrap();
    (
        file.hits.len(),
        file.findings.iter().map(|f| f.detail.clone()).collect(),
    )
}

#[test]
fn the_repeat_of_a_pattern_is_not_drilled_as_a_hole_and_is_said() {
    let (count, said) = holes("T01\nX1.0Y1.0\nM02X10.0Y0.0\n");
    assert_eq!(count, 1);
    assert!(said.iter().any(|d| d.contains("pattern")), "{said:?}");
}

#[test]
fn setting_the_zero_drills_nothing() {
    assert_eq!(holes("T01\nG93X0Y0\nX1.0Y1.0\n").0, 1);
}

#[test]
fn a_hole_on_the_line_of_its_tool_is_drilled() {
    assert_eq!(holes("T01X1.0Y1.0\n").0, 1);
}
