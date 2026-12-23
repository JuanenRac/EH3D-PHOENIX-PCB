// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_sch_nets.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The nets of a schematic of KiCad 5 and before. The `.sch` file holds the drawing only, and the
//! places of the pins are in the symbol libraries (`.lib`, usually the `-cache.lib` of the
//! project), which the caller gives.
//!
//! What joins: ends of wires, pins, junctions and labels at one place; a junction or a label in
//! the middle of a wire; local labels of one name within a sheet; global labels, power symbols
//! (by the name of their power input pin) and hidden power input pins everywhere; a hierarchical
//! label and the pin of the same name of the sheet symbol above. Two wires that cross, and a wire
//! end or a pin in the middle of a wire with no junction, are not joined; the last two are
//! counted. Buses join nothing: their members join by the labels of their own wires.
//!
//! The rules are those of the public description of the format and have not been compared with
//! KiCad. What cannot be told (a symbol that is in no library, a reference that is not annotated)
//! is left out and said, never guessed.

use std::collections::{BTreeMap, BTreeSet};

use eh3d_diagnostic::Diagnostic;
use eh3d_phoenix_board::Id;

use crate::error::KicadError;
use crate::legacy_lib::legacy_symbol_defs;
use crate::legacy_sch::{
    LegacyComponent, LegacyLabelKind, LegacyLineKind, LegacySchematic, LegacySheet, Mil,
};
use crate::settings::KicadSettings;
use crate::symbols::SymbolDef;

/// Nanometres in a thousandth of an inch.
const NM_PER_MIL: i64 = 25_400;
/// The largest coordinate in mils that is used.
const MAX_MIL: i64 = 10_000_000;

/// The symbols of one `.lib` file.
pub struct LegacySymbolLibrary {
    defs: Vec<SymbolDef>,
    /// What was found in the file.
    pub diagnostics: Vec<Diagnostic>,
}

impl LegacySymbolLibrary {
    /// Reads a `.lib` file for the places of its pins.
    pub fn read(
        bytes: &[u8],
        settings: &KicadSettings,
        new_id: &mut dyn FnMut() -> Id,
    ) -> Result<Self, Diagnostic> {
        let (defs, diagnostics) = legacy_symbol_defs(bytes, settings, new_id)?;
        Ok(Self { defs, diagnostics })
    }
}

/// A net: its name and its pins as (reference, pin number), in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacySchematicNet {
    /// The name: of a global label or power symbol, else of a label with the path of its sheet,
    /// else `Net-(R1-Pad1)`.
    pub name: String,
    /// The pins.
    pub pins: Vec<(String, String)>,
}

/// The nets of a schematic and what could not be joined.
#[derive(Debug, Default)]
pub struct LegacySchematicNets {
    /// The nets, in the order of their names. A net of one pin with no name is not listed.
    pub nets: Vec<LegacySchematicNet>,
    /// What was left apart, by kind, with how many.
    pub notes: BTreeMap<String, usize>,
    /// The electrical type of each pin, by reference and pin number, as the symbol library says.
    pub pin_types: BTreeMap<(String, String), String>,
    /// The symbols that are in no library.
    pub findings: Vec<KicadError>,
}

impl LegacySchematicNets {
    /// Whether nothing was left apart.
    pub fn is_whole(&self) -> bool {
        self.notes.is_empty() && self.findings.is_empty()
    }

    fn note(&mut self, what: &str) {
        *self.notes.entry(what.to_owned()).or_insert(0) += 1;
    }
}

/// The reference of a symbol on one use of a sheet: that of the line `AR` of the sheet, else its
/// own.
pub(crate) fn reference_in(sheet: &LegacySheet, component: &LegacyComponent) -> String {
    let path = format!("{}/{}", sheet.path, component.timestamp);
    component
        .sheet_references
        .iter()
        .find(|(p, _)| *p == path)
        .map_or_else(|| component.reference.clone(), |(_, r)| r.clone())
}

#[derive(Default)]
struct Joins {
    parent: Vec<usize>,
    node_of: BTreeMap<(usize, Mil), usize>,
}

impl Joins {
    fn node(&mut self, sheet: usize, at: Mil) -> usize {
        let next = self.parent.len();
        let n = *self.node_of.entry((sheet, at)).or_insert(next);
        if n == next {
            self.parent.push(next);
        }
        n
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        self.parent[a.max(b)] = a.min(b);
    }

    fn named(&mut self, map: &mut BTreeMap<String, usize>, name: &str, node: usize) {
        match map.get(name) {
            Some(other) => self.union(*other, node),
            None => {
                map.insert(name.to_owned(), node);
            }
        }
    }
}

/// Whether `p` lies on the segment between `a` and `b`, ends left out.
fn inside(p: Mil, a: Mil, b: Mil) -> bool {
    if p == a || p == b {
        return false;
    }
    let (dx, dy) = (i128::from(b.0 - a.0), i128::from(b.1 - a.1));
    let (px, py) = (i128::from(p.0 - a.0), i128::from(p.1 - a.1));
    dx * py == dy * px
        && (a.0.min(b.0)..=a.0.max(b.0)).contains(&p.0)
        && (a.1.min(b.1)..=a.1.max(b.1)).contains(&p.1)
}

fn in_range(p: Mil) -> bool {
    p.0.unsigned_abs() <= MAX_MIL.unsigned_abs() && p.1.unsigned_abs() <= MAX_MIL.unsigned_abs()
}

/// A label that names a group of signals (`D[0..7]`) and not a net.
fn names_a_bus(text: &str) -> bool {
    (text.contains('[') && text.contains("..") && text.ends_with(']'))
        || (text.contains('{') && text.ends_with('}') && !text.starts_with("~{"))
}

/// The definition of a placed symbol: by its name, or by `library_name` as a cache library
/// writes it. The first library that holds it wins.
fn definition<'a>(
    libraries: &'a [LegacySymbolLibrary],
    component: &LegacyComponent,
) -> Option<&'a SymbolDef> {
    let cached = format!("{}_{}", component.library, component.name);
    libraries.iter().find_map(|library| {
        library.defs.iter().find(|d| {
            let name = d.name.strip_prefix('~').unwrap_or(&d.name);
            name == component.name || (!component.library.is_empty() && name == cached)
        })
    })
}

struct Placed {
    reference: String,
    number: String,
    node: usize,
}

/// Computes the nets of the sheets that were read, with the pins of `libraries`.
pub fn legacy_schematic_nets(
    schematic: &LegacySchematic,
    libraries: &[LegacySymbolLibrary],
    settings: &KicadSettings,
) -> Result<LegacySchematicNets, KicadError> {
    let mut out = LegacySchematicNets::default();
    let mut joins = Joins::default();
    let mut globals: BTreeMap<String, usize> = BTreeMap::new();
    // (priority, name) of each node that is named
    let mut names: Vec<(usize, u8, String)> = Vec::new();
    let mut pins: Vec<Placed> = Vec::new();
    let mut missing: BTreeSet<String> = BTreeSet::new();
    // the nodes of the pins of the sheet symbols, by (sheet, symbol, name)
    let mut sheet_pins: BTreeMap<(usize, usize, String), usize> = BTreeMap::new();
    let mut paths: Vec<String> = Vec::new();
    // the tests of a point against a wire that may still be made
    let mut budget = settings.max_items.saturating_mul(200);

    for (index, sheet) in schematic.sheets.iter().enumerate() {
        let path = match sheet.parent {
            Some(p) => format!(
                "{}{}/",
                paths.get(p).map_or("/", String::as_str),
                sheet.name
            ),
            None => "/".to_owned(),
        };
        paths.push(path.clone());
        let mut locals: BTreeMap<String, usize> = BTreeMap::new();
        let wires: Vec<(Mil, Mil, usize)> = sheet
            .segments
            .iter()
            .filter(|s| s.kind == LegacyLineKind::Wire && in_range(s.from) && in_range(s.to))
            .map(|s| {
                let a = joins.node(index, s.from);
                let b = joins.node(index, s.to);
                joins.union(a, b);
                (s.from, s.to, a)
            })
            .collect();
        // places that join a wire in its middle, and places that only report that they touch one
        let mut tapping: Vec<(Mil, usize)> = Vec::new();
        let mut touching: BTreeSet<Mil> = wires.iter().flat_map(|w| [w.0, w.1]).collect();
        for &at in sheet.junctions.iter().filter(|p| in_range(**p)) {
            tapping.push((at, joins.node(index, at)));
        }
        for (symbol, reference) in sheet.sheet_refs.iter().enumerate() {
            for pin in reference.pins.iter().filter(|p| in_range(p.at)) {
                let node = joins.node(index, pin.at);
                sheet_pins.insert((index, symbol, pin.name.clone()), node);
                touching.insert(pin.at);
            }
        }
        for label in sheet.labels.iter().filter(|l| in_range(l.at)) {
            if label.kind == LegacyLabelKind::Notes {
                continue;
            }
            if names_a_bus(&label.text) {
                out.note("bus labels (members are not joined through a bus)");
                continue;
            }
            let node = joins.node(index, label.at);
            tapping.push((label.at, node));
            match label.kind {
                LegacyLabelKind::Global => {
                    names.push((node, 0, label.text.clone()));
                    joins.named(&mut globals, &label.text, node);
                }
                _ => {
                    names.push((node, 1, format!("{path}{}", label.text)));
                    joins.named(&mut locals, &label.text, node);
                    if label.kind == LegacyLabelKind::Hierarchical {
                        let up = sheet.parent.and_then(|p| {
                            sheet_pins.get(&(p, sheet.parent_symbol, label.text.clone()))
                        });
                        if let Some(up) = up {
                            joins.union(*up, node);
                        }
                    }
                }
            }
        }

        for component in &sheet.components {
            let Some(def) = definition(libraries, component) else {
                if missing.insert(format!("{}:{}", component.library, component.name)) {
                    out.findings.push(KicadError::MissingReference {
                        what: format!(
                            "symbol `{}:{}` is in no library that was given",
                            component.library, component.name
                        ),
                        line: component.line,
                    });
                }
                out.note("symbols with unknown pins");
                continue;
            };
            let power = def.power || component.is_power();
            let reference = reference_in(sheet, component);
            if !power && (reference.is_empty() || reference.ends_with('?')) {
                out.note("symbols that are not annotated");
                continue;
            }
            let m = component.matrix.unwrap_or_else(|| {
                out.note("symbols with no orientation (read as not turned)");
                [1, 0, 0, -1]
            });
            let unit = component.unit.max(1);
            let style = component.convert.max(1);
            for pin in &def.pins {
                if (pin.unit != 0 && pin.unit != unit) || (pin.style != 0 && pin.style != style) {
                    continue;
                }
                let (x, y) = (pin.at.0 / NM_PER_MIL, pin.at.1 / NM_PER_MIL);
                if !in_range(component.at) || !in_range((x, y)) {
                    out.note("pins outside the range of a drawing");
                    continue;
                }
                let at = (
                    component.at.0 + m[0] * x + m[1] * y,
                    component.at.1 + m[2] * x + m[3] * y,
                );
                if pins.len() >= settings.max_items {
                    return Err(KicadError::Limit {
                        what: "the number of pins of the schematic".to_owned(),
                        value: pins.len() as u64 + 1,
                        limit: settings.max_items as u64,
                        line: component.line,
                        column: 0,
                    });
                }
                let node = joins.node(index, at);
                touching.insert(at);
                let supply = pin.electrical == "power_in";
                let own = pin.name.as_str();
                if power {
                    // a flag (`PWR_FLAG`, a power output) names nothing
                    if supply {
                        let name = if own.is_empty() || own == "~" {
                            component.value()
                        } else {
                            own
                        };
                        names.push((node, 0, name.to_owned()));
                        joins.named(&mut globals, name, node);
                    }
                    continue;
                }
                if supply && pin.hidden && !own.is_empty() {
                    names.push((node, 0, own.to_owned()));
                    joins.named(&mut globals, own, node);
                }
                out.pin_types.insert(
                    (reference.clone(), pin.number.clone()),
                    pin.electrical.clone(),
                );
                pins.push(Placed {
                    reference: reference.clone(),
                    number: pin.number.clone(),
                    node,
                });
            }
        }

        for (at, node) in &tapping {
            touching.remove(at);
            budget = budget.saturating_sub(wires.len());
            for (a, b, wire) in &wires {
                if budget > 0 && inside(*at, *a, *b) {
                    joins.union(*node, *wire);
                }
            }
        }
        for at in &touching {
            budget = budget.saturating_sub(wires.len());
            if budget > 0 && wires.iter().any(|(a, b, _)| inside(*at, *a, *b)) {
                out.note("wire ends or pins in the middle of a wire with no junction");
            }
        }
        if budget == 0 {
            return Err(KicadError::Limit {
                what: "the points compared with the wires".to_owned(),
                value: settings.max_items.saturating_mul(200) as u64,
                limit: settings.max_items.saturating_mul(200) as u64,
                line: 0,
                column: 0,
            });
        }
    }

    // one pin is one place: the units of a part repeat the pins they share
    let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut by_root: BTreeMap<usize, Vec<(String, String)>> = BTreeMap::new();
    for pin in pins {
        let root = joins.find(pin.node);
        match seen.get(&(pin.reference.clone(), pin.number.clone())) {
            Some(first) => {
                if *first != root {
                    out.note("pins drawn twice on different nets (the first one is kept)");
                }
            }
            None => {
                seen.insert((pin.reference.clone(), pin.number.clone()), root);
                by_root
                    .entry(root)
                    .or_default()
                    .push((pin.reference, pin.number));
            }
        }
    }
    let mut best: BTreeMap<usize, (u8, String)> = BTreeMap::new();
    for (node, priority, name) in names {
        let root = joins.find(node);
        let candidate = (priority, name);
        if best.get(&root).is_none_or(|current| candidate < *current) {
            best.insert(root, candidate);
        }
    }
    for (root, mut members) in by_root {
        let name = best.get(&root).map(|(_, name)| name.clone());
        if members.len() < 2 && name.is_none() {
            continue;
        }
        members.sort();
        let name = name.unwrap_or_else(|| format!("Net-({}-Pad{})", members[0].0, members[0].1));
        out.nets.push(LegacySchematicNet {
            name,
            pins: members,
        });
    }
    out.nets
        .sort_by(|a, b| (&a.name, &a.pins).cmp(&(&b.name, &b.pins)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::legacy_sch::read_legacy_schematic_tree;

    const LIB: &str = "EESchema-LIBRARY Version 2.4\n\
        DEF Device_R R 0 0 N Y 1 F N\nDRAW\n\
        X ~ 1 0 150 50 D 50 50 1 1 P\nX ~ 2 0 -150 50 U 50 50 1 1 P\nENDDRAW\nENDDEF\n\
        DEF GND #PWR 0 0 Y Y 1 F P\nDRAW\nX GND 1 0 0 0 D 50 50 1 1 W N\nENDDRAW\nENDDEF\n\
        DEF PWR_FLAG #FLG 0 0 N N 1 F P\nDRAW\nX pwr 1 0 0 0 U 50 50 0 0 w\nENDDRAW\nENDDEF\n\
        #End Library\n";

    fn comp(lib: &str, reference: &str, x: i64, y: i64, matrix: &str) -> String {
        format!(
            "$Comp\nL {lib} {reference}\nU 1 1 {reference}\nP {x} {y}\n\t1    {x} {y}\n\t{matrix}\n$EndComp\n"
        )
    }

    fn sheet(body: &str) -> String {
        format!("EESchema Schematic File Version 4\n{body}$EndSCHEMATC\n")
    }

    fn nets_of(root: &str, child: &str) -> LegacySchematicNets {
        let settings = KicadSettings::default();
        let child = child.to_owned();
        let mut loader = |_: &str| Some(child.clone().into_bytes());
        let schematic =
            read_legacy_schematic_tree(root.as_bytes(), "a.sch", &settings, &mut loader).unwrap();
        let mut ids = crate::sequential_ids().unwrap();
        let library = LegacySymbolLibrary::read(LIB.as_bytes(), &settings, &mut ids).unwrap();
        legacy_schematic_nets(&schematic, &[library], &settings).unwrap()
    }

    fn pins_of(nets: &LegacySchematicNets, name: &str) -> Vec<String> {
        nets.nets
            .iter()
            .find(|n| n.name == name)
            .map(|n| n.pins.iter().map(|(r, p)| format!("{r}.{p}")).collect())
            .unwrap_or_default()
    }

    const UP: &str = "1    0    0    -1";

    #[test]
    fn wires_junctions_labels_and_power_make_the_nets() {
        // R1 and R2 stand: pin 1 is 150 above the place, pin 2 150 below
        let body = format!(
            "{}{}{}{}{}\
             Wire Wire Line\n\t1000 850 3000 850\n\
             Wire Wire Line\n\t2000 850 2000 700\n\
             Connection ~ 2000 850\n\
             Text Label 2000 700 0 50 ~ 0\nSIG\n\
             Wire Wire Line\n\t1000 1150 1000 1300\n",
            comp("Device:R", "R1", 1000, 1000, UP),
            comp("Device:R", "R2", 3000, 1000, UP),
            comp("power:GND", "#PWR01", 1000, 1300, UP),
            comp("power:GND", "#PWR02", 3000, 1150, UP),
            comp("power:PWR_FLAG", "#FLG01", 5000, 5000, UP),
        );
        let nets = nets_of(&sheet(&body), "");
        assert_eq!(pins_of(&nets, "/SIG"), vec!["R1.1", "R2.1"]);
        assert_eq!(pins_of(&nets, "GND"), vec!["R1.2", "R2.2"]);
        assert_eq!(nets.nets.len(), 2, "{:?}", nets.nets);
        assert!(nets.is_whole(), "{:?} {:?}", nets.notes, nets.findings);
    }

    #[test]
    fn a_turned_symbol_moves_its_pins_and_a_wire_end_without_junction_is_said() {
        // turned a quarter: pin 1 to the left, pin 2 to the right
        let body = format!(
            "{}{}Wire Wire Line\n\t1150 1000 2850 1000\nWire Wire Line\n\t2000 1000 2000 500\n",
            comp("Device:R", "R1", 1000, 1000, "0    -1   -1   0"),
            comp("Device:R", "R2", 3000, 1000, "0    -1   -1   0"),
        );
        let nets = nets_of(&sheet(&body), "");
        assert_eq!(pins_of(&nets, "Net-(R1-Pad2)"), vec!["R1.2", "R2.1"]);
        assert_eq!(
            nets.notes["wire ends or pins in the middle of a wire with no junction"],
            1
        );
    }

    #[test]
    fn a_sheet_pin_joins_its_hierarchical_label_and_each_use_has_its_reference() {
        let used = |n: u32, y: i64| {
            format!(
                "$Sheet\nS 4000 {y} 500 300\nU S{n}\nF0 \"s{n}\" 50\nF1 \"c.sch\" 50\nF2 \"IN\" I L 4000 {y} 50\n$EndSheet\n"
            )
        };
        let root = sheet(&format!(
            "{}{}{}Wire Wire Line\n\t1000 850 4000 850\nWire Wire Line\n\t4000 850 4000 2000\n",
            comp("Device:R", "R1", 1000, 1000, UP),
            used(1, 850),
            used(2, 2000),
        ));
        let child = sheet(
            "$Comp\nL Device:R R2\nU 1 1 C1\nP 100 250\nAR Path=\"/S1/C1\" Ref=\"R2\" Part=\"1\"\nAR Path=\"/S2/C1\" Ref=\"R3\" Part=\"1\"\n\t1 100 250\n\t1 0 0 -1\n$EndComp\nText HLabel 100 100 0 50 Input ~ 0\nIN\n",
        );
        let nets = nets_of(&root, &child);
        assert_eq!(pins_of(&nets, "/s1/IN"), vec!["R1.1", "R2.1", "R3.1"]);
    }

    #[test]
    fn what_cannot_be_told_is_said() {
        let body = format!(
            "{}{}Text Label 0 0 0 50 ~ 0\nD[0..7]\n",
            comp("Lib:NOPE", "U1", 100, 100, UP),
            comp("Device:R", "R?", 1000, 1000, UP),
        );
        let nets = nets_of(&sheet(&body), "");
        assert!(nets.nets.is_empty());
        assert!(!nets.is_whole());
        assert_eq!(nets.findings.len(), 1);
        assert_eq!(nets.findings[0].code(), "PHOENIX-KICAD-008");
        assert_eq!(nets.notes["symbols that are not annotated"], 1);
        assert_eq!(nets.notes["symbols with unknown pins"], 1);
    }
}
