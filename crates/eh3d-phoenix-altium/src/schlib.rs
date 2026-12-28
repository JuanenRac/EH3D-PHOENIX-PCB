// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/schlib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! A symbol library (`.SchLib`, binary) as the symbols, pins and footprint names it holds.
//!
//! The file is a compound file with a storage for each symbol, whose stream `Data` is a list of
//! records. Most are text records as in a schematic sheet (`RECORD=1` the symbol, `13` a line, `14`
//! a rectangle, `45` the name of a footprint...). The pins are binary records (the top byte of the
//! length is not zero) with fixed fields and short strings; a pin written as a text record
//! (`RECORD=2`) is read too. Lengths are whole units of 10 mil. The layout was worked out from a
//! file written by the program; no code of another reader was used.

use std::collections::BTreeMap;

use crate::cfb::CompoundFile;
use crate::codes::{AltiumError, BAD_RECORD, NOT_PCBDOC, TOO_LARGE};
use crate::libnote::LibNote;
use crate::records::{latin1, u16_at, u32_at, Properties};
use crate::schdoc::length;
use crate::Limits;

/// Nanometres of one unit of length of the file (10 mil).
pub const UNIT: i64 = 254_000;

/// A place, in nanometres.
pub type At = (i64, i64);

/// A pin.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SchPin {
    /// The part of the package it is of (1 for the first); 0 or less for all of them.
    pub part: i64,
    /// The view of the symbol it is of; 0 is the normal one.
    pub view: i64,
    /// Its name.
    pub name: String,
    /// Its number, which is the pad of the footprint.
    pub number: String,
    /// The end at the body of the symbol.
    pub body: At,
    /// From the body to the connection point.
    pub length: i64,
    /// The way from the body to the connection point: 0 right, 1 up, 2 left, 3 down.
    pub orientation: u8,
    /// 0 input, 1 in/out, 2 output, 3 open collector, 4 passive, 5 three state, 6 open emitter,
    /// 7 power.
    pub electrical: u8,
    /// It has the circle of an inverted pin.
    pub dot: bool,
    /// It has the mark of a clock.
    pub clock: bool,
    /// Its name is shown.
    pub show_name: bool,
    /// Its number is shown.
    pub show_number: bool,
    /// It is hidden.
    pub hidden: bool,
}

impl SchPin {
    /// The point where a wire connects.
    pub fn connection(&self) -> At {
        let (dx, dy) = match self.orientation & 3 {
            0 => (1, 0),
            1 => (0, 1),
            2 => (-1, 0),
            _ => (0, -1),
        };
        (
            self.body.0 + dx * self.length,
            self.body.1 + dy * self.length,
        )
    }
}

/// What a symbol draws.
#[derive(Debug, Clone, PartialEq)]
pub enum SchShape {
    /// A straight line.
    Line {
        /// One end.
        from: At,
        /// The other end.
        to: At,
        /// The width of the file: 0 smallest to 3 large.
        width: i64,
    },
    /// A rectangle.
    Rect {
        /// One corner.
        a: At,
        /// The opposite corner.
        b: At,
        /// The width of the file.
        width: i64,
        /// It hides what is behind it.
        filled: bool,
        /// Its corners are round.
        rounded: bool,
    },
    /// Points joined by lines.
    Path {
        /// The points.
        points: Vec<At>,
        /// The last is joined to the first.
        closed: bool,
        /// The width of the file.
        width: i64,
        /// It is filled.
        filled: bool,
    },
    /// An arc drawn counter-clockwise; a whole turn is a circle.
    Arc {
        /// The centre.
        center: At,
        /// The radius.
        radius: i64,
        /// Where it starts, in degrees.
        start: f64,
        /// Where it ends.
        end: f64,
        /// The width of the file.
        width: i64,
    },
    /// A text.
    Text {
        /// Its anchor.
        at: At,
        /// What it says.
        text: String,
        /// The turn in quarters.
        turns: i64,
        /// It is aligned or mirrored in a way that is not kept.
        aligned: bool,
    },
}

/// A shape and the part and view it is of.
#[derive(Debug, Clone, PartialEq)]
pub struct SchDrawing {
    /// The part of the package (1 for the first); 0 or less for all of them.
    pub part: i64,
    /// The view of the symbol; 0 is the normal one.
    pub view: i64,
    /// The shape.
    pub shape: SchShape,
}

/// A footprint a symbol names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SchFootprint {
    /// Its name in the footprint library.
    pub name: String,
    /// The pads of a pin number, when the file says they are not the same number.
    pub map: BTreeMap<String, Vec<String>>,
}

/// One symbol.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SchSymbol {
    /// Its name.
    pub name: String,
    /// Its description.
    pub description: String,
    /// The designator it gives, such as `U?`.
    pub designator: String,
    /// Its comment, usually the value.
    pub comment: String,
    /// How many parts the package has.
    pub parts: i64,
    /// The pins.
    pub pins: Vec<SchPin>,
    /// The drawing.
    pub drawing: Vec<SchDrawing>,
    /// The footprints it names, the current one first.
    pub footprints: Vec<SchFootprint>,
}

/// A library as the file says it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SchLib {
    /// The symbols, by the order of their storages.
    pub symbols: Vec<SchSymbol>,
    /// What is not read, by its kind.
    pub not_read: Vec<(LibNote, usize)>,
}

fn bad(why: &str) -> AltiumError {
    AltiumError::new(BAD_RECORD, why)
}

/// The fields of a binary pin record, read one after the other.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], AltiumError> {
        let end = self.at.checked_add(n).ok_or_else(|| bad("a pin is cut"))?;
        let slice = self
            .bytes
            .get(self.at..end)
            .ok_or_else(|| bad("a pin is shorter than its fields"))?;
        self.at = end;
        Ok(slice)
    }

    fn byte(&mut self) -> Result<u8, AltiumError> {
        Ok(self.take(1)?[0])
    }

    fn int16(&mut self) -> Result<i64, AltiumError> {
        let value = u16_at(self.take(2)?, 0).ok_or_else(|| bad("a pin is cut"))?;
        Ok(i64::from(i16::from_le_bytes(value.to_le_bytes())))
    }

    fn string(&mut self) -> Result<String, AltiumError> {
        let n = usize::from(self.byte()?);
        Ok(latin1(self.take(n)?))
    }
}

/// A pin of a binary record, `None` when the record is of another kind.
fn binary_pin(body: &[u8]) -> Result<Option<SchPin>, AltiumError> {
    if u32_at(body, 0) != Some(2) {
        return Ok(None);
    }
    let mut c = Cursor { bytes: body, at: 5 };
    let part = c.int16()?;
    let view = i64::from(c.byte()?);
    let inner_edge = c.byte()?;
    let outer_edge = c.byte()?;
    let _inside = c.byte()?;
    let _outside = c.byte()?;
    let _description = c.string()?;
    let _formal_type = c.byte()?;
    let electrical = c.byte()?;
    let flags = c.byte()?;
    let long = c.int16()? * UNIT;
    let x = c.int16()? * UNIT;
    let y = c.int16()? * UNIT;
    let _colour = c.take(4)?;
    let name = c.string()?;
    let number = c.string()?;
    Ok(Some(SchPin {
        part,
        view,
        name: name.trim().to_owned(),
        number: number.trim().to_owned(),
        body: (x, y),
        length: long,
        orientation: flags & 3,
        electrical,
        dot: outer_edge == 1,
        clock: inner_edge == 3,
        show_name: flags & 8 != 0,
        show_number: flags & 16 != 0,
        hidden: flags & 4 != 0,
    }))
}

fn location(record: &Properties, x: &str, y: &str) -> Result<At, AltiumError> {
    Ok((length(record, x)?, length(record, y)?))
}

fn text(record: &Properties, key: &str) -> String {
    record.get(key).unwrap_or_default().trim().to_owned()
}

fn text_pin(record: &Properties) -> Result<SchPin, AltiumError> {
    let flags = record.integer("PINCONGLOMERATE").unwrap_or(0);
    Ok(SchPin {
        part: record.integer("OWNERPARTID").unwrap_or(0),
        view: record.integer("OWNERPARTDISPLAYMODE").unwrap_or(0),
        name: text(record, "NAME"),
        number: text(record, "DESIGNATOR"),
        body: location(record, "LOCATION.X", "LOCATION.Y")?,
        length: length(record, "PINLENGTH")?,
        orientation: (flags & 3) as u8,
        electrical: record
            .integer("ELECTRICAL")
            .and_then(|v| u8::try_from(v).ok())
            .unwrap_or(0),
        dot: record.integer("SYMBOL_OUTEREDGE") == Some(1),
        clock: record.integer("SYMBOL_INNEREDGE") == Some(3),
        show_name: flags & 8 != 0,
        show_number: flags & 16 != 0,
        hidden: flags & 4 != 0,
    })
}

/// The points `X1`, `Y1`... of a record of a line of several points.
fn points(record: &Properties, budget: &mut usize) -> Result<Vec<At>, AltiumError> {
    let count = record
        .integer("LOCATIONCOUNT")
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    *budget = budget
        .checked_sub(count)
        .ok_or_else(|| AltiumError::new(TOO_LARGE, "more points than max_points"))?;
    let mut out = Vec::with_capacity(count);
    for i in 1..=count {
        let (x, y) = (format!("X{i}"), format!("Y{i}"));
        out.push(location(record, &x, &y)?);
    }
    Ok(out)
}

/// The shape of a text record; `None` for a record that is not a drawing.
fn shape(record: &Properties, budget: &mut usize) -> Result<Option<SchShape>, AltiumError> {
    let width = record.integer("LINEWIDTH").unwrap_or(0);
    let filled = record.is_true("ISSOLID") && !record.is_true("TRANSPARENT");
    let first = || location(record, "LOCATION.X", "LOCATION.Y");
    let corner = || location(record, "CORNER.X", "CORNER.Y");
    let angle = |key: &str, default: f64| record.number(key).unwrap_or(default);
    Ok(Some(match record.integer("RECORD") {
        Some(4) => SchShape::Text {
            at: first()?,
            text: text(record, "TEXT"),
            turns: record.integer("ORIENTATION").unwrap_or(0).rem_euclid(4),
            aligned: record.integer("JUSTIFICATION").unwrap_or(0) != 0
                || record.is_true("ISMIRRORED"),
        },
        Some(13) => SchShape::Line {
            from: first()?,
            to: corner()?,
            width,
        },
        Some(n @ (10 | 14)) => SchShape::Rect {
            a: first()?,
            b: corner()?,
            width,
            filled,
            rounded: n == 10,
        },
        Some(n @ (6 | 7)) => SchShape::Path {
            points: points(record, budget)?,
            closed: n == 7,
            width,
            filled: n == 7 && record.is_true("ISSOLID") && !record.is_true("TRANSPARENT"),
        },
        Some(n @ (8 | 11 | 12)) => {
            let radius = length(record, "RADIUS")?;
            let second = match record.get("SECONDARYRADIUS") {
                Some(_) => length(record, "SECONDARYRADIUS")?,
                None => radius,
            };
            if n != 12 && second != radius {
                return Ok(None);
            }
            let (start, end) = if n == 8 {
                (0.0, 360.0)
            } else {
                (angle("STARTANGLE", 0.0), angle("ENDANGLE", 360.0))
            };
            SchShape::Arc {
                center: first()?,
                radius,
                start,
                end,
                width,
            }
        }
        _ => return Ok(None),
    }))
}

/// The record kinds that draw something or that are not converted.
const DRAWN: [i64; 9] = [3, 5, 8, 9, 11, 28, 30, 209, 226];

struct Notes(BTreeMap<LibNote, usize>);

impl Notes {
    fn add(&mut self, note: LibNote) {
        *self.0.entry(note).or_insert(0) += 1;
    }
}

/// One record of the stream of a symbol.
enum Record<'a> {
    Text(Properties),
    Binary(&'a [u8]),
}

fn records(stream: &[u8], most: usize) -> Result<Vec<Record<'_>>, AltiumError> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < stream.len() {
        let word = u32_at(stream, at).ok_or_else(|| bad("a record has no whole length"))?;
        let from = at + 4;
        let size = (word & 0x00FF_FFFF) as usize;
        let body = from
            .checked_add(size)
            .and_then(|to| stream.get(from..to))
            .ok_or_else(|| bad("a record is longer than its stream"))?;
        if out.len() >= most {
            return Err(AltiumError::new(TOO_LARGE, "more records than max_objects"));
        }
        out.push(if word >> 24 == 0 {
            Record::Text(Properties::parse(body))
        } else {
            Record::Binary(body)
        });
        at = from + size;
    }
    Ok(out)
}

fn symbol(
    list: &[Record<'_>],
    budget: &mut usize,
    notes: &mut Notes,
) -> Result<SchSymbol, AltiumError> {
    let mut out = SchSymbol {
        parts: 1,
        ..SchSymbol::default()
    };
    // the footprint records and the pin to pad records name their owner by its place
    let mut footprint_of: BTreeMap<usize, usize> = BTreeMap::new();
    let mut list_of: BTreeMap<usize, usize> = BTreeMap::new();
    let owner_of = |record: &Properties| {
        record
            .integer("OWNERINDEX")
            .and_then(|n| usize::try_from(n).ok())
    };
    let mut current: Vec<bool> = Vec::new();
    for (index, record) in list.iter().enumerate() {
        let record = match record {
            Record::Binary(body) => {
                match binary_pin(body)? {
                    Some(pin) => out.pins.push(pin),
                    None => notes.add(LibNote::Unreadable),
                }
                continue;
            }
            Record::Text(record) => record,
        };
        let part = record.integer("OWNERPARTID").unwrap_or(0);
        let view = record.integer("OWNERPARTDISPLAYMODE").unwrap_or(0);
        match record.integer("RECORD") {
            Some(1) => {
                out.name = text(record, "LIBREFERENCE");
                out.description = text(record, "COMPONENTDESCRIPTION");
                // the count of the file is one more than the parts
                out.parts = (record.integer("PARTCOUNT").unwrap_or(2) - 1).clamp(1, 256);
            }
            Some(2) => out.pins.push(text_pin(record)?),
            Some(34) => out.designator = text(record, "TEXT"),
            Some(41) => {
                if text(record, "NAME").eq_ignore_ascii_case("Comment") {
                    out.comment = text(record, "TEXT");
                }
            }
            Some(45) => {
                if text(record, "MODELTYPE").eq_ignore_ascii_case("PCBLIB") {
                    footprint_of.insert(index, out.footprints.len());
                    current.push(record.is_true("ISCURRENT"));
                    out.footprints.push(SchFootprint {
                        name: text(record, "MODELNAME"),
                        map: BTreeMap::new(),
                    });
                }
            }
            Some(46) => {
                if let Some(at) = owner_of(record).and_then(|o| footprint_of.get(&o)) {
                    list_of.insert(index, *at);
                }
            }
            Some(47) => {
                let footprint = owner_of(record)
                    .and_then(|o| list_of.get(&o).or_else(|| footprint_of.get(&o)))
                    .and_then(|at| out.footprints.get_mut(*at));
                let pin = text(record, "DESINTF");
                let pads: Vec<String> = (0..record.integer("DESIMPCOUNT").unwrap_or(0).min(64))
                    .map(|i| text(record, &format!("DESIMP{i}")))
                    .filter(|p| !p.is_empty())
                    .collect();
                if let Some(footprint) = footprint {
                    if !pin.is_empty() && !pads.is_empty() {
                        footprint.map.insert(pin, pads);
                    }
                }
            }
            Some(n) => {
                if let Some(shape) = shape(record, budget)? {
                    out.drawing.push(SchDrawing { part, view, shape });
                } else if DRAWN.contains(&n) {
                    notes.add(LibNote::SymbolDrawing);
                }
            }
            None => {}
        }
    }
    // the current footprint first, the others in the order of the file
    if let Some(at) = current.iter().position(|c| *c) {
        out.footprints[..=at].rotate_right(1);
    }
    Ok(out)
}

/// Reads a `.SchLib` held in memory.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<SchLib, AltiumError> {
    let file = CompoundFile::open(bytes, limits)?;
    let not_a_library =
        || AltiumError::new(NOT_PCBDOC, "it is not a binary symbol library (.SchLib)");
    let header = file.read("FileHeader")?.ok_or_else(not_a_library)?;
    let head = u32_at(&header, 0)
        .and_then(|word| header.get(4..4 + (word & 0x00FF_FFFF) as usize))
        .map(Properties::parse)
        .ok_or_else(not_a_library)?;
    if !head
        .get("HEADER")
        .is_some_and(|h| h.contains("Schematic Library"))
    {
        return Err(not_a_library());
    }
    let storages: Vec<String> = file
        .paths()
        .filter_map(|p| p.strip_suffix("/Data"))
        .filter(|s| !s.contains('/'))
        .map(str::to_owned)
        .collect();
    let mut notes = Notes(BTreeMap::new());
    let mut budget = limits.max_points;
    let mut objects = limits.max_objects;
    let mut out = SchLib::default();
    for storage in storages {
        let stream = file.read(&format!("{storage}/Data"))?.unwrap_or_default();
        let list = records(&stream, objects)?;
        objects -= list.len();
        let mut found = symbol(&list, &mut budget, &mut notes)?;
        if found.name.is_empty() {
            found.name = storage.clone();
        }
        if file.has(&format!("{storage}/PinFrac")) {
            notes.add(LibNote::PinFraction);
        }
        out.symbols.push(found);
    }
    out.not_read = notes.0.into_iter().collect();
    Ok(out)
}
