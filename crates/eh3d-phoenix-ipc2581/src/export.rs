// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/src/export.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The IPC-2581 file of a board, a subset of revision C.
//!
//! The document is built as a tree of elements (the XML tree of `eh3d-phoenix-eagle`, which
//! escapes every text and attribute) and written with two spaces of indent. The same board and
//! settings always give the same bytes: the order of everything is fixed, the numbers are the
//! integers of the model written as millimetres with up to six decimals, and the date is the
//! setting `origination`, not the clock.
//!
//! **What is written:** the layers (copper with their side from the order of the stack, silkscreen,
//! solder mask and paste as declared layers without features), the outline with its cutouts, the
//! standard shapes and the padstacks (shape, drill, plating and layers), the footprints as
//! packages (the arcs of the outline are curve steps), the placed parts, the nets with their pins, and for each copper layer the pads, the
//! vias, the tracks (with arcs) and the outlines of the zones, grouped by net, the lines of the
//! dimensions and their texts on a layer of the function DOCUMENT, and a basic bill of materials.
//! After each zone come the keep-aways of the clearance around the copper of other nets, as a set
//! of negative polarity (see the module `isolation`), so that a program that reads a zone as filled
//! copper does not cover the pads, tracks and vias of other nets.
//! The silkscreen is written as the lines it prints (the module `legend`).
//! **What is left out** is reported (`PHOENIX-IPC2581-006`): the thermal reliefs, the pull-back from the board edge (unless `zone_edge_clearance_nm` is set) and the
//! islands of the zones, the texts of the
//! dimensions when the settings say so, the other documentation layers and the stack-up.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use eh3d_phoenix_board::connectivity::pad_position;
use eh3d_phoenix_board::zone_order::{pour_order, pours_too_close};
use eh3d_phoenix_board::{
    Board, Footprint, Id, LayerKind, Pad, PadRef, PadShape, Segment, Side, SilkItem, Track, Via,
    Zone,
};
use eh3d_phoenix_eagle::Element;
use eh3d_phoenix_model::{Point, Udeg};
use serde::Serialize;

use crate::codes::{
    Finding, Ipc2581Error, Severity, LEFT_OUT, LIMIT_EXCEEDED, NO_OUTLINE, PAD_NO_LAYER,
    ZONES_OVERLAP, ZONES_TOO_CLOSE, ZONE_CUT_BACK, ZONE_EDGE_PULL_BACK, ZONE_ISOLATION,
};
use crate::settings::Ipc2581Settings;

mod isolation;
mod legend;

/// The name of the format of the JSON summary.
pub const SUMMARY_FORMAT: &str = "phoenix-ipc2581/1";

/// What the file holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Summary {
    /// The name of the format of this summary.
    pub format: &'static str,
    /// The name of the board.
    pub name: String,
    /// The layers declared.
    pub layers: usize,
    /// The copper layers among them.
    pub copper_layers: usize,
    /// The placed parts.
    pub components: usize,
    /// The footprints written as packages.
    pub packages: usize,
    /// The padstacks.
    pub padstacks: usize,
    /// The pads of the parts written on the copper layers.
    pub pads: usize,
    /// The vias.
    pub vias: usize,
    /// The tracks written.
    pub tracks: usize,
    /// The zones written, as outlines.
    pub zones: usize,
    /// The dimensions written, as lines.
    pub dimensions: usize,
    /// The texts of the dimensions written.
    pub dimension_texts: usize,
    /// The nets.
    pub nets: usize,
    /// The lines of the bill of materials.
    pub bom_lines: usize,
    /// The size of the file in bytes.
    pub bytes: usize,
}

/// The file and what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ipc2581 {
    /// The XML text of the file.
    pub xml: String,
    /// What it holds.
    pub summary: Summary,
    /// What was left out or could not be written.
    pub findings: Vec<Finding>,
}

// ---------------------------------------------------------------------------------------------
// the small tools

/// A length in nanometres as millimetres with up to six decimals and no trailing zeros.
pub fn mm(nm: i64) -> String {
    decimal(nm)
}

/// An angle in micro-degrees as degrees with up to six decimals and no trailing zeros.
pub fn degrees(udeg: i64) -> String {
    decimal(udeg)
}

fn decimal(value: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let a = value.unsigned_abs();
    let mut text = format!("{}.{:06}", a / 1_000_000, a % 1_000_000);
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    format!("{sign}{text}")
}

fn el(name: &str) -> Element {
    Element {
        name: name.to_owned(),
        ..Element::default()
    }
}

trait Build {
    fn with(self, key: &str, value: impl Into<String>) -> Self;
    fn push(self, child: Element) -> Self;
}

impl Build for Element {
    fn with(mut self, key: &str, value: impl Into<String>) -> Self {
        self.attrs.push((key.to_owned(), value.into()));
        self
    }

    fn push(mut self, child: Element) -> Self {
        self.children.push(child);
        self
    }
}

fn point_attrs(name: &str, p: Point) -> Element {
    el(name)
        .with("x", mm(p.x_nm.get()))
        .with("y", mm(p.y_nm.get()))
}

fn yes(flag: bool) -> &'static str {
    if flag {
        "true"
    } else {
        "false"
    }
}

/// A closed polygon: the first point, a step to each of the others and a step back to the first.
fn polygon_steps(parent: Element, points: &[Point]) -> Element {
    let mut parent = parent;
    let Some(first) = points.first() else {
        return parent;
    };
    parent = parent.push(point_attrs("PolyBegin", *first));
    for p in &points[1..] {
        parent = parent.push(point_attrs("PolyStepSegment", *p));
    }
    parent.push(point_attrs("PolyStepSegment", *first))
}

/// The centre of an arc from its end points and its signed sweep in micro-degrees, in
/// nanometres as floats; `None` for an arc that has no shape.
fn arc_centre(start: Point, end: Point, sweep_udeg: i64) -> Option<(f64, f64)> {
    let (ax, ay) = (start.x_nm.get() as f64, start.y_nm.get() as f64);
    let (bx, by) = (end.x_nm.get() as f64, end.y_nm.get() as f64);
    let (dx, dy) = (bx - ax, by - ay);
    let chord = (dx * dx + dy * dy).sqrt();
    let theta = (sweep_udeg.unsigned_abs() as f64) / 1_000_000.0 * PI / 180.0;
    let sin_half = (theta / 2.0).sin();
    if chord == 0.0 || !theta.is_finite() || sin_half.abs() < 1e-9 {
        return None;
    }
    let radius = chord / (2.0 * sin_half);
    let offset = radius * (theta / 2.0).cos();
    let (nx, ny) = (-dy / chord, dx / chord);
    let side = if sweep_udeg >= 0 { 1.0 } else { -1.0 };
    Some((
        (ax + bx) / 2.0 + side * nx * offset,
        (ay + by) / 2.0 + side * ny * offset,
    ))
}

// ---------------------------------------------------------------------------------------------
// shapes and padstacks

/// A standard shape of the dictionary, in nanometres.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Shape {
    Circle(i64),
    Rect(i64, i64),
    Oval(i64, i64),
    RoundRect(i64, i64, i64),
    /// The outline of the copper about the position of the pad, when it is not its plain shape.
    Contour(Vec<(i64, i64)>),
}

impl Shape {
    fn of(pad: &Pad) -> Shape {
        if pad.copper.is_some() {
            return Shape::Contour(
                pad.copper_ring()
                    .iter()
                    .map(|p| (p.x_nm.get(), p.y_nm.get()))
                    .collect(),
            );
        }
        match pad.shape {
            PadShape::Circle { diameter } => Shape::Circle(diameter.get()),
            PadShape::Rect { width, height } => match pad.corner_radius_nm() {
                Some(r) => Shape::RoundRect(width.get(), height.get(), r),
                None => Shape::Rect(width.get(), height.get()),
            },
            PadShape::Oblong { width, height } => Shape::Oval(width.get(), height.get()),
        }
    }

    fn id(&self) -> String {
        match *self {
            Shape::Circle(d) => format!("C_{}", mm(d)),
            Shape::Rect(w, h) => format!("R_{}x{}", mm(w), mm(h)),
            Shape::Oval(w, h) => format!("O_{}x{}", mm(w), mm(h)),
            Shape::RoundRect(w, h, r) => format!("RR_{}x{}_{}", mm(w), mm(h), mm(r)),
            Shape::Contour(ref points) => {
                // the same outline gets the same name in every run (FNV-1a over the corners)
                let bytes = points.iter().flat_map(|(x, y)| [*x, *y]);
                let hash = bytes
                    .flat_map(i64::to_le_bytes)
                    .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
                        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
                    });
                format!("CT_{hash:016x}")
            }
        }
    }

    fn element(&self) -> Element {
        let shape = match *self {
            Shape::Circle(d) => el("Circle").with("diameter", mm(d)),
            Shape::Rect(w, h) => el("RectCenter").with("width", mm(w)).with("height", mm(h)),
            Shape::Oval(w, h) => el("Oval").with("width", mm(w)).with("height", mm(h)),
            Shape::RoundRect(w, h, r) => el("RectRound")
                .with("width", mm(w))
                .with("height", mm(h))
                .with("radius", mm(r))
                .with("upperRight", "true")
                .with("upperLeft", "true")
                .with("lowerRight", "true")
                .with("lowerLeft", "true"),
            Shape::Contour(ref points) => {
                let corners: Vec<Point> = points
                    .iter()
                    .filter_map(|(x, y)| Point::from_nm(*x, *y).ok())
                    .collect();
                el("Contour").push(polygon_steps(el("Polygon"), &corners))
            }
        };
        el("EntryStandard").with("id", self.id()).push(shape)
    }

    /// The half extent in x and y, in nanometres.
    fn half_box(&self) -> (i64, i64) {
        match *self {
            Shape::Circle(d) => (d / 2, d / 2),
            Shape::Rect(w, h) | Shape::Oval(w, h) | Shape::RoundRect(w, h, _) => (w / 2, h / 2),
            Shape::Contour(ref points) => (
                points
                    .iter()
                    .map(|p| p.0.saturating_abs())
                    .max()
                    .unwrap_or(0),
                points
                    .iter()
                    .map(|p| p.1.saturating_abs())
                    .max()
                    .unwrap_or(0),
            ),
        }
    }
}

/// What makes two padstacks the same.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct StackKey {
    shape: Shape,
    drill_nm: Option<i64>,
    plated: bool,
    layers: Vec<String>,
}

/// The definition of a padstack: its hole and its pad on each layer.
fn pad_stack_def(key: &StackKey, id: &str) -> Element {
    let mut stack = el("PadStackDef").with("name", id.to_owned());
    if let Some(drill) = key.drill_nm {
        stack = stack.push(
            el("PadstackHoleDef")
                .with("name", format!("H_{}", mm(drill)))
                .with("diameter", mm(drill))
                .with(
                    "platingStatus",
                    if key.plated { "PLATED" } else { "NONPLATED" },
                )
                .with("plusTol", "0")
                .with("minusTol", "0")
                .with("x", "0")
                .with("y", "0"),
        );
    }
    for layer in &key.layers {
        stack = stack.push(
            el("PadstackPadDef")
                .with("layerRef", layer.clone())
                .with("padUse", "REGULAR")
                .push(el("Location").with("x", "0").with("y", "0"))
                .push(el("StandardPrimitiveRef").with("id", key.shape.id())),
        );
    }
    stack
}

/// The number of each line of the bill (by value and footprint): the value alone when no other
/// line has it, so that a reader that takes the number for the value gets it back; otherwise the
/// value with the footprint. A line with no value is named by its footprint. No two are alike.
fn part_numbers<'a>(
    keys: impl Iterator<Item = &'a (String, String)>,
) -> BTreeMap<(String, String), String> {
    let keys: Vec<&(String, String)> = keys.collect();
    let mut uses: BTreeMap<&str, usize> = BTreeMap::new();
    for (value, _) in &keys {
        *uses.entry(value.as_str()).or_default() += 1;
    }
    let wanted: Vec<String> = keys
        .iter()
        .map(
            |(value, footprint)| match (value.is_empty(), footprint.is_empty()) {
                (true, true) => "NONE".to_owned(),
                (true, false) => footprint.clone(),
                (false, true) => value.clone(),
                (false, false) if uses[value.as_str()] == 1 => value.clone(),
                (false, false) => format!("{value}_{footprint}"),
            },
        )
        .collect();
    let all: BTreeSet<String> = wanted.iter().cloned().collect();
    let mut taken = BTreeSet::new();
    keys.into_iter()
        .zip(wanted)
        .map(|(key, name)| (key.clone(), unused(&name, &mut taken, &all)))
        .collect()
}

/// The parts of one group of the bill of materials: reference, pin count and side.
type Members<'a> = Vec<(&'a str, usize, Side)>;

/// One layer of the file.
struct FileLayer {
    id: Id,
    name: String,
    function: &'static str,
    side: &'static str,
    copper: bool,
}

fn file_layers(board: &Board, with_dimensions: bool) -> Vec<FileLayer> {
    let mut out = Vec::new();
    let coppers: Vec<Id> = if board.copper_stack.is_empty() {
        board
            .layers
            .iter()
            .filter(|(_, l)| l.kind == LayerKind::Copper)
            .map(|(id, _)| *id)
            .collect()
    } else {
        board
            .copper_stack
            .iter()
            .filter(|id| board.layers.contains_key(id))
            .copied()
            .collect()
    };
    for (i, id) in coppers.iter().enumerate() {
        let side = if i == 0 {
            "TOP"
        } else if i + 1 == coppers.len() {
            "BOTTOM"
        } else {
            "INTERNAL"
        };
        out.push(FileLayer {
            id: *id,
            name: board.layers[id].name.clone(),
            function: "CONDUCTOR",
            side,
            copper: true,
        });
    }
    for (id, layer) in &board.layers {
        let function = match layer.kind {
            LayerKind::Silkscreen => "SILKSCREEN",
            LayerKind::SolderMask => "SOLDERMASK",
            LayerKind::Paste => "SOLDERPASTE",
            // a documentation layer is written when a dimension is drawn on it
            LayerKind::Documentation
                if with_dimensions && board.dimensions.values().any(|d| d.layer == *id) =>
            {
                "DOCUMENT"
            }
            _ => continue,
        };
        let side = match layer.side {
            Some(Side::Top) => "TOP",
            Some(Side::Bottom) => "BOTTOM",
            None => "ALL",
        };
        out.push(FileLayer {
            id: *id,
            name: layer.name.clone(),
            function,
            side,
            copper: false,
        });
    }
    // a layer is named by its name, so two layers of one name get names of their own
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let wanted: BTreeSet<String> = out.iter().map(|l| l.name.clone()).collect();
    for layer in &mut out {
        layer.name = unused(&layer.name, &mut taken, &wanted);
    }
    out
}

/// `name` the first time it is asked for; after that `name_2`, `name_3` and so on, skipping the
/// names that are `wanted` as they are.
fn unused(name: &str, taken: &mut BTreeSet<String>, wanted: &BTreeSet<String>) -> String {
    let mut found = name.to_owned();
    let mut n = 1_usize;
    while taken.contains(&found) || (found != name && wanted.contains(&found)) {
        n += 1;
        found = format!("{name}_{n}");
    }
    taken.insert(found.clone());
    found
}

/// What makes two footprints the same package: the pads by number, with their shape, place, turn,
/// hole and plating.
fn package_signature(footprint: &Footprint) -> Vec<String> {
    let mut pads: Vec<String> = footprint
        .pads
        .values()
        .map(|p| {
            format!(
                "{}|{}|{}|{}|{}|{:?}|{}|{:?}",
                p.number,
                Shape::of(p).id(),
                p.at.x_nm.get(),
                p.at.y_nm.get(),
                p.rotation.normalised().get(),
                p.drill.map(|d| d.get()),
                p.plated,
                p.long_slot().map(|s| (s.length.get(), s.upright))
            )
        })
        .collect();
    pads.sort();
    pads
}

/// The package name of every footprint that a part uses. Footprints of one name and the same pads
/// share one package; footprints of one name that differ are told apart as `name_2` and so on, so
/// that every part refers to its own pads.
fn package_names(board: &Board) -> BTreeMap<Id, String> {
    let used: BTreeSet<Id> = board.components.values().map(|c| c.footprint).collect();
    let mut found: Vec<(&str, Id)> = used
        .iter()
        .filter_map(|id| board.footprints.get(id).map(|f| (f.name.as_str(), *id)))
        .collect();
    found.sort();
    let wanted: BTreeSet<String> = found.iter().map(|(n, _)| (*n).to_owned()).collect();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut seen: BTreeMap<(&str, Vec<String>), String> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for (name, id) in found {
        let key = (name, package_signature(&board.footprints[&id]));
        let package = seen
            .entry(key)
            .or_insert_with(|| unused(name, &mut taken, &wanted))
            .clone();
        out.insert(id, package);
    }
    out
}

/// The board outline as a polygon whose edges that are arcs are curve steps.
fn outline_steps(board: &Board) -> Element {
    outline_path(el("Polygon"), board)
}

/// The steps of the outline of the board (the arcs as curve steps) added to `polygon`, which is a
/// `Polygon` for the profile and a `Polyline` for a line drawn along it.
fn outline_path(polygon: Element, board: &Board) -> Element {
    ring_path(polygon, &board.outline, &board.usable_outline_arcs())
}

/// The steps of a closed ring, the edges of `arcs` as curve steps.
fn ring_path(polygon: Element, ring: &[Point], arcs: &BTreeMap<usize, Udeg>) -> Element {
    let mut polygon = polygon;
    let n = ring.len();
    if let Some(first) = ring.first() {
        polygon = polygon.push(point_attrs("PolyBegin", *first));
    }
    for i in 0..n {
        let (start, end) = (ring[i], ring[(i + 1) % n]);
        let curve = arcs
            .get(&i)
            .and_then(|sweep| arc_centre(start, end, sweep.get()).map(|c| (c, sweep.get())));
        polygon = polygon.push(match curve {
            Some(((cx, cy), sweep)) => point_attrs("PolyStepCurve", end)
                .with("centerX", mm(cx.round() as i64))
                .with("centerY", mm(cy.round() as i64))
                .with("clockwise", yes(sweep < 0)),
            None => point_attrs("PolyStepSegment", end),
        });
    }
    polygon
}

fn pad_name(refdes: &str, number: &str) -> String {
    format!("{refdes}:{number}")
}

fn side_layer(layers: &[FileLayer], side: Side) -> Option<&FileLayer> {
    let mut coppers = layers.iter().filter(|l| l.copper);
    match side {
        Side::Top => coppers.next(),
        Side::Bottom => coppers.next_back(),
    }
}

// ---------------------------------------------------------------------------------------------
// the export

/// The IPC-2581 file of a board.
pub fn export(board: &Board, settings: &Ipc2581Settings) -> Result<Ipc2581, Ipc2581Error> {
    let items = board
        .components
        .len()
        .saturating_add(board.pad_nets.len())
        .saturating_add(board.tracks.len())
        .saturating_add(board.vias.len())
        .saturating_add(board.zones.len());
    if items > settings.max_items {
        return Err(Ipc2581Error::new(
            LIMIT_EXCEEDED,
            format!("{items} objects, the limit is {}", settings.max_items),
        ));
    }
    let layers = file_layers(board, settings.include_dimensions);
    let mut findings = Vec::new();
    let layer_index: BTreeMap<Id, usize> =
        layers.iter().enumerate().map(|(i, l)| (l.id, i)).collect();
    let net_name = |id: Id| board.nets.get(&id).map(|n| n.name.clone());

    // the components in the order of their references, and the pads they carry
    let mut parts: Vec<(Id, &eh3d_phoenix_board::Component)> =
        board.components.iter().map(|(id, c)| (*id, c)).collect();
    parts.sort_by(|a, b| a.1.refdes.cmp(&b.1.refdes).then(a.0.cmp(&b.0)));

    // padstacks: every distinct pad and via
    let mut stacks: BTreeSet<StackKey> = BTreeSet::new();
    let mut shapes: BTreeSet<Shape> = BTreeSet::new();
    let layer_names = |ids: &[Id]| -> Vec<String> {
        let mut found: Vec<usize> = ids
            .iter()
            .filter_map(|i| layer_index.get(i))
            .copied()
            .collect();
        found.sort_unstable();
        found.dedup();
        found
            .into_iter()
            .filter(|i| layers[*i].copper)
            .map(|i| layers[i].name.clone())
            .collect()
    };
    let pad_key = |pad: &Pad| StackKey {
        shape: Shape::of(pad),
        drill_nm: pad.drill.map(|d| d.get()),
        plated: pad.plated,
        layers: if pad.is_npth() {
            Vec::new()
        } else {
            layer_names(&pad.layers)
        },
    };
    for footprint in board.footprints.values() {
        for pad in footprint.pads.values() {
            shapes.insert(Shape::of(pad));
            stacks.insert(pad_key(pad));
        }
    }
    let copper_ids: Vec<Id> = layers.iter().filter(|l| l.copper).map(|l| l.id).collect();
    let via_layers = |via: &Via| -> Vec<Id> {
        let from = copper_ids.iter().position(|i| *i == via.from_layer);
        let to = copper_ids.iter().position(|i| *i == via.to_layer);
        match (from, to) {
            (Some(a), Some(b)) if !board.copper_stack.is_empty() => {
                copper_ids[a.min(b)..=a.max(b)].to_vec()
            }
            (Some(a), Some(b)) if a == b => vec![copper_ids[a]],
            (Some(a), Some(b)) => vec![copper_ids[a], copper_ids[b]],
            (Some(a), None) | (None, Some(a)) => vec![copper_ids[a]],
            (None, None) => Vec::new(),
        }
    };
    let via_key = |via: &Via| StackKey {
        shape: Shape::Circle(via.diameter.get()),
        drill_nm: Some(via.drill.get()),
        plated: true,
        layers: layer_names(&via_layers(via)),
    };
    for via in board.vias.values() {
        shapes.insert(Shape::Circle(via.diameter.get()));
        stacks.insert(via_key(via));
    }
    let stack_ids: BTreeMap<StackKey, String> = stacks
        .iter()
        .enumerate()
        .map(|(i, k)| (k.clone(), format!("PS{}", i + 1)))
        .collect();

    // the holes that are not plated are written in a drill layer of their own
    let drill_layer = board
        .components
        .values()
        .filter_map(|c| board.footprints.get(&c.footprint))
        .flat_map(|f| f.pads.values())
        .any(|p| p.is_npth() && p.drill.is_some())
        .then(|| {
            let wanted: BTreeSet<String> = layers.iter().map(|l| l.name.clone()).collect();
            let mut taken = wanted.clone();
            unused("Drill_NPTH", &mut taken, &wanted)
        });

    // ---- Content
    let mut content = el("Content")
        .with("roleRef", "Owner")
        .push(el("FunctionMode").with("mode", "USERDEF"))
        .push(el("StepRef").with("name", board.name.clone()));
    for layer in &layers {
        content = content.push(el("LayerRef").with("name", layer.name.clone()));
    }
    if let Some(name) = &drill_layer {
        content = content.push(el("LayerRef").with("name", name.clone()));
    }
    if settings.include_bom {
        content = content.push(el("BomRef").with("name", "Bom"));
    }
    let mut dictionary = el("DictionaryStandard").with("units", "MILLIMETER");
    for shape in &shapes {
        dictionary = dictionary.push(shape.element());
    }
    content = content.push(dictionary);

    // ---- the header and the history
    let header = el("LogisticHeader")
        .push(
            el("Role")
                .with("id", "Owner")
                .with("roleFunction", "SENDER"),
        )
        .push(el("Enterprise").with("id", "EH3D").with("code", "NONE"))
        .push(
            el("Person")
                .with("name", "EH3D-PHOENIX-PCB")
                .with("enterpriseRef", "EH3D")
                .with("roleRef", "Owner"),
        );
    let history = el("HistoryRecord")
        .with("number", "1")
        .with("origination", settings.origination.clone())
        .with("software", "EH3D-PHOENIX-PCB")
        .with("lastChange", settings.origination.clone())
        .push(
            el("FileRevision")
                .with("fileRevisionId", "1")
                .with("comment", "")
                .with("label", "")
                .push(
                    el("SoftwarePackage")
                        .with("name", "phoenix")
                        .with("vendor", "EH3D")
                        .with("revision", option_env!("CARGO_PKG_VERSION").unwrap_or("0"))
                        .push(el("Certification").with("certificationStatus", "ALPHA")),
                ),
        );

    let package_of = package_names(board);
    let package_name = |id: Id| package_of.get(&id).cloned().unwrap_or_default();

    // ---- the bill of materials
    // every placed part names its line of the bill, so the numbers are made even without one
    let mut groups: BTreeMap<(String, String), Members> = BTreeMap::new();
    for (_, c) in &parts {
        let fp = board.footprints.get(&c.footprint);
        let key = (c.value.clone(), package_name(c.footprint));
        groups.entry(key).or_default().push((
            c.refdes.as_str(),
            fp.map_or(0, |f| f.pads.len()),
            c.side,
        ));
    }
    let numbers = part_numbers(groups.keys());
    let mut bom_lines = 0;
    let bom = if settings.include_bom {
        bom_lines = groups.len();
        let mut bom = el("Bom").with("name", "Bom").push(
            el("BomHeader")
                .with("assembly", board.name.clone())
                .with("revision", "1")
                .push(el("StepRef").with("name", board.name.clone())),
        );
        for (key, members) in &groups {
            let (value, footprint) = key;
            let mut item = el("BomItem")
                .with("OEMDesignNumberRef", numbers[key].clone())
                .with("quantity", members.len().to_string())
                .with("pinCount", members[0].1.to_string())
                .with("category", "ELECTRICAL");
            for (refdes, _, side) in members {
                let layer = side_layer(&layers, *side).map_or_else(String::new, |l| l.name.clone());
                item = item.push(
                    el("RefDes")
                        .with("name", (*refdes).to_owned())
                        .with("packageRef", footprint.clone())
                        .with("populate", "true")
                        .with("layerRef", layer),
                );
            }
            let mut characteristics = el("Characteristics").with("category", "ELECTRICAL");
            if !value.is_empty() {
                characteristics = characteristics.push(
                    el("Textual")
                        .with("definitionSource", "EH3D")
                        .with("textualCharacteristicName", "VALUE")
                        .with("textualCharacteristicValue", value.clone()),
                );
            }
            bom = bom.push(item.push(characteristics));
        }
        Some(bom)
    } else {
        None
    };

    // ---- the step
    let mut step = el("Step").with("name", board.name.clone());
    for (key, id) in &stack_ids {
        step = step.push(pad_stack_def(key, id));
    }
    step = step.push(el("Datum").with("x", "0").with("y", "0"));
    if board.outline.len() >= 3 {
        let mut profile = el("Profile").push(outline_steps(board));
        let openings = board.usable_cutout_arcs();
        let no_arcs = BTreeMap::new();
        for (k, cutout) in board.outline_cutouts.iter().enumerate() {
            if cutout.len() >= 3 {
                let arcs = openings.get(&k).unwrap_or(&no_arcs);
                profile = profile.push(ring_path(el("Cutout"), cutout, arcs));
            }
        }
        step = step.push(profile);
    } else {
        findings.push(Finding::new(NO_OUTLINE, Severity::Warning, None, ""));
    }
    // the bridges of net ties are not drawn, so a board made from the file leaves their nets apart
    let bridges = eh3d_phoenix_board::placed_tie_copper(board).len();
    if bridges > 0 {
        findings.push(Finding::new(
            LEFT_OUT,
            Severity::Warning,
            None,
            format!("{bridges} copper piece(s) of net ties: their nets are not joined in the file"),
        ));
    }
    // the packages: the footprints in use, by name
    let mut packages: Vec<(&str, Id)> = package_of
        .iter()
        .map(|(id, name)| (name.as_str(), *id))
        .collect();
    packages.sort();
    packages.dedup_by(|a, b| a.0 == b.0);
    for (name, id) in &packages {
        let footprint = &board.footprints[id];
        let mut pads: Vec<&Pad> = footprint.pads.values().collect();
        pads.sort_by(|a, b| a.number.cmp(&b.number));
        let (mut lo_x, mut lo_y, mut hi_x, mut hi_y) = (0_i64, 0_i64, 0_i64, 0_i64);
        for pad in &pads {
            let (hx, hy) = Shape::of(pad).half_box();
            lo_x = lo_x.min(pad.at.x_nm.get() - hx);
            lo_y = lo_y.min(pad.at.y_nm.get() - hy);
            hi_x = hi_x.max(pad.at.x_nm.get() + hx);
            hi_y = hi_y.max(pad.at.y_nm.get() + hy);
        }
        let corners: Vec<Point> = [(lo_x, lo_y), (hi_x, lo_y), (hi_x, hi_y), (lo_x, hi_y)]
            .iter()
            .filter_map(|(x, y)| Point::from_nm(*x, *y).ok())
            .collect();
        let outline = polygon_steps(el("Polygon"), &corners);
        let mut package = el("Package")
            .with("name", (*name).to_owned())
            .with("type", "OTHER")
            .with("pinOneOrientation", "OTHER")
            .push(
                el("Outline").push(outline).push(
                    el("LineDesc")
                        .with("lineEnd", "ROUND")
                        .with("lineWidth", "0"),
                ),
            );
        for pad in pads {
            let kind = if pad.drill.is_some() {
                "THRU"
            } else {
                "SURFACE"
            };
            let mut pin = el("Pin")
                .with("number", pad.number.clone())
                .with("type", kind);
            let turn = pad.rotation.normalised().get();
            if turn != 0 {
                pin = pin.push(el("Xform").with("rotation", degrees(turn)));
            }
            package = package.push(
                pin.push(point_attrs("Location", pad.at))
                    .push(el("StandardPrimitiveRef").with("id", Shape::of(pad).id())),
            );
        }
        step = step.push(package);
    }

    // the components
    for (_, c) in &parts {
        let Some(footprint) = board.footprints.get(&c.footprint) else {
            continue;
        };
        let layer = side_layer(&layers, c.side).map_or_else(String::new, |l| l.name.clone());
        let through = footprint.pads.values().any(|p| p.drill.is_some());
        let number = numbers
            .get(&(c.value.clone(), package_name(c.footprint)))
            .cloned()
            .unwrap_or_default();
        step = step.push(
            el("Component")
                .with("refDes", c.refdes.clone())
                .with("packageRef", package_name(c.footprint))
                .with("part", number)
                .with("layerRef", layer)
                .with("mountType", if through { "THMT" } else { "SMT" })
                .push(
                    el("Xform")
                        .with("rotation", degrees(c.rotation.normalised().get()))
                        .with("mirror", yes(c.side == Side::Bottom)),
                )
                .push(point_attrs("Location", c.at)),
        );
    }

    // the nets and their pins
    let mut pins: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for net in board.nets.values() {
        pins.entry(net.name.clone()).or_default();
    }
    for pad_net in &board.pad_nets {
        let (Some(component), Some(name)) = (
            board.components.get(&pad_net.component),
            net_name(pad_net.net),
        ) else {
            continue;
        };
        let Some(pad) = board
            .footprints
            .get(&component.footprint)
            .and_then(|f| f.pads.get(&pad_net.pad))
        else {
            continue;
        };
        pins.entry(name)
            .or_default()
            .push((component.refdes.clone(), pad.number.clone()));
    }
    pins.retain(|_, list| !list.is_empty());
    for (name, list) in &mut pins {
        list.sort();
        let mut net = el("LogicalNet").with("name", name.clone());
        for (refdes, pin) in list.iter() {
            net = net.push(
                el("PinRef")
                    .with("componentRef", refdes.clone())
                    .with("pin", pin.clone()),
            );
        }
        step = step.push(net);
    }

    // the copper layers: sets by net
    let mut counts = Summary {
        format: SUMMARY_FORMAT,
        name: board.name.clone(),
        layers: layers.len(),
        copper_layers: layers.iter().filter(|l| l.copper).count(),
        components: board.components.len(),
        packages: packages.len(),
        padstacks: stack_ids.len(),
        pads: 0,
        vias: board.vias.len(),
        tracks: 0,
        zones: 0,
        dimensions: 0,
        dimension_texts: 0,
        nets: pins.len(),
        bom_lines,
        bytes: 0,
    };
    let mut sets: Vec<BTreeMap<String, Vec<Element>>> =
        layers.iter().map(|_| BTreeMap::new()).collect();
    let no_net = "No Net".to_owned();
    let mut holes: Vec<(Point, i64)> = Vec::new();
    for (id, c) in &parts {
        let Some(footprint) = board.footprints.get(&c.footprint) else {
            continue;
        };
        let mut pads: Vec<(&Id, &Pad)> = footprint.pads.iter().collect();
        pads.sort_by(|a, b| a.1.number.cmp(&b.1.number).then(a.0.cmp(b.0)));
        for (pad_id, pad) in pads {
            if pad.is_npth() {
                let place = PadRef {
                    component: *id,
                    pad: *pad_id,
                };
                if let (Some(at), Some(drill)) = (pad_position(board, place), pad.drill) {
                    holes.push((at, drill.get()));
                }
                continue;
            }
            let pad_ref = PadRef {
                component: *id,
                pad: *pad_id,
            };
            let Some(at) = pad_position(board, pad_ref) else {
                continue;
            };
            let key = stack_ids.get(&pad_key(pad)).cloned().unwrap_or_default();
            let net = board.net_of(pad_ref).and_then(net_name);
            // the mirror of the Xform comes before its turn, so on the bottom side the turn of
            // the pad itself is taken off the turn of the part
            let rotation = c.pad_angle_udeg(pad.rotation);
            let mut written = false;
            for layer_id in &pad.layers {
                let Some(&i) = layer_index.get(layer_id) else {
                    continue;
                };
                if !layers[i].copper {
                    continue;
                }
                written = true;
                counts.pads += 1;
                let element = el("Pad")
                    .with("padstackDefRef", key.clone())
                    .push(
                        el("Xform")
                            .with("rotation", degrees(rotation))
                            .with("mirror", yes(c.side == Side::Bottom)),
                    )
                    .push(point_attrs("Location", at))
                    .push(el("StandardPrimitiveRef").with("id", Shape::of(pad).id()))
                    .push(
                        el("PinRef")
                            .with("componentRef", c.refdes.clone())
                            .with("pin", pad.number.clone()),
                    );
                sets[i]
                    .entry(net.clone().unwrap_or_else(|| no_net.clone()))
                    .or_default()
                    .push(element);
            }
            if !written {
                findings.push(Finding::new(
                    PAD_NO_LAYER,
                    Severity::Warning,
                    Some(&pad_name(&c.refdes, &pad.number)),
                    "",
                ));
            }
        }
    }
    for via in board.vias.values() {
        let key = stack_ids.get(&via_key(via)).cloned().unwrap_or_default();
        let net = net_name(via.net).unwrap_or_else(|| no_net.clone());
        for layer_id in via_layers(via) {
            let Some(&i) = layer_index.get(&layer_id) else {
                continue;
            };
            let element = el("Pad")
                .with("padstackDefRef", key.clone())
                .push(point_attrs("Location", via.at))
                .push(
                    el("StandardPrimitiveRef").with("id", Shape::Circle(via.diameter.get()).id()),
                );
            sets[i].entry(net.clone()).or_default().push(element);
        }
    }
    if settings.include_tracks {
        for track in board.tracks.values() {
            let Some(&i) = layer_index.get(&track.layer) else {
                continue;
            };
            if !layers[i].copper || track.path.is_empty() {
                continue;
            }
            counts.tracks += 1;
            let net = net_name(track.net).unwrap_or_else(|| no_net.clone());
            sets[i]
                .entry(net)
                .or_default()
                .push(el("Features").push(track_polyline(track)));
        }
    }
    // the pours of a layer where one is cut back from another, in the order they are drawn: a set
    // of the opposite polarity takes the pour of a higher priority and its keep-away out of what
    // comes before it, as the Gerber files do
    let mut ordered: Vec<Vec<Element>> = layers.iter().map(|_| Vec::new()).collect();
    if settings.include_zones {
        let mut by_layer: BTreeMap<usize, Vec<(Id, &Zone)>> = BTreeMap::new();
        for (zone_id, zone) in &board.zones {
            let Some(&i) = layer_index.get(&zone.layer) else {
                continue;
            };
            if !layers[i].copper || zone.outline.len() < 3 {
                continue;
            }
            by_layer.entry(i).or_default().push((*zone_id, zone));
        }
        let (mut cut_back, mut too_close, mut kept_away) = (0_usize, 0_usize, 0_usize);
        // the pours are kept off the board edge when a distance is set and there is an outline
        let edge = settings.zone_edge_clearance_nm;
        let pull_back = edge > 0 && board.outline.len() >= 3;
        let mut pulled_back = 0_usize;
        for (i, zones) in by_layer {
            let placed = pour_order(board, zones.clone()).map_err(|why| {
                Ipc2581Error::new(ZONES_OVERLAP, format!("layer {}: {why}", layers[i].name))
            })?;
            counts.zones += placed.len();
            too_close += pours_too_close(board, &zones).len();
            // what each pour keeps away from, as a set of negative polarity that comes after it
            let keeps: Vec<Option<(Element, usize)>> = placed
                .iter()
                .map(|(_, zone, _)| {
                    isolation::isolation_set(
                        board,
                        zone,
                        layers[i].id,
                        settings.include_tracks,
                        &via_layers,
                    )
                })
                .collect();
            let keepouts = keepout_set(board, layers[i].id);
            if !pull_back
                && keepouts.is_none()
                && placed.iter().all(|(_, _, higher)| higher.is_empty())
                && keeps.iter().all(Option::is_none)
            {
                for (_, zone) in &zones {
                    let net = net_name(zone.net).unwrap_or_else(|| no_net.clone());
                    sets[i]
                        .entry(net)
                        .or_default()
                        .push(el("Features").push(zone_contour(zone)));
                }
                continue;
            }
            for ((_, zone, higher), keep) in placed.iter().zip(keeps) {
                cut_back += higher.len();
                let net = net_name(zone.net).unwrap_or_else(|| no_net.clone());
                ordered[i].push(
                    el("Set")
                        .with("net", net)
                        .push(el("Features").push(zone_contour(zone))),
                );
                if !higher.is_empty() {
                    ordered[i].push(cut_back_set(zone, higher));
                }
                if let Some((set, objects)) = keep {
                    kept_away += objects;
                    ordered[i].push(set);
                }
            }
            if let Some(set) = keepouts {
                ordered[i].push(set);
            }
            if pull_back && !placed.is_empty() {
                ordered[i].push(edge_pull_back_set(board, edge));
                pulled_back += 1;
            }
        }
        if pulled_back > 0 {
            findings.push(Finding::new(
                ZONE_EDGE_PULL_BACK,
                Severity::Info,
                None,
                format!("{pulled_back} layer(s)"),
            ));
        }
        if kept_away > 0 {
            findings.push(Finding::new(
                ZONE_ISOLATION,
                Severity::Info,
                None,
                format!("{kept_away} keep-away(s)"),
            ));
        }
        if too_close > 0 {
            findings.push(Finding::new(
                ZONES_TOO_CLOSE,
                Severity::Warning,
                None,
                format!("{too_close} pair(s) of pours"),
            ));
        }
        if cut_back > 0 {
            findings.push(Finding::new(
                ZONE_CUT_BACK,
                Severity::Info,
                None,
                format!("{cut_back} pour(s)"),
            ));
        }
    }
    for ((layer, by_net), cut) in layers.iter().zip(sets).zip(ordered) {
        // a layer feature holds at least one set
        if !layer.copper || (cut.is_empty() && by_net.is_empty()) {
            continue;
        }
        let mut feature = el("LayerFeature").with("layerRef", layer.name.clone());
        for set in cut {
            feature = feature.push(set);
        }
        for (net, items) in by_net {
            let mut set = el("Set").with("net", net);
            for item in items {
                set = set.push(item);
            }
            feature = feature.push(set);
        }
        step = step.push(feature);
    }

    // the silkscreen, on its layers
    let mut silk_left = board.silkscreen.len();
    if settings.include_silkscreen {
        for layer in layers.iter().filter(|l| l.function == "SILKSCREEN") {
            let (feature, written) = legend::layer_feature(board, layer.id, &layer.name);
            silk_left = silk_left.saturating_sub(written);
            if let Some(feature) = feature {
                step = step.push(feature);
            }
        }
    }

    // the lines of the dimensions, on the layers of the function DOCUMENT
    let mut dimension_texts = 0_usize;
    let mut dimensions_undrawn = 0_usize;
    for layer in layers.iter().filter(|l| l.function == "DOCUMENT") {
        let mut set = el("Set");
        let mut any = false;
        for dimension in board.dimensions.values().filter(|d| d.layer == layer.id) {
            let Ok(items) = dimension.items() else {
                dimensions_undrawn += 1;
                continue;
            };
            counts.dimensions += 1;
            for item in items {
                match item {
                    SilkItem::Stroke { width, path, .. } => {
                        any = true;
                        set = set.push(el("Features").push(path_polyline(&path, width.get())));
                    }
                    SilkItem::Text {
                        at,
                        text,
                        height,
                        rotation,
                        ..
                    } if settings.include_dimension_texts => {
                        any = true;
                        counts.dimension_texts += 1;
                        let height = if settings.dimension_text_height_nm > 0 {
                            settings.dimension_text_height_nm
                        } else {
                            height.get()
                        };
                        set = set.push(text_feature(at, &text, height, rotation.get()));
                    }
                    SilkItem::Text { .. } => dimension_texts += 1,
                }
            }
        }
        if any {
            step = step.push(
                el("LayerFeature")
                    .with("layerRef", layer.name.clone())
                    .push(set),
            );
        }
    }

    if let Some(name) = &drill_layer {
        let mut set = el("Set");
        for (i, (at, drill)) in holes.iter().enumerate() {
            set = set.push(
                el("Hole")
                    .with("name", format!("NPTH{}", i + 1))
                    .with("diameter", mm(*drill))
                    .with("platingStatus", "NONPLATED")
                    .with("plusTol", "0")
                    .with("minusTol", "0")
                    .with("x", mm(at.x_nm.get()))
                    .with("y", mm(at.y_nm.get())),
            );
        }
        if !holes.is_empty() {
            step = step.push(el("LayerFeature").with("layerRef", name.clone()).push(set));
        }
    }

    // ---- the layers of the Ecad section
    let mut cad = el("CadData");
    for layer in &layers {
        cad = cad.push(
            el("Layer")
                .with("name", layer.name.clone())
                .with("layerFunction", layer.function)
                .with("side", layer.side)
                .with("polarity", "POSITIVE"),
        );
    }
    if let Some(name) = &drill_layer {
        cad = cad.push(
            el("Layer")
                .with("name", name.clone())
                .with("layerFunction", "DRILL")
                .with("side", "ALL")
                .with("polarity", "POSITIVE"),
        );
    }
    cad = cad.push(step);
    let ecad = el("Ecad")
        .with("name", "PHOENIX")
        .push(el("CadHeader").with("units", "MILLIMETER"))
        .push(cad);

    let mut root = el("IPC-2581")
        .with("revision", "C")
        .with("xmlns", "http://webstds.ipc.org/2581")
        .with("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance")
        .with(
            "xsi:schemaLocation",
            "http://webstds.ipc.org/2581 http://webstds.ipc.org/2581/IPC-2581C.xsd",
        )
        .push(content)
        .push(header)
        .push(history);
    if let Some(bom) = bom {
        root = root.push(bom);
    }
    root = root.push(ecad);
    let xml = eh3d_phoenix_model::writer_profile::stamp_xml(
        &format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{}",
            root.to_xml()
        ),
        &settings.writer_id()?,
    );

    // ---- what was left out
    let mut left = Vec::new();
    if silk_left > 0 {
        left.push(format!("{silk_left} silkscreen items"));
    }

    let mut slots = 0usize;
    let mut slotted = Vec::new();
    for component in board.components.values() {
        let here = board.footprints.get(&component.footprint).map_or(0, |f| {
            f.pads.values().filter(|p| p.long_slot().is_some()).count()
        });
        if here > 0 {
            slots += here;
            slotted.push(component.refdes.as_str());
        }
    }
    if !settings.include_zones && !board.zones.is_empty() {
        left.push("the zones".to_owned());
    }
    if !settings.include_tracks && !board.tracks.is_empty() {
        left.push("the tracks".to_owned());
    }
    if board.zones.values().any(|z| z.outline.len() >= 3) && settings.include_zones {
        left.push(if settings.zone_edge_clearance_nm > 0 && board.outline.len() >= 3 {
            "the thermal reliefs and the islands of the zones".to_owned()
        } else {
            "the thermal reliefs, the pull-back from the board edge and the islands of the zones"
                .to_owned()
        });
    }
    if board
        .layers
        .iter()
        .any(|(id, l)| l.kind == LayerKind::Documentation && !layers.iter().any(|f| f.id == *id))
    {
        left.push("the documentation layers".to_owned());
    }
    if dimension_texts > 0 {
        left.push(format!("{dimension_texts} texts of dimensions"));
    }
    if dimensions_undrawn > 0 {
        left.push(format!(
            "{dimensions_undrawn} dimensions that cannot be drawn"
        ));
    }
    left.push("the stack-up".to_owned());
    findings.insert(
        0,
        Finding::new(LEFT_OUT, Severity::Info, None, left.join(", ")),
    );
    // a slot written round changes what is made: a part with flat leads does not fit
    if slots > 0 {
        slotted.sort_unstable();
        findings.push(Finding::new(
            LEFT_OUT,
            Severity::Warning,
            None,
            format!(
                "the length of {slots} slots (written as round holes): {}",
                slotted.join(", ")
            ),
        ));
    }
    if board
        .layers
        .values()
        .any(|l| matches!(l.kind, LayerKind::SolderMask | LayerKind::Paste))
    {
        findings.push(Finding::new(
            LEFT_OUT,
            Severity::Warning,
            None,
            "the openings of the solder mask and of the paste: their layers are declared with nothing on them, so take them from the Gerber files".to_owned(),
        ));
    }

    counts.bytes = xml.len();
    Ok(Ipc2581 {
        xml,
        summary: counts,
        findings,
    })
}

/// A text as a feature: where it starts (its lower left corner), its turn when it has one, the
/// characters, the size of the font in points and the box they take (that of the stroke font).
fn text_feature(at: Point, text: &str, height_nm: i64, rotation_udeg: i64) -> Element {
    let mut features = el("Features");
    let turn = rotation_udeg.rem_euclid(360_000_000);
    if turn != 0 {
        features = features.push(el("Xform").with("rotation", degrees(turn)));
    }
    // a point is 25.4 / 72 mm; the size is a whole number of at least one
    let points = (height_nm.saturating_mul(72).saturating_add(12_700_000) / 25_400_000).max(1);
    // each character of the stroke font advances five sixths of the height
    let letters = i64::try_from(text.chars().count()).unwrap_or(i64::MAX);
    let width = letters.saturating_mul(height_nm).saturating_mul(5) / 6;
    features.push(point_attrs("Location", at)).push(
        el("UserSpecial").push(
            el("Text")
                .with("textString", text)
                .with("fontSize", points.to_string())
                .push(
                    el("BoundingBox")
                        .with("lowerLeftX", "0")
                        .with("lowerLeftY", "0")
                        .with("upperRightX", mm(width))
                        .with("upperRightY", mm(height_nm)),
                ),
        ),
    )
}

fn track_polyline(track: &Track) -> Element {
    path_polyline(&track.path, track.width.get())
}

/// A run of lines and arcs as a polyline with round ends and the width `width_nm`.
fn path_polyline(path: &[Segment], width_nm: i64) -> Element {
    let mut line = el("Polyline");
    let mut first = true;
    for segment in path {
        if first {
            line = line.push(point_attrs("PolyBegin", segment.start()));
            first = false;
        }
        match *segment {
            Segment::Line { end, .. } => {
                line = line.push(point_attrs("PolyStepSegment", end));
            }
            Segment::Arc { start, end, sweep } => match arc_centre(start, end, sweep.get()) {
                Some((cx, cy)) => {
                    line = line.push(
                        point_attrs("PolyStepCurve", end)
                            .with("centerX", mm(cx.round() as i64))
                            .with("centerY", mm(cy.round() as i64))
                            .with("clockwise", yes(sweep.get() < 0)),
                    );
                }
                None => {
                    line = line.push(point_attrs("PolyStepSegment", end));
                }
            },
        }
    }
    line.push(
        el("LineDesc")
            .with("lineEnd", "ROUND")
            .with("lineWidth", mm(width_nm)),
    )
}

/// The set of the opposite polarity that cuts a pour back from the pours of a higher priority that
/// lie over it: each of their whole outlines, and a line along its edge as wide as twice the larger
/// of the two clearances, so that the keep-away is taken out on both sides of the edge.
fn cut_back_set(zone: &Zone, higher: &[&Zone]) -> Element {
    let mut set = el("Set").with("polarity", "NEGATIVE");
    for other in higher.iter().filter(|o| o.outline.len() >= 3) {
        set = set.push(
            el("Features").push(el("Contour").push(polygon_steps(el("Polygon"), &other.outline))),
        );
        let reach = zone.clearance.get().max(other.clearance.get());
        if reach > 0 {
            let line = polygon_steps(el("Polyline"), &other.outline).push(
                el("LineDesc")
                    .with("lineEnd", "ROUND")
                    .with("lineWidth", mm(reach.saturating_mul(2))),
            );
            set = set.push(el("Features").push(line));
        }
    }
    set
}

/// The set of negative polarity that takes the pours of a layer out of its route keep-outs, as
/// the Gerber files do; `None` when the layer has none.
fn keepout_set(board: &Board, layer: Id) -> Option<Element> {
    let mut set = el("Set").with("polarity", "NEGATIVE");
    let mut any = false;
    for keepout in board.route_keepouts_on(layer) {
        any = true;
        set = set.push(
            el("Features").push(el("Contour").push(polygon_steps(el("Polygon"), &keepout.outline))),
        );
    }
    any.then_some(set)
}

/// The set of negative polarity that keeps the pours of a layer off the edge of the board: a line
/// along the outline (with its arcs) and along each opening, as wide as twice `clearance`, so that
/// nothing of a pour is left within `clearance` of the edge, as the Gerber files do.
fn edge_pull_back_set(board: &Board, clearance: i64) -> Element {
    let line = || {
        el("LineDesc")
            .with("lineEnd", "ROUND")
            .with("lineWidth", mm(clearance.saturating_mul(2)))
    };
    let mut set = el("Set").with("polarity", "NEGATIVE");
    set = set.push(el("Features").push(outline_path(el("Polyline"), board).push(line())));
    let openings = board.usable_cutout_arcs();
    let no_arcs = BTreeMap::new();
    for (k, cutout) in board.outline_cutouts.iter().enumerate() {
        if cutout.len() >= 3 {
            let arcs = openings.get(&k).unwrap_or(&no_arcs);
            set =
                set.push(el("Features").push(ring_path(el("Polyline"), cutout, arcs).push(line())));
        }
    }
    set
}

fn zone_contour(zone: &Zone) -> Element {
    let mut contour = el("Contour").push(polygon_steps(el("Polygon"), &zone.outline));
    for cutout in &zone.cutouts {
        if cutout.len() >= 3 {
            contour = contour.push(polygon_steps(el("Cutout"), cutout));
        }
    }
    contour
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: i64, y: i64) -> Point {
        Point::from_nm(x, y).unwrap()
    }

    #[test]
    fn lengths_and_angles_are_written_without_trailing_zeros() {
        assert_eq!(mm(0), "0");
        assert_eq!(mm(1_500_000), "1.5");
        assert_eq!(mm(20_000_000), "20");
        assert_eq!(mm(-250_000), "-0.25");
        assert_eq!(mm(1), "0.000001");
        assert_eq!(mm(-1_000_001), "-1.000001");
        assert_eq!(degrees(90_000_000), "90");
        assert_eq!(degrees(22_500_000), "22.5");
    }

    #[test]
    fn the_centre_of_an_arc_is_on_the_side_of_its_turn() {
        // a quarter turn counter-clockwise from (1, 0) to (0, 1) about the origin
        let (cx, cy) = arc_centre(pt(1000, 0), pt(0, 1000), 90_000_000).unwrap();
        assert!(cx.abs() < 1e-6 && cy.abs() < 1e-6, "{cx} {cy}");
        // the same end points turned the other way, clockwise: the centre is at (1, 1)
        let (cx, cy) = arc_centre(pt(1000, 0), pt(0, 1000), -90_000_000).unwrap();
        assert!(
            (cx - 1000.0).abs() < 1e-6 && (cy - 1000.0).abs() < 1e-6,
            "{cx} {cy}"
        );
        // a half turn has its centre in the middle of the chord
        let (cx, cy) = arc_centre(pt(0, 0), pt(2000, 0), 180_000_000).unwrap();
        assert!((cx - 1000.0).abs() < 1e-6 && cy.abs() < 1e-6, "{cx} {cy}");
        assert!(arc_centre(pt(5, 5), pt(5, 5), 90_000_000).is_none());
        assert!(arc_centre(pt(0, 0), pt(5, 5), 0).is_none());
    }

    #[test]
    fn the_identifier_of_a_shape_holds_its_size() {
        assert_eq!(Shape::Circle(1_600_000).id(), "C_1.6");
        assert_eq!(Shape::Rect(800_000, 600_000).id(), "R_0.8x0.6");
        assert_eq!(Shape::Oval(2_000_000, 1_000_000).id(), "O_2x1");
        assert_eq!(
            Shape::RoundRect(1_000_000, 1_000_000, 250_000).id(),
            "RR_1x1_0.25"
        );
        assert_eq!(Shape::Rect(800_000, 600_000).half_box(), (400_000, 300_000));
    }

    #[test]
    fn a_polygon_is_closed_by_a_step_back_to_its_first_corner() {
        let square = [pt(0, 0), pt(1_000_000, 0), pt(1_000_000, 1_000_000)];
        let polygon = polygon_steps(el("Polygon"), &square);
        let names: Vec<&str> = polygon.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "PolyBegin",
                "PolyStepSegment",
                "PolyStepSegment",
                "PolyStepSegment"
            ]
        );
        assert_eq!(polygon.children[3].attr("x"), Some("0"));
        assert!(polygon_steps(el("Polygon"), &[]).children.is_empty());
    }
}
