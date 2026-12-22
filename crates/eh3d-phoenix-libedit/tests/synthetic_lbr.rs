// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-libedit/tests/synthetic_lbr.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A library of EAGLE (`.lbr`, XML) written by hand for these tests: a symbol with three pins and
//! a footprint with two pads. The unified device joins them in one step, says which pin has no
//! pad, and the result is written and read back with its connections. No file here comes from a
//! real design.

use eh3d_phoenix_eagle::Limits;
use eh3d_phoenix_libedit::{apply_all, read_library, to_text, unified_device, History, Library};

const LBR: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE eagle SYSTEM "eagle.dtd">
<eagle version="9.6.2">
<drawing>
<layers>
<layer number="1" name="Top" color="4" fill="1" visible="yes" active="yes"/>
<layer number="94" name="Symbols" color="4" fill="1" visible="yes" active="yes"/>
</layers>
<library>
<packages>
<package name="SHUNT2">
<smd name="1" x="-1" y="0" dx="1" dy="1" layer="1"/>
<smd name="2" x="1" y="0" dx="1" dy="1" layer="1"/>
</package>
</packages>
<symbols>
<symbol name="SHUNT3">
<wire x1="-1" y1="0.5" x2="1" y2="0.5" width="0.254" layer="94"/>
<pin name="1" x="-5.08" y="0" length="short" direction="pas"/>
<pin name="2" x="5.08" y="0" length="short" direction="pas" rot="R180"/>
<pin name="S" x="0" y="-5.08" length="short" direction="pas" rot="R90"/>
</symbol>
</symbols>
<devicesets>
</devicesets>
</library>
</drawing>
</eagle>
"#;

fn read(text: &str) -> Library {
    read_library(text.as_bytes(), &Limits::default()).unwrap()
}

#[test]
fn a_unified_device_of_a_synthetic_library_joins_what_matches_and_names_what_does_not() {
    let lib = read(LBR);
    let made = unified_device(&lib, "SHUNT", "SHUNT3", "SHUNT2", "R").unwrap();
    // the pin S has no pad, and every pad has its pin
    assert_eq!(made.pins_without_pad, vec!["S".to_owned()]);
    assert!(made.pads_without_pin.is_empty());
    // nothing changes until the operations are applied
    assert!(lib.deviceset("SHUNT").is_none());
    let done = apply_all(&lib, &made.operations).unwrap();
    let set = done.deviceset("SHUNT").unwrap();
    assert_eq!(set.devices.len(), 1);
    assert_eq!(set.devices[0].package.as_deref(), Some("SHUNT2"));
    let connects: Vec<(&str, &str)> = set.devices[0]
        .connects
        .iter()
        .map(|c| (c.pin.as_str(), c.pad.as_str()))
        .collect();
    assert_eq!(connects, vec![("1", "1"), ("2", "2")]);
}

#[test]
fn the_device_is_written_read_back_and_undone_as_one_step() {
    let lib = read(LBR);
    let made = unified_device(&lib, "SHUNT", "SHUNT3", "SHUNT2", "R").unwrap();
    let mut history = History::new(lib.clone(), 10);
    history.apply(&made.operations).unwrap();
    let text = to_text(history.library());
    let back = read(&text);
    assert!(back.deviceset("SHUNT").is_some());
    assert_eq!(
        back.deviceset("SHUNT").unwrap().devices[0].connects.len(),
        2
    );
    assert!(history.undo());
    assert!(history.library().deviceset("SHUNT").is_none());
    // a second device with the same set name is refused, and what is missing is refused
    assert!(unified_device(&lib, "SHUNT", "NOPE", "SHUNT2", "R").is_err());
    assert!(unified_device(&lib, "SHUNT", "SHUNT3", "NOPE", "R").is_err());
}
