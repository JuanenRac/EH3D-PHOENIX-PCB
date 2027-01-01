// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-libedit/tests/kicad_edits.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing back a symbol library of the reference format after an edit, on libraries written by
//! the tests.

use std::sync::Arc;

use eh3d_phoenix_libedit::model::{Connect, Device};
use eh3d_phoenix_libedit::{apply_all, read_kicad_sym, write_kicad_sym, Library, Operation};

/// One resistor symbol named `name` with a footprint of its own.
fn resistor(name: &str, footprint: &str) -> String {
    format!(
        r#"  (symbol "{name}" (in_bom yes) (on_board yes)
    (property "Reference" "R" (at 2.032 0 90) (effects (font (size 1.27 1.27))))
    (property "Value" "{name}" (at -2.032 0 90) (effects (font (size 1.27 1.27))))
    (property "Footprint" "{footprint}" (at 0 0 0) (effects (font (size 1.27 1.27)) hide))
    (symbol "{name}_1_1"
      (pin passive line (at 0 3.81 270) (length 1.27) (name "IN" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
      (pin passive line (at 0 -3.81 90) (length 1.27) (name "OUT" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))))
"#
    )
}

fn read() -> Library {
    let text = format!(
        "(kicad_symbol_lib (version 20231120) (generator \"kicad_symbol_editor\")\n{}{})",
        resistor("R_A", "Lib:R_0402"),
        resistor("R_B", "Lib:R_1206")
    );
    read_kicad_sym(text.as_bytes(), 1 << 20).unwrap()
}

#[test]
fn a_renamed_symbol_keeps_its_own_footprint_and_not_that_of_a_twin() {
    let lib = apply_all(
        &read(),
        &[Operation::RenameDeviceSet {
            from: "R_B".into(),
            to: "R_C".into(),
        }],
    )
    .unwrap();
    let (text, _) = write_kicad_sym(&lib);
    let renamed = &text[text.find("\"R_C\"").unwrap()..];
    let renamed = &renamed[..renamed.find("R_C_1_1").unwrap()];
    assert!(renamed.contains("Lib:R_1206"), "{text}");
    assert!(!renamed.contains("Lib:R_0402"), "{text}");
}

#[test]
fn a_pin_that_goes_to_two_pads_is_written_for_both() {
    let mut lib = read();
    let at = lib.devicesets.iter().position(|s| s.name == "R_B").unwrap();
    let set = Arc::make_mut(&mut lib.devicesets[at]);
    let gate = set.gates[0].name.clone();
    let connect = |pin: &str, pad: &str| Connect {
        gate: gate.clone(),
        pin: pin.to_owned(),
        pad: pad.to_owned(),
        extra: Vec::new(),
    };
    set.devices = vec![Device {
        name: String::new(),
        package: Some("R_1206".into()),
        connects: vec![connect("IN", "1 3"), connect("OUT", "2")],
        ..Device::default()
    }];
    let (text, _) = write_kicad_sym(&lib);
    let written = &text[text.find("\"R_B\"").unwrap()..];
    for number in ["1", "2", "3"] {
        assert!(
            written.contains(&format!("(number \"{number}\"")),
            "pad {number}: {text}"
        );
    }
}
