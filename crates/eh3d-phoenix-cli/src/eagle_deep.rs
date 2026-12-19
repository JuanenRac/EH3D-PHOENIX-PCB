// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/eagle_deep.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands `eagle-check` and `eagle-convert`, and the helpers that `check`, `bom` and `pnp`
//! use for `--rules-dru` and `--variant`: design rule files, CAM jobs, layers, attributes and
//! variants of EAGLE files, and the report of what a rewrite keeps.
//!
//! Exit codes: 0 done, 1 an error finding (the tree rewrite changed the file, a rule file that is
//! not valid), 1 too when the input could not be used, 2 wrong use. Nothing is written unless
//! `--out` names a new file; an existing file is never replaced.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use eh3d_phoenix_eagle::xml::{parse, write_document, Limits};
use eh3d_phoenix_eagle_deep::codes::{
    INPUT_UNREADABLE, NOT_EAGLE_FILE, OPTION_INVALID, OUTPUT_FAILED, PROJECT_INVALID,
    RELINK_REFUSED, RELINK_RULES_WORSE,
};
use eh3d_phoenix_eagle_deep::dru::DruFile;
use eh3d_phoenix_eagle_deep::{
    cam_to_profile, check_eagle, decode_text, dru_to_rules, lines, read_layers, read_variants,
    rule_file_to_dru, standard_table, CamJob, DeepError, Finding, LayerMap, Severity, VariantView,
};
use eh3d_phoenix_eagle_deep::{relink, DesignBlock, Epf, RelinkKind};
use eh3d_phoenix_rules::{Lang, RuleFile, RuleValues};
use std::collections::BTreeMap;

/// The layer map that is read when `--layers` is not given and the file exists.
const DEFAULT_LAYERS: &str = "config/eagle_layers.cfg";

/// The largest input file that is read, in bytes.
const MAX_INPUT_BYTES: u64 = 256 * 1024 * 1024;

pub(crate) const USAGE: &str = "\
phoenix eagle-check [--layers FILE] [--json] [--lang CODE] <file.brd|file.sch|file.lbr>
phoenix eagle-convert dru-to-rules [--name NAME] [--out FILE] [--lang CODE] <file.dru>
phoenix eagle-convert rules-to-dru [--base FILE.dru] [--out FILE] [--lang CODE] <rules.json>
phoenix eagle-convert cam-to-profile [--name NAME] [--layers FILE] [--out FILE] [--lang CODE] <file.cam>
phoenix eagle-convert cam-run --board FILE --out FOLDER [--name NAME] [--layers FILE] [--lang CODE] <file.cam>
phoenix eagle-convert layers [--layers FILE] [--lang CODE] [file.brd|file.sch|file.lbr]
phoenix eagle-convert variants [--variant NAME] [--lang CODE] <file.brd|file.sch>
phoenix eagle-convert xml [--out FILE.brd] [--lang CODE] <binary-board.brd>
phoenix eagle-convert relink --library MASTER.lbr [--library-name NAME] [--rules FILE] [--out FILE] [--lang CODE] <file.brd|file.sch>
phoenix eagle-convert project [--lang CODE] <file.epf>
phoenix eagle-convert design-block [--out BASE] [--lang CODE] <file.dbl>

  eagle-check   reads an EAGLE file and tells what a rewrite keeps: it writes the XML tree and reads
                it again to prove that nothing changes, and it names (with the codes
                PHOENIX-EAGLEX-nnn) the kinds of element that the design model of a board or
                schematic simplifies or leaves out, the ones nothing here interprets (kept byte for
                byte), the layers of the file (user layers need a role in the layer map), the
                variants that are not defined and the entities that the model has no place for. The
                exit code is 1 when the rewrite of the tree changes the file
  eagle-convert dru-to-rules   a design rule file (.dru) as a rule file of this tool
                (phoenix-rules/1); the parameters folded together or without equivalent are named
  eagle-convert rules-to-dru   a rule file as a design rule file; with --base the lines of that file
                are kept and only the parameters the rules give are set; the rules that EAGLE has no
                parameter for are named
  eagle-convert cam-to-profile a CAM job (.cam: the text of the old versions, XML or JSON) as an
                export profile file (config/export_profiles.json); the options, layers and devices
                that the profile does not respect are named
  eagle-convert cam-run        runs a CAM job on a board (--board) and writes the file of each
                section into a new folder (--out): a section that names several layers is one
                Gerber file with the union of them, a drill section is an Excellon file; the
                layers, options and devices that are not done are named
  eagle-convert layers         the table of the standard layers with their roles, or the layers of a
                file with the role of each (the user layers from the layer map)
  eagle-convert xml            a board of the binary form of versions 3 to 5 as an XML board file,
                with the report of what was not read as it is (binary schematics are not read)
  eagle-convert variants       the variants and attributes of a schematic or board; with --variant the
                parts that are not fitted in it and the values it changes
  eagle-convert relink         replace and relink: the footprints of the copy of the libraries in a
                board (the symbols in a schematic) are replaced by the item of the same name in
                the master library (.lbr), every placed part keeping its place, value and nets; an
                item that would lose a pad or pin in use stays as it was (PHOENIX-EAGLEX-027);
                for a board the rules (--rules FILE, else the design rules of the board) are
                checked before and after and nothing is written when the check after finds more
                errors (PHOENIX-EAGLEX-028, exit code 1); --library-name limits it to one library
                of the file; without --out nothing is written
  eagle-convert project        a project file (.epf) of EAGLE: the version, the libraries the
                project used, the files its editors have open and its windows
  eagle-convert design-block   a design block (.dbl): its description, attributes and the parts,
                sheets, elements and signals of each drawing; with --out BASE each schematic is
                written as BASE.sch and each board as BASE.brd (BASE_2.sch ... for the next
                drawings), as ordinary files that the other commands read; a file that exists is
                never replaced
  --layers      the roles of the user layers (default: config/eagle_layers.cfg when it exists)
  --name        the name of the rule set or of the export profile
  --out         write the result to a new file (an existing file is never replaced); without it the
                result is printed and the findings go to the error output
  --lang CODE   the messages in en, es, de, fr, it, ja, zh or pt

A prototype: the formats are written from their documentation and no file saved by EAGLE has been
compared with them. Nothing is written without --out.
";

fn bad(detail: &str) -> DeepError {
    DeepError::new(OPTION_INVALID, detail)
}

fn read_input(path: &str) -> Result<String, DeepError> {
    let unreadable = |e: std::io::Error| DeepError::new(INPUT_UNREADABLE, format!("{path}: {e}"));
    let size = std::fs::metadata(path).map_err(unreadable)?.len();
    if size > MAX_INPUT_BYTES {
        return Err(DeepError::new(
            INPUT_UNREADABLE,
            format!("{path} is {size} bytes, the limit is {MAX_INPUT_BYTES}"),
        ));
    }
    let bytes = std::fs::read(path).map_err(unreadable)?;
    if eh3d_phoenix_eaglebin::looks_binary(&bytes) {
        return crate::check::design_text(path, bytes)
            .map_err(|e| DeepError::new(INPUT_UNREADABLE, e));
    }
    Ok(decode_text(&bytes).0)
}

fn load_layer_map(named: Option<&str>) -> Result<LayerMap, DeepError> {
    let path = named.or_else(|| {
        Path::new(DEFAULT_LAYERS)
            .is_file()
            .then_some(DEFAULT_LAYERS)
    });
    match path {
        Some(path) => LayerMap::parse(&read_input(path)?),
        None => Ok(LayerMap::default()),
    }
}

/// Writes `text` to a file that must not exist.
fn write_new(path: &str, text: &str) -> Result<(), DeepError> {
    let failed = |e: std::io::Error| DeepError::new(OUTPUT_FAILED, format!("{path}: {e}"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(failed)?;
    file.write_all(text.as_bytes()).map_err(failed)
}

/// The values of the design rule file `path` for `phoenix check --rules-dru`, and the notes that
/// say what was folded, not used or not understood.
pub(crate) fn dru_values(
    path: &str,
    lang: Lang,
) -> Result<(eh3d_phoenix_rules::RuleValues, Vec<String>), String> {
    let text = read_input(path).map_err(|e| e.message(lang))?;
    let dru = DruFile::parse(&text).map_err(|e| e.message(lang))?;
    let converted = dru_to_rules(&dru);
    let notes = converted.findings.iter().map(|f| f.line(lang)).collect();
    Ok((converted.values, notes))
}

/// The view of the variant `variant` of the EAGLE file `path`, for `--variant` of `bom` and `pnp`.
pub(crate) fn variant_view(path: &str, variant: &str, lang: Lang) -> Result<VariantView, String> {
    let lower = path.to_ascii_lowercase();
    if !(lower.ends_with(".brd") || lower.ends_with(".sch")) {
        return Err(
            "the variants come from an EAGLE board or schematic file (.brd or .sch); name it with --variant-file"
                .to_owned(),
        );
    }
    let text = read_input(path).map_err(|e| e.message(lang))?;
    let root = parse(&text, &Limits::default())
        .map_err(|e| DeepError::new(NOT_EAGLE_FILE, format!("{path}: {e}")).message(lang))?;
    read_variants(&root)
        .view(variant)
        .map_err(|e| e.message(lang))
}

struct Options {
    json: bool,
    lang: Lang,
    layers: Option<String>,
    name: Option<String>,
    base: Option<String>,
    variant: Option<String>,
    out: Option<String>,
    library: Option<String>,
    library_name: Option<String>,
    rules: Option<String>,
    board: Option<String>,
    files: Vec<String>,
}

fn parse_options(args: &[&str]) -> Result<Options, DeepError> {
    let mut o = Options {
        json: false,
        lang: Lang::En,
        layers: None,
        name: None,
        base: None,
        variant: None,
        out: None,
        library: None,
        library_name: None,
        rules: None,
        board: None,
        files: Vec::new(),
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |what: &str| -> Result<String, DeepError> {
            iter.next()
                .map(|v| (*v).to_owned())
                .ok_or_else(|| bad(what))
        };
        match *arg {
            "--json" => o.json = true,
            "--lang" => {
                let tag = value("--lang needs a language code")?;
                o.lang = Lang::from_tag(&tag).ok_or_else(|| bad("unknown language code"))?;
            }
            "--layers" => o.layers = Some(value("--layers needs a file")?),
            "--name" => o.name = Some(value("--name needs a name")?),
            "--base" => o.base = Some(value("--base needs a file")?),
            "--variant" => o.variant = Some(value("--variant needs a name")?),
            "--out" => o.out = Some(value("--out needs a file")?),
            "--library" => o.library = Some(value("--library needs a file")?),
            "--library-name" => o.library_name = Some(value("--library-name needs a name")?),
            "--rules" => o.rules = Some(value("--rules needs a file")?),
            "--board" => o.board = Some(value("--board needs a board file")?),
            other if other.starts_with("--") => {
                return Err(DeepError::new(
                    OPTION_INVALID,
                    format!("unknown option {other}"),
                ))
            }
            other => o.files.push(other.to_owned()),
        }
    }
    Ok(o)
}

fn fail(err: &mut dyn Write, error: &DeepError, lang: Lang) -> i32 {
    let _ = writeln!(err, "error: {}", error.message(lang));
    crate::exit::of_code(error.code)
}

/// Delivers a result: to a new file when `--out` is given (then the findings go to the output),
/// otherwise printed with the findings on the error output.
fn deliver(
    o: &Options,
    text: &str,
    findings: &[Finding],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    match &o.out {
        Some(path) => {
            if let Err(error) = write_new(path, text) {
                return fail(err, &error, o.lang);
            }
            let _ = writeln!(out, "written: {path}");
            let _ = out.write_all(lines(findings, o.lang).as_bytes());
        }
        None => {
            let _ = out.write_all(text.as_bytes());
            let _ = err.write_all(lines(findings, o.lang).as_bytes());
        }
    }
    i32::from(findings.iter().any(|f| f.severity == Severity::Error))
}

pub(crate) fn eagle_check_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let o = match parse_options(args) {
        Ok(o) => o,
        Err(error) => {
            let _ = err.write_all(USAGE.as_bytes());
            return fail(err, &error, Lang::En);
        }
    };
    let [path] = o.files.as_slice() else {
        let _ = err.write_all(USAGE.as_bytes());
        return 2;
    };
    let result = load_layer_map(o.layers.as_deref())
        .and_then(|map| read_input(path).and_then(|text| check_eagle(&text, &map)));
    match result {
        Ok(check) => {
            let text = if o.json {
                check.to_json()
            } else {
                check.to_text(o.lang)
            };
            let _ = out.write_all(text.as_bytes());
            i32::from(check.has_errors())
        }
        Err(error) => fail(err, &error, o.lang),
    }
}

pub(crate) fn eagle_convert_command(
    args: &[&str],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let Some((&what, tail)) = args.split_first() else {
        let _ = err.write_all(USAGE.as_bytes());
        return 2;
    };
    let o = match parse_options(tail) {
        Ok(o) => o,
        Err(error) => {
            let _ = err.write_all(USAGE.as_bytes());
            return fail(err, &error, Lang::En);
        }
    };
    if what == "xml" {
        return xml_command(&o, out, err);
    }
    if what == "relink" {
        return relink_command(&o, out, err);
    }
    if what == "cam-run" {
        return cam_run_command(&o, out, err);
    }
    let result = match what {
        "dru-to-rules" => dru_to_rules_command(&o),
        "rules-to-dru" => rules_to_dru_command(&o),
        "cam-to-profile" => cam_command(&o),
        "project" => project_command(&o),
        "design-block" => return design_block_command(&o, out, err),
        "layers" => layers_command(&o),
        "variants" => variants_command(&o),
        other => Err(DeepError::new(
            OPTION_INVALID,
            format!("unknown conversion {other}"),
        )),
    };
    match result {
        Ok((text, findings)) => deliver(&o, &text, &findings, out, err),
        Err(error) => {
            if error.code == OPTION_INVALID {
                let _ = err.write_all(USAGE.as_bytes());
            }
            fail(err, &error, o.lang)
        }
    }
}

/// `eagle-convert xml`: a binary board as XML. With `--out` the new file gets the XML and the
/// report is printed; without it the XML is printed and the report goes to the error output.
fn xml_command(o: &Options, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let read = one_file(o).and_then(|path| {
        let unreadable =
            |e: std::io::Error| DeepError::new(INPUT_UNREADABLE, format!("{path}: {e}"));
        let size = std::fs::metadata(path).map_err(unreadable)?.len();
        if size > MAX_INPUT_BYTES {
            return Err(DeepError::new(
                INPUT_UNREADABLE,
                format!("{path} is {size} bytes, the limit is {MAX_INPUT_BYTES}"),
            ));
        }
        let bytes = std::fs::read(path).map_err(unreadable)?;
        eh3d_phoenix_eaglebin::read_binary_board(&bytes, &Default::default())
            .map_err(|e| DeepError::new(INPUT_UNREADABLE, format!("{path}: {}", e.message(o.lang))))
    });
    let read = match read {
        Ok(read) => read,
        Err(error) => return fail(err, &error, o.lang),
    };
    let report = read.report.to_text(o.lang);
    match &o.out {
        Some(path) => {
            if let Err(error) = write_new(path, &read.xml) {
                return fail(err, &error, o.lang);
            }
            let _ = writeln!(out, "written: {path}");
            let _ = out.write_all(report.as_bytes());
        }
        None => {
            let _ = out.write_all(read.xml.as_bytes());
            let _ = err.write_all(report.as_bytes());
        }
    }
    0
}

type Done = Result<(String, Vec<Finding>), DeepError>;

fn one_file(o: &Options) -> Result<&str, DeepError> {
    match o.files.as_slice() {
        [path] => Ok(path.as_str()),
        _ => Err(bad("give exactly one input file")),
    }
}

fn dru_to_rules_command(o: &Options) -> Done {
    let dru = DruFile::parse(&read_input(one_file(o)?)?)?;
    let converted = dru_to_rules(&dru);
    let name = o.name.clone().unwrap_or_else(|| {
        dru.lines
            .iter()
            .find_map(|l| match l {
                eh3d_phoenix_eagle_deep::dru::DruLine::Description { lang, text }
                    if lang == "en" =>
                {
                    Some(text.clone())
                }
                _ => None,
            })
            .unwrap_or_else(|| "eagle-dru".to_owned())
    });
    Ok((converted.values.to_json(&name), converted.findings))
}

fn rules_to_dru_command(o: &Options) -> Done {
    let text = read_input(one_file(o)?)?;
    let file =
        RuleFile::from_json(&text).map_err(|e| DeepError::new(INPUT_UNREADABLE, e.to_string()))?;
    let base = match &o.base {
        Some(path) => Some(DruFile::parse(&read_input(path)?)?),
        None => None,
    };
    let written = rule_file_to_dru(&file, base.as_ref());
    Ok((written.dru.to_text(), written.findings))
}

fn cam_command(o: &Options) -> Done {
    let job = CamJob::parse(&read_input(one_file(o)?)?)?;
    let map = load_layer_map(o.layers.as_deref())?;
    let name = o.name.clone().unwrap_or_else(|| "from-cam".to_owned());
    let done = cam_to_profile(&job, &name, &map);
    Ok((done.profile_json, done.findings))
}

/// `eagle-convert cam-run`: the files of a job, run on a board, into a new folder.
fn cam_run_command(o: &Options, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let mut run = || -> Result<Vec<Finding>, DeepError> {
        let job_path = one_file(o)?;
        let board_path = o
            .board
            .as_deref()
            .ok_or_else(|| bad("--board needs the board the job is run on"))?;
        let folder = o
            .out
            .as_deref()
            .ok_or_else(|| bad("--out needs a folder that does not exist yet"))?;
        let job = CamJob::parse(&read_input(job_path)?)?;
        let map = load_layer_map(o.layers.as_deref())?;
        let name = o.name.clone().unwrap_or_else(|| "cam-run".to_owned());
        let converted = cam_to_profile(&job, &name, &map);
        let profile = eh3d_phoenix_export::ProfileSet::from_json(&converted.profile_json)
            .and_then(|set| set.get(&name).cloned())
            .map_err(|e| crate::exit::not_done(DeepError::new(OPTION_INVALID, e.to_string())))?;
        let board = crate::export::read_board_file(board_path)
            .map_err(|e| DeepError::new(INPUT_UNREADABLE, e))?;
        let stem = Path::new(board_path)
            .file_stem()
            .map_or_else(|| "board".to_owned(), |s| s.to_string_lossy().into_owned());
        let plan = crate::eagle_cam_run::plan(&board, &job.sections, &map, &stem);
        let files: Vec<eh3d_phoenix_export::camjob::JobFile> =
            plan.files.iter().map(|(_, f)| f.clone()).collect();
        let done = eh3d_phoenix_export::camjob::write_job(&board, &profile, &files)
            .map_err(|e| DeepError::new(OUTPUT_FAILED, format!("{}: {e}", e.code())))?;
        let failed = |path: &Path, e: std::io::Error| {
            DeepError::new(OUTPUT_FAILED, format!("{}: {e}", path.display()))
        };
        std::fs::create_dir(folder).map_err(|e| failed(Path::new(folder), e))?;
        for file in &done.files {
            let path = Path::new(folder).join(&file.name);
            let mut handle = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|e| failed(&path, e))?;
            handle
                .write_all(&file.bytes)
                .map_err(|e| failed(&path, e))?;
            let _ = writeln!(out, "written: {}", path.display());
        }
        for d in &done.diagnostics {
            let _ = writeln!(out, "note: {}", d.message);
        }
        let mut findings = converted.findings;
        findings.extend(plan.findings);
        Ok(findings)
    };
    match run() {
        Ok(findings) => {
            let _ = err.write_all(lines(&findings, o.lang).as_bytes());
            i32::from(findings.iter().any(|f| f.severity == Severity::Error))
        }
        Err(error) => {
            if error.code == OPTION_INVALID {
                let _ = err.write_all(USAGE.as_bytes());
            }
            fail(err, &error, o.lang)
        }
    }
}

/// The proven errors of a board file by code, with the rules of the file or of `--rules`.
fn error_counts(
    text: &str,
    rules: &eh3d_phoenix_rules::RuleValues,
) -> Result<BTreeMap<&'static str, usize>, DeepError> {
    let mut ids = eh3d_phoenix_kicad::sequential_ids()
        .map_err(|e| DeepError::new(NOT_EAGLE_FILE, e.to_string()))?;
    let read = eh3d_phoenix_eagle_board::read_board_with_limits(
        text,
        &mut ids,
        &crate::limits::active().eagle,
    )
    .map_err(|d| DeepError::new(NOT_EAGLE_FILE, d.message))?;
    let report = eh3d_phoenix_rules::check_board(&read.board, rules);
    let mut counts = BTreeMap::new();
    for finding in &report.confirmed {
        if finding.severity == eh3d_phoenix_rules::Severity::Error {
            *counts.entry(finding.code).or_insert(0) += 1;
        }
    }
    Ok(counts)
}

/// `eagle-convert relink`.
fn relink_command(o: &Options, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let run = || -> Result<(String, Vec<Finding>, bool), DeepError> {
        let path = one_file(o)?;
        let master_path = o
            .library
            .as_deref()
            .ok_or_else(|| bad("--library needs the master library (.lbr)"))?;
        let kind = if path.to_ascii_lowercase().ends_with(".sch") {
            RelinkKind::Schematic
        } else {
            RelinkKind::Board
        };
        let text = read_input(path)?;
        let parse_file = |name: &str, text: &str| {
            parse(text, &Limits::default())
                .map_err(|e| DeepError::new(NOT_EAGLE_FILE, format!("{name}: {e}")))
        };
        let mut file = parse_file(path, &text)?;
        let master = parse_file(master_path, &read_input(master_path)?)?;
        let done = relink(&mut file, &master, kind, o.library_name.as_deref());
        let mut findings: Vec<Finding> = done
            .items
            .iter()
            .filter(|i| !i.replaced)
            .map(|i| {
                Finding::new(
                    RELINK_REFUSED,
                    Severity::Warning,
                    Some(&format!("{}/{}", i.library, i.name)),
                    i.detail.clone(),
                )
            })
            .collect();
        let mut report = format!(
            "{} item(s) replaced, {} refused, {} without a master of the same name\n",
            done.replaced(),
            done.refused(),
            done.without_master
        );
        for item in done.items.iter().filter(|i| i.replaced) {
            report.push_str(&format!(
                "replaced {}/{}: {}\n",
                item.library, item.name, item.detail
            ));
        }
        let relinked = write_document(&file);
        let mut verified = true;
        if kind == RelinkKind::Board {
            let rules = match &o.rules {
                Some(rules_path) => {
                    RuleFile::from_json(&read_input(rules_path)?)
                        .map_err(|e| DeepError::new(INPUT_UNREADABLE, e.to_string()))?
                        .values
                }
                None => {
                    RuleValues::from_eagle_board(&text)
                        .map_err(|e| DeepError::new(INPUT_UNREADABLE, e.to_string()))?
                        .0
                }
            };
            let before = error_counts(&text, &rules)?;
            let after = error_counts(&relinked, &rules)?;
            let total = |m: &BTreeMap<&'static str, usize>| m.values().sum::<usize>();
            report.push_str(&format!(
                "rule errors: {} before, {} after\n",
                total(&before),
                total(&after)
            ));
            for (code, count) in &after {
                if *count > before.get(code).copied().unwrap_or(0) {
                    verified = false;
                    findings.push(Finding::new(
                        RELINK_RULES_WORSE,
                        Severity::Error,
                        Some(code),
                        format!(
                            "{count} after, {} before",
                            before.get(code).copied().unwrap_or(0)
                        ),
                    ));
                }
            }
        }
        match (&o.out, verified) {
            (Some(target), true) => {
                write_new(target, &relinked)?;
                report.push_str(&format!("written: {target}\n"));
            }
            (Some(_), false) => report.push_str("nothing was written\n"),
            (None, _) => {}
        }
        Ok((report, findings, verified))
    };
    match run() {
        Ok((report, findings, verified)) => {
            let _ = out.write_all(report.as_bytes());
            let _ = err.write_all(lines(&findings, o.lang).as_bytes());
            if verified {
                0
            } else {
                1
            }
        }
        Err(error) => {
            if error.code == OPTION_INVALID {
                let _ = err.write_all(USAGE.as_bytes());
            }
            fail(err, &error, o.lang)
        }
    }
}

fn project_command(o: &Options) -> Done {
    let epf = Epf::parse(&read_input(one_file(o)?)?)?;
    let findings = epf
        .missing_windows()
        .iter()
        .map(|name| {
            Finding::new(
                PROJECT_INVALID,
                Severity::Warning,
                Some(name),
                "the desktop names a window that has no section",
            )
        })
        .collect();
    Ok((epf.to_text(), findings))
}

/// `eagle-convert design-block`: the report, and with `--out` the ordinary files of each drawing.
fn design_block_command(o: &Options, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let block = one_file(o)
        .and_then(read_input)
        .and_then(|text| DesignBlock::parse(&text));
    let block = match block {
        Ok(block) => block,
        Err(error) => return fail(err, &error, o.lang),
    };
    let _ = out.write_all(block.to_text().as_bytes());
    let Some(base) = &o.out else {
        return 0;
    };
    // everything is made before anything is written, so that a refusal leaves no half set
    let mut files: Vec<(String, String)> = Vec::new();
    for index in 0..block.drawings.len() {
        let suffix = if index == 0 {
            String::new()
        } else {
            format!("_{}", index + 1)
        };
        if let Some(text) = block.schematic_file(index) {
            files.push((format!("{base}{suffix}.sch"), text));
        }
        if let Some(text) = block.board_file(index) {
            files.push((format!("{base}{suffix}.brd"), text));
        }
    }
    if let Some((path, _)) = files.iter().find(|(p, _)| Path::new(p).exists()) {
        let error = DeepError::new(OUTPUT_FAILED, format!("{path} exists"));
        return fail(err, &error, o.lang);
    }
    for (path, text) in &files {
        if let Err(error) = write_new(path, text) {
            return fail(err, &error, o.lang);
        }
        let _ = writeln!(out, "written: {path}");
    }
    0
}

fn layers_command(o: &Options) -> Done {
    let map = load_layer_map(o.layers.as_deref())?;
    let mut text = String::new();
    match o.files.as_slice() {
        [] => {
            for (number, name, role) in standard_table() {
                text.push_str(&format!("{number}\t{name}\t{}\n", role.token()));
            }
            Ok((text, Vec::new()))
        }
        [path] => {
            let source = read_input(path)?;
            let root = parse(&source, &Limits::default())
                .map_err(|e| DeepError::new(NOT_EAGLE_FILE, format!("{path}: {e}")))?;
            let read = read_layers(&root, &map);
            for layer in &read.layers {
                text.push_str(&format!(
                    "{}\t{}\t{}\n",
                    layer.number,
                    layer.name,
                    layer.role.token()
                ));
            }
            Ok((text, read.findings))
        }
        _ => Err(bad("give at most one input file")),
    }
}

fn variants_command(o: &Options) -> Done {
    let path = one_file(o)?;
    let source = read_input(path)?;
    let root = parse(&source, &Limits::default())
        .map_err(|e| DeepError::new(NOT_EAGLE_FILE, format!("{path}: {e}")))?;
    let set = read_variants(&root);
    let mut text = format!(
        "variants: {}\n",
        if set.defs.is_empty() {
            "none".to_owned()
        } else {
            set.names().join(", ")
        }
    );
    if let Some(current) = set.current() {
        text.push_str(&format!("current: {current}\n"));
    }
    text.push_str(&format!("parts: {}\n", set.parts.len()));
    let with_attributes = set
        .parts
        .iter()
        .filter(|p| !p.attributes.is_empty())
        .count();
    text.push_str(&format!("parts with attributes: {with_attributes}\n"));
    let mut findings = set.check();
    if let Some(name) = &o.variant {
        let view = set.view(name)?;
        text.push_str(&format!("variant {name}:\n"));
        for (refdes, part) in &view.parts {
            let base = set
                .parts
                .iter()
                .find(|p| p.name() == refdes)
                .map_or("", |p| p.value());
            if !part.populated {
                text.push_str(&format!("  {refdes}\tnot fitted\n"));
            } else if part.value != base {
                text.push_str(&format!("  {refdes}\tvalue {} (was {base})\n", part.value));
            }
        }
    }
    findings.sort_by_key(|f| f.severity);
    Ok((text, findings))
}
