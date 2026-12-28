// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-libedit/src/altium.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! An EAGLE library made from the footprint library (`.PcbLib`) and the symbol library (`.SchLib`)
//! of Altium Designer: a package for each footprint, a symbol for each part of each symbol and a
//! device set that joins them, with the connection of every pin to the pad of its number.
//!
//! Whatever is changed or cannot be carried is counted as a [`ConvertNote`]; nothing is dropped
//! without one. The files are only read, and the library is written by [`crate::save_new`], which
//! never replaces a file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use eh3d_phoenix_altium::codes::AltiumError;
use eh3d_phoenix_altium::libnote::LibNote;
use eh3d_phoenix_altium::pcb::{PcbArc, PcbPad, PcbText};
use eh3d_phoenix_altium::pcblib::{LibFootprint, PcbLib};
use eh3d_phoenix_altium::schlib::{SchLib, SchPin, SchShape, SchSymbol};
use eh3d_phoenix_altium::{read_pcblib_library, read_schlib_library, Limits as AltiumLimits};
use eh3d_phoenix_eagle::Element;

use crate::model::{
    Circle, Connect, Device, DeviceSet, Gate, Hole, Item, Library, Package, Pad, PadShape, Pin,
    Rect, Smd, Symbol, Text, Wire, LAYER_NAMES, LAYER_SYMBOLS, LAYER_T_NAMES, LAYER_T_VALUES,
    LAYER_VALUES,
};
use crate::write::fmt_mm;

/// The most examples a note keeps.
const MAX_EXAMPLES: usize = 5;
/// The grid the middle of a symbol is snapped to: 0.1 inch.
const SYMBOL_GRID: i64 = 2_540_000;
/// The height of the texts of a symbol.
const SYMBOL_TEXT: i64 = 1_778_000;
/// The height of the >NAME and >VALUE texts added to a footprint.
const PACKAGE_TEXT: i64 = 1_270_000;
/// The pin lengths of EAGLE.
const PIN_LENGTHS: [(i64, &str); 4] = [
    (0, "point"),
    (2_540_000, "short"),
    (5_080_000, "middle"),
    (7_620_000, "long"),
];

/// What the conversion does with the origin.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AltiumOptions {
    /// Keep the origin of the files instead of moving it to the middle of the pads and of the
    /// symbol.
    pub keep_origin: bool,
}

/// One kind of change or loss, how often it happened and on what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertNote {
    /// The kind.
    pub note: LibNote,
    /// How many.
    pub count: usize,
    /// The first few things it happened to.
    pub examples: Vec<String>,
}

/// What the library has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConvertCounts {
    /// Packages.
    pub footprints: usize,
    /// Symbols.
    pub symbols: usize,
    /// Device sets.
    pub devicesets: usize,
    /// Pads of all packages.
    pub pads: usize,
    /// Pins of all symbols.
    pub pins: usize,
    /// Connections of pins to pads (a pin with two pads counts once).
    pub connections: usize,
}

/// The library and what was not carried into it as it was.
#[derive(Debug, Clone, PartialEq)]
pub struct Converted {
    /// The library.
    pub library: Library,
    /// What it has.
    pub counts: ConvertCounts,
    /// What was changed or left out.
    pub notes: Vec<ConvertNote>,
}

#[derive(Default)]
struct Notes(BTreeMap<LibNote, (usize, Vec<String>)>);

impl Notes {
    fn add(&mut self, note: LibNote, on: impl Into<String>) {
        self.many(note, 1, on);
    }

    fn many(&mut self, note: LibNote, count: usize, on: impl Into<String>) {
        if count == 0 {
            return;
        }
        let entry = self.0.entry(note).or_default();
        entry.0 += count;
        let on = on.into();
        if !on.is_empty() && entry.1.len() < MAX_EXAMPLES && !entry.1.contains(&on) {
            entry.1.push(on);
        }
    }

    fn done(self) -> Vec<ConvertNote> {
        self.0
            .into_iter()
            .map(|(note, (count, examples))| ConvertNote {
                note,
                count,
                examples,
            })
            .collect()
    }
}

/// A length rounded to 0.1 micrometre, so that the binary units of the file give clean numbers.
fn tidy(v: i64) -> i64 {
    (v + 50 * v.signum()) / 100 * 100
}

/// A name that EAGLE takes: no blanks and, for `wild`, none of its two wildcards.
fn clean(name: &str, wild: bool, notes: &mut Notes) -> String {
    let joined = name.split_whitespace().collect::<Vec<_>>().join("_");
    let out: String = joined
        .chars()
        .map(|c| {
            if c.is_control() || (wild && (c == '*' || c == '?')) {
                '_'
            } else {
                c
            }
        })
        .collect();
    if out != name.trim() {
        notes.add(LibNote::Renamed, name);
    }
    out
}

/// `name`, with `_2`, `_3`... when it is taken (names of EAGLE do not tell the case apart).
fn unique(name: String, taken: &mut BTreeSet<String>, notes: &mut Notes) -> String {
    let base = if name.is_empty() {
        "UNNAMED".to_owned()
    } else {
        name
    };
    let mut out = base.clone();
    let mut n = 1;
    while !taken.insert(out.to_uppercase()) {
        n += 1;
        out = format!("{base}_{n}");
    }
    if n > 1 {
        notes.add(LibNote::Renamed, out.clone());
    }
    out
}

fn element(name: &str, attrs: &[(&str, &str)], text: &str, children: Vec<Element>) -> Element {
    Element {
        name: name.to_owned(),
        attrs: attrs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        text: text.to_owned(),
        children,
    }
}

fn description(text: &str) -> Vec<Element> {
    if text.is_empty() {
        Vec::new()
    } else {
        vec![element("description", &[], text, Vec::new())]
    }
}

/// A turn in degrees as EAGLE writes it; empty for none.
fn rot(degrees: f64) -> String {
    let d = ((degrees * 1000.0).round() as i64).rem_euclid(360_000);
    if d == 0 {
        String::new()
    } else {
        format!("R{}", fmt_mm(d * 1000))
    }
}

/// The layer of EAGLE of a layer of the board file, and the note it needs.
fn layer_of(layer: u8) -> Option<(u32, Option<LibNote>)> {
    Some(match layer {
        1 => (1, Some(LibNote::CopperDrawing)),
        32 => (16, Some(LibNote::CopperDrawing)),
        33 => (21, None),
        34 => (22, None),
        35 => (31, None),
        36 => (32, None),
        37 => (29, None),
        38 => (30, None),
        56 => (39, None),
        57..=72 => (51, Some(LibNote::Mechanical)),
        _ => return None,
    })
}

fn placed_layer(layer: u8, what: &str, notes: &mut Notes) -> Option<u32> {
    match layer_of(layer) {
        Some((out, note)) => {
            if let Some(note) = note {
                notes.add(note, what);
            }
            Some(out)
        }
        None => {
            notes.add(LibNote::LayerLeft, format!("{what}: layer {layer}"));
            None
        }
    }
}

fn pad_item(pad: &PcbPad, name: String, shift: (i64, i64), what: &str, notes: &mut Notes) -> Item {
    let (x, y) = (tidy(pad.at.0) - shift.0, tidy(pad.at.1) - shift.1);
    let through = pad.hole > 0 && pad.common.layer != 1 && pad.common.layer != 32;
    let through = through || (pad.hole > 0 && pad.common.layer == 74);
    let at = format!("{what}.{name}");
    let mut degrees = pad.rotation_deg.rem_euclid(360.0);
    if !through {
        let bottom = pad.common.layer == 32;
        let size = if bottom { pad.bottom } else { pad.top };
        let (shape, round) = if bottom {
            (pad.shapes[2], pad.round_bottom)
        } else {
            (pad.shapes[0], pad.round_top)
        };
        let roundness = match (shape, round) {
            (_, Some(r)) => u32::from(r.min(100)),
            (1, None) => 100,
            (3, None) => {
                notes.add(LibNote::PadShape, at.clone());
                0
            }
            _ => 0,
        };
        // all these shapes are the same after half a turn
        degrees %= 180.0;
        let (mut dx, mut dy) = (tidy(size.0), tidy(size.1));
        if (degrees - 90.0).abs() < 0.01 {
            std::mem::swap(&mut dx, &mut dy);
            degrees = 0.0;
        } else if degrees < 0.01 || degrees > 179.99 {
            degrees = 0.0;
        }
        return Item::Smd(Smd {
            name,
            x,
            y,
            dx,
            dy,
            layer: if bottom { 16 } else { 1 },
            roundness,
            rot: rot(degrees),
            ..Smd::default()
        });
    }
    if pad.slot.is_some() {
        notes.add(LibNote::Slot, at.clone());
    }
    if pad.square_hole {
        notes.add(LibNote::SquareHole, at.clone());
    }
    if pad.inner != pad.top || pad.bottom != pad.top || pad.shapes != [pad.shapes[0]; 3] {
        notes.add(LibNote::PadStack, at.clone());
    }
    let (w, h) = (tidy(pad.top.0), tidy(pad.top.1));
    let drill = tidy(pad.hole);
    if !pad.plated {
        if w.max(h) <= drill {
            return Item::Hole(Hole {
                x,
                y,
                drill,
                ..Hole::default()
            });
        }
        notes.add(LibNote::NonPlated, at.clone());
    }
    let equal = (w - h).abs() <= 1000;
    let shape = match (pad.shapes[0], equal) {
        (3, true) => PadShape::Octagon,
        (1, true) => PadShape::Round,
        (2, true) => PadShape::Square,
        _ => {
            notes.add(LibNote::PadShape, at);
            PadShape::Long
        }
    };
    if shape == PadShape::Long && h > w {
        degrees += 90.0;
    }
    if shape == PadShape::Round {
        degrees = 0.0;
    } else {
        degrees %= if shape == PadShape::Long { 180.0 } else { 90.0 };
    }
    Item::Pad(Pad {
        name,
        x,
        y,
        drill,
        diameter: w.min(h),
        shape,
        rot: rot(degrees),
        ..Pad::default()
    })
}

fn polar(center: (i64, i64), radius: i64, degrees: f64) -> (i64, i64) {
    let a = degrees.to_radians();
    (
        tidy(center.0 + (radius as f64 * a.cos()).round() as i64),
        tidy(center.1 + (radius as f64 * a.sin()).round() as i64),
    )
}

/// An arc as a wire with a curve, or a circle when it is a whole turn.
fn arc_item(center: (i64, i64), radius: i64, start: f64, end: f64, width: i64, layer: u32) -> Item {
    let mut sweep = (end - start).rem_euclid(360.0);
    if sweep < 0.001 || sweep > 359.999 {
        sweep = 360.0;
    }
    if sweep >= 360.0 {
        return Item::Circle(Circle {
            layer,
            x: center.0,
            y: center.1,
            radius,
            width,
            ..Circle::default()
        });
    }
    let (x1, y1) = polar(center, radius, start);
    let (x2, y2) = polar(center, radius, end);
    Item::Wire(Wire {
        layer,
        x1,
        y1,
        x2,
        y2,
        width,
        curve: (sweep * 1000.0).round() as i64 * 1000,
        ..Wire::default()
    })
}

fn wire(layer: u32, from: (i64, i64), to: (i64, i64), width: i64) -> Item {
    Item::Wire(Wire {
        layer,
        x1: from.0,
        y1: from.1,
        x2: to.0,
        y2: to.1,
        width,
        ..Wire::default()
    })
}

fn label(layer: u32, x: i64, y: i64, size: i64, rotation: String, content: &str) -> Item {
    Item::Text(Text {
        layer,
        x,
        y,
        size,
        rot: rotation,
        content: content.to_owned(),
        ..Text::default()
    })
}

/// The smallest box of some points.
fn extent(points: impl Iterator<Item = (i64, i64)>) -> Option<(i64, i64, i64, i64)> {
    points.fold(None, |b, (x, y)| {
        Some(match b {
            None => (x, y, x, y),
            Some((a, c, d, e)) => (a.min(x), c.min(y), d.max(x), e.max(y)),
        })
    })
}

/// The name of each pad of a footprint in the package and the pads of each number.
struct PadNames {
    of_number: BTreeMap<String, Vec<String>>,
    all: Vec<String>,
}

fn package(
    footprint: &LibFootprint,
    name: &str,
    options: &AltiumOptions,
    notes: &mut Notes,
) -> (Package, PadNames) {
    let drawing = &footprint.drawing;
    let box_of = extent(footprint.pads.iter().map(|p| (tidy(p.at.0), tidy(p.at.1))))
        .or_else(|| extent(drawing.tracks.iter().flat_map(|t| [t.from, t.to])));
    let shift = match box_of {
        Some((x1, y1, x2, y2)) if !options.keep_origin => {
            (tidy((x1 + x2) / 2), tidy((y1 + y2) / 2))
        }
        _ => (0, 0),
    };
    if shift != (0, 0) {
        notes.add(
            LibNote::Origin,
            format!("{name}: ({}, {}) mm", fmt_mm(shift.0), fmt_mm(shift.1)),
        );
    }
    let moved = |p: (i64, i64)| (tidy(p.0) - shift.0, tidy(p.1) - shift.1);
    let mut items = Vec::new();
    let mut names = PadNames {
        of_number: BTreeMap::new(),
        all: Vec::new(),
    };
    let mut taken = BTreeSet::new();
    let mut unnamed = 0;
    for pad in &footprint.pads {
        let number = if pad.number.trim().is_empty() {
            unnamed += 1;
            let made = format!("P${unnamed}");
            notes.add(LibNote::PadUnnamed, format!("{name}.{made}"));
            made
        } else {
            clean(&pad.number, false, notes)
        };
        let mut own = number.clone();
        let mut n = 1;
        while !taken.insert(own.to_uppercase()) {
            n += 1;
            own = format!("{number}@{n}");
        }
        if n > 1 {
            notes.add(LibNote::PadRepeated, format!("{name}.{own}"));
        }
        let item = pad_item(pad, own.clone(), shift, name, notes);
        if item.is_pad() {
            names
                .of_number
                .entry(number.to_uppercase())
                .or_default()
                .push(own.clone());
            names.all.push(own);
        }
        items.push(item);
    }
    if !footprint.pads.is_empty() {
        notes.add(LibNote::MaskPaste, name);
    }
    for t in &drawing.tracks {
        if let Some(layer) = placed_layer(t.common.layer, name, notes) {
            items.push(wire(layer, moved(t.from), moved(t.to), tidy(t.width)));
        }
    }
    for a in &drawing.arcs {
        let PcbArc { radius, width, .. } = *a;
        if let Some(layer) = placed_layer(a.common.layer, name, notes) {
            items.push(arc_item(
                moved(a.center),
                tidy(radius),
                a.start_deg,
                a.end_deg,
                tidy(width),
                layer,
            ));
        }
    }
    for f in &drawing.fills {
        if let Some(layer) = placed_layer(f.common.layer, name, notes) {
            let (a, b) = (moved(f.a), moved(f.b));
            items.push(Item::Rect(Rect {
                layer,
                x1: a.0.min(b.0),
                y1: a.1.min(b.1),
                x2: a.0.max(b.0),
                y2: a.1.max(b.1),
                rot: rot(f.rotation_deg),
                ..Rect::default()
            }));
        }
    }
    for r in &drawing.regions {
        if r.kind != 0 || r.board_cutout || r.outline.len() < 3 {
            notes.add(LibNote::RegionCutout, name);
            continue;
        }
        let Some(layer) = placed_layer(r.common.layer, name, notes) else {
            continue;
        };
        if !r.holes.is_empty() {
            notes.many(LibNote::RegionHoles, r.holes.len(), name);
        }
        let mut ring: Vec<(i64, i64)> = r.outline.iter().map(|p| moved(*p)).collect();
        ring.dedup();
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        let vertices = ring
            .iter()
            .map(|p| {
                element(
                    "vertex",
                    &[("x", &fmt_mm(p.0)), ("y", &fmt_mm(p.1))],
                    "",
                    Vec::new(),
                )
            })
            .collect();
        items.push(Item::Other(element(
            "polygon",
            &[("width", "0.001"), ("layer", &layer.to_string())],
            "",
            vertices,
        )));
    }
    let (mut has_name, mut has_value) = (false, false);
    for t in &drawing.texts {
        let PcbText {
            content, height, ..
        } = t;
        let (content, fixed) = if t.is_designator || content.eq_ignore_ascii_case(".Designator") {
            has_name = true;
            (">NAME", Some(LAYER_T_NAMES))
        } else if t.is_comment || content.eq_ignore_ascii_case(".Comment") {
            has_value = true;
            (">VALUE", Some(LAYER_T_VALUES))
        } else {
            (content.as_str(), None)
        };
        let Some(layer) = fixed.or_else(|| placed_layer(t.common.layer, name, notes)) else {
            continue;
        };
        if t.mirrored {
            notes.add(LibNote::TextAlignment, name);
        }
        let at = moved(t.at);
        items.push(label(
            layer,
            at.0,
            at.1,
            tidy(*height),
            rot(t.rotation_deg),
            content,
        ));
    }
    notes.many(LibNote::Via, drawing.vias.len(), name);
    notes.many(LibNote::Body3d, drawing.bodies, name);
    notes.many(LibNote::Unreadable, drawing.unreadable, name);
    let around = extent(items.iter().filter_map(Item::pad_centre));
    let (left, low, high) = around.map_or((0, 0, 0), |b| (b.0, b.1, b.3));
    if !has_name {
        items.push(label(
            LAYER_T_NAMES,
            left,
            high + 2 * PACKAGE_TEXT,
            PACKAGE_TEXT,
            String::new(),
            ">NAME",
        ));
        notes.add(LibNote::NameValue, name);
    }
    if !has_value {
        items.push(label(
            LAYER_T_VALUES,
            left,
            low - 3 * PACKAGE_TEXT,
            PACKAGE_TEXT,
            String::new(),
            ">VALUE",
        ));
        notes.add(LibNote::NameValue, name);
    }
    let package = Package {
        name: name.to_owned(),
        description: description(&footprint.description),
        items,
        extra: Vec::new(),
    };
    (package, names)
}

/// `R\E\S\E\T\` of the file is `!RESET` in EAGLE, where `!` starts and ends a bar.
fn overlined(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    let mut bar = false;
    let mut i = 0;
    while i < chars.len() {
        let marked = chars.get(i + 1) == Some(&'\\') && chars[i] != '\\';
        if marked != bar {
            out.push('!');
            bar = marked;
        }
        if chars[i] != '\\' {
            out.push(chars[i]);
        }
        i += if marked { 2 } else { 1 };
    }
    out
}

fn pin_item(pin: &SchPin, name: String, shift: (i64, i64), at: &str, notes: &mut Notes) -> Item {
    let (length, keyword) = PIN_LENGTHS
        .iter()
        .copied()
        .min_by_key(|(l, _)| (l - pin.length).abs())
        .unwrap_or((7_620_000, "long"));
    if (length - pin.length).abs() > 1000 {
        notes.add(LibNote::PinLength, at);
    }
    let direction = match pin.electrical {
        0 => "in",
        1 => "io",
        2 => "out",
        3 => "oc",
        4 => "pas",
        5 => "hiz",
        6 => {
            notes.add(LibNote::OpenEmitter, at);
            "oc"
        }
        7 => "pwr",
        _ => "io",
    };
    if pin.hidden {
        notes.add(LibNote::PinHidden, at);
    }
    let function = match (pin.dot, pin.clock) {
        (true, true) => "dotclk",
        (true, false) => "dot",
        (false, true) => "clk",
        (false, false) => "none",
    };
    let visible = match (pin.show_name, pin.show_number) {
        (true, true) => "both",
        (true, false) => "pin",
        (false, true) => "pad",
        (false, false) => "off",
    };
    let connection = pin.connection();
    Item::Pin(Pin {
        name,
        x: tidy(connection.0) - shift.0,
        y: tidy(connection.1) - shift.1,
        length: keyword.to_owned(),
        direction: direction.to_owned(),
        function: function.to_owned(),
        visible: visible.to_owned(),
        // the pin of EAGLE goes from the connection point to the body
        rot: rot(f64::from((u32::from(pin.orientation) + 2) % 4 * 90)),
        ..Pin::default()
    })
}

fn line_width(width: i64) -> i64 {
    match width {
        0 => 152_400,
        1 => 254_000,
        2 => 406_400,
        _ => 609_600,
    }
}

/// The middle of a part of a symbol, on the grid.
fn symbol_shift(symbol: &SchSymbol, part: i64, options: &AltiumOptions) -> (i64, i64) {
    if options.keep_origin {
        return (0, 0);
    }
    let of_part = |p: i64| p <= 0 || p == part;
    let mut points = Vec::new();
    for pin in symbol
        .pins
        .iter()
        .filter(|p| of_part(p.part) && p.view == 0)
    {
        points.push(pin.connection());
        points.push(pin.body);
    }
    for d in symbol
        .drawing
        .iter()
        .filter(|d| of_part(d.part) && d.view == 0)
    {
        match &d.shape {
            SchShape::Line { from, to, .. } => points.extend([*from, *to]),
            SchShape::Rect { a, b, .. } => points.extend([*a, *b]),
            SchShape::Path { points: p, .. } => points.extend(p.iter().copied()),
            SchShape::Arc { center, radius, .. } => points.extend([
                (center.0 - radius, center.1 - radius),
                (center.0 + radius, center.1 + radius),
            ]),
            SchShape::Text { .. } => {}
        }
    }
    let snap = |v: i64| (v + SYMBOL_GRID / 2).div_euclid(SYMBOL_GRID) * SYMBOL_GRID;
    extent(points.into_iter()).map_or((0, 0), |(x1, y1, x2, y2)| {
        (snap((x1 + x2) / 2), snap((y1 + y2) / 2))
    })
}

/// The symbol of one part and, for each of its pins, the number and the name it got.
fn part_symbol(
    source: &SchSymbol,
    part: i64,
    name: &str,
    names: &[String],
    options: &AltiumOptions,
    notes: &mut Notes,
) -> (Symbol, Vec<(String, String)>) {
    let shift = symbol_shift(source, part, options);
    if shift != (0, 0) {
        notes.add(
            LibNote::Origin,
            format!("{name}: ({}, {}) mm", fmt_mm(shift.0), fmt_mm(shift.1)),
        );
    }
    let moved = |p: (i64, i64)| (tidy(p.0) - shift.0, tidy(p.1) - shift.1);
    let mut items = Vec::new();
    let layer = LAYER_SYMBOLS;
    for drawing in &source.drawing {
        // what belongs to every part is drawn in each of its symbols
        if (drawing.part > 0 && drawing.part != part) || drawing.view != 0 {
            continue;
        }
        match &drawing.shape {
            SchShape::Line { from, to, width } => {
                items.push(wire(layer, moved(*from), moved(*to), line_width(*width)));
            }
            SchShape::Rect {
                a,
                b,
                width,
                filled,
                rounded,
            } => {
                if *filled || *rounded {
                    notes.add(LibNote::SymbolShape, name);
                }
                let (a, b) = (moved(*a), moved(*b));
                let corners = [a, (b.0, a.1), b, (a.0, b.1)];
                for i in 0..4 {
                    items.push(wire(
                        layer,
                        corners[i],
                        corners[(i + 1) % 4],
                        line_width(*width),
                    ));
                }
            }
            SchShape::Path {
                points,
                closed,
                width,
                filled,
            } => {
                if *filled {
                    notes.add(LibNote::SymbolShape, name);
                }
                for pair in points.windows(2) {
                    items.push(wire(
                        layer,
                        moved(pair[0]),
                        moved(pair[1]),
                        line_width(*width),
                    ));
                }
                if *closed && points.len() > 2 {
                    let (first, last) = (points[0], points[points.len() - 1]);
                    items.push(wire(layer, moved(last), moved(first), line_width(*width)));
                }
            }
            SchShape::Arc {
                center,
                radius,
                start,
                end,
                width,
            } => items.push(arc_item(
                moved(*center),
                tidy(*radius),
                *start,
                *end,
                line_width(*width),
                layer,
            )),
            SchShape::Text {
                at,
                text,
                turns,
                aligned,
            } => {
                if *aligned {
                    notes.add(LibNote::TextAlignment, name);
                }
                let at = moved(*at);
                items.push(label(
                    layer,
                    at.0,
                    at.1,
                    SYMBOL_TEXT,
                    rot(f64::from(*turns as i32 * 90)),
                    text,
                ));
            }
        }
    }
    let mut pins = Vec::new();
    for (pin, pin_name) in source.pins.iter().zip(names) {
        let common = pin.part <= 0;
        if pin.view != 0 || !(pin.part == part || (common && part == 1)) {
            continue;
        }
        if common && source.parts > 1 {
            notes.add(LibNote::CommonPins, format!("{name}.{pin_name}"));
        }
        let at = format!("{name}.{pin_name}");
        items.push(pin_item(pin, pin_name.clone(), shift, &at, notes));
        pins.push((pin.number.clone(), pin_name.clone()));
    }
    let all = items.iter().filter_map(|i| match i {
        Item::Pin(p) => Some((p.x, p.y)),
        Item::Wire(w) => Some((w.x1, w.y1)),
        _ => None,
    });
    let (left, low, high) = extent(all).map_or((0, 0, 0), |b| (b.0, b.1, b.3));
    items.push(label(
        LAYER_NAMES,
        left,
        high + SYMBOL_GRID * 2,
        SYMBOL_TEXT,
        String::new(),
        ">NAME",
    ));
    items.push(label(
        LAYER_VALUES,
        left,
        low - SYMBOL_GRID * 3,
        SYMBOL_TEXT,
        String::new(),
        ">VALUE",
    ));
    notes.add(LibNote::NameValue, name);
    let symbol = Symbol {
        name: name.to_owned(),
        description: Vec::new(),
        items,
        extra: Vec::new(),
    };
    (symbol, pins)
}

/// The name each pin gets: `GND@1`, `GND@2`... for the names that several pins of the normal view
/// share.
fn pin_names(symbol: &SchSymbol, notes: &mut Notes) -> Vec<String> {
    let base: Vec<String> = symbol
        .pins
        .iter()
        .map(|p| {
            let name = overlined(&p.name);
            let name = if name.is_empty() {
                format!("P${}", p.number)
            } else {
                name
            };
            clean(&name, false, notes)
        })
        .collect();
    let mut total: BTreeMap<String, usize> = BTreeMap::new();
    for (pin, name) in symbol.pins.iter().zip(&base) {
        if pin.view == 0 {
            *total.entry(name.to_uppercase()).or_insert(0) += 1;
        }
    }
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    symbol
        .pins
        .iter()
        .zip(base)
        .map(|(pin, name)| {
            let key = name.to_uppercase();
            if pin.view != 0 || total.get(&key).copied().unwrap_or(0) < 2 {
                return name;
            }
            let n = seen.entry(key).or_insert(0);
            *n += 1;
            notes.add(LibNote::PinRepeated, name.clone());
            format!("{name}@{n}")
        })
        .collect()
}

fn gate_name(part: i64, parts: i64) -> String {
    match u8::try_from(part) {
        Ok(p @ 1..=26) if parts > 1 => char::from(b'A' + p - 1).to_string(),
        _ => format!("G${part}"),
    }
}

/// The library of EAGLE with the standard layers, settings and grid, and its description.
fn skeleton(about: &str) -> Library {
    const LAYERS: [(u32, &str, u32); 26] = [
        (1, "Top", 4),
        (16, "Bottom", 1),
        (17, "Pads", 2),
        (18, "Vias", 2),
        (19, "Unrouted", 6),
        (20, "Dimension", 15),
        (21, "tPlace", 7),
        (22, "bPlace", 7),
        (25, "tNames", 7),
        (26, "bNames", 7),
        (27, "tValues", 7),
        (28, "bValues", 7),
        (29, "tStop", 7),
        (30, "bStop", 7),
        (31, "tCream", 7),
        (32, "bCream", 7),
        (39, "tKeepout", 4),
        (40, "bKeepout", 1),
        (51, "tDocu", 7),
        (52, "bDocu", 7),
        (91, "Nets", 2),
        (92, "Busses", 1),
        (93, "Pins", 2),
        (94, "Symbols", 4),
        (95, "Names", 7),
        (96, "Values", 7),
    ];
    let layers = LAYERS
        .iter()
        .map(|(number, name, colour)| {
            element(
                "layer",
                &[
                    ("number", &number.to_string()),
                    ("name", name),
                    ("color", &colour.to_string()),
                    ("fill", "1"),
                    ("visible", "yes"),
                    ("active", "yes"),
                ],
                "",
                Vec::new(),
            )
        })
        .collect();
    let settings = vec![
        element("setting", &[("alwaysvectorfont", "no")], "", Vec::new()),
        element("setting", &[("verticaltext", "up")], "", Vec::new()),
    ];
    let grid = element(
        "grid",
        &[("distance", "0.1"), ("unitdist", "inch"), ("unit", "inch")],
        "",
        Vec::new(),
    );
    let mut library = Library::empty();
    library.skeleton = element(
        "eagle",
        &[("version", "9.6.2")],
        "",
        vec![element(
            "drawing",
            &[],
            "",
            vec![
                element("settings", &[], "", settings),
                grid,
                element("layers", &[], "", layers),
                element("library", &[], "", description(about)),
            ],
        )],
    );
    library
}

/// Makes the library. `about` is its description; at least one of the two files is given.
pub fn convert(
    footprints: Option<&PcbLib>,
    symbols: Option<&SchLib>,
    about: &str,
    options: &AltiumOptions,
) -> Converted {
    let mut notes = Notes::default();
    let mut library = skeleton(about);
    let mut counts = ConvertCounts::default();
    let mut taken = BTreeSet::new();
    // the package of each footprint name of the file
    let mut packages: BTreeMap<String, (String, PadNames, String)> = BTreeMap::new();
    for footprint in footprints.map_or(&[][..], |l| &l.footprints) {
        let name = clean(&footprint.name, false, &mut notes);
        let name = unique(name, &mut taken, &mut notes);
        let (made, pads) = package(footprint, &name, options, &mut notes);
        counts.pads += pads.all.len();
        packages.insert(
            footprint.name.to_uppercase(),
            (name, pads, footprint.description.clone()),
        );
        library.packages.push(Arc::new(made));
    }
    let list = symbols.map_or(&[][..], |l| &l.symbols);
    let only_pair = list.len() == 1 && packages.len() == 1;
    let mut used = BTreeSet::new();
    let (mut symbol_taken, mut set_taken) = (BTreeSet::new(), BTreeSet::new());
    for source in list {
        let set_name = clean(&source.name, true, &mut notes);
        let set_name = unique(set_name, &mut set_taken, &mut notes);
        let names = pin_names(source, &mut notes);
        let other_views = source.pins.iter().filter(|p| p.view != 0).count()
            + source.drawing.iter().filter(|d| d.view != 0).count();
        notes.many(LibNote::AlternateView, other_views, set_name.clone());
        let mut gates = Vec::new();
        let mut pins: Vec<(String, String, String)> = Vec::new();
        for part in 1..=source.parts.max(1) {
            let gate = gate_name(part, source.parts);
            let wanted = if source.parts > 1 {
                format!("{set_name}-{gate}")
            } else {
                set_name.clone()
            };
            let symbol_name = unique(wanted, &mut symbol_taken, &mut notes);
            let (symbol, own) =
                part_symbol(source, part, &symbol_name, &names, options, &mut notes);
            counts.pins += own.len();
            pins.extend(
                own.into_iter()
                    .map(|(number, pin)| (gate.clone(), number, pin)),
            );
            gates.push(Gate {
                name: gate,
                symbol: symbol_name,
                x: (part - 1) * SYMBOL_GRID * 20,
                y: 0,
                extra: Vec::new(),
            });
            library.symbols.push(Arc::new(symbol));
        }
        // the footprints the symbol names
        let mut wanted: Vec<(String, BTreeMap<String, Vec<String>>)> = Vec::new();
        for f in &source.footprints {
            let key = f.name.to_uppercase();
            if packages.contains_key(&key) {
                if !wanted.iter().any(|(k, _)| *k == key) {
                    wanted.push((key, f.map.clone()));
                }
            } else {
                notes.add(LibNote::NoFootprint, format!("{set_name}: {}", f.name));
            }
        }
        if wanted.is_empty() && only_pair {
            if let Some(key) = packages.keys().next() {
                let map = source
                    .footprints
                    .first()
                    .map(|f| f.map.clone())
                    .unwrap_or_default();
                wanted.push((key.clone(), map));
                notes.add(LibNote::OneOfEach, set_name.clone());
            }
        }
        let several = wanted.len() > 1;
        let mut devices = Vec::new();
        let mut footprint_text = String::new();
        for (key, map) in wanted {
            let Some((package_name, pads, about)) = packages.get(&key) else {
                continue;
            };
            used.insert(key.clone());
            if footprint_text.is_empty() {
                footprint_text.clone_from(about);
            }
            let mut reached: BTreeSet<String> = BTreeSet::new();
            let mut connects = Vec::new();
            for (gate, number, pin) in &pins {
                let numbers = map
                    .get(number)
                    .cloned()
                    .unwrap_or_else(|| vec![number.clone()]);
                let found: Vec<&String> = numbers
                    .iter()
                    .filter_map(|n| pads.of_number.get(&n.to_uppercase()))
                    .flatten()
                    .collect();
                let at = format!("{set_name}.{pin} ({number})");
                if found.is_empty() {
                    notes.add(LibNote::PinNoPad, at);
                    continue;
                }
                if found.iter().any(|p| reached.contains(*p)) {
                    notes.add(LibNote::SharedPad, at);
                    continue;
                }
                reached.extend(found.iter().map(|p| (*p).clone()));
                connects.push(Connect {
                    gate: gate.clone(),
                    pin: pin.clone(),
                    pad: found
                        .iter()
                        .map(|p| p.as_str())
                        .collect::<Vec<_>>()
                        .join(" "),
                    extra: Vec::new(),
                });
            }
            for pad in pads.all.iter().filter(|p| !reached.contains(*p)) {
                notes.add(LibNote::PadNoPin, format!("{package_name}.{pad}"));
            }
            counts.connections += connects.len();
            devices.push(Device {
                name: if several {
                    package_name.clone()
                } else {
                    String::new()
                },
                package: Some(package_name.clone()),
                connects,
                rest: technologies(),
                extra: Vec::new(),
            });
        }
        if devices.is_empty() {
            devices.push(Device {
                rest: technologies(),
                ..Device::default()
            });
        }
        let about = if source.description.is_empty() {
            footprint_text
        } else {
            source.description.clone()
        };
        let prefix: String = source
            .designator
            .chars()
            .take_while(|c| c.is_alphabetic())
            .collect();
        library.devicesets.push(Arc::new(DeviceSet {
            name: set_name,
            prefix: if prefix.is_empty() {
                "U".to_owned()
            } else {
                prefix
            },
            uservalue: false,
            description: description(&about),
            gates,
            devices,
            rest: Vec::new(),
            extra: Vec::new(),
        }));
    }
    if symbols.is_some() {
        for (key, (name, _, _)) in &packages {
            if !used.contains(key) {
                notes.add(LibNote::UnusedFootprint, name.clone());
            }
        }
    }
    for (note, count) in symbols.map_or(&[][..], |l| &l.not_read) {
        notes.many(*note, *count, "");
    }
    counts.footprints = library.packages.len();
    counts.symbols = library.symbols.len();
    counts.devicesets = library.devicesets.len();
    Converted {
        library,
        counts,
        notes: notes.done(),
    }
}

/// The one technology every device of EAGLE has.
fn technologies() -> Vec<Element> {
    vec![element(
        "technologies",
        &[],
        "",
        vec![element("technology", &[("name", "")], "", Vec::new())],
    )]
}

/// Reads the two files (either may be absent) and makes the library.
pub fn convert_files(
    footprints: Option<&Path>,
    symbols: Option<&Path>,
    limits: &AltiumLimits,
    options: &AltiumOptions,
) -> Result<Converted, AltiumError> {
    let pcb = footprints
        .map(|p| read_pcblib_library(p, limits))
        .transpose()?;
    let sch = symbols
        .map(|p| read_schlib_library(p, limits))
        .transpose()?;
    let stem = footprints
        .or(symbols)
        .and_then(Path::file_stem)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(convert(pcb.as_ref(), sch.as_ref(), &stem, options))
}
