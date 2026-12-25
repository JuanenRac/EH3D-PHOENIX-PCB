// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/autoroute_compare.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `autoroute compare`: the autorouter of our own and the external one of
//! `config/autorouter.cfg` on the same boards, in one report.
//!
//! The report is the same for the same boards, settings and programs: it holds no time unless
//! `--times` asks for it. An external autorouter that cannot be run (switched off, not installed,
//! it fails, its session is refused) is named with the reason and the command goes on. The boards
//! that are read are never changed and no routed board is written.

use std::io::Write;
use std::path::Path;
use std::time::Instant;

use eh3d_phoenix_autoroute::synthetic::{board_of, rules as synthetic_rules, CASES};
use eh3d_phoenix_autoroute::{autoroute, AutorouteConfig, Request};
use eh3d_phoenix_board::Board;
use eh3d_phoenix_route::codes::{INPUT_UNREADABLE, OPTION_INVALID};
use eh3d_phoenix_route::{
    export_dsn, import_ses, AutorouterConfig, RouteError, RouteSettings, RuleContext,
};
use eh3d_phoenix_rules::Lang;

use crate::check::read_text;
use crate::route::{ids, load_board, load_context, load_settings, write_new};
use crate::router_texts::{text, Text};

pub(crate) const USAGE: &str = "\
phoenix autoroute compare [--synthetic] [--execute] [--times] [--config FILE]
                          [--native-config FILE] [--settings FILE] [--rules FILE]
                          [--lang CODE] [--out FILE] [<board>...]

  compare       route the same boards with the autorouter of our own and with the external one of
                config/autorouter.cfg, and print one report. Without --execute, or while the
                external one is off or not installed, it says so and reports our own only. No routed
                board is written
  --synthetic   add the four synthetic boards of the tests
  --times       add the seconds each run took (the report then differs from run to run)
  --config      the settings of the external autorouter
  --native-config  the settings of our own (default: config/autoroute_native.cfg)
  --out         write the report to a new file instead of the screen
";

#[derive(Debug, Default)]
struct Options {
    synthetic: bool,
    execute: bool,
    times: bool,
    lang: Option<Lang>,
    config: Option<String>,
    native_config: Option<String>,
    settings: Option<String>,
    rules: Option<String>,
    out: Option<String>,
    files: Vec<String>,
}

fn parse_options(args: &[&str]) -> Result<Options, RouteError> {
    let mut o = Options::default();
    let bad = |what: &str| RouteError::new(OPTION_INVALID, what.to_owned());
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| -> Result<String, RouteError> {
            iter.next()
                .map(|v| (*v).to_owned())
                .ok_or_else(|| bad(&format!("{name} needs a value")))
        };
        match *arg {
            "--synthetic" => o.synthetic = true,
            "--execute" => o.execute = true,
            "--times" => o.times = true,
            "--lang" => {
                let tag = value("--lang")?;
                o.lang = Some(Lang::from_tag(&tag).ok_or_else(|| bad("unknown language code"))?);
            }
            "--config" => o.config = Some(value("--config")?),
            "--native-config" => o.native_config = Some(value("--native-config")?),
            "--settings" => o.settings = Some(value("--settings")?),
            "--rules" => o.rules = Some(value("--rules")?),
            "--out" => o.out = Some(value("--out")?),
            other if other.starts_with("--") => {
                return Err(bad(&format!("unknown option {other}")));
            }
            other => o.files.push(other.to_owned()),
        }
    }
    Ok(o)
}

fn settings_text(path: Option<&str>, default: &str) -> Result<Option<String>, RouteError> {
    let path = path.or_else(|| Path::new(default).is_file().then_some(default));
    path.map(|p| read_text(p).map_err(|m| RouteError::new(INPUT_UNREADABLE, m)))
        .transpose()
}

/// One line of the table.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    routed: usize,
    total: usize,
    tracks: usize,
    vias: usize,
    length_nm: i64,
}

fn native_row(
    board: &Board,
    ctx: &RuleContext,
    settings: &RouteSettings,
    config: &AutorouteConfig,
) -> Result<Row, String> {
    let plan = autoroute(board, ctx, settings, config, &Request::default())
        .map_err(|e| e.message("en"))?;
    let r = &plan.report;
    Ok(Row {
        routed: r.connections_routed,
        total: r.connections_total,
        tracks: r.tracks_added,
        vias: r.vias_added,
        length_nm: r.length_nm,
    })
}

/// Why the external autorouter is not run, or `None` when it can be.
fn not_run(config: &AutorouterConfig, execute: bool, lang: Lang) -> Option<String> {
    if !config.enabled {
        return Some(text(Text::ExternalOff, lang).to_owned());
    }
    if !Path::new(&config.executable).is_file() {
        return Some(text(Text::ExternalMissing, lang).to_owned());
    }
    if !execute {
        return Some(text(Text::ExternalDryRun, lang).to_owned());
    }
    None
}

fn external_row(
    board: &Board,
    ctx: &RuleContext,
    settings: &RouteSettings,
    config: &AutorouterConfig,
) -> Result<Row, RouteError> {
    let dsn = export_dsn(board, ctx, settings)?;
    let session = eh3d_phoenix_route::autorouter::run(config, &dsn.text)?;
    let mut new_id = ids()?;
    let plan = import_ses(board, ctx, settings, &session, &mut new_id)?;
    Ok(Row {
        routed: plan.unrouted_before.saturating_sub(plan.unrouted_after),
        total: plan.unrouted_before,
        tracks: plan.tracks.len(),
        vias: plan.vias.len(),
        length_nm: plan.length_nm,
    })
}

fn line(name: &str, router: &str, row: Option<&Row>, note: &str, seconds: Option<f64>) -> String {
    let mut out = match row {
        Some(r) => format!(
            "| {name} | {router} | {}/{} | {} | {} | {:.1} |",
            r.routed,
            r.total,
            r.tracks,
            r.vias,
            r.length_nm as f64 / 1e6
        ),
        None => format!("| {name} | {router} | - | - | - | - |"),
    };
    if let Some(s) = seconds {
        out.push_str(&format!(" {s:.1} |"));
    }
    // a bar would end the cell
    out.push_str(&format!(" {} |\n", note.replace(['|', '\n', '\r'], " ")));
    out
}

fn report(options: &Options, err: &mut dyn Write) -> Result<String, RouteError> {
    let lang = options.lang.unwrap_or(Lang::En);
    let settings = load_settings(options.settings.as_deref())?;
    let external = match settings_text(options.config.as_deref(), "config/autorouter.cfg")? {
        Some(t) => AutorouterConfig::parse(&t)?,
        None => AutorouterConfig::default(),
    };
    let native = match settings_text(
        options.native_config.as_deref(),
        "config/autoroute_native.cfg",
    )? {
        Some(t) => AutorouteConfig::parse(&t)
            .map_err(|e| RouteError::new(INPUT_UNREADABLE, e.message("en")))?,
        None => AutorouteConfig::default(),
    };
    let mut boards: Vec<(String, Board, RuleContext)> = Vec::new();
    if options.synthetic {
        for case in &CASES {
            let name = format!("synthetic-{}", case.name);
            boards.push((name, board_of(case), synthetic_rules()));
        }
    }
    for path in &options.files {
        let board = load_board(path)?;
        let ctx = load_context(options.rules.as_deref(), path, err)?;
        let name = Path::new(path)
            .file_name()
            .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
        boards.push((name, board, ctx));
    }
    let skipped = not_run(&external, options.execute, lang);
    if let Some(reason) = &skipped {
        let _ = writeln!(err, "note: {reason}");
    }
    let time = if options.times {
        format!(" {} |", text(Text::Seconds, lang))
    } else {
        String::new()
    };
    let mut out = format!(
        "| {} | {} | {} | {} | {} | {} |{time} {} |\n",
        text(Text::Board, lang),
        text(Text::Router, lang),
        text(Text::Routed, lang),
        text(Text::Tracks, lang),
        text(Text::Vias, lang),
        text(Text::Length, lang),
        text(Text::Note, lang)
    );
    out.push_str(if options.times {
        "|---|---|---|---|---|---|---|---|\n"
    } else {
        "|---|---|---|---|---|---|---|\n"
    });
    for (name, board, ctx) in &boards {
        let started = Instant::now();
        let ours = native_row(board, ctx, &settings, &native);
        let seconds = options.times.then(|| started.elapsed().as_secs_f64());
        match &ours {
            Ok(row) => out.push_str(&line(name, "PHOENIX", Some(row), "", seconds)),
            Err(e) => out.push_str(&line(name, "PHOENIX", None, e, seconds)),
        }
        let started = Instant::now();
        let (row, note) = match &skipped {
            Some(reason) => (None, reason.clone()),
            None => match external_row(board, ctx, &settings, &external) {
                Ok(row) => (Some(row), String::new()),
                Err(e) => (None, e.message(lang)),
            },
        };
        let seconds = options.times.then(|| started.elapsed().as_secs_f64());
        out.push_str(&line(name, "external", row.as_ref(), &note, seconds));
    }
    Ok(out)
}

/// Runs `phoenix autoroute compare`; `args` are the words after `compare`.
pub(crate) fn compare_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let options = match parse_options(args) {
        Ok(options) if options.synthetic || !options.files.is_empty() => options,
        Ok(_) => {
            let _ = err.write_all(USAGE.as_bytes());
            return 2;
        }
        Err(error) => {
            let _ = writeln!(err, "error {}", error.message(Lang::En));
            let _ = err.write_all(USAGE.as_bytes());
            return 2;
        }
    };
    let lang = options.lang.unwrap_or(Lang::En);
    let result = report(&options, err).and_then(|table| match &options.out {
        Some(path) => write_new(path, table.as_bytes()),
        None => {
            let _ = out.write_all(table.as_bytes());
            Ok(())
        }
    });
    match result {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(err, "error {}", error.message(lang));
            crate::exit::of_code(error.code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> (i32, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = compare_command(args, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn without_a_board_or_with_a_wrong_option_the_usage_is_printed() {
        for args in [&[][..], &["--nope"][..], &["--out"][..]] {
            let (code, _, err) = run(args);
            assert_eq!(code, 2, "{args:?}");
            assert!(err.contains("autoroute compare"));
        }
    }

    #[test]
    fn a_missing_external_program_is_named_and_the_run_goes_on() {
        let off = AutorouterConfig::default();
        assert_eq!(
            not_run(&off, true, Lang::En).as_deref(),
            Some(text(Text::ExternalOff, Lang::En))
        );
        let absent = AutorouterConfig {
            enabled: true,
            executable: "there-is-no-such-program".to_owned(),
            ..AutorouterConfig::default()
        };
        assert_eq!(
            not_run(&absent, true, Lang::Es).as_deref(),
            Some(text(Text::ExternalMissing, Lang::Es))
        );
    }

    #[test]
    fn a_bar_in_a_note_does_not_break_the_table() {
        assert_eq!(
            line("b", "external", None, "a|b\nc", None),
            "| b | external | - | - | - | - | a b c |\n"
        );
    }
}
