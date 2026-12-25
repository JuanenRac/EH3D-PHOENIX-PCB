// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-autoroute/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A simple autorouter that needs no outside program.
//!
//! * [`config`]: `config/autoroute_native.cfg`, with strict keys: the pitch of the grid, the order
//!   of the nets, the costs of the search and every limit;
//! * `obstacles`: a map of what a track has to keep away from on each copper layer (pads, vias,
//!   tracks, the board edge and the zones of other nets) and of the drill holes, with the copper
//!   that was on the board in a spatial index (`eh3d-phoenix-spatial`) and the copper that the run
//!   puts down in a map of squares that can take a route away again;
//! * `search`: A* over the nodes of the grid, layer by layer, with vias between layers, a cost for
//!   corners, vias and steps against the preferred direction of a layer, tracks at 0, 45 and 90
//!   degrees, and an order of expansion that never depends on anything but the input;
//! * [`engine`]: the nets in the order of the settings (the nets of more weight first), with a
//!   limit of expanded nodes for each net when the settings ask for one, rip-up and reroute with
//!   limits counted in nodes and passes, and the plan;
//! * [`plan`]: the result as one reversible operation of the board (also as a group of operations
//!   of the editor), judged by the design rules before it is handed out, and a report that is the
//!   same for the same input;
//! * [`codes`]: the codes `PHOENIX-AROUTE-001` to `022` with their titles in the eight languages.
//!
//! All arithmetic is integer (nanometres, with 128 bits in the products). The same board, rules
//! and settings always give the same plan, byte for byte. Tracks that are already on the board
//! are never changed: the plan only adds. A via of the net that is already on the board and sits on
//! a node of the grid is a free place to change layer. A differential pair that is asked for
//! (`autoroute_with_pairs`) is routed as two tracks side by side on one layer when there is room
//! for them; otherwise, and when it is not asked for, as two ordinary nets, with a note in the
//! report, and the pair check of the board editor judges the result either way.
//!
//! **State: prototype.** It has been tried on small boards made by hand and by a generator of
//! the tests, not on boards of real designs. It uses vias that join two copper layers of the
//! stack, puts no teardrops and no arcs, and does not pour zones.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod codes;
pub mod config;
pub mod engine;
mod fast;
mod geom;
mod obstacles;
pub mod plan;
mod search;
pub mod synthetic;

#[cfg(test)]
mod testboard;
#[cfg(test)]
mod tests_cases;
#[cfg(test)]
mod tests_extra;
#[cfg(test)]
mod tests_net;
#[cfg(test)]
mod tests_props;

pub use codes::{registry, title, AutorouteError, LANGUAGES};
pub use config::{AutorouteConfig, NetOrder};
pub use engine::{autoroute, autoroute_with_pairs, PairSpec, Request};
pub use plan::{AutoroutePlan, NetReport, NetStats, PlannedTrack, PlannedVia, Report, Unrouted};
