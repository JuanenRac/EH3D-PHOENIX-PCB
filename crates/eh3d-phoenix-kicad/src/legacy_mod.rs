// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_mod.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Footprint libraries of KiCad 5 and before: a `.mod` file whose first line is
//! `PCBNEW-LibModule-V1`, read into the footprints of the board model, the same model that a
//! `.kicad_mod` file gives.
//!
//! The file is line-based text: an index of the names, then one `$MODULE` block per footprint with
//! its pads in `$PAD` blocks. Lengths are in tenths of a thousandth of an inch (decimils) unless a
//! `Units mm` line says millimetres; angles are in tenths of a degree; the layers of a pad are a
//! bit mask in hexadecimal. A pad keeps its number, its shape (a circle, a rectangle, an oblong
//! or a trapezoid, which is read as the rectangle inside it), its place, its turn, its drill
//! (round or oval), the offset of its copper, its margins and the layers it appears on (copper,
//! solder mask and paste). Graphics, texts other than the reference and the value, and 3D models
//! are counted as left out. A line that is not known is counted and named, never skipped quietly,
//! and a block that is damaged or not closed is dropped with a finding.
//!
//! The reader runs only when the setting `legacy_formats` is on; without it the file is refused
//! with `PHOENIX-KICAD-018`.

use eh3d_diagnostic::Diagnostic;
use eh3d_phoenix_board::Id;
use eh3d_phoenix_hub::QualityReport;
use eh3d_phoenix_model::COORD_LIMIT_NM;

use crate::conv::{decode_text, Ctx, P};
use crate::error::KicadError;
use crate::footprint::{build_footprint, FootprintDef, Margins, PadDef, ReadFootprint};
use crate::layers::LayerMap;
use crate::legacy::{detect_legacy, refusal, LegacyKind};
use crate::settings::KicadSettings;

/// The unit of the lengths of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unit {
    /// A tenth of a thousandth of an inch, 2540 nanometres: the unit when no line says another.
    Decimil,
    /// A millimetre.
    Millimetre,
    /// A thousandth of an inch, 25 400 nanometres: the unit of the symbols of KiCad 5.
    Mil,
}

impl Unit {
    fn nanometres(self) -> i128 {
        match self {
            Unit::Decimil => 2540,
            Unit::Mil => 25_400,
            Unit::Millimetre => 1_000_000,
        }
    }
}

/// A library of footprints read from a `.mod` file.
#[derive(Debug, Clone)]
pub struct ReadFootprintLibrary {
    /// The footprints, in the order of the file, each with its own report and findings.
    pub footprints: Vec<ReadFootprint>,
    /// The version the file declares (`1`).
    pub version: String,
    /// The unit of the lengths of the file: `decimil` or `mm`.
    pub unit: String,
    /// What was kept, changed and left out, all footprints together.
    pub quality: QualityReport,
    /// The findings of the file as a whole and of every footprint, in order.
    pub diagnostics: Vec<Diagnostic>,
}

/// The number in `text` times `per_unit`, rounded to a whole number, or `None` when `text` is not
/// a plain decimal number.
pub(crate) fn scaled(text: &str, per_unit: i128) -> Option<i128> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    if whole.len() > 15 || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let fraction = &fraction[..fraction.len().min(9)];
    let whole_value: i128 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let fraction_value: i128 = if fraction.is_empty() {
        0
    } else {
        fraction.parse().ok()?
    };
    let scale = 10i128.pow(u32::try_from(fraction.len()).ok()?);
    let total = (whole_value * scale + fraction_value) * per_unit;
    let value = (total + scale / 2) / scale;
    Some(if negative { -value } else { value })
}

/// A length in nanometres, inside the range of the model.
pub(crate) fn length(text: &str, unit: Unit) -> Option<i64> {
    let value = scaled(text, unit.nanometres())?;
    if value.abs() >= i128::from(COORD_LIMIT_NM) {
        return None;
    }
    i64::try_from(value).ok()
}

/// An angle written in tenths of a degree, in micro-degrees inside one turn.
pub(crate) fn angle(text: &str) -> Option<i64> {
    let value = scaled(text, 100_000)?;
    i64::try_from(value % 360_000_000).ok()
}

/// The words of a line; a word in double quotes is one word with the quotes taken off.
pub(crate) fn words(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let mut word = String::new();
        if chars[i] == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                }
                word.push(chars[i]);
                i += 1;
            }
            i += 1;
        } else {
            while i < chars.len() && !chars[i].is_whitespace() {
                word.push(chars[i]);
                i += 1;
            }
        }
        out.push(word);
    }
    out
}

pub(crate) fn bad(ctx: &mut Ctx, line: usize, what: &str, reason: &str) {
    ctx.push(KicadError::InvalidValue {
        line,
        column: 1,
        what: what.to_owned(),
        reason: reason.to_owned(),
    });
}

/// The names of the layers a legacy mask stands for. All the copper bits are `*.Cu`; the two
/// masks and the two pastes are read as a pair; the bits of the other layers are not read.
fn layer_names(mask: u32) -> (Vec<String>, bool) {
    let mut names = Vec::new();
    if mask & 0xFFFF == 0xFFFF {
        names.push("*.Cu".to_owned());
    } else {
        if mask & (1 << 15) != 0 {
            names.push("F.Cu".to_owned());
        }
        for inner in 1..15u32 {
            if mask & (1 << inner) != 0 {
                names.push(format!("In{inner}.Cu"));
            }
        }
        if mask & 1 != 0 {
            names.push("B.Cu".to_owned());
        }
    }
    for (front, back, pair) in [(19u32, 18u32, "Paste"), (23, 22, "Mask")] {
        let has_front = mask & (1 << front) != 0;
        let has_back = mask & (1 << back) != 0;
        if has_front && has_back {
            names.push(format!("*.{pair}"));
        } else if has_front {
            names.push(format!("F.{pair}"));
        } else if has_back {
            names.push(format!("B.{pair}"));
        }
    }
    // the bits read: copper (0 to 15), paste (18 and 19) and mask (22 and 23)
    let other = mask & !0xFFFF & !(0b11 << 18) & !(0b11 << 22) != 0;
    (names, other)
}

/// A margin or a clearance line of a pad or a footprint: `.SolderMask`, `.SolderPaste`,
/// `.SolderPasteRatio` and `.LocalClearance`. Returns whether the line was one of them.
fn margin_line(
    words: &[String],
    unit: Unit,
    margins: &mut Margins,
    clearance: &mut bool,
    ctx: &mut Ctx,
    line: usize,
) -> bool {
    let Some(head) = words.first() else {
        return false;
    };
    let value = words.get(1).map(String::as_str).unwrap_or("");
    match head.as_str() {
        ".SolderMask" | ".SolderPaste" | ".LocalClearance" => {
            let Some(v) = length(value, unit) else {
                bad(ctx, line, head, "not a number");
                return true;
            };
            match head.as_str() {
                ".SolderMask" => margins.mask = Some(v).filter(|v| *v != 0),
                ".SolderPaste" => margins.paste = Some(v).filter(|v| *v != 0),
                _ => *clearance |= v > 0,
            }
            true
        }
        ".SolderPasteRatio" => {
            margins.ratio = value
                .parse::<f64>()
                .ok()
                .filter(|r| r.is_finite() && r.abs() <= 10.0)
                .map(|r| (r * 1e6).round() as i64)
                .filter(|r| *r != 0);
            if margins.ratio.is_none() && value.parse::<f64>().is_err() {
                bad(ctx, line, head, "not a number");
            }
            true
        }
        _ => false,
    }
}

fn warn_clearance(ctx: &mut Ctx) {
    ctx.warn(
        "pad or footprint with a clearance of its own",
        "it is not applied: pours and the checks can come closer than the design allows",
    );
}

/// Reads the lines of one `$PAD` block (the lines between `$PAD` and `$EndPAD`).
fn parse_pad(lines: &[&str], first_line: usize, unit: Unit, ctx: &mut Ctx) -> Option<PadDef> {
    let mut number: Option<String> = None;
    let mut shape: Option<&'static str> = None;
    let mut size: P = (0, 0);
    let mut delta: P = (0, 0);
    let mut orientation = 0i64;
    let mut drill = 0i64;
    let mut offset: P = (0, 0);
    let mut oval: Option<P> = None;
    let mut kind: Option<&'static str> = None;
    let mut mask: Option<u32> = None;
    let mut at: Option<P> = None;
    let mut margins = Margins::default();
    let mut clearance = false;
    let mut readable = true;
    for (n, raw) in lines.iter().enumerate() {
        let line = first_line + n;
        let w = words(raw.trim());
        let Some(head) = w.first() else {
            continue;
        };
        if margin_line(&w, unit, &mut margins, &mut clearance, ctx, line) {
            continue;
        }
        match head.as_str() {
            "Sh" => {
                if w.len() < 8 {
                    bad(ctx, line, "pad shape", "fewer than the eight fields of Sh");
                    readable = false;
                    continue;
                }
                number = Some(w[1].clone());
                shape = match w[2].as_str() {
                    "C" => Some("circle"),
                    "R" => Some("rect"),
                    "O" => Some("oval"),
                    "T" => Some("trapezoid"),
                    _ => None,
                };
                let numbers = (
                    length(&w[3], unit),
                    length(&w[4], unit),
                    length(&w[5], unit),
                    length(&w[6], unit),
                    angle(&w[7]),
                );
                match (shape, numbers) {
                    (Some(_), (Some(sx), Some(sy), Some(dx), Some(dy), Some(turn))) => {
                        size = (sx, sy);
                        delta = (dx, dy);
                        orientation = turn;
                    }
                    (None, _) => {
                        bad(ctx, line, "pad shape", "not C, R, O or T");
                        readable = false;
                    }
                    _ => {
                        bad(
                            ctx,
                            line,
                            "pad shape",
                            "the size or the turn is not a number",
                        );
                        readable = false;
                    }
                }
            }
            "Dr" => {
                if w.len() < 4 {
                    bad(ctx, line, "pad drill", "fewer than the four fields of Dr");
                    readable = false;
                    continue;
                }
                match (
                    length(&w[1], unit),
                    length(&w[2], unit),
                    length(&w[3], unit),
                ) {
                    (Some(d), Some(x), Some(y)) if d >= 0 => {
                        drill = d;
                        offset = (x, y);
                    }
                    _ => {
                        bad(ctx, line, "pad drill", "not three numbers");
                        readable = false;
                    }
                }
                if w.get(4).map(String::as_str) == Some("O") {
                    let sides = (
                        w.get(5).and_then(|t| length(t, unit)),
                        w.get(6).and_then(|t| length(t, unit)),
                    );
                    match sides {
                        (Some(x), Some(y)) if x > 0 && y > 0 => oval = Some((x, y)),
                        _ => {
                            bad(ctx, line, "oval pad drill", "not two sizes above zero");
                            readable = false;
                        }
                    }
                }
            }
            "At" => {
                kind = match w.get(1).map(String::as_str) {
                    Some("STD") => Some("thru_hole"),
                    Some("SMD") => Some("smd"),
                    Some("CONN") => Some("connect"),
                    Some("HOLE") => Some("np_thru_hole"),
                    _ => None,
                };
                mask = w.get(3).and_then(|t| u32::from_str_radix(t, 16).ok());
                if kind.is_none() || mask.is_none() {
                    bad(
                        ctx,
                        line,
                        "pad type",
                        "not STD, SMD, CONN or HOLE with a layer mask in hexadecimal",
                    );
                    readable = false;
                }
            }
            "Po" => {
                at = match (
                    w.get(1).and_then(|t| length(t, unit)),
                    w.get(2).and_then(|t| length(t, unit)),
                ) {
                    (Some(x), Some(y)) => Some((x, y)),
                    _ => {
                        bad(ctx, line, "pad position", "not two numbers");
                        readable = false;
                        None
                    }
                };
            }
            // the net, which a library does not give, and the length of the die
            "Ne" | "Le" => {}
            other => ctx.ignore(&other.chars().take(40).collect::<String>()),
        }
    }
    if clearance {
        warn_clearance(ctx);
    }
    let (Some(number), Some(shape), Some(kind), Some(mask), Some(at)) =
        (number, shape, kind, mask, at)
    else {
        if readable {
            bad(
                ctx,
                first_line.saturating_sub(1),
                "pad",
                "it lacks its shape, its type or its position",
            );
        }
        return None;
    };
    if !readable {
        return None;
    }
    let mut slot = None;
    if let Some((x, y)) = oval {
        drill = x.min(y);
        slot = (x != y).then_some((x.max(y), y > x));
    }
    if drill > 0 && offset != (0, 0) {
        ctx.warn(
            "pad offset of a drilled pad",
            "the copper is read centred on the hole and not where the design has it",
        );
    }
    let mut shape_text = shape;
    if size.0 <= 0 || size.1 <= 0 {
        if kind == "np_thru_hole" && drill > 0 {
            size = match slot {
                Some((long, true)) => (drill, long),
                Some((long, false)) => (long, drill),
                None => (drill, drill),
            };
        } else {
            bad(ctx, first_line, "pad size", "not two numbers above zero");
            return None;
        }
    }
    if shape == "trapezoid" {
        let inner = (
            size.0.saturating_sub(delta.1.saturating_abs()),
            size.1.saturating_sub(delta.0.saturating_abs()),
        );
        if inner.0 > 0 && inner.1 > 0 {
            size = inner;
        }
    }
    if shape == "circle" && size.0 != size.1 {
        // a circle with two sizes is as wide as its smaller side
        let d = size.0.min(size.1);
        size = (d, d);
        shape_text = "circle";
    }
    let (layers, other_layers) = layer_names(mask);
    if other_layers {
        ctx.lose("pad layers other than copper, solder mask and paste", 1);
    }
    Some(PadDef {
        number,
        kind: kind.to_owned(),
        shape: shape_text.to_owned(),
        at,
        angle_udeg: orientation,
        size,
        drill: (drill > 0).then_some(drill),
        slot,
        offset,
        form: None,
        roundness: 0,
        layers,
        net: None,
        margins,
    })
}

/// Whether a legacy layer number is copper, solder mask or paste, the layers of the fabrication
/// files.
fn is_fabrication_layer(text: &str) -> bool {
    text.parse::<u32>()
        .is_ok_and(|n| n <= 15 || n == 18 || n == 19 || n == 22 || n == 23)
}

/// Reads one `$MODULE` block: `body` holds the lines between `$MODULE` and `$EndMODULE`, the first
/// of them on line `first_line + 1`.
fn parse_module(
    name: &str,
    first_line: usize,
    body: &[&str],
    unit: Unit,
    settings: &KicadSettings,
    new_id: &mut dyn FnMut() -> Id,
) -> Option<ReadFootprint> {
    let mut ctx = Ctx::new(settings, new_id);
    let mut def = FootprintDef {
        name: name.to_owned(),
        bottom: false,
        at: (0, 0),
        angle_udeg: 0,
        reference: String::new(),
        value: String::new(),
        pads: Vec::new(),
        extras: 0,
        margins: Margins::default(),
        net_ties: Vec::new(),
        copper_art: Vec::new(),
    };
    let mut clearance = false;
    let mut pads_seen = 0usize;
    let mut k = 0usize;
    while k < body.len() {
        let line = first_line + 1 + k;
        let text = body[k].trim();
        if text.is_empty() {
            k += 1;
            continue;
        }
        if text.len() > settings.max_string_bytes {
            ctx.push(KicadError::Limit {
                what: "the length of a line in bytes".to_owned(),
                value: text.len() as u64,
                limit: settings.max_string_bytes as u64,
                line,
                column: 0,
            });
            k += 1;
            continue;
        }
        let w = words(text);
        let Some(head) = w.first().map(String::as_str) else {
            k += 1;
            continue;
        };
        if margin_line(&w, unit, &mut def.margins, &mut clearance, &mut ctx, line) {
            k += 1;
            continue;
        }
        match head {
            "$PAD" | "$SHAPE3D" => {
                let end = if head == "$PAD" {
                    "$EndPAD"
                } else {
                    "$EndSHAPE3D"
                };
                let close = body[k + 1..]
                    .iter()
                    .position(|l| l.trim().starts_with(end))
                    .map(|p| k + 1 + p);
                let Some(close) = close else {
                    bad(&mut ctx, line, head, "the block is not closed");
                    if head == "$PAD" {
                        ctx.lose("pads that could not be read", 1);
                    }
                    break;
                };
                if head == "$PAD" {
                    pads_seen += 1;
                    if pads_seen > settings.max_items {
                        ctx.ignore("pad (over max_items)");
                    } else if let Some(pad) =
                        parse_pad(&body[k + 1..close], line + 1, unit, &mut ctx)
                    {
                        def.pads.push(pad);
                    } else {
                        ctx.lose("pads that could not be read", 1);
                    }
                } else {
                    def.extras += 1;
                }
                k = close + 1;
                continue;
            }
            "Po" => match (
                w.get(1).and_then(|t| length(t, unit)),
                w.get(2).and_then(|t| length(t, unit)),
                w.get(3).and_then(|t| angle(t)),
                w.get(4).map(String::as_str),
            ) {
                (Some(x), Some(y), Some(turn), Some(side)) if side == "15" || side == "0" => {
                    def.at = (x, y);
                    def.angle_udeg = turn;
                    def.bottom = side == "0";
                }
                _ => bad(
                    &mut ctx,
                    line,
                    "footprint position",
                    "not a position, a turn and the layer 0 or 15",
                ),
            },
            "At" => {
                let attribute = w.get(1).map(String::as_str).unwrap_or("");
                if attribute == "VIRTUAL" {
                    ctx.warn(
                        "part marked as not fitted or left out of the placement or the bill",
                        "the placement files and the bill of materials still list it",
                    );
                }
            }
            "DS" | "DC" | "DA" | "DP" => {
                def.extras += 1;
                if w.last().is_some_and(|l| is_fabrication_layer(l)) {
                    ctx.warn(
                        "drawing or zone of a footprint on copper, mask or paste",
                        "it is not in the fabrication files",
                    );
                }
            }
            // the points of a polygon follow its DP line and are counted with it
            "Dl" => {}
            "Li" | "Cd" | "Kw" | "Sc" | "AR" | "Op" => {}
            other => {
                let text_number = other
                    .strip_prefix('T')
                    .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
                match text_number {
                    Some("0") | Some("1") if w.len() >= 2 => {
                        let text = w[w.len() - 1].clone();
                        if other == "T0" {
                            def.reference = text;
                        } else {
                            def.value = text;
                        }
                    }
                    Some(_) => def.extras += 1,
                    None => ctx.ignore(&other.chars().take(40).collect::<String>()),
                }
            }
        }
        k += 1;
    }
    if clearance {
        warn_clearance(&mut ctx);
    }
    if name.is_empty() {
        bad(&mut ctx, first_line, "footprint", "it has no name");
        return None;
    }
    let mut layers = LayerMap::default();
    let built = build_footprint(&def, Margins::default(), &mut layers, &mut ctx);
    // the old format counts the inner layers from the bottom, and a library does not say how
    // many layers there are: the number is kept as the file has it
    if layers.layers.values().any(|l| l.name.starts_with("In")) {
        ctx.warn(
            "pad on an inner layer of an old library",
            "its number is kept and may be another layer on the board",
        );
    }
    ctx.keep("footprints", 1);
    ctx.keep("pads", built.pad_ids.len());
    ctx.lose("footprint graphics, texts and 3D models", def.extras);
    let id = ctx.id();
    let (diagnostics, quality) = ctx.finish();
    Some(ReadFootprint {
        id,
        footprint: built.footprint,
        layers: layers.layers,
        reference: def.reference,
        value: def.value,
        net_ties: Vec::new(),
        tie_copper: Vec::new(),
        version: "1".to_owned(),
        generator: String::new(),
        quality,
        diagnostics,
    })
}

fn add_quality(into: &mut QualityReport, from: &QualityReport) {
    for item in &from.kept {
        QualityReport::add(&mut into.kept, &item.category, item.count);
    }
    for item in &from.transformed {
        QualityReport::add(&mut into.transformed, &item.category, item.count);
    }
    for item in &from.dropped {
        QualityReport::add(&mut into.dropped, &item.category, item.count);
    }
}

/// Reads a `.mod` footprint library. Ids for the new objects come from `new_id`. The library is
/// refused with `PHOENIX-KICAD-018` unless the setting `legacy_formats` is on.
pub fn read_legacy_footprints(
    bytes: &[u8],
    settings: &KicadSettings,
    new_id: &mut dyn FnMut() -> Id,
) -> Result<ReadFootprintLibrary, Diagnostic> {
    let fail = |e: KicadError| e.diagnostic();
    if !settings.legacy_formats {
        let kind = detect_legacy(bytes).unwrap_or(LegacyKind::FootprintLibrary);
        return Err(fail(refusal(kind, settings)));
    }
    if detect_legacy(bytes) != Some(LegacyKind::FootprintLibrary) {
        return Err(fail(KicadError::NotKicad {
            expected: "a footprint library of KiCad 5 or older (PCBNEW-LibModule-V1)".to_owned(),
            found: "a file that does not start with it".to_owned(),
        }));
    }
    let (text, encoding) = decode_text(bytes, settings).map_err(fail)?;
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    if let Some(note) = encoding {
        diagnostics.push(note.diagnostic());
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let start = lines
        .iter()
        .position(|l| !l.trim().is_empty())
        .unwrap_or(lines.len());
    let first = lines.get(start).map(|l| l.trim()).unwrap_or("");
    let version: String = first
        .strip_prefix("PCBNEW-LibModule-V")
        .unwrap_or("")
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    if version != "1" {
        return Err(fail(KicadError::NotKicad {
            expected: "a footprint library of version 1 (PCBNEW-LibModule-V1)".to_owned(),
            found: format!("version `{}`", version.chars().take(20).collect::<String>()),
        }));
    }

    let mut unit = Unit::Decimil;
    let mut modules_seen = false;
    let mut index: Vec<(String, usize)> = Vec::new();
    let mut in_index = false;
    let mut footprints: Vec<ReadFootprint> = Vec::new();
    let mut quality = QualityReport::default();
    let mut ended = false;
    let mut i = start + 1;
    while i < lines.len() {
        let line = i + 1;
        let trimmed = lines[i].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }
        if trimmed == "$INDEX" {
            in_index = true;
        } else if trimmed == "$EndINDEX" {
            in_index = false;
        } else if in_index {
            index.push((trimmed.to_owned(), line));
        } else if let Some(rest) = trimmed.strip_prefix("Units") {
            let named = rest.trim();
            if modules_seen {
                bad_line(&mut diagnostics, line, "units", "after the first footprint");
            } else if named == "mm" {
                unit = Unit::Millimetre;
            } else {
                // inches and the rest are not read: a wrong unit would scale every footprint
                return Err(fail(KicadError::InvalidValue {
                    line,
                    column: 1,
                    what: "units".to_owned(),
                    reason: format!(
                        "`{}` is not a unit that is read (only decimils, and mm when named)",
                        named.chars().take(20).collect::<String>()
                    ),
                }));
            }
        } else if let Some(rest) = trimmed.strip_prefix("$MODULE") {
            modules_seen = true;
            if footprints.len() >= settings.max_items {
                diagnostics.push(
                    KicadError::Limit {
                        what: "the number of footprints".to_owned(),
                        value: footprints.len() as u64 + 1,
                        limit: settings.max_items as u64,
                        line,
                        column: 0,
                    }
                    .diagnostic(),
                );
                break;
            }
            let name = rest.trim();
            let close = lines[i + 1..]
                .iter()
                .position(|l| l.trim().starts_with("$EndMODULE"))
                .map(|p| i + 1 + p);
            let Some(close) = close else {
                bad_line(
                    &mut diagnostics,
                    line,
                    "footprint",
                    "the block is not closed: the file may be cut, and the footprint is left out",
                );
                break;
            };
            if let Some(read) =
                parse_module(name, line, &lines[i + 1..close], unit, settings, new_id)
            {
                add_quality(&mut quality, &read.quality);
                diagnostics.extend(read.diagnostics.iter().cloned());
                footprints.push(read);
            } else {
                bad_line(
                    &mut diagnostics,
                    line,
                    "footprint",
                    "it has no name and is left out",
                );
                QualityReport::add(&mut quality.dropped, "footprints that could not be read", 1);
            }
            i = close;
        } else if trimmed.starts_with("$EndLIBRARY") {
            ended = true;
            break;
        } else {
            let word: String = trimmed
                .split_whitespace()
                .next()
                .unwrap_or("")
                .chars()
                .take(40)
                .collect();
            diagnostics.push(
                KicadError::NotRead {
                    name: word,
                    count: 1,
                }
                .diagnostic(),
            );
        }
        i += 1;
    }
    if !ended {
        bad_line(
            &mut diagnostics,
            lines.len(),
            "library",
            "it does not end with $EndLIBRARY: the file may be cut",
        );
    }
    for (name, line) in &index {
        if !footprints.iter().any(|f| f.footprint.name == *name) {
            diagnostics.push(
                KicadError::MissingReference {
                    what: format!(
                        "footprint `{}` of the index",
                        name.chars().take(60).collect::<String>()
                    ),
                    line: *line,
                }
                .diagnostic(),
            );
        }
    }
    Ok(ReadFootprintLibrary {
        footprints,
        version,
        unit: match unit {
            Unit::Decimil => "decimil".to_owned(),
            Unit::Millimetre => "mm".to_owned(),
            Unit::Mil => "mil".to_owned(),
        },
        quality,
        diagnostics,
    })
}

pub(crate) fn bad_line(diagnostics: &mut Vec<Diagnostic>, line: usize, what: &str, reason: &str) {
    diagnostics.push(
        KicadError::InvalidValue {
            line,
            column: 1,
            what: what.to_owned(),
            reason: reason.to_owned(),
        }
        .diagnostic(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on() -> KicadSettings {
        KicadSettings {
            legacy_formats: true,
            ..KicadSettings::default()
        }
    }

    fn read(text: &str) -> Result<ReadFootprintLibrary, Diagnostic> {
        let mut ids = crate::sequential_ids().unwrap();
        read_legacy_footprints(text.as_bytes(), &on(), &mut ids)
    }

    #[test]
    fn decimals_are_scaled_exactly_and_bad_numbers_are_none() {
        assert_eq!(scaled("1", 2540), Some(2540));
        assert_eq!(scaled("-1.5", 1_000_000), Some(-1_500_000));
        assert_eq!(scaled("+.5", 1_000_000), Some(500_000));
        assert_eq!(scaled("0.0000004", 1_000_000), Some(0));
        assert_eq!(scaled("0.0000005", 1_000_000), Some(1));
        assert_eq!(scaled("1.016", 1_000_000), Some(1_016_000));
        assert_eq!(scaled("0.89916", 1_000_000), Some(899_160));
        for bad in [
            "",
            "-",
            ".",
            "abc",
            "1e3",
            "1.2.3",
            "--1",
            "1 2",
            "9999999999999999",
        ] {
            assert_eq!(scaled(bad, 1), None, "{bad}");
        }
        assert_eq!(length("984", Unit::Decimil), Some(2_499_360));
        assert_eq!(length("1e999", Unit::Decimil), None);
        assert_eq!(length("99999999999", Unit::Millimetre), None);
        assert_eq!(angle("900"), Some(90_000_000));
        assert_eq!(angle("-450"), Some(-45_000_000));
        assert_eq!(angle("3600"), Some(0));
        assert_eq!(angle("x"), None);
    }

    #[test]
    fn words_keep_quoted_text_together() {
        assert_eq!(words("Sh \"1\" C 5"), vec!["Sh", "1", "C", "5"]);
        assert_eq!(words("T0 0 0 \"A B\" x"), vec!["T0", "0", "0", "A B", "x"]);
        assert_eq!(words("a \"b\\\"c\""), vec!["a", "b\"c"]);
        assert_eq!(words("a \"open"), vec!["a", "open"]);
        assert_eq!(words("  "), Vec::<String>::new());
        assert_eq!(words("\"\""), vec![String::new()]);
    }

    #[test]
    fn the_layer_mask_names_copper_paste_and_mask() {
        let (names, other) = layer_names(0x00E0_FFFF);
        assert_eq!(names, vec!["*.Cu", "*.Mask"]);
        assert!(other);
        let (names, other) = layer_names(0x0088_8000);
        assert_eq!(names, vec!["F.Cu", "F.Paste", "F.Mask"]);
        assert!(!other);
        let (names, _) = layer_names(0x0000_0001);
        assert_eq!(names, vec!["B.Cu"]);
        let (names, _) = layer_names(0x0000_0006);
        assert_eq!(names, vec!["In1.Cu", "In2.Cu"]);
        let (names, _) = layer_names(0x0044_0000);
        assert_eq!(names, vec!["B.Paste", "B.Mask"]);
        assert_eq!(layer_names(0).0, Vec::<String>::new());
    }

    const LIB: &str = "PCBNEW-LibModule-V1  01/01/2000 00:00:00
# encoding utf-8
$INDEX
RES
$EndINDEX
$MODULE RES
Po 0 0 0 15 00000000 00000000 ~~
Li RES
Cd a note
Kw a key
Sc 0
AR path
Op 0 0 0
At SMD
T0 0 -500 600 600 0 120 N V 21 N \"REF**\"
T1 0 500 600 600 0 120 N V 21 N \"VAL**\"
T2 0 0 600 600 0 120 N V 21 N \"other\"
DS -100 -100 100 -100 120 21
DC 0 0 100 0 120 19
.SolderMask 40
$PAD
Sh \"1\" R 500 600 0 0 900
Dr 0 0 0
At SMD N 00888000
Ne 0 \"\"
Po -300 0
$EndPAD
$PAD
Sh \"2\" O 800 1600 0 0 0
Dr 400 100 0 O 400 800
At STD N 00E0FFFF
Ne 0 \"\"
Po 300 0
.SolderPasteRatio -0.1
$EndPAD
$SHAPE3D
Na \"x.wrl\"
Sc 1 1 1
$EndSHAPE3D
$EndMODULE RES
$EndLIBRARY
";

    #[test]
    fn a_library_gives_footprints_with_pads_in_nanometres() {
        let lib = read(LIB).unwrap();
        assert_eq!(lib.version, "1");
        assert_eq!(lib.unit, "decimil");
        assert_eq!(lib.footprints.len(), 1);
        let fp = &lib.footprints[0];
        assert_eq!(fp.footprint.name, "RES");
        assert_eq!(
            (fp.reference.as_str(), fp.value.as_str()),
            ("REF**", "VAL**")
        );
        assert_eq!(fp.footprint.pads.len(), 2);
        let pad = |n: &str| fp.footprint.pads.values().find(|p| p.number == n).unwrap();
        let one = pad("1");
        assert_eq!((one.at.x_nm.get(), one.at.y_nm.get()), (-762_000, 0));
        assert_eq!(one.rotation.get(), 90_000_000);
        assert_eq!(one.layers.len(), 3);
        assert_eq!(one.drill, None);
        assert!(matches!(
            one.shape,
            eh3d_phoenix_board::PadShape::Rect { .. }
        ));
        assert_eq!(one.margins.mask.map(|m| m.get()), Some(101_600));
        let two = pad("2");
        assert!(matches!(
            two.shape,
            eh3d_phoenix_board::PadShape::Oblong { .. }
        ));
        assert_eq!(two.drill.map(|d| d.get()), Some(1_016_000));
        let slot = two.long_slot().unwrap();
        assert_eq!((slot.length.get(), slot.upright), (2_032_000, true));
        assert!(two.plated);
        // 3 layers: the two outer ones are always there, the mask pair is two more
        assert_eq!(two.layers.len(), 4);
        // a ratio of -0.1 of the longer side (4 064 000 nm): of the two shares, the one with less paste
        assert_eq!(two.margins.paste.map(|m| m.get()), Some(-406_400));
        let lost: Vec<&str> = fp
            .quality
            .dropped
            .iter()
            .map(|i| i.category.as_str())
            .collect();
        assert!(
            lost.contains(&"footprint graphics, texts and 3D models"),
            "{lost:?}"
        );
        assert!(lost.contains(&"pad layers other than copper, solder mask and paste"));
        assert_eq!(
            lib.quality
                .kept
                .iter()
                .find(|i| i.category == "pads")
                .map(|i| i.count),
            Some(2)
        );
    }

    #[test]
    fn a_pad_on_an_inner_layer_is_told() {
        let told = |text: &str| {
            read(text)
                .unwrap()
                .diagnostics
                .iter()
                .any(|d| d.message.contains("inner layer"))
        };
        assert!(told(&LIB.replace("At SMD N 00888000", "At SMD N 00000002")));
        assert!(!told(LIB));
    }

    #[test]
    fn millimetres_and_the_missing_pieces_are_handled() {
        let text = LIB.replace("# encoding utf-8", "# encoding utf-8\nUnits mm");
        let lib = read(&text).unwrap();
        assert_eq!(lib.unit, "mm");
        let one = lib.footprints[0]
            .footprint
            .pads
            .values()
            .find(|p| p.number == "1")
            .unwrap();
        assert_eq!(one.at.x_nm.get(), -300_000_000);
        // a file with neither the index entry nor the end line says so
        let cut = LIB.replace("$EndLIBRARY\n", "");
        let lib = read(&cut).unwrap();
        assert!(lib
            .diagnostics
            .iter()
            .any(|d| d.message.contains("$EndLIBRARY")));
        let lone = LIB.replace("$INDEX\nRES\n", "$INDEX\nRES\nGHOST\n");
        let lib = read(&lone).unwrap();
        assert!(
            lib.diagnostics
                .iter()
                .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-008")
                    && d.message.contains("GHOST"))
        );
    }

    #[test]
    fn what_is_not_read_is_refused_or_named() {
        let s = KicadSettings::default();
        let mut ids = crate::sequential_ids().unwrap();
        let off = read_legacy_footprints(LIB.as_bytes(), &s, &mut ids).unwrap_err();
        assert_eq!(off.code.as_deref(), Some("PHOENIX-KICAD-018"));
        assert!(off.message.contains("legacy_formats"));
        for text in [
            "PCBNEW-LibModule-V2\n",
            "PCBNEW-LibModule-V\n",
            "PCBNEW-LibModule-V1\nUnits inches\n",
            "(footprint \"A\")",
            "",
        ] {
            assert!(read(text).is_err(), "{text:?}");
        }
        let unknown = LIB.replace("Kw a key", "Zz what");
        let lib = read(&unknown).unwrap();
        assert!(lib
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-006") && d.message.contains("Zz")));
        let broken = LIB.replace("Sh \"1\" R 500 600 0 0 900", "Sh \"1\" Q 500 600 0 0 900");
        let lib = read(&broken).unwrap();
        assert_eq!(lib.footprints[0].footprint.pads.len(), 1);
        assert!(lib
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-005")));
        let open = LIB.replace("$EndPAD\n$PAD\nSh \"2\"", "$PAD\nSh \"2\"");
        let lib = read(&open).unwrap();
        assert!(lib.footprints[0].footprint.pads.len() <= 1);
    }

    #[test]
    fn every_cut_of_the_library_reads_or_is_refused_without_panicking() {
        for cut in 0..=LIB.len() {
            if !LIB.is_char_boundary(cut) {
                continue;
            }
            let _ = read(&LIB[..cut]);
        }
    }

    #[test]
    fn damaged_libraries_never_panic() {
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut step = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..1500 {
            let mut bytes = LIB.as_bytes().to_vec();
            for _ in 0..(step() % 6 + 1) {
                let at = (step() as usize) % bytes.len();
                bytes[at] = (step() >> 16) as u8;
            }
            let mut ids = crate::sequential_ids().unwrap();
            let _ = read_legacy_footprints(&bytes, &on(), &mut ids);
        }
    }
}
