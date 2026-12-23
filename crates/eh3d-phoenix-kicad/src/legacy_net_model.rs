// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_net_model.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A netlist of KiCad 4 or 5 (`.net`) read into the schematic of the design model: one part for
//! each component with its reference and value, one symbol for each library part, a pin for each
//! pin number that a net names, and the nets with the pins they join.
//!
//! A netlist has no drawing, so the schematic has no sheet, no wire and no place; the footprint of
//! each component is kept as the name the file gives, as for a `.sch`. The electrical type of a
//! pin that the file gives is not kept (the model keeps one only for pins it can judge) and is
//! counted as left out.

use std::collections::BTreeMap;

use eh3d_phoenix_board::Id;
use eh3d_phoenix_schematic::{NetPin, Part, Pin, Schematic, SchematicNet, Symbol};

use crate::conv::Ctx;
use crate::legacy_net::LegacyNetlist;
use crate::legacy_sch_model::LegacySchematicModel;
use crate::settings::KicadSettings;
use crate::symbols::pin_kind;

/// Makes the schematic of the model from a netlist.
pub fn legacy_netlist_to_model(
    netlist: &LegacyNetlist,
    name: &str,
    settings: &KicadSettings,
    new_id: &mut dyn FnMut() -> Id,
) -> LegacySchematicModel {
    let mut ctx = Ctx::new(settings, new_id);
    let mut schematic = Schematic {
        name: name.to_owned(),
        ..Schematic::default()
    };
    let mut footprint_names: BTreeMap<Id, String> = BTreeMap::new();
    let mut symbols: BTreeMap<String, Id> = BTreeMap::new();
    // the part and the symbol of each reference
    let mut parts: BTreeMap<String, (Id, Id)> = BTreeMap::new();
    let mut twice = 0usize;
    for component in &netlist.components {
        if parts.contains_key(&component.reference) {
            twice += 1;
            continue;
        }
        let key = format!("{}:{}", component.library, component.part);
        let symbol_id = match symbols.get(&key) {
            Some(id) => *id,
            None => {
                let id = ctx.id();
                symbols.insert(key, id);
                schematic.symbols.insert(
                    id,
                    Symbol {
                        name: component.part.clone(),
                        pins: BTreeMap::new(),
                    },
                );
                id
            }
        };
        let part_id = ctx.id();
        schematic.parts.insert(
            part_id,
            Part {
                refdes: component.reference.clone(),
                value: component.value.clone(),
                symbol: symbol_id,
                footprint: None,
                placement: None,
            },
        );
        parts.insert(component.reference.clone(), (part_id, symbol_id));
        if !component.footprint.is_empty() {
            footprint_names.insert(part_id, component.footprint.clone());
        }
    }
    let mut pin_ids: BTreeMap<(Id, String), Id> = BTreeMap::new();
    let (mut unknown_pins, mut joined, mut typed) = (0usize, 0usize, 0usize);
    for net in &netlist.nets {
        let mut members: Vec<NetPin> = Vec::new();
        for node in &net.nodes {
            let Some((part, symbol)) = parts.get(&node.reference).copied() else {
                unknown_pins += 1;
                continue;
            };
            let pin = match pin_ids.get(&(symbol, node.pin.clone())) {
                Some(id) => *id,
                None => {
                    let id = ctx.id();
                    pin_ids.insert((symbol, node.pin.clone()), id);
                    if let Some(s) = schematic.symbols.get_mut(&symbol) {
                        s.pins.insert(
                            id,
                            Pin {
                                number: node.pin.clone(),
                                at: None,
                            },
                        );
                    }
                    if let Some(kind) = pin_kind(&node.pin_type) {
                        schematic.pin_kinds.insert(id, kind);
                        typed += 1;
                    }
                    id
                }
            };
            let member = NetPin { part, pin };
            if !members.contains(&member) {
                members.push(member);
            }
        }
        if members.is_empty() {
            continue;
        }
        members.sort();
        joined += 1;
        let net_id = ctx.id();
        schematic.nets.insert(
            net_id,
            SchematicNet {
                name: net.name.clone(),
                pins: members,
            },
        );
    }
    ctx.keep("parts", schematic.parts.len());
    ctx.keep("symbols", schematic.symbols.len());
    ctx.keep("pins (the ones the nets use)", pin_ids.len());
    ctx.keep("nets", joined);
    ctx.lose("components with a reference that is already a part", twice);
    ctx.lose("net pins of a reference that is no component", unknown_pins);
    ctx.keep("electrical types of the pins", typed);
    let (diagnostics, quality) = ctx.finish();
    LegacySchematicModel {
        schematic,
        footprint_names,
        quality,
        diagnostics,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::legacy_net::read_legacy_netlist;
    use crate::sequential_ids;

    const NET: &str = r#"(export (version D)
  (design (source /a/b.sch) (tool "Eeschema 5.1"))
  (components
    (comp (ref R1) (value 10k) (footprint Resistor_SMD:R_0603)
      (libsource (lib Device) (part R)) (sheetpath (names /) (tstamps /)) (tstamp 1))
    (comp (ref R2) (value 22k)
      (libsource (lib Device) (part R)) (sheetpath (names /) (tstamps /)) (tstamp 2))
    (comp (ref U1) (value ATtiny)
      (libsource (lib mcu) (part ATtiny)) (sheetpath (names /) (tstamps /)) (tstamp 3)))
  (nets
    (net (code 1) (name "GND")
      (node (ref R1) (pin 1))
      (node (ref U1) (pin 4) (pinfunction GND) (pintype power_in)))
    (net (code 2) (name "SIG")
      (node (ref R1) (pin 2))
      (node (ref R2) (pin 1))
      (node (ref X9) (pin 1)))
    (net (code 3) (name "EMPTY") (node (ref X9) (pin 2)))))
"#;

    fn made() -> LegacySchematicModel {
        let settings = KicadSettings::default();
        let netlist = read_legacy_netlist(NET.as_bytes(), &settings).unwrap();
        let mut ids = sequential_ids().unwrap();
        legacy_netlist_to_model(&netlist, "board", &settings, &mut ids)
    }

    #[test]
    fn a_netlist_gives_parts_symbols_pins_and_nets() {
        let model = made();
        let s = &model.schematic;
        assert_eq!(s.name, "board");
        assert_eq!(s.parts.len(), 3);
        // R1 and R2 share the symbol Device:R
        assert_eq!(s.symbols.len(), 2);
        let refs: Vec<&str> = s.parts.values().map(|p| p.refdes.as_str()).collect();
        assert!(refs.contains(&"R1") && refs.contains(&"R2") && refs.contains(&"U1"));
        // GND joins R1 pin 1 and U1 pin 4, SIG joins R1 pin 2 and R2 pin 1; EMPTY has only a
        // reference that is no component, so it is not a net
        assert_eq!(s.nets.len(), 2);
        let gnd = s.nets.values().find(|n| n.name == "GND").unwrap();
        assert_eq!(gnd.pins.len(), 2);
        let sig = s.nets.values().find(|n| n.name == "SIG").unwrap();
        assert_eq!(sig.pins.len(), 2);
        // a symbol holds the pins that the nets use of it: R has pins 1 and 2
        let resistor = s.symbols.values().find(|x| x.name == "R").unwrap();
        let mut numbers: Vec<&str> = resistor.pins.values().map(|p| p.number.as_str()).collect();
        numbers.sort_unstable();
        assert_eq!(numbers, ["1", "2"]);
    }

    #[test]
    fn the_footprint_names_and_what_is_left_out_are_told() {
        let model = made();
        assert_eq!(model.footprint_names.len(), 1);
        assert!(model
            .footprint_names
            .values()
            .any(|n| n == "Resistor_SMD:R_0603"));
        let dropped: Vec<(&str, usize)> = model
            .quality
            .dropped
            .iter()
            .map(|i| (i.category.as_str(), i.count))
            .collect();
        assert!(dropped.contains(&("net pins of a reference that is no component", 2)));
        assert!(model
            .quality
            .preserved
            .iter()
            .any(|i| i.category == "electrical types of the pins" && i.count == 1));
        let kinds: Vec<_> = model.schematic.pin_kinds.values().collect();
        assert_eq!(kinds, [&eh3d_phoenix_schematic::PinKind::PowerIn]);
        // no drawing: no sheet, wire or place
        assert!(model.schematic.sheets.is_empty());
        assert!(model.schematic.wires.is_empty());
        assert!(model
            .schematic
            .parts
            .values()
            .all(|p| p.placement.is_none()));
    }

    #[test]
    fn the_same_netlist_gives_the_same_schematic() {
        assert_eq!(made().schematic, made().schematic);
    }
}
