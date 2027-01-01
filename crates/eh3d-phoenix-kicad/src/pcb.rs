// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/pcb.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Boards: a `.kicad_pcb` file read into the board model.
//!
//! What is read: the layer table (and from it the order of the copper layers), the nets, the
//! footprints with their pads and the net of each pad, the tracks (straight pieces and arcs, joined
//! into runs of one net, layer and width), the vias, the zones (outline and clearance), the
//! outline drawn on `Edge.Cuts`, the lines and texts drawn on the silkscreen layers, and the aligned
//! and orthogonal dimensions of KiCad 6 and later on a documentation layer. All lengths become
//! integer nanometres and the y axis is turned to point up.
//!
//! Not kept: the setup (stack-up, rules, plot settings), the filled copper of zones (it is
//! computed again by the tool), keep-out zones other than the ones that keep the pour out (those become cutouts of the zones they lie in), zones and tracks without a net, graphics on layers
//! other than the outline and the silkscreen, dimensions of other kinds (leaders, centre marks)
//! and in the format of KiCad 5, groups, images and the 3D models.

use std::collections::BTreeMap;

use eh3d_diagnostic::Diagnostic;
use eh3d_phoenix_board::connectivity::point_in_polygon;
use eh3d_phoenix_board::{
    join_ends, placed_point, pours_in_conflict, text_origin, Board, Component, Dimension,
    DimensionKind, HAlign, Id, LayerKind, Net, OutlineArc, PadNet, Segment, Side, SilkItem, Track,
    VAlign, Via, Zone,
};
use eh3d_phoenix_board::{ZoneConnection, ZoneRelief};
use eh3d_phoenix_hub::QualityReport;
use eh3d_phoenix_model::{Nm, Point, Udeg};

use crate::arcs::ArcGeom;
use crate::conv::{
    at_args, check_root, decode, length_arg, stroke_width, to_model, udeg_text, xy_args, Ctx, P,
};
use crate::error::KicadError;
use crate::footprint::{
    build_footprint, net_ref, on_fabrication_layer, parse_footprint, removes_unused_rings,
    FootprintDef, Margins, NetRef,
};
use crate::layers::{meaning, LayerMap};
use crate::project::NetClassLimits;
use crate::settings::KicadSettings;
use crate::sexpr::{parse, Node};

/// The straight pieces per quarter turn of an arc of a zone, a keep-out or a drawn polygon, for
/// each piece per quarter of the outline.
const ZONE_ARC_FINENESS: usize = 4;

/// A board read into the model.
#[derive(Debug, Clone)]
pub struct ReadPcb {
    /// The board.
    pub board: Board,
    /// The version the file declares.
    pub version: String,
    /// The program that wrote the file.
    pub generator: String,
    /// The net classes the board file holds (KiCad 4 and 5 keep them in the board). Read only when
    /// the setting `legacy_formats` is on; otherwise they are counted as not read and this is
    /// empty.
    pub net_classes: Vec<NetClassLimits>,
    /// The names of the nets that each class of `net_classes` holds (`add_net`), in the same
    /// order; the vector has as many items as `net_classes`.
    pub net_class_nets: Vec<Vec<String>>,
    /// What was kept, changed and dropped.
    pub quality: QualityReport,
    /// What was found, in order.
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Default)]
struct NetTable {
    by_id: BTreeMap<i64, Id>,
    by_name: BTreeMap<String, Id>,
}

impl NetTable {
    fn create(&mut self, board: &mut Board, ctx: &mut Ctx, name: &str) -> Id {
        if let Some(id) = self.by_name.get(name) {
            return *id;
        }
        let id = ctx.id();
        board.nets.insert(
            id,
            Net {
                name: name.to_owned(),
            },
        );
        self.by_name.insert(name.to_owned(), id);
        id
    }

    fn declare(&mut self, board: &mut Board, ctx: &mut Ctx, number: i64, name: &str) {
        if number == 0 || name.is_empty() {
            return;
        }
        let id = self.create(board, ctx, name);
        self.by_id.insert(number, id);
    }

    fn resolve(
        &mut self,
        board: &mut Board,
        ctx: &mut Ctx,
        node: &Node,
        net: &NetRef,
    ) -> Option<Id> {
        if let Some(number) = net.id {
            if let Some(id) = self.by_id.get(&number) {
                return Some(*id);
            }
            if number == 0 {
                return None;
            }
        }
        match &net.name {
            Some(name) if !name.is_empty() => {
                let id = self.create(board, ctx, name);
                if let Some(number) = net.id {
                    self.by_id.insert(number, id);
                }
                Some(id)
            }
            Some(_) => None,
            None => {
                if let Some(number) = net.id {
                    ctx.missing(node, &format!("net {number} is not in the net table"));
                }
                None
            }
        }
    }
}

/// A drawn shape in the orientation of the model.
pub(crate) enum Shape {
    Line(Point, Point),
    Arc(ArcGeom, Point, Point),
    Ring(Vec<Point>),
    /// A circle as the ring it is cut into: four times the same number of points, the first on
    /// its right, counter-clockwise.
    Circle(Vec<Point>),
}

/// A drawn shape as the pieces of a silkscreen stroke, with its arcs kept as arcs.
pub(crate) fn shape_path(shape: Shape) -> Vec<Segment> {
    let closed = |points: &[Point]| -> Vec<Segment> {
        (0..points.len())
            .map(|i| Segment::Line {
                start: points[i],
                end: points[(i + 1) % points.len()],
            })
            .collect()
    };
    match shape {
        Shape::Line(start, end) => vec![Segment::Line { start, end }],
        Shape::Arc(geometry, start, end) => match geometry.sweep_udeg() {
            Some(sweep) => vec![Segment::Arc { start, end, sweep }],
            None => vec![Segment::Line { start, end }],
        },
        Shape::Ring(points) => closed(&points),
        Shape::Circle(points) => {
            let quarter = points.len() / 4;
            match Udeg::new(90_000_000) {
                Ok(sweep) if quarter > 0 && points.len() % 4 == 0 => (0..4)
                    .map(|i| Segment::Arc {
                        start: points[i * quarter],
                        end: points[(i + 1) % 4 * quarter],
                        sweep,
                    })
                    .collect(),
                _ => closed(&points),
            }
        }
    }
}

struct Pending {
    net: Id,
    layer: Id,
    width: Nm,
    path: Vec<Segment>,
}

struct Reader {
    board: Board,
    layers: LayerMap,
    nets: NetTable,
    footprints: BTreeMap<String, (Id, Vec<Id>)>,
    pending: Option<Pending>,
    edge: Vec<Shape>,
    pads: usize,
    footprint_extras: usize,
    /// The rule areas that keep the pour out (layers and ring), until the zones are all read.
    pour_keepouts: Vec<(Vec<Id>, Vec<Point>)>,
    /// The mask and paste margins of the setup of the board.
    setup: Margins,
}

/// Whether `p` is inside the ring or on its edge.
fn inside_or_on(ring: &[Point], p: Point) -> bool {
    let (px, py) = (i128::from(p.x_nm.get()), i128::from(p.y_nm.get()));
    let mut inside = false;
    for (i, a) in ring.iter().enumerate() {
        let b = &ring[(i + 1) % ring.len()];
        let (ax, ay) = (i128::from(a.x_nm.get()), i128::from(a.y_nm.get()));
        let (bx, by) = (i128::from(b.x_nm.get()), i128::from(b.y_nm.get()));
        let cross = (bx - ax) * (py - ay) - (by - ay) * (px - ax);
        if cross == 0
            && px >= ax.min(bx)
            && px <= ax.max(bx)
            && py >= ay.min(by)
            && py <= ay.max(by)
        {
            return true;
        }
        if (ay > py) != (by > py) {
            // the edge crosses the horizontal line of the point: is the crossing to its right?
            let left = (px - ax) * (by - ay) < (bx - ax) * (py - ay);
            if (by > ay) == left {
                inside = !inside;
            }
        }
    }
    inside
}

fn warn_filled_silk(ctx: &mut Ctx) {
    ctx.warn(
        "filled shape on the silkscreen",
        "only its border is drawn, the inside stays empty",
    );
}

/// A rule area that cannot be kept: counted, and said, as the copper may now go into it.
fn lose_keepout(ctx: &mut Ctx) {
    ctx.lose("keep-out zones", 1);
    ctx.warn(
        "keep-out zone",
        "it is not kept: copper can be poured and routed where the design forbids it",
    );
}

fn model_points(points: &[P]) -> Option<Vec<Point>> {
    points.iter().map(|p| to_model(*p)).collect()
}

/// The corners of the `pts` of a polygon in the orientation of the model, with its arcs cut into
/// straight pieces. `None` when a point cannot be used.
pub(crate) fn ring_points(node: &Node, steps: usize) -> Option<Vec<Point>> {
    let mut out: Vec<Point> = Vec::new();
    for item in node.child("pts")?.args() {
        match item.head() {
            Some("xy") => out.push(to_model(xy_args(item)?)?),
            Some("arc") => {
                let start = item.child("start").and_then(xy_args)?;
                let mid = item.child("mid").and_then(xy_args)?;
                let end = item.child("end").and_then(xy_args)?;
                out.push(to_model(start)?);
                if let Some(arc) = ArcGeom::through(start, mid, end) {
                    out.extend(arc.inner_points(steps.saturating_mul(ZONE_ARC_FINENESS)));
                }
                out.push(to_model(end)?);
            }
            _ => {}
        }
    }
    out.dedup();
    Some(out)
}

fn xy_list(node: &Node) -> Vec<P> {
    node.child("pts")
        .map(|pts| pts.children("xy").filter_map(xy_args).collect())
        .unwrap_or_default()
}

fn area2(ring: &[Point]) -> i128 {
    let mut sum: i128 = 0;
    for (i, a) in ring.iter().enumerate() {
        let b = &ring[(i + 1) % ring.len()];
        sum += i128::from(a.x_nm.get()) * i128::from(b.y_nm.get())
            - i128::from(b.x_nm.get()) * i128::from(a.y_nm.get());
    }
    sum.abs()
}

/// A board file holds the pads of a footprint on the bottom side as they lie on that side, while
/// the model holds the footprint as it is in the library and mirrors it when it places it on the
/// bottom (`pad_position`). So the pads of such a footprint are mirrored back: x is negated and the
/// turn of each pad is reversed, which is the inverse of what the writer does.
fn unflip(footprint: &mut eh3d_phoenix_board::Footprint) {
    for pad in footprint.pads.values_mut() {
        if let Ok(at) = Point::from_nm(-pad.at.x_nm.get(), pad.at.y_nm.get()) {
            pad.at = at;
        }
        if let Ok(turn) = Udeg::new((-pad.rotation.get()).rem_euclid(360_000_000)) {
            pad.rotation = turn;
        }
        pad.copper = pad.copper.take().map(|c| c.mirrored());
    }
}

/// The signature of a footprint without its nets and without the angle of the footprint, so that
/// placed copies of one footprint share one footprint of the model.
fn signature(def: &FootprintDef) -> String {
    let mut text = format!("{}|{}|{:?}|", def.name, def.bottom, def.net_ties);
    for art in &def.copper_art {
        text.push_str(&format!(
            "{}/{:?}/{}/{};",
            art.layer, art.points, art.width, art.filled
        ));
    }
    for pad in &def.pads {
        let relative = (pad.angle_udeg - def.angle_udeg) % 360_000_000;
        text.push_str(&format!(
            "{}/{}/{}/{:?}/{}/{:?}/{:?}/{:?}/{:?}/{}/{:?}/{:?}/{:?};",
            pad.number,
            pad.kind,
            pad.shape,
            pad.at,
            relative,
            pad.size,
            pad.drill,
            pad.slot,
            pad.offset,
            pad.roundness,
            pad.layers,
            pad.margins.or(def.margins),
            pad.form
        ));
    }
    text
}

impl Reader {
    fn flush(&mut self, ctx: &mut Ctx) {
        if let Some(p) = self.pending.take() {
            let id = ctx.id();
            self.board.tracks.insert(
                id,
                Track {
                    net: p.net,
                    layer: p.layer,
                    width: p.width,
                    path: p.path,
                },
            );
        }
    }

    fn push_segment(&mut self, net: Id, layer: Id, width: Nm, segment: Segment, ctx: &mut Ctx) {
        if let Some(p) = &mut self.pending {
            if p.net == net
                && p.layer == layer
                && p.width == width
                && p.path.last().map(Segment::end) == Some(segment.start())
            {
                p.path.push(segment);
                return;
            }
        }
        self.flush(ctx);
        self.pending = Some(Pending {
            net,
            layer,
            width,
            path: vec![segment],
        });
    }

    fn layer_of(&mut self, node: &Node, ctx: &mut Ctx) -> Option<Id> {
        let mut name = node.child("layer").and_then(|l| l.arg_text(0));
        // a track that also opens the solder mask names its layers as a list
        if let Some(list) = node.child("layers").filter(|_| name.is_none()) {
            let names: Vec<&str> = list.args().iter().filter_map(|l| l.text()).collect();
            name = names.iter().copied().find(|n| n.ends_with(".Cu"));
            if names.iter().any(|n| n.ends_with(".Mask")) {
                ctx.warn(
                    "track with an opening of the solder mask",
                    "the mask files do not have it",
                );
            }
        }
        match name {
            Some(name) => Some(self.layers.intern(name, ctx)),
            None => {
                ctx.invalid(node, "item", "it names no layer");
                None
            }
        }
    }

    fn track_piece(&mut self, node: &Node, arc: bool, ctx: &mut Ctx) {
        let start = node.child("start").and_then(xy_args);
        let end = node.child("end").and_then(xy_args);
        let width = length_arg(node.child("width")).and_then(|w| Nm::new(w).ok());
        let (Some(start), Some(end), Some(width)) = (start, end, width) else {
            ctx.invalid(
                node,
                "track",
                "start, end or width is missing or not a number",
            );
            return;
        };
        let Some(layer) = self.layer_of(node, ctx) else {
            return;
        };
        let net = match node.child("net").and_then(net_ref) {
            Some(r) => self.nets.resolve(&mut self.board, ctx, node, &r),
            None => None,
        };
        let Some(net) = net else {
            ctx.lose("tracks without a net", 1);
            // it is copper of the design, as a zone without a net is: the person has to know
            ctx.warn(
                "track without a net",
                "its copper is not in the fabrication files",
            );
            return;
        };
        let (Some(a), Some(b)) = (to_model(start), to_model(end)) else {
            ctx.invalid(node, "track", "a point is outside the range of the model");
            return;
        };
        let mut segment = Segment::Line { start: a, end: b };
        if arc {
            let geometry = node
                .child("mid")
                .and_then(xy_args)
                .and_then(|mid| ArcGeom::through(start, mid, end));
            match geometry.and_then(|g| g.sweep_udeg()) {
                Some(sweep) if a != b => {
                    segment = Segment::Arc {
                        start: a,
                        end: b,
                        sweep,
                    };
                }
                _ => ctx.simplify(
                    "track arc without a usable circle",
                    "read as a straight piece between its ends",
                ),
            }
        }
        self.push_segment(net, layer, width, segment, ctx);
    }

    fn via(&mut self, node: &Node, ctx: &mut Ctx) {
        let at = node.child("at").and_then(xy_args).and_then(to_model);
        let size = length_arg(node.child("size")).and_then(|v| Nm::new(v).ok());
        let drill = length_arg(node.child("drill")).and_then(|v| Nm::new(v).ok());
        let (Some(at), Some(diameter), Some(drill)) = (at, size, drill) else {
            ctx.invalid(
                node,
                "via",
                "position, size or drill is missing or not a number",
            );
            return;
        };
        let mut ends: Vec<Id> = Vec::new();
        if let Some(list) = node.child("layers") {
            for l in list.args() {
                if let Some(name) = l.text() {
                    ends.extend(self.layers.expand(name, ctx));
                }
            }
        }
        let (Some(from_layer), Some(to_layer)) = (ends.first().copied(), ends.last().copied())
        else {
            ctx.invalid(node, "via", "it names no layers");
            return;
        };
        let net = match node.child("net").and_then(net_ref) {
            Some(r) => self.nets.resolve(&mut self.board, ctx, node, &r),
            None => None,
        };
        let Some(net) = net else {
            ctx.lose("vias without a net", 1);
            ctx.warn(
                "via without a net",
                "its copper and its hole are not in the fabrication files",
            );
            return;
        };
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
        let id = ctx.id();
        self.board.vias.insert(
            id,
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

    /// The layers a zone names, by `layer` or `layers`.
    fn zone_layers(&mut self, node: &Node, ctx: &mut Ctx) -> Vec<Id> {
        let mut layer_ids: Vec<Id> = Vec::new();
        if let Some(l) = node.child("layer").and_then(|l| l.arg_text(0)) {
            layer_ids.extend(self.layers.expand(l, ctx));
        }
        if let Some(list) = node.child("layers") {
            for l in list.args() {
                if let Some(name) = l.text() {
                    layer_ids.extend(self.layers.expand(name, ctx));
                }
            }
        }
        layer_ids
    }

    /// A rule area that keeps the pour out and allows tracks, vias and pads is a cutout of the
    /// pours it lies in; any other kind of keep-out area is counted as lost.
    fn keepout(&mut self, node: &Node, keepout: &Node, ctx: &mut Ctx) {
        let word = |name: &str| keepout.child(name).and_then(|n| n.arg_text(0));
        let keeps_pour_only = word("copperpour") == Some("not_allowed")
            && word("tracks") == Some("allowed")
            && word("vias") == Some("allowed")
            && word("pads") == Some("allowed");
        let steps = ctx.settings.outline_arc_steps_per_quarter;
        let ring: Option<Vec<Point>> = node
            .child("polygon")
            .and_then(|polygon| ring_points(polygon, steps))
            .filter(|r| r.len() >= 3);
        let layers = self.zone_layers(node, ctx);
        match ring {
            Some(ring) if keeps_pour_only && !layers.is_empty() => {
                self.pour_keepouts.push((layers, ring));
            }
            _ => lose_keepout(ctx),
        }
    }

    /// Gives each rule area that keeps the pour out to the zones of its layers that it lies in.
    fn attach_pour_keepouts(&mut self, ctx: &mut Ctx) {
        let mut budget = ctx.settings.max_keepout_checks;
        for (layers, ring) in std::mem::take(&mut self.pour_keepouts) {
            let mut attached = false;
            for zone in self.board.zones.values_mut() {
                if !layers.contains(&zone.layer) {
                    continue;
                }
                let cost = (ring.len() as u64).saturating_mul(zone.outline.len() as u64);
                if cost > budget {
                    budget = 0;
                    ctx.ignore("keep-out assignment (over max_keepout_checks)");
                    continue;
                }
                budget -= cost;
                let inside = ring.iter().all(|p| inside_or_on(&zone.outline, *p));
                if inside {
                    zone.cutouts.push(ring.clone());
                    attached = true;
                }
            }
            if attached {
                ctx.keep("zone cutouts", 1);
            } else {
                lose_keepout(ctx);
            }
        }
    }

    fn zone(&mut self, node: &Node, ctx: &mut Ctx) {
        if let Some(keepout) = node.child("keepout") {
            self.keepout(node, keepout, ctx);
            return;
        }
        ctx.lose(
            "filled copper of zones (computed again by the tool)",
            node.children("filled_polygon").count(),
        );
        let net = match node.child("net").and_then(net_ref) {
            Some(mut r) => {
                if r.name.is_none() {
                    r.name = node
                        .child("net_name")
                        .and_then(|n| n.arg_text(0))
                        .map(str::to_owned);
                }
                self.nets.resolve(&mut self.board, ctx, node, &r)
            }
            None => None,
        };
        let Some(net) = net else {
            ctx.lose("zones without a net", 1);
            ctx.warn(
                "zone without a net",
                "its copper or opening is not in the fabrication files",
            );
            return;
        };
        let fill = node.child("fill");
        let hatched = fill
            .and_then(|f| f.child("mode"))
            .and_then(|m| m.arg_text(0))
            == Some("hatch");
        if hatched {
            if !ctx.settings.hatched_zones_solid {
                ctx.lose("hatched zones", 1);
                ctx.warn(
                    "hatched zone",
                    "left out, solid copper would fill the gaps of the hatch (hatched_zones_solid)",
                );
                return;
            }
            ctx.warn("hatched zone", "read as solid copper (hatched_zones_solid)");
        }
        if fill.is_some_and(|f| f.child("smoothing").is_some()) {
            ctx.warn(
                "zone with smoothed corners",
                "the corners are read as drawn, with more copper",
            );
        }
        if node.child("connect_pads").and_then(|c| c.arg_text(0)) == Some("thru_hole_only") {
            ctx.warn(
                "zone that joins surface pads solid and only drilled pads with spokes",
                "it is read with the default pad connection",
            );
        }
        let relief = ZoneRelief {
            connection: match node.child("connect_pads").and_then(|c| c.arg_text(0)) {
                Some("yes") => Some(ZoneConnection::Solid),
                Some("no") => Some(ZoneConnection::None),
                _ => None,
            },
            thermal_gap: length_arg(fill.and_then(|f| f.child("thermal_gap")))
                .filter(|v| *v > 0)
                .and_then(|v| Nm::new(v).ok()),
            spoke_width: length_arg(fill.and_then(|f| f.child("thermal_bridge_width")))
                .filter(|v| *v > 0)
                .and_then(|v| Nm::new(v).ok()),
            spokes: None,
        };
        let steps = ctx.settings.outline_arc_steps_per_quarter;
        // the first polygon is the outline and the ones after it are its holes
        let mut polygons = node
            .children("polygon")
            .map(|polygon| ring_points(polygon, steps));
        let outline: Option<Vec<Point>> = polygons.next().flatten();
        let holes: Vec<Vec<Point>> = polygons.flatten().filter(|h| h.len() >= 3).collect();
        let Some(outline) = outline.filter(|o| o.len() >= 3) else {
            ctx.invalid(
                node,
                "zone",
                "it has no outline of three or more usable points",
            );
            return;
        };
        let clearance = length_arg(
            node.child("connect_pads")
                .and_then(|c| c.child("clearance")),
        )
        .or_else(|| length_arg(node.child("clearance")))
        .and_then(|c| Nm::new(c).ok());
        let clearance = match clearance {
            Some(c) => c,
            None => {
                ctx.simplify("zone without a clearance", "the clearance is read as zero");
                Nm::ZERO
            }
        };
        let layer_ids = self.zone_layers(node, ctx);
        if layer_ids.is_empty() {
            ctx.invalid(node, "zone", "it names no layer");
            return;
        }
        // a zone of a higher priority keeps its copper where zones of different nets overlap
        let priority = node
            .child("priority")
            .and_then(|p| p.arg_text(0))
            .and_then(|p| p.trim().parse::<i32>().ok())
            .unwrap_or(0);
        for layer in layer_ids {
            let id = ctx.id();
            self.board.zones.insert(
                id,
                Zone {
                    net,
                    layer,
                    outline: outline.clone(),
                    clearance,
                    cutouts: holes.clone(),
                },
            );
            self.board.set_zone_priority(id, priority);
            self.board.set_zone_relief(id, relief);
        }
    }

    fn footprint(&mut self, node: &Node, ctx: &mut Ctx) {
        let Some(def) = parse_footprint(node, ctx) else {
            return;
        };
        let key = signature(&def);
        if !self.footprints.contains_key(&key) {
            let mut built = build_footprint(&def, self.setup, &mut self.layers, ctx);
            if def.bottom {
                unflip(&mut built.footprint);
            }
            let id = ctx.id();
            let ties = crate::footprint::tie_groups_of(&def.net_ties, &built.footprint);
            self.board.footprints.insert(id, built.footprint);
            if !ties.is_empty() {
                let mut copper = built.tie_copper;
                if def.bottom {
                    for piece in &mut copper {
                        for p in &mut piece.points {
                            if let Ok(back) = Point::from_nm(-p.x_nm.get(), p.y_nm.get()) {
                                *p = back;
                            }
                        }
                    }
                }
                self.board.set_tie_copper(id, copper);
            }
            self.board.set_net_ties(id, ties);
            self.footprints.insert(key.clone(), (id, built.pad_ids));
        }
        let read = if ctx.settings.footprint_silk {
            self.footprint_silk(node, &def, ctx)
        } else {
            0
        };
        self.footprint_extras += def.extras.saturating_sub(read);
        let Some((footprint, pad_ids)) = self.footprints.get(&key).cloned() else {
            return;
        };
        // the pads of every placed part are counted, also when its footprint was built for an earlier one
        self.pads += pad_ids.len();
        let Some(at) = to_model(def.at) else {
            ctx.invalid(node, "footprint position", "outside the range of the model");
            return;
        };
        let component = ctx.id();
        self.board.components.insert(
            component,
            Component {
                refdes: def.reference.clone(),
                value: def.value.clone(),
                symbol: None,
                footprint,
                at,
                rotation: Udeg::new(def.angle_udeg).unwrap_or(Udeg::ZERO),
                side: if def.bottom { Side::Bottom } else { Side::Top },
            },
        );
        for (pad, pad_id) in def.pads.iter().zip(pad_ids.iter()) {
            let Some(net) = &pad.net else {
                continue;
            };
            if let Some(net_id) = self.nets.resolve(&mut self.board, ctx, node, net) {
                self.board.pad_nets.push(PadNet {
                    component,
                    pad: *pad_id,
                    net: net_id,
                });
            }
        }
    }

    /// Reads the silkscreen drawings and texts of one placed footprint as silkscreen of the
    /// board, and says how many of the items counted as extras of the footprint were read. The
    /// positions of a footprint in a board file are relative to it and not turned; the angles of
    /// its texts are the ones on the board.
    fn footprint_silk(&mut self, node: &Node, def: &FootprintDef, ctx: &mut Ctx) -> usize {
        let Some(origin) = to_model(def.at) else {
            return 0;
        };
        let turn = Udeg::new(def.angle_udeg).unwrap_or(Udeg::ZERO);
        let place = |local: Point| placed_point(origin, local, turn, false);
        let mut read = 0usize;
        for child in node.args() {
            let Some(head) = child.head() else {
                continue;
            };
            let Some(layer_name) = child.child("layer").and_then(|l| l.arg_text(0)) else {
                continue;
            };
            if meaning(layer_name).0 != LayerKind::Silkscreen {
                continue;
            }
            if self.board.silkscreen.len() >= ctx.settings.max_items {
                ctx.ignore("silkscreen item (over max_items)");
                break;
            }
            match head {
                "fp_line" | "fp_arc" | "fp_circle" | "fp_rect" | "fp_poly" => {
                    let gr = match head {
                        "fp_line" => "gr_line",
                        "fp_arc" => "gr_arc",
                        "fp_circle" => "gr_circle",
                        "fp_rect" => "gr_rect",
                        _ => "gr_poly",
                    };
                    let width = stroke_width(child)
                        .and_then(|w| Nm::new(w).ok())
                        .filter(|w| w.get() > 0);
                    if crate::footprint::is_filled(child) {
                        warn_filled_silk(ctx);
                    }
                    let (Some(shape), Some(width)) = (self.shape(child, gr, ctx), width) else {
                        ctx.warn(
                            "silkscreen shape of a footprint without a usable line",
                            "it is not drawn",
                        );
                        continue;
                    };
                    let path: Option<Vec<Segment>> = shape_path(shape)
                        .into_iter()
                        .map(|piece| match piece {
                            Segment::Line { start, end } => place(start)
                                .zip(place(end))
                                .map(|(start, end)| Segment::Line { start, end }),
                            Segment::Arc { start, end, sweep } => place(start)
                                .zip(place(end))
                                .map(|(start, end)| Segment::Arc { start, end, sweep }),
                        })
                        .collect();
                    let Some(path) = path.filter(|p| !p.is_empty()) else {
                        continue;
                    };
                    let layer = self.layers.intern(layer_name, ctx);
                    let id = ctx.id();
                    self.board
                        .silkscreen
                        .insert(id, SilkItem::Stroke { layer, width, path });
                    read += 1;
                }
                "fp_text" | "property" => {
                    if is_hidden(child) {
                        continue;
                    }
                    // the reference and the value are not counted as extras
                    let field = child.arg_text(0).unwrap_or("");
                    let counted = !matches!(field, "reference" | "value" | "Reference" | "Value");
                    let written = child.arg_text(1).unwrap_or("");
                    let text = written
                        .replace("${REFERENCE}", &def.reference)
                        .replace("%R", &def.reference)
                        .replace("${VALUE}", &def.value)
                        .replace("%V", &def.value);
                    let at = child.child("at").and_then(at_args);
                    let font = child.child("effects").and_then(|e| e.child("font"));
                    let size = font.and_then(|f| f.child("size")).and_then(xy_args);
                    let (Some((local, angle)), Some((height, _))) = (at, size) else {
                        continue;
                    };
                    let thickness = font
                        .and_then(|f| length_arg(f.child("thickness")))
                        .filter(|t| *t > 0)
                        .unwrap_or(height / 8);
                    let (Some(anchor), Ok(height), Ok(stroke), Ok(rotation)) = (
                        to_model(local).and_then(place),
                        Nm::new(height),
                        Nm::new(thickness),
                        Udeg::new(angle),
                    ) else {
                        continue;
                    };
                    if text.is_empty() || height.get() <= 0 || stroke.get() <= 0 {
                        continue;
                    }
                    let mirrored = layer_name.starts_with("B.");
                    let (h, v) = justification(child);
                    let Some(at) = text_origin(anchor, &text, height, rotation, mirrored, h, v)
                    else {
                        continue;
                    };
                    let layer = self.layers.intern(layer_name, ctx);
                    let id = ctx.id();
                    self.board.silkscreen.insert(
                        id,
                        SilkItem::Text {
                            layer,
                            at,
                            text,
                            height,
                            stroke,
                            rotation,
                            mirrored,
                        },
                    );
                    read += usize::from(counted);
                }
                _ => {}
            }
        }
        if read > 0 {
            ctx.keep("silkscreen items of footprints", read);
        }
        read
    }

    /// The shape of a `gr_*` item, in the orientation of the model.
    fn shape(&self, node: &Node, head: &str, ctx: &mut Ctx) -> Option<Shape> {
        let steps = ctx.settings.outline_arc_steps_per_quarter;
        let found = match head {
            "gr_line" => {
                let a = node.child("start").and_then(xy_args).and_then(to_model);
                let b = node.child("end").and_then(xy_args).and_then(to_model);
                a.zip(b).map(|(a, b)| Shape::Line(a, b))
            }
            "gr_rect" => {
                let a = node.child("start").and_then(xy_args);
                let b = node.child("end").and_then(xy_args);
                a.zip(b).and_then(|(a, b)| {
                    model_points(&[(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1)]).map(Shape::Ring)
                })
            }
            "gr_circle" => {
                let c = node.child("center").and_then(xy_args);
                let e = node.child("end").and_then(xy_args);
                c.zip(e).and_then(|(c, e)| {
                    let arc = ArcGeom::from_centre(c, e, 360_000_000)?;
                    let n = (steps * 4).max(4);
                    let points: Vec<Point> = (0..n)
                        .filter_map(|k| arc.point_at(k as f64 / n as f64))
                        .collect();
                    (points.len() == n).then_some(Shape::Circle(points))
                })
            }
            "gr_poly" => ring_points(node, steps)
                .filter(|p| p.len() >= 3)
                .map(Shape::Ring),
            "gr_arc" => {
                let start = node.child("start").and_then(xy_args);
                let end = node.child("end").and_then(xy_args);
                match node.child("mid").and_then(xy_args) {
                    Some(mid) => start.zip(end).and_then(|(s, e)| {
                        let g = ArcGeom::through(s, mid, e)?;
                        Some(Shape::Arc(g, to_model(s)?, to_model(e)?))
                    }),
                    None => {
                        let angle = node
                            .child("angle")
                            .and_then(|a| a.arg_text(0))
                            .and_then(udeg_text);
                        // the older form: the start is the centre, the end the start of the arc,
                        // and a positive angle turns clockwise as seen
                        start.zip(end).zip(angle).and_then(|((c, s), a)| {
                            let g = ArcGeom::from_centre(c, s, a.checked_neg()?)?;
                            Some(Shape::Arc(g, g.point_at(0.0)?, g.point_at(1.0)?))
                        })
                    }
                }
            }
            _ => None,
        };
        if found.is_none() {
            ctx.invalid(node, head, "its geometry is missing or not usable");
        }
        found
    }

    /// A dimension of KiCad 6 or later: the aligned, the orthogonal and the radial kinds on a
    /// documentation layer (a radial one is the radius: `pts` holds the centre and a point of the
    /// circle, and `leader_length` how far the leader goes on beyond it; the form has not been
    /// compared with KiCad). The sign of the height follows the rule that the writer of this crate uses (the
    /// height is the offset of the dimension line turned to the right of the model, y being
    /// turned); it has not been compared with KiCad.
    fn dimension(&mut self, node: &Node, ctx: &mut Ctx) {
        let kind = match node.child("type").and_then(|t| t.arg_text(0)) {
            Some("aligned") => DimensionKind::Aligned,
            Some("radial") => DimensionKind::Radius,
            Some("orthogonal") => match node.child("orientation").and_then(|o| o.arg_text(0)) {
                Some("1") => DimensionKind::Vertical,
                _ => DimensionKind::Horizontal,
            },
            Some(_) => {
                ctx.lose("dimensions of other kinds (leaders, centre marks)", 1);
                return;
            }
            None => {
                ctx.lose("dimensions in the format of KiCad 5", 1);
                return;
            }
        };
        let Some(layer_name) = node.child("layer").and_then(|l| l.arg_text(0)) else {
            ctx.invalid(node, "dimension", "it names no layer");
            return;
        };
        if meaning(layer_name).0 != LayerKind::Documentation {
            ctx.lose("dimensions on layers that are not documentation layers", 1);
            return;
        }
        let points = xy_list(node);
        let (Some(a), Some(b)) = (points.first().copied(), points.get(1).copied()) else {
            ctx.invalid(node, "dimension", "it has no two points");
            return;
        };
        let height = length_arg(node.child("height")).unwrap_or(0);
        let font = node
            .child("gr_text")
            .and_then(|t| t.child("effects"))
            .and_then(|e| e.child("font"));
        let text_height = font
            .and_then(|f| f.child("size"))
            .and_then(xy_args)
            .map(|(h, _)| h)
            .filter(|h| *h > 0)
            .unwrap_or(1_500_000);
        let stroke = length_arg(node.child("style").and_then(|s| s.child("thickness")))
            .or_else(|| font.and_then(|f| length_arg(f.child("thickness"))))
            .filter(|t| *t > 0)
            .unwrap_or(150_000);
        let offset = match kind {
            DimensionKind::Vertical => Some(height),
            DimensionKind::Aligned | DimensionKind::Horizontal => height.checked_neg(),
            // a radial dimension has no height: its leader goes on beyond the circle
            DimensionKind::Radius => length_arg(node.child("leader_length")).map(|l| l.max(0)),
            DimensionKind::Diameter | DimensionKind::Angle => Some(0),
        };
        let (Some(from), Some(to), Some(offset), Ok(text_height), Ok(stroke)) = (
            to_model(a),
            to_model(b),
            offset.and_then(|o| Nm::new(o).ok()),
            Nm::new(text_height),
            Nm::new(stroke),
        ) else {
            ctx.invalid(
                node,
                "dimension",
                "a value is outside the range of the model",
            );
            return;
        };
        let layer = self.layers.intern(layer_name, ctx);
        let dimension = Dimension {
            layer,
            kind,
            from,
            to,
            third: None,
            offset,
            text_height,
            stroke,
        };
        if dimension.measures_nothing() {
            ctx.invalid(node, "dimension", "it measures nothing");
            return;
        }
        let id = ctx.id();
        self.board.dimensions.insert(id, dimension);
    }

    fn silk(&mut self, node: &Node, head: &str, layer_name: &str, ctx: &mut Ctx) {
        let layer = self.layers.intern(layer_name, ctx);
        if head == "gr_text" {
            let text = node.arg_text(0).unwrap_or("");
            let at = node.child("at").and_then(at_args);
            let size = node
                .child("effects")
                .and_then(|e| e.child("font"))
                .and_then(|f| f.child("size"))
                .and_then(xy_args);
            let (Some((place, angle)), Some((height, _))) = (at, size) else {
                ctx.invalid(node, "text", "position or size is missing or not a number");
                return;
            };
            let thickness = node
                .child("effects")
                .and_then(|e| e.child("font"))
                .and_then(|f| length_arg(f.child("thickness")))
                .filter(|t| *t > 0)
                .unwrap_or(height / 8);
            let (Some(point), Ok(height), Ok(stroke), Ok(rotation)) = (
                to_model(place),
                Nm::new(height),
                Nm::new(thickness),
                Udeg::new(angle),
            ) else {
                ctx.invalid(node, "text", "a value is outside the range of the model");
                return;
            };
            if height.get() <= 0 || stroke.get() <= 0 {
                ctx.invalid(node, "text", "the size is not above zero");
                return;
            }
            let mirrored = layer_name.starts_with("B.");
            let (h, v) = justification(node);
            let Some(origin) = text_origin(point, text, height, rotation, mirrored, h, v) else {
                ctx.invalid(node, "text", "a value is outside the range of the model");
                return;
            };
            let id = ctx.id();
            self.board.silkscreen.insert(
                id,
                SilkItem::Text {
                    layer,
                    at: origin,
                    text: text.to_owned(),
                    height,
                    stroke,
                    rotation,
                    mirrored,
                },
            );
            return;
        }
        let Some(shape) = self.shape(node, head, ctx) else {
            return;
        };
        if crate::footprint::is_filled(node) {
            warn_filled_silk(ctx);
        }
        let Some(width) = stroke_width(node)
            .and_then(|w| Nm::new(w).ok())
            .filter(|w| w.get() > 0)
        else {
            ctx.invalid(node, head, "its line width is missing or not above zero");
            return;
        };
        let path = shape_path(shape);
        let id = ctx.id();
        self.board
            .silkscreen
            .insert(id, SilkItem::Stroke { layer, width, path });
    }

    fn graphic(&mut self, node: &Node, head: &str, ctx: &mut Ctx) {
        let Some(layer_name) = node.child("layer").and_then(|l| l.arg_text(0)) else {
            ctx.invalid(node, head, "it names no layer");
            return;
        };
        if layer_name == "Edge.Cuts" {
            if self.edge.len() >= ctx.settings.max_items {
                ctx.ignore("outline piece (over max_items)");
            } else if let Some(shape) = self.shape(node, head, ctx) {
                self.edge.push(shape);
            }
            return;
        }
        if meaning(layer_name).0 == LayerKind::Silkscreen {
            self.silk(node, head, layer_name, ctx);
            return;
        }
        if on_fabrication_layer(node) {
            ctx.warn(
                "drawing or text on copper, mask or paste",
                "it is not in the fabrication files",
            );
        }
        ctx.lose(
            "graphics and texts on other layers (fabrication, courtyard, documentation, copper)",
            1,
        );
    }

    fn outline(&mut self, ctx: &mut Ctx) {
        let pieces = std::mem::take(&mut self.edge);
        chain_edge(pieces, &mut self.board, ctx);
    }
}

/// The outline from the pieces drawn on the edge layer: the largest closed ring, from a
/// rectangle, a circle, a polygon or lines and arcs that join end to end. What else was drawn
/// there (cut-outs, pieces that do not close) is counted as dropped.
pub(crate) fn chain_edge(pieces: Vec<Shape>, board: &mut Board, ctx: &mut Ctx) {
    let steps = ctx.settings.outline_arc_steps_per_quarter;
    let pieces = join_pieces(pieces, ctx);
    // how many pieces join each pair of points: an arc that is the only piece between its
    // two end points is kept as an arc of the outline (its end points are corners), any
    // other arc is cut into straight pieces
    let mut joins: BTreeMap<PointPair, usize> = BTreeMap::new();
    for shape in &pieces {
        if let Shape::Line(a, b) | Shape::Arc(_, a, b) = shape {
            *joins.entry(pair_key(a, b)).or_default() += 1;
        }
    }
    let mut rings: Vec<Vec<Point>> = Vec::new();
    let mut segments: Vec<(Point, Point)> = Vec::new();
    let mut arcs: Vec<KeptArc> = Vec::new();
    let mut circles: Vec<Vec<Point>> = Vec::new();
    // the points inside each kept arc, from where it starts: a ring holds only the ends, and
    // its chords leave out what lies in the round parts of the board
    let mut bulges: BTreeMap<PointPair, (Point, Vec<Point>)> = BTreeMap::new();
    for shape in pieces {
        match shape {
            Shape::Ring(points) => rings.push(points),
            Shape::Circle(points) => {
                circles.push(points.clone());
                rings.push(points);
            }
            Shape::Line(a, b) => segments.push((a, b)),
            Shape::Arc(geometry, a, b) => {
                let alone = joins.get(&pair_key(&a, &b)) == Some(&1);
                let sweep = geometry
                    .sweep_udeg()
                    .filter(|s| s.get() != 0 && s.get().abs() < 360_000_000);
                if let (true, true, Some(sweep)) = (alone, a != b, sweep) {
                    segments.push((a, b));
                    bulges.insert(pair_key(&a, &b), (a, geometry.inner_points(steps)));
                    arcs.push(KeptArc {
                        from: a,
                        to: b,
                        sweep,
                    });
                    continue;
                }
                let mut previous = a;
                for p in geometry.inner_points(steps) {
                    segments.push((previous, p));
                    previous = p;
                }
                segments.push((previous, b));
                ctx.transform("arcs of the outline (cut into straight pieces)", 1);
            }
        }
    }
    let total = rings.len() + segments.len();
    // every closed ring that the loose lines and arcs make when joined end to end (the outline and the openings)
    let (chains, open) = chain_rings(&segments);
    let mut unused = open;
    let mut candidates: Vec<Vec<Point>> = rings;
    candidates.extend(chains);
    let mut best: Option<Vec<Point>> = None;
    let mut others: Vec<Vec<Point>> = Vec::new();
    let round = |ring: &[Point]| -> Vec<Point> {
        let mut out = Vec::new();
        for (i, p) in ring.iter().enumerate() {
            let q = &ring[(i + 1) % ring.len()];
            out.push(*p);
            if let Some((from, inner)) = bulges.get(&pair_key(p, q)) {
                if from == p {
                    out.extend(inner.iter().copied());
                } else {
                    out.extend(inner.iter().rev().copied());
                }
            }
        }
        out
    };
    for ring in candidates {
        let larger = match &best {
            Some(current) => area2(&round(&ring)) > area2(&round(current)),
            None => true,
        };
        if larger {
            if let Some(previous) = best.replace(ring) {
                others.push(previous);
            }
        } else {
            others.push(ring);
        }
    }
    match best {
        Some(ring) => {
            // a closed ring inside the largest one is an opening of the board
            let mut cutouts: Vec<Vec<Point>> = Vec::new();
            let mut tested = 1usize;
            let area = round(&ring);
            for other in others {
                if tested >= ctx.settings.max_outline_rings {
                    ctx.ignore("outline ring (over max_outline_rings)");
                    unused += 1;
                    continue;
                }
                tested += 1;
                if other.len() >= 3 && other.iter().all(|p| point_in_polygon(*p, &area)) {
                    cutouts.push(other);
                } else {
                    ctx.warn(
                        "closed ring on the edge layer outside the outline",
                        "it is not cut out of the board",
                    );
                    unused += 1;
                }
            }
            ctx.lose(
                "outline pieces not used (cut-outs and pieces that do not close)",
                unused,
            );
            // the edges of the outline that are arcs are kept as arcs; the arcs are looked up
            // by the pair of points they join, so that the time does not grow with the number
            // of corners times the number of arcs
            let by_pair = index_arcs(&arcs);
            let outline_arcs = outline_arcs_of(&ring, &arcs, &by_pair);
            // the arcs of the openings are kept as arcs too, and a circle as four quarters
            let cutouts: Vec<(Vec<Point>, Vec<OutlineArc>)> = cutouts
                .into_iter()
                .map(|opening| match quarters_of(&opening, &circles) {
                    Some(quarters) => quarters,
                    None => {
                        let kept = outline_arcs_of(&opening, &arcs, &by_pair);
                        (opening, kept)
                    }
                })
                .collect();
            ctx.keep("outline points", ring.len());
            if !outline_arcs.is_empty() {
                ctx.keep("outline arcs", outline_arcs.len());
            }
            if !cutouts.is_empty() {
                ctx.keep("outline cutouts", cutouts.len());
            }
            board.outline = ring;
            board.outline_arcs = outline_arcs;
            board.outline_cutouts = Vec::new();
            board.cutout_arcs = Vec::new();
            for (points, kept) in cutouts {
                board.push_cutout(points, &kept);
            }
        }
        None => {
            if total > 0 {
                ctx.lose("outline pieces that do not close", total);
            }
        }
    }
}

/// Which point of a text its position names; the middle when the file does not say.
fn justification(node: &Node) -> (HAlign, VAlign) {
    let mut found = (HAlign::Center, VAlign::Center);
    let words = node.child("effects").and_then(|e| e.child("justify"));
    for word in words.into_iter().flat_map(|j| j.args()) {
        match word.text() {
            Some("left") => found.0 = HAlign::Left,
            Some("right") => found.0 = HAlign::Right,
            Some("top") => found.1 = VAlign::Top,
            Some("bottom") => found.1 = VAlign::Bottom,
            _ => {}
        }
    }
    found
}

/// Whether a text of a footprint is not shown: a `hide` word or list, on it or in its effects.
fn is_hidden(node: &Node) -> bool {
    let hides = |n: &Node| {
        n.args().iter().any(|a| a.text() == Some("hide"))
            || n.child("hide").is_some_and(|h| h.arg_text(0) != Some("no"))
    };
    hides(node) || node.child("effects").is_some_and(hides)
}

/// Moves the ends of the lines and arcs that are no further apart than the tolerance of the
/// settings to one place, so that they close; a line that has no length after that is left out.
fn join_pieces(mut pieces: Vec<Shape>, ctx: &mut Ctx) -> Vec<Shape> {
    let mut ends: Vec<Point> = Vec::new();
    for shape in &pieces {
        if let Shape::Line(a, b) | Shape::Arc(_, a, b) = shape {
            ends.push(*a);
            ends.push(*b);
        }
    }
    let moved = join_ends(&mut ends, ctx.settings.outline_join_tolerance_nm);
    if moved == 0 {
        return pieces;
    }
    ctx.transform(
        "ends of the outline moved to close it (within the tolerance)",
        moved,
    );
    let mut joined = ends.chunks(2);
    let mut collapsed = Vec::new();
    for (i, shape) in pieces.iter_mut().enumerate() {
        if let Shape::Line(a, b) | Shape::Arc(_, a, b) = shape {
            let Some(pair) = joined.next() else {
                break;
            };
            let had_length = *a != *b;
            *a = pair[0];
            *b = pair[1];
            if had_length && *a == *b && matches!(shape, Shape::Line(..)) {
                collapsed.push(i);
            }
        }
    }
    for i in collapsed.into_iter().rev() {
        pieces.remove(i);
    }
    pieces
}

/// Two points of a drawing in nanometres, the smaller first.
type PointPair = ((i64, i64), (i64, i64));

/// The key of the piece between two points, the same in both directions.
fn pair_key(a: &Point, b: &Point) -> PointPair {
    let (p, q) = ((a.x_nm.get(), a.y_nm.get()), (b.x_nm.get(), b.y_nm.get()));
    if p <= q {
        (p, q)
    } else {
        (q, p)
    }
}

/// An arc drawn on the edge layer that is the only piece between its end points.
struct KeptArc {
    from: Point,
    to: Point,
    sweep: Udeg,
}

impl KeptArc {
    /// The sweep of the arc when it is traced from `p` to `q`: as it is drawn when `p` is where it
    /// starts, the opposite when it is traced the other way, none when it joins other points.
    fn sweep_from(&self, p: Point, q: Point) -> Option<Udeg> {
        if self.from == p && self.to == q {
            Some(self.sweep)
        } else if self.from == q && self.to == p {
            Udeg::new(-self.sweep.get()).ok()
        } else {
            None
        }
    }
}

/// The kept arcs by the pair of points they join (the places in the list, in its order), the same
/// key in both directions.
type ArcIndex = BTreeMap<PointPair, Vec<usize>>;

/// The index of the kept arcs by the pair of points they join.
fn index_arcs(arcs: &[KeptArc]) -> ArcIndex {
    let mut by_pair: ArcIndex = BTreeMap::new();
    for (i, arc) in arcs.iter().enumerate() {
        by_pair
            .entry(pair_key(&arc.from, &arc.to))
            .or_default()
            .push(i);
    }
    by_pair
}

/// The edges of a ring that are arcs, each with the sweep as it is traced from the corner where the
/// edge starts.
fn outline_arcs_of(ring: &[Point], arcs: &[KeptArc], by_pair: &ArcIndex) -> Vec<OutlineArc> {
    let corners = ring.len();
    let mut out: Vec<OutlineArc> = Vec::new();
    for i in 0..corners {
        let (p, q) = (ring[i], ring[(i + 1) % corners]);
        let candidates = by_pair.get(&pair_key(&p, &q)).into_iter().flatten();
        if let Some(sweep) = candidates
            .map(|k| &arcs[*k])
            .find_map(|a| a.sweep_from(p, q))
        {
            out.push(OutlineArc {
                edge: i as u32,
                sweep,
            });
        }
    }
    out
}

/// The four corners and quarter arcs of an opening that is one of the circles.
fn quarters_of(opening: &[Point], circles: &[Vec<Point>]) -> Option<(Vec<Point>, Vec<OutlineArc>)> {
    let circle = circles.iter().find(|c| c.as_slice() == opening)?;
    let quarter = circle.len() / 4;
    if quarter == 0 || circle.len() % 4 != 0 {
        return None;
    }
    let sweep = Udeg::new(90_000_000).ok()?;
    let corners = (0..4).map(|i| circle[i * quarter]).collect();
    let arcs = (0..4).map(|edge| OutlineArc { edge, sweep }).collect();
    Some((corners, arcs))
}

/// Every closed ring that the segments make when joined end to end, and the number of groups of segments that do not close.
fn chain_rings(segments: &[(Point, Point)]) -> (Vec<Vec<Point>>, usize) {
    let key = |p: &Point| (p.x_nm.get(), p.y_nm.get());
    let mut touching: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, (a, b)) in segments.iter().enumerate() {
        touching.entry(key(a)).or_default().push(i);
        touching.entry(key(b)).or_default().push(i);
    }
    let mut used = vec![false; segments.len()];
    let mut rings: Vec<Vec<Point>> = Vec::new();
    let mut open = 0usize;
    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let first = segments[start].0;
        let mut ring = vec![first];
        let mut current = segments[start].1;
        let closed = loop {
            if current == first {
                break ring.len() >= 3;
            }
            ring.push(current);
            let next = touching
                .get(&key(&current))
                .and_then(|list| list.iter().copied().find(|j| !used[*j]));
            let Some(j) = next else {
                break false;
            };
            used[j] = true;
            let (a, b) = segments[j];
            current = if a == current { b } else { a };
        };
        if closed {
            rings.push(ring);
        } else {
            open += 1;
        }
    }
    (rings, open)
}

/// Reads a `.kicad_pcb` file. Ids for the new objects come from `new_id`.
pub fn read_pcb(
    bytes: &[u8],
    settings: &KicadSettings,
    new_id: &mut dyn FnMut() -> Id,
) -> Result<ReadPcb, Diagnostic> {
    let fail = |e: KicadError| e.diagnostic();
    let (text, encoding) = decode(bytes, settings).map_err(fail)?;
    let root = parse(&text, settings).map_err(fail)?;
    let mut ctx = Ctx::new(settings, new_id);
    if let Some(note) = encoding {
        ctx.push(note);
    }
    let (version, generator) =
        check_root(&root, &["kicad_pcb"], "a board (kicad_pcb)", &mut ctx).map_err(fail)?;
    let mut r = Reader {
        board: Board::default(),
        layers: LayerMap::default(),
        nets: NetTable::default(),
        footprints: BTreeMap::new(),
        pending: None,
        edge: Vec::new(),
        pads: 0,
        footprint_extras: 0,
        pour_keepouts: Vec::new(),
        setup: root.child("setup").map_or_else(Margins::default, |setup| {
            Margins::read(
                setup,
                "pad_to_mask_clearance",
                "pad_to_paste_clearance",
                &["pad_to_paste_clearance_ratio"],
            )
        }),
    };
    if let Some(table) = root.child("layers") {
        for item in table.args() {
            if let Some(name) = item.arg_text(0) {
                r.layers.intern(name, &mut ctx);
            }
        }
    }
    for net in root.children("net") {
        match (
            net.arg_text(0).and_then(|n| n.parse::<i64>().ok()),
            net.arg_text(1),
        ) {
            (Some(number), Some(name)) => r.nets.declare(&mut r.board, &mut ctx, number, name),
            _ => ctx.invalid(net, "net", "it is not a number and a name"),
        }
    }
    r.board.name = root
        .child("title_block")
        .and_then(|t| t.child("title"))
        .and_then(|t| t.arg_text(0))
        .unwrap_or("")
        .to_owned();

    let max = settings.max_items;
    let mut seen = 0usize;
    let mut net_classes: Vec<NetClassLimits> = Vec::new();
    let mut net_class_nets: Vec<Vec<String>> = Vec::new();
    let mut class_members = 0usize;
    for child in root.args() {
        let Some(head) = child.head() else {
            continue;
        };
        let counts = matches!(
            head,
            "segment"
                | "arc"
                | "via"
                | "zone"
                | "footprint"
                | "module"
                | "gr_line"
                | "gr_arc"
                | "gr_circle"
                | "gr_rect"
                | "gr_poly"
                | "gr_text"
                | "dimension"
        );
        if counts {
            seen += 1;
            if seen > max {
                ctx.ignore("item (over max_items)");
                continue;
            }
        }
        if !matches!(head, "segment" | "arc") {
            r.flush(&mut ctx);
        }
        match head {
            "segment" => r.track_piece(child, false, &mut ctx),
            "arc" => r.track_piece(child, true, &mut ctx),
            "via" => r.via(child, &mut ctx),
            "zone" => r.zone(child, &mut ctx),
            "footprint" | "module" => r.footprint(child, &mut ctx),
            "gr_line" | "gr_arc" | "gr_circle" | "gr_rect" | "gr_poly" => {
                r.graphic(child, head, &mut ctx)
            }
            "dimension" => r.dimension(child, &mut ctx),
            "gr_text" => match child.child("layer").and_then(|l| l.arg_text(0)) {
                Some(layer) if meaning(layer).0 == LayerKind::Silkscreen => {
                    r.silk(child, head, layer, &mut ctx)
                }
                Some(_) => {
                    if on_fabrication_layer(child) {
                        ctx.warn(
                            "drawing or text on copper, mask or paste",
                            "it is not in the fabrication files",
                        );
                    }
                    ctx.lose(
                        "graphics and texts on other layers (fabrication, courtyard, documentation, copper)",
                        1,
                    );
                }
                None => ctx.invalid(child, head, "it names no layer"),
            },
            "net_class" if settings.legacy_formats => match child.arg_text(0) {
                Some(name) if net_classes.len() < max => {
                    let members: Vec<String> = child
                        .children("add_net")
                        .filter_map(|n| n.arg_text(0))
                        .map(str::to_owned)
                        .collect();
                    class_members += members.len();
                    net_class_nets.push(members);
                    net_classes.push(NetClassLimits {
                        name: name.to_owned(),
                        clearance_nm: length_arg(child.child("clearance")),
                        track_width_nm: length_arg(child.child("trace_width")),
                        via_diameter_nm: length_arg(child.child("via_dia")),
                        via_drill_nm: length_arg(child.child("via_drill")),
                    });
                }
                Some(_) => ctx.ignore("net class (over max_items)"),
                None => ctx.invalid(child, "net class", "it has no name"),
            },
            "setup" => ctx.lose("setup (stack-up, rules and plot settings)", 1),
            "version" | "generator" | "generator_version" | "general" | "paper" | "page"
            | "title_block" | "layers" | "net" | "embedded_fonts" | "embedded_files" | "host" => {}
            other => ctx.ignore(other),
        }
    }
    r.flush(&mut ctx);
    r.outline(&mut ctx);
    r.attach_pour_keepouts(&mut ctx);
    for _ in 0..pours_in_conflict(&r.board, ctx.settings.max_keepout_checks) {
        ctx.warn(
            "pair of zones of different nets and the same priority lying over each other",
            "KiCad takes one out of the other, the files do not and their copper would be joined, so the export of the copper layer stops until the priorities differ",
        );
    }
    r.board.pad_nets.sort_by_key(|p| p.pad_ref());
    r.board.copper_stack = r.layers.copper_stack();
    r.board.layers = std::mem::take(&mut r.layers.layers);
    ctx.lose(
        "footprint graphics, texts and 3D models",
        r.footprint_extras,
    );
    ctx.keep("net classes", net_classes.len());
    ctx.keep("net class members (add_net)", class_members);
    ctx.keep("layers", r.board.layers.len());
    ctx.keep("nets", r.board.nets.len());
    ctx.keep("footprints", r.board.footprints.len());
    ctx.keep("components", r.board.components.len());
    ctx.keep("pads", r.pads);
    ctx.keep("tracks", r.board.tracks.len());
    ctx.keep("vias", r.board.vias.len());
    ctx.keep("zones", r.board.zones.len());
    ctx.keep("silkscreen items", r.board.silkscreen.len());
    ctx.keep("dimensions", r.board.dimensions.len());
    let (diagnostics, quality) = ctx.finish();
    Ok(ReadPcb {
        board: r.board,
        version,
        generator,
        net_classes,
        net_class_nets,
        quality,
        diagnostics,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A KiCad 6 board: two resistors (one on the bottom side), a run of track with an arc, a via,
    /// a zone, an outline of four lines, silkscreen and things that are not read.
    pub(crate) const PCB_V6: &str = r#"(kicad_pcb (version 20211014) (generator pcbnew)
  (general (thickness 1.6))
  (paper "A4")
  (title_block (title "Demo board"))
  (layers
    (0 "F.Cu" signal)
    (31 "B.Cu" signal)
    (36 "B.SilkS" user "B.Silkscreen")
    (37 "F.SilkS" user "F.Silkscreen")
    (38 "B.Mask" user "B.Mask")
    (39 "F.Mask" user "F.Mask")
    (44 "Edge.Cuts" user)
    (47 "F.CrtYd" user "F.Courtyard")
  )
  (setup (pad_to_mask_clearance 0))
  (net 0 "")
  (net 1 "GND")
  (net 2 "SIG")
  (footprint "Resistor_SMD:R_0603_1608Metric" (layer "F.Cu") (tstamp 11111111-1111-1111-1111-111111111111) (at 20 10 90)
    (fp_text reference "R1" (at 0 -1.43 90) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
    (fp_text value "10k" (at 0 1.43 90) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))
    (fp_line (start -0.8 -0.4) (end 0.8 -0.4) (layer "F.Fab") (width 0.1))
    (pad "1" smd roundrect (at -0.825 0 90) (size 0.8 0.95) (layers "F.Cu" "F.Paste" "F.Mask") (net 2 "SIG"))
    (pad "2" smd roundrect (at 0.825 0 90) (size 0.8 0.95) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "GND")))
  (footprint "Resistor_SMD:R_0603_1608Metric" (layer "B.Cu") (tstamp 22222222-2222-2222-2222-222222222222) (at 30 10)
    (fp_text reference "R2" (at 0 -1.43) (layer "B.SilkS") (effects (font (size 1 1) (thickness 0.15)) (justify mirror)))
    (fp_text value "4k7" (at 0 1.43) (layer "B.Fab") (effects (font (size 1 1) (thickness 0.15)) (justify mirror)))
    (pad "1" smd roundrect (at -0.825 0) (size 0.8 0.95) (layers "B.Cu" "B.Paste" "B.Mask") (net 2 "SIG"))
    (pad "2" smd roundrect (at 0.825 0) (size 0.8 0.95) (layers "B.Cu" "B.Paste" "B.Mask") (net 1 "GND")))
  (gr_line (start 0 0) (end 50 0) (layer "Edge.Cuts") (width 0.1) (tstamp a1))
  (gr_line (start 50 0) (end 50 30) (layer "Edge.Cuts") (width 0.1) (tstamp a2))
  (gr_line (start 50 30) (end 0 30) (layer "Edge.Cuts") (width 0.1) (tstamp a3))
  (gr_line (start 0 30) (end 0 0) (layer "Edge.Cuts") (width 0.1) (tstamp a4))
  (segment (start 20 10) (end 30 10) (width 0.25) (layer "F.Cu") (net 2) (tstamp b1))
  (segment (start 30 10) (end 30 20) (width 0.25) (layer "F.Cu") (net 2) (tstamp b2))
  (arc (start 30 20) (mid 33.535534 21.464466) (end 35 25) (width 0.25) (layer "F.Cu") (net 2) (tstamp b3))
  (segment (start 5 5) (end 6 5) (width 0.25) (layer "F.Cu") (net 0) (tstamp b4))
  (via (at 35 25) (size 0.8) (drill 0.4) (layers "F.Cu" "B.Cu") (net 2) (tstamp c1))
  (zone (net 1) (net_name "GND") (layer "B.Cu") (tstamp d1) (hatch edge 0.508)
    (connect_pads (clearance 0.508)) (min_thickness 0.254) (filled_areas_thickness no)
    (fill yes (thermal_gap 0.508) (thermal_bridge_width 0.508))
    (polygon (pts (xy 1 1) (xy 49 1) (xy 49 29) (xy 1 29)))
    (filled_polygon (layer "B.Cu") (pts (xy 1 1) (xy 49 1) (xy 49 29))))
  (gr_text "HELLO" (at 10 25 180) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))) (tstamp e1))
  (gr_line (start 5 5) (end 10 5) (layer "F.SilkS") (width 0.12) (tstamp e2))
  (gr_line (start 5 6) (end 10 6) (layer "F.Fab") (width 0.12) (tstamp e3))
  (target plus (at 1 1) (size 1) (width 0.1) (layer "Edge.Cuts") (tstamp f1))
)"#;

    fn read(text: &str) -> ReadPcb {
        let mut ids = crate::sequential_ids().unwrap();
        read_pcb(text.as_bytes(), &KicadSettings::default(), &mut ids).unwrap()
    }

    fn count(list: &[eh3d_phoenix_hub::QualityItem], name: &str) -> Option<usize> {
        list.iter().find(|i| i.category == name).map(|i| i.count)
    }

    #[test]
    fn a_kicad_6_board_is_read_into_the_model() {
        let r = read(PCB_V6);
        let b = &r.board;
        assert_eq!(b.name, "Demo board");
        assert_eq!(r.version, "20211014");
        assert_eq!(r.generator, "pcbnew");
        // the eight of the table and the paste layers that the pads name
        assert_eq!(b.layers.len(), 10);
        let stack: Vec<&str> = b
            .copper_stack
            .iter()
            .map(|id| b.layers[id].name.as_str())
            .collect();
        assert_eq!(stack, vec!["F.Cu", "B.Cu"]);
        // the net 0 has no name and is not a net
        let mut nets: Vec<&str> = b.nets.values().map(|n| n.name.as_str()).collect();
        nets.sort_unstable();
        assert_eq!(nets, vec!["GND", "SIG"]);
        // the bottom resistor is another footprint of the model (its pads are on the other side)
        assert_eq!(b.footprints.len(), 2);
        assert_eq!(b.components.len(), 2);
        let r1 = b.components.values().find(|c| c.refdes == "R1").unwrap();
        assert_eq!(r1.value, "10k");
        assert_eq!(r1.side, Side::Top);
        assert_eq!(r1.rotation.get(), 90_000_000);
        assert_eq!(
            (r1.at.x_nm.get(), r1.at.y_nm.get()),
            (20_000_000, -10_000_000)
        );
        let r2 = b.components.values().find(|c| c.refdes == "R2").unwrap();
        assert_eq!(r2.side, Side::Bottom);
        assert_eq!(b.pad_nets.len(), 4);
        // the pads of R1 are not turned relative to R1
        let pad = b.footprints[&r1.footprint].pads.values().next().unwrap();
        assert_eq!(pad.rotation.get(), 0);
        assert!(b
            .pad_nets
            .windows(2)
            .all(|w| w[0].pad_ref() <= w[1].pad_ref()));
    }

    #[test]
    fn the_pads_of_a_bottom_footprint_are_where_the_file_has_them() {
        use eh3d_phoenix_board::connectivity::pad_position;
        let b = read(PCB_V6).board;
        let (cid, r2) = b.components.iter().find(|(_, c)| c.refdes == "R2").unwrap();
        // R2 is at (30, 10) of the file with pad 1 at -0.825 and pad 2 at +0.825 along x
        for (pad_id, pad) in &b.footprints[&r2.footprint].pads {
            let at = pad_position(
                &b,
                eh3d_phoenix_board::PadRef {
                    component: *cid,
                    pad: *pad_id,
                },
            )
            .unwrap();
            let x = if pad.number == "1" {
                29_175_000
            } else {
                30_825_000
            };
            assert_eq!(
                (at.x_nm.get(), at.y_nm.get()),
                (x, -10_000_000),
                "pad {}",
                pad.number
            );
        }
    }

    #[test]
    fn a_bottom_pad_turned_on_its_own_keeps_its_place_and_its_angle() {
        use eh3d_phoenix_board::connectivity::pad_position;
        let text = r#"(kicad_pcb (version 20211014) (generator pcbnew)
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
  (footprint "X" (layer "B.Cu") (at 30 10 90)
    (fp_text reference "U1" (at 0 0) (layer "B.SilkS"))
    (pad "1" smd rect (at 2 1 135) (size 1 0.5) (layers "B.Cu"))))"#;
        let b = read(text).board;
        let (cid, u1) = b.components.iter().next().unwrap();
        let (pad_id, pad) = b.footprints[&u1.footprint].pads.iter().next().unwrap();
        // the file turns (2, 1) by 90 degrees with y down: (1, -2) from the footprint, which with
        // y up is (31, -8) mm
        let at = pad_position(
            &b,
            eh3d_phoenix_board::PadRef {
                component: *cid,
                pad: *pad_id,
            },
        )
        .unwrap();
        assert_eq!((at.x_nm.get(), at.y_nm.get()), (31_000_000, -8_000_000));
        // the angle of the pad on the board is the 135 degrees of the file
        assert_eq!(u1.pad_angle_udeg(pad.rotation), 135_000_000);
    }

    #[test]
    fn tracks_join_into_runs_and_the_arc_has_its_sweep() {
        let b = read(PCB_V6).board;
        assert_eq!(b.tracks.len(), 1);
        let track = b.tracks.values().next().unwrap();
        assert_eq!(track.width.get(), 250_000);
        assert_eq!(track.path.len(), 3);
        assert!(matches!(track.path[0], Segment::Line { .. }));
        match track.path[2] {
            Segment::Arc { sweep, start, end } => {
                assert!((sweep.get() + 90_000_000).abs() < 1000, "{}", sweep.get());
                assert_eq!(
                    (start.x_nm.get(), start.y_nm.get()),
                    (30_000_000, -20_000_000)
                );
                assert_eq!((end.x_nm.get(), end.y_nm.get()), (35_000_000, -25_000_000));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(b.nets[&track.net].name, "SIG");
        assert_eq!(b.vias.len(), 1);
        let via = b.vias.values().next().unwrap();
        assert_eq!((via.drill.get(), via.diameter.get()), (400_000, 800_000));
        assert_ne!(via.from_layer, via.to_layer);
    }

    #[test]
    fn the_zone_the_outline_and_the_silkscreen_are_read() {
        let b = read(PCB_V6).board;
        assert_eq!(b.zones.len(), 1);
        let zone = b.zones.values().next().unwrap();
        assert_eq!(zone.clearance.get(), 508_000);
        assert_eq!(zone.outline.len(), 4);
        assert_eq!(b.layers[&zone.layer].name, "B.Cu");
        assert_eq!(
            b.outline
                .iter()
                .map(|p| (p.x_nm.get(), p.y_nm.get()))
                .collect::<Vec<_>>(),
            vec![
                (0, 0),
                (50_000_000, 0),
                (50_000_000, -30_000_000),
                (0, -30_000_000)
            ]
        );
        assert_eq!(b.silkscreen.len(), 2);
        let text = b
            .silkscreen
            .values()
            .find_map(|s| match s {
                SilkItem::Text {
                    text,
                    rotation,
                    height,
                    stroke,
                    mirrored,
                    ..
                } => Some((
                    text.clone(),
                    rotation.get(),
                    height.get(),
                    stroke.get(),
                    *mirrored,
                )),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            text,
            ("HELLO".to_owned(), 180_000_000, 1_000_000, 150_000, false)
        );
    }

    #[test]
    fn outline_ends_that_miss_by_a_hair_close_and_footprint_silk_is_read_when_asked() {
        let text = r#"(kicad_pcb (version 20240108) (generator "pcbnew")
  (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user) (37 "F.SilkS" user))
  (footprint "R" (layer "F.Cu") (at 10 10 90)
    (fp_text reference "R1" (at 0 -2 90) (layer "F.SilkS") (effects (font (size 0.6 0.6) (thickness 0.1))))
    (fp_line (start 0 0) (end 1 0) (layer "F.SilkS") (width 0.1))
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu")))
  (gr_line (start 0 0) (end 50 0) (layer "Edge.Cuts") (width 0.1))
  (gr_line (start 50.000011 0) (end 50 30) (layer "Edge.Cuts") (width 0.1))
  (gr_line (start 50 30) (end 0 30) (layer "Edge.Cuts") (width 0.1))
  (gr_line (start 0 30) (end 0 0.009) (layer "Edge.Cuts") (width 0.1))
)"#;
        let plain = read(text).board;
        assert_eq!(plain.outline.len(), 4);
        assert!(plain.silkscreen.is_empty());
        let asked = KicadSettings {
            footprint_silk: true,
            ..KicadSettings::default()
        };
        let mut ids = crate::sequential_ids().unwrap();
        let b = read_pcb(text.as_bytes(), &asked, &mut ids).unwrap().board;
        assert_eq!(b.silkscreen.len(), 2);
        // the line of the footprint, turned a quarter with it
        let line = b
            .silkscreen
            .values()
            .find_map(|s| match s {
                SilkItem::Stroke { path, .. } => Some((path[0].start(), path[0].end())),
                SilkItem::Text { .. } => None,
            })
            .unwrap();
        assert_eq!(line.0, Point::from_nm(10_000_000, -10_000_000).unwrap());
        assert_eq!(line.1, Point::from_nm(10_000_000, -9_000_000).unwrap());
    }

    #[test]
    fn the_board_read_is_consistent_for_the_model() {
        let b = read(PCB_V6).board;
        let problems: Vec<String> = b
            .validate()
            .iter()
            .filter(|d| d.severity == eh3d_diagnostic::Severity::Error)
            .map(|d| d.message.clone())
            .collect();
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// Dimensions of KiCad 7: an aligned one, a vertical and a horizontal orthogonal one, a radial
    /// one, and four that are not read (a leader, one on the silkscreen, one of KiCad 5 and one with one point).
    const DIMENSIONS: &str = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user) (50 "Dwgs.User" user "User.Drawings") (36 "F.SilkS" user "F.Silkscreen"))
  (dimension (type aligned) (layer "Dwgs.User") (uuid "d1")
    (pts (xy 10 20) (xy 13 24))
    (height -1)
    (gr_text "5" (at 11 21) (layer "Dwgs.User") (uuid "t1") (effects (font (size 2 2) (thickness 0.3))))
    (format (units 3)) (style (thickness 0.25)))
  (dimension (type orthogonal) (orientation 1) (layer "Dwgs.User") (uuid "d2")
    (pts (xy 0 0) (xy 0 -7.5)) (height 2))
  (dimension (type orthogonal) (layer "Dwgs.User") (pts (xy 0 0) (xy 12 3)) (height -2))
  (dimension (type radial) (layer "Dwgs.User") (uuid "d5") (pts (xy 5 5) (xy 8 9)) (leader_length 2))
  (dimension (type leader) (layer "Dwgs.User") (pts (xy 0 0) (xy 1 1)))
  (dimension (type aligned) (layer "F.SilkS") (pts (xy 0 0) (xy 1 1)) (height 1))
  (dimension 12.5 (width 0.15) (layer "Dwgs.User"))
  (dimension (type aligned) (layer "Dwgs.User") (pts (xy 0 0)) (height 1))
)"#;

    #[test]
    fn the_aligned_orthogonal_and_radial_dimensions_are_read_and_the_others_are_counted() {
        let r = read(DIMENSIONS);
        let b = &r.board;
        assert_eq!(b.dimensions.len(), 4);
        let of = |kind: DimensionKind| b.dimensions.values().find(|d| d.kind == kind).unwrap();
        // y is turned: (10, 20) in the file is (10, -20) in the model
        let aligned = of(DimensionKind::Aligned);
        assert_eq!(
            aligned.from,
            Point::from_nm(10_000_000, -20_000_000).unwrap()
        );
        assert_eq!(aligned.to, Point::from_nm(13_000_000, -24_000_000).unwrap());
        assert_eq!(aligned.length_nm(), 5_000_000);
        assert_eq!(aligned.measure_text(), "5");
        // the height of the file is the offset turned to the other side
        assert_eq!(aligned.offset.get(), 1_000_000);
        assert_eq!(aligned.text_height.get(), 2_000_000);
        assert_eq!(aligned.stroke.get(), 250_000);
        // the sizes that the file does not give are the usual ones of KiCad
        let vertical = of(DimensionKind::Vertical);
        assert_eq!(vertical.length_nm(), 7_500_000);
        assert_eq!(vertical.offset.get(), 2_000_000);
        assert_eq!(vertical.text_height.get(), 1_500_000);
        assert_eq!(vertical.stroke.get(), 150_000);
        let horizontal = of(DimensionKind::Horizontal);
        assert_eq!(horizontal.length_nm(), 12_000_000);
        assert_eq!(horizontal.offset.get(), 2_000_000);
        // a radial dimension holds the centre and a point of the circle, and the leader length
        let radius = of(DimensionKind::Radius);
        assert_eq!(radius.from, Point::from_nm(5_000_000, -5_000_000).unwrap());
        assert_eq!(radius.to, Point::from_nm(8_000_000, -9_000_000).unwrap());
        assert_eq!(radius.length_nm(), 5_000_000);
        assert_eq!(radius.offset.get(), 2_000_000);
        for d in b.dimensions.values() {
            assert_eq!(b.layers[&d.layer].name, "Dwgs.User");
            assert_eq!(b.layers[&d.layer].kind, LayerKind::Documentation);
        }
        let errors: Vec<String> = b
            .validate()
            .iter()
            .filter(|d| d.severity == eh3d_diagnostic::Severity::Error)
            .map(|d| d.message.clone())
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        let q = &r.quality;
        assert_eq!(count(&q.kept, "dimensions"), Some(4));
        assert_eq!(
            count(
                &q.dropped,
                "dimensions of other kinds (leaders, centre marks)"
            ),
            Some(1)
        );
        assert_eq!(
            count(
                &q.dropped,
                "dimensions on layers that are not documentation layers"
            ),
            Some(1)
        );
        assert_eq!(
            count(&q.dropped, "dimensions in the format of KiCad 5"),
            Some(1)
        );
        // the one with a single point is a finding and not a dimension
        assert!(
            r.diagnostics
                .iter()
                .any(|d| d.message.contains("dimension") && d.message.contains("two points")),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn the_report_says_what_was_kept_and_what_was_not() {
        let r = read(PCB_V6);
        let q = &r.quality;
        assert_eq!(count(&q.kept, "components"), Some(2));
        assert_eq!(count(&q.kept, "tracks"), Some(1));
        assert_eq!(count(&q.kept, "nets"), Some(2));
        assert_eq!(count(&q.kept, "outline points"), Some(4));
        assert_eq!(count(&q.kept, "pads"), Some(4));
        assert_eq!(count(&q.dropped, "tracks without a net"), Some(1));
        assert_eq!(
            count(
                &q.dropped,
                "filled copper of zones (computed again by the tool)"
            ),
            Some(1)
        );
        assert_eq!(
            count(&q.dropped, "setup (stack-up, rules and plot settings)"),
            Some(1)
        );
        assert_eq!(count(&q.dropped, "`target` elements"), Some(1));
        assert_eq!(
            count(
                &q.dropped,
                "graphics and texts on other layers (fabrication, courtyard, documentation, copper)"
            ),
            Some(1)
        );
        // the rounded rectangles are in the model
        assert_eq!(count(&q.transformed, "pads with a simpler shape"), None);
        // R1 has one line and one text kept as fields: only the line is dropped
        assert_eq!(
            count(&q.dropped, "footprint graphics, texts and 3D models"),
            Some(1)
        );
        assert!(!q.is_lossless());
    }

    #[test]
    fn kicad_7_forms_are_read_the_same_way() {
        let v7 = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (general (thickness 1.6))
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user) (37 "F.SilkS" user "F.Silkscreen"))
  (net 0 "") (net 1 "GND")
  (gr_rect (start 0 0) (end 40 20) (layer "Edge.Cuts") (stroke (width 0.1) (type default)) (fill none) (tstamp "r"))
  (gr_circle (center 20 10) (end 22 10) (layer "Edge.Cuts") (stroke (width 0.1) (type default)) (fill none) (tstamp "c"))
  (gr_line (start 1 1) (end 2 1) (layer "F.SilkS") (stroke (width 0.12) (type solid)) (tstamp "s"))
  (gr_arc (start 5 5) (mid 6 4) (end 7 5) (layer "F.SilkS") (stroke (width 0.12) (type solid)) (tstamp "a"))
  (segment (start 1 1) (end 5 1) (width 0.2) (layer "F.Cu") (net 1) (tstamp "t"))
  (via blind (at 5 1) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 1) (tstamp "v"))
  (zone (net 1) (net_name "GND") (layers "F.Cu" "B.Cu") (tstamp "z") (hatch edge 0.5) (connect_pads (clearance 0.3))
    (polygon (pts (xy 0 0) (xy 10 0) (xy 10 10))))
)"#;
        let r = read(v7);
        let b = &r.board;
        // the largest ring is the rectangle; the circle inside it is a cutout and is kept
        assert_eq!(b.outline.len(), 4);
        assert_eq!(b.outline_cutouts.len(), 1);
        assert_eq!(count(&r.quality.kept, "outline cutouts"), Some(1));
        assert_eq!(
            count(
                &r.quality.dropped,
                "outline pieces not used (cut-outs and pieces that do not close)"
            ),
            None
        );
        assert_eq!(b.silkscreen.len(), 2);
        assert_eq!(b.tracks.len(), 1);
        assert_eq!(b.vias.len(), 1);
        // one zone for each layer it names
        assert_eq!(b.zones.len(), 2);
        assert!(r
            .diagnostics
            .iter()
            .all(|d| d.code.as_deref() != Some("PHOENIX-KICAD-009")));
    }

    #[test]
    fn kicad_8_fields_and_a_net_by_name_are_read() {
        let v8 = r#"(kicad_pcb (version 20240108) (generator "pcbnew") (generator_version "8.0")
  (general (thickness 1.6) (legacy_teardrops no))
  (layers (0 "F.Cu" signal) (2 "B.Cu" signal) (25 "Edge.Cuts" user))
  (net 0 "") (net 1 "VCC")
  (footprint "C_0805" (layer "F.Cu") (uuid "u") (at 10 10)
    (property "Reference" "C1" (at 0 0 0) (layer "F.SilkS") (uuid "p1") (effects (font (size 1 1) (thickness 0.15))))
    (property "Value" "100n" (at 0 0 0) (layer "F.Fab") (uuid "p2") (effects (font (size 1 1) (thickness 0.15))))
    (pad "1" smd rect (at -1 0) (size 1 1.25) (layers "F.Cu" "F.Paste" "F.Mask") (net 1 "VCC") (pinfunction "A") (uuid "pa"))
    (pad "2" smd rect (at 1 0) (size 1 1.25) (layers "F.Cu" "F.Paste" "F.Mask") (net "NEW") (uuid "pb")))
  (segment (start 9 10) (end 5 10) (width 0.2) (layer "F.Cu") (net 1) (uuid "s"))
)"#;
        let r = read(v8);
        let b = &r.board;
        assert_eq!(b.components.values().next().unwrap().refdes, "C1");
        // the net named only by a pad is created
        let mut nets: Vec<&str> = b.nets.values().map(|n| n.name.as_str()).collect();
        nets.sort_unstable();
        assert_eq!(nets, vec!["NEW", "VCC"]);
        assert_eq!(b.pad_nets.len(), 2);
        assert_eq!(b.tracks.len(), 1);
        assert_eq!(b.copper_stack.len(), 2);
    }

    #[test]
    fn the_net_tie_groups_of_a_footprint_are_read_and_the_ties_split_the_footprints() {
        let text = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal))
  (net 0 "") (net 1 "A") (net 2 "B")
  (footprint "NT" (layer "F.Cu") (at 10 10)
    (net_tie_pad_groups "1, 2" "3")
    (property "Reference" "NT1" (at 0 0 0) (layer "F.SilkS"))
    (pad "1" smd rect (at -0.5 0) (size 1 1) (layers "F.Cu") (net 1 "A"))
    (pad "2" smd rect (at 0.5 0) (size 1 1) (layers "F.Cu") (net 2 "B")))
  (footprint "NT" (layer "F.Cu") (at 20 10)
    (property "Reference" "NT2" (at 0 0 0) (layer "F.SilkS"))
    (pad "1" smd rect (at -0.5 0) (size 1 1) (layers "F.Cu") (net 1 "A"))
    (pad "2" smd rect (at 0.5 0) (size 1 1) (layers "F.Cu") (net 2 "B")))
)"#;
        let r = read(text);
        let b = &r.board;
        // the same name with and without the tie are two footprints
        assert_eq!(b.footprints.len(), 2);
        assert_eq!(b.net_ties.len(), 1);
        let (id, groups) = b.net_ties.iter().next().unwrap();
        // the group of one pad is dropped, the one of two kept
        assert_eq!(groups, &vec![vec!["1".to_owned(), "2".to_owned()]]);
        assert!(b.is_net_tied(*id, "1", "2"));
        assert!(b.is_consistent(), "{:?}", b.validate());
    }

    #[test]
    fn references_to_things_the_file_does_not_have_are_reported() {
        let text = r#"(kicad_pcb (version 20211014) (generator pcbnew)
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal))
  (net 0 "") (net 1 "A")
  (segment (start 0 0) (end 1 0) (width 0.2) (layer "F.Cu") (net 9))
  (via (at 1 1) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 1))
  (via (at 2 2) (size 0.6) (layers "F.Cu" "B.Cu") (net 1))
  (zone (net 1) (layer "F.Cu") (polygon (pts (xy 0 0) (xy 1 0))))
  (segment (start 0 0) (end 1 0) (layer "F.Cu") (net 1))
  (gr_line (start 0 0) (end 1) (layer "Edge.Cuts") (width 0.1))
  (footprint "X" (layer "F.Cu") (at 1 1)
    (pad "1" smd rect (at 0 0) (size 1 1) (layers "F.Cu") (net 7 "")))
)"#;
        let r = read(text);
        let codes: Vec<(&str, u32)> = r
            .diagnostics
            .iter()
            .filter_map(|d| d.code.as_deref().map(|c| (c, d.line)))
            .collect();
        // the net 9 of the track is not in the table
        assert!(codes.contains(&("PHOENIX-KICAD-008", 4)));
        // a via without a drill, a zone without an outline, a track without a width, a line
        // without an end
        for line in [6u32, 7, 8, 9] {
            assert!(
                codes.contains(&("PHOENIX-KICAD-005", line)),
                "{line}: {codes:?}"
            );
        }
        assert_eq!(r.board.vias.len(), 1);
        assert!(r.board.zones.is_empty());
        assert!(r.board.tracks.is_empty());
        assert!(r.board.pad_nets.is_empty());
    }

    #[test]
    fn damaged_boards_are_refused_and_no_cut_panics() {
        let mut ids = crate::sequential_ids().unwrap();
        let s = KicadSettings::default();
        let e = read_pcb(&PCB_V6.as_bytes()[..PCB_V6.len() / 2], &s, &mut ids).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-004"));
        let e = read_pcb(b"(kicad_sch (version 20211123))", &s, &mut ids).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-003"));
        let e = read_pcb(b"", &s, &mut ids).unwrap_err();
        assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-001"));
        let e = read_pcb(&[0xff, 0xfe, 0x00], &s, &mut ids).unwrap_err();
        assert!(e.code.is_some());
        for cut in (0..PCB_V6.len()).step_by(101) {
            if PCB_V6.is_char_boundary(cut) {
                let _ = read_pcb(&PCB_V6.as_bytes()[..cut], &s, &mut ids);
            }
        }
        let tight = KicadSettings {
            max_items: 3,
            ..KicadSettings::default()
        };
        let r = read_pcb(PCB_V6.as_bytes(), &tight, &mut ids).unwrap();
        assert!(r
            .diagnostics
            .iter()
            .any(|d| d.message.contains("over max_items")));
    }

    fn read_with(text: &str, settings: &KicadSettings) -> ReadPcb {
        let mut ids = crate::sequential_ids().unwrap();
        read_pcb(text.as_bytes(), settings, &mut ids).unwrap()
    }

    /// A board of one square outline, `rings` squares inside it, drawn as rectangles.
    fn board_with_rings(rings: usize) -> String {
        let mut text = String::from(
            "(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 \"F.Cu\" signal) (44 \"Edge.Cuts\" user))
  (gr_rect (start 0 0) (end 200 200) (layer \"Edge.Cuts\") (width 0.1))
",
        );
        for i in 0..rings {
            let x = 1 + 2 * (i % 90);
            let y = 1 + 2 * (i / 90);
            text.push_str(&format!(
                "  (gr_rect (start {x} {y}) (end {} {}) (layer \"Edge.Cuts\") (width 0.1))
",
                x + 1,
                y + 1
            ));
        }
        text.push(')');
        text
    }

    #[test]
    fn rings_over_the_limit_are_reported_and_not_tested_for_openings() {
        let text = board_with_rings(5);
        let all = read_with(&text, &KicadSettings::default());
        assert_eq!(all.board.outline_cutouts.len(), 5);
        // the outline and two openings are kept; the other three are left over
        let tight = KicadSettings {
            max_outline_rings: 3,
            ..KicadSettings::default()
        };
        let r = read_with(&text, &tight);
        assert_eq!(r.board.outline.len(), 4);
        assert_eq!(r.board.outline_cutouts.len(), 2);
        assert!(r
            .diagnostics
            .iter()
            .any(|d| d.message.contains("over max_outline_rings")));
        assert_eq!(
            count(
                &r.quality.dropped,
                "outline pieces not used (cut-outs and pieces that do not close)"
            ),
            Some(3)
        );
    }

    #[test]
    fn rule_areas_over_the_check_budget_are_reported_and_not_given_to_a_zone() {
        let text = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 "F.Cu" signal) (44 "Edge.Cuts" user))
  (net 0 "") (net 1 "GND")
  (zone (net 1) (net_name "GND") (layer "F.Cu") (tstamp "z")
    (polygon (pts (xy 0 0) (xy 20 0) (xy 20 20) (xy 0 20))))
  (zone (net 0) (net_name "") (layer "F.Cu") (tstamp "k")
    (keepout (tracks allowed) (vias allowed) (pads allowed) (copperpour not_allowed) (footprints allowed))
    (polygon (pts (xy 5 5) (xy 8 5) (xy 8 8) (xy 5 8))))
)"#;
        let all = read_with(text, &KicadSettings::default());
        assert_eq!(all.board.zones.len(), 1);
        assert_eq!(all.board.zones.values().next().unwrap().cutouts.len(), 1);
        // a rule area of 4 corners against a zone of 4 corners costs 16 tests
        let exact = KicadSettings {
            max_keepout_checks: 16,
            ..KicadSettings::default()
        };
        let r = read_with(text, &exact);
        assert_eq!(r.board.zones.values().next().unwrap().cutouts.len(), 1);
        let tight = KicadSettings {
            max_keepout_checks: 15,
            ..KicadSettings::default()
        };
        let r = read_with(text, &tight);
        assert!(r.board.zones.values().next().unwrap().cutouts.is_empty());
        assert!(r
            .diagnostics
            .iter()
            .any(|d| d.message.contains("over max_keepout_checks")));
    }

    #[test]
    fn a_hole_in_a_round_end_of_the_board_is_cut() {
        // a board with two round ends of radius 10 mm and a hole in the left one
        let text = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 "F.Cu" signal) (44 "Edge.Cuts" user))
  (gr_line (start 10 0) (end 50 0) (layer "Edge.Cuts") (width 0.1))
  (gr_arc (start 50 0) (mid 60 10) (end 50 20) (layer "Edge.Cuts") (width 0.1))
  (gr_line (start 50 20) (end 10 20) (layer "Edge.Cuts") (width 0.1))
  (gr_arc (start 10 20) (mid 0 10) (end 10 0) (layer "Edge.Cuts") (width 0.1))
  (gr_circle (center 5 10) (end 7 10) (layer "Edge.Cuts") (width 0.1))
)"#;
        let r = read(text);
        assert_eq!(count(&r.quality.kept, "outline cutouts"), Some(1));
    }

    #[test]
    fn a_filled_silk_shape_and_a_cut_out_of_a_footprint_are_warnings() {
        let text = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 "F.Cu" signal) (37 "F.SilkS" user) (44 "Edge.Cuts" user))
  (gr_rect (start 0 0) (end 2 2) (layer "F.SilkS") (width 0.1) (fill solid))
  (footprint "USB" (layer "F.Cu") (at 10 10)
    (fp_line (start 0 0) (end 2 0) (layer "Edge.Cuts") (width 0.1)))
)"#;
        let r = read(text);
        for what in ["filled shape on the silkscreen", "edge of the board"] {
            assert!(
                r.diagnostics.iter().any(|d| d.message.contains(what)),
                "{what}"
            );
        }
    }

    #[test]
    fn a_keep_out_that_cannot_be_kept_is_a_warning() {
        let text = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 "F.Cu" signal))
  (zone (net 0) (net_name "") (layer "F.Cu")
    (keepout (tracks not_allowed) (vias not_allowed) (pads allowed) (copperpour not_allowed))
    (polygon (pts (xy 5 5) (xy 8 5) (xy 8 8) (xy 5 8))))
)"#;
        let r = read(text);
        assert!(r
            .diagnostics
            .iter()
            .any(|d| d.message.contains("keep-out zone")));
    }

    #[test]
    fn an_open_outline_is_not_kept_and_is_reported() {
        let text = r#"(kicad_pcb (version 20211014) (generator pcbnew)
  (layers (0 "F.Cu" signal) (44 "Edge.Cuts" user))
  (gr_line (start 0 0) (end 10 0) (layer "Edge.Cuts") (width 0.1))
  (gr_line (start 10 0) (end 10 10) (layer "Edge.Cuts") (width 0.1))
)"#;
        let r = read(text);
        assert!(r.board.outline.is_empty());
        assert_eq!(
            count(&r.quality.dropped, "outline pieces that do not close"),
            Some(2)
        );
    }

    #[test]
    fn the_rounded_corners_of_an_outline_are_kept_as_arcs_of_the_outline() {
        // a board of 40 by 20 mm with corners of radius 2 mm: four lines and four quarter circles
        // (the file's y axis points down). The arc at the top right goes from (38, 0) through
        // (38 + sqrt 2, 2 - sqrt 2) = (39.414214, 0.585786) to (40, 2), clockwise on the screen,
        // which is a sweep of -90 degrees in the model whose y axis points up
        let text = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 "F.Cu" signal) (44 "Edge.Cuts" user))
  (gr_line (start 2 0) (end 38 0) (layer "Edge.Cuts") (width 0.1))
  (gr_arc (start 38 0) (mid 39.414214 0.585786) (end 40 2) (layer "Edge.Cuts") (width 0.1))
  (gr_line (start 40 2) (end 40 18) (layer "Edge.Cuts") (width 0.1))
  (gr_arc (start 40 18) (mid 39.414214 19.414214) (end 38 20) (layer "Edge.Cuts") (width 0.1))
  (gr_line (start 38 20) (end 2 20) (layer "Edge.Cuts") (width 0.1))
  (gr_arc (start 2 20) (mid 0.585786 19.414214) (end 0 18) (layer "Edge.Cuts") (width 0.1))
  (gr_line (start 0 18) (end 0 2) (layer "Edge.Cuts") (width 0.1))
  (gr_arc (start 0 2) (mid 0.585786 0.585786) (end 2 0) (layer "Edge.Cuts") (width 0.1))
)"#;
        let r = read(text);
        let b = &r.board;
        // the eight end points are the corners and the four arcs are kept as arcs
        assert_eq!(b.outline.len(), 8);
        assert_eq!(b.outline_arcs.len(), 4);
        assert_eq!(count(&r.quality.kept, "outline arcs"), Some(4));
        for arc in &b.outline_arcs {
            assert!(
                (arc.sweep.get() + 90_000_000).abs() < 1_000,
                "{}",
                arc.sweep.get()
            );
        }
        assert!(b.outline_arc_problems().is_empty());
        // the points that cut the corner at the top right into chords lie on the circle of radius
        // 2 mm about (38, -2) mm, 24 of them (25 chords for a tolerance of 1 micrometre)
        let flat = b.outline_polygon(&eh3d_phoenix_board::ArcSettings::default());
        let corner: Vec<&Point> = flat
            .iter()
            .filter(|p| {
                p.x_nm.get() > 38_000_000
                    && p.x_nm.get() < 40_000_000
                    && p.y_nm.get() > -2_000_000
                    && p.y_nm.get() < 0
            })
            .collect();
        assert_eq!(corner.len(), 24);
        for p in corner {
            let d = ((p.x_nm.get() - 38_000_000) as f64).hypot((p.y_nm.get() + 2_000_000) as f64);
            assert!((d - 2_000_000.0).abs() <= 20.0, "{d}");
        }
        assert_eq!(flat.len(), 8 + 4 * 24);
    }

    #[test]
    fn a_positive_angle_of_the_older_arc_turns_clockwise_as_seen() {
        // the same board of 40 by 20 mm with corners of radius 2 mm, written with the centre, the
        // first point and the angle of each arc; the last corner is written from its other end,
        // with a negative angle. With the other direction the outline would not close.
        let text = r#"(kicad_pcb (version 3) (host pcbnew "test")
  (layers (0 F.Cu signal) (28 Edge.Cuts user) (21 F.SilkS user))
  (gr_line (start 2 0) (end 38 0) (layer Edge.Cuts) (width 0.1))
  (gr_arc (start 38 2) (end 38 0) (angle 90) (layer Edge.Cuts) (width 0.1))
  (gr_line (start 40 2) (end 40 18) (layer Edge.Cuts) (width 0.1))
  (gr_arc (start 38 18) (end 40 18) (angle 90) (layer Edge.Cuts) (width 0.1))
  (gr_line (start 38 20) (end 2 20) (layer Edge.Cuts) (width 0.1))
  (gr_arc (start 2 18) (end 2 20) (angle 90) (layer Edge.Cuts) (width 0.1))
  (gr_line (start 0 18) (end 0 2) (layer Edge.Cuts) (width 0.1))
  (gr_arc (start 2 2) (end 2 0) (angle -90) (layer Edge.Cuts) (width 0.1))
  (gr_arc (start 10 10) (end 15 10) (angle 90) (layer F.SilkS) (width 0.2))
)"#;
        let r = read(text);
        let b = &r.board;
        assert_eq!(b.outline.len(), 8);
        assert_eq!(b.outline_arcs.len(), 4);
        for arc in &b.outline_arcs {
            assert!(
                (arc.sweep.get() + 90_000_000).abs() < 1_000,
                "{}",
                arc.sweep.get()
            );
        }
        assert!(b.outline_arc_problems().is_empty());
        // on the silkscreen: from the right of the centre a quarter turn down the screen
        let path = b
            .silkscreen
            .values()
            .find_map(|item| match item {
                SilkItem::Stroke { path, .. } => Some(path),
                _ => None,
            })
            .unwrap();
        let [Segment::Arc { start, end, sweep }] = path.as_slice() else {
            panic!("{path:?}");
        };
        assert_eq!(
            (start.x_nm.get(), start.y_nm.get()),
            (15_000_000, -10_000_000)
        );
        assert_eq!((end.x_nm.get(), end.y_nm.get()), (10_000_000, -15_000_000));
        assert_eq!(sweep.get(), -90_000_000);
    }

    #[test]
    fn an_arc_with_the_end_points_of_another_piece_is_still_cut_into_straight_pieces() {
        // two half circles with the same end points make a circle of two corners: no ring of
        // corners can hold them, so both are cut as before
        let text = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 "F.Cu" signal) (44 "Edge.Cuts" user))
  (gr_arc (start 10 0) (mid 0 -10) (end -10 0) (layer "Edge.Cuts") (width 0.1))
  (gr_arc (start -10 0) (mid 0 10) (end 10 0) (layer "Edge.Cuts") (width 0.1))
)"#;
        let r = read(text);
        assert!(r.board.outline_arcs.is_empty());
        assert!(r.board.outline.len() > 20);
    }

    #[test]
    fn an_outline_drawn_with_arcs_is_cut_into_straight_pieces() {
        // a half disc: a diameter and a half circle through the top
        let text = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (layers (0 "F.Cu" signal) (44 "Edge.Cuts" user))
  (gr_line (start -10 0) (end 10 0) (layer "Edge.Cuts") (width 0.1))
  (gr_arc (start 10 0) (mid 0 -10) (end -10 0) (layer "Edge.Cuts") (width 0.1))
)"#;
        let r = read(text);
        // 16 pieces for the half circle and the diameter
        assert_eq!(r.board.outline.len(), 17);
        assert_eq!(
            count(
                &r.quality.transformed,
                "arcs of the outline (cut into straight pieces)"
            ),
            Some(1)
        );
    }

    /// The search of the arcs as it was before the index: every arc is looked at for every edge.
    fn linear_outline_arcs(ring: &[Point], arcs: &[KeptArc]) -> Vec<OutlineArc> {
        let n = ring.len();
        let mut out = Vec::new();
        for i in 0..n {
            let (p, q) = (ring[i], ring[(i + 1) % n]);
            if let Some(sweep) = arcs.iter().find_map(|arc| arc.sweep_from(p, q)) {
                out.push(OutlineArc {
                    edge: i as u32,
                    sweep,
                });
            }
        }
        out
    }

    #[test]
    fn the_index_of_the_arcs_gives_what_the_search_of_every_arc_gave() {
        const MM: i64 = 1_000_000;
        let pt = |i: i64| Point::from_nm(i * MM, ((i * i) % 23) * MM).unwrap();
        let ring: Vec<Point> = (0..120).map(pt).collect();
        let mut arcs: Vec<KeptArc> = Vec::new();
        for i in (0..120i64).step_by(3) {
            let (a, b) = (pt(i), pt((i + 1) % 120));
            // every third arc is drawn the other way round
            let (from, to) = if i % 2 == 0 { (a, b) } else { (b, a) };
            arcs.push(KeptArc {
                from,
                to,
                sweep: Udeg::new((i + 1) * 1_000).unwrap(),
            });
        }
        // a second arc between the same points: the first one is the one that counts
        arcs.push(KeptArc {
            from: pt(0),
            to: pt(1),
            sweep: Udeg::new(7_000_000).unwrap(),
        });
        // arcs between points that are not neighbours in the ring, and one that joins a point to itself
        arcs.push(KeptArc {
            from: pt(5),
            to: pt(50),
            sweep: Udeg::new(9_000_000).unwrap(),
        });
        arcs.push(KeptArc {
            from: pt(9),
            to: pt(9),
            sweep: Udeg::new(9_000_000).unwrap(),
        });
        let by_pair = index_arcs(&arcs);
        let found = outline_arcs_of(&ring, &arcs, &by_pair);
        assert_eq!(found, linear_outline_arcs(&ring, &arcs));
        assert_eq!(found.len(), 40);
        // the arc of edge 0 is the first one, not the one added later between the same points
        assert_eq!(found[0].sweep.get(), 1_000);
        // an arc drawn from the far corner has the opposite sweep
        let odd = found.iter().find(|a| a.edge == 3).unwrap();
        assert_eq!(odd.sweep.get(), -4_000);
        // a ring that no arc joins, and no arcs at all
        let other: Vec<Point> = (200..210).map(pt).collect();
        assert!(outline_arcs_of(&other, &arcs, &by_pair).is_empty());
        let none = index_arcs(&[]);
        assert!(outline_arcs_of(&ring, &[], &none).is_empty());
    }
}
