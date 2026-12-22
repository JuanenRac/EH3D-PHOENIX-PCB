// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-rules/src/items.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The copper of a board as items that can be measured: tracks, vias and the pads of the placed
//! components.

use eh3d_phoenix_board::connectivity::pad_position;
use eh3d_phoenix_board::{
    arc_chords, slot_ends, ArcSettings, Board, Id, PadRef, PadShape, Segment, Side, Track, Via,
};
use eh3d_phoenix_model::{Nm, Point};

use crate::geometry::{pad_diameters, Prim};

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
                ring2: pad.ring2_nm().map(i128::from),
                layers: pad.layers.clone(),
                angle_udeg,
                roundness: pad.roundness,
                plated: pad.plated,
                tie: board
                    .net_tie_groups(component.footprint)
                    .iter()
                    .position(|g| g.iter().any(|n| *n == pad.number))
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
