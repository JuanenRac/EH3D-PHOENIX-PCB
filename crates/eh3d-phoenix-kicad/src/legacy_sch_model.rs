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
//! The labels of a sheet (`Text Label`) and the junctions are kept, and the buses as the reader of
//! KiCad 6 keeps them: a bus for each label that names one (`D[0..7]`) and sits on a bus line, with
//! the line followed from the label, and an entry for each entry of a wire into a bus whose wire
//! carries the label of a member; the members join between sheets by the rule of the sheet pins.
//!
//! A sheet symbol (`$Sheet`) becomes a block of the model on the sheet that holds it, showing the
//! sheet of its file, with the pins of the symbol (the direction from its type) and, on the sheet
//! shown, a port for each hierarchical label (`Text HLabel`): the pin and the port of one name are
//! one connection, as for KiCad 6. A sheet shown twice is read twice and shown by two blocks.
//!
//! What the model has no place for, or what is not turned into it here, is counted and not guessed:
//! the global labels, the hierarchical labels of the first sheet and the notes, the no-connect
//! marks, a sheet symbol whose sheet could not be read or whose place is out of range, the fields
//! other than the value and the footprint, and a rotation that is not a multiple of a quarter
//! turn.

use std::collections::BTreeMap;

use eh3d_diagnostic::Diagnostic;
use eh3d_phoenix_hub::QualityReport;
use eh3d_phoenix_model::{Nm, Point, Udeg};
use eh3d_phoenix_schematic::{
    expand_spec, Bus, BusEntry, BusJoin, HierPin, Junction, NetLabel, NetPin, Part, Pin, Placement,
    PortDir, Schematic, SchematicNet, Sheet, SheetBlock, SheetPort, Symbol, Wire,
};

use crate::conv::Ctx;
use crate::legacy_sch::{
    LegacyLabelKind, LegacyLineKind, LegacySchematic, LegacySegment, LegacySheet, Mil,
};
use crate::legacy_sch_nets::{reference_in, LegacySchematicNets};
use crate::schematic::is_bus_name;
use crate::settings::KicadSettings;
use crate::symbols::pin_kind;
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

/// Whether `p` lies on the straight piece of a segment, ends included.
fn on_segment(p: Mil, s: &LegacySegment) -> bool {
    let (a, b) = (s.from, s.to);
    let cross = i128::from(b.0 - a.0) * i128::from(p.1 - a.1)
        - i128::from(b.1 - a.1) * i128::from(p.0 - a.0);
    cross == 0
        && (a.0.min(b.0)..=a.0.max(b.0)).contains(&p.0)
        && (a.1.min(b.1)..=a.1.max(b.1)).contains(&p.1)
}

/// The points the line of a bus goes through after its label, the lines it used and how many
/// pieces lie before the label. The file holds a line as separate pieces: the piece the label
/// sits on is followed, then each piece not yet used that starts where the line is, in the order
/// of the file. `None` when the label sits on no bus line.
fn bus_line(lines: &[&LegacySegment], label: Mil) -> Option<(Vec<Mil>, Vec<usize>, usize)> {
    // a label at an end of a piece reads the piece away from it, one in the middle towards the end
    let first = lines
        .iter()
        .position(|s| s.from == label || s.to == label)
        .or_else(|| lines.iter().position(|s| on_segment(label, s)))?;
    let mut end = if lines[first].to == label {
        lines[first].from
    } else {
        lines[first].to
    };
    let before = usize::from(lines[first].from != label && lines[first].to != label);
    let mut used = vec![first];
    let mut points = vec![end];
    while let Some(next) = lines
        .iter()
        .enumerate()
        .position(|(i, s)| !used.contains(&i) && (s.from == end || s.to == end))
    {
        end = if lines[next].from == end {
            lines[next].to
        } else {
            lines[next].from
        };
        used.push(next);
        points.push(end);
    }
    Some((points, used, before))
}

/// The direction of a pin of a sheet symbol (`I`, `O`, `B`, `T`, `U`) or of the shape of a
/// hierarchical label (`Input`, `Output`, `BiDi`, `3State`, `UnSpc`).
fn direction(word: &str) -> PortDir {
    match word {
        "I" | "Input" => PortDir::Input,
        "O" | "Output" => PortDir::Output,
        "U" | "UnSpc" => PortDir::Passive,
        _ => PortDir::Bidirectional,
    }
}

/// The buses and the bus entries of one sheet, put in the schematic.
fn add_buses(sheet: &LegacySheet, sheet_id: Id, schematic: &mut Schematic, ctx: &mut Ctx) {
    let lines: Vec<&LegacySegment> = sheet
        .segments
        .iter()
        .filter(|s| s.kind == LegacyLineKind::Bus)
        .collect();
    let mut on_a_bus = vec![false; lines.len()];
    let mut buses: Vec<(Id, Vec<String>)> = Vec::new();
    for label in &sheet.labels {
        if label.kind == LegacyLabelKind::Notes || !is_bus_name(&label.text) {
            continue;
        }
        let found = bus_line(&lines, label.at);
        match (point(label.at), expand_spec(&label.text, &BTreeMap::new())) {
            (Some(at), Ok(members)) => {
                let (points, used, before) = found.unwrap_or_default();
                for i in used {
                    on_a_bus[i] = true;
                }
                let path: Vec<Point> = points.iter().map_while(|p| point(*p)).collect();
                if path.len() < points.len() {
                    ctx.lose("bus line points outside the range of the model", 1);
                }
                if before > 0 {
                    ctx.lose("pieces of a bus line before its label", before);
                }
                let id = ctx.id();
                schematic.bus_join = Some(BusJoin::Pins);
                schematic.buses.insert(
                    id,
                    Bus {
                        sheet: sheet_id,
                        at,
                        spec: label.text.clone(),
                        path,
                    },
                );
                buses.push((id, members));
                ctx.keep("buses", 1);
            }
            _ => ctx.lose("bus labels that cannot be expanded", 1),
        }
    }
    let unlabelled = on_a_bus.iter().filter(|used| !**used).count();
    if unlabelled > 0 {
        ctx.lose("pieces of bus lines with no bus label", unlabelled);
    }
    // the text of the first label at each place and the far ends of the wires of each place
    let mut label_at: BTreeMap<Mil, &str> = BTreeMap::new();
    for l in &sheet.labels {
        if l.kind != LegacyLabelKind::Notes && !is_bus_name(&l.text) {
            label_at.entry(l.at).or_insert(l.text.as_str());
        }
    }
    let mut wire_ends: BTreeMap<Mil, Vec<Mil>> = BTreeMap::new();
    for s in sheet
        .segments
        .iter()
        .filter(|s| s.kind == LegacyLineKind::Wire)
    {
        wire_ends.entry(s.from).or_default().push(s.to);
        wire_ends.entry(s.to).or_default().push(s.from);
    }
    let member_at = |p: Mil| {
        label_at.get(&p).copied().or_else(|| {
            wire_ends
                .get(&p)
                .and_then(|ends| ends.iter().find_map(|q| label_at.get(q).copied()))
        })
    };
    // the first bus that has each member
    let mut bus_of: BTreeMap<&str, Id> = BTreeMap::new();
    for (bus, members) in &buses {
        for m in members {
            bus_of.entry(m.as_str()).or_insert(*bus);
        }
    }
    for segment in &sheet.segments {
        match segment.kind {
            LegacyLineKind::BusEntry => ctx.lose("entries of a bus into a bus", 1),
            LegacyLineKind::WireEntry => {
                let found = [segment.to, segment.from]
                    .into_iter()
                    .find_map(|p| member_at(p).map(|name| (p, name)));
                let Some((place, member)) = found else {
                    ctx.lose("bus entries with no net label at their end", 1);
                    continue;
                };
                let (Some(bus), Some(at)) = (bus_of.get(member), point(place)) else {
                    ctx.lose("bus entries whose member is in no bus of the sheet", 1);
                    continue;
                };
                let id = ctx.id();
                schematic.bus_entries.insert(
                    id,
                    BusEntry {
                        bus: *bus,
                        at,
                        member: member.to_owned(),
                    },
                );
                ctx.keep("bus entries", 1);
            }
            _ => {}
        }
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
    let (mut labels, mut no_connects, mut sheet_symbols) = (0usize, 0usize, 0usize);
    let mut unnumbered = 0usize;
    let mut sheet_ids: Vec<Id> = Vec::new();
    for sheet in &legacy.sheets {
        let sheet_id = ctx.id();
        sheet_ids.push(sheet_id);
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
            // a part with no number is not another unit of the next one with the same letters
            let numbered = is_numbered(&reference);
            if !numbered {
                unnumbered += 1;
            }
            if numbered && parts.contains_key(&reference) {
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
            if numbered {
                parts.insert(reference, (part_id, symbol_id));
            }
            if !component.footprint().is_empty() {
                footprint_names.insert(part_id, component.footprint().to_owned());
            }
        }
        for segment in &sheet.segments {
            // the buses and their entries are read below
            if segment.kind != LegacyLineKind::Wire {
                continue;
            }
            match (point(segment.from), point(segment.to)) {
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
            }
        }
        add_buses(sheet, sheet_id, &mut schematic, &mut ctx);
        for label in &sheet.labels {
            if label.kind != LegacyLabelKind::Notes && is_bus_name(&label.text) {
                continue;
            }
            match (label.kind, point(label.at)) {
                (LegacyLabelKind::Local, Some(at)) => {
                    let id = ctx.id();
                    schematic.labels.insert(
                        id,
                        NetLabel {
                            sheet: sheet_id,
                            at,
                            name: label.text.clone(),
                        },
                    );
                }
                (LegacyLabelKind::Hierarchical, Some(at)) if sheet.parent.is_some() => {
                    let used = schematic
                        .sheet_ports
                        .values()
                        .any(|p| p.sheet == sheet_id && p.name == label.text);
                    if !used {
                        let id = ctx.id();
                        schematic.sheet_ports.insert(
                            id,
                            SheetPort {
                                sheet: sheet_id,
                                name: label.text.clone(),
                                dir: direction(&label.shape),
                                at,
                            },
                        );
                    }
                }
                _ => labels += 1,
            }
        }
        for junction in &sheet.junctions {
            match point(*junction) {
                Some(at) => {
                    let id = ctx.id();
                    schematic.junctions.insert(
                        id,
                        Junction {
                            sheet: sheet_id,
                            at,
                        },
                    );
                }
                None => ctx.lose("junctions outside the range of the model", 1),
            }
        }
        no_connects += sheet.no_connects.len();
        sheet_symbols += sheet.sheet_refs.len();
    }
    // the sheet symbols: a block on the sheet of the parent that shows the sheet read for it
    let mut blocks = 0usize;
    for (index, sheet) in legacy.sheets.iter().enumerate() {
        let Some(parent) = sheet.parent else {
            continue;
        };
        let Some(symbol) = legacy
            .sheets
            .get(parent)
            .and_then(|s| s.sheet_refs.get(sheet.parent_symbol))
        else {
            continue;
        };
        let (Some(corner), Ok(width), Ok(height)) = (
            symbol
                .at
                .1
                .checked_add(symbol.size.1)
                .and_then(|y| point((symbol.at.0, y))),
            symbol
                .size
                .0
                .checked_mul(NM_PER_MIL)
                .ok_or(())
                .and_then(|v| Nm::new(v).map_err(|_| ())),
            symbol
                .size
                .1
                .checked_mul(NM_PER_MIL)
                .ok_or(())
                .and_then(|v| Nm::new(v).map_err(|_| ())),
        ) else {
            continue;
        };
        let (Some(&on), Some(&shows)) = (sheet_ids.get(parent), sheet_ids.get(index)) else {
            continue;
        };
        let base = symbol.name.replace('/', "_");
        let base = if base.is_empty() {
            "sheet".to_owned()
        } else {
            base
        };
        let mut name = base.clone();
        let mut n = 1usize;
        while schematic
            .sheet_blocks
            .values()
            .any(|b| b.sheet == on && b.name == name)
        {
            n += 1;
            name = format!("{base}_{n}");
        }
        let block = ctx.id();
        schematic.sheet_blocks.insert(
            block,
            SheetBlock {
                sheet: on,
                child: shows,
                name,
                at: corner,
                width,
                height,
            },
        );
        blocks += 1;
        for pin in &symbol.pins {
            let Some(at) = point(pin.at) else {
                ctx.lose("pins of a sheet symbol outside the range of the model", 1);
                continue;
            };
            let id = ctx.id();
            schematic.hier_pins.insert(
                id,
                HierPin {
                    block,
                    name: pin.name.clone(),
                    dir: direction(&pin.io),
                    at,
                },
            );
        }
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
                        let key = (reference.clone(), number.clone());
                        if let Some(kind) = nets.pin_types.get(&key).and_then(|t| pin_kind(t)) {
                            schematic.pin_kinds.insert(id, kind);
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
    ctx.keep("labels of a sheet", schematic.labels.len());
    ctx.keep("junctions", schematic.junctions.len());
    ctx.keep("sheet symbols (as blocks of the sheet they show)", blocks);
    ctx.lose("net pins of a reference that is no part", unknown_pins);
    ctx.lose(
        "global labels, hierarchical labels of the first sheet and notes (the text of the first two names the nets that were computed)",
        labels,
    );
    ctx.lose("no-connect marks", no_connects);
    ctx.lose(
        "sheet symbols whose sheet was not read or whose place is out of range",
        sheet_symbols.saturating_sub(blocks),
    );
    ctx.lose(
        "fields other than the value and the footprint",
        other_fields,
    );
    ctx.lose(
        "parts placed with a mirror or a turn that is not a quarter",
        turned,
    );
    ctx.lose("parts placed outside the range of the model", moved_off);
    ctx.lose("parts with no number, kept apart and in no net", unnumbered);
    let (diagnostics, quality) = ctx.finish();
    LegacySchematicModel {
        schematic,
        footprint_names,
        quality,
        diagnostics,
    }
}

/// False for the reference of a part that was never numbered (`R?`), which says nothing about
/// which part it is.
pub(crate) fn is_numbered(reference: &str) -> bool {
    !reference.is_empty() && !reference.ends_with('?')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::legacy_sch::read_legacy_schematic;

    const SHEET: &str = "EESchema Schematic File Version 4\nEELAYER 30 0\nEELAYER END\n$Descr A4 11693 8268\n$EndDescr\nWire Bus Line\n\t1000 1000 1000 2000\nWire Bus Line\n\t1000 2000 3000 2000\nWire Wire Line\n\t1100 1100 1500 1100\nEntry Wire Line\n\t1000 1000 1100 1100\nText Label 1000 1000 0 50 ~ 0\nD[0..3]\nText Label 1500 1100 0 50 ~ 0\nD2\nText GLabel 500 500 0 50 Input ~ 0\nVCC\nConnection ~ 1500 1100\n$EndSCHEMATC\n";

    #[test]
    fn the_labels_the_junctions_and_the_buses_are_kept() {
        let settings = KicadSettings::default();
        let sheet = read_legacy_schematic(SHEET.as_bytes(), &settings).unwrap();
        let legacy = LegacySchematic {
            sheets: vec![sheet],
            ..LegacySchematic::default()
        };
        let mut ids = crate::sequential_ids().unwrap();
        let read = legacy_schematic_to_model(&legacy, None, "test", &settings, &mut ids);
        let s = &read.schematic;
        assert_eq!((s.buses.len(), s.bus_entries.len()), (1, 1), "{s:?}");
        assert_eq!((s.labels.len(), s.junctions.len()), (1, 1), "{s:?}");
        assert_eq!(s.bus_join, Some(BusJoin::Pins));
        let bus = s.buses.values().next().unwrap();
        // the line is followed from the label through both pieces
        assert_eq!(bus.path.len(), 2);
        assert_eq!(s.bus_entries.values().next().unwrap().member, "D2");
    }
}
