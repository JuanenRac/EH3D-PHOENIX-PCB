// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/src/to_board.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! An IPC-2581 file read by [`crate::read`] turned into a board of the design model.
//!
//! The same file always gives the same board. One step is taken: the first one with a profile.
//!
//! * **Layers.** Signal and plane layers are the copper, in the order of the stack-up when it names
//!   all of them and of the list of layers otherwise; solder mask, paste, legend and document
//!   layers keep their kind and side.
//! * **Outline.** The profile with its arcs; its cutouts as straight pieces.
//! * **Parts.** A component gets a footprint made from the pads of the layers that name its pins
//!   (`PinRef`): shape, turn, layers and the hole of the padstack, at the place of the package pin.
//!   A part with no such pad is made from the pins of its package, as surface pads on its side.
//! * **Vias.** A pad of no pin whose padstack has a plated hole, and a via hole of a drill layer.
//! * **Copper.** Lines, arcs and polylines are tracks; regions are zones with their cutouts; their
//!   nets are the ones of their sets. Legend lines are strokes.
//!
//! What is not carried (negative layers and sets, thermal reliefs, user shapes, mask and paste
//! drawings, other steps, ...) is counted and said with `PHOENIX-IPC2581-023`. A file that cannot
//! be made into a board the checks of the model accept is refused with `PHOENIX-IPC2581-022`.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_PI_2, TAU};

use eh3d_phoenix_board::connectivity::pad_position;
use eh3d_phoenix_board::{
    Board, Component, Footprint, Id, Layer, LayerKind, Net, OutlineArc, Pad, PadCopper, PadForm,
    PadMargins, PadNet, PadRef, PadShape, Segment, Side as BoardSide, SilkItem, Track, Via, Zone,
};
use eh3d_phoenix_model::{Nm, Point, Udeg};
use serde::Serialize;

use crate::codes::{Finding, Ipc2581Error, Severity, BOARD_INVALID, BOARD_LEFT_OUT, READ_LIMIT};
use crate::read_model::{
    Hole, IpcComponent, IpcDoc, IpcLayer, IpcPad, IpcPadstack, IpcStep, LayerContent,
    LayerFunction, Plating, PolyPoint, Side,
};
use crate::settings::Ipc2581Settings;
use crate::shapes::{PrimShape, ShapeRef};

/// The net of the tracks, vias and zones that have none in the file.
pub const NO_NET: &str = "IPC-NO-NET";

const BASE_MS: u64 = 1_700_000_000_000;

/// The limits and choices of the conversion, from `config/ipc2581.cfg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoardOptions {
    /// The most pads, pins, parts, lines, arcs, polylines, regions and holes.
    pub max_objects: usize,
    /// The most points of all polygons together, arcs cut into pieces included.
    pub max_points: usize,
    /// The largest coordinate or size (absolute value), in nanometres.
    pub coordinate_limit_nm: i64,
    /// The most that a straight piece may be from the arc it replaces.
    pub arc_chord_nm: i64,
    /// The most pieces that replace one arc.
    pub arc_max_segments: usize,
    /// The ring of a via hole that has no pad, on each side.
    pub via_ring_nm: i64,
    /// The clearance of a zone made from a region.
    pub zone_clearance_nm: i64,
    /// Whether a pad of no pin and no via becomes a part of its own.
    pub free_pads_as_parts: bool,
}

impl From<&Ipc2581Settings> for BoardOptions {
    fn from(s: &Ipc2581Settings) -> BoardOptions {
        BoardOptions {
            max_objects: s.board_max_objects,
            max_points: s.board_max_points,
            coordinate_limit_nm: s.board_coordinate_limit_nm as i64,
            arc_chord_nm: s.board_arc_chord_nm as i64,
            arc_max_segments: s.board_arc_max_segments,
            via_ring_nm: s.board_via_ring_nm as i64,
            zone_clearance_nm: s.board_zone_clearance_nm as i64,
            free_pads_as_parts: s.board_free_pads_as_parts,
        }
    }
}

impl Default for BoardOptions {
    fn default() -> BoardOptions {
        BoardOptions::from(&Ipc2581Settings::default())
    }
}

/// How many things of each kind the board has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct BoardCounts {
    /// Layers.
    pub layers: usize,
    /// Copper layers.
    pub copper_layers: usize,
    /// Corners of the outline.
    pub outline_corners: usize,
    /// Cutouts of the board.
    pub cutouts: usize,
    /// Tracks.
    pub tracks: usize,
    /// Zones.
    pub zones: usize,
    /// Vias.
    pub vias: usize,
    /// Strokes of the legend.
    pub strokes: usize,
    /// Nets.
    pub nets: usize,
    /// Footprints.
    pub footprints: usize,
    /// Placed parts.
    pub components: usize,
    /// Pads of all footprints.
    pub pads: usize,
    /// Pads with a net.
    pub pad_nets: usize,
}

/// A board made from a file, with what was not carried into it.
#[derive(Debug, Clone, PartialEq)]
pub struct IpcBoard {
    /// The board.
    pub board: Board,
    /// What was left out or approximated.
    pub findings: Vec<Finding>,
    /// The counts.
    pub counts: BoardCounts,
}

impl IpcBoard {
    /// True when something of the file is not in the board.
    pub fn is_partial(&self) -> bool {
        self.findings.iter().any(|f| f.severity != Severity::Info)
    }
}

fn refused(why: impl Into<String>) -> Ipc2581Error {
    Ipc2581Error::new(BOARD_INVALID, why.into())
}

fn over(what: &str) -> Ipc2581Error {
    Ipc2581Error::new(READ_LIMIT, what)
}

/// The signed sweep in radians of an arc about `c` (positive is counter-clockwise); equal ends are
/// a full turn, `None` when an end is at the centre or the result is not finite.
fn sweep_rad(from: (i64, i64), to: (i64, i64), c: (i64, i64), clockwise: bool) -> Option<f64> {
    let a = (from.0.saturating_sub(c.0), from.1.saturating_sub(c.1));
    let b = (to.0.saturating_sub(c.0), to.1.saturating_sub(c.1));
    if a == (0, 0) || b == (0, 0) {
        return None;
    }
    let mut d = (b.1 as f64).atan2(b.0 as f64) - (a.1 as f64).atan2(a.0 as f64);
    if clockwise && d >= 0.0 {
        d -= TAU;
    } else if !clockwise && d <= 0.0 {
        d += TAU;
    }
    d.is_finite().then_some(d)
}

fn sweep_udeg(radians: f64) -> Option<Udeg> {
    let micro = (radians.to_degrees() * 1e6).round();
    if !micro.is_finite() {
        return None;
    }
    Udeg::new(micro as i64).ok()
}

/// Degrees as micro-degrees in 0 to 360; a value that is not finite is zero.
fn turn_udeg(degrees: f64) -> i64 {
    if !degrees.is_finite() {
        return 0;
    }
    ((degrees.rem_euclid(360.0) * 1e6).round() as i64).rem_euclid(360_000_000)
}

fn turn(x: i64, y: i64, udeg: i64) -> (i64, i64) {
    match udeg.rem_euclid(360_000_000) {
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

fn net_name(text: &str) -> Option<&str> {
    let t = text.trim();
    (!t.is_empty() && !t.eq_ignore_ascii_case("no net")).then_some(t)
}

/// The pads of one pin at one place, gathered from the layers.
struct PinPad {
    shape: PadShape,
    roundness: u16,
    copper: Option<PadCopper>,
    turn: i64,
    layers: Vec<Id>,
    padstack: String,
    net: String,
}

/// The pads of the pins of each part, by pin number and place.
type PinPads<'s> = BTreeMap<&'s str, BTreeMap<(String, (i64, i64)), PinPad>>;

/// The pads of no pin, by place and padstack.
type FreePads = BTreeMap<((i64, i64), String), Free>;

/// The pads of no pin at one place with one padstack.
struct Free {
    at: (i64, i64),
    padstack: String,
    layers: Vec<usize>,
    size: Option<(PadShape, u16)>,
    turn: i64,
    net: String,
    usage_via: bool,
}

struct Plan {
    id: Id,
    kind: LayerKind,
    negative: bool,
}

struct Make<'a> {
    doc: &'a IpcDoc,
    opt: &'a BoardOptions,
    board: Board,
    n: u64,
    points: usize,
    plans: BTreeMap<String, Plan>,
    copper: Vec<Id>,
    nets: BTreeMap<String, Id>,
    left: BTreeMap<&'static str, usize>,
    approx: BTreeMap<&'static str, usize>,
    /// The vias made: their place and the copper layers they go from and to.
    via_places: BTreeSet<((i64, i64), usize, usize)>,
    footprints: BTreeMap<String, Id>,
    /// The names the footprints of the board have, and for each name given out the number of the last one made with it.
    footprint_names: BTreeMap<String, usize>,
    refdes: BTreeSet<String>,
}

impl<'a> Make<'a> {
    fn id(&mut self) -> Result<Id, Ipc2581Error> {
        self.n += 1;
        Id::from_parts(BASE_MS + self.n, 0, self.n)
            .map_err(|e| refused(format!("an id cannot be made: {e}")))
    }

    fn leave(&mut self, why: &'static str, n: usize) {
        if n > 0 {
            *self.left.entry(why).or_insert(0) += n;
        }
    }

    fn approximate(&mut self, why: &'static str) {
        *self.approx.entry(why).or_insert(0) += 1;
    }

    fn nm(&self, v: i64) -> Result<Nm, Ipc2581Error> {
        let range = || refused(format!("{v} nm is outside the range of the board"));
        if v.unsigned_abs() > self.opt.coordinate_limit_nm.unsigned_abs() {
            return Err(range());
        }
        Nm::new(v).map_err(|_| range())
    }

    fn pt(&self, p: (i64, i64)) -> Result<Point, Ipc2581Error> {
        Ok(Point {
            x_nm: self.nm(p.0)?,
            y_nm: self.nm(p.1)?,
        })
    }

    fn spend(&mut self, n: usize) -> Result<(), Ipc2581Error> {
        self.points = self.points.saturating_add(n);
        if self.points > self.opt.max_points {
            return Err(over("the polygons hold more points than board_max_points"));
        }
        Ok(())
    }

    fn net(&mut self, name: &str) -> Result<Id, Ipc2581Error> {
        let name = net_name(name).unwrap_or(NO_NET);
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

    fn layers(&mut self) -> Result<(), Ipc2581Error> {
        let doc = self.doc;
        let mut ordered: Vec<&IpcLayer> = doc.layers.iter().collect();
        if let Some(stack) = doc.stackups.first() {
            let place: BTreeMap<&str, usize> = stack
                .layers
                .iter()
                .enumerate()
                .map(|(i, l)| (l.layer_ref.as_str(), i))
                .collect();
            let all_copper = doc
                .layers
                .iter()
                .filter(|l| l.function.is_copper())
                .all(|l| place.contains_key(l.name.as_str()));
            if all_copper {
                // only the copper moves: the other layers keep their order
                let mut copper: Vec<&IpcLayer> = ordered
                    .iter()
                    .copied()
                    .filter(|l| l.function.is_copper())
                    .collect();
                copper.sort_by_key(|l| place.get(l.name.as_str()).copied());
                let mut next = copper.into_iter();
                for slot in &mut ordered {
                    if slot.function.is_copper() {
                        if let Some(l) = next.next() {
                            *slot = l;
                        }
                    }
                }
            }
        }
        for layer in ordered {
            let kind = match layer.function {
                LayerFunction::Signal | LayerFunction::Plane => LayerKind::Copper,
                LayerFunction::SolderMask => LayerKind::SolderMask,
                LayerFunction::Paste => LayerKind::Paste,
                LayerFunction::Silkscreen => LayerKind::Silkscreen,
                LayerFunction::Document => LayerKind::Documentation,
                _ => continue,
            };
            if self.plans.contains_key(&layer.name) {
                self.leave("a layer with the name of another one", 1);
                continue;
            }
            let side = match (kind, layer.side) {
                (LayerKind::Copper, _) => None,
                (_, Side::Top) => Some(BoardSide::Top),
                (_, Side::Bottom) => Some(BoardSide::Bottom),
                _ => None,
            };
            let id = self.id()?;
            self.board.layers.insert(
                id,
                Layer {
                    name: layer.name.clone(),
                    kind,
                    side,
                },
            );
            if kind == LayerKind::Copper {
                self.copper.push(id);
            }
            self.plans.insert(
                layer.name.clone(),
                Plan {
                    id,
                    kind,
                    negative: layer.negative,
                },
            );
        }
        if self.copper.is_empty() {
            return Err(refused("the file has no copper layer"));
        }
        self.board.copper_stack = self.copper.clone();
        Ok(())
    }

    /// The pieces of an arc after its start, ending at `to`.
    fn arc_points(
        &mut self,
        from: (i64, i64),
        to: (i64, i64),
        c: (i64, i64),
        clockwise: bool,
    ) -> Result<Vec<Point>, Ipc2581Error> {
        self.pt(from)?;
        self.pt(c)?;
        let end = self.pt(to)?;
        let Some(sweep) = sweep_rad(from, to, c, clockwise) else {
            return Ok(vec![end]);
        };
        let (ax, ay) = ((from.0 - c.0) as f64, (from.1 - c.1) as f64);
        let radius = ax.hypot(ay);
        let tolerance = self.opt.arc_chord_nm as f64;
        let step = if radius > tolerance {
            (2.0 * (1.0 - tolerance / radius).acos()).max(1e-9)
        } else {
            FRAC_PI_2
        };
        let pieces =
            ((sweep.abs() / step).ceil() as usize).clamp(1, self.opt.arc_max_segments.max(1));
        self.spend(pieces)?;
        let start = ay.atan2(ax);
        let mut out = Vec::with_capacity(pieces);
        for i in 1..pieces {
            let a = start + sweep * (i as f64) / (pieces as f64);
            let x = (c.0 as f64 + radius * a.cos()).round();
            let y = (c.1 as f64 + radius * a.sin()).round();
            if !x.is_finite() || !y.is_finite() {
                return Err(refused("a point of an arc is not a finite number"));
            }
            out.push(self.pt((x as i64, y as i64))?);
        }
        out.push(end);
        Ok(out)
    }

    /// A polygon as straight pieces, closed without repeating its first point.
    fn flatten(&mut self, points: &[PolyPoint]) -> Result<Vec<Point>, Ipc2581Error> {
        self.spend(points.len())?;
        let mut out = Vec::new();
        let mut from = (0, 0);
        for (i, p) in points.iter().enumerate() {
            let to = (p.x_nm, p.y_nm);
            match p.center_nm {
                Some(c) if i > 0 => out.extend(self.arc_points(from, to, c, p.clockwise)?),
                _ => out.push(self.pt(to)?),
            }
            from = to;
        }
        out.dedup();
        if out.len() > 1 && out.first() == out.last() {
            out.pop();
        }
        Ok(out)
    }

    fn outline(&mut self, step: &IpcStep) -> Result<(), Ipc2581Error> {
        let profile = step
            .profile
            .as_ref()
            .ok_or_else(|| refused("the step has no profile"))?;
        self.spend(profile.outer.len())?;
        let (corners, arcs) = self.ring(&profile.outer)?;
        if corners.len() < 3 {
            return Err(refused("the outline has fewer than three corners"));
        }
        self.board.outline = corners;
        self.board.outline_arcs = arcs;
        for cutout in &profile.cutouts {
            self.spend(cutout.len())?;
            let (polygon, arcs) = self.ring(cutout)?;
            if polygon.len() >= 3 {
                self.board.push_cutout(polygon, &arcs);
            } else {
                self.leave("a cutout with fewer than three corners", 1);
            }
        }
        Ok(())
    }

    /// The corners of a ring of the profile and its arcs, with the arcs kept as arcs.
    fn ring(&mut self, steps: &[PolyPoint]) -> Result<(Vec<Point>, Vec<OutlineArc>), Ipc2581Error> {
        let mut corners: Vec<Point> = Vec::new();
        let mut arcs = Vec::new();
        let mut from = (0, 0);
        for (i, p) in steps.iter().enumerate() {
            let to = (p.x_nm, p.y_nm);
            let point = self.pt(to)?;
            if let (Some(c), true) = (p.center_nm, i > 0) {
                if let Some(sweep) = sweep_rad(from, to, c, p.clockwise).and_then(sweep_udeg) {
                    let edge = u32::try_from(corners.len().saturating_sub(1))
                        .map_err(|_| refused("the outline has too many corners"))?;
                    arcs.push(OutlineArc { edge, sweep });
                }
            }
            corners.push(point);
            from = to;
        }
        if corners.len() > 1 && corners.first() == corners.last() {
            corners.pop();
        }
        if corners.len() < 3 {
            // a circle written as one arc: the polygon it is cut into
            corners = self.flatten(steps)?;
            arcs.clear();
        }
        Ok((corners, arcs))
    }

    /// The pad of the board that a shape stands for.
    fn pad_shape(&mut self, shape: &PrimShape) -> Option<(PadShape, u16)> {
        let limit = self.opt.coordinate_limit_nm;
        let size = |v: i64| (v > 0 && v <= limit).then(|| Nm::new(v).ok())?;
        let made = match *shape {
            PrimShape::Circle { diameter_nm } => (
                PadShape::Circle {
                    diameter: size(diameter_nm)?,
                },
                0,
            ),
            PrimShape::Rect {
                width_nm,
                height_nm,
            } => (
                PadShape::Rect {
                    width: size(width_nm)?,
                    height: size(height_nm)?,
                },
                0,
            ),
            PrimShape::RoundRect {
                width_nm,
                height_nm,
                radius_nm,
            } => {
                let shorter = i128::from(width_nm.min(height_nm).max(1));
                let roundness = (i128::from(radius_nm) * 2000 / shorter).clamp(0, 1000);
                (
                    PadShape::Rect {
                        width: size(width_nm)?,
                        height: size(height_nm)?,
                    },
                    u16::try_from(roundness).unwrap_or(0),
                )
            }
            PrimShape::Oval {
                width_nm,
                height_nm,
            } => (
                PadShape::Oblong {
                    width: size(width_nm)?,
                    height: size(height_nm)?,
                },
                0,
            ),
            PrimShape::Donut { outer_nm, .. } | PrimShape::Thermal { outer_nm, .. } => {
                let diameter = size(outer_nm)?;
                self.approximate("a donut or thermal pad is a full circle of its outer diameter");
                (PadShape::Circle { diameter }, 0)
            }
            PrimShape::Polygon { ref points_nm } => {
                let (x0, y0, x1, y1) = bounds(points_nm);
                (
                    PadShape::Rect {
                        width: size(x1.saturating_sub(x0))?,
                        height: size(y1.saturating_sub(y0))?,
                    },
                    0,
                )
            }
            PrimShape::Other(_) => return None,
        };
        Some(made)
    }

    /// The shape of a pad: its own, else the regular one of its padstack on the layer.
    fn shape_for(
        &mut self,
        shape: Option<&ShapeRef>,
        stack: Option<&IpcPadstack>,
        layer: &str,
    ) -> Option<(PadShape, u16)> {
        let found = self.primitive_for(shape, stack, layer)?;
        self.pad_shape(found)
    }

    /// The primitive of a pad: its own, else the regular one of its padstack on the layer.
    fn primitive_for<'s>(
        &self,
        shape: Option<&'s ShapeRef>,
        stack: Option<&'s IpcPadstack>,
        layer: &str,
    ) -> Option<&'s PrimShape>
    where
        'a: 's,
    {
        let doc = self.doc;
        let own = shape.and_then(|s| doc.resolve(s));
        own.or_else(|| {
            stack?
                .defs
                .iter()
                .filter(|d| !d.usage.eq_ignore_ascii_case("ANTIPAD"))
                .find(|d| d.layer == layer)
                .and_then(|d| d.shape.as_ref())
                .and_then(|s| doc.resolve(s))
        })
    }

    /// The copper of a pad that has an outline of its own.
    fn copper_for(
        &self,
        shape: Option<&ShapeRef>,
        stack: Option<&IpcPadstack>,
        layer: &str,
    ) -> Option<PadCopper> {
        let PrimShape::Polygon { points_nm } = self.primitive_for(shape, stack, layer)? else {
            return None;
        };
        let (x0, y0, x1, y1) = bounds(points_nm);
        let (cx, cy) = ((x0 + x1) / 2, (y0 + y1) / 2);
        let points = points_nm
            .iter()
            .filter_map(|(x, y)| Point::from_nm(x - cx, y - cy).ok())
            .collect();
        let offset = if (cx, cy) == (0, 0) {
            None
        } else {
            Point::from_nm(cx, cy).ok()
        };
        Some(PadCopper {
            form: Some(PadForm::Custom { points }),
            offset,
        })
    }

    fn drill(&self, hole: &Hole) -> Option<Nm> {
        (hole.diameter_nm > 0 && hole.diameter_nm <= self.opt.coordinate_limit_nm)
            .then(|| Nm::new(hole.diameter_nm).ok())?
    }

    fn add_via(
        &mut self,
        at: (i64, i64),
        drill: Nm,
        diameter: Nm,
        from: usize,
        to: usize,
        net: &str,
    ) -> Result<(), Ipc2581Error> {
        if diameter.get() <= drill.get() || from >= to || to >= self.copper.len() {
            self.leave("a via with no ring or no span of two copper layers", 1);
            return Ok(());
        }
        let at_point = self.pt(at)?;
        let net = self.net(net)?;
        let id = self.id()?;
        self.board.vias.insert(
            id,
            Via {
                net,
                at: at_point,
                drill,
                diameter,
                from_layer: self.copper[from],
                to_layer: self.copper[to],
            },
        );
        self.via_places.insert((at, from, to));
        Ok(())
    }

    /// A part with its footprint; footprints that are the same are one.
    fn place(
        &mut self,
        name: &str,
        pads: Vec<(Pad, String)>,
        component: Component,
    ) -> Result<(), Ipc2581Error> {
        let key = format!(
            "{name}\u{1}{:?}",
            pads.iter().map(|p| &p.0).collect::<Vec<_>>()
        );
        let mut ids = Vec::with_capacity(pads.len());
        let footprint = match self.footprints.get(&key) {
            Some(id) => {
                let id = *id;
                if let Some(f) = self.board.footprints.get(&id) {
                    // the pads of a footprint were given their ids in the order of the list
                    ids.extend(f.pads.keys().copied());
                }
                id
            }
            None => {
                let mut map = BTreeMap::new();
                for (pad, _) in &pads {
                    let id = self.id()?;
                    ids.push(id);
                    map.insert(id, pad.clone());
                }
                let mut unique = name.to_owned();
                // a name already given out gets the next number after the last one made with it, with no walk over the footprints made so far
                if self.footprint_names.contains_key(&unique) {
                    let mut n = self.footprint_names.get(name).copied().unwrap_or(1);
                    loop {
                        n += 1;
                        unique = format!("{name}#{n}");
                        if !self.footprint_names.contains_key(&unique) {
                            break;
                        }
                    }
                    self.footprint_names.insert(name.to_owned(), n);
                }
                self.footprint_names.entry(unique.clone()).or_insert(1);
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
        let at = self.id()?;
        self.board.components.insert(
            at,
            Component {
                footprint,
                ..component
            },
        );
        for ((_, net), pad) in pads.iter().zip(ids) {
            if net_name(net).is_some() {
                let net = self.net(net)?;
                self.board.pad_nets.push(PadNet {
                    component: at,
                    pad,
                    net,
                });
            }
        }
        Ok(())
    }

    fn parts(&mut self, step: &IpcStep) -> Result<(), Ipc2581Error> {
        let stacks: BTreeMap<&str, &IpcPadstack> = step
            .padstacks
            .iter()
            .map(|p| (p.name.as_str(), p))
            .collect();
        let mut pin_nets: BTreeMap<(&str, &str), &str> = BTreeMap::new();
        for net in &step.nets {
            for (c, p) in &net.pins {
                pin_nets.insert((c.as_str(), p.as_str()), net.name.as_str());
            }
        }
        // the pads of the copper layers, by pin and place, and the free ones by place
        let mut pins = PinPads::new();
        let mut free = FreePads::new();
        for content in &step.contents {
            self.leave(
                "a pad of the old form of a padstack (its shape and place are not read)",
                content.old_pads,
            );
            let Some((layer, negative, kind)) = self
                .plans
                .get(&content.layer)
                .map(|p| (p.id, p.negative, p.kind))
            else {
                self.leave(
                    "a pad on a layer that the board does not hold",
                    content.pad_items.len(),
                );
                continue;
            };
            if kind != LayerKind::Copper {
                self.leave(
                    "a pad of a mask, paste, legend or document layer",
                    content.pad_items.len(),
                );
                continue;
            }
            if negative {
                self.leave("a pad of a negative copper layer", content.pad_items.len());
                continue;
            }
            let index = self.copper.iter().position(|c| *c == layer).unwrap_or(0);
            for pad in &content.pad_items {
                let stack = stacks.get(pad.padstack.as_str()).copied();
                let shape = self.shape_for(pad.shape.as_ref(), stack, &content.layer);
                let angle = turn_udeg(pad.rotation_deg);
                let copper = self.copper_for(pad.shape.as_ref(), stack, &content.layer);
                match &pad.pin {
                    Some((part, pin)) if !part.is_empty() => {
                        let Some((shape, roundness)) = shape else {
                            self.leave("a pad with a shape that the board does not have", 1);
                            continue;
                        };
                        let entry = pins
                            .entry(part.as_str())
                            .or_default()
                            .entry((pin.clone(), pad.at_nm))
                            .or_insert_with(|| PinPad {
                                shape,
                                roundness,
                                copper,
                                turn: angle,
                                layers: Vec::new(),
                                padstack: pad.padstack.clone(),
                                net: pad.net.clone(),
                            });
                        let other_shape = entry.shape != shape || entry.roundness != roundness;
                        if !entry.layers.contains(&layer) {
                            entry.layers.push(layer);
                        }
                        if other_shape {
                            self.leave(
                                "a pad whose shape differs between layers (the first one was taken)",
                                1,
                            );
                        }
                    }
                    _ => {
                        if copper.is_some() {
                            self.approximate(
                                "a pad of no pin with its own outline is the rectangle that holds it",
                            );
                        }
                        if add_free(&mut free, pad, index, shape, angle) {
                            self.leave(
                                "a pad whose shape differs between layers (the first one was taken)",
                                1,
                            );
                        }
                    }
                }
            }
        }
        self.components(step, &stacks, &pin_nets, &mut pins)?;
        for left in pins.values() {
            self.leave("a pad of a part that the file does not place", left.len());
        }
        self.free(free, &stacks)
    }

    fn components(
        &mut self,
        step: &IpcStep,
        stacks: &BTreeMap<&str, &IpcPadstack>,
        pin_nets: &BTreeMap<(&str, &str), &str>,
        pins: &mut PinPads<'_>,
    ) -> Result<(), Ipc2581Error> {
        let packages: BTreeMap<&str, _> =
            step.packages.iter().map(|p| (p.name.as_str(), p)).collect();
        for c in &step.components {
            if c.ref_des.is_empty() || !self.refdes.insert(c.ref_des.clone()) {
                self.leave(
                    "a part with no reference or with the one of another part",
                    1,
                );
                continue;
            }
            let side = self.side_of(c);
            let rotation = turn_udeg(c.rotation_deg);
            let at = (c.x_nm, c.y_nm);
            let at_point = self.pt(at)?;
            let package = packages.get(c.package.as_str()).copied();
            let net_of = |pin: &str, fallback: &str| {
                pin_nets
                    .get(&(c.ref_des.as_str(), pin))
                    .map_or_else(|| fallback.to_owned(), |n| (*n).to_owned())
            };
            let mut pads: Vec<(Pad, String)> = Vec::new();
            match pins.remove(c.ref_des.as_str()) {
                Some(found) => {
                    let mut times: BTreeMap<String, usize> = BTreeMap::new();
                    for (number, _) in found.keys() {
                        *times.entry(number.clone()).or_insert(0) += 1;
                    }
                    for ((number, world), p) in found {
                        // the place of the pin in the package when it is the only one and agrees
                        // with the place of the pad, else the place of the pad turned back
                        let same: Vec<_> = package
                            .iter()
                            .flat_map(|k| k.pin_items.iter())
                            .filter(|i| i.number == number)
                            .collect();
                        let d = (world.0.saturating_sub(at.0), world.1.saturating_sub(at.1));
                        let (x, y) = turn(d.0, d.1, -rotation);
                        let placed = if side == BoardSide::Bottom {
                            (x.saturating_neg(), y)
                        } else {
                            (x, y)
                        };
                        let only = same.len() == 1 && times.get(&number) == Some(&1);
                        let local = match same.first() {
                            Some(pin) if only => {
                                let (px, py) = pin.at_nm;
                                if px.abs_diff(placed.0) <= 1_000 && py.abs_diff(placed.1) <= 1_000
                                {
                                    pin.at_nm
                                } else {
                                    self.leave(
                                        "a pad that is not where the pin of its package is (the place of the pad was taken)",
                                        1,
                                    );
                                    placed
                                }
                            }
                            _ => placed,
                        };
                        let own = if side == BoardSide::Top {
                            p.turn - rotation
                        } else {
                            rotation - p.turn
                        };
                        let hole = stacks
                            .get(p.padstack.as_str())
                            .and_then(|s| s.holes.first());
                        let drill = hole.and_then(|h| self.drill(h));
                        let net = net_of(&number, &p.net);
                        let pad = Pad {
                            number,
                            shape: p.shape,
                            at: self.pt(local)?,
                            rotation: Udeg::new(own.rem_euclid(360_000_000))
                                .map_err(|_| refused("a turn is out of range"))?,
                            drill,
                            layers: p.layers,
                            roundness: p.roundness,
                            plated: !hole.is_some_and(|h| h.plating == Plating::NonPlated),
                            slot: None,
                            margins: PadMargins::default(),
                            copper: p.copper,
                        };
                        pads.push((pad, net));
                    }
                }
                None => {
                    // no pad names the pins: surface pads from the package, on the side of the part
                    let layer = if side == BoardSide::Top {
                        self.copper.first()
                    } else {
                        self.copper.last()
                    }
                    .copied();
                    for pin in package.iter().flat_map(|k| k.pin_items.iter()) {
                        // a through pin with no pad on any layer can be a mounting hole: copper
                        // made up for it would be copper that the design does not have
                        if pin.through {
                            self.leave("a through pin with no pad on any layer", 1);
                            continue;
                        }
                        let shape = self.shape_for(pin.shape.as_ref(), None, "");
                        let copper = self.copper_for(pin.shape.as_ref(), None, "");
                        let (Some((shape, roundness)), Some(layer)) = (shape, layer) else {
                            self.leave("a pin with a shape that the board does not have", 1);
                            continue;
                        };
                        self.approximate("a pin with no pad on a layer is a surface pad");
                        let pad = Pad {
                            number: pin.number.clone(),
                            shape,
                            at: self.pt(pin.at_nm)?,
                            rotation: Udeg::new(turn_udeg(pin.rotation_deg))
                                .map_err(|_| refused("a turn is out of range"))?,
                            drill: None,
                            layers: vec![layer],
                            roundness,
                            plated: true,
                            slot: None,
                            margins: PadMargins::default(),
                            copper,
                        };
                        pads.push((pad, net_of(&pin.number, "")));
                    }
                }
            }
            if pads.is_empty() {
                self.leave("a part with no pad", 1);
                continue;
            }
            let component = Component {
                refdes: c.ref_des.clone(),
                value: c.part.clone(),
                symbol: None,
                footprint: self.id()?,
                at: at_point,
                rotation: Udeg::new(rotation).map_err(|_| refused("a turn is out of range"))?,
                side,
            };
            let name = if c.package.is_empty() {
                &c.ref_des
            } else {
                &c.package
            };
            self.place(name, pads, component)?;
        }
        Ok(())
    }

    fn side_of(&self, c: &IpcComponent) -> BoardSide {
        let last = self.copper.len() > 1
            && self.plans.get(&c.layer).map(|p| p.id) == self.copper.last().copied();
        let bottom = self
            .doc
            .layer(&c.layer)
            .is_some_and(|l| l.side == Side::Bottom);
        if c.mirror || last || bottom {
            BoardSide::Bottom
        } else {
            BoardSide::Top
        }
    }

    fn free(
        &mut self,
        free: FreePads,
        stacks: &BTreeMap<&str, &IpcPadstack>,
    ) -> Result<(), Ipc2581Error> {
        let mut number = 0usize;
        for f in free.into_values() {
            let hole = stacks
                .get(f.padstack.as_str())
                .and_then(|s| s.holes.first());
            let drill = hole.and_then(|h| self.drill(h));
            let via = f.usage_via
                || hole.is_some_and(|h| matches!(h.plating, Plating::Plated | Plating::Via));
            let from = f.layers.iter().min().copied().unwrap_or(0);
            let to = f.layers.iter().max().copied().unwrap_or(0);
            match (via, drill, f.size) {
                (true, Some(drill), size) => {
                    let diameter = match size {
                        Some((PadShape::Circle { diameter }, _)) => diameter,
                        _ => {
                            self.approximate("a via with no round pad has a ring around its hole");
                            self.nm(drill.get().saturating_add(2 * self.opt.via_ring_nm))?
                        }
                    };
                    let (from, to) = if from == to {
                        self.approximate("a via seen on one layer goes through the board");
                        (0, self.copper.len().saturating_sub(1))
                    } else {
                        (from, to)
                    };
                    self.add_via(f.at, drill, diameter, from, to, &f.net)?;
                }
                (_, drill, Some((shape, roundness))) if self.opt.free_pads_as_parts => {
                    number += 1;
                    let mut refdes = format!("PAD{number}");
                    while !self.refdes.insert(refdes.clone()) {
                        number += 1;
                        refdes = format!("PAD{number}");
                    }
                    let layers = f.layers.iter().filter_map(|i| self.copper.get(*i));
                    let pad = Pad {
                        number: "1".to_owned(),
                        shape,
                        at: self.pt((0, 0))?,
                        rotation: Udeg::new(f.turn)
                            .map_err(|_| refused("a turn is out of range"))?,
                        drill,
                        layers: layers.copied().collect(),
                        roundness,
                        plated: !hole.is_some_and(|h| h.plating == Plating::NonPlated),
                        slot: None,
                        margins: PadMargins::default(),
                        copper: None,
                    };
                    let component = Component {
                        refdes,
                        value: String::new(),
                        symbol: None,
                        footprint: self.id()?,
                        at: self.pt(f.at)?,
                        rotation: Udeg::new(0).map_err(|_| refused("a turn is out of range"))?,
                        side: BoardSide::Top,
                    };
                    self.place("FREE_PAD", vec![(pad, f.net)], component)?;
                }
                _ => self.leave("a pad of no part", 1),
            }
        }
        Ok(())
    }

    /// The holes of the drill layers that no pad made a via of: a via hole becomes a via, a hole
    /// that is not plated and that no pad drills a part with that hole, and any other one is said.
    fn drill_holes(&mut self, step: &IpcStep) -> Result<(), Ipc2581Error> {
        let drilled: BTreeSet<(i64, i64)> = self.drilled_places();
        let mut number = 0usize;
        for hole in &step.holes {
            let at = (hole.x_nm, hole.y_nm);
            let here = (at, 0, 0)..=(at, usize::MAX, usize::MAX);
            if hole.plating != Plating::Via {
                if self.via_places.range(here.clone()).next().is_some() {
                    continue;
                }
                if drilled.contains(&at) {
                    continue;
                }
                if hole.plating != Plating::NonPlated || !self.opt.free_pads_as_parts {
                    self.leave("a hole of a drill layer that no pad uses", 1);
                    continue;
                }
                let Some(drill) = self.drill(hole) else {
                    self.leave("a hole with a size out of range", 1);
                    continue;
                };
                number += 1;
                let mut refdes = format!("HOLE{number}");
                while !self.refdes.insert(refdes.clone()) {
                    number += 1;
                    refdes = format!("HOLE{number}");
                }
                let pad = Pad {
                    number: String::new(),
                    shape: PadShape::Circle { diameter: drill },
                    at: self.pt((0, 0))?,
                    rotation: Udeg::ZERO,
                    drill: Some(drill),
                    layers: Vec::new(),
                    roundness: 0,
                    plated: false,
                    slot: None,
                    margins: PadMargins::default(),
                    copper: None,
                };
                let component = Component {
                    refdes,
                    value: String::new(),
                    symbol: None,
                    footprint: self.id()?,
                    at: self.pt(at)?,
                    rotation: Udeg::ZERO,
                    side: BoardSide::Top,
                };
                self.place("HOLE", vec![(pad, String::new())], component)?;
                continue;
            }
            let Some(drill) = self.drill(hole) else {
                self.leave("a via hole with a size out of range", 1);
                continue;
            };
            let span = self.doc.layer(&hole.layer).and_then(|l| l.span.clone());
            let index = |name: &str| {
                let id = self.plans.get(name)?.id;
                self.copper.iter().position(|c| *c == id)
            };
            let (from, to) = match span {
                Some((a, b)) => match (index(&a), index(&b)) {
                    (Some(a), Some(b)) => (a.min(b), a.max(b)),
                    _ => {
                        self.leave("a via hole whose layers are not copper layers", 1);
                        continue;
                    }
                },
                None => (0, self.copper.len().saturating_sub(1)),
            };
            // a via that already covers these layers, or is covered by them, is this one
            if self
                .via_places
                .range(here)
                .any(|&(_, a, b)| (a <= from && to <= b) || (from <= a && b <= to))
            {
                continue;
            }
            let diameter = self.nm(drill.get().saturating_add(2 * self.opt.via_ring_nm))?;
            self.approximate("a via with no round pad has a ring around its hole");
            if net_name(&hole.net).is_none() {
                self.approximate("a via of a drill layer whose file gives it no net");
            }
            self.add_via(at, drill, diameter, from, to, &hole.net)?;
        }
        Ok(())
    }

    /// Where the pads of the parts placed so far have their holes, in nanometres.
    fn drilled_places(&self) -> BTreeSet<(i64, i64)> {
        let mut out = BTreeSet::new();
        for (cid, component) in &self.board.components {
            let Some(footprint) = self.board.footprints.get(&component.footprint) else {
                continue;
            };
            for (pid, pad) in &footprint.pads {
                let place = PadRef {
                    component: *cid,
                    pad: *pid,
                };
                if let Some(at) = pad.drill.and_then(|_| pad_position(&self.board, place)) {
                    out.insert((at.x_nm.get(), at.y_nm.get()));
                }
            }
        }
        out
    }

    /// One piece of a line: a track on copper, a stroke on the legend.
    fn path(
        &mut self,
        content: &LayerContent,
        net: &str,
        width: i64,
        path: Vec<Segment>,
    ) -> Result<(), Ipc2581Error> {
        let Some((layer, kind)) = self.plans.get(&content.layer).map(|p| (p.id, p.kind)) else {
            return Ok(());
        };
        if width <= 0 || path.is_empty() {
            self.leave("a line with no width or no length", 1);
            return Ok(());
        }
        let width = self.nm(width)?;
        match kind {
            LayerKind::Copper => {
                let net = self.net(net)?;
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
            }
            LayerKind::Silkscreen => {
                let id = self.id()?;
                self.board
                    .silkscreen
                    .insert(id, SilkItem::Stroke { layer, width, path });
            }
            _ => self.leave("a line of a mask, paste or document layer", 1),
        }
        Ok(())
    }

    fn segment(
        &mut self,
        from: (i64, i64),
        to: (i64, i64),
        arc: Option<((i64, i64), bool)>,
    ) -> Result<Option<Segment>, Ipc2581Error> {
        let (start, end) = (self.pt(from)?, self.pt(to)?);
        self.spend(1)?;
        if let Some((c, clockwise)) = arc {
            self.pt(c)?;
            if start == end {
                // a full circle is not one piece of a track
                self.leave("an arc that is a full circle", 1);
                return Ok(None);
            }
            if let Some(sweep) = sweep_rad(from, to, c, clockwise).and_then(sweep_udeg) {
                return Ok(Some(Segment::Arc { start, end, sweep }));
            }
        }
        Ok((start != end).then_some(Segment::Line { start, end }))
    }

    fn copper_and_legend(&mut self, step: &IpcStep) -> Result<(), Ipc2581Error> {
        for content in &step.contents {
            let items = content.line_items.len()
                + content.arc_items.len()
                + content.polyline_items.len()
                + content.region_items.len();
            self.leave(
                "the geometry of a set of negative polarity",
                content.negative_sets,
            );
            self.leave("a slot", content.slots);
            if self
                .plans
                .get(&content.layer)
                .is_some_and(|p| p.kind == LayerKind::Copper)
            {
                self.leave(
                    "a shape or fiducial put on copper outside a pad (it is not in the board)",
                    content.loose_shapes,
                );
            }
            let Some((layer, kind, negative)) = self
                .plans
                .get(&content.layer)
                .map(|p| (p.id, p.kind, p.negative))
            else {
                self.leave(
                    "a line or region of a layer that the board does not hold",
                    items,
                );
                continue;
            };
            if negative {
                self.leave("a line or region of a negative layer", items);
                continue;
            }
            for l in &content.line_items {
                let piece = self.segment(l.from_nm, l.to_nm, None)?;
                self.path(content, &l.net, l.width_nm, piece.into_iter().collect())?;
            }
            for a in &content.arc_items {
                let piece = self.segment(a.from_nm, a.to_nm, Some((a.center_nm, a.clockwise)))?;
                self.path(content, &a.net, a.width_nm, piece.into_iter().collect())?;
            }
            for line in &content.polyline_items {
                let mut path = Vec::new();
                for pair in line.points.windows(2) {
                    let arc = pair[1].center_nm.map(|c| (c, pair[1].clockwise));
                    let from = (pair[0].x_nm, pair[0].y_nm);
                    path.extend(self.segment(from, (pair[1].x_nm, pair[1].y_nm), arc)?);
                }
                self.path(content, &line.net, line.width_nm, path)?;
            }
            for region in &content.region_items {
                if kind != LayerKind::Copper {
                    self.leave("a region of a layer that is not copper", 1);
                    continue;
                }
                let outline = self.flatten(&region.outer)?;
                if outline.len() < 3 {
                    self.leave("a region with fewer than three corners", 1);
                    continue;
                }
                let mut cutouts = Vec::new();
                for cut in &region.cutouts {
                    let polygon = self.flatten(cut)?;
                    if polygon.len() >= 3 {
                        cutouts.push(polygon);
                    }
                }
                let net = self.net(&region.net)?;
                let clearance = self.nm(self.opt.zone_clearance_nm)?;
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
            }
        }
        Ok(())
    }

    fn finish(mut self, name: &str) -> Result<IpcBoard, Ipc2581Error> {
        self.board.name = if name.is_empty() {
            "ipc2581".to_owned()
        } else {
            name.to_owned()
        };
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
        let mut findings = Vec::new();
        for (severity, list) in [
            (Severity::Warning, &self.left),
            (Severity::Info, &self.approx),
        ] {
            for (why, n) in list {
                findings.push(Finding::new(
                    BOARD_LEFT_OUT,
                    severity,
                    None,
                    format!("{why}: {n}"),
                ));
            }
        }
        let b = &self.board;
        let counts = BoardCounts {
            layers: b.layers.len(),
            copper_layers: b.copper_stack.len(),
            outline_corners: b.outline.len(),
            cutouts: b.outline_cutouts.len(),
            tracks: b.tracks.len(),
            zones: b.zones.len(),
            vias: b.vias.len(),
            strokes: b.silkscreen.len(),
            nets: b.nets.len(),
            footprints: b.footprints.len(),
            components: b.components.len(),
            pads: b.footprints.values().map(|f| f.pads.len()).sum(),
            pad_nets: b.pad_nets.len(),
        };
        Ok(IpcBoard {
            board: self.board,
            findings,
            counts,
        })
    }
}

/// The box of a list of corners: lowest x and y, highest x and y.
fn bounds(points: &[(i64, i64)]) -> (i64, i64, i64, i64) {
    let xs = points.iter().map(|p| p.0);
    let ys = points.iter().map(|p| p.1);
    (
        xs.clone().min().unwrap_or(0),
        ys.clone().min().unwrap_or(0),
        xs.max().unwrap_or(0),
        ys.max().unwrap_or(0),
    )
}

fn add_free(
    free: &mut FreePads,
    pad: &IpcPad,
    layer: usize,
    size: Option<(PadShape, u16)>,
    turn: i64,
) -> bool {
    let entry = free
        .entry((pad.at_nm, pad.padstack.clone()))
        .or_insert_with(|| Free {
            at: pad.at_nm,
            padstack: pad.padstack.clone(),
            layers: Vec::new(),
            size,
            turn,
            net: pad.net.clone(),
            usage_via: false,
        });
    entry.usage_via |= pad.usage.eq_ignore_ascii_case("VIA");
    if !entry.layers.contains(&layer) {
        entry.layers.push(layer);
    }
    entry.size != size
}

fn check_totals(step: &IpcStep, opt: &BoardOptions) -> Result<(), Ipc2581Error> {
    let mut total = step.components.len().saturating_add(step.holes.len());
    for c in &step.contents {
        for n in [
            c.pad_items.len(),
            c.line_items.len(),
            c.arc_items.len(),
            c.polyline_items.len(),
            c.region_items.len(),
        ] {
            total = total.saturating_add(n);
        }
    }
    // each part may make as many pads as its package has pins
    let pins: BTreeMap<&str, usize> = step
        .packages
        .iter()
        .map(|p| (p.name.as_str(), p.pin_items.len()))
        .collect();
    for c in &step.components {
        total = total.saturating_add(pins.get(c.package.as_str()).copied().unwrap_or(0));
    }
    if total > opt.max_objects {
        return Err(over("the step holds more objects than board_max_objects"));
    }
    Ok(())
}

/// Turns the first step with a profile of a file into a board of the design model. The file must
/// have been read with its geometry (`read_keep_geometry`).
pub fn to_board(doc: &IpcDoc, opt: &BoardOptions) -> Result<IpcBoard, Ipc2581Error> {
    let step = doc
        .steps
        .iter()
        .find(|s| s.profile.is_some())
        .ok_or_else(|| refused("the file has no step with a profile"))?;
    check_totals(step, opt)?;
    let mut make = Make {
        doc,
        opt,
        board: Board::default(),
        n: 0,
        points: 0,
        plans: BTreeMap::new(),
        copper: Vec::new(),
        nets: BTreeMap::new(),
        left: BTreeMap::new(),
        approx: BTreeMap::new(),
        via_places: BTreeSet::new(),
        footprints: BTreeMap::new(),
        footprint_names: BTreeMap::new(),
        refdes: BTreeSet::new(),
    };
    make.leave(
        "a step after the one taken",
        doc.steps.len().saturating_sub(1),
    );
    let thermals = step
        .padstacks
        .iter()
        .flat_map(|p| p.defs.iter())
        .filter(|d| d.usage.eq_ignore_ascii_case("THERMAL"))
        .count();
    make.leave(
        "a thermal relief of a padstack (zones join their pads solid)",
        thermals,
    );
    make.layers()?;
    make.outline(step)?;
    make.parts(step)?;
    make.drill_holes(step)?;
    make.copper_and_legend(step)?;
    make.finish(&step.name)
}
