// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-board/src/model.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The board and its parts.
//!
//! Every part has a stable id (a UUID v7 made when the part is created, never by a writer) and
//! the parts refer to each other by id: a component to its footprint (and, when there is one, to
//! its schematic symbol), a pad assignment to a component, a pad and a net, a track or a zone to
//! its net and layer. All lengths are integer nanometres inside the checked range and all angles
//! integer micro-degrees. Maps are ordered by id, so the same board always writes the same bytes.

use std::collections::BTreeMap;

use eh3d_phoenix_model::{Arc, Nm, ObjectId, Point, Udeg, Unknown};
use serde::{Deserialize, Serialize};

use crate::connectivity::point_in_polygon;

/// The identity of any part.
pub type Id = ObjectId;

/// What a layer is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerKind {
    /// A copper layer.
    Copper,
    /// Silkscreen.
    Silkscreen,
    /// Solder mask openings.
    SolderMask,
    /// Solder paste openings.
    Paste,
    /// The board outline.
    Outline,
    /// Documentation only.
    Documentation,
}

/// A layer of the board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layer {
    /// The name shown to the user.
    pub name: String,
    /// What it is for.
    pub kind: LayerKind,
    /// The side of the board the layer is on, when it has one (a silkscreen layer: the side its
    /// Gerber file is for). Not written when it is not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
}

/// An electrical net.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Net {
    /// The name, an attribute: renaming never changes the identity.
    pub name: String,
}

/// The shape of a pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum PadShape {
    /// A circle.
    Circle {
        /// Diameter.
        diameter: Nm,
    },
    /// A rectangle.
    Rect {
        /// Width.
        width: Nm,
        /// Height.
        height: Nm,
    },
    /// A rectangle with round ends.
    Oblong {
        /// Width.
        width: Nm,
        /// Height.
        height: Nm,
    },
}

/// A pad of a footprint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pad {
    /// The number or name printed on the part (`1`, `A3`).
    pub number: String,
    /// Its shape.
    pub shape: PadShape,
    /// Where it is, relative to the origin of the footprint.
    pub at: Point,
    /// Rotation.
    pub rotation: Udeg,
    /// Drill diameter for a through-hole pad.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drill: Option<Nm>,
    /// The layers it appears on.
    pub layers: Vec<Id>,
    /// How round the corners of a rectangular pad are: the radius of a corner is this many
    /// two-thousandths of the shorter side, so 0 is square and 1000 is a pad with fully round
    /// ends (a radius of half the shorter side). Only a rectangle uses it. Not written when 0; a
    /// board made before it existed reads as before.
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    pub roundness: u16,
    /// Whether the hole of the pad is plated. A hole that is not plated (a mounting hole) has no
    /// copper and no annular ring. Not written when true; a board made before it existed reads
    /// as before, with every hole plated.
    #[serde(default = "plated_default", skip_serializing_if = "is_true")]
    pub plated: bool,
    /// What the design says of the shape of the hole: a slot, or a hole that is round although
    /// the pad is not. The drill is then the width of the slot (the tool). `None` when the design
    /// says nothing: the hole is round, and only the export option `drill.oblong_as_slot` takes
    /// an oblong pad as a slot. Not written when `None`; a board made before it existed reads as
    /// before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<DrillSlot>,
    /// What the design says of the solder mask and paste openings of this pad. Not written when
    /// it says nothing; a board made before it existed reads as before.
    #[serde(default, skip_serializing_if = "PadMargins::is_empty")]
    pub margins: PadMargins,
    /// The copper when it is not the shape centred on the pad: a chamfered, octagonal,
    /// trapezoidal or custom form, or copper offset from the hole (`crate::pad_form`). `None`
    /// when the pad is its plain shape. Not written when `None`; a board made before it existed
    /// reads as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copper: Option<crate::pad_form::PadCopper>,
}

/// The margins of the openings of one pad, per side, in nanometres. A positive value is an
/// opening larger than the pad, a negative one smaller.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadMargins {
    /// The solder mask margin. It takes the place of the expansion of the export profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<Nm>,
    /// The solder paste margin. The opening is never larger than the one of the export profile
    /// when the profile makes paste openings smaller than the pads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paste: Option<Nm>,
}

impl PadMargins {
    /// Whether the design says nothing of the openings.
    pub fn is_empty(&self) -> bool {
        self.mask.is_none() && self.paste.is_none()
    }

    /// How much wider than the pad (both sides together) the solder mask opening is, when the
    /// export profile opens it by `expansion` on each side.
    pub fn mask_delta(&self, expansion: i64) -> i64 {
        self.mask.map_or(expansion, Nm::get).saturating_mul(2)
    }

    /// How much wider than the pad (both sides together, negative for narrower) the paste opening
    /// is, when the export profile makes it smaller by `shrink` on each side.
    pub fn paste_delta(&self, shrink: i64) -> i64 {
        let own = shrink.saturating_neg();
        let margin = match self.paste {
            Some(m) if shrink > 0 => m.get().min(own),
            Some(m) => m.get(),
            None => own,
        };
        margin.saturating_mul(2)
    }
}

/// The length of the hole of a pad and the axis it lies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrillSlot {
    /// From one end of the hole to the other. Equal to the drill: the hole is round.
    pub length: Nm,
    /// The slot lies along the y axis of the pad and not along its x axis. Not written when
    /// false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub upright: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero_u16(v: &u16) -> bool {
    *v == 0
}

fn plated_default() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

/// The largest value of [`Pad::roundness`].
pub const ROUNDNESS_MAX: u16 = 1000;

impl Pad {
    /// The radius of the round corners of the pad in nanometres, `None` for a pad that is not a
    /// rectangle or has square corners.
    pub fn corner_radius_nm(&self) -> Option<i64> {
        if self.roundness == 0 {
            return None;
        }
        match self.shape {
            PadShape::Rect { width, height } => {
                let shorter = i128::from(width.get().min(height.get()));
                let r = shorter * i128::from(self.roundness.min(ROUNDNESS_MAX)) / 2000;
                i64::try_from(r).ok().filter(|r| *r > 0)
            }
            _ => None,
        }
    }

    /// Whether the pad is a hole that is not plated (a mounting hole): it has a drill and is not
    /// plated. It has no copper and no annular ring, whatever its shape and layers say.
    pub fn is_npth(&self) -> bool {
        self.drill.is_some() && !self.plated
    }

    /// The slot of the pad when its hole is longer than it is wide.
    pub fn long_slot(&self) -> Option<DrillSlot> {
        let drill = self.drill?;
        self.slot.filter(|s| s.length > drill)
    }

    /// The longest side of the hole in nanometres: the length of a slot, else the drill. `None`
    /// for a pad with no hole.
    pub fn hole_length_nm(&self) -> Option<i64> {
        let drill = self.drill?;
        Some(self.long_slot().map_or(drill, |s| s.length).get())
    }

    /// Twice the narrowest copper ring around the hole in nanometres (negative when the hole is
    /// wider than the copper). A slot is compared along and across its axis; around a round pad it
    /// is its length that counts. `None` for a pad with no hole.
    pub fn ring2_nm(&self) -> Option<i64> {
        if self.copper.is_some() {
            return self.copper_ring2_nm();
        }
        let drill = self.drill?.get();
        let length = self.hole_length_nm()?;
        let upright = self.long_slot().is_some_and(|s| s.upright);
        let (hole_x, hole_y) = if upright {
            (drill, length)
        } else {
            (length, drill)
        };
        Some(match self.shape {
            PadShape::Circle { diameter } => diameter.get().saturating_sub(length),
            PadShape::Rect { width, height } | PadShape::Oblong { width, height } => {
                if length == drill {
                    width.get().min(height.get()).saturating_sub(drill)
                } else {
                    width
                        .get()
                        .saturating_sub(hole_x)
                        .min(height.get().saturating_sub(hole_y))
                }
            }
        })
    }
}

/// A footprint: a named set of pads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Footprint {
    /// The name.
    pub name: String,
    /// The pads, by id.
    pub pads: BTreeMap<Id, Pad>,
}

/// Which side of the board a component is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The top side.
    Top,
    /// The bottom side.
    Bottom,
}

impl Component {
    /// The angle on the board, in micro-degrees in `[0, 360)`, of a pad of the footprint whose own
    /// turn is `pad_rotation`. A component on the bottom side is mirrored before it is turned
    /// (see [`crate::connectivity::pad_position`]), and a mirror reverses the turn of the pad: its
    /// angle is taken off the angle of the component there, and added to it on the top side.
    pub fn pad_angle_udeg(&self, pad_rotation: Udeg) -> i64 {
        let own = match self.side {
            Side::Top => pad_rotation.get(),
            Side::Bottom => -pad_rotation.get(),
        };
        (self.rotation.get() + own).rem_euclid(360_000_000)
    }
}

/// A placed component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Component {
    /// The reference designator (`R1`).
    pub refdes: String,
    /// The value (`10k`).
    pub value: String,
    /// The part of the schematic it was made from (the id of the part), when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<Id>,
    /// Its footprint.
    pub footprint: Id,
    /// Where the origin of the footprint is.
    pub at: Point,
    /// Rotation.
    pub rotation: Udeg,
    /// The side.
    pub side: Side,
}

/// A pad of a placed component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PadRef {
    /// The component.
    pub component: Id,
    /// The pad of its footprint.
    pub pad: Id,
}

/// The net a pad belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadNet {
    /// The component.
    pub component: Id,
    /// The pad of its footprint.
    pub pad: Id,
    /// Its net.
    pub net: Id,
}

impl PadNet {
    /// The pad this assignment is about.
    pub fn pad_ref(&self) -> PadRef {
        PadRef {
            component: self.component,
            pad: self.pad,
        }
    }
}

/// One piece of a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Segment {
    /// A straight piece.
    Line {
        /// Start.
        start: Point,
        /// End.
        end: Point,
    },
    /// An arc, stored as end points and a signed sweep.
    Arc {
        /// Start.
        start: Point,
        /// End.
        end: Point,
        /// Signed sweep; positive is counter-clockwise.
        sweep: Udeg,
    },
}

impl Segment {
    /// Where the piece starts.
    pub fn start(&self) -> Point {
        match self {
            Segment::Line { start, .. } => *start,
            Segment::Arc { start, .. } => *start,
        }
    }

    /// Where the piece ends.
    pub fn end(&self) -> Point {
        match self {
            Segment::Line { end, .. } => *end,
            Segment::Arc { end, .. } => *end,
        }
    }

    /// The arc of an arc piece, checked to have a shape.
    pub fn to_arc(&self) -> Option<Result<Arc, eh3d_phoenix_model::ModelError>> {
        match self {
            Segment::Arc { start, end, sweep } => Some(Arc::new(*start, *end, *sweep)),
            Segment::Line { .. } => None,
        }
    }
}

/// A connected run of copper of one width on one layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    /// Its net.
    pub net: Id,
    /// Its layer.
    pub layer: Id,
    /// Copper width.
    pub width: Nm,
    /// The pieces, each starting where the one before ends.
    pub path: Vec<Segment>,
}

/// A via.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Via {
    /// Its net.
    pub net: Id,
    /// Where it is.
    pub at: Point,
    /// Drill diameter.
    pub drill: Nm,
    /// Pad diameter.
    pub diameter: Nm,
    /// First layer.
    pub from_layer: Id,
    /// Last layer.
    pub to_layer: Id,
}

/// A copper pour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Zone {
    /// Its net.
    pub net: Id,
    /// Its layer.
    pub layer: Id,
    /// The outline, a closed polygon (the last point joins the first).
    pub outline: Vec<Point>,
    /// Clearance to other copper.
    pub clearance: Nm,
    /// Holes in the pour: closed polygons inside the outline that the copper keeps away from.
    /// The Gerber files write each as a region of clear polarity. Not written when empty; a board
    /// made before it existed reads as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cutouts: Vec<Vec<Point>>,
}

/// How the pads of its own net join a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneConnection {
    /// By a gap bridged by spokes.
    Thermal,
    /// With no gap.
    Solid,
    /// Not at all.
    None,
}

/// What the design says of the relief of one zone. What it does not say is left to the settings
/// of the program that fills or writes the zone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneRelief {
    /// How the pads are joined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<ZoneConnection>,
    /// The gap of a thermal relief.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal_gap: Option<Nm>,
    /// The width of each spoke.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spoke_width: Option<Nm>,
    /// The number of spokes, 2 or 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spokes: Option<u32>,
}

/// The whole board.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Board {
    /// The name.
    pub name: String,
    /// The board outline, a closed polygon.
    pub outline: Vec<Point>,
    /// The openings inside the outline (cutouts and interior slots), each a closed polygon. Not
    /// written when empty; a board made before it existed reads as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outline_cutouts: Vec<Vec<Point>>,
    /// The edges of the outline that are circular arcs and not straight pieces, each the corner
    /// where the edge starts and a signed sweep (`docs/OUTLINE_ARCS.md`). Not written when empty;
    /// a board made before it existed reads as before, with straight edges only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outline_arcs: Vec<crate::outline_arc::OutlineArc>,
    /// The edges of the cutouts that are circular arcs, each the cutout, the corner where the
    /// edge starts and a signed sweep. Not written when empty; a board made before it existed
    /// reads as before, with cutouts of straight edges only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cutout_arcs: Vec<crate::outline_arc::CutoutArc>,
    /// The areas where no track, via or part may be (`docs/KEEPOUTS.md`). Not written when
    /// empty; a board made before it existed reads as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keepouts: Vec<crate::keepout::Keepout>,
    /// The layers, by id.
    pub layers: BTreeMap<Id, Layer>,
    /// The copper layers from the top of the board to the bottom. Empty when the order is not
    /// given; a board without it is read as before. The first is the top layer, the last the
    /// bottom layer and the ones between are inner layers (the function of a layer follows from
    /// its place).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copper_stack: Vec<Id>,
    /// The nets, by id.
    pub nets: BTreeMap<Id, Net>,
    /// The footprints, by id.
    pub footprints: BTreeMap<Id, Footprint>,
    /// The placed components, by id.
    pub components: BTreeMap<Id, Component>,
    /// The net of each connected pad, sorted by pad.
    pub pad_nets: Vec<PadNet>,
    /// The tracks, by id.
    pub tracks: BTreeMap<Id, Track>,
    /// The vias, by id.
    pub vias: BTreeMap<Id, Via>,
    /// The zones, by id.
    pub zones: BTreeMap<Id, Zone>,
    /// The text and strokes printed on the silkscreen layers, by id. Not written when empty; a
    /// board made before it existed reads as before.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub silkscreen: BTreeMap<Id, crate::silk::SilkItem>,
    /// The pads the designer marked as test points, sorted by pad and without repeats. A marked
    /// pad is a test point whatever the reference of its part or the name of its footprint say;
    /// a pad that is not marked is still recognised by those, as before. Not written when empty;
    /// a board made before it existed reads as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_points: Vec<PadRef>,
    /// The dimensions drawn on the documentation layers, by id (`crate::dimension`). Not written
    /// when empty; a board made before it existed reads as before.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dimensions: BTreeMap<Id, crate::dimension::Dimension>,
    /// The priority of the zones that have one other than 0, by zone id. Where two zones of
    /// different nets lie over each other the one of the higher priority keeps its copper and the
    /// other keeps its clearance away from it (the rank of EAGLE, the priority of KiCad). A zone
    /// that is not listed has priority 0. Not written when empty; a board made before it existed
    /// reads as before.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub zone_priorities: BTreeMap<Id, i32>,
    /// The connection and the thermal relief of the zones that say one, by zone id. Not written
    /// when empty; a board made before it existed reads as before.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub zone_reliefs: BTreeMap<Id, ZoneRelief>,
    /// The net ties of the footprints, by footprint id: each group lists the numbers of pads that
    /// a bridge of copper inside the footprint joins on purpose, so that the nets of those pads
    /// may touch without it being a short circuit (`docs/NET_TIES.md`). Not written when empty; a
    /// board made before it existed reads as before.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub net_ties: BTreeMap<Id, Vec<Vec<String>>>,
    /// The copper a footprint draws to make the bridge of its net ties, by footprint id, in the
    /// coordinates of the footprint (`docs/NET_TIES.md`). Not written when empty; a board made
    /// before it existed reads as before.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub net_tie_copper: BTreeMap<Id, Vec<TieCopper>>,
    /// What the file the board was read from holds that this program does not know, in any
    /// object of the board. It is written back by [`Board::to_bytes`].
    #[serde(skip)]
    pub unknown: Unknown,
}

/// One piece of the bridge of a net tie: a stroked line through its points, or a filled polygon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TieCopper {
    /// The copper layer.
    pub layer: Id,
    /// The points, relative to the origin of the footprint: a line of two or more, or the corners
    /// of a polygon of three or more.
    pub points: Vec<Point>,
    /// The width of the stroke (of the outline, for a filled polygon, where it may be zero).
    pub width: Nm,
    /// Whether the inside of the polygon is copper. Not written when false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub filled: bool,
}

/// The place of a copper layer in the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackFunction {
    /// The first layer of the stack.
    Top,
    /// An inner layer.
    Inner,
    /// The last layer of the stack.
    Bottom,
}

impl Board {
    /// The place of copper layer `layer` in the stack: its number from 1 (the top) and its
    /// function. `None` when the stack does not hold it. A stack of one layer is its top layer.
    pub fn stack_position(&self, layer: Id) -> Option<(usize, StackFunction)> {
        let index = self.copper_stack.iter().position(|l| *l == layer)?;
        let function = if index == 0 {
            StackFunction::Top
        } else if index + 1 == self.copper_stack.len() {
            StackFunction::Bottom
        } else {
            StackFunction::Inner
        };
        Some((index + 1, function))
    }

    /// The canonical bytes of the board (`design/board.json`).
    pub fn to_bytes(&self) -> Result<Vec<u8>, eh3d_container::CanonicalError> {
        if self.unknown.is_empty() {
            return eh3d_container::to_canonical_file_bytes(self);
        }
        let value = self
            .unknown
            .write(self)
            .map_err(|e| eh3d_container::CanonicalError::Serialise(e.to_string()))?;
        eh3d_container::canonical_file_bytes(&value)
    }

    /// Reads a board. Values outside the checked ranges and malformed ids are errors; members
    /// that this program does not know are ignored and kept in [`Board::unknown`]. Whether the
    /// references hold is a separate check ([`Board::validate`]).
    pub fn from_bytes(bytes: &[u8]) -> Result<Board, serde_json::Error> {
        let mut board: Board = serde_json::from_slice(bytes)?;
        board.unknown = Unknown::read(bytes, &board)?;
        Ok(board)
    }

    /// The priority of a zone (see [`Board::zone_priorities`]); 0 when none is given.
    pub fn zone_priority(&self, zone: Id) -> i32 {
        self.zone_priorities.get(&zone).copied().unwrap_or(0)
    }

    /// Gives a zone a priority; 0 takes the entry away, so that a board with no priorities is
    /// written as before.
    pub fn set_zone_priority(&mut self, zone: Id, priority: i32) {
        if priority == 0 {
            self.zone_priorities.remove(&zone);
        } else {
            self.zone_priorities.insert(zone, priority);
        }
    }

    /// What the zone says of its relief (see [`Board::zone_reliefs`]).
    pub fn zone_relief(&self, zone: Id) -> ZoneRelief {
        self.zone_reliefs.get(&zone).copied().unwrap_or_default()
    }

    /// Whether the pour of a zone reaches `p`: inside its outline, outside its cutouts and not in
    /// a zone of another net on the same layer that is filled before it.
    pub fn zone_covers(&self, zone: Id, p: Point) -> bool {
        let Some(z) = self.zones.get(&zone) else {
            return false;
        };
        let within = |z: &Zone| {
            point_in_polygon(p, &z.outline)
                && !z.cutouts.iter().any(|hole| point_in_polygon(p, hole))
        };
        let priority = self.zone_priority(zone);
        within(z)
            && !self.zones.iter().any(|(id, other)| {
                other.layer == z.layer
                    && other.net != z.net
                    && self.zone_priority(*id) > priority
                    && within(other)
            })
    }

    /// Whether a zone is joined to the pads of its net; one that says `none` is not.
    pub fn zone_joins_pads(&self, zone: Id) -> bool {
        self.zone_relief(zone).connection != Some(ZoneConnection::None)
    }

    /// The groups of pad numbers that a footprint ties together (see [`Board::net_ties`]).
    pub fn net_tie_groups(&self, footprint: Id) -> &[Vec<String>] {
        self.net_ties.get(&footprint).map_or(&[], Vec::as_slice)
    }

    /// Sets the net ties of a footprint. Groups of fewer than two pads are dropped, and so is a
    /// footprint left with no group, so that a board with no ties is written as before.
    pub fn set_net_ties(&mut self, footprint: Id, groups: Vec<Vec<String>>) {
        let kept: Vec<Vec<String>> = groups.into_iter().filter(|g| g.len() >= 2).collect();
        if kept.is_empty() {
            self.net_ties.remove(&footprint);
        } else {
            self.net_ties.insert(footprint, kept);
        }
    }

    /// Whether two pads of one footprint are joined by a net tie of it.
    pub fn is_net_tied(&self, footprint: Id, a: &str, b: &str) -> bool {
        self.net_tie_groups(footprint)
            .iter()
            .any(|g| g.iter().any(|n| n == a) && g.iter().any(|n| n == b))
    }

    /// The copper of the bridge that a footprint draws (see [`Board::net_tie_copper`]).
    pub fn tie_copper(&self, footprint: Id) -> &[TieCopper] {
        self.net_tie_copper
            .get(&footprint)
            .map_or(&[], Vec::as_slice)
    }

    /// Sets the copper of the bridge of a footprint; an empty list takes it away.
    pub fn set_tie_copper(&mut self, footprint: Id, copper: Vec<TieCopper>) {
        if copper.is_empty() {
            self.net_tie_copper.remove(&footprint);
        } else {
            self.net_tie_copper.insert(footprint, copper);
        }
    }

    /// Sets the relief of a zone; an empty one takes the entry away.
    pub fn set_zone_relief(&mut self, zone: Id, relief: ZoneRelief) {
        if relief == ZoneRelief::default() {
            self.zone_reliefs.remove(&zone);
        } else {
            self.zone_reliefs.insert(zone, relief);
        }
    }

    /// Whether the pad is marked as a test point (see [`Board::test_points`]).
    pub fn is_test_point(&self, pad: PadRef) -> bool {
        self.test_points.binary_search(&pad).is_ok()
    }

    /// Marks a pad as a test point, keeping the list sorted. Returns false when the pad was
    /// already marked. Whether the pad exists is for [`Board::validate`].
    pub fn mark_test_point(&mut self, pad: PadRef) -> bool {
        match self.test_points.binary_search(&pad) {
            Ok(_) => false,
            Err(i) => {
                self.test_points.insert(i, pad);
                true
            }
        }
    }

    /// Takes the mark off a pad. Returns false when the pad was not marked.
    pub fn unmark_test_point(&mut self, pad: PadRef) -> bool {
        match self.test_points.binary_search(&pad) {
            Ok(i) => {
                self.test_points.remove(i);
                true
            }
            Err(_) => false,
        }
    }

    /// The net of a pad, if it has one.
    pub fn net_of(&self, pad: PadRef) -> Option<Id> {
        self.pad_nets
            .binary_search_by(|p| p.pad_ref().cmp(&pad))
            .ok()
            .map(|i| self.pad_nets[i].net)
    }
}
