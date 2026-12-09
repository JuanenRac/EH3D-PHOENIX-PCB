// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Symbol libraries of KiCad 5 and before: a `.lib` file whose first line is
//! `EESchema-LIBRARY Version 2.x`, read into the symbols of the schematic model, the same model
//! that a `.kicad_sym` file gives, and the `.dcm` file of descriptions that goes with it
//! (`EESchema-DOCLIB`).
//!
//! The file is line-based text: one `DEF` ... `ENDDEF` block for each symbol, with its fields
//! (`F0`, `F1`, ...), the aliases, the list of footprints and a `DRAW` section of drawing items
//! and pins. Lengths are in thousandths of an inch (mils), with y pointing up as in the model.
//! What the model holds of a symbol is its name and its pins (number and position); the drawing,
//! the names and electrical types of the pins, the fields and the footprint list are counted as
//! left out, as for a `.kicad_sym` file. An alias is a symbol of its own with the pins of the one
//! it names.
//!
//! Both readers run only when the setting `legacy_formats` is on; without it the file is refused
//! with `PHOENIX-KICAD-018`.

use eh3d_diagnostic::Diagnostic;
use eh3d_phoenix_board::Id;
use eh3d_phoenix_hub::QualityReport;

use crate::conv::{decode_text, Ctx};
use crate::error::KicadError;
use crate::legacy::{detect_legacy, refusal, LegacyKind};
use crate::legacy_mod::{bad, bad_line, length, words, Unit};
use crate::settings::KicadSettings;
use crate::symbols::{build_symbol, PinDef, ReadSymbols, SymbolDef};

/// The electrical type of a pin as the file writes it, in the words of a `.kicad_sym` file.
fn electrical(letter: &str) -> Option<&'static str> {
    Some(match letter {
        "I" => "input",
        "O" => "output",
        "B" => "bidirectional",
        "T" => "tri_state",
        "P" => "passive",
        "U" => "unspecified",
        "W" => "power_in",
        "w" => "power_out",
        "C" => "open_collector",
        "E" => "open_emitter",
        "N" => "no_connect",
        _ => return None,
    })
}

/// The version of a header line of the form `<marker> Version 2.4`, when it is 2.0 to 2.4.
fn header_version(first: &str, marker: &str) -> Option<String> {
    let rest = first.strip_prefix(marker)?.trim_start();
    let rest = rest.strip_prefix("Version")?.trim_start();
    let token = rest.split_whitespace().next()?;
    let (major, minor) = token.split_once('.')?;
    let major: u32 = major.parse().ok()?;
    let minor: u32 = minor.parse().ok()?;
    (major == 2 && minor <= 4).then(|| token.to_owned())
}

/// A pin line: `X name number x y length orientation size_number size_name unit convert type
/// [shape]`.
fn parse_pin(w: &[String], line: usize, ctx: &mut Ctx) -> Option<PinDef> {
    if w.len() < 12 {
        bad(ctx, line, "pin", "fewer than the twelve fields of X");
        return None;
    }
    let (Some(x), Some(y)) = (length(&w[3], Unit::Mil), length(&w[4], Unit::Mil)) else {
        bad(ctx, line, "pin position", "not two numbers in range");
        return None;
    };
    let (Ok(unit), Ok(style)) = (w[9].parse::<u32>(), w[10].parse::<u32>()) else {
        bad(
            ctx,
            line,
            "pin unit",
            "the unit and the style are not whole numbers",
        );
        return None;
    };
    let Some(kind) = electrical(&w[11]) else {
        bad(ctx, line, "pin type", "not one of I O B T P U W w C E N");
        return None;
    };
    let name = if w[1] == "~" { "" } else { w[1].as_str() };
    Some(PinDef {
        number: w[2].clone(),
        name: name.to_owned(),
        electrical: kind.to_owned(),
        at: (x, y),
        unit,
        style,
        hidden: w.get(12).is_some_and(|shape| shape.starts_with('N')),
    })
}

/// Reads one `DEF` block (`body` holds the lines up to `ENDDEF`, the first on line `line + 1`):
/// the symbol and, after it, one symbol for each alias.
fn parse_def(
    w: &[String],
    line: usize,
    body: &[&str],
    max_pins: usize,
    ctx: &mut Ctx,
) -> Vec<SymbolDef> {
    if w.len() < 10 {
        bad(ctx, line, "symbol", "fewer than the ten fields of DEF");
        return Vec::new();
    }
    let mut def = SymbolDef {
        name: w[1].clone(),
        power: w[9] == "P",
        line: u32::try_from(line).unwrap_or(u32::MAX),
        ..SymbolDef::default()
    };
    let mut aliases: Vec<String> = Vec::new();
    let mut in_draw = false;
    let mut in_footprints = false;
    let mut pins_seen = 0usize;
    for (n, raw) in body.iter().enumerate() {
        let lno = line + 1 + n;
        let text = raw.trim();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        if text.len() > ctx.settings.max_string_bytes {
            bad(
                ctx,
                lno,
                "line",
                "longer than max_string_bytes; it is left out",
            );
            continue;
        }
        let ww = words(text);
        let Some(head) = ww.first().map(String::as_str) else {
            continue;
        };
        if in_footprints {
            in_footprints = head != "$ENDFPLIST";
            continue;
        }
        if in_draw {
            match head {
                "ENDDRAW" => in_draw = false,
                "X" => {
                    pins_seen += 1;
                    if pins_seen > max_pins {
                        ctx.ignore("pin (over max_items)");
                    } else if let Some(pin) = parse_pin(&ww, lno, ctx) {
                        def.pins.push(pin);
                    } else {
                        ctx.lose("pins that could not be read", 1);
                    }
                }
                "S" | "C" | "A" | "P" | "T" | "B" => def.graphics += 1,
                other => ctx.ignore(&other.chars().take(40).collect::<String>()),
            }
            continue;
        }
        match head {
            "DRAW" => in_draw = true,
            "$FPLIST" => in_footprints = true,
            "ALIAS" => aliases.extend(ww.iter().skip(1).cloned()),
            other
                if other.len() > 1
                    && other.starts_with('F')
                    && other[1..].bytes().all(|b| b.is_ascii_digit()) => {}
            other => ctx.ignore(&other.chars().take(40).collect::<String>()),
        }
    }
    if in_draw {
        bad(ctx, line, "symbol", "its DRAW section is not closed");
    }
    let mut defs = vec![def.clone()];
    for alias in aliases {
        defs.push(SymbolDef {
            name: alias,
            graphics: 0,
            ..def.clone()
        });
    }
    defs
}

/// The definitions of a `.lib` library with the places and the types of their pins, for the nets
/// of a schematic. The caller asks for them, so the setting `legacy_formats` is not looked at.
pub(crate) fn legacy_symbol_defs(
    bytes: &[u8],
    settings: &KicadSettings,
    new_id: &mut dyn FnMut() -> Id,
) -> Result<(Vec<SymbolDef>, Vec<Diagnostic>), Diagnostic> {
    let (defs, _, ctx) = parse_library(bytes, settings, new_id)?;
    Ok((defs, ctx.finish().0))
}

/// Reads a `.lib` symbol library. Ids for the new objects come from `new_id`. The library is
/// refused with `PHOENIX-KICAD-018` unless the setting `legacy_formats` is on.
pub fn read_legacy_symbols(
    bytes: &[u8],
    settings: &KicadSettings,
    new_id: &mut dyn FnMut() -> Id,
) -> Result<ReadSymbols, Diagnostic> {
    let fail = |e: KicadError| e.diagnostic();
    if !settings.legacy_formats {
        let kind = detect_legacy(bytes).unwrap_or(LegacyKind::SymbolLibrary);
        return Err(fail(refusal(kind, settings)));
    }
    let (defs, version, mut ctx) = parse_library(bytes, settings, new_id)?;
    let mut symbols = std::collections::BTreeMap::new();
    let mut pin_count = 0usize;
    for def in &defs {
        let (symbol, _) = build_symbol(def, &def.name, None, (false, false), &mut ctx);
        pin_count += symbol.pins.len();
        ctx.lose("symbol graphics", def.graphics);
        let id = ctx.id();
        symbols.insert(id, symbol);
    }
    ctx.keep("symbols", symbols.len());
    ctx.keep("pins", pin_count);
    let (diagnostics, quality) = ctx.finish();
    Ok(ReadSymbols {
        symbols,
        version,
        generator: String::new(),
        quality,
        diagnostics,
    })
}

fn parse_library<'a>(
    bytes: &[u8],
    settings: &'a KicadSettings,
    new_id: &'a mut dyn FnMut() -> Id,
) -> Result<(Vec<SymbolDef>, String, Ctx<'a>), Diagnostic> {
    let fail = |e: KicadError| e.diagnostic();
    if detect_legacy(bytes) != Some(LegacyKind::SymbolLibrary) {
        return Err(fail(KicadError::NotKicad {
            expected: "a symbol library of KiCad 5 or older (EESchema-LIBRARY)".to_owned(),
            found: "a file that does not start with it".to_owned(),
        }));
    }
    let (text, encoding) = decode_text(bytes, settings).map_err(fail)?;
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
    let Some(version) = header_version(first, "EESchema-LIBRARY") else {
        return Err(fail(KicadError::NotKicad {
            expected: "a symbol library of version 2.0 to 2.4 (EESchema-LIBRARY Version 2.x)"
                .to_owned(),
            found: format!("`{}`", first.chars().take(40).collect::<String>()),
        }));
    };
    let mut ctx = Ctx::new(settings, new_id);
    if let Some(note) = encoding {
        ctx.push(note);
    }
    let mut defs: Vec<SymbolDef> = Vec::new();
    let mut i = start + 1;
    while i < lines.len() {
        let line = i + 1;
        let trimmed = lines[i].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }
        let w = words(trimmed);
        let head = w.first().map(String::as_str).unwrap_or("");
        if head == "DEF" {
            let close = lines[i + 1..]
                .iter()
                .position(|l| l.trim().starts_with("ENDDEF"))
                .map(|p| i + 1 + p);
            let Some(close) = close else {
                bad(
                    &mut ctx,
                    line,
                    "symbol",
                    "the block is not closed: the file may be cut, and the symbol is left out",
                );
                break;
            };
            if defs.len() >= settings.max_items {
                ctx.ignore("symbol (over max_items)");
            } else {
                let found = parse_def(&w, line, &lines[i + 1..close], settings.max_items, &mut ctx);
                defs.extend(found);
            }
            i = close;
        } else {
            ctx.ignore(&head.chars().take(40).collect::<String>());
        }
        i += 1;
    }
    Ok((defs, version, ctx))
}

/// The description of one symbol from a `.dcm` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolDoc {
    /// The name of the symbol.
    pub name: String,
    /// The description (`D`).
    pub description: String,
    /// The keywords (`K`).
    pub keywords: String,
    /// The link to the datasheet (`F`).
    pub datasheet: String,
}

/// A `.dcm` file read.
#[derive(Debug, Clone)]
pub struct ReadSymbolDocs {
    /// The descriptions, in the order of the file.
    pub docs: Vec<SymbolDoc>,
    /// The version the file declares.
    pub version: String,
    /// What was kept, changed and left out.
    pub quality: QualityReport,
    /// What was found, in order.
    pub diagnostics: Vec<Diagnostic>,
}

/// Reads a `.dcm` file of descriptions. The model of the schematic holds none of them, so they
/// are returned as they are. The file is refused with `PHOENIX-KICAD-018` unless the setting
/// `legacy_formats` is on.
pub fn read_legacy_symbol_docs(
    bytes: &[u8],
    settings: &KicadSettings,
) -> Result<ReadSymbolDocs, Diagnostic> {
    let fail = |e: KicadError| e.diagnostic();
    if !settings.legacy_formats {
        let kind = detect_legacy(bytes).unwrap_or(LegacyKind::SymbolDocs);
        return Err(fail(refusal(kind, settings)));
    }
    if detect_legacy(bytes) != Some(LegacyKind::SymbolDocs) {
        return Err(fail(KicadError::NotKicad {
            expected: "the descriptions of a symbol library of KiCad 5 or older (EESchema-DOCLIB)"
                .to_owned(),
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
    let Some(version) = header_version(first, "EESchema-DOCLIB") else {
        return Err(fail(KicadError::NotKicad {
            expected: "descriptions of version 2.0 to 2.4 (EESchema-DOCLIB Version 2.x)".to_owned(),
            found: format!("`{}`", first.chars().take(40).collect::<String>()),
        }));
    };
    let mut docs: Vec<SymbolDoc> = Vec::new();
    let mut current: Option<SymbolDoc> = None;
    let mut unknown: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for (n, raw) in lines.iter().enumerate().skip(start + 1) {
        let line = n + 1;
        let text = raw.trim();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        if text.len() > settings.max_string_bytes {
            bad_line(
                &mut diagnostics,
                line,
                "line",
                "longer than max_string_bytes; it is left out",
            );
            continue;
        }
        let (head, rest) = match text.split_once(char::is_whitespace) {
            Some((head, rest)) => (head, rest.trim()),
            None => (text, ""),
        };
        match head {
            "$CMP" => {
                if current.is_some() {
                    bad_line(
                        &mut diagnostics,
                        line,
                        "description",
                        "the previous block is not closed and is left out",
                    );
                }
                if rest.is_empty() {
                    bad_line(&mut diagnostics, line, "description", "it has no name");
                    current = None;
                } else {
                    current = Some(SymbolDoc {
                        name: rest.to_owned(),
                        description: String::new(),
                        keywords: String::new(),
                        datasheet: String::new(),
                    });
                }
            }
            "$ENDCMP" => match current.take() {
                Some(doc) if docs.len() < settings.max_items => docs.push(doc),
                Some(_) => {
                    *unknown
                        .entry("description (over max_items)".to_owned())
                        .or_insert(0) += 1
                }
                None => bad_line(
                    &mut diagnostics,
                    line,
                    "description",
                    "$ENDCMP without a $CMP",
                ),
            },
            "D" | "K" | "F" => match current.as_mut() {
                Some(doc) => match head {
                    "D" => doc.description = rest.to_owned(),
                    "K" => doc.keywords = rest.to_owned(),
                    _ => doc.datasheet = rest.to_owned(),
                },
                None => bad_line(
                    &mut diagnostics,
                    line,
                    "description",
                    "a line outside a $CMP block",
                ),
            },
            other => {
                *unknown
                    .entry(other.chars().take(40).collect::<String>())
                    .or_insert(0) += 1;
            }
        }
    }
    if current.is_some() {
        bad_line(
            &mut diagnostics,
            lines.len(),
            "description",
            "the last block is not closed: the file may be cut, and it is left out",
        );
    }
    let mut quality = QualityReport::default();
    QualityReport::add(&mut quality.kept, "symbol descriptions", docs.len());
    for (name, count) in unknown {
        diagnostics.push(
            KicadError::NotRead {
                name: name.clone(),
                count,
            }
            .diagnostic(),
        );
        QualityReport::add(&mut quality.dropped, &format!("`{name}` elements"), count);
    }
    Ok(ReadSymbolDocs {
        docs,
        version,
        quality,
        diagnostics,
    })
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

    const LIB: &str = "EESchema-LIBRARY Version 2.4
#encoding utf-8
#
# R
#
DEF R R 0 0 N Y 1 F N
F0 \"R\" 80 0 50 V V C CNN
F1 \"R\" 0 0 50 V V C CNN
F2 \"\" -70 0 50 V I C CNN
ALIAS R_Small
$FPLIST
 R_*
$ENDFPLIST
DRAW
S -40 -100 40 100 0 1 10 N
X ~ 1 0 150 50 D 50 50 1 1 P
X ~ 2 0 -150 50 U 50 50 1 1 P
ENDDRAW
ENDDEF
#
# +5V
#
DEF +5V #PWR 0 0 Y Y 1 F P
DRAW
P 2 0 1 0 -30 50 0 100 N
X +5V 1 0 0 0 U 50 50 1 1 W N
ENDDRAW
ENDDEF
#
#End Library
";

    fn read(text: &str) -> Result<ReadSymbols, Diagnostic> {
        let mut ids = crate::sequential_ids().unwrap();
        read_legacy_symbols(text.as_bytes(), &on(), &mut ids)
    }

    #[test]
    fn a_library_gives_symbols_aliases_and_pins_in_nanometres() {
        let lib = read(LIB).unwrap();
        assert_eq!(lib.version, "2.4");
        // R, its alias and the supply
        assert_eq!(lib.symbols.len(), 3);
        let by_name = |name: &str| lib.symbols.values().find(|s| s.name == name).unwrap();
        let r = by_name("R");
        assert_eq!(r.pins.len(), 2);
        let top = r.pins.values().find(|p| p.number == "1").unwrap();
        let at = top.at.unwrap();
        // 150 mils up, with y pointing up as in the model
        assert_eq!((at.x_nm.get(), at.y_nm.get()), (0, 3_810_000));
        assert_eq!(by_name("R_Small").pins.len(), 2);
        assert_eq!(by_name("+5V").pins.len(), 1);
        let kept = |name: &str| {
            lib.quality
                .kept
                .iter()
                .find(|i| i.category == name)
                .map(|i| i.count)
        };
        assert_eq!(kept("symbols"), Some(3));
        assert_eq!(kept("pins"), Some(5));
        let lost = lib
            .quality
            .dropped
            .iter()
            .find(|i| i.category == "symbol graphics")
            .map(|i| i.count);
        assert_eq!(lost, Some(2));
    }

    #[test]
    fn the_setting_the_header_and_damage_are_handled() {
        let mut ids = crate::sequential_ids().unwrap();
        let off =
            read_legacy_symbols(LIB.as_bytes(), &KicadSettings::default(), &mut ids).unwrap_err();
        assert_eq!(off.code.as_deref(), Some("PHOENIX-KICAD-018"));
        assert!(off.message.contains("legacy_formats"));
        for text in [
            "EESchema-LIBRARY Version 3.0\n",
            "EESchema-LIBRARY Version 2.9\n",
            "EESchema-LIBRARY Version x\n",
            "EESchema-LIBRARY\n",
            "(kicad_symbol_lib)",
            "",
        ] {
            assert!(read(text).is_err(), "{text:?}");
        }
        // a pin that is short, a pin of an unknown type and a position out of range
        let broken = LIB
            .replace("X ~ 1 0 150 50 D 50 50 1 1 P", "X ~ 1 0 150")
            .replace(
                "X ~ 2 0 -150 50 U 50 50 1 1 P",
                "X ~ 2 0 -150 50 U 50 50 1 1 Q",
            );
        let lib = read(&broken).unwrap();
        let r = lib.symbols.values().find(|s| s.name == "R").unwrap();
        assert_eq!(r.pins.len(), 0);
        let bad = lib
            .diagnostics
            .iter()
            .filter(|d| d.code.as_deref() == Some("PHOENIX-KICAD-005"))
            .count();
        assert_eq!(bad, 2);
        let far = LIB.replace("X ~ 1 0 150", "X ~ 1 0 99999999999");
        let lib = read(&far).unwrap();
        assert_eq!(
            lib.symbols
                .values()
                .find(|s| s.name == "R")
                .unwrap()
                .pins
                .len(),
            1
        );
        // an unknown record is named, a block that is not closed is left out
        let unknown = LIB.replace("ALIAS R_Small", "ZZ what");
        let lib = read(&unknown).unwrap();
        assert!(lib
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-006") && d.message.contains("ZZ")));
        let open = LIB.replace("ENDDEF\n#\n# +5V", "#\n# +5V");
        let lib = read(&open).unwrap();
        assert!(lib
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-005")
                || d.code.as_deref() == Some("PHOENIX-KICAD-006")));
    }

    #[test]
    fn a_hidden_power_pin_and_the_pin_types_are_kept() {
        assert_eq!(electrical("W"), Some("power_in"));
        assert_eq!(electrical("w"), Some("power_out"));
        assert_eq!(electrical("Q"), None);
        let mut w: Vec<String> = "X +5V 1 0 0 0 U 50 50 1 1 W N"
            .split(' ')
            .map(str::to_owned)
            .collect();
        let settings = on();
        let mut ids = crate::sequential_ids().unwrap();
        let mut ctx = Ctx::new(&settings, &mut ids);
        let pin = parse_pin(&w, 1, &mut ctx).unwrap();
        assert!(pin.hidden);
        assert_eq!(pin.electrical, "power_in");
        w.pop();
        assert!(!parse_pin(&w, 1, &mut ctx).unwrap().hidden);
    }

    #[test]
    fn the_descriptions_are_read_and_the_damage_is_named() {
        let dcm = "EESchema-DOCLIB  Version 2.0
#
$CMP R
D Resistor
K R res resistor
F ~
$ENDCMP
#
$CMP C
D Capacitor
$ENDCMP
";
        let docs = read_legacy_symbol_docs(dcm.as_bytes(), &on()).unwrap();
        assert_eq!(docs.version, "2.0");
        assert_eq!(docs.docs.len(), 2);
        assert_eq!(docs.docs[0].description, "Resistor");
        assert_eq!(docs.docs[0].keywords, "R res resistor");
        assert_eq!(docs.docs[1].datasheet, "");
        assert!(docs.diagnostics.is_empty());
        let off = read_legacy_symbol_docs(dcm.as_bytes(), &KicadSettings::default()).unwrap_err();
        assert_eq!(off.code.as_deref(), Some("PHOENIX-KICAD-018"));
        let cut = format!("{dcm}$CMP L\nD Inductor\n");
        let docs = read_legacy_symbol_docs(cut.as_bytes(), &on()).unwrap();
        assert_eq!(docs.docs.len(), 2);
        assert_eq!(docs.diagnostics.len(), 1);
        let odd = dcm.replace("D Resistor", "Z what\nD Resistor");
        let docs = read_legacy_symbol_docs(odd.as_bytes(), &on()).unwrap();
        assert!(docs
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-006")));
        for text in [
            "EESchema-DOCLIB Version 3.0\n",
            "EESchema-DOCLIB\n",
            "x",
            "",
        ] {
            assert!(
                read_legacy_symbol_docs(text.as_bytes(), &on()).is_err(),
                "{text:?}"
            );
        }
    }

    #[test]
    fn every_cut_and_damage_with_a_fixed_seed_is_survived() {
        for cut in 0..=LIB.len() {
            if LIB.is_char_boundary(cut) {
                let _ = read(&LIB[..cut]);
            }
        }
        let dcm = "EESchema-DOCLIB  Version 2.0\n$CMP R\nD Resistor\nK r\n$ENDCMP\n";
        for cut in 0..=dcm.len() {
            let _ = read_legacy_symbol_docs(&dcm.as_bytes()[..cut], &on());
        }
        let mut state = 0x1234_5678_9ABC_DEF1u64;
        let mut step = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..1000 {
            let mut bytes = LIB.as_bytes().to_vec();
            for _ in 0..(step() % 6 + 1) {
                let at = (step() as usize) % bytes.len();
                bytes[at] = (step() >> 16) as u8;
            }
            let mut ids = crate::sequential_ids().unwrap();
            let _ = read_legacy_symbols(&bytes, &on(), &mut ids);
            let _ = read_legacy_symbol_docs(&bytes, &on());
        }
    }
}
