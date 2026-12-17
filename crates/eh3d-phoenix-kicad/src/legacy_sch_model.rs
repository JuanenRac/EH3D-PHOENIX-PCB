// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_sch_model.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A schematic of KiCad 4 or 5 (`.sch`, with its sheets) read into the schematic of the design
//! model: one sheet of the model for each sheet of the file, the parts with their reference, value
//! and place, the wires, and, when the nets were computed with the symbol libraries
//! (`legacy_schematic_nets`), the nets with the pins of the parts that they join.
//!
//! The units of one symbol are one part, a power symbol is not a part (its name is a net name in
//! the nets), and a symbol is the set of pins that the nets use of the symbol it names, because the
//! drawing holds the places of the pins only in the libraries. Lengths are thousandths of an inch
//! in the file and nanometres in the model; the y axis points down in the file and up in the model.
//! What the model has no place for is counted and not guessed: the labels, the buses and their
//! entries, the junctions, the no-connect marks, the sheet symbols, the fields other than the value
//! and the footprint, and a rotation that is not a multiple of a quarter turn.

use std::collections::BTreeMap;

use eh3d_diagnostic::Diagnostic;
use eh3d_phoenix_hub::QualityReport;
use eh3d_phoenix_model::{Nm, Point, Udeg};
use eh3d_phoenix_schematic::{
    NetPin, Part, Pin, Placement, Schematic, SchematicNet, Sheet, Symbol, Wire,
};

use crate::conv::Ctx;
use crate::legacy_sch::{LegacyLineKind, LegacySchematic};
use crate::legacy_sch_nets::{reference_in, LegacySchematicNets};
use crate::settings::KicadSettings;
use eh3d_phoenix_board::Id;

/// Nanometres in a thousandth of an inch.
const NM_PER_MIL: i64 = 25_400;

/// A schematic of KiCad 4 or 5 read into the model.
#[derive(Debug, Clone)]
pub struct LegacySchematicModel {
    /// The schematic.
    pub schematic: Schematic,
    /// The footprint each part names (`Resistor_SMD:R_0603`), by part, as the file says.
    pub footprint_names: BTreeMap<Id, String>,
    /// What was kept, changed and left out.
    pub quality: QualityReport,
    /// What was found, in order.
    pub diagnostics: Vec<Diagnostic>,
}

fn point(p: (i64, i64)) -> Option<Point> {
    let x = p.0.checked_mul(NM_PER_MIL)?;
    let y = p.1.checked_mul(NM_PER_MIL)?.checked_neg()?;
    Point::from_nm(x, y).ok()
}

/// The turn of a placed symbol, in quarter turns counter-clockwise, from its matrix. The matrix of
/// a symbol that is not turned or mirrored is `1 0 0 -1`; `None` for a matrix that mirrors or
/// shears.
fn quarters(matrix: Option<[i64; 4]>) -> Option<i64> {
    match matrix {
        None | Some([1, 0, 0, -1]) => Some(0),
        Some([0, 1, 1, 0]) => Some(1),
        Some([-1, 0, 0, 1]) => Some(2),
        Some([0, -1, -1, 0]) => Some(3),
        Some(_) => None,
    }
}

/// Makes the schematic of the model from the sheets that were read. `nets` are the nets computed
/// with the symbol libraries; without them the schematic has no nets and the symbols have no pins.
pub fn legacy_schematic_to_model(
    legacy: &LegacySchematic,
    nets: Option<&LegacySchematicNets>,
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
    // the symbols by library and name; the parts by reference (the part and its symbol)
    let mut symbols: BTreeMap<String, Id> = BTreeMap::new();
    let mut parts: BTreeMap<String, (Id, Id)> = BTreeMap::new();
    let (mut turned, mut moved_off, mut other_fields) = (0usize, 0usize, 0usize);
    let (mut labels, mut buses, mut junctions, mut no_connects, mut sheet_symbols) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    for sheet in &legacy.sheets {
        let sheet_id = ctx.id();
        let title = if sheet.name.is_empty() {
            name.to_owned()
        } else {
            sheet.name.clone()
        };
        let (w, h) = sheet.paper_size;
        schematic.sheets.insert(
            sheet_id,
            Sheet {
                name: title,
                width: Nm::new(w.saturating_mul(NM_PER_MIL)).unwrap_or(Nm::MAX),
                height: Nm::new(h.saturating_mul(NM_PER_MIL)).unwrap_or(Nm::MAX),
            },
        );
        for component in sheet.components.iter().filter(|c| !c.is_power()) {
            let reference = reference_in(sheet, component);
            other_fields += component.fields.iter().filter(|f| f.index > 2).count();
            if parts.contains_key(&reference) {
                // another unit of a part that is already there
                continue;
            }
            let key = format!("{}:{}", component.library, component.name);
            let symbol_id = match symbols.get(&key) {
                Some(id) => *id,
                None => {
                    let id = ctx.id();
                    symbols.insert(key, id);
                    schematic.symbols.insert(
                        id,
                        Symbol {
                            name: component.name.clone(),
                            pins: BTreeMap::new(),
                        },
                    );
                    id
                }
            };
            let quarter = quarters(component.matrix);
            if quarter.is_none() {
                turned += 1;
            }
            let placement = point(component.at).map(|at| Placement {
                sheet: sheet_id,
                at,
                rotation: Udeg::new(quarter.unwrap_or(0) * 90_000_000).unwrap_or(Udeg::ZERO),
            });
            if placement.is_none() {
                moved_off += 1;
            }
            let part_id = ctx.id();
            schematic.parts.insert(
                part_id,
                Part {
                    refdes: reference.clone(),
                    value: component.value().to_owned(),
                    symbol: symbol_id,
                    footprint: None,
                    placement,
                },
            );
            parts.insert(reference, (part_id, symbol_id));
            if !component.footprint().is_empty() {
                footprint_names.insert(part_id, component.footprint().to_owned());
            }
        }
        for segment in &sheet.segments {
            match segment.kind {
                LegacyLineKind::Wire => match (point(segment.from), point(segment.to)) {
                    (Some(a), Some(b)) => {
                        let wire_id = ctx.id();
                        schematic.wires.insert(
                            wire_id,
                            Wire {
                                sheet: sheet_id,
                                path: vec![a, b],
                            },
                        );
                    }
                    _ => ctx.lose("wires outside the range of the model", 1),
                },
                LegacyLineKind::Notes => {}
                _ => buses += 1,
            }
        }
        labels += sheet.labels.len();
        junctions += sheet.junctions.len();
        no_connects += sheet.no_connects.len();
        sheet_symbols += sheet.sheet_refs.len();
    }
    // the nets: a pin is made in its symbol the first time a net names it
    let mut pin_ids: BTreeMap<(Id, String), Id> = BTreeMap::new();
    let (mut unknown_pins, mut joined) = (0usize, 0usize);
    if let Some(nets) = nets {
        for net in &nets.nets {
            let mut members: Vec<NetPin> = Vec::new();
            for (reference, number) in &net.pins {
                let Some((part, symbol)) = parts.get(reference).copied() else {
                    // a power symbol or a reference that no part has
                    unknown_pins += 1;
                    continue;
                };
                let pin = match pin_ids.get(&(symbol, number.clone())) {
                    Some(id) => *id,
                    None => {
                        let id = ctx.id();
                        pin_ids.insert((symbol, number.clone()), id);
                        if let Some(s) = schematic.symbols.get_mut(&symbol) {
                            s.pins.insert(
                                id,
                                Pin {
                                    number: number.clone(),
                                    at: None,
                                },
                            );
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
    }
    ctx.keep("sheets", schematic.sheets.len());
    ctx.keep("parts", schematic.parts.len());
    ctx.keep("symbols", schematic.symbols.len());
    ctx.keep("pins (the ones the nets use)", pin_ids.len());
    ctx.keep("nets", joined);
    ctx.keep("wires", schematic.wires.len());
    ctx.lose("net pins of a reference that is no part", unknown_pins);
    ctx.lose(
        "labels (their text names the nets that were computed)",
        labels,
    );
    ctx.lose("buses and the entries into them", buses);
    ctx.lose("junctions", junctions);
    ctx.lose("no-connect marks", no_connects);
    ctx.lose("sheet symbols", sheet_symbols);
    ctx.lose(
        "fields other than the value and the footprint",
        other_fields,
    );
    ctx.lose(
        "parts placed with a mirror or a turn that is not a quarter",
        turned,
    );
    ctx.lose("parts placed outside the range of the model", moved_off);
    let (diagnostics, quality) = ctx.finish();
    LegacySchematicModel {
        schematic,
        footprint_names,
        quality,
        diagnostics,
    }
}
