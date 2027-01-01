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
fn two_parts_with_no_number_stay_two_parts() {
    let text = sheet(&format!(
        "{}{}",
        component("R?", 1000, 1000, UP, "10k"),
        component("R?", 3000, 1000, UP, "4k7"),
    ));
    let (read,) = model(&text, false);
    let mut values: Vec<&str> = read
        .schematic
        .parts
        .values()
        .map(|p| p.value.as_str())
        .collect();
    values.sort_unstable();
    assert_eq!(values, vec!["10k", "4k7"]);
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

const TOP_WITH_SHEETS: &str = "EESchema Schematic File Version 4\n\
    $Sheet\nS 6000 3000 800 600\nU 5A00000A\nF0 \"power\" 50\nF1 \"power.sch\" 50\nF2 \"VIN\" I L 6000 3100 50 \n$EndSheet\n\
    $Sheet\nS 7000 3000 800 600\nU 5A00000B\nF0 \"again\" 50\nF1 \"power.sch\" 50\n$EndSheet\n\
    $Sheet\nS 8000 3000 800 600\nU 5A00000C\nF0 \"missing\" 50\nF1 \"nowhere.sch\" 50\n$EndSheet\n\
    $EndSCHEMATC\n";

const POWER_SHEET: &str = "EESchema Schematic File Version 4\n\
    Text HLabel 900 1000 0 50 Input ~ 0\nVIN\n\
    Text GLabel 900 1200 0 50 Input ~ 0\nGLOBAL\n$EndSCHEMATC\n";

#[test]
fn the_sheet_symbols_become_blocks_that_show_the_sheets_with_their_pins_and_ports() {
    let settings = KicadSettings::default();
    let mut loader = |name: &str| (name == "power.sch").then(|| POWER_SHEET.as_bytes().to_vec());
    let legacy = read_legacy_schematic_tree(
        TOP_WITH_SHEETS.as_bytes(),
        "top.sch",
        &settings,
        &mut loader,
    )
    .unwrap();
    let mut ids = sequential_ids().unwrap();
    let read = legacy_schematic_to_model(&legacy, None, "demo", &settings, &mut ids);
    let s = &read.schematic;
    // the top sheet and the two uses of power.sch; the third symbol names a file that is not there
    assert_eq!(s.sheets.len(), 3);
    assert_eq!(s.sheet_blocks.len(), 2);
    let mut names: Vec<&str> = s.sheet_blocks.values().map(|b| b.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["again", "power"]);
    let power = s.sheet_blocks.values().find(|b| b.name == "power").unwrap();
    // thousandths of an inch to nanometres, the corner with the smallest coordinates, y up
    assert_eq!(power.at.x_nm.get(), 6000 * 25_400);
    assert_eq!(power.at.y_nm.get(), -(3000 + 600) * 25_400);
    assert_eq!(power.width.get(), 800 * 25_400);
    assert_eq!(power.height.get(), 600 * 25_400);
    assert_ne!(power.sheet, power.child);
    // the pin of the symbol and the port of the sheet it shows
    assert_eq!(s.hier_pins.len(), 1);
    let pin = s.hier_pins.values().next().unwrap();
    assert_eq!(
        (pin.name.as_str(), pin.dir),
        ("VIN", eh3d_phoenix_schematic::PortDir::Input)
    );
    assert_eq!(s.sheet_ports.len(), 2);
    assert!(s.sheet_ports.values().all(|p| p.name == "VIN"));
    let dropped = |name: &str| {
        read.quality
            .dropped
            .iter()
            .find(|i| i.category.starts_with(name))
            .map(|i| i.count)
    };
    // only the symbol whose sheet was not read is left out, and the global label
    assert_eq!(dropped("sheet symbols"), Some(1));
    assert_eq!(dropped("global labels"), Some(2));
    // the hierarchy is the one of the model: the top sheet is the only one that no block shows
    let shown: Vec<_> = s.sheet_blocks.values().map(|b| b.child).collect();
    assert_eq!(s.sheets.keys().filter(|id| !shown.contains(id)).count(), 1);
}
