// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/eagle_import.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `eagle-import`: turn an EAGLE board (`.brd`, XML or the binary form of versions 3 to
//! 5) into a board of the design model and write it, as the canonical JSON of a board, to a new
//! file. A board carries its own packages, so no library is needed. `--sch` names the schematic of
//! the board: it gives a value to the parts that the board has none for, and what the two disagree
//! on is counted.
//!
//! The files are only read, and the output is never written over a file that exists.
//!
//! Exit codes: 0 done, 3 the board was written but something of the files is not in it as they say
//! it (warnings only), 1 the input, the board or the output could not be used, 2 wrong use.

use std::collections::BTreeMap;
use std::io::Write;

use eh3d_phoenix_board::Board;
use eh3d_phoenix_eagle_board::{
    read_board_with_limits, read_schematic_with_limits, title, Diagnostic, Severity, ITEM_LEFT_OUT,
    NOT_READ, OPTION_UNUSABLE, OUTPUT_UNUSABLE, TITLE_LANGUAGES, UNREADABLE,
};
use eh3d_phoenix_schematic::Schematic;
use serde_json::json;

use crate::check::{id_source, read_text, take_conversion_notes};

pub(crate) const USAGE: &str = "\
phoenix eagle-import [--sch FILE] [--to-board FILE] [--json] [--lang CODE] <board.brd>

  eagle-import  turn an EAGLE board (XML, or binary of versions 3 to 5) into a board of the design
                model: layers, outline, packages and parts with their values, nets, tracks, vias,
                pours, silkscreen and dimensions; what is not read is listed with its code
  --sch FILE    the schematic of the board: it gives a value to the parts that have none on the
                board, and the parts whose values differ are counted (the board is kept)
  --to-board FILE
                write the board to a new file (an existing file is never replaced); without it
                only the report is printed
  --json        print the report as JSON
  --lang CODE   the titles of the codes in en, es, de, fr, it, ja, zh or pt
";

#[derive(Debug, Default)]
struct Options {
    json: bool,
    lang: Option<&'static str>,
    sch: Option<String>,
    to_board: Option<String>,
    inputs: Vec<String>,
}

/// Why the command stops: the code and what is wrong.
type Stop = (&'static str, String);

fn parse_options(args: &[&str]) -> Result<Options, Stop> {
    let mut o = Options::default();
    let bad = |what: String| (OPTION_UNUSABLE, what);
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| -> Result<String, Stop> {
            iter.next()
                .map(|v| (*v).to_owned())
                .ok_or_else(|| bad(format!("{name} needs a value")))
        };
        match *arg {
            "--json" => o.json = true,
            "--lang" => {
                let tag = value("--lang")?;
                let found = TITLE_LANGUAGES.iter().find(|l| **l == tag).copied();
                o.lang = Some(found.ok_or_else(|| bad("unknown language code".to_owned()))?);
            }
            "--sch" => o.sch = Some(value("--sch")?),
            "--to-board" => o.to_board = Some(value("--to-board")?),
            other if other.starts_with("--") => return Err(bad(format!("unknown option {other}"))),
            other => o.inputs.push(other.to_owned()),
        }
    }
    if o.inputs.len() != 1 {
        return Err(bad("one board file is needed".to_owned()));
    }
    Ok(o)
}

/// The title of a code in the language asked for, English for a code of another table.
fn heading(code: &str, lang: &str) -> String {
    title(code, lang).unwrap_or("").to_owned()
}

fn line_of(diagnostic: &Diagnostic, lang: &str) -> String {
    let code = diagnostic.code.as_deref().unwrap_or("");
    match title(code, lang) {
        // the message starts with the English title: the one of the language takes its place
        Some(local) => {
            let detail = title(code, "en")
                .and_then(|english| diagnostic.message.strip_prefix(english))
                .unwrap_or(&diagnostic.message);
            format!("{code}: {local}{detail}")
        }
        None => format!("{code}: {}", diagnostic.message),
    }
}

/// What the schematic added to the board and where the two differ.
#[derive(Debug, Default, PartialEq, Eq)]
struct Merge {
    values_filled: usize,
    values_differ: usize,
    parts_not_on_board: usize,
    parts_not_in_schematic: usize,
}

fn merge_schematic(board: &mut Board, schematic: &Schematic) -> Merge {
    let mut values: BTreeMap<&str, &str> = BTreeMap::new();
    for part in schematic.parts.values() {
        values.entry(&part.refdes).or_insert(&part.value);
    }
    let mut merge = Merge::default();
    let mut seen = 0usize;
    for component in board.components.values_mut() {
        let Some(value) = values.get(component.refdes.as_str()) else {
            merge.parts_not_in_schematic += 1;
            continue;
        };
        seen += 1;
        if component.value.is_empty() {
            if !value.is_empty() {
                component.value = (*value).to_owned();
                merge.values_filled += 1;
            }
        } else if !value.is_empty() && component.value != *value {
            merge.values_differ += 1;
        }
    }
    merge.parts_not_on_board = values.len().saturating_sub(seen);
    merge
}

struct Made {
    board: Board,
    diagnostics: Vec<Diagnostic>,
    notes: Vec<String>,
    merge: Option<Merge>,
}

impl Made {
    /// Whether something of the files is not in the board as they say it.
    fn is_partial(&self) -> bool {
        !self.notes.is_empty()
            || self.merge.as_ref().is_some_and(|m| m.values_differ > 0)
            || self.diagnostics.iter().any(|d| {
                d.severity != Severity::Info
                    || matches!(d.code.as_deref(), Some(NOT_READ | ITEM_LEFT_OUT))
            })
    }
}

fn read(options: &Options, input: &str) -> Result<Made, Stop> {
    let unreadable = |why: String| (UNREADABLE, why);
    // notes of an earlier command of this thread are not of these files
    let _ = take_conversion_notes();
    let active = crate::limits::active();
    let limits = &active.eagle;
    let mut ids = id_source().map_err(unreadable)?;
    let text = read_text(input).map_err(unreadable)?;
    let read = read_board_with_limits(&text, &mut ids, limits)
        .map_err(|d| unreadable(format!("{input}: {}", d.message)))?;
    let mut board = read.board;
    let diagnostics = read.diagnostics;
    let merge = match &options.sch {
        None => None,
        Some(path) => {
            let text = read_text(path).map_err(unreadable)?;
            let footprints = crate::design::footprint_names(Some(&board));
            let sch = read_schematic_with_limits(&text, &footprints, &mut ids, limits)
                .map_err(|d| unreadable(format!("{path}: {}", d.message)))?;
            Some(merge_schematic(&mut board, &sch.schematic))
        }
    };
    Ok(Made {
        board,
        diagnostics,
        notes: take_conversion_notes(),
        merge,
    })
}

/// Writes the board to a file that does not exist; a file that could not be written whole is taken
/// away again.
fn write_board_file(path: &str, bytes: &[u8]) -> Result<(), Stop> {
    let failed = |e: std::io::Error| (OUTPUT_UNUSABLE, format!("{path}: {e}"));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(failed)?;
    if let Err(e) = file.write_all(bytes) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(failed(e));
    }
    Ok(())
}

fn report(made: &Made, options: &Options, lang: &str) -> String {
    let b = &made.board;
    let pads: usize = b.footprints.values().map(|f| f.pads.len()).sum();
    if options.json {
        let notes: Vec<_> = made
            .diagnostics
            .iter()
            .map(|d| json!({"code": d.code, "message": line_of(d, lang)}))
            .collect();
        let schematic = made.merge.as_ref().map(|m| {
            json!({
                "values_filled": m.values_filled,
                "values_differ": m.values_differ,
                "parts_not_on_board": m.parts_not_on_board,
                "parts_not_in_schematic": m.parts_not_in_schematic,
            })
        });
        let value = json!({
            "schema": "phoenix-eagle-to-board/1",
            "written": options.to_board,
            "partial": made.is_partial(),
            "counts": {
                "layers": b.layers.len(),
                "copper_layers": b.copper_stack.len(),
                "outline_corners": b.outline.len(),
                "cutouts": b.outline_cutouts.len(),
                "footprints": b.footprints.len(),
                "components": b.components.len(),
                "pads": pads,
                "nets": b.nets.len(),
                "pad_nets": b.pad_nets.len(),
                "tracks": b.tracks.len(),
                "vias": b.vias.len(),
                "zones": b.zones.len(),
            },
            "schematic": schematic,
            "conversion": made.notes,
            "notes": notes,
        });
        return serde_json::to_string_pretty(&value).unwrap_or_default() + "\n";
    }
    let mut text = format!(
        "board{}: {} layers ({} copper), outline of {} corners ({} cutouts), {} components with {} footprints and {pads} pads, {} nets, {} tracks, {} vias, {} zones\n",
        options
            .to_board
            .as_ref()
            .map(|p| format!(" written to {p}"))
            .unwrap_or_default(),
        b.layers.len(),
        b.copper_stack.len(),
        b.outline.len(),
        b.outline_cutouts.len(),
        b.components.len(),
        b.footprints.len(),
        b.nets.len(),
        b.tracks.len(),
        b.vias.len(),
        b.zones.len(),
    );
    if let Some(m) = &made.merge {
        text.push_str(&format!(
            "schematic: {} values filled, {} values differ, {} parts not on the board, {} parts not in the schematic\n",
            m.values_filled, m.values_differ, m.parts_not_on_board, m.parts_not_in_schematic
        ));
    }
    for note in &made.notes {
        text.push_str(&format!("{note}\n"));
    }
    for d in &made.diagnostics {
        text.push_str(&format!("  {}\n", line_of(d, lang)));
    }
    text
}

fn run_import(options: &Options, lang: &str) -> Result<(Made, String), Stop> {
    let Some(input) = options.inputs.first() else {
        return Err((OPTION_UNUSABLE, "one board file is needed".to_owned()));
    };
    let made = read(options, input)?;
    if let Some(path) = &options.to_board {
        // the bytes are known before anything is written
        let bytes = made
            .board
            .to_bytes()
            .map_err(|e| (UNREADABLE, format!("{e:?}")))?;
        write_board_file(path, &bytes)?;
    }
    let text = report(&made, options, lang);
    Ok((made, text))
}

pub(crate) fn eagle_import_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let options = match parse_options(args) {
        Ok(options) => options,
        Err((code, why)) => {
            let _ = writeln!(err, "error {code}: {}: {why}", heading(code, "en"));
            let _ = err.write_all(USAGE.as_bytes());
            return 2;
        }
    };
    let lang = options.lang.unwrap_or("en");
    match run_import(&options, lang) {
        Ok((made, text)) => {
            let _ = out.write_all(text.as_bytes());
            if made.is_partial() {
                3
            } else {
                0
            }
        }
        Err((code, why)) => {
            let _ = writeln!(err, "error {code}: {}: {why}", heading(code, lang));
            crate::exit::of_code(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_options_are_read_and_the_bad_ones_have_a_code() {
        let o = parse_options(&[
            "--json",
            "--lang",
            "pt",
            "--sch",
            "a.sch",
            "--to-board",
            "b.json",
            "a.brd",
        ])
        .unwrap();
        assert!(o.json);
        assert_eq!(o.lang, Some("pt"));
        assert_eq!(o.sch.as_deref(), Some("a.sch"));
        assert_eq!(o.to_board.as_deref(), Some("b.json"));
        assert_eq!(o.inputs, vec!["a.brd".to_owned()]);
        for bad in [
            vec![],
            vec!["a", "b"],
            vec!["--nope", "a"],
            vec!["--lang", "xx", "a"],
            vec!["--sch"],
            vec!["--to-board"],
        ] {
            assert_eq!(parse_options(&bad).unwrap_err().0, OPTION_UNUSABLE);
        }
    }
}
