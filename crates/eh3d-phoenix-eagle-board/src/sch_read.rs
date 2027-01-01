// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/src/sch_read.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Reading an EAGLE schematic file into a schematic, and the signature that proves the round trip.
//!
//! Read: the symbols (with their pins and positions) and the device sets of every embedded library,
//! the parts, the sheets with their instances (the placement of each part), and the nets with their
//! pin references and wires. A device is linked to a footprint of the board by the name of its
//! package, through the map the caller gives. Sheets get the name `Sheet N` and the size of an A4
//! sheet, because the file does not keep them. Everything else is counted by element name in a
//! `PHOENIX-EAGLE-022` note.
//!
//! A module of a hierarchical design is read as a sheet that sheet symbols show: each `moduleinst`
//! becomes a sheet symbol with a pin for each port of the module, and the module has the ports
//! as ports of its sheet. The parts and the nets inside a module are not read; they are counted.
//!
//! A `bus` becomes a bus of its sheet for each of its vectors (`D[0..7]`, or the vectors of a name
//! with several, `A[0..3],B[0..3]`, or of a named one, `BUS:A[0..3]`), anchored where its first
//! wire starts and expanded to its members. A net of the sheet that has the name of a member and
//! an end on a wire of the bus becomes an entry of that bus at that end. What the model does not
//! have is counted: the wires and labels of the bus, the names in a bus that are not vectors and
//! the buses that cannot be expanded or have no wire.

use std::collections::{BTreeMap, BTreeSet};

use eh3d_diagnostic::{Diagnostic, Severity};
use eh3d_phoenix_board::Id;
use eh3d_phoenix_eagle::xml::{parse, Element};
use eh3d_phoenix_model::{Nm, Point, Udeg};
use eh3d_phoenix_schematic::{
    expand_spec, Bus, BusEntry, HierPin, NetPin, Part, Pin, PinKind, Placement, PortDir, Schematic,
    SchematicNet, Sheet, SheetBlock, SheetPort, Symbol, Wire,
};

use crate::codes::{self, NOT_READ, UNREADABLE};
use crate::limits::EagleLimits;
use crate::reader::{nm, note, point, rotation};

/// The size of the symbol of a module whose file gives none, in nanometres (20 mm).
const MODULE_SIZE_NM: i64 = 20_000_000;

/// A port of a module: where it is on the edge of the module symbol.
struct ModulePort {
    name: String,
    dir: PortDir,
    side: String,
    coord: i64,
}

/// A module of the file: the sheet that stands for it, the size of its symbol and its ports.
struct ModuleDef {
    sheet: Id,
    size: (i64, i64),
    ports: Vec<ModulePort>,
}

/// A schematic read from a file and what was not read.
#[derive(Debug, Clone)]
pub struct ReadSchematic {
    /// The schematic. Its name is empty: the file does not carry one.
    pub schematic: Schematic,
    /// Parts of the file that were not read.
    pub diagnostics: Vec<Diagnostic>,
}

/// Reads an EAGLE schematic file. The new objects get their ids from `new_id`; `footprints` maps
/// the name of a package to the id of the footprint of the board that it stands for.
/// The limits are the default ones, see [`EagleLimits`].
pub fn read_schematic(
    text: &str,
    footprints: &BTreeMap<String, Id>,
    new_id: &mut dyn FnMut() -> Id,
) -> Result<ReadSchematic, Diagnostic> {
    read_schematic_with_limits(text, footprints, new_id, &EagleLimits::default())
}

/// Like [`read_schematic`] with the limits given.
pub fn read_schematic_with_limits(
    text: &str,
    footprints: &BTreeMap<String, Id>,
    new_id: &mut dyn FnMut() -> Id,
    limits: &EagleLimits,
) -> Result<ReadSchematic, Diagnostic> {
    let unreadable = |why: &str| codes::diagnostic(UNREADABLE, Severity::Error, why);
    let xml = limits.xml_limits();
    let root = parse(text, &xml).map_err(|e| unreadable(&e.to_string()))?;
    if root.name != "eagle" {
        return Err(unreadable("the root element is not eagle"));
    }
    let element = root
        .child("drawing")
        .and_then(|d| d.child("schematic"))
        .ok_or_else(|| unreadable("there is no schematic in the drawing"))?;

    let mut s = Schematic::default();
    let mut notes: BTreeMap<String, usize> = BTreeMap::new();

    // every library of the file: a part says which one it comes from
    let mut libraries = Libraries::default();
    if let Some(list) = element.child("libraries") {
        for library in list.children_named("library") {
            libraries.read(library, &mut s, new_id);
        }
    }

    // parts
    let mut parts: BTreeMap<String, Id> = BTreeMap::new();
    // the pins of each part by gate and name, and the gate that gives the part its place
    let mut part_pins: PartPins = BTreeMap::new();
    let mut first_gates: BTreeMap<Id, String> = BTreeMap::new();
    let mut lost: Vec<String> = Vec::new();
    if let Some(list) = element.child("parts") {
        for part in list.children_named("part") {
            let refdes = part.attr("name").unwrap_or("").to_owned();
            let device = part.attr("device").unwrap_or("");
            let Some((symbol, pins, first_gate, package)) =
                libraries.symbol_of(part, device, &mut s, new_id)
            else {
                // a mechanical part has nothing to draw: that is not a part that was lost
                if libraries.has_no_gates(part) {
                    note("part without gates", &mut notes);
                } else {
                    lost.push(refdes);
                }
                continue;
            };
            let footprint = package.and_then(|name| footprints.get(&name)).copied();
            let id = new_id();
            s.parts.insert(
                id,
                Part {
                    refdes: refdes.clone(),
                    value: part.attr("value").unwrap_or("").to_owned(),
                    symbol,
                    footprint,
                    placement: None,
                },
            );
            part_pins.insert(id, pins);
            first_gates.insert(id, first_gate);
            parts.insert(refdes, id);
        }
    }

    // modules
    let mut modules: BTreeMap<String, ModuleDef> = BTreeMap::new();
    if let Some(list) = element.child("modules") {
        for module in list.children_named("module") {
            read_module(module, &mut s, &mut modules, new_id, &mut notes);
        }
    }

    // sheets
    let mut nets: BTreeMap<String, Id> = BTreeMap::new();
    let mut net_wires: Vec<(String, Vec<(Point, Point)>)> = Vec::new();
    let mut bus_budget = limits.max_bus_checks;
    if let Some(list) = element.child("sheets") {
        for (index, sheet) in list.children_named("sheet").enumerate() {
            let sheet_id = new_id();
            s.sheets.insert(
                sheet_id,
                Sheet {
                    name: format!("Sheet {}", index + 1),
                    width: Nm::new(297_000_000).expect("in range"),
                    height: Nm::new(210_000_000).expect("in range"),
                },
            );
            if let Some(list) = sheet.child("instances") {
                for instance in list.children_named("instance") {
                    let placed = instance
                        .attr("part")
                        .and_then(|p| parts.get(p))
                        .zip(point(instance, "x", "y"));
                    match placed {
                        Some((part, at)) => {
                            let (rot, mirrored) = rotation(instance);
                            // a mirrored symbol is not modelled: the angle of the file is kept
                            let rot = match Udeg::new(-rot.get()) {
                                Ok(back) if mirrored => back.normalised(),
                                _ => rot,
                            };
                            if mirrored {
                                note("mirrored instance", &mut notes);
                            }
                            // the first gate of a part gives it its place
                            let first =
                                instance.attr("gate") == first_gates.get(part).map(String::as_str);
                            if let Some(p) = s.parts.get_mut(part) {
                                if first || p.placement.is_none() {
                                    p.placement = Some(Placement {
                                        sheet: sheet_id,
                                        at,
                                        rotation: rot,
                                    });
                                }
                            }
                        }
                        None => note("instance", &mut notes),
                    }
                }
            }
            if let Some(list) = sheet.child("moduleinsts") {
                for inst in list.children_named("moduleinst") {
                    add_module_symbol(inst, sheet_id, &modules, &mut s, new_id, &mut notes);
                }
            }
            net_wires.clear();
            if let Some(list) = sheet.child("nets") {
                for net in list.children_named("net") {
                    let name = net.attr("name").unwrap_or("").to_owned();
                    net_wires.push((name.clone(), wires_of(net)));
                    let net_id = *nets.entry(name.clone()).or_insert_with(|| {
                        let id = new_id();
                        s.nets.insert(
                            id,
                            SchematicNet {
                                name,
                                pins: Vec::new(),
                            },
                        );
                        id
                    });
                    for segment in net.children_named("segment") {
                        read_segment(
                            segment, sheet_id, net_id, &parts, &part_pins, &mut s, new_id,
                            &mut notes,
                        );
                    }
                }
            }
            if let Some(list) = sheet.child("busses") {
                for bus in list.children_named("bus") {
                    read_bus(
                        bus,
                        sheet_id,
                        &net_wires,
                        &mut bus_budget,
                        &mut s,
                        new_id,
                        &mut notes,
                    );
                }
            }
        }
    }
    for net in s.nets.values_mut() {
        net.pins.sort();
        net.pins.dedup();
    }
    for sheet in element
        .child("sheets")
        .map(|l| l.children_named("sheet"))
        .into_iter()
        .flatten()
    {
        let count = sheet.child("plain").map_or(0, |e| e.children.len());
        for _ in 0..count {
            note("plain", &mut notes);
        }
    }
    let mut diagnostics: Vec<Diagnostic> = lost
        .iter()
        .map(|refdes| {
            codes::diagnostic(
                NOT_READ,
                Severity::Error,
                &format!("part {refdes}: its device set is not in the libraries of the file, the part is left out"),
            )
        })
        .collect();
    diagnostics.extend(notes.iter().map(|(name, count)| {
        codes::diagnostic(
            NOT_READ,
            Severity::Info,
            &format!("{count} {name} element(s)"),
        )
    }));
    Ok(ReadSchematic {
        schematic: s,
        diagnostics,
    })
}

/// The pins of each part by gate and pin name.
type PartPins = BTreeMap<Id, BTreeMap<(String, String), Id>>;

struct PinDef {
    name: String,
    at: Option<Point>,
    kind: Option<PinKind>,
}

struct SymbolDef {
    id: Id,
    pins: Vec<(Id, PinDef)>,
}

struct Device {
    package: String,
    /// The pad of each pin of each gate (`connect`).
    pads: BTreeMap<(String, String), String>,
}

struct DeviceSet {
    /// The gates in the order of the file: name and symbol.
    gates: Vec<(String, String)>,
    devices: BTreeMap<String, Device>,
}

/// The key of a library: its name and, for a managed one, its urn.
type LibKey = (String, String);

/// A symbol made for a device and its pins by gate and name.
type Variant = (Id, BTreeMap<(String, String), Id>);

#[derive(Default)]
struct Libraries {
    symbols: BTreeMap<(LibKey, String), SymbolDef>,
    sets: BTreeMap<(LibKey, String), DeviceSet>,
    /// The symbols made for a device whose pads are not the pin names, or with several gates.
    variants: BTreeMap<(LibKey, String, String), Variant>,
}

/// The symbol of a part, its pins by gate and name, its first gate and the name of its package.
type Found = (Id, BTreeMap<(String, String), Id>, String, Option<String>);

impl Libraries {
    fn read(&mut self, library: &Element, s: &mut Schematic, new_id: &mut dyn FnMut() -> Id) {
        let key: LibKey = (
            library.attr("name").unwrap_or("").to_owned(),
            library.attr("urn").unwrap_or("").to_owned(),
        );
        if let Some(list) = library.child("symbols") {
            for symbol in list.children_named("symbol") {
                let name = symbol.attr("name").unwrap_or("").to_owned();
                let mut pins = BTreeMap::new();
                let mut defs = Vec::new();
                for pin in symbol.children_named("pin") {
                    let def = PinDef {
                        name: pin.attr("name").unwrap_or("").to_owned(),
                        at: point(pin, "x", "y"),
                        kind: pin.attr("direction").and_then(pin_kind),
                    };
                    let id = new_id();
                    if let Some(kind) = def.kind {
                        s.pin_kinds.insert(id, kind);
                    }
                    pins.insert(
                        id,
                        Pin {
                            number: def.name.clone(),
                            at: def.at,
                        },
                    );
                    defs.push((id, def));
                }
                let id = new_id();
                s.symbols.insert(
                    id,
                    Symbol {
                        name: name.clone(),
                        pins,
                    },
                );
                self.symbols
                    .insert((key.clone(), name), SymbolDef { id, pins: defs });
            }
        }
        if let Some(list) = library.child("devicesets") {
            for set in list.children_named("deviceset") {
                let name = set.attr("name").unwrap_or("").to_owned();
                let gates = set
                    .child("gates")
                    .map(|g| {
                        g.children_named("gate")
                            .map(|g| {
                                (
                                    g.attr("name").unwrap_or("").to_owned(),
                                    g.attr("symbol").unwrap_or("").to_owned(),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let mut devices = BTreeMap::new();
                if let Some(list) = set.child("devices") {
                    for device in list.children_named("device") {
                        let mut pads = BTreeMap::new();
                        if let Some(connects) = device.child("connects") {
                            for c in connects.children_named("connect") {
                                // several pads of one pin: the first names it
                                let Some(pad) =
                                    c.attr("pad").and_then(|p| p.split_whitespace().next())
                                else {
                                    continue;
                                };
                                pads.insert(
                                    (
                                        c.attr("gate").unwrap_or("").to_owned(),
                                        c.attr("pin").unwrap_or("").to_owned(),
                                    ),
                                    pad.to_owned(),
                                );
                            }
                        }
                        devices.insert(
                            device.attr("name").unwrap_or("").to_owned(),
                            Device {
                                package: device.attr("package").unwrap_or("").to_owned(),
                                pads,
                            },
                        );
                    }
                }
                self.sets
                    .insert((key.clone(), name), DeviceSet { gates, devices });
            }
        }
    }

    /// The library that `part` names; a file that does not say the urn is matched by name.
    fn key_of(&self, part: &Element, set: &str) -> Option<LibKey> {
        let name = part.attr("library").unwrap_or("");
        let exact = (
            name.to_owned(),
            part.attr("library_urn").unwrap_or("").to_owned(),
        );
        if self.sets.contains_key(&(exact.clone(), set.to_owned())) {
            return Some(exact);
        }
        self.sets
            .keys()
            .find(|((n, _), s)| n == name && s == set)
            .map(|(key, _)| key.clone())
    }

    /// Whether the device set of `part` is in the libraries and has no gate at all.
    fn has_no_gates(&self, part: &Element) -> bool {
        let set = part.attr("deviceset").unwrap_or("");
        self.key_of(part, set)
            .and_then(|key| self.sets.get(&(key, set.to_owned())))
            .is_some_and(|s| s.gates.is_empty())
    }

    fn symbol_of(
        &mut self,
        part: &Element,
        device: &str,
        s: &mut Schematic,
        new_id: &mut dyn FnMut() -> Id,
    ) -> Option<Found> {
        let set_name = part.attr("deviceset").unwrap_or("");
        let key = self.key_of(part, set_name)?;
        let set = self.sets.get(&(key.clone(), set_name.to_owned()))?;
        let gates: Vec<(&str, &SymbolDef)> = set
            .gates
            .iter()
            .filter_map(|(gate, symbol)| {
                let def = self.symbols.get(&(key.clone(), symbol.clone()))?;
                Some((gate.as_str(), def))
            })
            .collect();
        let (first_gate, first) = *gates.first()?;
        let device_of = set.devices.get(device);
        let package = device_of.map(|d| d.package.clone());
        let pad = |gate: &str, pin: &str| {
            device_of.and_then(|d| d.pads.get(&(gate.to_owned(), pin.to_owned())))
        };
        let single = gates.len() == 1;
        if single
            && first
                .pins
                .iter()
                .all(|(_, p)| pad(first_gate, &p.name).is_none_or(|n| *n == p.name))
        {
            let pins = first
                .pins
                .iter()
                .map(|(id, p)| ((first_gate.to_owned(), p.name.clone()), *id))
                .collect();
            return Some((first.id, pins, first_gate.to_owned(), package));
        }
        let variant = (key.clone(), set_name.to_owned(), device.to_owned());
        if let Some((id, pins)) = self.variants.get(&variant) {
            return Some((*id, pins.clone(), first_gate.to_owned(), package));
        }
        let mut symbol_pins = BTreeMap::new();
        let mut by_name = BTreeMap::new();
        for (gate, def) in &gates {
            for (_, p) in &def.pins {
                // the number is the pad of the pin; without one, the gate tells pins apart
                let number = match pad(gate, &p.name) {
                    Some(pad) => pad.clone(),
                    None if single => p.name.clone(),
                    None => format!("{gate}.{}", p.name),
                };
                let id = new_id();
                if let Some(kind) = p.kind {
                    s.pin_kinds.insert(id, kind);
                }
                // the gates of a part are drawn apart, and the model places a part once
                let at = if single { p.at } else { None };
                symbol_pins.insert(id, Pin { number, at });
                by_name.insert(((*gate).to_owned(), p.name.clone()), id);
            }
        }
        let name = if single {
            set.gates[0].1.clone()
        } else {
            set_name.to_owned()
        };
        let id = new_id();
        s.symbols.insert(
            id,
            Symbol {
                name,
                pins: symbol_pins,
            },
        );
        let first_gate = first_gate.to_owned();
        self.variants.insert(variant, (id, by_name.clone()));
        Some((id, by_name, first_gate, package))
    }
}

/// The wires of the segments of a net or a bus, as pairs of end points.
fn wires_of(element: &Element) -> Vec<(Point, Point)> {
    let mut out = Vec::new();
    for segment in element.children_named("segment") {
        for wire in segment.children_named("wire") {
            if let (Some(a), Some(b)) = (point(wire, "x1", "y1"), point(wire, "x2", "y2")) {
                out.push((a, b));
            }
        }
    }
    out
}

/// Whether `p` lies on the straight piece from `a` to `b`, ends included.
fn on_piece(p: Point, a: Point, b: Point) -> bool {
    let (px, py) = (i128::from(p.x_nm.get()), i128::from(p.y_nm.get()));
    let (ax, ay) = (i128::from(a.x_nm.get()), i128::from(a.y_nm.get()));
    let (bx, by) = (i128::from(b.x_nm.get()), i128::from(b.y_nm.get()));
    let cross = (bx - ax) * (py - ay) - (by - ay) * (px - ax);
    cross == 0 && px >= ax.min(bx) && px <= ax.max(bx) && py >= ay.min(by) && py <= ay.max(by)
}

/// The line of a bus from its anchor: the far end of each wire in turn, following the wires that
/// meet end to end (a wire that starts where the last one ended, either way round), and how many
/// wires are not on that line (branches and pieces that touch nothing).
fn chain_path(wires: &[(Point, Point)], anchor: Point) -> (Vec<Point>, usize) {
    let mut used = vec![false; wires.len()];
    let mut path = Vec::new();
    let mut here = anchor;
    while let Some((i, far)) = wires.iter().enumerate().find_map(|(i, (a, b))| {
        if used[i] {
            None
        } else if *a == here {
            Some((i, *b))
        } else if *b == here {
            Some((i, *a))
        } else {
            None
        }
    }) {
        used[i] = true;
        if far == here {
            continue;
        }
        path.push(far);
        here = far;
    }
    (path, used.iter().filter(|u| !**u).count())
}

/// Reads a `bus` of a sheet: a bus of the model for each vector in its name, and an entry for each
/// net of the sheet with the name of a member that ends on a wire of the bus.
fn read_bus(
    bus: &Element,
    sheet: Id,
    net_wires: &[(String, Vec<(Point, Point)>)],
    budget: &mut u64,
    s: &mut Schematic,
    new_id: &mut dyn FnMut() -> Id,
    notes: &mut BTreeMap<String, usize>,
) {
    let wires = wires_of(bus);
    for segment in bus.children_named("segment") {
        for item in &segment.children {
            match item.name.as_str() {
                "wire" => note("bus wire", notes),
                "label" => note("bus label", notes),
                other => note(other, notes),
            }
        }
    }
    let Some(anchor) = wires.first().map(|(a, _)| *a) else {
        note("bus without a wire", notes);
        return;
    };
    let (path, off_line) = chain_path(&wires, anchor);
    if off_line > 0 {
        *notes
            .entry("bus wire off the line of its anchor".to_owned())
            .or_insert(0) += off_line;
    }
    // a name with a colon names the bus itself; the members follow it
    let full = bus.attr("name").unwrap_or("");
    let list = full.split_once(':').map_or(full, |(_, rest)| rest);
    let none = BTreeMap::new();
    for text in list.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if !text.contains('[') {
            note("bus name that is not a vector", notes);
            continue;
        }
        let Ok(members) = expand_spec(text, &none) else {
            note("bus name that cannot be expanded", notes);
            continue;
        };
        let id = new_id();
        s.bus_join = Some(eh3d_phoenix_schematic::BusJoin::Name);
        s.buses.insert(
            id,
            Bus {
                sheet,
                at: anchor,
                spec: text.to_owned(),
                path: path.clone(),
            },
        );
        let member_set: BTreeSet<&str> = members.iter().map(String::as_str).collect();
        for (name, ends) in net_wires {
            if !member_set.contains(name.as_str()) {
                continue;
            }
            let cost = (ends.len() as u64)
                .saturating_mul(2)
                .saturating_mul(wires.len() as u64);
            if cost > *budget {
                *budget = 0;
                note("bus entry (over max_bus_checks)", notes);
                continue;
            }
            *budget -= cost;
            let end = ends
                .iter()
                .flat_map(|(a, b)| [*a, *b])
                .find(|p| wires.iter().any(|(a, b)| on_piece(*p, *a, *b)));
            if let Some(at) = end {
                s.bus_entries.insert(
                    new_id(),
                    BusEntry {
                        bus: id,
                        at,
                        member: name.clone(),
                    },
                );
            }
        }
    }
}

/// The direction of a port of a module (`in`, `out`, `io`, anything else is passive).
fn port_dir(direction: &str) -> PortDir {
    match direction {
        "in" => PortDir::Input,
        "out" => PortDir::Output,
        "io" => PortDir::Bidirectional,
        _ => PortDir::Passive,
    }
}

/// Where a port is on a module symbol whose lower left corner is `origin`: on the edge it names,
/// `coord` along it.
fn port_at(origin: Point, size: (i64, i64), side: &str, coord: i64) -> Option<Point> {
    let (x, y) = (origin.x_nm.get(), origin.y_nm.get());
    let (px, py) = match side {
        "left" => (x, y.checked_add(coord)?),
        "right" => (x.checked_add(size.0)?, y.checked_add(coord)?),
        "top" => (x.checked_add(coord)?, y.checked_add(size.1)?),
        _ => (x.checked_add(coord)?, y),
    };
    Point::from_nm(px, py).ok()
}

/// Reads a module as a sheet with the ports of the module as its ports.
fn read_module(
    module: &Element,
    s: &mut Schematic,
    modules: &mut BTreeMap<String, ModuleDef>,
    new_id: &mut dyn FnMut() -> Id,
    notes: &mut BTreeMap<String, usize>,
) {
    let name = module.attr("name").unwrap_or("").to_owned();
    if name.is_empty() || modules.contains_key(&name) {
        note("module", notes);
        return;
    }
    if module.child("parts").is_some() || module.child("sheets").is_some() {
        note("module contents", notes);
    }
    let size = point(module, "dx", "dy").map_or((MODULE_SIZE_NM, MODULE_SIZE_NM), |p| {
        (p.x_nm.get().abs().max(1), p.y_nm.get().abs().max(1))
    });
    let sheet = new_id();
    s.sheets.insert(
        sheet,
        Sheet {
            name: name.clone(),
            width: Nm::new(297_000_000).expect("in range"),
            height: Nm::new(210_000_000).expect("in range"),
        },
    );
    let mut ports = Vec::new();
    if let Some(list) = module.child("ports") {
        for port in list.children_named("port") {
            let port_name = port.attr("name").unwrap_or("").to_owned();
            if port_name.is_empty() {
                note("port", notes);
                continue;
            }
            ports.push(ModulePort {
                name: port_name,
                dir: port_dir(port.attr("direction").unwrap_or("")),
                side: port.attr("side").unwrap_or("").to_owned(),
                coord: nm(port, "coord").map_or(0, |n| n.get()),
            });
        }
    }
    let origin = Point::from_nm(0, 0).expect("in range");
    for port in &ports {
        if s.sheet_ports
            .values()
            .any(|p| p.sheet == sheet && p.name == port.name)
        {
            note("port", notes);
            continue;
        }
        if let Some(at) = port_at(origin, size, &port.side, port.coord) {
            s.sheet_ports.insert(
                new_id(),
                SheetPort {
                    sheet,
                    name: port.name.clone(),
                    dir: port.dir,
                    at,
                },
            );
        }
    }
    modules.insert(name, ModuleDef { sheet, size, ports });
}

/// Draws the sheet symbol of a `moduleinst`: a block on the sheet that shows the sheet of the
/// module, with one pin for each port of the module.
fn add_module_symbol(
    inst: &Element,
    sheet: Id,
    modules: &BTreeMap<String, ModuleDef>,
    s: &mut Schematic,
    new_id: &mut dyn FnMut() -> Id,
    notes: &mut BTreeMap<String, usize>,
) {
    let found = inst
        .attr("module")
        .and_then(|m| modules.get(m))
        .zip(point(inst, "x", "y"));
    let Some((def, at)) = found else {
        note("moduleinst", notes);
        return;
    };
    let (Ok(width), Ok(height)) = (Nm::new(def.size.0), Nm::new(def.size.1)) else {
        note("moduleinst", notes);
        return;
    };
    let base = inst.attr("name").unwrap_or("").trim().replace('/', "_");
    let base = if base.is_empty() {
        "M".to_owned()
    } else {
        base
    };
    let mut name = base.clone();
    let mut n = 1usize;
    while s
        .sheet_blocks
        .values()
        .any(|b| b.sheet == sheet && b.name == name)
    {
        n += 1;
        name = format!("{base}_{n}");
    }
    let block = new_id();
    s.sheet_blocks.insert(
        block,
        SheetBlock {
            sheet,
            child: def.sheet,
            name,
            at,
            width,
            height,
        },
    );
    for port in &def.ports {
        if let Some(pin_at) = port_at(at, def.size, &port.side, port.coord) {
            s.hier_pins.insert(
                new_id(),
                HierPin {
                    block,
                    name: port.name.clone(),
                    dir: port.dir,
                    at: pin_at,
                },
            );
        }
    }
}

/// The electrical type of a pin from the `direction` of an EAGLE pin (`in`, `out`, `io`, `pas`,
/// `pwr`, `sup`, `oc`, `hiz`, `nc`); `None` for a direction this reader does not know.
fn pin_kind(direction: &str) -> Option<PinKind> {
    match direction {
        "in" => Some(PinKind::Input),
        "out" => Some(PinKind::Output),
        "io" => Some(PinKind::Bidirectional),
        "pas" => Some(PinKind::Passive),
        "pwr" => Some(PinKind::PowerIn),
        "sup" => Some(PinKind::PowerOut),
        "oc" => Some(PinKind::OpenCollector),
        "hiz" => Some(PinKind::TriState),
        "nc" => Some(PinKind::NotConnected),
        _ => None,
    }
}

/// Ends the run of wire pieces: two or more points make a wire.
fn flush_run(run: &mut Vec<Point>, sheet: Id, s: &mut Schematic, new_id: &mut dyn FnMut() -> Id) {
    if run.len() >= 2 {
        s.wires.insert(
            new_id(),
            Wire {
                sheet,
                path: std::mem::take(run),
            },
        );
    }
    run.clear();
}

#[allow(clippy::too_many_arguments)]
fn read_segment(
    segment: &Element,
    sheet: Id,
    net: Id,
    parts: &BTreeMap<String, Id>,
    part_pins: &PartPins,
    s: &mut Schematic,
    new_id: &mut dyn FnMut() -> Id,
    notes: &mut BTreeMap<String, usize>,
) {
    let mut run: Vec<Point> = Vec::new();
    for item in &segment.children {
        match item.name.as_str() {
            "pinref" => {
                let found = item
                    .attr("part")
                    .and_then(|p| parts.get(p))
                    .and_then(|pid| {
                        let pins = part_pins.get(pid)?;
                        let name = item.attr("pin")?;
                        let gate = item.attr("gate").unwrap_or("");
                        let pin = pins.get(&(gate.to_owned(), name.to_owned())).or_else(|| {
                            // a gate that is not named: the pin, when only one has that name
                            let mut named = pins.iter().filter(|((_, n), _)| n == name);
                            let only = named.next()?;
                            named.next().is_none().then_some(only.1)
                        })?;
                        Some(NetPin {
                            part: *pid,
                            pin: *pin,
                        })
                    });
                match found {
                    Some(pin) => {
                        if let Some(n) = s.nets.get_mut(&net) {
                            n.pins.push(pin);
                        }
                    }
                    None => note("pinref", notes),
                }
            }
            "wire" => {
                let (Some(a), Some(b)) = (point(item, "x1", "y1"), point(item, "x2", "y2")) else {
                    note("wire", notes);
                    continue;
                };
                if run.last() != Some(&a) {
                    flush_run(&mut run, sheet, s, new_id);
                    run.push(a);
                }
                run.push(b);
            }
            other => note(other, notes),
        }
    }
    flush_run(&mut run, sheet, s, new_id);
}

/// A description of a schematic without ids: sorted lines for the symbols, parts, nets and wire
/// pieces. Sheets appear by their order. The names and sizes of sheets and the grouping of wire
/// pieces into wires do not appear, because the file does not keep them.
pub fn schematic_signature(s: &Schematic) -> Vec<String> {
    let pt = |p: Point| format!("{},{}", p.x_nm.get(), p.y_nm.get());
    let sheet_index = |id: &Id| {
        s.sheets
            .keys()
            .position(|k| k == id)
            .map_or(-1, |i| i as i64)
    };
    let mut lines = Vec::new();
    for symbol in s.symbols.values() {
        for pin in symbol.pins.values() {
            lines.push(format!(
                "symbol {} pin {} at {}",
                symbol.name,
                pin.number,
                pin.at.map_or("none".to_owned(), pt)
            ));
        }
    }
    for part in s.parts.values() {
        let symbol = s.symbols.get(&part.symbol).map_or("?", |x| x.name.as_str());
        let placed = part.placement.map_or("unplaced".to_owned(), |p| {
            format!(
                "sheet {} at {} rot {}",
                sheet_index(&p.sheet),
                pt(p.at),
                p.rotation.normalised().get()
            )
        });
        lines.push(format!(
            "part {} value {} symbol {} footprint {} {}",
            part.refdes,
            part.value,
            symbol,
            part.footprint.map_or("none".to_owned(), |f| f.to_string()),
            placed
        ));
    }
    for net in s.nets.values() {
        let mut pins: Vec<String> = net
            .pins
            .iter()
            .filter_map(|p| {
                let part = s.parts.get(&p.part)?;
                Some(format!("{}.{}", part.refdes, s.pin_number(*p)?))
            })
            .collect();
        pins.sort();
        lines.push(format!("net {} pins {}", net.name, pins.join(",")));
    }
    for wire in s.wires.values() {
        for w in wire.path.windows(2) {
            lines.push(format!(
                "wire sheet {} {} {}",
                sheet_index(&wire.sheet),
                pt(w[0]),
                pt(w[1])
            ));
        }
    }
    lines.sort();
    lines
}

#[cfg(test)]
mod direction_tests {
    use super::*;
    use eh3d_phoenix_model::ObjectId;

    #[test]
    fn a_module_and_its_instances_become_a_sheet_and_sheet_symbols() {
        let text = r#"<eagle version="9.6.2"><drawing><schematic>
            <modules>
              <module name="FILTER" dx="20" dy="10">
                <ports>
                  <port name="IN" side="left" coord="5" direction="in"/>
                  <port name="OUT" side="right" coord="5" direction="out"/>
                </ports>
                <parts/>
                <sheets><sheet/></sheets>
              </module>
            </modules>
            <sheets><sheet>
              <moduleinsts>
                <moduleinst name="F1" module="FILTER" x="30" y="40"/>
                <moduleinst name="F2" module="FILTER" x="70" y="40"/>
                <moduleinst name="F3" module="MISSING" x="0" y="0"/>
              </moduleinsts>
            </sheet></sheets></schematic></drawing></eagle>"#;
        let mut n: u16 = 0;
        let mut new_id = || {
            n += 1;
            ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
        };
        let read = read_schematic(text, &BTreeMap::new(), &mut new_id).unwrap();
        let s = read.schematic;
        // the module is a sheet next to the one sheet of the file
        assert_eq!(s.sheets.len(), 2);
        let module = s.sheets.iter().find(|(_, x)| x.name == "FILTER").unwrap().0;
        assert_eq!(s.sheet_ports.len(), 2);
        assert!(s.sheet_ports.values().all(|p| p.sheet == *module));
        // two symbols show it, with a pin for each port at the edge of the symbol
        assert_eq!(s.sheet_blocks.len(), 2);
        let mut names: Vec<&str> = s.sheet_blocks.values().map(|b| b.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, vec!["F1", "F2"]);
        assert!(s.sheet_blocks.values().all(|b| b.child == *module));
        assert_eq!(s.hier_pins.len(), 4);
        let (f1, block) = s.sheet_blocks.iter().find(|(_, b)| b.name == "F1").unwrap();
        let out = s
            .hier_pins
            .values()
            .find(|p| p.block == *f1 && p.name == "OUT")
            .unwrap();
        assert_eq!(
            (out.at.x_nm.get(), out.at.y_nm.get()),
            (50_000_000, 45_000_000)
        );
        assert_eq!(out.dir, PortDir::Output);
        assert_eq!(block.width.get(), 20_000_000);
        // the instance of a module the file does not define, and what is inside a module, are counted
        let counted: Vec<&str> = read
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect();
        assert!(
            counted.iter().any(|m| m.contains("moduleinst")),
            "{counted:?}"
        );
        assert!(
            counted.iter().any(|m| m.contains("module contents")),
            "{counted:?}"
        );
        // the checks of the hierarchy find nothing wrong with what was read
        let problems = s.hier_problems(&eh3d_phoenix_schematic::HierConfig::default());
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn the_direction_of_an_eagle_pin_becomes_its_electrical_type() {
        let text = r#"<eagle version="9.6.2"><drawing><schematic><libraries><library name="l"><symbols>
            <symbol name="S">
              <pin name="1" x="0" y="0" direction="in"/>
              <pin name="2" x="0" y="0" direction="pwr"/>
              <pin name="3" direction="nc"/>
              <pin name="4" direction="sup"/>
              <pin name="5" direction="weird"/>
              <pin name="6"/>
              <pin name="7" direction="oc"/>
              <pin name="8" direction="hiz"/>
              <pin name="9" direction="io"/>
              <pin name="10" direction="out"/>
              <pin name="11" direction="pas"/>
            </symbol></symbols></library></libraries></schematic></drawing></eagle>"#;
        let mut n: u16 = 0;
        let mut new_id = || {
            n += 1;
            ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
        };
        let read = read_schematic(text, &BTreeMap::new(), &mut new_id).unwrap();
        let s = read.schematic;
        let symbol = s.symbols.values().next().unwrap();
        let mut kinds: Vec<(String, PinKind)> = symbol
            .pins
            .iter()
            .filter_map(|(id, pin)| Some((pin.number.clone(), *s.pin_kinds.get(id)?)))
            .collect();
        kinds.sort();
        assert_eq!(
            kinds,
            [
                ("1".to_owned(), PinKind::Input),
                ("10".to_owned(), PinKind::Output),
                ("11".to_owned(), PinKind::Passive),
                ("2".to_owned(), PinKind::PowerIn),
                ("3".to_owned(), PinKind::NotConnected),
                ("4".to_owned(), PinKind::PowerOut),
                ("7".to_owned(), PinKind::OpenCollector),
                ("8".to_owned(), PinKind::TriState),
                ("9".to_owned(), PinKind::Bidirectional),
            ]
        );
        // a pin with an unknown direction or none has no type, and nothing else is invented
        assert_eq!(symbol.pins.len(), 11);
        assert_eq!(s.pin_kinds.len(), 9);
    }

    const BUS_FILE: &str = r#"<eagle version="9.6.2"><drawing><schematic><sheets><sheet>
        <busses>
          <bus name="D[0..3],CLK"><segment>
            <wire x1="0" y1="0" x2="0" y2="20" width="0.762" layer="92"/>
            <label x="0" y="21" size="1.778" layer="95"/>
          </segment></bus>
          <bus name="X:A[0..1]"><segment>
            <wire x1="50" y1="0" x2="50" y2="10" width="0.762" layer="92"/>
          </segment></bus>
          <bus name="[0..3]"><segment>
            <wire x1="80" y1="0" x2="80" y2="1" width="0.762" layer="92"/>
          </segment></bus>
          <bus name="EMPTY[0..1]"><segment/></bus>
        </busses>
        <nets>
          <net name="D1" class="0"><segment>
            <wire x1="0" y1="5" x2="10" y2="5" width="0.1524" layer="91"/>
          </segment></net>
          <net name="D2" class="0"><segment>
            <wire x1="10" y1="10" x2="0" y2="10" width="0.1524" layer="91"/>
          </segment></net>
          <net name="D7" class="0"><segment>
            <wire x1="0" y1="15" x2="10" y2="15" width="0.1524" layer="91"/>
          </segment></net>
          <net name="D3" class="0"><segment>
            <wire x1="3" y1="5" x2="10" y2="6" width="0.1524" layer="91"/>
          </segment></net>
          <net name="A0" class="0"><segment>
            <wire x1="50" y1="2" x2="60" y2="2" width="0.1524" layer="91"/>
          </segment></net>
        </nets>
        </sheet></sheets></schematic></drawing></eagle>"#;

    fn read_buses() -> ReadSchematic {
        let mut n: u16 = 0;
        let mut new_id = || {
            n += 1;
            ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
        };
        read_schematic(BUS_FILE, &BTreeMap::new(), &mut new_id).unwrap()
    }

    #[test]
    fn the_vectors_of_a_bus_become_buses_with_their_members_and_the_nets_that_end_on_them_entries()
    {
        let read = read_buses();
        let s = &read.schematic;
        let mut specs: Vec<&str> = s.buses.values().map(|b| b.spec.as_str()).collect();
        specs.sort_unstable();
        assert_eq!(specs, ["A[0..1]", "D[0..3]"]);
        let d = *s.buses.iter().find(|(_, b)| b.spec == "D[0..3]").unwrap().0;
        assert_eq!(s.bus_member_names(d).unwrap(), ["D0", "D1", "D2", "D3"]);
        // the anchor is where the first wire starts: (0, 0) and (50, 0) in millimetres
        let anchor = s.buses[&d].at;
        assert_eq!((anchor.x_nm.get(), anchor.y_nm.get()), (0, 0));
        // the line of the bus follows its wire: one more point, where the wire ends
        let line = |bus: &Bus| -> Vec<(i64, i64)> {
            bus.path
                .iter()
                .map(|p| (p.x_nm.get(), p.y_nm.get()))
                .collect()
        };
        assert_eq!(line(&s.buses[&d]), [(0, 20_000_000)]);
        let a = s.buses.values().find(|b| b.spec == "A[0..1]").unwrap();
        assert_eq!(line(a), [(50_000_000, 10_000_000)]);
        assert_eq!(s.bus_join, Some(eh3d_phoenix_schematic::BusJoin::Name));
        // D1 ends on the bus at its first end, D2 at its second end; D3 and D7 do not touch it
        // (D7 is not a member in any case) and A0 ends on the second bus
        let mut entries: Vec<(String, i64, i64)> = s
            .bus_entries
            .values()
            .map(|e| (e.member.clone(), e.at.x_nm.get(), e.at.y_nm.get()))
            .collect();
        entries.sort();
        assert_eq!(
            entries,
            [
                ("A0".to_owned(), 50_000_000, 2_000_000),
                ("D1".to_owned(), 0, 5_000_000),
                ("D2".to_owned(), 0, 10_000_000),
            ]
        );
        assert!(s.bus_entries.values().all(|e| s.buses.contains_key(&e.bus)));
        // the nets stay what they were
        assert_eq!(s.nets.len(), 5);
    }

    #[test]
    fn the_line_of_a_bus_follows_wires_that_meet_either_way_round_and_leaves_branches_out() {
        let at = |x: i64, y: i64| Point::from_nm(x * 1_000_000, y * 1_000_000).unwrap();
        let wires = [
            (at(0, 0), at(0, 10)),
            (at(20, 10), at(0, 10)), // drawn the other way round
            (at(20, 10), at(20, 30)),
            (at(5, 5), at(6, 6)), // touches nothing
        ];
        let (path, off) = chain_path(&wires, at(0, 0));
        assert_eq!(path, [at(0, 10), at(20, 10), at(20, 30)]);
        assert_eq!(off, 1);
        // a wire of no length does not loop
        let (path, off) = chain_path(&[(at(1, 1), at(1, 1))], at(1, 1));
        assert!(path.is_empty());
        assert_eq!(off, 0);
    }

    fn entries_with(limits: &EagleLimits) -> (Vec<String>, Vec<String>) {
        let mut n: u16 = 0;
        let mut new_id = || {
            n += 1;
            ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
        };
        let read =
            read_schematic_with_limits(BUS_FILE, &BTreeMap::new(), &mut new_id, limits).unwrap();
        let mut members: Vec<String> = read
            .schematic
            .bus_entries
            .values()
            .map(|e| e.member.clone())
            .collect();
        members.sort();
        let messages = read.diagnostics.into_iter().map(|d| d.message).collect();
        (members, messages)
    }

    #[test]
    fn bus_entries_over_the_check_budget_are_counted_and_not_read() {
        // the bus D[0..3] has one wire; D1, D2 and D3 are members and each has one wire with two
        // ends, so each costs 2 * 1 * 1 = 2 tests: 6 in all; A0 on the second bus costs 2 more
        let limits = |max_bus_checks| EagleLimits {
            max_bus_checks,
            ..EagleLimits::default()
        };
        let (members, _) = entries_with(&limits(8));
        assert_eq!(members, ["A0", "D1", "D2"]);
        let (members, messages) = entries_with(&limits(7));
        assert_eq!(members, ["D1", "D2"]);
        assert!(messages
            .iter()
            .any(|m| m.contains("1 bus entry (over max_bus_checks) element(s)")));
        // 3 tests: D1 is read (2), D2, D3 and A0 are left over
        let (members, messages) = entries_with(&limits(3));
        assert_eq!(members, ["D1"]);
        assert!(messages
            .iter()
            .any(|m| m.contains("3 bus entry (over max_bus_checks) element(s)")));
    }

    #[test]
    fn what_a_bus_cannot_say_is_counted_and_nothing_is_dropped_silently() {
        let read = read_buses();
        let messages: Vec<&str> = read
            .diagnostics
            .iter()
            .map(|d| d.message.as_str())
            .collect();
        for expected in [
            "3 bus wire element(s)",
            "1 bus label element(s)",
            "1 bus name that is not a vector element(s)",
            "1 bus name that cannot be expanded element(s)",
            "1 bus without a wire element(s)",
        ] {
            assert!(
                messages.iter().any(|m| m.contains(expected)),
                "{expected}: {messages:?}"
            );
        }
        // the buses of the sheet are not counted as left out any more
        assert!(!messages.iter().any(|m| m.contains("busses")));
    }
}
