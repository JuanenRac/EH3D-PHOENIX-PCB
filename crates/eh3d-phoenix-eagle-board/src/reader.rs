//! Reading an EAGLE XML board file into a board.
//!
//! Only what the model holds is read: layers, the board outline, packages with pads, elements,
//! signals with contacts, wires, vias and polygons, the wires drawn on silkscreen layers and the
//! parallel, horizontal and vertical dimensions.
//! Everything else is counted by element name in a `PHOENIX-EAGLE-022` note and not interpreted.

use std::collections::BTreeMap;

use eh3d_diagnostic::{Diagnostic, Severity};
use eh3d_phoenix_board::connectivity::point_in_polygon;
use eh3d_phoenix_board::{
    Board, Component, Dimension, DimensionKind, DrillSlot, Footprint, Id, Layer, LayerKind, Net,
    Pad, PadNet, PadShape, Segment, Side, SilkItem, Track, Via, Zone,
};
use eh3d_phoenix_eagle::xml::{parse, Element, Limits};
use eh3d_phoenix_model::{Nm, Point, Udeg};

use crate::codes::{self, ITEM_SIMPLIFIED, NOT_READ, UNREADABLE};
use crate::layers::meaning;
use crate::limits::EagleLimits;
use crate::restring::{long_elongation, Restring};
use crate::writer::LIBRARY;
use crate::{parse_nm, parse_udeg};

/// A board read from a file and what was not read.
#[derive(Debug, Clone)]
pub struct ReadBoard {
    /// The board. Its name is empty: the file does not carry one.
    pub board: Board,
    /// Parts not read and shapes read in a simpler form.
    pub diagnostics: Vec<Diagnostic>,
}

pub(crate) fn nm(e: &Element, key: &str) -> Option<Nm> {
    parse_nm(e.attr(key)?)
}

pub(crate) fn point(e: &Element, kx: &str, ky: &str) -> Option<Point> {
    Some(Point {
        x_nm: nm(e, kx)?,
        y_nm: nm(e, ky)?,
    })
}

/// The rotation of an element or pad (`R90`, `MR45.5`) and whether it is mirrored.
pub(crate) fn rotation(e: &Element) -> (Udeg, bool) {
    let Some(text) = e.attr("rot") else {
        return (Udeg::ZERO, false);
    };
    let mut rest = text.trim();
    let mut mirrored = false;
    if let Some(r) = rest.strip_prefix('S') {
        rest = r;
    }
    if let Some(r) = rest.strip_prefix('M') {
        mirrored = true;
        rest = r;
    }
    let rest = rest.strip_prefix('R').unwrap_or(rest);
    (parse_udeg(rest).unwrap_or(Udeg::ZERO), mirrored)
}

/// Counts an element that is not read.
pub(crate) fn note(name: &str, notes: &mut BTreeMap<String, usize>) {
    *notes.entry(name.to_owned()).or_insert(0) += 1;
}

struct Wire {
    layer: u32,
    width: Nm,
    segment: Segment,
}

fn wire_of(e: &Element) -> Option<Wire> {
    let start = point(e, "x1", "y1")?;
    let end = point(e, "x2", "y2")?;
    let segment = match e.attr("curve").and_then(parse_udeg) {
        Some(sweep) if sweep.get() != 0 => Segment::Arc { start, end, sweep },
        _ => Segment::Line { start, end },
    };
    Some(Wire {
        layer: e.attr("layer")?.trim().parse().ok()?,
        width: nm(e, "width")?,
        segment,
    })
}

/// Joins wires that follow each other on one layer with one width, end to start, into runs.
fn runs(wires: Vec<Wire>) -> Vec<(u32, Nm, Vec<Segment>)> {
    let mut out: Vec<(u32, Nm, Vec<Segment>)> = Vec::new();
    for w in wires {
        if let Some((layer, width, path)) = out.last_mut() {
            if *layer == w.layer
                && *width == w.width
                && path.last().map(Segment::end) == Some(w.segment.start())
            {
                path.push(w.segment);
                continue;
            }
        }
        out.push((w.layer, w.width, vec![w.segment]));
    }
    out
}

/// The textsize of a dimension that does not give one, in nanometres (the default of EAGLE).
const DEFAULT_DIMENSION_TEXT_NM: i64 = 1_778_000;

/// Reads a `dimension` element of the plain drawing: the kinds `parallel` (also when `dtype` is
/// left out), `horizontal`, `vertical`, `radius`, `diameter` and `angle`, on a documentation layer or on the layers 47 to 50
/// (measures, document, reference, dxf), which become documentation layers of the board when a
/// dimension is on them. Returns false when the element is not read (another kind, a layer that is
/// not for documentation, a value that is missing or points that measure nothing).
fn read_dimension(
    item: &Element,
    drawing: &Element,
    board: &mut Board,
    layer_ids: &mut BTreeMap<u32, Id>,
    new_id: &mut dyn FnMut() -> Id,
) -> bool {
    let kind = match item.attr("dtype").unwrap_or("parallel") {
        "parallel" => DimensionKind::Aligned,
        "horizontal" => DimensionKind::Horizontal,
        "vertical" => DimensionKind::Vertical,
        "radius" => DimensionKind::Radius,
        "diameter" => DimensionKind::Diameter,
        "angle" => DimensionKind::Angle,
        _ => return false,
    };
    let Some(number) = item
        .attr("layer")
        .and_then(|n| n.trim().parse::<u32>().ok())
    else {
        return false;
    };
    let (Some(from), Some(to), Some(through)) = (
        point(item, "x1", "y1"),
        point(item, "x2", "y2"),
        point(item, "x3", "y3"),
    ) else {
        return false;
    };
    let text_height = nm(item, "textsize")
        .filter(|h| h.get() > 0)
        .or_else(|| Nm::new(DEFAULT_DIMENSION_TEXT_NM).ok());
    let ratio = item
        .attr("textratio")
        .and_then(|r| r.trim().parse::<i64>().ok())
        .filter(|r| *r > 0)
        .unwrap_or(8);
    // an angle has its vertex, a point of each ray and no more: the arc is as far from the vertex
    // as the shorter ray; the other kinds find their offset from the point the line passes through
    let (third, offset) = if kind == DimensionKind::Angle {
        (Some(through), Dimension::shortest_ray(from, to, through))
    } else {
        (None, Dimension::offset_through(kind, from, to, through))
    };
    let (Some(text_height), Some(offset)) = (text_height, offset) else {
        return false;
    };
    let Ok(stroke) = Nm::new((text_height.get() / 100).saturating_mul(ratio).max(1)) else {
        return false;
    };
    let layer = match layer_ids.get(&number) {
        Some(id) => {
            if board.layers.get(id).map(|l| l.kind) != Some(LayerKind::Documentation) {
                return false;
            }
            *id
        }
        None if (47..=50).contains(&number) => {
            let name = drawing
                .child("layers")
                .and_then(|l| {
                    l.children_named("layer").find(|e| {
                        e.attr("number").and_then(|n| n.trim().parse::<u32>().ok()) == Some(number)
                    })
                })
                .and_then(|e| e.attr("name"))
                .unwrap_or("Measures")
                .to_owned();
            let id = new_id();
            board.layers.insert(
                id,
                Layer {
                    name,
                    kind: LayerKind::Documentation,
                    side: None,
                },
            );
            layer_ids.insert(number, id);
            id
        }
        None => return false,
    };
    let dimension = Dimension {
        layer,
        kind,
        from,
        to,
        third,
        offset,
        text_height,
        stroke,
    };
    if dimension.measures_nothing() {
        return false;
    }
    board.dimensions.insert(new_id(), dimension);
    true
}

/// Reads an EAGLE XML board file. The new objects get their ids from `new_id`. The limits are the
/// default ones, see [`EagleLimits`].
pub fn read_board(text: &str, new_id: &mut dyn FnMut() -> Id) -> Result<ReadBoard, Diagnostic> {
    read_board_with_limits(text, new_id, &EagleLimits::default())
}

/// Like [`read_board`] with the limits given.
pub fn read_board_with_limits(
    text: &str,
    new_id: &mut dyn FnMut() -> Id,
    limits: &EagleLimits,
) -> Result<ReadBoard, Diagnostic> {
    let unreadable = |why: &str| codes::diagnostic(UNREADABLE, Severity::Error, why);
    let root = parse(text, &Limits::default()).map_err(|e| unreadable(&e.to_string()))?;
    if root.name != "eagle" {
        return Err(unreadable("the root element is not eagle"));
    }
    let board_element = root
        .child("drawing")
        .and_then(|d| d.child("board"))
        .ok_or_else(|| unreadable("there is no board in the drawing"))?;
    let drawing = root.child("drawing").expect("checked above");

    let pad_ring = Restring::of(
        board_element,
        ["rvPadTop", "rlMinPadTop", "rlMaxPadTop"],
        10.0,
    );
    let via_ring = Restring::of(
        board_element,
        ["rvViaOuter", "rlMinViaOuter", "rlMaxViaOuter"],
        8.0,
    );
    let mut board = Board::default();
    let mut notes: BTreeMap<String, usize> = BTreeMap::new();
    let mut diagnostics = Vec::new();

    // layers
    let mut layer_ids: BTreeMap<u32, Id> = BTreeMap::new();
    if let Some(layers) = drawing.child("layers") {
        for l in layers.children_named("layer") {
            let Some(number) = l.attr("number").and_then(|n| n.trim().parse::<u32>().ok()) else {
                note("layer", &mut notes);
                continue;
            };
            if matches!(number, 41 | 42) {
                // the restrict layers are read from the areas drawn on them
                continue;
            }
            let Some((kind, side)) = meaning(number) else {
                note("layer", &mut notes);
                continue;
            };
            let id = new_id();
            board.layers.insert(
                id,
                Layer {
                    name: l.attr("name").unwrap_or("").to_owned(),
                    kind,
                    side,
                },
            );
            layer_ids.insert(number, id);
        }
    }
    board.copper_stack = layer_ids
        .iter()
        .filter(|(n, _)| (1..=16).contains(*n))
        .map(|(_, id)| *id)
        .collect();
    let copper_ids = board.copper_stack.clone();

    let elongation = long_elongation(board_element);

    // packages
    let mut footprints: BTreeMap<(String, String), Id> = BTreeMap::new();
    if let Some(libraries) = board_element.child("libraries") {
        for library in libraries.children_named("library") {
            let lib_name = library.attr("name").unwrap_or("").to_owned();
            let Some(packages) = library.child("packages") else {
                continue;
            };
            for package in packages.children_named("package") {
                let mut pads = BTreeMap::new();
                for item in &package.children {
                    let number = item.attr("name").unwrap_or("").to_owned();
                    let (rot, _) = rotation(item);
                    let Some(at) = point(item, "x", "y") else {
                        note(&item.name, &mut notes);
                        continue;
                    };
                    match item.name.as_str() {
                        "pad" => {
                            let sizes = nm(item, "drill").and_then(|drill| {
                                Some((drill, pad_ring.diameter(nm(item, "diameter"), drill)?))
                            });
                            let Some((drill, d)) = sizes else {
                                note("pad", &mut notes);
                                continue;
                            };
                            let mut slot = None;
                            let shape = match item.attr("shape").unwrap_or("round") {
                                "square" => PadShape::Rect {
                                    width: d,
                                    height: d,
                                },
                                "long" => {
                                    let long = d
                                        .get()
                                        .checked_mul(100 + elongation)
                                        .and_then(|v| Nm::new(v / 100).ok());
                                    let Some(width) = long else {
                                        note("pad", &mut notes);
                                        continue;
                                    };
                                    // the copper is long, the hole stays round
                                    slot = Some(DrillSlot {
                                        length: drill,
                                        upright: false,
                                    });
                                    PadShape::Oblong { width, height: d }
                                }
                                other => {
                                    if other != "round" {
                                        diagnostics.push(codes::diagnostic(
                                            ITEM_SIMPLIFIED,
                                            Severity::Info,
                                            &format!(
                                                "pad {number}: the shape {other} is read as round"
                                            ),
                                        ));
                                    }
                                    PadShape::Circle { diameter: d }
                                }
                            };
                            pads.insert(
                                new_id(),
                                Pad {
                                    number,
                                    shape,
                                    at,
                                    rotation: rot,
                                    drill: Some(drill),
                                    layers: copper_ids.clone(),
                                    roundness: 0,
                                    plated: true,
                                    slot,
                                },
                            );
                        }
                        "smd" => {
                            let (Some(dx), Some(dy)) = (nm(item, "dx"), nm(item, "dy")) else {
                                note("smd", &mut notes);
                                continue;
                            };
                            let roundness = item.attr("roundness").unwrap_or("0").trim();
                            let mut corner_roundness: u16 = 0;
                            let shape = match roundness {
                                "0" => PadShape::Rect {
                                    width: dx,
                                    height: dy,
                                },
                                "100" if dx == dy => PadShape::Circle { diameter: dx },
                                "100" => PadShape::Oblong {
                                    width: dx,
                                    height: dy,
                                },
                                other => {
                                    if let Some(per_mille) = other
                                        .parse::<u16>()
                                        .ok()
                                        .filter(|p| (1..100).contains(p))
                                        .map(|p| p * 10)
                                    {
                                        corner_roundness = per_mille;
                                    } else {
                                        diagnostics.push(codes::diagnostic(
                                            ITEM_SIMPLIFIED,
                                            Severity::Info,
                                            &format!("pad {number}: the roundness {other} is read as a rectangle"),
                                        ));
                                    }
                                    PadShape::Rect {
                                        width: dx,
                                        height: dy,
                                    }
                                }
                            };
                            let layers = item
                                .attr("layer")
                                .and_then(|n| n.trim().parse::<u32>().ok())
                                .and_then(|n| layer_ids.get(&n))
                                .map(|id| vec![*id])
                                .unwrap_or_default();
                            pads.insert(
                                new_id(),
                                Pad {
                                    number,
                                    shape,
                                    at,
                                    rotation: rot,
                                    drill: None,
                                    layers,
                                    roundness: corner_roundness,
                                    plated: true,
                                    slot: None,
                                },
                            );
                        }
                        "hole" => {
                            // a hole of the package that is not plated: no copper, no pad number
                            let Some(drill) = nm(item, "drill") else {
                                note("hole", &mut notes);
                                continue;
                            };
                            pads.insert(
                                new_id(),
                                Pad {
                                    number: String::new(),
                                    shape: PadShape::Circle { diameter: drill },
                                    at,
                                    rotation: rot,
                                    drill: Some(drill),
                                    layers: Vec::new(),
                                    roundness: 0,
                                    plated: false,
                                    slot: None,
                                },
                            );
                        }
                        other => note(other, &mut notes),
                    }
                }
                let id = new_id();
                let name = package.attr("name").unwrap_or("").to_owned();
                board.footprints.insert(
                    id,
                    Footprint {
                        name: name.clone(),
                        pads,
                    },
                );
                footprints.entry((lib_name.clone(), name)).or_insert(id);
            }
        }
    }

    // elements
    let mut components: BTreeMap<String, Id> = BTreeMap::new();
    if let Some(elements) = board_element.child("elements") {
        for e in elements.children_named("element") {
            let key = (
                e.attr("library").unwrap_or(LIBRARY).to_owned(),
                e.attr("package").unwrap_or("").to_owned(),
            );
            let (Some(footprint), Some(at), Some(refdes)) =
                (footprints.get(&key), point(e, "x", "y"), e.attr("name"))
            else {
                note("element", &mut notes);
                continue;
            };
            let (rot, mirrored) = rotation(e);
            let id = new_id();
            board.components.insert(
                id,
                Component {
                    refdes: refdes.to_owned(),
                    value: e.attr("value").unwrap_or("").to_owned(),
                    symbol: None,
                    footprint: *footprint,
                    at,
                    rotation: rot,
                    side: if mirrored { Side::Bottom } else { Side::Top },
                },
            );
            components.insert(refdes.to_owned(), id);
        }
    }

    // signals
    if let Some(signals) = board_element.child("signals") {
        for signal in signals.children_named("signal") {
            let net = new_id();
            board.nets.insert(
                net,
                Net {
                    name: signal.attr("name").unwrap_or("").to_owned(),
                },
            );
            let mut wires = Vec::new();
            for item in &signal.children {
                match item.name.as_str() {
                    "contactref" => {
                        let found =
                            components
                                .get(item.attr("element").unwrap_or(""))
                                .and_then(|cid| {
                                    let c = &board.components[cid];
                                    let wanted = item.attr("pad")?;
                                    let (pid, _) = board.footprints[&c.footprint]
                                        .pads
                                        .iter()
                                        .find(|(_, p)| p.number == wanted)?;
                                    Some((*cid, *pid))
                                });
                        match found {
                            Some((component, pad)) => board.pad_nets.push(PadNet {
                                component,
                                pad,
                                net,
                            }),
                            None => note("contactref", &mut notes),
                        }
                    }
                    "wire" => match wire_of(item) {
                        Some(w) => wires.push(w),
                        None => note("wire", &mut notes),
                    },
                    "via" => {
                        let ends = item.attr("extent").and_then(|x| {
                            let (a, b) = x.split_once('-')?;
                            Some((
                                *layer_ids.get(&a.trim().parse::<u32>().ok()?)?,
                                *layer_ids.get(&b.trim().parse::<u32>().ok()?)?,
                            ))
                        });
                        let drill = nm(item, "drill");
                        let diameter =
                            drill.and_then(|d| via_ring.diameter(nm(item, "diameter"), d));
                        match (point(item, "x", "y"), ends, drill, diameter) {
                            (
                                Some(at),
                                Some((from_layer, to_layer)),
                                Some(drill),
                                Some(diameter),
                            ) => {
                                board.vias.insert(
                                    new_id(),
                                    Via {
                                        net,
                                        at,
                                        drill,
                                        diameter,
                                        from_layer,
                                        to_layer,
                                    },
                                );
                            }
                            _ => note("via", &mut notes),
                        }
                    }
                    "polygon" => {
                        let layer = item
                            .attr("layer")
                            .and_then(|n| n.trim().parse::<u32>().ok())
                            .and_then(|n| layer_ids.get(&n));
                        let outline: Option<Vec<Point>> = item
                            .children_named("vertex")
                            .map(|v| point(v, "x", "y"))
                            .collect();
                        match (layer, outline) {
                            (Some(layer), Some(outline)) => {
                                board.zones.insert(
                                    new_id(),
                                    Zone {
                                        net,
                                        layer: *layer,
                                        outline,
                                        clearance: nm(item, "isolate").unwrap_or(Nm::ZERO),
                                        cutouts: Vec::new(),
                                    },
                                );
                            }
                            _ => note("polygon", &mut notes),
                        }
                    }
                    other => note(other, &mut notes),
                }
            }
            for (layer, width, path) in runs(wires) {
                match layer_ids.get(&layer) {
                    Some(layer) => {
                        board.tracks.insert(
                            new_id(),
                            Track {
                                net,
                                layer: *layer,
                                width,
                                path,
                            },
                        );
                    }
                    None => note("wire", &mut notes),
                }
            }
        }
    }
    board.pad_nets.sort_by_key(|p| p.pad_ref());

    // the plain drawing: the outline and the silkscreen
    if let Some(plain) = board_element.child("plain") {
        let mut outline_wires = Vec::new();
        let mut silk_wires = Vec::new();
        let mut restricts: Vec<(u32, Vec<Point>)> = Vec::new();
        for item in &plain.children {
            let restrict = item
                .attr("layer")
                .and_then(|n| n.trim().parse::<u32>().ok())
                .filter(|n| matches!(n, 41 | 42));
            if let (true, Some(number)) = (item.name == "polygon", restrict) {
                let ring: Option<Vec<Point>> = item
                    .children_named("vertex")
                    .map(|v| point(v, "x", "y"))
                    .collect();
                match ring.filter(|r| r.len() >= 3) {
                    Some(ring) => restricts.push((number, ring)),
                    None => note("polygon", &mut notes),
                }
                continue;
            }
            if item.name == "dimension" {
                if !read_dimension(item, drawing, &mut board, &mut layer_ids, &mut *new_id) {
                    note("dimension", &mut notes);
                }
                continue;
            }
            if item.name != "wire" {
                note(&item.name, &mut notes);
                continue;
            }
            match wire_of(item) {
                Some(w) if w.layer == 20 => outline_wires.push(w),
                Some(w) if meaning(w.layer).is_some_and(|(k, _)| k == LayerKind::Silkscreen) => {
                    silk_wires.push(w)
                }
                _ => note("wire", &mut notes),
            }
        }
        // a restrict area inside a pour of its layer is a cutout of that pour
        let mut restrict_budget = limits.max_restrict_checks;
        for (number, ring) in restricts {
            let target = layer_ids.get(&if number == 41 { 1 } else { 16 }).copied();
            let mut attached = false;
            for zone in board.zones.values_mut() {
                if Some(zone.layer) != target {
                    continue;
                }
                let cost = (ring.len() as u64).saturating_mul(zone.outline.len() as u64);
                if cost > restrict_budget {
                    restrict_budget = 0;
                    note("polygon (over max_restrict_checks)", &mut notes);
                    continue;
                }
                restrict_budget -= cost;
                let inside = ring.iter().all(|p| point_in_polygon(*p, &zone.outline));
                if inside {
                    zone.cutouts.push(ring.clone());
                    attached = true;
                }
            }
            if !attached {
                note("polygon", &mut notes);
            }
        }
        // the wires of the outline layer that follow each other and close are one ring; the
        // largest ring is the outline and the rings inside it are openings of the board
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut current: Vec<usize> = Vec::new();
        for (i, wire) in outline_wires.iter().enumerate() {
            if let Some(&last) = current.last() {
                if outline_wires[last].segment.end() != wire.segment.start() {
                    groups.push(std::mem::take(&mut current));
                }
            }
            current.push(i);
            if wire.segment.end() == outline_wires[current[0]].segment.start() {
                groups.push(std::mem::take(&mut current));
            }
        }
        if !current.is_empty() {
            groups.push(current);
        }
        let mut rings: Vec<Vec<Point>> = Vec::new();
        for group in &groups {
            let closed = group
                .iter()
                .all(|&i| matches!(outline_wires[i].segment, Segment::Line { .. }))
                && outline_wires[group[group.len() - 1]].segment.end()
                    == outline_wires[group[0]].segment.start();
            if closed {
                rings.push(
                    group
                        .iter()
                        .map(|&i| outline_wires[i].segment.start())
                        .collect(),
                );
            } else {
                for _ in group {
                    note("wire", &mut notes);
                }
            }
        }
        let doubled_area = |ring: &[Point]| -> i128 {
            let mut sum: i128 = 0;
            for (i, a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                sum += i128::from(a.x_nm.get()) * i128::from(b.y_nm.get())
                    - i128::from(b.x_nm.get()) * i128::from(a.y_nm.get());
            }
            sum.abs()
        };
        if let Some(largest) =
            (0..rings.len()).max_by_key(|&i| (doubled_area(&rings[i]), usize::MAX - i))
        {
            let outline = rings.remove(largest);
            let mut tested = 1usize;
            for ring in rings {
                if tested >= limits.max_outline_rings {
                    note("outline ring (over max_outline_rings)", &mut notes);
                    continue;
                }
                tested += 1;
                if ring.len() >= 3 && ring.iter().all(|p| point_in_polygon(*p, &outline)) {
                    board.outline_cutouts.push(ring);
                } else {
                    for _ in &ring {
                        note("wire", &mut notes);
                    }
                }
            }
            board.outline = outline;
        }
        for (layer, width, path) in runs(silk_wires) {
            if let Some(layer) = layer_ids.get(&layer) {
                board.silkscreen.insert(
                    new_id(),
                    SilkItem::Stroke {
                        layer: *layer,
                        width,
                        path,
                    },
                );
            }
        }
    }

    for (name, count) in &notes {
        diagnostics.push(codes::diagnostic(
            NOT_READ,
            Severity::Info,
            &format!("{count} {name} element(s)"),
        ));
    }
    Ok(ReadBoard { board, diagnostics })
}
