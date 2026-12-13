// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/altium_import.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `altium-import`: turn an Altium Designer board (`.PcbDoc`, the binary form) into a
//! board of the design model, say what was left out or changed, and, with `--to-board`, write the
//! board as the canonical JSON of a board to a new file. The file is only read; the output is
//! never written over a file that exists, and never over the input.
//!
//! Every report ends with the list of what the reader never reads (texts, dimensions, design
//! rules, classes, mask and paste, negative planes, mechanical layers and the others of
//! `docs/ALTIUM.md`), in the language of `--lang`.
//!
//! This module also holds the reader that lets the commands which take a board accept a
//! `.PcbDoc` file.
//!
//! Exit codes: 0 done and nothing of the file was left out or changed, 1 done, but something was
//! left out or changed, 2 the arguments, the settings, the file or the output are unusable.

use std::io::Write;
use std::path::Path;

use eh3d_phoenix_altium::codes::{AltiumError, INVALID_SETTINGS, OPTION_UNUSABLE};
use eh3d_phoenix_altium::notice::{not_read_lines, not_read_title};
use eh3d_phoenix_altium::{read_pcbdoc_file, Import, Limits};
use eh3d_phoenix_board::Board;
use eh3d_phoenix_rules::Lang;
use serde_json::json;

/// The settings file that is read when `--settings` is not given and the file exists.
const DEFAULT_CONFIG: &str = "config/altium.cfg";

pub(crate) const USAGE: &str = "\
phoenix altium-import [--settings FILE] [--to-board FILE] [--json] [--lang CODE] <board.PcbDoc>

  altium-import read an Altium Designer board (.PcbDoc, binary) into a board of the design
                model: layers, outline, nets, parts with their pads, tracks, arcs, vias, pours and
                silkscreen strokes; what is left out or changed is counted with its code, and
                the report always lists what the reader never reads (texts, dimensions, rules,
                classes, mask and paste, negative planes, mechanical layers)
  --settings FILE
                the limits, among them the largest file (default: config/altium.cfg when it exists)
  --to-board FILE
                write the board to a new file (an existing file, and the input, are never
                replaced); without it only the report is printed
  --json        print the report as JSON
  --lang CODE   the list of what is not read in en, es, de, fr, it, ja, zh or pt
";

#[derive(Debug, Default)]
struct Options {
    json: bool,
    lang: Option<Lang>,
    settings: Option<String>,
    to_board: Option<String>,
    inputs: Vec<String>,
}

fn unusable(why: impl Into<String>) -> AltiumError {
    AltiumError::new(OPTION_UNUSABLE, why)
}

fn parse_options(args: &[&str]) -> Result<Options, AltiumError> {
    let mut o = Options::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| -> Result<String, AltiumError> {
            iter.next()
                .map(|v| (*v).to_owned())
                .ok_or_else(|| unusable(format!("{name} needs a value")))
        };
        match *arg {
            "--json" => o.json = true,
            "--lang" => {
                let tag = value("--lang")?;
                o.lang =
                    Some(Lang::from_tag(&tag).ok_or_else(|| unusable("unknown language code"))?);
            }
            "--settings" => o.settings = Some(value("--settings")?),
            "--to-board" => o.to_board = Some(value("--to-board")?),
            other if other.starts_with("--") => {
                return Err(unusable(format!("unknown option {other}")))
            }
            other => o.inputs.push(other.to_owned()),
        }
    }
    if o.inputs.len() != 1 {
        return Err(unusable("one board file is needed"));
    }
    Ok(o)
}

/// The column of a language in the tables of eight texts.
fn column_of(lang: Lang) -> usize {
    Lang::ALL
        .iter()
        .position(|l| l.tag() == lang.tag())
        .unwrap_or(0)
}

/// The limits of the reader: from the file named, or from `config/altium.cfg` when that exists, or
/// the defaults.
pub(crate) fn load_limits(path: Option<&str>) -> Result<Limits, AltiumError> {
    let chosen = path.or_else(|| {
        Path::new(DEFAULT_CONFIG)
            .is_file()
            .then_some(DEFAULT_CONFIG)
    });
    match chosen {
        Some(file) => {
            let text = crate::bounded::read_config_text(file)
                .map_err(|e| AltiumError::new(INVALID_SETTINGS, format!("{file}: {e}")))?;
            Limits::parse(&text)
        }
        None => Ok(Limits::default()),
    }
}

/// A `.PcbDoc` file as a board of the model, with the limits of `config/altium.cfg`. A note that
/// part of the file is not read is kept for the end of the command.
pub(crate) fn read_altium_board(path: &str) -> Result<Board, String> {
    let limits = load_limits(None).map_err(|e| e.to_string())?;
    let import = read_pcbdoc_file(Path::new(path), &limits)
        .map_err(|e| format!("cannot read {path}: {e}"))?;
    crate::check::push_conversion_note(format!(
        "note: {path} is an Altium board: {} objects of it were left out or changed, and what the reader never reads (texts, dimensions, rules, classes, mask and paste, negative planes, mechanical layers) is not in the board (`phoenix altium-import` gives the report)",
        import.finding_count()
    ));
    Ok(import.board)
}

/// Writes the board to a file that does not exist; a file that could not be written whole is
/// taken away again.
fn write_board_file(path: &str, bytes: &[u8]) -> Result<(), AltiumError> {
    let failed = |e: std::io::Error| unusable(format!("{path}: {e}"));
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

fn report_json(import: &Import, written: Option<&str>, lang: Lang) -> String {
    let c = &import.counts;
    let findings: Vec<_> = import
        .findings
        .iter()
        .map(|f| json!({"code": f.code, "what": f.what, "count": f.count}))
        .collect();
    let value = json!({
        "schema": "phoenix-altium-to-board/1",
        "written": written,
        "partial": !import.findings.is_empty(),
        "counts": {
            "copper_layers": c.copper_layers,
            "outline_corners": c.outline_corners,
            "cutouts": c.cutouts,
            "nets": c.nets,
            "components": c.components,
            "pads": c.pads,
            "pad_nets": c.pad_nets,
            "tracks": c.tracks,
            "vias": c.vias,
            "zones": c.zones,
            "strokes": c.strokes,
        },
        "findings": findings,
        "not_read": not_read_lines(column_of(lang)),
    });
    serde_json::to_string_pretty(&value).unwrap_or_default() + "\n"
}

fn report_text(import: &Import, written: Option<&str>, lang: Lang) -> String {
    let c = &import.counts;
    let mut text = format!(
        "board{}: {} copper layers, outline of {} corners ({} cutouts), {} components with {} pads ({} on a net), {} nets, {} tracks, {} vias, {} zones, {} legend strokes\n",
        written.map(|p| format!(" written to {p}")).unwrap_or_default(),
        c.copper_layers,
        c.outline_corners,
        c.cutouts,
        c.components,
        c.pads,
        c.pad_nets,
        c.nets,
        c.tracks,
        c.vias,
        c.zones,
        c.strokes
    );
    text.push_str(&format!("findings {}:\n", import.findings.len()));
    for f in &import.findings {
        text.push_str(&format!("  {} {}: {}\n", f.code, f.what, f.count));
    }
    text.push_str(not_read_title(column_of(lang)));
    text.push('\n');
    for line in not_read_lines(column_of(lang)) {
        text.push_str(&format!("  - {line}\n"));
    }
    text
}

pub(crate) fn altium_import_command(
    args: &[&str],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(error) => {
            let _ = writeln!(err, "error: {error}");
            let _ = err.write_all(USAGE.as_bytes());
            return 2;
        }
    };
    let lang = options.lang.unwrap_or(Lang::En);
    let Some(input) = options.inputs.first() else {
        let _ = err.write_all(USAGE.as_bytes());
        return 2;
    };
    let limits = match load_limits(options.settings.as_deref()) {
        Ok(limits) => limits,
        Err(error) => {
            let _ = writeln!(err, "error: {error}");
            return 2;
        }
    };
    let import = match read_pcbdoc_file(Path::new(input), &limits) {
        Ok(import) => import,
        Err(error) => {
            let _ = writeln!(err, "error: {error}");
            return 2;
        }
    };
    // the bytes of the board are known, and the output is checked, before anything is written
    if let Some(path) = &options.to_board {
        let bytes = match import.board.to_bytes() {
            Ok(bytes) => bytes,
            Err(e) => {
                let _ = writeln!(err, "error: {}", unusable(format!("{e:?}")));
                return 2;
            }
        };
        if crate::design::same_file(path, input) || Path::new(path).exists() {
            let _ = writeln!(
                err,
                "error: {}",
                unusable(format!("{path} exists or is the input; give a new file"))
            );
            return 2;
        }
        if let Err(error) = write_board_file(path, &bytes) {
            let _ = writeln!(err, "error: {error}");
            return 2;
        }
    }
    let written = options.to_board.as_deref();
    let text = if options.json {
        report_json(&import, written, lang)
    } else {
        report_text(&import, written, lang)
    };
    let _ = out.write_all(text.as_bytes());
    i32::from(!import.findings.is_empty())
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
            "--settings",
            "a.cfg",
            "--to-board",
            "b.json",
            "a.PcbDoc",
        ])
        .unwrap();
        assert!(o.json);
        assert_eq!(o.lang, Some(Lang::Pt));
        assert_eq!(o.settings.as_deref(), Some("a.cfg"));
        assert_eq!(o.to_board.as_deref(), Some("b.json"));
        assert_eq!(o.inputs, vec!["a.PcbDoc".to_owned()]);
        for bad in [
            vec![],
            vec!["a", "b"],
            vec!["--nope", "a"],
            vec!["--lang", "xx", "a"],
            vec!["--settings"],
            vec!["--to-board"],
        ] {
            assert_eq!(parse_options(&bad).unwrap_err().code, OPTION_UNUSABLE);
        }
    }

    #[test]
    fn the_column_of_each_language_is_its_place_in_the_tables() {
        let columns: Vec<usize> = Lang::ALL.iter().map(|l| column_of(*l)).collect();
        assert_eq!(columns, vec![0, 1, 2, 3, 4, 5, 6, 7]);
    }
}
