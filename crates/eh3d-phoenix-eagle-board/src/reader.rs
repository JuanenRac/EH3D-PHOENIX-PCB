// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/src/reader.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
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
    arc_chords, pours_in_conflict, ArcSettings, Board, Component, Dimension, DimensionKind,
    DrillSlot, Footprint, Id, Layer, LayerKind, Net, Pad, PadCopper, PadForm, PadMargins, PadNet,
    PadShape, Segment, Side, SilkItem, Track, Via, Zone,
};
use eh3d_phoenix_eagle::xml::{parse, Element};
use eh3d_phoenix_model::{Nm, Point, Udeg};

use crate::codes::{self, ITEM_SIMPLIFIED, NOT_READ, UNREADABLE};
use crate::design::{DesignRules, Form};
use crate::layers::meaning;
use crate::limits::EagleLimits;
use crate::outline;
use crate::restring::{long_elongation, Restring};
use crate::silk_text;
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

/// The rotation of an element or pad (`R90`, `MR45.5`) and whether it is mirrored. EAGLE turns a
/// mirrored object and then mirrors it; the model mirrors and then turns, so the angle of a
/// mirrored one is given with the other sign.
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
    let angle = parse_udeg(rest).unwrap_or(Udeg::ZERO);
    match Udeg::new(-angle.get()) {
        Ok(back) if mirrored => (back.normalised(), mirrored),
        _ => (angle, mirrored),
    }
}

/// Looks at every turn and curve under `e`. A turn that cannot be read is returned: the part
/// or the pad would be placed as if it had none. A curve that cannot be read is counted: its
/// wire is read as a straight line.
fn unreadable_turn(e: &Element, tally: &mut Tally) -> Option<String> {
    if let Some(text) = e.attr("rot") {
        let rest = text.trim();
        let rest = rest.strip_prefix('S').unwrap_or(rest);
        let rest = rest.strip_prefix('M').unwrap_or(rest);
        if parse_udeg(rest.strip_prefix('R').unwrap_or(rest)).is_none() {
            let turn: String = text.chars().take(20).collect();
            let owner: String = e.attr("name").unwrap_or("").chars().take(40).collect();
            return Some(format!(
                "the turn `{turn}` of the {} `{owner}` cannot be read",
                e.name
            ));
        }
    }
    if e.attr("curve").is_some_and(|c| parse_udeg(c).is_none()) {
        warn(tally, CURVE_UNREAD);
    }
    e.children.iter().find_map(|c| unreadable_turn(c, tally))
}

/// The copper layers of the board: those of the layer setup of the design rules or, without one,
/// those that are not switched off; plus, with a warning, any other that signals draw on.
fn copper_in_use(
    drawing: &Element,
    board_element: &Element,
    rules: DesignRules,
    diagnostics: &mut Vec<Diagnostic>,
) -> std::collections::BTreeSet<u32> {
    let number = |e: &Element, key: &str| {
        e.attr(key)
            .and_then(|n| n.trim().parse::<u32>().ok())
            .filter(|n| (1..=16).contains(n))
    };
    // `(1*16)`, `[2:1+(2*15)+16:15]`: every number names a copper layer
    let mut used: std::collections::BTreeSet<u32> = rules
        .value("layerSetup")
        .unwrap_or("")
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .filter(|n| (1..=16).contains(n))
        .collect();
    if used.is_empty() {
        used = drawing
            .child("layers")
            .into_iter()
            .flat_map(|l| l.children_named("layer"))
            .filter(|l| l.attr("active") != Some("no"))
            .filter_map(|l| number(l, "number"))
            .collect();
    }
    let drawn: std::collections::BTreeSet<u32> = board_element
        .child("signals")
        .into_iter()
        .flat_map(|s| s.children_named("signal"))
        .flat_map(|s| s.children.iter())
        .filter(|item| matches!(item.name.as_str(), "wire" | "polygon"))
        .filter_map(|item| number(item, "layer"))
        .collect();
    for layer in drawn {
        if used.insert(layer) {
            diagnostics.push(codes::diagnostic(
                NOT_READ,
                Severity::Warning,
                &format!(
                    "layer {layer} is not in the layer setup but has copper on it: it is kept"
                ),
            ));
        }
    }
    used
}

/// Counts an element that is not read.
pub(crate) fn note(name: &str, notes: &mut BTreeMap<String, usize>) {
    *notes.entry(name.to_owned()).or_insert(0) += 1;
}

/// Whether what is not read can take a connection or copper away from the board.
fn electrical(name: &str) -> bool {
    ["contactref", "via", "polygon", "pad", "smd", "element"]
        .iter()
        .any(|kind| name.split(' ').next() == Some(*kind))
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

/// What was read in another way than the file says it, by message: whether it is a warning and
/// how often it happened.
type Tally = BTreeMap<&'static str, (bool, usize)>;

fn warn(tally: &mut Tally, message: &'static str) {
    tally.entry(message).or_insert((true, 0)).1 += 1;
}

fn inform(tally: &mut Tally, message: &'static str) {
    tally.entry(message).or_insert((false, 0)).1 += 1;
}

const CURVE_UNREAD: &str = "curve(s) that cannot be read: the wire is read as a straight line";
const SMD_NO_LAYER: &str = "surface pad(s) on a layer that is not one of the layers read: the pad \
     is left without copper";
const SIDES_DIFFER: &str = "pad(s) whose shape differs between the top and the bottom side by the \
     design rules (psTop, psBottom): the smaller shape is read on both sides";
const RING_DIFFERS: &str = "pad(s) whose ring differs between the top and the bottom side by the \
     design rules: the smaller one is read on both sides";
const INNER_SHAPE: &str = "square or long pad(s) keep their outer shape inside the board";
const SOLID_PAD: &str = "pad(s) that join pours without a thermal relief (thermals=\"no\"): the \
     files make the relief that the export profile asks for";
const SMD_ROUNDING: &str = "surface pad(s): the rounding of the design rules (srRoundness, \
     srMinRoundness) is not applied, the corners of the package are read and can have more copper";
const HATCH_LEFT_OUT: &str = "hatched pour(s) left out, solid copper would fill the gaps of the \
     hatch (hatched_pours_solid)";
const HATCH_SOLID: &str = "hatched pour(s) read as solid copper (hatched_pours_solid)";
const NO_ISOLATE: &str = "pour(s) with no isolate value in a file without design rules keep no \
     distance to other copper";
const PEN_WIDTH: &str = "pour(s) read without the half width of their pen around the outline";
const ORPHANS: &str = "pour(s) whose pieces that connect to nothing EAGLE removes (orphans): the \
     files can keep them";
const CUTOUT_NOT_APPLIED: &str = "restrict area(s) or cutout(s) not applied: the pours can have \
     copper where the file has none";
const COPPER_DRAWINGS: &str = "drawing(s) on copper, stop or cream layers outside the signals are \
     not in the fabrication files";
const NOT_FITTED: &str = "part(s) or variant(s) marked as not to be fitted (populate=\"no\"): the \
     placement files and the bill of materials still list the part";
const VIA_SHAPE: &str = "square or octagon via(s) read as round";
const VIA_STOP: &str = "via(s) that EAGLE opens in the solder mask are covered in the files";
const POURS_JOINED: &str =
    "pair(s) of pours of different signals with the same rank lie over each other: EAGLE takes \
     one out of the other, the files do not and their copper would be joined, so the export of \
     the copper layer stops until the ranks differ";
const OUTLINE_JOINED: &str = "end(s) of the outline moved to close it (outline_join_tolerance_nm)";

const BOARD_HOLE: &str = "hole(s) of the board read as parts EAGLEH<n> with one hole that is not \
     plated: the bill of materials and the placement leave them out";
const POUR_AT_EDGE: &str = "pour(s) reach nearer the board edge than the design rules \
     (mdCopperDimension) say: set gerber.zone_edge_clearance_nm in the export profile";

/// Counts the drawings of a package or of the plain drawing that are on a layer the fabrication
/// files are made of and that no part of the reader takes.
fn count_drawing(item: &Element, tally: &mut Tally) {
    let layer = item
        .attr("layer")
        .and_then(|n| n.trim().parse::<u32>().ok());
    match layer {
        Some(1..=16 | 29..=32) => warn(tally, COPPER_DRAWINGS),
        Some(41 | 42) => warn(tally, CUTOUT_NOT_APPLIED),
        _ => {}
    }
}

/// The corners of the polygon drawn by the vertices of `item`; an edge with a `curve` is cut into
/// the chords of its arc.
fn ring_of(item: &Element) -> Option<Vec<Point>> {
    let corners: Vec<(Point, Option<Udeg>)> = item
        .children_named("vertex")
        .map(|v| {
            let curve = v
                .attr("curve")
                .and_then(parse_udeg)
                .filter(|c| c.get() != 0);
            Some((point(v, "x", "y")?, curve))
        })
        .collect::<Option<_>>()?;
    let mut ring = Vec::with_capacity(corners.len());
    for (i, (from, curve)) in corners.iter().enumerate() {
        ring.push(*from);
        let to = corners[(i + 1) % corners.len()].0;
        let chords = curve.and_then(|sweep| arc_chords(*from, to, sweep, &ArcSettings::current()));
        if let Some((points, _)) = chords {
            let inner = points.len().saturating_sub(2);
            ring.extend(points.into_iter().skip(1).take(inner));
        }
    }
    Some(ring)
}

/// The corners of a `rectangle` that is not turned.
fn rectangle_ring(item: &Element) -> Option<Vec<Point>> {
    if rotation(item).0.get() != 0 {
        return None;
    }
    let (a, b) = (point(item, "x1", "y1")?, point(item, "x2", "y2")?);
    Some(vec![
        a,
        Point {
            x_nm: b.x_nm,
            y_nm: a.y_nm,
        },
        b,
        Point {
            x_nm: a.x_nm,
            y_nm: b.y_nm,
        },
    ])
}

/// The layers of the board by their EAGLE number that a mirrored part exchanges.
fn other_side(number: u32) -> u32 {
    match number {
        1..=16 => 17 - number,
        29 | 31 => number + 1,
        30 | 32 => number - 1,
        other => other,
    }
}

/// The pads of a package as they lie when the part is mirrored: every layer is exchanged with
/// the one of the other side. `None` when nothing changes (pads through the board only).
fn mirrored_pads(pads: &[(Id, Pad)], layer_ids: &BTreeMap<u32, Id>) -> Option<Vec<Pad>> {
    let mut changed = false;
    let out = pads
        .iter()
        .map(|(_, pad)| {
            let layers: Vec<Id> = pad
                .layers
                .iter()
                .map(|id| {
                    layer_ids
                        .iter()
                        .find(|(_, l)| *l == id)
                        .and_then(|(n, _)| layer_ids.get(&other_side(*n)))
                        .copied()
                        .unwrap_or(*id)
                })
                .collect();
            let mut pad = pad.clone();
            if layers.iter().any(|l| !pad.layers.contains(l)) {
                changed = true;
                pad.layers = layers;
            }
            pad
        })
        .collect();
    changed.then_some(out)
}

/// The distance from `p` to the nearest edge of `ring`, in nanometres.
fn distance_to_ring(p: Point, ring: &[Point]) -> f64 {
    let at = |q: Point| (q.x_nm.get() as f64, q.y_nm.get() as f64);
    let (px, py) = at(p);
    (0..ring.len())
        .map(|i| {
            let (ax, ay) = at(ring[i]);
            let (bx, by) = at(ring[(i + 1) % ring.len()]);
            let (dx, dy) = (bx - ax, by - ay);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 {
                (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (px - ax - t * dx).hypot(py - ay - t * dy)
        })
        .fold(f64::INFINITY, f64::min)
}

/// What a `pad` of a package is read as.
struct ThroughPad {
    shape: PadShape,
    copper: Option<PadCopper>,
    drill: Nm,
    slot: Option<DrillSlot>,
    layers: Vec<Id>,
    margins: PadMargins,
}

/// What the reader of a package needs of the board.
struct PadContext<'a> {
    rules: DesignRules<'a>,
    limits: &'a EagleLimits,
    ring_top: Restring,
    ring_bottom: Option<Restring>,
    elongation: i64,
    copper: &'a [Id],
    layer_ids: &'a BTreeMap<u32, Id>,
}

impl PadContext<'_> {
    /// The margin of the mask opening of a pad whose smaller side is `side`.
    fn mask_margin(&self, side: Nm) -> Option<Nm> {
        let frame = self.rules.stop_frame(side.get())?;
        let below = i64::try_from(self.limits.stop_frame_applied_below_nm).unwrap_or(i64::MAX);
        (frame < below).then(|| Nm::new(frame).ok()).flatten()
    }

    /// A `pad` of a package, `None` when it has no usable size.
    fn through_pad(
        &self,
        item: &Element,
        tally: &mut Tally,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<ThroughPad> {
        let number = item.attr("name").unwrap_or("");
        let drill = nm(item, "drill")?;
        let mut d = self.ring_top.diameter(nm(item, "diameter"), drill)?;
        if let Some(bottom) = self
            .ring_bottom
            .and_then(|r| r.diameter(nm(item, "diameter"), drill))
        {
            if bottom != d {
                inform(tally, RING_DIFFERS);
                d = d.min(bottom);
            }
        }
        let library = Form::of(item.attr("shape"));
        let first = item.attr("first") == Some("yes");
        let (top, bottom) = self.rules.pad_forms(library, first);
        if top != bottom {
            warn(tally, SIDES_DIFFER);
        }
        // the model has one shape for a pad: what both sides have is kept, and of a square, a
        // long pad, an octagon and a circle of one size the circle lies inside the others
        let form = if top == bottom { top } else { Form::Round };
        let mut slot = None;
        let copper = (form == Form::Octagon).then_some(PadCopper {
            form: Some(PadForm::Octagon),
            offset: None,
        });
        let shape = match form {
            Form::Square => PadShape::Rect {
                width: d,
                height: d,
            },
            Form::Long => {
                let width = d
                    .get()
                    .checked_mul(100 + self.elongation)
                    .and_then(|v| Nm::new(v / 100).ok())?;
                // the copper is long, the hole stays round
                slot = Some(DrillSlot {
                    length: drill,
                    upright: false,
                });
                PadShape::Oblong { width, height: d }
            }
            Form::Octagon => PadShape::Rect {
                width: d,
                height: d,
            },
            Form::Offset | Form::Round => {
                let named = match form {
                    Form::Offset => Some("offset"),
                    _ => item.attr("shape").filter(|s| {
                        !matches!(*s, "round" | "square" | "long" | "octagon" | "offset")
                    }),
                };
                if let Some(other) = named {
                    diagnostics.push(codes::diagnostic(
                        ITEM_SIMPLIFIED,
                        Severity::Info,
                        &format!("pad {number}: the shape {other} is read as round"),
                    ));
                }
                PadShape::Circle { diameter: d }
            }
        };
        if self.copper.len() > 2 && matches!(form, Form::Square | Form::Long) {
            inform(tally, INNER_SHAPE);
        }
        let mut layers = self.copper.to_vec();
        if item.attr("stop") != Some("no") {
            layers.extend([29, 30].iter().filter_map(|n| self.layer_ids.get(n)));
        }
        if item.attr("thermals") == Some("no") {
            inform(tally, SOLID_PAD);
        }
        let margins = PadMargins {
            mask: self.mask_margin(d),
            paste: None,
        };
        Some(ThroughPad {
            shape,
            drill,
            slot,
            layers,
            margins,
            copper,
        })
    }

    /// The layers and the margins of an `smd` of the size `dx` by `dy`.
    fn surface(&self, item: &Element, dx: Nm, dy: Nm, tally: &mut Tally) -> (Vec<Id>, PadMargins) {
        let number = item
            .attr("layer")
            .and_then(|n| n.trim().parse::<u32>().ok());
        let mut layers: Vec<Id> = number
            .and_then(|n| self.layer_ids.get(&n))
            .map(|id| vec![*id])
            .unwrap_or_default();
        if layers.is_empty() {
            warn(tally, SMD_NO_LAYER);
        }
        let (mask, paste) = match number {
            Some(1) => (Some(29), Some(31)),
            Some(16) => (Some(30), Some(32)),
            _ => (None, None),
        };
        let smaller = dx.min(dy);
        let frame = self.rules.cream_frame(smaller.get());
        if item.attr("stop") != Some("no") {
            layers.extend(mask.and_then(|n| self.layer_ids.get(&n)));
        }
        // a frame that takes the whole pad leaves no opening at all
        if item.attr("cream") != Some("no") && frame.saturating_mul(2) < smaller.get() {
            layers.extend(paste.and_then(|n| self.layer_ids.get(&n)));
        }
        if item.attr("thermals") == Some("no") {
            inform(tally, SOLID_PAD);
        }
        if self.rules.rounds_smds() {
            warn(tally, SMD_ROUNDING);
        }
        let margins = PadMargins {
            mask: self.mask_margin(smaller),
            paste: (frame > 0).then(|| Nm::new(-frame).ok()).flatten(),
        };
        (layers, margins)
    }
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
    let xml = limits.xml_limits();
    let root = parse(text, &xml).map_err(|e| unreadable(&e.to_string()))?;
    if root.name != "eagle" {
        return Err(unreadable("the root element is not eagle"));
    }
    let board_element = root
        .child("drawing")
        .and_then(|d| d.child("board"))
        .ok_or_else(|| unreadable("there is no board in the drawing"))?;
    let drawing = root.child("drawing").expect("checked above");

    let ring_top = Restring::of(
        board_element,
        ["rvPadTop", "rlMinPadTop", "rlMaxPadTop"],
        10.0,
    );
    let rules = DesignRules::of(board_element);
    let ring_bottom = rules.length("rlMinPadBottom").map(|_| {
        Restring::of(
            board_element,
            ["rvPadBottom", "rlMinPadBottom", "rlMaxPadBottom"],
            10.0,
        )
    });
    let mut tally = Tally::new();
    if let Some(why) = unreadable_turn(board_element, &mut tally) {
        return Err(unreadable(&why));
    }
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
    let used = copper_in_use(drawing, board_element, rules, &mut diagnostics);
    for number in 1..=16 {
        if !used.contains(&number) {
            if let Some(id) = layer_ids.remove(&number) {
                board.layers.remove(&id);
            }
        }
    }
    board.copper_stack = layer_ids
        .iter()
        .filter(|(n, _)| (1..=16).contains(*n))
        .map(|(_, id)| *id)
        .collect();
    let copper_ids = board.copper_stack.clone();

    // how each package is used: as in its library, mirrored, or both
    // managed libraries can repeat a name: their urn then tells them apart
    let mut names = std::collections::BTreeSet::new();
    let mut repeated = std::collections::BTreeSet::new();
    if let Some(libraries) = board_element.child("libraries") {
        for library in libraries.children_named("library") {
            let name = library.attr("name").unwrap_or("");
            if !names.insert(name) {
                repeated.insert(name);
            }
        }
    }
    let library_key = |name: &str, urn: Option<&str>| match urn {
        Some(urn) if repeated.contains(name) => format!("{name}\n{urn}"),
        _ => name.to_owned(),
    };
    let mut used: BTreeMap<(String, String), (bool, bool)> = BTreeMap::new();
    if let Some(elements) = board_element.child("elements") {
        for e in elements.children_named("element") {
            let key = (
                library_key(e.attr("library").unwrap_or(LIBRARY), e.attr("library_urn")),
                e.attr("package").unwrap_or("").to_owned(),
            );
            let entry = used.entry(key).or_default();
            if rotation(e).1 {
                entry.1 = true;
            } else {
                entry.0 = true;
            }
        }
    }
    let context = PadContext {
        rules,
        limits,
        ring_top,
        ring_bottom,
        elongation: long_elongation(board_element),
        copper: &copper_ids,
        layer_ids: &layer_ids,
    };

    // packages
    let mut footprints: BTreeMap<(String, String), Id> = BTreeMap::new();
    let mut mirrored_footprints: BTreeMap<(String, String), Id> = BTreeMap::new();
    if let Some(libraries) = board_element.child("libraries") {
        for library in libraries.children_named("library") {
            let lib_name = library_key(library.attr("name").unwrap_or(""), library.attr("urn"));
            let Some(packages) = library.child("packages") else {
                continue;
            };
            for package in packages.children_named("package") {
                let mut pads: Vec<(Id, Pad)> = Vec::new();
                for item in &package.children {
                    let number = item.attr("name").unwrap_or("").to_owned();
                    let (rot, _) = rotation(item);
                    let Some(at) = point(item, "x", "y") else {
                        count_drawing(item, &mut tally);
                        note(&item.name, &mut notes);
                        continue;
                    };
                    match item.name.as_str() {
                        "pad" => {
                            let Some(read) =
                                context.through_pad(item, &mut tally, &mut diagnostics)
                            else {
                                note("pad", &mut notes);
                                continue;
                            };
                            pads.push((
                                new_id(),
                                Pad {
                                    number,
                                    shape: read.shape,
                                    at,
                                    rotation: rot,
                                    drill: Some(read.drill),
                                    layers: read.layers,
                                    roundness: 0,
                                    plated: true,
                                    slot: read.slot,
                                    margins: read.margins,
                                    copper: read.copper,
                                },
                            ));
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
                            let (layers, margins) = context.surface(item, dx, dy, &mut tally);
                            pads.push((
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
                                    margins,
                                    copper: None,
                                },
                            ));
                        }
                        "hole" => {
                            // a hole of the package that is not plated: no copper, no pad number
                            let Some(drill) = nm(item, "drill") else {
                                note("hole", &mut notes);
                                continue;
                            };
                            pads.push((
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
                                    margins: Default::default(),
                                    copper: None,
                                },
                            ));
                        }
                        other => {
                            count_drawing(item, &mut tally);
                            note(other, &mut notes);
                        }
                    }
                }
                let name = package.attr("name").unwrap_or("").to_owned();
                let key = (lib_name.clone(), name.clone());
                let (plain_use, mirrored_use) = used.get(&key).copied().unwrap_or_default();
                let own_id = new_id();
                // a mirrored part lies on the other side: its package is read exchanged, as a
                // footprint of its own when the package is also used as it is
                let mirrored = mirrored_use
                    .then(|| mirrored_pads(&pads, &layer_ids))
                    .flatten();
                if let Some(mirrored) = mirrored {
                    if plain_use {
                        let id = new_id();
                        let pads = mirrored.into_iter().map(|p| (new_id(), p)).collect();
                        board.footprints.insert(
                            id,
                            Footprint {
                                name: name.clone(),
                                pads,
                            },
                        );
                        mirrored_footprints.entry(key.clone()).or_insert(id);
                    } else {
                        for (old, new) in pads.iter_mut().zip(mirrored) {
                            old.1 = new;
                        }
                    }
                }
                board.footprints.insert(
                    own_id,
                    Footprint {
                        name,
                        pads: pads.into_iter().collect(),
                    },
                );
                footprints.entry(key).or_insert(own_id);
            }
        }
    }

    // elements
    let mut components: BTreeMap<String, Id> = BTreeMap::new();
    if let Some(elements) = board_element.child("elements") {
        for e in elements.children_named("element") {
            let key = (
                library_key(e.attr("library").unwrap_or(LIBRARY), e.attr("library_urn")),
                e.attr("package").unwrap_or("").to_owned(),
            );
            let (Some(footprint), Some(at), Some(refdes)) =
                (footprints.get(&key), point(e, "x", "y"), e.attr("name"))
            else {
                note("element", &mut notes);
                continue;
            };
            let (rot, mirrored) = rotation(e);
            let footprint = mirrored_footprints
                .get(&key)
                .filter(|_| mirrored)
                .unwrap_or(footprint);
            let not_fitted = e.attr("populate") == Some("no")
                || e.children_named("variant")
                    .any(|v| v.attr("populate") == Some("no"));
            if not_fitted {
                warn(&mut tally, NOT_FITTED);
            }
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

    if limits.package_silk {
        silk_text::of_parts(board_element, &layer_ids, &library_key, &mut board, new_id);
    }

    // the cutouts drawn as pours, by layer
    let mut cutouts: Vec<(Id, Vec<Point>)> = Vec::new();
    let pour_clearance = rules.pour_clearance();
    let via_stop_limit = rules.length("mlViaStopLimit");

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
                            // with its names: a connection that is lost must be found by hand
                            None => note(
                                &format!(
                                    "contactref (net {}, part {}, pad {})",
                                    signal.attr("name").unwrap_or("?"),
                                    item.attr("element").unwrap_or("?"),
                                    item.attr("pad").unwrap_or("?")
                                ),
                                &mut notes,
                            ),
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
                                if item.attr("shape").is_some_and(|s| s != "round") {
                                    inform(&mut tally, VIA_SHAPE);
                                }
                                if item.attr("alwaysstop") == Some("yes")
                                    || via_stop_limit.is_some_and(|limit| drill.get() > limit)
                                {
                                    inform(&mut tally, VIA_STOP);
                                }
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
                        let (Some(layer), Some(outline)) = (layer, ring_of(item)) else {
                            note("polygon", &mut notes);
                            continue;
                        };
                        let pour = item.attr("pour").unwrap_or("solid");
                        if pour == "cutout" {
                            cutouts.push((*layer, outline));
                            continue;
                        }
                        if pour == "hatch" {
                            if !limits.hatched_pours_solid {
                                warn(&mut tally, HATCH_LEFT_OUT);
                                continue;
                            }
                            warn(&mut tally, HATCH_SOLID);
                        }
                        let isolate = nm(item, "isolate");
                        if isolate.is_none() && !rules.given() && pour_clearance == 0 {
                            warn(&mut tally, NO_ISOLATE);
                        }
                        // the larger of the isolate of the pour and the rules applies
                        let clearance = isolate.map_or(0, Nm::get).max(pour_clearance);
                        if nm(item, "width").is_some_and(|w| w.get() > 0) {
                            inform(&mut tally, PEN_WIDTH);
                        }
                        if item.attr("orphans") != Some("yes") {
                            inform(&mut tally, ORPHANS);
                        }
                        // rank 1 is the pour that is calculated first and keeps its copper; a
                        // pour of a higher rank keeps away from it. The model gives the higher
                        // priority to the pour that wins, so rank 1 is priority 0.
                        let rank = item
                            .attr("rank")
                            .and_then(|r| r.trim().parse::<i32>().ok())
                            .unwrap_or(1)
                            .clamp(1, 6);
                        let zone_id = new_id();
                        board.zones.insert(
                            zone_id,
                            Zone {
                                net,
                                layer: *layer,
                                outline,
                                clearance: Nm::new(clearance).unwrap_or(Nm::ZERO),
                                cutouts: Vec::new(),
                            },
                        );
                        board.set_zone_priority(zone_id, 1 - rank);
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
        let mut circles: Vec<outline::Ring> = Vec::new();
        let mut holes: Vec<(Point, Nm)> = Vec::new();
        for item in &plain.children {
            if item.name == "hole" {
                match (point(item, "x", "y"), nm(item, "drill")) {
                    (Some(at), Some(drill)) if drill.get() > 0 => holes.push((at, drill)),
                    _ => note("hole", &mut notes),
                }
                continue;
            }
            if item.name == "circle" && item.attr("layer").map(str::trim) == Some("20") {
                let ring = point(item, "x", "y")
                    .zip(nm(item, "radius"))
                    .and_then(|(at, r)| outline::circle(at, r));
                match ring {
                    Some(ring) => circles.push(ring),
                    None => note("circle", &mut notes),
                }
                continue;
            }
            let restrict = item
                .attr("layer")
                .and_then(|n| n.trim().parse::<u32>().ok())
                .filter(|n| matches!(n, 41 | 42));
            if let (true, Some(number)) = (item.name == "polygon", restrict) {
                match ring_of(item).filter(|r| r.len() >= 3) {
                    Some(ring) => restricts.push((number, ring)),
                    None => note("polygon", &mut notes),
                }
                continue;
            }
            if let (true, Some(number)) = (item.name == "rectangle", restrict) {
                if let Some(ring) = rectangle_ring(item) {
                    restricts.push((number, ring));
                    continue;
                }
            }
            let copper_layer = item
                .attr("layer")
                .and_then(|n| n.trim().parse::<u32>().ok())
                .filter(|n| (1..=16).contains(n))
                .and_then(|n| layer_ids.get(&n));
            if item.name == "polygon" && item.attr("pour") == Some("cutout") {
                if let (Some(layer), Some(ring)) = (copper_layer, ring_of(item)) {
                    cutouts.push((*layer, ring));
                    continue;
                }
            }
            if item.name == "dimension" {
                if !read_dimension(item, drawing, &mut board, &mut layer_ids, &mut *new_id) {
                    note("dimension", &mut notes);
                }
                continue;
            }
            if item.name == "text" {
                let layer = item
                    .attr("layer")
                    .and_then(|n| n.trim().parse::<u32>().ok())
                    // the names layers (25, 26) are printed with the placement layers
                    .and_then(|n| match n {
                        21 | 25 => layer_ids.get(&21),
                        22 | 26 => layer_ids.get(&22),
                        _ => None,
                    })
                    .copied();
                if let Some(layer) = layer {
                    let texts = silk_text::items(item, &item.text, layer);
                    if !texts.is_empty() {
                        for text in texts {
                            board.silkscreen.insert(new_id(), text);
                        }
                        continue;
                    }
                }
            }
            if item.name != "wire" {
                count_drawing(item, &mut tally);
                note(&item.name, &mut notes);
                continue;
            }
            match wire_of(item) {
                Some(w) if w.layer == 20 => outline_wires.push(w),
                Some(w) if meaning(w.layer).is_some_and(|(k, _)| k == LayerKind::Silkscreen) => {
                    silk_wires.push(w)
                }
                _ => {
                    count_drawing(item, &mut tally);
                    note("wire", &mut notes);
                }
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
                warn(&mut tally, CUTOUT_NOT_APPLIED);
                note("polygon", &mut notes);
            }
        }
        // the wires of the outline layer that share their ends close into rings, in whatever
        // order and direction they were drawn; a circle is a ring of its own. The largest ring is
        // the outline and the rings inside it are openings of the board
        let pieces: Vec<Segment> = outline_wires.iter().map(|w| w.segment).collect();
        let tolerance = i64::try_from(limits.outline_join_tolerance_nm).unwrap_or(i64::MAX);
        let (pieces, moved) = outline::joined(&pieces, tolerance);
        for _ in 0..moved {
            inform(&mut tally, OUTLINE_JOINED);
        }
        let (mut closed, open) = outline::rings(&pieces);
        for _ in 0..open {
            note("wire", &mut notes);
        }
        closed.extend(circles);
        let rings: Vec<Vec<Point>> = closed.iter().map(|r| outline::flattened(r)).collect();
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
            let mut tested = 1usize;

            for (i, ring) in rings.iter().enumerate() {
                if i == largest {
                    continue;
                }
                if tested >= limits.max_outline_rings {
                    note("outline ring (over max_outline_rings)", &mut notes);
                    continue;
                }
                tested += 1;
                if ring.len() >= 3 && ring.iter().all(|p| point_in_polygon(*p, &rings[largest])) {
                    match outline::outline_of(&closed[i]) {
                        Some((corners, arcs)) => board.push_cutout(corners, &arcs),
                        None => board.push_cutout(ring.clone(), &[]),
                    }
                } else {
                    for _ in &closed[i] {
                        note("wire", &mut notes);
                    }
                }
            }

            match outline::outline_of(&closed[largest]) {
                Some((corners, arcs)) => {
                    board.outline = corners;
                    board.outline_arcs = arcs;
                }
                None => {
                    for _ in &closed[largest] {
                        note("wire", &mut notes);
                    }
                }
            }
        }
        // a hole of the board is a part with one hole that is not plated, as in the other imports
        let mut number = 0usize;
        let mut by_drill: BTreeMap<i64, Id> = BTreeMap::new();
        for (at, drill) in holes {
            let footprint = *by_drill.entry(drill.get()).or_insert_with(|| {
                let id = new_id();
                let pad = Pad {
                    number: String::new(),
                    shape: PadShape::Circle { diameter: drill },
                    at: Point {
                        x_nm: Nm::ZERO,
                        y_nm: Nm::ZERO,
                    },
                    rotation: Udeg::ZERO,
                    drill: Some(drill),
                    layers: Vec::new(),
                    roundness: 0,
                    plated: false,
                    slot: None,
                    margins: Default::default(),
                    copper: None,
                };
                board.footprints.insert(
                    id,
                    Footprint {
                        name: format!("EAGLE-HOLE-{}", crate::decimal(drill.get())),
                        pads: std::iter::once((new_id(), pad)).collect(),
                    },
                );
                id
            });
            let refdes = loop {
                number += 1;
                let name = format!("EAGLEH{number}");
                if !components.contains_key(&name) {
                    break name;
                }
            };
            board.components.insert(
                new_id(),
                Component {
                    refdes,
                    value: String::new(),
                    symbol: None,
                    footprint,
                    at,
                    rotation: Udeg::ZERO,
                    side: Side::Top,
                },
            );
            inform(&mut tally, BOARD_HOLE);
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

    // a pour drawn as a cutout takes its area out of the pours of its layer that hold it
    let mut cutout_budget = limits.max_restrict_checks;
    for (layer, ring) in cutouts {
        let mut missed = false;
        for zone in board.zones.values_mut().filter(|z| z.layer == layer) {
            let cost = (ring.len() as u64).saturating_mul(zone.outline.len() as u64);
            if cost > cutout_budget {
                cutout_budget = 0;
                missed = true;
                continue;
            }
            cutout_budget -= cost;
            if ring.iter().all(|p| point_in_polygon(*p, &zone.outline)) {
                zone.cutouts.push(ring.clone());
            } else {
                // partly over the pour
                missed |= ring.iter().any(|p| point_in_polygon(*p, &zone.outline))
                    || zone.outline.iter().any(|p| point_in_polygon(*p, &ring));
            }
        }
        if missed {
            warn(&mut tally, CUTOUT_NOT_APPLIED);
        }
    }
    for _ in 0..pours_in_conflict(&board, limits.max_restrict_checks) {
        warn(&mut tally, POURS_JOINED);
    }
    let edge = rules.length("mdCopperDimension").unwrap_or(0);
    if edge > 0 && board.outline.len() >= 3 {
        let near = |p: &Point| {
            !point_in_polygon(*p, &board.outline)
                || distance_to_ring(*p, &board.outline) < edge as f64 - 1.0
        };
        for _ in board.zones.values().filter(|z| z.outline.iter().any(near)) {
            warn(&mut tally, POUR_AT_EDGE);
        }
    }

    for (message, (warning, count)) in &tally {
        let severity = if *warning {
            Severity::Warning
        } else {
            Severity::Info
        };
        diagnostics.push(codes::diagnostic(
            ITEM_SIMPLIFIED,
            severity,
            &format!("{count} {message}"),
        ));
    }
    for (name, count) in &notes {
        diagnostics.push(codes::diagnostic(
            NOT_READ,
            if electrical(name) {
                Severity::Warning
            } else {
                Severity::Info
            },
            &format!("{count} {name} element(s)"),
        ));
    }
    Ok(ReadBoard { board, diagnostics })
}
