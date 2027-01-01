// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/footprint.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Footprints: a `.kicad_mod` file, or a `footprint` placed on a board, read into the footprints of
//! the board model.
//!
//! The model holds a footprint as a name and its pads. A pad keeps its number, its shape (a circle,
//! a rectangle with its roundness or an oblong; cut corners, trapezoids, custom polygons and
//! the offset of the copper of a drilled pad are kept as the copper of the pad; the rest of the
//! rectangle of their size), its place relative to the origin of the footprint, its turn
//! relative to the footprint, its drill (round or a slot) and the layers it appears on. The
//! silkscreen, fabrication and courtyard drawing, the texts, the fields and the 3D model are not
//! kept. A surface pad whose copper is offset from its position is placed where its copper is.
//!
//! KiCad writes the angle of a pad as an angle on the board, so the angle of the footprint is
//! taken off to get the angle relative to the footprint.

use std::collections::BTreeMap;

use eh3d_diagnostic::Diagnostic;
use eh3d_phoenix_board::connectivity::point_in_polygon;
use eh3d_phoenix_board::pad_form::{
    CORNER_BOTTOM_LEFT, CORNER_BOTTOM_RIGHT, CORNER_TOP_LEFT, CORNER_TOP_RIGHT, MAX_CUSTOM_POINTS,
};
use eh3d_phoenix_board::{
    DrillSlot, Footprint, Id, Layer, LayerKind, Pad, PadMargins, PadShape, TieCopper,
};
use eh3d_phoenix_board::{PadCopper, PadForm};
use eh3d_phoenix_hub::QualityReport;
use eh3d_phoenix_model::{Nm, Point, Udeg};

use crate::conv::{
    at_args, check_root, decode, length_arg, nm_text, stroke_width, to_model, turn_up, xy_args,
    Ctx, P,
};
use crate::error::KicadError;
use crate::layers::LayerMap;
use crate::settings::KicadSettings;
use crate::sexpr::{parse, Node};

/// The net of a pad as the file names it: a number, a name or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NetRef {
    pub id: Option<i64>,
    pub name: Option<String>,
}

/// A pad as the file says it (positions with y down).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PadDef {
    pub number: String,
    pub kind: String,
    pub shape: String,
    pub at: P,
    pub angle_udeg: i64,
    pub size: P,
    pub drill: Option<i64>,
    /// The length of an oval hole and whether it lies along the y axis of the pad.
    pub slot: Option<(i64, bool)>,
    /// The offset of the copper from the position of the pad, in the frame of the pad (y down).
    pub offset: P,
    /// The form of the copper that the three shapes cannot say.
    pub form: Option<PadForm>,
    /// The roundness of a `roundrect` pad in the units of the model (see `Pad::roundness`).
    pub roundness: u16,
    pub layers: Vec<String>,
    pub net: Option<NetRef>,
    pub margins: Margins,
}

/// The solder mask and paste margins that a pad, a footprint or the setup of a board give, per
/// side in nanometres. `None` where nothing (or zero, which KiCad takes as "inherit") is given.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Margins {
    pub mask: Option<i64>,
    pub paste: Option<i64>,
    /// The paste margin as a share of the size of the pad, in millionths.
    pub ratio: Option<i64>,
}

impl Margins {
    /// The margins of `node` under the names of the file.
    pub fn read(node: &Node, mask: &str, paste: &str, ratios: &[&str]) -> Margins {
        let length = |name: &str| length_arg(node.child(name)).filter(|v| *v != 0);
        Margins {
            mask: length(mask),
            paste: length(paste),
            ratio: ratios
                .iter()
                .filter_map(|name| node.child(name)?.arg_text(0)?.parse::<f64>().ok())
                .find(|r| r.is_finite() && r.abs() <= 10.0)
                .map(|r| (r * 1e6).round() as i64)
                .filter(|r| *r != 0),
        }
    }

    /// These margins, with what they do not say taken from `outer`.
    pub fn or(self, outer: Margins) -> Margins {
        Margins {
            mask: self.mask.or(outer.mask),
            paste: self.paste.or(outer.paste),
            ratio: self.ratio.or(outer.ratio),
        }
    }

    /// The paste margin of a pad of this size: the length and the share of each side, and of the
    /// two the one that gives less paste.
    fn paste_of(self, size: P) -> Option<i64> {
        if self.paste.is_none() && self.ratio.is_none() {
            return None;
        }
        let share = |side: i64| {
            self.ratio.map_or(0, |r| {
                let part = i128::from(side) * i128::from(r) / 1_000_000;
                i64::try_from(part).unwrap_or(0)
            })
        };
        let base = self.paste.unwrap_or(0);
        Some(base.saturating_add(share(size.0).min(share(size.1))))
    }
}

/// A footprint as the file says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FootprintDef {
    pub name: String,
    pub bottom: bool,
    pub at: P,
    pub angle_udeg: i64,
    pub reference: String,
    pub value: String,
    pub pads: Vec<PadDef>,
    pub extras: usize,
    pub margins: Margins,
    /// The groups of pad numbers of `net_tie_pad_groups`.
    pub net_ties: Vec<Vec<String>>,
    /// The copper the footprint draws, kept when it has a net tie: it is the bridge.
    pub copper_art: Vec<CopperArt>,
}

/// A line, rectangle or polygon of a footprint on a copper layer, in the coordinates of the file
/// (relative to the footprint, y down).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CopperArt {
    pub layer: String,
    pub points: Vec<P>,
    pub width: i64,
    pub filled: bool,
}

/// The piece of copper a drawing of a footprint makes; `None` for the drawings this reader cannot
/// keep (arcs, circles, curves, texts) and for one that is not on a copper layer.
fn copper_art(node: &Node) -> Option<CopperArt> {
    let layer = node.child("layer")?.arg_text(0)?;
    if !layer.ends_with(".Cu") || layer.contains('*') || layer.contains('&') {
        return None;
    }
    let point = |name: &str| node.child(name).and_then(xy_args);
    let points: Vec<P> = match node.head()? {
        "fp_line" => vec![point("start")?, point("end")?],
        "fp_rect" => {
            let (a, b) = (point("start")?, point("end")?);
            vec![a, (b.0, a.1), b, (a.0, b.1)]
        }
        "fp_poly" => node
            .child("pts")?
            .args()
            .iter()
            .map(|xy| (xy.head() == Some("xy")).then(|| xy_args(xy)).flatten())
            .collect::<Option<Vec<P>>>()?,
        _ => return None,
    };
    let filled = node.head() != Some("fp_line")
        && node
            .child("fill")
            .and_then(|f| f.arg_text(0).or_else(|| f.child("type")?.arg_text(0)))
            .is_some_and(|f| f != "none" && f != "no");
    let mut points = points;
    // an outline that is not filled is a line that closes on itself
    if !filled && node.head() != Some("fp_line") {
        let first = *points.first()?;
        points.push(first);
    }
    let width = stroke_width(node).unwrap_or(0).max(0);
    let enough = if filled {
        points.len() >= 3
    } else {
        points.len() >= 2 && width > 0
    };
    enough.then(|| CopperArt {
        layer: layer.to_owned(),
        points,
        width,
        filled,
    })
}

pub(crate) fn net_ref(node: &Node) -> Option<NetRef> {
    let first = node.arg_text(0)?;
    Some(match node.arg_text(1) {
        Some(second) => NetRef {
            id: first.parse().ok(),
            name: Some(second.to_owned()),
        },
        None => match first.parse::<i64>() {
            Ok(id) => NetRef {
                id: Some(id),
                name: None,
            },
            Err(_) => NetRef {
                id: None,
                name: Some(first.to_owned()),
            },
        },
    })
}

/// The drill of a pad: the diameter (the width of a slot, which is its tool) and, for an oval
/// hole that is longer than it is wide, its length and whether it lies along the y axis.
fn drill_of(pad: &Node) -> Option<(i64, Option<(i64, bool)>)> {
    let d = pad.child("drill")?;
    if d.arg_text(0) == Some("oval") {
        let x = nm_text(d.arg_text(1)?)?;
        let y = d.arg_text(2).and_then(nm_text).unwrap_or(x);
        if x <= 0 || y <= 0 {
            return None;
        }
        let slot = (x != y).then_some((x.max(y), y > x));
        return Some((x.min(y), slot));
    }
    let size = nm_text(d.arg_text(0)?)?;
    (size > 0).then_some((size, None))
}

/// The offset of the copper of a pad from its position, as `(drill ... (offset x y))` says it.
fn offset_of(pad: &Node) -> P {
    pad.child("drill")
        .and_then(|d| d.child("offset"))
        .and_then(xy_args)
        .unwrap_or((0, 0))
}

/// The cut corners of a chamfered pad as a form of the model.
fn chamfer_of(pad: &Node) -> Option<PadForm> {
    let names = pad.child("chamfer")?.args();
    let mut corners = 0u8;
    for name in names.iter().filter_map(|a| a.text()) {
        corners |= match name {
            "top_left" => CORNER_TOP_LEFT,
            "top_right" => CORNER_TOP_RIGHT,
            "bottom_left" => CORNER_BOTTOM_LEFT,
            "bottom_right" => CORNER_BOTTOM_RIGHT,
            _ => 0,
        };
    }
    let ratio = pad
        .child("chamfer_ratio")
        .and_then(|r| r.arg_text(0))
        .and_then(|t| t.parse::<f64>().ok())
        .filter(|r| r.is_finite() && *r > 0.0 && *r <= 0.5)?;
    let ratio = (ratio * 2000.0).round() as u16;
    // the cut of a regular octagon, one over two and the root of two
    if corners == 15 && ratio == 586 {
        return Some(PadForm::Octagon);
    }
    (corners != 0 && ratio != 0).then_some(PadForm::Chamfered { ratio, corners })
}

/// The straight pieces for a quarter of a circle in a custom pad, before the fineness of zones.
const CUSTOM_ARC_STEPS: usize = 2;

/// The points of a custom pad that is one filled polygon with no pen and an anchor inside it, in
/// the frame of the model, and the size of the rectangle about the pad that holds them.
fn custom_of(pad: &Node) -> Option<(Vec<Point>, (i64, i64))> {
    let primitives = pad.child("primitives")?;
    let polygon = primitives.child("gr_poly")?;
    if primitives.args().len() != 1 || length_arg(polygon.child("width")).unwrap_or(0) != 0 {
        return None;
    }
    // with the arcs of the polygon, which are part of its shape
    let points = crate::pcb::ring_points(polygon, CUSTOM_ARC_STEPS)?;
    let anchor = pad.child("size").and_then(xy_args)?;
    let dot = anchor.0.max(anchor.1) <= 1_000;
    let corner = |sx: i64, sy: i64| {
        Point::from_nm(sx * anchor.0 / 2, sy * anchor.1 / 2)
            .is_ok_and(|p| point_in_polygon(p, &points))
    };
    let held = [(-1, -1), (-1, 1), (1, -1), (1, 1)]
        .iter()
        .all(|&(x, y)| corner(x, y));
    if points.len() < 3 || points.len() > MAX_CUSTOM_POINTS || !(dot || held) {
        return None;
    }
    let reach = |v: fn(&Point) -> i64| {
        points
            .iter()
            .map(|p| v(p).saturating_abs())
            .max()
            .unwrap_or(0)
            * 2
    };
    let size = (reach(|p| p.x_nm.get()), reach(|p| p.y_nm.get()));
    (size.0 > 0 && size.1 > 0).then_some((points, size))
}

/// Whether corners of a rounded rectangle are cut (`chamfer` names at least one corner).
fn is_chamfered(pad: &Node) -> bool {
    pad.child("chamfer")
        .is_some_and(|c| c.arg_text(0).is_some())
}

/// The roundness of a `roundrect` pad from its `roundrect_rratio` (0.25 when the file does not
/// say), in the units of `Pad::roundness`: the ratio of KiCad times two thousand, at most 1000.
fn roundness_of(pad: &Node, shape: &str) -> u16 {
    if shape != "roundrect" {
        return 0;
    }
    let ratio = pad
        .child("roundrect_rratio")
        .and_then(|r| r.arg_text(0))
        .and_then(|t| t.parse::<f64>().ok())
        .filter(|r| r.is_finite())
        .unwrap_or(0.25);
    (ratio * 2000.0).round().clamp(0.0, 1000.0) as u16
}

fn parse_pad(node: &Node, ctx: &mut Ctx) -> Option<PadDef> {
    let number = node.arg_text(0).unwrap_or("").to_owned();
    let kind = node.arg_text(1).unwrap_or("").to_owned();
    let shape = node.arg_text(2).unwrap_or("").to_owned();
    let shape_name = shape.clone();
    let Some(at_node) = node.child("at") else {
        ctx.invalid(node, "pad", "it has no position");
        return None;
    };
    let Some((at, angle_udeg)) = at_args(at_node) else {
        ctx.invalid(at_node, "pad position", "not two numbers");
        return None;
    };
    let (drill, slot) = match drill_of(node) {
        Some((d, slot)) => (Some(d), slot),
        None => (None, None),
    };
    let offset = offset_of(node);
    let mut roundness = roundness_of(node, &shape_name);
    // cut corners with square ones for the rest are held as they are
    let mut form = chamfer_of(node).filter(|_| roundness == 0 && is_chamfered(node));
    if form.is_some() {
    } else if is_chamfered(node) {
        let ratio = node
            .child("chamfer_ratio")
            .and_then(|r| r.arg_text(0))
            .and_then(|t| t.parse::<f64>().ok())
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(0.2);
        // a round corner lies inside a cut one when its radius is 1.707 times the cut
        roundness = roundness.max((ratio * 1.708 * 2000.0).ceil().min(1000.0) as u16);
        if ratio > 0.292 {
            ctx.warn(
                "chamfered pad",
                "read with fully rounded corners, which have more copper than so large a cut",
            );
        } else {
            ctx.simplify(
                "chamfered pad",
                "read with corners rounded inside the cut ones",
            );
        }
    }
    check_pad_options(node, ctx);
    let Some(size_node) = node.child("size") else {
        ctx.invalid(node, "pad", "it has no size");
        return None;
    };
    let size = match xy_args(size_node) {
        Some((w, h)) if w > 0 && h > 0 => (w, h),
        Some(_) if kind == "np_thru_hole" && drill.is_some() => {
            let d = drill.unwrap_or(0);
            match slot {
                Some((length, true)) => (d, length),
                Some((length, false)) => (length, d),
                None => (d, d),
            }
        }
        _ => {
            ctx.invalid(size_node, "pad size", "not two numbers above zero");
            return None;
        }
    };
    let mut layers = Vec::new();
    if let Some(list) = node.child("layers") {
        for l in list.args() {
            if let Some(name) = l.text() {
                layers.push(name.to_owned());
            }
        }
    }
    let mut size = size;
    let mut shape = shape;
    match shape_name.as_str() {
        // `rect_delta` is how much the sides differ: its second number goes with the width
        "trapezoid" => {
            let (dx, dy) = node.child("rect_delta").and_then(xy_args).unwrap_or((0, 0));
            let (across, along) = (dy.saturating_abs(), dx.saturating_abs());
            if (across == 0) != (along == 0) && across < size.0 && along < size.1 {
                if let (Ok(dx), Ok(dy)) = (Nm::new(dy), Nm::new(dx)) {
                    form = Some(PadForm::Trapezoid { dx, dy });
                    shape = "rect".to_owned();
                }
            } else if size.0 > across && size.1 > along {
                // both at once: the rectangle inside
                size = (size.0 - across, size.1 - along);
            }
        }
        "custom" if custom_of(node).is_some() => {
            if let Some((points, reach)) = custom_of(node) {
                form = Some(PadForm::Custom { points });
                size = reach;
                shape = "rect".to_owned();
            }
        }
        "custom" => {
            ctx.warn(
                "custom pad",
                "only its anchor is read: the files have less copper than the design",
            );
            let round = node
                .child("options")
                .and_then(|o| o.child("anchor"))
                .and_then(|a| a.arg_text(0))
                == Some("circle");
            if round {
                shape = "circle".to_owned();
                let d = size.0.min(size.1);
                size = (d, d);
            }
        }
        _ => {}
    }
    Some(PadDef {
        number,
        kind,
        shape,
        at,
        angle_udeg,
        size,
        drill,
        slot,
        offset,
        form,
        roundness,
        layers,
        net: node.child("net").and_then(net_ref),
        margins: Margins::read(
            node,
            "solder_mask_margin",
            "solder_paste_margin",
            &["solder_paste_margin_ratio", "solder_paste_ratio"],
        ),
    })
}

/// Says what a pad asks of the copper that the model does not hold.
fn check_pad_options(node: &Node, ctx: &mut Ctx) {
    if length_arg(node.child("clearance")).is_some_and(|c| c > 0) {
        ctx.warn(
            "pad or footprint with a clearance of its own",
            "it is not applied: pours and the checks can come closer than the design allows",
        );
    }
    match node.child("zone_connect").and_then(|z| z.arg_text(0)) {
        Some("0") => ctx.warn(
            "pad or footprint that joins no pour",
            "the files can join it with a thermal relief, copper the design does not have",
        ),
        Some("2") => ctx.simplify(
            "pad or footprint joined solid to pours",
            "the files make the relief that the export profile asks for",
        ),
        _ => {}
    }
    if removes_unused_rings(node) {
        ctx.warn(
            "pad or via without rings on unused layers",
            "the files keep a ring on every layer, copper the design does not have",
        );
    }
    if node.child("padstack").is_some() {
        ctx.warn(
            "pad or via with its own size on some layers (padstack)",
            "one size is read for every layer",
        );
    }
}

/// Whether a pad or via takes the rings off the layers it joins nothing on.
pub(crate) fn removes_unused_rings(node: &Node) -> bool {
    node.child("remove_unused_layers")
        .is_some_and(|r| r.arg_text(0) != Some("no"))
}

/// Whether a drawing of a footprint or board is on a layer the fabrication files are made of.
pub(crate) fn on_fabrication_layer(node: &Node) -> bool {
    node.child("layer")
        .and_then(|l| l.arg_text(0))
        .is_some_and(|l| l.ends_with(".Cu") || l.ends_with(".Mask") || l.ends_with(".Paste"))
}

/// Whether a shape is filled: `(fill solid)`, `(fill yes)` or `(fill (type solid))`.
pub(crate) fn is_filled(node: &Node) -> bool {
    node.child("fill")
        .and_then(|f| f.arg_text(0).or_else(|| f.child("type")?.arg_text(0)))
        .is_some_and(|f| f != "none" && f != "no")
}

/// Reads a `footprint` (or the `module` of older files).
pub(crate) fn parse_footprint(node: &Node, ctx: &mut Ctx) -> Option<FootprintDef> {
    let Some(name) = node.arg_text(0) else {
        ctx.invalid(node, "footprint", "it has no name");
        return None;
    };
    let mut def = FootprintDef {
        name: name.to_owned(),
        bottom: node.child("layer").and_then(|l| l.arg_text(0)) == Some("B.Cu"),
        at: (0, 0),
        angle_udeg: 0,
        reference: String::new(),
        value: String::new(),
        pads: Vec::new(),
        extras: 0,
        margins: Margins::read(
            node,
            "solder_mask_margin",
            "solder_paste_margin",
            &["solder_paste_ratio", "solder_paste_margin_ratio"],
        ),
        net_ties: Vec::new(),
        copper_art: Vec::new(),
    };
    // only a footprint with a net tie keeps its copper drawings: they are the bridge
    let tied = node.child("net_tie_pad_groups").is_some();
    check_pad_options(node, ctx);
    if let Some(attr) = node.child("attr") {
        let marked = attr.args().iter().any(|a| {
            matches!(
                a.text(),
                Some("dnp" | "exclude_from_pos_files" | "exclude_from_bom" | "virtual")
            )
        });
        if marked {
            ctx.warn(
                "part marked as not fitted or left out of the placement or the bill",
                "the placement files and the bill of materials still list it",
            );
        }
    }
    if let Some(at_node) = node.child("at") {
        match at_args(at_node) {
            Some((at, angle)) => {
                def.at = at;
                def.angle_udeg = angle;
            }
            None => ctx.invalid(at_node, "footprint position", "not two numbers"),
        }
    }
    let mut pads_seen = 0usize;
    for child in node.args() {
        match child.head() {
            Some("pad") => {
                pads_seen += 1;
                if pads_seen > ctx.settings.max_items {
                    ctx.ignore("pad (over max_items)");
                    continue;
                }
                if let Some(pad) = parse_pad(child, ctx) {
                    def.pads.push(pad);
                }
            }
            Some("property") => match child.arg_text(0) {
                Some("Reference") => def.reference = child.arg_text(1).unwrap_or("").to_owned(),
                Some("Value") => def.value = child.arg_text(1).unwrap_or("").to_owned(),
                _ => def.extras += 1,
            },
            Some("fp_text") => match child.arg_text(0) {
                Some("reference") => def.reference = child.arg_text(1).unwrap_or("").to_owned(),
                Some("value") => def.value = child.arg_text(1).unwrap_or("").to_owned(),
                _ => def.extras += 1,
            },
            Some(
                "fp_line" | "fp_rect" | "fp_circle" | "fp_arc" | "fp_poly" | "fp_curve"
                | "fp_text_box" | "zone",
            ) => {
                if let Some(art) = copper_art(child).filter(|_| tied) {
                    def.copper_art.push(art);
                    continue;
                }
                if on_fabrication_layer(child) || child.head() == Some("zone") {
                    ctx.warn(
                        "drawing or zone of a footprint on copper, mask or paste",
                        "it is not in the fabrication files",
                    );
                }
                if child.child("layer").and_then(|l| l.arg_text(0)) == Some("Edge.Cuts") {
                    ctx.warn(
                        "drawing of a footprint on the edge of the board",
                        &format!(
                            "the board is not cut there, the first footprint is {}",
                            def.name
                        ),
                    );
                }
                def.extras += 1;
            }
            Some("model" | "dimension" | "group" | "image") => def.extras += 1,
            Some("net_tie_pad_groups") => {
                // each text is one group: the numbers of its pads, separated by commas
                for group in child.args() {
                    let numbers: Vec<String> = group
                        .text()
                        .unwrap_or("")
                        .split(',')
                        .map(|n| n.trim().to_owned())
                        .filter(|n| !n.is_empty())
                        .collect();
                    if numbers.len() >= 2 {
                        def.net_ties.push(numbers);
                    }
                }
            }
            _ => {}
        }
    }
    Some(def)
}

/// A footprint built for the model with the ids of its pads in the order of the pads of the file.
pub(crate) struct Built {
    pub footprint: Footprint,
    pub pad_ids: Vec<Id>,
    /// The bridge of its net ties.
    pub tie_copper: Vec<TieCopper>,
}

fn shape_of(pad: &PadDef, ctx: &mut Ctx) -> PadShape {
    let width = Nm::new(pad.size.0).unwrap_or(Nm::ZERO);
    let height = Nm::new(pad.size.1).unwrap_or(Nm::ZERO);
    match pad.shape.as_str() {
        "circle" => PadShape::Circle { diameter: width },
        "rect" | "roundrect" => PadShape::Rect { width, height },
        "oval" if pad.size.0 == pad.size.1 => PadShape::Circle { diameter: width },
        "oval" => PadShape::Oblong { width, height },
        other => {
            ctx.simplify(
                &format!("pad shape `{other}`"),
                "read as the rectangle of its size",
            );
            ctx.transform("pads with a simpler shape", 1);
            PadShape::Rect { width, height }
        }
    }
}

/// The position of the copper of a pad (model orientation, y up). The offset of a surface pad is
/// turned with the pad; a drilled pad stays on its hole.
fn copper_at(pad: &PadDef, relative_udeg: i64) -> Option<Point> {
    let at = to_model(pad.at)?;
    if pad.drill.is_some() || pad.offset == (0, 0) {
        // the offset of a drilled pad is kept with its copper
        return Some(at);
    }
    let up = (pad.offset.0, pad.offset.1.checked_neg()?);
    let (dx, dy) = if relative_udeg % 90_000_000 == 0 {
        turn_up(up, relative_udeg / 90_000_000)
    } else {
        let (sin, cos) = (relative_udeg as f64 / 1_000_000.0).to_radians().sin_cos();
        let (x, y) = (up.0 as f64, up.1 as f64);
        (
            (x * cos - y * sin).round() as i64,
            (x * sin + y * cos).round() as i64,
        )
    };
    Point::from_nm(
        at.x_nm.get().checked_add(dx)?,
        at.y_nm.get().checked_add(dy)?,
    )
    .ok()
}

/// Builds the model footprint. The angle of each pad is taken relative to the footprint.
/// `setup` holds the margins of the board, which a pad and its footprint can replace.
pub(crate) fn build_footprint(
    def: &FootprintDef,
    setup: Margins,
    layers: &mut LayerMap,
    ctx: &mut Ctx,
) -> Built {
    let origin = Point {
        x_nm: Nm::ZERO,
        y_nm: Nm::ZERO,
    };
    let mut pads = BTreeMap::new();
    let mut pad_ids = Vec::new();
    for pad in &def.pads {
        let mut layer_ids: Vec<Id> = Vec::new();
        for name in &pad.layers {
            for id in layers.expand(name, ctx) {
                if !layer_ids.contains(&id) {
                    layer_ids.push(id);
                }
            }
        }
        let relative = (pad.angle_udeg - def.angle_udeg) % 360_000_000;
        let id = ctx.id();
        let shape = shape_of(pad, ctx);
        let own = pad.margins.or(def.margins).or(setup);
        let paste = own.paste_of(pad.size);
        // a margin that takes the whole pad leaves no paste opening at all
        if paste.is_some_and(|m| {
            m.saturating_mul(2)
                .saturating_add(pad.size.0.min(pad.size.1))
                <= 0
        }) {
            layer_ids.retain(|id| layers.layers.get(id).map(|l| l.kind) != Some(LayerKind::Paste));
        }
        let margins = PadMargins {
            mask: own.mask.and_then(|m| Nm::new(m).ok()),
            paste: paste.and_then(|m| Nm::new(m).ok()),
        };
        // a surface pad is placed where its copper is; a drilled pad keeps its hole and says
        // how far its copper is from it
        let offset = (pad.drill.is_some() && pad.offset != (0, 0))
            .then(|| Point::from_nm(pad.offset.0, pad.offset.1.checked_neg()?).ok())
            .flatten();
        let copper = (pad.form.is_some() || offset.is_some()).then(|| PadCopper {
            form: pad.form.clone(),
            offset,
        });
        pads.insert(
            id,
            Pad {
                number: pad.number.clone(),
                shape,
                at: copper_at(pad, relative.rem_euclid(360_000_000)).unwrap_or(origin),
                rotation: Udeg::new(relative).unwrap_or(Udeg::ZERO),
                drill: pad.drill.and_then(|d| Nm::new(d).ok()),
                layers: layer_ids,
                roundness: pad.roundness,
                plated: pad.kind != "np_thru_hole",
                slot: pad.slot.and_then(|(length, upright)| {
                    Nm::new(length)
                        .ok()
                        .map(|length| DrillSlot { length, upright })
                }),
                margins,
                copper,
            },
        );
        pad_ids.push(id);
    }
    let mut tie_copper = Vec::new();
    for art in &def.copper_art {
        let points: Option<Vec<Point>> = art
            .points
            .iter()
            .map(|p| Point::from_nm(p.0, p.1.checked_neg()?).ok())
            .collect();
        let (Some(points), Ok(width)) = (points, Nm::new(art.width)) else {
            continue;
        };
        for layer in layers.expand(&art.layer, ctx) {
            tie_copper.push(TieCopper {
                layer,
                points: points.clone(),
                width,
                filled: art.filled,
            });
        }
    }
    ctx.keep("net tie bridges", tie_copper.len());
    Built {
        tie_copper,
        footprint: Footprint {
            name: def.name.clone(),
            pads,
        },
        pad_ids,
    }
}

/// A footprint file read into the model.
#[derive(Debug, Clone)]
pub struct ReadFootprint {
    /// The id of the footprint.
    pub id: Id,
    /// The footprint.
    pub footprint: Footprint,
    /// The layers its pads appear on, by id.
    pub layers: BTreeMap<Id, Layer>,
    /// The reference the file gives (`REF**` in a library).
    pub reference: String,
    /// The value the file gives.
    pub value: String,
    /// The groups of pad numbers that the footprint ties together (`net_tie_pad_groups`), only
    /// with numbers of pads the footprint has; empty when it has none.
    pub net_ties: Vec<Vec<String>>,
    /// The copper drawings of a footprint with net ties: the bridge.
    pub tie_copper: Vec<TieCopper>,
    /// The version the file declares.
    pub version: String,
    /// The program that wrote the file.
    pub generator: String,
    /// What was kept, changed and dropped.
    pub quality: QualityReport,
    /// What was found, in order.
    pub diagnostics: Vec<Diagnostic>,
}

/// The net tie groups of a footprint definition that the built footprint can keep: the numbers
/// it has, in the groups of at least two, none in two groups.
pub(crate) fn tie_groups_of(groups: &[Vec<String>], footprint: &Footprint) -> Vec<Vec<String>> {
    let mut seen: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for group in groups {
        let kept: Vec<String> = group
            .iter()
            .filter(|n| footprint.pads.values().any(|p| &p.number == *n))
            .filter(|n| !seen.contains(&n.as_str()))
            .cloned()
            .collect();
        if kept.len() >= 2 {
            seen.extend(group.iter().map(String::as_str));
            out.push(kept);
        }
    }
    out
}

/// Reads a `.kicad_mod` file. Ids for the new objects come from `new_id`.
pub fn read_footprint(
    bytes: &[u8],
    settings: &KicadSettings,
    new_id: &mut dyn FnMut() -> Id,
) -> Result<ReadFootprint, Diagnostic> {
    let fail = |e: KicadError| e.diagnostic();
    let (text, encoding) = decode(bytes, settings).map_err(fail)?;
    let root = parse(&text, settings).map_err(fail)?;
    let mut ctx = Ctx::new(settings, new_id);
    if let Some(note) = encoding {
        ctx.push(note);
    }
    let (version, generator) = check_root(
        &root,
        &["footprint", "module"],
        "a footprint (footprint or module)",
        &mut ctx,
    )
    .map_err(fail)?;
    let Some(def) = parse_footprint(&root, &mut ctx) else {
        let (mut diagnostics, _) = ctx.finish();
        return Err(diagnostics.pop().unwrap_or_else(|| {
            KicadError::NotKicad {
                expected: "a footprint with a name".to_owned(),
                found: "a footprint without a name".to_owned(),
            }
            .diagnostic()
        }));
    };
    let mut layers = LayerMap::default();
    let built = build_footprint(&def, Margins::default(), &mut layers, &mut ctx);
    ctx.keep("footprints", 1);
    ctx.keep("pads", built.pad_ids.len());
    ctx.lose("footprint graphics, texts and 3D models", def.extras);
    let id = ctx.id();
    let (diagnostics, quality) = ctx.finish();
    let net_ties = tie_groups_of(&def.net_ties, &built.footprint);
    Ok(ReadFootprint {
        id,
        footprint: built.footprint,
        layers: layers.layers,
        reference: def.reference,
        value: def.value,
        tie_copper: if net_ties.is_empty() {
            Vec::new()
        } else {
            built.tie_copper
        },
        net_ties,
        version,
        generator,
        quality,
        diagnostics,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A KiCad 6 footprint: a resistor of two surface pads and a through-hole pad of every shape.
    pub(crate) const MOD_V6: &str = r#"(footprint "R_0603_1608Metric" (version 20211014) (generator pcbnew)
  (layer "F.Cu")
  (descr "Resistor SMD 0603")
  (tags "resistor")
  (attr smd)
  (fp_text reference "REF**" (at 0 -1.43) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
  (fp_text value "R_0603" (at 0 1.43) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))
  (fp_line (start -0.8 -0.4) (end 0.8 -0.4) (layer "F.Fab") (width 0.1))
  (fp_circle (center 0 0) (end 1 0) (layer "F.CrtYd") (width 0.05))
  (pad "1" smd roundrect (at -0.825 0) (size 0.8 0.95) (layers "F.Cu" "F.Paste" "F.Mask") (roundrect_rratio 0.25))
  (pad "2" smd roundrect (at 0.825 0) (size 0.8 0.95) (layers "F.Cu" "F.Paste" "F.Mask") (roundrect_rratio 0.25))
  (pad "3" thru_hole circle (at 0 2.5) (size 1.6 1.6) (drill 0.8) (layers *.Cu *.Mask))
  (pad "4" thru_hole oval (at 0 4 90) (size 1.6 2.4) (drill oval 0.8 1.6) (layers "*.Cu" "*.Mask"))
  (pad "" np_thru_hole circle (at 3 0) (size 1.2 1.2) (drill 1.2) (layers "*.Cu" "*.Mask"))
  (model "${KICAD6_3DMODEL_DIR}/R.wrl" (offset (xyz 0 0 0))))"#;

    #[test]
    fn the_arcs_of_a_custom_pad_are_part_of_its_shape() {
        // a square of 2 mm whose right side is a half circle that reaches 2 mm
        let text = r#"(pad "1" smd custom (at 0 0) (size 0.001 0.001) (layers "F.Cu")
  (primitives (gr_poly (pts (xy -1 -1) (xy 1 -1) (arc (start 1 -1) (mid 2 0) (end 1 1))
    (xy -1 1)) (width 0))))"#;
        let pad = crate::sexpr::parse(text, &KicadSettings::default()).unwrap();
        let (points, size) = custom_of(&pad).unwrap();
        assert!(points.iter().any(|p| p.x_nm.get() > 1_900_000));
        assert!(size.0 > 3_800_000);
    }

    fn read(text: &str) -> ReadFootprint {
        let mut ids = crate::sequential_ids().unwrap();
        read_footprint(text.as_bytes(), &KicadSettings::default(), &mut ids).unwrap()
    }

    #[test]
    fn a_kicad_6_footprint_gives_pads_with_shapes_drills_and_layers() {
        let fp = read(MOD_V6);
        assert_eq!(fp.footprint.name, "R_0603_1608Metric");
        assert_eq!(fp.reference, "REF**");
        assert_eq!(fp.value, "R_0603");
        assert_eq!(fp.footprint.pads.len(), 5);
        let pad = |number: &str| {
            fp.footprint
                .pads
                .values()
                .find(|p| p.number == number)
                .unwrap()
        };
        let one = pad("1");
        assert_eq!(one.at.x_nm.get(), -825_000);
        assert_eq!(one.at.y_nm.get(), 0);
        assert_eq!(one.drill, None);
        assert_eq!(one.layers.len(), 3);
        assert!(matches!(one.shape, PadShape::Rect { .. }));
        // a ratio of 0.25 is a roundness of 500 (a radius of a quarter of the shorter side)
        assert_eq!(one.roundness, 500);
        assert!(one.plated);
        assert_eq!(one.corner_radius_nm(), Some(200_000));
        let hole = pad("");
        assert!(!hole.plated && hole.is_npth());
        assert_eq!(hole.roundness, 0);
        let three = pad("3");
        assert_eq!(three.roundness, 0);
        assert!(three.plated);
        assert_eq!(three.drill.map(|d| d.get()), Some(800_000));
        assert!(matches!(three.shape, PadShape::Circle { .. }));
        // the two outer copper layers and both masks
        assert_eq!(three.layers.len(), 4);
        // the y axis is turned
        assert_eq!(three.at.y_nm.get(), -2_500_000);
        let four = pad("4");
        assert!(matches!(four.shape, PadShape::Oblong { .. }));
        // the oval hole is a slot: the drill is its width, the slot its length along y
        assert_eq!(four.drill.map(|d| d.get()), Some(800_000));
        let slot = four.long_slot().unwrap();
        assert_eq!((slot.length.get(), slot.upright), (1_600_000, true));
        assert_eq!(four.rotation.get(), 90_000_000);
    }

    #[test]
    fn offsets_move_surface_copper_and_what_cannot_be_held_is_named() {
        let text = r#"(footprint "OFF" (version 20221018) (layer "F.Cu")
  (pad "1" smd rect (at 1 0) (size 2 1) (drill (offset 0.5 0.25)) (layers "F.Cu"))
  (pad "2" smd rect (at 1 3 90) (size 2 1) (drill (offset 0.5 0)) (layers "F.Cu"))
  (pad "3" thru_hole rect (at 0 6) (size 2 2) (drill oval 1.2 0.6 (offset 0.3 0)) (layers "*.Cu"))
  (pad "4" smd roundrect (at 0 9) (size 2 1) (roundrect_rratio 0.2) (chamfer_ratio 0.3) (chamfer top_left) (layers "F.Cu")))"#;
        let fp = read(text);
        let pad = |number: &str| {
            fp.footprint
                .pads
                .values()
                .find(|p| p.number == number)
                .unwrap()
        };
        let at = |number: &str| (pad(number).at.x_nm.get(), pad(number).at.y_nm.get());
        // the file has y down, the model y up
        assert_eq!(at("1"), (1_500_000, -250_000));
        // turned by 90 degrees the offset along x points up
        assert_eq!(at("2"), (1_000_000, -2_500_000));
        // the hole of a drilled pad stays where it is
        assert_eq!(at("3"), (0, -6_000_000));
        let slot = pad("3").long_slot().unwrap();
        assert_eq!(pad("3").drill.map(|d| d.get()), Some(600_000));
        assert_eq!((slot.length.get(), slot.upright), (1_200_000, false));
        let changed: Vec<&str> = fp
            .quality
            .transformed
            .iter()
            .chain(&fp.quality.dropped)
            .map(|i| i.category.as_str())
            .collect();
        let notes = format!("{:?} {:?}", changed, fp.diagnostics);
        // the offset of the copper of the drilled pad is kept with its copper
        let offset = pad("3").copper.as_ref().and_then(|c| c.offset).unwrap();
        assert_eq!((offset.x_nm.get(), offset.y_nm.get()), (300_000, 0));
        assert!(!notes.contains("pad offset of a drilled pad"), "{notes}");
        assert!(notes.contains("chamfered pad"), "{notes}");
    }

    #[test]
    fn the_report_names_what_was_simplified_and_what_was_dropped() {
        let fp = read(MOD_V6);
        let find = |list: &[eh3d_phoenix_hub::QualityItem], name: &str| {
            list.iter().find(|i| i.category == name).map(|i| i.count)
        };
        assert_eq!(find(&fp.quality.kept, "pads"), Some(5));
        // the rounded pads and the pad that is not plated are in the model
        assert_eq!(
            find(&fp.quality.transformed, "pads with a simpler shape"),
            None
        );
        assert_eq!(
            find(
                &fp.quality.transformed,
                "non-plated pads (the plating is not in the model)"
            ),
            None
        );
        // one line, one circle, one 3D model (the reference and the value are kept as fields)
        assert_eq!(
            find(
                &fp.quality.dropped,
                "footprint graphics, texts and 3D models"
            ),
            Some(3)
        );
        assert!(!fp
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-007")
                && d.message.contains("roundrect")));
    }

    #[test]
    fn kicad_8_fields_and_the_old_module_name_are_read() {
        let v8 = r#"(footprint "C_0805" (version 20240108) (generator "pcbnew") (generator_version "8.0") (layer "F.Cu")
  (property "Reference" "C1" (at 0 0 0) (layer "F.SilkS") (effects (font (size 1 1))))
  (property "Value" "100n" (at 0 0 0) (layer "F.Fab") (effects (font (size 1 1))))
  (property "Datasheet" "" (at 0 0 0) (layer "F.Fab") (hide yes))
  (pad "1" smd rect (at -1 0) (size 1 1.25) (layers "F.Cu" "F.Paste" "F.Mask")))"#;
        let fp = read(v8);
        assert_eq!((fp.reference.as_str(), fp.value.as_str()), ("C1", "100n"));
        assert_eq!(fp.footprint.pads.len(), 1);
        let old = r#"(module Old (layer F.Cu) (tedit 5A02FE80)
  (fp_text reference REF** (at 0 0) (layer F.SilkS))
  (pad 1 thru_hole rect (at 0 0) (size 2 2) (drill 1) (layers *.Cu *.Mask)))"#;
        let fp = read(old);
        assert_eq!(fp.version, "");
        assert_eq!(fp.reference, "REF**");
        assert_eq!(fp.footprint.pads.values().next().unwrap().number, "1");
        // a file without a version is a note, not an error
        assert!(fp
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-009")));
    }

    #[test]
    fn the_angle_of_a_pad_is_relative_to_the_footprint() {
        let text = r#"(footprint "X" (version 20211014) (at 10 10 90)
  (pad "1" smd rect (at 0 0 90) (size 1 1) (layers "F.Cu"))
  (pad "2" smd rect (at 0 0 135) (size 1 1) (layers "F.Cu"))
  (pad "3" smd rect (at 0 0 45) (size 1 1) (layers "F.Cu")))"#;
        let fp = read(text);
        let angle = |n: &str| {
            fp.footprint
                .pads
                .values()
                .find(|p| p.number == n)
                .unwrap()
                .rotation
                .get()
        };
        assert_eq!(angle("1"), 0);
        assert_eq!(angle("2"), 45_000_000);
        assert_eq!(angle("3"), -45_000_000);
    }

    #[test]
    fn bad_pads_are_reported_and_skipped_without_stopping() {
        let text = r#"(footprint "X" (version 20211014)
  (pad "1" smd rect (size 1 1) (layers "F.Cu"))
  (pad "2" smd rect (at 0 0) (layers "F.Cu"))
  (pad "3" smd rect (at 0 0) (size -1 1) (layers "F.Cu"))
  (pad "4" smd rect (at a b) (size 1 1) (layers "F.Cu"))
  (pad "5" smd rect (at 0 0) (size 1 1) (layers "F.Cu")))"#;
        let fp = read(text);
        assert_eq!(fp.footprint.pads.len(), 1);
        let bad = fp
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some("PHOENIX-KICAD-005"))
            .count();
        assert_eq!(bad, 4);
        // the diagnostics point at the line of the pad
        let lines: Vec<u32> = fp.diagnostics.iter().map(|d| d.line).collect();
        assert!(lines.contains(&2) && lines.contains(&5));
    }

    #[test]
    fn a_footprint_without_a_name_or_of_another_kind_is_refused() {
        let mut ids = crate::sequential_ids().unwrap();
        let s = KicadSettings::default();
        let e = read_footprint(b"(footprint)", &s, &mut ids).unwrap_err();
        assert!(e.code.is_some());
        let e = read_footprint(b"(kicad_sch (version 1))", &s, &mut ids).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-003"));
        let e = read_footprint(b"(footprint \"A\" (pad \"1\"", &s, &mut ids).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-004"));
        let e = read_footprint(&[0x28, 0xff, 0xfe], &s, &mut ids).unwrap_err();
        assert!(e.code.is_some());
    }

    #[test]
    fn a_file_that_is_not_utf8_is_read_with_a_note() {
        let bytes = b"(footprint \"A\xe9B\" (version 20211014) (pad \"1\" smd rect (at 0 0) (size 1 1) (layers \"F.Cu\")))".to_vec();
        let mut ids = crate::sequential_ids().unwrap();
        let fp = read_footprint(&bytes, &KicadSettings::default(), &mut ids).unwrap();
        assert!(fp
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-012")));
        assert!(fp.footprint.name.starts_with('A'));
    }

    #[test]
    fn nets_are_read_in_the_three_forms() {
        let s = KicadSettings::default();
        let root = parse("(a (net 3 \"GND\") (net \"VCC\") (net 7) (net))", &s).unwrap();
        let nets: Vec<Option<NetRef>> = root.children("net").map(net_ref).collect();
        assert_eq!(
            nets[0],
            Some(NetRef {
                id: Some(3),
                name: Some("GND".into())
            })
        );
        assert_eq!(
            nets[1],
            Some(NetRef {
                id: None,
                name: Some("VCC".into())
            })
        );
        assert_eq!(
            nets[2],
            Some(NetRef {
                id: Some(7),
                name: None
            })
        );
        assert_eq!(nets[3], None);
    }
}
