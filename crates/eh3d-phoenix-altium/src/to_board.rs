// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/to_board.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The objects of a document as a board of the design model.
//!
//! The same file always gives the same board. What the model does not hold is left out and what
//! it holds in another form is changed, and both are counted in the findings.

use std::collections::{BTreeMap, BTreeSet};

use eh3d_phoenix_board::connectivity::point_in_polygon;
use eh3d_phoenix_board::{
    ArcSettings, Board, Component, DrillSlot, Footprint, Id, Keepout, KeepoutKind, KeepoutSide,
    Layer, LayerKind, Net, OutlineArc, Pad, PadMargins, PadNet, PadShape, Segment, Side, SilkItem,
    Track, Via, Zone,
};
use eh3d_phoenix_model::{segments_intersect, Nm, Point, Udeg};

use crate::codes::{AltiumError, Finding, APPROXIMATED, BOARD_INVALID, LEFT_OUT, TOO_LARGE};
use crate::pcb::{
    is_copper, is_plane, ArcEdge, Common, PcbArc, PcbDoc, PcbPad, PcbRegion, Place, Vertex, BOTTOM,
    BOTTOM_OVERLAY, MULTI_LAYER, TOP, TOP_OVERLAY,
};
use crate::pcblib::PcbLib;
use crate::Limits;

/// The net of the tracks, vias and pours that have none in the file.
pub const NO_NET: &str = "ALTIUM-NO-NET";

/// The clearance given to every pour: the rules of the file are not read.
pub const ZONE_CLEARANCE_NM: i64 = 254_000;

const BASE_MS: u64 = 1_700_000_000_000;
const FULL_TURN: i64 = 360_000_000;
/// The most corners of a polygon whose edges are tested for crossing each other; the checks of the
/// model do not test a longer one either.
const MAX_CROSS_CHECKED: usize = 10_000;

/// How many things of each kind the board has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Copper layers.
    pub copper_layers: usize,
    /// Corners of the outline.
    pub outline_corners: usize,
    /// Openings of the board.
    pub cutouts: usize,
    /// Nets.
    pub nets: usize,
    /// Placed parts, the free pads included.
    pub components: usize,
    /// Pads of all placed parts.
    pub pads: usize,
    /// Pads with a net.
    pub pad_nets: usize,
    /// Tracks.
    pub tracks: usize,
    /// Vias.
    pub vias: usize,
    /// Pours.
    pub zones: usize,
    /// Strokes of the silkscreen.
    pub strokes: usize,
}

/// A board made from a file, with what was not carried into it.
#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    /// The board.
    pub board: Board,
    /// What was left out or changed.
    pub findings: Vec<Finding>,
    /// The counts.
    pub counts: Counts,
}

fn refused(why: impl Into<String>) -> AltiumError {
    AltiumError::new(BOARD_INVALID, why)
}

/// Degrees as micro-degrees in 0 to 360; a value that is not finite is zero.
fn turn_udeg(degrees: f64) -> i64 {
    if !degrees.is_finite() {
        return 0;
    }
    ((degrees.rem_euclid(360.0) * 1e6).round() as i64).rem_euclid(FULL_TURN)
}

/// A vector turned counter-clockwise. Right angles are exact.
fn turned(x: i64, y: i64, udeg: i64) -> Place {
    match udeg.rem_euclid(FULL_TURN) {
        0 => (x, y),
        90_000_000 => (y.saturating_neg(), x),
        180_000_000 => (x.saturating_neg(), y.saturating_neg()),
        270_000_000 => (y, x.saturating_neg()),
        a => {
            let (s, c) = (a as f64 / 1e6).to_radians().sin_cos();
            (
                (x as f64 * c - y as f64 * s).round() as i64,
                (x as f64 * s + y as f64 * c).round() as i64,
            )
        }
    }
}

fn on_circle(center: Place, radius: f64, degrees: f64) -> Place {
    let (s, c) = degrees.to_radians().sin_cos();
    (
        center.0.saturating_add((radius * c).round() as i64),
        center.1.saturating_add((radius * s).round() as i64),
    )
}

fn angle_of(from: Place, center: Place) -> f64 {
    let dx = from.0.saturating_sub(center.0) as f64;
    let dy = from.1.saturating_sub(center.1) as f64;
    dy.atan2(dx).to_degrees()
}

fn apart(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// True for a span (0 to 360 degrees) that is nothing or all of the circle, or not a number.
fn is_whole_turn(span: f64) -> bool {
    !(1e-6..=360.0 - 1e-6).contains(&span)
}

/// The signed sweep in degrees of the edge of a ring that leaves `from`: the file gives the arc
/// counter-clockwise from its start to its end, and the ring walks it from whichever of the two is
/// at `from`.
fn edge_sweep(from: Place, arc: &ArcEdge) -> Option<f64> {
    let span = (arc.end_deg - arc.start_deg).rem_euclid(360.0);
    if is_whole_turn(span) {
        return None;
    }
    let at = angle_of(from, arc.center);
    if apart(at, arc.start_deg) <= apart(at, arc.end_deg) {
        Some(span)
    } else {
        Some(-span)
    }
}

/// The corners of a ring without the repeated ones; the corner that closes the ring is dropped.
fn clean_ring(points: &[Place]) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::with_capacity(points.len());
    for p in points {
        if out.last() != Some(p) {
            out.push(*p);
        }
    }
    while out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    out
}

/// The same for corners that carry the arc of their edge: of two corners at one place the edge of
/// the second is the one with a length.
fn clean_vertices(vertices: &[Vertex]) -> Vec<Vertex> {
    let mut out: Vec<Vertex> = Vec::with_capacity(vertices.len());
    for v in vertices {
        match out.last_mut() {
            Some(last) if last.at == v.at => *last = *v,
            _ => out.push(*v),
        }
    }
    while out.len() > 1 && out.first().map(|v| v.at) == out.last().map(|v| v.at) {
        out.pop();
    }
    out
}

/// The pieces of an arc; a circle is two halves.
fn arc_pieces(arc: &PcbArc) -> Vec<(Place, Place, i64)> {
    let radius = arc.radius as f64;
    let span = (arc.end_deg - arc.start_deg).rem_euclid(360.0);
    let start = on_circle(arc.center, radius, arc.start_deg);
    if is_whole_turn(span) {
        let half = on_circle(arc.center, radius, arc.start_deg + 180.0);
        if start == half {
            return Vec::new();
        }
        return vec![(start, half, FULL_TURN / 2), (half, start, FULL_TURN / 2)];
    }
    let end = on_circle(arc.center, radius, arc.end_deg);
    let sweep = (span * 1e6).round() as i64;
    if start == end || sweep <= 0 || sweep >= FULL_TURN {
        return Vec::new();
    }
    vec![(start, end, sweep)]
}

/// An opening cut in the pours of a layer.
fn is_pour_cutout(region: &PcbRegion) -> bool {
    region.kind == 1 && !region.board_cutout && !region.common.keepout && !region.common.in_pour
}

struct Make<'a> {
    doc: &'a PcbDoc,
    limits: &'a Limits,
    board: Board,
    next: u64,
    copper: BTreeMap<u8, Id>,
    silk: BTreeMap<u8, Id>,
    nets: BTreeMap<String, Id>,
    footprints: BTreeMap<String, Id>,
    footprint_names: BTreeSet<String>,
    references: BTreeSet<String>,
    left: BTreeMap<&'static str, usize>,
    changed: BTreeMap<&'static str, usize>,
    crossing_tests: u64,
    points: usize,
}

impl<'a> Make<'a> {
    fn new(doc: &'a PcbDoc, limits: &'a Limits) -> Make<'a> {
        Make {
            doc,
            limits,
            board: Board::default(),
            next: 0,
            copper: BTreeMap::new(),
            silk: BTreeMap::new(),
            nets: BTreeMap::new(),
            footprints: BTreeMap::new(),
            footprint_names: BTreeSet::new(),
            references: BTreeSet::new(),
            left: BTreeMap::new(),
            changed: BTreeMap::new(),
            crossing_tests: 0,
            points: 0,
        }
    }

    /// A footprint of a library: its own name, a number after it when another has it.
    fn library_footprint(&mut self, name: &str, pads: Vec<Pad>) -> Result<(), AltiumError> {
        let wanted = if name.trim().is_empty() {
            self.change("a footprint with no name gets one");
            "ALTIUM"
        } else {
            name.trim()
        };
        let mut unique = wanted.to_owned();
        let mut n = 1usize;
        while !self.footprint_names.insert(unique.clone()) {
            n += 1;
            unique = format!("{wanted}#{n}");
        }
        let mut map = BTreeMap::new();
        for pad in pads {
            let id = self.id()?;
            map.insert(id, pad);
        }
        let id = self.id()?;
        self.board.footprints.insert(
            id,
            Footprint {
                name: unique,
                pads: map,
            },
        );
        Ok(())
    }

    fn id(&mut self) -> Result<Id, AltiumError> {
        self.next += 1;
        Id::from_parts(BASE_MS + self.next, 0, self.next)
            .map_err(|e| refused(format!("an id cannot be made: {e}")))
    }

    fn leave(&mut self, what: &'static str, n: usize) {
        if n > 0 {
            *self.left.entry(what).or_insert(0) += n;
        }
    }

    fn change(&mut self, what: &'static str) {
        *self.changed.entry(what).or_insert(0) += 1;
    }

    fn nm(&self, v: i64) -> Result<Nm, AltiumError> {
        Nm::new(v).map_err(|_| refused(format!("{v} nm is outside the range of the board")))
    }

    fn point(&self, p: Place) -> Result<Point, AltiumError> {
        Ok(Point {
            x_nm: self.nm(p.0)?,
            y_nm: self.nm(p.1)?,
        })
    }

    fn polygon(&self, ring: &[Place]) -> Result<Vec<Point>, AltiumError> {
        ring.iter().map(|p| self.point(*p)).collect()
    }

    fn udeg(&self, v: i64) -> Result<Udeg, AltiumError> {
        Udeg::new(v).map_err(|_| refused("a turn is out of range"))
    }

    /// True when two edges of the polygon that are not neighbours touch.
    fn crosses(&mut self, points: &[Point]) -> Result<bool, AltiumError> {
        let n = points.len();
        if n > MAX_CROSS_CHECKED {
            return Ok(false);
        }
        let tests = (n as u64) * (n as u64) / 2;
        self.crossing_tests = self.crossing_tests.saturating_add(tests);
        if self.crossing_tests > self.limits.max_crossing_tests {
            return Err(AltiumError::new(
                TOO_LARGE,
                "the polygons need more crossing tests than max_crossing_tests",
            ));
        }
        for i in 0..n {
            for j in (i + 2)..n {
                if i == 0 && j == n - 1 {
                    continue;
                }
                if segments_intersect(
                    points[i],
                    points[(i + 1) % n],
                    points[j],
                    points[(j + 1) % n],
                ) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// A ring of places as a polygon the board accepts, `None` when it is not one.
    fn ring(&mut self, places: &[Place]) -> Result<Option<Vec<Point>>, AltiumError> {
        let clean = clean_ring(places);
        if clean.len() < 3 {
            return Ok(None);
        }
        let polygon = self.polygon(&clean)?;
        Ok((!self.crosses(&polygon)?).then_some(polygon))
    }

    fn net_named(&mut self, name: &str) -> Result<Id, AltiumError> {
        let name = if name.is_empty() { NO_NET } else { name };
        if let Some(id) = self.nets.get(name) {
            return Ok(*id);
        }
        let id = self.id()?;
        self.nets.insert(name.to_owned(), id);
        self.board.nets.insert(
            id,
            Net {
                name: name.to_owned(),
            },
        );
        Ok(id)
    }

    fn net(&mut self, index: Option<usize>) -> Result<Id, AltiumError> {
        let doc = self.doc;
        let name = index
            .and_then(|i| doc.nets.get(i))
            .map_or("", String::as_str);
        self.net_named(name)
    }

    fn layers(&mut self) -> Result<(), AltiumError> {
        let doc = self.doc;
        let name_of = |number: u8| {
            doc.layer_names
                .get(&number)
                .cloned()
                .unwrap_or_else(|| format!("Layer {number}"))
        };
        for number in &doc.copper {
            if self.copper.contains_key(number) {
                continue;
            }
            let id = self.id()?;
            self.board.layers.insert(
                id,
                Layer {
                    name: name_of(*number),
                    kind: LayerKind::Copper,
                    side: None,
                },
            );
            self.copper.insert(*number, id);
            self.board.copper_stack.push(id);
            if is_plane(*number) {
                self.change("an internal plane is a copper layer without its negative copper");
            }
        }
        for (number, side) in [(TOP_OVERLAY, Side::Top), (BOTTOM_OVERLAY, Side::Bottom)] {
            let id = self.id()?;
            self.board.layers.insert(
                id,
                Layer {
                    name: name_of(number),
                    kind: LayerKind::Silkscreen,
                    side: Some(side),
                },
            );
            self.silk.insert(number, id);
        }
        Ok(())
    }

    fn outline(&mut self) -> Result<(), AltiumError> {
        let doc = self.doc;
        let corners = clean_vertices(&doc.outline);
        if corners.len() < 3 {
            self.leave("an outline with fewer than three corners", 1);
        } else {
            let places: Vec<Place> = corners.iter().map(|v| v.at).collect();
            self.board.outline = self.polygon(&places)?;
            for (i, corner) in corners.iter().enumerate() {
                let sweep = corner.arc.as_ref().and_then(|a| edge_sweep(corner.at, a));
                if let Some(degrees) = sweep {
                    let sweep = self.udeg((degrees * 1e6).round() as i64)?;
                    let edge = u32::try_from(i).map_err(|_| refused("too many corners"))?;
                    self.board.outline_arcs.push(OutlineArc { edge, sweep });
                }
            }
            let flat = self.board.outline_polygon(&ArcSettings::current());
            if self.crosses(&flat)? {
                self.board.outline.clear();
                self.board.outline_arcs.clear();
                self.leave("an outline that crosses itself", 1);
            }
        }
        for region in doc.regions.iter().filter(|r| r.board_cutout) {
            match self.ring(&region.outline)? {
                Some(polygon) => self.board.outline_cutouts.push(polygon),
                None => self.leave("an opening of the board that is not a polygon", 1),
            }
        }
        Ok(())
    }

    /// A pad of the file as a pad of a footprint whose origin is `origin`, turned `part_turn` on
    /// the side `side`.
    fn pad(
        &mut self,
        pad: &PcbPad,
        origin: Place,
        part_turn: i64,
        side: Side,
    ) -> Result<Option<Pad>, AltiumError> {
        let layer = pad.common.layer;
        let layers: Vec<Id> = if layer == MULTI_LAYER {
            self.board.copper_stack.clone()
        } else if let Some(id) = self.copper.get(&layer).copied() {
            vec![id]
        } else {
            self.leave("a pad on a layer that is not copper", 1);
            return Ok(None);
        };
        let on_bottom = layer == BOTTOM;
        let (width, height) = if on_bottom { pad.bottom } else { pad.top };
        let code = pad.shapes[if on_bottom { 2 } else { 0 }];
        let rounded = if on_bottom {
            pad.round_bottom
        } else {
            pad.round_top
        };
        if layer == MULTI_LAYER
            && (pad.top != pad.inner
                || pad.top != pad.bottom
                || pad.shapes[0] != pad.shapes[1]
                || pad.shapes[0] != pad.shapes[2])
        {
            self.change("a pad with other shapes on other layers keeps the one of the top layer");
        }
        let mut roundness = 0u16;
        let shape = if width <= 0 || height <= 0 {
            if pad.hole <= 0 {
                self.leave("a pad with no size", 1);
                return Ok(None);
            }
            PadShape::Circle {
                diameter: self.nm(pad.hole)?,
            }
        } else {
            let (w, h) = (self.nm(width)?, self.nm(height)?);
            let rect = PadShape::Rect {
                width: w,
                height: h,
            };
            if let Some(percent) = rounded {
                roundness = u16::from(percent.min(100)) * 10;
                rect
            } else if code == 1 && width == height {
                PadShape::Circle { diameter: w }
            } else if code == 1 {
                PadShape::Oblong {
                    width: w,
                    height: h,
                }
            } else {
                if code != 2 {
                    self.change("an octagonal or unknown pad shape is a rectangle");
                }
                rect
            }
        };
        let drill = if pad.hole > 0 {
            Some(self.nm(pad.hole)?)
        } else {
            None
        };
        if pad.square_hole {
            self.change("a square hole is round");
        }
        let slot = match pad.slot {
            Some((length, turn)) if drill.is_some() && length > pad.hole => {
                let half = turn.rem_euclid(180.0);
                if apart(half, 0.0) > 0.01 && apart(half, 90.0) > 0.01 && apart(half, 180.0) > 0.01
                {
                    self.change("a slot at an odd angle lies along one axis of its pad");
                }
                Some(DrillSlot {
                    length: self.nm(length)?,
                    upright: half > 45.0 && half < 135.0,
                })
            }
            _ => None,
        };
        let moved = (
            pad.at.0.saturating_sub(origin.0),
            pad.at.1.saturating_sub(origin.1),
        );
        let (x, y) = turned(moved.0, moved.1, -part_turn);
        let local = match side {
            Side::Top => (x, y),
            Side::Bottom => (x.saturating_neg(), y),
        };
        let on_board = turn_udeg(pad.rotation_deg);
        let own = match side {
            Side::Top => on_board - part_turn,
            Side::Bottom => part_turn - on_board,
        };
        Ok(Some(Pad {
            number: pad.number.clone(),
            shape,
            at: self.point(local)?,
            rotation: self.udeg(own.rem_euclid(FULL_TURN))?,
            drill,
            layers,
            roundness,
            plated: drill.is_none() || pad.plated,
            slot,
            margins: PadMargins::default(),
            copper: None,
        }))
    }

    fn reference(&mut self, wanted: &str) -> String {
        let mut name = wanted.to_owned();
        let mut n = 1usize;
        while !self.references.insert(name.clone()) {
            n += 1;
            name = format!("{wanted}_{n}");
        }
        name
    }

    /// Places a part with its footprint; footprints that are the same are one.
    fn place(
        &mut self,
        name: &str,
        pads: Vec<(Pad, Option<usize>)>,
        mut component: Component,
    ) -> Result<(), AltiumError> {
        let key = format!(
            "{name}\u{1}{:?}",
            pads.iter().map(|p| &p.0).collect::<Vec<_>>()
        );
        let footprint = match self.footprints.get(&key).copied() {
            Some(id) => id,
            None => {
                let mut map = BTreeMap::new();
                for (pad, _) in &pads {
                    let id = self.id()?;
                    map.insert(id, pad.clone());
                }
                let mut unique = name.to_owned();
                let mut n = 1usize;
                while !self.footprint_names.insert(unique.clone()) {
                    n += 1;
                    unique = format!("{name}#{n}");
                }
                let id = self.id()?;
                self.board.footprints.insert(
                    id,
                    Footprint {
                        name: unique,
                        pads: map,
                    },
                );
                self.footprints.insert(key, id);
                id
            }
        };
        // the pads of a footprint were given their ids in the order of the list
        let ids: Vec<Id> = self
            .board
            .footprints
            .get(&footprint)
            .map(|f| f.pads.keys().copied().collect())
            .unwrap_or_default();
        component.footprint = footprint;
        let at = self.id()?;
        self.board.components.insert(at, component);
        for ((_, net), pad) in pads.iter().zip(ids) {
            if net.is_some() {
                let net = self.net(*net)?;
                self.board.pad_nets.push(PadNet {
                    component: at,
                    pad,
                    net,
                });
            }
        }
        Ok(())
    }

    fn parts(&mut self) -> Result<(), AltiumError> {
        let doc = self.doc;
        let mut of_part: BTreeMap<usize, Vec<&PcbPad>> = BTreeMap::new();
        let mut free: Vec<&PcbPad> = Vec::new();
        for pad in &doc.pads {
            match pad.common.component {
                Some(i) if i < doc.components.len() => of_part.entry(i).or_default().push(pad),
                _ => free.push(pad),
            }
        }
        for (i, part) in doc.components.iter().enumerate() {
            let turn = turn_udeg(part.rotation_deg);
            let side = if part.bottom { Side::Bottom } else { Side::Top };
            let mut pads = Vec::new();
            for pad in of_part.remove(&i).unwrap_or_default() {
                if let Some(made) = self.pad(pad, part.at, turn, side)? {
                    pads.push((made, pad.common.net));
                }
            }
            if pads.is_empty() {
                self.leave("a part with no copper pad", 1);
                continue;
            }
            let wanted = if part.designator.trim().is_empty() {
                self.change("a part with no reference gets one");
                format!("ALTIUM{}", i + 1)
            } else {
                part.designator.trim().to_owned()
            };
            let refdes = self.reference(&wanted);
            if refdes != wanted {
                self.change("a reference that two parts share gets a number");
            }
            let component = Component {
                refdes,
                value: part.comment.clone(),
                symbol: None,
                footprint: self.id()?,
                at: self.point(part.at)?,
                rotation: self.udeg(turn)?,
                side,
            };
            let name = if part.pattern.is_empty() {
                wanted.as_str()
            } else {
                part.pattern.as_str()
            };
            self.place(name, pads, component)?;
        }
        for (i, pad) in free.into_iter().enumerate() {
            let Some(made) = self.pad(pad, pad.at, 0, Side::Top)? else {
                continue;
            };
            self.change("a pad of no part is a part of its own");
            let refdes = self.reference(&format!("PAD{}", i + 1));
            let component = Component {
                refdes,
                value: String::new(),
                symbol: None,
                footprint: self.id()?,
                at: self.point(pad.at)?,
                rotation: Udeg::ZERO,
                side: Side::Top,
            };
            self.place("FREE_PAD", vec![(made, pad.common.net)], component)?;
        }
        Ok(())
    }

    /// A line or arc: a track on copper, a stroke on a silkscreen layer.
    fn draw(&mut self, head: Common, width: i64, path: Vec<Segment>) -> Result<(), AltiumError> {
        if head.keepout {
            self.leave("a line that only keeps copper away", 1);
            return Ok(());
        }
        if head.in_pour {
            self.leave(
                "a line of the filling of a pour (the pour itself is read)",
                1,
            );
            return Ok(());
        }
        if width <= 0 || path.is_empty() {
            self.leave("a line with no width or no length", 1);
            return Ok(());
        }
        if let Some(layer) = self.copper.get(&head.layer).copied() {
            if head.component.is_some() {
                self.change("a copper line drawn inside a part is a track of the board");
            }
            let net = self.net(head.net)?;
            let width = self.nm(width)?;
            let id = self.id()?;
            self.board.tracks.insert(
                id,
                Track {
                    net,
                    layer,
                    width,
                    path,
                },
            );
        } else if let Some(layer) = self.silk.get(&head.layer).copied() {
            let width = self.nm(width)?;
            let id = self.id()?;
            self.board
                .silkscreen
                .insert(id, SilkItem::Stroke { layer, width, path });
        } else {
            self.leave("a line of a mechanical, mask, paste or keep-out layer", 1);
        }
        Ok(())
    }

    fn lines(&mut self) -> Result<(), AltiumError> {
        let doc = self.doc;
        for track in &doc.tracks {
            let (start, end) = (self.point(track.from)?, self.point(track.to)?);
            let path = if start == end {
                Vec::new()
            } else {
                vec![Segment::Line { start, end }]
            };
            self.draw(track.common, track.width, path)?;
        }
        for arc in &doc.arcs {
            let mut path = Vec::new();
            for (from, to, sweep) in arc_pieces(arc) {
                path.push(Segment::Arc {
                    start: self.point(from)?,
                    end: self.point(to)?,
                    sweep: self.udeg(sweep)?,
                });
            }
            self.draw(arc.common, arc.width, path)?;
        }
        Ok(())
    }

    fn vias(&mut self) -> Result<(), AltiumError> {
        let doc = self.doc;
        for via in &doc.vias {
            let place = |number: u8| doc.copper.iter().position(|l| *l == number);
            let (Some(a), Some(b)) = (place(via.from), place(via.to)) else {
                self.leave("a via between layers that are not in the stack", 1);
                continue;
            };
            if a == b || via.hole <= 0 || via.diameter <= via.hole {
                self.leave("a via with no ring or no span of two layers", 1);
                continue;
            }
            let (first, last) = (doc.copper[a.min(b)], doc.copper[a.max(b)]);
            let (Some(from_layer), Some(to_layer)) = (
                self.copper.get(&first).copied(),
                self.copper.get(&last).copied(),
            ) else {
                continue;
            };
            let net = self.net(via.common.net)?;
            let at = self.point(via.at)?;
            let drill = self.nm(via.hole)?;
            let diameter = self.nm(via.diameter)?;
            let id = self.id()?;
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
        Ok(())
    }

    fn add_zone(
        &mut self,
        net: Option<usize>,
        layer: Id,
        outline: Vec<Point>,
        cutouts: Vec<Vec<Point>>,
    ) -> Result<Id, AltiumError> {
        let net = self.net(net)?;
        let clearance = self.nm(ZONE_CLEARANCE_NM)?;
        let id = self.id()?;
        self.board.zones.insert(
            id,
            Zone {
                net,
                layer,
                outline,
                clearance,
                cutouts,
            },
        );
        self.change("a pour gets a clearance of 0.254 mm (the rules of the file are not read)");
        Ok(id)
    }

    /// The edge of a pour with its arcs cut into straight pieces of at most five degrees.
    fn flatten(&mut self, vertices: &[Vertex]) -> Result<Vec<Place>, AltiumError> {
        let corners = clean_vertices(vertices);
        let mut out = Vec::new();
        for corner in &corners {
            out.push(corner.at);
            let Some(arc) = corner.arc else {
                continue;
            };
            let Some(sweep) = edge_sweep(corner.at, &arc) else {
                continue;
            };
            let dx = corner.at.0.saturating_sub(arc.center.0) as f64;
            let dy = corner.at.1.saturating_sub(arc.center.1) as f64;
            let radius = dx.hypot(dy);
            let from = angle_of(corner.at, arc.center);
            let pieces = ((sweep.abs() / 5.0).ceil() as usize).clamp(1, 72);
            self.points = self.points.saturating_add(pieces);
            if self.points > self.limits.max_points {
                return Err(AltiumError::new(TOO_LARGE, "more points than max_points"));
            }
            for k in 1..pieces {
                let a = from + sweep * k as f64 / pieces as f64;
                out.push(on_circle(arc.center, radius, a));
            }
        }
        Ok(out)
    }

    fn pours(&mut self) -> Result<(), AltiumError> {
        let doc = self.doc;
        let mut ordered: Vec<(i64, Id)> = Vec::new();
        for pour in &doc.polygons {
            if pour.keepout {
                let places = self.flatten(&pour.outline)?;
                match self.ring(&places)? {
                    Some(outline) => self.keep_out(pour.layer, outline),
                    None => self.leave("a pour whose edge is not a polygon", 1),
                }
                continue;
            }
            let Some(layer) = pour.layer.and_then(|l| self.copper.get(&l).copied()) else {
                self.leave("a pour on a layer that is not copper", 1);
                continue;
            };
            let places = self.flatten(&pour.outline)?;
            let Some(outline) = self.ring(&places)? else {
                self.leave("a pour whose edge is not a polygon", 1);
                continue;
            };
            if pour.hatched {
                self.change("a hatched pour is a solid one");
            }
            let id = self.add_zone(pour.net, layer, outline, Vec::new())?;
            ordered.push((pour.order, id));
        }
        // the pour that is filled first keeps its copper where two overlap
        ordered.sort();
        let count = ordered.len();
        if count > 1 {
            for (rank, (_, id)) in ordered.into_iter().enumerate() {
                let priority = i32::try_from(count - 1 - rank).unwrap_or(0);
                self.board.set_zone_priority(id, priority);
            }
        }
        self.pour_cutouts()
    }

    /// The openings that the designer cut in the pours, before any other copper is a zone. One
    /// that no pour of its layers holds whole keeps tracks and pours out of its area instead, and
    /// so does one that also crosses the edge of another pour.
    fn pour_cutouts(&mut self) -> Result<(), AltiumError> {
        let doc = self.doc;
        for region in doc.regions.iter().filter(|r| is_pour_cutout(r)) {
            let layer = self.copper.get(&region.common.layer).copied();
            let Some(outline) = self.ring(&region.outline)? else {
                self.leave("a region whose edge is not a polygon", 1);
                continue;
            };
            let (mut held, mut crossed) = (false, false);
            for zone in self.board.zones.values_mut() {
                if layer.is_some_and(|l| l != zone.layer) {
                    continue;
                }
                if outline.iter().all(|p| point_in_polygon(*p, &zone.outline)) {
                    zone.cutouts.push(outline.clone());
                    held = true;
                } else if outline.iter().any(|p| point_in_polygon(*p, &zone.outline))
                    || zone.outline.iter().any(|p| point_in_polygon(*p, &outline))
                {
                    crossed = true;
                }
            }
            if crossed || !held {
                let number = layer.map(|_| region.common.layer);
                self.keep_out(number, outline);
            }
        }
        Ok(())
    }

    /// An area of `layer` (`None`: of every layer) that takes no tracks and no pour.
    fn keep_out(&mut self, layer: Option<u8>, outline: Vec<Point>) {
        let side = match layer.filter(|l| self.copper.contains_key(l)) {
            Some(TOP) => KeepoutSide::Top,
            Some(BOTTOM) => KeepoutSide::Bottom,
            Some(_) => KeepoutSide::Inner,
            None => KeepoutSide::All,
        };
        self.board.keepouts.push(Keepout {
            kind: KeepoutKind::Route,
            side,
            height: None,
            outline,
        });
        self.change("an area that keeps copper away is a keep-out for tracks and pours");
    }

    fn solids(&mut self) -> Result<(), AltiumError> {
        let doc = self.doc;
        for region in doc
            .regions
            .iter()
            .filter(|r| !r.board_cutout && !is_pour_cutout(r))
        {
            if region.common.in_pour {
                self.leave("the filled copper of a pour (the pour is filled again)", 1);
                continue;
            }
            if region.common.keepout {
                match self.ring(&region.outline)? {
                    Some(outline) => self.keep_out(Some(region.common.layer), outline),
                    None => self.leave("a region whose edge is not a polygon", 1),
                }
                continue;
            }
            if region.kind != 0 {
                self.leave("a region that is not copper", 1);
                continue;
            }
            let Some(layer) = self.copper.get(&region.common.layer).copied() else {
                self.leave("a region on a layer that is not copper", 1);
                continue;
            };
            let Some(outline) = self.ring(&region.outline)? else {
                self.leave("a region whose edge is not a polygon", 1);
                continue;
            };
            let mut cutouts = Vec::new();
            for hole in &region.holes {
                match self.ring(hole)? {
                    Some(polygon) => cutouts.push(polygon),
                    None => self.leave("a hole of a region that is not a polygon", 1),
                }
            }
            self.add_zone(region.common.net, layer, outline, cutouts)?;
            self.change("a solid area of copper is a pour of the board");
        }
        for fill in &doc.fills {
            let layer = self.copper.get(&fill.common.layer).copied();
            if layer.is_none() && !fill.common.keepout {
                self.leave("a solid rectangle that is not copper", 1);
                continue;
            }
            let middle = (
                fill.a.0.saturating_add(fill.b.0) / 2,
                fill.a.1.saturating_add(fill.b.1) / 2,
            );
            let turn = turn_udeg(fill.rotation_deg);
            let corners: Vec<Place> = [fill.a, (fill.b.0, fill.a.1), fill.b, (fill.a.0, fill.b.1)]
                .iter()
                .map(|c| {
                    let (x, y) = turned(
                        c.0.saturating_sub(middle.0),
                        c.1.saturating_sub(middle.1),
                        turn,
                    );
                    (middle.0.saturating_add(x), middle.1.saturating_add(y))
                })
                .collect();
            let Some(outline) = self.ring(&corners)? else {
                self.leave("a solid rectangle with no size", 1);
                continue;
            };
            let Some(layer) = layer.filter(|_| !fill.common.keepout) else {
                self.keep_out(Some(fill.common.layer), outline);
                continue;
            };
            self.add_zone(fill.common.net, layer, outline, Vec::new())?;
            self.change("a solid area of copper is a pour of the board");
        }
        Ok(())
    }

    fn finish(mut self, name: &str) -> Result<Import, AltiumError> {
        self.board.name = if name.is_empty() {
            "altium".to_owned()
        } else {
            name.to_owned()
        };
        self.board.pad_nets.sort_by_key(|p| p.pad_ref());
        let errors: Vec<String> = self
            .board
            .validate()
            .into_iter()
            .filter(|d| matches!(d.severity, eh3d_diagnostic::Severity::Error))
            .take(3)
            .map(|d| format!("{}: {}", d.code.as_deref().unwrap_or("-"), d.message))
            .collect();
        if !errors.is_empty() {
            return Err(refused(errors.join("; ")));
        }
        for (what, n) in &self.doc.not_read {
            *self.left.entry(*what).or_insert(0) += *n;
        }
        let mut findings = Vec::new();
        for (code, list) in [(LEFT_OUT, &self.left), (APPROXIMATED, &self.changed)] {
            for (what, count) in list {
                findings.push(Finding {
                    code,
                    what,
                    count: *count,
                });
            }
        }
        let b = &self.board;
        let counts = Counts {
            copper_layers: b.copper_stack.len(),
            outline_corners: b.outline.len(),
            cutouts: b.outline_cutouts.len(),
            nets: b.nets.len(),
            components: b.components.len(),
            pads: b
                .components
                .values()
                .filter_map(|c| b.footprints.get(&c.footprint))
                .map(|f| f.pads.len())
                .sum(),
            pad_nets: b.pad_nets.len(),
            tracks: b.tracks.len(),
            vias: b.vias.len(),
            zones: b.zones.len(),
            strokes: b.silkscreen.len(),
        };
        Ok(Import {
            board: self.board,
            findings,
            counts,
        })
    }
}

/// Turns a footprint library into a board of the design model that holds its footprints and no
/// part: the two copper layers that a pad through the board is on, and each footprint with its pads
/// placed about its origin.
pub fn library_to_board(lib: &PcbLib, name: &str, limits: &Limits) -> Result<Import, AltiumError> {
    let doc = PcbDoc {
        copper: vec![TOP, BOTTOM],
        layer_names: BTreeMap::from([
            (TOP, "Top Layer".to_owned()),
            (BOTTOM, "Bottom Layer".to_owned()),
            (TOP_OVERLAY, "Top Overlay".to_owned()),
            (BOTTOM_OVERLAY, "Bottom Overlay".to_owned()),
        ]),
        not_read: lib.not_read.clone(),
        ..PcbDoc::default()
    };
    let mut make = Make::new(&doc, limits);
    make.layers()?;
    for footprint in &lib.footprints {
        let mut pads = Vec::new();
        for pad in &footprint.pads {
            if let Some(made) = make.pad(pad, (0, 0), 0, Side::Top)? {
                pads.push(made);
            }
        }
        make.library_footprint(&footprint.name, pads)?;
    }
    make.finish(name)
}

/// Turns a document into a board of the design model. `name` is the name of the board.
pub fn to_board(doc: &PcbDoc, name: &str, limits: &Limits) -> Result<Import, AltiumError> {
    let mut make = Make::new(doc, limits);
    if !doc.copper.iter().all(|l| is_copper(*l)) || doc.copper.len() < 2 {
        return Err(refused("the stack of copper layers is not one"));
    }
    make.layers()?;
    make.outline()?;
    // every net of the file, also the ones that nothing uses
    for net in &doc.nets {
        if !net.is_empty() {
            make.net_named(net)?;
        }
    }
    make.parts()?;
    make.lines()?;
    make.vias()?;
    make.pours()?;
    make.solids()?;
    make.finish(name)
}
