// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/kicad_relink.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! `phoenix kicad-relink`: replaces the footprints of a board of KiCad with those of the same
//! name of a library of `.kicad_mod` files, checks the rules before and after and writes the new
//! board only when the check after finds no more errors.
//!
//! Exit codes: 0 done, 3 done with footprints left as they were, 1 not done (a file that could
//! not be used, or rules that get worse), 2 wrong use.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use eh3d_phoenix_kicad::{
    read_masters, read_pcb, relink_board, sequential_ids, title, KicadError, KicadSettings,
    Language,
};
use eh3d_phoenix_rules::{NetClasses, RuleFile, RuleValues, Severity};

use crate::gerber_import::write_new;
use crate::kicad::load_settings;
use crate::kicad_relink_text as text;

pub const KICAD_RELINK_USAGE: &str = "\
phoenix kicad-relink --library FOLDER|FILE.kicad_mod [--library ...] [--rules FILE] [--out FILE.kicad_pcb] [--settings FILE] [--lang xx] <board.kicad_pcb>

  kicad-relink  replace and relink: each footprint of the board that has a .kicad_mod of the same
                name in the library takes its pads, drawings and attributes, and keeps its place,
                angle, reference, value and the nets of its pads. A footprint that would lose a
                pad in use or whose master is of a newer format stays as it
                was and is named (PHOENIX-KICAD-019); the zones and groups of a footprint are kept
                and said. The rules (--rules FILE, else only what needs
                no limit) are checked before and after and nothing is written when the check after
                finds more errors (PHOENIX-KICAD-020). Without --out nothing is written. The file
                written has its spacing made again; no file of it has been opened in KiCad.
                Exit code 0: done; 3: done with footprints left as they were; 1: not done;
                2: wrong use
";

/// The most master footprints that are read from the libraries.
const MAX_MASTERS: usize = 20_000;

struct Options {
    libraries: Vec<String>,
    rules: Option<String>,
    out: Option<String>,
    settings: Option<String>,
    language: Language,
    board: String,
}

fn options(args: &[&str]) -> Result<Options, String> {
    let mut o = Options {
        libraries: Vec::new(),
        rules: None,
        out: None,
        settings: None,
        language: Language::En,
        board: String::new(),
    };
    let mut iter = args.iter().copied();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| {
            iter.next()
                .map(str::to_owned)
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match arg {
            "--library" => o.libraries.push(value(arg)?),
            "--rules" => o.rules = Some(value(arg)?),
            "--out" => o.out = Some(value(arg)?),
            "--settings" => o.settings = Some(value(arg)?),
            "--lang" => {
                o.language = Language::from_tag(&value(arg)?)
                    .ok_or("--lang needs en, es, de, fr, it, ja, zh or pt")?;
            }
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other => {
                if !o.board.is_empty() {
                    return Err("only one board can be relinked at a time".to_owned());
                }
                other.clone_into(&mut o.board);
            }
        }
    }
    if o.board.is_empty() {
        return Err("a board is needed".to_owned());
    }
    if o.libraries.is_empty() {
        return Err("--library needs a folder or a .kicad_mod file".to_owned());
    }
    Ok(o)
}

fn read_bounded(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let shown = path.display();
    let size = std::fs::metadata(path)
        .map_err(|e| format!("cannot read {shown}: {e}"))?
        .len();
    if size > max {
        return Err(format!("{shown} is {size} bytes, the limit is {max}"));
    }
    std::fs::read(path).map_err(|e| format!("cannot read {shown}: {e}"))
}

/// The `.kicad_mod` files of the libraries, by the name of the file. The first library that has a
/// name keeps it.
fn master_files(
    libraries: &[String],
    settings: &KicadSettings,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut found: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for library in libraries {
        let path = Path::new(library);
        let mut files = Vec::new();
        if path.is_dir() {
            let entries =
                std::fs::read_dir(path).map_err(|e| format!("cannot read {library}: {e}"))?;
            for entry in entries {
                let entry = entry.map_err(|e| format!("cannot read {library}: {e}"))?;
                let file = entry.path();
                if file.extension().is_some_and(|e| e == "kicad_mod") && file.is_file() {
                    files.push(file);
                }
            }
            files.sort();
        } else {
            files.push(path.to_path_buf());
        }
        for file in files {
            let Some(name) = file.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if found.contains_key(name) {
                continue;
            }
            if found.len() >= MAX_MASTERS {
                return Err(format!("more than {MAX_MASTERS} master footprints"));
            }
            found.insert(
                name.to_owned(),
                read_bounded(&file, settings.max_file_bytes)?,
            );
        }
    }
    Ok(found.into_iter().collect())
}

/// The proven errors of a board by code.
fn error_counts(
    text: &[u8],
    settings: &KicadSettings,
    rules: &RuleValues,
    classes: &NetClasses,
) -> Result<BTreeMap<&'static str, usize>, String> {
    let mut ids = sequential_ids().map_err(|e| e.to_string())?;
    let read = read_pcb(text, settings, &mut ids).map_err(|d| d.message)?;
    let mut report = eh3d_phoenix_rules::check_board(&read.board, rules);
    if !classes.is_empty() {
        report.merge(eh3d_phoenix_rules::check_classes(
            &read.board,
            classes,
            rules.min_clearance,
        ));
    }
    let mut counts = BTreeMap::new();
    for finding in &report.confirmed {
        if finding.severity == Severity::Error {
            *counts.entry(finding.code).or_insert(0) += 1;
        }
    }
    Ok(counts)
}

fn line(error: &KicadError, language: Language) -> String {
    let severity = format!("{:?}", error.severity()).to_lowercase();
    let head = title(error.code(), language).unwrap_or("");
    format!("{severity} {}: {head}: {error}\n", error.code())
}

fn run(o: &Options, out: &mut dyn Write, err: &mut dyn Write) -> Result<i32, String> {
    let settings = load_settings(o.settings.as_deref(), o.language)?;
    let board = read_bounded(Path::new(&o.board), settings.max_file_bytes)?;
    let masters = read_masters(&master_files(&o.libraries, &settings)?, &settings)
        .map_err(|(name, e)| format!("{name}: {}", e.message(o.language)))?;
    let done = relink_board(&board, &masters, &settings).map_err(|e| e.message(o.language))?;
    let (rules, classes) = match &o.rules {
        Some(path) => {
            let bytes = read_bounded(Path::new(path), settings.max_file_bytes)?;
            let text = String::from_utf8(bytes).map_err(|_| format!("{path} is not UTF-8"))?;
            let file = RuleFile::from_json(&text).map_err(|e| e.to_string())?;
            (file.values, file.classes)
        }
        None => (RuleValues::default(), NetClasses::default()),
    };
    let before = error_counts(&board, &settings, &rules, &classes)?;
    let after = error_counts(done.text.as_bytes(), &settings, &rules, &classes)?;
    let total = |m: &BTreeMap<&'static str, usize>| m.values().sum::<usize>();
    let mut report = text::summary(
        o.language,
        done.replaced(),
        done.refused(),
        done.without_master,
    );
    report.push('\n');
    let mut notes = String::new();
    for item in &done.items {
        let what = format!("{} {}", item.reference, item.name);
        let detail = item.detail_in(o.language);
        if item.replaced {
            report.push_str(&text::replaced_line(o.language, &what, &detail));
            report.push('\n');
        } else {
            notes.push_str(&line(
                &KicadError::RelinkRefused {
                    what,
                    reason: detail,
                },
                o.language,
            ));
        }
    }
    report.push_str(&text::rules_line(o.language, total(&before), total(&after)));
    report.push('\n');
    let mut worse = false;
    for (code, count) in &after {
        let had = before.get(code).copied().unwrap_or(0);
        if *count > had {
            worse = true;
            notes.push_str(&line(
                &KicadError::RelinkWorse {
                    detail: text::worse_detail(o.language, code, *count, had),
                },
                o.language,
            ));
        }
    }
    match &o.out {
        Some(target) if !worse => {
            let mut inputs = vec![o.board.clone()];
            inputs.extend(o.libraries.iter().cloned());
            write_new(target, &done.text, &inputs)
                .map_err(|e| format!("{}: {}", e.code, e.detail))?;
            report.push_str(&text::written_line(o.language, target));
            report.push('\n');
        }
        Some(_) => {
            report.push_str(&text::nothing_written(o.language));
            report.push('\n');
        }
        None => {}
    }
    let _ = out.write_all(report.as_bytes());
    let _ = err.write_all(notes.as_bytes());
    Ok(if worse {
        1
    } else if done.refused() > 0 {
        3
    } else {
        0
    })
}

/// The command.
pub(crate) fn kicad_relink(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let o = match options(args) {
        Ok(o) => o,
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            let _ = err.write_all(KICAD_RELINK_USAGE.as_bytes());
            return 2;
        }
    };
    match run(&o, out, err) {
        Ok(code) => code,
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            1
        }
    }
}
