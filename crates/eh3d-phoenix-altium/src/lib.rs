// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Read-only reader of the binary board documents (`.PcbDoc`), footprint libraries (`.PcbLib`)
//! and schematic sheets (`.SchDoc`) of Altium Designer.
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
//! * [`codes`]: the stable codes `PHOENIX-ALTIUM-<NNN>`;
//! * [`pcblib`]: the footprints of a library, made into a board by [`to_board`];
//! * [`schdoc`]: a schematic sheet as a schematic of the design model;
//! * [`schlib`]: the symbols of a symbol library (`.SchLib`), with their pins and drawing;
//! * [`libnote`]: what a conversion of libraries changes or leaves out, in eight languages.
//!
//! Nothing is ever written, nothing of the file is run and the same file always gives the same
//! board.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod cfb;
pub mod codes;
pub mod libnote;
pub mod notice;
pub mod pcb;
pub mod pcblib;
pub mod records;
pub mod schdoc;
pub mod schlib;
pub mod settings;
pub mod to_board;

use std::path::Path;

pub use codes::{AltiumError, Finding};
pub use schdoc::{read_schdoc, SchematicCounts, SchematicImport};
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

/// Reads a `.PcbLib` held in memory into a board of the design model that holds its footprints and
/// no part. `name` is the name of the board.
pub fn read_pcblib(bytes: &[u8], name: &str, limits: &Limits) -> Result<Import, AltiumError> {
    let library = pcblib::read(bytes, limits)?;
    to_board::library_to_board(&library, name, limits)
}

/// The extensions of the other files of Altium Designer, which are not boards.
const OTHER_FILES: [&str; 5] = ["pcblib", "intlib", "schdoc", "schlib", "prjpcb"];

/// The bytes of a file and the name it gives, the size checked against
/// [`Limits::max_file_bytes`] before it is read.
fn load(path: &Path, limits: &Limits) -> Result<(Vec<u8>, String), AltiumError> {
    let shown = path.display();
    let unusable =
        |why: String| AltiumError::new(codes::OPTION_UNUSABLE, format!("{shown}: {why}"));
    let meta = std::fs::metadata(path).map_err(|e| unusable(e.to_string()))?;
    if !meta.is_file() {
        return Err(unusable("is not a file".to_owned()));
    }
    if meta.len() > u64::try_from(limits.max_file_bytes).unwrap_or(u64::MAX) {
        return Err(AltiumError::new(
            codes::TOO_LARGE,
            format!(
                "{shown} is {} bytes, the limit max_file_bytes is {}",
                meta.len(),
                limits.max_file_bytes
            ),
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| unusable(e.to_string()))?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok((bytes, name))
}

/// Reads a `.PcbLib` from a path, like [`read_pcblib`]; the board takes the name of the file.
pub fn read_pcblib_file(path: &Path, limits: &Limits) -> Result<Import, AltiumError> {
    let (bytes, name) = load(path, limits)?;
    read_pcblib(&bytes, &name, limits)
}

/// Reads the footprints of a `.PcbLib` from a path with everything they draw.
pub fn read_pcblib_library(path: &Path, limits: &Limits) -> Result<pcblib::PcbLib, AltiumError> {
    let (bytes, _) = load(path, limits)?;
    pcblib::read(&bytes, limits)
}

/// Reads the symbols of a `.SchLib` from a path.
pub fn read_schlib_library(path: &Path, limits: &Limits) -> Result<schlib::SchLib, AltiumError> {
    let (bytes, _) = load(path, limits)?;
    schlib::read(&bytes, limits)
}

/// Reads a `.SchDoc` from a path, like [`read_schdoc`]; the schematic takes the name of the file.
pub fn read_schdoc_file(path: &Path, limits: &Limits) -> Result<SchematicImport, AltiumError> {
    let (bytes, name) = load(path, limits)?;
    read_schdoc(&bytes, &name, limits)
}

/// Reads a `.PcbDoc` from a path into a board of the design model; the board takes the name of
/// the file. The size of the file is checked against [`Limits::max_file_bytes`] before it is read,
/// and a library, a schematic or a project is refused by its name.
pub fn read_pcbdoc_file(path: &Path, limits: &Limits) -> Result<Import, AltiumError> {
    let shown = path.display();
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if OTHER_FILES.contains(&extension.as_str()) {
        return Err(AltiumError::new(
            codes::NOT_PCBDOC,
            format!("{shown}: a board is read from a board document (.PcbDoc), not from a library, a schematic or a project"),
        ));
    }
    let (bytes, name) = load(path, limits)?;
    read_pcbdoc(&bytes, &name, limits)
}

impl Import {
    /// How many objects of the file were left out or carried in another form, all findings
    /// together.
    pub fn finding_count(&self) -> usize {
        self.findings.iter().map(|f| f.count).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_files_of_the_program_are_refused_by_their_name() {
        for name in ["a.PcbLib", "a.INTLIB", "b.SchDoc", "b.schlib", "c.PrjPcb"] {
            let e = read_pcbdoc_file(Path::new(name), &Limits::default()).unwrap_err();
            assert_eq!(e.code, codes::NOT_PCBDOC, "{name}");
        }
    }

    #[test]
    fn a_file_that_is_not_there_is_refused_with_its_code() {
        let missing = Path::new("this-folder-does-not-exist").join("board.PcbDoc");
        let e = read_pcbdoc_file(&missing, &Limits::default()).unwrap_err();
        assert_eq!(e.code, codes::OPTION_UNUSABLE);
        let e = read_pcbdoc_file(Path::new("."), &Limits::default()).unwrap_err();
        assert_eq!(e.code, codes::OPTION_UNUSABLE);
    }

    #[test]
    fn the_findings_are_counted_all_together() {
        let finding = |count| Finding {
            code: codes::LEFT_OUT,
            what: "x",
            count,
        };
        let import = Import {
            board: eh3d_phoenix_board::Board::default(),
            findings: vec![finding(2), finding(5)],
            counts: Counts::default(),
        };
        assert_eq!(import.finding_count(), 7);
    }
}
