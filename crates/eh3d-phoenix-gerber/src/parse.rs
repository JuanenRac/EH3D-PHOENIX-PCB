// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/parse.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader of Gerber RS-274X files.
//!
//! Read: the format (`FS`) and the units (`MO`), standard apertures (`C`, `R`, `O`, `P`) and
//! macro apertures (`AM`), the polarity (`LPD`, `LPC`), lines, flashes and arcs (`G01`, `G02`,
//! `G03`, `G74`, `G75`), regions (`G36`, `G37`), the attributes (`TF`, `TA`, `TO`, `TD`), step
//! and repeat (`SR`), aperture blocks (`AB`), the aperture transforms (`LM`, `LR`, `LS`) and the
//! old unit codes (`G70`, `G71`). Blocks and repetitions are written out as plain objects while
//! the file is read, so what comes after the reader sees flashes, lines, arcs and regions only.
//! Skipped with a finding: negative image polarity and the obsolete image commands (the file is
//! marked incomplete). Everything is bounded by the settings.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_PI_2, PI};

use crate::codes::{
    Finding, GbrError, Severity, APERTURE_INVALID, ARC_INVALID, COORDINATE_RANGE, FEATURE_SKIPPED,
    FORMAT_INVALID, GERBER_SYNTAX, INPUT_TOO_LARGE, LIMIT_EXCEEDED, MACRO_INVALID, NO_END,
    REGION_INVALID,
};
use crate::macros::instantiate;
use crate::model::{Aperture, ApertureShape, GerberLayer, Item, Units, P};
use crate::settings::{ImportSettings, ZeroOmission};
use crate::transform::Transform;
use crate::units::{decimal_to_nm, integer_to_nm, split_sign};

/// The numbers from here on are not D codes of a file: the reader gives them to the apertures that
/// it makes from a transformed one.
const DERIVED_APERTURES: u32 = 1 << 31;

/// The aperture a derived one comes from, and the transform (`Transform::key`) that made it.
type DerivedKey = (u32, (bool, bool, i64, u64));

/// Drawn objects, each with the index of its set of object attributes.
#[derive(Default)]
struct Objects {
    items: Vec<Item>,
    sets: Vec<usize>,
}

/// A step and repeat that is open: the objects from `start` on are the ones repeated.
#[derive(Clone, Copy)]
struct StepRepeat {
    start: usize,
    columns: u32,
    rows: u32,
    step_x: i64,
    step_y: i64,
}

/// An aperture block that is being defined, with what was set aside while it is.
struct OpenBlock {
    number: u32,
    outer: Objects,
    step: Option<StepRepeat>,
}

/// An object moved to `offset`; a transform is applied about the origin first.
struct Placement {
    offset: P,
    transform: Transform,
    /// True when a dark object becomes clear and the other way round.
    toggle: bool,
}

/// The most findings that one file keeps; the rest are counted out.
const MAX_FINDINGS: usize = 1000;

/// The longest block (a command up to its `*`) that is read, in characters.
const MAX_BLOCK_CHARS: usize = 1 << 20;

struct Block {
    text: String,
    line: usize,
    extended: bool,
}

fn syntax(line: usize, detail: impl Into<String>) -> GbrError {
    GbrError::at(GERBER_SYNTAX, line, detail)
}

/// Cuts the text into blocks: the commands between `%` and `%`, and the data blocks up to `*`.
fn split_blocks(text: &str, settings: &ImportSettings) -> Result<Vec<Block>, GbrError> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut current = String::new();
    let mut in_extended = false;
    let mut start_line = 1usize;
    let mut line = 1usize;
    for c in text.chars() {
        if c == '\n' {
            line += 1;
        }
        if c == '\n' || c == '\r' {
            continue;
        }
        if c == '%' {
            if in_extended {
                blocks.push(Block {
                    text: std::mem::take(&mut current),
                    line: start_line,
                    extended: true,
                });
                in_extended = false;
            } else {
                if !current.trim().is_empty() {
                    return Err(syntax(line, "a data block does not end with '*'"));
                }
                current.clear();
                in_extended = true;
                start_line = line;
            }
        } else if c == '*' && !in_extended {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                blocks.push(Block {
                    text: trimmed.to_owned(),
                    line: start_line,
                    extended: false,
                });
            }
            current.clear();
        } else {
            if current.is_empty() && !in_extended {
                start_line = line;
            }
            current.push(c);
            if current.len() > MAX_BLOCK_CHARS {
                return Err(GbrError::at(
                    LIMIT_EXCEEDED,
                    line,
                    "a command is longer than the limit",
                ));
            }
        }
        if blocks.len() > settings.max_commands {
            return Err(GbrError::at(
                LIMIT_EXCEEDED,
                line,
                format!("more than {} commands", settings.max_commands),
            ));
        }
    }
    if in_extended {
        return Err(syntax(
            start_line,
            "an extended command is not closed by '%'",
        ));
    }
    if !current.trim().is_empty() {
        return Err(syntax(line, "the file ends inside a data block"));
    }
    Ok(blocks)
}

/// The letter-and-number words of a data block (`X100Y-5D01` gives X, Y and D).
pub(crate) fn words(block: &str) -> Option<Vec<(char, &str)>> {
    let bytes = block.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b' ' {
            i += 1;
            continue;
        }
        if !c.is_ascii_uppercase() {
            return None;
        }
        let start = i + 1;
        let mut j = start;
        while j < bytes.len()
            && (bytes[j].is_ascii_digit() || matches!(bytes[j], b'+' | b'-' | b'.'))
        {
            j += 1;
        }
        out.push((c as char, &block[start..j]));
        i = j;
    }
    Some(out)
}

#[derive(Clone, Copy)]
struct Format {
    omission: ZeroOmission,
    x_integer: u32,
    x_decimal: u32,
    y_integer: u32,
    y_decimal: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Interpolation {
    Linear,
    Clockwise,
    CounterClockwise,
}

struct Reader<'a> {
    settings: &'a ImportSettings,
    units: Option<Units>,
    format: Option<Format>,
    dark: bool,
    interpolation: Interpolation,
    multi_quadrant: bool,
    region: bool,
    contour: Vec<P>,
    apertures: BTreeMap<u32, Aperture>,
    macros: BTreeMap<String, Vec<String>>,
    selected: Option<u32>,
    at: P,
    last_op: Option<u32>,
    items: Vec<Item>,
    item_sets: Vec<usize>,
    /// Every object made, the ones inside blocks included: the limit of objects is on this.
    produced: usize,
    region_points: usize,
    findings: Vec<Finding>,
    noted: BTreeSet<&'static str>,
    attributes: BTreeMap<String, Vec<String>>,
    aperture_attributes: BTreeMap<String, Vec<String>>,
    object_attributes: BTreeMap<String, Vec<String>>,
    aperture_attribute_map: BTreeMap<u32, BTreeMap<String, Vec<String>>>,
    attribute_sets: Vec<BTreeMap<String, Vec<String>>>,
    current_set: usize,
    merged_sets: BTreeMap<(usize, usize), usize>,
    blocks: BTreeMap<u32, Objects>,
    open_blocks: Vec<OpenBlock>,
    step: Option<StepRepeat>,
    transform: Transform,
    derived: BTreeMap<DerivedKey, u32>,
    next_derived: u32,
    ended: bool,
    complete: bool,
}

/// The numbers of the `A` and `B` words of an obsolete image command (`A0B0`); `None` when the
/// text is something else.
fn ab_values(text: &str) -> Option<Vec<f64>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    let rest = text.strip_prefix('A').or_else(|| text.strip_prefix('B'))?;
    rest.split('B').map(|v| v.parse::<f64>().ok()).collect()
}

/// Whether an obsolete image command (`OF`, `SF`, `MI`, `AS`, `IR`) has the values that leave the
/// image as it is.
fn changes_nothing(command: &str) -> bool {
    let (name, rest) = command.split_at(command.len().min(2));
    let all = |neutral: f64| ab_values(rest).is_some_and(|v| v.iter().all(|x| *x == neutral));
    match name {
        "AS" => rest == "AXBY",
        "IR" => rest == "0",
        "OF" | "MI" => all(0.0),
        "SF" => all(1.0),
        _ => false,
    }
}

fn angle_of(from: P, centre: P) -> f64 {
    ((from.y - centre.y) as f64).atan2((from.x - centre.x) as f64)
}

fn distance(a: P, b: P) -> f64 {
    ((a.x - b.x) as f64).hypot((a.y - b.y) as f64)
}

/// The angle that an arc covers, from 0 to a full turn. Equal ends are a full circle.
fn sweep_of(from: P, to: P, centre: P, clockwise: bool) -> f64 {
    if from == to {
        return 2.0 * PI;
    }
    let (a0, a1) = (angle_of(from, centre), angle_of(to, centre));
    let raw = if clockwise { a0 - a1 } else { a1 - a0 };
    raw.rem_euclid(2.0 * PI)
}

impl<'a> Reader<'a> {
    fn new(settings: &'a ImportSettings) -> Reader<'a> {
        Reader {
            settings,
            units: None,
            format: None,
            dark: true,
            interpolation: Interpolation::Linear,
            multi_quadrant: true,
            region: false,
            contour: Vec::new(),
            apertures: BTreeMap::new(),
            macros: BTreeMap::new(),
            selected: None,
            at: P { x: 0, y: 0 },
            last_op: None,
            items: Vec::new(),
            item_sets: Vec::new(),
            produced: 0,
            region_points: 0,
            findings: Vec::new(),
            noted: BTreeSet::new(),
            attributes: BTreeMap::new(),
            aperture_attributes: BTreeMap::new(),
            object_attributes: BTreeMap::new(),
            aperture_attribute_map: BTreeMap::new(),
            attribute_sets: vec![BTreeMap::new()],
            current_set: 0,
            merged_sets: BTreeMap::new(),
            blocks: BTreeMap::new(),
            open_blocks: Vec::new(),
            step: None,
            transform: Transform::IDENTITY,
            derived: BTreeMap::new(),
            next_derived: DERIVED_APERTURES,
            ended: false,
            complete: true,
        }
    }

    fn note(&mut self, code: &'static str, severity: Severity, line: usize, detail: &str) {
        if self.findings.len() < MAX_FINDINGS {
            self.findings
                .push(Finding::new(code, severity, line, detail));
        }
    }

    fn note_once(
        &mut self,
        key: &'static str,
        code: &'static str,
        severity: Severity,
        line: usize,
        detail: &str,
    ) {
        if self.noted.insert(key) {
            self.note(code, severity, line, detail);
        }
    }

    fn skipped(&mut self, key: &'static str, line: usize, detail: &str) {
        self.complete = false;
        self.note_once(key, FEATURE_SKIPPED, Severity::Warning, line, detail);
    }

    fn unit_nm(&self, line: usize) -> Result<i64, GbrError> {
        self.units.map(Units::nm).ok_or_else(|| {
            GbrError::at(
                FORMAT_INVALID,
                line,
                "a size or a coordinate comes before the units (MO)",
            )
        })
    }

    fn check_range(&self, value: i64, line: usize) -> Result<i64, GbrError> {
        if value.abs() > self.settings.coordinate_limit_nm {
            Err(GbrError::at(
                COORDINATE_RANGE,
                line,
                format!("{value} nm is beyond the limit"),
            ))
        } else {
            Ok(value)
        }
    }

    fn size(&self, text: &str, line: usize) -> Result<i64, GbrError> {
        let value = decimal_to_nm(text, self.unit_nm(line)?).ok_or_else(|| {
            GbrError::at(APERTURE_INVALID, line, format!("'{text}' is not a size"))
        })?;
        if value < 0 {
            return Err(GbrError::at(
                APERTURE_INVALID,
                line,
                format!("'{text}' is negative"),
            ));
        }
        self.check_range(value, line)
    }

    fn coordinate(&self, raw: &str, is_x: bool, line: usize) -> Result<i64, GbrError> {
        let unit_nm = self.unit_nm(line)?;
        let value = if raw.contains('.') {
            decimal_to_nm(raw, unit_nm)
        } else {
            let format = self.format.ok_or_else(|| {
                GbrError::at(
                    FORMAT_INVALID,
                    line,
                    "a coordinate comes before the format (FS)",
                )
            })?;
            let (negative, digits) = split_sign(raw);
            let (integer, decimal) = if is_x {
                (format.x_integer, format.x_decimal)
            } else {
                (format.y_integer, format.y_decimal)
            };
            integer_to_nm(digits, negative, integer, decimal, format.omission, unit_nm)
        };
        let value = value.ok_or_else(|| {
            GbrError::at(
                GERBER_SYNTAX,
                line,
                format!("'{raw}' is not a coordinate of the format"),
            )
        })?;
        self.check_range(value, line)
    }

    fn too_many_objects(&self, line: usize) -> GbrError {
        GbrError::at(
            LIMIT_EXCEEDED,
            line,
            format!("more than {} objects", self.settings.max_objects),
        )
    }

    fn push(&mut self, item: Item, line: usize) -> Result<(), GbrError> {
        self.push_with(item, self.current_set, line)
    }

    fn push_with(&mut self, item: Item, set: usize, line: usize) -> Result<(), GbrError> {
        if self.produced >= self.settings.max_objects {
            return Err(self.too_many_objects(line));
        }
        self.produced += 1;
        self.items.push(item);
        self.item_sets.push(set);
        Ok(())
    }

    fn aperture_room(&self, line: usize) -> Result<(), GbrError> {
        if self.apertures.len() + self.blocks.len() >= self.settings.max_apertures {
            return Err(GbrError::at(
                LIMIT_EXCEEDED,
                line,
                format!("more than {} apertures", self.settings.max_apertures),
            ));
        }
        Ok(())
    }

    /// The number of the aperture `number` under `transform`, made the first time it is asked for.
    fn derived_aperture(
        &mut self,
        number: u32,
        transform: Transform,
        line: usize,
    ) -> Result<u32, GbrError> {
        if transform.is_identity() {
            return Ok(number);
        }
        let key = (number, transform.key());
        if let Some(made) = self.derived.get(&key) {
            return Ok(*made);
        }
        let Some(source) = self.apertures.get(&number) else {
            return Ok(number);
        };
        let aperture = transform.aperture(source);
        self.aperture_room(line)?;
        let made = self.next_derived;
        self.next_derived = made.saturating_add(1);
        self.apertures.insert(made, aperture);
        if let Some(attributes) = self.aperture_attribute_map.get(&number).cloned() {
            self.aperture_attribute_map.insert(made, attributes);
        }
        self.derived.insert(key, made);
        Ok(made)
    }

    fn placed(&self, p: P, placement: &Placement, line: usize) -> Result<P, GbrError> {
        let moved = placement.transform.point(p);
        Ok(P {
            x: self.check_range(moved.x.saturating_add(placement.offset.x), line)?,
            y: self.check_range(moved.y.saturating_add(placement.offset.y), line)?,
        })
    }

    fn place(&mut self, item: &Item, placement: &Placement, line: usize) -> Result<Item, GbrError> {
        let transform = placement.transform;
        Ok(match item {
            Item::Flash { at, aperture, dark } => Item::Flash {
                at: self.placed(*at, placement, line)?,
                aperture: self.derived_aperture(*aperture, transform, line)?,
                dark: *dark != placement.toggle,
            },
            Item::Line {
                from,
                to,
                width,
                dark,
            } => Item::Line {
                from: self.placed(*from, placement, line)?,
                to: self.placed(*to, placement, line)?,
                width: self.check_range(transform.length(*width), line)?,
                dark: *dark != placement.toggle,
            },
            Item::Arc {
                from,
                to,
                centre,
                clockwise,
                width,
                dark,
            } => Item::Arc {
                from: self.placed(*from, placement, line)?,
                to: self.placed(*to, placement, line)?,
                centre: self.placed(*centre, placement, line)?,
                clockwise: *clockwise != transform.flips(),
                width: self.check_range(transform.length(*width), line)?,
                dark: *dark != placement.toggle,
            },
            Item::Region { points, dark } => {
                self.count_region_points(points.len(), line)?;
                let mut moved = Vec::with_capacity(points.len());
                for p in points {
                    moved.push(self.placed(*p, placement, line)?);
                }
                Item::Region {
                    points: moved,
                    dark: *dark != placement.toggle,
                }
            }
        })
    }

    /// The set of attributes of an object of a block flashed while other object attributes are in
    /// force: its own, completed with the ones of the flash.
    fn merged_set(&mut self, own: usize, flash: usize) -> usize {
        if flash == 0 || own == flash {
            return own;
        }
        if own == 0 {
            return flash;
        }
        if let Some(index) = self.merged_sets.get(&(own, flash)) {
            return *index;
        }
        let mut set = self.attribute_sets[flash].clone();
        set.extend(self.attribute_sets[own].clone());
        let index = self.set_index(set);
        self.merged_sets.insert((own, flash), index);
        index
    }

    fn set_index(&mut self, set: BTreeMap<String, Vec<String>>) -> usize {
        match self.attribute_sets.iter().position(|s| *s == set) {
            Some(index) => index,
            None => {
                self.attribute_sets.push(set);
                self.attribute_sets.len() - 1
            }
        }
    }

    /// The flash of an aperture block: its objects, transformed and moved to `at`.
    fn flash_block(&mut self, number: u32, at: P, line: usize) -> Result<(), GbrError> {
        let Some(block) = self.blocks.remove(&number) else {
            return Ok(());
        };
        let placement = Placement {
            offset: at,
            transform: self.transform,
            toggle: !self.dark,
        };
        let mut done = Ok(());
        for (item, set) in block.items.iter().zip(&block.sets) {
            done = self.place(item, &placement, line).and_then(|moved| {
                let set = self.merged_set(*set, self.current_set);
                self.push_with(moved, set, line)
            });
            if done.is_err() {
                break;
            }
        }
        self.blocks.insert(number, block);
        done
    }

    /// Writes out the copies of the open step and repeat, if any: along y first, then x.
    fn close_step(&mut self, line: usize) -> Result<(), GbrError> {
        let Some(step) = self.step.take() else {
            return Ok(());
        };
        let end = self.items.len();
        let block = end.saturating_sub(step.start);
        if block == 0 {
            return Ok(());
        }
        let copies = u64::from(step.columns) * u64::from(step.rows);
        let room = (self.settings.max_objects - self.produced) as u64;
        if (copies - 1)
            .checked_mul(block as u64)
            .is_none_or(|n| n > room)
        {
            return Err(self.too_many_objects(line));
        }
        let originals: Vec<(Item, usize)> = self.items[step.start..end]
            .iter()
            .cloned()
            .zip(self.item_sets[step.start..end].iter().copied())
            .collect();
        for column in 0..step.columns {
            for row in 0..step.rows {
                if column == 0 && row == 0 {
                    continue;
                }
                let placement = Placement {
                    offset: P {
                        x: step.step_x.saturating_mul(i64::from(column)),
                        y: step.step_y.saturating_mul(i64::from(row)),
                    },
                    transform: Transform::IDENTITY,
                    toggle: false,
                };
                for (item, set) in &originals {
                    let moved = self.place(item, &placement, line)?;
                    self.push_with(moved, *set, line)?;
                }
            }
        }
        Ok(())
    }

    /// `%SRX3Y2I5.0J4.0*%` opens a step and repeat and `%SR*%` closes it; opening one closes the
    /// one that is open.
    fn step_command(&mut self, command: &str, line: usize) -> Result<(), GbrError> {
        if self.region {
            return Err(GbrError::at(
                REGION_INVALID,
                line,
                "a step and repeat command inside a region",
            ));
        }
        self.close_step(line)?;
        if command.len() == 2 {
            return Ok(());
        }
        let bad = || syntax(line, format!("'{command}' is not a step and repeat"));
        let mut step = StepRepeat {
            start: self.items.len(),
            columns: 1,
            rows: 1,
            step_x: 0,
            step_y: 0,
        };
        for (letter, value) in words(&command[2..]).ok_or_else(bad)? {
            let count = || {
                value
                    .parse::<u32>()
                    .ok()
                    .filter(|n| *n >= 1)
                    .ok_or_else(bad)
            };
            let distance = |unit_nm: i64| {
                decimal_to_nm(value, unit_nm)
                    .filter(|d| *d >= 0)
                    .ok_or_else(bad)
            };
            match letter {
                'X' => step.columns = count()?,
                'Y' => step.rows = count()?,
                'I' => {
                    step.step_x = self.check_range(distance(self.unit_nm(line)?)?, line)?;
                }
                'J' => {
                    step.step_y = self.check_range(distance(self.unit_nm(line)?)?, line)?;
                }
                _ => return Err(bad()),
            }
        }
        self.step = Some(step);
        Ok(())
    }

    /// `%ABD12*%` opens the definition of a block aperture and `%AB*%` closes it.
    fn block_command(&mut self, command: &str, line: usize) -> Result<(), GbrError> {
        if self.region {
            return Err(GbrError::at(
                REGION_INVALID,
                line,
                "an aperture block command inside a region",
            ));
        }
        if command.len() == 2 {
            if self.open_blocks.is_empty() {
                return Ok(());
            }
            self.close_step(line)?;
            if let Some(open) = self.open_blocks.pop() {
                let block = Objects {
                    items: std::mem::replace(&mut self.items, open.outer.items),
                    sets: std::mem::replace(&mut self.item_sets, open.outer.sets),
                };
                self.blocks.insert(open.number, block);
                self.step = open.step;
            }
            return Ok(());
        }
        let number = command[2..]
            .strip_prefix('D')
            .and_then(|n| n.parse::<u32>().ok())
            .filter(|n| (10..DERIVED_APERTURES).contains(n))
            .ok_or_else(|| {
                GbrError::at(
                    APERTURE_INVALID,
                    line,
                    format!("'{command}' is not an aperture block"),
                )
            })?;
        if self.apertures.contains_key(&number)
            || self.blocks.contains_key(&number)
            || self.open_blocks.iter().any(|b| b.number == number)
        {
            return Err(GbrError::at(
                APERTURE_INVALID,
                line,
                format!("D{number} is already defined"),
            ));
        }
        self.aperture_room(line)?;
        let outer = Objects {
            items: std::mem::take(&mut self.items),
            sets: std::mem::take(&mut self.item_sets),
        };
        self.open_blocks.push(OpenBlock {
            number,
            outer,
            step: self.step.take(),
        });
        Ok(())
    }

    /// `LM`, `LR` and `LS`: the mirroring, the rotation and the scaling of what is flashed and drawn
    /// from here on.
    fn transform_command(&mut self, command: &str, line: usize) -> Result<(), GbrError> {
        let bad = || syntax(line, format!("'{command}' is not an aperture transform"));
        let value = &command[2..];
        match &command[..2] {
            "LM" => {
                let (x, y) = match value {
                    "N" => (false, false),
                    "X" => (true, false),
                    "Y" => (false, true),
                    "XY" => (true, true),
                    _ => return Err(bad()),
                };
                self.transform.mirror_x = x;
                self.transform.mirror_y = y;
            }
            "LR" => {
                let degrees = parse_number(value)
                    .filter(|d| d.abs() <= 1.0e6)
                    .ok_or_else(bad)?;
                self.transform.rotation =
                    ((degrees * 1.0e6).round() as i64).rem_euclid(360_000_000);
            }
            _ => {
                self.transform.scale = parse_number(value)
                    .filter(|s| *s > 0.0 && *s <= 1.0e6)
                    .ok_or_else(bad)?;
            }
        }
        Ok(())
    }

    /// `TA`, `TO` and `TD`: the attributes of the apertures defined next and of the objects drawn
    /// next. The sets of object attributes are kept apart, each once, and every object takes the
    /// one in force when it is drawn.
    fn attribute_command(&mut self, command: &str, line: usize) -> Result<(), GbrError> {
        let kind = &command[..2];
        let mut values = command[2..].split(',');
        let name = values.next().unwrap_or("").to_owned();
        let rest: Vec<String> = values.map(str::to_owned).collect();
        match kind {
            "TA" | "TO" if name.is_empty() => {
                return Err(syntax(line, "an attribute without a name"));
            }
            "TA" => {
                self.aperture_attributes.insert(name, rest);
            }
            "TO" => {
                self.object_attributes.insert(name, rest);
                self.note_object_set();
            }
            _ => {
                if name.is_empty() {
                    self.aperture_attributes.clear();
                    self.object_attributes.clear();
                } else {
                    self.aperture_attributes.remove(&name);
                    self.object_attributes.remove(&name);
                }
                self.note_object_set();
            }
        }
        Ok(())
    }

    fn note_object_set(&mut self) {
        self.current_set = self.set_index(self.object_attributes.clone());
    }

    fn extended(&mut self, text: &str, line: usize) -> Result<(), GbrError> {
        let parts: Vec<&str> = text.split('*').collect();
        if parts[0].starts_with("AM") {
            if !parts[0].is_ascii() {
                return Err(syntax(
                    line,
                    "a command holds characters that are not ASCII",
                ));
            }
            return self.define_macro(&parts, line);
        }
        // a block may hold several commands, each ended by an asterisk
        let commands: Vec<&str> = parts.into_iter().filter(|c| !c.is_empty()).collect();
        if commands.is_empty() {
            return Err(syntax(line, "an empty extended command"));
        }
        for command in commands {
            self.extended_command(command, line)?;
        }
        Ok(())
    }

    fn extended_command(&mut self, command: &str, line: usize) -> Result<(), GbrError> {
        // the fields of an attribute may hold any character; the rest of the language is ASCII
        let attribute = ["TF", "TA", "TO", "TD"]
            .iter()
            .any(|kind| command.starts_with(kind));
        if !attribute && !command.is_ascii() {
            return Err(syntax(
                line,
                "a command holds characters that are not ASCII",
            ));
        }
        if command.len() < 2 {
            return Err(syntax(line, "an empty extended command"));
        }
        match &command[..2] {
            "FS" => self.format_command(command, line),
            "MO" => match command {
                "MOMM" => {
                    self.units = Some(Units::Millimetres);
                    Ok(())
                }
                "MOIN" => {
                    self.units = Some(Units::Inches);
                    Ok(())
                }
                _ => Err(GbrError::at(
                    FORMAT_INVALID,
                    line,
                    format!("'{command}' is not a unit"),
                )),
            },
            "AD" => self.define_aperture(command, line),
            "LP" => match command {
                "LPD" => {
                    self.dark = true;
                    Ok(())
                }
                "LPC" => {
                    self.dark = false;
                    Ok(())
                }
                _ => Err(syntax(line, format!("'{command}' is not a polarity"))),
            },
            "TF" => {
                let mut values = command[2..].split(',');
                let name = values.next().unwrap_or("").to_owned();
                if name.is_empty() {
                    return Err(syntax(line, "an attribute without a name"));
                }
                let rest: Vec<String> = values.map(str::to_owned).collect();
                self.attributes.insert(name, rest);
                Ok(())
            }
            "TA" | "TO" | "TD" => self.attribute_command(command, line),
            "IN" | "LN" => Ok(()),
            "SR" => self.step_command(command, line),
            "AB" => self.block_command(command, line),
            "LM" | "LR" | "LS" => self.transform_command(command, line),
            "IP" => {
                if command == "IPNEG" {
                    self.skipped("IPNEG", line, "negative image polarity (IPNEG)");
                }
                Ok(())
            }
            "OF" | "SF" | "MI" | "AS" | "IR" => {
                // old writers put these in the head of every file with the values that change
                // nothing; only one that would move, turn, mirror or scale the image is missed
                if !changes_nothing(command) {
                    self.skipped(
                        "OLD",
                        line,
                        "an obsolete image command (OF, SF, MI, AS, IR)",
                    );
                }
                Ok(())
            }
            _ => Err(syntax(line, format!("unknown command '{command}'"))),
        }
    }

    fn format_command(&mut self, command: &str, line: usize) -> Result<(), GbrError> {
        let bad = |what: &str| GbrError::at(FORMAT_INVALID, line, what.to_owned());
        let rest = &command.as_bytes()[2..];
        let omission = match rest.first() {
            Some(b'L' | b'D') => ZeroOmission::Leading,
            Some(b'T') => ZeroOmission::Trailing,
            _ => return Err(bad("the zero omission is not L, T or D")),
        };
        match rest.get(1) {
            Some(b'A') => {}
            Some(b'I') => return Err(bad("incremental coordinates are not read")),
            _ => return Err(bad("the coordinate mode is not A")),
        }
        let tail = &rest[2..];
        if tail.len() != 6
            || tail[0] != b'X'
            || tail[3] != b'Y'
            || ![tail[1], tail[2], tail[4], tail[5]]
                .iter()
                .all(u8::is_ascii_digit)
        {
            return Err(bad("the format is not XnnYnn"));
        }
        let digit = |b: u8| u32::from(b - b'0');
        let format = Format {
            omission,
            x_integer: digit(tail[1]),
            x_decimal: digit(tail[2]),
            y_integer: digit(tail[4]),
            y_decimal: digit(tail[5]),
        };
        for (integer, decimal) in [
            (format.x_integer, format.x_decimal),
            (format.y_integer, format.y_decimal),
        ] {
            if integer == 0 || decimal == 0 || integer + decimal > 15 {
                return Err(bad("the digits of the format are not 1 to 8"));
            }
        }
        self.format = Some(format);
        Ok(())
    }

    fn define_macro(&mut self, parts: &[&str], line: usize) -> Result<(), GbrError> {
        let name = parts[0][2..].trim();
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$'))
        {
            return Err(GbrError::at(
                MACRO_INVALID,
                line,
                "a macro without a usable name",
            ));
        }
        let statements: Vec<String> = parts[1..]
            .iter()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect();
        if statements.len() > 4 * self.settings.max_macro_primitives {
            return Err(GbrError::at(
                LIMIT_EXCEEDED,
                line,
                "a macro has more statements than the limit",
            ));
        }
        self.macros.insert(name.to_owned(), statements);
        Ok(())
    }

    fn define_aperture(&mut self, command: &str, line: usize) -> Result<(), GbrError> {
        let bad = |what: String| GbrError::at(APERTURE_INVALID, line, what);
        let body = command[2..]
            .strip_prefix('D')
            .ok_or_else(|| bad("an aperture without D".to_owned()))?;
        let digits = body.bytes().take_while(u8::is_ascii_digit).count();
        let number: u32 = body[..digits]
            .parse()
            .map_err(|_| bad("an aperture without a number".to_owned()))?;
        if !(10..DERIVED_APERTURES).contains(&number) {
            return Err(bad(format!("D{number} is reserved")));
        }
        if self.blocks.contains_key(&number) || self.open_blocks.iter().any(|b| b.number == number)
        {
            return Err(bad(format!("D{number} is already an aperture block")));
        }
        self.aperture_room(line)?;
        let rest = &body[digits..];
        let (name, list) = rest.split_once(',').unwrap_or((rest, ""));
        let params: Vec<&str> = if list.is_empty() {
            Vec::new()
        } else {
            list.split('X').collect()
        };
        let hole_at = |index: usize| -> Result<Option<i64>, GbrError> {
            params.get(index).map(|p| self.size(p, line)).transpose()
        };
        let need = |low: usize, high: usize| -> Result<(), GbrError> {
            if (low..=high).contains(&params.len()) {
                Ok(())
            } else {
                Err(bad(format!(
                    "aperture {name} takes {low} to {high} parameters, not {}",
                    params.len()
                )))
            }
        };
        let aperture = match name {
            "C" => {
                need(1, 2)?;
                Aperture {
                    shape: ApertureShape::Circle {
                        diameter: self.size(params[0], line)?,
                    },
                    hole: hole_at(1)?,
                }
            }
            "R" | "O" => {
                need(2, 3)?;
                let (width, height) = (self.size(params[0], line)?, self.size(params[1], line)?);
                Aperture {
                    shape: if name == "R" {
                        ApertureShape::Rect { width, height }
                    } else {
                        ApertureShape::Obround { width, height }
                    },
                    hole: hole_at(2)?,
                }
            }
            "P" => {
                need(2, 4)?;
                let vertices: u32 = params[1]
                    .parse()
                    .ok()
                    .filter(|v| (3..=12).contains(v))
                    .ok_or_else(|| bad("a polygon has 3 to 12 corners".to_owned()))?;
                let rotation = match params.get(2) {
                    Some(text) => {
                        let degrees = parse_number(text)
                            .ok_or_else(|| bad(format!("'{text}' is not an angle")))?;
                        if degrees.abs() > 1.0e6 {
                            return Err(bad("an angle is out of range".to_owned()));
                        }
                        (degrees * 1.0e6).round() as i64
                    }
                    None => 0,
                };
                Aperture {
                    shape: ApertureShape::Polygon {
                        diameter: self.size(params[0], line)?,
                        vertices,
                        rotation,
                    },
                    hole: hole_at(3)?,
                }
            }
            other => {
                let statements = self.macros.get(other).ok_or_else(|| {
                    GbrError::at(
                        MACRO_INVALID,
                        line,
                        format!("aperture {other} is neither C, R, O, P nor a macro"),
                    )
                })?;
                let mut values = Vec::with_capacity(params.len());
                for text in &params {
                    values.push(parse_number(text).ok_or_else(|| {
                        GbrError::at(MACRO_INVALID, line, format!("'{text}' is not a number"))
                    })?);
                }
                let unit_nm = self.unit_nm(line)?;
                let shapes = instantiate(statements, &values, unit_nm, self.settings)
                    .map_err(|e| GbrError::at(MACRO_INVALID, line, format!("{other}: {e}")))?;
                Aperture {
                    shape: ApertureShape::Macro {
                        name: other.to_owned(),
                        shapes,
                    },
                    hole: None,
                }
            }
        };
        // what is already drawn keeps only the number, so another shape would change it
        if self
            .apertures
            .get(&number)
            .is_some_and(|old| *old != aperture)
        {
            return Err(GbrError::at(
                APERTURE_INVALID,
                line,
                format!("the aperture {number} is defined twice with different shapes"),
            ));
        }
        self.apertures.insert(number, aperture);
        if !self.aperture_attributes.is_empty() {
            self.aperture_attribute_map
                .insert(number, self.aperture_attributes.clone());
        }
        Ok(())
    }

    fn arc_centre(
        &mut self,
        from: P,
        to: P,
        i: i64,
        j: i64,
        clockwise: bool,
        line: usize,
    ) -> Result<P, GbrError> {
        if self.multi_quadrant {
            let centre = P {
                x: from.x + i,
                y: from.y + j,
            };
            let difference = (distance(from, centre) - distance(to, centre)).abs();
            if difference > self.settings.arc_radius_tolerance_nm as f64 {
                self.note(
                    ARC_INVALID,
                    Severity::Warning,
                    line,
                    "the two radii of an arc differ more than the tolerance",
                );
            }
            return Ok(centre);
        }
        if from == to {
            return Err(GbrError::at(
                ARC_INVALID,
                line,
                "a full circle needs the multi quadrant mode (G75)",
            ));
        }
        let (i, j) = (i.abs(), j.abs());
        let mut best: Option<(f64, P)> = None;
        for (sx, sy) in [(1i64, 1i64), (1, -1), (-1, 1), (-1, -1)] {
            let centre = P {
                x: from.x + sx * i,
                y: from.y + sy * j,
            };
            if sweep_of(from, to, centre, clockwise) > FRAC_PI_2 + 1e-6 {
                continue;
            }
            let difference = (distance(from, centre) - distance(to, centre)).abs();
            if best.is_none_or(|(d, _)| difference < d) {
                best = Some((difference, centre));
            }
        }
        match best {
            Some((difference, centre))
                if difference <= self.settings.arc_radius_tolerance_nm as f64 =>
            {
                Ok(centre)
            }
            _ => Err(GbrError::at(
                ARC_INVALID,
                line,
                "no centre of the single quadrant mode fits the arc",
            )),
        }
    }

    /// The points of an arc after its start, the last one being the end.
    fn arc_points(&self, from: P, to: P, centre: P, clockwise: bool) -> Vec<P> {
        let radius = distance(from, centre);
        let sweep = sweep_of(from, to, centre, clockwise);
        let tolerance = self.settings.arc_chord_nm as f64;
        let step = if radius > tolerance {
            (2.0 * (1.0 - tolerance / radius).acos()).max(1e-4)
        } else {
            FRAC_PI_2
        };
        let pieces = ((sweep / step).ceil() as usize).clamp(1, self.settings.arc_max_segments);
        let start = angle_of(from, centre);
        let direction = if clockwise { -1.0 } else { 1.0 };
        let mut points = Vec::with_capacity(pieces);
        for k in 1..pieces {
            let angle = start + direction * sweep * (k as f64) / (pieces as f64);
            points.push(P {
                x: (centre.x as f64 + radius * angle.cos()).round() as i64,
                y: (centre.y as f64 + radius * angle.sin()).round() as i64,
            });
        }
        points.push(to);
        points
    }

    fn finish_contour(&mut self, line: usize) -> Result<(), GbrError> {
        let mut points = std::mem::take(&mut self.contour);
        let closed = points.len() > 1 && points.first() == points.last();
        if closed {
            points.pop();
        } else if points.len() >= 3 {
            self.note(
                REGION_INVALID,
                Severity::Warning,
                line,
                "a contour is not closed; it is closed by a straight line",
            );
        }
        if points.len() < 3 {
            if !points.is_empty() && (closed || points.len() > 1) {
                self.note(
                    REGION_INVALID,
                    Severity::Warning,
                    line,
                    "a contour has fewer than three corners and was left out",
                );
            }
            return Ok(());
        }
        let dark = self.dark;
        self.push(Item::Region { points, dark }, line)
    }

    fn graphic(&mut self, block: &str, line: usize) -> Result<(), GbrError> {
        let list = words(block).ok_or_else(|| syntax(line, format!("cannot read '{block}'")))?;
        let (mut x, mut y, mut i, mut j): (Option<&str>, Option<&str>, Option<&str>, Option<&str>) =
            (None, None, None, None);
        let (mut op, mut select): (Option<u32>, Option<u32>) = (None, None);
        for (letter, value) in list {
            let number = || -> Result<u32, GbrError> {
                value
                    .parse()
                    .map_err(|_| syntax(line, format!("'{letter}{value}' is not a code")))
            };
            match letter {
                'G' => match number()? {
                    0 | 54 | 55 | 90 => {}
                    1 => self.interpolation = Interpolation::Linear,
                    2 => self.interpolation = Interpolation::Clockwise,
                    3 => self.interpolation = Interpolation::CounterClockwise,
                    36 => {
                        if self.region {
                            return Err(GbrError::at(REGION_INVALID, line, "regions are nested"));
                        }
                        self.region = true;
                        self.contour.clear();
                    }
                    37 => {
                        if !self.region {
                            return Err(GbrError::at(REGION_INVALID, line, "G37 without G36"));
                        }
                        self.finish_contour(line)?;
                        self.region = false;
                    }
                    70 => self.units = Some(Units::Inches),
                    71 => self.units = Some(Units::Millimetres),
                    74 => self.multi_quadrant = false,
                    75 => self.multi_quadrant = true,
                    91 => {
                        return Err(GbrError::at(
                            FORMAT_INVALID,
                            line,
                            "incremental coordinates (G91) are not read",
                        ))
                    }
                    other => return Err(syntax(line, format!("G{other} is not known"))),
                },
                'D' => match number()? {
                    0 => {}
                    n @ 1..=3 => op = Some(n),
                    n if n >= 10 => select = Some(n),
                    n => return Err(syntax(line, format!("D{n} is not known"))),
                },
                'M' => match number()? {
                    0..=2 => self.ended = true,
                    n => return Err(syntax(line, format!("M{n} is not known"))),
                },
                'X' => x = Some(value),
                'Y' => y = Some(value),
                'I' => i = Some(value),
                'J' => j = Some(value),
                'N' => {}
                other => return Err(syntax(line, format!("the word '{other}' is not known"))),
            }
        }
        if let Some(n) = select {
            if !self.apertures.contains_key(&n) && !self.blocks.contains_key(&n) {
                return Err(GbrError::at(
                    APERTURE_INVALID,
                    line,
                    format!("D{n} is selected before it is defined"),
                ));
            }
            self.selected = Some(n);
        }
        let has_coordinates = x.is_some() || y.is_some() || i.is_some() || j.is_some();
        let operation = match (op, has_coordinates) {
            (Some(n), _) => {
                self.last_op = Some(n);
                Some(n)
            }
            (None, true) => Some(self.last_op.ok_or_else(|| {
                syntax(line, "coordinates without an operation (D01, D02 or D03)")
            })?),
            (None, false) => None,
        };
        let Some(operation) = operation else {
            return Ok(());
        };
        let to = P {
            x: match x {
                Some(text) => self.coordinate(text, true, line)?,
                None => self.at.x,
            },
            y: match y {
                Some(text) => self.coordinate(text, false, line)?,
                None => self.at.y,
            },
        };
        let offset_i = match i {
            Some(text) => self.coordinate(text, true, line)?,
            None => 0,
        };
        let offset_j = match j {
            Some(text) => self.coordinate(text, false, line)?,
            None => 0,
        };
        self.operate(operation, to, offset_i, offset_j, line)?;
        self.at = to;
        Ok(())
    }

    fn operate(
        &mut self,
        operation: u32,
        to: P,
        offset_i: i64,
        offset_j: i64,
        line: usize,
    ) -> Result<(), GbrError> {
        let from = self.at;
        match operation {
            2 => {
                if self.region {
                    self.finish_contour(line)?;
                    self.contour.push(to);
                    self.count_region_points(1, line)?;
                }
                Ok(())
            }
            1 => {
                let curved = self.interpolation != Interpolation::Linear;
                let clockwise = self.interpolation == Interpolation::Clockwise;
                if self.region {
                    if self.contour.is_empty() {
                        self.contour.push(from);
                        self.count_region_points(1, line)?;
                    }
                    if curved {
                        let centre =
                            self.arc_centre(from, to, offset_i, offset_j, clockwise, line)?;
                        let points = self.arc_points(from, to, centre, clockwise);
                        self.count_region_points(points.len(), line)?;
                        self.contour.extend(points);
                    } else {
                        self.contour.push(to);
                        self.count_region_points(1, line)?;
                    }
                    return Ok(());
                }
                let number = self.selected.ok_or_else(|| {
                    GbrError::at(APERTURE_INVALID, line, "a line is drawn with no aperture")
                })?;
                if self.blocks.contains_key(&number) {
                    return Err(GbrError::at(
                        APERTURE_INVALID,
                        line,
                        "a line is drawn with an aperture block",
                    ));
                }
                let (width, round) = match self.apertures.get(&number) {
                    Some(a) => (a.stroke_width(), a.is_circle()),
                    None => (0, true),
                };
                let width = self.check_range(self.transform.length(width), line)?;
                if !round {
                    self.note_once(
                        "STROKE",
                        APERTURE_INVALID,
                        Severity::Warning,
                        line,
                        "a line is drawn with an aperture that is not round; the smaller side is its width",
                    );
                }
                let dark = self.dark;
                if curved {
                    let centre = self.arc_centre(from, to, offset_i, offset_j, clockwise, line)?;
                    self.push(
                        Item::Arc {
                            from,
                            to,
                            centre,
                            clockwise,
                            width,
                            dark,
                        },
                        line,
                    )
                } else {
                    self.push(
                        Item::Line {
                            from,
                            to,
                            width,
                            dark,
                        },
                        line,
                    )
                }
            }
            _ => {
                if self.region {
                    self.note(
                        REGION_INVALID,
                        Severity::Warning,
                        line,
                        "a flash inside a region was left out",
                    );
                    return Ok(());
                }
                let number = self.selected.ok_or_else(|| {
                    GbrError::at(APERTURE_INVALID, line, "a flash is made with no aperture")
                })?;
                if self.blocks.contains_key(&number) {
                    return self.flash_block(number, to, line);
                }
                let dark = self.dark;
                let aperture = self.derived_aperture(number, self.transform, line)?;
                self.push(
                    Item::Flash {
                        at: to,
                        aperture,
                        dark,
                    },
                    line,
                )
            }
        }
    }

    fn count_region_points(&mut self, more: usize, line: usize) -> Result<(), GbrError> {
        self.region_points += more;
        if self.region_points > self.settings.max_region_points {
            Err(GbrError::at(
                LIMIT_EXCEEDED,
                line,
                format!(
                    "more than {} region points",
                    self.settings.max_region_points
                ),
            ))
        } else {
            Ok(())
        }
    }
}

fn parse_number(text: &str) -> Option<f64> {
    let value: f64 = text.trim().parse().ok()?;
    value.is_finite().then_some(value)
}

/// The text of a comment block: `G04` or `G4`, with or without a block number (`N10`) in front.
pub(crate) fn comment_of(block: &str) -> Option<&str> {
    let word = match block.strip_prefix('N') {
        Some(rest) => rest.trim_start_matches(|c: char| c.is_ascii_digit()),
        None => block,
    };
    if let Some(text) = word.strip_prefix("G04") {
        return Some(text);
    }
    word.strip_prefix("G4")
        .filter(|text| !text.starts_with(|c: char| c.is_ascii_digit()))
}

/// Reads a Gerber file. An error is a file that cannot be read at all; what is read but doubtful
/// is a finding of the result.
pub fn parse_gerber(text: &str, settings: &ImportSettings) -> Result<GerberLayer, GbrError> {
    if text.len() > settings.max_file_bytes {
        return Err(GbrError::new(
            INPUT_TOO_LARGE,
            format!(
                "{} bytes, the limit is {}",
                text.len(),
                settings.max_file_bytes
            ),
        ));
    }
    let blocks = split_blocks(text, settings)?;
    if blocks.is_empty() {
        return Err(syntax(0, "the file has no command"));
    }
    let mut reader = Reader::new(settings);
    for block in &blocks {
        if reader.ended {
            break;
        }
        if block.extended {
            reader.extended(&block.text, block.line)?;
        } else if let Some(comment) = comment_of(&block.text) {
            // an attribute written as a comment, the form that older readers pass over
            if let Some(command) = comment.trim().strip_prefix("#@!").map(str::trim) {
                if ["TF", "TA", "TO", "TD"]
                    .iter()
                    .any(|kind| command.starts_with(kind))
                {
                    reader.extended(command, block.line)?;
                }
            }
        } else {
            reader.graphic(&block.text, block.line)?;
        }
    }
    let last_line = blocks.last().map_or(0, |b| b.line);
    if reader.region {
        reader.note(
            REGION_INVALID,
            Severity::Warning,
            last_line,
            "the file ends inside a region",
        );
        reader.finish_contour(last_line)?;
    }
    if !reader.open_blocks.is_empty() {
        return Err(syntax(last_line, "an aperture block is not closed"));
    }
    if reader.step.is_some() {
        reader.note(
            GERBER_SYNTAX,
            Severity::Warning,
            last_line,
            "a step and repeat is not closed; it ends with the file",
        );
        reader.close_step(last_line)?;
    }
    if !reader.ended {
        reader.note(NO_END, Severity::Warning, last_line, "no M02");
    }
    Ok(GerberLayer {
        units: reader.units.unwrap_or(Units::Millimetres),
        attributes: reader.attributes,
        apertures: reader.apertures,
        aperture_attributes: reader.aperture_attribute_map,
        attribute_sets: reader.attribute_sets,
        item_sets: reader.item_sets,
        items: reader.items,
        findings: reader.findings,
        ended: reader.ended,
        complete: reader.complete,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::MacroShape;

    fn read(text: &str) -> GerberLayer {
        parse_gerber(text, &ImportSettings::default()).unwrap()
    }

    fn fail(text: &str) -> GbrError {
        parse_gerber(text, &ImportSettings::default()).unwrap_err()
    }

    const HEAD: &str = "%FSLAX46Y46*%\n%MOMM*%\n";

    #[test]
    fn a_comment_is_read_in_its_short_and_numbered_forms() {
        assert_eq!(comment_of("G4 text"), Some(" text"));
        assert_eq!(comment_of("N10G04 text"), Some(" text"));
        assert_eq!(comment_of("G41"), None);
        let layer = read(&format!(
            "{HEAD}G4 one*\nN10G04 two*\nG04 #@! TF.FileFunction,Copper,L1,Top*\nM02*\n"
        ));
        assert!(
            format!("{:?}", layer.attributes).contains("FileFunction"),
            "{:?}",
            layer.attributes
        );
    }

    #[test]
    fn aperture_and_object_attributes_are_kept_for_what_they_describe() {
        let layer = read(&format!(
            "{HEAD}%TA.AperFunction,ViaPad*%
%ADD10C,0.6*%
%TD.AperFunction*%
%ADD11C,0.2*%
%TO.N,GND*%
D10*
X1000000Y1000000D03*
%TO.P,R1,1*%
X2000000Y1000000D03*
%TD.N*%
D11*
X0Y0D02*
X1000000Y0D01*
%TD*%
X3000000Y1000000D03*
M02*
"
        ));
        assert_eq!(layer.findings, Vec::new());
        assert_eq!(
            layer.aperture_attributes[&10][".AperFunction"],
            vec!["ViaPad"]
        );
        assert!(!layer.aperture_attributes.contains_key(&11));
        assert_eq!(layer.items.len(), 4);
        assert_eq!(layer.item_sets.len(), 4);
        let at = |i: usize| layer.object_attributes(i).unwrap();
        assert_eq!(at(0).len(), 1);
        assert_eq!(at(0)[".N"], vec!["GND"]);
        assert_eq!(at(1)[".N"], vec!["GND"]);
        assert_eq!(at(1)[".P"], vec!["R1", "1"]);
        // the net was deleted, the pin stays, and the line carries it
        assert_eq!(at(2).len(), 1);
        assert_eq!(at(2)[".P"], vec!["R1", "1"]);
        // a delete without a name clears them all
        assert!(at(3).is_empty());
        // the sets are kept once: the empty one and three more
        assert_eq!(layer.attribute_sets.len(), 4);
        assert!(layer.attribute_sets[0].is_empty());
        assert_eq!(layer.item_sets[3], 0);
        assert!(layer.object_attributes(9).is_none());
    }

    #[test]
    fn a_file_without_object_attributes_has_only_the_empty_set() {
        let layer = read(&format!(
            "{HEAD}%ADD10C,0.6*%
D10*
X1000000Y1000000D03*
M02*
"
        ));
        assert_eq!(layer.attribute_sets.len(), 1);
        assert_eq!(layer.item_sets, vec![0]);
        assert!(layer.aperture_attributes.is_empty());
    }

    #[test]
    fn lines_flashes_and_attributes() {
        let layer = read(&format!(
            "%TF.FileFunction,Copper,L1,Top*%\n{HEAD}%ADD10C,0.25*%\n%ADD11R,1.5X0.8*%\n%ADD12O,2X1X0.3*%\n%ADD13P,1.2X6X15*%\nD10*\nX1000000Y2000000D02*\nG01*\nX5500000Y2000000D01*\nD11*\nX3000000Y3000000D03*\nD12*\nX-1500000Y-2500000D03*\nM02*\n"
        ));
        assert!(layer.ended && layer.complete);
        assert_eq!(layer.findings, Vec::new());
        assert_eq!(layer.units, Units::Millimetres);
        assert_eq!(
            layer.attributes[".FileFunction"],
            vec!["Copper", "L1", "Top"]
        );
        assert_eq!(layer.apertures.len(), 4);
        assert_eq!(
            layer.apertures[&12],
            Aperture {
                shape: ApertureShape::Obround {
                    width: 2_000_000,
                    height: 1_000_000
                },
                hole: Some(300_000)
            }
        );
        assert_eq!(
            layer.apertures[&13].shape,
            ApertureShape::Polygon {
                diameter: 1_200_000,
                vertices: 6,
                rotation: 15_000_000
            }
        );
        assert_eq!(layer.items.len(), 3);
        assert_eq!(
            layer.items[0],
            Item::Line {
                from: P {
                    x: 1_000_000,
                    y: 2_000_000
                },
                to: P {
                    x: 5_500_000,
                    y: 2_000_000
                },
                width: 250_000,
                dark: true
            }
        );
        assert_eq!(
            layer.items[2],
            Item::Flash {
                at: P {
                    x: -1_500_000,
                    y: -2_500_000
                },
                aperture: 12,
                dark: true
            }
        );
        assert_eq!((layer.flashes(), layer.lines(), layer.arcs()), (2, 1, 0));
    }

    #[test]
    fn omitted_coordinates_keep_their_value_and_the_operation_is_modal() {
        let layer = read(&format!(
            "{HEAD}%ADD10C,0.1*%\nD10*\nX1000000Y1000000D02*\nX2000000D01*\nY3000000*\nM02*\n"
        ));
        let ends: Vec<P> = layer
            .items
            .iter()
            .map(|i| match i {
                Item::Line { to, .. } => *to,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            ends,
            vec![
                P {
                    x: 2_000_000,
                    y: 1_000_000
                },
                P {
                    x: 2_000_000,
                    y: 3_000_000
                }
            ]
        );
    }

    #[test]
    fn zero_omission_units_and_the_old_unit_codes() {
        // inches, 2.4, trailing zeros left out: 15 is 15.0000 in and 2 is 20.0000 in
        let layer = read("%FSTAX24Y24*%\n%MOIN*%\n%ADD10C,0.01*%\nD10*\nX15Y2D03*\nM02*\n");
        assert_eq!(
            layer.items[0],
            Item::Flash {
                at: P {
                    x: 381_000_000,
                    y: 508_000_000
                },
                aperture: 10,
                dark: true
            }
        );
        assert_eq!(
            layer.apertures[&10].shape,
            ApertureShape::Circle { diameter: 254_000 }
        );
        let old = read("%FSLAX24Y24*%\nG70*\n%ADD10C,0.01*%\nD10*\nX10000Y0D03*\nG71*\nM02*\n");
        assert_eq!(old.units, Units::Millimetres);
        // a decimal point in a coordinate is allowed
        let dotted = read(&format!(
            "{HEAD}%ADD10C,0.1*%\nD10*\nX1.5Y-2.25D03*\nM02*\n"
        ));
        assert_eq!(
            dotted.items[0],
            Item::Flash {
                at: P {
                    x: 1_500_000,
                    y: -2_250_000
                },
                aperture: 10,
                dark: true
            }
        );
    }

    #[test]
    fn polarity_is_kept_per_object() {
        let layer = read(&format!(
            "{HEAD}%ADD10C,1*%\nD10*\n%LPD*%\nX0Y0D03*\n%LPC*%\nX1000000Y0D03*\n%LPD*%\nX2000000Y0D03*\nM02*\n"
        ));
        let polarity: Vec<bool> = layer
            .items
            .iter()
            .map(|i| match i {
                Item::Flash { dark, .. } => *dark,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(polarity, vec![true, false, true]);
    }

    #[test]
    fn regions_close_and_split_at_each_move() {
        let layer = read(&format!(
            "{HEAD}G36*\nX0Y0D02*\nG01*\nX1000000Y0D01*\nX1000000Y1000000D01*\nX0Y0D01*\nX5000000Y5000000D02*\nX6000000Y5000000D01*\nX6000000Y6000000D01*\nG37*\nM02*\n"
        ));
        assert_eq!(layer.regions(), 2);
        match &layer.items[0] {
            Item::Region { points, dark } => {
                assert_eq!(points.len(), 3);
                assert!(*dark);
            }
            other => panic!("{other:?}"),
        }
        // the second contour was open: a finding, and it is closed
        assert!(layer
            .findings
            .iter()
            .any(|f| f.code == REGION_INVALID && f.detail.contains("not closed")));
    }

    #[test]
    fn multi_quadrant_arcs_in_a_region_become_straight_pieces() {
        let layer = read(&format!(
            "{HEAD}G36*\nX0Y0D02*\nG01*\nX2000000Y0D01*\nG75*\nG03*\nX0Y2000000I-2000000J0D01*\nG01*\nX0Y0D01*\nG37*\nM02*\n"
        ));
        match &layer.items[0] {
            Item::Region { points, .. } => {
                // a quarter circle of 2 mm radius within 5 um needs a dozen pieces
                assert!(points.len() > 10, "{}", points.len());
                let end = points[points.len() - 1];
                assert_eq!(end, P { x: 0, y: 2_000_000 });
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn drawn_arcs_keep_their_centre_and_direction() {
        let layer = read(&format!(
            "{HEAD}%ADD10C,0.1*%\nD10*\nX2000000Y1000000D02*\nG75*\nG03*\nX1000000Y2000000I-1000000J0D01*\nG02*\nX2000000Y1000000I0J-1000000D01*\nM02*\n"
        ));
        assert_eq!(layer.arcs(), 2);
        match layer.items[0] {
            Item::Arc {
                centre, clockwise, ..
            } => {
                assert_eq!(
                    centre,
                    P {
                        x: 1_000_000,
                        y: 1_000_000
                    }
                );
                assert!(!clockwise);
            }
            ref other => panic!("{other:?}"),
        }
        assert_eq!(layer.findings, Vec::new());
    }

    #[test]
    fn a_single_quadrant_arc_takes_the_centre_that_fits() {
        let layer = read(&format!(
            "{HEAD}%ADD10C,0.1*%\nD10*\nX2000000Y1000000D02*\nG74*\nG03*\nX1000000Y2000000I1000000J0D01*\nM02*\n"
        ));
        match layer.items[0] {
            Item::Arc { centre, .. } => assert_eq!(
                centre,
                P {
                    x: 1_000_000,
                    y: 1_000_000
                }
            ),
            ref other => panic!("{other:?}"),
        }
        // a full circle needs the multi quadrant mode
        let e = fail(&format!(
            "{HEAD}%ADD10C,0.1*%\nD10*\nX2000000Y1000000D02*\nG74*\nG03*\nX2000000Y1000000I1000000J0D01*\nM02*\n"
        ));
        assert_eq!(e.code, ARC_INVALID);
        let full = read(&format!(
            "{HEAD}%ADD10C,0.1*%\nD10*\nX2000000Y1000000D02*\nG75*\nG03*\nX2000000Y1000000I-1000000J0D01*\nM02*\n"
        ));
        match full.items[0] {
            Item::Arc { centre, .. } => assert_eq!(
                centre,
                P {
                    x: 1_000_000,
                    y: 1_000_000
                }
            ),
            ref other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_macro_aperture_is_evaluated_with_its_parameters() {
        let layer = read(&format!(
            "{HEAD}%AMBOX*\n0 a box*\n21,1,$1,$2,0,0,0*\n1,0,$3,0,0*%\n%ADD10BOX,2X1X0.4*%\nD10*\nX0Y0D03*\nM02*\n"
        ));
        match &layer.apertures[&10].shape {
            ApertureShape::Macro { name, shapes } => {
                assert_eq!(name, "BOX");
                assert_eq!(shapes.len(), 2);
                assert_eq!(
                    shapes[0],
                    MacroShape::CenterLine {
                        exposure: true,
                        width: 2_000_000,
                        height: 1_000_000,
                        centre: P { x: 0, y: 0 },
                        rotation: 0
                    }
                );
            }
            other => panic!("{other:?}"),
        }
        let e = fail(&format!("{HEAD}%ADD10NOPE,1*%\nM02*\n"));
        assert_eq!(e.code, MACRO_INVALID);
    }

    #[test]
    fn features_that_are_not_read_are_reported_and_the_file_is_incomplete() {
        let layer = read(&format!(
            "{HEAD}%IPNEG*%\n%OFA1B0*%\n%ADD10C,0.1*%\nD10*\nX0Y0D03*\nM02*\n"
        ));
        assert!(!layer.complete);
        assert_eq!(layer.flashes(), 1);
        let skipped = layer
            .findings
            .iter()
            .filter(|f| f.code == FEATURE_SKIPPED)
            .count();
        assert_eq!(skipped, 2);
    }

    #[test]
    fn obsolete_image_commands_that_change_nothing_leave_the_file_complete() {
        let layer = read(&format!(
            "{HEAD}%IPPOS*%\n%ASAXBY*%\n%IR0*%\n%MIA0B0*%\n%OFA0.0B0*%\n%SFA1.0B1*%\n%ADD10C,0.1*%\nD10*\nX0Y0D03*\nM02*\n"
        ));
        assert!(layer.complete);
        assert_eq!(layer.findings, Vec::new());
        for command in ["ASAYBX", "IR90", "MIA1B0", "OFB0.5", "SFA2.0B1.0", "SFAxB1"] {
            assert!(!changes_nothing(command), "{command}");
        }
    }

    fn flashes(layer: &GerberLayer) -> Vec<(i64, i64, u32, bool)> {
        layer
            .items
            .iter()
            .map(|i| match i {
                Item::Flash { at, aperture, dark } => (at.x, at.y, *aperture, *dark),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn step_and_repeat_copies_its_objects_along_y_then_x() {
        let layer = read(&format!(
            "{HEAD}%ADD10C,0.1*%\nD10*\n%TO.N,A*%\n%SRX2Y3I10J1.5*%\nX0Y0D03*\n%SR*%\n%TD*%\nX5000000Y0D03*\nM02*\n"
        ));
        assert!(layer.complete);
        assert_eq!(layer.findings, Vec::new());
        let places: Vec<(i64, i64)> = flashes(&layer).iter().map(|f| (f.0, f.1)).collect();
        assert_eq!(
            places,
            vec![
                (0, 0),
                (0, 1_500_000),
                (0, 3_000_000),
                (10_000_000, 0),
                (10_000_000, 1_500_000),
                (10_000_000, 3_000_000),
                (5_000_000, 0),
            ]
        );
        for index in 0..6 {
            assert_eq!(layer.object_attributes(index).unwrap()[".N"], vec!["A"]);
        }
        assert!(layer.object_attributes(6).unwrap().is_empty());
    }

    #[test]
    fn a_new_step_and_repeat_closes_the_open_one_and_the_end_of_the_file_too() {
        let layer = read(&format!(
            "{HEAD}%ADD10C,0.1*%\nD10*\n%SRX2Y1I1J0*%\nX0Y0D03*\n%SRX1Y2I0J2*%\nX0Y0D03*\nM02*\n"
        ));
        assert_eq!(layer.flashes(), 4);
        assert!(layer
            .findings
            .iter()
            .any(|f| f.code == GERBER_SYNTAX && f.detail.contains("not closed")));
        // an empty one, as written between two objects, does nothing
        let empty = read(&format!(
            "{HEAD}%ADD10C,0.1*%\nD10*\n%SR*%\nX0Y0D03*\n%SR*%\nM02*\n"
        ));
        assert_eq!((empty.flashes(), empty.findings.len()), (1, 0));
    }

    #[test]
    fn step_and_repeat_is_bounded_and_checked() {
        let small = ImportSettings {
            max_objects: 10,
            ..ImportSettings::default()
        };
        let text =
            format!("{HEAD}%ADD10C,0.1*%\nD10*\n%SRX100000Y100000I1J1*%\nX0Y0D03*\n%SR*%\nM02*\n");
        assert_eq!(
            parse_gerber(&text, &small).unwrap_err().code,
            LIMIT_EXCEEDED
        );
        for bad in ["SRX0Y1I1J1", "SRX2Y2I-1J1", "SRQ2"] {
            let e = fail(&format!("{HEAD}%{bad}*%\nM02*\n"));
            assert_eq!(e.code, GERBER_SYNTAX, "{bad}");
        }
    }

    #[test]
    fn an_aperture_block_is_flashed_as_its_objects() {
        let layer = read(&format!(
            "{HEAD}%ADD10C,0.1*%\n%ABD20*%\nD10*\nX1000000Y0D03*\n%LPC*%\nX0Y1000000D03*\n%LPD*%\nX0Y0D02*\nG01*\nX1000000Y1000000D01*\n%AB*%\nD20*\nX10000000Y0D03*\n%LPC*%\nX0Y10000000D03*\nM02*\n"
        ));
        assert!(layer.complete);
        assert_eq!(layer.findings, Vec::new());
        assert_eq!(layer.items.len(), 6);
        assert_eq!((layer.flashes(), layer.lines()), (4, 2));
        assert_eq!(
            layer.items[0],
            Item::Flash {
                at: P {
                    x: 11_000_000,
                    y: 0
                },
                aperture: 10,
                dark: true
            }
        );
        // the clear flash of the block turns the polarity of every object over
        assert_eq!(
            layer.items[3],
            Item::Flash {
                at: P {
                    x: 1_000_000,
                    y: 10_000_000
                },
                aperture: 10,
                dark: false
            }
        );
        assert!(matches!(layer.items[4], Item::Flash { dark: true, .. }));
        assert!(matches!(layer.items[5], Item::Line { dark: false, .. }));
    }

    #[test]
    fn blocks_nest_repeat_and_take_the_attributes_of_the_flash() {
        let layer = read(&format!(
            "{HEAD}%ADD10C,0.1*%\n%ABD20*%\n%ABD21*%\nD10*\n%TO.N,IN*%\nX0Y0D03*\n%TD*%\nX0Y1000000D03*\n%AB*%\nD21*\nX0Y0D03*\nX2000000Y0D03*\n%AB*%\nD20*\n%TO.C,R1*%\n%SRX2Y1I100J0*%\nX0Y0D03*\n%SR*%\nM02*\n"
        ));
        assert_eq!(layer.findings, Vec::new());
        assert_eq!(layer.flashes(), 8);
        // an object of the block keeps its own attributes and gets the ones of the flash
        let first = layer.object_attributes(0).unwrap();
        assert_eq!(
            (&first[".N"], &first[".C"]),
            (&vec!["IN".to_owned()], &vec!["R1".to_owned()])
        );
        let second = layer.object_attributes(1).unwrap();
        assert_eq!(second.len(), 1);
        assert_eq!(second[".C"], vec!["R1"]);
        assert_eq!(flashes(&layer)[4].0, 100_000_000);
    }

    #[test]
    fn a_block_is_checked() {
        for (body, code) in [
            ("%ADD10C,1*%\n%ABD10*%\n%AB*%\n", APERTURE_INVALID),
            ("%ABD20*%\n%ABD20*%\n", APERTURE_INVALID),
            ("%ABD9*%\n", APERTURE_INVALID),
            ("%ABD20*%\n%AB*%\n%ADD20C,1*%\n", APERTURE_INVALID),
            (
                "%ABD20*%\n%AB*%\nD20*\nX0Y0D02*\nX1000000Y0D01*\n",
                APERTURE_INVALID,
            ),
            ("%ABD20*%\n", GERBER_SYNTAX),
        ] {
            let e = fail(&format!("{HEAD}{body}M02*\n"));
            assert_eq!(e.code, code, "{body}");
        }
        // every object made counts, also the ones inside blocks
        let small = ImportSettings {
            max_objects: 5,
            ..ImportSettings::default()
        };
        let text = format!(
            "{HEAD}%ADD10C,0.1*%\n%ABD20*%\nD10*\nX0Y0D03*\nX1Y0D03*\nX2Y0D03*\n%AB*%\nD20*\nX0Y0D03*\nM02*\n"
        );
        assert_eq!(
            parse_gerber(&text, &small).unwrap_err().code,
            LIMIT_EXCEEDED
        );
    }

    #[test]
    fn scaling_and_rotation_make_new_apertures_for_flashes_and_widths_for_lines() {
        let layer = read(&format!(
            "{HEAD}%TA.AperFunction,SMDPad*%\n%ADD10R,0.4X0.2*%\n%TD*%\nD10*\n%LS2*%\n%LR90*%\nX0Y0D03*\nX1000000Y0D03*\n%LS1*%\n%LR0*%\nX2000000Y0D03*\n%ADD11C,0.1*%\nD11*\n%LS3*%\nX0Y0D02*\nX1000000Y0D01*\nM02*\n"
        ));
        assert!(layer.complete);
        let made = match (&layer.items[0], &layer.items[1], &layer.items[2]) {
            (
                Item::Flash { aperture: a, .. },
                Item::Flash { aperture: b, .. },
                Item::Flash { aperture: c, .. },
            ) => {
                assert_eq!((a, *c), (b, 10));
                *a
            }
            other => panic!("{other:?}"),
        };
        assert_ne!(made, 10);
        assert_eq!(
            layer.apertures[&made].shape,
            ApertureShape::Rect {
                width: 400_000,
                height: 800_000
            }
        );
        assert_eq!(
            layer.aperture_attributes[&made][".AperFunction"],
            vec!["SMDPad"]
        );
        assert!(matches!(layer.items[3], Item::Line { width: 300_000, .. }));
    }

    #[test]
    fn a_mirrored_block_mirrors_positions_apertures_and_the_direction_of_arcs() {
        let layer = read(&format!(
            "{HEAD}%ADD10C,0.1*%\n%ADD11P,1X3*%\n%ABD20*%\nD11*\nX1000000Y0D03*\nD10*\nG75*\nX2000000Y0D02*\nG03*\nX0Y2000000I-2000000J0D01*\nG01*\n%AB*%\n%LMX*%\nD20*\nX0Y0D03*\nM02*\n"
        ));
        assert_eq!(layer.findings, Vec::new());
        match (&layer.items[0], &layer.items[1]) {
            (
                Item::Flash { at, aperture, .. },
                Item::Arc {
                    from,
                    to,
                    clockwise,
                    ..
                },
            ) => {
                assert_eq!(
                    *at,
                    P {
                        x: -1_000_000,
                        y: 0
                    }
                );
                assert_eq!(
                    layer.apertures[aperture].shape,
                    ApertureShape::Polygon {
                        diameter: 1_000_000,
                        vertices: 3,
                        rotation: 180_000_000
                    }
                );
                assert_eq!(
                    (*from, *to),
                    (
                        P {
                            x: -2_000_000,
                            y: 0
                        },
                        P { x: 0, y: 2_000_000 }
                    )
                );
                assert!(*clockwise);
            }
            other => panic!("{other:?}"),
        }
        for bad in ["LMZ", "LS0", "LS-1", "LRx"] {
            let e = fail(&format!("{HEAD}%{bad}*%\nM02*\n"));
            assert_eq!(e.code, GERBER_SYNTAX, "{bad}");
        }
    }

    #[test]
    fn errors_have_stable_codes() {
        for (text, code) in [
            (String::new(), GERBER_SYNTAX),
            ("X0Y0D03*\nM02*\n".to_owned(), FORMAT_INVALID),
            (format!("{HEAD}D10*\nM02*\n"), APERTURE_INVALID),
            (
                format!("{HEAD}%ADD10C,1*%\nX0Y0D03*\nM02*\n"),
                APERTURE_INVALID,
            ),
            (
                format!("{HEAD}%ADD10C,1*%\nD10*\nX0Y0\nM02*\n"),
                GERBER_SYNTAX,
            ),
            (
                format!("{HEAD}%ADD10C,1*%\nD10*\nX0Y0D07*\nM02*\n"),
                GERBER_SYNTAX,
            ),
            (format!("{HEAD}%ADD9C,1*%\nM02*\n"), APERTURE_INVALID),
            (
                format!("{HEAD}%ADD10C,1*%\n%ADD10C,2*%\nM02*\n"),
                APERTURE_INVALID,
            ),
            (format!("{HEAD}%ADD10C*%\nM02*\n"), APERTURE_INVALID),
            (format!("{HEAD}%ADD10C,x*%\nM02*\n"), APERTURE_INVALID),
            (format!("{HEAD}%ADD10P,1X2*%\nM02*\n"), APERTURE_INVALID),
            (format!("{HEAD}%QQ*%\nM02*\n"), GERBER_SYNTAX),
            (format!("{HEAD}%LPX*%\nM02*\n"), GERBER_SYNTAX),
            ("%FSLIX46Y46*%\n".to_owned(), FORMAT_INVALID),
            ("%FSLAX46Y46*%\n%MOXX*%\n".to_owned(), FORMAT_INVALID),
            ("%FSLAX46Y4*%\n".to_owned(), FORMAT_INVALID),
            ("%FSLAX06Y46*%\n".to_owned(), FORMAT_INVALID),
            (format!("{HEAD}G91*\nM02*\n"), FORMAT_INVALID),
            (format!("{HEAD}G37*\nM02*\n"), REGION_INVALID),
            (format!("{HEAD}G36*\nG36*\nM02*\n"), REGION_INVALID),
            (
                format!("{HEAD}%ADD10C,1*%\nD10*\nX99999999999999D03*\nM02*\n"),
                COORDINATE_RANGE,
            ),
            (format!("{HEAD}%ADD10C,1*%\nD10*\nX1Y1D03\n"), GERBER_SYNTAX),
            (format!("{HEAD}%ADD10C,1*\nM02*\n"), GERBER_SYNTAX),
            (format!("{HEAD}Q1*\nM02*\n"), GERBER_SYNTAX),
        ] {
            let e = parse_gerber(&text, &ImportSettings::default()).unwrap_err();
            assert_eq!(e.code, code, "{text:?}: {e}");
        }
    }

    #[test]
    fn a_file_without_its_end_command_is_read_with_a_finding() {
        let layer = read(&format!("{HEAD}%ADD10C,1*%\nD10*\nX0Y0D03*\n"));
        assert!(!layer.ended);
        assert_eq!(layer.flashes(), 1);
        assert_eq!(layer.findings.len(), 1);
        assert_eq!(layer.findings[0].code, NO_END);
        // what follows the end command is not read
        let after = read(&format!(
            "{HEAD}%ADD10C,1*%\nD10*\nX0Y0D03*\nM02*\nX1Y1D03*\n"
        ));
        assert_eq!(after.flashes(), 1);
    }

    #[test]
    fn the_limits_of_the_settings_are_enforced() {
        let text = format!("{HEAD}%ADD10C,1*%\nD10*\nX0Y0D03*\nX1000000Y0D03*\nM02*\n");
        let objects = ImportSettings {
            max_objects: 1,
            ..ImportSettings::default()
        };
        assert_eq!(
            parse_gerber(&text, &objects).unwrap_err().code,
            LIMIT_EXCEEDED
        );
        let commands = ImportSettings {
            max_commands: 3,
            ..ImportSettings::default()
        };
        assert_eq!(
            parse_gerber(&text, &commands).unwrap_err().code,
            LIMIT_EXCEEDED
        );
        let apertures = ImportSettings {
            max_apertures: 1,
            ..ImportSettings::default()
        };
        let two = format!("{HEAD}%ADD10C,1*%\n%ADD11C,2*%\nM02*\n");
        assert_eq!(
            parse_gerber(&two, &apertures).unwrap_err().code,
            LIMIT_EXCEEDED
        );
        let bytes = ImportSettings {
            max_file_bytes: 10,
            ..ImportSettings::default()
        };
        assert_eq!(
            parse_gerber(&text, &bytes).unwrap_err().code,
            INPUT_TOO_LARGE
        );
        let points = ImportSettings {
            max_region_points: 2,
            ..ImportSettings::default()
        };
        let region =
            format!("{HEAD}G36*\nX0Y0D02*\nX1000000Y0D01*\nX1000000Y1000000D01*\nG37*\nM02*\n");
        assert_eq!(
            parse_gerber(&region, &points).unwrap_err().code,
            LIMIT_EXCEEDED
        );
    }

    #[test]
    fn the_line_of_an_error_is_given() {
        let e = fail(&format!("{HEAD}%ADD10C,1*%\nD10*\n\nX0Y0D07*\nM02*\n"));
        assert_eq!(e.line, 6);
    }

    #[test]
    fn every_command_of_an_extended_block_is_obeyed() {
        let layer = read(
            "%FSLAX24Y24*MOIN*%\n%ADD10C,0.01*%\nD10*\n%LNTOP*LPC*%\nX10000Y10000D03*\nM02*\n",
        );
        assert_eq!(layer.units, Units::Inches);
        let cleared =
            read("%FSLAX24Y24*MOIN*%\n%ADD10C,0.01*%\nD10*\n%LPC*%\nX10000Y10000D03*\nM02*\n");
        assert_eq!(layer.items, cleared.items);
    }

    #[test]
    fn an_attribute_may_hold_letters_with_accents() {
        let layer = read(&format!(
            "{HEAD}%TO.N,TENSI\u{d3}N*%\n%ADD10C,0.6*%\nD10*\nX1000000Y1000000D03*\nM02*\n"
        ));
        assert_eq!(
            layer.object_attributes(0).unwrap()[".N"],
            vec!["TENSI\u{d3}N"]
        );
        // the rest of the language stays ASCII
        fail("%FSLAX46Y46*%\n%MOMM\u{d3}*%\nM02*\n");
    }
}
