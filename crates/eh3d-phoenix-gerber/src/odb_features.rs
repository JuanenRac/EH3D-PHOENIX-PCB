// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_features.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader of the features of a layer of an ODB++ job (`steps/<step>/layers/<layer>/features`)
//! and of the profile of a step (`steps/<step>/profile`, which is written the same way).
//!
//! A features file is text: a header (`UNITS=INCH` or `UNITS=MM`, `ID=`, the table of symbols
//! `$<n> <name>`, the names and texts of attributes `@<n>` and `&<n>`) and then one record on each
//! line: a line `L`, a pad `P`, an arc `A`, a text `T` and a surface `S ... SE` with its contours
//! (`OB`, `OS`, `OC`, `OE`). Everything after a `;` is the attributes of the record and is skipped.
//!
//! The coordinates are read as integer nanometres. The sizes of the standard symbols (`r<d>`,
//! `s<d>`, `rect<w>x<h>`, `oval<w>x<h>`, `di<w>x<h>`, `donut_r<od>x<id>`) are in mils when the
//! units are inch and in microns when they are millimetres. A symbol of another name (a user
//! symbol, a thermal, a hexagon) is kept by its name as [`OdbSymbolShape::Other`].
//!
//! A pad may name its symbol as `-1 <symbol> <resize>`: the symbol enlarged or shrunk by that
//! many mils or microns. It becomes a symbol of its own in the table, with the new sizes.
//!
//! The reader is strict: it refuses with `PHOENIX-GBR-020` and the line a record that it does not
//! know (a barcode `B` too), a record with too few fields, a number that is not one, a polarity,
//! an orientation or a flag that is not in its list, a symbol that the header does not define, a
//! record inside a surface that is not a part of it, a contour that is not closed, a surface that
//! is not closed or has no contour, and a file whose units are not declared and not given by the
//! caller. A file over the limits is `PHOENIX-GBR-002` or `PHOENIX-GBR-003`. Text in another
//! coding than UTF-8, compressed files and archives are refused before the first line.

use std::collections::BTreeSet;

use crate::codes::{GbrError, INPUT_TOO_LARGE, LIMIT_EXCEEDED, ODB_UNSUPPORTED};
use crate::odb_text::decode_text;
use crate::units::decimal_to_nm;

/// The units of the coordinates of a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OdbUnits {
    /// Inches (the sizes of the symbols are in mils).
    Inch,
    /// Millimetres (the sizes of the symbols are in microns).
    Mm,
}

impl OdbUnits {
    /// The units of a word of the file (in any case), if it is known.
    pub fn from_word(word: &str) -> Option<OdbUnits> {
        match word.trim().to_ascii_uppercase().as_str() {
            "INCH" | "INCHES" | "ENGLISH" => Some(OdbUnits::Inch),
            "MM" | "METRIC" => Some(OdbUnits::Mm),
            _ => None,
        }
    }

    /// How many nanometres one unit of a coordinate is.
    pub fn coordinate_nm(self) -> i64 {
        match self {
            OdbUnits::Inch => 25_400_000,
            OdbUnits::Mm => 1_000_000,
        }
    }

    /// How many nanometres one unit of the size of a symbol (a mil or a micron) is.
    pub fn size_nm(self) -> i64 {
        match self {
            OdbUnits::Inch => 25_400,
            OdbUnits::Mm => 1_000,
        }
    }
}

/// The limits of the reader of the features.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OdbFeatureLimits {
    /// The most bytes of the file.
    pub max_bytes: usize,
    /// The most lines of the file.
    pub max_lines: usize,
    /// The most characters of a line.
    pub max_line_chars: usize,
    /// The most records (lines, pads, arcs, texts and surfaces).
    pub max_records: usize,
    /// The most symbols.
    pub max_symbols: usize,
    /// The most points of the contours of all the surfaces.
    pub max_points: usize,
}

impl Default for OdbFeatureLimits {
    fn default() -> OdbFeatureLimits {
        OdbFeatureLimits {
            max_bytes: 128 << 20,
            max_lines: 4_000_000,
            max_line_chars: 4096,
            max_records: 2_000_000,
            max_symbols: 65_536,
            max_points: 4_000_000,
        }
    }
}

/// A point, in nanometres.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OdbPoint {
    /// The horizontal place.
    pub x: i64,
    /// The vertical place.
    pub y: i64,
}

/// The shape of a symbol, with its sizes in nanometres.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OdbSymbolShape {
    /// A circle of a diameter (`r<d>`).
    Round {
        /// The diameter.
        diameter: i64,
    },
    /// A square (`s<d>`).
    Square {
        /// The side.
        side: i64,
    },
    /// A rectangle (`rect<w>x<h>`, with or without corner words after the sizes).
    Rect {
        /// The width.
        width: i64,
        /// The height.
        height: i64,
        /// The radius of its four corners when all four are round (`xr<r>`), 0 otherwise.
        radius: i64,
    },
    /// An oval (`oval<w>x<h>`).
    Oval {
        /// The width.
        width: i64,
        /// The height.
        height: i64,
    },
    /// A diamond (`di<w>x<h>`).
    Diamond {
        /// The width.
        width: i64,
        /// The height.
        height: i64,
    },
    /// A round ring (`donut_r<od>x<id>`).
    Donut {
        /// The outer diameter.
        outer: i64,
        /// The inner diameter.
        inner: i64,
    },
    /// Any other symbol, kept by its name as it was written.
    Other(String),
}

/// A symbol of the table of the header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbSymbol {
    /// The number the records use.
    pub index: u32,
    /// The name as it was written.
    pub name: String,
    /// The shape told from the name.
    pub shape: OdbSymbolShape,
}

/// A segment of a contour of a surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OdbSegment {
    /// A straight segment to a point.
    Line {
        /// The end.
        to: OdbPoint,
    },
    /// An arc to a point about a centre.
    Arc {
        /// The end.
        to: OdbPoint,
        /// The centre.
        center: OdbPoint,
        /// True when it turns clockwise.
        clockwise: bool,
    },
}

/// A contour of a surface: an island (filled) or a hole (empty).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbContour {
    /// True for an island, false for a hole.
    pub island: bool,
    /// The first point.
    pub start: OdbPoint,
    /// The segments, in order.
    pub segments: Vec<OdbSegment>,
}

/// A record of the features.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OdbFeature {
    /// A line drawn with a symbol.
    Line {
        /// The start.
        start: OdbPoint,
        /// The end.
        end: OdbPoint,
        /// The number of the symbol.
        symbol: u32,
        /// True for a positive record.
        positive: bool,
    },
    /// A symbol put at a point.
    Pad {
        /// The place.
        at: OdbPoint,
        /// The number of the symbol.
        symbol: u32,
        /// True for a positive record.
        positive: bool,
        /// The turn, in thousandths of a degree, from 0 up to 360000.
        rotation_millideg: i64,
        /// True when the symbol is mirrored.
        mirrored: bool,
    },
    /// An arc drawn with a symbol.
    Arc {
        /// The start.
        start: OdbPoint,
        /// The end.
        end: OdbPoint,
        /// The centre.
        center: OdbPoint,
        /// The number of the symbol.
        symbol: u32,
        /// True for a positive record.
        positive: bool,
        /// True when it turns clockwise.
        clockwise: bool,
    },
    /// A text.
    Text {
        /// The place.
        at: OdbPoint,
        /// The name of the font.
        font: String,
        /// True for a positive record.
        positive: bool,
        /// The code of the orientation as written.
        orient: u32,
        /// The width of a character.
        width: i64,
        /// The height of a character.
        height: i64,
        /// The text.
        text: String,
    },
    /// A filled area made of contours.
    Surface {
        /// True for a positive record.
        positive: bool,
        /// The contours, in order.
        contours: Vec<OdbContour>,
    },
}

/// A round hole: a positive pad with a round symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OdbHole {
    /// The centre.
    pub at: OdbPoint,
    /// The diameter.
    pub diameter: i64,
}

/// A slot: a positive line drawn with a round symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OdbSlot {
    /// One end.
    pub start: OdbPoint,
    /// The other end.
    pub end: OdbPoint,
    /// The width.
    pub width: i64,
}

/// How many records of each kind a file has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OdbFeatureCounts {
    /// Lines.
    pub lines: usize,
    /// Pads.
    pub pads: usize,
    /// Arcs.
    pub arcs: usize,
    /// Texts.
    pub texts: usize,
    /// Surfaces.
    pub surfaces: usize,
}

/// The features of a layer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OdbFeatures {
    /// The units the file declared, or the ones the caller gave when it declared none.
    pub units: Option<OdbUnits>,
    /// The symbols, by increasing number.
    pub symbols: Vec<OdbSymbol>,
    /// The records, in the order of the file.
    pub features: Vec<OdbFeature>,
}

impl OdbFeatures {
    /// The symbol with a number.
    pub fn symbol(&self, index: u32) -> Option<&OdbSymbol> {
        self.symbols
            .binary_search_by_key(&index, |s| s.index)
            .ok()
            .map(|at| &self.symbols[at])
    }

    /// How many records of each kind there are.
    pub fn counts(&self) -> OdbFeatureCounts {
        let mut counts = OdbFeatureCounts::default();
        for feature in &self.features {
            match feature {
                OdbFeature::Line { .. } => counts.lines += 1,
                OdbFeature::Pad { .. } => counts.pads += 1,
                OdbFeature::Arc { .. } => counts.arcs += 1,
                OdbFeature::Text { .. } => counts.texts += 1,
                OdbFeature::Surface { .. } => counts.surfaces += 1,
            }
        }
        counts
    }

    /// The round holes of a drill layer: the positive pads with a round symbol.
    pub fn holes(&self) -> Vec<OdbHole> {
        self.features
            .iter()
            .filter_map(|f| match f {
                OdbFeature::Pad {
                    at,
                    symbol,
                    positive: true,
                    ..
                } => match self.symbol(*symbol).map(|s| &s.shape) {
                    Some(OdbSymbolShape::Round { diameter }) => Some(OdbHole {
                        at: *at,
                        diameter: *diameter,
                    }),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    /// The slots of a drill or route layer: the positive lines with a round symbol.
    pub fn slots(&self) -> Vec<OdbSlot> {
        self.features
            .iter()
            .filter_map(|f| match f {
                OdbFeature::Line {
                    start,
                    end,
                    symbol,
                    positive: true,
                } => match self.symbol(*symbol).map(|s| &s.shape) {
                    Some(OdbSymbolShape::Round { diameter }) => Some(OdbSlot {
                        start: *start,
                        end: *end,
                        width: *diameter,
                    }),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    /// The contours of the first surface: for a profile, the outline of the step (an island) and
    /// its cutouts (holes).
    pub fn outline(&self) -> Option<&[OdbContour]> {
        self.features.iter().find_map(|f| match f {
            OdbFeature::Surface { contours, .. } => Some(contours.as_slice()),
            _ => None,
        })
    }
}

pub(crate) fn refuse(line: usize, what: impl Into<String>) -> GbrError {
    GbrError::at(ODB_UNSUPPORTED, line, what)
}

fn limit(line: usize, what: impl Into<String>) -> GbrError {
    GbrError::at(LIMIT_EXCEEDED, line, what)
}

/// A record without its attributes: what follows the first `;` that is not inside a quoted text.
/// A line whose quotes do not close is cut at its first `;`.
fn record_body(line: &str) -> &str {
    let mut quoted = false;
    let mut before = ' ';
    for (at, ch) in line.char_indices() {
        // a text opens its quote at the start of a word
        if ch == '\'' && (quoted || before == ' ') {
            quoted = !quoted;
        } else if ch == ';' && !quoted {
            return &line[..at];
        }
        before = ch;
    }
    line.split_once(';').map_or(line, |(body, _)| body)
}

/// A symbol size (a positive number of mils or microns) as nanometres.
fn size_nm(text: &str, unit_nm: i64) -> Option<i64> {
    decimal_to_nm(text, unit_nm).filter(|v| *v > 0)
}

/// The two sizes `<a>x<b>` that start a text, in nanometres.
fn two_sizes(text: &str, unit_nm: i64) -> Option<(i64, i64)> {
    let mut parts = text.split('x');
    let a = size_nm(parts.next()?, unit_nm)?;
    let b = size_nm(parts.next()?, unit_nm)?;
    Some((a, b))
}

/// The corner radius of the text after `rect` (`<w>x<h>xr<r>`, or `<w>x<h>xr<r>x1234` with the
/// corners said): 0 when the corners are square, cut, or not all round.
fn round_corners(text: &str, unit_nm: i64) -> i64 {
    let mut parts = text.split('x').skip(2);
    let radius = parts
        .next()
        .and_then(|p| p.strip_prefix('r'))
        .and_then(|p| size_nm(p, unit_nm));
    match (radius, parts.next()) {
        (Some(r), None | Some("1234")) => r,
        _ => 0,
    }
}

/// The shape of a symbol told from its name; the sizes are in `unit_nm` nanometres each.
pub fn symbol_shape(name: &str, unit_nm: i64) -> OdbSymbolShape {
    let lower = name.to_ascii_lowercase();
    let other = || OdbSymbolShape::Other(name.to_owned());
    if let Some(rest) = lower.strip_prefix("donut_r") {
        return match two_sizes(rest, unit_nm) {
            Some((outer, inner)) if inner < outer => OdbSymbolShape::Donut { outer, inner },
            _ => other(),
        };
    }
    if let Some(rest) = lower.strip_prefix("rect") {
        return two_sizes(rest, unit_nm).map_or_else(other, |(width, height)| {
            OdbSymbolShape::Rect {
                width,
                height,
                radius: round_corners(rest, unit_nm),
            }
        });
    }
    if let Some(rest) = lower.strip_prefix("oval") {
        return two_sizes(rest, unit_nm).map_or_else(other, |(width, height)| {
            OdbSymbolShape::Oval { width, height }
        });
    }
    if let Some(rest) = lower.strip_prefix("di") {
        return two_sizes(rest, unit_nm).map_or_else(other, |(width, height)| {
            OdbSymbolShape::Diamond { width, height }
        });
    }
    if let Some(rest) = lower.strip_prefix('s') {
        if let Some(side) = size_nm(rest, unit_nm) {
            return OdbSymbolShape::Square { side };
        }
    }
    if let Some(rest) = lower.strip_prefix('r') {
        if let Some(diameter) = size_nm(rest, unit_nm) {
            return OdbSymbolShape::Round { diameter };
        }
    }
    other()
}

pub(crate) fn need(tokens: &[&str], min: usize, line: usize) -> Result<(), GbrError> {
    if tokens.len() < min {
        return Err(refuse(
            line,
            format!(
                "the record {} has {} fields, {} are needed",
                tokens[0],
                tokens.len(),
                min
            ),
        ));
    }
    Ok(())
}

pub(crate) fn coord(units: OdbUnits, token: &str, line: usize) -> Result<i64, GbrError> {
    decimal_to_nm(token, units.coordinate_nm())
        .ok_or_else(|| refuse(line, format!("{token} is not a coordinate")))
}

pub(crate) fn point(units: OdbUnits, x: &str, y: &str, line: usize) -> Result<OdbPoint, GbrError> {
    Ok(OdbPoint {
        x: coord(units, x, line)?,
        y: coord(units, y, line)?,
    })
}

fn polarity(token: &str, line: usize) -> Result<bool, GbrError> {
    match token.to_ascii_uppercase().as_str() {
        "P" => Ok(true),
        "N" => Ok(false),
        _ => Err(refuse(line, format!("the polarity {token} is not P or N"))),
    }
}

pub(crate) fn flag(token: &str, yes: char, no: char, line: usize) -> Result<bool, GbrError> {
    let mut chars = token.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.eq_ignore_ascii_case(&yes) => Ok(true),
        (Some(c), None) if c.eq_ignore_ascii_case(&no) => Ok(false),
        _ => Err(refuse(line, format!("{token} is not {yes} or {no}"))),
    }
}

pub(crate) fn whole(token: &str, line: usize) -> Result<u32, GbrError> {
    token
        .parse::<u32>()
        .map_err(|_| refuse(line, format!("{token} is not a whole number")))
}

fn symbol_ref(token: &str, known: &BTreeSet<u32>, line: usize) -> Result<u32, GbrError> {
    let index = whole(token, line)?;
    if known.contains(&index) {
        Ok(index)
    } else {
        Err(refuse(
            line,
            format!("the symbol {index} is not in the table of the header"),
        ))
    }
}

/// A surface that is being read.
struct SurfaceBuilder {
    line: usize,
    positive: bool,
    contours: Vec<OdbContour>,
    open: Option<OdbContour>,
}

fn room(count: usize, limits: &OdbFeatureLimits, line: usize) -> Result<(), GbrError> {
    if count >= limits.max_records {
        return Err(limit(
            line,
            format!("more than {} records", limits.max_records),
        ));
    }
    Ok(())
}

/// A shape with its sizes changed by `by` nanometres; `None` when it has no sizes to change or a
/// size would not stay positive.
fn resize(shape: &OdbSymbolShape, by: i64) -> Option<OdbSymbolShape> {
    let add = |v: i64| v.checked_add(by).filter(|v| *v > 0);
    Some(match *shape {
        OdbSymbolShape::Round { diameter } => OdbSymbolShape::Round {
            diameter: add(diameter)?,
        },
        OdbSymbolShape::Square { side } => OdbSymbolShape::Square { side: add(side)? },
        OdbSymbolShape::Rect {
            width,
            height,
            radius,
        } => OdbSymbolShape::Rect {
            width: add(width)?,
            height: add(height)?,
            // the corners of a resized rectangle stay as far from its sides as they were
            radius: if radius > 0 {
                radius.saturating_add(by / 2).max(0)
            } else {
                0
            },
        },
        OdbSymbolShape::Oval { width, height } => OdbSymbolShape::Oval {
            width: add(width)?,
            height: add(height)?,
        },
        OdbSymbolShape::Diamond { width, height } => OdbSymbolShape::Diamond {
            width: add(width)?,
            height: add(height)?,
        },
        OdbSymbolShape::Donut { outer, inner } => OdbSymbolShape::Donut {
            outer: add(outer)?,
            inner,
        },
        OdbSymbolShape::Other(_) => return None,
    })
}

/// Gives each resized pad a symbol of its own, after those of the table. One whose size cannot be
/// changed gets a symbol with no shape, so that it is never taken for the symbol it came from.
fn add_resized(
    symbols: &mut Vec<OdbSymbol>,
    features: &mut [OdbFeature],
    resized: &[(usize, u32, String)],
    units: Option<OdbUnits>,
) -> Result<(), GbrError> {
    let mut made: std::collections::HashMap<(u32, &str), u32> = Default::default();
    let mut next = symbols.last().map_or(0, |s| s.index.saturating_add(1));
    for (place, base, by) in resized {
        let index = match made.get(&(*base, by.as_str())) {
            Some(index) => *index,
            None => {
                let Some(from) = symbols.iter().find(|s| s.index == *base) else {
                    continue;
                };
                let change = units.and_then(|u| decimal_to_nm(by, u.size_nm()));
                let name = format!("{}+resize{by}", from.name);
                let shape = change
                    .and_then(|c| resize(&from.shape, c))
                    .unwrap_or_else(|| OdbSymbolShape::Other(name.clone()));
                let index = next;
                next = next
                    .checked_add(1)
                    .ok_or_else(|| GbrError::new(LIMIT_EXCEEDED, "too many symbols"))?;
                symbols.push(OdbSymbol { index, name, shape });
                made.insert((*base, by.as_str()), index);
                index
            }
        };
        if let Some(OdbFeature::Pad { symbol, .. }) = features.get_mut(*place) {
            *symbol = index;
        }
    }
    Ok(())
}

/// Reads the features of a layer, or the profile of a step. `default_units` are the units to use
/// when the file declares none (the ones of the job or the step).
pub fn parse_features(
    bytes: &[u8],
    default_units: Option<OdbUnits>,
    limits: &OdbFeatureLimits,
) -> Result<OdbFeatures, GbrError> {
    if bytes.len() > limits.max_bytes {
        return Err(GbrError::new(
            INPUT_TOO_LARGE,
            format!("the features have more than {} bytes", limits.max_bytes),
        ));
    }
    let text = decode_text(bytes)?;
    let mut declared: Option<OdbUnits> = None;
    // The symbols as written: the number, the name and the units of its sizes when it says so.
    let mut raw_symbols: Vec<(u32, String, Option<OdbUnits>)> = Vec::new();
    let mut known: BTreeSet<u32> = BTreeSet::new();
    let mut features: Vec<OdbFeature> = Vec::new();
    let mut surface: Option<SurfaceBuilder> = None;
    let mut points = 0usize;
    // the resized pads: the place of the record, its symbol and the change of size as written
    let mut resized: Vec<(usize, u32, String)> = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let no = index + 1;
        if no > limits.max_lines {
            return Err(limit(no, format!("more than {} lines", limits.max_lines)));
        }
        if raw.chars().count() > limits.max_line_chars {
            return Err(limit(
                no,
                format!("a line of more than {} characters", limits.max_line_chars),
            ));
        }
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            match key.trim().to_ascii_uppercase().as_str() {
                "UNITS" => {
                    declared = Some(OdbUnits::from_word(value).ok_or_else(|| {
                        refuse(no, format!("the units {} are not INCH or MM", value.trim()))
                    })?);
                    continue;
                }
                "ID" => continue,
                _ => {}
            }
        }
        if let Some(rest) = line.strip_prefix('$') {
            let tokens: Vec<&str> = rest.split_whitespace().collect();
            if tokens.len() < 2 {
                return Err(refuse(no, "a symbol with no number or no name"));
            }
            if raw_symbols.len() >= limits.max_symbols {
                return Err(limit(
                    no,
                    format!("more than {} symbols", limits.max_symbols),
                ));
            }
            let number = whole(tokens[0], no)?;
            if !known.insert(number) {
                return Err(refuse(no, format!("the symbol {number} is given twice")));
            }
            let own = tokens.get(2).and_then(|t| match *t {
                "I" | "i" => Some(OdbUnits::Inch),
                "M" | "m" => Some(OdbUnits::Mm),
                _ => None,
            });
            raw_symbols.push((number, tokens[1].to_owned(), own));
            continue;
        }
        if line.starts_with('@') || line.starts_with('&') {
            continue;
        }
        let body = record_body(line);
        let tokens: Vec<&str> = body.split_whitespace().collect();
        let Some(&first) = tokens.first() else {
            return Err(refuse(no, "a line with no record"));
        };
        let word = first.to_ascii_uppercase();
        if surface.is_some() && !matches!(word.as_str(), "OB" | "OS" | "OC" | "OE" | "SE") {
            return Err(refuse(no, format!("the record {word} inside a surface")));
        }
        let units = declared.or(default_units);
        let need_units = || units.ok_or_else(|| refuse(no, "the units are not declared"));
        match word.as_str() {
            "L" => {
                need(&tokens, 8, no)?;
                let u = need_units()?;
                room(features.len(), limits, no)?;
                features.push(OdbFeature::Line {
                    start: point(u, tokens[1], tokens[2], no)?,
                    end: point(u, tokens[3], tokens[4], no)?,
                    symbol: symbol_ref(tokens[5], &known, no)?,
                    positive: polarity(tokens[6], no)?,
                });
            }
            "P" => {
                need(&tokens, 7, no)?;
                let u = need_units()?;
                room(features.len(), limits, no)?;
                // `-1 <symbol> <resize>` stands where the number of the symbol does
                let shift = if tokens[3] == "-1" { 2 } else { 0 };
                need(&tokens, 7 + shift, no)?;
                let symbol = symbol_ref(tokens[if shift == 0 { 3 } else { 4 }], &known, no)?;
                if shift != 0 {
                    resized.push((features.len(), symbol, tokens[5].to_owned()));
                }
                let code = whole(tokens[6 + shift], no)?;
                let (rotation_millideg, mirrored) = match code {
                    0..=7 => (i64::from(code & 3) * 90_000, code >= 4),
                    8 | 9 => {
                        need(&tokens, 8 + shift, no)?;
                        let word = tokens[7 + shift];
                        let angle = decimal_to_nm(word, 1_000)
                            .ok_or_else(|| refuse(no, format!("{word} is not an angle")))?;
                        (angle.rem_euclid(360_000), code == 9)
                    }
                    _ => {
                        return Err(refuse(
                            no,
                            format!("the orientation {code} is not from 0 to 9"),
                        ))
                    }
                };
                features.push(OdbFeature::Pad {
                    at: point(u, tokens[1], tokens[2], no)?,
                    symbol,
                    positive: polarity(tokens[4 + shift], no)?,
                    rotation_millideg,
                    mirrored,
                });
            }
            "A" => {
                need(&tokens, 11, no)?;
                let u = need_units()?;
                room(features.len(), limits, no)?;
                features.push(OdbFeature::Arc {
                    start: point(u, tokens[1], tokens[2], no)?,
                    end: point(u, tokens[3], tokens[4], no)?,
                    center: point(u, tokens[5], tokens[6], no)?,
                    symbol: symbol_ref(tokens[7], &known, no)?,
                    positive: polarity(tokens[8], no)?,
                    clockwise: flag(tokens[10], 'Y', 'N', no)?,
                });
            }
            "T" => {
                need(&tokens, 10, no)?;
                let u = need_units()?;
                room(features.len(), limits, no)?;
                let words = if tokens.len() > 10 {
                    tokens[9..tokens.len() - 1].join(" ")
                } else {
                    String::new()
                };
                let text = words
                    .strip_prefix('\'')
                    .and_then(|w| w.strip_suffix('\''))
                    .unwrap_or(&words)
                    .to_owned();
                features.push(OdbFeature::Text {
                    at: point(u, tokens[1], tokens[2], no)?,
                    font: tokens[3].to_owned(),
                    positive: polarity(tokens[4], no)?,
                    orient: whole(tokens[5], no)?,
                    width: coord(u, tokens[6], no)?,
                    height: coord(u, tokens[7], no)?,
                    text,
                });
            }
            "S" => {
                need(&tokens, 3, no)?;
                room(features.len(), limits, no)?;
                surface = Some(SurfaceBuilder {
                    line: no,
                    positive: polarity(tokens[1], no)?,
                    contours: Vec::new(),
                    open: None,
                });
            }
            "OB" | "OS" | "OC" | "OE" | "SE" => {
                let Some(current) = surface.as_mut() else {
                    return Err(refuse(no, format!("the record {word} outside a surface")));
                };
                match word.as_str() {
                    "OB" => {
                        need(&tokens, 4, no)?;
                        if current.open.is_some() {
                            return Err(refuse(no, "a contour inside a contour"));
                        }
                        points += 1;
                        current.open = Some(OdbContour {
                            island: flag(tokens[3], 'I', 'H', no)?,
                            start: point(need_units()?, tokens[1], tokens[2], no)?,
                            segments: Vec::new(),
                        });
                    }
                    "OS" | "OC" => {
                        need(&tokens, if word == "OS" { 3 } else { 6 }, no)?;
                        let u = need_units()?;
                        let Some(contour) = current.open.as_mut() else {
                            return Err(refuse(no, format!("{word} with no contour open")));
                        };
                        points += 1;
                        if points > limits.max_points {
                            return Err(limit(
                                no,
                                format!("more than {} points", limits.max_points),
                            ));
                        }
                        let to = point(u, tokens[1], tokens[2], no)?;
                        contour.segments.push(if word == "OS" {
                            OdbSegment::Line { to }
                        } else {
                            OdbSegment::Arc {
                                to,
                                center: point(u, tokens[3], tokens[4], no)?,
                                clockwise: flag(tokens[5], 'Y', 'N', no)?,
                            }
                        });
                    }
                    "OE" => {
                        let Some(contour) = current.open.take() else {
                            return Err(refuse(no, "OE with no contour open"));
                        };
                        current.contours.push(contour);
                    }
                    _ => {
                        if current.open.is_some() {
                            return Err(refuse(no, "a surface ends with a contour open"));
                        }
                        let Some(done) = surface.take() else {
                            return Err(refuse(no, "SE outside a surface"));
                        };
                        if done.contours.is_empty() {
                            return Err(refuse(done.line, "a surface has no contour"));
                        }
                        features.push(OdbFeature::Surface {
                            positive: done.positive,
                            contours: done.contours,
                        });
                    }
                }
            }
            // The number of records of the file, written by some tools: it is not checked.
            "F" => {
                need(&tokens, 2, no)?;
                whole(tokens[1], no)?;
            }
            // The units written as a record, the old way (`U INCH`).
            "U" => {
                need(&tokens, 2, no)?;
                declared = Some(OdbUnits::from_word(tokens[1]).ok_or_else(|| {
                    refuse(no, format!("the units {} are not INCH or MM", tokens[1]))
                })?);
            }
            "B" => return Err(refuse(no, "a barcode record is not read")),
            _ => return Err(refuse(no, format!("the record {first} is not read"))),
        }
    }
    if let Some(open) = surface {
        return Err(refuse(
            open.line,
            "a surface is not closed before the end of the file",
        ));
    }
    let units = declared.or(default_units);
    let mut symbols = Vec::with_capacity(raw_symbols.len());
    for (index, name, own) in raw_symbols {
        let shape = match own.or(units) {
            Some(u) => symbol_shape(&name, u.size_nm()),
            None => OdbSymbolShape::Other(name.clone()),
        };
        symbols.push(OdbSymbol { index, name, shape });
    }
    symbols.sort_by_key(|s| s.index);
    add_resized(&mut symbols, &mut features, &resized, units)?;
    Ok(OdbFeatures {
        units,
        symbols,
        features,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "#\n#Layer features\n#\nUNITS=MM\nID=7\n$0 r100\n$1 rect200x100\n$2 donut_r300x150\n$3 my_symbol\n@0 .pad_usage\n&0 smd\nL 1 2 3 4 0 P 0 ;0=1\nP 5 6 1 P 0 0\nP 5 6 0 N 0 8 45.5\nP 7 8 2 P 0 5\nA 0 0 2 0 1 0 0 P 0 N\nT 1 1 simple P 0 1 1 0.2 'hello world' 0\nS P 0\nOB 0 0 I\nOS 10 0\nOS 10 10\nOC 0 10 0 5 Y\nOE\nOB 2 2 H\nOS 3 2\nOS 3 3\nOE\nSE\n";

    fn parse(text: &str) -> Result<OdbFeatures, GbrError> {
        parse_features(text.as_bytes(), None, &OdbFeatureLimits::default())
    }

    fn refused(text: &str) -> GbrError {
        let e = parse(text).unwrap_err();
        assert_eq!(e.code, ODB_UNSUPPORTED, "{text}: {e}");
        e
    }

    #[test]
    fn the_records_the_symbols_and_the_units_are_read() {
        let f = parse(SAMPLE).unwrap();
        assert_eq!(f.units, Some(OdbUnits::Mm));
        assert_eq!(f.symbols.len(), 4);
        assert_eq!(
            f.symbol(0).unwrap().shape,
            OdbSymbolShape::Round { diameter: 100_000 }
        );
        assert_eq!(
            f.symbol(1).unwrap().shape,
            OdbSymbolShape::Rect {
                width: 200_000,
                height: 100_000,
                radius: 0
            }
        );
        assert_eq!(
            f.symbol(2).unwrap().shape,
            OdbSymbolShape::Donut {
                outer: 300_000,
                inner: 150_000
            }
        );
        assert_eq!(
            f.symbol(3).unwrap().shape,
            OdbSymbolShape::Other("my_symbol".to_owned())
        );
        assert!(f.symbol(9).is_none());
        let counts = f.counts();
        assert_eq!(
            (
                counts.lines,
                counts.pads,
                counts.arcs,
                counts.texts,
                counts.surfaces
            ),
            (1, 3, 1, 1, 1)
        );
        assert_eq!(
            f.features[0],
            OdbFeature::Line {
                start: OdbPoint {
                    x: 1_000_000,
                    y: 2_000_000
                },
                end: OdbPoint {
                    x: 3_000_000,
                    y: 4_000_000
                },
                symbol: 0,
                positive: true
            }
        );
    }

    #[test]
    fn a_resized_pad_gets_a_symbol_of_its_own_size() {
        let f = parse(
            "UNITS=MM\n$0 r100\nP 1 1 -1 0 20 P 0 8 30\nP 2 2 -1 0 20 P 0 0\nP 3 3 0 P 0 0\n",
        )
        .unwrap();
        assert_eq!(f.symbols.len(), 2);
        assert_eq!(
            f.symbol(1).unwrap().shape,
            OdbSymbolShape::Round { diameter: 120_000 }
        );
        let used: Vec<(u32, i64)> = f
            .features
            .iter()
            .filter_map(|x| match x {
                OdbFeature::Pad {
                    symbol,
                    rotation_millideg,
                    ..
                } => Some((*symbol, *rotation_millideg)),
                _ => None,
            })
            .collect();
        assert_eq!(used, vec![(1, 30_000), (1, 0), (0, 0)]);
    }

    #[test]
    fn pads_are_turned_and_mirrored_by_their_orientation() {
        let f = parse(SAMPLE).unwrap();
        let pads: Vec<(i64, bool, bool)> = f
            .features
            .iter()
            .filter_map(|x| match x {
                OdbFeature::Pad {
                    rotation_millideg,
                    mirrored,
                    positive,
                    ..
                } => Some((*rotation_millideg, *mirrored, *positive)),
                _ => None,
            })
            .collect();
        assert_eq!(
            pads,
            vec![
                (0, false, true),
                (45_500, false, false),
                (90_000, true, true)
            ]
        );
        let text = "UNITS=MM\n$0 r10\nP 0 0 0 P 0 9 -90\nP 0 0 0 P 0 3\n";
        let f = parse(text).unwrap();
        assert!(matches!(
            f.features[0],
            OdbFeature::Pad {
                rotation_millideg: 270_000,
                mirrored: true,
                ..
            }
        ));
        assert!(matches!(
            f.features[1],
            OdbFeature::Pad {
                rotation_millideg: 270_000,
                mirrored: false,
                ..
            }
        ));
    }

    #[test]
    fn arcs_texts_and_surfaces_keep_their_parts() {
        let f = parse(SAMPLE).unwrap();
        match &f.features[3] {
            OdbFeature::Pad { .. } => {}
            other => panic!("{other:?}"),
        }
        match &f.features[4] {
            OdbFeature::Arc {
                center, clockwise, ..
            } => {
                assert_eq!(center.x, 1_000_000);
                assert!(!clockwise);
            }
            other => panic!("{other:?}"),
        }
        match &f.features[5] {
            OdbFeature::Text { text, font, .. } => {
                assert_eq!(text, "hello world");
                assert_eq!(font, "simple");
            }
            other => panic!("{other:?}"),
        }
        let contours = f.outline().unwrap();
        assert_eq!(contours.len(), 2);
        assert!(contours[0].island && !contours[1].island);
        assert_eq!(contours[0].segments.len(), 3);
        assert!(matches!(
            contours[0].segments[2],
            OdbSegment::Arc {
                clockwise: true,
                ..
            }
        ));
    }

    #[test]
    fn the_units_come_from_the_caller_when_the_file_declares_none() {
        let text = "$0 r10\nP 1 2 0 P 0 0\n";
        let e = refused(text);
        assert!(e.detail.contains("units"), "{e}");
        let f = parse_features(
            text.as_bytes(),
            Some(OdbUnits::Inch),
            &OdbFeatureLimits::default(),
        )
        .unwrap();
        assert_eq!(f.units, Some(OdbUnits::Inch));
        assert_eq!(
            f.symbol(0).unwrap().shape,
            OdbSymbolShape::Round { diameter: 254_000 }
        );
        assert!(matches!(
            f.features[0],
            OdbFeature::Pad {
                at: OdbPoint {
                    x: 25_400_000,
                    y: 50_800_000
                },
                ..
            }
        ));
        // The file wins over the caller.
        let f = parse_features(
            b"UNITS=MM\n$0 r1\nP 1 2 0 P 0 0\n",
            Some(OdbUnits::Inch),
            &OdbFeatureLimits::default(),
        )
        .unwrap();
        assert_eq!(f.units, Some(OdbUnits::Mm));
        assert!(matches!(
            f.features[0],
            OdbFeature::Pad {
                at: OdbPoint { x: 1_000_000, .. },
                ..
            }
        ));
    }

    #[test]
    fn the_count_of_records_and_the_old_way_of_writing_the_units_are_read() {
        let f = parse(
            "U INCH\nF 2\n$0 r10\nP 1 1 0 P 0 8 0;4=0,6=1\nS P 0;3\nOB 0 0 I\nOS 1 0\nOE\nSE\n",
        )
        .unwrap();
        assert_eq!(f.units, Some(OdbUnits::Inch));
        assert_eq!(f.counts().pads, 1);
        assert_eq!(f.counts().surfaces, 1);
        assert!(refused("U FURLONG\n").detail.contains("FURLONG"));
        assert!(refused("U\n").detail.contains("fields"));
        assert!(refused("F\n").detail.contains("fields"));
        assert!(refused("F many\n").detail.contains("whole"));
    }

    #[test]
    fn a_symbol_can_say_its_own_units() {
        let f = parse("UNITS=MM\n$0 r10 I\n$1 r10 M\n$2 r10\n").unwrap();
        let d = |i: u32| match f.symbol(i).unwrap().shape {
            OdbSymbolShape::Round { diameter } => diameter,
            _ => 0,
        };
        assert_eq!((d(0), d(1), d(2)), (254_000, 10_000, 10_000));
    }

    #[test]
    fn the_shape_of_a_symbol_is_told_from_its_name() {
        let n = 1_000;
        assert_eq!(
            symbol_shape("r12.5", n),
            OdbSymbolShape::Round { diameter: 12_500 }
        );
        assert_eq!(
            symbol_shape("S20", n),
            OdbSymbolShape::Square { side: 20_000 }
        );
        assert_eq!(
            symbol_shape("oval30x10", n),
            OdbSymbolShape::Oval {
                width: 30_000,
                height: 10_000
            }
        );
        assert_eq!(
            symbol_shape("di5x6", n),
            OdbSymbolShape::Diamond {
                width: 5_000,
                height: 6_000
            }
        );
        assert_eq!(
            symbol_shape("rect10x20xr5", n),
            OdbSymbolShape::Rect {
                width: 10_000,
                height: 20_000,
                radius: 5_000
            }
        );
        for (name, radius) in [
            ("rect10x20", 0),
            ("rect10x20xr2x1234", 2_000),
            ("rect10x20xr2x13", 0),
            ("rect10x20xc2", 0),
        ] {
            assert_eq!(
                symbol_shape(name, n),
                OdbSymbolShape::Rect {
                    width: 10_000,
                    height: 20_000,
                    radius
                },
                "{name}"
            );
        }
        for name in [
            "",
            "r",
            "r0",
            "r-5",
            "rx",
            "s1x1",
            "rect10",
            "donut_r5x9",
            "thr10x5x45x4x2",
            "hex_l10x10x2",
        ] {
            assert_eq!(
                symbol_shape(name, n),
                OdbSymbolShape::Other(name.to_owned()),
                "{name}"
            );
        }
    }

    #[test]
    fn holes_and_slots_come_from_the_round_symbols() {
        let text = "UNITS=MM\n$0 r300\n$1 rect10x10\nP 1 1 0 P 0 0\nP 2 2 0 N 0 0\nP 3 3 1 P 0 0\nL 0 0 5 0 0 P 0\nL 0 0 5 0 1 P 0\n";
        let f = parse(text).unwrap();
        assert_eq!(
            f.holes(),
            vec![OdbHole {
                at: OdbPoint {
                    x: 1_000_000,
                    y: 1_000_000
                },
                diameter: 300_000
            }]
        );
        assert_eq!(f.slots().len(), 1);
        assert_eq!(f.slots()[0].width, 300_000);
        assert!(f.outline().is_none());
    }

    #[test]
    fn what_the_reader_does_not_know_is_refused_with_its_line() {
        for (text, line, word) in [
            ("UNITS=FURLONG\n", 1, "FURLONG"),
            ("UNITS=MM\nQ 1 2\n", 2, "not read"),
            ("UNITS=MM\nB 1 2 3\n", 2, "barcode"),
            ("UNITS=MM\n;only an attribute\n", 2, "no record"),
            ("UNITS=MM\n$0 r1\nL 1 2 3\n", 3, "fields"),
            ("UNITS=MM\n$0 r1\nL 1 2 3 x 0 P 0\n", 3, "coordinate"),
            ("UNITS=MM\n$0 r1\nL 1 2 3 4 0 Q 0\n", 3, "polarity"),
            ("UNITS=MM\n$0 r1\nL 1 2 3 4 5 P 0\n", 3, "symbol 5"),
            ("UNITS=MM\n$0 r1\nL 1 2 3 4 z P 0\n", 3, "whole"),
            ("UNITS=MM\n$0 r1\nP 1 2 0 P 0 12\n", 3, "orientation"),
            ("UNITS=MM\n$0 r1\nP 1 2 0 P 0 8\n", 3, "fields"),
            ("UNITS=MM\n$0 r1\nP 1 2 0 P 0 8 up\n", 3, "angle"),
            ("UNITS=MM\n$0 r1\nA 0 0 1 1 0 0 0 P 0 X\n", 3, "Y or N"),
            ("$0\n", 1, "no number"),
            ("$x r1\n", 1, "whole"),
            ("$0 r1\n$0 r2\n", 2, "twice"),
        ] {
            let e = refused(text);
            assert_eq!(e.line, line, "{text}: {e}");
            assert!(e.detail.contains(word), "{text}: {e}");
        }
    }

    #[test]
    fn surfaces_must_be_well_formed() {
        for (body, word) in [
            ("OB 0 0 I\n", "outside a surface"),
            ("S P 0\nL 0 0 1 1 0 P 0\nSE\n", "inside a surface"),
            ("S P 0\nOS 1 1\nSE\n", "no contour open"),
            ("S P 0\nOB 0 0 I\nOB 1 1 I\n", "inside a contour"),
            ("S P 0\nOB 0 0 X\nOE\nSE\n", "I or H"),
            ("S P 0\nOE\nSE\n", "OE with no contour"),
            ("S P 0\nOB 0 0 I\nSE\n", "contour open"),
            ("S P 0\nSE\n", "no contour"),
            ("S P 0\nOB 0 0 I\nOE\n", "not closed"),
            ("S P\nSE\n", "fields"),
            ("S Z 0\nSE\n", "polarity"),
            ("SE\n", "outside a surface"),
        ] {
            let text = format!("UNITS=MM\n$0 r1\n{body}");
            let e = refused(&text);
            assert!(e.detail.contains(word), "{text}: {e}");
        }
    }

    #[test]
    fn files_that_are_not_text_and_the_limits_are_refused() {
        let ok = SAMPLE.as_bytes();
        let limits = OdbFeatureLimits::default();
        for bytes in [
            &b"\x1f\x8b\x08"[..],
            &b"\x1f\x9d\x90"[..],
            &b"PK\x03\x04"[..],
            &b"\xff\xfeU\x00"[..],
            &b"UNITS=MM\n#caf\xe9\n"[..],
            &b"UNITS=MM\n\x00\n"[..],
        ] {
            assert_eq!(
                parse_features(bytes, None, &limits).unwrap_err().code,
                ODB_UNSUPPORTED
            );
        }
        let mut with_mark = vec![0xef, 0xbb, 0xbf];
        with_mark.extend(ok);
        assert_eq!(
            parse_features(&with_mark, None, &limits),
            parse_features(ok, None, &limits)
        );
        let small = |f: fn(&mut OdbFeatureLimits)| {
            let mut l = OdbFeatureLimits::default();
            f(&mut l);
            parse_features(ok, None, &l).unwrap_err().code
        };
        assert_eq!(small(|l| l.max_bytes = 10), INPUT_TOO_LARGE);
        assert_eq!(small(|l| l.max_lines = 5), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_line_chars = 8), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_records = 2), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_symbols = 2), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_points = 2), LIMIT_EXCEEDED);
    }

    /// A generator with a fixed seed, so every run makes the same damage.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }
    }

    #[test]
    fn a_text_damaged_at_random_is_read_or_refused_with_a_code_and_never_panics() {
        let mut rng = Lcg(0x0db0_f001);
        let bytes = SAMPLE.as_bytes();
        let limits = OdbFeatureLimits::default();
        for round in 0..600 {
            let mut damaged = bytes.to_vec();
            match round % 4 {
                0 => {
                    let cut = (rng.next() as usize) % damaged.len();
                    damaged.truncate(cut);
                }
                1 => {
                    for _ in 0..1 + rng.next() % 5 {
                        let at = (rng.next() as usize) % damaged.len();
                        damaged[at] = (rng.next() % 256) as u8;
                    }
                }
                2 => {
                    let at = (rng.next() as usize) % damaged.len();
                    let end = (at + 1 + (rng.next() as usize) % 40).min(damaged.len());
                    damaged.drain(at..end);
                }
                _ => {
                    let at = (rng.next() as usize) % damaged.len();
                    damaged.insert(at, b" ;$#\n"[(rng.next() % 5) as usize]);
                }
            }
            match parse_features(&damaged, None, &limits) {
                Ok(f) => assert!(f.symbols.windows(2).all(|w| w[0].index < w[1].index)),
                Err(e) => assert!(
                    [ODB_UNSUPPORTED, INPUT_TOO_LARGE, LIMIT_EXCEEDED].contains(&e.code),
                    "{e}"
                ),
            }
        }
    }

    #[test]
    fn the_same_text_gives_the_same_features_every_time() {
        assert_eq!(parse(SAMPLE), parse(SAMPLE));
    }

    #[test]
    fn a_semicolon_inside_a_quoted_text_does_not_end_the_record() {
        let f = parse("UNITS=MM\nT 1 2 simple P 0 1.0 1.0 1.0 'a;b' 1;;ID=3\n").unwrap();
        match &f.features[0] {
            OdbFeature::Text { text, .. } => assert_eq!(text, "a;b"),
            other => panic!("{other:?}"),
        }
        assert_eq!(record_body("P 1 2 0 P 0 0;0=1"), "P 1 2 0 P 0 0");
    }
}
