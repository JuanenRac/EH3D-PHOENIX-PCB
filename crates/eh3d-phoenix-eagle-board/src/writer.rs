// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/src/writer.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Writing a board as an EAGLE 9 XML file.

use std::collections::{BTreeMap, BTreeSet};

use eh3d_diagnostic::{Diagnostic, Severity};
use eh3d_phoenix_board::{Board, Id, LayerKind, Pad, PadForm, PadShape, Segment, Side};
use eh3d_phoenix_eagle::{write_document, Element};
use eh3d_phoenix_model::{Point, Udeg};

use crate::codes::{self, ITEM_LEFT_OUT, ITEM_SIMPLIFIED};
use crate::decimal;
use crate::layers::{assign, effective_copper, name_of};

/// The version written in the file.
const VERSION: &str = "9.6.2";
/// The name of the one library the packages go into.
pub(crate) const LIBRARY: &str = "phoenix";

/// The file and the report of what had to be simplified or left out.
#[derive(Debug, Clone)]
pub struct Written {
    /// The EAGLE XML text.
    pub text: String,
    /// What was written in a simpler form (information) or left out (warnings).
    pub diagnostics: Vec<Diagnostic>,
}

pub(crate) fn el(name: &str, attrs: Vec<(&str, String)>, children: Vec<Element>) -> Element {
    Element {
        name: name.to_owned(),
        attrs: attrs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        text: String::new(),
        children,
    }
}

/// The `rot` of EAGLE: see `reader::rotation` for the sign of a mirrored one.
fn rot_text(rotation: Udeg, mirrored: bool) -> String {
    let rotation = match Udeg::new(-rotation.get()) {
        Ok(back) if mirrored => back,
        _ => rotation,
    };
    format!(
        "{}R{}",
        if mirrored { "M" } else { "" },
        decimal(rotation.normalised().get())
    )
}

fn wire(from: Point, to: Point, width: i64, layer: u32, curve: Option<i64>) -> Element {
    let mut attrs = vec![
        ("x1", decimal(from.x_nm.get())),
        ("y1", decimal(from.y_nm.get())),
        ("x2", decimal(to.x_nm.get())),
        ("y2", decimal(to.y_nm.get())),
        ("width", decimal(width)),
        ("layer", layer.to_string()),
    ];
    if let Some(sweep) = curve {
        attrs.push(("curve", decimal(sweep)));
    }
    el("wire", attrs, Vec::new())
}

fn segment_wire(segment: &Segment, width: i64, layer: u32) -> Element {
    match segment {
        Segment::Line { start, end } => wire(*start, *end, width, layer, None),
        Segment::Arc { start, end, sweep } => wire(*start, *end, width, layer, Some(sweep.get())),
    }
}

/// Unique package names: the name of the footprint, with a number added when two share one.
pub(crate) fn package_names(
    board: &Board,
    diagnostics: &mut Vec<Diagnostic>,
) -> BTreeMap<Id, String> {
    let mut used: BTreeSet<String> = BTreeSet::new();
    let mut names = BTreeMap::new();
    for (id, fp) in &board.footprints {
        let mut name = fp.name.clone();
        let mut n = 1;
        while !used.insert(name.clone()) {
            n += 1;
            name = format!("{}_{n}", fp.name);
        }
        if name != fp.name {
            diagnostics.push(codes::diagnostic(
                ITEM_SIMPLIFIED,
                Severity::Info,
                &format!("footprint {id} is written as {name}: its name is used twice"),
            ));
        }
        names.insert(*id, name);
    }
    names
}

/// For every footprint that a part uses: whether a part on the top side and whether a part on
/// the bottom side uses it.
pub(crate) fn sides_used(board: &Board) -> BTreeMap<Id, (bool, bool)> {
    let mut used: BTreeMap<Id, (bool, bool)> = BTreeMap::new();
    for c in board.components.values() {
        let entry = used.entry(c.footprint).or_default();
        match c.side {
            Side::Top => entry.0 = true,
            Side::Bottom => entry.1 = true,
        }
    }
    used
}

/// Whether the package of a footprint differs between a part on the top and a mirrored one: it
/// has surface pads, which are written on the other layer for a mirrored part.
fn has_surface_pads(board: &Board, id: &Id) -> bool {
    board
        .footprints
        .get(id)
        .is_some_and(|f| f.pads.values().any(|p| p.drill.is_none()))
}

/// The EAGLE numbers of the mask and paste layers of the board.
fn opening_numbers(board: &Board, numbers: &BTreeMap<Id, u32>) -> BTreeSet<u32> {
    numbers
        .iter()
        .filter(|(id, _)| {
            board
                .layers
                .get(id)
                .is_some_and(|l| matches!(l.kind, LayerKind::SolderMask | LayerKind::Paste))
        })
        .map(|(_, n)| *n)
        .collect()
}

/// The number of the same kind of mask or paste layer on the other side.
fn opposite(number: u32) -> u32 {
    match number {
        29 | 31 => number + 1,
        30 | 32 => number - 1,
        other => other,
    }
}

/// The `stop` and `cream` attributes of a pad: `no` when the board has the layer of the side of
/// the pad and the pad is not on it.
fn closed_openings(
    board: &Board,
    pad: &Pad,
    sides: &[(u32, &'static str)],
    numbers: &BTreeMap<Id, u32>,
) -> Vec<(&'static str, String)> {
    let present = opening_numbers(board, numbers);
    let listed: BTreeSet<u32> = pad
        .layers
        .iter()
        .filter_map(|l| numbers.get(l).copied())
        .collect();
    let mut out = Vec::new();
    for attribute in ["stop", "cream"] {
        let wanted: Vec<u32> = sides
            .iter()
            .filter(|(n, a)| *a == attribute && present.contains(n))
            .map(|(n, _)| *n)
            .collect();
        if !wanted.is_empty() && !wanted.iter().any(|n| listed.contains(n)) {
            out.push((attribute, "no".to_owned()));
        }
    }
    out
}

/// The package of a footprint. A `mirrored` package is the one for parts on the bottom side:
/// EAGLE mirrors the layers of the package of such a part, so its surface pads are written on the
/// layer of the other side.
pub(crate) fn package(
    board: &Board,
    id: &Id,
    name: &str,
    mirrored: bool,
    numbers: &BTreeMap<Id, u32>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Element {
    let fp = &board.footprints[id];
    let copper = effective_copper(board);
    let mut children = Vec::new();
    for (pad_id, pad) in &fp.pads {
        let at = vec![
            ("x", decimal(pad.at.x_nm.get())),
            ("y", decimal(pad.at.y_nm.get())),
        ];
        let rot = (pad.rotation.normalised().get() != 0).then(|| rot_text(pad.rotation, false));
        let on: Vec<usize> = copper
            .iter()
            .enumerate()
            .filter(|(_, l)| pad.layers.contains(l) && numbers.contains_key(*l))
            .map(|(i, _)| i)
            .collect();
        if !pad.margins.is_empty() {
            diagnostics.push(codes::diagnostic(
                ITEM_SIMPLIFIED,
                Severity::Warning,
                &format!(
                    "pad {pad_id}: its mask and paste margins are not written, EAGLE takes them from the design rules"
                ),
            ));
        }
        if pad.long_slot().is_some() {
            diagnostics.push(codes::diagnostic(
                ITEM_SIMPLIFIED,
                Severity::Warning,
                &format!("pad {pad_id}: a slot is written as a round hole of its width"),
            ));
        }
        if let (true, Some(drill)) = (pad.is_npth(), pad.drill) {
            // a hole that is not plated is a hole of the package, with no copper and no name
            let mut attrs = at.clone();
            attrs.push(("drill", decimal(drill.get())));
            children.push(el("hole", attrs, Vec::new()));
            continue;
        }
        // the format holds the octagon of a drilled pad; the rest of the copper of a pad does not
        // fit in a package
        let octagon = pad.drill.is_some()
            && pad
                .copper
                .as_ref()
                .is_some_and(|c| c.offset.is_none() && c.form == Some(PadForm::Octagon))
            && matches!(pad.shape, PadShape::Rect { width, height } if width == height);
        if pad.copper.is_some() && !octagon {
            diagnostics.push(codes::diagnostic(
                ITEM_SIMPLIFIED,
                Severity::Warning,
                &format!("pad {pad_id}: its form or offset is written as its plain size"),
            ));
        }
        if let Some(drill) = pad.drill {
            let mut turn = pad.rotation;
            let (shape, diameter) = match pad.shape {
                PadShape::Rect { width, .. } if octagon => ("octagon", width.get()),
                PadShape::Circle { diameter } => ("round", diameter.get()),
                PadShape::Rect { width, height } if width == height => ("square", width.get()),
                PadShape::Rect { width, height } => {
                    diagnostics.push(codes::diagnostic(
                        ITEM_SIMPLIFIED,
                        Severity::Info,
                        &format!("pad {pad_id}: a drilled rectangle is written as a square"),
                    ));
                    ("square", width.get().min(height.get()))
                }
                // twice as long as wide is the `long` pad of the format as it is read back
                PadShape::Oblong { width, height } if width.get() == 2 * height.get() => {
                    ("long", height.get())
                }
                PadShape::Oblong { width, height } if height.get() == 2 * width.get() => {
                    let quarter = (turn.get() + 90_000_000).rem_euclid(360_000_000);
                    turn = Udeg::new(quarter).unwrap_or(turn);
                    diagnostics.push(codes::diagnostic(
                        ITEM_SIMPLIFIED,
                        Severity::Info,
                        &format!("pad {pad_id}: an upright long pad is written turned"),
                    ));
                    ("long", width.get())
                }
                PadShape::Oblong { width, height } => {
                    diagnostics.push(codes::diagnostic(
                        ITEM_SIMPLIFIED,
                        Severity::Info,
                        &format!("pad {pad_id}: a drilled oblong pad is written as a round one"),
                    ));
                    ("round", width.get().min(height.get()))
                }
            };
            if on.len() != copper.len() {
                diagnostics.push(codes::diagnostic(
                    ITEM_SIMPLIFIED,
                    Severity::Info,
                    &format!("pad {pad_id}: a drilled pad is on every copper layer"),
                ));
            }
            let mut attrs = vec![("name", pad.number.clone())];
            attrs.extend(at);
            attrs.push(("drill", decimal(drill.get())));
            attrs.push(("diameter", decimal(diameter)));
            attrs.push(("shape", shape.to_owned()));
            attrs.extend(closed_openings(
                board,
                pad,
                &[(29, "stop"), (30, "stop")],
                numbers,
            ));
            let rot = (turn.normalised().get() != 0).then(|| rot_text(turn, false));
            if let Some(r) = rot {
                attrs.push(("rot", r));
            }
            children.push(el("pad", attrs, Vec::new()));
        } else {
            let Some(first) = on.first() else {
                diagnostics.push(codes::diagnostic(
                    ITEM_LEFT_OUT,
                    Severity::Warning,
                    &format!("pad {pad_id}: it is on no copper layer"),
                ));
                continue;
            };
            if on.len() > 1 {
                diagnostics.push(codes::diagnostic(
                    ITEM_SIMPLIFIED,
                    Severity::Info,
                    &format!("pad {pad_id}: a surface pad is written on one layer only"),
                ));
            }
            // the outer layers are exchanged in the package of a mirrored part
            let place = match *first {
                0 if mirrored && copper.len() > 1 => copper.len() - 1,
                i if mirrored && i + 1 == copper.len() => 0,
                i => i,
            };
            let layer = numbers[&copper[place]];
            // the openings are those of the side the pad is on in the model
            let sides: &[(u32, &'static str)] = if *first == 0 {
                &[(29, "stop"), (31, "cream")]
            } else if *first + 1 == copper.len() {
                &[(30, "stop"), (32, "cream")]
            } else {
                &[]
            };
            let (dx, dy, roundness) = match pad.shape {
                PadShape::Rect { width, height } => (
                    width.get(),
                    height.get(),
                    // the roundness of EAGLE is a whole percent (100 is a pad with round ends)
                    (u32::from(pad.roundness.min(1000)) + 5) / 10,
                ),
                PadShape::Circle { diameter } => (diameter.get(), diameter.get(), 100),
                PadShape::Oblong { width, height } => (width.get(), height.get(), 100),
            };
            let mut attrs = vec![("name", pad.number.clone())];
            attrs.extend(at);
            attrs.push(("dx", decimal(dx)));
            attrs.push(("dy", decimal(dy)));
            attrs.push(("layer", layer.to_string()));
            attrs.push(("roundness", roundness.to_string()));
            attrs.extend(closed_openings(board, pad, sides, numbers));
            if let Some(r) = rot {
                attrs.push(("rot", r));
            }
            children.push(el("smd", attrs, Vec::new()));
        }
    }
    el("package", vec![("name", name.to_owned())], children)
}

/// Writes `board` as an EAGLE XML file.
pub fn write_board(board: &Board) -> Written {
    let (numbers, mut diagnostics) = assign(board);
    let mut used: BTreeSet<u32> = numbers.values().copied().collect();
    if board.outline.len() >= 3 {
        used.insert(20);
    }

    // one package for each footprint, and a second one for a footprint with surface pads that
    // parts of both sides use; footprints of one name that give the same package share it
    let sides = sides_used(board);
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut written: Vec<(String, String, Element)> = Vec::new();
    let mut names: BTreeMap<(Id, bool), String> = BTreeMap::new();
    for (id, fp) in &board.footprints {
        let (top, bottom) = sides.get(id).copied().unwrap_or_default();
        let two = top && bottom && has_surface_pads(board, id);
        let forms: &[bool] = if two {
            &[false, true]
        } else if bottom && !top {
            &[true]
        } else {
            &[false]
        };
        for &mirrored in forms {
            let mut element = package(board, id, &fp.name, mirrored, &numbers, &mut diagnostics);
            let same = written
                .iter()
                .find(|(_, base, e)| *base == fp.name && e.children == element.children)
                .map(|(name, _, _)| name.clone());
            let name = same.unwrap_or_else(|| {
                let mut name = fp.name.clone();
                let mut n = 1;
                while !taken.insert(name.clone()) {
                    n += 1;
                    name = format!("{}_{n}", fp.name);
                }
                if name != fp.name {
                    diagnostics.push(codes::diagnostic(
                        ITEM_SIMPLIFIED,
                        Severity::Info,
                        &format!("footprint {id} is written as {name}: its name is used twice"),
                    ));
                }
                element.attrs = vec![("name".to_owned(), name.clone())];
                written.push((name.clone(), fp.name.clone(), element.clone()));
                name
            });
            names.insert((*id, mirrored), name);
        }
        // a footprint with one package answers for the parts of both sides
        if let [mirrored] = forms {
            if let Some(name) = names.get(&(*id, *mirrored)).cloned() {
                names.insert((*id, !*mirrored), name);
            }
        }
    }
    // the openings of the other side are declared for a mirrored package that names them
    for (id, (_, bottom)) in &sides {
        let Some(fp) = board.footprints.get(id).filter(|_| *bottom) else {
            continue;
        };
        for pad in fp.pads.values().filter(|p| p.drill.is_none()) {
            let opened: Vec<u32> = pad
                .layers
                .iter()
                .filter_map(|l| numbers.get(l).copied())
                .filter(|n| (29..=32).contains(n))
                .collect();
            used.extend(opened.into_iter().map(opposite));
        }
    }
    let packages: Vec<Element> = written.into_iter().map(|(_, _, e)| e).collect();
    let library = el(
        "library",
        vec![("name", LIBRARY.to_owned())],
        vec![el("packages", Vec::new(), packages)],
    );

    let mut elements = Vec::new();
    for (id, c) in &board.components {
        let Some(package) = names.get(&(c.footprint, c.side == Side::Bottom)) else {
            diagnostics.push(codes::diagnostic(
                ITEM_LEFT_OUT,
                Severity::Warning,
                &format!("component {id} has no footprint"),
            ));
            continue;
        };
        elements.push(el(
            "element",
            vec![
                ("name", c.refdes.clone()),
                ("library", LIBRARY.to_owned()),
                ("package", package.clone()),
                ("value", c.value.clone()),
                ("x", decimal(c.at.x_nm.get())),
                ("y", decimal(c.at.y_nm.get())),
                ("rot", rot_text(c.rotation, c.side == Side::Bottom)),
            ],
            Vec::new(),
        ));
    }

    let mut signals = Vec::new();
    // the cutouts of zones: EAGLE has no hole in a pour, only restrict areas on the layers
    // 41 (top) and 42 (bottom) that every pour of that layer keeps out of
    let mut restricts: Vec<(u32, Vec<Point>)> = Vec::new();
    for (nid, net) in &board.nets {
        let mut children = Vec::new();
        for pn in board.pad_nets.iter().filter(|p| p.net == *nid) {
            let contact = board.components.get(&pn.component).and_then(|c| {
                let number = &board
                    .footprints
                    .get(&c.footprint)?
                    .pads
                    .get(&pn.pad)?
                    .number;
                Some((c.refdes.clone(), number.clone()))
            });
            match contact {
                Some((element, pad)) => children.push(el(
                    "contactref",
                    vec![("element", element), ("pad", pad)],
                    Vec::new(),
                )),
                None => diagnostics.push(codes::diagnostic(
                    ITEM_LEFT_OUT,
                    Severity::Warning,
                    &format!("a pad of net {} that does not exist", net.name),
                )),
            }
        }
        for (tid, t) in board.tracks.iter().filter(|(_, t)| t.net == *nid) {
            let Some(layer) = numbers.get(&t.layer) else {
                diagnostics.push(codes::diagnostic(
                    ITEM_LEFT_OUT,
                    Severity::Warning,
                    &format!("track {tid}: its layer has no EAGLE number"),
                ));
                continue;
            };
            for s in &t.path {
                children.push(segment_wire(s, t.width.get(), *layer));
            }
        }
        for (vid, v) in board.vias.iter().filter(|(_, v)| v.net == *nid) {
            let (Some(a), Some(b)) = (numbers.get(&v.from_layer), numbers.get(&v.to_layer)) else {
                diagnostics.push(codes::diagnostic(
                    ITEM_LEFT_OUT,
                    Severity::Warning,
                    &format!("via {vid}: a layer has no EAGLE number"),
                ));
                continue;
            };
            children.push(el(
                "via",
                vec![
                    ("x", decimal(v.at.x_nm.get())),
                    ("y", decimal(v.at.y_nm.get())),
                    ("extent", format!("{}-{}", a.min(b), a.max(b))),
                    ("drill", decimal(v.drill.get())),
                    ("diameter", decimal(v.diameter.get())),
                ],
                Vec::new(),
            ));
        }
        for (zid, z) in board.zones.iter().filter(|(_, z)| z.net == *nid) {
            let Some(layer) = numbers.get(&z.layer) else {
                diagnostics.push(codes::diagnostic(
                    ITEM_LEFT_OUT,
                    Severity::Warning,
                    &format!("zone {zid}: its layer has no EAGLE number"),
                ));
                continue;
            };
            for cutout in z.cutouts.iter().filter(|c| c.len() >= 3) {
                let restrict = match *layer {
                    1 => 41,
                    16 => 42,
                    _ => {
                        diagnostics.push(codes::diagnostic(
                            ITEM_LEFT_OUT,
                            Severity::Warning,
                            &format!(
                                "zone {zid}: a cutout on an inner layer is not written, EAGLE has restrict areas for the top and the bottom layer only"
                            ),
                        ));
                        continue;
                    }
                };
                diagnostics.push(codes::diagnostic(
                    ITEM_SIMPLIFIED,
                    Severity::Info,
                    &format!(
                        "zone {zid}: a cutout is written as a restrict area, which every pour of the layer keeps out of"
                    ),
                ));
                restricts.push((restrict, cutout.clone()));
            }
            if z.cutouts.iter().any(|c| c.len() < 3) {
                diagnostics.push(codes::diagnostic(
                    ITEM_LEFT_OUT,
                    Severity::Warning,
                    &format!("zone {zid}: a cutout with fewer than three points is not written"),
                ));
            }
            let vertices = z
                .outline
                .iter()
                .map(|p| {
                    el(
                        "vertex",
                        vec![("x", decimal(p.x_nm.get())), ("y", decimal(p.y_nm.get()))],
                        Vec::new(),
                    )
                })
                .collect();
            let mut attrs = vec![
                ("width", "0".to_owned()),
                ("layer", layer.to_string()),
                ("isolate", decimal(z.clearance.get())),
            ];
            // the pour that wins is rank 1; EAGLE has the ranks 1 to 6
            let wanted = 1i64 - i64::from(board.zone_priority(*zid));
            let rank = wanted.clamp(1, 6);
            if rank != wanted {
                diagnostics.push(codes::diagnostic(
                    ITEM_SIMPLIFIED,
                    Severity::Warning,
                    &format!(
                        "zone {zid}: its priority is outside the six ranks of EAGLE and is written as rank {rank}"
                    ),
                ));
            }
            if rank != 1 {
                attrs.push(("rank", rank.to_string()));
            }
            children.push(el("polygon", attrs, vertices));
        }
        signals.push(el(
            "signal",
            vec![("name", net.name.clone()), ("class", "0".to_owned())],
            children,
        ));
    }

    let mut plain = Vec::new();
    // the outline and then each opening inside it, each a closed ring of wires on layer 20
    // an edge that is an arc is a wire with a curve
    let mut openings = board.usable_cutout_arcs();
    for (r, ring) in std::iter::once(&board.outline)
        .chain(board.outline_cutouts.iter())
        .enumerate()
    {
        let n = ring.len();
        if n < 3 {
            continue;
        }
        let arcs = if r == 0 {
            board.usable_outline_arcs()
        } else {
            openings.remove(&(r - 1)).unwrap_or_default()
        };
        for i in 0..n {
            let curve = arcs.get(&i).map(|sweep| sweep.get());
            plain.push(wire(ring[i], ring[(i + 1) % n], 0, 20, curve));
        }
    }
    for (restrict, ring) in &restricts {
        used.insert(*restrict);
        let vertices = ring
            .iter()
            .map(|p| {
                el(
                    "vertex",
                    vec![("x", decimal(p.x_nm.get())), ("y", decimal(p.y_nm.get()))],
                    Vec::new(),
                )
            })
            .collect();
        plain.push(el(
            "polygon",
            vec![("width", "0".to_owned()), ("layer", restrict.to_string())],
            vertices,
        ));
    }
    for (sid, item) in &board.silkscreen {
        let Some(layer) = numbers.get(&item.layer()) else {
            diagnostics.push(codes::diagnostic(
                ITEM_LEFT_OUT,
                Severity::Warning,
                &format!("silkscreen item {sid}: its layer has no EAGLE number"),
            ));
            continue;
        };
        match item.drawn() {
            Ok(d) => {
                if matches!(item, eh3d_phoenix_board::SilkItem::Text { .. }) {
                    diagnostics.push(codes::diagnostic(
                        ITEM_SIMPLIFIED,
                        Severity::Info,
                        &format!(
                            "silkscreen text {sid} is written as the strokes that are printed"
                        ),
                    ));
                }
                for s in &d.pieces {
                    plain.push(segment_wire(s, d.width.get(), *layer));
                }
            }
            Err(_) => diagnostics.push(codes::diagnostic(
                ITEM_LEFT_OUT,
                Severity::Warning,
                &format!("silkscreen item {sid} cannot be drawn"),
            )),
        }
    }

    if !board.keepouts.is_empty() {
        diagnostics.push(codes::diagnostic(
            ITEM_LEFT_OUT,
            Severity::Warning,
            &format!(
                "{} keep-out area(s) are not written: add them again before the file is used to route or place",
                board.keepouts.len()
            ),
        ));
    }

    // the dimensions, as `dimension` elements on the number of their layer
    for (did, d) in &board.dimensions {
        let through = match d.kind {
            eh3d_phoenix_board::DimensionKind::Angle => {
                d.third.ok_or(eh3d_phoenix_board::DimensionError::Points)
            }
            eh3d_phoenix_board::DimensionKind::Radius
            | eh3d_phoenix_board::DimensionKind::Diameter => d.leader_end(),
            _ => d.line_point(),
        };
        let (Some(layer), Ok(through)) = (numbers.get(&d.layer), through) else {
            diagnostics.push(codes::diagnostic(
                ITEM_LEFT_OUT,
                Severity::Warning,
                &format!("dimension {did}: its layer has no EAGLE number or it cannot be drawn"),
            ));
            continue;
        };
        let dtype = match d.kind {
            eh3d_phoenix_board::DimensionKind::Aligned => "parallel",
            eh3d_phoenix_board::DimensionKind::Horizontal => "horizontal",
            eh3d_phoenix_board::DimensionKind::Vertical => "vertical",
            eh3d_phoenix_board::DimensionKind::Radius => "radius",
            eh3d_phoenix_board::DimensionKind::Diameter => "diameter",
            eh3d_phoenix_board::DimensionKind::Angle => "angle",
        };
        // the ratio of the stroke to the height of the text, in whole per cent
        let ratio = (d.stroke.get().saturating_mul(100) / d.text_height.get().max(1)).max(1);
        plain.push(el(
            "dimension",
            vec![
                ("x1", decimal(d.from.x_nm.get())),
                ("y1", decimal(d.from.y_nm.get())),
                ("x2", decimal(d.to.x_nm.get())),
                ("y2", decimal(d.to.y_nm.get())),
                ("x3", decimal(through.x_nm.get())),
                ("y3", decimal(through.y_nm.get())),
                ("textsize", decimal(d.text_height.get())),
                ("textratio", ratio.to_string()),
                ("layer", layer.to_string()),
                ("dtype", dtype.to_owned()),
            ],
            Vec::new(),
        ));
    }

    let layers: Vec<Element> = used
        .iter()
        .map(|n| {
            el(
                "layer",
                vec![
                    ("number", n.to_string()),
                    ("name", name_of(*n)),
                    ("color", "1".to_owned()),
                    ("fill", "1".to_owned()),
                    ("visible", "yes".to_owned()),
                    ("active", "yes".to_owned()),
                ],
                Vec::new(),
            )
        })
        .collect();
    let board_element = el(
        "board",
        Vec::new(),
        vec![
            el("plain", Vec::new(), plain),
            el("libraries", Vec::new(), vec![library]),
            el("attributes", Vec::new(), Vec::new()),
            el("variantdefs", Vec::new(), Vec::new()),
            el(
                "classes",
                Vec::new(),
                vec![el(
                    "class",
                    vec![
                        ("number", "0".to_owned()),
                        ("name", "default".to_owned()),
                        ("width", "0".to_owned()),
                        ("drill", "0".to_owned()),
                    ],
                    Vec::new(),
                )],
            ),
            el("elements", Vec::new(), elements),
            el("signals", Vec::new(), signals),
        ],
    );
    let root = el(
        "eagle",
        vec![("version", VERSION.to_owned())],
        vec![el(
            "drawing",
            Vec::new(),
            vec![
                el("settings", Vec::new(), Vec::new()),
                el("layers", Vec::new(), layers),
                board_element,
            ],
        )],
    );
    Written {
        text: write_document(&root),
        diagnostics,
    }
}
