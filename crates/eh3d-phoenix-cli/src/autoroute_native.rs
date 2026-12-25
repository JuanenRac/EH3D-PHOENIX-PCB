// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/autoroute_native.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `autoroute native`: the autorouter of `eh3d-phoenix-autoroute`, which needs no
//! outside program. It reads the board, the rules and the settings, routes the open connections
//! of the nets asked for (all of them by default) and prints the report. Without `--out` it is a
//! dry run; with `--out` the board with the routes is written to a new file, and an existing
//! file is never replaced.
//!
//! Exit codes: 0 done, 1 the input, the settings or the rules refuse it, or `--require-complete`
//! was given and a connection is left unrouted, 2 wrong use.

use std::io::Write;
use std::path::Path;

use eh3d_phoenix_autoroute::codes::{INPUT_UNREADABLE, OPTION_INVALID, OUTPUT_FAILED};
use eh3d_phoenix_autoroute::{
    autoroute_with_pairs, AutorouteConfig, AutorouteError, AutoroutePlan, PairSpec, Request,
};
use eh3d_phoenix_board::connectivity::{pad_position, Item};
use eh3d_phoenix_board::{Board, Id, PadNet, PadRef};
use eh3d_phoenix_boardedit::{BoardEdit, BoardEditSettings, EditOp};
use eh3d_phoenix_route::{item_label, RouteError, RuleContext};
use eh3d_phoenix_rules::Lang;

use crate::check::read_text;
use crate::pairs::load_pair_config;
use crate::route::{load_board, load_context, load_settings, write_new};

/// The settings file that is read when `--config` is not given and the file exists.
const DEFAULT_CONFIG: &str = "config/autoroute_native.cfg";

pub(crate) const USAGE: &str = "\
phoenix autoroute native [--nets N1,N2] [--layers L1,L2] [--config FILE] [--settings FILE]
                         [--rules FILE] [--pairs FILE] [--pair-config FILE] [--json]
                         [--lang CODE] [--require-complete] [--push] [--out FILE] <board>

  native        route the open connections with the autorouter that needs no outside program: a
                grid from the rules, a search per layer with vias, rip-up and reroute within
                limits that count nodes. The plan only adds tracks and vias, is checked by the
                rules before and after and never adds a rule error. Without --out only the
                report is printed; with --out the board with the routes is written to a new
                file (an existing file is never replaced). A prototype
  --nets        route only these nets, by name (default: every net with an open connection)
  --layers      let the tracks use only these copper layers, by name (default: all of them)
  --config      the settings of the search (default: config/autoroute_native.cfg when it exists)
  --settings    the width of the tracks and the size of the vias (default: config/route.cfg)
  --rules       the JSON rule file (format phoenix-rules/1 or 2)
  --pairs       a JSON file of differential pairs (format phoenix-diffpairs/1): each pair is
                routed as two tracks side by side on one layer when there is room, else as two
                ordinary nets with a note in the report
  --pair-config the settings and the pairs of config/diffpairs.cfg style (the pairs of the
                settings file are routed like those of --pairs)
  --push        then try each connection left open between two pads by pushing the tracks of
                other nets aside (also tracks that were on the board, which the search never
                moves); each push is all or nothing and checked by the rules. Off by default
  --require-complete  refuse a plan that leaves connections unrouted (exit code 1)
  --lang CODE   the messages in en, es, de, fr, it, ja, zh or pt
";

#[derive(Debug, Default)]
struct Options {
    json: bool,
    lang: Option<Lang>,
    nets: Vec<String>,
    layers: Vec<String>,
    settings: Option<String>,
    rules: Option<String>,
    config: Option<String>,
    pairs: Option<String>,
    pair_config: Option<String>,
    out: Option<String>,
    require_complete: bool,
    push: bool,
    files: Vec<String>,
}

enum Failure {
    Usage,
    Option(AutorouteError),
    Route(RouteError),
    Auto(AutorouteError),
}

impl From<RouteError> for Failure {
    fn from(error: RouteError) -> Failure {
        Failure::Route(error)
    }
}

impl From<AutorouteError> for Failure {
    fn from(error: AutorouteError) -> Failure {
        Failure::Auto(error)
    }
}

fn names(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_options(args: &[&str]) -> Result<Options, AutorouteError> {
    let mut o = Options::default();
    let bad = |what: &str| AutorouteError::new(OPTION_INVALID, what.to_owned());
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| -> Result<String, AutorouteError> {
            iter.next()
                .map(|v| (*v).to_owned())
                .ok_or_else(|| bad(&format!("{name} needs a value")))
        };
        match *arg {
            "--json" => o.json = true,
            "--require-complete" => o.require_complete = true,
            "--push" => o.push = true,
            "--lang" => {
                let tag = value("--lang")?;
                o.lang = Some(Lang::from_tag(&tag).ok_or_else(|| bad("unknown language code"))?);
            }
            "--nets" => o.nets.extend(names(&value("--nets")?)),
            "--layers" => o.layers.extend(names(&value("--layers")?)),
            "--settings" => o.settings = Some(value("--settings")?),
            "--rules" => o.rules = Some(value("--rules")?),
            "--config" => o.config = Some(value("--config")?),
            "--pairs" => o.pairs = Some(value("--pairs")?),
            "--pair-config" => o.pair_config = Some(value("--pair-config")?),
            "--out" => o.out = Some(value("--out")?),
            other if other.starts_with("--") => {
                return Err(bad(&format!("unknown option {other}")));
            }
            other => o.files.push(other.to_owned()),
        }
    }
    Ok(o)
}

fn load_config(path: Option<&str>) -> Result<AutorouteConfig, AutorouteError> {
    let path = path.or_else(|| {
        Path::new(DEFAULT_CONFIG)
            .is_file()
            .then_some(DEFAULT_CONFIG)
    });
    match path {
        None => Ok(AutorouteConfig::default()),
        Some(path) => {
            let text = read_text(path).map_err(|m| AutorouteError::new(INPUT_UNREADABLE, m))?;
            AutorouteConfig::parse(&text)
        }
    }
}

fn execute(options: &Options, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), Failure> {
    let [board_path] = options.files.as_slice() else {
        return Err(Failure::Usage);
    };
    let lang = options.lang.unwrap_or(Lang::En);
    let config = load_config(options.config.as_deref())?;
    let settings = load_settings(options.settings.as_deref())?;
    let board = load_board(board_path)?;
    let ctx = load_context(options.rules.as_deref(), board_path, err)?;
    let request = Request {
        nets: options.nets.clone(),
        layers: options.layers.clone(),
    };
    let specs: Vec<PairSpec> = if options.pairs.is_some() || options.pair_config.is_some() {
        let loaded = load_pair_config(options.pair_config.as_deref(), options.pairs.as_deref())
            .map_err(|e| AutorouteError::new(INPUT_UNREADABLE, e.to_string()))?;
        loaded
            .pairs
            .iter()
            .map(|def| PairSpec {
                name: def.name.clone(),
                positive: def.positive.clone(),
                negative: def.negative.clone(),
                gap_nm: def.gap_nm.unwrap_or(loaded.settings.default_gap_nm),
            })
            .collect()
    } else {
        Vec::new()
    };
    let plan = autoroute_with_pairs(&board, &ctx, &settings, &config, &request, &specs)?;
    let (board_after, pushed) = if options.push {
        push_open(&plan, &ctx)
    } else {
        (plan.board_after.clone(), 0)
    };
    if options.require_complete && pushed < plan.report.unrouted.len() {
        plan.require_complete()?;
    }
    if let Some(path) = &options.out {
        let bytes = board_after
            .to_bytes()
            .map_err(|e| AutorouteError::new(OUTPUT_FAILED, e.to_string()))?;
        write_new(path, &bytes)?;
    } else {
        let _ = writeln!(err, "note: dry run, nothing is written (give --out FILE)");
    }
    let open = plan.report.unrouted.len();
    if options.json {
        let mut json = plan.to_json();
        // the report of the run stays as it was; the push adds one member at its end
        if options.push && json.ends_with('}') {
            json.pop();
            json.push_str(&format!(
                ",\"push\":{{\"open\":{open},\"routed\":{pushed}}}}}"
            ));
        }
        let _ = writeln!(out, "{json}");
    } else {
        let _ = out.write_all(plan.to_text(lang.tag()).as_bytes());
        if options.push {
            let line = crate::router_texts::text(crate::router_texts::Text::Pushed, lang)
                .replace("{n}", &pushed.to_string())
                .replace("{m}", &open.to_string());
            let _ = writeln!(out, "{line}");
        }
    }
    Ok(())
}

/// The pad that a label of the report names (`R1.2`), with its net.
fn pad_of(board: &Board, label: &str) -> Option<PadRef> {
    board
        .pad_nets
        .iter()
        .map(PadNet::pad_ref)
        .find(|pad| item_label(board, Item::Pad(*pad)) == label)
}

/// The copper layers that both pads are on, in the order of the stack (the layers of a pad as the
/// connectivity of the board reads them).
fn shared_layers(board: &Board, a: PadRef, b: PadRef) -> Vec<Id> {
    let on = |pad: PadRef, layer: &Id| {
        board
            .components
            .get(&pad.component)
            .and_then(|c| board.footprints.get(&c.footprint))
            .and_then(|f| f.pads.get(&pad.pad))
            .is_some_and(|p| p.layers.contains(layer))
    };
    board
        .copper_stack
        .iter()
        .copied()
        .filter(|l| on(a, l) && on(b, l))
        .collect()
}

/// The connections that the run left open, routed one by one by pushing the tracks of other nets
/// aside (the push of the board editor: all or nothing, and checked by the rules). Returns the
/// board and how many connections were routed. Only connections between two pads are tried.
fn push_open(plan: &AutoroutePlan, ctx: &RuleContext) -> (Board, usize) {
    let mut board = plan.board_after.clone();
    let mut routed = 0;
    for open in &plan.report.unrouted {
        let Some(net) = board
            .nets
            .iter()
            .find(|(_, n)| n.name == open.net)
            .map(|(id, _)| *id)
        else {
            continue;
        };
        let (Some(a), Some(b)) = (pad_of(&board, &open.from), pad_of(&board, &open.to)) else {
            continue;
        };
        let (Some(from), Some(to)) = (pad_position(&board, a), pad_position(&board, b)) else {
            continue;
        };
        for layer in shared_layers(&board, a, b) {
            let Ok(mut editor) =
                BoardEdit::new(board.clone(), ctx.clone(), BoardEditSettings::default())
            else {
                return (board, routed);
            };
            let op = EditOp::RouteShove {
                net,
                layer,
                points: vec![from, to],
                shape: None,
                width_nm: None,
                horizontal_first: None,
            };
            if editor.apply(&op).is_ok() {
                board = editor.board().clone();
                routed += 1;
                break;
            }
        }
    }
    (board, routed)
}

/// Runs `phoenix autoroute native`; `args` are the words after `native`.
pub(crate) fn native_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(error) => return finish(Failure::Option(error), Lang::En, err),
    };
    let lang = options.lang.unwrap_or(Lang::En);
    match execute(&options, out, err) {
        Ok(()) => 0,
        Err(failure) => finish(failure, lang, err),
    }
}

fn finish(failure: Failure, lang: Lang, err: &mut dyn Write) -> i32 {
    match failure {
        Failure::Usage => {
            let _ = err.write_all(USAGE.as_bytes());
            2
        }
        Failure::Option(error) => {
            let _ = writeln!(err, "error {}", error.message(lang.tag()));
            let _ = err.write_all(USAGE.as_bytes());
            crate::exit::of_code(error.code)
        }
        Failure::Route(error) => {
            let _ = writeln!(err, "error {}", error.message(lang));
            crate::exit::of_code(error.code)
        }
        Failure::Auto(error) => {
            let _ = writeln!(err, "error {}", error.message(lang.tag()));
            crate::exit::of_code(error.code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_options_are_read_and_the_lists_are_split_on_commas() {
        let o = parse_options(&[
            "--nets",
            "A, B,,C",
            "--layers",
            "Top",
            "--json",
            "--require-complete",
            "--lang",
            "pt",
            "--pairs",
            "pairs.json",
            "--pair-config",
            "pairs.cfg",
            "--out",
            "x.json",
            "board.json",
        ])
        .unwrap();
        assert_eq!(o.pairs.as_deref(), Some("pairs.json"));
        assert_eq!(o.pair_config.as_deref(), Some("pairs.cfg"));
        assert_eq!(o.nets, words(&["A", "B", "C"]));
        assert_eq!(o.layers, words(&["Top"]));
        assert!(o.json && o.require_complete);
        assert_eq!(o.lang, Some(Lang::Pt));
        assert_eq!(o.out.as_deref(), Some("x.json"));
        assert_eq!(o.files, words(&["board.json"]));
    }

    #[test]
    fn a_wrong_option_is_refused_with_its_code() {
        for args in [
            &["--nope"][..],
            &["--nets"][..],
            &["--lang", "xx"][..],
            &["--out"][..],
            &["--pairs"][..],
            &["--pair-config"][..],
        ] {
            let e = parse_options(args).expect_err("refused");
            assert_eq!(e.code, OPTION_INVALID, "{args:?}");
        }
    }

    #[test]
    fn without_a_board_the_usage_is_printed_and_the_code_is_two() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        assert_eq!(native_command(&[], &mut out, &mut err), 2);
        assert!(String::from_utf8(err).unwrap().contains("autoroute native"));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        assert_eq!(native_command(&["--nope"], &mut out, &mut err), 2);
        assert!(String::from_utf8(err)
            .unwrap()
            .contains("PHOENIX-AROUTE-002"));
    }

    #[test]
    fn a_board_that_cannot_be_read_is_an_error_with_a_code() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = native_command(&["definitely-not-a-file.json"], &mut out, &mut err);
        assert_eq!(code, 1);
        let text = String::from_utf8(err).unwrap();
        assert!(text.starts_with("error PHOENIX-ROUTE-"), "{text}");
    }
}
