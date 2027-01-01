// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_parts.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A board of the design model made from what a netlist (`.net`), the footprint assignments
//! (`.cmp`) or a schematic (`.sch`) of KiCad 5 and before say: the components, their values and
//! footprints and the nets: those of a netlist, or those computed from a schematic
//! (`legacy_sch_nets`). These files hold no place and no copper, so the
//! components are set on a grid, there is no outline and nothing is routed. The pads come from
//! footprint libraries (`.mod`) that the caller read; a footprint that is in none of them is an
//! empty one, and the pins on it are counted as not connected. Nothing is guessed.

use std::collections::{BTreeMap, BTreeSet};

use eh3d_diagnostic::{Diagnostic, Severity};
use eh3d_phoenix_board::{Board, Component, Footprint, Id, Net, PadNet, Side};
use eh3d_phoenix_model::{Point, Udeg};

use crate::conv::Ctx;
use crate::error::KicadError;
use crate::footprint::ReadFootprint;
use crate::layers::LayerMap;
use crate::legacy_board_model::LegacyBoardRead;
use crate::legacy_info::LegacyInfo;
use crate::legacy_sch_nets::{reference_in, LegacySchematicNets};
use crate::settings::KicadSettings;

/// The distance between two components of the grid, in nanometres.
const PITCH_NM: i64 = 10_000_000;
/// The components in one row of the grid.
const PER_ROW: usize = 20;

/// A component as a file names it: reference, value and footprint.
struct Part {
    reference: String,
    value: String,
    footprint: String,
}

/// The components of a file of one of the three kinds, `None` for another kind.
fn parts_of(info: &LegacyInfo) -> Option<Vec<Part>> {
    let part = |reference: &str, value: &str, footprint: &str| Part {
        reference: reference.to_owned(),
        value: value.to_owned(),
        footprint: footprint.to_owned(),
    };
    Some(match info {
        LegacyInfo::Netlist(n) => n
            .components
            .iter()
            .map(|c| part(&c.reference, &c.value, &c.footprint))
            .collect(),
        LegacyInfo::Assignments(a) => a
            .entries
            .iter()
            .map(|e| part(&e.reference, &e.value, &e.footprint))
            .collect(),
        LegacyInfo::Schematic(s) => {
            // the units of one part are one component
            let mut seen = BTreeSet::new();
            s.sheets
                .iter()
                .flat_map(|sheet| sheet.components.iter().map(move |c| (sheet, c)))
                .filter(|(sheet, c)| {
                    let reference = reference_in(sheet, c);
                    !c.is_power()
                        && (!crate::legacy_sch_model::is_numbered(&reference)
                            || seen.insert(reference))
                })
                .map(|(sheet, c)| part(&reference_in(sheet, c), c.value(), c.footprint()))
                .collect()
        }
        _ => return None,
    })
}

/// Makes a board from a netlist, the footprint assignments or a schematic that was read.
/// `assignments` (a `.cmp`) says the footprint of a reference in place of what the file says, and
/// `libraries` are the footprints that may be placed. `computed` are the nets of a schematic.
/// `None` when `info` is of another kind.
pub fn legacy_parts_to_board(
    info: &LegacyInfo,
    assignments: Option<&LegacyInfo>,
    libraries: &[ReadFootprint],
    computed: Option<&LegacySchematicNets>,
    settings: &KicadSettings,
    new_id: &mut dyn FnMut() -> Id,
) -> Option<Result<LegacyBoardRead, Diagnostic>> {
    let parts = parts_of(info)?;
    // the name and the pins (reference, number) of each net
    let wanted: Option<Vec<WantedNet>> = match (info, computed) {
        (LegacyInfo::Netlist(n), _) => Some(
            n.nets
                .iter()
                .map(|net| {
                    let pins = net
                        .nodes
                        .iter()
                        .map(|p| (p.reference.as_str(), p.pin.as_str()))
                        .collect();
                    (net.name.as_str(), pins)
                })
                .collect(),
        ),
        (LegacyInfo::Schematic(_), Some(c)) => Some(
            c.nets
                .iter()
                .map(|net| {
                    let pins = net
                        .pins
                        .iter()
                        .map(|(r, p)| (r.as_str(), p.as_str()))
                        .collect();
                    (net.name.as_str(), pins)
                })
                .collect(),
        ),
        _ => None,
    };
    Some(make(
        parts,
        wanted,
        assignments,
        libraries,
        settings,
        new_id,
    ))
}

/// The name of a net and its pins as (reference, number).
type WantedNet<'a> = (&'a str, Vec<(&'a str, &'a str)>);

/// The pads of a footprint without their ids, to compare two footprints.
fn pad_shapes(read: &ReadFootprint) -> Vec<String> {
    let mut out: Vec<String> = read
        .footprint
        .pads
        .values()
        .map(|p| {
            format!(
                "{} {:?} {:?} {:?} {:?}",
                p.number, p.at, p.shape, p.rotation, p.drill
            )
        })
        .collect();
    out.sort();
    out
}

fn make(
    parts: Vec<Part>,
    wanted_nets: Option<Vec<WantedNet>>,
    assignments: Option<&LegacyInfo>,
    libraries: &[ReadFootprint],
    settings: &KicadSettings,
    new_id: &mut dyn FnMut() -> Id,
) -> Result<LegacyBoardRead, Diagnostic> {
    let mut ctx = Ctx::new(settings, new_id);
    let mut board = Board::default();
    let mut layers = LayerMap::default();
    for name in ["F.Cu", "B.Cu"] {
        layers.intern(name, &mut ctx);
    }
    let assigned: BTreeMap<&str, &str> = match assignments {
        Some(LegacyInfo::Assignments(a)) => a
            .entries
            .iter()
            .filter(|e| !e.footprint.is_empty())
            .map(|e| (e.reference.as_str(), e.footprint.as_str()))
            .collect(),
        _ => BTreeMap::new(),
    };
    let mut by_name: BTreeMap<&str, &ReadFootprint> = BTreeMap::new();
    // names that a later library has again with other pads
    let mut differ: BTreeSet<&str> = BTreeSet::new();
    for found in libraries {
        let first = by_name
            .entry(found.footprint.name.as_str())
            .or_insert(found);
        if pad_shapes(first) != pad_shapes(found) {
            differ.insert(found.footprint.name.as_str());
        }
    }
    // the footprint of the board for each name, and the pads of each component by number
    let mut made: BTreeMap<String, Id> = BTreeMap::new();
    let mut placed: BTreeMap<String, (Id, Id)> = BTreeMap::new();
    for (n, part) in parts.into_iter().enumerate() {
        if n >= settings.legacy_max_components {
            return Err(KicadError::Limit {
                what: "the number of components".to_owned(),
                value: n as u64 + 1,
                limit: settings.legacy_max_components as u64,
                line: 0,
                column: 0,
            }
            .diagnostic());
        }
        if part.reference.is_empty() || placed.contains_key(&part.reference) {
            ctx.lose("components with an empty or repeated reference", 1);
            continue;
        }
        let wanted = assigned
            .get(part.reference.as_str())
            .copied()
            .unwrap_or(part.footprint.as_str());
        // `Library:Name` or just the name
        let name = wanted.rsplit(':').next().unwrap_or(wanted);
        let footprint = match made.get(name) {
            Some(id) => *id,
            None => {
                if differ.contains(name) {
                    ctx.warn(
                        "footprint name found in more than one library with other pads",
                        "the one of the first library is used",
                    );
                }
                let pads = match by_name.get(name) {
                    Some(found) => {
                        // the layers of the library become those of the board of the same name
                        let mut map = BTreeMap::new();
                        for (id, pad) in &found.footprint.pads {
                            let mut pad = pad.clone();
                            pad.layers = pad
                                .layers
                                .iter()
                                .filter_map(|l| found.layers.get(l))
                                .map(|l| layers.intern(&l.name, &mut ctx))
                                .collect();
                            map.insert(*id, pad);
                        }
                        map
                    }
                    None => BTreeMap::new(),
                };
                let id = ctx.id();
                board.footprints.insert(
                    id,
                    Footprint {
                        name: name.to_owned(),
                        pads,
                    },
                );
                made.insert(name.to_owned(), id);
                id
            }
        };
        if !by_name.contains_key(name) {
            ctx.lose("pads of footprints that are in no library", 1);
        }
        let column = i64::try_from(n % PER_ROW).unwrap_or(0);
        let row = i64::try_from(n / PER_ROW).unwrap_or(0);
        let Ok(at) = Point::from_nm(column * PITCH_NM, -row * PITCH_NM) else {
            ctx.lose("components outside the range of the model", 1);
            continue;
        };
        let component = ctx.id();
        board.components.insert(
            component,
            Component {
                refdes: part.reference.clone(),
                value: part.value,
                symbol: None,
                footprint,
                at,
                rotation: Udeg::ZERO,
                side: Side::Top,
            },
        );
        placed.insert(part.reference, (component, footprint));
    }
    if let Some(wanted_nets) = wanted_nets {
        let mut nets: BTreeMap<&str, Id> = BTreeMap::new();
        let mut connected = BTreeSet::new();
        let mut nodes = 0usize;
        for (net_name, net_pins) in &wanted_nets {
            if net_name.is_empty() {
                ctx.lose("nets without a name", 1);
                continue;
            }
            let id = match nets.get(net_name) {
                Some(id) => *id,
                None => {
                    let id = ctx.id();
                    board.nets.insert(
                        id,
                        Net {
                            name: (*net_name).to_owned(),
                        },
                    );
                    nets.insert(*net_name, id);
                    id
                }
            };
            for (reference, number) in net_pins {
                nodes += 1;
                if nodes > settings.max_items {
                    return Err(KicadError::Limit {
                        what: "the number of pins of the nets".to_owned(),
                        value: nodes as u64,
                        limit: settings.max_items as u64,
                        line: 0,
                        column: 0,
                    }
                    .diagnostic());
                }
                let Some((component, footprint)) = placed.get(*reference).copied() else {
                    ctx.lose("pins of components that are not listed", 1);
                    continue;
                };
                // every pad that has the number of the pin is on the net
                let pads: Vec<Id> = board.footprints[&footprint]
                    .pads
                    .iter()
                    .filter(|(_, p)| p.number == *number)
                    .map(|(id, _)| *id)
                    .collect();
                if pads.is_empty() {
                    ctx.lose("pins with no pad", 1);
                }
                for pad in pads {
                    if connected.insert((component, pad)) {
                        board.pad_nets.push(PadNet {
                            component,
                            pad,
                            net: id,
                        });
                    } else {
                        ctx.lose("pins on two nets", 1);
                    }
                }
            }
        }
    } else {
        ctx.lose(
            "nets (a netlist gives them, and a schematic with its symbol libraries)",
            1,
        );
    }
    if !board.components.is_empty() {
        ctx.transform(
            "places (the file has none: set on a grid)",
            board.components.len(),
        );
    }
    ctx.lose("outline and copper (the file has none)", 1);
    board.pad_nets.sort_by_key(|p| p.pad_ref());
    board.copper_stack = layers.copper_stack();
    board.layers = std::mem::take(&mut layers.layers);
    if let Some(error) = board
        .validate()
        .into_iter()
        .find(|d| d.severity == Severity::Error)
    {
        return Err(KicadError::OutputRefused {
            reason: format!(
                "the board that was made is not consistent: {}",
                error.message
            ),
        }
        .diagnostic());
    }
    ctx.keep("nets", board.nets.len());
    ctx.keep("footprints", board.footprints.len());
    ctx.keep("components", board.components.len());
    ctx.keep("pad nets", board.pad_nets.len());
    let (diagnostics, quality) = ctx.finish();
    Ok(LegacyBoardRead {
        board,
        unit: "mm".to_owned(),
        net_classes: Vec::new(),
        net_class_nets: Vec::new(),
        quality,
        diagnostics,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(x: &str) -> Vec<ReadFootprint> {
        let text = format!(
            "PCBNEW-LibModule-V1\n$MODULE SOT23\nLi SOT23\n$PAD\nSh \"1\" R 500 600 0 0 0\n\
             Dr 0 0 0\nAt SMD N 00888000\nPo {x} 0\n$EndPAD\n$EndMODULE SOT23\n$EndLIBRARY\n"
        );
        let settings = KicadSettings {
            legacy_formats: true,
            ..KicadSettings::default()
        };
        let mut ids = crate::sequential_ids().unwrap();
        crate::legacy_mod::read_legacy_footprints(text.as_bytes(), &settings, &mut ids)
            .unwrap()
            .footprints
    }

    #[test]
    fn one_name_with_other_pads_in_two_libraries_is_told() {
        let told = |second: &str| {
            let mut libraries = library("-300");
            libraries.extend(library(second));
            let parts = vec![Part {
                reference: "Q1".to_owned(),
                value: "x".to_owned(),
                footprint: "SOT23".to_owned(),
            }];
            let mut ids = crate::sequential_ids().unwrap();
            let settings = KicadSettings::default();
            make(parts, None, None, &libraries, &settings, &mut ids)
                .unwrap()
                .diagnostics
                .iter()
                .any(|d| d.message.contains("more than one library"))
        };
        assert!(told("300"));
        assert!(!told("-300"));
    }
}
