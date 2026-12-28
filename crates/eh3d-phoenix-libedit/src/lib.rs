// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-libedit/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The editor of EAGLE libraries (a prototype), which also reads and writes KiCad symbol
//! libraries ([`kicad_sym`]). It holds a library in memory and edits it without
//! a screen:
//!
//! * [`model`]: the library as footprints, symbols and device sets, with the drawing items as
//!   integers and whatever it does not understand kept as the XML it came from;
//! * [`read`] and [`write`]: reading an EAGLE library, writing it, proving that the file reads
//!   back the same, and saving it as a new file with a copy of the original (a file that exists
//!   is never replaced);
//! * [`ops`]: the operations (create, rename and delete symbols, footprints and devices; add,
//!   move, change and delete pads, lines, arcs, texts, pins and holes; openings of the mask and the
//!   paste; gates and the connection of pins to pads), applied all or nothing, with undo and redo;
//! * [`transform`]: turning and mirroring of items;
//! * [`pins`]: box symbols made from a table of pins and the pin table of a device set;
//! * [`check`]: the checks of the library with the codes `PHOENIX-LIB-001` to `018` and a
//!   deterministic report;
//! * [`compare`]: the footprints of two libraries matched by name, with the pads that only one has,
//!   that moved, changed size, kind, drill or layer;
//! * [`compare_report`]: that comparison as text in the eight languages and as JSON;
//! * [`footprints`]: the generators of footprints by the method of IPC-7351B, with the values of
//!   `config/footprints.cfg`;
//! * [`altium`]: a `.PcbLib` and a `.SchLib` made into an EAGLE library, with what was changed or
//!   left out;
//! * [`kicad_sym`]: `.kicad_sym` files read into symbols and device sets and written back;
//! * [`plan`]: the plan to replace an item by the master candidate of the sanitizer, which is not
//!   applied without confirmation;
//! * [`settings`], [`geom`] and [`codes`]: the settings file, the small geometry and the codes.
//!
//! It has only been tried on libraries written by hand for its tests; no EAGLE has opened a file
//! written here, and the dimensions of the generators are not checked against a datasheet.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod altium;
pub mod check;
pub mod codes;
pub mod compare;
pub mod compare_report;
#[cfg(test)]
mod compare_tests;
mod exact;
pub mod footprints;
pub mod geom;
pub mod kicad_sym;
pub mod model;
pub mod ops;
pub mod pins;
pub mod plan;
pub mod read;
pub mod settings;
pub mod transform;
pub mod write;

pub use altium::{AltiumOptions, ConvertCounts, ConvertNote, Converted};
pub use check::{check_library, CheckReport, Finding, Severity};
pub use codes::{LibError, REGISTRY};
pub use compare::{compare_libraries, Differences, FootprintChange, LibraryComparison, PadSummary};
pub use compare_report::{compare_json, compare_text};
pub use footprints::{generate, FootprintConfig, Generated, FAMILIES};
pub use kicad_sym::{is_kicad_sym, read_kicad_sym, write_kicad_sym};
pub use model::{Item, Kind, Library};
pub use ops::{apply_all, parse_operations, unified_device, History, Operation, UnifiedDevice};
pub use pins::{box_symbol_items, parse_pin_list, pin_table, IcPin, IcSides};
pub use plan::{apply_step, replace_plan, replace_plan_from_json, ReplacePlan, ReplaceStep};
pub use read::read_library;
pub use settings::LibSettings;
pub use transform::{mirror_item, rotate_item, MirrorAxis};
pub use write::{save_new, to_text, verify_round_trip, Saved};
