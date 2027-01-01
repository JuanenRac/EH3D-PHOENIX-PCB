// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/src/read.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader of IPC-2581 files (revisions A, B and C, as XML).
//!
//! The file is not trusted. It is read as a stream of events with limits on its size, its depth,
//! its elements and its items ([`ReadOptions`]); an element the reader does not know is left out
//! and reported by name with how many times it appeared; a value that cannot be read (a length,
//! a unit) is left out and reported the same way; nothing in the file can make the reader panic or
//! read beyond the text it was given. Every length is converted from the unit of the file to
//! whole nanometres with exact integer arithmetic ([`crate::units`]).
//!
//! What is read: the layers and their function, side and polarity; the specifications of the
//! header and the stack-up that refers to them (thicknesses, tolerances, material, dielectric
//! constant, loss tangent, resin content, conductivity); for each step its origin, its profile
//! and cutouts, its padstacks, holes and slots, packages, placed parts, nets with their pins and
//! physical nets; for each layer the pads, lines, arcs, polylines and regions of copper, mask and
//! legend; and the bills of materials. The standard shapes of the dictionary are kept; the other
//! dictionaries are counted and not kept.
//!
//! **State:** checked against the sample files of several makers of design tools in revisions A,
//! B and C; not against the schema of the standard. A group of features placed with an `Xform`
//! (a mirror, a scale, a turn and a move, [`crate::xform`]) is read with its coordinates already
//! placed, and an arc that is mirrored runs the other way round; the number of such groups is
//! counted for every layer.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::mem::size_of;
use std::time::{Duration, Instant};

use crate::codes::{
    Finding, Ipc2581Error, Severity, READ_LIMIT, READ_NOT_IPC2581, READ_NOT_XML, READ_SKIPPED,
    READ_VALUE_INVALID,
};
use crate::pull::{Event, Node, Pull, PullError, PullLimits, Tag, MEMORY_LIMIT};
use crate::read_model::{
    DictionaryInfo, Hole, IpcArc, IpcBom, IpcBomItem, IpcComponent, IpcDoc, IpcLayer, IpcLine,
    IpcNet, IpcOutline, IpcPackage, IpcPad, IpcPadDef, IpcPadstack, IpcPhyNet, IpcPin, IpcPolyline,
    IpcRegion, IpcSpec, IpcStackup, IpcStep, LayerContent, LayerFunction, Plating, PolyPoint, Side,
    StackLayer,
};
use crate::settings::Ipc2581Settings;
use crate::shapes::{is_primitive, primitive, shape_of, PrimShape, ShapeRef};
use crate::units::{to_f64, to_nm, Unit};
use crate::xform::Xf;

/// The limits and choices of one read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadOptions {
    /// Largest input in bytes.
    pub max_bytes: usize,
    /// Deepest nesting of elements.
    pub max_depth: usize,
    /// Most elements.
    pub max_elements: usize,
    /// Most items (holes, parts, nets, pads, tracks, regions, lines of the bill).
    pub max_items: usize,
    /// Most memory, in estimated bytes, of what is kept and of the tree of the element being read.
    pub max_memory_bytes: usize,
    /// Most time one reading may take.
    pub max_time: Duration,
    /// Keep the geometry of tracks, arcs, polylines and regions.
    pub keep_geometry: bool,
    /// Most attributes on one element.
    pub max_attrs: usize,
    /// Most findings listed.
    pub max_findings: usize,
}

impl Default for ReadOptions {
    fn default() -> Self {
        ReadOptions::from(&Ipc2581Settings::default())
    }
}

impl From<&Ipc2581Settings> for ReadOptions {
    fn from(s: &Ipc2581Settings) -> ReadOptions {
        ReadOptions {
            max_bytes: s.read_max_bytes,
            max_depth: s.read_max_depth,
            max_elements: s.read_max_elements,
            max_items: s.read_max_items,
            max_memory_bytes: s.read_max_memory_bytes,
            max_time: Duration::from_secs(s.read_max_seconds as u64),
            keep_geometry: s.read_keep_geometry,
            max_attrs: s.read_max_attrs,
            max_findings: s.read_max_findings,
        }
    }
}

fn limit_error(what: &str) -> Ipc2581Error {
    Ipc2581Error::new(READ_LIMIT, what)
}

fn map_pull(e: PullError) -> Ipc2581Error {
    match e {
        PullError::Malformed { .. } => Ipc2581Error::new(READ_NOT_XML, e.to_string()),
        PullError::Limit(what) => limit_error(what),
    }
}

/// A name from the file made safe to print: control characters become `?`. It is kept whole: nets,
/// parts and shapes are told apart and found by their names (the memory limit counts them).
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// A name that is only shown, cut to eighty characters.
fn clipped(text: &str) -> String {
    clean(text).chars().take(80).collect()
}

/// Whether an element puts a shape on a layer by itself: a primitive, a reference to one or a
/// fiducial. Inside a pad or a dictionary these are not read through here.
fn is_loose_shape(name: &str) -> bool {
    name == "StandardPrimitiveRef"
        || name == "UserPrimitiveRef"
        || name.ends_with("Fiducial")
        || is_primitive(name)
}

/// The estimated memory of an item of type `T` with `text` bytes of names.
fn cost<T>(text: usize) -> usize {
    size_of::<T>().saturating_add(text)
}

/// The bytes of the name a shape holds.
fn shape_text(shape: Option<&ShapeRef>) -> usize {
    match shape {
        Some(ShapeRef::Named(s) | ShapeRef::Inline(PrimShape::Other(s))) => s.len(),
        _ => 0,
    }
}

/// Reads a file given as bytes: a UTF-8 byte order mark is dropped, and bytes that are not UTF-8
/// are read as Latin-1 (and the finding says so).
pub fn read_bytes(bytes: &[u8], options: &ReadOptions) -> Result<IpcDoc, Ipc2581Error> {
    if bytes.len() > options.max_bytes {
        return Err(limit_error("the input is larger than the byte limit"));
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => read_str(text, options),
        Err(_) => {
            let text: String = bytes.iter().map(|b| char::from(*b)).collect();
            let mut doc = read_str(&text, options)?;
            doc.findings.insert(
                0,
                Finding::new(
                    READ_VALUE_INVALID,
                    Severity::Warning,
                    Some("encoding"),
                    "the bytes are not UTF-8 and were read as Latin-1",
                ),
            );
            Ok(doc)
        }
    }
}

/// Reads a file given as text.
pub fn read_str(text: &str, options: &ReadOptions) -> Result<IpcDoc, Ipc2581Error> {
    let mut reader = Reader {
        options: *options,
        doc: IpcDoc::default(),
        units: Unit::Millimeter,
        units_seen: false,
        bad: BTreeMap::new(),
        notes: BTreeMap::new(),
        line_widths: BTreeMap::new(),
        step: None,
        content: 0,
        items: 0,
        kept_bytes: 0,
        started: Instant::now(),
        layer_names: HashSet::new(),
        unnamed_content: None,
        pending_specs: Vec::new(),
    };
    reader.run(text)?;
    Ok(reader.finish())
}

struct Reader {
    options: ReadOptions,
    doc: IpcDoc,
    units: Unit,
    units_seen: bool,
    bad: BTreeMap<String, usize>,
    notes: BTreeMap<String, usize>,
    line_widths: BTreeMap<String, i64>,
    step: Option<IpcStep>,
    content: usize,
    items: usize,
    /// The estimated memory of what has been kept.
    kept_bytes: usize,
    started: Instant,
    /// The names of the layers read so far.
    layer_names: HashSet<String>,
    /// The first content of the current step that is on no layer.
    unnamed_content: Option<usize>,
    pending_specs: Vec<(usize, usize, String)>,
}

/// Elements that only carry information the reader does not use and that are left out quietly.
const QUIET: &[&str] = &[
    "LogisticHeader",
    "Avl",
    "StepRef",
    "LayerRef",
    "BomRef",
    "AvlRef",
    "LayerDescRef",
    "StepListRef",
    "ChangeRec",
    "ColorRef",
    "TextAttribute",
    "LineDescRef",
    "Location",
    "Xform",
    "UserPrimitiveRef",
    "StandardPrimitiveRef",
    "Fiducial",
    "SpecRef",
];

impl Reader {
    fn run(&mut self, text: &str) -> Result<(), Ipc2581Error> {
        let limits = PullLimits {
            max_bytes: self.options.max_bytes,
            max_depth: self.options.max_depth,
            max_elements: self.options.max_elements,
            max_attrs: self.options.max_attrs,
        };
        let mut pull = Pull::new(text, limits).map_err(map_pull)?;
        let mut path: Vec<&str> = Vec::new();
        loop {
            match pull.next_event().map_err(map_pull)? {
                None => break,
                Some(Event::End(name)) => {
                    path.pop();
                    if name == "Step" {
                        if let Some(step) = self.step.take() {
                            self.doc.steps.push(step);
                        }
                    }
                }
                Some(Event::Start(tag)) => {
                    self.on_time()?;
                    self.start(&mut pull, &mut path, tag)?;
                }
            }
        }
        Ok(())
    }

    fn tick(&mut self) -> Result<(), Ipc2581Error> {
        self.items += 1;
        if self.items > self.options.max_items {
            return Err(limit_error("the file holds more items than the limit"));
        }
        self.on_time()
    }

    fn on_time(&self) -> Result<(), Ipc2581Error> {
        if self.started.elapsed() >= self.options.max_time {
            return Err(limit_error("the reading took longer than the time limit"));
        }
        Ok(())
    }

    /// Counts `bytes` of memory that are kept until the end of the reading.
    fn keep(&mut self, bytes: usize) -> Result<(), Ipc2581Error> {
        self.kept_bytes = self.kept_bytes.saturating_add(bytes);
        if self.kept_bytes > self.options.max_memory_bytes {
            return Err(limit_error(MEMORY_LIMIT));
        }
        Ok(())
    }

    /// The tree of the element that `tag` opened, within the memory that is left.
    fn tree<'a>(&self, pull: &mut Pull<'a>, tag: Tag<'a>) -> Result<Node<'a>, Ipc2581Error> {
        let left = self
            .options
            .max_memory_bytes
            .saturating_sub(self.kept_bytes);
        pull.set_tree_budget(left);
        pull.subtree(tag).map_err(map_pull)
    }

    fn bad(&mut self, key: &str) {
        *self.bad.entry(key.to_owned()).or_insert(0) += 1;
    }

    fn skip_named(&mut self, name: &str, count: usize) {
        if !QUIET.contains(&name) {
            let name = clipped(name);
            // a new name is kept until the end: it takes memory from what is left
            if !self.doc.skipped.contains_key(&name) {
                self.kept_bytes = self.kept_bytes.saturating_add(cost::<Finding>(name.len()));
            }
            *self.doc.skipped.entry(name).or_insert(0) += count;
        }
    }

    /// A length attribute in the unit of the header; `None` when it is absent, and a bad value is
    /// counted.
    fn len(&mut self, value: Option<&str>, key: &str) -> Option<i64> {
        let text = value?;
        match to_nm(text, self.units) {
            Some(nm) => Some(nm),
            None => {
                self.bad(key);
                None
            }
        }
    }

    fn coord(&mut self, node: &Node<'_>, x: &str, y: &str, key: &str) -> Option<(i64, i64)> {
        let px = self.len(node.attr(x), key)?;
        let py = self.len(node.attr(y), key)?;
        Some((px, py))
    }

    fn start<'a>(
        &mut self,
        pull: &mut Pull<'a>,
        path: &mut Vec<&'a str>,
        tag: Tag<'a>,
    ) -> Result<(), Ipc2581Error> {
        let parent = path.last().copied();
        let name = tag.name;
        match (parent, name) {
            (None, _) => {
                if name != "IPC-2581" {
                    return Err(Ipc2581Error::new(
                        READ_NOT_IPC2581,
                        format!("the root element is {}", clipped(name)),
                    ));
                }
                tag.attr("revision")
                    .unwrap_or("")
                    .trim()
                    .clone_into(&mut self.doc.revision);
                path.push(name);
            }
            (Some("IPC-2581"), "Content" | "Ecad") => path.push(name),
            (Some("IPC-2581"), "HistoryRecord") => {
                if let Some(software) = tag.attr("software") {
                    self.doc.software = clean(software);
                }
                pull.skip_subtree().map_err(map_pull)?;
            }
            (Some("IPC-2581"), "Bom") => {
                let node = self.tree(pull, tag)?;
                self.read_bom(&node)?;
            }
            (Some("Content"), "FunctionMode") => {
                if let Some(mode) = tag.attr("mode") {
                    self.doc.modes.push(clean(mode));
                }
                pull.skip_subtree().map_err(map_pull)?;
            }
            (Some("Content"), "DictionaryLineDesc") => {
                let node = self.tree(pull, tag)?;
                self.read_line_dictionary(&node)?;
            }
            (Some("Content"), "DictionaryStandard") => {
                let node = self.tree(pull, tag)?;
                self.read_shape_dictionary(&node)?;
            }
            (Some("Content"), n) if n.starts_with("Dictionary") => {
                let unit = tag.attr("units").and_then(Unit::parse);
                let elements = pull.skip_subtree().map_err(map_pull)?;
                self.doc.dictionaries.push(DictionaryInfo {
                    name: clean(n),
                    unit,
                    elements,
                });
            }
            (Some("Ecad"), "CadHeader") => {
                match tag.attr("units").and_then(Unit::parse) {
                    Some(unit) => {
                        self.units = unit;
                        self.units_seen = true;
                        self.doc.units = Some(unit);
                    }
                    None => self.bad("CadHeader@units"),
                }
                path.push(name);
            }
            (Some("CadHeader"), "Spec") => {
                let node = self.tree(pull, tag)?;
                self.read_spec(&node)?;
            }
            (Some("Ecad"), "CadData") | (Some("CadData"), "LayerDesc" | "StepList") => {
                path.push(name);
            }
            (Some("CadData" | "LayerDesc"), "Layer") => {
                let node = self.tree(pull, tag)?;
                self.read_layer(&node)?;
            }
            (Some("CadData" | "LayerDesc"), "Stackup") => {
                let node = self.tree(pull, tag)?;
                self.read_stackup(&node)?;
            }
            (Some("CadData" | "StepList"), "Step") => {
                self.tick()?;
                self.keep(cost::<IpcStep>(0))?;
                self.unnamed_content = None;
                self.step = Some(IpcStep {
                    name: clean(tag.attr("name").unwrap_or("")),
                    ..IpcStep::default()
                });
                self.content = 0;
                path.push(name);
            }
            (Some("Step"), "Datum") => {
                let node = self.tree(pull, tag)?;
                let datum = self.coord(&node, "x", "y", "Datum@x,y");
                if let Some(step) = self.step.as_mut() {
                    step.datum_nm = datum;
                }
            }
            (Some("Step"), "Profile") => {
                let node = self.tree(pull, tag)?;
                let outline = self.read_outline(&node)?;
                if let Some(step) = self.step.as_mut() {
                    step.profile = outline;
                }
            }
            (Some("Step"), "PadStackDef") => {
                let node = self.tree(pull, tag)?;
                self.read_padstack_def(&node)?;
            }
            (Some("Step"), "PadStack") => {
                let node = self.tree(pull, tag)?;
                self.read_padstack_old(&node)?;
            }
            (Some("Step"), "Package") => {
                let node = self.tree(pull, tag)?;
                self.read_package(&node)?;
            }
            (Some("Step"), "Component") => {
                let node = self.tree(pull, tag)?;
                self.read_component(&node)?;
            }
            (Some("Step"), "LogicalNet") => {
                let node = self.tree(pull, tag)?;
                self.read_net(&node)?;
            }
            (Some("Step"), "PhyNetGroup") => path.push(name),
            (Some("PhyNetGroup"), "PhyNet") => {
                let node = self.tree(pull, tag)?;
                self.tick()?;
                let net = IpcPhyNet {
                    name: clean(node.attr("name").unwrap_or("")),
                    points: node.children_named("PhyNetPoint").count(),
                };
                self.keep(cost::<IpcPhyNet>(net.name.len()))?;
                if let Some(step) = self.step.as_mut() {
                    step.phy_nets.push(net);
                }
            }
            (Some("Step"), "StackupZone" | "BendArea") => {
                pull.skip_subtree().map_err(map_pull)?;
                if let Some(step) = self.step.as_mut() {
                    step.zones += 1;
                }
            }
            (Some("Step"), "LayerFeature") => {
                self.tick()?;
                let layer = match tag.attr("layerRef") {
                    Some(l) => clean(l),
                    None => {
                        self.bad("LayerFeature@layerRef");
                        String::new()
                    }
                };
                self.keep(cost::<LayerContent>(layer.len()))?;
                if let Some(step) = self.step.as_mut() {
                    let unnamed = layer.is_empty();
                    step.contents.push(LayerContent {
                        layer,
                        ..LayerContent::default()
                    });
                    self.content = step.contents.len() - 1;
                    if unnamed {
                        self.unnamed_content.get_or_insert(self.content);
                    }
                }
                path.push(name);
            }
            (Some("LayerFeature"), "Set") => {
                let node = self.tree(pull, tag)?;
                self.read_set(&node)?;
            }
            _ => {
                let count = pull.skip_subtree().map_err(map_pull)?;
                self.skip_named(name, count);
            }
        }
        Ok(())
    }

    fn read_line_dictionary(&mut self, node: &Node<'_>) -> Result<(), Ipc2581Error> {
        let unit = node
            .attr("units")
            .and_then(Unit::parse)
            .unwrap_or(self.units);
        let mut entries = 0usize;
        for entry in node.children_named("EntryLineDesc") {
            entries += 1;
            let id = match entry.attr("id") {
                Some(id) => id.to_owned(),
                None => continue,
            };
            let width = entry
                .child("LineDesc")
                .and_then(|d| d.attr("lineWidth"))
                .and_then(|w| to_nm(w, unit));
            match width {
                Some(w) => {
                    self.keep(cost::<(String, i64)>(id.len()))?;
                    self.line_widths.insert(id, w);
                }
                None => self.bad("EntryLineDesc@lineWidth"),
            }
        }
        self.doc.dictionaries.push(DictionaryInfo {
            name: "DictionaryLineDesc".to_owned(),
            unit: Some(unit),
            elements: entries,
        });
        Ok(())
    }

    fn read_shape_dictionary(&mut self, node: &Node<'_>) -> Result<(), Ipc2581Error> {
        let written = node.attr("units").and_then(Unit::parse);
        let unit = written.unwrap_or(self.units);
        for entry in node.children_named("EntryStandard") {
            self.tick()?;
            let Some(id) = entry.attr("id") else {
                self.bad("EntryStandard@id");
                continue;
            };
            let Some(shape) = entry.children.iter().find(|c| is_primitive(c.name())) else {
                self.bad("EntryStandard");
                continue;
            };
            let (id, shape) = (clean(id), primitive(shape, unit));
            self.keep(cost::<(String, PrimShape)>(id.len()))?;
            self.doc.shapes.insert(id, shape);
        }
        self.doc.dictionaries.push(DictionaryInfo {
            name: "DictionaryStandard".to_owned(),
            unit: written,
            elements: node.count(),
        });
        Ok(())
    }

    /// The turn and the mirror that the `Xform` of an element says; a bad angle is counted.
    fn turn_of(&mut self, node: &Node<'_>) -> (f64, bool) {
        let Some(xf) = node.child("Xform") else {
            return (0.0, false);
        };
        let rotation = match xf.attr("rotation") {
            Some(r) => to_f64(r).filter(|v| v.is_finite()).unwrap_or_else(|| {
                self.bad("Xform@rotation");
                0.0
            }),
            None => 0.0,
        };
        let mirror = xf
            .attr("mirror")
            .is_some_and(|m| m.trim().eq_ignore_ascii_case("true"));
        (rotation, mirror)
    }

    /// The place that the `Location` of an element says, the origin when it has none.
    fn location_of(&mut self, node: &Node<'_>, key: &str) -> (i64, i64) {
        node.child("Location")
            .and_then(|l| self.coord(l, "x", "y", key))
            .unwrap_or((0, 0))
    }

    fn read_pad(&mut self, node: &Node<'_>, net: &str, usage: &str) -> Result<(), Ipc2581Error> {
        if !self.options.keep_geometry {
            return Ok(());
        }
        // a pad without a place cannot be put anywhere: it is counted and left out
        let at = node
            .child("Location")
            .and_then(|l| self.coord(l, "x", "y", "Pad@Location"));
        let Some(at_nm) = at else {
            self.bad("Pad@Location");
            return Ok(());
        };
        let (rotation_deg, mirror) = self.turn_of(node);
        let item = IpcPad {
            net: net.to_owned(),
            at_nm,
            rotation_deg,
            mirror,
            shape: shape_of(node, self.units),
            padstack: clean(node.attr("padstackDefRef").unwrap_or("")),
            pin: node.child("PinRef").map(|p| {
                (
                    clean(p.attr("componentRef").unwrap_or("")),
                    clean(p.attr("pin").unwrap_or("")),
                )
            }),
            usage: usage.to_owned(),
        };
        let pin = item.pin.as_ref().map_or(0, |(a, b)| a.len() + b.len());
        let text = net.len() + usage.len() + item.padstack.len() + pin;
        self.keep(cost::<IpcPad>(text + shape_text(item.shape.as_ref())))?;
        self.content_mut(|c| c.pad_items.push(item));
        Ok(())
    }

    fn read_spec(&mut self, node: &Node<'_>) -> Result<(), Ipc2581Error> {
        self.tick()?;
        let name = match node.attr("name") {
            Some(n) => clean(n),
            None => {
                self.bad("Spec@name");
                return Ok(());
            }
        };
        let mut spec = IpcSpec {
            name,
            ..IpcSpec::default()
        };
        for part in &node.children {
            let kind = part.attr("type").unwrap_or("");
            let value_text = part.child("Property").and_then(|p| p.attr("value"));
            let value = value_text.and_then(to_f64);
            if value_text.is_some() && value.is_none() {
                self.bad("Property@value");
            }
            match (part.name(), kind) {
                ("General", "MATERIAL") => {
                    spec.material = part
                        .child("Property")
                        .and_then(|p| p.attr("text"))
                        .map(clean);
                }
                ("Dielectric", "DIELECTRIC_CONSTANT") => spec.dk = value,
                ("Dielectric", "LOSS_TANGENT") => spec.df = value,
                ("Dielectric", "RESIN_CONTENT") => spec.resin_percent = value,
                ("Conductor", "CONDUCTIVITY") => {
                    let unit = part
                        .child("Property")
                        .and_then(|p| p.attr("unit"))
                        .unwrap_or("")
                        .to_ascii_uppercase();
                    spec.conductivity_s_per_m = match (value, unit.as_str()) {
                        (Some(v), "MHO/CM" | "S/CM") => Some(v * 100.0),
                        (Some(v), "MHO/M" | "S/M") => Some(v),
                        (Some(_), _) => {
                            self.bad("Conductor@unit");
                            None
                        }
                        (None, _) => None,
                    };
                }
                ("Impedance", _) => {
                    if let Some(v) = part.attr("value").and_then(to_f64) {
                        spec.impedance_ohm = Some(v);
                    }
                }
                _ => {}
            }
        }
        let text = spec.name.len() + spec.material.as_ref().map_or(0, String::len);
        self.keep(cost::<IpcSpec>(text))?;
        self.doc.specs.push(spec);
        Ok(())
    }

    fn read_layer(&mut self, node: &Node<'_>) -> Result<(), Ipc2581Error> {
        self.tick()?;
        let Some(name) = node.attr("name") else {
            self.bad("Layer@name");
            return Ok(());
        };
        let span = node
            .child("Span")
            .and_then(|s| Some((clean(s.attr("fromLayer")?), clean(s.attr("toLayer")?))));
        let layer = IpcLayer {
            name: clean(name),
            function: LayerFunction::parse(node.attr("layerFunction").unwrap_or("")),
            side: Side::parse(node.attr("side").unwrap_or("")),
            negative: node
                .attr("polarity")
                .is_some_and(|p| p.trim().eq_ignore_ascii_case("NEGATIVE")),
            span,
            spec_refs: node
                .children_named("SpecRef")
                .filter_map(|s| s.attr("id").map(clean))
                .collect(),
        };
        let refs: usize = layer
            .spec_refs
            .iter()
            .map(|r| cost::<String>(r.len()))
            .sum();
        // the name is held twice: by the layer and by the set of names
        let names = 2 * cost::<String>(layer.name.len());
        self.keep(cost::<IpcLayer>(names + refs))?;
        self.layer_names.insert(layer.name.clone());
        self.doc.layers.push(layer);
        Ok(())
    }

    fn read_stackup(&mut self, node: &Node<'_>) -> Result<(), Ipc2581Error> {
        self.tick()?;
        let overall = self.len(node.attr("overallThickness"), "Stackup@overallThickness");
        let tol_plus = self.len(node.attr("tolPlus"), "Stackup@tolPlus");
        let tol_minus = self.len(node.attr("tolMinus"), "Stackup@tolMinus");
        let mut stackup = IpcStackup {
            name: clean(node.attr("name").unwrap_or("")),
            overall_thickness_nm: overall,
            tol_plus_nm: tol_plus,
            tol_minus_nm: tol_minus,
            where_measured: clean(node.attr("whereMeasured").unwrap_or("")),
            layers: Vec::new(),
        };
        let stack_index = self.doc.stackups.len();
        let mut groups: BTreeSet<String> = BTreeSet::new();
        // the pending references of this stack-up are the ones added from here on
        let first_pending = self.pending_specs.len();
        self.collect_stack(node, "", &mut stackup.layers, &mut groups, stack_index)?;
        let text = stackup.name.len() + stackup.where_measured.len();
        self.keep(cost::<IpcStackup>(text))?;
        // a layer that names a group is the group itself, not a layer of the board
        let before = stackup.layers.len();
        let dropped: BTreeSet<usize> = stackup
            .layers
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                groups.contains(&l.layer_ref) && !self.layer_names.contains(&l.layer_ref)
            })
            .map(|(i, _)| i)
            .collect();
        if !dropped.is_empty() {
            let mut index = 0usize;
            stackup.layers.retain(|_| {
                let keep = !dropped.contains(&index);
                index += 1;
                keep
            });
            // the pending references point at positions; renumber the ones of this stack-up
            let mut new_position: Vec<Option<usize>> = Vec::with_capacity(before);
            let mut next = 0usize;
            for old in 0..before {
                let keep = !dropped.contains(&old);
                new_position.push(keep.then_some(next));
                next += usize::from(keep);
            }
            for (s, l, id) in self.pending_specs.split_off(first_pending) {
                if let Some(Some(p)) = new_position.get(l) {
                    self.pending_specs.push((s, *p, id));
                }
            }
        }
        self.doc.stackups.push(stackup);
        Ok(())
    }

    fn collect_stack(
        &mut self,
        node: &Node<'_>,
        group: &str,
        out: &mut Vec<StackLayer>,
        groups: &mut BTreeSet<String>,
        stack_index: usize,
    ) -> Result<(), Ipc2581Error> {
        for child in &node.children {
            match child.name() {
                "StackupGroup" => {
                    self.tick()?;
                    let name = clean(child.attr("name").unwrap_or(""));
                    self.keep(cost::<String>(name.len()))?;
                    groups.insert(name.clone());
                    self.collect_stack(child, &name, out, groups, stack_index)?;
                }
                "StackupLayer" => {
                    self.tick()?;
                    let layer_ref = clean(child.attr("layerOrGroupRef").unwrap_or(""));
                    let thickness_nm = self.len(child.attr("thickness"), "StackupLayer@thickness");
                    let tol_plus_nm = self.len(child.attr("tolPlus"), "StackupLayer@tolPlus");
                    let tol_minus_nm = self.len(child.attr("tolMinus"), "StackupLayer@tolMinus");
                    let sequence = child.attr("sequence").and_then(|s| s.trim().parse().ok());
                    let position = out.len();
                    for spec_ref in child.children_named("SpecRef") {
                        if let Some(id) = spec_ref.attr("id") {
                            self.tick()?;
                            let id = clean(id);
                            self.keep(cost::<(usize, usize, String)>(id.len()))?;
                            self.pending_specs.push((stack_index, position, id));
                        }
                    }
                    // a specification copies its material into the layer: 320 bytes at most
                    self.keep(cost::<StackLayer>(layer_ref.len() + group.len() + 320))?;
                    out.push(StackLayer {
                        layer_ref,
                        thickness_nm,
                        tol_plus_nm,
                        tol_minus_nm,
                        sequence,
                        group: group.to_owned(),
                        material_type: child.attr("materialType").map(clean),
                        spec: None,
                    });
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn poly_points(&mut self, poly: &Node<'_>, xf: Xf) -> Result<Vec<PolyPoint>, Ipc2581Error> {
        let mut points = Vec::new();
        for step in &poly.children {
            let curve = match step.name() {
                "PolyBegin" | "PolyStepSegment" => false,
                "PolyStepCurve" => true,
                _ => continue,
            };
            let Some((x, y)) = self.coord(step, "x", "y", "Poly@x,y") else {
                continue;
            };
            let center_nm = if curve {
                self.coord(step, "centerX", "centerY", "PolyStepCurve@centerX,centerY")
                    .map(|center| xf.apply(center))
            } else {
                None
            };
            let clockwise = step
                .attr("clockwise")
                .is_some_and(|c| c.trim().eq_ignore_ascii_case("true"))
                != xf.reverses_arcs();
            let (px, py) = xf.apply((x, y));
            points.push(PolyPoint {
                x_nm: px,
                y_nm: py,
                center_nm,
                clockwise,
            });
        }
        self.keep(cost::<Vec<PolyPoint>>(
            points.len() * size_of::<PolyPoint>(),
        ))?;
        Ok(points)
    }

    fn read_outline(&mut self, node: &Node<'_>) -> Result<Option<IpcOutline>, Ipc2581Error> {
        let Some(polygon) = node.child("Polygon") else {
            return Ok(None);
        };
        let outer = self.poly_points(polygon, Xf::at(0, 0))?;
        let mut cutouts = Vec::new();
        for cut in node.children_named("Cutout") {
            cutouts.push(self.poly_points(cut, Xf::at(0, 0))?);
        }
        Ok(Some(IpcOutline { outer, cutouts }))
    }

    fn hole_of(&mut self, node: &Node<'_>, layer: &str, offset: (i64, i64)) -> Option<Hole> {
        let diameter = self.len(node.attr("diameter"), "Hole@diameter");
        let Some(diameter_nm) = diameter else {
            if node.attr("diameter").is_none() {
                self.bad("Hole@diameter");
            }
            return None;
        };
        // a hole whose place cannot be read is left out, not put at zero
        let (x, y) = (
            self.len(node.attr("x"), "Hole@x"),
            self.len(node.attr("y"), "Hole@y"),
        );
        let (Some(x), Some(y)) = (x, y) else {
            for (name, subject) in [("x", "Hole@x"), ("y", "Hole@y")] {
                if node.attr(name).is_none() {
                    self.bad(subject);
                }
            }
            return None;
        };
        Some(Hole {
            name: clean(node.attr("name").unwrap_or("")),
            diameter_nm,
            plating: Plating::parse(node.attr("platingStatus").unwrap_or("")),
            plus_tol_nm: self.len(node.attr("plusTol"), "Hole@plusTol").unwrap_or(0),
            minus_tol_nm: self
                .len(node.attr("minusTol"), "Hole@minusTol")
                .unwrap_or(0),
            x_nm: x.saturating_add(offset.0),
            y_nm: y.saturating_add(offset.1),
            layer: layer.to_owned(),
            net: String::new(),
        })
    }

    fn read_padstack_def(&mut self, node: &Node<'_>) -> Result<(), Ipc2581Error> {
        let mut def = IpcPadstack {
            name: clean(node.attr("name").unwrap_or("")),
            holes: Vec::new(),
            pads: Vec::new(),
            defs: Vec::new(),
        };
        self.tick()?;
        self.keep(cost::<IpcPadstack>(def.name.len()))?;
        for child in &node.children {
            match child.name() {
                "PadstackHoleDef" => {
                    self.tick()?;
                    if let Some(h) = self.hole_of(child, "", (0, 0)) {
                        self.keep(cost::<Hole>(h.name.len()))?;
                        def.holes.push(h);
                    }
                }
                "PadstackPadDef" => {
                    self.tick()?;
                    let layer = clean(child.attr("layerRef").unwrap_or(""));
                    let usage = clean(child.attr("padUse").unwrap_or(""));
                    def.pads.push((layer.clone(), usage.clone()));
                    let offset_nm = self.location_of(child, "PadstackPadDef@Location");
                    let shape = shape_of(child, self.units);
                    // the layer and the use are held twice
                    let text = 2 * (layer.len() + usage.len()) + shape_text(shape.as_ref());
                    self.keep(cost::<IpcPadDef>(text))?;
                    def.defs.push(IpcPadDef {
                        layer,
                        usage,
                        offset_nm,
                        shape,
                    });
                }
                _ => {}
            }
        }
        if let Some(step) = self.step.as_mut() {
            step.padstacks.push(def);
        }
        Ok(())
    }

    /// The older form of a padstack: a hole for each `LayerHole`, a count for each `LayerPad`.
    fn read_padstack_old(&mut self, node: &Node<'_>) -> Result<(), Ipc2581Error> {
        // some writers (this one too) use the element `PadStack` for a definition
        let is_definition = node
            .children
            .iter()
            .any(|c| matches!(c.name(), "PadstackHoleDef" | "PadstackPadDef"));
        if is_definition {
            return self.read_padstack_def(node);
        }
        let pads = node.children_named("LayerPad").count();
        let mut holes = Vec::new();
        for child in node.children_named("LayerHole") {
            self.tick()?;
            if let Some(h) = self.hole_of(child, "", (0, 0)) {
                self.keep(cost::<Hole>(h.name.len()))?;
                holes.push(h);
            }
        }
        if self.step.is_some() && self.unnamed_content.is_none() {
            self.keep(cost::<LayerContent>(0))?;
        }
        if let Some(step) = self.step.as_mut() {
            step.holes.append(&mut holes);
            let at = *self.unnamed_content.get_or_insert_with(|| {
                step.contents.push(LayerContent::default());
                step.contents.len() - 1
            });
            step.contents[at].pads = step.contents[at].pads.saturating_add(pads);
            step.contents[at].old_pads = step.contents[at].old_pads.saturating_add(pads);
        }
        for _ in 0..pads {
            self.tick()?;
        }
        Ok(())
    }

    fn read_package(&mut self, node: &Node<'_>) -> Result<(), Ipc2581Error> {
        self.tick()?;
        let mut pin_items = Vec::new();
        for pin in node.children_named("Pin") {
            self.tick()?;
            let at_nm = self.location_of(pin, "Pin@Location");
            let (rotation_deg, _) = self.turn_of(pin);
            let number = clean(pin.attr("number").unwrap_or(""));
            let shape = shape_of(pin, self.units);
            self.keep(cost::<IpcPin>(number.len() + shape_text(shape.as_ref())))?;
            pin_items.push(IpcPin {
                number,
                at_nm,
                rotation_deg,
                shape,
                through: pin
                    .attr("type")
                    .is_some_and(|t| t.trim().eq_ignore_ascii_case("THRU")),
            });
        }
        let height = self.len(node.attr("height"), "Package@height");
        let package = IpcPackage {
            name: clean(node.attr("name").unwrap_or("")),
            kind: clean(node.attr("type").unwrap_or("")),
            height_nm: height,
            pins: pin_items.len(),
            pin_items,
        };
        self.keep(cost::<IpcPackage>(package.name.len() + package.kind.len()))?;
        if let Some(step) = self.step.as_mut() {
            step.packages.push(package);
        }
        Ok(())
    }

    fn read_component(&mut self, node: &Node<'_>) -> Result<(), Ipc2581Error> {
        self.tick()?;
        let (x, y) = node
            .child("Location")
            .and_then(|l| self.coord(l, "x", "y", "Component@Location"))
            .unwrap_or((0, 0));
        let (rotation_deg, mirror) = self.turn_of(node);
        let component = IpcComponent {
            ref_des: clean(node.attr("refDes").unwrap_or("")),
            package: clean(node.attr("packageRef").unwrap_or("")),
            part: clean(node.attr("part").unwrap_or("")),
            layer: clean(node.attr("layerRef").unwrap_or("")),
            mount: clean(node.attr("mountType").unwrap_or("")),
            x_nm: x,
            y_nm: y,
            rotation_deg,
            mirror,
        };
        let text = component.ref_des.len() + component.package.len() + component.part.len();
        let more = component.layer.len() + component.mount.len();
        self.keep(cost::<IpcComponent>(text + more))?;
        if let Some(step) = self.step.as_mut() {
            step.components.push(component);
        }
        Ok(())
    }

    fn read_net(&mut self, node: &Node<'_>) -> Result<(), Ipc2581Error> {
        self.tick()?;
        let mut pins = Vec::new();
        for pin in node
            .children_named("PinRef")
            .chain(node.children_named("LogicalNetPin"))
        {
            let component = pin.attr("componentRef").unwrap_or("");
            let number = pin.attr("pin").unwrap_or("");
            let pair = (clean(component), clean(number));
            self.keep(cost::<(String, String)>(pair.0.len() + pair.1.len()))?;
            pins.push(pair);
        }
        let net = IpcNet {
            name: clean(node.attr("name").unwrap_or("")),
            class: clean(node.attr("netClass").unwrap_or("")),
            pins,
        };
        self.keep(cost::<IpcNet>(net.name.len() + net.class.len()))?;
        if let Some(step) = self.step.as_mut() {
            step.nets.push(net);
        }
        Ok(())
    }

    fn read_bom(&mut self, node: &Node<'_>) -> Result<(), Ipc2581Error> {
        let mut bom = IpcBom {
            name: clean(node.attr("name").unwrap_or("")),
            items: Vec::new(),
        };
        for item in node.children_named("BomItem") {
            self.tick()?;
            let number = |reader: &mut Reader, key: &str, value: Option<&str>| -> Option<u64> {
                let text = value?;
                match text.trim().parse::<u64>() {
                    Ok(n) => Some(n),
                    Err(_) => {
                        reader.bad(key);
                        None
                    }
                }
            };
            let quantity = number(self, "BomItem@quantity", item.attr("quantity"));
            let pin_count = number(self, "BomItem@pinCount", item.attr("pinCount"));
            let line = IpcBomItem {
                part: clean(item.attr("OEMDesignNumberRef").unwrap_or("")),
                quantity,
                pin_count,
                category: clean(item.attr("category").unwrap_or("")),
                ref_des: item
                    .children_named("RefDes")
                    .map(|r| clean(r.attr("name").unwrap_or("")))
                    .collect(),
            };
            let refs: usize = line.ref_des.iter().map(|r| cost::<String>(r.len())).sum();
            let text = line.part.len() + line.category.len() + refs;
            self.keep(cost::<IpcBomItem>(text))?;
            bom.items.push(line);
        }
        self.keep(cost::<IpcBom>(bom.name.len()))?;
        self.doc.boms.push(bom);
        Ok(())
    }

    fn width_of(&mut self, node: &Node<'_>) -> i64 {
        if let Some(desc) = node.child("LineDesc") {
            return self
                .len(desc.attr("lineWidth"), "LineDesc@lineWidth")
                .unwrap_or(0);
        }
        if let Some(id) = node.child("LineDescRef").and_then(|r| r.attr("id")) {
            return match self.line_widths.get(id) {
                Some(w) => *w,
                None => {
                    self.bad("LineDescRef@id");
                    0
                }
            };
        }
        0
    }

    fn read_set(&mut self, node: &Node<'_>) -> Result<(), Ipc2581Error> {
        let net = clean(node.attr("net").unwrap_or(""));
        let layer = self
            .step
            .as_ref()
            .and_then(|s| s.contents.get(self.content))
            .map(|c| c.layer.clone())
            .unwrap_or_default();
        let usage = clean(node.attr("padUsage").unwrap_or(""));
        // a set of negative polarity takes copper away: its geometry is not kept as copper
        let negative = node
            .attr("polarity")
            .is_some_and(|p| p.trim().eq_ignore_ascii_case("NEGATIVE"));
        let kept = self.kept_lengths();
        let loose = self.loose_shapes();
        for child in &node.children {
            match child.name() {
                "Pad" => {
                    self.tick()?;
                    self.content_mut(|c| c.pads += 1);
                    self.read_pad(child, &net, &usage)?;
                }
                "Hole" => {
                    self.tick()?;
                    if let Some(mut h) = self.hole_of(child, &layer, (0, 0)) {
                        h.net.clone_from(&net);
                        self.keep(cost::<Hole>(h.name.len() + h.layer.len() + h.net.len()))?;
                        if let Some(step) = self.step.as_mut() {
                            step.holes.push(h);
                        }
                        self.content_mut(|c| c.holes += 1);
                    }
                }
                "SlotCavity" => {
                    self.tick()?;
                    self.content_mut(|c| c.slots += 1);
                }
                other if is_loose_shape(other) => {
                    self.tick()?;
                    self.content_mut(|c| c.loose_shapes += 1);
                    self.skip_named(other, 1);
                }
                "Features" => {
                    let offset = child
                        .child("Location")
                        .and_then(|l| self.coord(l, "x", "y", "Features@Location"))
                        .unwrap_or((0, 0));
                    let xf = self.features_xform(child, offset);
                    self.geometry(child, &net, xf)?;
                }
                other => self.skip_named(other, 1),
            }
        }
        if negative {
            self.content_mut(|c| {
                c.negative_sets += 1;
                c.loose_shapes = loose;
                c.pad_items.truncate(kept[0]);
                c.line_items.truncate(kept[1]);
                c.arc_items.truncate(kept[2]);
                c.polyline_items.truncate(kept[3]);
                c.region_items.truncate(kept[4]);
            });
        }
        Ok(())
    }

    /// How many shapes and fiducials outside a pad the current layer has.
    fn loose_shapes(&self) -> usize {
        self.step
            .as_ref()
            .and_then(|s| s.contents.get(self.content))
            .map_or(0, |c| c.loose_shapes)
    }

    /// How many pads, lines, arcs, polylines and regions are kept for the current layer.
    fn kept_lengths(&self) -> [usize; 5] {
        self.step
            .as_ref()
            .and_then(|s| s.contents.get(self.content))
            .map_or([0; 5], |c| {
                [
                    c.pad_items.len(),
                    c.line_items.len(),
                    c.arc_items.len(),
                    c.polyline_items.len(),
                    c.region_items.len(),
                ]
            })
    }

    /// The placement of a group of features: the `Xform` of the element and its `Location`.
    fn features_xform(&mut self, features: &Node<'_>, offset: (i64, i64)) -> Xf {
        let mut xf = Xf::at(offset.0, offset.1);
        let Some(node) = features.child("Xform") else {
            return xf;
        };
        if let Some(text) = node.attr("rotation") {
            match to_f64(text) {
                Some(r) => xf.rotation_deg = r,
                None => self.bad("Xform@rotation"),
            }
        }
        if let Some(text) = node.attr("scale") {
            match to_f64(text) {
                Some(s) if s > 0.0 => xf.scale = s,
                _ => self.bad("Xform@scale"),
            }
        }
        xf.mirror = node
            .attr("mirror")
            .is_some_and(|m| m.trim().eq_ignore_ascii_case("true"));
        if let Some(dx) = self.len(node.attr("xOffset"), "Xform@xOffset") {
            xf.dx = xf.dx.saturating_add(dx);
        }
        if let Some(dy) = self.len(node.attr("yOffset"), "Xform@yOffset") {
            xf.dy = xf.dy.saturating_add(dy);
        }
        if !xf.is_plain() {
            self.content_mut(|c| c.placed_features += 1);
        }
        xf
    }

    fn content_mut(&mut self, f: impl FnOnce(&mut LayerContent)) {
        let index = self.content;
        if let Some(c) = self.step.as_mut().and_then(|s| s.contents.get_mut(index)) {
            f(c);
        }
    }

    fn geometry(&mut self, parent: &Node<'_>, net: &str, xf: Xf) -> Result<(), Ipc2581Error> {
        let keep = self.options.keep_geometry;
        for child in &parent.children {
            match child.name() {
                "Line" => {
                    self.tick()?;
                    let from = self.coord(child, "startX", "startY", "Line@start");
                    let to = self.coord(child, "endX", "endY", "Line@end");
                    let width = self.width_of(child);
                    self.content_mut(|c| c.lines += 1);
                    if let (true, Some(f), Some(t)) = (keep, from, to) {
                        let item = IpcLine {
                            net: net.to_owned(),
                            from_nm: xf.apply(f),
                            to_nm: xf.apply(t),
                            width_nm: width,
                        };
                        self.keep(cost::<IpcLine>(net.len()))?;
                        self.content_mut(|c| c.line_items.push(item));
                    }
                }
                "Arc" => {
                    self.tick()?;
                    let from = self.coord(child, "startX", "startY", "Arc@start");
                    let to = self.coord(child, "endX", "endY", "Arc@end");
                    let center = self.coord(child, "centerX", "centerY", "Arc@center");
                    let width = self.width_of(child);
                    let clockwise = child
                        .attr("clockwise")
                        .is_some_and(|c| c.trim().eq_ignore_ascii_case("true"))
                        != xf.reverses_arcs();
                    self.content_mut(|c| c.arcs += 1);
                    if let (true, Some(f), Some(t), Some(m)) = (keep, from, to, center) {
                        let item = IpcArc {
                            net: net.to_owned(),
                            from_nm: xf.apply(f),
                            to_nm: xf.apply(t),
                            center_nm: xf.apply(m),
                            clockwise,
                            width_nm: width,
                        };
                        self.keep(cost::<IpcArc>(net.len()))?;
                        self.content_mut(|c| c.arc_items.push(item));
                    }
                }
                "Polyline" => {
                    self.tick()?;
                    let width = self.width_of(child);
                    self.content_mut(|c| c.polylines += 1);
                    if keep {
                        let points = self.poly_points(child, xf)?;
                        self.keep(cost::<IpcPolyline>(net.len()))?;
                        let item = IpcPolyline {
                            net: net.to_owned(),
                            width_nm: width,
                            points,
                        };
                        self.content_mut(|c| c.polyline_items.push(item));
                    }
                }
                "Contour" => {
                    self.tick()?;
                    self.content_mut(|c| c.regions += 1);
                    if keep {
                        let outer = match child.child("Polygon") {
                            Some(p) => self.poly_points(p, xf)?,
                            None => Vec::new(),
                        };
                        let mut cutouts = Vec::new();
                        for cut in child.children_named("Cutout") {
                            cutouts.push(self.poly_points(cut, xf)?);
                        }
                        self.keep(cost::<IpcRegion>(net.len()))?;
                        let item = IpcRegion {
                            net: net.to_owned(),
                            outer,
                            cutouts,
                        };
                        self.content_mut(|c| c.region_items.push(item));
                    }
                }
                "UserSpecial" => self.geometry(child, net, xf)?,
                other if is_loose_shape(other) => {
                    self.tick()?;
                    self.content_mut(|c| c.loose_shapes += 1);
                    self.skip_named(other, 1);
                }
                other => self.skip_named(other, 1),
            }
        }
        Ok(())
    }

    fn finish(mut self) -> IpcDoc {
        // the specifications the layers of the stack-up refer to
        let pending = std::mem::take(&mut self.pending_specs);
        // the first specification of each name, so that a reference is found in one step
        let mut by_name: HashMap<&str, usize> = HashMap::with_capacity(self.doc.specs.len());
        for (index, spec) in self.doc.specs.iter().enumerate() {
            by_name.entry(spec.name.as_str()).or_insert(index);
        }
        for (s, l, id) in pending {
            let spec = by_name
                .get(id.as_str())
                .and_then(|&index| self.doc.specs.get(index))
                .cloned();
            let target = self
                .doc
                .stackups
                .get_mut(s)
                .and_then(|st| st.layers.get_mut(l));
            if let (Some(layer), Some(spec)) = (target, spec) {
                layer.spec = Some(match layer.spec.take() {
                    None => spec,
                    Some(mut have) => {
                        have.material = have.material.or(spec.material);
                        have.dk = have.dk.or(spec.dk);
                        have.df = have.df.or(spec.df);
                        have.resin_percent = have.resin_percent.or(spec.resin_percent);
                        have.conductivity_s_per_m =
                            have.conductivity_s_per_m.or(spec.conductivity_s_per_m);
                        have.impedance_ohm = have.impedance_ohm.or(spec.impedance_ohm);
                        have
                    }
                });
            }
        }
        let mut findings: Vec<Finding> = Vec::new();
        if !self.units_seen {
            findings.push(Finding::new(
                READ_VALUE_INVALID,
                Severity::Warning,
                Some("CadHeader@units"),
                "the unit of the lengths is missing or unknown; millimetres are assumed",
            ));
        }
        for (name, count) in &self.doc.skipped {
            findings.push(Finding::new(
                READ_SKIPPED,
                Severity::Info,
                Some(name),
                format!("{count} times"),
            ));
        }
        for (key, count) in &self.bad {
            findings.push(Finding::new(
                READ_VALUE_INVALID,
                Severity::Warning,
                Some(key),
                format!("{count} times"),
            ));
        }
        for (text, count) in &self.notes {
            findings.push(Finding::new(
                READ_VALUE_INVALID,
                Severity::Info,
                None,
                format!("{text}: {count}"),
            ));
        }
        if findings.len() > self.options.max_findings {
            let more = findings.len() - self.options.max_findings;
            findings.truncate(self.options.max_findings);
            findings.push(Finding::new(
                READ_SKIPPED,
                Severity::Info,
                None,
                format!("{more} more findings are not listed"),
            ));
        }
        self.doc.findings = findings;
        self.doc
    }
}
