// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/tests/legacy_schematic_model.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A schematic of KiCad 4 or 5 read into the schematic of the design model: the parts, their
//! places, the wires and the nets that were computed. Every file is written by hand for these
//! tests.

use eh3d_phoenix_kicad::legacy_sch::read_legacy_schematic_tree;
use eh3d_phoenix_kicad::{
    legacy_schematic_nets, legacy_schematic_to_model, sequential_ids, KicadSettings,
    LegacySymbolLibrary,
};

const LIB: &str = "EESchema-LIBRARY Version 2.4\n\
    DEF R R 0 0 N Y 1 F N\nDRAW\n\
    X ~ 1 0 150 50 D 50 50 1 1 P\nX ~ 2 0 -150 50 U 50 50 1 1 P\nENDDRAW\nENDDEF\n\
    #End Library\n";

const UP: &str = "1    0    0    -1";

fn component(reference: &str, x: i64, y: i64, matrix: &str, value: &str) -> String {
    format!(
        "$Comp\nL Device:R {reference}\nU 1 1 {reference}\nP {x} {y}\nF 0 \"{reference}\" H {x} {y} 50 0000 C CNN\nF 1 \"{value}\" H {x} {y} 50 0000 C CNN\nF 2 \"Resistor_SMD:R_0603\" H {x} {y} 50 0001 C CNN\nF 4 \"extra\" H {x} {y} 50 0001 C CNN\n\t1    {x} {y}\n\t{matrix}\n$EndComp\n"
    )
}

fn sheet(body: &str) -> String {
    format!("EESchema Schematic File Version 4\n{body}$EndSCHEMATC\n")
}

fn model(
    text: &str,
    with_nets: bool,
) -> (eh3d_phoenix_kicad::legacy_sch_model::LegacySchematicModel,) {
    let settings = KicadSettings::default();
    let mut loader = |_: &str| None;
    let legacy =
        read_legacy_schematic_tree(text.as_bytes(), "a.sch", &settings, &mut loader).unwrap();
    let mut ids = sequential_ids().unwrap();
    let nets = with_nets.then(|| {
        let library = LegacySymbolLibrary::read(LIB.as_bytes(), &settings, &mut ids).unwrap();
        legacy_schematic_nets(&legacy, &[library], &settings).unwrap()
    });
    (legacy_schematic_to_model(
        &legacy,
        nets.as_ref(),
        "demo",
        &settings,
        &mut ids,
    ),)
}

fn demo() -> String {
    sheet(&format!(
        "{}{}{}Wire Wire Line\n\t1000 850 3000 850\nText Label 2000 850 0 50 ~ 0\nSIG\nConnection ~ 2000 850\n",
        component("R1", 1000, 1000, UP, "10k"),
        component("R2", 3000, 1000, UP, "4k7"),
        component("R3", 5000, 1000, "0    1    1    0", "1k"),
    ))
}

#[test]
fn parts_places_wires_and_nets_are_in_the_model() {
    let (read,) = model(&demo(), true);
    let s = &read.schematic;
    assert_eq!((s.sheets.len(), s.parts.len(), s.symbols.len()), (1, 3, 1));
    assert_eq!(s.wires.len(), 1);
    let r1 = s.parts.values().find(|p| p.refdes == "R1").unwrap();
    assert_eq!(r1.value, "10k");
    let place = r1.placement.unwrap();
    // 1000 thousandths of an inch is 25.4 mm; y is up in the model
    assert_eq!(
        (place.at.x_nm.get(), place.at.y_nm.get()),
        (25_400_000, -25_400_000)
    );
    assert_eq!(place.rotation.get(), 0);
    let r2 = s.parts.values().find(|p| p.refdes == "R3").unwrap();
    assert_eq!(r2.placement.unwrap().rotation.get(), 90_000_000);
    // the two pins 1 are one net, and the symbol holds the pin the net uses
    assert_eq!(s.nets.len(), 1);
    let net = s.nets.values().next().unwrap();
    assert_eq!(net.pins.len(), 2);
    let symbol = s.symbols.values().next().unwrap();
    assert_eq!(symbol.pins.len(), 1);
    assert_eq!(symbol.pins.values().next().unwrap().number, "1");
    assert_eq!(read.footprint_names.len(), 3);
    assert!(read
        .footprint_names
        .values()
        .all(|f| f == "Resistor_SMD:R_0603"));
}

#[test]
fn what_the_model_has_no_place_for_is_counted() {
    let (read,) = model(&demo(), true);
    let dropped = |name: &str| {
        read.quality
            .dropped
            .iter()
            .find(|i| i.category.starts_with(name))
            .map(|i| i.count)
    };
    assert_eq!(dropped("fields other than"), Some(3));
    // the label of the sheet and the junction are kept, not counted as left out
    assert_eq!(dropped("global and hierarchical labels"), None);
    assert_eq!(
        (read.schematic.labels.len(), read.schematic.junctions.len()),
        (1, 1)
    );
}

#[test]
fn without_the_nets_there_are_no_nets_and_no_pins() {
    let (read,) = model(&demo(), false);
    let s = &read.schematic;
    assert!(s.nets.is_empty());
    assert!(s.symbols.values().all(|y| y.pins.is_empty()));
    assert_eq!(s.parts.len(), 3);
}

#[test]
fn a_mirror_is_not_guessed_and_a_power_symbol_is_not_a_part() {
    let text = sheet(&format!(
        "{}$Comp\nL power:GND #PWR01\nU 1 1 P1\nP 1000 1200\n\t1    1000 1200\n\t1    0    0    -1\n$EndComp\n",
        component("R1", 1000, 1000, "1    0    0    1", "1k"),
    ));
    let (read,) = model(&text, false);
    assert_eq!(read.schematic.parts.len(), 1);
    assert!(read
        .quality
        .dropped
        .iter()
        .any(|i| i.category.starts_with("parts placed with a mirror") && i.count == 1));
}
