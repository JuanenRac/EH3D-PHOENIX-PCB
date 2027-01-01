// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/corpus.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `corpus`: run the own corpus of small hand-written pieces against the real readers
//! and writers, list it, or check that it is consistent.
//!
//! Exit codes: 0 every piece is as its expectation says (a refusal that was expected counts as
//! right), 1 a piece differs or failed, or the corpus is not consistent, 1 too when the folder
//! could not be used, 2 wrong use. The command starts no other program and writes nothing unless
//! `--out` names a new file; an existing file is never replaced.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use eh3d_phoenix_corpus::suite::codes::{OPTION_INVALID, OUTPUT_FAILED, SETTINGS_INVALID};
use eh3d_phoenix_corpus::suite::{self, CorpusSettings, SuiteError};
use eh3d_phoenix_rules::Lang;

pub(crate) const USAGE: &str = "\
phoenix corpus run   [--dir FOLDER] [--filter TEXT] [--properties] [--settings FILE] [--limits FILE] [--out FILE] [--json] [--lang CODE]
phoenix corpus list  [--dir FOLDER] [--filter TEXT] [--settings FILE]
phoenix corpus check [--dir FOLDER] [--settings FILE] [--lang CODE]
phoenix corpus reduce --input FILE --out FILE [--max-runs N] [--lang CODE] -- COMMAND... {}...

  run           read every piece of the own corpus (boards, schematics and libraries of EAGLE and
                KiCad, Gerber and Excellon files, the board as JSON, the files of the autorouter,
                SPICE netlists) with the real readers and writers and compare with the expectation
                of the piece; the round trips between formats are pieces too. With --properties
                it also tries the properties (undo, rejected changes, idempotent writing, the
                rule check after a round trip) on boards made from seeds. Each piece is ok, a
                difference, an expected error (a file that must be refused and is) or failed
  list          one line per piece: id, kind, outcome and title
  check         the corpus without running it: expectations that are not valid, ids used twice,
                data files that are missing or that no expectation names
  reduce        from a file on which a command fails, write a smaller file on which it fails in the
                same way (the same exit code and the same diagnostic codes), with the quoted texts
                replaced by neutral ones and the numbers cut to their integer part where the failure
                does not need them. COMMAND is a command of this program with {} where the file
                goes, for example `-- check {}`. The command runs on candidate files in a private
                temporary folder that is removed at the end; the report has counts only, and the
                file written is to be read before it is given to anyone. Exit 1 when the command
                does not fail on the input
  --input       the file to reduce (not larger than 16 MiB)
  --max-runs    the most runs of the command after the first (default 400)
  --dir         the folder of the corpus (default tests/corpus)
  --filter      only the pieces whose id or kind contains the text
  --settings    a settings file (config/corpus.cfg) with the limits and the number of seeds
  --limits      the limits of the EAGLE readers and of the checks of a board (config/eagle_board.cfg
                and config/board.cfg) and the cut of the arcs (config/outline_arcs.cfg), as for
                every command; without it the defaults are used
  --out         write the JSON report to a new file (an existing file is never replaced)
  --lang CODE   the words and messages in en, es, de, fr, it, ja, zh or pt
";

struct Options {
    json: bool,
    properties: bool,
    lang: Lang,
    dir: String,
    filter: Option<String>,
    settings: Option<String>,
    out: Option<String>,
}

fn parse_options(args: &[&str]) -> Result<Options, SuiteError> {
    let mut options = Options {
        json: false,
        properties: false,
        lang: Lang::En,
        dir: "tests/corpus".to_owned(),
        filter: None,
        settings: None,
        out: None,
    };
    let bad = |what: &str| SuiteError::new(OPTION_INVALID, what.to_owned());
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |what: &str| -> Result<String, SuiteError> {
            iter.next()
                .map(|v| (*v).to_owned())
                .ok_or_else(|| bad(what))
        };
        match *arg {
            "--json" => options.json = true,
            "--properties" => options.properties = true,
            "--lang" => {
                let tag = value("--lang needs a language code")?;
                options.lang = Lang::from_tag(&tag).ok_or_else(|| bad("unknown language code"))?;
            }
            "--dir" => options.dir = value("--dir needs a folder")?,
            "--filter" => options.filter = Some(value("--filter needs a text")?),
            "--settings" => options.settings = Some(value("--settings needs a file")?),
            "--out" => options.out = Some(value("--out needs a file")?),
            other => {
                return Err(SuiteError::new(
                    OPTION_INVALID,
                    format!("unknown option or argument {other}"),
                ))
            }
        }
    }
    Ok(options)
}

fn settings_of(options: &Options) -> Result<CorpusSettings, SuiteError> {
    let settings = match &options.settings {
        None => CorpusSettings::default(),
        Some(path) => {
            let text = crate::bounded::read_config_text(path)
                .map_err(|e| SuiteError::new(SETTINGS_INVALID, format!("{path}: {e}")))?;
            CorpusSettings::parse(&text)?
        }
    };
    // the limits of `--limits` (the defaults without it) go to the readers and the checks
    let limits = crate::limits::active();
    Ok(CorpusSettings {
        board_limits: limits.board,
        eagle_limits: limits.eagle,
        ..settings
    })
}

/// Writes a new file. An existing file is never replaced.
fn write_new(path: &str, bytes: &[u8]) -> Result<(), SuiteError> {
    let failed = |e: std::io::Error| SuiteError::new(OUTPUT_FAILED, format!("{path}: {e}"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(failed)?;
    file.write_all(bytes).map_err(failed)
}

fn run(options: &Options, out: &mut dyn Write) -> Result<i32, SuiteError> {
    let settings = settings_of(options)?;
    let corpus = suite::load(Path::new(&options.dir), &settings)?;
    let report = suite::run::run(
        &corpus,
        &settings,
        options.filter.as_deref(),
        options.properties,
    );
    if let Some(path) = &options.out {
        write_new(path, report.to_json().as_bytes())?;
    }
    let text = if options.json {
        report.to_json()
    } else {
        let mut text = report.to_text(options.lang);
        if let Some(path) = &options.out {
            text.push_str(&format!("written: {path}\n"));
        }
        text
    };
    let _ = out.write_all(text.as_bytes());
    // a run that looked at no piece has proved nothing
    let nothing = suite::run::matches_nothing(&corpus, options.filter.as_deref());
    if nothing && !options.json {
        let _ = out.write_all(b"no piece matches the filter\n");
    }
    Ok(i32::from(report.has_problems() || nothing))
}

fn list(options: &Options, out: &mut dyn Write) -> Result<i32, SuiteError> {
    let settings = settings_of(options)?;
    let corpus = suite::load(Path::new(&options.dir), &settings)?;
    let _ = out.write_all(suite::list(&corpus, options.filter.as_deref()).as_bytes());
    Ok(0)
}

fn check(options: &Options, out: &mut dyn Write) -> Result<i32, SuiteError> {
    let settings = settings_of(options)?;
    let corpus = suite::load(Path::new(&options.dir), &settings)?;
    let problems = suite::check(&corpus);
    let mut text = String::new();
    for p in &problems {
        text.push_str(&format!("{}\n", p.message(options.lang)));
    }
    text.push_str(&format!(
        "corpus: {} pieces, {} data files, {} problems\n",
        corpus.entries.len() + corpus.problems.len(),
        corpus.data_files.len(),
        problems.len()
    ));
    let _ = out.write_all(text.as_bytes());
    Ok(i32::from(!problems.is_empty()))
}

/// The largest file that `reduce` takes, in bytes.
const MAX_REDUCE_BYTES: u64 = 16 * 1024 * 1024;

/// What a run of the command on a file comes to: the exit code (101 for a panic) and the diagnostic
/// codes of its answers.
fn signature(command: &[String], path: &Path) -> (i32, std::collections::BTreeSet<String>) {
    let path_text = path.to_string_lossy().into_owned();
    let args: Vec<String> = command
        .iter()
        .map(|a| a.replace("{}", &path_text))
        .collect();
    let (mut o, mut e) = (Vec::new(), Vec::new());
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::run(&args, &mut o, &mut e)
    }));
    let code = ran.unwrap_or(101);
    let mut text = String::from_utf8_lossy(&o).into_owned();
    text.push_str(&String::from_utf8_lossy(&e));
    (code, eh3d_phoenix_corpus::reduce::codes_in(&text))
}

fn reduce_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let (head, command) = match args.iter().position(|a| *a == "--") {
        Some(i) => (&args[..i], &args[i + 1..]),
        None => (args, &[][..]),
    };
    let (mut input, mut output, mut max_runs, mut lang) = (None, None, 400usize, Lang::En);
    let bad = |what: &str| SuiteError::new(OPTION_INVALID, what.to_owned());
    let parsed: Result<(), SuiteError> = (|| {
        let mut iter = head.iter();
        while let Some(arg) = iter.next() {
            let mut value = |what: &str| -> Result<String, SuiteError> {
                iter.next()
                    .map(|v| (*v).to_owned())
                    .ok_or_else(|| bad(what))
            };
            match *arg {
                "--input" => input = Some(value("--input needs a file")?),
                "--out" => output = Some(value("--out needs a file")?),
                "--max-runs" => {
                    max_runs = value("--max-runs needs a number")?
                        .parse()
                        .map_err(|_| bad("--max-runs needs a number"))?
                }
                "--lang" => {
                    let tag = value("--lang needs a language code")?;
                    lang = Lang::from_tag(&tag).ok_or_else(|| bad("unknown language code"))?;
                }
                other => return Err(bad(&format!("unknown option or argument {other}"))),
            }
        }
        Ok(())
    })();
    let usable = parsed.is_ok()
        && input.is_some()
        && output.is_some()
        && !command.is_empty()
        && command.iter().any(|a| a.contains("{}"))
        && !(command[0] == "corpus" && command.get(1) == Some(&"reduce"));
    if !usable {
        let _ = err.write_all(USAGE.as_bytes());
        if let Err(error) = parsed {
            let _ = writeln!(err, "error: {}", error.message(Lang::En));
        }
        return 2;
    }
    let (input, output) = (input.unwrap_or_default(), output.unwrap_or_default());
    let mut fail = |error: SuiteError| {
        let _ = writeln!(err, "error: {}", error.message(lang));
        1
    };
    let size = match std::fs::metadata(&input) {
        Ok(m) => m.len(),
        Err(e) => return fail(SuiteError::new(OPTION_INVALID, format!("--input: {e}"))),
    };
    if size > MAX_REDUCE_BYTES {
        return fail(SuiteError::new(
            OPTION_INVALID,
            format!("--input is {size} bytes, the limit is {MAX_REDUCE_BYTES}"),
        ));
    }
    let bytes = match std::fs::read(&input) {
        Ok(b) => b,
        Err(e) => return fail(SuiteError::new(OPTION_INVALID, format!("--input: {e}"))),
    };
    if Path::new(&output).exists() {
        return fail(SuiteError::new(
            OUTPUT_FAILED,
            "--out exists and is never replaced",
        ));
    }
    static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let folder = std::env::temp_dir().join(format!(
        "phoenix-reduce-{stamp}-{}",
        RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    if let Err(e) = std::fs::create_dir_all(&folder) {
        return fail(SuiteError::new(
            OUTPUT_FAILED,
            format!("temporary folder: {e}"),
        ));
    }
    let name = match Path::new(&input).extension().and_then(|e| e.to_str()) {
        Some(extension) => format!("case.{extension}"),
        None => "case".to_owned(),
    };
    let candidate = folder.join(name);
    let command: Vec<String> = command.iter().map(|a| (*a).to_owned()).collect();
    let try_bytes = |b: &[u8]| -> (i32, std::collections::BTreeSet<String>) {
        if std::fs::write(&candidate, b).is_err() {
            return (-1, Default::default());
        }
        signature(&command, &candidate)
    };
    let baseline = try_bytes(&bytes);
    let result = if baseline.0 == 0 || baseline.0 == -1 {
        None
    } else {
        eh3d_phoenix_corpus::reduce::reduce(&bytes, max_runs, |b| try_bytes(b) == baseline)
    };
    let _ = std::fs::remove_dir_all(&folder);
    let Some(reduction) = result else {
        let _ = out.write_all(eh3d_phoenix_corpus::reduce::not_reproduced(lang).as_bytes());
        return 1;
    };
    if let Err(error) = write_new(&output, &reduction.bytes) {
        return fail(error);
    }
    let _ = out.write_all(eh3d_phoenix_corpus::reduce::report(&reduction, lang).as_bytes());
    0
}

pub(crate) fn corpus_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let Some((&action, tail)) = args.split_first() else {
        let _ = err.write_all(USAGE.as_bytes());
        return 2;
    };
    if action == "reduce" {
        return reduce_command(tail, out, err);
    }
    if !matches!(action, "run" | "list" | "check") {
        let _ = err.write_all(USAGE.as_bytes());
        return 2;
    }
    let options = match parse_options(tail) {
        Ok(options) => options,
        Err(error) => {
            let _ = err.write_all(USAGE.as_bytes());
            let _ = writeln!(err, "error: {}", error.message(Lang::En));
            return 2;
        }
    };
    let result = match action {
        "run" => run(&options, out),
        "list" => list(&options, out),
        _ => check(&options, out),
    };
    match result {
        Ok(code) => code,
        Err(error) => {
            let _ = writeln!(err, "error: {}", error.message(options.lang));
            crate::exit::of_code(error.code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::write_new;

    #[test]
    fn what_is_written_keeps_every_byte() {
        let folder =
            std::env::temp_dir().join(format!("eh3d-phoenix-corpus-write-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("reduced.bin");
        let _ = std::fs::remove_file(&path);
        let bytes = [0u8, 159, 146, 150, 255, b'\n'];
        assert!(write_new(path.to_str().unwrap(), &bytes).is_ok());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
