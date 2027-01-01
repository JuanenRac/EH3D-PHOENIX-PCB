// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/schdoc.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! A schematic sheet (`.SchDoc`, binary) as a schematic of the design model.
//!
//! The file is a compound file whose stream `FileHeader` is a list of text records. The first one
//! names the file; each of the others has a `RECORD` number and, when it belongs to another one,
//! the `OWNERINDEX` of that one (counted from the record after the first). A length is a whole
//! number of 10 mil (`X1`) and, apart, its hundred-thousandths (`X1_FRAC`). The layout was worked
//! out from files written by the program; no code of another reader was used.
//!
//! The connections are made with the rules of the model: pins, wires, junctions, net labels, power
//! ports and ports that share a point are on one net, and the same name joins its nets. A wire is
//! given the point of another object that lies in the middle of one of its pieces, when the program
//! connects it there (the end of a wire, a junction, a pin or a mark).

use std::collections::{BTreeMap, BTreeSet};

use eh3d_phoenix_model::{Nm, Point, Udeg};
use eh3d_phoenix_schematic::{
    Id, Junction, NetLabel, NetPin, Part, Pin, PinKind, Placement, PowerPort, Schematic,
    SchematicNet, Sheet, Symbol, Wire,
};

use crate::cfb::CompoundFile;
use crate::codes::{
    AltiumError, Finding, APPROXIMATED, BAD_RECORD, BOARD_INVALID, LEFT_OUT, NOT_PCBDOC, TOO_LARGE,
};
use crate::records::{text_records, Properties};
use crate::Limits;

const BASE_MS: u64 = 1_700_000_000_000;
/// The margin of the sheet around what is drawn on it.
const SHEET_MARGIN: i64 = 2_540_000;
/// The largest whole part of a length of the file that is taken.
const MOST_UNITS: i64 = 1_000_000_000;

type At = (i64, i64);

/// How many things of each kind the schematic has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SchematicCounts {
    /// Placed parts; the parts of one package are one.
    pub parts: usize,
    /// Pins of all parts.
    pub pins: usize,
    /// Nets.
    pub nets: usize,
    /// Wires.
    pub wires: usize,
    /// Net labels and ports.
    pub labels: usize,
    /// Power ports.
    pub power_ports: usize,
    /// Junctions.
    pub junctions: usize,
}

/// A schematic made from a file, with what was not carried into it.
#[derive(Debug, Clone, PartialEq)]
pub struct SchematicImport {
    /// The schematic.
    pub schematic: Schematic,
    /// What was left out or changed.
    pub findings: Vec<Finding>,
    /// The counts.
    pub counts: SchematicCounts,
}

fn refused(why: impl Into<String>) -> AltiumError {
    AltiumError::new(BOARD_INVALID, why)
}

/// A length of the file in nanometres: the whole units of 10 mil of `key` and their
/// hundred-thousandths of `key_FRAC`. A missing key is zero.
pub(crate) fn length(record: &Properties, key: &str) -> Result<i64, AltiumError> {
    let whole = record.integer(key).unwrap_or(0);
    let part = record.integer(&format!("{key}_FRAC")).unwrap_or(0);
    if whole.abs() > MOST_UNITS || part.abs() > 100_000 {
        return Err(AltiumError::new(
            BAD_RECORD,
            format!("the length {key} is out of range"),
        ));
    }
    // one hundred-thousandth of 10 mil is 2.54 nm
    let hundredths = (whole * 100_000 + part) * 254;
    Ok((hundredths + 50 * hundredths.signum()) / 100)
}

fn location(record: &Properties) -> Result<At, AltiumError> {
    Ok((length(record, "LOCATION.X")?, length(record, "LOCATION.Y")?))
}

/// The text of a key, without the blanks around it.
fn text<'a>(record: &'a Properties, key: &str) -> &'a str {
    record.get(key).unwrap_or_default().trim()
}

#[derive(Default)]
struct SheetPin {
    number: String,
    at: At,
    kind: Option<PinKind>,
}

#[derive(Default)]
struct SheetPart {
    library: String,
    designator: String,
    parameters: BTreeMap<String, String>,
    current_part: i64,
    display_mode: i64,
    /// The parts that the package holds; 0 when the file does not say.
    part_count: i64,
    at: At,
    pins: Vec<SheetPin>,
}

/// Everything of the sheet that the schematic takes.
#[derive(Default)]
struct Drawing {
    parts: Vec<SheetPart>,
    wires: Vec<Vec<At>>,
    junctions: Vec<At>,
    /// Name and place of each net label.
    labels: Vec<(At, String)>,
    /// Name and place of each power port.
    supplies: Vec<(At, String)>,
    /// Name and both ends of each port.
    ports: Vec<(At, At, String)>,
}

#[derive(Default)]
struct Notes {
    left: BTreeMap<&'static str, usize>,
    changed: BTreeMap<&'static str, usize>,
}

impl Notes {
    fn leave(&mut self, what: &'static str) {
        *self.left.entry(what).or_insert(0) += 1;
    }

    fn change(&mut self, what: &'static str) {
        *self.changed.entry(what).or_insert(0) += 1;
    }

    fn findings(&self) -> Vec<Finding> {
        let mut out = Vec::new();
        for (code, list) in [(LEFT_OUT, &self.left), (APPROXIMATED, &self.changed)] {
            for (what, count) in list {
                out.push(Finding {
                    code,
                    what,
                    count: *count,
                });
            }
        }
        out
    }
}

/// The records of the stream `FileHeader`, without the one that names the file.
fn sheet_records(bytes: &[u8], limits: &Limits) -> Result<Vec<Properties>, AltiumError> {
    let file = CompoundFile::open(bytes, limits)?;
    let not_a_sheet =
        || AltiumError::new(NOT_PCBDOC, "it is not a binary schematic sheet (.SchDoc)");
    let stream = file.read("FileHeader")?.ok_or_else(not_a_sheet)?;
    let most = limits.max_objects.saturating_add(1);
    // the first record is checked before the rest is read as text records
    let head = crate::records::u32_at(&stream, 0)
        .and_then(|word| stream.get(4..4 + (word & 0x00FF_FFFF) as usize))
        .map(Properties::parse)
        .ok_or_else(not_a_sheet)?;
    if !head
        .get("HEADER")
        .is_some_and(|h| h.contains("Schematic Capture"))
    {
        return Err(not_a_sheet());
    }
    let mut records = text_records(&stream, most)?;
    records.remove(0);
    Ok(records)
}

fn drawing(
    records: &[Properties],
    limits: &Limits,
    notes: &mut Notes,
) -> Result<Drawing, AltiumError> {
    let mut out = Drawing::default();
    let mut points = 0usize;
    // the parts first: what belongs to one names it by the place of its record
    let mut part_of_record: BTreeMap<usize, usize> = BTreeMap::new();
    for (i, record) in records.iter().enumerate() {
        if record.integer("RECORD") == Some(1) {
            part_of_record.insert(i, out.parts.len());
            out.parts.push(SheetPart {
                library: text(record, "LIBREFERENCE").to_owned(),
                current_part: record.integer("CURRENTPARTID").unwrap_or(1),
                display_mode: record.integer("DISPLAYMODE").unwrap_or(0),
                // the file counts one more than the parts of the package
                part_count: record.integer("PARTCOUNT").unwrap_or(1).clamp(1, 257) - 1,
                at: location(record)?,
                ..SheetPart::default()
            });
        }
    }
    for record in records {
        let owner = record
            .integer("OWNERINDEX")
            .and_then(|n| usize::try_from(n).ok())
            .or_else(|| record.get("OWNERINDEX").is_none().then_some(0))
            .and_then(|n| part_of_record.get(&n).copied());
        match record.integer("RECORD") {
            Some(2) => {
                let Some(part) = owner.and_then(|i| out.parts.get_mut(i)) else {
                    notes.leave("a pin of no part");
                    continue;
                };
                let of_part = record.integer("OWNERPARTID").unwrap_or(0);
                if (of_part > 0 && of_part != part.current_part)
                    || record.integer("OWNERPARTDISPLAYMODE").unwrap_or(0) != part.display_mode
                {
                    continue; // a pin of another part of the package, or of another view
                }
                let shape = record.integer("PINCONGLOMERATE").unwrap_or(0);
                let long = length(record, "PINLENGTH")?;
                let (dx, dy) = match shape & 3 {
                    0 => (1, 0),
                    1 => (0, 1),
                    2 => (-1, 0),
                    _ => (0, -1),
                };
                let body = location(record)?;
                let at = (body.0 + dx * long, body.1 + dy * long);
                let kind = match record.integer("ELECTRICAL").unwrap_or(0) {
                    0 => Some(PinKind::Input),
                    1 => Some(PinKind::Bidirectional),
                    2 => Some(PinKind::Output),
                    3 => Some(PinKind::OpenCollector),
                    4 => Some(PinKind::Passive),
                    5 => Some(PinKind::TriState),
                    6 => {
                        notes.change("an open emitter pin is an open collector pin");
                        Some(PinKind::OpenCollector)
                    }
                    7 => Some(PinKind::PowerIn),
                    _ => None,
                };
                if shape & 4 != 0 {
                    let net = text(record, "HIDDENNETNAME");
                    if net.is_empty() {
                        notes.leave("a hidden pin with no net name is not joined to its net");
                    } else {
                        out.supplies.push((at, net.to_owned()));
                    }
                }
                part.pins.push(SheetPin {
                    number: text(record, "DESIGNATOR").to_owned(),
                    at,
                    kind,
                });
            }
            Some(34) => {
                if let Some(part) = owner.and_then(|i| out.parts.get_mut(i)) {
                    part.designator = text(record, "TEXT").to_owned();
                }
            }
            Some(41) => {
                if let Some(part) = owner.and_then(|i| out.parts.get_mut(i)) {
                    part.parameters.insert(
                        text(record, "NAME").to_ascii_lowercase(),
                        text(record, "TEXT").to_owned(),
                    );
                }
            }
            Some(45) => {
                // the model of a schematic names a footprint only by the one of a board
                if text(record, "MODELTYPE").eq_ignore_ascii_case("PCBLIB")
                    && record.is_true("ISCURRENT")
                {
                    notes.leave("the name of the footprint of a part");
                }
            }
            Some(27) => {
                let count = record
                    .integer("LOCATIONCOUNT")
                    .and_then(|n| usize::try_from(n).ok())
                    .unwrap_or(0);
                points = points.saturating_add(count);
                if points > limits.max_points {
                    return Err(AltiumError::new(TOO_LARGE, "more points than max_points"));
                }
                let mut path: Vec<At> = Vec::with_capacity(count);
                for i in 1..=count {
                    let at = (
                        length(record, &format!("X{i}"))?,
                        length(record, &format!("Y{i}"))?,
                    );
                    if path.last() != Some(&at) {
                        path.push(at);
                    }
                }
                if path.len() < 2 {
                    notes.leave("a wire with no length");
                } else {
                    out.wires.push(path);
                }
            }
            Some(29) => out.junctions.push(location(record)?),
            Some(n @ (17 | 25)) => {
                let name = text(record, "TEXT").to_owned();
                if name.is_empty() {
                    notes.leave("a net label or power port with no name");
                } else if n == 17 {
                    out.supplies.push((location(record)?, name));
                } else {
                    out.labels.push((location(record)?, name));
                }
            }
            Some(18) => {
                let name = text(record, "NAME").to_owned();
                if name.is_empty() {
                    notes.leave("a port with no name");
                    continue;
                }
                let at = location(record)?;
                let width = length(record, "WIDTH")?;
                let other = if record.integer("STYLE").unwrap_or(0) >= 4 {
                    (at.0, at.1 + width)
                } else {
                    (at.0 + width, at.1)
                };
                out.ports.push((at, other, name));
            }
            Some(15) => notes.leave("a sheet symbol (the sheet it shows is not read)"),
            Some(16) => notes.leave("a pin of a sheet symbol"),
            Some(22) => notes.leave("a mark that a pin is meant to stay unconnected"),
            Some(26) => notes.leave("a bus"),
            Some(37) => notes.leave("an entry of a bus"),
            // handled in the first pass, or only a drawing (lines, shapes, texts, pictures, the
            // sheet itself and the lists of the models)
            Some(1 | 3..=14 | 28 | 30..=33 | 39 | 43 | 44 | 46..=48 | 209) => {}
            _ => notes.leave("a record of a kind that is not read"),
        }
    }
    Ok(out)
}

/// Gives each wire the points of `marks` that lie in the middle of one of its pieces. Horizontal and
/// vertical pieces are searched in the sorted points; each other piece against every point, up to
/// `max_crossing_tests` tests.
fn split_wires(
    wires: &mut [Vec<At>],
    marks: &BTreeSet<At>,
    limits: &Limits,
) -> Result<(), AltiumError> {
    let by_y: BTreeSet<At> = marks.iter().map(|(x, y)| (*y, *x)).collect();
    let mut tests = 0u64;
    for wire in wires.iter_mut() {
        let mut out: Vec<At> = Vec::with_capacity(wire.len());
        for pair in wire.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            out.push(a);
            let mut inside: Vec<At> = if a.0 == b.0 {
                marks
                    .range((a.0, a.1.min(b.1))..=(a.0, a.1.max(b.1)))
                    .copied()
                    .collect()
            } else if a.1 == b.1 {
                by_y.range((a.1, a.0.min(b.0))..=(a.1, a.0.max(b.0)))
                    .map(|(y, x)| (*x, *y))
                    .collect()
            } else {
                tests = tests.saturating_add(marks.len() as u64);
                if tests > limits.max_crossing_tests {
                    return Err(AltiumError::new(
                        TOO_LARGE,
                        "the wires need more tests than max_crossing_tests",
                    ));
                }
                let d = (i128::from(b.0 - a.0), i128::from(b.1 - a.1));
                marks
                    .iter()
                    .filter(|p| {
                        d.0 * i128::from(p.1 - a.1) == d.1 * i128::from(p.0 - a.0)
                            && p.0 >= a.0.min(b.0)
                            && p.0 <= a.0.max(b.0)
                    })
                    .copied()
                    .collect()
            };
            tests = tests.saturating_add(inside.len() as u64);
            if tests > limits.max_crossing_tests {
                return Err(AltiumError::new(
                    TOO_LARGE,
                    "the wires need more tests than max_crossing_tests",
                ));
            }
            inside.retain(|p| *p != a && *p != b);
            // from a to b: the distance along the longer axis
            inside.sort_by_key(|p| (p.0 - a.0).abs().max((p.1 - a.1).abs()));
            out.append(&mut inside);
        }
        if let Some(last) = wire.last() {
            out.push(*last);
        }
        *wire = out;
    }
    Ok(())
}

/// The value of a part: its parameter `Value` or else its `Comment`; a text that starts with `=`
/// names another parameter.
fn value_of(parameters: &BTreeMap<String, String>) -> String {
    for key in ["value", "comment"] {
        let Some(mut text) = parameters.get(key).map(String::as_str) else {
            continue;
        };
        if let Some(name) = text.strip_prefix('=') {
            text = parameters
                .get(&name.trim().to_ascii_lowercase())
                .map_or("", String::as_str);
        }
        if !text.is_empty() && text != "*" && !text.starts_with('=') {
            return text.to_owned();
        }
    }
    String::new()
}

/// Makes one part of the parts of one package: the same reference and library part, each another
/// part of it.
fn merge_packages(parts: Vec<SheetPart>, notes: &mut Notes) -> Vec<SheetPart> {
    let mut out: Vec<SheetPart> = Vec::with_capacity(parts.len());
    let mut place: BTreeMap<(String, String), (usize, BTreeSet<i64>)> = BTreeMap::new();
    for part in parts {
        let named = !part.designator.is_empty() && !part.designator.contains('?');
        let key = (part.designator.clone(), part.library.clone());
        if named {
            if let Some((at, seen)) = place.get_mut(&key) {
                if seen.insert(part.current_part) {
                    if let Some(first) = out.get_mut(*at) {
                        first.pins.extend(part.pins);
                        continue;
                    }
                }
            } else {
                place.insert(key, (out.len(), BTreeSet::from([part.current_part])));
            }
        }
        out.push(part);
    }
    for (at, seen) in place.values() {
        let total = out.get(*at).map_or(0, |part| part.part_count);
        for _ in i64::try_from(seen.len()).unwrap_or(i64::MAX)..total {
            notes.leave("a part of a package that is not on the sheet, with its pins");
        }
    }
    out
}

struct Make {
    next: u64,
    references: BTreeSet<String>,
    schematic: Schematic,
}

impl Make {
    fn id(&mut self) -> Result<Id, AltiumError> {
        self.next += 1;
        Id::from_parts(BASE_MS + self.next, 0, self.next)
            .map_err(|e| refused(format!("an id cannot be made: {e}")))
    }

    fn reference(&mut self, wanted: &str) -> String {
        let mut name = wanted.to_owned();
        let mut n = 1usize;
        while !self.references.insert(name.clone()) {
            n += 1;
            name = format!("{wanted}_{n}");
        }
        name
    }
}

fn point(at: At) -> Result<Point, AltiumError> {
    Point::from_nm(at.0, at.1)
        .map_err(|_| refused(format!("{}, {} nm is outside the range", at.0, at.1)))
}

fn extent(value: i64) -> Result<Nm, AltiumError> {
    Nm::new(value.saturating_add(SHEET_MARGIN))
        .map_err(|_| refused("the sheet is outside the range"))
}

/// Reads a `.SchDoc` held in memory into a schematic of the design model. `name` is the name of the
/// schematic and of its sheet.
pub fn read_schdoc(
    bytes: &[u8],
    name: &str,
    limits: &Limits,
) -> Result<SchematicImport, AltiumError> {
    let records = sheet_records(bytes, limits)?;
    let mut notes = Notes::default();
    let mut drawn = drawing(&records, limits, &mut notes)?;
    drawn.parts = merge_packages(std::mem::take(&mut drawn.parts), &mut notes);

    // the points where the program connects what lies on a wire
    let mut marks: BTreeSet<At> = drawn.junctions.iter().copied().collect();
    for wire in &drawn.wires {
        marks.extend(wire.first().copied());
        marks.extend(wire.last().copied());
    }
    marks.extend(drawn.parts.iter().flat_map(|p| p.pins.iter().map(|q| q.at)));
    marks.extend(drawn.labels.iter().map(|l| l.0));
    marks.extend(drawn.supplies.iter().map(|l| l.0));
    let ends: Vec<At> = drawn.ports.iter().flat_map(|p| [p.0, p.1]).collect();
    marks.extend(ends);
    split_wires(&mut drawn.wires, &marks, limits)?;

    // the model compares every point of a wire with every piece when it reads the drawing
    let wire_points: u64 = drawn.wires.iter().map(|w| w.len() as u64).sum();
    let pin_count: u64 = drawn.parts.iter().map(|p| p.pins.len() as u64).sum();
    if wire_points.saturating_mul(wire_points.saturating_add(pin_count)) > limits.max_crossing_tests
    {
        return Err(AltiumError::new(
            TOO_LARGE,
            "the drawing needs more tests than max_crossing_tests",
        ));
    }

    let name = if name.is_empty() { "altium" } else { name };
    let mut make = Make {
        next: 0,
        references: BTreeSet::new(),
        schematic: Schematic {
            name: name.to_owned(),
            ..Schematic::default()
        },
    };
    let sheet = make.id()?;
    let mut far = (0i64, 0i64);
    let mut reach = |at: At| {
        far = (far.0.max(at.0), far.1.max(at.1));
    };

    let mut symbols: BTreeMap<String, (Id, Vec<Id>)> = BTreeMap::new();
    let wire_ends: BTreeSet<At> = drawn.wires.iter().flatten().copied().collect();
    for (i, part) in std::mem::take(&mut drawn.parts).into_iter().enumerate() {
        reach(part.at);
        let mut pins: Vec<(Pin, Option<PinKind>)> = Vec::with_capacity(part.pins.len());
        for pin in &part.pins {
            reach(pin.at);
            pins.push((
                Pin {
                    number: pin.number.clone(),
                    at: Some(point((pin.at.0 - part.at.0, pin.at.1 - part.at.1))?),
                },
                pin.kind,
            ));
        }
        let library = if part.library.is_empty() {
            "ALTIUM"
        } else {
            part.library.as_str()
        };
        // symbols that are the same are one
        let key = format!("{library}\u{1}{pins:?}");
        let (symbol, pin_ids) = match symbols.get(&key) {
            Some(found) => found.clone(),
            None => {
                let symbol = make.id()?;
                let mut map = BTreeMap::new();
                let mut ids = Vec::with_capacity(pins.len());
                for (pin, kind) in &pins {
                    let id = make.id()?;
                    map.insert(id, pin.clone());
                    ids.push(id);
                    if let Some(kind) = kind {
                        make.schematic.pin_kinds.insert(id, *kind);
                    }
                }
                make.schematic.symbols.insert(
                    symbol,
                    Symbol {
                        name: library.to_owned(),
                        pins: map,
                    },
                );
                symbols.insert(key, (symbol, ids.clone()));
                (symbol, ids)
            }
        };
        debug_assert_eq!(pin_ids.len(), part.pins.len());
        let wanted = if part.designator.is_empty() {
            notes.change("a part with no reference gets one");
            format!("ALTIUM{}", i + 1)
        } else {
            part.designator.clone()
        };
        let refdes = make.reference(&wanted);
        if refdes != wanted {
            notes.change("a reference that two parts share gets a number");
        }
        let id = make.id()?;
        make.schematic.parts.insert(
            id,
            Part {
                refdes,
                value: value_of(&part.parameters),
                symbol,
                footprint: None,
                placement: Some(Placement {
                    sheet,
                    at: point(part.at)?,
                    rotation: Udeg::ZERO,
                }),
            },
        );
    }
    for path in &drawn.wires {
        let mut points = Vec::with_capacity(path.len());
        for at in path {
            reach(*at);
            points.push(point(*at)?);
        }
        let id = make.id()?;
        make.schematic.wires.insert(
            id,
            Wire {
                sheet,
                path: points,
            },
        );
    }
    for at in &drawn.junctions {
        reach(*at);
        let id = make.id()?;
        make.schematic.junctions.insert(
            id,
            Junction {
                sheet,
                at: point(*at)?,
            },
        );
    }
    for (at, label) in &drawn.labels {
        reach(*at);
        let id = make.id()?;
        make.schematic.labels.insert(
            id,
            NetLabel {
                sheet,
                at: point(*at)?,
                name: label.clone(),
            },
        );
    }
    // a port names the net at whichever of its two ends is connected
    let pin_points: BTreeSet<At> = make
        .schematic
        .pin_positions()
        .iter()
        .map(|p| (p.2.x_nm.get(), p.2.y_nm.get()))
        .collect();
    for (first, second, label) in &drawn.ports {
        let connected = |at: &At| wire_ends.contains(at) || pin_points.contains(at);
        let mut ends: Vec<At> = [*first, *second].into_iter().filter(connected).collect();
        if ends.is_empty() {
            notes.leave("a port that touches no wire or pin");
            continue;
        }
        ends.dedup();
        for at in ends {
            reach(at);
            let id = make.id()?;
            make.schematic.labels.insert(
                id,
                NetLabel {
                    sheet,
                    at: point(at)?,
                    name: label.clone(),
                },
            );
        }
    }
    for (at, supply) in &drawn.supplies {
        reach(*at);
        let id = make.id()?;
        make.schematic.power_ports.insert(
            id,
            PowerPort {
                sheet,
                at: point(*at)?,
                name: supply.clone(),
            },
        );
    }
    make.schematic.sheets.insert(
        sheet,
        Sheet {
            name: name.to_owned(),
            width: extent(far.0)?,
            height: extent(far.1)?,
        },
    );
    finish(make, notes)
}

/// Makes the nets of what the drawing joins and checks the schematic.
fn finish(mut make: Make, notes: Notes) -> Result<SchematicImport, AltiumError> {
    let drawn = make.schematic.drawn();
    let used: BTreeSet<String> = drawn.group_names.iter().flatten().cloned().collect();
    let mut number = 0usize;
    let mut nets: BTreeMap<String, Vec<NetPin>> = BTreeMap::new();
    for (pins, names) in drawn.groups.iter().zip(&drawn.group_names) {
        // the smallest name of a label or power port; a lone pin with none has no net
        let name = match names.iter().next() {
            Some(name) => name.clone(),
            None if pins.len() < 2 => continue,
            None => loop {
                number += 1;
                let name = format!("N${number}");
                if !used.contains(&name) {
                    break name;
                }
            },
        };
        nets.entry(name).or_default().extend(pins.iter().copied());
    }
    for (name, mut pins) in nets {
        pins.sort();
        let id = make.id()?;
        make.schematic.nets.insert(id, SchematicNet { name, pins });
    }
    let errors: Vec<String> = make
        .schematic
        .validate()
        .into_iter()
        .filter(|d| matches!(d.severity, eh3d_diagnostic::Severity::Error))
        .take(3)
        .map(|d| format!("{}: {}", d.code.as_deref().unwrap_or("-"), d.message))
        .collect();
    if !errors.is_empty() {
        return Err(refused(errors.join("; ")));
    }
    let s = &make.schematic;
    let counts = SchematicCounts {
        parts: s.parts.len(),
        pins: s
            .parts
            .values()
            .filter_map(|p| s.symbols.get(&p.symbol))
            .map(|x| x.pins.len())
            .sum(),
        nets: s.nets.len(),
        wires: s.wires.len(),
        labels: s.labels.len(),
        power_ports: s.power_ports.len(),
        junctions: s.junctions.len(),
    };
    Ok(SchematicImport {
        schematic: make.schematic,
        findings: notes.findings(),
        counts,
    })
}
