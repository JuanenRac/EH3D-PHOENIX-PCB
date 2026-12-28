// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-board/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The electrical and board model of the design tool.
//!
//! * [`model`]: layers, nets, footprints and pads, placed components, tracks (lines and arcs),
//!   vias and zones, linked by stable ids and stored in integer nanometres;
//! * [`validate`]: the consistency checks, with diagnostic codes `PHOENIX-BOARD-<NNN>`;
//! * [`connectivity`]: the islands of each net (which copper touches which), with exact integer
//!   arithmetic;
//! * [`rules`]: sizes and clearances against a rule set read from a text file, with confirmed and
//!   inconclusive results kept apart;
//! * [`outline_arc`]: arcs in the outline of the board, kept apart from its corners, and the polygon
//!   of straight pieces that they are cut into;
//! * [`silk`]: text and strokes printed on the silkscreen layers, with a built-in stroke font;
//! * [`import_aids`]: what the readers of other programs share (joining the ends of an outline,
//!   placing the drawings and texts of parts, telling bare holes from parts);
//! * [`dimension`]: the distances between two points of the board, drawn on a documentation layer;
//! * [`stack`]: the checks of the ordered stack of copper layers;
//! * [`ops`]: reversible operations with an exact inverse, and an undo/redo history that can be
//!   saved and replayed.
//!
//! The board is written as canonical JSON (`design/board.json` of a `.phoenixproj`); reading it back
//! gives the same board and writing that gives the same bytes.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod connectivity;
pub mod dimension;
pub mod import_aids;
pub mod keepout;
pub mod model;
pub mod ops;
pub mod outline_arc;
pub mod pad_form;
pub mod rules;
mod rules_more;
pub mod silk;
pub mod stack;
pub mod validate;
pub mod zone_order;

pub use connectivity::{
    placed_tie_copper, pours_in_conflict, slot_ends, zones_overlap, PlacedTieCopper,
};
pub use dimension::{degrees_text, mm_text, Dimension, DimensionError, DimensionKind};
pub use import_aids::{join_ends, placed_point, text_origin, HAlign, VAlign};
pub use keepout::{Keepout, KeepoutKind, KeepoutSide};
pub use model::{
    Board, Component, DrillSlot, Footprint, Id, Layer, LayerKind, Net, Pad, PadMargins, PadNet,
    PadRef, PadShape, Segment, Side, StackFunction, TieCopper, Track, Via, Zone, ZoneConnection,
    ZoneRelief,
};
pub use ops::{History, OpError, Operation, Step};
pub use outline_arc::{
    arc_chords, arc_problem, ArcSettings, ArcSettingsGuard, CutoutArc, OutlineArc,
};
pub use pad_form::{PadCopper, PadForm};
pub use rules_more::PadCheckWork;
pub use silk::{DrawError, Drawn, SilkItem};
pub use stack::{via_kind, via_span_for, ViaKind, ViaPair};
