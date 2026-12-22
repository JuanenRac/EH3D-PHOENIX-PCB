// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/tests/synthetic_libraries.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A symbol library (`.kicad_sym`) and a footprint file (`.kicad_mod`) written by hand for these
//! tests: the pins of the symbol and the pads of the footprint are read, they match the way a
//! unified device needs, and the net ties of the footprint are read back and kept only for pads
//! that exist. No file here comes from a real design.

use std::collections::BTreeSet;

use eh3d_phoenix_kicad::{
    read_footprint, read_symbol_library, sequential_ids, write_footprints, KicadSettings,
    WriteSettings,
};

const SYMBOLS: &str = r#"(kicad_symbol_lib (version 20211014) (generator kicad_symbol_editor)
  (symbol "SHUNT" (pin_numbers hide) (in_bom yes) (on_board yes)
    (property "Reference" "R" (id 0) (at 2.032 0 90) (effects (font (size 1.27 1.27))))
    (property "Value" "SHUNT" (id 1) (at 0 0 90) (effects (font (size 1.27 1.27))))
    (symbol "SHUNT_0_1"
      (rectangle (start -1 -2) (end 1 2) (stroke (width 0.2) (type default)) (fill (type none))))
    (symbol "SHUNT_1_1"
      (pin passive line (at 0 3 270) (length 1) (name "A" (effects (font (size 1 1)))) (number "1" (effects (font (size 1 1)))))
      (pin passive line (at 0 -3 90) (length 1) (name "B" (effects (font (size 1 1)))) (number "2" (effects (font (size 1 1)))))
      (pin passive line (at 3 0 180) (length 1) (name "S" (effects (font (size 1 1)))) (number "3" (effects (font (size 1 1))))))))"#;

/// A footprint with three pads, a tie of pads 1 and 2, a tie that names a pad that is not there
/// and a tie of one pad.
fn footprint(ties: &str) -> String {
    format!(
        r#"(footprint "SHUNT_TIE" (version 20211014) (generator pcbnew)
  (layer "F.Cu")
  (attr smd)
  {ties}
  (fp_text reference "REF**" (at 0 -2) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
  (fp_text value "SHUNT" (at 0 2) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))
  (pad "1" smd rect (at -1 0) (size 1 1) (layers "F.Cu" "F.Paste" "F.Mask"))
  (pad "2" smd rect (at 1 0) (size 1 1) (layers "F.Cu" "F.Paste" "F.Mask"))
  (pad "3" smd rect (at 0 2) (size 1 1) (layers "F.Cu" "F.Paste" "F.Mask")))"#
    )
}

fn pins() -> BTreeSet<String> {
    let mut ids = sequential_ids().unwrap();
    let lib = read_symbol_library(SYMBOLS.as_bytes(), &KicadSettings::default(), &mut ids).unwrap();
    assert_eq!(lib.symbols.len(), 1);
    lib.symbols
        .values()
        .flat_map(|s| s.pins.values().map(|p| p.number.clone()))
        .collect()
}

fn read(text: &str) -> eh3d_phoenix_kicad::ReadFootprint {
    let mut ids = sequential_ids().unwrap();
    read_footprint(text.as_bytes(), &KicadSettings::default(), &mut ids).unwrap()
}

#[test]
fn the_pins_of_the_symbol_and_the_pads_of_the_footprint_are_the_same_numbers() {
    let read = read(&footprint(""));
    let pads: BTreeSet<String> = read
        .footprint
        .pads
        .values()
        .map(|p| p.number.clone())
        .collect();
    assert_eq!(pins(), pads);
    assert!(read.net_ties.is_empty());
}

#[test]
fn the_net_tie_groups_of_a_footprint_file_are_read_and_only_real_pads_are_kept() {
    let tied = read(&footprint(r#"(net_tie_pad_groups "1, 2")"#));
    assert_eq!(tied.net_ties, vec![vec!["1".to_owned(), "2".to_owned()]]);
    // a number the footprint does not have leaves a group of one, which is dropped
    let ghost = read(&footprint(r#"(net_tie_pad_groups "1, 9" "2, 3")"#));
    assert_eq!(ghost.net_ties, vec![vec!["2".to_owned(), "3".to_owned()]]);
    // a pad in two groups stays in the first
    let twice = read(&footprint(r#"(net_tie_pad_groups "1, 2" "2, 3")"#));
    assert_eq!(twice.net_ties, vec![vec!["1".to_owned(), "2".to_owned()]]);
    // a group of one pad is dropped
    let single = read(&footprint(r#"(net_tie_pad_groups "1")"#));
    assert!(single.net_ties.is_empty());
}

#[test]
fn a_footprint_file_with_a_tie_written_back_keeps_the_tie() {
    let read = read(&footprint(r#"(net_tie_pad_groups "1, 2")"#));
    let mut board = eh3d_phoenix_board::Board::default();
    let id = read.id;
    board.footprints.insert(id, read.footprint);
    board.set_net_ties(id, read.net_ties);
    let out = write_footprints(&board, &WriteSettings::default());
    assert_eq!(out.files.len(), 1);
    assert!(out.files[0].text.contains("(net_tie_pad_groups \"1, 2\")"));
    // and that file reads back with the tie
    let back = read_text(&out.files[0].text);
    assert_eq!(back, vec![vec!["1".to_owned(), "2".to_owned()]]);
}

fn read_text(text: &str) -> Vec<Vec<String>> {
    read(text).net_ties
}
