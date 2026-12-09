// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-schedit/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The schematic editor without a screen.
//!
//! The window of the viewer draws this state and passes on what the person does; everything that
//! can be decided without a screen is decided here, in code that is tested:
//!
//! * [`settings`]: the grid, the snapping, the tolerances and the other tuned values, read from
//!   `config/schedit.cfg` (which is also the built-in default);
//! * [`hit`]: what lies under a point, what a rectangle takes in, and where a point snaps to;
//! * [`palette`]: the symbols that can be placed, from the symbols of the schematic and from the
//!   libraries that were loaded, with a search;
//! * [`state`]: the [`SchEdit`] state: the tool, the selection, the drag with the wires that follow
//!   the pins, the wire in progress, copy and paste, undo and redo, and the electrical rule check
//!   after each change;
//! * [`transfer`]: the transfer of the schematic to a board with a preview of the package, the
//!   plan of the annotation back into the schematic and the comparison of the two documents (both
//!   as data), and the export of the net list to the simulator (made by the generator of the
//!   simulator crate from a table of models) and the operating point net by net as data;
//! * [`ops_file`]: the file of operations that `phoenix schedit` applies;
//! * [`assign`]: the plan of assigning a part of the parts base to a placed symbol (the value, the
//!   maker and the part number, the footprint and the model it asks for) and its application as
//!   one step that one undo takes back;
//! * [`codes`]: the codes `PHOENIX-SCHEDIT-<NNN>`.
//!
//! The editing itself (the operations, the nets made again from the drawing, undo and redo) is in
//! `eh3d-phoenix-schematic`. Nothing here has been seen on a screen.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod assign;
pub mod codes;
pub mod hit;
pub mod ops_file;
pub mod palette;
pub mod settings;
pub mod state;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod testutil;
pub mod transfer;

pub use assign::{apply_assignments, plan_assignment, plan_selected, AssignPlan};
pub use codes::{SchEditError, REGISTRY};
pub use ops_file::{apply_operations, read_operations, ApplyReport};
pub use palette::{Palette, PaletteEntry};
pub use settings::SchEditSettings;
pub use state::{Drag, SchEdit, Tool};
pub use transfer::{
    compare_documents, export_netlist, netlist_results, plan_reverse_annotation, NetlistExport,
};
