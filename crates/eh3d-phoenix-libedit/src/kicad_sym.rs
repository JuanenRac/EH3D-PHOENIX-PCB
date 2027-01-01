// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-libedit/src/kicad_sym.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! KiCad symbol libraries (`.kicad_sym`, KiCad 6 and later) in the library editor.
//!
//! A library that is read keeps the tree of its file. Each symbol becomes a symbol of the model
//! (one per unit, `NAME_1`, `NAME_2`, when it has several) and a device set of its name that
//! holds the gates and the prefix of the reference. On saving, a symbol that was not edited is
//! written as the node it came from; an edited one is written again from the model, keeping its
//! other properties, its second drawing style and, pin by pin, the number, the length, the
//! electrical type and the graphic style where the edit did not change them.
//!
//! The model is that of an EAGLE library, so some things of KiCad have no place in it and are
//! lost in a symbol that is written again: the fill of a polyline, Bezier curves, text boxes,
//! the style of strokes and the size of the names and numbers of the pins.
//!
//! It is written from the public description of the format and tried only on files made by hand
//! for its tests; no KiCad has opened a file written here.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use eh3d_phoenix_kicad::sexpr::{parse, Node, Value};
use eh3d_phoenix_kicad::write_sexpr::{fixed6, render, Sx};
use eh3d_phoenix_kicad::KicadSettings;

use crate::codes::{LibError, FILE_UNUSABLE};
use crate::geom::rotation;
use crate::model::{
    Circle, Device, DeviceSet, Gate, Item, Library, Pin, Rect, Symbol, Text, Wire, LAYER_NAMES,
    LAYER_SYMBOLS, LAYER_VALUES,
};

/// The width given to a line that the file leaves to the default of KiCad (6 mil).
const DEFAULT_WIDTH: i64 = 152_400;
/// The size of the text of names, numbers and properties that are written.
const TEXT_SIZE: i64 = 1_270_000;
/// The version written in a library that did not come from a `.kicad_sym` file.
const VERSION: &str = "20231120";

/// True when the bytes start like a KiCad symbol library.
pub fn is_kicad_sym(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    bytes[start..].starts_with(b"(kicad_symbol_lib")
}

/// What the file says of one pin and the model does not hold.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RawPin {
    number: String,
    name: String,
    electrical: String,
    style: String,
    length: i64,
    hidden: bool,
}

/// One symbol of the file read into the model.
struct Converted {
    name: String,
    symbols: Vec<Symbol>,
    set: DeviceSet,
    /// For each symbol, its pins in the order of the items.
    pins: Vec<Vec<RawPin>>,
}

fn number_of(node: Option<&Node>, index: usize) -> Option<i64> {
    let text = node?.arg_text(index)?;
    let value: f64 = text.parse().ok()?;
    (value.is_finite() && value.abs() < 1e6).then(|| (value * 1e6).round() as i64)
}

fn point_of(node: Option<&Node>) -> Option<(i64, i64)> {
    Some((number_of(node, 0)?, number_of(node, 1)?))
}

/// The angle of the third argument of `(at x y angle)`, in degrees.
fn angle_of(node: Option<&Node>) -> f64 {
    node.and_then(|n| n.arg_text(2))
        .and_then(|t| t.parse::<f64>().ok())
        .filter(|a| a.is_finite())
        .unwrap_or(0.0)
}

fn rot_text(degrees: f64) -> String {
    let d = degrees.rem_euclid(360.0);
    if d == 0.0 {
        String::new()
    } else if d.fract() == 0.0 {
        format!("R{}", d as i64)
    } else {
        format!("R{d}")
    }
}

fn is_hidden(node: &Node) -> bool {
    node.has_word("hide")
        || node
            .child("hide")
            .is_some_and(|h| h.arg_text(0) != Some("no"))
        || node.child("effects").is_some_and(is_hidden)
}

fn width_of(node: &Node) -> i64 {
    number_of(node.child("stroke").and_then(|s| s.child("width")), 0)
        .or_else(|| number_of(node.child("width"), 0))
        .filter(|w| *w > 0)
        .unwrap_or(DEFAULT_WIDTH)
}

fn filled(node: &Node) -> bool {
    node.child("fill")
        .and_then(|f| f.child("type"))
        .and_then(|t| t.arg_text(0))
        == Some("outline")
}

fn direction_of(electrical: &str) -> &'static str {
    match electrical {
        "input" => "in",
        "output" => "out",
        "tri_state" => "hiz",
        "passive" => "pas",
        "power_in" => "pwr",
        "power_out" => "sup",
        "open_collector" | "open_emitter" => "oc",
        "no_connect" | "free" => "nc",
        _ => "io",
    }
}

fn electrical_of(direction: &str) -> &'static str {
    match direction {
        "in" => "input",
        "out" => "output",
        "hiz" => "tri_state",
        "pas" => "passive",
        "pwr" => "power_in",
        "sup" => "power_out",
        "oc" => "open_collector",
        "nc" => "no_connect",
        _ => "bidirectional",
    }
}

fn function_of(style: &str) -> &'static str {
    match style {
        "inverted" | "input_low" | "output_low" => "dot",
        "clock" | "clock_low" | "edge_clock_high" => "clk",
        "inverted_clock" => "dotclk",
        _ => "none",
    }
}

fn style_of(function: &str) -> &'static str {
    match function {
        "dot" => "inverted",
        "clk" => "clock",
        "dotclk" => "inverted_clock",
        _ => "line",
    }
}

const LENGTHS: [(&str, i64); 4] = [
    ("short", 2_540_000),
    ("point", 0),
    ("middle", 5_080_000),
    ("long", 7_620_000),
];

fn length_word(length: i64) -> &'static str {
    LENGTHS
        .iter()
        .min_by_key(|(_, l)| (l - length).abs())
        .map_or("long", |(w, _)| w)
}

fn length_of(word: &str) -> i64 {
    LENGTHS
        .iter()
        .find(|(w, _)| *w == word)
        .map_or(7_620_000, |(_, l)| *l)
}

/// A line from `a` to `b` on the layer of the symbols.
fn wire(a: (i64, i64), b: (i64, i64), width: i64, curve: i64) -> Item {
    Item::Wire(Wire {
        layer: LAYER_SYMBOLS,
        x1: a.0,
        y1: a.1,
        x2: b.0,
        y2: b.1,
        width,
        curve,
        extra: Vec::new(),
    })
}

/// The signed angle in micro-degrees of the arc from `a` to `b` through `m`, counter-clockwise
/// positive; zero when the three points are on one line.
fn curve_through(a: (i64, i64), m: (i64, i64), b: (i64, i64)) -> i64 {
    let (ax, ay) = (a.0 as f64, a.1 as f64);
    let (mx, my) = (m.0 as f64 - ax, m.1 as f64 - ay);
    let (bx, by) = (b.0 as f64 - ax, b.1 as f64 - ay);
    let det = 2.0 * (mx * by - my * bx);
    if det.abs() < 1.0 {
        return 0;
    }
    let m2 = mx * mx + my * my;
    let b2 = bx * bx + by * by;
    let cx = (by * m2 - my * b2) / det;
    let cy = (mx * b2 - bx * m2) / det;
    let start = (-cy).atan2(-cx);
    let end = (by - cy).atan2(bx - cx);
    let ccw = (end - start).rem_euclid(std::f64::consts::TAU);
    // the turn from a to m to b is to the left for a counter-clockwise arc
    let left = (mx * (by - my) - my * (bx - mx)) > 0.0;
    let sweep = if left {
        ccw
    } else {
        ccw - std::f64::consts::TAU
    };
    (sweep.to_degrees() * 1e6).round() as i64
}

/// The middle point of the arc from `a` to `b` that turns `curve` micro-degrees.
fn arc_middle(a: (i64, i64), b: (i64, i64), curve: i64) -> (i64, i64) {
    let sweep = (curve as f64 / 1e6).to_radians();
    let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
    // the middle of the arc is off the middle of the chord by (chord / 2) * tan(sweep / 4),
    // to the right of the way from a to b for a counter-clockwise arc
    let t = (sweep / 4.0).tan() / 2.0;
    (
        ((a.0 as f64 + b.0 as f64) / 2.0 + dy * t).round() as i64,
        ((a.1 as f64 + b.1 as f64) / 2.0 - dx * t).round() as i64,
    )
}

fn points_of(node: &Node) -> Vec<(i64, i64)> {
    node.child("pts")
        .map(|p| {
            p.children("xy")
                .filter_map(|xy| point_of(Some(xy)))
                .collect()
        })
        .unwrap_or_default()
}

/// The drawing items of one graphic element of a sub-symbol.
fn graphic_items(node: &Node, out: &mut Vec<Item>) {
    match node.head() {
        Some("rectangle") => {
            let (Some(a), Some(b)) = (point_of(node.child("start")), point_of(node.child("end")))
            else {
                return;
            };
            if filled(node) {
                out.push(Item::Rect(Rect {
                    layer: LAYER_SYMBOLS,
                    x1: a.0,
                    y1: a.1,
                    x2: b.0,
                    y2: b.1,
                    rot: String::new(),
                    extra: Vec::new(),
                }));
                let stroke = number_of(node.child("stroke").and_then(|s| s.child("width")), 0);
                if stroke.unwrap_or(0) == 0 {
                    return;
                }
            }
            let width = width_of(node);
            let corners = [a, (b.0, a.1), b, (a.0, b.1)];
            for i in 0..4 {
                out.push(wire(corners[i], corners[(i + 1) % 4], width, 0));
            }
        }
        Some("polyline") => {
            let width = width_of(node);
            for w in points_of(node).windows(2) {
                out.push(wire(w[0], w[1], width, 0));
            }
        }
        Some("arc") => {
            let (Some(a), Some(m), Some(b)) = (
                point_of(node.child("start")),
                point_of(node.child("mid")),
                point_of(node.child("end")),
            ) else {
                return;
            };
            out.push(wire(a, b, width_of(node), curve_through(a, m, b)));
        }
        Some("circle") => {
            let (Some(c), Some(radius)) = (
                point_of(node.child("center")),
                number_of(node.child("radius"), 0),
            ) else {
                return;
            };
            out.push(Item::Circle(Circle {
                layer: LAYER_SYMBOLS,
                x: c.0,
                y: c.1,
                radius,
                width: if filled(node) { 0 } else { width_of(node) },
                extra: Vec::new(),
            }));
        }
        Some("text") => {
            let Some(at) = point_of(node.child("at")) else {
                return;
            };
            // the angle of a text of a symbol is in tenths of a degree
            let angle = angle_of(node.child("at")) / 10.0;
            let size = number_of(
                node.child("effects")
                    .and_then(|e| e.child("font"))
                    .and_then(|f| f.child("size")),
                0,
            );
            out.push(Item::Text(Text {
                layer: LAYER_SYMBOLS,
                x: at.0,
                y: at.1,
                size: size.unwrap_or(TEXT_SIZE),
                rot: rot_text(angle),
                content: node.arg_text(0).unwrap_or("").to_owned(),
                extra: Vec::new(),
            }));
        }
        _ => {}
    }
}

fn pin_item(node: &Node, hide_names: bool, hide_numbers: bool) -> Option<(Pin, RawPin)> {
    let at = point_of(node.child("at"))?;
    let electrical = node.arg_text(0).unwrap_or("unspecified").to_owned();
    let style = node.arg_text(1).unwrap_or("line").to_owned();
    let length = number_of(node.child("length"), 0).unwrap_or(2_540_000);
    let text = |head: &str| {
        node.child(head)
            .and_then(|n| n.arg_text(0))
            .unwrap_or("")
            .to_owned()
    };
    let (name, number) = (text("name"), text("number"));
    let visible = match (hide_names, hide_numbers) {
        (false, false) => "both",
        (true, false) => "pad",
        (false, true) => "pin",
        (true, true) => "off",
    };
    let pin = Pin {
        name: if name.is_empty() || name == "~" {
            number.clone()
        } else {
            name.clone()
        },
        x: at.0,
        y: at.1,
        length: length_word(length).to_owned(),
        direction: direction_of(&electrical).to_owned(),
        function: function_of(&style).to_owned(),
        visible: visible.to_owned(),
        swaplevel: "0".to_owned(),
        rot: rot_text(angle_of(node.child("at"))),
        extra: Vec::new(),
    };
    let raw = RawPin {
        number,
        name,
        electrical,
        style,
        length,
        hidden: is_hidden(node),
    };
    Some((pin, raw))
}

/// The unit and the style of a sub-symbol named like `R_1_1`.
fn unit_and_style(name: &str) -> (u32, u32) {
    let mut parts = name.rsplitn(3, '_');
    let style = parts.next().and_then(|t| t.parse().ok());
    let unit = parts.next().and_then(|t| t.parse().ok());
    match (unit, style) {
        (Some(u), Some(s)) => (u, s),
        _ => (0, 0),
    }
}

fn property<'a>(node: &'a Node, key: &str) -> Option<&'a Node> {
    node.children("property")
        .find(|p| p.arg_text(0) == Some(key))
}

fn gate_name(index: usize, count: usize) -> String {
    match u8::try_from(index) {
        Ok(i) if count > 1 && i < 26 => char::from(b'A' + i).to_string(),
        _ if count > 1 => format!("G${}", index + 1),
        _ => "G$1".to_owned(),
    }
}

/// Reads one `symbol` of the library. `parent` is the symbol it extends, whose drawing and pins it
/// takes.
fn convert(node: &Node, parent: Option<&Node>, max_items: usize) -> Converted {
    let name = node.arg_text(0).unwrap_or("").to_owned();
    let body = parent.unwrap_or(node);
    let hide = |head: &str| body.child(head).is_some_and(is_hidden);
    let (hide_names, hide_numbers) = (hide("pin_names"), hide("pin_numbers"));
    let subs: Vec<(u32, u32, &Node)> = body
        .children("symbol")
        .map(|s| {
            let (u, st) = unit_and_style(s.arg_text(0).unwrap_or(""));
            (u, st, s)
        })
        .collect();
    let mut units: BTreeSet<u32> = subs
        .iter()
        .filter(|(u, st, _)| *u > 0 && *st <= 1)
        .map(|(u, _, _)| *u)
        .collect();
    if units.is_empty() {
        units.insert(1);
    }
    // the texts of the name and the value are where the properties are, when they are shown
    let labels: Vec<Item> = [
        ("Reference", ">NAME", LAYER_NAMES),
        ("Value", ">VALUE", LAYER_VALUES),
    ]
    .into_iter()
    .filter_map(|(key, content, layer)| {
        let p = property(node, key)?;
        if is_hidden(p) {
            return None;
        }
        let at = point_of(p.child("at"))?;
        Some(Item::Text(Text {
            layer,
            x: at.0,
            y: at.1,
            size: TEXT_SIZE,
            rot: rot_text(angle_of(p.child("at"))),
            content: content.to_owned(),
            extra: Vec::new(),
        }))
    })
    .collect();
    let mut symbols = Vec::new();
    let mut pins = Vec::new();
    let mut gates = Vec::new();
    let count = units.len();
    for (index, unit) in units.iter().enumerate() {
        let symbol_name = if count > 1 {
            format!("{name}_{unit}")
        } else {
            name.clone()
        };
        let mut items = Vec::new();
        let mut raws = Vec::new();
        let mut names: BTreeMap<String, usize> = BTreeMap::new();
        for (u, style, sub) in &subs {
            if *style > 1 || (*u != 0 && u != unit) {
                continue;
            }
            for element in sub.args() {
                if items.len() >= max_items {
                    break;
                }
                if element.head() == Some("pin") {
                    if let Some((mut pin, raw)) = pin_item(element, hide_names, hide_numbers) {
                        // two pins of one name are told apart the way EAGLE does it
                        let seen = names.entry(pin.name.clone()).or_insert(0);
                        *seen += 1;
                        if *seen > 1 {
                            pin.name = format!("{}@{}", pin.name, seen);
                        }
                        items.push(Item::Pin(pin));
                        raws.push(raw);
                    }
                } else {
                    graphic_items(element, &mut items);
                }
            }
        }
        items.extend(labels.iter().cloned());
        gates.push(Gate {
            name: gate_name(index, count),
            symbol: symbol_name.clone(),
            x: 0,
            y: 0,
            extra: Vec::new(),
        });
        symbols.push(Symbol {
            name: symbol_name,
            description: Vec::new(),
            items,
            extra: Vec::new(),
        });
        pins.push(raws);
    }
    let prefix = property(node, "Reference")
        .and_then(|p| p.arg_text(1))
        .unwrap_or("U")
        .to_owned();
    Converted {
        set: DeviceSet {
            name: name.clone(),
            prefix,
            uservalue: false,
            description: Vec::new(),
            gates,
            devices: vec![Device::default()],
            rest: Vec::new(),
            extra: Vec::new(),
        },
        name,
        symbols,
        pins,
    }
}

/// The symbols of the file, each with the one it extends.
fn definitions(root: &Node) -> Vec<(&Node, Option<&Node>)> {
    let by_name: BTreeMap<&str, &Node> = root
        .children("symbol")
        .filter_map(|s| Some((s.arg_text(0)?, s)))
        .collect();
    root.children("symbol")
        .map(|s| {
            let parent = s
                .child("extends")
                .and_then(|e| e.arg_text(0))
                .and_then(|n| by_name.get(n).copied());
            (s, parent)
        })
        .collect()
}

/// Reads a `.kicad_sym` library of at most `max_bytes`.
pub fn read_kicad_sym(bytes: &[u8], max_bytes: u64) -> Result<Library, LibError> {
    let unusable = |what: String| LibError::new(FILE_UNUSABLE, what);
    let text = std::str::from_utf8(bytes).map_err(|e| unusable(e.to_string()))?;
    let settings = KicadSettings {
        max_file_bytes: max_bytes,
        ..KicadSettings::default()
    };
    let root = parse(text, &settings).map_err(|e| unusable(e.to_string()))?;
    if root.head() != Some("kicad_symbol_lib") {
        return Err(unusable("not a KiCad symbol library".to_owned()));
    }
    let mut lib = Library::empty();
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut symbol_names: BTreeSet<String> = BTreeSet::new();
    for (node, parent) in definitions(&root) {
        if lib.devicesets.len() >= settings.max_items {
            return Err(unusable("more symbols than the limit".to_owned()));
        }
        let converted = convert(node, parent, settings.max_items);
        let clash = !names.insert(converted.name.clone())
            || converted
                .symbols
                .iter()
                .any(|s| !symbol_names.insert(s.name.clone()));
        if converted.name.is_empty() || clash {
            return Err(unusable(format!(
                "two symbols, or two units, take the name of `{}`, or one has no name",
                converted.name
            )));
        }
        lib.symbols
            .extend(converted.symbols.into_iter().map(Arc::new));
        lib.devicesets.push(Arc::new(converted.set));
    }
    lib.kicad = Some(Arc::new(root));
    Ok(lib)
}

// --- writing ----------------------------------------------------------------------------------

fn atom(text: &str) -> Sx {
    Sx::Atom(text.to_owned())
}

fn string(text: &str) -> Sx {
    Sx::Str(text.to_owned())
}

fn list(head: &str, items: Vec<Sx>) -> Sx {
    let mut all = vec![atom(head)];
    all.extend(items);
    Sx::List(all)
}

fn num(value: i64) -> Sx {
    Sx::Atom(fixed6(value))
}

fn pair(head: &str, p: (i64, i64)) -> Sx {
    list(head, vec![num(p.0), num(p.1)])
}

fn verbatim(node: &Node) -> Sx {
    match &node.value {
        Value::Atom(t) => Sx::Atom(t.clone()),
        Value::Str(t) => Sx::Str(t.clone()),
        Value::List(items) => Sx::List(items.iter().map(verbatim).collect()),
    }
}

fn degrees(rot: &str) -> i64 {
    (rotation(rot).1 * 1e6).round() as i64
}

fn font() -> Sx {
    list("font", vec![pair("size", (TEXT_SIZE, TEXT_SIZE))])
}

fn effects(hide: bool) -> Sx {
    let mut items = vec![font()];
    if hide {
        items.push(atom("hide"));
    }
    list("effects", items)
}

fn stroke(width: i64) -> Sx {
    list(
        "stroke",
        vec![
            list("width", vec![num(width)]),
            list("type", vec![atom("default")]),
        ],
    )
}

fn fill(kind: &str) -> Sx {
    list("fill", vec![list("type", vec![atom(kind)])])
}

/// The node of a drawing item; `None` for a pin, for the texts of the name and the value and for
/// what a symbol of KiCad cannot hold.
fn graphic_node(item: &Item) -> Option<Sx> {
    Some(match item {
        Item::Wire(w) if w.curve == 0 => list(
            "polyline",
            vec![
                list(
                    "pts",
                    vec![pair("xy", (w.x1, w.y1)), pair("xy", (w.x2, w.y2))],
                ),
                stroke(w.width),
                fill("none"),
            ],
        ),
        Item::Wire(w) => list(
            "arc",
            vec![
                pair("start", (w.x1, w.y1)),
                pair("mid", arc_middle((w.x1, w.y1), (w.x2, w.y2), w.curve)),
                pair("end", (w.x2, w.y2)),
                stroke(w.width),
                fill("none"),
            ],
        ),
        Item::Rect(r) => list(
            "rectangle",
            vec![
                pair("start", (r.x1, r.y1)),
                pair("end", (r.x2, r.y2)),
                stroke(0),
                fill("outline"),
            ],
        ),
        Item::Circle(c) => list(
            "circle",
            vec![
                pair("center", (c.x, c.y)),
                list("radius", vec![num(c.radius)]),
                stroke(c.width),
                fill(if c.width == 0 { "outline" } else { "none" }),
            ],
        ),
        Item::Text(t) if t.content != ">NAME" && t.content != ">VALUE" => list(
            "text",
            vec![
                string(&t.content),
                list(
                    "at",
                    vec![
                        num(t.x),
                        num(t.y),
                        Sx::Atom((degrees(&t.rot) / 100_000).to_string()),
                    ],
                ),
                list(
                    "effects",
                    vec![list("font", vec![pair("size", (t.size, t.size))])],
                ),
            ],
        ),
        _ => return None,
    })
}

/// The pad numbers of every pin of a unit: those of the pads a device connects it to, else the
/// number the pin had in the file (found by its name, then by its place), else its name when that
/// is a free number, else the next free number.
fn pin_numbers(
    set: Option<&DeviceSet>,
    gate: Option<&str>,
    symbol: &Symbol,
    original: Option<(&Symbol, &[RawPin])>,
    used: &mut BTreeSet<String>,
    notes: &mut Vec<String>,
) -> Vec<(Vec<String>, Option<RawPin>)> {
    let olds: Vec<(&Pin, &RawPin)> = original
        .map(|(s, raws)| s.pins().map(|(_, p)| p).zip(raws.iter()).collect())
        .unwrap_or_default();
    // the pads of the pin in every device that connects it
    let connected = |pin: &str| -> Vec<Vec<String>> {
        set.into_iter()
            .flat_map(|s| &s.devices)
            .filter_map(|d| {
                d.connects
                    .iter()
                    .find(|c| Some(c.gate.as_str()) == gate && c.pin == pin)
            })
            .map(|c| {
                c.pad
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .filter(|pads| !pads.is_empty())
            .collect()
    };
    let pins: Vec<&Pin> = symbol.pins().map(|(_, p)| p).collect();
    let mut found: Vec<Option<(Vec<String>, Option<RawPin>)>> = pins
        .iter()
        .map(|pin| {
            let old = olds
                .iter()
                .find(|(p, _)| p.name == pin.name)
                .or_else(|| olds.iter().find(|(p, _)| (p.x, p.y) == (pin.x, pin.y)))
                .map(|(_, raw)| (*raw).clone());
            let variants = connected(&pin.name);
            if variants.windows(2).any(|w| w[0] != w[1]) {
                notes.push(format!(
                    "symbol {}: pin {} has other pads in other devices and takes those of the first",
                    symbol.name, pin.name
                ));
            }
            let numbers = variants
                .into_iter()
                .next()
                .or_else(|| old.as_ref().map(|r| vec![r.number.clone()]))?;
            Some((numbers, old))
        })
        .collect();
    used.extend(found.iter().flatten().flat_map(|(n, _)| n.iter().cloned()));
    // a pin named as a number takes that number before any other pin takes a free one
    for (slot, pin) in found.iter_mut().zip(&pins) {
        let digits = !pin.name.is_empty() && pin.name.chars().all(|c| c.is_ascii_digit());
        if slot.is_none() && digits && used.insert(pin.name.clone()) {
            *slot = Some((vec![pin.name.clone()], None));
        }
    }
    let mut next = 1u32;
    for (slot, pin) in found.iter_mut().zip(&pins) {
        if slot.is_some() {
            continue;
        }
        while used.contains(&next.to_string()) {
            next += 1;
        }
        let number = next.to_string();
        notes.push(format!(
            "symbol {}: pin {} has no number of a pad and takes {number}",
            symbol.name, pin.name
        ));
        used.insert(number.clone());
        *slot = Some((vec![number], None));
    }
    found.into_iter().flatten().collect()
}

fn pin_node(pin: &Pin, number: &str, old: Option<&RawPin>) -> Sx {
    let electrical = match old {
        Some(r) if direction_of(&r.electrical) == pin.direction => r.electrical.clone(),
        _ => electrical_of(&pin.direction).to_owned(),
    };
    let style = match old {
        Some(r) if function_of(&r.style) == pin.function => r.style.clone(),
        _ => style_of(&pin.function).to_owned(),
    };
    let length = match old {
        Some(r) if length_word(r.length) == pin.length => r.length,
        _ => length_of(&pin.length),
    };
    let base = pin.name.split('@').next().unwrap_or("");
    let name = match old {
        Some(r) if (r.name.is_empty() || r.name == "~") && base == r.number => r.name.clone(),
        _ if base == number => "~".to_owned(),
        _ => base.to_owned(),
    };
    let mut items = vec![
        atom(&electrical),
        atom(&style),
        list("at", vec![num(pin.x), num(pin.y), num(degrees(&pin.rot))]),
        list("length", vec![num(length)]),
    ];
    if old.is_some_and(|r| r.hidden) {
        items.push(atom("hide"));
    }
    items.push(list("name", vec![string(&name), effects(false)]));
    items.push(list("number", vec![string(number), effects(false)]));
    list("pin", items)
}

/// One symbol to write: its name, the gates and symbols of its units and the device set.
struct Plan<'a> {
    name: String,
    set: Option<&'a DeviceSet>,
    units: Vec<(Option<&'a str>, &'a Symbol)>,
}

fn plans<'a>(lib: &'a Library, notes: &mut Vec<String>) -> Vec<Plan<'a>> {
    let mut out: Vec<Plan<'a>> = Vec::new();
    let mut used: BTreeSet<&str> = BTreeSet::new();
    for set in &lib.devicesets {
        let units: Vec<(Option<&str>, &Symbol)> = set
            .gates
            .iter()
            .filter_map(|g| {
                used.insert(g.symbol.as_str());
                Some((Some(g.name.as_str()), lib.symbol(&g.symbol)?))
            })
            .collect();
        if !units.is_empty() {
            out.push(Plan {
                name: set.name.clone(),
                set: Some(set),
                units,
            });
        }
    }
    for symbol in &lib.symbols {
        if !used.contains(symbol.name.as_str()) {
            out.push(Plan {
                name: symbol.name.clone(),
                set: None,
                units: vec![(None, symbol.as_ref())],
            });
        }
    }
    let mut names: BTreeSet<String> = BTreeSet::new();
    for plan in &mut out {
        let mut name = plan.name.replace([':', '/'], "_");
        while !names.insert(name.clone()) {
            name.push('_');
        }
        if name != plan.name {
            notes.push(format!("symbol {} is written as {name}", plan.name));
            plan.name = name;
        }
    }
    out
}

/// True when the plan says of its symbol exactly what was read from the file.
fn unchanged(plan: &Plan<'_>, was: &Converted) -> bool {
    let Some(set) = plan.set else {
        return false;
    };
    *set == was.set
        && plan.units.len() == was.symbols.len()
        && plan
            .units
            .iter()
            .zip(&was.symbols)
            .all(|((_, s), w)| **s == *w)
}

/// The property nodes of a symbol: the reference and the value where the texts of the name and
/// the value are, and every other property of the original as it was.
fn property_nodes(plan: &Plan<'_>, original: Option<&Node>) -> Vec<Sx> {
    let prefix = plan.set.map_or("U", |s| s.prefix.as_str());
    let text_of = |content: &str| {
        plan.units
            .iter()
            .flat_map(|(_, s)| &s.items)
            .find_map(|i| match i {
                Item::Text(t) if t.content == content => Some(t),
                _ => None,
            })
    };
    let old_value = original
        .and_then(|n| property(n, "Value"))
        .and_then(|p| p.arg_text(1))
        .filter(|_| original.and_then(|n| n.arg_text(0)) == Some(plan.name.as_str()));
    let mut out = Vec::new();
    for (key, value, content) in [
        ("Reference", prefix, ">NAME"),
        ("Value", old_value.unwrap_or(&plan.name), ">VALUE"),
    ] {
        let text = text_of(content);
        let (x, y, angle) = text.map_or((0, 0, 0), |t| (t.x, t.y, degrees(&t.rot)));
        out.push(list(
            "property",
            vec![
                string(key),
                string(value),
                list("at", vec![num(x), num(y), num(angle)]),
                effects(text.is_none()),
            ],
        ));
    }
    for p in original.into_iter().flat_map(|n| n.children("property")) {
        if !matches!(p.arg_text(0), Some("Reference" | "Value")) {
            out.push(verbatim(p));
        }
    }
    out
}

/// The properties of a symbol other than the reference and the value.
fn other_properties(node: &Node) -> Vec<Sx> {
    node.children("property")
        .filter(|p| !matches!(p.arg_text(0), Some("Reference" | "Value")))
        .map(verbatim)
        .collect()
}

fn symbol_node(
    plan: &Plan<'_>,
    original: Option<(&Node, Option<&Node>, &Converted)>,
    carry_properties: bool,
    notes: &mut Vec<String>,
) -> Sx {
    let name = &plan.name;
    let own = original.map(|(n, _, _)| n).filter(|_| carry_properties);
    let body = original.map(|(n, parent, _)| parent.unwrap_or(n));
    let pins: Vec<&Pin> = plan
        .units
        .iter()
        .flat_map(|(_, s)| s.pins().map(|(_, p)| p))
        .collect();
    let hidden_numbers = !pins.is_empty()
        && pins
            .iter()
            .all(|p| matches!(p.visible.as_str(), "off" | "pin"));
    let hidden_names = !pins.is_empty()
        && pins
            .iter()
            .all(|p| matches!(p.visible.as_str(), "off" | "pad"));
    let mut items = vec![string(name)];
    let mut flags = false;
    for child in body.into_iter().flat_map(|b| b.args().iter()) {
        match child.head() {
            Some("property" | "symbol" | "extends" | "pin_numbers" | "pin_names") => {}
            Some(_) => {
                flags = true;
                items.push(verbatim(child));
            }
            None => {
                if child.text() == Some("power") {
                    items.push(verbatim(child));
                }
            }
        }
    }
    if !flags {
        for (head, value) in [
            ("exclude_from_sim", "no"),
            ("in_bom", "yes"),
            ("on_board", "yes"),
        ] {
            items.push(list(head, vec![atom(value)]));
        }
    }
    if hidden_numbers {
        items.push(list("pin_numbers", vec![atom("hide")]));
    }
    let offset = body
        .and_then(|b| b.child("pin_names"))
        .and_then(|p| p.child("offset"));
    let mut names = Vec::new();
    names.extend(offset.map(verbatim));
    if hidden_names {
        names.push(atom("hide"));
    }
    if !names.is_empty() {
        items.push(list("pin_names", names));
    }
    items.extend(property_nodes(plan, own));

    // the drawing that every unit has is written once, as the part common to them
    let drawings: Vec<Vec<Sx>> = plan
        .units
        .iter()
        .map(|(_, s)| s.items.iter().filter_map(graphic_node).collect())
        .collect();
    let common: Vec<Sx> = drawings
        .first()
        .map(|first| {
            first
                .iter()
                .filter(|d| drawings.iter().all(|other| other.contains(d)))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let sub = |label: String, elements: Vec<Sx>| {
        let mut all = vec![string(&label)];
        all.extend(elements);
        list("symbol", all)
    };
    if !common.is_empty() {
        items.push(sub(format!("{name}_0_1"), common.clone()));
    }
    let mut used = BTreeSet::new();
    for (index, (gate, symbol)) in plan.units.iter().enumerate() {
        // the unit of the original this one comes from: the same symbol name, else the same place
        let old = original.and_then(|(_, _, was)| {
            let at = was
                .symbols
                .iter()
                .position(|s| s.name == symbol.name)
                .unwrap_or(index);
            Some((was.symbols.get(at)?, was.pins.get(at)?.as_slice()))
        });
        let numbers = pin_numbers(plan.set, *gate, symbol, old, &mut used, notes);
        let mut elements: Vec<Sx> = drawings[index]
            .iter()
            .filter(|d| !common.contains(d))
            .cloned()
            .collect();
        // a pin that goes to several pads is written once for each, one on top of the other
        for ((_, pin), (pads, raw)) in symbol.pins().zip(numbers) {
            elements.extend(
                pads.iter()
                    .map(|number| pin_node(pin, number, raw.as_ref())),
            );
        }
        items.push(sub(format!("{name}_{}_1", index + 1), elements));
        if symbol.items.iter().any(|i| {
            matches!(
                i,
                Item::Pad(_) | Item::Smd(_) | Item::Hole(_) | Item::Other(_)
            )
        }) {
            notes.push(format!(
                "symbol {}: items that a KiCad symbol cannot hold are left out",
                symbol.name
            ));
        }
    }
    // the second drawing style of the original is kept as it was
    for old in body.into_iter().flat_map(|b| b.children("symbol")) {
        let (unit, style) = unit_and_style(old.arg_text(0).unwrap_or(""));
        if style > 1 {
            let elements = old.args().iter().skip(1).map(verbatim).collect();
            items.push(sub(format!("{name}_{unit}_{style}"), elements));
        }
    }
    list("symbol", items)
}

/// The text of a library as a `.kicad_sym` file and what to know about it. Footprints and the
/// devices with a footprint have no place in it.
pub fn write_kicad_sym(lib: &Library) -> (String, Vec<String>) {
    let mut notes = Vec::new();
    if !lib.packages.is_empty() {
        notes.push(format!(
            "{} footprints are not written: a symbol library holds none",
            lib.packages.len()
        ));
    }
    let root = lib.kicad.as_deref();
    let defs = root.map(definitions).unwrap_or_default();
    let originals: Vec<(&Node, Option<&Node>, Converted)> = defs
        .into_iter()
        .map(|(n, p)| {
            let was = convert(n, p, KicadSettings::default().max_items);
            (n, p, was)
        })
        .collect();
    let mut items = Vec::new();
    for head in ["version", "generator", "generator_version"] {
        if let Some(node) = root.and_then(|r| r.child(head)) {
            items.push(verbatim(node));
        }
    }
    if items.is_empty() {
        items.push(list("version", vec![atom(VERSION)]));
        items.push(list("generator", vec![string("eh3d-phoenix")]));
    }
    let planned = plans(lib, &mut notes);
    // a derived symbol stays derived only while the one it extends is written as it was
    let kept: BTreeSet<&str> = planned
        .iter()
        .filter(|p| {
            originals
                .iter()
                .any(|(_, _, was)| was.name == p.name && unchanged(p, was))
        })
        .map(|p| p.name.as_str())
        .collect();
    let planned_names: BTreeSet<&str> = planned.iter().map(|p| p.name.as_str()).collect();
    for plan in &planned {
        let mut carry = true;
        let original = originals
            .iter()
            .find(|(_, _, was)| was.name == plan.name)
            .or_else(|| {
                // a symbol that was renamed or copied: the same drawing under another name, first
                // among those whose name is gone
                let same: Vec<_> = originals
                    .iter()
                    .filter(|(_, _, was)| {
                        was.symbols.len() == plan.units.len()
                            && was
                                .symbols
                                .iter()
                                .zip(&plan.units)
                                .all(|(w, (_, s))| w.items == s.items)
                    })
                    .collect();
                let gone: Vec<_> = same
                    .iter()
                    .copied()
                    .filter(|(_, _, was)| !planned_names.contains(was.name.as_str()))
                    .collect();
                let choice = if gone.is_empty() { same } else { gone };
                let first = choice.first().copied()?;
                // symbols that share a drawing (derived ones) differ only in their properties:
                // when it cannot be told which one this was, none of them is given to it
                if choice
                    .iter()
                    .any(|o| other_properties(o.0) != other_properties(first.0))
                {
                    carry = false;
                    notes.push(format!(
                        "symbol {}: several symbols have its drawing, so it takes the footprint, the datasheet and the other properties of none",
                        plan.name
                    ));
                }
                Some(first)
            });
        match original {
            Some((node, parent, was))
                if unchanged(plan, was)
                    && parent.is_none_or(|p| p.arg_text(0).is_some_and(|n| kept.contains(n))) =>
            {
                items.push(verbatim(node));
            }
            other => items.push(symbol_node(
                plan,
                other.map(|(n, p, was)| (*n, *p, was)),
                carry,
                &mut notes,
            )),
        }
    }
    (render(&list("kicad_symbol_lib", items)), notes)
}

/// What of a symbol must be the same after writing and reading it again: its items, with the
/// angle of an arc to a hundredth of a degree and without the suffixes of repeated pin names.
fn essence(symbol: &Symbol) -> Vec<String> {
    let mut out: Vec<String> = symbol
        .items
        .iter()
        .filter_map(|item| {
            Some(match item {
                Item::Pin(p) => format!(
                    "pin {} {} {} {} {} {}",
                    p.x,
                    p.y,
                    degrees(&p.rot),
                    p.direction,
                    p.function,
                    p.length
                ),
                Item::Wire(w) => format!(
                    "wire {} {} {} {} {}",
                    w.x1,
                    w.y1,
                    w.x2,
                    w.y2,
                    (w.curve + 5_000).div_euclid(10_000)
                ),
                Item::Circle(c) => format!("circle {} {} {}", c.x, c.y, c.radius),
                Item::Rect(r) => format!("rect {} {} {} {}", r.x1, r.y1, r.x2, r.y2),
                Item::Text(t) if t.content != ">NAME" && t.content != ">VALUE" => {
                    format!("text {} {} {}", t.x, t.y, t.content)
                }
                _ => return None,
            })
        })
        .collect();
    out.sort();
    // the pins written one on top of the other for the pads of one pin are that pin
    out.dedup_by(|a, b| a == b && a.starts_with("pin "));
    out
}

/// Writes the library as a `.kicad_sym` file, reads it back and proves that every symbol is there
/// with its drawing and its pins. Returns the text and the notes.
pub(crate) fn verified_text(lib: &Library) -> Result<(String, Vec<String>), String> {
    let (text, notes) = write_kicad_sym(lib);
    let back = read_kicad_sym(text.as_bytes(), u64::MAX).map_err(|e| e.to_string())?;
    let mut scratch = Vec::new();
    for plan in plans(lib, &mut scratch) {
        let Some(set) = back.deviceset(&plan.name) else {
            return Err(format!(
                "symbol {} is missing in the text written",
                plan.name
            ));
        };
        if set.gates.len() != plan.units.len() {
            return Err(format!("symbol {} has another number of units", plan.name));
        }
        for (gate, (_, symbol)) in set.gates.iter().zip(&plan.units) {
            let same = back
                .symbol(&gate.symbol)
                .is_some_and(|read| essence(read) == essence(symbol));
            if !same {
                return Err(format!(
                    "symbol {} differs in the text written",
                    symbol.name
                ));
            }
        }
    }
    Ok((text, notes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{apply_all, parse_operations};

    const LIB: &str = r#"(kicad_symbol_lib (version 20231120) (generator "kicad_symbol_editor")
  (symbol "R" (pin_numbers hide) (pin_names (offset 0) hide) (in_bom yes) (on_board yes)
    (property "Reference" "R" (at 2.032 0 90) (effects (font (size 1.27 1.27))))
    (property "Value" "R" (at -2.032 0 90) (effects (font (size 1.27 1.27))))
    (property "Footprint" "Resistor_SMD:R_0603" (at 0 0 0) (effects (font (size 1.27 1.27)) hide))
    (symbol "R_0_1"
      (rectangle (start -1.016 -2.54) (end 1.016 2.54) (stroke (width 0.254) (type default)) (fill (type none))))
    (symbol "R_1_1"
      (pin passive line (at 0 3.81 270) (length 1.27) (name "~" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
      (pin passive line (at 0 -3.81 90) (length 1.27) (name "~" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))))
  (symbol "OPA2" (in_bom yes) (on_board yes)
    (property "Reference" "U" (at 0 7.62 0) (effects (font (size 1.27 1.27))))
    (property "Value" "OPA2" (at 0 -7.62 0) (effects (font (size 1.27 1.27))))
    (symbol "OPA2_1_1"
      (polyline (pts (xy -5.08 5.08) (xy 5.08 0) (xy -5.08 -5.08) (xy -5.08 5.08)) (stroke (width 0.254) (type default)) (fill (type background)))
      (arc (start 0 1.27) (mid 1.27 0) (end 0 -1.27) (stroke (width 0.2) (type default)) (fill (type none)))
      (pin input line (at -7.62 2.54 0) (length 2.54) (name "IN+" (effects (font (size 1.27 1.27)))) (number "3" (effects (font (size 1.27 1.27)))))
      (pin output inverted (at 7.62 0 180) (length 2.54) (name "OUT" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27))))))
    (symbol "OPA2_2_1"
      (circle (center 0 0) (radius 2.54) (stroke (width 0) (type default)) (fill (type none)))
      (pin input line (at -7.62 2.54 0) (length 2.54) (name "IN+" (effects (font (size 1.27 1.27)))) (number "5" (effects (font (size 1.27 1.27)))))
      (pin open_emitter line (at 7.62 0 180) (length 2.54) (name "OUT" (effects (font (size 1.27 1.27)))) (number "7" (effects (font (size 1.27 1.27))))))))"#;

    fn read() -> Library {
        read_kicad_sym(LIB.as_bytes(), 1 << 20).unwrap()
    }

    fn pins(lib: &Library, symbol: &str) -> Vec<Pin> {
        lib.symbol(symbol)
            .unwrap()
            .pins()
            .map(|(_, p)| p.clone())
            .collect()
    }

    /// The numbers of the pins of the file written, in order.
    fn numbers(text: &str) -> Vec<String> {
        let lib = read_kicad_sym(text.as_bytes(), 1 << 20).unwrap();
        let root = lib.kicad.unwrap();
        definitions(&root)
            .into_iter()
            .flat_map(|(n, p)| convert(n, p, 1000).pins)
            .flatten()
            .map(|r| r.number)
            .collect()
    }

    #[test]
    fn a_library_is_told_by_its_first_word() {
        assert!(is_kicad_sym(
            b"\xef\xbb\xbf \n(kicad_symbol_lib (version 1))"
        ));
        assert!(!is_kicad_sym(b"<?xml version=\"1.0\"?>"));
        assert!(!is_kicad_sym(b""));
    }

    #[test]
    fn symbols_units_pins_and_drawing_are_read() {
        let lib = read();
        let names: Vec<&str> = lib.symbols.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["R", "OPA2_1", "OPA2_2"]);
        let r = pins(&lib, "R");
        assert_eq!(
            (r[0].name.as_str(), r[0].y, r[0].rot.as_str()),
            ("1", 3_810_000, "R270")
        );
        assert_eq!(
            (r[0].direction.as_str(), r[0].visible.as_str()),
            ("pas", "off")
        );
        let set = lib.deviceset("OPA2").unwrap();
        assert_eq!(set.prefix, "U");
        assert_eq!(set.gates.len(), 2);
        assert_eq!(set.gates[1].symbol, "OPA2_2");
        assert_eq!(pins(&lib, "OPA2_1")[1].function, "dot");
        // the arc bulges to the right: clockwise from the top to the bottom
        let curve = lib
            .symbol("OPA2_1")
            .unwrap()
            .items
            .iter()
            .find_map(|i| match i {
                Item::Wire(w) if w.curve != 0 => Some(w.curve),
                _ => None,
            })
            .unwrap();
        assert_eq!(curve, -180_000_000);
        assert_eq!(
            arc_middle((0, 1_270_000), (0, -1_270_000), curve),
            (1_270_000, 0)
        );
    }

    #[test]
    fn a_library_that_was_not_edited_is_written_as_it_was_read() {
        let lib = read();
        let (text, notes) = write_kicad_sym(&lib);
        assert!(notes.is_empty(), "{notes:?}");
        assert!(text.contains("(fill (type background))") || text.contains("background"));
        let back = read_kicad_sym(text.as_bytes(), 1 << 20).unwrap();
        assert_eq!(back.symbols, lib.symbols);
        assert_eq!(back.devicesets, lib.devicesets);
        assert_eq!(write_kicad_sym(&back).0, text);
    }

    #[test]
    fn an_edited_symbol_keeps_its_numbers_and_properties_and_the_others_are_untouched() {
        let lib = read();
        let ops = parse_operations(
            r#"{"operations":[{"op":"set_pins","symbol":"R","indices":[4],"direction":"in"}]}"#,
        )
        .unwrap();
        let edited = apply_all(&lib, &ops).map_err(|(_, e)| e).unwrap();
        let (text, _) = verified_text(&edited).unwrap();
        assert!(text.contains("Resistor_SMD:R_0603"), "{text}");
        assert!(text.contains("(pin input line"), "{text}");
        assert!(text.contains("(length 1.27)"), "{text}");
        // the other symbol keeps what the model does not hold
        assert!(
            text.contains("background") && text.contains("open_emitter"),
            "{text}"
        );
        assert_eq!(numbers(&text), ["1", "2", "3", "1", "5", "7"]);
    }

    #[test]
    fn a_new_symbol_takes_free_numbers_and_says_it() {
        let mut lib = read();
        lib.symbols.push(Arc::new(Symbol {
            name: "NEW".to_owned(),
            description: Vec::new(),
            items: vec![
                Item::Pin(Pin {
                    name: "VCC".to_owned(),
                    ..Pin::default()
                }),
                Item::Pin(Pin {
                    name: "1".to_owned(),
                    y: 2_540_000,
                    ..Pin::default()
                }),
            ],
            extra: Vec::new(),
        }));
        let (text, notes) = verified_text(&lib).unwrap();
        assert!(notes.iter().any(|n| n.contains("VCC")), "{notes:?}");
        assert_eq!(numbers(&text)[6..], ["2", "1"]);
    }

    #[test]
    fn a_derived_symbol_is_read_with_the_drawing_of_its_parent() {
        let text = r#"(kicad_symbol_lib (version 20231120)
  (symbol "B" (property "Reference" "U" (at 0 0 0))
    (symbol "B_1_1" (pin input line (at 0 0 0) (length 2.54) (name "A") (number "1"))))
  (symbol "D" (extends "B") (property "Reference" "U" (at 0 0 0))))"#;
        let lib = read_kicad_sym(text.as_bytes(), 1 << 20).unwrap();
        assert_eq!(pins(&lib, "D").len(), 1);
        let (out, _) = verified_text(&lib).unwrap();
        assert!(out.contains("(extends \"B\")"), "{out}");
    }

    #[test]
    fn damaged_and_repeated_libraries_are_refused() {
        for bad in [
            "(kicad_symbol_lib (symbol",
            "(kicad_pcb)",
            "(kicad_symbol_lib (symbol \"A\") (symbol \"A\"))",
        ] {
            let error = read_kicad_sym(bad.as_bytes(), 1 << 20).unwrap_err();
            assert_eq!(error.code, FILE_UNUSABLE, "{bad}");
        }
        assert!(read_kicad_sym(LIB.as_bytes(), 16).is_err());
    }
}
