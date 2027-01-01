// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/schematic.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Schematics: a `.kicad_sch` file, and the sheets it refers to, read into the schematic model.
//!
//! What is read: the symbol definitions of the file (`lib_symbols`), the placed symbols with their
//! reference, value, footprint name, position and turn, the wires, the junctions, the labels
//! (local, global and hierarchical), the power symbols, and the sub-sheets (through a loader the
//! caller gives, so that this crate opens no file itself).
//!
//! KiCad does not store the nets in a schematic, so they are computed here from the drawing: pins,
//! wire ends, junctions and labels that share a position are joined; a point that lies in the middle
//! of a horizontal or vertical wire is joined to it; labels with one name are joined within a
//! sheet, global labels and power symbols everywhere, and a hierarchical label to the pin of the
//! same name on the sheet symbol above. The name of a net is the name of a global label or power
//! symbol, otherwise that of a local label with the path of its sheet (`/NAME`, `/Sub/NAME`),
//! otherwise `Net-(R1-Pad1)` after its first pin. A net with one pin and no name is not stored.
//!
//! Buses: a label that names a bus (`D[0..7]`, `USB{DP DM}`) becomes a bus of the sheet, expanded to
//! its members, and a bus entry whose far end meets a net label (or a wire that ends at one) with
//! the name of a member becomes an entry of that bus. The line of the bus (its `bus` element) is kept
//! as the path of the bus when the label sits on it; the pieces before the label are counted, and an
//! entry with no member label at its end is reported.
//!
//! Not kept: the drawing of symbols and texts, graphic lines, rectangles, images,
//! no-connect flags, the fields other than the reference, the value and the footprint, and the sheet
//! properties other than the name, the file and the paper size. A part that is drawn as several
//! units becomes one part whose symbol holds the pins of all its units, placed relative to the
//! first unit. A symbol that is mirrored gets a mirrored copy of its symbol. A rotation that is not
//! a right angle is rounded.

use std::collections::{BTreeMap, BTreeSet};

use eh3d_diagnostic::Diagnostic;
use eh3d_phoenix_board::Id;
use eh3d_phoenix_hub::QualityReport;
use eh3d_phoenix_model::{Nm, Point, Udeg};
use eh3d_phoenix_schematic::model::{NetPin, Part, Pin, Schematic, SchematicNet, Symbol};
use eh3d_phoenix_schematic::{expand_spec, Bus, BusEntry};
use eh3d_phoenix_schematic::{HierPin, Placement, PortDir, Sheet, SheetBlock, SheetPort, Wire};

use crate::conv::{
    at_args, check_root, decode, is_safe_relative_name, nm_text, to_model, turn_up, xy_args, Ctx, P,
};
use crate::error::KicadError;
use crate::settings::KicadSettings;
use crate::sexpr::{parse, Node};
use crate::symbols::{build_symbol, parse_symbol, resolve_extends, PinInfo, SymbolDef};

/// A schematic read into the model.
#[derive(Debug, Clone)]
pub struct ReadSchematic {
    /// The schematic, with the parts of every sheet that was read.
    pub schematic: Schematic,
    /// The footprint each part names (`Resistor_SMD:R_0603_1608Metric`), by part.
    pub footprint_names: BTreeMap<Id, String>,
    /// The files of the sheets the schematic refers to, in order.
    pub sheet_files: Vec<String>,
    /// How many sheets were read, the first one included.
    pub sheets_read: usize,
    /// The version the file declares.
    pub version: String,
    /// The program that wrote the file.
    pub generator: String,
    /// What was kept, changed and dropped.
    pub quality: QualityReport,
    /// What was found, in order.
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LabelKind {
    Local,
    Global,
    Hierarchical,
}

#[derive(Debug, Clone)]
struct RawLabel {
    text: String,
    at: P,
    kind: LabelKind,
}

#[derive(Debug, Clone)]
struct RawPart {
    lib_id: String,
    unit: u32,
    at: P,
    quarters: i64,
    mirror: (bool, bool),
    reference: String,
    value: String,
    footprint: String,
    uuid: String,
    /// The reference of each use of the sheet: the path of sheet ids, and the reference there.
    instance_references: Vec<(String, String)>,
    /// The symbol of the library, before a changed copy of this schematic replaces it.
    source_lib_id: String,
    do_not_populate: bool,
    out_of_bom: bool,
    off_board: bool,
    line: u32,
}

#[derive(Debug, Clone)]
struct RawSheetRef {
    uuid: String,
    name: String,
    file: String,
    pins: Vec<(String, P)>,
    /// The shape each pin is drawn with (`input`, `output`, ...), in the order of `pins`.
    shapes: Vec<String>,
    /// The corner of the symbol and its size, as written (y down).
    at: Option<P>,
    size: Option<P>,
    line: u32,
}

#[derive(Debug, Default)]
struct Parsed {
    uuid: String,
    title: String,
    paper: Option<P>,
    lib: BTreeMap<String, SymbolDef>,
    parts: Vec<RawPart>,
    wires: Vec<(P, P)>,
    junctions: Vec<P>,
    labels: Vec<RawLabel>,
    /// The labels that name a bus.
    bus_labels: Vec<RawLabel>,
    /// The two ends of each bus entry: where it is placed and where it ends.
    bus_entries: Vec<(P, P)>,
    /// The line of each `bus` of the drawing, as the points it goes through.
    bus_lines: Vec<Vec<P>>,
    sheets: Vec<RawSheetRef>,
    references: BTreeMap<String, String>,
}

/// The size of a sheet of paper in nanometres.
fn paper_size(name: &str) -> Option<P> {
    let (w, h): (i64, i64) = match name {
        "A5" => (210_000_000, 148_000_000),
        "A4" => (297_000_000, 210_000_000),
        "A3" => (420_000_000, 297_000_000),
        "A2" => (594_000_000, 420_000_000),
        "A1" => (841_000_000, 594_000_000),
        "A0" => (1_189_000_000, 841_000_000),
        "A" => (279_400_000, 215_900_000),
        "B" => (431_800_000, 279_400_000),
        "C" => (558_800_000, 431_800_000),
        "D" => (863_600_000, 558_800_000),
        "E" => (1_117_600_000, 863_600_000),
        _ => return None,
    };
    Some((w, h))
}

fn property_named(node: &Node, names: &[&str]) -> Option<String> {
    node.children("property").find_map(|p| {
        let key: String = p
            .arg_text(0)?
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase();
        if names.contains(&key.as_str()) {
            Some(p.arg_text(1).unwrap_or("").to_owned())
        } else {
            None
        }
    })
}

/// Whether a label names a bus (`D[0..7]`) or a group of signals (`USB{DP DM}`) and not one net.
pub(crate) fn is_bus_name(text: &str) -> bool {
    let plain = without_markup(text);
    let vector = plain.contains('[') && plain.contains("..") && plain.ends_with(']');
    let group = plain.contains('{') && plain.ends_with('}');
    vector || group
}

/// A name without the braces that only say how it is written: an overbar (`~{RESET}`) keeps its
/// letters, and an escaped character (`{slash}`) is one character of the name.
fn without_markup(text: &str) -> String {
    const ESCAPES: [&str; 11] = [
        "{slash}",
        "{backslash}",
        "{lt}",
        "{gt}",
        "{colon}",
        "{dblquote}",
        "{quote}",
        "{tilde}",
        "{bar}",
        "{brace}",
        "{return}",
    ];
    let mut out = String::new();
    // for each open brace, whether it is that of an overbar
    let mut open: Vec<bool> = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(escape) = ESCAPES.iter().find(|e| rest.starts_with(**e)) {
            out.push('_');
            rest = &rest[escape.len()..];
            continue;
        }
        if rest.starts_with("~{") {
            open.push(true);
            rest = &rest[2..];
            continue;
        }
        match c {
            '{' => {
                open.push(false);
                out.push(c);
            }
            '}' => {
                if open.pop() != Some(true) {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn parse_label(node: &Node, kind: LabelKind, ctx: &mut Ctx) -> Option<RawLabel> {
    let Some(text) = node.arg_text(0) else {
        ctx.invalid(node, "label", "it has no text");
        return None;
    };
    let Some((at, _)) = node.child("at").and_then(at_args) else {
        ctx.invalid(node, "label position", "not two numbers");
        return None;
    };
    Some(RawLabel {
        text: text.to_owned(),
        at,
        kind,
    })
}

fn parse_part(node: &Node, ctx: &mut Ctx) -> Option<RawPart> {
    let Some(lib_id) = node.child("lib_id").and_then(|n| n.arg_text(0)) else {
        ctx.invalid(node, "symbol", "it has no lib_id");
        return None;
    };
    let Some((at, angle)) = node.child("at").and_then(at_args) else {
        ctx.invalid(node, "symbol position", "not two numbers");
        return None;
    };
    let quarter = 90_000_000;
    if angle % quarter != 0 {
        ctx.simplify(
            "symbol rotation that is not a right angle",
            "rounded to the nearest right angle",
        );
    }
    let quarters = ((angle + quarter / 2).div_euclid(quarter)).rem_euclid(4);
    let mut mirror = (false, false);
    if let Some(m) = node.child("mirror") {
        mirror.0 = m.has_word("x");
        mirror.1 = m.has_word("y");
    }
    let unit = node
        .child("unit")
        .and_then(|u| u.arg_text(0))
        .and_then(|t| t.parse::<u32>().ok())
        .unwrap_or(1);
    // a symbol that was changed in this schematic has a definition of its own
    let source_lib_id = lib_id.to_owned();
    let lib_id = node
        .child("lib_name")
        .and_then(|n| n.arg_text(0))
        .unwrap_or(lib_id);
    let flag = |name: &str| node.child(name).and_then(|n| n.arg_text(0));
    let instance_references = node
        .child("instances")
        .into_iter()
        .flat_map(|i| i.children("project"))
        .flat_map(|p| p.children("path"))
        .filter_map(|p| {
            let reference = p.child("reference")?.arg_text(0)?;
            Some((p.arg_text(0).unwrap_or("").to_owned(), reference.to_owned()))
        })
        .collect();
    Some(RawPart {
        source_lib_id,
        do_not_populate: flag("dnp") == Some("yes"),
        out_of_bom: flag("in_bom") == Some("no"),
        off_board: flag("on_board") == Some("no"),
        lib_id: lib_id.to_owned(),
        unit,
        at,
        quarters,
        mirror,
        reference: property_named(node, &["reference"]).unwrap_or_default(),
        value: property_named(node, &["value"]).unwrap_or_default(),
        footprint: property_named(node, &["footprint"]).unwrap_or_default(),
        uuid: node
            .child("uuid")
            .and_then(|u| u.arg_text(0))
            .unwrap_or("")
            .to_owned(),
        instance_references,
        line: node.line,
    })
}

fn parse_sheet_ref(node: &Node, ctx: &mut Ctx) -> Option<RawSheetRef> {
    let file = property_named(node, &["sheetfile", "file"]).unwrap_or_default();
    let name = property_named(node, &["sheetname", "name"]).unwrap_or_default();
    if file.is_empty() {
        ctx.invalid(node, "sheet", "it names no file");
        return None;
    }
    let mut pins = Vec::new();
    let mut shapes = Vec::new();
    for pin in node.children("pin") {
        let pin_name = pin.arg_text(0).unwrap_or("");
        match pin.child("at").and_then(at_args) {
            Some((at, _)) => {
                pins.push((pin_name.to_owned(), at));
                shapes.push(pin.arg_text(1).unwrap_or("").to_owned());
            }
            None => ctx.invalid(pin, "sheet pin position", "not two numbers"),
        }
    }
    Some(RawSheetRef {
        uuid: node
            .child("uuid")
            .and_then(|u| u.arg_text(0))
            .unwrap_or("")
            .to_owned(),
        name: if name.is_empty() { file.clone() } else { name },
        file,
        pins,
        shapes,
        at: node.child("at").and_then(at_args).map(|(at, _)| at),
        size: node.child("size").and_then(xy_args),
        line: node.line,
    })
}

fn parse_sheet(root: &Node, ctx: &mut Ctx) -> Parsed {
    let mut p = Parsed {
        uuid: root
            .child("uuid")
            .and_then(|u| u.arg_text(0))
            .unwrap_or("")
            .to_owned(),
        ..Parsed::default()
    };
    let max = ctx.settings.max_items;
    for child in root.args() {
        let Some(head) = child.head() else {
            continue;
        };
        match head {
            "version" | "generator" | "generator_version" | "uuid" | "sheet_instances"
            | "embedded_fonts" | "embedded_files" => {}
            "paper" => {
                p.paper = match child.arg_text(0) {
                    Some("User") => {
                        match (
                            child.arg_text(1).and_then(nm_text),
                            child.arg_text(2).and_then(nm_text),
                        ) {
                            (Some(w), Some(h)) => Some((w, h)),
                            _ => None,
                        }
                    }
                    Some(name) => paper_size(name),
                    None => None,
                };
            }
            "title_block" => {
                p.title = child
                    .child("title")
                    .and_then(|t| t.arg_text(0))
                    .unwrap_or("")
                    .to_owned();
            }
            "lib_symbols" => {
                let mut defs = Vec::new();
                for s in child.children("symbol") {
                    if let Some(def) = parse_symbol(s, ctx) {
                        defs.push(def);
                    }
                }
                resolve_extends(&mut defs, ctx);
                for def in defs {
                    p.lib.insert(def.name.clone(), def);
                }
            }
            "symbol" => {
                if p.parts.len() >= max {
                    ctx.ignore("symbol (over max_items)");
                } else if let Some(part) = parse_part(child, ctx) {
                    p.parts.push(part);
                }
            }
            "wire" => {
                if p.wires.len() >= max {
                    ctx.ignore("wire (over max_items)");
                    continue;
                }
                let points: Vec<P> = child
                    .child("pts")
                    .map(|pts| pts.children("xy").filter_map(xy_args).collect())
                    .unwrap_or_default();
                if points.len() < 2 {
                    ctx.invalid(child, "wire", "fewer than two usable points");
                } else {
                    for pair in points.windows(2) {
                        p.wires.push((pair[0], pair[1]));
                    }
                }
            }
            "junction" => match child.child("at").and_then(at_args) {
                Some((at, _)) => p.junctions.push(at),
                None => ctx.invalid(child, "junction", "not two numbers"),
            },
            "label" | "global_label" | "hierarchical_label" => {
                if p.labels.len() + p.bus_labels.len() >= max {
                    ctx.ignore("label (over max_items)");
                    continue;
                }
                let kind = match head {
                    "label" => LabelKind::Local,
                    "global_label" => LabelKind::Global,
                    _ => LabelKind::Hierarchical,
                };
                if let Some(label) = parse_label(child, kind, ctx) {
                    if is_bus_name(&label.text) {
                        p.bus_labels.push(label);
                    } else {
                        p.labels.push(label);
                    }
                }
            }
            "sheet" => {
                if let Some(sheet) = parse_sheet_ref(child, ctx) {
                    p.sheets.push(sheet);
                }
            }
            "symbol_instances" => {
                for path in child.children("path") {
                    let full = path.arg_text(0).unwrap_or("");
                    let last = full.rsplit('/').next().unwrap_or("");
                    if let Some(r) = path.child("reference").and_then(|r| r.arg_text(0)) {
                        p.references.insert(last.to_owned(), r.to_owned());
                        // and by the whole path, which tells the uses of a sheet apart
                        if full.starts_with('/') {
                            p.references.insert(full.to_owned(), r.to_owned());
                        }
                    }
                }
            }
            "bus_entry" => {
                match (
                    child.child("at").and_then(at_args),
                    child.child("size").and_then(xy_args),
                ) {
                    (Some((at, _)), Some(size)) => {
                        if p.bus_entries.len() >= max {
                            ctx.ignore("bus_entry (over max_items)");
                        } else {
                            p.bus_entries.push((at, (at.0 + size.0, at.1 + size.1)));
                        }
                    }
                    _ => ctx.invalid(child, "bus entry", "position or size is not two numbers"),
                }
            }
            "bus" => {
                if p.bus_lines.len() >= max {
                    ctx.ignore("bus (over max_items)");
                    continue;
                }
                let points: Vec<P> = child
                    .child("pts")
                    .map(|pts| pts.children("xy").filter_map(xy_args).collect())
                    .unwrap_or_default();
                if points.len() < 2 {
                    ctx.invalid(child, "bus", "fewer than two usable points");
                } else {
                    p.bus_lines.push(points);
                }
            }
            "no_connect" => ctx.lose("no-connect flags", 1),
            other => ctx.ignore(other),
        }
    }
    p
}

struct PinRecord {
    pin: NetPin,
    node: usize,
    refdes: String,
    number: String,
}

type VariantKey = (String, u32, bool, bool);
type Group<'a> = Vec<(&'a RawPart, &'a SymbolDef)>;

struct Finished {
    schematic: Schematic,
    footprint_names: BTreeMap<Id, String>,
    sheet_files: Vec<String>,
    sheets_read: usize,
}

struct State {
    schematic: Schematic,
    parent: Vec<usize>,
    node_of: BTreeMap<(usize, i64, i64), usize>,
    names: Vec<(usize, u8, String)>,
    globals: BTreeMap<String, usize>,
    locals: BTreeMap<(usize, String), usize>,
    pins: Vec<PinRecord>,
    variants: BTreeMap<VariantKey, (Id, Vec<PinInfo>)>,
    references: BTreeMap<String, String>,
    footprint_names: BTreeMap<Id, String>,
    sheet_files: Vec<String>,
    open_files: Vec<String>,
    instances: usize,
    sheets_read: usize,
    labels: usize,
    /// The ids of the root sheet and of the sheet symbols down to the sheet being read.
    uuid_path: Vec<String>,
    /// The sheet and the units of each reference already placed.
    placed_refs: BTreeMap<String, (usize, BTreeSet<u32>)>,
    do_not_populate: BTreeSet<String>,
    out_of_bom: BTreeSet<String>,
    off_board: BTreeSet<String>,
}

/// The position of a pin on the sheet: the position of the part plus the offset of the pin turned
/// by the part. The file's y axis points down, the symbol's up.
fn placed(at: P, quarters: i64, local: P) -> P {
    let (rx, ry) = turn_up(local, quarters);
    (at.0 + rx, at.1 - ry)
}

impl State {
    fn node(&mut self, instance: usize, p: P) -> usize {
        if let Some(n) = self.node_of.get(&(instance, p.0, p.1)) {
            return *n;
        }
        let n = self.parent.len();
        self.parent.push(n);
        self.node_of.insert((instance, p.0, p.1), n);
        n
    }

    fn find(&mut self, start: usize) -> usize {
        let mut root = start;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        let mut x = start;
        while self.parent[x] != root {
            let next = self.parent[x];
            self.parent[x] = root;
            x = next;
        }
        root
    }

    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            let (low, high) = if ra < rb { (ra, rb) } else { (rb, ra) };
            self.parent[high] = low;
        }
    }

    fn join_global(&mut self, name: &str, node: usize) {
        let existing = self.globals.get(name).copied();
        match existing {
            Some(other) => self.union(node, other),
            None => {
                self.globals.insert(name.to_owned(), node);
            }
        }
    }

    /// Keeps a hierarchical label of a sub-sheet as a port of that sheet, the connection the
    /// sheet symbol above joins by the name.
    fn add_port(&mut self, ctx: &mut Ctx, sheet: Id, label: &RawLabel) {
        let Some(at) = to_model(label.at) else {
            return;
        };
        let used = self
            .schematic
            .sheet_ports
            .values()
            .any(|p| p.sheet == sheet && p.name == label.text);
        if used {
            return;
        }
        let id = ctx.id();
        self.schematic.sheet_ports.insert(
            id,
            SheetPort {
                sheet,
                name: label.text.clone(),
                dir: PortDir::Bidirectional,
                at,
            },
        );
    }

    fn join_local(&mut self, instance: usize, name: &str, node: usize) {
        let existing = self.locals.get(&(instance, name.to_owned())).copied();
        match existing {
            Some(other) => self.union(node, other),
            None => {
                self.locals.insert((instance, name.to_owned()), node);
            }
        }
    }

    fn reference_of(&self, part: &RawPart) -> String {
        // the reference of this use of the sheet, which the property of the symbol cannot tell
        let here = part.instance_references.iter().find(|(path, _)| {
            path.split('/')
                .filter(|s| !s.is_empty())
                .eq(self.uuid_path.iter().map(String::as_str))
        });
        if let Some((_, r)) = here {
            return r.clone();
        }
        let mut old_path = String::new();
        for id in self.uuid_path.iter().skip(1) {
            old_path.push('/');
            old_path.push_str(id);
        }
        old_path.push('/');
        old_path.push_str(&part.uuid);
        if let Some(r) = self.references.get(&old_path) {
            return r.clone();
        }
        let own = part.reference.trim();
        if own.is_empty() || own.ends_with('?') {
            if let Some((_, r)) = part.instance_references.first() {
                return r.clone();
            }
            if let Some(r) = self.references.get(&part.uuid) {
                return r.clone();
            }
        }
        own.to_owned()
    }

    /// Joins every point that lies in the middle of a horizontal or vertical wire to that wire.
    fn join_wires(&mut self, instance: usize, wires: &[(P, P, usize)], ctx: &mut Ctx) {
        let by_x: BTreeMap<(i64, i64), usize> = self
            .node_of
            .range((instance, i64::MIN, i64::MIN)..=(instance, i64::MAX, i64::MAX))
            .map(|(k, n)| ((k.1, k.2), *n))
            .collect();
        let by_y: BTreeMap<(i64, i64), usize> =
            by_x.iter().map(|(k, n)| ((k.1, k.0), *n)).collect();
        for (a, b, node) in wires {
            let found: Vec<usize> = if a.0 == b.0 {
                by_x.range((a.0, a.1.min(b.1))..=(a.0, a.1.max(b.1)))
                    .map(|(_, n)| *n)
                    .collect()
            } else if a.1 == b.1 {
                by_y.range((a.1, a.0.min(b.0))..=(a.1, a.0.max(b.0)))
                    .map(|(_, n)| *n)
                    .collect()
            } else {
                ctx.simplify(
                    "wire that is neither horizontal nor vertical",
                    "points in the middle of it are not joined to it",
                );
                Vec::new()
            };
            for n in found {
                self.union(*node, n);
            }
        }
    }

    fn add_single(
        &mut self,
        instance: usize,
        sheet: Id,
        part: &RawPart,
        def: &SymbolDef,
        refdes: &str,
        ctx: &mut Ctx,
    ) {
        let key: VariantKey = (part.lib_id.clone(), part.unit, part.mirror.0, part.mirror.1);
        if !self.variants.contains_key(&key) {
            let (symbol, infos) =
                build_symbol(def, &part.lib_id, Some(part.unit), part.mirror, ctx);
            let id = ctx.id();
            self.schematic.symbols.insert(id, symbol);
            for info in &infos {
                if let Some(kind) = info.kind {
                    self.schematic.pin_kinds.insert(info.id, kind);
                }
            }
            self.variants.insert(key.clone(), (id, infos));
        }
        let Some((symbol_id, infos)) = self.variants.get(&key).cloned() else {
            return;
        };
        let part_id = ctx.id();
        let placement = match to_model(part.at) {
            Some(at) => Udeg::new(part.quarters * 90_000_000)
                .ok()
                .map(|rotation| Placement {
                    sheet,
                    at,
                    rotation,
                }),
            None => {
                ctx.push(KicadError::InvalidValue {
                    line: part.line as usize,
                    column: 0,
                    what: format!("position of {refdes}"),
                    reason: "outside the range of the model".to_owned(),
                });
                None
            }
        };
        self.schematic.parts.insert(
            part_id,
            Part {
                refdes: refdes.to_owned(),
                value: part.value.clone(),
                symbol: symbol_id,
                footprint: None,
                placement,
            },
        );
        self.note_footprint(part_id, part);
        for info in infos {
            let node = self.node(instance, placed(part.at, part.quarters, info.at));
            self.pins.push(PinRecord {
                pin: NetPin {
                    part: part_id,
                    pin: info.id,
                },
                node,
                refdes: refdes.to_owned(),
                number: info.number.clone(),
            });
            if let Some(name) = &info.power_net {
                self.names.push((node, 0, name.clone()));
                self.join_global(name, node);
            }
        }
    }

    fn note_footprint(&mut self, part_id: Id, part: &RawPart) {
        if !part.footprint.is_empty() {
            self.footprint_names.insert(part_id, part.footprint.clone());
        }
    }

    /// One part drawn as several units: a symbol with the pins of every unit, placed relative to the
    /// first unit.
    fn add_merged(
        &mut self,
        instance: usize,
        sheet: Id,
        parts: &[(&RawPart, &SymbolDef)],
        refdes: &str,
        ctx: &mut Ctx,
    ) {
        let Some((first, first_def)) = parts.first() else {
            return;
        };
        let mut pins = BTreeMap::new();
        let mut seen: BTreeSet<(String, P)> = BTreeSet::new();
        let part_id = ctx.id();
        let mut records: Vec<PinRecord> = Vec::new();
        let origin = first.at;
        for (part, def) in parts {
            let (_, infos) = build_symbol(def, &part.lib_id, Some(part.unit), part.mirror, ctx);
            for info in infos {
                let abs = placed(part.at, part.quarters, info.at);
                if !seen.insert((info.number.clone(), abs)) {
                    continue;
                }
                let offset = (abs.0 - origin.0, -(abs.1 - origin.1));
                let pin_id = ctx.id();
                pins.insert(
                    pin_id,
                    Pin {
                        number: info.number.clone(),
                        at: Point::from_nm(offset.0, offset.1).ok(),
                    },
                );
                if let Some(kind) = info.kind {
                    self.schematic.pin_kinds.insert(pin_id, kind);
                }
                let node = self.node(instance, abs);
                records.push(PinRecord {
                    pin: NetPin {
                        part: part_id,
                        pin: pin_id,
                    },
                    node,
                    refdes: refdes.to_owned(),
                    number: info.number.clone(),
                });
                if let Some(name) = &info.power_net {
                    self.names.push((node, 0, name.clone()));
                    self.join_global(name, node);
                }
            }
        }
        let symbol_id = ctx.id();
        self.schematic.symbols.insert(
            symbol_id,
            Symbol {
                name: format!("{} (units merged)", first_def.name),
                pins,
            },
        );
        self.pins.extend(records);
        let placement = to_model(origin).map(|at| Placement {
            sheet,
            at,
            rotation: Udeg::ZERO,
        });
        self.schematic.parts.insert(
            part_id,
            Part {
                refdes: refdes.to_owned(),
                value: first.value.clone(),
                symbol: symbol_id,
                footprint: None,
                placement,
            },
        );
        self.note_footprint(part_id, first);
        ctx.simplify(
            "part drawn as several units",
            "one part whose symbol holds the pins of all its units",
        );
    }

    fn add_power(&mut self, instance: usize, part: &RawPart, def: &SymbolDef, ctx: &mut Ctx) {
        for pin in &def.pins {
            if pin.style > 1 || (pin.unit != 0 && pin.unit != part.unit) {
                continue;
            }
            let local = (
                if part.mirror.1 { -pin.at.0 } else { pin.at.0 },
                if part.mirror.0 { -pin.at.1 } else { pin.at.1 },
            );
            let node = self.node(instance, placed(part.at, part.quarters, local));
            // a flag (`PWR_FLAG`, a power output) names nothing: taken for a name it would join
            // every net that carries one
            if pin.electrical != "power_in" {
                ctx.lose(
                    "power flags (the electrical check takes such nets from `power_flags`)",
                    1,
                );
                continue;
            }
            let name = if part.value.is_empty() {
                pin.name.clone()
            } else {
                part.value.clone()
            };
            self.names.push((node, 0, name.clone()));
            self.join_global(&name, node);
            ctx.transform("labels and power symbols (turned into net names)", 1);
        }
    }
}

/// Where the labels of a sheet are and which wires end where, looked up in a map so that a sheet
/// with many bus entries does not search every label and wire for each of them.
struct MemberLabels<'a> {
    /// The text of the first label at each place.
    label_at: BTreeMap<P, &'a str>,
    /// For each place, the other ends of the wires that end there, in the order of the wires.
    wire_ends: BTreeMap<P, Vec<P>>,
}

impl<'a> MemberLabels<'a> {
    fn new(parsed: &'a Parsed) -> MemberLabels<'a> {
        let mut label_at: BTreeMap<P, &'a str> = BTreeMap::new();
        for l in &parsed.labels {
            label_at.entry(l.at).or_insert(l.text.as_str());
        }
        let mut wire_ends: BTreeMap<P, Vec<P>> = BTreeMap::new();
        for &(a, b) in &parsed.wires {
            wire_ends.entry(a).or_default().push(b);
            if b != a {
                wire_ends.entry(b).or_default().push(a);
            }
        }
        MemberLabels {
            label_at,
            wire_ends,
        }
    }

    /// The text of a label at `p`, or of a label at the other end of a wire that ends at `p`.
    fn at(&self, p: P) -> Option<&'a str> {
        self.label_at.get(&p).copied().or_else(|| {
            self.wire_ends
                .get(&p)
                .and_then(|ends| ends.iter().find_map(|q| self.label_at.get(q).copied()))
        })
    }
}

/// Whether `p` lies on the straight piece from `a` to `b`, ends included.
fn on_piece(p: P, a: P, b: P) -> bool {
    let cross = i128::from(b.0 - a.0) * i128::from(p.1 - a.1)
        - i128::from(b.1 - a.1) * i128::from(p.0 - a.0);
    cross == 0
        && (a.0.min(b.0)..=a.0.max(b.0)).contains(&p.0)
        && (a.1.min(b.1)..=a.1.max(b.1)).contains(&p.1)
}

/// The points the line of a bus goes through after its label, and how many pieces of the line lie
/// before the label (and so are not kept). The line is the first `bus` of the sheet that the label
/// sits on; a label at the last point of the line reads it backwards.
fn bus_path(lines: &[Vec<P>], label: P) -> Option<(Vec<P>, usize)> {
    for points in lines {
        let last = points.len() - 1;
        if points[0] == label {
            return Some((points[1..].to_vec(), 0));
        }
        if points[last] == label {
            return Some((points[..last].iter().rev().copied().collect(), 0));
        }
        if let Some(i) = points.iter().position(|p| *p == label) {
            return Some((points[i + 1..].to_vec(), i));
        }
        if let Some(i) = (0..last).find(|i| on_piece(label, points[*i], points[*i + 1])) {
            return Some((points[i + 1..].to_vec(), i + 1));
        }
    }
    None
}

/// The buses of a sheet: a bus for each label that names one and can be expanded, and an entry
/// for each bus entry whose end has the label of a member of one of them.
fn add_buses(st: &mut State, ctx: &mut Ctx, parsed: &Parsed, sheet: Id) {
    let mut buses: Vec<(Id, Vec<String>)> = Vec::new();
    for label in &parsed.bus_labels {
        match (
            to_model(label.at),
            expand_spec(&label.text, &BTreeMap::new()),
        ) {
            (Some(at), Ok(members)) => {
                let id = ctx.id();
                // the line the label sits on; a point that cannot be put in the model ends it
                let (points, before) = bus_path(&parsed.bus_lines, label.at).unwrap_or_default();
                let path: Vec<Point> = points.iter().map_while(|p| to_model(*p)).collect();
                if path.len() < points.len() {
                    ctx.lose("bus line points outside the range of the model", 1);
                }
                if before > 0 {
                    ctx.lose("pieces of a bus line before its label", before);
                }
                st.schematic.bus_join = Some(eh3d_phoenix_schematic::BusJoin::Pins);
                st.schematic.buses.insert(
                    id,
                    Bus {
                        sheet,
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
    let unlabelled = parsed
        .bus_lines
        .iter()
        .filter(|line| {
            !parsed
                .bus_labels
                .iter()
                .any(|l| bus_path(std::slice::from_ref(*line), l.at).is_some())
        })
        .count();
    if unlabelled > 0 {
        ctx.lose("bus lines with no bus label", unlabelled);
    }
    let labels = MemberLabels::new(parsed);
    // the first bus that has each member
    let mut bus_of: BTreeMap<&str, Id> = BTreeMap::new();
    for (bus, members) in &buses {
        for m in members {
            bus_of.entry(m.as_str()).or_insert(*bus);
        }
    }
    for (start, end) in &parsed.bus_entries {
        let found = [*end, *start]
            .into_iter()
            .find_map(|p| labels.at(p).map(|name| (p, name)));
        let Some((place, member)) = found else {
            ctx.lose("bus entries with no net label at their end", 1);
            continue;
        };
        let Some(bus) = bus_of.get(member) else {
            ctx.lose("bus entries whose member is in no bus of the sheet", 1);
            continue;
        };
        match to_model(place) {
            Some(at) => {
                let id = ctx.id();
                st.schematic.bus_entries.insert(
                    id,
                    BusEntry {
                        bus: *bus,
                        at,
                        member: member.to_owned(),
                    },
                );
                ctx.keep("bus entries", 1);
            }
            None => ctx.lose("bus entries outside the range of the model", 1),
        }
    }
}

fn sheet_of(parsed: &Parsed, name: &str) -> Sheet {
    let (w, h) = parsed.paper.unwrap_or((297_000_000, 210_000_000));
    Sheet {
        name: name.to_owned(),
        width: Nm::new(w).unwrap_or(Nm::MAX),
        height: Nm::new(h).unwrap_or(Nm::MAX),
    }
}

fn qualified(path: &[String], text: &str) -> String {
    if path.is_empty() {
        format!("/{text}")
    } else {
        format!("/{}/{text}", path.join("/"))
    }
}

fn instantiate(
    st: &mut State,
    ctx: &mut Ctx,
    loader: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    parsed: &Parsed,
    path: &[String],
    parent_pins: &BTreeMap<String, usize>,
    depth: usize,
) -> Id {
    let instance = st.instances;
    st.instances += 1;
    st.sheets_read += 1;
    st.references.extend(
        parsed
            .references
            .iter()
            .map(|(k, v)| (k.clone(), v.clone())),
    );
    let sheet_name = path.last().cloned().unwrap_or_else(|| {
        if parsed.title.is_empty() {
            "root".to_owned()
        } else {
            parsed.title.clone()
        }
    });
    let sheet_id = ctx.id();
    st.schematic
        .sheets
        .insert(sheet_id, sheet_of(parsed, &sheet_name));

    // wires
    let mut wire_nodes: Vec<(P, P, usize)> = Vec::new();
    for (a, b) in &parsed.wires {
        let na = st.node(instance, *a);
        let nb = st.node(instance, *b);
        st.union(na, nb);
        wire_nodes.push((*a, *b, na));
        if a == b {
            // a wire of no length joins nothing more than its point
            ctx.lose("wires of no length", 1);
        } else if let (Some(pa), Some(pb)) = (to_model(*a), to_model(*b)) {
            let id = ctx.id();
            st.schematic.wires.insert(
                id,
                Wire {
                    sheet: sheet_id,
                    path: vec![pa, pb],
                },
            );
        } else {
            ctx.push(KicadError::InvalidValue {
                line: 0,
                column: 0,
                what: "wire".to_owned(),
                reason: "a point is outside the range of the model".to_owned(),
            });
        }
    }
    for j in &parsed.junctions {
        st.node(instance, *j);
    }

    // labels
    for label in &parsed.labels {
        let node = st.node(instance, label.at);
        st.labels += 1;
        match label.kind {
            LabelKind::Global => {
                st.names.push((node, 0, label.text.clone()));
                st.join_global(&label.text, node);
            }
            LabelKind::Local => {
                st.names.push((node, 1, qualified(path, &label.text)));
                st.join_local(instance, &label.text, node);
            }
            LabelKind::Hierarchical => {
                st.names.push((node, 1, qualified(path, &label.text)));
                st.join_local(instance, &label.text, node);
                if let Some(up) = parent_pins.get(&label.text) {
                    st.union(node, *up);
                }
                if !path.is_empty() {
                    st.add_port(ctx, sheet_id, label);
                }
            }
        }
    }
    ctx.transform(
        "labels and power symbols (turned into net names)",
        parsed.labels.len(),
    );
    add_buses(st, ctx, parsed, sheet_id);

    // sheet symbols
    let mut children: Vec<(&RawSheetRef, BTreeMap<String, usize>)> = Vec::new();
    for sheet in &parsed.sheets {
        let mut pins = BTreeMap::new();
        for (name, at) in &sheet.pins {
            let node = st.node(instance, *at);
            pins.insert(name.clone(), node);
        }
        children.push((sheet, pins));
    }

    // parts, in the order of the file, with the units of one reference together
    let mut order: Vec<String> = Vec::new();
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for (index, part) in parsed.parts.iter().enumerate() {
        let Some(def) = parsed.lib.get(&part.lib_id) else {
            ctx.push(KicadError::MissingReference {
                what: format!("symbol `{}` is not in lib_symbols", part.lib_id),
                line: part.line as usize,
            });
            continue;
        };
        let refdes = st.reference_of(part);
        if def.power || refdes.starts_with('#') {
            st.add_power(instance, part, def, ctx);
            continue;
        }
        let numbered = !(refdes.is_empty() || refdes.ends_with('?'));
        if numbered {
            if part.do_not_populate {
                st.do_not_populate.insert(refdes.clone());
            }
            if part.out_of_bom {
                st.out_of_bom.insert(refdes.clone());
            }
            if part.off_board {
                st.off_board.insert(refdes.clone());
            }
        }
        let mut key = if numbered {
            refdes.clone()
        } else {
            format!("?{index}:{refdes}")
        };
        // only other units of the same symbol are one component with it
        let clash = groups.get(&key).is_some_and(|members| {
            members
                .iter()
                .any(|(m, _)| m.source_lib_id != part.source_lib_id || m.unit == part.unit)
        });
        if clash {
            ctx.warn(
                "symbol with a reference that another symbol has",
                &format!("kept as a part of its own, the first one found is {refdes}"),
            );
            key = format!("?{index}:{refdes}");
        } else if numbered {
            let placed = st
                .placed_refs
                .entry(refdes.clone())
                .or_insert_with(|| (instance, BTreeSet::new()));
            let elsewhere = placed.0 != instance;
            let repeated = !placed.1.insert(part.unit);
            if elsewhere {
                let what = if repeated {
                    "symbol with a reference that another sheet has"
                } else {
                    "unit of a component that is on another sheet"
                };
                ctx.warn(
                    what,
                    &format!("kept as a part of its own, the first one found is {refdes}"),
                );
            }
        }
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push((part, def));
    }
    for key in &order {
        let Some(members) = groups.get(key) else {
            continue;
        };
        let refdes = key
            .split_once(':')
            .filter(|_| key.starts_with('?'))
            .map_or(key.as_str(), |(_, r)| r);
        if members.len() == 1 {
            let (part, def) = members[0];
            st.add_single(instance, sheet_id, part, def, refdes, ctx);
        } else {
            st.add_merged(instance, sheet_id, members, refdes, ctx);
        }
    }

    let wire_nodes_ref: &[(P, P, usize)] = &wire_nodes;
    st.join_wires(instance, wire_nodes_ref, ctx);

    // sub-sheets
    for (sheet, pins) in children {
        st.sheet_files.push(sheet.file.clone());
        if let Some(child) = read_child(st, ctx, loader, sheet, pins, path, depth) {
            add_block(st, ctx, sheet_id, child, sheet);
        }
    }
    sheet_id
}

fn pin_direction(shape: &str) -> PortDir {
    match shape {
        "input" => PortDir::Input,
        "output" => PortDir::Output,
        "passive" => PortDir::Passive,
        _ => PortDir::Bidirectional,
    }
}

/// Keeps the sheet symbol, as the model has it: a block on the parent sheet that shows the child
/// sheet, with the pins of the symbol. The name is the name of the sheet in the file, without a
/// slash and not used by another symbol of the same sheet.
fn add_block(st: &mut State, ctx: &mut Ctx, parent: Id, child: Id, raw: &RawSheetRef) {
    let (Some(at), Some((width, height))) = (raw.at, raw.size) else {
        return;
    };
    let (Some(corner), Ok(width), Ok(height)) = (
        at.1.checked_add(height).and_then(|y| to_model((at.0, y))),
        Nm::new(width),
        Nm::new(height),
    ) else {
        return;
    };
    let base = raw.name.replace('/', "_");
    let mut name = base.clone();
    let mut n = 1usize;
    while st
        .schematic
        .sheet_blocks
        .values()
        .any(|b| b.sheet == parent && b.name == name)
    {
        n += 1;
        name = format!("{base}_{n}");
    }
    let block = ctx.id();
    st.schematic.sheet_blocks.insert(
        block,
        SheetBlock {
            sheet: parent,
            child,
            name,
            at: corner,
            width,
            height,
        },
    );
    for ((pin_name, pin_at), shape) in raw.pins.iter().zip(&raw.shapes) {
        let Some(at) = to_model(*pin_at) else {
            continue;
        };
        let id = ctx.id();
        st.schematic.hier_pins.insert(
            id,
            HierPin {
                block,
                name: pin_name.clone(),
                dir: pin_direction(shape),
                at,
            },
        );
    }
}

fn read_child(
    st: &mut State,
    ctx: &mut Ctx,
    loader: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
    sheet: &RawSheetRef,
    pins: BTreeMap<String, usize>,
    path: &[String],
    depth: usize,
) -> Option<Id> {
    let line = sheet.line as usize;
    if depth + 1 > ctx.settings.max_sheet_depth {
        ctx.push(KicadError::Limit {
            what: "the nesting of sheets".to_owned(),
            value: depth as u64 + 1,
            limit: ctx.settings.max_sheet_depth as u64,
            line,
            column: 0,
        });
        return None;
    }
    if st.sheets_read >= ctx.settings.max_sheets {
        ctx.push(KicadError::Limit {
            what: "the number of sheets".to_owned(),
            value: st.sheets_read as u64 + 1,
            limit: ctx.settings.max_sheets as u64,
            line,
            column: 0,
        });
        return None;
    }
    if !is_safe_relative_name(&sheet.file) {
        ctx.push(KicadError::MissingReference {
            what: "a sheet file whose name leaves the folder of the schematic is not read"
                .to_owned(),
            line,
        });
        return None;
    }
    if st.open_files.contains(&sheet.file) {
        ctx.push(KicadError::MissingReference {
            what: format!("sheet `{}` contains itself", sheet.file),
            line,
        });
        return None;
    }
    let Some(bytes) = loader(&sheet.file) else {
        ctx.push(KicadError::MissingReference {
            what: format!("sheet file `{}` could not be read", sheet.file),
            line,
        });
        ctx.lose("sheets that could not be read", 1);
        return None;
    };
    let (text, encoding) = match decode(&bytes, ctx.settings) {
        Ok(pair) => pair,
        Err(e) => {
            ctx.push(e);
            return None;
        }
    };
    if let Some(note) = encoding {
        ctx.push(note);
    }
    let settings = ctx.settings;
    let root = match parse(&text, settings) {
        Ok(root) => root,
        Err(e) => {
            ctx.push(e);
            return None;
        }
    };
    if let Err(e) = check_root(&root, &["kicad_sch"], "a schematic (kicad_sch)", ctx) {
        ctx.push(e);
        return None;
    }
    let child = parse_sheet(&root, ctx);
    let mut child_path = path.to_vec();
    child_path.push(sheet.name.clone());
    st.open_files.push(sheet.file.clone());
    st.uuid_path.push(sheet.uuid.clone());
    let child_sheet = instantiate(st, ctx, loader, &child, &child_path, &pins, depth + 1);
    st.uuid_path.pop();
    st.open_files.pop();
    Some(child_sheet)
}

fn finish(mut st: State, ctx: &mut Ctx) -> Finished {
    let mut by_root: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for index in 0..st.pins.len() {
        let node = st.pins[index].node;
        let root = st.find(node);
        by_root.entry(root).or_default().push(index);
    }
    let names = std::mem::take(&mut st.names);
    let mut best: BTreeMap<usize, (u8, String)> = BTreeMap::new();
    for (node, priority, text) in names {
        let root = st.find(node);
        let candidate = (priority, text);
        let replace = match best.get(&root) {
            Some(current) => candidate < *current,
            None => true,
        };
        if replace {
            best.insert(root, candidate);
        }
    }
    let mut nets = 0usize;
    for (root, indices) in &by_root {
        let name = best.get(root).map(|(_, text)| text.clone());
        if indices.len() < 2 && name.is_none() {
            continue;
        }
        let mut members: Vec<(&str, &str, NetPin)> = indices
            .iter()
            .map(|i| {
                let r = &st.pins[*i];
                (r.refdes.as_str(), r.number.as_str(), r.pin)
            })
            .collect();
        members.sort();
        let name = name.unwrap_or_else(|| match members.first() {
            Some((refdes, number, _)) => format!("Net-({refdes}-Pad{number})"),
            None => String::new(),
        });
        let mut pins: Vec<NetPin> = members.iter().map(|(_, _, pin)| *pin).collect();
        pins.sort();
        pins.dedup();
        let id = ctx.id();
        st.schematic.nets.insert(id, SchematicNet { name, pins });
        nets += 1;
    }
    ctx.keep("nets", nets);
    ctx.keep("parts", st.schematic.parts.len());
    ctx.keep("symbols", st.schematic.symbols.len());
    ctx.keep("wires", st.schematic.wires.len());
    ctx.keep("sheets", st.sheets_read);
    ctx.keep("footprint names", st.footprint_names.len());
    Finished {
        schematic: st.schematic,
        footprint_names: st.footprint_names,
        sheet_files: st.sheet_files,
        sheets_read: st.sheets_read,
    }
}

/// Reads a `.kicad_sch` file. The sheets it refers to are not read (use
/// [`read_schematic_with_sheets`] for that). Ids for the new objects come from `new_id`.
pub fn read_schematic(
    bytes: &[u8],
    settings: &KicadSettings,
    new_id: &mut dyn FnMut() -> Id,
) -> Result<ReadSchematic, Diagnostic> {
    let mut none = |_: &str| -> Option<Vec<u8>> { None };
    read_schematic_with_sheets(bytes, settings, new_id, &mut none)
}

/// Reads a `.kicad_sch` file and, through `loader`, the sheets it refers to. The loader gets the
/// name of a sheet file as the schematic gives it (never an absolute name or one with `..`) and
/// returns its bytes, or `None` when it cannot.
pub fn read_schematic_with_sheets(
    bytes: &[u8],
    settings: &KicadSettings,
    new_id: &mut dyn FnMut() -> Id,
    loader: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
) -> Result<ReadSchematic, Diagnostic> {
    let fail = |e: KicadError| e.diagnostic();
    let (text, encoding) = decode(bytes, settings).map_err(fail)?;
    let root = parse(&text, settings).map_err(fail)?;
    let mut ctx = Ctx::new(settings, new_id);
    if let Some(note) = encoding {
        ctx.push(note);
    }
    let (version, generator) =
        check_root(&root, &["kicad_sch"], "a schematic (kicad_sch)", &mut ctx).map_err(fail)?;
    let parsed = parse_sheet(&root, &mut ctx);
    let mut st = State {
        schematic: Schematic {
            name: parsed.title.clone(),
            ..Schematic::default()
        },
        parent: Vec::new(),
        node_of: BTreeMap::new(),
        names: Vec::new(),
        globals: BTreeMap::new(),
        locals: BTreeMap::new(),
        pins: Vec::new(),
        variants: BTreeMap::new(),
        references: BTreeMap::new(),
        footprint_names: BTreeMap::new(),
        sheet_files: Vec::new(),
        open_files: Vec::new(),
        instances: 0,
        sheets_read: 0,
        labels: 0,
        uuid_path: vec![parsed.uuid.clone()],
        placed_refs: BTreeMap::new(),
        do_not_populate: BTreeSet::new(),
        out_of_bom: BTreeSet::new(),
        off_board: BTreeSet::new(),
    };
    let _ = instantiate(&mut st, &mut ctx, loader, &parsed, &[], &BTreeMap::new(), 0);
    for (what, references) in [
        ("part marked do not populate", &st.do_not_populate),
        ("part left out of the bill of materials", &st.out_of_bom),
        ("part left out of the board", &st.off_board),
    ] {
        let list = references.iter().cloned().collect::<Vec<_>>().join(", ");
        for _ in references {
            ctx.warn(
                what,
                &format!("the model does not keep the mark, check them by hand: {list}"),
            );
        }
    }
    let labels = st.labels;
    let done = finish(st, &mut ctx);
    ctx.keep("labels", labels);
    ctx.push(KicadError::Derived {
        detail: "the nets were computed from wires, junctions, labels and power symbols; the file stores no net list"
            .to_owned(),
    });
    let (diagnostics, quality) = ctx.finish();
    Ok(ReadSchematic {
        schematic: done.schematic,
        footprint_names: done.footprint_names,
        sheet_files: done.sheet_files,
        sheets_read: done.sheets_read,
        version,
        generator,
        quality,
        diagnostics,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const LIBS: &str = r##"(lib_symbols
    (symbol "Device:R" (pin_numbers hide) (pin_names (offset 0)) (in_bom yes) (on_board yes)
      (property "Reference" "R" (id 0) (at 2.032 0 90) (effects (font (size 1.27 1.27))))
      (property "Value" "R" (id 1) (at 0 0 90) (effects (font (size 1.27 1.27))))
      (symbol "R_0_1" (rectangle (start -1.016 -2.54) (end 1.016 2.54) (stroke (width 0.254) (type default)) (fill (type none))))
      (symbol "R_1_1"
        (pin passive line (at 0 3.81 270) (length 1.27) (name "~" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
        (pin passive line (at 0 -3.81 90) (length 1.27) (name "~" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))))
    (symbol "power:GND" (power) (pin_names (offset 0)) (in_bom no) (on_board yes)
      (property "Reference" "#PWR" (id 0) (at 0 -6.35 0) (effects (font (size 1.27 1.27)) hide))
      (property "Value" "GND" (id 1) (at 0 -3.81 0) (effects (font (size 1.27 1.27))))
      (symbol "GND_0_1" (polyline (pts (xy 0 0) (xy 0 -1.27) (xy 1.27 -1.27) (xy 0 -2.54) (xy -1.27 -1.27) (xy 0 -1.27)) (stroke (width 0) (type default)) (fill (type none))))
      (symbol "GND_1_1" (pin power_in line (at 0 0 270) (length 0) hide (name "GND" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))))
    (symbol "Device:Dual" (in_bom yes) (on_board yes)
      (property "Reference" "U" (id 0) (at 0 0 0) (effects (font (size 1.27 1.27))))
      (symbol "Dual_1_1" (pin input line (at -2.54 0 0) (length 2.54) (name "A" (effects (font (size 1 1)))) (number "1" (effects (font (size 1 1))))))
      (symbol "Dual_2_1" (pin input line (at -2.54 0 0) (length 2.54) (name "B" (effects (font (size 1 1)))) (number "2" (effects (font (size 1 1)))))))
  )"##;

    fn placed_symbol(lib: &str, reference: &str, value: &str, at: &str, extra: &str) -> String {
        format!(
            r#"(symbol (lib_id "{lib}") (at {at}) {extra} (in_bom yes) (on_board yes) (uuid "u-{reference}")
    (property "Reference" "{reference}" (id 0) (at 0 0 0) (effects (font (size 1.27 1.27))))
    (property "Value" "{value}" (id 1) (at 0 0 0) (effects (font (size 1.27 1.27))))
    (property "Footprint" "Resistor_SMD:R_0603_1608Metric" (id 2) (at 0 0 0) (effects (font (size 1.27 1.27)) hide))
    (pin "1" (uuid "p1")) (pin "2" (uuid "p2")))"#
        )
    }

    /// A KiCad 6 sheet: two resistors joined by a label on a wire, two power symbols, a dual unit
    /// part, a junction, a no-connect flag, a bus and a sheet symbol with one pin.
    pub(crate) fn root_v6() -> String {
        format!(
            r#"(kicad_sch (version 20211123) (generator eeschema)
  (uuid "00000000-0000-0000-0000-000000000001")
  (paper "A4")
  (title_block (title "Demo"))
  {LIBS}
  (junction (at 120 46.19) (diameter 0) (color 0 0 0 0) (uuid "j1"))
  (no_connect (at 10 10) (uuid "nc1"))
  (wire (pts (xy 100 46.19) (xy 120 46.19)) (stroke (width 0) (type default) (color 0 0 0 0)) (uuid "w1"))
  (wire (pts (xy 120 46.19) (xy 150 46.19)) (stroke (width 0) (type default) (color 0 0 0 0)) (uuid "w2"))
  (wire (pts (xy 100 53.81) (xy 100 60)) (stroke (width 0) (type default) (color 0 0 0 0)) (uuid "w3"))
  (wire (pts (xy 120 53.81) (xy 120 60)) (stroke (width 0) (type default) (color 0 0 0 0)) (uuid "w4"))
  (wire (pts (xy 57.46 30) (xy 57.46 40)) (stroke (width 0) (type default) (color 0 0 0 0)) (uuid "w5"))
  (bus (pts (xy 0 0) (xy 5 0)) (stroke (width 0) (type default) (color 0 0 0 0)) (uuid "b1"))
  (label "SIG" (at 110 46.19 0) (fields_autoplaced) (effects (font (size 1.27 1.27)) (justify left bottom)) (uuid "l1"))
  (label "X" (at 57.46 40 0) (effects (font (size 1.27 1.27))) (uuid "l2"))
  {r1}
  {r2}
  {g1}
  {g2}
  {u1a}
  {u1b}
  (sheet (at 150 40) (size 20 10) (fields_autoplaced) (stroke (width 0.1524) (type solid)) (fill (color 0 0 0 0)) (uuid "s1")
    (property "Sheet name" "Sub" (id 0) (at 150 39 0) (effects (font (size 1.27 1.27)) (justify left bottom)))
    (property "Sheet file" "sub.kicad_sch" (id 1) (at 150 51 0) (effects (font (size 1.27 1.27)) (justify left top)))
    (pin "IN" input (at 150 46.19 180) (effects (font (size 1.27 1.27)) (justify left)) (uuid "sp1")))
  (sheet_instances (path "/" (page "1")))
  (symbol_instances (path "/u-R1" (reference "R1") (unit 1) (value "10k") (footprint ""))))"#,
            r1 = placed_symbol("Device:R", "R1", "10k", "100 50 0", "(unit 1)"),
            r2 = placed_symbol("Device:R", "R2", "4k7", "120 50 0", "(unit 1)"),
            g1 = placed_symbol("power:GND", "#PWR01", "GND", "100 60 0", "(unit 1)"),
            g2 = placed_symbol("power:GND", "#PWR02", "GND", "120 60 0", "(unit 1)"),
            u1a = placed_symbol("Device:Dual", "U1", "LM", "30 30 0", "(unit 1)"),
            u1b = placed_symbol("Device:Dual", "U1", "LM", "60 30 0", "(unit 2)"),
        )
    }

    /// The sheet the root refers to: one resistor under a hierarchical label.
    pub(crate) fn child_v6() -> String {
        format!(
            r#"(kicad_sch (version 20211123) (generator eeschema) (uuid "c") (paper "A4")
  {LIBS}
  (hierarchical_label "IN" (shape input) (at 50 46.19 0) (effects (font (size 1.27 1.27))) (uuid "h1"))
  (wire (pts (xy 50 53.81) (xy 50 60)) (stroke (width 0) (type default) (color 0 0 0 0)) (uuid "cw"))
  {r3}
  {g3})"#,
            r3 = placed_symbol("Device:R", "R3", "1k", "50 50 0", "(unit 1)"),
            g3 = placed_symbol("power:GND", "#PWR03", "GND", "50 60 0", "(unit 1)"),
        )
    }

    fn read(text: &str) -> ReadSchematic {
        let mut ids = crate::sequential_ids().unwrap();
        read_schematic(text.as_bytes(), &KicadSettings::default(), &mut ids).unwrap()
    }

    fn read_with_child(text: &str, child: Option<String>) -> ReadSchematic {
        let mut ids = crate::sequential_ids().unwrap();
        let mut loader = |name: &str| -> Option<Vec<u8>> {
            if name == "sub.kicad_sch" {
                child.as_ref().map(|c| c.clone().into_bytes())
            } else {
                None
            }
        };
        read_schematic_with_sheets(
            text.as_bytes(),
            &KicadSettings::default(),
            &mut ids,
            &mut loader,
        )
        .unwrap()
    }

    fn refdes_of(s: &Schematic) -> Vec<&str> {
        let mut refdes: Vec<&str> = s.parts.values().map(|p| p.refdes.as_str()).collect();
        refdes.sort_unstable();
        refdes
    }

    fn said(r: &ReadSchematic, text: &str) -> bool {
        r.diagnostics
            .iter()
            .any(|d| format!("{d:?}").contains(text))
    }

    #[test]
    fn a_sheet_used_twice_takes_the_reference_of_each_use() {
        let sheet = |uuid: &str, name: &str, y: u32| {
            format!(
                r#"(sheet (at 150 {y}) (size 20 10) (uuid "{uuid}")
  (property "Sheet name" "{name}") (property "Sheet file" "sub.kicad_sch"))"#
            )
        };
        let root = format!(
            r#"(kicad_sch (version 20230121) (generator eeschema) (uuid "r") (paper "A4")
  {LIBS} {a} {b})"#,
            a = sheet("s1", "A", 40),
            b = sheet("s2", "B", 80),
        );
        let uses = r#"(unit 1) (instances (project "p"
  (path "/r/s1" (reference "R1") (unit 1)) (path "/r/s2" (reference "R2") (unit 1))))"#;
        let child = format!(
            r#"(kicad_sch (version 20230121) (generator eeschema) (uuid "c") (paper "A4")
  {LIBS} {r})"#,
            r = placed_symbol("Device:R", "R1", "1k", "50 50 0", uses),
        );
        let r = read_with_child(&root, Some(child));
        assert_eq!(refdes_of(&r.schematic), vec!["R1", "R2"]);
    }

    #[test]
    fn two_parts_with_one_reference_stay_two_and_the_marks_are_told() {
        let root = format!(
            r#"(kicad_sch (version 20230121) (generator eeschema) (uuid "r") (paper "A4")
  {LIBS} {a} {b})"#,
            a = placed_symbol("Device:R", "R5", "1k", "50 50 0", "(unit 1) (dnp yes)"),
            b = placed_symbol("Device:R", "R5", "2k", "80 50 0", "(unit 1)"),
        );
        let r = read(&root);
        assert_eq!(refdes_of(&r.schematic), vec!["R5", "R5"]);
        assert!(said(&r, "another symbol has"));
        assert!(said(&r, "do not populate"));
    }

    fn net_of<'a>(s: &'a Schematic, name: &str) -> Vec<(&'a str, &'a str)> {
        let net = s.nets.values().find(|n| n.name == name).unwrap();
        let mut members: Vec<(&str, &str)> = net
            .pins
            .iter()
            .map(|p| (s.parts[&p.part].refdes.as_str(), s.pin_number(*p).unwrap()))
            .collect();
        members.sort();
        members
    }

    #[test]
    fn one_sheet_gives_parts_wires_and_the_nets_computed_from_the_drawing() {
        let r = read(&root_v6());
        let s = &r.schematic;
        assert_eq!(s.name, "Demo");
        assert_eq!(r.version, "20211123");
        assert_eq!(r.generator, "eeschema");
        // R1, R2 and one part for the two units of U1; the power symbols are not parts
        let mut refdes: Vec<&str> = s.parts.values().map(|p| p.refdes.as_str()).collect();
        refdes.sort_unstable();
        assert_eq!(refdes, vec!["R1", "R2", "U1"]);
        assert_eq!(s.wires.len(), 5);
        assert_eq!(s.sheets.len(), 1);
        // the label is on the wire, so the top pins and the label are one net
        assert_eq!(net_of(s, "/SIG"), vec![("R1", "1"), ("R2", "1")]);
        // the two power symbols join the bottom pins by name
        assert_eq!(net_of(s, "GND"), vec![("R1", "2"), ("R2", "2")]);
        // a label with a single pin is kept because it has a name
        assert_eq!(net_of(s, "/X"), vec![("U1", "2")]);
        assert_eq!(r.sheet_files, vec!["sub.kicad_sch".to_owned()]);
        assert_eq!(r.sheets_read, 1);
    }

    #[test]
    fn the_electrical_types_of_the_pins_are_kept_and_a_power_flag_names_nothing() {
        // a flag on the ground of one power symbol and another on the signal wire: were the flag a
        // name, the two nets would become one
        let flag = r#"(symbol "power:PWR_FLAG" (power)
      (symbol "PWR_FLAG_0_0" (pin power_out line (at 0 0 90) (length 0) (name "pwr") (number "1"))))"#;
        let text = root_v6();
        let mut flagged = text.replacen("(lib_symbols", &format!("(lib_symbols {flag}"), 1);
        let end = flagged.trim_end().len() - 1;
        flagged.insert_str(
            end,
            &format!(
                "{}{}",
                placed_symbol(
                    "power:PWR_FLAG",
                    "#FLG01",
                    "PWR_FLAG",
                    "100 60 0",
                    "(unit 1)"
                ),
                placed_symbol(
                    "power:PWR_FLAG",
                    "#FLG02",
                    "PWR_FLAG",
                    "150 46.19 0",
                    "(unit 1)"
                )
            ),
        );
        let plain = read(&text);
        let read = read(&flagged);
        assert!(!read.schematic.nets.values().any(|n| n.name == "PWR_FLAG"));
        assert_eq!(read.schematic.nets.len(), plain.schematic.nets.len());
        assert_eq!(read.schematic.parts.len(), plain.schematic.parts.len());
        assert!(!read.schematic.pin_kinds.is_empty());
    }

    #[test]
    fn the_schematic_read_is_consistent_for_the_model() {
        let r = read(&root_v6());
        let problems: Vec<String> = r
            .schematic
            .validate()
            .iter()
            .filter(|d| d.severity == eh3d_diagnostic::Severity::Error)
            .map(|d| d.message.clone())
            .collect();
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn placed_parts_and_pins_are_in_the_orientation_of_the_model() {
        let r = read(&root_v6());
        let s = &r.schematic;
        let r1 = s.parts.values().find(|p| p.refdes == "R1").unwrap();
        let placement = r1.placement.unwrap();
        // y is turned: the part at y = 50 in the file is at y = -50
        assert_eq!(placement.at.x_nm.get(), 100_000_000);
        assert_eq!(placement.at.y_nm.get(), -50_000_000);
        assert_eq!(placement.rotation.get(), 0);
        let pins: Vec<(&str, i64)> = s.symbols[&r1.symbol]
            .pins
            .values()
            .map(|p| (p.number.as_str(), p.at.unwrap().y_nm.get()))
            .collect();
        assert!(pins.contains(&("1", 3_810_000)));
        assert!(pins.contains(&("2", -3_810_000)));
        // the units of U1 are one part with both pins, the second placed relative to the first
        let u1 = s.parts.values().find(|p| p.refdes == "U1").unwrap();
        let mut offsets: Vec<(String, i64, i64)> = s.symbols[&u1.symbol]
            .pins
            .values()
            .map(|p| {
                let at = p.at.unwrap();
                (p.number.clone(), at.x_nm.get(), at.y_nm.get())
            })
            .collect();
        offsets.sort();
        assert_eq!(
            offsets,
            vec![
                ("1".to_owned(), -2_540_000, 0),
                ("2".to_owned(), 27_460_000, 0)
            ]
        );
        assert_eq!(s.symbols[&u1.symbol].name, "Device:Dual (units merged)");
    }

    #[test]
    fn the_footprint_names_and_the_quality_report_are_kept() {
        let r = read(&root_v6());
        assert_eq!(r.footprint_names.len(), 3);
        let q = |list: &[eh3d_phoenix_hub::QualityItem], name: &str| {
            list.iter().find(|i| i.category == name).map(|i| i.count)
        };
        assert_eq!(q(&r.quality.kept, "parts"), Some(3));
        assert_eq!(q(&r.quality.kept, "nets"), Some(3));
        assert_eq!(q(&r.quality.dropped, "no-connect flags"), Some(1));
        assert_eq!(
            q(&r.quality.dropped, "bus lines with no bus label"),
            Some(1)
        );
        assert!(r
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-013")));
        // the sheet could not be read without a loader: it is only listed
        assert!(r.sheet_files.contains(&"sub.kicad_sch".to_owned()));
    }

    #[test]
    fn a_hierarchical_label_joins_the_net_of_the_sheet_pin_above() {
        let r = read_with_child(&root_v6(), Some(child_v6()));
        let s = &r.schematic;
        assert_eq!(r.sheets_read, 2);
        assert_eq!(s.sheets.len(), 2);
        assert_eq!(
            net_of(s, "/SIG"),
            vec![("R1", "1"), ("R2", "1"), ("R3", "1")]
        );
        // the power symbol of the child is global
        assert_eq!(
            net_of(s, "GND"),
            vec![("R1", "2"), ("R2", "2"), ("R3", "2")]
        );
        assert!(s.sheets.values().any(|sheet| sheet.name == "Sub"));
    }

    #[test]
    fn the_sheet_symbol_its_pin_and_the_port_of_the_sheet_are_kept() {
        let r = read_with_child(&root_v6(), Some(child_v6()));
        let s = &r.schematic;
        assert_eq!(s.sheet_blocks.len(), 1);
        let block = s.sheet_blocks.values().next().unwrap();
        assert_eq!(block.name, "Sub");
        assert_eq!(s.sheets[&block.child].name, "Sub");
        assert_ne!(block.sheet, block.child);
        assert_eq!(block.width.get(), 20_000_000);
        assert_eq!(block.height.get(), 10_000_000);
        // the file's y axis points down, the model's up: the corner is the lower left one
        assert_eq!(block.at, Point::from_nm(150_000_000, -50_000_000).unwrap());
        assert_eq!(s.hier_pins.len(), 1);
        let pin = s.hier_pins.values().next().unwrap();
        assert_eq!((pin.name.as_str(), pin.dir), ("IN", PortDir::Input));
        assert_eq!(pin.at, Point::from_nm(150_000_000, -46_190_000).unwrap());
        assert_eq!(s.sheet_ports.len(), 1);
        let port = s.sheet_ports.values().next().unwrap();
        assert_eq!(port.name, "IN");
        assert_eq!(port.sheet, block.child);
        // the structure agrees with itself: the pin has its port
        let problems = s.hier_problems(&eh3d_phoenix_schematic::HierConfig::default());
        assert!(problems.is_empty(), "{problems:?}");
        // a sheet that could not be read is only listed: no symbol is kept for it
        let alone = read(&root_v6());
        assert!(alone.schematic.sheet_blocks.is_empty());
        assert!(alone.schematic.hier_pins.is_empty());
    }

    #[test]
    fn a_missing_or_damaged_sheet_is_reported_and_the_rest_is_read() {
        let r = read_with_child(&root_v6(), None);
        assert_eq!(r.sheets_read, 1);
        assert!(r
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-008")));
        let r = read_with_child(
            &root_v6(),
            Some("(kicad_sch (version 20211123) (wire".to_owned()),
        );
        assert_eq!(r.sheets_read, 1);
        assert!(r
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-004")));
        let r = read_with_child(
            &root_v6(),
            Some("(kicad_pcb (version 20211014))".to_owned()),
        );
        assert!(r
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-003")));
        assert_eq!(net_of(&r.schematic, "/SIG").len(), 2);
    }

    #[test]
    fn a_sheet_that_leaves_the_folder_or_contains_itself_is_not_followed() {
        let text = root_v6().replace("sub.kicad_sch", "../outside.kicad_sch");
        let mut ids = crate::sequential_ids().unwrap();
        let mut asked: Vec<String> = Vec::new();
        let mut loader = |name: &str| -> Option<Vec<u8>> {
            asked.push(name.to_owned());
            None
        };
        let r = read_schematic_with_sheets(
            text.as_bytes(),
            &KicadSettings::default(),
            &mut ids,
            &mut loader,
        )
        .unwrap();
        assert!(asked.is_empty());
        assert_eq!(r.sheets_read, 1);
        // a sheet that names itself stops at the first level
        let looping = child_v6().replace(
            "(hierarchical_label",
            r#"(sheet (at 0 0) (size 1 1) (property "Sheet name" "Again" (id 0) (at 0 0 0)) (property "Sheet file" "sub.kicad_sch" (id 1) (at 0 0 0)))
  (hierarchical_label"#,
        );
        let r = read_with_child(&root_v6(), Some(looping));
        assert_eq!(r.sheets_read, 2);
        assert!(r
            .diagnostics
            .iter()
            .any(|d| d.message.contains("contains itself")));
    }

    #[test]
    fn the_depth_and_the_number_of_sheets_follow_the_settings() {
        let mut ids = crate::sequential_ids().unwrap();
        let settings = KicadSettings {
            max_sheet_depth: 1,
            ..KicadSettings::default()
        };
        let looping = child_v6().replace(
            "(hierarchical_label",
            r#"(sheet (at 0 0) (size 1 1) (property "Sheet name" "Deeper" (id 0) (at 0 0 0)) (property "Sheet file" "deeper.kicad_sch" (id 1) (at 0 0 0)))
  (hierarchical_label"#,
        );
        let mut loader = |name: &str| -> Option<Vec<u8>> {
            match name {
                "sub.kicad_sch" => Some(looping.clone().into_bytes()),
                "deeper.kicad_sch" => Some(child_v6().into_bytes()),
                _ => None,
            }
        };
        let r = read_schematic_with_sheets(root_v6().as_bytes(), &settings, &mut ids, &mut loader)
            .unwrap();
        assert_eq!(r.sheets_read, 2);
        assert!(r
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-002")));
        let one = KicadSettings {
            max_sheets: 1,
            ..KicadSettings::default()
        };
        let mut loader = |_: &str| -> Option<Vec<u8>> { Some(child_v6().into_bytes()) };
        let r =
            read_schematic_with_sheets(root_v6().as_bytes(), &one, &mut ids, &mut loader).unwrap();
        assert_eq!(r.sheets_read, 1);
    }

    #[test]
    fn a_mirrored_symbol_gets_a_mirrored_copy_and_a_turned_one_moves_its_pins() {
        let text = format!(
            r#"(kicad_sch (version 20230121) (generator eeschema) (paper "A4")
  {LIBS}
  (wire (pts (xy 100 53.81) (xy 90 53.81)) (stroke (width 0) (type default)) (uuid "w"))
  (label "A" (at 90 53.81 0) (effects (font (size 1.27 1.27))) (uuid "l"))
  (wire (pts (xy 150 46.19) (xy 140 46.19)) (stroke (width 0) (type default)) (uuid "w2"))
  (label "B" (at 140 46.19 0) (effects (font (size 1.27 1.27))) (uuid "l2"))
  {a}
  {b}
  {c})"#,
            a = placed_symbol("Device:R", "R1", "1k", "100 50 0", "(mirror x)"),
            b = placed_symbol("Device:R", "R2", "1k", "100 50 0", ""),
            c = placed_symbol("Device:R", "R3", "1k", "146.19 46.19 90", ""),
        );
        // R1 is mirrored about the x axis, so its pin 1 is at the bottom, at (100, 53.81), where the
        // wire joins it to the label A. R3 is turned by 90 degrees, so its two pins are on the
        // horizontal wire of the label B
        let r = read(&text);
        let s = &r.schematic;
        let symbols: Vec<&str> = s.symbols.values().map(|x| x.name.as_str()).collect();
        assert_eq!(symbols.iter().filter(|n| **n == "Device:R").count(), 2);
        let a = net_of(s, "/A");
        assert_eq!(a, vec![("R1", "1"), ("R2", "2")]);
        assert_eq!(net_of(s, "/B"), vec![("R3", "1"), ("R3", "2")]);
        let rot = s.parts.values().find(|p| p.refdes == "R3").unwrap();
        assert_eq!(rot.placement.unwrap().rotation.get(), 90_000_000);
    }

    #[test]
    fn rotations_that_are_not_right_angles_are_rounded_and_reported() {
        let text = format!(
            r#"(kicad_sch (version 20230121) (generator eeschema) (paper "A4")
  {LIBS}
  {a})"#,
            a = placed_symbol("Device:R", "R1", "1k", "10 10 80", ""),
        );
        let r = read(&text);
        let p = r.schematic.parts.values().next().unwrap();
        assert_eq!(p.placement.unwrap().rotation.get(), 90_000_000);
        assert!(r
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-007")));
    }

    #[test]
    fn kicad_8_instances_give_the_reference_of_an_unannotated_property() {
        let text = format!(
            r#"(kicad_sch (version 20231120) (generator "eeschema") (generator_version "8.0") (paper "A4")
  {LIBS}
  (symbol (lib_id "Device:R") (at 100 50 0) (unit 1) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no) (uuid "x")
    (property "Reference" "R?" (at 0 0 0) (effects (font (size 1.27 1.27))))
    (property "Value" "2k2" (at 0 0 0) (effects (font (size 1.27 1.27))))
    (instances (project "demo" (path "/00000000" (reference "R9") (unit 1)))))
  (sheet_instances (path "/" (page "1"))))"#
        );
        let r = read(&text);
        assert_eq!(r.schematic.parts.values().next().unwrap().refdes, "R9");
        assert!(r
            .diagnostics
            .iter()
            .all(|d| d.code.as_deref() != Some("PHOENIX-KICAD-009")));
    }

    #[test]
    fn a_label_with_an_overbar_joins_what_bears_it() {
        let text = format!(
            r#"(kicad_sch (version 20230121) (generator eeschema) (paper "A4")
  {LIBS}
  (wire (pts (xy 100 46.19) (xy 110 46.19)) (stroke (width 0) (type default)) (uuid "w1"))
  (wire (pts (xy 120 46.19) (xy 130 46.19)) (stroke (width 0) (type default)) (uuid "w2"))
  (label "~{{RESET}}" (at 105 46.19 0) (effects (font (size 1.27 1.27))) (uuid "l1"))
  (label "~{{RESET}}" (at 125 46.19 0) (effects (font (size 1.27 1.27))) (uuid "l2"))
  {a}
  {b})"#,
            a = placed_symbol("Device:R", "R1", "1k", "100 50 0", ""),
            b = placed_symbol("Device:R", "R2", "1k", "120 50 0", ""),
        );
        let r = read(&text);
        let net = r
            .schematic
            .nets
            .values()
            .find(|n| n.name == "/~{RESET}")
            .expect("a net with the name of the label");
        assert_eq!(net.pins.len(), 2);
    }

    #[test]
    fn a_symbol_changed_in_the_schematic_is_read_from_its_own_definition() {
        let changed = r##"(symbol "R_1" (in_bom yes) (on_board yes)
      (property "Reference" "R" (id 0) (at 0 0 0) (effects (font (size 1.27 1.27))))
      (symbol "R_1_1_1"
        (pin passive line (at 0 3.81 270) (length 1.27) (name "~" (effects (font (size 1 1)))) (number "7" (effects (font (size 1 1)))))
        (pin passive line (at 0 -3.81 90) (length 1.27) (name "~" (effects (font (size 1 1)))) (number "8" (effects (font (size 1 1)))))))
  )"##;
        let libs = format!("{}{changed}", LIBS.trim_end().strip_suffix(')').unwrap());
        let placed = placed_symbol("Device:R", "R1", "1k", "100 50 0", "").replacen(
            "(lib_id",
            "(lib_name \"R_1\") (lib_id",
            1,
        );
        let text = format!(
            r#"(kicad_sch (version 20230121) (generator eeschema) (paper "A4")
  {libs}
  {placed})"#
        );
        let r = read(&text);
        let part = r.schematic.parts.values().next().expect("the part");
        let symbol = &r.schematic.symbols[&part.symbol];
        let mut numbers: Vec<&str> = symbol.pins.values().map(|p| p.number.as_str()).collect();
        numbers.sort_unstable();
        assert_eq!(numbers, ["7", "8"]);
    }

    #[test]
    fn a_symbol_that_is_not_in_the_library_is_reported() {
        let text = r#"(kicad_sch (version 20211123) (generator eeschema) (paper "A4")
  (lib_symbols)
  (symbol (lib_id "Nope:X") (at 1 1 0) (unit 1) (uuid "x") (property "Reference" "X1" (id 0) (at 0 0 0))))"#;
        let r = read(text);
        assert!(r.schematic.parts.is_empty());
        assert!(r
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-008") && d.line == 3));
    }

    #[test]
    fn damaged_schematics_are_refused_or_read_with_notes_and_never_panic() {
        let mut ids = crate::sequential_ids().unwrap();
        let s = KicadSettings::default();
        let text = root_v6();
        let e = read_schematic(&text.as_bytes()[..text.len() / 2], &s, &mut ids).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-004"));
        let e = read_schematic(b"(kicad_pcb (version 20211014))", &s, &mut ids).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-003"));
        let bad_numbers = r#"(kicad_sch (version 20211123) (generator eeschema)
  (wire (pts (xy a 1) (xy 2 2)))
  (wire (pts (xy 1 1)))
  (junction (at x y))
  (label "L")
  (label (at 1 1 0))
  (sheet (property "Sheet name" "S")))"#;
        let r = read_schematic(bad_numbers.as_bytes(), &s, &mut ids).unwrap();
        let bad = r
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some("PHOENIX-KICAD-005"))
            .count();
        assert_eq!(bad, 6);
        // every cut of a valid file is an error or a schematic, never a panic
        for cut in (0..text.len()).step_by(97) {
            if text.is_char_boundary(cut) {
                let _ = read_schematic(&text.as_bytes()[..cut], &s, &mut ids);
            }
        }
    }

    #[test]
    fn a_label_that_names_a_bus_is_counted_and_does_not_make_a_net() {
        assert!(is_bus_name("D[0..7]"));
        assert!(is_bus_name("USB{DP DM}"));
        assert!(!is_bus_name("D3"));
        assert!(!is_bus_name("A[3]"));
        assert!(!is_bus_name("~{RESET}"));
        assert!(!is_bus_name("A{slash}"));
        assert!(!is_bus_name("~{CS}{slash}~{EN}"));
        assert!(is_bus_name("{~{RD} ~{WR}}"));
        assert!(is_bus_name("~{D[0..7]}"));
        let text = format!(
            r#"(kicad_sch (version 20230121) (generator eeschema) (paper "A4")
  {LIBS}
  (wire (pts (xy 100 46.19) (xy 120 46.19)) (stroke (width 0) (type default)) (uuid "w"))
  (label "D[0..3]" (at 110 46.19 0) (effects (font (size 1.27 1.27))) (uuid "l"))
  {a}
  {b})"#,
            a = placed_symbol("Device:R", "R1", "1k", "100 50 0", ""),
            b = placed_symbol("Device:R", "R2", "1k", "120 50 0", ""),
        );
        let r = read(&text);
        assert_eq!(r.schematic.nets.len(), 1);
        assert_eq!(
            r.schematic.nets.values().next().unwrap().name,
            "Net-(R1-Pad1)"
        );
        // the label is a bus of the sheet now, with its members
        assert_eq!(r.schematic.buses.len(), 1);
        let bus = r.schematic.buses.values().next().unwrap();
        assert_eq!(bus.spec, "D[0..3]");
        let id = *r.schematic.buses.keys().next().unwrap();
        assert_eq!(
            r.schematic.bus_member_names(id).unwrap(),
            vec!["D0", "D1", "D2", "D3"]
        );
        let kept = r
            .quality
            .kept
            .iter()
            .find(|i| i.category == "buses")
            .map(|i| i.count);
        assert_eq!(kept, Some(1));
    }

    #[test]
    fn the_line_of_a_bus_is_kept_as_its_path_from_the_label() {
        // a label at the first point, one at the last point (read backwards), one in the middle of
        // a piece (the piece before it is lost and counted), and a line that no label sits on
        let text = format!(
            r#"(kicad_sch (version 20230121) (generator eeschema) (paper "A4")
  {LIBS}
  (bus (pts (xy 50 20) (xy 50 60) (xy 80 60)) (stroke (width 0) (type default)) (uuid "b1"))
  (label "A[0..1]" (at 50 20 0) (effects (font (size 1.27 1.27))) (uuid "l1"))
  (bus (pts (xy 10 10) (xy 10 30)) (stroke (width 0) (type default)) (uuid "b2"))
  (label "B[0..1]" (at 10 30 0) (effects (font (size 1.27 1.27))) (uuid "l2"))
  (bus (pts (xy 20 80) (xy 20 100) (xy 40 100)) (stroke (width 0) (type default)) (uuid "b3"))
  (label "C[0..1]" (at 20 90 0) (effects (font (size 1.27 1.27))) (uuid "l3"))
  (bus (pts (xy 90 90) (xy 95 90)) (stroke (width 0) (type default)) (uuid "b4"))
  {a})"#,
            a = placed_symbol("Device:R", "R1", "1k", "100 50 0", ""),
        );
        let r = read(&text);
        let s = &r.schematic;
        let p = |x: i64, y: i64| to_model((x * 1_000_000, y * 1_000_000)).unwrap();
        let path_of = |spec: &str| {
            s.buses
                .values()
                .find(|b| b.spec == spec)
                .map(|b| b.path.clone())
                .unwrap()
        };
        assert_eq!(path_of("A[0..1]"), vec![p(50, 60), p(80, 60)]);
        assert_eq!(path_of("B[0..1]"), vec![p(10, 10)]);
        assert_eq!(path_of("C[0..1]"), vec![p(20, 100), p(40, 100)]);
        let count = |name: &str| {
            r.quality
                .dropped
                .iter()
                .find(|i| i.category == name)
                .map(|i| i.count)
        };
        assert_eq!(count("pieces of a bus line before its label"), Some(1));
        assert_eq!(count("bus lines with no bus label"), Some(1));
        assert_eq!(s.bus_join, Some(eh3d_phoenix_schematic::BusJoin::Pins));
    }

    #[test]
    fn bus_entries_become_entries_of_the_bus_whose_member_they_carry() {
        // the bus D[0..3] and USB{DP DM}; an entry ending on the label D2, an entry ending on a
        // wire whose far end has the label USB.DM, an entry with no label, and an entry for a
        // member that no bus has
        let text = format!(
            r#"(kicad_sch (version 20230121) (generator eeschema) (paper "A4")
  {LIBS}
  (bus (pts (xy 50 20) (xy 50 60)) (stroke (width 0) (type default)) (uuid "b"))
  (label "D[0..3]" (at 50 20 0) (effects (font (size 1.27 1.27))) (uuid "l1"))
  (label "USB{{DP DM}}" (at 50 70 0) (effects (font (size 1.27 1.27))) (uuid "l2"))
  (bus_entry (at 50 30) (size 2.54 2.54) (stroke (width 0) (type default)) (uuid "e1"))
  (label "D2" (at 52.54 32.54 0) (effects (font (size 1.27 1.27))) (uuid "l3"))
  (bus_entry (at 50 40) (size 2.54 2.54) (stroke (width 0) (type default)) (uuid "e2"))
  (wire (pts (xy 52.54 42.54) (xy 60 42.54)) (stroke (width 0) (type default)) (uuid "w"))
  (label "USB.DM" (at 60 42.54 0) (effects (font (size 1.27 1.27))) (uuid "l4"))
  (bus_entry (at 50 50) (size 2.54 2.54) (stroke (width 0) (type default)) (uuid "e3"))
  (bus_entry (at 50 56) (size 2.54 2.54) (stroke (width 0) (type default)) (uuid "e4"))
  (label "ZZ" (at 52.54 58.54 0) (effects (font (size 1.27 1.27))) (uuid "l5"))
  {a}
  {b})"#,
            a = placed_symbol("Device:R", "R1", "1k", "100 50 0", ""),
            b = placed_symbol("Device:R", "R2", "1k", "120 50 0", ""),
        );
        let r = read(&text);
        let s = &r.schematic;
        assert_eq!(s.buses.len(), 2);
        assert_eq!(s.bus_entries.len(), 2);
        let mut members: Vec<(&str, &str)> = s
            .bus_entries
            .values()
            .map(|e| (s.buses[&e.bus].spec.as_str(), e.member.as_str()))
            .collect();
        members.sort_unstable();
        assert_eq!(members, vec![("D[0..3]", "D2"), ("USB{DP DM}", "USB.DM")]);
        // the buses and their entries are consistent with the checks of the schematic
        assert!(s
            .bus_problems()
            .iter()
            .all(|d| d.code.as_deref() != Some("PHOENIX-BUS-006")));
        let count = |name: &str| {
            r.quality
                .dropped
                .iter()
                .find(|i| i.category == name)
                .map(|i| i.count)
        };
        assert_eq!(count("bus entries with no net label at their end"), Some(1));
        assert_eq!(
            count("bus entries whose member is in no bus of the sheet"),
            Some(1)
        );
    }

    #[test]
    fn an_unconnected_pin_alone_has_no_net_and_unnamed_nets_are_named_after_a_pin() {
        let text = format!(
            r#"(kicad_sch (version 20230121) (generator eeschema) (paper "A4")
  {LIBS}
  (wire (pts (xy 100 46.19) (xy 120 46.19)) (stroke (width 0) (type default)) (uuid "w"))
  {a}
  {b})"#,
            a = placed_symbol("Device:R", "R1", "1k", "100 50 0", ""),
            b = placed_symbol("Device:R", "R2", "1k", "120 50 0", ""),
        );
        let r = read(&text);
        let s = &r.schematic;
        assert_eq!(s.nets.len(), 1);
        assert_eq!(s.nets.values().next().unwrap().name, "Net-(R1-Pad1)");
    }
}
