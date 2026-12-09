// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-board/tests/margins.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The margins of the openings of a pad against those of an export profile.

use eh3d_phoenix_board::PadMargins;
use eh3d_phoenix_model::Nm;

fn nm(v: i64) -> Option<Nm> {
    Some(Nm::new(v).unwrap())
}

#[test]
fn a_pad_without_margins_takes_those_of_the_profile() {
    let none = PadMargins::default();
    assert!(none.is_empty());
    assert_eq!(none.mask_delta(50_000), 100_000);
    assert_eq!(none.paste_delta(30_000), -60_000);
    assert_eq!(none.paste_delta(0), 0);
}

#[test]
fn the_margin_of_the_design_replaces_the_mask_and_never_adds_paste() {
    let own = PadMargins {
        mask: nm(0),
        paste: nm(-100_000),
    };
    assert!(!own.is_empty());
    assert_eq!(own.mask_delta(50_000), 0);
    assert_eq!(own.paste_delta(0), -200_000);
    // the profile makes the opening smaller still
    assert_eq!(own.paste_delta(150_000), -300_000);
    let larger = PadMargins {
        mask: nm(500_000),
        paste: nm(20_000),
    };
    assert_eq!(larger.mask_delta(50_000), 1_000_000);
    assert_eq!(larger.paste_delta(30_000), -60_000);
}
