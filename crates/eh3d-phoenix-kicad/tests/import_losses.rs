// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/tests/import_losses.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a board file of the reference tool holds and must not be lost in silence.

use eh3d_phoenix_kicad::{read_pcb, KicadSettings, ReadPcb};
use eh3d_phoenix_model::ObjectId;

const HEAD: &str = "(kicad_pcb (version 20211014) (generator pcbnew)\n (layers (0 \"F.Cu\" signal) (31 \"B.Cu\" signal) (44 \"Edge.Cuts\" user))\n (net 0 \"\")\n";

fn read(body: &str) -> ReadPcb {
    let mut n = 0_u16;
    let mut ids = || {
        n += 1;
        ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
    };
    let text = format!("{HEAD}{body})");
    read_pcb(text.as_bytes(), &KicadSettings::default(), &mut ids).unwrap()
}

#[test]
fn a_track_and_a_via_without_a_net_are_warned_about() {
    let read = read(
        " (segment (start 1 1) (end 5 1) (width 0.25) (layer \"F.Cu\") (net 0))\n (via (at 5 5) (size 0.8) (drill 0.4) (layers \"F.Cu\" \"B.Cu\") (net 0))\n",
    );
    let said = format!("{:?}", read.diagnostics);
    assert!(said.contains("track without a net"), "{said}");
    assert!(said.contains("via without a net"), "{said}");
}

#[test]
fn footprints_that_differ_only_in_the_form_of_a_pad_are_two() {
    let part = |reference: &str, y: u32, delta: &str| {
        format!(
            " (footprint \"Lib:T\" (layer \"F.Cu\") (at 10 {y})\n  (fp_text reference \"{reference}\" (at 0 0) (layer \"F.SilkS\"))\n  (pad \"1\" smd trapezoid (at 0 0) (size 2 1) (rect_delta 0 {delta}) (layers \"F.Cu\")))\n"
        )
    };
    let read = read(&format!(
        "{}{}",
        part("U1", 10, "0.4"),
        part("U2", 20, "0.2")
    ));
    assert_eq!(read.board.footprints.len(), 2);
}
