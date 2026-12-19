// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/kicad_legacy_import.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `kicad-legacy-import`: report what a file of the older text formats of KiCad
//! (version 5 and before) holds, as read-only data for review: a schematic (`.sch`) with the
//! sheets it names, a netlist (`.net`), the footprint assignments (`.cmp`), a project (`.pro`) or
//! a board (`.brd`, checked and counted).
//!
//! The kind of the file is told from its first lines, not from its name. Without `--to-board`
//! nothing is merged into a board or a schematic and nothing is written: the files are only read.
//! `--to-board FILE` reads a board (`.brd`) into the design model and writes it to a new file (an
//! existing file, and the input, are refused). A netlist, a `.cmp` or a schematic also makes a
//! board with `--to-board`: its components on a grid, with the pads of the libraries given with
//! `--footprints` (KiCad `.mod`) and `--lbr` (EAGLE libraries) and, from a netlist, the nets. With
//! `--symbols FILE.lib` the nets of a schematic are computed and reported, and a board made from
//! it takes them. The limits come from
//! `config/kicad.cfg` (or the file given with `--config`), and every finding is listed with its
//! code (`PHOENIX-KICAD-nnn`, in the language of `--lang`).
//!
//! Exit codes: 0 the file was read and nothing was found, 3 the file was read but findings were
//! made (a sheet that is missing, a line that cannot be used, a count that differs) or, with
//! `--to-board`, something of the file is not in the board (warnings only), 1 the file (empty,
//! cut, in UTF-16 or Latin-1, over a limit, of another kind), the settings or an output could not
//! be used, 2 wrong use.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use eh3d_phoenix_gerber::codes::{GbrError, INPUT_TOO_LARGE, INPUT_UNREADABLE, OPTION_INVALID};
use eh3d_phoenix_kicad::legacy_sch::{LegacyLabelKind, LegacyLineKind};
use eh3d_phoenix_kicad::{
    is_safe_relative_name, legacy_netlist_to_model, legacy_parts_to_board, legacy_schematic_nets,
    legacy_schematic_to_model, read_legacy_board, read_legacy_footprints, read_legacy_info,
    sequential_ids, title, KicadError, KicadSettings, Language, LegacyBoardRead, LegacyInfo,
    LegacySchematic, LegacySchematicNets, LegacySheet, LegacySymbolLibrary,
};
use eh3d_phoenix_rules::Lang;
use serde_json::{json, Value};

use crate::gerber_import::write_new;
use crate::kicad_rules::rules_of_classes;

pub(crate) const USAGE: &str = "\
phoenix kicad-legacy-import [--config FILE] [--json] [--lang CODE] [--to-board FILE]
                            [--to-schematic FILE] [--rules FILE] [--cmp FILE] [--footprints FILE]... [--lbr FILE]...
                            [--symbols FILE]... <file>

  kicad-legacy-import  report what a file of the older text formats of KiCad (version 5 and
                       before) holds, as read-only data: a schematic (.sch) with the sheets it
                       names, a netlist (.net), the footprint assignments (.cmp), a project (.pro)
                       or a board (.brd, checked and counted); the kind is told from the first
                       lines of the file; without --to-board nothing is written and nothing is
                       merged into a design
  --to-board FILE      write a new board of the design model (an existing file is never
                       replaced): a .brd is read whole; a .net, .cmp or .sch gives its
                       components on a grid, and a .net its nets (a .sch too with --symbols)
  --to-schematic FILE  of a .sch or a .net (a .net has no drawing: its parts, symbols, pins and
                       nets only): write a new schematic of the design model (an existing file is
                       never replaced) with its sheets, parts, places and wires, and with
                       --symbols the nets and the pins they use; the labels of a sheet, the
                       junctions, the buses and their entries are kept; global and hierarchical
                       labels, no-connect marks and sheet symbols are counted as left out
  --rules FILE         with --to-board of a .brd: write the net classes of the board as a new
                       rule file (phoenix-rules/2); the class Default gives the general rules
  --cmp FILE           with --to-board of a .net or .sch: the footprint assignments to use
  --footprints FILE    with --to-board of a .net, .cmp or .sch: a footprint library (.mod) the
                       pads come from; may be given more than once
  --lbr FILE           like --footprints, from the packages of an EAGLE library (.lbr, XML or
                       binary of versions 3 to 5); a .mod footprint of the same name wins
  --symbols FILE       of a .sch: a symbol library (.lib, for example the -cache.lib of the
                       project) with the pins; the nets of the schematic are computed from the
                       drawing and reported; may be given more than once, the first one wins
  --config FILE        the limits (default: config/kicad.cfg when it exists): size, components,
                       items, sheets, depth, length of a line and findings kept
  --json               print the report as JSON (schema phoenix-kicad-legacy-import/1)
  --lang CODE          the messages in en, es, de, fr, it, ja, zh or pt

The text must be UTF-8 (a byte order mark is taken off); UTF-16 and Latin-1 are refused.
Exit codes: 0 read, 3 read with findings or with something left out of the board, 1 unusable
arguments, file or settings.
";

const DEFAULT_CONFIG: &str = "config/kicad.cfg";

/// The largest settings file that is read, in bytes.
const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;

#[derive(Default)]
struct Options {
    json: bool,
    langs: Option<(Lang, Language)>,
    config: Option<String>,
    to_board: Option<String>,
    to_schematic: Option<String>,
    rules: Option<String>,
    cmp: Option<String>,
    footprints: Vec<String>,
    lbr: Vec<String>,
    symbols: Vec<String>,
    inputs: Vec<String>,
}

fn parse_options(args: &[&str]) -> Result<Options, GbrError> {
    let mut o = Options::default();
    let bad = |what: &str| GbrError::new(OPTION_INVALID, what.to_owned());
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| -> Result<String, GbrError> {
            iter.next()
                .map(|v| (*v).to_owned())
                .ok_or_else(|| bad(&format!("{name} needs a value")))
        };
        match *arg {
            "--json" => o.json = true,
            "--lang" => {
                let tag = value("--lang")?;
                match (Lang::from_tag(&tag), Language::from_tag(&tag)) {
                    (Some(lang), Some(language)) => o.langs = Some((lang, language)),
                    _ => return Err(bad("unknown language code")),
                }
            }
            "--config" => o.config = Some(value("--config")?),
            "--to-board" => o.to_board = Some(value("--to-board")?),
            "--to-schematic" => o.to_schematic = Some(value("--to-schematic")?),
            "--rules" => o.rules = Some(value("--rules")?),
            "--cmp" => o.cmp = Some(value("--cmp")?),
            "--footprints" => o.footprints.push(value("--footprints")?),
            "--lbr" => o.lbr.push(value("--lbr")?),
            "--symbols" => o.symbols.push(value("--symbols")?),
            other if other.starts_with("--") => {
                return Err(GbrError::new(
                    OPTION_INVALID,
                    format!("unknown option {other}"),
                ))
            }
            other => o.inputs.push(other.to_owned()),
        }
    }
    if o.inputs.len() > 1 {
        return Err(bad("one file at a time"));
    }
    if o.to_board.is_none() && (o.cmp.is_some() || !o.footprints.is_empty() || !o.lbr.is_empty()) {
        return Err(bad("--cmp, --footprints and --lbr need --to-board"));
    }
    if o.rules.is_some() && o.to_board.is_none() {
        return Err(bad("--rules needs --to-board"));
    }
    Ok(o)
}

/// An error as the command prints it: the code first, then the title in the language and the
/// detail.
fn kicad_message(error: &KicadError, language: Language) -> String {
    format!("{}: {}", error.code(), error.message(language))
}

fn load_settings(path: Option<&str>, language: Language) -> Result<KicadSettings, String> {
    let chosen = path.or_else(|| {
        Path::new(DEFAULT_CONFIG)
            .is_file()
            .then_some(DEFAULT_CONFIG)
    });
    let Some(path) = chosen else {
        return Ok(KicadSettings::default());
    };
    let size = std::fs::metadata(path)
        .map_err(|e| format!("cannot read {path}: {e}"))?
        .len();
    if size > MAX_SETTINGS_BYTES {
        return Err(format!("{path} is larger than {MAX_SETTINGS_BYTES} bytes"));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    KicadSettings::parse(&text).map_err(|e| kicad_message(&e, language))
}

/// The bytes of the file, after a check of what it is and of its size.
fn read_input(path: &str, limit: u64) -> Result<Vec<u8>, GbrError> {
    let meta = std::fs::metadata(path)
        .map_err(|e| GbrError::new(INPUT_UNREADABLE, format!("{path}: {e}")))?;
    if !meta.is_file() {
        return Err(GbrError::new(
            INPUT_UNREADABLE,
            format!("{path} is not a file"),
        ));
    }
    if meta.len() > limit {
        return Err(GbrError::new(
            INPUT_TOO_LARGE,
            format!("{path} is {} bytes, the limit is {limit}", meta.len()),
        ));
    }
    std::fs::read(path).map_err(|e| GbrError::new(INPUT_UNREADABLE, format!("{path}: {e}")))
}

fn finding(error: &KicadError, file: Option<&str>, language: Language) -> Value {
    json!({
        "code": error.code(),
        "line": error.position().0,
        "file": file,
        "message": error.message(language),
    })
}

fn add_ignored(into: &mut BTreeMap<String, usize>, from: &BTreeMap<String, usize>) {
    for (name, n) in from {
        *into.entry(name.clone()).or_insert(0) += n;
    }
}

/// Every finding of a file, in order, with the file of the sheet it comes from for a schematic.
fn all_findings(info: &LegacyInfo, language: Language) -> Vec<Value> {
    let list = |errors: &[KicadError]| -> Vec<Value> {
        errors.iter().map(|e| finding(e, None, language)).collect()
    };
    match info {
        LegacyInfo::Schematic(s) => {
            let mut out = list(&s.findings);
            for sheet in &s.sheets {
                out.extend(
                    sheet
                        .findings
                        .iter()
                        .map(|e| finding(e, Some(&sheet.file), language)),
                );
            }
            out
        }
        LegacyInfo::Netlist(n) => list(&n.findings),
        LegacyInfo::Assignments(a) => list(&a.findings),
        LegacyInfo::Project(p) => list(&p.findings),
        LegacyInfo::Board(b) => list(&b.findings),
    }
}

fn suppressed_of(info: &LegacyInfo) -> usize {
    match info {
        LegacyInfo::Schematic(s) => {
            s.suppressed + s.sheets.iter().map(|x| x.suppressed).sum::<usize>()
        }
        LegacyInfo::Netlist(n) => n.suppressed,
        LegacyInfo::Assignments(a) => a.suppressed,
        LegacyInfo::Project(p) => p.suppressed,
        LegacyInfo::Board(b) => b.suppressed,
    }
}

fn ignored_of(info: &LegacyInfo) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    match info {
        LegacyInfo::Schematic(s) => {
            for sheet in &s.sheets {
                add_ignored(&mut out, &sheet.ignored);
            }
        }
        LegacyInfo::Netlist(n) => add_ignored(&mut out, &n.ignored),
        LegacyInfo::Assignments(a) => add_ignored(&mut out, &a.ignored),
        LegacyInfo::Project(p) => add_ignored(&mut out, &p.ignored),
        LegacyInfo::Board(_) => {}
    }
    out
}

fn segments_of(sheet: &LegacySheet, kind: LegacyLineKind) -> usize {
    sheet.segments.iter().filter(|g| g.kind == kind).count()
}

fn labels_of(sheet: &LegacySheet, kind: LegacyLabelKind) -> usize {
    sheet.labels.iter().filter(|l| l.kind == kind).count()
}

fn sheet_json(index: usize, sheet: &LegacySheet) -> Value {
    let components: Vec<Value> = sheet
        .components
        .iter()
        .map(|c| {
            json!({
                "reference": c.reference,
                "symbol": if c.library.is_empty() { c.name.clone() } else { format!("{}:{}", c.library, c.name) },
                "value": c.value(),
                "footprint": c.footprint(),
                "unit": c.unit,
            })
        })
        .collect();
    json!({
        "index": index,
        "file": sheet.file,
        "name": sheet.name,
        "depth": sheet.depth,
        "parent": sheet.parent,
        "version": sheet.version,
        "paper": sheet.paper,
        "title": sheet.title,
        "revision": sheet.revision,
        "libraries": sheet.libraries.len(),
        "components": components,
        "power_symbols": sheet.components.iter().filter(|c| c.is_power()).count(),
        "wires": segments_of(sheet, LegacyLineKind::Wire),
        "buses": segments_of(sheet, LegacyLineKind::Bus),
        "bus_entries": segments_of(sheet, LegacyLineKind::WireEntry)
            + segments_of(sheet, LegacyLineKind::BusEntry),
        "notes_lines": segments_of(sheet, LegacyLineKind::Notes),
        "junctions": sheet.junctions.len(),
        "no_connects": sheet.no_connects.len(),
        "labels": {
            "local": labels_of(sheet, LegacyLabelKind::Local),
            "global": labels_of(sheet, LegacyLabelKind::Global),
            "hierarchical": labels_of(sheet, LegacyLabelKind::Hierarchical),
            "notes": labels_of(sheet, LegacyLabelKind::Notes),
        },
        "sheet_symbols": sheet.sheet_refs.len(),
        "findings": sheet.findings.len() + sheet.suppressed,
    })
}

fn body_json(info: &LegacyInfo) -> Value {
    match info {
        LegacyInfo::Schematic(s) => {
            let sheets: Vec<Value> = s
                .sheets
                .iter()
                .enumerate()
                .map(|(i, sheet)| sheet_json(i, sheet))
                .collect();
            json!({ "sheets": sheets, "components": s.component_count() })
        }
        LegacyInfo::Netlist(n) => {
            let components: Vec<Value> = n
                .components
                .iter()
                .map(|c| {
                    json!({
                        "reference": c.reference,
                        "value": c.value,
                        "footprint": c.footprint,
                        "symbol": if c.library.is_empty() { c.part.clone() } else { format!("{}:{}", c.library, c.part) },
                        "sheet": c.sheet,
                    })
                })
                .collect();
            let nets: Vec<Value> = n
                .nets
                .iter()
                .map(|net| json!({ "code": net.code, "name": net.name, "nodes": net.nodes.len() }))
                .collect();
            json!({
                "version": n.version,
                "source": n.source,
                "tool": n.tool,
                "components": components,
                "nets": nets,
                "nodes": n.node_count(),
                "libparts": n.libparts,
                "libraries": n.libraries,
            })
        }
        LegacyInfo::Assignments(a) => {
            let entries: Vec<Value> = a
                .entries
                .iter()
                .map(|e| {
                    json!({ "reference": e.reference, "value": e.value, "footprint": e.footprint })
                })
                .collect();
            json!({
                "version": a.version,
                "created_by": a.created_by,
                "components": entries,
                "unassigned": a.unassigned(),
            })
        }
        LegacyInfo::Project(p) => {
            let sections: Vec<Value> = p
                .sections
                .iter()
                .map(|s| json!({ "name": s.name, "entries": s.entries.len() }))
                .collect();
            json!({
                "update": p.header_value("update"),
                "version": p.header_value("version"),
                "last_client": p.header_value("last_client"),
                "sections": sections,
                "entries": p.entry_count(),
                "libraries": p.libraries,
                "pcbnew": p.section("pcbnew").is_some(),
                "eeschema": p.section("eeschema").is_some(),
            })
        }
        LegacyInfo::Board(b) => {
            let differences: Vec<Value> = b
                .count_differences()
                .into_iter()
                .map(|(key, declared, found)| {
                    json!({ "count": key, "declared": declared, "found": found })
                })
                .collect();
            json!({
                "version": b.version,
                "date": b.date,
                "layers": b.layer_count,
                "modules": b.modules(),
                "nets": b.nets(),
                "track_records": b.track_records,
                "blocks": b.blocks,
                "declared": b.declared,
                "count_differences": differences,
                "depth": b.depth,
            })
        }
    }
}

fn report_json(info: &LegacyInfo, language: Language) -> Value {
    let mut report = json!({
        "schema": "phoenix-kicad-legacy-import/1",
        "kind": info.kind_name(),
        "findings": all_findings(info, language),
        "findings_not_listed": suppressed_of(info),
        "ignored": ignored_of(info),
    });
    if let (Some(report), Value::Object(body)) = (report.as_object_mut(), body_json(info)) {
        for (key, value) in body {
            report.insert(key, value);
        }
    }
    report
}

fn schematic_text(s: &LegacySchematic, text: &mut String) {
    text.push_str(&format!(
        "schematic: {} sheet(s), {} component(s)\n",
        s.sheets.len(),
        s.component_count()
    ));
    for (i, sheet) in s.sheets.iter().enumerate() {
        let indent = "  ".repeat(sheet.depth + 1);
        let title = if sheet.title.is_empty() {
            String::new()
        } else {
            format!(", title \"{}\"", sheet.title)
        };
        text.push_str(&format!(
            "{indent}{i}: {}{} (version {}{title}): {} components, {} wires, {} buses, {} labels, {} junctions, {} no-connects, {} sheet symbols\n",
            sheet.file,
            if sheet.name.is_empty() {
                String::new()
            } else {
                format!(" as \"{}\"", sheet.name)
            },
            sheet.version,
            sheet.components.len(),
            segments_of(sheet, LegacyLineKind::Wire),
            segments_of(sheet, LegacyLineKind::Bus),
            sheet.labels.len(),
            sheet.junctions.len(),
            sheet.no_connects.len(),
            sheet.sheet_refs.len(),
        ));
    }
}

fn report_text(info: &LegacyInfo, language: Language) -> String {
    let mut text = String::new();
    match info {
        LegacyInfo::Schematic(s) => schematic_text(s, &mut text),
        LegacyInfo::Netlist(n) => {
            text.push_str(&format!(
                "netlist (version {}): {} components, {} nets, {} nodes, {} library parts, {} libraries\n",
                n.version,
                n.components.len(),
                n.nets.len(),
                n.node_count(),
                n.libparts,
                n.libraries
            ));
            if !n.source.is_empty() {
                text.push_str(&format!("source: {}\n", n.source));
            }
            if !n.tool.is_empty() {
                text.push_str(&format!("tool: {}\n", n.tool));
            }
        }
        LegacyInfo::Assignments(a) => {
            text.push_str(&format!(
                "footprint assignments (version {}): {} components, {} without a footprint\n",
                a.version,
                a.entries.len(),
                a.unassigned()
            ));
            if !a.created_by.is_empty() {
                text.push_str(&format!("{}\n", a.created_by));
            }
        }
        LegacyInfo::Project(p) => {
            text.push_str(&format!(
                "project (version {}, client {}): {} sections, {} entries, {} libraries\n",
                p.header_value("version").unwrap_or("-"),
                p.header_value("last_client").unwrap_or("-"),
                p.sections.len(),
                p.entry_count(),
                p.libraries.len()
            ));
            for section in &p.sections {
                text.push_str(&format!(
                    "  [{}]: {} entries\n",
                    section.name,
                    section.entries.len()
                ));
            }
        }
        LegacyInfo::Board(b) => {
            text.push_str(&format!(
                "board (version {}, {}): {} layers, {} footprints, {} nets, {} track records\n",
                b.version,
                if b.date.is_empty() {
                    "no date"
                } else {
                    b.date.as_str()
                },
                b.layer_count.map_or("-".to_owned(), |n| n.to_string()),
                b.modules(),
                b.nets(),
                b.track_records
            ));
            for (name, n) in &b.blocks {
                text.push_str(&format!("  ${name}: {n}\n"));
            }
            for (key, declared, found) in b.count_differences() {
                text.push_str(&format!(
                    "  {key}: the file declares {declared}, {found} found\n"
                ));
            }
        }
    }
    let ignored = ignored_of(info);
    if !ignored.is_empty() {
        text.push_str("lines that are not known:\n");
        for (name, n) in &ignored {
            text.push_str(&format!("  {name}: {n}\n"));
        }
    }
    let findings = all_findings(info, language);
    text.push_str(&format!(
        "findings {}:\n",
        findings.len() + suppressed_of(info)
    ));
    for f in &findings {
        let file = f["file"]
            .as_str()
            .map(|n| format!("{n}: "))
            .unwrap_or_default();
        text.push_str(&format!(
            "  {file}{}: {}\n",
            f["code"].as_str().unwrap_or(""),
            f["message"].as_str().unwrap_or("")
        ));
    }
    if suppressed_of(info) > 0 {
        text.push_str(&format!(
            "  {} more not listed, because of max_diagnostics\n",
            suppressed_of(info)
        ));
    }
    text
}

/// A diagnostic of a reader as the command prints it.
fn diagnostic_message(code: Option<&str>, message: &str, language: Language) -> String {
    let code = code.unwrap_or("");
    let head = title(code, language).unwrap_or("");
    format!("{code}: {head}: {message}")
}

/// The board of a netlist, of the assignments or of a schematic, with the files of `--cmp` and
/// `--footprints`.
fn parts_board(
    info: &LegacyInfo,
    options: &Options,
    settings: &KicadSettings,
    (lang, language): (Lang, Language),
    nets: Option<&LegacySchematicNets>,
    new_id: &mut dyn FnMut() -> eh3d_phoenix_board::Id,
) -> Result<LegacyBoardRead, String> {
    let read = |path: &str| read_input(path, settings.max_file_bytes).map_err(|e| e.message(lang));
    let assignments = match &options.cmp {
        None => None,
        Some(path) => {
            let found = read_legacy_info(&read(path)?, "", settings, &mut |_| None)
                .map_err(|e| kicad_message(&e, language))?;
            if !matches!(found, LegacyInfo::Assignments(_)) || found.finding_count() > 0 {
                return Err(kicad_message(
                    &KicadError::NotKicad {
                        expected: "footprint assignments (.cmp) with nothing wrong".to_owned(),
                        found: path.clone(),
                    },
                    language,
                ));
            }
            Some(found)
        }
    };
    // the option is the request: no setting is needed
    let allowed = KicadSettings {
        legacy_formats: true,
        ..settings.clone()
    };
    let mut libraries = Vec::new();
    for path in &options.footprints {
        let library = read_legacy_footprints(&read(path)?, &allowed, new_id)
            .map_err(|d| diagnostic_message(d.code.as_deref(), &d.message, language))?;
        libraries.extend(library.footprints);
    }
    let mut notes = Vec::new();
    for path in &options.lbr {
        let found = crate::eagle_footprints::read(&read(path)?, new_id).map_err(|why| {
            GbrError::new(INPUT_UNREADABLE, format!("{path}: {why}")).message(lang)
        })?;
        libraries.extend(found.footprints);
        notes.extend(found.diagnostics);
    }
    let made = legacy_parts_to_board(
        info,
        assignments.as_ref(),
        &libraries,
        nets,
        settings,
        new_id,
    );
    let made = match made {
        Some(made) => made.map_err(|d| diagnostic_message(d.code.as_deref(), &d.message, language)),
        None => Err(GbrError::new(
            OPTION_INVALID,
            "--to-board needs a .brd, .net, .cmp or .sch file".to_owned(),
        )
        .message(lang)),
    };
    made.map(|mut made| {
        made.diagnostics.extend(notes);
        made
    })
}

/// The nets of a schematic, from the libraries of `--symbols`.
fn schematic_nets(
    info: &LegacyInfo,
    options: &Options,
    settings: &KicadSettings,
    (lang, language): (Lang, Language),
) -> Result<Option<LegacySchematicNets>, String> {
    if options.symbols.is_empty() {
        return Ok(None);
    }
    let LegacyInfo::Schematic(schematic) = info else {
        return Err(
            GbrError::new(OPTION_INVALID, "--symbols needs a .sch file".to_owned()).message(lang),
        );
    };
    let mut ids = sequential_ids().map_err(|e| kicad_message(&e, language))?;
    let mut libraries = Vec::new();
    for path in &options.symbols {
        let bytes = read_input(path, settings.max_file_bytes).map_err(|e| e.message(lang))?;
        libraries.push(
            LegacySymbolLibrary::read(&bytes, settings, &mut ids)
                .map_err(|d| diagnostic_message(d.code.as_deref(), &d.message, language))?,
        );
    }
    legacy_schematic_nets(schematic, &libraries, settings)
        .map(Some)
        .map_err(|e| kicad_message(&e, language))
}

fn nets_json(nets: &LegacySchematicNets, language: Language) -> Value {
    let list: Vec<Value> = nets
        .nets
        .iter()
        .map(|n| {
            let pins: Vec<String> = n.pins.iter().map(|(r, p)| format!("{r}.{p}")).collect();
            json!({ "name": n.name, "pins": pins })
        })
        .collect();
    let findings: Vec<Value> = nets
        .findings
        .iter()
        .map(|e| finding(e, None, language))
        .collect();
    json!({ "nets": list, "not_joined": nets.notes, "findings": findings })
}

fn nets_text(nets: &LegacySchematicNets, language: Language) -> String {
    let mut text = format!("nets computed from the drawing: {}\n", nets.nets.len());
    for net in &nets.nets {
        let pins: Vec<String> = net.pins.iter().map(|(r, p)| format!("{r}.{p}")).collect();
        text.push_str(&format!("  {}: {}\n", net.name, pins.join(" ")));
    }
    for (what, n) in &nets.notes {
        text.push_str(&format!("  not joined: {n} {what}\n"));
    }
    for e in &nets.findings {
        text.push_str(&format!("  {}\n", kicad_message(e, language)));
    }
    text
}

/// The board of the file, ready to be written: what was read, and its canonical text.
fn board_of(
    bytes: &[u8],
    info: &LegacyInfo,
    options: &Options,
    settings: &KicadSettings,
    (lang, language): (Lang, Language),
    nets: Option<&LegacySchematicNets>,
) -> Result<(LegacyBoardRead, String), String> {
    let mut ids = sequential_ids().map_err(|e| kicad_message(&e, language))?;
    let made = if matches!(info, LegacyInfo::Board(_)) {
        if options.cmp.is_some() || !options.footprints.is_empty() || !options.lbr.is_empty() {
            return Err(GbrError::new(
                OPTION_INVALID,
                "a .brd holds its footprints: --cmp, --footprints and --lbr are not used"
                    .to_owned(),
            )
            .message(lang));
        }
        read_legacy_board(bytes, settings, &mut ids)
            .map_err(|d| diagnostic_message(d.code.as_deref(), &d.message, language))?
    } else {
        parts_board(info, options, settings, (lang, language), nets, &mut ids)?
    };
    let text = made
        .board
        .to_bytes()
        .map_err(|e| format!("{e:?}"))
        .and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()))
        .map_err(|why| kicad_message(&KicadError::OutputRefused { reason: why }, language))?;
    Ok((made, text))
}

fn board_notes(made: &LegacyBoardRead, language: Language) -> Vec<Value> {
    made.diagnostics
        .iter()
        .map(|d| {
            let code = d.code.as_deref().unwrap_or("");
            let head = title(code, language).unwrap_or("");
            // a note of the reading of an EAGLE library has no title in this table
            let message = if head.is_empty() {
                d.message.clone()
            } else {
                format!("{head}: {}", d.message)
            };
            json!({ "code": code, "line": d.line, "message": message })
        })
        .collect()
}

fn board_json(made: &LegacyBoardRead, written: &str, language: Language) -> Value {
    let list = |items: &[eh3d_phoenix_kicad::QualityItem]| -> BTreeMap<String, usize> {
        items
            .iter()
            .map(|i| (i.category.clone(), i.count))
            .collect()
    };
    json!({
        "schema": "phoenix-kicad-legacy-to-board/1",
        "written": written,
        "unit": made.unit,
        "partial": made.is_partial(),
        "kept": list(&made.quality.kept),
        "transformed": list(&made.quality.transformed),
        "dropped": list(&made.quality.dropped),
        "notes": board_notes(made, language),
    })
}

fn board_text(made: &LegacyBoardRead, written: &str, language: Language) -> String {
    let b = &made.board;
    let mut text = format!(
        "board written to {written} (unit of the file: {}): {} layers, {} nets, {} components with {} footprints, {} tracks, {} vias, {} zones\n",
        made.unit,
        b.layers.len(),
        b.nets.len(),
        b.components.len(),
        b.footprints.len(),
        b.tracks.len(),
        b.vias.len(),
        b.zones.len()
    );
    for item in &made.quality.dropped {
        text.push_str(&format!(
            "  not in the board: {} {}\n",
            item.count, item.category
        ));
    }
    for note in board_notes(made, language) {
        text.push_str(&format!(
            "  {}: {}\n",
            note["code"].as_str().unwrap_or(""),
            note["message"].as_str().unwrap_or("")
        ));
    }
    text
}

pub(crate) fn kicad_legacy_import_command(
    args: &[&str],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(error) => {
            let _ = writeln!(err, "error {}", error.message(Lang::En));
            let _ = err.write_all(USAGE.as_bytes());
            return 2;
        }
    };
    let (lang, language) = options.langs.unwrap_or((Lang::En, Language::En));
    let Some(input) = options.inputs.first() else {
        let _ = err.write_all(USAGE.as_bytes());
        return 2;
    };
    let settings = match load_settings(options.config.as_deref(), language) {
        Ok(settings) => settings,
        Err(message) => {
            let _ = writeln!(err, "error {message}");
            return 1;
        }
    };
    let max = settings.max_file_bytes;
    let bytes = match read_input(input, max) {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = writeln!(err, "error {}", error.message(lang));
            return 1;
        }
    };
    let path = Path::new(input);
    let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let root_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let mut loader = |name: &str| -> Option<Vec<u8>> {
        if !is_safe_relative_name(name) {
            return None;
        }
        let full = folder.join(name.replace('\\', "/"));
        if std::fs::metadata(&full).ok()?.len() > max {
            return None;
        }
        std::fs::read(&full).ok()
    };
    let info = match read_legacy_info(&bytes, root_name, &settings, &mut loader) {
        Ok(info) => info,
        Err(error) => {
            let _ = writeln!(err, "error {}", kicad_message(&error, language));
            return 1;
        }
    };
    let nets = match schematic_nets(&info, &options, &settings, (lang, language)) {
        Ok(nets) => nets,
        Err(message) => {
            let _ = writeln!(err, "error {message}");
            // an option that does not fit the input is wrong use; the rest is work not done
            return if message.contains(OPTION_INVALID) {
                2
            } else {
                1
            };
        }
    };
    // the board is made, and its text is known, before anything is written
    let board = match &options.to_board {
        None => None,
        Some(target) => {
            let refused = |why: &str| GbrError::new(OPTION_INVALID, why.to_owned()).message(lang);
            if !options.inputs.contains(target) && Path::new(target).exists() {
                let _ = writeln!(
                    err,
                    "error {}",
                    refused(&format!("{target} already exists"))
                );
                return 1;
            }
            let langs = (lang, language);
            match board_of(&bytes, &info, &options, &settings, langs, nets.as_ref()) {
                Ok((made, text)) => Some((made, target.clone(), text)),
                Err(message) => {
                    let _ = writeln!(err, "error {message}");
                    return 1;
                }
            }
        }
    };
    if let Some((_, target, text)) = &board {
        if let Err(error) = write_new(target, text, &options.inputs) {
            let _ = writeln!(err, "error {}", error.message(lang));
            return 1;
        }
    }
    let mut schematic_line = String::new();
    let mut schematic_json = None;
    let mut schematic_partial = false;
    if let Some(target) = &options.to_schematic {
        if !matches!(info, LegacyInfo::Schematic(_) | LegacyInfo::Netlist(_)) {
            let why = "--to-schematic reads a .sch or a .net file";
            let _ = writeln!(
                err,
                "error {}",
                GbrError::new(OPTION_INVALID, why.to_owned()).message(lang)
            );
            return 2;
        }
        if Path::new(target).exists() {
            let why = format!("{target} already exists");
            let _ = writeln!(
                err,
                "error {}",
                GbrError::new(OPTION_INVALID, why).message(lang)
            );
            return 1;
        }
        let mut ids = match sequential_ids() {
            Ok(ids) => ids,
            Err(e) => {
                let _ = writeln!(err, "error {}", kicad_message(&e, language));
                return 1;
            }
        };
        let name = Path::new(input)
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("schematic");
        let made = match &info {
            LegacyInfo::Schematic(legacy) => {
                legacy_schematic_to_model(legacy, nets.as_ref(), name, &settings, &mut ids)
            }
            LegacyInfo::Netlist(netlist) => {
                legacy_netlist_to_model(netlist, name, &settings, &mut ids)
            }
            _ => return 1,
        };
        let bytes = match made.schematic.to_bytes() {
            Ok(bytes) => bytes,
            Err(e) => {
                let _ = writeln!(err, "error cannot write the schematic: {e:?}");
                return 1;
            }
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let mut forbidden = options.inputs.clone();
        forbidden.extend(options.to_board.clone());
        if let Err(error) = write_new(target, &text, &forbidden) {
            let _ = writeln!(err, "error {}", error.message(lang));
            return 1;
        }
        let list = |items: &[eh3d_phoenix_kicad::QualityItem]| -> BTreeMap<String, usize> {
            items
                .iter()
                .map(|i| (i.category.clone(), i.count))
                .collect()
        };
        schematic_partial = !made.quality.dropped.is_empty();
        schematic_json = Some(json!({
            "schema": "phoenix-kicad-legacy-to-schematic/1",
            "written": target,
            "kept": list(&made.quality.kept),
            "dropped": list(&made.quality.dropped),
            "footprints": made.footprint_names.len(),
        }));
        schematic_line = format!("schematic written to {target}\n");
        for item in &made.quality.kept {
            schematic_line.push_str(&format!("  kept: {} {}\n", item.count, item.category));
        }
        for item in &made.quality.dropped {
            schematic_line.push_str(&format!(
                "  not in the schematic: {} {}\n",
                item.count, item.category
            ));
        }
        if nets.is_none() && matches!(info, LegacyInfo::Schematic(_)) {
            schematic_line
                .push_str("  no nets: give the symbol libraries with --symbols to compute them\n");
            schematic_partial = true;
        }
    }
    let mut rules_notes: Vec<String> = Vec::new();
    let mut rules_line = String::new();
    if let (Some(target), Some((made, _, _))) = (&options.rules, &board) {
        if !matches!(info, LegacyInfo::Board(_)) {
            let why = "--rules reads the net classes of a .brd";
            let _ = writeln!(
                err,
                "error {}",
                GbrError::new(OPTION_INVALID, why.to_owned()).message(lang)
            );
            return 2;
        }
        let name = Path::new(input)
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("board");
        let made_rules = rules_of_classes(name, &made.net_classes, &made.net_class_nets);
        let mut forbidden = options.inputs.clone();
        forbidden.extend(options.to_board.clone());
        if let Err(error) = write_new(target, &made_rules.file.to_json(), &forbidden) {
            let _ = writeln!(err, "error {}", error.message(lang));
            return 1;
        }
        rules_line = format!(
            "rules written to {target}: {} net classes listed, the class Default gave the general rules\n",
            made_rules.listed
        );
        rules_notes = made_rules.notes;
    }
    let text = if options.json {
        let mut report = report_json(&info, language);
        if let Some(nets) = &nets {
            report["computed"] = nets_json(nets, language);
        }
        if let Some((made, target, _)) = &board {
            report["board"] = board_json(made, target, language);
        }
        if let Some(value) = schematic_json {
            report["schematic"] = value;
        }
        if let Some(target) = &options.rules {
            report["rules"] = json!({ "written": target, "notes": rules_notes });
        }
        serde_json::to_string_pretty(&report).unwrap_or_default() + "\n"
    } else {
        let mut text = report_text(&info, language);
        if let Some(nets) = &nets {
            text.push_str(&nets_text(nets, language));
        }
        if let Some((made, target, _)) = &board {
            text.push_str(&board_text(made, target, language));
        }
        text.push_str(&schematic_line);
        text.push_str(&rules_line);
        for note in &rules_notes {
            text.push_str(&format!("  not in the rules: {note}\n"));
        }
        text
    };
    let _ = out.write_all(text.as_bytes());
    let partial = board.as_ref().is_some_and(|(made, _, _)| made.is_partial());
    let incomplete = nets.as_ref().is_some_and(|n| !n.is_whole());
    if info.finding_count() > 0
        || partial
        || incomplete
        || schematic_partial
        || !rules_notes.is_empty()
    {
        3
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_options_are_read_and_a_second_file_is_refused() {
        let o = parse_options(&["--json", "--lang", "es", "--config", "c.cfg", "a.sch"]).unwrap();
        assert!(o.json);
        assert_eq!(o.config.as_deref(), Some("c.cfg"));
        assert_eq!(o.inputs, vec!["a.sch".to_owned()]);
        assert!(o.langs.is_some());
        for bad in [
            vec!["a", "b"],
            vec!["--nope"],
            vec!["--lang", "xx"],
            vec!["--lang"],
            vec!["--config"],
        ] {
            assert_eq!(parse_options(&bad).err().unwrap().code, OPTION_INVALID);
        }
    }
}
