// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-rules/src/items.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The copper of a board as items that can be measured: tracks, vias and the pads of the placed
//! components.

use std::collections::{BTreeMap, BTreeSet};

use eh3d_phoenix_board::connectivity::pad_position;
use eh3d_phoenix_board::{
    arc_chords, placed_tie_copper, slot_ends, ArcSettings, Board, Id, PadRef, PadShape, Segment,
    Side, Track, Via,
};
use eh3d_phoenix_model::{Nm, Point};

use crate::geometry::{contact, inside_polygon, pad_diameters, Contact, Prim};

/// A pad of a footprint, placed on the board by its component.
#[derive(Debug, Clone)]
pub(crate) struct PlacedPad {
    /// The reference designator of the component.
    pub refdes: String,
    /// The reference designator of the component and the number of the pad (`R1 pad 2`).
    pub label: String,
    /// The same as a pin of the schematic would be named (`R1.2`).
    pub pin_label: String,
    /// Where the centre of the pad is on the board.
    pub at: Point,
    /// The net it is assigned to, when it has one.
    pub net: Option<Id>,
    /// Its shape.
    pub shape: PadShape,
    /// Its drill, when it is a through-hole pad (the width of a slot).
    pub drill: Option<Nm>,
    /// The ends of the centre line of its hole: the two places of the tool of a slot, or the
    /// centre twice.
    pub hole: Option<(Point, Point)>,
    /// Twice the narrowest copper ring around its hole (`Pad::ring2_nm`).
    pub ring2: Option<i128>,
    /// The layers it appears on.
    pub layers: Vec<Id>,
    /// The angle of the pad on the board, in micro-degrees in `[0, 360)`: the rotation of the
    /// component with the rotation of the pad, which a component on the bottom side mirrors.
    pub angle_udeg: i64,
    /// How round the corners of a rectangular pad are (`Pad::roundness`).
    pub roundness: u16,
    /// Whether the hole of the pad is plated (`Pad::plated`); meaningless without a drill.
    pub plated: bool,
    /// The net tie group (component, group) the pad belongs to: pads of one group are joined by
    /// a bridge of the footprint on purpose (`Board::net_ties`).
    pub tie: Option<(Id, usize)>,
}

/// Whether two net tie marks are of the same group of one placed part.
pub(crate) fn tied(a: Option<(Id, usize)>, b: Option<(Id, usize)>) -> bool {
    a.is_some() && a == b
}

/// A piece of the bridge of a net tie, placed, as copper that can be measured.
pub(crate) struct Bridge {
    /// The component.
    pub component: Id,
    /// `bridge of U1`.
    pub label: String,
    /// Its layer.
    pub layer: Id,
    /// The stroked line, or the outline of a filled polygon.
    pub prim: Prim,
    /// The corners of a filled polygon, whose inside is copper too.
    pub area: Option<Vec<Point>>,
}

impl Bridge {
    /// Whether an item whose shape is `prim`, centred or starting at `at`, touches the bridge.
    pub(crate) fn contact(&self, prim: &Prim, at: Point, tolerance: i128) -> Contact {
        if self
            .area
            .as_ref()
            .is_some_and(|area| inside_polygon(at, area))
        {
            return Contact::Yes;
        }
        contact(&self.prim, prim, tolerance)
    }
}

/// The bridges of the net ties of the placed components.
pub(crate) fn bridges(board: &Board) -> Vec<Bridge> {
    let mut out = Vec::new();
    for piece in placed_tie_copper(board) {
        let Some(component) = board.components.get(&piece.component) else {
            continue;
        };
        let mut pieces: Vec<(Point, Point)> =
            piece.points.windows(2).map(|w| (w[0], w[1])).collect();
        if let (true, Some(first), Some(last)) =
            (piece.filled, piece.points.first(), piece.points.last())
        {
            pieces.push((*last, *first));
        }
        let width = i128::from(piece.width);
        let Some(prim) = Prim::new(pieces, width, width, false) else {
            continue;
        };
        out.push(Bridge {
            component: piece.component,
            label: format!("bridge of {}", component.refdes),
            layer: piece.layer,
            prim,
            area: piece.filled.then_some(piece.points),
        });
    }
    out
}

/// The nets of the tied pads of a placed component: the nets its bridge may touch.
pub(crate) fn tie_nets(pads: &[PlacedPad], component: Id) -> BTreeSet<Id> {
    pads.iter()
        .filter(|p| p.tie.is_some_and(|t| t.0 == component))
        .filter_map(|p| p.net)
        .collect()
}

/// For every track and via, the net ties it leads into: the groups of the tied pads of its own
/// net that it touches. Its distance to the other pads of such a group is the one the footprint
/// makes and not a fault of the track.
pub(crate) fn tie_contacts(board: &Board, pads: &[PlacedPad]) -> BTreeMap<Id, Vec<(Id, usize)>> {
    let tied: Vec<(&PlacedPad, Prim)> = pads
        .iter()
        .filter(|p| p.tie.is_some())
        .filter_map(|p| Some((p, pad_prim(p)?)))
        .collect();
    let mut out: BTreeMap<Id, Vec<(Id, usize)>> = BTreeMap::new();
    if tied.is_empty() {
        return out;
    }
    let mut meet = |id: Id, net: Id, layers: &[Id], prim: &Prim| {
        for (pad, shape) in &tied {
            let Some(group) = pad.tie else {
                continue;
            };
            if pad.net == Some(net)
                && layers.iter().any(|l| pad.layers.contains(l))
                && prim.may_be_within(shape, 0)
                && contact(prim, shape, 0) != Contact::No
            {
                let list = out.entry(id).or_default();
                if !list.contains(&group) {
                    list.push(group);
                }
            }
        }
    };
    for (id, track) in &board.tracks {
        if let Some(prim) = track_prim(track) {
            meet(*id, track.net, &[track.layer], &prim);
        }
    }
    for (id, via) in &board.vias {
        if let Some(prim) = via_prim(via) {
            meet(*id, via.net, &board.via_layers(via), &prim);
        }
    }
    out
}

/// Whether a track or via with these ties leads into the tie of a pad.
pub(crate) fn leads_into(reaches: &[(Id, usize)], pad: Option<(Id, usize)>) -> bool {
    pad.is_some_and(|tie| reaches.contains(&tie))
}

/// Every pad of every component that has a footprint, in a fixed order.
pub(crate) fn placed_pads(board: &Board) -> Vec<PlacedPad> {
    let mut out = Vec::new();
    for (cid, component) in &board.components {
        let Some(footprint) = board.footprints.get(&component.footprint) else {
            continue;
        };
        for (pid, pad) in &footprint.pads {
            let pad_ref = PadRef {
                component: *cid,
                pad: *pid,
            };
            let Some(at) = pad_position(board, pad_ref) else {
                continue;
            };
            let turned = if component.side == Side::Bottom {
                component.rotation.get() - pad.rotation.get()
            } else {
                component.rotation.get() + pad.rotation.get()
            };
            let angle_udeg = turned.rem_euclid(360_000_000);
            out.push(PlacedPad {
                refdes: component.refdes.clone(),
                label: format!("{} pad {}", component.refdes, pad.number),
                pin_label: format!("{}.{}", component.refdes, pad.number),
                at,
                net: board.net_of(pad_ref),
                shape: pad.envelope(),
                drill: pad.drill,
                hole: slot_ends(at, angle_udeg, pad),
                // a hole that is not plated has no ring to be thin
                ring2: if pad.is_npth() {
                    None
                } else {
                    pad.ring2_nm().map(i128::from)
                },
                layers: pad.layers.clone(),
                angle_udeg,
                roundness: pad.roundness,
                plated: pad.plated,
                tie: board
                    .net_tie_groups(component.footprint)
                    .iter()
                    .position(|g| g.contains(&pad.number))
                    .map(|index| (*cid, index)),
            });
        }
    }
    out
}

/// A track as an item. An arc is cut into chords (the tolerance of `config/outline_arcs.cfg`),
/// with how far the arc may be from them. An arc with no shape is measured by its end points,
/// which are really copper: a distance found that way is proven, a distance not found says nothing
/// about the arc.
pub(crate) fn track_prim(track: &Track) -> Option<Prim> {
    let mut pieces = Vec::new();
    let mut curve = Vec::new();
    let mut slack = 0;
    let mut has_arc = false;
    for segment in &track.path {
        match segment {
            Segment::Line { start, end } => pieces.push((*start, *end)),
            Segment::Arc { start, end, sweep } => {
                match arc_chords(*start, *end, *sweep, &ArcSettings::current()) {
                    Some((points, doubt)) => {
                        curve.extend(points.windows(2).map(|w| (w[0], w[1])));
                        slack = slack.max(i128::from(doubt));
                    }
                    None => {
                        has_arc = true;
                        pieces.push((*start, *start));
                        pieces.push((*end, *end));
                    }
                }
            }
        }
    }
    let width = i128::from(track.width.get());
    let prim = Prim::curved(pieces, curve, slack, (width, width), has_arc)?;
    Some(match track.path.first() {
        Some(segment) => prim.starting_at(segment.start()),
        None => prim,
    })
}

/// A via as an item: a round pad at one point.
pub(crate) fn via_prim(via: &Via) -> Option<Prim> {
    let d = i128::from(via.diameter.get());
    Prim::at_point(via.at, d, d)
}

/// The wall of a hole as an item: round, or a slot between its two ends.
pub(crate) fn hole_prim(at: Point, ends: (Point, Point), width: i128) -> Option<Prim> {
    Prim::new(vec![ends], width, width, false).map(|prim| prim.starting_at(at))
}

/// A pad as an item: its two readings are the largest circle inside it and the smallest around it.
pub(crate) fn pad_prim(pad: &PlacedPad) -> Option<Prim> {
    let (lo, hi) = pad_diameters(pad.shape);
    Prim::at_point(pad.at, lo, hi)
}
