// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_to_board/nets.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The nets of the tracks, vias and zones of a board made from an ODB++ job, by contact.
//!
//! An ODB++ job says which net a pad is on (the toeprints of the components) but not which net a
//! line, a via or a surface of copper is on. Here the copper takes the net of the pad that it
//! touches:
//!
//! * **Contact.** Two pieces of copper touch when they share a copper layer and are no more than
//!   the tolerance (`odb_board_net_tolerance_nm`) apart: a track is a segment as wide as the
//!   track (an arc is cut into short pieces), a round or oblong pad and a via are a segment grown
//!   by a radius, a rectangular pad is a turned rectangle (with round corners, a smaller rectangle
//!   grown by the radius of a corner), and a zone is its outline without its
//!   cutouts. A via is on every copper layer from the one its drill starts on to the one it ends
//!   on, a pad on the layers it has. Two pads never join each other, and a pad with no net is not
//!   looked at.
//! * **Spread.** The pieces that touch form a set (a union-find); a set that touches pads of one
//!   net is given that net, and it reaches from layer to layer through the vias and the holes of
//!   the pads.
//! * **Two nets.** A set that touches the pads of two nets (or more) may be a short circuit: it is
//!   reported with `PHOENIX-GBR-026` (the two first nets, how many more, what it holds and a place)
//!   and left on `ODB-NO-NET`. A set that touches no pad stays on `ODB-NO-NET`.
//! * **Limits.** The pieces, the contacts and the steps (a pair tried, a cell of the grid filled, a
//!   point of a polygon walked) are limited by the settings; the pieces are found with a grid of
//!   cells, so the work is not the square of their number. The pieces that cover too many cells
//!   are tried against all the others first, then the cells one by one. When a limit is reached
//!   among the cells, the sets of copper whose cells were all done are whole and are given their
//!   net; the copper of the others stays on `ODB-NO-NET`, and `PHOENIX-GBR-027` says why and how
//!   much. A limit reached before that leaves every piece without a net.
//!
//! A pad of a user symbol touches at its centre only (a circle of `odb_board_fallback_pad_nm`),
//! as the rectangle that stands for it may be larger than its copper.
//!
//! What is not judged: a clear polarity (the clearances of a plane that the job draws apart) is
//! not applied, so a pour that the job draws over the pads of another net reads as a possible short
//! circuit; the slot of a pad is not looked at.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use eh3d_phoenix_board::connectivity::{pad_position, point_in_polygon};
use eh3d_phoenix_board::{zones_overlap, Board, Id, PadShape, Segment, Zone};
use eh3d_phoenix_model::Point;

use crate::codes::{Finding, Severity, ODB_BOARD_NET_SHORT, ODB_BOARD_NET_STOPPED};

use super::{Converter, OdbBoardLimits, NO_NET};

/// The most copper layers that the inference looks at.
const MAX_LAYERS: usize = 256;
/// The most cells of the grid that one piece of copper is put in; a larger one is tried against
/// every other piece instead.
const MAX_CELLS: i128 = 256;
/// The most straight pieces that an arc of a track is cut into.
const ARC_PIECES: f64 = 256.0;
/// The most sets of copper on two nets that are told one by one.
const MAX_SHORT_NOTES: usize = 50;

/// A set of copper layers, as bits of their places in the stack.
type Mask = [u64; 4];

fn mask_set(mask: &mut Mask, layer: usize) {
    if layer < MAX_LAYERS {
        mask[layer / 64] |= 1u64 << (layer % 64);
    }
}

fn mask_meets(a: &Mask, b: &Mask) -> bool {
    a.iter().zip(b.iter()).any(|(x, y)| x & y != 0)
}

fn layer_mask(stack: &BTreeMap<Id, usize>, ids: &[Id]) -> Mask {
    let mut mask: Mask = [0; 4];
    for id in ids {
        if let Some(place) = stack.get(id) {
            mask_set(&mut mask, *place);
        }
    }
    mask
}

/// What the inference gave, in numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NetStats {
    /// The tracks that were given a net.
    pub tracks: usize,
    /// The vias that were given a net.
    pub vias: usize,
    /// The zones that were given a net.
    pub zones: usize,
    /// The sets of copper that touch the pads of two nets.
    pub conflicts: usize,
}

/// A piece of copper that was given a net.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Track(Id),
    Via(Id),
    Zone(Id),
}

/// What the inference found.
struct Outcome {
    assign: Vec<(Kind, Id)>,
    notes: Vec<Finding>,
    stats: NetStats,
}

impl Outcome {
    fn nothing() -> Outcome {
        Outcome {
            assign: Vec::new(),
            notes: Vec::new(),
            stats: NetStats::default(),
        }
    }

    fn stopped(why: impl Into<String>) -> Outcome {
        Outcome {
            assign: Vec::new(),
            notes: vec![Finding::new(
                ODB_BOARD_NET_STOPPED,
                Severity::Warning,
                0,
                why,
            )],
            stats: NetStats::default(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Pt {
    x: f64,
    y: f64,
}

impl Pt {
    fn of(p: Point) -> Pt {
        Pt {
            x: p.x_nm.get() as f64,
            y: p.y_nm.get() as f64,
        }
    }
}

/// The shape of a piece of copper.
enum Shape {
    /// A segment grown by a radius: a track piece, a round or oblong pad, a via.
    Capsule { a: Pt, b: Pt, r: f64 },
    /// A rectangular pad: its centre, half sizes and the cosine and sine of its turn, and the
    /// radius by which the rectangle of those half sizes is grown (its round corners).
    Rect {
        c: Pt,
        hx: f64,
        hy: f64,
        cos: f64,
        sin: f64,
        r: f64,
    },
    /// A zone: its place in the list of zones.
    Zone(usize),
}

/// A piece of geometry of an object of copper (a track has one for each of its pieces).
struct Item {
    node: usize,
    layers: Mask,
    shape: Shape,
    pad: bool,
    /// The box that holds the shape grown by the tolerance: min x, min y, max x, max y.
    bbox: [f64; 4],
}

/// An object of copper, as the union-find knows it.
#[derive(Debug, Clone, Copy)]
enum Node {
    /// A pad with a net.
    Pad(Id),
    Track(Id),
    Via(Id),
    Zone(Id),
}

/// The steps that are left to take.
struct Work {
    steps: u64,
    max: u64,
    why: Option<&'static str>,
}

impl Work {
    /// Takes `n` steps; false once the limit is passed (and from then on).
    fn spend(&mut self, n: u64) -> bool {
        if self.why.is_some() {
            return false;
        }
        self.steps = self.steps.saturating_add(n);
        if self.steps > self.max {
            self.why = Some("more steps than odb_board_net_max_steps");
            return false;
        }
        true
    }
}

struct Union {
    parent: Vec<usize>,
}

impl Union {
    fn new(n: usize) -> Union {
        Union {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            let up = self.parent[self.parent[i]];
            self.parent[i] = up;
            i = up;
        }
        i
    }

    fn join(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            let (lo, hi) = if ra < rb { (ra, rb) } else { (rb, ra) };
            self.parent[hi] = lo;
        }
    }
}

// ---- geometry ----

fn dist_point_seg(p: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.x - (a.x + t * dx)).hypot(p.y - (a.y + t * dy))
}

fn cross(o: Pt, a: Pt, b: Pt) -> f64 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

/// True when the segments ab and cd cross each other (a touch at an end is not a crossing).
fn segments_cross(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let (d1, d2) = (cross(c, d, a), cross(c, d, b));
    let (d3, d4) = (cross(a, b, c), cross(a, b, d));
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

fn finite(points: &[Pt]) -> bool {
    points.iter().all(|p| p.x.is_finite() && p.y.is_finite())
}

/// The distance between two segments; infinite (never near) when a coordinate is not finite.
fn dist_seg_seg(a: Pt, b: Pt, c: Pt, d: Pt) -> f64 {
    if !finite(&[a, b, c, d]) {
        return f64::INFINITY;
    }
    if segments_cross(a, b, c, d) {
        return 0.0;
    }
    dist_point_seg(a, c, d)
        .min(dist_point_seg(b, c, d))
        .min(dist_point_seg(c, a, b))
        .min(dist_point_seg(d, a, b))
}

/// The distance from the segment ab to the rectangle of half sizes `hx` and `hy` about the
/// origin (0 when they meet).
fn dist_seg_box(a: Pt, b: Pt, hx: f64, hy: f64) -> f64 {
    if !finite(&[a, b]) || !hx.is_finite() || !hy.is_finite() {
        return f64::INFINITY;
    }
    let inside = |p: Pt| p.x.abs() <= hx && p.y.abs() <= hy;
    if inside(a) || inside(b) {
        return 0.0;
    }
    let corners = [
        Pt { x: -hx, y: -hy },
        Pt { x: hx, y: -hy },
        Pt { x: hx, y: hy },
        Pt { x: -hx, y: hy },
    ];
    let mut best = f64::INFINITY;
    for (i, corner) in corners.iter().enumerate() {
        best = best.min(dist_seg_seg(a, b, *corner, corners[(i + 1) % 4]));
    }
    best
}

fn to_local(p: Pt, c: Pt, cos: f64, sin: f64) -> Pt {
    let (dx, dy) = (p.x - c.x, p.y - c.y);
    Pt {
        x: dx * cos + dy * sin,
        y: -dx * sin + dy * cos,
    }
}

fn rect_corners(c: Pt, hx: f64, hy: f64, cos: f64, sin: f64) -> [Pt; 4] {
    let at = |x: f64, y: f64| Pt {
        x: c.x + x * cos - y * sin,
        y: c.y + x * sin + y * cos,
    };
    [at(-hx, -hy), at(hx, -hy), at(hx, hy), at(-hx, hy)]
}

fn to_point(p: Pt) -> Option<Point> {
    if !p.x.is_finite() || !p.y.is_finite() {
        return None;
    }
    Point::from_nm(p.x.round() as i64, p.y.round() as i64).ok()
}

/// True when `p` is in the copper of the zone: inside its outline and in none of its cutouts.
fn in_region(zone: &Zone, p: Pt, work: &mut Work) -> bool {
    let Some(q) = to_point(p) else {
        return false;
    };
    let cuts: usize = zone.cutouts.iter().map(Vec::len).sum();
    if !work.spend((zone.outline.len() as u64).saturating_add(cuts as u64)) {
        return false;
    }
    point_in_polygon(q, &zone.outline) && !zone.cutouts.iter().any(|c| point_in_polygon(q, c))
}

/// True when the segment ab is within `within` of an edge of the outline or of a cutout.
fn near_rings(zone: &Zone, a: Pt, b: Pt, within: f64, work: &mut Work) -> bool {
    for ring in std::iter::once(&zone.outline).chain(zone.cutouts.iter()) {
        let n = ring.len();
        if !work.spend(n as u64) {
            return false;
        }
        for i in 0..n {
            let p = Pt::of(ring[i]);
            let q = Pt::of(ring[(i + 1) % n]);
            if dist_seg_seg(a, b, p, q) <= within {
                return true;
            }
        }
    }
    false
}

/// True when a segment grown by a radius touches the copper of a zone.
fn zone_capsule(zone: &Zone, a: Pt, b: Pt, r: f64, tol: f64, work: &mut Work) -> bool {
    in_region(zone, a, work) || in_region(zone, b, work) || near_rings(zone, a, b, r + tol, work)
}

fn rank(shape: &Shape) -> u8 {
    match shape {
        Shape::Capsule { .. } => 0,
        Shape::Rect { .. } => 1,
        Shape::Zone(_) => 2,
    }
}

/// True when two pieces of copper touch (they share a layer: that is not judged here).
fn touches(a: &Item, b: &Item, zones: &[&Zone], tol: f64, work: &mut Work) -> bool {
    let (lo, hi) = if rank(&a.shape) <= rank(&b.shape) {
        (a, b)
    } else {
        (b, a)
    };
    match (&lo.shape, &hi.shape) {
        (Shape::Capsule { a: p, b: q, r }, Shape::Capsule { a: s, b: t, r: u }) => {
            dist_seg_seg(*p, *q, *s, *t) <= r + u + tol
        }
        (
            Shape::Capsule { a: p, b: q, r },
            Shape::Rect {
                c,
                hx,
                hy,
                cos,
                sin,
                r: corner,
            },
        ) => {
            let (lp, lq) = (to_local(*p, *c, *cos, *sin), to_local(*q, *c, *cos, *sin));
            dist_seg_box(lp, lq, *hx, *hy) <= r + corner + tol
        }
        (Shape::Capsule { a: p, b: q, r }, Shape::Zone(i)) => zones
            .get(*i)
            .is_some_and(|z| zone_capsule(z, *p, *q, *r, tol, work)),
        (
            Shape::Rect {
                c,
                hx,
                hy,
                cos,
                sin,
                r: corner,
            },
            Shape::Zone(i),
        ) => {
            let Some(z) = zones.get(*i) else {
                return false;
            };
            if in_region(z, *c, work) {
                return true;
            }
            let corners = rect_corners(*c, *hx, *hy, *cos, *sin);
            (0..4).any(|k| zone_capsule(z, corners[k], corners[(k + 1) % 4], *corner, tol, work))
        }
        (Shape::Zone(i), Shape::Zone(j)) => match (zones.get(*i), zones.get(*j)) {
            (Some(za), Some(zb)) => {
                let cost = (za.outline.len() as u64).saturating_mul(zb.outline.len() as u64);
                work.spend(cost) && zones_overlap(za, zb)
            }
            _ => false,
        },
        _ => false,
    }
}

fn boxes_meet(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

fn bbox_of(shape: &Shape, zones: &[&Zone], tol: f64) -> [f64; 4] {
    match shape {
        Shape::Capsule { a, b, r } => {
            let m = r + tol;
            [
                a.x.min(b.x) - m,
                a.y.min(b.y) - m,
                a.x.max(b.x) + m,
                a.y.max(b.y) + m,
            ]
        }
        Shape::Rect { c, hx, hy, r, .. } => {
            let m = hx.hypot(*hy) + r + tol;
            [c.x - m, c.y - m, c.x + m, c.y + m]
        }
        Shape::Zone(i) => {
            let mut b = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            if let Some(z) = zones.get(*i) {
                for p in &z.outline {
                    let (x, y) = (p.x_nm.get() as f64, p.y_nm.get() as f64);
                    b[0] = b[0].min(x - tol);
                    b[1] = b[1].min(y - tol);
                    b[2] = b[2].max(x + tol);
                    b[3] = b[3].max(y + tol);
                }
            }
            b
        }
    }
}

/// The straight pieces of a piece of a track (an arc is cut so that no point of it is far from
/// them).
fn pieces(segment: &Segment) -> Vec<(Pt, Pt)> {
    match segment {
        Segment::Line { start, end } => vec![(Pt::of(*start), Pt::of(*end))],
        Segment::Arc { start, end, sweep } => arc_pieces(
            Pt::of(*start),
            Pt::of(*end),
            (sweep.get() as f64 / 1_000_000.0).to_radians(),
        ),
    }
}

/// An arc from `a` to `b` with a signed sweep (positive is counter-clockwise), as straight pieces.
fn arc_pieces(a: Pt, b: Pt, sweep: f64) -> Vec<(Pt, Pt)> {
    let (vx, vy) = (b.x - a.x, b.y - a.y);
    let chord = vx.hypot(vy);
    let half = sweep / 2.0;
    let sine = half.sin().abs();
    if chord <= 0.0 || sine <= 1e-9 || !chord.is_finite() || !sweep.is_finite() {
        return vec![(a, b)];
    }
    let radius = chord / (2.0 * sine);
    let sign = if sweep > 0.0 { 1.0 } else { -1.0 };
    let height = radius * half.cos() * sign;
    let (nx, ny) = (-vy / chord, vx / chord);
    let centre = Pt {
        x: (a.x + b.x) / 2.0 + nx * height,
        y: (a.y + b.y) / 2.0 + ny * height,
    };
    let count = (sweep.abs() / (std::f64::consts::PI / 64.0))
        .ceil()
        .clamp(1.0, ARC_PIECES) as usize;
    let start = (a.y - centre.y).atan2(a.x - centre.x);
    let mut out = Vec::with_capacity(count);
    let mut previous = a;
    for i in 1..=count {
        let next = if i == count {
            b
        } else {
            let angle = start + sweep * (i as f64) / (count as f64);
            Pt {
                x: centre.x + radius * angle.cos(),
                y: centre.y + radius * angle.sin(),
            }
        };
        out.push((previous, next));
        previous = next;
    }
    out
}

// ---- the search ----

/// The pairs of pieces of copper that are tried, and the sets that they join.
struct Search<'a> {
    items: &'a [Item],
    zones: &'a [&'a Zone],
    tol: f64,
    uf: Union,
    work: Work,
    contacts: usize,
    max_contacts: usize,
}

impl Search<'_> {
    /// Tries one pair; false when the search has to stop (a limit was reached).
    fn pair(&mut self, a: usize, b: usize) -> bool {
        if !self.work.spend(1) {
            return false;
        }
        let items = self.items;
        let (ia, ib) = (&items[a], &items[b]);
        if ia.node == ib.node
            || (ia.pad && ib.pad)
            || !mask_meets(&ia.layers, &ib.layers)
            || !boxes_meet(&ia.bbox, &ib.bbox)
            || self.uf.find(ia.node) == self.uf.find(ib.node)
        {
            return true;
        }
        let zones = self.zones;
        if touches(ia, ib, zones, self.tol, &mut self.work) {
            self.uf.join(ia.node, ib.node);
            self.contacts += 1;
            if self.contacts > self.max_contacts {
                self.work.why = Some("more contacts than odb_board_net_max_contacts");
                return false;
            }
        }
        self.work.why.is_none()
    }
}

/// The nets of the copper of a board, by contact (see the module documentation).
fn infer(board: &Board, lim: &OdbBoardLimits, enlarged: &HashSet<(Id, Id)>) -> Outcome {
    if !lim.infer_nets {
        return Outcome::nothing();
    }
    let stack: BTreeMap<Id, usize> = board
        .copper_stack
        .iter()
        .enumerate()
        .map(|(i, l)| (*l, i))
        .collect();
    if stack.len() > MAX_LAYERS {
        return Outcome::stopped(format!(
            "the board has {} copper layers, the most that the inference looks at is {MAX_LAYERS}",
            stack.len()
        ));
    }
    let objects = board
        .pad_nets
        .len()
        .saturating_add(board.tracks.len())
        .saturating_add(board.vias.len())
        .saturating_add(board.zones.len());
    if objects > lim.net_max_objects {
        return Outcome::stopped(format!(
            "the board has {objects} pieces of copper, the limit is {}",
            lim.net_max_objects
        ));
    }
    if board.tracks.is_empty() && board.vias.is_empty() && board.zones.is_empty() {
        return Outcome::nothing();
    }
    let tol = lim.net_tolerance_nm.max(0) as f64;
    let item_cap = lim.net_max_objects.saturating_mul(8);

    let mut nodes: Vec<Node> = Vec::with_capacity(objects);
    let mut anchors: Vec<Option<(i64, i64)>> = Vec::with_capacity(objects);
    let mut items: Vec<Item> = Vec::new();
    let mut zones: Vec<&Zone> = Vec::new();

    for pn in &board.pad_nets {
        let node = nodes.len();
        nodes.push(Node::Pad(pn.net));
        anchors.push(None);
        let Some(component) = board.components.get(&pn.component) else {
            continue;
        };
        let Some(pad) = board
            .footprints
            .get(&component.footprint)
            .and_then(|f| f.pads.get(&pn.pad))
        else {
            continue;
        };
        let Some(at) = pad_position(board, pn.pad_ref()) else {
            continue;
        };
        let c = Pt::of(at);
        let (sin, cos) = (component.pad_angle_udeg(pad.rotation) as f64 / 1_000_000.0)
            .to_radians()
            .sin_cos();
        let shape = match pad.shape {
            // the rectangle of a user symbol may be larger than its copper: only its centre
            _ if enlarged.contains(&(pn.component, pn.pad)) => Shape::Capsule {
                a: c,
                b: c,
                r: lim.fallback_pad_nm as f64 / 2.0,
            },
            PadShape::Circle { diameter } => Shape::Capsule {
                a: c,
                b: c,
                r: diameter.get() as f64 / 2.0,
            },
            PadShape::Rect { width, height } => {
                let (w, h) = (width.get() as f64, height.get() as f64);
                let r = w.min(h) * f64::from(pad.roundness.min(1000)) / 2000.0;
                Shape::Rect {
                    c,
                    hx: w / 2.0 - r,
                    hy: h / 2.0 - r,
                    cos,
                    sin,
                    r,
                }
            }
            PadShape::Oblong { width, height } => {
                let (w, h) = (width.get() as f64, height.get() as f64);
                let half = (w.max(h) - w.min(h)) / 2.0;
                let (ux, uy) = if w >= h { (cos, sin) } else { (-sin, cos) };
                Shape::Capsule {
                    a: Pt {
                        x: c.x - ux * half,
                        y: c.y - uy * half,
                    },
                    b: Pt {
                        x: c.x + ux * half,
                        y: c.y + uy * half,
                    },
                    r: w.min(h) / 2.0,
                }
            }
        };
        let bbox = bbox_of(&shape, &zones, tol);
        items.push(Item {
            node,
            layers: layer_mask(&stack, &pad.layers),
            shape,
            pad: true,
            bbox,
        });
    }

    for (id, track) in &board.tracks {
        let node = nodes.len();
        nodes.push(Node::Track(*id));
        anchors.push(None);
        let Some(place) = stack.get(&track.layer) else {
            continue;
        };
        let mut layers: Mask = [0; 4];
        mask_set(&mut layers, *place);
        let r = track.width.get() as f64 / 2.0;
        for segment in &track.path {
            for (a, b) in pieces(segment) {
                if anchors[node].is_none() {
                    anchors[node] = to_point(a).map(|p| (p.x_nm.get(), p.y_nm.get()));
                }
                let shape = Shape::Capsule { a, b, r };
                let bbox = bbox_of(&shape, &zones, tol);
                items.push(Item {
                    node,
                    layers,
                    shape,
                    pad: false,
                    bbox,
                });
            }
            if items.len() > item_cap {
                return Outcome::stopped(format!(
                    "the copper has more than {item_cap} pieces to compare"
                ));
            }
        }
    }

    for (id, via) in &board.vias {
        let node = nodes.len();
        nodes.push(Node::Via(*id));
        anchors.push(Some((via.at.x_nm.get(), via.at.y_nm.get())));
        let c = Pt::of(via.at);
        let shape = Shape::Capsule {
            a: c,
            b: c,
            r: via.diameter.get() as f64 / 2.0,
        };
        let bbox = bbox_of(&shape, &zones, tol);
        items.push(Item {
            node,
            layers: layer_mask(&stack, &board.via_layers(via)),
            shape,
            pad: false,
            bbox,
        });
    }

    for (id, zone) in &board.zones {
        let node = nodes.len();
        nodes.push(Node::Zone(*id));
        anchors.push(zone.outline.first().map(|p| (p.x_nm.get(), p.y_nm.get())));
        let Some(place) = stack.get(&zone.layer) else {
            continue;
        };
        if zone.outline.len() < 3 {
            continue;
        }
        let mut layers: Mask = [0; 4];
        mask_set(&mut layers, *place);
        zones.push(zone);
        let shape = Shape::Zone(zones.len() - 1);
        let bbox = bbox_of(&shape, &zones, tol);
        items.push(Item {
            node,
            layers,
            shape,
            pad: false,
            bbox,
        });
    }
    items.retain(|it| it.bbox.iter().all(|v| v.is_finite()));
    if items.len() > item_cap {
        return Outcome::stopped(format!(
            "the copper has more than {item_cap} pieces to compare"
        ));
    }

    // the grid: the size of a cell is twice the mean size of the pieces that are not zones
    let n = items.len();
    let (mut total, mut count) = (0.0f64, 0usize);
    for it in &items {
        if !matches!(it.shape, Shape::Zone(_)) {
            total += (it.bbox[2] - it.bbox[0]).max(it.bbox[3] - it.bbox[1]);
            count += 1;
        }
    }
    let mean = if count > 0 { total / count as f64 } else { 0.0 };
    let cell = (mean * 2.0).max(100_000.0);
    let place = |v: f64| (v / cell).floor() as i64;
    let mut search = Search {
        items: &items,
        zones: &zones,
        tol,
        uf: Union::new(nodes.len()),
        work: Work {
            steps: 0,
            max: lim.net_max_steps,
            why: None,
        },
        contacts: 0,
        max_contacts: lim.net_max_contacts,
    };
    let mut spans: Vec<[i64; 4]> = Vec::with_capacity(n);
    let mut large: Vec<usize> = Vec::new();
    let mut grid: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, it) in items.iter().enumerate() {
        let s = [
            place(it.bbox[0]),
            place(it.bbox[1]),
            place(it.bbox[2]),
            place(it.bbox[3]),
        ];
        spans.push(s);
        let cells =
            (i128::from(s[2]) - i128::from(s[0]) + 1) * (i128::from(s[3]) - i128::from(s[1]) + 1);
        if cells > MAX_CELLS {
            large.push(i);
            continue;
        }
        if !search.work.spend(cells as u64) {
            break;
        }
        for gx in s[0]..=s[2] {
            for gy in s[1]..=s[3] {
                grid.entry((gx, gy)).or_default().push(i);
            }
        }
    }
    // the large pieces first: once they are done, a set is whole as soon as its cells are
    if search.work.why.is_none() {
        let is_large: BTreeSet<usize> = large.iter().copied().collect();
        'large: for &l in &large {
            for j in 0..n {
                if j == l || (j < l && is_large.contains(&j)) {
                    continue;
                }
                if !search.pair(l, j) {
                    break 'large;
                }
            }
        }
    }
    // the cell in which a limit was reached; the cells before it are done
    let mut cut: Option<(i64, i64)> = None;
    // every pair is tried in one cell only: the one of its two larger first columns and rows
    if search.work.why.is_none() {
        'cells: for ((gx, gy), members) in &grid {
            for (k, &a) in members.iter().enumerate() {
                for &b in &members[k + 1..] {
                    if *gx != spans[a][0].max(spans[b][0]) || *gy != spans[a][1].max(spans[b][1]) {
                        continue;
                    }
                    if !search.pair(a, b) {
                        cut = Some((*gx, *gy));
                        break 'cells;
                    }
                }
            }
        }
    }
    let why = search.work.why;
    if let (Some(why), None) = (why, cut) {
        return Outcome::stopped(format!("{why}; no track, via or zone was given a net"));
    }
    let mut uf = search.uf;
    // the sets with a piece in a cell that was not done may still join others
    let mut open: BTreeSet<usize> = BTreeSet::new();
    if let Some(cut) = cut {
        let is_large: BTreeSet<usize> = large.iter().copied().collect();
        for (i, it) in items.iter().enumerate() {
            if !is_large.contains(&i) && (spans[i][2], spans[i][3]) >= cut {
                open.insert(uf.find(it.node));
            }
        }
    }

    // the sets: one net, or none, or two
    let mut sets: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..nodes.len() {
        let root = uf.find(i);
        sets.entry(root).or_default().push(i);
    }
    let mut out = Outcome::nothing();
    let mut told = 0usize;
    let mut left = 0usize;
    for (root, members) in &sets {
        if open.contains(root) {
            left += members
                .iter()
                .filter(|m| !matches!(nodes[**m], Node::Pad(_)))
                .count();
            continue;
        }
        let mut found: BTreeSet<Id> = BTreeSet::new();
        let (mut tracks, mut vias, mut zone_count) = (0usize, 0usize, 0usize);
        for &m in members {
            match nodes[m] {
                Node::Pad(net) => {
                    found.insert(net);
                }
                Node::Track(_) => tracks += 1,
                Node::Via(_) => vias += 1,
                Node::Zone(_) => zone_count += 1,
            }
        }
        if tracks + vias + zone_count == 0 {
            continue;
        }
        match found.len() {
            0 => {}
            1 => {
                let Some(net) = found.iter().next().copied() else {
                    continue;
                };
                for &m in members {
                    match nodes[m] {
                        Node::Pad(_) => {}
                        Node::Track(id) => {
                            out.assign.push((Kind::Track(id), net));
                            out.stats.tracks += 1;
                        }
                        Node::Via(id) => {
                            out.assign.push((Kind::Via(id), net));
                            out.stats.vias += 1;
                        }
                        Node::Zone(id) => {
                            out.assign.push((Kind::Zone(id), net));
                            out.stats.zones += 1;
                        }
                    }
                }
            }
            _ => {
                out.stats.conflicts += 1;
                told += 1;
                if told > MAX_SHORT_NOTES {
                    continue;
                }
                let names: Vec<&str> = found
                    .iter()
                    .filter_map(|id| board.nets.get(id))
                    .map(|n| n.name.as_str())
                    .collect();
                let first = names.first().copied().unwrap_or("?");
                let second = names.get(1).copied().unwrap_or("?");
                let more = found.len().saturating_sub(2);
                let and_more = if more > 0 {
                    format!(" (and {more} more)")
                } else {
                    String::new()
                };
                let near = members
                    .iter()
                    .filter(|m| !matches!(nodes[**m], Node::Pad(_)))
                    .find_map(|m| anchors[*m]);
                let place = near.map_or_else(String::new, |(x, y)| format!(", near ({x}, {y}) nm"));
                out.notes.push(Finding::new(
                    ODB_BOARD_NET_SHORT,
                    Severity::Warning,
                    0,
                    format!(
                        "copper that touches the pads of the nets {first} and {second}{and_more} is left on {NO_NET}: {tracks} tracks, {vias} vias and {zone_count} zones{place}"
                    ),
                ));
            }
        }
    }
    if let Some(why) = why {
        let given = out.assign.len();
        out.notes.push(Finding::new(
            ODB_BOARD_NET_STOPPED,
            Severity::Warning,
            0,
            format!(
                "{why}; {given} tracks, vias and zones of the finished sets were given a net, {left} of the unfinished sets have none"
            ),
        ));
    }
    if told > MAX_SHORT_NOTES {
        out.notes.push(Finding::new(
            ODB_BOARD_NET_SHORT,
            Severity::Warning,
            0,
            format!(
                "{} more sets of copper touch the pads of two nets",
                told - MAX_SHORT_NOTES
            ),
        ));
    }
    out
}

impl Converter<'_> {
    /// Gives the tracks, vias and zones the net of the pad that they touch (see the module
    /// documentation); what is not given a net stays on `ODB-NO-NET`.
    pub(super) fn infer_nets(&mut self) {
        let out = infer(&self.board, self.lim, &self.enlarged);
        for (kind, net) in out.assign {
            match kind {
                Kind::Track(id) => {
                    if let Some(t) = self.board.tracks.get_mut(&id) {
                        t.net = net;
                    }
                }
                Kind::Via(id) => {
                    if let Some(v) = self.board.vias.get_mut(&id) {
                        v.net = net;
                    }
                }
                Kind::Zone(id) => {
                    if let Some(z) = self.board.zones.get_mut(&id) {
                        z.net = net;
                    }
                }
            }
        }
        if let Some(none) = self.net {
            let used = self.board.tracks.values().any(|t| t.net == none)
                || self.board.vias.values().any(|v| v.net == none)
                || self.board.zones.values().any(|z| z.net == none);
            if !used {
                self.board.nets.remove(&none);
                self.net = None;
            }
        }
        self.net_notes = out.notes;
        self.net_stats = out.stats;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f64, y: f64) -> Pt {
        Pt { x, y }
    }

    #[test]
    fn distances_between_points_segments_and_boxes() {
        assert_eq!(
            dist_point_seg(pt(0.0, 3.0), pt(-1.0, 0.0), pt(1.0, 0.0)),
            3.0
        );
        assert_eq!(
            dist_point_seg(pt(4.0, 0.0), pt(-1.0, 0.0), pt(1.0, 0.0)),
            3.0
        );
        // a segment of length zero is a point
        assert_eq!(
            dist_point_seg(pt(3.0, 4.0), pt(0.0, 0.0), pt(0.0, 0.0)),
            5.0
        );
        // crossing, parallel and apart
        assert_eq!(
            dist_seg_seg(pt(-1.0, 0.0), pt(1.0, 0.0), pt(0.0, -1.0), pt(0.0, 1.0)),
            0.0
        );
        assert_eq!(
            dist_seg_seg(pt(0.0, 0.0), pt(2.0, 0.0), pt(0.0, 3.0), pt(2.0, 3.0)),
            3.0
        );
        // a segment through a box, ending inside it, and beside it
        assert_eq!(dist_seg_box(pt(-5.0, 0.0), pt(5.0, 0.0), 1.0, 1.0), 0.0);
        assert_eq!(dist_seg_box(pt(0.0, 0.0), pt(0.5, 0.5), 1.0, 1.0), 0.0);
        assert_eq!(dist_seg_box(pt(3.0, -5.0), pt(3.0, 5.0), 1.0, 1.0), 2.0);
    }

    #[test]
    fn a_number_that_is_not_finite_never_makes_a_contact_or_a_panic() {
        let nan = f64::NAN;
        let inf = f64::INFINITY;
        assert!(dist_point_seg(pt(nan, 0.0), pt(0.0, 0.0), pt(1.0, 0.0)).is_nan());
        let near = |d: f64| d <= 5.0;
        assert!(!near(dist_seg_seg(
            pt(nan, 0.0),
            pt(1.0, 0.0),
            pt(0.0, 1.0),
            pt(1.0, 1.0)
        )));
        assert!(!near(dist_seg_box(pt(inf, 0.0), pt(inf, 1.0), 1.0, 1.0)));
        assert!(to_point(pt(nan, 0.0)).is_none());
        assert!(to_point(pt(0.0, inf)).is_none());
        assert!(to_point(pt(1e30, 0.0)).is_none());
        // an arc with a sweep that is not a number, or none, or ends in one place, is its chord
        for sweep in [nan, inf, 0.0, -0.0] {
            let pieces = arc_pieces(pt(0.0, 0.0), pt(10.0, 0.0), sweep);
            assert_eq!(pieces.len(), 1);
        }
        assert_eq!(arc_pieces(pt(1.0, 1.0), pt(1.0, 1.0), 1.0).len(), 1);
        assert_eq!(arc_pieces(pt(nan, 1.0), pt(1.0, 1.0), 1.0).len(), 1);
    }

    #[test]
    fn an_arc_is_cut_into_pieces_that_start_and_end_where_it_does() {
        let (a, b) = (pt(10.0, 0.0), pt(0.0, 10.0));
        let quarter = std::f64::consts::FRAC_PI_2;
        for sweep in [quarter, -quarter, 3.0 * quarter, -3.0 * quarter] {
            let pieces = arc_pieces(a, b, sweep);
            assert!(pieces.len() > 1);
            assert_eq!((pieces[0].0.x, pieces[0].0.y), (a.x, a.y));
            let last = pieces[pieces.len() - 1].1;
            assert_eq!((last.x, last.y), (b.x, b.y));
            for pair in pieces.windows(2) {
                assert_eq!((pair[0].1.x, pair[0].1.y), (pair[1].0.x, pair[1].0.y));
            }
        }
        // a quarter turn counter-clockwise about the origin from (10, 0) to (0, 10): the middle
        // of the arc is on the circle of radius 10
        let pieces = arc_pieces(a, b, quarter);
        let middle = pieces[pieces.len() / 2].0;
        assert!((middle.x.hypot(middle.y) - 10.0).abs() < 0.01, "{middle:?}");
        assert!(middle.x > 0.0 && middle.y > 0.0);
    }

    #[test]
    fn the_union_keeps_the_smaller_index_as_its_root_and_the_budget_counts_down() {
        let mut u = Union::new(5);
        u.join(3, 4);
        u.join(1, 3);
        assert_eq!(u.find(4), 1);
        assert_eq!(u.find(0), 0);
        u.join(4, 4);
        assert_eq!(u.find(3), 1);
        let mut w = Work {
            steps: 0,
            max: 3,
            why: None,
        };
        assert!(w.spend(2));
        assert!(w.spend(1));
        assert!(!w.spend(1));
        assert!(w.why.is_some());
        assert!(!w.spend(0));
        // a count that would overflow stays at the top and is not a panic
        let mut w = Work {
            steps: u64::MAX,
            max: u64::MAX,
            why: None,
        };
        w.spend(u64::MAX);
        assert_eq!(w.steps, u64::MAX);
    }

    #[test]
    fn layer_masks_meet_only_on_a_shared_layer_and_ignore_a_place_past_the_end() {
        let (mut a, mut b): (Mask, Mask) = ([0; 4], [0; 4]);
        mask_set(&mut a, 0);
        mask_set(&mut a, 130);
        mask_set(&mut b, 1);
        mask_set(&mut b, MAX_LAYERS + 5);
        assert!(!mask_meets(&a, &b));
        mask_set(&mut b, 130);
        assert!(mask_meets(&a, &b));
    }

    #[test]
    fn boxes_meet_when_they_touch() {
        assert!(boxes_meet(&[0.0, 0.0, 1.0, 1.0], &[1.0, 1.0, 2.0, 2.0]));
        assert!(!boxes_meet(&[0.0, 0.0, 1.0, 1.0], &[1.1, 0.0, 2.0, 1.0]));
    }
}
