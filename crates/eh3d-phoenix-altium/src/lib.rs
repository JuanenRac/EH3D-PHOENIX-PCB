// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Read-only reader of the binary board documents of Altium Designer (`.PcbDoc`).
//!
//! The file is a compound file (the container described in the public specification `[MS-CFB]`)
//! whose streams hold the objects of the board: text records of `|KEY=VALUE` pairs for the board,
//! the nets, the parts and the pours, and binary records for pads, vias, tracks, arcs, fills,
//! regions and texts. The layout was worked out from files exported by the program and checked
//! against the fabrication files exported with some of them; no code of another reader was used.
//! `docs/ALTIUM.md` says what is read, what is not and what was checked.
//!
//! * [`cfb`]: the container, with limits on damaged and hostile files;
//! * [`records`]: the two kinds of records;
//! * [`pcb`]: the objects of a board as the file says them;
//! * [`to_board`]: those objects as a board of the design model;
//! * [`codes`]: the stable codes `PHOENIX-ALTIUM-<NNN>`.
//!
//! Nothing is ever written, nothing of the file is run and the same file always gives the same
//! board.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod cfb;
pub mod codes;
pub mod pcb;
pub mod records;
pub mod to_board;

pub use codes::{AltiumError, Finding};
pub use to_board::{Counts, Import};

/// The limits of one reading. A file that passes one of them is refused with
/// [`codes::TOO_LARGE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The largest file, in bytes.
    pub max_file_bytes: usize,
    /// The largest stream inside the file, in bytes.
    pub max_stream_bytes: usize,
    /// The most entries (storages and streams) of the container.
    pub max_entries: usize,
    /// The most objects of the board, all kinds together.
    pub max_objects: usize,
    /// The most points of all polygons together.
    pub max_points: usize,
    /// The most pairs of edges that are tested for crossing each other, all polygons together.
    pub max_crossing_tests: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_file_bytes: 256 * 1024 * 1024,
            max_stream_bytes: 128 * 1024 * 1024,
            max_entries: 20_000,
            max_objects: 500_000,
            max_points: 2_000_000,
            max_crossing_tests: 200_000_000,
        }
    }
}

/// Reads a `.PcbDoc` held in memory into a board of the design model. `name` is the name of the
/// board.
pub fn read_pcbdoc(bytes: &[u8], name: &str, limits: &Limits) -> Result<Import, AltiumError> {
    let document = pcb::read(bytes, limits)?;
    to_board::to_board(&document, name, limits)
}
