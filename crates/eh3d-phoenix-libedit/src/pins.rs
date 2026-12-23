// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-libedit/src/pins.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Pins as a table: a list of pins by side that becomes the drawing of a box symbol, the reading
//! of that list from CSV, and the table of pins and pads of a device set written as CSV.

use serde::{Deserialize, Serialize};

use crate::codes::{LibError, NAME_USED, NOT_FOUND, OPERATIONS_INVALID, VALUE_INVALID};
use crate::model::{Item, Library, Pin, Text, Wire, LAYER_NAMES, LAYER_SYMBOLS, LAYER_VALUES};
use crate::ops::check_name;

/// The pitch of the pins of a generated symbol (100 mil).
pub const PITCH_NM: i64 = 2_540_000;
/// The length of the pins of a generated symbol (the `middle` pin of the file).
const PIN_LENGTH_NM: i64 = 5_080_000;
/// The height of the texts of a generated symbol.
const TEXT_NM: i64 = 1_778_000;
/// The width of the lines of the body of a generated symbol.
const LINE_NM: i64 = 254_000;
/// The room a character of a pin name takes inside the body.
const CHAR_NM: i64 = 1_300_000;
/// The most places of one side, gaps included.
pub const MAX_SIDE: usize = 1000;
/// The name that leaves a place empty.
pub const GAP: &str = "-";

/// One place of a side of a box symbol: a pin, or a gap when the name is `-`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IcPin {
    /// The name of the pin, or `-` for an empty place.
    pub name: String,
    /// The electrical type (`in`, `out`, `io`, `pwr`, ...); `io` when not given.
    #[serde(default = "default_direction")]
    pub direction: String,
}

fn default_direction() -> String {
    "io".to_owned()
}

/// The places of the four sides of a box symbol, from the top down and from the left to the right.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct IcSides {
    /// The left side.
    pub left: Vec<IcPin>,
    /// The right side.
    pub right: Vec<IcPin>,
    /// The top side.
    pub top: Vec<IcPin>,
    /// The bottom side.
    pub bottom: Vec<IcPin>,
}

fn longest(side: &[IcPin]) -> i64 {
    side.iter()
        .filter(|p| p.name != GAP)
        .map(|p| i64::try_from(p.name.chars().count()).unwrap_or(0))
        .max()
        .unwrap_or(0)
}

/// Rounds up to a multiple of the pitch.
fn on_pitch(value: i64) -> i64 {
    (value + PITCH_NM - 1) / PITCH_NM * PITCH_NM
}

fn count(side: &[IcPin]) -> i64 {
    i64::try_from(side.len()).unwrap_or(0)
}

/// The first place of a side of `n` places, centred on the origin and on the pitch.
fn first(n: i64) -> i64 {
    (n - 1).max(0) / 2 * PITCH_NM
}

/// The drawing of a box symbol: the pins of the four sides on a 100 mil pitch, a rectangle of
/// lines around them and the texts `>NAME` and `>VALUE`. Every connection point is on the pitch.
/// A symbol without a pin, a side of more than [`MAX_SIDE`] places and a pin name used twice or
/// not valid are refused.
pub fn box_symbol_items(sides: &IcSides) -> Result<Vec<Item>, LibError> {
    let all = [&sides.left, &sides.right, &sides.top, &sides.bottom];
    let mut seen = std::collections::BTreeSet::new();
    for side in all {
        if side.len() > MAX_SIDE {
            return Err(LibError::new(
                VALUE_INVALID,
                format!("a side has more than {MAX_SIDE} places"),
            ));
        }
        for pin in side.iter().filter(|p| p.name != GAP) {
            check_name(&pin.name)?;
            if !seen.insert(pin.name.as_str()) {
                return Err(LibError::new(NAME_USED, format!("pin {}", pin.name)));
            }
        }
    }
    if seen.is_empty() {
        return Err(LibError::new(VALUE_INVALID, "a symbol needs a pin"));
    }
    let across = count(&sides.top).max(count(&sides.bottom));
    let down = count(&sides.left).max(count(&sides.right));
    let names_across = (longest(&sides.left) + longest(&sides.right) + 2) * CHAR_NM / 2;
    let names_down = (longest(&sides.top) + longest(&sides.bottom) + 2) * CHAR_NM / 2;
    let half_w = on_pitch(names_across)
        .max((across / 2 + 1) * PITCH_NM)
        .max(2 * PITCH_NM);
    let mut half_h = (down / 2 + 1) * PITCH_NM;
    if across > 0 {
        half_h = half_h.max(on_pitch(names_down)) + PITCH_NM;
    }
    let mut items = Vec::new();
    let corners = [
        (-half_w, half_h),
        (half_w, half_h),
        (half_w, -half_h),
        (-half_w, -half_h),
    ];
    for i in 0..4 {
        let (x1, y1) = corners[i];
        let (x2, y2) = corners[(i + 1) % 4];
        items.push(Item::Wire(Wire {
            layer: LAYER_SYMBOLS,
            x1,
            y1,
            x2,
            y2,
            width: LINE_NM,
            ..Wire::default()
        }));
    }
    let mut pin = |p: &IcPin, x: i64, y: i64, rot: &str| {
        if p.name != GAP {
            items.push(Item::Pin(Pin {
                name: p.name.clone(),
                x,
                y,
                length: "middle".to_owned(),
                direction: p.direction.clone(),
                rot: rot.to_owned(),
                ..Pin::default()
            }));
        }
    };
    for (side, x, rot) in [
        (&sides.left, -half_w - PIN_LENGTH_NM, ""),
        (&sides.right, half_w + PIN_LENGTH_NM, "R180"),
    ] {
        let top = first(count(side));
        for (i, p) in (0..).zip(side.iter()) {
            pin(p, x, top - i * PITCH_NM, rot);
        }
    }
    for (side, y, rot) in [
        (&sides.top, half_h + PIN_LENGTH_NM, "R270"),
        (&sides.bottom, -half_h - PIN_LENGTH_NM, "R90"),
    ] {
        let start = -first(count(side));
        for (i, p) in (0..).zip(side.iter()) {
            pin(p, start + i * PITCH_NM, y, rot);
        }
    }
    for (content, layer, y) in [
        (">NAME", LAYER_NAMES, half_h + PITCH_NM / 2),
        (">VALUE", LAYER_VALUES, -half_h - PITCH_NM / 2 - TEXT_NM),
    ] {
        items.push(Item::Text(Text {
            layer,
            x: -half_w,
            y,
            size: TEXT_NM,
            content: content.to_owned(),
            ..Text::default()
        }));
    }
    Ok(items)
}

/// The fields of one line of CSV: commas separate, a field in double quotes may hold commas and a
/// doubled quote is one quote.
fn fields(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let Some(last) = out.last_mut() else {
            break;
        };
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                last.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(String::new()),
            _ => last.push(c),
        }
    }
    out.iter().map(|f| f.trim().to_owned()).collect()
}

/// Reads the list of the pins of a box symbol from CSV: one pin on each line as
/// `name,side,direction`, where the side is `left`, `right`, `top` or `bottom` (or `l`, `r`, `t`,
/// `b`) and the direction is optional. The pins of a side keep the order of the lines. Blank
/// lines, lines that start with `#` and a first line that is the header `name,side` are skipped.
pub fn parse_pin_list(text: &str) -> Result<IcSides, LibError> {
    let mut sides = IcSides::default();
    let mut first_row = true;
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let row = fields(line);
        let bad =
            |what: &str| LibError::new(OPERATIONS_INVALID, format!("line {}: {what}", index + 1));
        let header = first_row
            && row.len() >= 2
            && row[0].eq_ignore_ascii_case("name")
            && row[1].eq_ignore_ascii_case("side");
        first_row = false;
        if header {
            continue;
        }
        if row.len() < 2 || row.len() > 3 {
            return Err(bad("name,side or name,side,direction is needed"));
        }
        let direction = row
            .get(2)
            .filter(|d| !d.is_empty())
            .map_or_else(default_direction, |d| d.to_ascii_lowercase());
        let side = match row[1].to_ascii_lowercase().as_str() {
            "left" | "l" => &mut sides.left,
            "right" | "r" => &mut sides.right,
            "top" | "t" => &mut sides.top,
            "bottom" | "b" => &mut sides.bottom,
            _ => return Err(bad("the side is left, right, top or bottom")),
        };
        if side.len() >= MAX_SIDE {
            return Err(bad("the side has too many places"));
        }
        side.push(IcPin {
            name: row[0].clone(),
            direction,
        });
    }
    Ok(sides)
}

/// A field of CSV. A field a spreadsheet would read as a formula starts with a quote mark.
fn csv_field(text: &str) -> String {
    let safe = if text.starts_with(['=', '@']) {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

/// The pins of a device set as CSV with the columns `device,gate,pin,direction,pad`: one line for
/// each pin of each gate in each device, in the order of the set. A pin with no connection has an
/// empty pad.
pub fn pin_table(lib: &Library, set: &str) -> Result<String, LibError> {
    let found = lib
        .deviceset(set)
        .ok_or_else(|| LibError::new(NOT_FOUND, format!("device set {set}")))?;
    let mut out = String::from("device,gate,pin,direction,pad\n");
    for device in &found.devices {
        for gate in &found.gates {
            let Some(symbol) = lib.symbol(&gate.symbol) else {
                continue;
            };
            for (_, pin) in symbol.pins() {
                let pad = device
                    .connects
                    .iter()
                    .find(|c| c.gate == gate.name && c.pin == pin.name)
                    .map_or("", |c| c.pad.as_str());
                let row = [
                    csv_field(&device.name),
                    csv_field(&gate.name),
                    csv_field(&pin.name),
                    csv_field(&pin.direction),
                    csv_field(pad),
                ];
                out.push_str(&row.join(","));
                out.push('\n');
            }
        }
    }
    Ok(out)
}
