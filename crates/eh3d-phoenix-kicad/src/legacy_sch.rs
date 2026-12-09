// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_sch.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Schematics of KiCad 4 and 5: a `.sch` file whose first line is
//! `EESchema Schematic File Version N`, read as data for review (what the sheet holds), not into
//! the schematic model: nothing is merged into a design. The nets are computed apart, from this
//! reading and the symbol libraries (`legacy_sch_nets`).
//!
//! The file is line-based text, written from the public description of the format:
//!
//! * the header, the lines `LIBS:name` and `EELAYER`, and the block `$Descr` ... `$EndDescr` with
//!   the paper, the numbers of the sheet and the title block;
//! * the blocks `$Comp` ... `$EndComp`, one for each placed symbol: `L library:name reference`,
//!   `U unit convert timestamp`, `P x y`, the fields `F n "text" orientation x y size flags
//!   justification style ["name"]`, the alternate references `AR`, and the lines of the matrix of
//!   the symbol;
//! * the records of one or two lines: `Wire Wire Line`, `Wire Bus Line`, `Wire Notes Line`,
//!   `Entry Wire Line` and `Entry Bus Bus` (the next line holds the two ends), `Connection ~ x y`,
//!   `NoConn ~ x y`, and `Text Label`, `Text GLabel`, `Text HLabel` and `Text Notes` (the next
//!   line holds the text, with `\n` for a new line);
//! * the blocks `$Sheet` ... `$EndSheet`: `S x y width height`, `U timestamp`, `F0 "name" size`,
//!   `F1 "file" size` and the pins `Fn "name" type side x y size`;
//! * the last line, `$EndSCHEMATC`.
//!
//! Lengths are in thousandths of an inch (mils) and are kept as they are. A sheet that names a
//! file is read from the file the caller gives for that name, with a limit on the number of
//! sheets, on their depth and on their number of components; a sheet that is its own ancestor is
//! a finding and is not entered again. A line that is not known is counted under its name, never
//! skipped quietly, and a block that is not closed or a file that does not end with
//! `$EndSCHEMATC` is a truncated file. Every limit is read from `config/kicad.cfg`, the text must
//! be UTF-8, and nothing panics on its input.

use std::collections::BTreeMap;

use crate::conv::is_safe_relative_name;
use crate::error::KicadError;
use crate::legacy_text::{count, int, over, strict_text, tokens, unescape, LineReader, Notes};
use crate::settings::KicadSettings;

/// The first versions of the file that the tests cover (the ones KiCad 4 and 5 wrote).
const TESTED_VERSIONS: std::ops::RangeInclusive<u32> = 2..=5;

/// A position in thousandths of an inch.
pub type Mil = (i64, i64);

/// A field of a placed symbol (`F n "text" ...`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyField {
    /// The number of the field: 0 the reference, 1 the value, 2 the footprint, 3 the datasheet.
    pub index: u32,
    /// The text.
    pub text: String,
    /// The name of a field after the fourth, empty for the others.
    pub name: String,
    /// The place of the text.
    pub at: Mil,
    /// The height of the text.
    pub size: i64,
    /// Whether the text is shown (the lowest bit of the flags is the invisible mark).
    pub visible: bool,
}

/// A placed symbol (`$Comp`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LegacyComponent {
    /// The library of the symbol, empty when the file names none (version 2).
    pub library: String,
    /// The name of the symbol in its library.
    pub name: String,
    /// The reference (`R1`, `#PWR01`).
    pub reference: String,
    /// The unit of the symbol that is placed.
    pub unit: u32,
    /// The drawing style (1 normal, 2 alternate).
    pub convert: u32,
    /// The timestamp that names the symbol in the file.
    pub timestamp: String,
    /// The place of the symbol.
    pub at: Mil,
    /// The fields.
    pub fields: Vec<LegacyField>,
    /// The lines `AR` (one for each sheet that uses the symbol).
    pub alternate_references: usize,
    /// The path and the reference of each line `AR` that gives both.
    pub sheet_references: Vec<(String, String)>,
    /// The matrix of the symbol (`x1 y1 x2 y2`): a point `(x, y)` of the library (y up) is at
    /// `(px + x1*x + y1*y, py + x2*x + y2*y)` on the sheet (y down).
    pub matrix: Option<[i64; 4]>,
    /// The line of `$Comp`.
    pub line: usize,
}

impl LegacyComponent {
    /// The field with a number.
    pub fn field(&self, index: u32) -> Option<&LegacyField> {
        self.fields.iter().find(|f| f.index == index)
    }

    /// The value (field 1), empty when the symbol has none.
    pub fn value(&self) -> &str {
        self.field(1).map_or("", |f| f.text.as_str())
    }

    /// The footprint (field 2), empty when none is assigned.
    pub fn footprint(&self) -> &str {
        self.field(2).map_or("", |f| f.text.as_str())
    }

    /// Whether the symbol is a power symbol or a flag: its reference begins with `#`.
    pub fn is_power(&self) -> bool {
        self.reference.starts_with('#')
    }
}

/// What a line of the drawing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LegacyLineKind {
    /// A wire (`Wire Wire Line`).
    Wire,
    /// A bus (`Wire Bus Line`).
    Bus,
    /// A line of the notes (`Wire Notes Line`), which carries no signal.
    Notes,
    /// The entry of a wire into a bus (`Entry Wire Line`).
    WireEntry,
    /// The entry of a bus into a bus (`Entry Bus Bus`).
    BusEntry,
}

/// A segment of the drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacySegment {
    /// What it is.
    pub kind: LegacyLineKind,
    /// The first end.
    pub from: Mil,
    /// The second end.
    pub to: Mil,
    /// The line of the record.
    pub line: usize,
}

/// What a text of the drawing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LegacyLabelKind {
    /// A label of the sheet (`Text Label`).
    Local,
    /// A label that joins the sheets (`Text GLabel`).
    Global,
    /// A label of the pin of a sheet (`Text HLabel`).
    Hierarchical,
    /// A note (`Text Notes`), which names no net.
    Notes,
}

/// A text of the drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyLabel {
    /// What it is.
    pub kind: LegacyLabelKind,
    /// The text, with the new lines resolved.
    pub text: String,
    /// The place.
    pub at: Mil,
    /// The direction of the text (0 to 3).
    pub orientation: i64,
    /// The height of the text.
    pub size: i64,
    /// The shape of a global or hierarchical label (`Input`, `Output`, `BiDi`, ...), else empty.
    pub shape: String,
    /// The line of the record.
    pub line: usize,
}

/// A pin of a sheet symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacySheetPin {
    /// The name, which a hierarchical label of the sheet below repeats.
    pub name: String,
    /// The electrical type (`I`, `O`, `B`, `T`, `U`).
    pub io: String,
    /// The side of the symbol (`L`, `R`, `T`, `B`).
    pub side: String,
    /// The place.
    pub at: Mil,
}

/// A sheet symbol (`$Sheet`): the place where another sheet is used.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LegacySheetRef {
    /// The name shown.
    pub name: String,
    /// The file of the sheet.
    pub file: String,
    /// The timestamp that names the symbol in the file.
    pub timestamp: String,
    /// The corner of the symbol.
    pub at: Mil,
    /// The width and the height of the symbol.
    pub size: Mil,
    /// The pins.
    pub pins: Vec<LegacySheetPin>,
    /// The line of `$Sheet`.
    pub line: usize,
}

/// One sheet of a schematic.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LegacySheet {
    /// The name of the file this sheet was read from.
    pub file: String,
    /// The name of the sheet symbol that uses it, empty for the first sheet.
    pub name: String,
    /// How many sheets are above it (0 for the first sheet).
    pub depth: usize,
    /// The index of the sheet that uses it, `None` for the first sheet.
    pub parent: Option<usize>,
    /// The index of the sheet symbol of the parent that uses it.
    pub parent_symbol: usize,
    /// The timestamps of the sheet symbols down to this sheet (`/A/B`), empty for the first.
    pub path: String,
    /// The version of the file.
    pub version: u32,
    /// The libraries the file lists (`LIBS:`).
    pub libraries: Vec<String>,
    /// The paper (`A4`, `User`).
    pub paper: String,
    /// The width and the height of the paper.
    pub paper_size: Mil,
    /// The number of this sheet and of all the sheets, as the file says.
    pub sheet_number: (u32, u32),
    /// The title of the title block.
    pub title: String,
    /// The date of the title block.
    pub date: String,
    /// The revision of the title block.
    pub revision: String,
    /// The company of the title block.
    pub company: String,
    /// The comments of the title block.
    pub comments: Vec<String>,
    /// The placed symbols.
    pub components: Vec<LegacyComponent>,
    /// The wires, buses, notes lines and entries.
    pub segments: Vec<LegacySegment>,
    /// The junctions (`Connection ~`).
    pub junctions: Vec<Mil>,
    /// The no-connect marks.
    pub no_connects: Vec<Mil>,
    /// The labels and notes.
    pub labels: Vec<LegacyLabel>,
    /// The sheet symbols.
    pub sheet_refs: Vec<LegacySheetRef>,
    /// What was wrong in the file, in order.
    pub findings: Vec<KicadError>,
    /// The findings that were not listed because of `max_diagnostics`.
    pub suppressed: usize,
    /// The lines that are not known, by name.
    pub ignored: BTreeMap<String, usize>,
}

/// The sheets of a schematic read through their sheet symbols.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LegacySchematic {
    /// The sheets in the order of the hierarchy: the first sheet, then each sheet followed by the
    /// sheets below it.
    pub sheets: Vec<LegacySheet>,
    /// What was wrong with the hierarchy (a sheet that is missing, that is its own ancestor, that
    /// cannot be read or that is over a limit).
    pub findings: Vec<KicadError>,
    /// The findings of the hierarchy that were not listed because of `max_diagnostics`.
    pub suppressed: usize,
}

impl LegacySchematic {
    /// The number of placed symbols of all the sheets.
    pub fn component_count(&self) -> usize {
        self.sheets.iter().map(|s| s.components.len()).sum()
    }

    /// The number of findings of the hierarchy and of every sheet.
    pub fn finding_count(&self) -> usize {
        self.findings.len()
            + self.suppressed
            + self
                .sheets
                .iter()
                .map(|s| s.findings.len() + s.suppressed)
                .sum::<usize>()
    }
}

fn truncated(reader: &LineReader, open: usize) -> KicadError {
    KicadError::Truncated {
        line: reader.line_number(),
        column: 1,
        open,
    }
}

fn room(len: usize, what: &str, settings: &KicadSettings, line: usize) -> Result<(), KicadError> {
    if len >= settings.max_items {
        return Err(over(what, len + 1, settings.max_items, line));
    }
    Ok(())
}

fn point(x: Option<&String>, y: Option<&String>) -> Option<Mil> {
    Some((int(x?)?, int(y?)?))
}

/// The next line of a block, or the error of a block that is cut. A line that opens another block
/// or ends the file means that the block was never closed.
fn block_line<'a>(
    reader: &mut LineReader<'a>,
    closer: &str,
    what: &str,
) -> Result<Option<(usize, &'a str)>, KicadError> {
    loop {
        let Some((n, raw)) = reader.next_line()? else {
            return Err(truncated(reader, 1));
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == closer {
            return Ok(None);
        }
        if trimmed.starts_with('$') && !raw.starts_with(char::is_whitespace) {
            return Err(KicadError::Syntax {
                line: n,
                column: 1,
                reason: format!("a {what} block is not closed before `{trimmed}`"),
            });
        }
        return Ok(Some((n, raw)));
    }
}

fn parse_descr(
    head: &[String],
    reader: &mut LineReader,
    sheet: &mut LegacySheet,
    notes: &mut Notes,
    line: usize,
) -> Result<(), KicadError> {
    sheet.paper = head.get(1).cloned().unwrap_or_default();
    match (
        head.get(2).and_then(|x| int(x)),
        head.get(3).and_then(|y| int(y)),
    ) {
        (Some(w), Some(h)) => sheet.paper_size = (w, h),
        _ => notes.invalid(
            line,
            "paper",
            "the width and the height are not whole numbers",
        ),
    }
    while let Some((n, raw)) = block_line(reader, "$EndDescr", "$Descr")? {
        let w = match tokens(raw) {
            Ok(w) => w,
            Err(reason) => {
                notes.invalid(n, "line of the title block", reason);
                continue;
            }
        };
        let Some(key) = w.first().map(String::as_str) else {
            continue;
        };
        let text = w.get(1).cloned().unwrap_or_default();
        match key {
            "Sheet" => match (
                w.get(1).and_then(|a| count(a)),
                w.get(2).and_then(|b| count(b)),
            ) {
                (Some(a), Some(b)) => sheet.sheet_number = (a, b),
                _ => notes.invalid(n, "sheet numbers", "two whole numbers expected"),
            },
            "Title" => sheet.title = text,
            "Date" => sheet.date = text,
            "Rev" => sheet.revision = text,
            "Comp" => sheet.company = text,
            "encoding" => {
                if !text.eq_ignore_ascii_case("utf-8") {
                    notes.invalid(n, "encoding", "the file says it is not UTF-8");
                }
            }
            other if other.starts_with("Comment") => sheet.comments.push(text),
            other => notes.ignore(&format!("$Descr {other}")),
        }
    }
    Ok(())
}

fn parse_field(w: &[String], line: usize, notes: &mut Notes) -> Option<LegacyField> {
    if w.len() < 7 {
        notes.invalid(line, "field", "fewer than the seven words of a field");
        return None;
    }
    let (Some(index), Some(at), Some(size)) = (count(&w[1]), point(w.get(4), w.get(5)), int(&w[6]))
    else {
        notes.invalid(
            line,
            "field",
            "the number, the place or the size is not a number",
        );
        return None;
    };
    let flags = w
        .get(7)
        .and_then(|f| u32::from_str_radix(f, 16).ok())
        .unwrap_or(0);
    Some(LegacyField {
        index,
        text: w[2].clone(),
        name: w.get(10).cloned().unwrap_or_default(),
        at,
        size,
        visible: flags & 1 == 0,
    })
}

/// The text between `marker` and the next quote.
fn quoted_after(line: &str, marker: &str) -> Option<String> {
    let rest = &line[line.find(marker)? + marker.len()..];
    Some(rest[..rest.find('"')?].to_owned())
}

fn parse_comp(
    reader: &mut LineReader,
    sheet: &mut LegacySheet,
    notes: &mut Notes,
    settings: &KicadSettings,
    total: &mut usize,
    line: usize,
) -> Result<(), KicadError> {
    let mut c = LegacyComponent {
        line,
        ..LegacyComponent::default()
    };
    let mut named = false;
    while let Some((n, raw)) = block_line(reader, "$EndComp", "$Comp")? {
        if raw.starts_with(char::is_whitespace) {
            // the place (three numbers, not kept) and the matrix of the symbol
            let numbers: Vec<Option<i64>> = raw.split_whitespace().map(int).collect();
            if let [Some(a), Some(b), Some(c2), Some(d)] = numbers[..] {
                if [a, b, c2, d].iter().all(|v| (-1..=1).contains(v)) {
                    c.matrix = Some([a, b, c2, d]);
                }
            }
            continue;
        }
        let w = match tokens(raw) {
            Ok(w) => w,
            Err(reason) => {
                notes.invalid(n, "line of a symbol", reason);
                continue;
            }
        };
        let Some(key) = w.first().map(String::as_str) else {
            continue;
        };
        match key {
            "L" => {
                if w.len() < 3 {
                    notes.invalid(n, "symbol name", "the name and the reference are needed");
                    continue;
                }
                named = true;
                match w[1].split_once(':') {
                    Some((lib, name)) => {
                        c.library = lib.to_owned();
                        c.name = name.to_owned();
                    }
                    None => c.name = w[1].clone(),
                }
                c.reference = w[2].clone();
            }
            "U" => match (
                w.get(1).and_then(|u| count(u)),
                w.get(2).and_then(|v| count(v)),
            ) {
                (Some(unit), Some(convert)) => {
                    c.unit = unit;
                    c.convert = convert;
                    c.timestamp = w.get(3).cloned().unwrap_or_default();
                }
                _ => notes.invalid(n, "symbol unit", "the unit and the style are not numbers"),
            },
            "P" => match point(w.get(1), w.get(2)) {
                Some(at) => c.at = at,
                None => notes.invalid(n, "symbol place", "two whole numbers expected"),
            },
            "AR" => {
                c.alternate_references += 1;
                if let (Some(path), Some(reference)) =
                    (quoted_after(raw, "Path=\""), quoted_after(raw, "Ref=\""))
                {
                    room(
                        c.sheet_references.len(),
                        "the number of references of a symbol",
                        settings,
                        n,
                    )?;
                    c.sheet_references.push((path, reference));
                }
            }
            "F" => {
                if let Some(field) = parse_field(&w, n, notes) {
                    room(
                        c.fields.len(),
                        "the number of fields of a symbol",
                        settings,
                        n,
                    )?;
                    c.fields.push(field);
                }
            }
            other => notes.ignore(&format!("$Comp {other}")),
        }
    }
    if !named {
        notes.invalid(
            line,
            "symbol",
            "the block has no `L` line, so no name and no reference",
        );
    }
    *total += 1;
    if *total > settings.legacy_max_components {
        return Err(over(
            "the number of components",
            *total,
            settings.legacy_max_components,
            line,
        ));
    }
    sheet.components.push(c);
    Ok(())
}

fn parse_sheet_ref(
    reader: &mut LineReader,
    notes: &mut Notes,
    settings: &KicadSettings,
    line: usize,
) -> Result<LegacySheetRef, KicadError> {
    let mut s = LegacySheetRef {
        line,
        ..LegacySheetRef::default()
    };
    while let Some((n, raw)) = block_line(reader, "$EndSheet", "$Sheet")? {
        let w = match tokens(raw) {
            Ok(w) => w,
            Err(reason) => {
                notes.invalid(n, "line of a sheet", reason);
                continue;
            }
        };
        let Some(key) = w.first().map(String::as_str) else {
            continue;
        };
        match key {
            "S" => match (point(w.get(1), w.get(2)), point(w.get(3), w.get(4))) {
                (Some(at), Some(size)) => {
                    s.at = at;
                    s.size = size;
                }
                _ => notes.invalid(n, "sheet box", "four whole numbers expected"),
            },
            "U" => s.timestamp = w.get(1).cloned().unwrap_or_default(),
            "F0" => s.name = w.get(1).cloned().unwrap_or_default(),
            "F1" => s.file = w.get(1).cloned().unwrap_or_default(),
            k if k.len() > 1
                && k.starts_with('F')
                && k[1..].bytes().all(|b| b.is_ascii_digit()) =>
            {
                match (w.get(1), w.get(2), w.get(3), point(w.get(4), w.get(5))) {
                    (Some(name), Some(io), Some(side), Some(at)) => {
                        room(s.pins.len(), "the number of pins of a sheet", settings, n)?;
                        s.pins.push(LegacySheetPin {
                            name: name.clone(),
                            io: io.clone(),
                            side: side.clone(),
                            at,
                        });
                    }
                    _ => notes.invalid(n, "sheet pin", "name, type, side and place are needed"),
                }
            }
            other => notes.ignore(&format!("$Sheet {other}")),
        }
    }
    if s.file.is_empty() {
        notes.invalid(line, "sheet", "the symbol names no file");
    }
    Ok(s)
}

/// The record of a line or an entry: the second line holds the two ends.
fn parse_segment(
    kind: LegacyLineKind,
    reader: &mut LineReader,
    sheet: &mut LegacySheet,
    notes: &mut Notes,
    settings: &KicadSettings,
    line: usize,
) -> Result<(), KicadError> {
    let Some((n, raw)) = reader.next_line()? else {
        return Err(truncated(reader, 1));
    };
    let ends = tokens(raw)
        .ok()
        .and_then(|w| Some((point(w.first(), w.get(1))?, point(w.get(2), w.get(3))?)));
    match ends {
        Some((from, to)) => {
            room(
                sheet.segments.len(),
                "the number of lines of the drawing",
                settings,
                n,
            )?;
            sheet.segments.push(LegacySegment {
                kind,
                from,
                to,
                line,
            });
        }
        None => notes.invalid(n, "line of the drawing", "four whole numbers expected"),
    }
    Ok(())
}

fn parse_text(
    w: &[String],
    reader: &mut LineReader,
    sheet: &mut LegacySheet,
    notes: &mut Notes,
    settings: &KicadSettings,
    line: usize,
) -> Result<(), KicadError> {
    // the text is on the next line, whatever the kind
    let Some((_, raw)) = reader.next_line()? else {
        return Err(truncated(reader, 1));
    };
    let kind = match w.get(1).map(String::as_str) {
        Some("Label") => LegacyLabelKind::Local,
        Some("GLabel") => LegacyLabelKind::Global,
        Some("HLabel") => LegacyLabelKind::Hierarchical,
        Some("Notes") => LegacyLabelKind::Notes,
        other => {
            notes.ignore(&format!("Text {}", other.unwrap_or("")));
            return Ok(());
        }
    };
    let (Some(at), Some(orientation), Some(size)) = (
        point(w.get(2), w.get(3)),
        w.get(4).and_then(|o| int(o)),
        w.get(5).and_then(|s| int(s)),
    ) else {
        notes.invalid(
            line,
            "text",
            "the place, the direction and the size are not numbers",
        );
        return Ok(());
    };
    let shape = if matches!(
        kind,
        LegacyLabelKind::Global | LegacyLabelKind::Hierarchical
    ) {
        w.get(6).cloned().unwrap_or_default()
    } else {
        String::new()
    };
    room(
        sheet.labels.len(),
        "the number of texts of the drawing",
        settings,
        line,
    )?;
    sheet.labels.push(LegacyLabel {
        kind,
        text: unescape(raw),
        at,
        orientation,
        size,
        shape,
        line,
    });
    Ok(())
}

/// Skips a block that is not known, up to its end line.
fn skip_block(reader: &mut LineReader, name: &str, notes: &mut Notes) -> Result<(), KicadError> {
    let end = format!("$End{}", name.trim_start_matches('$'));
    loop {
        let Some((_, raw)) = reader.next_line()? else {
            return Err(truncated(reader, 1));
        };
        if raw.trim().eq_ignore_ascii_case(&end) {
            notes.ignore(name);
            return Ok(());
        }
    }
}

fn parse_sheet(
    text: &str,
    file: &str,
    settings: &KicadSettings,
    total: &mut usize,
) -> Result<LegacySheet, KicadError> {
    let mut reader = LineReader::new(text, settings);
    let header = loop {
        match reader.next_line()? {
            None => {
                return Err(KicadError::NotKicad {
                    expected: "a schematic of KiCad 5 or older (EESchema Schematic File Version)"
                        .to_owned(),
                    found: "an empty file".to_owned(),
                })
            }
            Some((_, l)) if l.trim().is_empty() => {}
            Some((_, l)) => break l,
        }
    };
    let head = tokens(header).unwrap_or_default();
    let version = if head.len() >= 5
        && head[0] == "EESchema"
        && head[1] == "Schematic"
        && head[2] == "File"
        && head[3] == "Version"
    {
        count(&head[4])
    } else {
        None
    };
    let Some(version) = version else {
        return Err(KicadError::NotKicad {
            expected: "a schematic of KiCad 5 or older (EESchema Schematic File Version N)"
                .to_owned(),
            found: "a file that does not start with it".to_owned(),
        });
    };
    let mut notes = Notes::new(settings);
    if !TESTED_VERSIONS.contains(&version) {
        notes.add(KicadError::Version {
            found: version.to_string(),
            detail: "the versions that the tests cover are 2 to 5; the file is read as they are"
                .to_owned(),
        });
    }
    let mut sheet = LegacySheet {
        file: file.to_owned(),
        version,
        ..LegacySheet::default()
    };
    let mut ended = false;
    while let Some((n, raw)) = reader.next_line()? {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if raw.starts_with(char::is_whitespace) {
            notes.ignore("(indented line)");
            continue;
        }
        let w = match tokens(raw) {
            Ok(w) => w,
            Err(reason) => {
                notes.invalid(n, "line", reason);
                continue;
            }
        };
        let Some(key) = w.first().map(String::as_str) else {
            continue;
        };
        if let Some(lib) = key.strip_prefix("LIBS:") {
            room(
                sheet.libraries.len(),
                "the number of libraries",
                settings,
                n,
            )?;
            sheet.libraries.push(lib.to_owned());
            continue;
        }
        match key {
            "EELAYER" => {}
            "$Descr" => parse_descr(&w, &mut reader, &mut sheet, &mut notes, n)?,
            "$Comp" => parse_comp(&mut reader, &mut sheet, &mut notes, settings, total, n)?,
            "$Sheet" => {
                let r = parse_sheet_ref(&mut reader, &mut notes, settings, n)?;
                room(sheet.sheet_refs.len(), "the number of sheets", settings, n)?;
                sheet.sheet_refs.push(r);
            }
            "$EndSCHEMATC" => {
                ended = true;
                break;
            }
            "Wire" | "Entry" => {
                let kind = match (key, w.get(1).map(String::as_str)) {
                    ("Wire", Some("Wire")) => Some(LegacyLineKind::Wire),
                    ("Wire", Some("Bus")) => Some(LegacyLineKind::Bus),
                    ("Wire", Some("Notes")) => Some(LegacyLineKind::Notes),
                    ("Entry", Some("Wire")) => Some(LegacyLineKind::WireEntry),
                    ("Entry", Some("Bus")) => Some(LegacyLineKind::BusEntry),
                    _ => None,
                };
                match kind {
                    Some(kind) => {
                        parse_segment(kind, &mut reader, &mut sheet, &mut notes, settings, n)?;
                    }
                    None => notes.ignore(&format!("{key} {}", w.get(1).map_or("", String::as_str))),
                }
            }
            "Connection" | "NoConn" => match point(w.get(2), w.get(3)) {
                Some(p) => {
                    let list = if key == "NoConn" {
                        &mut sheet.no_connects
                    } else {
                        &mut sheet.junctions
                    };
                    room(
                        list.len(),
                        "the number of marks of the drawing",
                        settings,
                        n,
                    )?;
                    list.push(p);
                }
                None => notes.invalid(n, "mark", "the place is not two whole numbers"),
            },
            "Text" => parse_text(&w, &mut reader, &mut sheet, &mut notes, settings, n)?,
            other if other.starts_with('$') && !other.starts_with("$End") => {
                skip_block(&mut reader, other, &mut notes)?;
            }
            other => notes.ignore(other),
        }
    }
    if !ended {
        return Err(truncated(&reader, 0));
    }
    sheet.findings = notes.findings;
    sheet.suppressed = notes.suppressed;
    sheet.ignored = notes.ignored;
    Ok(sheet)
}

/// Reads one sheet of a schematic of KiCad 5 or older: the sheet symbols it holds are listed and
/// not followed.
pub fn read_legacy_schematic(
    bytes: &[u8],
    settings: &KicadSettings,
) -> Result<LegacySheet, KicadError> {
    let text = strict_text(bytes, settings)?;
    parse_sheet(text, "", settings, &mut 0)
}

fn key_of(name: &str) -> String {
    name.replace('\\', "/").to_ascii_lowercase()
}

struct Pending {
    file: String,
    name: String,
    parent: usize,
    depth: usize,
    trail: Vec<String>,
    symbol: usize,
    path: String,
}

fn children(sheet: &LegacySheet, index: usize, depth: usize, trail: &[String]) -> Vec<Pending> {
    sheet
        .sheet_refs
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, r)| !r.file.is_empty())
        .map(|(symbol, r)| Pending {
            symbol,
            path: format!("{}/{}", sheet.path, r.timestamp),
            file: r.file.clone(),
            name: r.name.clone(),
            parent: index,
            depth,
            trail: trail.to_vec(),
        })
        .collect()
}

/// Reads a schematic of KiCad 5 or older with the sheets its sheet symbols name. `loader` gives
/// the bytes of a sheet from the name written in the file (and `None` when there is no such file);
/// a name that leaves the folder is not asked for. `root_name` is the name of the first sheet,
/// which a sheet below it may not name again.
///
/// The number of sheets (`max_sheets`), their depth (`max_sheet_depth`) and the number of
/// components of all of them (`legacy_max_components`) are limited: the first is a finding and the
/// sheets left over are not read, the last is an error. A sheet that is missing, that cannot be
/// read or that is its own ancestor is a finding and the rest is still read.
pub fn read_legacy_schematic_tree(
    bytes: &[u8],
    root_name: &str,
    settings: &KicadSettings,
    loader: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
) -> Result<LegacySchematic, KicadError> {
    let mut total = 0usize;
    let text = strict_text(bytes, settings)?;
    let root = parse_sheet(text, root_name, settings, &mut total)?;
    let mut notes = Notes::new(settings);
    let mut sheets = vec![root];
    let root_trail = vec![key_of(root_name)];
    let mut stack = children(&sheets[0], 0, 1, &root_trail);
    while let Some(p) = stack.pop() {
        if sheets.len() >= settings.max_sheets {
            notes.add(over(
                "the number of sheets",
                sheets.len() + 1,
                settings.max_sheets,
                0,
            ));
            break;
        }
        if p.depth > settings.max_sheet_depth {
            notes.add(over(
                "the depth of the sheets",
                p.depth,
                settings.max_sheet_depth,
                0,
            ));
            continue;
        }
        if !is_safe_relative_name(&p.file) {
            notes.add(KicadError::InvalidValue {
                line: 0,
                column: 0,
                what: "sheet file".to_owned(),
                reason: "the name leaves the folder of the schematic; it is not read".to_owned(),
            });
            continue;
        }
        let key = key_of(&p.file);
        if p.trail.contains(&key) {
            notes.add(KicadError::InvalidValue {
                line: 0,
                column: 0,
                what: "sheet file".to_owned(),
                reason: format!(
                    "`{}` is already open above this sheet; it is not entered again",
                    p.file.chars().take(80).collect::<String>()
                ),
            });
            continue;
        }
        let Some(sheet_bytes) = loader(&p.file) else {
            notes.add(KicadError::ProjectFile {
                what: p.file.chars().take(80).collect(),
                detail: "the file of the sheet is not there".to_owned(),
            });
            continue;
        };
        let parsed = strict_text(&sheet_bytes, settings)
            .and_then(|t| parse_sheet(t, &p.file, settings, &mut total));
        let mut sheet = match parsed {
            Ok(sheet) => sheet,
            Err(e @ KicadError::Limit { .. }) => return Err(e),
            Err(e) => {
                notes.add(KicadError::ProjectFile {
                    what: p.file.chars().take(80).collect(),
                    detail: format!("{} ({})", e, e.code()),
                });
                continue;
            }
        };
        sheet.name = p.name.clone();
        sheet.depth = p.depth;
        sheet.parent = Some(p.parent);
        sheet.parent_symbol = p.symbol;
        sheet.path = p.path.clone();
        let index = sheets.len();
        let mut trail = p.trail.clone();
        trail.push(key);
        let below = children(&sheet, index, p.depth + 1, &trail);
        sheets.push(sheet);
        stack.extend(below);
    }
    Ok(LegacySchematic {
        sheets,
        findings: notes.findings,
        suppressed: notes.suppressed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "EESchema Schematic File Version 4\nEELAYER 30 0\nEELAYER END\n";
    const END: &str = "$EndSCHEMATC\n";

    fn settings() -> KicadSettings {
        KicadSettings::default()
    }

    fn sheet_text(body: &str) -> String {
        format!("{HEAD}{body}{END}")
    }

    fn read(body: &str) -> LegacySheet {
        read_legacy_schematic(sheet_text(body).as_bytes(), &settings()).unwrap()
    }

    const COMP: &str = "$Comp\nL Device:R R1\nU 1 1 5A000001\nP 4000 3000\nF 0 \"R1\" H 4030 3050 50  0000 L CNN\nF 1 \"10k\" H 4030 2950 50  0000 L CNN\nF 2 \"Resistor_SMD:R_0603\" V 3930 3000 50  0001 C CNN\nF 3 \"~\" H 4000 3000 50  0001 C CNN\n\t1    4000 3000\n\t1    0    0    -1  \n$EndComp\n";

    #[test]
    fn the_header_the_title_block_and_the_libraries_are_read() {
        let s = read_legacy_schematic(
            "\u{feff}EESchema Schematic File Version 2  date Mon 01 Jan 2000\nLIBS:power\nLIBS:device\nEELAYER 25 0\nEELAYER END\n$Descr A4 11693 8268\nencoding utf-8\nSheet 2 5\nTitle \"Power \\\"stage\\\"\"\nDate \"2000-01-01\"\nRev \"B\"\nComp \"Acme\"\nComment1 \"first\"\nComment2 \"\"\n$EndDescr\n$EndSCHEMATC\n"
                .as_bytes(),
            &settings(),
        )
        .unwrap();
        assert_eq!(s.version, 2);
        assert_eq!(s.libraries, vec!["power", "device"]);
        assert_eq!((s.paper.as_str(), s.paper_size), ("A4", (11693, 8268)));
        assert_eq!(s.sheet_number, (2, 5));
        assert_eq!(s.title, "Power \"stage\"");
        assert_eq!((s.date.as_str(), s.revision.as_str()), ("2000-01-01", "B"));
        assert_eq!(s.company, "Acme");
        assert_eq!(s.comments, vec!["first", ""]);
        assert!(s.findings.is_empty());
        assert!(s.ignored.is_empty());
    }

    #[test]
    fn a_placed_symbol_is_read_with_its_fields() {
        let s = read(COMP);
        assert_eq!(s.components.len(), 1);
        let c = &s.components[0];
        assert_eq!(
            (c.library.as_str(), c.name.as_str(), c.reference.as_str()),
            ("Device", "R", "R1")
        );
        assert_eq!(
            (c.unit, c.convert, c.timestamp.as_str()),
            (1, 1, "5A000001")
        );
        assert_eq!(c.at, (4000, 3000));
        assert_eq!(c.fields.len(), 4);
        assert_eq!(c.value(), "10k");
        assert_eq!(c.footprint(), "Resistor_SMD:R_0603");
        assert!(c.field(0).unwrap().visible);
        assert!(!c.field(2).unwrap().visible);
        assert_eq!(c.field(0).unwrap().at, (4030, 3050));
        assert_eq!(c.line, 4);
        assert!(!c.is_power());
        assert!(s.findings.is_empty());
    }

    #[test]
    fn a_symbol_of_version_2_has_no_library_and_a_power_symbol_is_told() {
        let s = read("$Comp\nL VCC #PWR01\nU 1 1 5A000002\nP 1 2\nF 0 \"#PWR01\" H 1 2 50 0001 C CNN\n$EndComp\n");
        let c = &s.components[0];
        assert_eq!((c.library.as_str(), c.name.as_str()), ("", "VCC"));
        assert!(c.is_power());
    }

    #[test]
    fn fields_with_quotes_escapes_and_a_name_are_kept_as_written() {
        let s = read("$Comp\nL Lib:X U1\nU 1 1 1\nP 0 0\nF 0 \"U1\" H 0 0 50 0000 C CNN\nF 1 \"say \\\"hi\\\" \\\\ now\" H 0 0 50 0000 C CNN\nF 4 \"a b\" H 0 0 50 0001 C CNN \"My field\"\n$EndComp\n");
        let c = &s.components[0];
        assert_eq!(c.value(), "say \"hi\" \\ now");
        let f = c.field(4).unwrap();
        assert_eq!((f.text.as_str(), f.name.as_str()), ("a b", "My field"));
        assert!(s.findings.is_empty());
    }

    #[test]
    fn the_alternate_references_and_the_matrix_lines_are_known_lines() {
        let s = read("$Comp\nL Device:C C1\nU 1 1 1\nP 1 1\nAR Path=\"/5A\" Ref=\"C1\" Part=\"1\" \nAR Path=\"/5B\" Ref=\"C9\" Part=\"1\" \nF 0 \"C1\" H 1 1 50 0000 C CNN\n\t1 1 1\n\t1 0 0 -1\n$EndComp\n");
        assert_eq!(s.components[0].alternate_references, 2);
        assert!(s.ignored.is_empty());
        assert!(s.findings.is_empty());
    }

    #[test]
    fn wires_buses_entries_junctions_and_no_connects_are_read() {
        let s = read("Wire Wire Line\n\t100 200 300 200\nWire Bus Line\n\t0 0 0 900\nWire Notes Line\n\t1 1 2 2\nEntry Wire Line\n\t10 20 30 40\nEntry Bus Bus\n\t5 5 6 6\nConnection ~ 300 200\nNoConn ~ 7 8\n");
        let kinds: Vec<LegacyLineKind> = s.segments.iter().map(|g| g.kind).collect();
        assert_eq!(
            kinds,
            vec![
                LegacyLineKind::Wire,
                LegacyLineKind::Bus,
                LegacyLineKind::Notes,
                LegacyLineKind::WireEntry,
                LegacyLineKind::BusEntry
            ]
        );
        assert_eq!(s.segments[0].from, (100, 200));
        assert_eq!(s.segments[0].to, (300, 200));
        assert_eq!(s.junctions, vec![(300, 200)]);
        assert_eq!(s.no_connects, vec![(7, 8)]);
        assert!(s.findings.is_empty());
    }

    #[test]
    fn the_four_kinds_of_text_are_read_with_their_escapes() {
        let s = read("Text Label 100 200 0 60 ~ 0\nSDA\nText GLabel 300 400 2 50 Input ~ 0\nRESET\nText HLabel 1 2 1 50 BiDi ~ 0\nbus\nText Notes 5 6 0 60 ~ 0\nline one\\nline \\\\ two\nText Label 1 1 0 60 Italic 0\n~RST\n");
        let kinds: Vec<LegacyLabelKind> = s.labels.iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            vec![
                LegacyLabelKind::Local,
                LegacyLabelKind::Global,
                LegacyLabelKind::Hierarchical,
                LegacyLabelKind::Notes,
                LegacyLabelKind::Local
            ]
        );
        assert_eq!(s.labels[0].text, "SDA");
        assert_eq!(
            (s.labels[1].shape.as_str(), s.labels[1].orientation),
            ("Input", 2)
        );
        assert_eq!(s.labels[2].shape, "BiDi");
        assert_eq!(s.labels[3].text, "line one\nline \\ two");
        assert_eq!(s.labels[3].shape, "");
        assert_eq!(s.labels[4].text, "~RST");
        assert_eq!(s.labels[0].at, (100, 200));
        assert_eq!(s.labels[0].size, 60);
    }

    #[test]
    fn a_sheet_symbol_is_read_with_its_pins() {
        let s = read("$Sheet\nS 1525 1075 550  350 \nU 5DF70AC8\nF0 \"emitter\" 50\nF1 \"emitter.sch\" 50\nF2 \"LED_PWR\" I L 1525 1175 50 \nF3 \"LED GND\" O R 2075 1325 50 \n$EndSheet\n");
        assert_eq!(s.sheet_refs.len(), 1);
        let r = &s.sheet_refs[0];
        assert_eq!(
            (r.name.as_str(), r.file.as_str()),
            ("emitter", "emitter.sch")
        );
        assert_eq!(r.timestamp, "5DF70AC8");
        assert_eq!((r.at, r.size), ((1525, 1075), (550, 350)));
        assert_eq!(r.pins.len(), 2);
        assert_eq!(r.pins[1].name, "LED GND");
        assert_eq!((r.pins[1].io.as_str(), r.pins[1].side.as_str()), ("O", "R"));
        assert_eq!(r.pins[0].at, (1525, 1175));
        assert!(s.findings.is_empty());
    }

    #[test]
    fn a_sheet_symbol_without_a_file_is_a_finding() {
        let s = read("$Sheet\nS 1 1 2 2\nU 1\nF0 \"x\" 50\n$EndSheet\n");
        assert_eq!(s.findings.len(), 1);
        assert_eq!(s.findings[0].code(), "PHOENIX-KICAD-005");
    }

    #[test]
    fn unknown_lines_blocks_and_records_are_counted_by_name() {
        let s = read("Kmarq B 100 100 \"x\"\nKmarq B 1 1 \"y\"\n\t1 2 3\n$Bitmap\nPos 1 2\nScale 1\n$EndBitmap\nEntry Foo Bar\n\t1 2 3 4\nText Strange 1 2 0 60 ~ 0\nhidden text\n");
        assert_eq!(s.ignored["Kmarq"], 2);
        assert_eq!(s.ignored["(indented line)"], 2);
        assert_eq!(s.ignored["$Bitmap"], 1);
        assert_eq!(s.ignored["Entry Foo"], 1);
        assert_eq!(s.ignored["Text Strange"], 1);
        assert!(!s.ignored.contains_key("hidden"));
        assert!(s.findings.is_empty());
    }

    #[test]
    fn bad_numbers_are_findings_with_their_line_and_the_rest_is_read() {
        let s = read("Wire Wire Line\n\t1 2 x 4\nConnection ~ 1\nNoConn ~ a b\nText Label 1 2 0 q ~ 0\nlabel\nConnection ~ 5 6\n");
        assert_eq!(s.findings.len(), 4);
        assert!(s.findings.iter().all(|f| f.code() == "PHOENIX-KICAD-005"));
        assert_eq!(s.junctions, vec![(5, 6)]);
        assert_eq!(s.findings[0].position().0, 5);
    }

    #[test]
    fn a_version_outside_the_tested_range_is_a_finding_and_is_read() {
        let s = read_legacy_schematic(
            b"EESchema Schematic File Version 7\n$EndSCHEMATC\n",
            &settings(),
        )
        .unwrap();
        assert_eq!(s.version, 7);
        assert_eq!(s.findings.len(), 1);
        assert_eq!(s.findings[0].code(), "PHOENIX-KICAD-009");
    }

    #[test]
    fn a_bad_or_missing_header_is_refused() {
        for bytes in [
            &b""[..],
            b"   \n\n",
            b"hello\n",
            b"EESchema Schematic File\n",
            b"EESchema Schematic File Version\n",
            b"EESchema Schematic File Version x\n",
            b"EESchema Schematic File Version -1\n",
            b"(kicad_sch (version 20230121))",
            b"PCBNEW-BOARD Version 1\n",
        ] {
            let e = read_legacy_schematic(bytes, &settings()).unwrap_err();
            assert_eq!(e.code(), "PHOENIX-KICAD-003", "{bytes:?}");
        }
    }

    #[test]
    fn a_file_that_ends_early_is_truncated_at_every_cut() {
        let full = sheet_text(&format!(
            "{COMP}Wire Wire Line\n\t1 2 3 4\nText Label 1 2 0 60 ~ 0\nA\n$Sheet\nS 1 1 2 2\nU 1\nF0 \"a\" 50\nF1 \"a.sch\" 50\n$EndSheet\n"
        ));
        assert!(read_legacy_schematic(full.as_bytes(), &settings()).is_ok());
        let marker = "$EndSCHEMATC";
        let at = full.find(marker).unwrap();
        let mut ends_checked = 0;
        for cut in 0..full.len() {
            if !full.is_char_boundary(cut) {
                continue;
            }
            let part = &full.as_bytes()[..cut];
            match read_legacy_schematic(part, &settings()) {
                Ok(_) => assert!(cut > at, "a cut at {cut} was accepted"),
                Err(e) => {
                    assert!(
                        matches!(
                            e.code(),
                            "PHOENIX-KICAD-003" | "PHOENIX-KICAD-004" | "PHOENIX-KICAD-001"
                        ),
                        "{cut}: {e}"
                    );
                    ends_checked += 1;
                }
            }
        }
        assert!(ends_checked > 100);
    }

    #[test]
    fn a_block_that_is_not_closed_before_the_next_one_is_a_syntax_error() {
        let e = read_legacy_schematic(
            sheet_text("$Comp\nL Device:R R1\n$Comp\nL Device:R R2\n$EndComp\n").as_bytes(),
            &settings(),
        )
        .unwrap_err();
        assert_eq!(e.code(), "PHOENIX-KICAD-001");
        assert_eq!(e.position().0, 6);
    }

    #[test]
    fn the_encodings_that_are_not_accepted_are_refused() {
        let text = sheet_text("Text Label 1 2 0 60 ~ 0\ncaf\u{e9}\n");
        let latin1: Vec<u8> = text.chars().map(|c| c as u32 as u8).collect();
        assert_eq!(
            read_legacy_schematic(&latin1, &settings())
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-012"
        );
        let mut utf16 = vec![0xFF, 0xFE];
        for u in text.encode_utf16() {
            utf16.extend(u.to_le_bytes());
        }
        assert_eq!(
            read_legacy_schematic(&utf16, &settings())
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-012"
        );
        let mut with_bom = vec![0xEF, 0xBB, 0xBF];
        with_bom.extend(text.as_bytes());
        let s = read_legacy_schematic(&with_bom, &settings()).unwrap();
        assert_eq!(s.labels[0].text, "caf\u{e9}");
    }

    #[test]
    fn crlf_lines_are_read_like_lf_lines() {
        let text = sheet_text(&format!("{COMP}Wire Wire Line\n\t1 2 3 4\n")).replace('\n', "\r\n");
        let s = read_legacy_schematic(text.as_bytes(), &settings()).unwrap();
        assert_eq!(s.components.len(), 1);
        assert_eq!(s.segments.len(), 1);
        assert!(s.findings.is_empty());
    }

    #[test]
    fn the_limits_of_the_settings_are_hard() {
        let many = sheet_text(&COMP.repeat(5));
        let few = KicadSettings {
            legacy_max_components: 4,
            ..settings()
        };
        let e = read_legacy_schematic(many.as_bytes(), &few).unwrap_err();
        assert_eq!(e.code(), "PHOENIX-KICAD-002");
        let items = KicadSettings {
            max_items: 2,
            ..settings()
        };
        let wires = sheet_text(&"Wire Wire Line\n\t1 2 3 4\n".repeat(3));
        assert_eq!(
            read_legacy_schematic(wires.as_bytes(), &items)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let short = KicadSettings {
            legacy_max_line_bytes: 40,
            ..settings()
        };
        let long = sheet_text(&format!("Text Notes 1 1 0 60 ~ 0\n{}\n", "x".repeat(41)));
        match read_legacy_schematic(long.as_bytes(), &short).unwrap_err() {
            KicadError::Limit { line, .. } => assert_eq!(line, 5),
            other => panic!("{other:?}"),
        }
        let small = KicadSettings {
            max_file_bytes: 30,
            ..settings()
        };
        assert_eq!(
            read_legacy_schematic(many.as_bytes(), &small)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
    }

    #[test]
    fn the_findings_are_capped_by_max_diagnostics() {
        let few = KicadSettings {
            max_diagnostics: 3,
            ..settings()
        };
        let text = sheet_text(&"NoConn ~ a b\n".repeat(10));
        let s = read_legacy_schematic(text.as_bytes(), &few).unwrap();
        assert_eq!(s.findings.len(), 3);
        assert_eq!(s.suppressed, 7);
    }

    fn sheet_with(files: &[&str]) -> String {
        let mut body = String::new();
        for (i, f) in files.iter().enumerate() {
            body.push_str(&format!(
                "$Sheet\nS {} 100 500 300\nU 5A00000{i}\nF0 \"s{i}\" 50\nF1 \"{f}\" 50\n$EndSheet\n",
                i * 600
            ));
        }
        sheet_text(&body)
    }

    #[test]
    fn nested_sheets_are_read_in_the_order_of_the_hierarchy() {
        let root = sheet_with(&["a.sch", "b.sch"]);
        let a = sheet_with(&["a1.sch"]);
        let leaf = sheet_text(COMP);
        let t = {
            let files = [
                ("a.sch".to_owned(), a),
                ("a1.sch".to_owned(), leaf.clone()),
                ("b.sch".to_owned(), leaf),
            ];
            let mut loader = |name: &str| {
                files
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, t)| t.clone().into_bytes())
            };
            read_legacy_schematic_tree(root.as_bytes(), "top.sch", &settings(), &mut loader)
                .unwrap()
        };
        let order: Vec<(&str, usize, Option<usize>)> = t
            .sheets
            .iter()
            .map(|s| (s.file.as_str(), s.depth, s.parent))
            .collect();
        assert_eq!(
            order,
            vec![
                ("top.sch", 0, None),
                ("a.sch", 1, Some(0)),
                ("a1.sch", 2, Some(1)),
                ("b.sch", 1, Some(0))
            ]
        );
        assert_eq!(t.sheets[1].name, "s0");
        assert_eq!(t.component_count(), 2);
        assert_eq!(t.finding_count(), 0);
    }

    #[test]
    fn the_same_file_used_twice_is_read_twice_and_a_cycle_is_not_entered() {
        let root = sheet_with(&["a.sch", "a.sch"]);
        let leaf = sheet_text(COMP);
        let mut loader = |name: &str| (name == "a.sch").then(|| leaf.clone().into_bytes());
        let t = read_legacy_schematic_tree(root.as_bytes(), "top.sch", &settings(), &mut loader)
            .unwrap();
        assert_eq!(t.sheets.len(), 3);
        assert_eq!(t.component_count(), 2);

        // a sheet that names the first sheet, one that names itself and two that name each other
        let to_root = sheet_with(&["TOP.sch"]);
        let to_self = sheet_with(&["self.sch"]);
        let ping = sheet_with(&["pong.sch"]);
        let pong = sheet_with(&["Ping.sch"]);
        for (root_body, files) in [
            (sheet_with(&["r.sch"]), vec![("r.sch", to_root)]),
            (sheet_with(&["self.sch"]), vec![("self.sch", to_self)]),
            (
                sheet_with(&["ping.sch"]),
                vec![("ping.sch", ping), ("pong.sch", pong)],
            ),
        ] {
            let files: Vec<(String, Vec<u8>)> = files
                .into_iter()
                .map(|(n, t)| (n.to_owned(), t.into_bytes()))
                .collect();
            let mut loader = |name: &str| {
                files
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, b)| b.clone())
            };
            let t = read_legacy_schematic_tree(
                root_body.as_bytes(),
                "top.sch",
                &settings(),
                &mut loader,
            )
            .unwrap();
            assert!(t.sheets.len() <= 3, "{}", t.sheets.len());
            assert!(
                t.findings
                    .iter()
                    .any(|f| f.to_string().contains("not entered again")),
                "{:?}",
                t.findings
            );
        }
    }

    #[test]
    fn a_missing_a_hostile_and_a_damaged_sheet_are_findings_and_the_rest_is_read() {
        let root = sheet_with(&["gone.sch", "../up.sch", "bad.sch", "utf16.sch", "ok.sch"]);
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend("x".encode_utf16().flat_map(u16::to_le_bytes));
        let ok = sheet_text(COMP).into_bytes();
        let mut loader = |name: &str| match name {
            "bad.sch" => Some(b"EESchema Schematic File Version 4\n$Comp\n".to_vec()),
            "utf16.sch" => Some(utf16.clone()),
            "ok.sch" => Some(ok.clone()),
            _ => None,
        };
        let t = read_legacy_schematic_tree(root.as_bytes(), "top.sch", &settings(), &mut loader)
            .unwrap();
        assert_eq!(t.sheets.len(), 2);
        assert_eq!(t.findings.len(), 4);
        let codes: Vec<&str> = t.findings.iter().map(KicadError::code).collect();
        assert_eq!(
            codes,
            vec![
                "PHOENIX-KICAD-015",
                "PHOENIX-KICAD-005",
                "PHOENIX-KICAD-015",
                "PHOENIX-KICAD-015"
            ]
        );
        assert!(t.findings[2].to_string().contains("PHOENIX-KICAD-004"));
        assert!(t.findings[3].to_string().contains("PHOENIX-KICAD-012"));
        assert_eq!(t.finding_count(), 4);
    }

    #[test]
    fn the_depth_and_the_number_of_sheets_are_limited() {
        // a chain: top -> s1 -> s2 -> s3 -> s4 -> s5
        let chain: Vec<(String, String)> = (1..=5)
            .map(|i| {
                (
                    format!("s{i}.sch"),
                    sheet_with(&[&format!("s{}.sch", i + 1)]),
                )
            })
            .collect();
        let root = sheet_with(&["s1.sch"]);
        let run = |s: &KicadSettings| {
            let mut loader = |name: &str| {
                chain
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, t)| t.clone().into_bytes())
            };
            read_legacy_schematic_tree(root.as_bytes(), "top.sch", s, &mut loader).unwrap()
        };
        let shallow = KicadSettings {
            max_sheet_depth: 3,
            ..settings()
        };
        let t = run(&shallow);
        assert_eq!(t.sheets.len(), 4);
        assert!(t
            .findings
            .iter()
            .any(|f| f.to_string().contains("the depth of the sheets")));
        let few = KicadSettings {
            max_sheets: 2,
            ..settings()
        };
        let t = run(&few);
        assert_eq!(t.sheets.len(), 2);
        assert!(t
            .findings
            .iter()
            .any(|f| f.to_string().contains("the number of sheets")));
        // a huge depth setting does not make the reading recurse: only max_sheets bounds it
        let deep = KicadSettings {
            max_sheet_depth: usize::MAX,
            ..settings()
        };
        assert_eq!(run(&deep).sheets.len(), 6);
    }

    #[test]
    fn the_components_of_all_the_sheets_count_against_one_limit() {
        let root = sheet_with(&["a.sch", "b.sch"]);
        let leaf = sheet_text(&COMP.repeat(2)).into_bytes();
        let few = KicadSettings {
            legacy_max_components: 3,
            ..settings()
        };
        let mut loader = |_: &str| Some(leaf.clone());
        let e =
            read_legacy_schematic_tree(root.as_bytes(), "top.sch", &few, &mut loader).unwrap_err();
        assert_eq!(e.code(), "PHOENIX-KICAD-002");
    }

    #[test]
    fn hostile_bytes_and_damaged_files_never_panic() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let base = sheet_text(&format!(
            "{COMP}Wire Wire Line\n\t1 2 3 4\nText GLabel 1 2 0 60 Input ~ 0\nA\n$Sheet\nS 1 1 2 2\nU 1\nF0 \"a\" 50\nF1 \"a.sch\" 50\nF2 \"p\" I L 1 1 50\n$EndSheet\n"
        ));
        for _ in 0..3000 {
            let mut bytes = base.clone().into_bytes();
            for _ in 0..(next() % 4) {
                let at = (next() as usize) % bytes.len();
                match next() % 3 {
                    0 => bytes[at] = (next() >> 16) as u8,
                    1 => {
                        bytes.remove(at);
                    }
                    _ => bytes.insert(at, (next() >> 24) as u8),
                }
            }
            let _ = read_legacy_schematic(&bytes, &settings());
            let mut loader = |_: &str| Some(bytes.clone());
            let _ = read_legacy_schematic_tree(&bytes, "t.sch", &settings(), &mut loader);
        }
        for _ in 0..500 {
            let len = (next() % 300) as usize;
            let bytes: Vec<u8> = (0..len).map(|_| (next() >> 20) as u8).collect();
            assert!(read_legacy_schematic(&bytes, &settings()).is_err());
        }
    }
}
