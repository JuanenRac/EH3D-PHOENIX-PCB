// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_to_board.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! An ODB++ job read by [`crate::odb_job`] turned into a board of the design model.
//!
//! The conversion only reads the job that it is given: nothing of the package is run or opened
//! again, and it makes the same board (the same ids, in the same order) every time it is given the
//! same job.
//!
//! * **Layers.** Each layer of the matrix that is on the board and has a counterpart in the model
//!   becomes a layer of the board with the kind it has in the matrix (copper, solder mask, solder
//!   paste, legend, drawing), in the order of the matrix; the copper layers are the stack of the
//!   board, from the first row to the last. The side of a mask, a paste or a legend is the side of
//!   the copper layers that it lies beyond. A drill, a route, a dielectric, the components and the
//!   other masks have no layer of their own.
//! * **Outline.** The first island of the profile of the step is the outline (its arcs are kept as
//!   arcs of the outline), its holes are the cutouts of the board. A second island is left out.
//! * **Copper.** A positive line or arc with a round symbol (or a square one, drawn as a round track
//!   as wide as its side) is a piece of a track; the consecutive pieces that meet and have the same
//!   width are one track. A positive surface is a zone: each island with the holes that follow it.
//!   A legend line or arc is a stroke of the legend layer.
//!   A surface that joins its holes to its outline with a cut is split into a zone with
//!   cutouts. A pad of a user symbol (`symbols/<name>/features` of the job) is the rectangle
//!   that holds the positive records of the symbol, noted as an approximation.
//! * **Pads with no readable shape.** A pad whose symbol cannot be told (a diamond, a symbol of a
//!   name that is not read, a user symbol with a text) does not refuse the board: it is a small pad
//!   (a hole keeps its size, a diamond is the rectangle that fits inside it, any other pad a circle
//!   of `odb_board_fallback_pad_nm`), never larger than the copper of the job. Every such pad, and
//!   every pad of a user symbol, is listed in [`OdbBoard::approximated_pads`] with a warning; the
//!   contact of a pad of a user symbol is judged at its centre only, so that the rectangle cannot
//!   join two nets.
//! * **Order of the copper.** Copper layers that the matrix lists after the mask, paste or legend
//!   of the bottom are inner layers: they are put before the bottom layer.
//! * **Vias.** A hole of a drill layer whose tool is a via is a via; it spans the copper layers that
//!   its drill layer starts and ends on (`START_NAME` and `END_NAME` of the matrix: a blind or a
//!   buried via), or the whole stack when the matrix says nothing; its pad is the round pad of the
//!   first copper layer at the same place, or the drill with a ring.
//! * **Nets.** The tracks, vias and zones are given a net by contact (see `nets`): a piece of copper
//!   takes the net of the pad that it touches, and the net spreads through the pieces that touch
//!   on a layer and through the vias from layer to layer. Copper that touches the pads of two
//!   nets is left on `ODB-NO-NET` and reported with `PHOENIX-GBR-026`; copper that touches no pad
//!   stays on `ODB-NO-NET`; when a limit stops the inference every piece stays there
//!   (`PHOENIX-GBR-027`).
//!
//! What is not carried (a clear polarity, texts, the layers of a mask, a paste or a drawing, the
//! zones of a rigid-flex job, slots, ...) is counted and reported as a note with
//! `PHOENIX-GBR-024`; nothing is dropped without a note.
//!
//! The limits are in [`OdbBoardLimits`] (from `config/gerber_import.cfg`): the most records, symbols
//! and components, and the range of the coordinates. A coordinate that is outside the range of the
//! model is `PHOENIX-GBR-011`, a line or arc whose symbol has no shape `PHOENIX-GBR-021` (unless
//! the setting skips it), layers that do not match `PHOENIX-GBR-022`, a profile with no outline
//! `PHOENIX-GBR-023` and a board that the checks of the model refuse `PHOENIX-GBR-025`.

use std::collections::{BTreeMap, HashSet};
use std::f64::consts::{FRAC_PI_2, TAU};

use eh3d_phoenix_board::{
    Board, Id, Layer, LayerKind, Net, OutlineArc, PadShape, Segment, Side, SilkItem, Track, Via,
    Zone,
};
use eh3d_phoenix_model::{Arc, Nm, Point, Udeg};

use crate::codes::{
    Finding, GbrError, Severity, COORDINATE_RANGE, LIMIT_EXCEEDED, ODB_BOARD_INVALID,
    ODB_BOARD_LAYER, ODB_BOARD_OUTLINE, ODB_BOARD_SKIPPED, ODB_BOARD_SYMBOL,
};
use crate::odb::{OdbContext, OdbLayer, OdbLayerKind};
use crate::odb_features::{
    OdbContour, OdbFeature, OdbFeatures, OdbPoint, OdbSegment, OdbSymbolShape,
};
use crate::odb_job::OdbJobData;
use crate::odb_tools::OdbToolKind;
use crate::settings::ImportSettings;
use crate::units::decimal_to_nm;

mod nets;
mod parts;
mod shapes;

/// The name of the net that the tracks, vias and zones of a converted job are given.
pub const NO_NET: &str = "ODB-NO-NET";

/// The first millisecond of the ids that the conversion makes.
const BASE_MS: u64 = 1_700_000_000_000;

/// The limits and choices of the conversion, read from `config/gerber_import.cfg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OdbBoardLimits {
    /// The most records of all the layers together, and the most points of the polygons that arcs
    /// are cut into.
    pub max_features: usize,
    /// The most symbols of all the layers together.
    pub max_symbols: usize,
    /// The most components.
    pub max_components: usize,
    /// The largest coordinate or size (absolute value), in nanometres.
    pub coordinate_limit_nm: i64,
    /// The most that a straight piece may be from the arc it replaces inside a polygon.
    pub arc_chord_nm: i64,
    /// The most straight pieces that replace one arc.
    pub arc_max_segments: usize,
    /// The ring around the hole of a via whose pad is not found, on each side.
    pub via_ring_nm: i64,
    /// The clearance of a zone made from a surface.
    pub zone_clearance_nm: i64,
    /// Whether a record with a symbol that has no shape in the board is skipped and counted.
    pub skip_unknown_symbols: bool,
    /// Whether a pad or a hole that belongs to no component becomes a part of its own.
    pub free_pads_as_parts: bool,
    /// The diameter of a pad whose shape cannot be read and that has no hole.
    pub fallback_pad_nm: i64,
    /// Whether the tracks, vias and zones are given the net of the pad that they touch.
    pub infer_nets: bool,
    /// How far two pieces of copper may be apart and still touch, in nanometres.
    pub net_tolerance_nm: i64,
    /// The most pads, tracks, vias and zones that the inference of nets looks at.
    pub net_max_objects: usize,
    /// The most contacts that the inference of nets finds.
    pub net_max_contacts: usize,
    /// The most steps that the inference of nets takes.
    pub net_max_steps: u64,
}

impl OdbBoardLimits {
    /// The limits that the settings of the import say.
    pub fn from_settings(s: &ImportSettings) -> OdbBoardLimits {
        OdbBoardLimits {
            max_features: s.odb_board_max_features,
            max_symbols: s.odb_board_max_symbols,
            max_components: s.odb_board_max_components,
            coordinate_limit_nm: s.coordinate_limit_nm,
            arc_chord_nm: s.arc_chord_nm,
            arc_max_segments: s.arc_max_segments,
            via_ring_nm: s.odb_board_via_ring_nm,
            zone_clearance_nm: s.odb_board_zone_clearance_nm,
            skip_unknown_symbols: s.odb_board_skip_unknown_symbols,
            free_pads_as_parts: s.odb_board_free_pads_as_parts,
            fallback_pad_nm: s.odb_board_fallback_pad_nm,
            infer_nets: s.odb_board_infer_nets,
            net_tolerance_nm: s.odb_board_net_tolerance_nm,
            net_max_objects: s.odb_board_net_max_objects,
            net_max_contacts: s.odb_board_net_max_contacts,
            net_max_steps: s.odb_board_net_max_steps,
        }
    }
}

impl Default for OdbBoardLimits {
    fn default() -> OdbBoardLimits {
        OdbBoardLimits::from_settings(&ImportSettings::default())
    }
}

/// How many things of each kind the board has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OdbBoardCounts {
    /// The layers of the board.
    pub layers: usize,
    /// Of them, the copper layers.
    pub copper_layers: usize,
    /// The corners of the outline.
    pub outline_corners: usize,
    /// The arcs of the outline.
    pub outline_arcs: usize,
    /// The cutouts of the board.
    pub cutouts: usize,
    /// The tracks.
    pub tracks: usize,
    /// The zones.
    pub zones: usize,
    /// The vias.
    pub vias: usize,
    /// The strokes of the legend layers.
    pub strokes: usize,
    /// The nets (the one for the objects with no net included).
    pub nets: usize,
    /// The footprints.
    pub footprints: usize,
    /// The placed components (the free pads and holes made parts included).
    pub components: usize,
    /// The pads of all the footprints.
    pub pads: usize,
    /// The pads that have a net.
    pub pad_nets: usize,
    /// The tracks that took the net of a pad.
    pub tracks_on_nets: usize,
    /// The vias that took the net of a pad.
    pub vias_on_nets: usize,
    /// The zones that took the net of a pad.
    pub zones_on_nets: usize,
    /// The sets of copper that touch the pads of two nets (possible short circuits).
    pub net_conflicts: usize,
    /// The records that were read from the layers.
    pub records: usize,
}

/// A pad of the board whose shape is not the one of the job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApproximatedPad {
    /// The reference of the part.
    pub reference: String,
    /// The number of the pad.
    pub pad: String,
    /// The name of the symbol of the job.
    pub symbol: String,
    /// What the pad of the board is instead.
    pub shape: &'static str,
}

/// A ring of copper that the conversion added on its own: the job has a plated hole with no pad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedRing {
    /// The reference of the part made for the hole, or `via`.
    pub of: String,
    /// Where the hole is.
    pub at: Point,
    /// The diameter of the hole.
    pub drill: Nm,
    /// The outer diameter of the copper that was added.
    pub diameter: Nm,
}

/// A board made from an ODB++ job, with what was not carried into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbBoard {
    /// The board.
    pub board: Board,
    /// What was refused when the job was read, left out or approximated, with its codes.
    pub notes: Vec<Finding>,
    /// How many things of each kind the board has.
    pub counts: OdbBoardCounts,
    /// The pads whose shape is approximated: those of user symbols and those that could not be
    /// read.
    pub approximated_pads: Vec<ApproximatedPad>,
    /// The rings that the program added around plated holes with no pad: they are not in the job.
    pub added_rings: Vec<AddedRing>,
}

impl OdbBoard {
    /// True when something of the job is not in the board: a file that was refused or a part that
    /// was left out (a note of a lower severity than a warning does not count).
    pub fn is_partial(&self) -> bool {
        self.notes.iter().any(|n| n.severity >= Severity::Warning)
    }
}

/// The pads of one copper layer: its place in the stack, the diameters of the round ones by place
/// and the places of all of them.
type LayerPads = (
    Option<usize>,
    BTreeMap<(i64, i64), i64>,
    BTreeMap<(i64, i64), ()>,
);

/// What a symbol is as a pad of the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PadSymbol {
    /// The shape.
    pub shape: PadShape,
    /// What was approximated, when the shape is not the symbol itself.
    pub approximation: Option<&'static str>,
    /// The round corners of a rectangle, as [`Pad::roundness`] counts them.
    pub roundness: u16,
}

/// The sizes `<a>x<b>...` that start the text after the name of a thermal symbol: the first one and
/// the second one, in nanometres.
fn first_sizes(rest: &str, unit_nm: i64) -> (Option<i64>, Option<i64>) {
    let mut parts = rest.split('x');
    let first = parts.next().and_then(|p| decimal_to_nm(p, unit_nm));
    let second = parts.next().and_then(|p| decimal_to_nm(p, unit_nm));
    (first.filter(|v| *v > 0), second.filter(|v| *v > 0))
}

/// The pad of the board that a symbol stands for, with the size of a symbol in `unit_nm`
/// nanometres per unit (a mil or a micron). A round symbol is a circle, a square one a square
/// rectangle, a rectangle a rectangle and an oval an oblong; a donut is a circle of its outer
/// diameter and a thermal one the shape of its outer size (a round one a circle, a square one a
/// square, a rectangular one a rectangle and an oval one an oblong), both with an approximation
/// noted. A diamond, a user symbol and any other name have no shape in the board (`None`).
pub fn pad_symbol(shape: &OdbSymbolShape, unit_nm: i64) -> Option<PadSymbol> {
    let exact = |shape| {
        Some(PadSymbol {
            shape,
            approximation: None,
            roundness: 0,
        })
    };
    match shape {
        OdbSymbolShape::Round { diameter } => exact(PadShape::Circle {
            diameter: Nm::new(*diameter).ok()?,
        }),
        OdbSymbolShape::Square { side } => {
            let side = Nm::new(*side).ok()?;
            exact(PadShape::Rect {
                width: side,
                height: side,
            })
        }
        OdbSymbolShape::Rect {
            width,
            height,
            radius,
        } => {
            // two-thousandths of the shorter side, 1000 for fully round ends
            let short = (*width).min(*height).max(1);
            let roundness = (i128::from((*radius).max(0)) * 2000 / i128::from(short)).min(1000);
            Some(PadSymbol {
                shape: PadShape::Rect {
                    width: Nm::new(*width).ok()?,
                    height: Nm::new(*height).ok()?,
                },
                approximation: None,
                roundness: u16::try_from(roundness).unwrap_or(0),
            })
        }
        OdbSymbolShape::Oval { width, height } => exact(PadShape::Oblong {
            width: Nm::new(*width).ok()?,
            height: Nm::new(*height).ok()?,
        }),
        OdbSymbolShape::Donut { outer, .. } => Some(PadSymbol {
            shape: PadShape::Circle {
                diameter: Nm::new(*outer).ok()?,
            },
            approximation: Some("a donut pad is a full circle of its outer diameter"),
            roundness: 0,
        }),
        OdbSymbolShape::Diamond { .. } => None,
        OdbSymbolShape::Other(name) => thermal(name, unit_nm),
    }
}

/// A thermal symbol (`thr`, `s_thr`, `ths`, `s_ths`, `sr_ths`, `rc_ths`, `rc_thr`, `o_ths`) as the
/// pad of its outer size.
fn thermal(name: &str, unit_nm: i64) -> Option<PadSymbol> {
    let lower = name.to_ascii_lowercase();
    let note = Some("a thermal pad is a pad of its outer size, without its spokes");
    // the name starts with the family: (prefix, round, rectangular, oval)
    const FAMILIES: [(&str, bool, bool, bool); 8] = [
        ("rc_ths", false, true, false),
        ("rc_thr", false, true, false),
        ("o_ths", false, false, true),
        ("s_ths", false, false, false),
        ("sr_ths", false, false, false),
        // `ths` is a round thermal with squared gaps; `s_thr` has a square outer side
        ("s_thr", false, false, false),
        ("ths", true, false, false),
        ("thr", true, false, false),
    ];
    let (round, rect, oval, rest) = FAMILIES.iter().find_map(|(prefix, round, rect, oval)| {
        lower
            .strip_prefix(prefix)
            .map(|rest| (*round, *rect, *oval, rest))
    })?;
    let (first, second) = first_sizes(rest, unit_nm);
    let first = Nm::new(first?).ok()?;
    let shape = if round {
        PadShape::Circle { diameter: first }
    } else if rect || oval {
        let second = Nm::new(second?).ok()?;
        if rect {
            PadShape::Rect {
                width: first,
                height: second,
            }
        } else {
            PadShape::Oblong {
                width: first,
                height: second,
            }
        }
    } else {
        PadShape::Rect {
            width: first,
            height: first,
        }
    };
    Some(PadSymbol {
        shape,
        approximation: note,
        roundness: 0,
    })
}

/// The signed sweep, in radians, of an arc from `from` to `to` about `centre` (positive is
/// counter-clockwise); `None` when an end is at the centre. Equal ends are a full turn.
fn sweep_rad(from: Point, to: Point, centre: Point, clockwise: bool) -> Option<f64> {
    let (ax, ay) = (
        from.x_nm.get() - centre.x_nm.get(),
        from.y_nm.get() - centre.y_nm.get(),
    );
    let (bx, by) = (
        to.x_nm.get() - centre.x_nm.get(),
        to.y_nm.get() - centre.y_nm.get(),
    );
    if (ax == 0 && ay == 0) || (bx == 0 && by == 0) {
        return None;
    }
    let d = (by as f64).atan2(bx as f64) - (ay as f64).atan2(ax as f64);
    let d = if clockwise {
        if d >= 0.0 {
            d - TAU
        } else {
            d
        }
    } else if d <= 0.0 {
        d + TAU
    } else {
        d
    };
    d.is_finite().then_some(d)
}

/// A sweep in radians as micro-degrees.
fn micro_degrees(radians: f64) -> Option<i64> {
    let micro = (radians.to_degrees() * 1e6).round();
    micro.is_finite().then_some(micro as i64)
}

fn range_error(value: i64) -> GbrError {
    GbrError::new(
        COORDINATE_RANGE,
        format!("{value} nm is outside the range of the board"),
    )
}

/// The ids of the objects of the board: the same job always gives the same ids, one after the other.
struct IdSource {
    n: u64,
}

impl IdSource {
    fn next(&mut self) -> Result<Id, GbrError> {
        self.n += 1;
        Id::from_parts(BASE_MS + self.n, 0, self.n)
            .map_err(|e| GbrError::new(ODB_BOARD_INVALID, format!("an id cannot be made: {e}")))
    }
}

/// A path that is being built from the pieces that meet: its layer, its width and its pieces.
type Path = (Id, Nm, Vec<Segment>);

/// A polygon of a zone or a cutout.
type Polygon = Vec<Point>;

/// The outline of a zone and its cutouts.
type ZoneParts = (Polygon, Vec<Polygon>);

struct PathBuilder {
    layer: Option<Id>,
    width: Nm,
    pieces: Vec<Segment>,
}

impl PathBuilder {
    fn new() -> PathBuilder {
        PathBuilder {
            layer: None,
            width: Nm::ZERO,
            pieces: Vec::new(),
        }
    }

    /// Adds a piece; the path that was being built is returned when the piece does not continue it.
    fn push(&mut self, layer: Id, width: Nm, piece: Segment) -> Option<Path> {
        let continues = self.layer == Some(layer)
            && self.width == width
            && self.pieces.last().is_some_and(|p| p.end() == piece.start());
        let done = if continues { None } else { self.take() };
        self.layer = Some(layer);
        self.width = width;
        self.pieces.push(piece);
        done
    }

    /// The path that is being built, if there is one.
    fn take(&mut self) -> Option<Path> {
        let layer = self.layer.take()?;
        Some((layer, self.width, std::mem::take(&mut self.pieces)))
    }
}

/// What the conversion knows of a layer of the matrix.
struct Plan {
    id: Option<Id>,
    kind: OdbLayerKind,
    copper: bool,
    board: bool,
    positive: bool,
}

/// The rows of the copper layers from the top to the bottom, and how many were moved. Some
/// programs list inner layers after the bottom layer and its mask, paste and legend: a mask, a
/// paste or a legend never lies between two copper layers, so the copper after one is inner.
fn copper_order(layers: &[OdbLayer], rows: &[usize]) -> (Vec<usize>, usize) {
    let outer = |i: usize| {
        layers.get(i).is_some_and(|l| {
            l.context == OdbContext::Board
                && matches!(
                    l.kind,
                    OdbLayerKind::SolderMask | OdbLayerKind::SolderPaste | OdbLayerKind::SilkScreen
                )
        })
    };
    // when a mask, a paste or a legend follows the last copper layer, that layer is the bottom
    if rows
        .last()
        .is_some_and(|&last| (last + 1..layers.len()).any(outer))
    {
        return (rows.to_vec(), 0);
    }
    let split = (2..rows.len()).find(|&k| (rows[k - 1] + 1..rows[k]).any(outer));
    match split {
        Some(k) => {
            let mut order = rows[..k - 1].to_vec();
            order.extend_from_slice(&rows[k..]);
            order.push(rows[k - 1]);
            (order, rows.len() - k)
        }
        None => (rows.to_vec(), 0),
    }
}

/// The kind that a layer of the matrix has in the board, when it has one.
fn board_kind(kind: OdbLayerKind) -> Option<LayerKind> {
    match kind {
        OdbLayerKind::Signal | OdbLayerKind::PowerGround | OdbLayerKind::Mixed => {
            Some(LayerKind::Copper)
        }
        OdbLayerKind::SolderMask => Some(LayerKind::SolderMask),
        OdbLayerKind::SolderPaste => Some(LayerKind::Paste),
        OdbLayerKind::SilkScreen => Some(LayerKind::Silkscreen),
        OdbLayerKind::Document => Some(LayerKind::Documentation),
        _ => None,
    }
}

struct Converter<'a> {
    job: &'a OdbJobData,
    lim: &'a OdbBoardLimits,
    ids: IdSource,
    board: Board,
    plans: Vec<Plan>,
    copper_ids: Vec<Id>,
    /// The rows of the matrix of the copper layers, from the top to the bottom.
    copper_order: Vec<usize>,
    first_copper: Option<usize>,
    approximated_pads: Vec<ApproximatedPad>,
    added_rings: Vec<AddedRing>,
    /// The pads (component and pad) whose shape may be larger than their copper.
    enlarged: HashSet<(Id, Id)>,
    net: Option<Id>,
    skips: BTreeMap<&'static str, usize>,
    approximations: BTreeMap<&'static str, usize>,
    points: usize,
    net_notes: Vec<Finding>,
    net_stats: nets::NetStats,
}

impl<'a> Converter<'a> {
    fn new(job: &'a OdbJobData, lim: &'a OdbBoardLimits) -> Converter<'a> {
        Converter {
            job,
            lim,
            ids: IdSource { n: 0 },
            board: Board::default(),
            plans: Vec::new(),
            copper_ids: Vec::new(),
            copper_order: Vec::new(),
            first_copper: None,
            approximated_pads: Vec::new(),
            added_rings: Vec::new(),
            enlarged: HashSet::new(),
            net: None,
            skips: BTreeMap::new(),
            approximations: BTreeMap::new(),
            points: 0,
            net_notes: Vec::new(),
            net_stats: nets::NetStats::default(),
        }
    }

    fn skip(&mut self, why: &'static str) {
        self.skip_n(why, 1);
    }

    fn skip_n(&mut self, why: &'static str, n: usize) {
        if n > 0 {
            *self.skips.entry(why).or_insert(0) += n;
        }
    }

    fn approximate(&mut self, why: &'static str) {
        *self.approximations.entry(why).or_insert(0) += 1;
    }

    fn nm(&self, value: i64) -> Result<Nm, GbrError> {
        if value.unsigned_abs() > self.lim.coordinate_limit_nm.unsigned_abs() {
            return Err(range_error(value));
        }
        Nm::new(value).map_err(|_| range_error(value))
    }

    fn pt(&self, p: &OdbPoint) -> Result<Point, GbrError> {
        Ok(Point {
            x_nm: self.nm(p.x)?,
            y_nm: self.nm(p.y)?,
        })
    }

    /// A point made by arithmetic with floating numbers: it must be finite and in range.
    fn pt_f(&self, x: f64, y: f64) -> Result<Point, GbrError> {
        let (x, y) = (x.round(), y.round());
        if !x.is_finite() || !y.is_finite() {
            return Err(GbrError::new(
                COORDINATE_RANGE,
                "a point of an arc is not a finite number",
            ));
        }
        Ok(Point {
            x_nm: self.nm(x as i64)?,
            y_nm: self.nm(y as i64)?,
        })
    }

    /// The net of the objects whose net is not known.
    fn no_net(&mut self) -> Result<Id, GbrError> {
        if let Some(id) = self.net {
            return Ok(id);
        }
        let id = self.ids.next()?;
        self.board.nets.insert(
            id,
            Net {
                name: NO_NET.to_owned(),
            },
        );
        self.net = Some(id);
        Ok(id)
    }

    /// The layers of the board, from the matrix.
    fn layers(&mut self) -> Result<(), GbrError> {
        let job = self.job;
        if job.step.layers.len() != job.matrix.layers.len() {
            return Err(GbrError::new(
                ODB_BOARD_LAYER,
                format!(
                    "the matrix has {} layers and the step has {}",
                    job.matrix.layers.len(),
                    job.step.layers.len()
                ),
            ));
        }
        let copper_rows: Vec<usize> = job
            .matrix
            .layers
            .iter()
            .enumerate()
            .filter(|(_, l)| l.context == OdbContext::Board && l.kind.is_copper())
            .map(|(i, _)| i)
            .collect();
        let (order, moved) = if job.matrix.is_rigid_flex() {
            (copper_rows.clone(), 0)
        } else {
            copper_order(&job.matrix.layers, &copper_rows)
        };
        if moved > 0 {
            self.skip_n(
                "inner copper layers listed after the bottom layer were put before it, in the order of the matrix, which may not be their order in the stack",
                moved,
            );
        }
        let first = order.first().copied();
        let last = order.last().copied();
        for (i, layer) in job.matrix.layers.iter().enumerate() {
            if job.step.layers[i].name != layer.name {
                return Err(GbrError::new(
                    ODB_BOARD_LAYER,
                    format!(
                        "the layer {} of the matrix is {} in the step",
                        layer.name, job.step.layers[i].name
                    ),
                ));
            }
            let on_board = layer.context == OdbContext::Board;
            let kind = if on_board {
                board_kind(layer.kind)
            } else {
                None
            };
            let side = match (kind, first, last) {
                (
                    Some(LayerKind::SolderMask | LayerKind::Paste | LayerKind::Silkscreen),
                    Some(f),
                    Some(l),
                ) => {
                    if i < f {
                        Some(Side::Top)
                    } else if i > l {
                        Some(Side::Bottom)
                    } else {
                        None
                    }
                }
                _ => None,
            };
            let id = match kind {
                Some(k) => {
                    let id = self.ids.next()?;
                    self.board.layers.insert(
                        id,
                        Layer {
                            name: layer.name.clone(),
                            kind: k,
                            side,
                        },
                    );
                    Some(id)
                }
                None => None,
            };
            let copper = kind == Some(LayerKind::Copper);
            self.plans.push(Plan {
                id,
                kind: layer.kind,
                copper,
                board: on_board,
                positive: layer.positive,
            });
        }
        self.copper_ids = order
            .iter()
            .filter_map(|&i| self.plans.get(i).and_then(|p| p.id))
            .collect();
        self.copper_order = order;
        self.board.copper_stack = self.copper_ids.clone();
        self.first_copper = first;
        Ok(())
    }

    /// The corners of a contour and its arcs, with the arcs kept as arcs.
    fn corners(&mut self, c: &OdbContour) -> Result<(Vec<Point>, Vec<OutlineArc>), GbrError> {
        let mut points = vec![self.pt(&c.start)?];
        let mut arcs = Vec::new();
        for segment in &c.segments {
            match segment {
                // some programs write a segment of length zero: it adds no corner
                OdbSegment::Line { to } => {
                    let to = self.pt(to)?;
                    if points.last() != Some(&to) {
                        points.push(to);
                    }
                }
                OdbSegment::Arc {
                    to,
                    center,
                    clockwise,
                } => {
                    let Some(&from) = points.last() else {
                        continue;
                    };
                    let end = self.pt(to)?;
                    let middle = self.pt(center)?;
                    if let Some(sweep) = sweep_rad(from, end, middle, *clockwise)
                        .and_then(micro_degrees)
                        .and_then(|m| Udeg::new(m).ok())
                    {
                        let edge = u32::try_from(points.len() - 1)
                            .map_err(|_| range_error(points.len() as i64))?;
                        arcs.push(OutlineArc { edge, sweep });
                    }
                    points.push(end);
                }
            }
        }
        if points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        if points.len() < 3 {
            // a contour of one arc (a circle): the polygon that the arc is cut into
            let flat = self.flatten(c)?;
            if flat.len() >= 3 {
                return Ok((flat, Vec::new()));
            }
        }
        Ok((points, arcs))
    }

    /// The points of an arc after its start, the last one being its end, with the arc cut into
    /// straight pieces that stay within the chord tolerance of it.
    fn arc_points(
        &mut self,
        from: OdbPoint,
        to: OdbPoint,
        center: OdbPoint,
        clockwise: bool,
    ) -> Result<Vec<Point>, GbrError> {
        let (a, b, c) = (self.pt(&from)?, self.pt(&to)?, self.pt(&center)?);
        let Some(sweep) = sweep_rad(a, b, c, clockwise) else {
            return Ok(vec![b]);
        };
        let (ax, ay) = (
            (a.x_nm.get() - c.x_nm.get()) as f64,
            (a.y_nm.get() - c.y_nm.get()) as f64,
        );
        let radius = ax.hypot(ay);
        let tolerance = self.lim.arc_chord_nm as f64;
        let step = if radius > tolerance {
            (2.0 * (1.0 - tolerance / radius).acos()).max(1e-9)
        } else {
            FRAC_PI_2
        };
        let pieces =
            ((sweep.abs() / step).ceil() as usize).clamp(1, self.lim.arc_max_segments.max(1));
        self.spend(pieces)?;
        let start_angle = ay.atan2(ax);
        let mut out = Vec::with_capacity(pieces);
        for i in 1..pieces {
            let angle = start_angle + sweep * (i as f64) / (pieces as f64);
            out.push(self.pt_f(
                c.x_nm.get() as f64 + radius * angle.cos(),
                c.y_nm.get() as f64 + radius * angle.sin(),
            )?);
        }
        out.push(b);
        Ok(out)
    }

    /// Counts points of polygons against the limit.
    fn spend(&mut self, n: usize) -> Result<(), GbrError> {
        self.points = self.points.saturating_add(n);
        if self.points > self.lim.max_features {
            return Err(GbrError::new(
                LIMIT_EXCEEDED,
                format!(
                    "the polygons hold more than {} points",
                    self.lim.max_features
                ),
            ));
        }
        Ok(())
    }

    /// A contour as a polygon of straight pieces, closed without repeating its first point.
    fn flatten(&mut self, c: &OdbContour) -> Result<Vec<Point>, GbrError> {
        let mut out = vec![self.pt(&c.start)?];
        let mut from = c.start;
        self.spend(1)?;
        for segment in &c.segments {
            match segment {
                OdbSegment::Line { to } => {
                    self.spend(1)?;
                    out.push(self.pt(to)?);
                    from = *to;
                }
                OdbSegment::Arc {
                    to,
                    center,
                    clockwise,
                } => {
                    out.extend(self.arc_points(from, *to, *center, *clockwise)?);
                    from = *to;
                }
            }
        }
        if out.len() > 1 && out.first() == out.last() {
            out.pop();
        }
        out.dedup();
        Ok(out)
    }

    /// The outline and the cutouts of the board, from the profile of the step.
    fn outline(&mut self) -> Result<(), GbrError> {
        let job = self.job;
        let no = |what: &str| GbrError::new(ODB_BOARD_OUTLINE, what.to_owned());
        let profile = job
            .step
            .profile
            .as_ref()
            .ok_or_else(|| no("the step has no profile"))?;
        let contours = profile
            .outline()
            .ok_or_else(|| no("the profile has no surface"))?;
        let mut islands = 0usize;
        for contour in contours {
            if contour.island {
                islands += 1;
                if islands == 1 {
                    let (mut points, mut arcs) = self.corners(contour)?;
                    // some programs write loops of a few nanometres by their rounding
                    if arcs.is_empty() && shapes::crosses_itself(&points) {
                        points = shapes::merge_close(&points);
                        arcs.clear();
                        self.approximate(
                            "points of the outline closer than a micrometre were merged",
                        );
                    }
                    if points.len() < 3 {
                        return Err(no("the outline has fewer than three corners"));
                    }
                    self.board.outline = points;
                    self.board.outline_arcs = arcs;
                } else {
                    self.skip("an island of the profile after the first one");
                }
            } else if islands == 1 {
                let (polygon, arcs) = self.corners(contour)?;
                if polygon.len() >= 3 {
                    self.board.push_cutout(polygon, &arcs);
                } else {
                    self.skip("a hole of the profile with fewer than three corners");
                }
            }
        }
        if self.board.outline.is_empty() {
            return Err(no("the profile has no island"));
        }
        Ok(())
    }

    /// The symbol of a record that must give a line, when it can: the width of the line.
    fn width(
        &mut self,
        features: &OdbFeatures,
        symbol: u32,
        layer: &str,
    ) -> Result<Option<Nm>, GbrError> {
        let side = match features.symbol(symbol).map(|s| &s.shape) {
            Some(OdbSymbolShape::Round { diameter }) => Some(*diameter),
            Some(OdbSymbolShape::Square { side }) => {
                self.approximate(
                    "a line drawn with a square symbol is a track as wide as its side",
                );
                Some(*side)
            }
            _ => None,
        };
        match side {
            Some(width) => Ok(Some(self.nm(width)?)),
            None => {
                let name = features
                    .symbol(symbol)
                    .map_or("(none)", |s| s.name.as_str());
                self.unsupported(layer, name)?;
                Ok(None)
            }
        }
    }

    /// A record whose symbol has no shape in the board: refused, or skipped and counted.
    fn unsupported(&mut self, layer: &str, symbol: &str) -> Result<(), GbrError> {
        if self.lim.skip_unknown_symbols {
            self.skip("a record with a symbol that has no shape in the board");
            Ok(())
        } else {
            Err(GbrError::new(
                ODB_BOARD_SYMBOL,
                format!("the layer {layer} uses the symbol {symbol}"),
            ))
        }
    }

    /// An arc as a piece of a path, when it has a shape.
    fn arc_piece(
        &mut self,
        start: &OdbPoint,
        end: &OdbPoint,
        center: &OdbPoint,
        clockwise: bool,
    ) -> Result<Option<Segment>, GbrError> {
        let (a, b, c) = (self.pt(start)?, self.pt(end)?, self.pt(center)?);
        let sweep = sweep_rad(a, b, c, clockwise)
            .and_then(micro_degrees)
            .and_then(|m| Udeg::new(m).ok());
        match sweep {
            Some(sweep) if Arc::new(a, b, sweep).is_ok() => Ok(Some(Segment::Arc {
                start: a,
                end: b,
                sweep,
            })),
            _ => {
                self.skip("an arc with no centre or no shape");
                Ok(None)
            }
        }
    }

    fn track(&mut self, done: Option<Path>) -> Result<(), GbrError> {
        let Some((layer, width, path)) = done else {
            return Ok(());
        };
        let net = self.no_net()?;
        let id = self.ids.next()?;
        self.board.tracks.insert(
            id,
            Track {
                net,
                layer,
                width,
                path,
            },
        );
        Ok(())
    }

    fn stroke(&mut self, done: Option<Path>) -> Result<(), GbrError> {
        let Some((layer, width, path)) = done else {
            return Ok(());
        };
        let id = self.ids.next()?;
        self.board
            .silkscreen
            .insert(id, SilkItem::Stroke { layer, width, path });
        Ok(())
    }

    /// The lines, arcs and surfaces of a copper layer.
    fn copper(&mut self, name: &str, layer: Id, f: &OdbFeatures) -> Result<(), GbrError> {
        let mut path = PathBuilder::new();
        for feature in &f.features {
            match feature {
                OdbFeature::Line {
                    start,
                    end,
                    symbol,
                    positive,
                } => {
                    if !*positive {
                        self.skip("a line with a clear polarity");
                        continue;
                    }
                    let Some(width) = self.width(f, *symbol, name)? else {
                        continue;
                    };
                    let (a, b) = (self.pt(start)?, self.pt(end)?);
                    if a == b {
                        self.skip("a line of length zero");
                        continue;
                    }
                    let done = path.push(layer, width, Segment::Line { start: a, end: b });
                    self.track(done)?;
                }
                OdbFeature::Arc {
                    start,
                    end,
                    center,
                    symbol,
                    positive,
                    clockwise,
                } => {
                    if !*positive {
                        self.skip("an arc with a clear polarity");
                        continue;
                    }
                    let Some(width) = self.width(f, *symbol, name)? else {
                        continue;
                    };
                    let Some(piece) = self.arc_piece(start, end, center, *clockwise)? else {
                        continue;
                    };
                    let done = path.push(layer, width, piece);
                    self.track(done)?;
                }
                OdbFeature::Pad { positive, .. } => {
                    // a pad with a positive polarity is a pad of a part (see `parts`)
                    if !*positive {
                        self.skip("a pad with a clear polarity");
                    }
                }
                OdbFeature::Text { .. } => self.skip("a text"),
                OdbFeature::Surface { positive, contours } => {
                    if *positive {
                        self.surface(layer, contours)?;
                    } else {
                        self.skip("a surface with a clear polarity");
                    }
                }
            }
        }
        let done = path.take();
        self.track(done)
    }

    /// The lines and arcs of a legend layer.
    fn legend(&mut self, name: &str, layer: Id, f: &OdbFeatures) -> Result<(), GbrError> {
        let mut path = PathBuilder::new();
        for feature in &f.features {
            match feature {
                OdbFeature::Line {
                    start,
                    end,
                    symbol,
                    positive: true,
                } => {
                    let Some(width) = self.width(f, *symbol, name)? else {
                        continue;
                    };
                    let (a, b) = (self.pt(start)?, self.pt(end)?);
                    if a == b {
                        self.skip("a line of length zero");
                        continue;
                    }
                    let done = path.push(layer, width, Segment::Line { start: a, end: b });
                    self.stroke(done)?;
                }
                OdbFeature::Arc {
                    start,
                    end,
                    center,
                    symbol,
                    positive: true,
                    clockwise,
                } => {
                    let Some(width) = self.width(f, *symbol, name)? else {
                        continue;
                    };
                    let Some(piece) = self.arc_piece(start, end, center, *clockwise)? else {
                        continue;
                    };
                    let done = path.push(layer, width, piece);
                    self.stroke(done)?;
                }
                _ => self.skip("a pad, a text, a surface or a clear record of a legend layer"),
            }
        }
        let done = path.take();
        self.stroke(done)
    }

    /// A surface of copper: a zone for each island, with the holes that follow it as its cutouts.
    fn surface(&mut self, layer: Id, contours: &[OdbContour]) -> Result<(), GbrError> {
        let mut current: Option<ZoneParts> = None;
        for contour in contours {
            let polygon = self.flatten(contour)?;
            if contour.island {
                if let Some(zone) = current.take() {
                    self.zone(layer, zone)?;
                }
                current = Some((polygon, Vec::new()));
            } else if let Some((_, holes)) = current.as_mut() {
                if polygon.len() >= 3 {
                    holes.push(polygon);
                } else {
                    self.skip("a hole of a surface with fewer than three corners");
                }
            } else {
                self.skip("a hole of a surface before its island");
            }
        }
        if let Some(zone) = current.take() {
            self.zone(layer, zone)?;
        }
        Ok(())
    }

    /// A zone of a surface, split first when its outline comes back to a point of its own (the
    /// holes joined to it by a cut).
    fn zone(&mut self, layer: Id, zone: ZoneParts) -> Result<(), GbrError> {
        let (mut outline, mut cutouts) = zone;
        if shapes::crosses_itself(&outline) {
            let merged = shapes::merge_close(&outline);
            if merged.len() < outline.len() {
                self.approximate("points of a surface closer than a micrometre were merged");
                outline = merged;
            }
        }
        let mut seen = HashSet::new();
        if outline
            .iter()
            .all(|p| seen.insert((p.x_nm.get(), p.y_nm.get())))
        {
            return self.plain_zone(layer, outline, cutouts);
        }
        self.approximate("a surface that joins its holes to its outline with a cut was split");
        let mut rings = shapes::split_cuts(&outline).into_iter();
        let Some((main, _)) = rings.next() else {
            self.skip("an island of a surface with no area");
            return Ok(());
        };
        let mut others = Vec::new();
        for (ring, hole) in rings {
            if hole {
                cutouts.push(ring);
            } else {
                others.push(ring);
            }
        }
        self.plain_zone(layer, main, cutouts)?;
        for ring in others {
            self.plain_zone(layer, ring, Vec::new())?;
        }
        Ok(())
    }

    fn plain_zone(
        &mut self,
        layer: Id,
        outline: Polygon,
        cutouts: Vec<Polygon>,
    ) -> Result<(), GbrError> {
        if outline.len() < 3 {
            self.skip("an island of a surface with fewer than three corners");
            return Ok(());
        }
        // a zone that the checks of the model would refuse is left out (it only takes copper away)
        if shapes::crosses_itself(&outline) || cutouts.iter().any(|c| shapes::crosses_itself(c)) {
            self.skip("a surface whose outline or cutout crosses itself");
            return Ok(());
        }
        let net = self.no_net()?;
        let clearance = self.nm(self.lim.zone_clearance_nm)?;
        let id = self.ids.next()?;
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
        Ok(())
    }

    /// The records of every layer of the board.
    fn features(&mut self) -> Result<(), GbrError> {
        let job = self.job;
        for (index, data) in job.step.layers.iter().enumerate() {
            let Some(features) = &data.features else {
                continue;
            };
            let (id, kind, copper, on_board, positive) = {
                let p = &self.plans[index];
                (p.id, p.kind, p.copper, p.board, p.positive)
            };
            let n = features.features.len();
            if !on_board {
                self.skip_n("a record of a layer that is not part of the board", n);
                continue;
            }
            match (id, kind) {
                (Some(id), _) if copper && positive => self.copper(&data.name, id, features)?,
                (Some(_), _) if copper => self.skip_n(
                    "a record of a negative layer (a plane): its records are clearances",
                    n,
                ),
                (Some(id), OdbLayerKind::SilkScreen) => self.legend(&data.name, id, features)?,
                (_, OdbLayerKind::Drill) => {}
                _ => self.skip_n(
                    "a record of a layer of a mask, a paste, a drawing or a route",
                    n,
                ),
            }
        }
        Ok(())
    }

    /// The two copper layers that a drill layer starts and ends on, when the matrix names them
    /// (`START_NAME` and `END_NAME`), both are copper layers of the board and they are two layers.
    fn drill_span(&self, index: usize) -> Option<(Id, Id)> {
        let layers = &self.job.matrix.layers;
        let layer = layers.get(index)?;
        let find = |name: &Option<String>| -> Option<Id> {
            let name = name.as_deref()?;
            let at = layers
                .iter()
                .position(|l| l.name.eq_ignore_ascii_case(name))?;
            let plan = self.plans.get(at)?;
            if plan.board && plan.copper {
                plan.id
            } else {
                None
            }
        };
        let (start, end) = (find(&layer.start_name)?, find(&layer.end_name)?);
        (start != end).then_some((start, end))
    }

    /// The vias: the holes of the drill layers whose tool is a via.
    fn vias(&mut self) -> Result<(), GbrError> {
        let job = self.job;
        let ends = match (self.copper_ids.first(), self.copper_ids.last()) {
            (Some(&top), Some(&bottom)) if top != bottom => Some((top, bottom)),
            _ => None,
        };
        // the pads of every copper layer, by layer of the stack: the round ones and all of them
        let mut pads_of: Vec<LayerPads> = Vec::new();
        for &index in &self.copper_order {
            let (Some(data), Some(plan)) = (job.step.layers.get(index), self.plans.get(index))
            else {
                continue;
            };
            let mut round = BTreeMap::new();
            let mut any = BTreeMap::new();
            if let (true, Some(f)) = (plan.positive, &data.features) {
                for feature in &f.features {
                    if let OdbFeature::Pad {
                        at,
                        symbol,
                        positive: true,
                        ..
                    } = feature
                    {
                        any.insert((at.x, at.y), ());
                        if let Some(OdbSymbolShape::Round { diameter }) =
                            f.symbol(*symbol).map(|s| &s.shape)
                        {
                            round.insert((at.x, at.y), *diameter);
                        }
                    }
                }
            }
            let place = self.copper_ids.iter().position(|c| Some(*c) == plan.id);
            pads_of.push((place, round, any));
        }
        let mut drill_layers = 0usize;
        let mut unspanned = 0usize;
        for (index, data) in job.step.layers.iter().enumerate() {
            if !self.plans[index].board || self.plans[index].kind != OdbLayerKind::Drill {
                continue;
            }
            let Some(f) = &data.features else {
                continue;
            };
            drill_layers += 1;
            let span = self.drill_span(index);
            if span.is_none() {
                unspanned += 1;
            }
            let (holes, slots) = (f.holes(), f.slots().len());
            self.skip_n("a slot of a drill layer", slots);
            self.skip_n(
                "a record of a drill layer that is not a round hole or a round slot (no hole is made)",
                f.features.len().saturating_sub(holes.len() + slots),
            );
            let mut shared = 0usize;
            for hole in holes {
                let mut kinds = data
                    .tools
                    .iter()
                    .flat_map(|t| t.tools.iter())
                    .filter(|tool| {
                        tool.finish_size == Some(hole.diameter)
                            || tool.drill_size == Some(hole.diameter)
                    })
                    .map(|tool| tool.kind.as_ref());
                let kind = kinds.next().flatten();
                if kinds.any(|other| other != kind) {
                    shared += 1;
                }
                if !matches!(kind, Some(OdbToolKind::Via)) {
                    // the hole of a pad or a mounting hole: see `parts`
                    continue;
                }
                let Some((top, bottom)) = ends else {
                    self.skip("a via of a board with fewer than two copper layers");
                    continue;
                };
                let drill = self.nm(hole.diameter)?;
                let (from_layer, to_layer) = span.unwrap_or((top, bottom));
                let place_of = |id: Id| self.copper_ids.iter().position(|c| *c == id);
                let (a, b) = (place_of(from_layer), place_of(to_layer));
                let spanned = pads_of
                    .iter()
                    .filter(|(place, _, _)| *place >= a.min(b) && *place <= a.max(b));
                let key = (hole.at.x, hole.at.y);
                let found = spanned
                    .clone()
                    .filter_map(|(_, round, _)| parts::near(round, key).map(|(_, d)| *d))
                    .filter(|d| *d > hole.diameter)
                    .max();
                let padded = spanned
                    .clone()
                    .any(|(_, _, any)| parts::near(any, key).is_some());
                let ring = found.unwrap_or_else(|| {
                    hole.diameter
                        .saturating_add(self.lim.via_ring_nm.saturating_mul(2))
                });
                let diameter = self.nm(ring)?;
                let at = self.pt(&hole.at)?;
                let net = self.no_net()?;
                let id = self.ids.next()?;
                if !padded {
                    self.added_rings.push(AddedRing {
                        of: "via".to_owned(),
                        at,
                        drill,
                        diameter,
                    });
                }
                if (from_layer, to_layer) != (top, bottom)
                    && (from_layer, to_layer) != (bottom, top)
                {
                    self.approximate("a blind or buried via takes the span of its drill layer");
                }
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
            self.skip_n(
                "a hole whose size is shared by drill tools of different kinds (the first one was taken)",
                shared,
            );
        }
        if drill_layers > 1 && unspanned > 0 {
            self.approximate(
                "a via is made through the whole stack: the span of a drill layer is not read",
            );
        }
        Ok(())
    }

    /// The checks of the model, and the notes.
    fn finish(mut self) -> Result<OdbBoard, GbrError> {
        let job = self.job;
        if job.matrix.is_rigid_flex() || !job.step.zones.is_empty() {
            self.skip_n(
                "a zone of a rigid-flex job (the board has no place for its rigid and flexible parts)",
                job.step.zones.len().max(1),
            );
        }
        self.board.name = job
            .info
            .as_ref()
            .and_then(|i| i.get("JOB_NAME"))
            .filter(|n| !n.is_empty())
            .unwrap_or(&job.step.name)
            .to_owned();
        let errors: Vec<String> = self
            .board
            .validate()
            .into_iter()
            .filter(|d| matches!(d.severity, eh3d_diagnostic::Severity::Error))
            .take(3)
            .map(|d| format!("{}: {}", d.code.as_deref().unwrap_or("-"), d.message))
            .collect();
        if !errors.is_empty() {
            return Err(GbrError::new(ODB_BOARD_INVALID, errors.join("; ")));
        }
        let mut notes = Vec::new();
        if !job.step.repeated.is_empty() {
            notes.push(Finding::new(
                ODB_BOARD_SKIPPED,
                Severity::Warning,
                0,
                format!(
                    "the step {} repeats other steps ({}): nothing of them is in the board; convert one of those steps instead",
                    job.step.name,
                    job.step.repeated.join(", ")
                ),
            ));
        }
        for f in &job.findings {
            notes.push(Finding::new(
                f.error.code,
                Severity::Warning,
                f.error.line,
                format!("{}: {}", f.path, f.error.detail),
            ));
        }
        if job.units_assumed {
            notes.push(Finding::new(
                ODB_BOARD_SKIPPED,
                Severity::Warning,
                0,
                "no units are said by the job: inches were taken".to_owned(),
            ));
        }
        if !self.approximated_pads.is_empty() {
            notes.push(Finding::new(
                ODB_BOARD_SYMBOL,
                Severity::Warning,
                0,
                format!(
                    "pads with an approximated shape: {} (see the list of approximated pads)",
                    self.approximated_pads.len()
                ),
            ));
        }
        if !self.added_rings.is_empty() {
            notes.push(Finding::new(
                ODB_BOARD_SKIPPED,
                Severity::Warning,
                0,
                format!(
                    "copper rings added by the program around plated holes with no pad: {} (see the list of added rings)",
                    self.added_rings.len()
                ),
            ));
        }
        for path in &job.latin1 {
            notes.push(Finding::new(
                ODB_BOARD_SKIPPED,
                Severity::Warning,
                0,
                format!("{path}: not UTF-8, read as Latin-1"),
            ));
        }
        notes.append(&mut self.net_notes);
        for (why, n) in &self.skips {
            notes.push(Finding::new(
                ODB_BOARD_SKIPPED,
                Severity::Warning,
                0,
                format!("{why}: {n}"),
            ));
        }
        for (why, n) in &self.approximations {
            notes.push(Finding::new(
                ODB_BOARD_SKIPPED,
                Severity::Info,
                0,
                format!("{why}: {n}"),
            ));
        }
        let records = job.step.profile.as_ref().map_or(0, |p| p.features.len())
            + job
                .step
                .layers
                .iter()
                .filter_map(|l| l.features.as_ref())
                .map(|f| f.features.len())
                .sum::<usize>();
        let counts = OdbBoardCounts {
            layers: self.board.layers.len(),
            copper_layers: self.board.copper_stack.len(),
            outline_corners: self.board.outline.len(),
            outline_arcs: self.board.outline_arcs.len(),
            cutouts: self.board.outline_cutouts.len(),
            tracks: self.board.tracks.len(),
            zones: self.board.zones.len(),
            vias: self.board.vias.len(),
            strokes: self.board.silkscreen.len(),
            nets: self.board.nets.len(),
            footprints: self.board.footprints.len(),
            components: self.board.components.len(),
            pads: self.board.footprints.values().map(|f| f.pads.len()).sum(),
            pad_nets: self.board.pad_nets.len(),
            tracks_on_nets: self.net_stats.tracks,
            vias_on_nets: self.net_stats.vias,
            zones_on_nets: self.net_stats.zones,
            net_conflicts: self.net_stats.conflicts,
            records,
        };
        Ok(OdbBoard {
            board: self.board,
            notes,
            counts,
            approximated_pads: self.approximated_pads,
            added_rings: self.added_rings,
        })
    }
}

/// The totals of the job against the limits, before any work is done.
fn check_totals(job: &OdbJobData, lim: &OdbBoardLimits) -> Result<(), GbrError> {
    let mut records = job.step.profile.as_ref().map_or(0, |p| p.features.len());
    let mut symbols = 0usize;
    let mut components = 0usize;
    for layer in &job.step.layers {
        if let Some(f) = &layer.features {
            records = records.saturating_add(f.features.len());
            symbols = symbols.saturating_add(f.symbols.len());
        }
        if let Some(c) = &layer.components {
            components = components.saturating_add(c.components.len());
        }
    }
    let over = |what: &str, n: usize, max: usize| {
        (n > max).then(|| {
            GbrError::new(
                LIMIT_EXCEEDED,
                format!("the job holds {n} {what}, the limit is {max}"),
            )
        })
    };
    if let Some(e) = over("records", records, lim.max_features) {
        return Err(e);
    }
    if let Some(e) = over("symbols", symbols, lim.max_symbols) {
        return Err(e);
    }
    if let Some(e) = over("components", components, lim.max_components) {
        return Err(e);
    }
    Ok(())
}

/// Turns the step of an ODB++ job that was read into a board of the design model.
///
/// The job is only read. The same job always gives the same board. A job that cannot be turned
/// into a board is refused with a code (see the module documentation); what is left out of a board
/// that is made is in its notes.
pub fn odb_job_to_board(job: &OdbJobData, lim: &OdbBoardLimits) -> Result<OdbBoard, GbrError> {
    check_totals(job, lim)?;
    let mut c = Converter::new(job, lim);
    c.layers()?;
    c.outline()?;
    c.features()?;
    c.vias()?;
    c.parts()?;
    c.infer_nets();
    c.finish()
}
