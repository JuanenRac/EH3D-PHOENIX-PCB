// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Writer and reader of IPC-2581 files, and the IPC-D-356 netlist.
//!
//! * [`export`]: the file of a board, a subset of revision C: the layers, the outline and its
//!   cutouts, the standard shapes and padstacks, the packages and the placed parts, the nets, the
//!   pads, vias, tracks and zone outlines of each copper layer, and a basic bill of materials,
//!   as an XML document that is the same every time, with a summary of what it holds;
//! * [`d356`]: the netlist of a board as an IPC-D-356A test file (one line of 80 columns for each
//!   pad of a part), a prototype whose columns have not been compared with the standard;
//! * [`pull`], [`units`], [`read`], [`read_model`], [`stack_summary`] and [`read_report`]: the
//!   reader of IPC-2581 files (revisions A, B and C, as XML): a bounded pull parser, the exact
//!   conversion of every length to nanometres, the layers, the stack-up with its materials, the
//!   outline, holes, parts, nets and copper of every step, the bills of materials, what was left
//!   out by name, and a report in the eight languages;
//! * [`to_board`]: a file read turned into a board of the design model;
//! * [`settings`]: what goes into the file and the limits, read from `config/ipc2581.cfg`;
//! * [`codes`]: the codes `PHOENIX-IPC2581-001` to `PHOENIX-IPC2581-023` with their titles in the
//!   eight languages.
//!
//! **State: prototype.** The file the writer makes has been read back only by the XML reader of
//! this repository, never checked against the schema of the standard and never opened in a viewer
//! or by a maker. The reader has been run on sample files of several tools in all three revisions.
//! What it leaves out is reported with the file: the thermal reliefs, the
//! pull-back from the board edge and the islands of the zones, the holes that are not plated (they
//! are in the padstacks only) and the stack-up. The zones carry the keep-away around the copper of
//! other nets as sets of negative polarity; no viewer of the format has opened such a file.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod codes;
pub mod d356;
pub mod d356_read;
pub mod export;
pub mod pull;
pub mod read;
pub mod read_model;
pub mod read_report;
#[cfg(test)]
mod read_tests;
pub mod settings;
pub mod shapes;
pub mod stack_summary;
pub mod to_board;
pub mod units;
pub mod xform;
pub mod zipread;

pub use codes::{title, Finding, Ipc2581Error, Severity};
pub use d356::{d356, D356};
pub use d356_read::{read_d356, D356File, D356Record};
pub use export::{degrees, export, mm, Ipc2581, Summary, SUMMARY_FORMAT};
pub use read::{read_bytes, read_str, ReadOptions};
pub use read_model::{Counts, IpcDoc};
pub use read_report::report_text;
pub use settings::Ipc2581Settings;
pub use shapes::{PrimShape, ShapeRef};
pub use stack_summary::{stack_summary, StackKind, StackRow, StackSummary};
pub use to_board::{to_board, BoardCounts, BoardOptions, IpcBoard};
pub use units::Unit;
pub use xform::Xf;
pub use zipread::{read_archive, ZipLimits};
