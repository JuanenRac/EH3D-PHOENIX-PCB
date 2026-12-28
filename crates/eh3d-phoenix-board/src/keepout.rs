// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-board/src/keepout.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The keep-out areas of the board: polygons where no track, no via or no part may be.
//!
//! They come from the mechanical side of a design (an IDF file, the outline of the CAD) and are
//! kept in `design/board.json`. A board without them is written as before.

use eh3d_phoenix_model::{Nm, Point};
use serde::{Deserialize, Serialize};

use crate::model::{Board, Id, Side, StackFunction};

/// What a keep-out area forbids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeepoutKind {
    /// No routed copper: tracks and pours.
    Route,
    /// No vias.
    Via,
    /// No parts.
    Place,
}

/// The layers a keep-out area holds for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeepoutSide {
    /// The top layer.
    Top,
    /// The bottom layer.
    Bottom,
    /// The two outer layers.
    Both,
    /// The inner layers.
    Inner,
    /// Every layer. Not written.
    #[default]
    All,
}

impl KeepoutSide {
    fn is_all(&self) -> bool {
        *self == KeepoutSide::All
    }

    /// Whether a part on side `side` of the board is on a side of this.
    pub fn covers_side(self, side: Side) -> bool {
        match self {
            KeepoutSide::All | KeepoutSide::Both => true,
            KeepoutSide::Top => side == Side::Top,
            KeepoutSide::Bottom => side == Side::Bottom,
            KeepoutSide::Inner => false,
        }
    }
}

/// One keep-out area.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keepout {
    /// What it forbids.
    pub kind: KeepoutKind,
    /// The layers it holds for. Not written when it is every layer.
    #[serde(default, skip_serializing_if = "KeepoutSide::is_all")]
    pub side: KeepoutSide,
    /// For a placement keep-out: the tallest part allowed in it. Not written when no part is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<Nm>,
    /// The area, a closed polygon.
    pub outline: Vec<Point>,
}

impl Board {
    /// Whether the keep-out holds for copper layer `layer`. A layer whose place on the board is
    /// not known (not in the stack and with no side) is held by every keep-out: nothing says it
    /// is not the one meant.
    pub fn keepout_covers_layer(&self, keepout: &Keepout, layer: Id) -> bool {
        let function = match self.stack_position(layer) {
            Some((_, function)) => Some(function),
            None => self
                .layers
                .get(&layer)
                .and_then(|l| l.side)
                .map(|side| match side {
                    Side::Top => StackFunction::Top,
                    Side::Bottom => StackFunction::Bottom,
                }),
        };
        let Some(function) = function else {
            return true;
        };
        match keepout.side {
            KeepoutSide::All => true,
            KeepoutSide::Top => function == StackFunction::Top,
            KeepoutSide::Bottom => function == StackFunction::Bottom,
            KeepoutSide::Both => function != StackFunction::Inner,
            KeepoutSide::Inner => function == StackFunction::Inner,
        }
    }

    /// The route keep-outs that hold for copper layer `layer`, in the order of the board.
    pub fn route_keepouts_on(&self, layer: Id) -> impl Iterator<Item = &Keepout> {
        self.keepouts.iter().filter(move |k| {
            k.kind == KeepoutKind::Route
                && k.outline.len() >= 3
                && self.keepout_covers_layer(k, layer)
        })
    }
}
