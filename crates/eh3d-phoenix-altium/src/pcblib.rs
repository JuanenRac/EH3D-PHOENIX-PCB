// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/pcblib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! A footprint library (`.PcbLib`, binary) as footprints of the design model.
//!
//! The file is a compound file with a storage for each footprint. Its stream `Data` starts with a
//! block that holds the name of the footprint and goes on with binary records of the same shape as
//! the ones of a board, each started by the byte of its kind. The model keeps the pads of a
//! footprint; everything else of it is counted as left out. The layout was worked out from files
//! written by the program; no code of another reader was used.

use crate::cfb::CompoundFile;
use crate::codes::{AltiumError, BAD_RECORD, NOT_PCBDOC, TOO_LARGE};
use crate::pcb::{
    arc_of, fill_of, footprint_region, pad_of, text_of, track_of, via_of, PcbArc, PcbFill, PcbPad,
    PcbRegion, PcbText, PcbTrack, PcbVia,
};
use crate::records::{short_string, u32_at, Properties};
use crate::Limits;

/// One footprint of a library.
#[derive(Debug, Clone, PartialEq)]
pub struct LibFootprint {
    /// Its name.
    pub name: String,
    /// Its pads, placed about the origin of the footprint.
    pub pads: Vec<PcbPad>,
    /// Its description, empty when it has none.
    pub description: String,
    /// What it draws besides the pads. The board of the design model does not take it; a
    /// converter of libraries does.
    pub drawing: FootprintDrawing,
}

/// The objects of a footprint that are not pads.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FootprintDrawing {
    /// The lines.
    pub tracks: Vec<PcbTrack>,
    /// The arcs and circles.
    pub arcs: Vec<PcbArc>,
    /// The solid rectangles.
    pub fills: Vec<PcbFill>,
    /// The solid areas.
    pub regions: Vec<PcbRegion>,
    /// The texts.
    pub texts: Vec<PcbText>,
    /// The vias.
    pub vias: Vec<PcbVia>,
    /// The 3D bodies, which are not read.
    pub bodies: usize,
    /// Objects whose record could not be read.
    pub unreadable: usize,
}

impl FootprintDrawing {
    fn add(&mut self, kind: u8, record: &[&[u8]], points: &mut usize) {
        let Some(first) = record.first() else {
            self.unreadable += 1;
            return;
        };
        let read = match kind {
            1 => arc_of(first).map(|v| self.arcs.push(v)),
            3 => via_of(first).map(|v| self.vias.push(v)),
            4 => track_of(first).map(|v| self.tracks.push(v)),
            5 => text_of(record).map(|v| self.texts.push(v)),
            6 => fill_of(first).map(|v| self.fills.push(v)),
            11 => footprint_region(first, points).map(|v| self.regions.push(v)),
            _ => {
                self.bodies += 1;
                Ok(())
            }
        };
        if read.is_err() {
            self.unreadable += 1;
        }
    }
}

/// A library as the file says it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PcbLib {
    /// The footprints, by the order of their storages.
    pub footprints: Vec<LibFootprint>,
    /// Objects that are not read at all, by what they are.
    pub not_read: Vec<(&'static str, usize)>,
}

/// The kind byte of a record, how many blocks it has and what it is when it is left out.
const KINDS: [(u8, usize, &str); 8] = [
    (1, 1, "an arc of a footprint"),
    (2, 6, "a pad"),
    (3, 1, "a via of a footprint"),
    (4, 1, "a line of a footprint"),
    (5, 2, "a text of a footprint"),
    (6, 1, "a solid rectangle of a footprint"),
    (11, 1, "a solid area of a footprint"),
    (12, 1, "a 3D body of a footprint"),
];

fn cut(why: &str) -> AltiumError {
    AltiumError::new(BAD_RECORD, why)
}

/// The block at `at` and where the next thing starts.
fn block(data: &[u8], at: usize) -> Result<(&[u8], usize), AltiumError> {
    let length = u32_at(data, at).ok_or_else(|| cut("a block has no whole length"))? as usize;
    let from = at + 4;
    let to = from
        .checked_add(length)
        .filter(|to| *to <= data.len())
        .ok_or_else(|| cut("a block is longer than its stream"))?;
    Ok((&data[from..to], to))
}

/// The footprint of the stream `Data` of a storage; the records that are not pads are counted in
/// `left`, by their place in [`KINDS`].
fn footprint(
    data: &[u8],
    objects: &mut usize,
    points: &mut usize,
    left: &mut [usize; KINDS.len()],
) -> Result<LibFootprint, AltiumError> {
    let (name, mut at) = block(data, 0)?;
    let mut out = LibFootprint {
        name: short_string(name),
        pads: Vec::new(),
        description: String::new(),
        drawing: FootprintDrawing::default(),
    };
    while at < data.len() {
        let kind = data[at];
        let found = KINDS
            .iter()
            .position(|k| k.0 == kind)
            .ok_or_else(|| cut("a footprint holds a record of a kind that is not known"))?;
        at += 1;
        let mut record = Vec::with_capacity(KINDS[found].1);
        for _ in 0..KINDS[found].1 {
            let (bytes, next) = block(data, at)?;
            record.push(bytes);
            at = next;
        }
        *objects = objects
            .checked_sub(1)
            .ok_or_else(|| AltiumError::new(TOO_LARGE, "more objects than max_objects"))?;
        if kind == 2 {
            out.pads.push(pad_of(&record)?);
        } else {
            left[found] += 1;
            out.drawing.add(kind, &record, points);
        }
    }
    Ok(out)
}

/// Reads a `.PcbLib` held in memory.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<PcbLib, AltiumError> {
    let file = CompoundFile::open(bytes, limits)?;
    let header = file.read("FileHeader")?.unwrap_or_default();
    let binary_library = header
        .windows(b"Binary Library File".len())
        .any(|w| w == b"Binary Library File");
    if !binary_library || !file.has("Library/Data") {
        return Err(AltiumError::new(
            NOT_PCBDOC,
            "it is not a binary footprint library (.PcbLib)",
        ));
    }
    // a footprint is a storage of its own with the streams Data and Parameters
    let storages: Vec<String> = file
        .paths()
        .filter_map(|p| p.strip_suffix("/Parameters"))
        .filter(|s| !s.contains('/') && *s != "Library")
        .map(str::to_owned)
        .collect();
    let mut objects = limits.max_objects;
    let mut points = limits.max_points;
    let mut left = [0usize; KINDS.len()];
    let mut out = PcbLib::default();
    for storage in storages {
        let Some(data) = file.read(&format!("{storage}/Data"))? else {
            return Err(cut("a footprint has no stream Data"));
        };
        let mut found = footprint(&data, &mut objects, &mut points, &mut left)?;
        if let Some(parameters) = file.read(&format!("{storage}/Parameters"))? {
            let body = parameters.get(4..).unwrap_or_default();
            found.description = Properties::parse(body)
                .get("DESCRIPTION")
                .unwrap_or_default()
                .trim()
                .to_owned();
        }
        out.footprints.push(found);
    }
    for (kind, count) in KINDS.iter().zip(left) {
        if count > 0 {
            out.not_read.push((kind.2, count));
        }
    }
    Ok(out)
}
