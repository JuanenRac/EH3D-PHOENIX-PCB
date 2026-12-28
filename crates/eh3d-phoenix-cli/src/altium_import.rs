// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/altium_import.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `altium-import`: turn a binary file of Altium Designer into the design model, say
//! what was left out or changed, and write it to a new file as canonical JSON. A board (`.PcbDoc`)
//! is a board and a footprint library (`.PcbLib`) a board that holds footprints and no part
//! (`--to-board`); a schematic sheet (`.SchDoc`) is a schematic (`--to-schematic`). The file is only
//! read; the output is never written over a file that exists, and never over the input.
//!
//! Every report ends with the list of what the reader never reads of that kind of file (see
//! `docs/ALTIUM.md`), in the language of `--lang`.
//!
//! This module also holds the reader that lets the commands which take a board accept a
//! `.PcbDoc` file.
//!
//! Exit codes: 0 done and nothing of the file was left out or changed, 3 done, but something was
//! left out or changed (warnings only), 1 the settings, the file or the output could not be used,
//! 2 wrong use.

use std::io::Write;
use std::path::Path;

use eh3d_phoenix_altium::codes::{AltiumError, INVALID_SETTINGS, OPTION_UNUSABLE};
use eh3d_phoenix_altium::notice::{
    library_not_read_lines, not_read_lines, not_read_title, schematic_not_read_lines,
};
use eh3d_phoenix_altium::{
    read_pcbdoc_file, read_pcblib_file, read_schdoc_file, Finding, Import, Limits, SchematicImport,
};
use eh3d_phoenix_board::Board;
use eh3d_phoenix_libedit::altium::convert_files;
use eh3d_phoenix_libedit::{save_new, AltiumOptions};
use eh3d_phoenix_rules::Lang;
use serde_json::json;

/// The settings file that is read when `--settings` is not given and the file exists.
const DEFAULT_CONFIG: &str = "config/altium.cfg";

pub(crate) const USAGE: &str = "\
phoenix altium-import [--settings FILE] [--to-board FILE | --to-schematic FILE] [--json]
                      [--lang CODE] <board.PcbDoc | library.PcbLib | sheet.SchDoc>
phoenix altium-import --to-lbr NEW.lbr [--keep-origin] [--settings FILE] [--json] [--lang CODE]
                      <library.PcbLib and/or library.SchLib>

  altium-import read a binary file of Altium Designer into the design model: a board (.PcbDoc:
                layers, outline, nets, parts with their pads, tracks, arcs, vias, pours and
                silkscreen strokes), the footprints of a library (.PcbLib: their pads) or a
                schematic sheet (.SchDoc: parts, pins, wires, labels, power ports and nets);
                what is left out or changed is counted with its code, and the report always
                lists what the reader never reads
  --to-lbr FILE make an EAGLE library of a footprint library (.PcbLib: pads, outline, texts,
                layers) and a symbol library (.SchLib: symbols, pins, footprint names), with the
                device sets that connect each pin to its pad; either of the two may be left out.
                What is changed or left out is listed, and an existing file is never replaced
  --keep-origin keep the origin of the files; without it each footprint is centred on its pads and
                each symbol on the 0.1 inch grid (and the report says by how much)
  --settings FILE
                the limits, among them the largest file (default: config/altium.cfg when it exists)
  --to-board FILE
                write the board of a board or library to a new file (an existing file, and the
                input, are never replaced); without it only the report is printed
  --to-schematic FILE
                the same for the schematic of a sheet
  --json        print the report as JSON
  --lang CODE   the list of what is not read in en, es, de, fr, it, ja, zh or pt
";

#[derive(Debug, Default)]
struct Options {
    json: bool,
    lang: Option<Lang>,
    settings: Option<String>,
    to_board: Option<String>,
    to_schematic: Option<String>,
    to_lbr: Option<String>,
    keep_origin: bool,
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
            "--to-schematic" => o.to_schematic = Some(value("--to-schematic")?),
            "--to-lbr" => o.to_lbr = Some(value("--to-lbr")?),
            "--keep-origin" => o.keep_origin = true,
            other if other.starts_with("--") => {
                return Err(unusable(format!("unknown option {other}")))
            }
            other => o.inputs.push(other.to_owned()),
        }
    }
    if o.to_lbr.is_some() {
        if o.inputs.is_empty() || o.inputs.len() > 2 {
            return Err(unusable("--to-lbr needs a .PcbLib, a .SchLib or both"));
        }
        if o.to_board.is_some() || o.to_schematic.is_some() {
            return Err(unusable("--to-lbr goes alone"));
        }
    } else if o.inputs.len() != 1 {
        return Err(unusable("one file is needed"));
    } else if o.keep_origin {
        return Err(unusable("--keep-origin goes with --to-lbr"));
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

/// What one reading gave, ready to be said.
struct Report {
    schema: &'static str,
    counts: Vec<(&'static str, usize)>,
    /// The first line of the text report, without what says where it was written.
    what: &'static str,
    summary: String,
    findings: Vec<Finding>,
    not_read: Vec<&'static str>,
    /// The bytes of the board or of the schematic.
    bytes: Result<Vec<u8>, String>,
}

fn board_report(import: Import, lang: Lang) -> Report {
    let c = import.counts;
    Report {
        schema: "phoenix-altium-to-board/1",
        counts: vec![
            ("copper_layers", c.copper_layers),
            ("outline_corners", c.outline_corners),
            ("cutouts", c.cutouts),
            ("nets", c.nets),
            ("components", c.components),
            ("pads", c.pads),
            ("pad_nets", c.pad_nets),
            ("tracks", c.tracks),
            ("vias", c.vias),
            ("zones", c.zones),
            ("strokes", c.strokes),
        ],
        what: "board",
        summary: format!(
            "{} copper layers, outline of {} corners ({} cutouts), {} components with {} pads ({} on a net), {} nets, {} tracks, {} vias, {} zones, {} legend strokes",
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
        ),
        findings: import.findings,
        not_read: not_read_lines(column_of(lang)),
        bytes: import.board.to_bytes().map_err(|e| format!("{e:?}")),
    }
}

fn library_report(import: Import, lang: Lang) -> Report {
    let footprints = import.board.footprints.len();
    let pads: usize = import.board.footprints.values().map(|f| f.pads.len()).sum();
    Report {
        schema: "phoenix-altium-library/1",
        counts: vec![("footprints", footprints), ("pads", pads)],
        what: "board of footprints",
        summary: format!("{footprints} footprints with {pads} pads"),
        findings: import.findings,
        not_read: library_not_read_lines(column_of(lang)),
        bytes: import.board.to_bytes().map_err(|e| format!("{e:?}")),
    }
}

fn schematic_report(import: SchematicImport, lang: Lang) -> Report {
    let c = import.counts;
    Report {
        schema: "phoenix-altium-to-schematic/1",
        counts: vec![
            ("parts", c.parts),
            ("pins", c.pins),
            ("nets", c.nets),
            ("wires", c.wires),
            ("labels", c.labels),
            ("power_ports", c.power_ports),
            ("junctions", c.junctions),
        ],
        what: "schematic",
        summary: format!(
            "{} parts with {} pins, {} nets, {} wires, {} labels, {} power ports, {} junctions",
            c.parts, c.pins, c.nets, c.wires, c.labels, c.power_ports, c.junctions
        ),
        findings: import.findings,
        not_read: schematic_not_read_lines(column_of(lang)),
        bytes: import.schematic.to_bytes().map_err(|e| format!("{e:?}")),
    }
}

fn report_json(report: &Report, written: Option<&str>) -> String {
    let findings: Vec<_> = report
        .findings
        .iter()
        .map(|f| json!({"code": f.code, "what": f.what, "count": f.count}))
        .collect();
    let counts: serde_json::Map<String, serde_json::Value> = report
        .counts
        .iter()
        .map(|(name, n)| ((*name).to_owned(), json!(n)))
        .collect();
    let value = json!({
        "schema": report.schema,
        "written": written,
        "partial": !report.findings.is_empty(),
        "counts": counts,
        "findings": findings,
        "not_read": report.not_read,
    });
    serde_json::to_string_pretty(&value).unwrap_or_default() + "\n"
}

fn report_text(report: &Report, written: Option<&str>, lang: Lang) -> String {
    let mut text = format!(
        "{}{}: {}\n",
        report.what,
        written
            .map(|p| format!(" written to {p}"))
            .unwrap_or_default(),
        report.summary
    );
    text.push_str(&format!("findings {}:\n", report.findings.len()));
    for f in &report.findings {
        text.push_str(&format!("  {} {}: {}\n", f.code, f.what, f.count));
    }
    text.push_str(not_read_title(column_of(lang)));
    text.push('\n');
    for line in &report.not_read {
        text.push_str(&format!("  - {line}\n"));
    }
    text
}

/// The kind of file is told by its extension: a library, a schematic sheet, or else a board.
fn read_report(input: &str, limits: &Limits, lang: Lang) -> Result<Report, AltiumError> {
    let path = Path::new(input);
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    Ok(match extension.as_str() {
        "pcblib" => library_report(read_pcblib_file(path, limits)?, lang),
        "schdoc" => schematic_report(read_schdoc_file(path, limits)?, lang),
        _ => board_report(read_pcbdoc_file(path, limits)?, lang),
    })
}

fn extension_of(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// `--to-lbr`: the two libraries of Altium Designer as one library of EAGLE.
fn library_command(
    options: &Options,
    target: &str,
    limits: &Limits,
    lang: Lang,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let mut fail = |code: i32, why: String| {
        let _ = writeln!(err, "error: {why}");
        code
    };
    let (mut footprints, mut symbols) = (None, None);
    for input in &options.inputs {
        let slot = match extension_of(input).as_str() {
            "pcblib" => &mut footprints,
            "schlib" => &mut symbols,
            _ => {
                return fail(
                    2,
                    unusable(format!("{input} is not a .PcbLib or a .SchLib")).to_string(),
                )
            }
        };
        if slot.replace(Path::new(input)).is_some() {
            return fail(2, unusable("one library of each kind").to_string());
        }
    }
    if extension_of(target) != "lbr" {
        return fail(2, unusable("--to-lbr writes a .lbr file").to_string());
    }
    let settings = AltiumOptions {
        keep_origin: options.keep_origin,
    };
    let converted = match convert_files(footprints, symbols, limits, &settings) {
        Ok(converted) => converted,
        Err(error) => return fail(1, error.to_string()),
    };
    let saved = match save_new(&converted.library, None, Path::new(target)) {
        Ok(saved) => saved,
        Err(error) => return fail(1, error.to_string()),
    };
    let c = converted.counts;
    let column = column_of(lang);
    let text = if options.json {
        let notes: Vec<_> = converted
            .notes
            .iter()
            .map(|n| {
                json!({"code": n.note.code(), "what": n.note.text(column), "count": n.count,
                       "examples": n.examples})
            })
            .collect();
        let value = json!({
            "schema": "phoenix-altium-to-lbr/1",
            "written": target,
            "sha256": saved.sha256,
            "counts": {"footprints": c.footprints, "symbols": c.symbols,
                       "devicesets": c.devicesets, "pads": c.pads, "pins": c.pins,
                       "connections": c.connections},
            "findings": notes,
        });
        serde_json::to_string_pretty(&value).unwrap_or_default() + "\n"
    } else {
        let mut text = format!(
            "library written to {target}: {} footprints with {} pads, {} symbols with {} pins, {} device sets, {} connections\n",
            c.footprints, c.pads, c.symbols, c.pins, c.devicesets, c.connections
        );
        text.push_str(&format!("findings {}:\n", converted.notes.len()));
        for n in &converted.notes {
            text.push_str(&format!(
                "  {} {}: {}{}\n",
                n.note.code(),
                n.note.text(column),
                n.count,
                if n.examples.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", n.examples.join(", "))
                }
            ));
        }
        text
    };
    let _ = out.write_all(text.as_bytes());
    if converted.notes.is_empty() {
        0
    } else {
        3
    }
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
            return 1;
        }
    };
    if let Some(target) = &options.to_lbr {
        return library_command(&options, target, &limits, lang, out, err);
    }
    if extension_of(input) == "schlib" {
        let why = unusable("a symbol library (.SchLib) is converted with --to-lbr NEW.lbr");
        let _ = writeln!(err, "error: {why}");
        return 2;
    }
    let sheet = input.to_ascii_lowercase().ends_with(".schdoc");
    let (target, wrong) = if sheet {
        (&options.to_schematic, &options.to_board)
    } else {
        (&options.to_board, &options.to_schematic)
    };
    if wrong.is_some() {
        let _ = writeln!(
            err,
            "error: {}",
            unusable("a schematic sheet is written with --to-schematic, a board or a library with --to-board")
        );
        return 2;
    }
    let report = match read_report(input, &limits, lang) {
        Ok(report) => report,
        Err(error) => {
            let _ = writeln!(err, "error: {error}");
            return 1;
        }
    };
    // the bytes are known, and the output is checked, before anything is written
    if let Some(path) = target {
        let bytes = match &report.bytes {
            Ok(bytes) => bytes,
            Err(e) => {
                let _ = writeln!(err, "error: {}", unusable(e.clone()));
                return 1;
            }
        };
        if crate::design::same_file(path, input) || Path::new(path).exists() {
            let _ = writeln!(
                err,
                "error: {}",
                unusable(format!("{path} exists or is the input; give a new file"))
            );
            return 1;
        }
        if let Err(error) = write_board_file(path, bytes) {
            let _ = writeln!(err, "error: {error}");
            return 1;
        }
    }
    let written = target.as_deref();
    let text = if options.json {
        report_json(&report, written)
    } else {
        report_text(&report, written, lang)
    };
    let _ = out.write_all(text.as_bytes());
    if report.findings.is_empty() {
        0
    } else {
        3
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
