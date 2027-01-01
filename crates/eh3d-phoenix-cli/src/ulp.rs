// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/ulp.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `ulp`: the reader, the compatibility report and the evaluator of the user programs
//! of the reference tool. `phoenix ulp check` reads programs and lists what is wrong with their
//! shape; `phoenix ulp report` says what they use and what the list of allowed names covers;
//! `phoenix ulp run` runs one program (pure computation and read-only walks over a board and a
//! schematic) and prints what it prints. `run` writes only inside the folder it is given; the others write nothing, and only `run` runs a
//! program.
//!
//! Exit codes of `check`: 0 every program was read without a problem, 1 some program has a
//! problem, 1 too when the a file could not be used, 2 wrong use. Exit codes of `report`: 0 every
//! program is covered, 1 some program is partly or not covered, 2 as above. Exit codes of `run`: 0
//! the program ran and, when `--expect` is given, its output is the expected one; 1 the
//! verification did not pass (the output differs, or the program ended with `exit` and a number
//! other than zero) or the program could not be run (an unreadable file, problems of reading, an
//! error of the run or a limit); 2 wrong use.

use std::io::{Read, Write};
use std::path::Path;

use eh3d_phoenix_board::Board;
use eh3d_phoenix_rules::Lang;
use eh3d_phoenix_script::{parse_script, run_board, RunContext, ScriptSettings};
use eh3d_phoenix_ulp::codes::{INPUT_UNREADABLE, OPTION_INVALID, RUN_OUTPUT_DIFFERS};
use eh3d_phoenix_ulp::{
    analyse, parse, read_text_limited, report_json, report_text, run_source_with, Diag, RunEnv,
    Support, UlpSettings, Verdict, World,
};
use serde_json::json;

use crate::check::id_source;
use crate::design::{footprint_names, load_board, load_schematic};
use crate::ulp_design;
use crate::ulp_sandbox;

/// The settings file that is read when `--config` is not given and the file exists.
const DEFAULT_CONFIG: &str = "config/ulp.cfg";

/// The most programs one command reads.
const MAX_FILES: usize = 10_000;

pub(crate) const USAGE: &str =
    "phoenix ulp check|report [--config FILE] [--support FILE] [--json] [--lang CODE] <program>...
phoenix ulp run [--config FILE] [--board FILE] [--schematic FILE] [--expect FILE] [--lang CODE]
                [--dir FOLDER] [--time SECONDS] [--sandbox] [--sandbox-log FILE]
                [--design-out FILE [--undo-out FILE]] <program> [-- ARGUMENT...]
phoenix ulp undo --board FILE --undo FILE --design-out FILE [--lang CODE]

  ulp check     read the programs and list what is wrong with their shape, with the line and
                the column and the codes PHOENIX-ULP-<NNN>: texts and comments that are not
                closed, numbers that are not valid, a mark that is missing, blocks nested too
                deep; exit code 1 when a program has a problem
  ulp report    what each program uses (directives, kinds of statement, types, functions,
                members and named values) and what the list of allowed names says about each,
                with a verdict: covered, partly covered or not covered; exit code 1 unless every
                program is covered. The report runs nothing: the verdict says what the list
                would let through
  ulp run       run one program with the evaluator: pure computation (numbers, texts, arrays,
                functions of the program) and read-only walks over the design (board(B),
                B.elements(E), ...), within the limits of steps, memory, nesting and output of
                the settings; what the program prints goes to the standard output, the same
                bytes for the same program and design. It starts no program and changes
                nothing in the design. Files: only inside the folder of --dir (or of file_dir in the
                settings), with relative names; `output` writes there, `fileread`, `fileglob`,
                `filesize` and `filetime` read there, and without a folder none is opened. The
                arguments after `--` are argv[1...] (argc counts the program); --time fixes the
                clock of time() so the output is the same every time. Dialogs are answered as
                accepted, without a window. The design is given with --board (a .json of the model, an
                EAGLE .brd or a KiCad .kicad_pcb) and --schematic. --expect FILE compares the
                output with a file (line ends normalised). Exit code 0 ran and, with --expect,
                the output is the expected one; 1 the verification did not pass (other output,
                or exit with a number other than 0) or it could not be run; 2 wrong use
  --sandbox     run in a child process with an empty environment and a private folder (the files
                of --dir are copied in, and the files that are new or changed are copied back
                after a run that ends, passed or not), stopped when it goes over
                sandbox_wall_ms or the output limit; not an operating system boundary (run only)
  --sandbox-log FILE  one line of JSON for each sandboxed run, appended to FILE (run only)
  --dir FOLDER the one folder where a run may read and write files (run only)
  --design-out FILE  a program that ends with exit(\"<commands>\") asks for a change of the design;
                that is refused unless the settings say allow_design_changes = 1 (off by default).
                Then the commands (the script language of `phoenix script`) are applied to a copy
                of the --board as one step, all or nothing, with an undo that is checked to give the
                board back byte for byte, and the result is written to FILE, which must not exist;
                the board that was read is never written. Without --design-out nothing is applied
                and the request is only reported. The commands may delete, draw and wire; with
                max_design_changes above 0 (0, no limit, by default) a step that changes more
                objects than that is refused. A silkscreen text is chosen by the point where it
                starts (MOVE (x y) (x y), CHANGE TEXT 'new' (x y), CHANGE SIZE h (x y)). Not with
                --sandbox (run; for undo, the file of the board as it was before)
  --undo-out FILE  also write the record that takes the step back; FILE must not exist (run only)
  ulp undo      take a step back: --board is the file that --design-out wrote, --undo its
                record; the board must be exactly the one the step left, and the board of before
                is written to --design-out. It runs no program
  --undo FILE   the record that --undo-out wrote (undo only)
  --time N      the clock of a run, in seconds since 1970 UTC (run only)
  --config      the limits of the reader and of the run (default: config/ulp.cfg when it exists)
  --support     the list of allowed names (default: the list that ships with the program,
                config/ulp_support.cfg)
  --json        print the result as JSON, the same every time
  --lang CODE   the words in en, es, de, fr, it, ja, zh or pt
  A prototype; `check` and `report` write nothing, `run` writes only with --dir, --design-out,
  --undo-out and --sandbox-log.
";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Check,
    Report,
    Run,
    /// Takes back the design step of a run; no program is read.
    Undo,
    /// The child process of `run --sandbox`: the program and the settings come on the standard
    /// input. Not in the usage text: nobody types it.
    Child,
}

struct Options {
    sandbox: bool,
    sandbox_log: Option<String>,
    design_out: Option<String>,
    undo_out: Option<String>,
    undo: Option<String>,
    mode: Mode,
    json: bool,
    lang: Lang,
    config: Option<String>,
    support: Option<String>,
    board: Option<String>,
    schematic: Option<String>,
    expect: Option<String>,
    dir: Option<String>,
    time: Option<i64>,
    args: Vec<String>,
    files: Vec<String>,
}

fn parse_options(args: &[&str]) -> Result<Options, Diag> {
    let bad = |what: &str| Diag::new(OPTION_INVALID, what.to_owned());
    let mut iter = args.iter();
    let mode = match iter.next() {
        Some(&"check") => Mode::Check,
        Some(&"report") => Mode::Report,
        Some(&"run") => Mode::Run,
        Some(&"undo") => Mode::Undo,
        Some(&"sandbox-child") => Mode::Child,
        _ => return Err(bad("the first word is `check`, `report`, `run` or `undo`")),
    };
    let runlike = matches!(mode, Mode::Run | Mode::Child);
    let mut options = Options {
        sandbox: false,
        sandbox_log: None,
        design_out: None,
        undo_out: None,
        undo: None,
        mode,
        json: false,
        lang: Lang::En,
        config: None,
        support: None,
        board: None,
        schematic: None,
        expect: None,
        dir: None,
        time: None,
        args: Vec::new(),
        files: Vec::new(),
    };
    while let Some(arg) = iter.next() {
        let mut value = |what: &str| -> Result<String, Diag> {
            iter.next()
                .map(|v| (*v).to_owned())
                .ok_or_else(|| bad(what))
        };
        match *arg {
            "--json" => options.json = true,
            "--lang" => {
                let tag = value("--lang needs a language code")?;
                options.lang = Lang::from_tag(&tag).ok_or_else(|| bad("unknown language code"))?;
            }
            "--config" => options.config = Some(value("--config needs a file")?),
            "--support" => options.support = Some(value("--support needs a file")?),
            "--sandbox" if mode == Mode::Run => options.sandbox = true,
            "--sandbox-log" if mode == Mode::Run => {
                options.sandbox_log = Some(value("--sandbox-log needs a file")?);
            }
            "--design-out" if matches!(mode, Mode::Run | Mode::Undo) => {
                options.design_out = Some(value("--design-out needs a file")?);
            }
            "--undo-out" if mode == Mode::Run => {
                options.undo_out = Some(value("--undo-out needs a file")?);
            }
            "--undo" if mode == Mode::Undo => {
                options.undo = Some(value("--undo needs a file")?);
            }
            "--board" if runlike || mode == Mode::Undo => {
                options.board = Some(value("--board needs a file")?);
            }
            "--schematic" if runlike => {
                options.schematic = Some(value("--schematic needs a file")?);
            }
            "--dir" if runlike => {
                options.dir = Some(value("--dir needs a folder")?);
            }
            "--time" if runlike => {
                options.time = Some(
                    value("--time needs a number of seconds")?
                        .parse::<i64>()
                        .map_err(|_| bad("--time needs a whole number of seconds"))?,
                );
            }
            "--" if runlike => {
                options.args = iter.by_ref().map(|a| (*a).to_owned()).collect();
            }
            "--expect" if runlike => {
                options.expect = Some(value("--expect needs a file")?);
            }
            other if other.starts_with("--") => {
                return Err(Diag::new(OPTION_INVALID, format!("unknown option {other}")))
            }
            other => options.files.push(other.to_owned()),
        }
    }
    if mode == Mode::Undo {
        if options.files.is_empty()
            && options.board.is_some()
            && options.undo.is_some()
            && options.design_out.is_some()
        {
            return Ok(options);
        }
        return Err(bad(
            "`undo` takes --board, --undo and --design-out, and no program",
        ));
    }
    if options.undo_out.is_some() && options.design_out.is_none() {
        return Err(bad("--undo-out needs --design-out"));
    }
    if options.files.is_empty() {
        return Err(bad("give at least one program"));
    }
    if runlike && options.files.len() != 1 {
        return Err(bad("`run` takes one program"));
    }
    // the child of the sandbox reads the list that ships with the program, not the one given
    if options.sandbox && options.support.is_some() {
        return Err(bad("--support cannot be used with --sandbox"));
    }
    if options.design_out.is_some() && (options.board.is_none() || options.sandbox) {
        return Err(bad(
            "--design-out needs --board and cannot be used with --sandbox",
        ));
    }
    if options.files.len() > MAX_FILES {
        return Err(bad("too many programs for one command"));
    }
    Ok(options)
}

fn load_settings(path: Option<&str>) -> Result<UlpSettings, Diag> {
    let path = path.or_else(|| {
        Path::new(DEFAULT_CONFIG)
            .is_file()
            .then_some(DEFAULT_CONFIG)
    });
    match path {
        None => Ok(UlpSettings::default()),
        Some(path) => {
            let text = crate::bounded::read_config_text(path)
                .map_err(|e| Diag::new(INPUT_UNREADABLE, format!("{path}: {e}")))?;
            UlpSettings::parse(&text)
        }
    }
}

fn load_support(path: Option<&str>) -> Result<Support, Diag> {
    match path {
        None => Ok(Support::shipped()),
        Some(path) => {
            let text = crate::bounded::read_config_text(path)
                .map_err(|e| Diag::new(INPUT_UNREADABLE, format!("{path}: {e}")))?;
            Support::parse(&text).map_err(|mut d| {
                d.detail = format!("{path}: {}", d.detail);
                d
            })
        }
    }
}

fn fail(err: &mut dyn Write, error: &Diag, lang: Lang) -> i32 {
    let _ = writeln!(err, "error: {}", error.message(lang));
    crate::exit::of_code(error.code)
}

/// One program read by `check`: the lines of text and the JSON, and whether it is clean.
fn check_one(
    path: &str,
    source: &str,
    settings: &UlpSettings,
    lang: Lang,
) -> (String, serde_json::Value, bool) {
    let diag_json = |d: &Diag| {
        json!({
            "code": d.code,
            "line": d.line,
            "col": d.col,
            "detail": d.detail,
        })
    };
    match parse(source, settings) {
        Ok(parsed) => {
            let p = &parsed.program;
            let clean = parsed.problems.total() == 0;
            let mut text = format!(
                "{path}: {} statements, {} functions, {} directives, {} problems\n",
                p.statement_count(),
                p.functions.len(),
                p.directives.len(),
                parsed.problems.total()
            );
            for d in &parsed.problems.list {
                text.push_str(&format!("  {}\n", d.message(lang)));
            }
            if parsed.problems.dropped > 0 {
                text.push_str(&format!(
                    "  {} (+{})\n",
                    Diag::new(eh3d_phoenix_ulp::codes::LIST_CUT, "").message(lang),
                    parsed.problems.dropped
                ));
            }
            let value = json!({
                "program": path,
                "statements": p.statement_count(),
                "functions": p.functions.len(),
                "directives": p.directives.len(),
                "problems": parsed.problems.list.iter().map(diag_json).collect::<Vec<_>>(),
                "problems_dropped": parsed.problems.dropped,
                "stopped": serde_json::Value::Null,
            });
            (text, value, clean)
        }
        Err(stopped) => {
            let text = format!("{path}: {}\n", stopped.message(lang));
            let value = json!({
                "program": path,
                "problems": [],
                "problems_dropped": 0,
                "stopped": diag_json(&stopped),
            });
            (text, value, false)
        }
    }
}

fn run(options: &Options, out: &mut dyn Write) -> Result<i32, Diag> {
    let settings = load_settings(options.config.as_deref())?;
    let support = load_support(options.support.as_deref())?;
    let mut sources = Vec::new();
    for path in &options.files {
        let source = read_text_limited(Path::new(path), settings.max_source_bytes)?;
        sources.push((path.as_str(), source));
    }
    let mut all_good = true;
    let mut text = String::new();
    let mut values = Vec::new();
    for (path, source) in &sources {
        match options.mode {
            Mode::Check => {
                let (t, v, clean) = check_one(path, source, &settings, options.lang);
                all_good &= clean;
                text.push_str(&t);
                values.push(v);
            }
            Mode::Run | Mode::Child | Mode::Undo => {}
            Mode::Report => {
                let report = analyse(path, source, &settings, &support);
                all_good &= report.verdict == Verdict::Covered;
                if options.json {
                    values.push(serde_json::from_str(&report_json(&report)).unwrap_or_default());
                } else {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(&report_text(&report, options.lang));
                }
            }
        }
    }
    if options.json {
        let format = match options.mode {
            Mode::Check => "phoenix-ulp-check/1",
            Mode::Report | Mode::Run | Mode::Child | Mode::Undo => "phoenix-ulp-reports/1",
        };
        let value = json!({ "format": format, "programs": values });
        text = serde_json::to_string_pretty(&value).unwrap_or_default();
        text.push('\n');
    }
    let _ = out.write_all(text.as_bytes());
    Ok(i32::from(!all_good))
}

/// The text of a file that holds the expected output, at most `max` bytes, with the line ends
/// normalised to `\n`.
fn read_expected(path: &str, max: usize) -> Result<String, Diag> {
    let unreadable = |e: std::io::Error| Diag::new(INPUT_UNREADABLE, format!("{path}: {e}"));
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(unreadable)?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    Ok(String::from_utf8_lossy(&bytes).replace("\r\n", "\n"))
}

/// The place of the first difference between two texts, as a byte offset.
fn first_difference(a: &str, b: &str) -> usize {
    a.bytes()
        .zip(b.bytes())
        .position(|(x, y)| x != y)
        .unwrap_or_else(|| a.len().min(b.len()))
}

/// `phoenix ulp run --sandbox`: the program runs in a child process (see `ulp_sandbox`). The exit
/// code is 0 when the child ran and 1 when its verification did not pass; a stop by the sandbox
/// (time, output, folder, child) is 1 too, as every run that cannot be completed.
fn run_in_sandbox(
    options: &Options,
    settings: &UlpSettings,
    source: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let user_dir = options.dir.as_deref().or(Some(settings.file_dir.as_str()));
    let log = options
        .sandbox_log
        .as_deref()
        .or(Some(settings.sandbox_log.as_str()));
    let request = ulp_sandbox::Request {
        settings,
        source,
        program: &options.files[0],
        board: options.board.as_deref(),
        schematic: options.schematic.as_deref(),
        expect: options.expect.as_deref(),
        user_dir,
        time: options.time,
        args: &options.args,
        lang_tag: options.lang.tag(),
        log,
    };
    match ulp_sandbox::run_sandboxed(&request) {
        Ok(finished) => {
            let _ = out.write_all(&finished.stdout);
            let _ = err.write_all(finished.stderr.as_bytes());
            // 2 is the word of the child for a verification that did not pass
            if finished.code == 2 {
                1
            } else {
                finished.code
            }
        }
        Err(d) => {
            let _ = writeln!(err, "error: {}", d.message(options.lang));
            1
        }
    }
}

/// The exit code of a run whose program or expected output did not pass. The child of the sandbox
/// says 2 to its parent, which copies the files of a run that ended and answers 1.
fn not_passed(options: &Options) -> i32 {
    if options.mode == Mode::Child {
        2
    } else {
        1
    }
}

/// The change of the design that a program asked for with `exit("<commands>")`, which the settings
/// allowed: applied to a copy of the board as one step, all or nothing, with the undo checked, and
/// written to a new file. Without `--design-out` it is only reported. Returns 0 when it went well.
fn design_step(
    options: &Options,
    board: Option<&Board>,
    script: &str,
    max_changes: usize,
    err: &mut dyn Write,
) -> i32 {
    let lang = options.lang;
    let Some(target) = options.design_out.as_deref() else {
        let _ = writeln!(
            err,
            "note: the program asked for a change of the design ({} bytes of commands); nothing was changed (give --design-out FILE to apply it to a copy)",
            script.len()
        );
        return 0;
    };
    let refuse = |err: &mut dyn Write, what: &str| {
        let _ = writeln!(err, "error: the design was not changed: {what}");
        1
    };
    let Some(board) = board else {
        return refuse(err, "there is no board");
    };
    if eh3d_phoenix_model::output_path_problem(target).is_some() {
        return refuse(err, "the path of --design-out is refused");
    }
    if Path::new(target).exists() {
        return refuse(err, &format!("{target}: the file exists"));
    }
    // no folder is given to the run, so no command of the program can open or write a file
    let settings = ScriptSettings {
        pick_texts: true,
        ..ScriptSettings::default()
    };
    let parsed = parse_script(script, &settings);
    if let Some(first) = parsed.issues.first() {
        return refuse(err, &first.message(lang));
    }
    let run = run_board(board, &parsed, &RunContext::new(&settings));
    if !run.ok {
        let why = run.diagnostics.first().map_or_else(
            || "the commands did not end well".to_owned(),
            |d| d.message(lang),
        );
        return refuse(err, &why);
    }
    let (Some(result), Some(undo)) = (run.board.as_ref(), run.undo.as_ref()) else {
        return refuse(err, "the commands cannot be undone");
    };
    // the undo is tried before anything is written: it must give the original board back
    let mut back = result.clone();
    let original = board.to_bytes().ok();
    if back.apply(undo).is_err() || original.is_none() || back.to_bytes().ok() != original {
        return refuse(
            err,
            "the undo does not give the board back, so nothing is written",
        );
    }
    let changed = match ulp_design::changed_objects(board, result) {
        Ok(changed) => changed,
        Err(why) => return refuse(err, &why),
    };
    if max_changes != 0 && changed > max_changes {
        return refuse(
            err,
            &format!(
                "{changed} objects would change, more than max_design_changes = {max_changes}"
            ),
        );
    }
    let Ok(bytes) = result.to_bytes() else {
        return refuse(err, "the result cannot be written");
    };
    // the record goes first: a changed board is never left without the record that was asked for
    if let Some(record_path) = options.undo_out.as_deref() {
        let written = ulp_design::record(board, result, undo)
            .and_then(|text| ulp_design::write_new(record_path, text.as_bytes()));
        if let Err(why) = written {
            return refuse(err, &why);
        }
    }
    if let Err(why) = ulp_design::write_new(target, &bytes) {
        if let Some(record_path) = options.undo_out.as_deref() {
            // the file that was just made by this run
            let _ = std::fs::remove_file(record_path);
        }
        return refuse(err, &why);
    }
    let _ = writeln!(
        err,
        "design changed on a copy: {} commands carried out, {} operations, {changed} objects changed, the undo was checked; written: {target}",
        run.executed, run.operations
    );
    0
}

/// `phoenix ulp undo`: the board a design step left and its record give the board of before,
/// written to a new file. Exit code 0 done, 1 refused; nothing that exists is written.
fn run_undo(options: &Options, err: &mut dyn Write) -> i32 {
    let done = || -> Result<String, String> {
        let (Some(board), Some(record), Some(target)) = (
            options.board.as_deref(),
            options.undo.as_deref(),
            options.design_out.as_deref(),
        ) else {
            return Err("`undo` takes --board, --undo and --design-out".to_owned());
        };
        let mut new_id = id_source()?;
        let changed = load_board(board, &mut new_id)?;
        let back = ulp_design::take_back(&changed, record)?;
        let bytes = back
            .to_bytes()
            .map_err(|e| format!("the board cannot be written: {e}"))?;
        ulp_design::write_new(target, &bytes)?;
        Ok(target.to_owned())
    };
    match done() {
        Ok(target) => {
            let _ = writeln!(err, "design taken back; written: {target}");
            0
        }
        Err(why) => {
            let _ = writeln!(err, "error: the design was not changed: {why}");
            1
        }
    }
}

/// `phoenix ulp run`: exit code 0 ran (and the output is the expected one), 1 the verification did
/// not pass or it could not be run, 2 the command line is wrong.
fn run_program(options: &Options, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let lang = options.lang;
    let stop = |err: &mut dyn Write, d: &Diag| {
        let _ = writeln!(err, "error: {}", d.message(lang));
        1
    };
    let support = match load_support(options.support.as_deref()) {
        Ok(s) => s,
        Err(d) => return stop(err, &d),
    };
    let path = &options.files[0];
    let (settings, source) = if options.mode == Mode::Child {
        // the child gets the settings and the program from the parent and opens no file for them
        let framed =
            ulp_sandbox::read_frame(std::io::stdin(), UlpSettings::default().max_source_bytes)
                .and_then(|(text, source)| {
                    UlpSettings::parse(&text)
                        .map(|s| (s, source))
                        .map_err(|mut d| {
                            d.detail = format!("the settings of the parent: {}", d.detail);
                            d
                        })
                });
        match framed {
            Ok(pair) => pair,
            Err(d) => return stop(err, &d),
        }
    } else {
        let settings = match load_settings(options.config.as_deref()) {
            Ok(s) => s,
            Err(d) => return stop(err, &d),
        };
        match read_text_limited(Path::new(path), settings.max_source_bytes) {
            Ok(text) => (settings, text),
            Err(d) => return stop(err, &d),
        }
    };
    if options.sandbox {
        return run_in_sandbox(options, &settings, &source, out, err);
    }
    if options.mode == Mode::Child && settings.sandbox_os_limits == 1 {
        // on Linux and macOS the child puts the limits on itself before it runs anything; where
        // it cannot, it stops (the parent also refuses such a system before it starts the child)
        let limits = eh3d_phoenix_jail::Limits {
            memory_bytes: settings.sandbox_os_memory_bytes as u64,
            max_file_bytes: settings.sandbox_os_max_file_bytes as u64,
            max_open_files: settings.sandbox_os_max_open_files as u64,
            cpu_seconds: settings.sandbox_os_cpu_seconds as u64,
        };
        if let Err(e) = eh3d_phoenix_jail::enter_with(&limits) {
            let d = Diag::new(
                eh3d_phoenix_ulp::codes::SANDBOX_CHILD,
                format!("the limits of the system could not be set: {e}"),
            );
            return stop(err, &d);
        }
    }
    let unreadable = |message: String| Diag::new(INPUT_UNREADABLE, message);
    let mut new_id = match id_source() {
        Ok(source) => source,
        Err(message) => return stop(err, &unreadable(message)),
    };
    let board = match options.board.as_deref().map(|p| load_board(p, &mut new_id)) {
        None => None,
        Some(Ok(board)) => Some(board),
        Some(Err(message)) => return stop(err, &unreadable(message)),
    };
    let schematic = match options
        .schematic
        .as_deref()
        .map(|p| load_schematic(p, &footprint_names(board.as_ref()), &mut new_id))
    {
        None => None,
        Some(Ok(schematic)) => Some(schematic),
        Some(Err(message)) => return stop(err, &unreadable(message)),
    };
    let world = World {
        board: board.as_ref(),
        schematic: schematic.as_ref(),
        grid_unit: i64::try_from(settings.grid_unit).unwrap_or(1),
        grid_nm: i64::try_from(settings.grid_distance_nm).unwrap_or(1_000_000),
    };
    let mut settings = settings;
    if let Some(dir) = &options.dir {
        settings.file_dir = dir.clone();
    }
    let mut argv = vec![path.clone()];
    argv.extend(options.args.iter().cloned());
    let env = RunEnv {
        argv,
        now: options.time,
    };
    let outcome = match run_source_with(&source, &settings, &support, world, &env) {
        Ok(outcome) => outcome,
        Err(d) => return stop(err, &d),
    };
    let _ = out.write_all(outcome.output.as_bytes());
    for name in &outcome.unwritten {
        let _ = writeln!(err, "error: the file {name} could not be written");
    }
    // a program that asks `fileerror()` deals with the failure itself
    if !outcome.unwritten.is_empty() && !outcome.saw_file_error {
        return not_passed(options);
    }
    if let Some(script) = outcome.script.as_deref() {
        let code = design_step(
            options,
            board.as_ref(),
            script,
            settings.max_design_changes,
            err,
        );
        if code != 0 {
            return code;
        }
    }
    if outcome.exit_code != 0 {
        let _ = writeln!(err, "exit code {}", outcome.exit_code);
        return not_passed(options);
    }
    if let Some(expected_path) = &options.expect {
        let expected = match read_expected(expected_path, settings.max_output_bytes) {
            Ok(text) => text,
            Err(d) => return stop(err, &d),
        };
        if expected != outcome.output {
            let d = Diag::new(
                RUN_OUTPUT_DIFFERS,
                format!(
                    "first difference at byte {}",
                    first_difference(&expected, &outcome.output)
                ),
            );
            let _ = writeln!(err, "error: {}", d.message(lang));
            return not_passed(options);
        }
    }
    0
}

pub(crate) fn ulp_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    if args.is_empty() {
        let _ = err.write_all(USAGE.as_bytes());
        return 2;
    }
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(error) => {
            let _ = err.write_all(USAGE.as_bytes());
            let code = fail(err, &error, Lang::En);
            // the child of the sandbox keeps 2 for a verification that did not pass
            return if matches!(args.first(), Some(&"sandbox-child")) {
                1
            } else {
                code
            };
        }
    };
    if options.mode == Mode::Undo {
        return run_undo(&options, err);
    }
    if matches!(options.mode, Mode::Run | Mode::Child) {
        return run_program(&options, out, err);
    }
    match run(&options, out) {
        Ok(code) => code,
        Err(error) => fail(err, &error, options.lang),
    }
}
