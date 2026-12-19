// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/view.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `view`: a viewer and editor of a board or a schematic. With the `gui` feature it
//! opens a window; without it the command explains how to build the window, and `--summary` and
//! `--bench` work on any build.
//!
//! Exit codes: 0 done, 1 the settings or the input could not be used (or the window was asked for
//! in a build without it), 2 wrong use.

use std::io::Write;
use std::path::Path;
#[cfg(feature = "gui")]
use std::path::PathBuf;

use eh3d_phoenix_rules::Lang;
use eh3d_phoenix_viewer::bench;
use eh3d_phoenix_viewer::codes::{ViewError, SETTINGS_INVALID};
use eh3d_phoenix_viewer::panel_scene::{parse_files, PanelSession};
use eh3d_phoenix_viewer::{open, Viewer, ViewerSettings};

pub(crate) const USAGE: &str = "\
phoenix view [--settings FILE] [--lang CODE] [<board.brd | schematic.sch | board.json | board.PcbDoc>]
phoenix view --summary [--settings FILE] [--lang CODE] <file>
phoenix view --snapshot OUT.svg [--settings FILE] [--lang CODE] <file>
phoenix view --bench [--gpu] [--settings FILE] [--lang CODE]
phoenix view --panel [--panel-config FILE] [--settings FILE] [--lang CODE] [<board>[,<board>...]]
phoenix view --panel --summary [--panel-config FILE] [--settings FILE] [--lang CODE] <board>[,<board>...]

  view          a viewer of a board or a schematic: layers with a colour each, zoom, pan, fit,
                a net highlighted by a click, a measure between two points and the position of
                the pointer in millimetres; in the window a board is also edited (move, turn,
                delete, vertices, widths, vias and routing, with undo and redo and the findings
                of the rules) and a schematic is checked and synchronised with a board, always
                saved under another name. The window needs a build with the gui feature
                (cargo run --release -p eh3d-phoenix-cli --features gui -- view FILE); it is a
                prototype that has not been seen on a screen
  --summary     print what the file holds (primitives, items, nets, primitives per layer)
  --snapshot    write the scene of the file (the layers, in the colours of the window) as an SVG
                picture, without a window; the output must be a new file
  --bench       time the preparation of the primitives and the selection by position on three
                synthetic boards (the sizes come from the settings); drawing on a screen is
                not measured
  --gpu         with --bench: the frame times of the canvas on the graphics card, drawn without a window
                (needs a build with the wgpu feature: cargo run --release -p eh3d-phoenix-cli --features wgpu
                -- view --bench --gpu)
  --panel       the panel of boards (the window of `phoenix panel`): the copies of the boards, the
                frame, the tabs or V-score lines, the fiducials and the holes, with the measures
                of the panel and the part of its area that the boards take; with --summary the
                measures are printed without a window. --panel-config is the settings of the
                panel (config/panel.cfg shows every key)
  --settings    a settings file (config/viewer.cfg shows every key); --lang is one of en, es, de,
                fr, it, ja, zh, pt
";

struct Options {
    settings: Option<String>,
    lang: Lang,
    bench: bool,
    gpu: bool,
    summary: bool,
    snapshot: Option<String>,
    panel: bool,
    panel_config: Option<String>,
    file: Option<String>,
}

fn parse_options(args: &[&str]) -> Result<Options, String> {
    let mut options = Options {
        settings: None,
        lang: Lang::En,
        bench: false,
        gpu: false,
        summary: false,
        snapshot: None,
        panel: false,
        panel_config: None,
        file: None,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match *arg {
            "--bench" => options.bench = true,
            "--gpu" => options.gpu = true,
            "--summary" => options.summary = true,
            "--snapshot" => {
                let path = iter.next().ok_or("--snapshot needs a file to write")?;
                options.snapshot = Some((*path).to_owned());
            }
            "--panel" => options.panel = true,
            "--panel-config" => {
                let path = iter.next().ok_or("--panel-config needs a file")?;
                options.panel_config = Some((*path).to_owned());
            }
            "--settings" => {
                let path = iter.next().ok_or("--settings needs a file")?;
                options.settings = Some((*path).to_owned());
            }
            "--lang" => {
                let tag = iter.next().ok_or("--lang needs a language code")?;
                options.lang = Lang::from_tag(tag).ok_or("unknown language code")?;
            }
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other => {
                if options.file.is_some() {
                    return Err("only one file can be given".to_owned());
                }
                options.file = Some(other.to_owned());
            }
        }
    }
    if options.bench && (options.file.is_some() || options.summary) {
        return Err("--bench takes no file and cannot be combined with --summary".to_owned());
    }
    if options.gpu && !options.bench {
        return Err("--gpu needs --bench".to_owned());
    }
    if options.summary && options.file.is_none() {
        return Err("--summary needs a file".to_owned());
    }
    if options.snapshot.is_some()
        && (options.bench || options.panel || options.summary || options.file.is_none())
    {
        return Err(
            "--snapshot needs a file and cannot be combined with --bench, --panel or --summary"
                .to_owned(),
        );
    }
    if options.panel && options.bench {
        return Err("--panel cannot be combined with --bench".to_owned());
    }
    if options.panel_config.is_some() && !options.panel {
        return Err("--panel-config needs --panel".to_owned());
    }
    Ok(options)
}

fn fail(err: &mut dyn Write, lang: Lang, error: &ViewError) -> i32 {
    let _ = writeln!(err, "error: {}", error.message(lang));
    crate::exit::of_code(error.code)
}

fn load_settings(path: Option<&str>) -> Result<ViewerSettings, ViewError> {
    match path {
        None => Ok(ViewerSettings::default()),
        Some(path) => {
            let text = crate::check::read_text(path)
                .map_err(|message| ViewError::new(SETTINGS_INVALID, message))?;
            ViewerSettings::parse(&text)
        }
    }
}

fn window_panel(
    files: Vec<std::path::PathBuf>,
    config: Option<&str>,
    lang: Lang,
    settings: ViewerSettings,
    err: &mut dyn Write,
) -> i32 {
    #[cfg(feature = "gui")]
    {
        let config = config.map(PathBuf::from);
        match eh3d_phoenix_viewer::gui::run_panel(files, config, lang, settings) {
            Ok(()) => 0,
            Err(error) => fail(err, lang, &error),
        }
    }
    #[cfg(not(feature = "gui"))]
    {
        let _ = (files, config, settings);
        let error = ViewError::new(
            eh3d_phoenix_viewer::codes::WINDOW_NOT_BUILT,
            "build the program with the gui feature: cargo run --release -p eh3d-phoenix-cli \
             --features gui -- view --panel (--panel --summary works without it)",
        );
        fail(err, lang, &error)
    }
}

fn window(file: Option<&str>, lang: Lang, settings: ViewerSettings, err: &mut dyn Write) -> i32 {
    #[cfg(feature = "gui")]
    {
        match eh3d_phoenix_viewer::gui::run(file.map(PathBuf::from), lang, settings) {
            Ok(()) => 0,
            Err(error) => fail(err, lang, &error),
        }
    }
    #[cfg(not(feature = "gui"))]
    {
        let _ = (file, settings);
        let error = ViewError::new(
            eh3d_phoenix_viewer::codes::WINDOW_NOT_BUILT,
            "build the program with the gui feature: cargo run --release -p eh3d-phoenix-cli \
             --features gui -- view FILE (--summary and --bench work without it)",
        );
        fail(err, lang, &error)
    }
}

/// Writes the scene of `file` as an SVG picture to `target`, which must be a path that may be
/// written and a file that does not exist.
fn snapshot(file: &str, target: &str, settings: &ViewerSettings, lang: Lang) -> Result<(), String> {
    if let Some(reason) = eh3d_phoenix_model::output_path_problem(target) {
        return Err(format!(
            "{}: --snapshot: {reason}",
            crate::sec_codes::OUTPUT_PATH_REFUSED
        ));
    }
    if crate::design::same_file(file, target) {
        return Err(format!("{target} is the input"));
    }
    let (scene, _) = open(Path::new(file), settings).map_err(|e| e.message(lang))?;
    let svg = eh3d_phoenix_viewer::snapshot::scene_svg(&scene, settings);
    let path = Path::new(target);
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("cannot write {target}: {e}"))?;
    out.write_all(svg.as_bytes())
        .map_err(|e| format!("cannot write {target}: {e}"))
}

pub(crate) fn view(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            let _ = err.write_all(USAGE.as_bytes());
            return 2;
        }
    };
    let lang = options.lang;
    let settings = match load_settings(options.settings.as_deref()) {
        Ok(settings) => settings,
        Err(error) => return fail(err, lang, &error),
    };
    if let (Some(target), Some(file)) = (options.snapshot.as_deref(), options.file.as_deref()) {
        return match snapshot(file, target, &settings, lang) {
            Ok(()) => {
                let _ = writeln!(out, "wrote {target}");
                0
            }
            Err(message) => {
                let _ = writeln!(err, "error: {message}");
                if message.starts_with(crate::sec_codes::OUTPUT_PATH_REFUSED) {
                    2
                } else {
                    1
                }
            }
        };
    }
    if options.panel {
        let files = parse_files(options.file.as_deref().unwrap_or(""));
        if options.summary {
            let config = options.panel_config.as_deref().map(Path::new);
            return match PanelSession::open(&files, config, &settings) {
                Ok(session) => {
                    for line in session.scene.summary(lang) {
                        let _ = writeln!(out, "{line}");
                    }
                    0
                }
                Err(error) => fail(err, lang, &error),
            };
        }
        return window_panel(files, options.panel_config.as_deref(), lang, settings, err);
    }
    if options.gpu {
        return gpu_bench(lang, &settings, out, err);
    }
    if options.bench {
        return match bench::run(&settings) {
            Ok(rows) => {
                let _ = out.write_all(bench::report(&rows, lang).as_bytes());
                0
            }
            Err(error) => fail(err, lang, &error),
        };
    }
    if let (true, Some(file)) = (options.summary, options.file.as_deref()) {
        return match open(Path::new(file), &settings) {
            Ok((scene, unread)) => {
                let viewer = Viewer::new(scene, settings);
                let _ = out.write_all(viewer.summary(lang, unread).as_bytes());
                0
            }
            Err(error) => fail(err, lang, &error),
        };
    }
    window(options.file.as_deref(), lang, settings, err)
}

#[cfg(feature = "wgpu")]
fn gpu_bench(
    lang: Lang,
    settings: &ViewerSettings,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    match eh3d_phoenix_viewer::gpu_bench::run(settings) {
        Ok((adapter, rows)) => {
            let text = eh3d_phoenix_viewer::gpu_bench::report(&adapter, &rows, lang);
            let _ = out.write_all(text.as_bytes());
            0
        }
        Err(error) => fail(err, lang, &error),
    }
}

#[cfg(not(feature = "wgpu"))]
fn gpu_bench(
    _lang: Lang,
    _settings: &ViewerSettings,
    _out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let _ = writeln!(
        err,
        "--gpu needs a build with the wgpu feature: cargo run --release -p eh3d-phoenix-cli --features wgpu -- view --bench --gpu"
    );
    2
}

#[cfg(test)]
mod tests {
    use super::*;
    use eh3d_phoenix_viewer::bench::synthetic_board;

    fn run_view(args: &[&str]) -> (i32, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = view(args, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    fn settings_file(dir: &Path) -> String {
        let path = dir.join("viewer.cfg");
        std::fs::write(
            &path,
            "bench_small = 100\nbench_medium = 300\nbench_large = 900\nbench_picks = 40\nbench_linear_picks = 10\n",
        )
        .unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn the_benchmark_prints_three_boards_and_the_note_that_drawing_is_not_measured() {
        let dir = tempfile::tempdir().unwrap();
        let settings = settings_file(dir.path());
        let (code, out, err) = run_view(&["--bench", "--settings", &settings]);
        assert_eq!(code, 0, "{err}");
        assert!(out.contains("small") && out.contains("medium") && out.contains("large"));
        assert!(out.contains("Drawing on a screen was not measured"));
        let (code, out, _) = run_view(&["--bench", "--settings", &settings, "--lang", "pt"]);
        assert_eq!(code, 0);
        assert!(out.contains("O desenho no ecrã não foi medido"));
    }

    #[test]
    fn the_summary_describes_a_board_file() {
        let dir = tempfile::tempdir().unwrap();
        let settings = ViewerSettings::parse("bench_seed = 3").unwrap();
        let board = synthetic_board(200, &settings).unwrap();
        let file = dir.path().join("board.json");
        std::fs::write(&file, board.to_bytes().unwrap()).unwrap();
        let name = file.to_string_lossy().into_owned();
        let (code, out, err) = run_view(&["--summary", &name]);
        assert_eq!(code, 0, "{err}");
        assert!(out.starts_with("Board: 200 primitives"), "{out}");
        assert!(out.contains("  Top: "));
        let (code, out, _) = run_view(&["--summary", "--lang", "de", &name]);
        assert_eq!(code, 0);
        assert!(out.starts_with("Platine: 200 Primitive"), "{out}");
    }

    #[test]
    fn a_file_that_cannot_be_used_is_refused_with_its_code_in_the_language() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir
            .path()
            .join("nothing.brd")
            .to_string_lossy()
            .into_owned();
        let (code, out, err) = run_view(&["--summary", &missing]);
        assert_eq!(code, 1);
        assert!(out.is_empty());
        assert!(err.contains("PHOENIX-VIEW-001"), "{err}");
        let (code, _, err) = run_view(&["--summary", "--lang", "es", &missing]);
        assert_eq!(code, 1);
        assert!(err.contains("No se puede leer el archivo"), "{err}");
    }

    #[test]
    fn bad_arguments_and_bad_settings_are_exit_code_two() {
        for args in [
            vec!["--bench", "file.brd"],
            vec!["--gpu"],
            vec!["--bench", "--summary"],
            vec!["--summary"],
            vec!["--nonsense"],
            vec!["--lang", "xx"],
            vec!["--lang"],
            vec!["--settings"],
            vec!["a.brd", "b.brd"],
        ] {
            let (code, out, err) = run_view(&args);
            assert_eq!(code, 2, "{args:?}");
            assert!(out.is_empty());
            assert!(err.contains("phoenix view"), "{args:?}");
        }
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.cfg");
        std::fs::write(&bad, "nonsense").unwrap();
        let name = bad.to_string_lossy().into_owned();
        let (code, _, err) = run_view(&["--bench", "--settings", &name]);
        assert_eq!(code, 1);
        assert!(err.contains("PHOENIX-VIEW-005"), "{err}");
    }

    #[test]
    fn the_panel_summary_describes_the_panel_of_a_board_file() {
        let dir = tempfile::tempdir().unwrap();
        let settings = ViewerSettings::parse("bench_seed = 3").unwrap();
        let board = synthetic_board(200, &settings).unwrap();
        let file = dir.path().join("board.json");
        std::fs::write(&file, board.to_bytes().unwrap()).unwrap();
        let name = file.to_string_lossy().into_owned();
        let (code, out, err) = run_view(&["--panel", "--summary", &name]);
        assert_eq!(code, 0, "{err}");
        assert!(out.starts_with("Size: "), "{out}");
        assert!(out.contains("Boards: 4\n"), "{out}");
        let list = format!("{name},{name}");
        let cfg = dir.path().join("panel.cfg");
        std::fs::write(&cfg, "frame = none\n").unwrap();
        let cfg = cfg.to_string_lossy().into_owned();
        let (code, out, err) = run_view(&[
            "--panel",
            "--summary",
            "--panel-config",
            &cfg,
            "--lang",
            "es",
            &list,
        ]);
        assert_eq!(code, 0, "{err}");
        assert!(out.starts_with("Tamaño: "), "{out}");
        assert!(out.contains("Placas: 2\n"), "{out}");
    }

    #[test]
    fn the_panel_options_are_checked() {
        for args in [
            vec!["--panel", "--bench"],
            vec!["--panel-config", "panel.cfg"],
            vec!["--panel", "--summary"],
        ] {
            let (code, out, err) = run_view(&args);
            assert_eq!(code, 2, "{args:?}");
            assert!(out.is_empty(), "{args:?}");
            assert!(err.contains("phoenix view"), "{args:?}");
        }
        let (code, _, err) = run_view(&["--panel", "--summary", "/nonexistent/board.json"]);
        assert_eq!(code, 1);
        assert!(err.contains("PHOENIX-VIEW-001"), "{err}");
        let (code, _, err) = run_view(&["--panel", "--summary", ""]);
        assert_eq!(code, 1);
        assert!(err.contains("PHOENIX-VIEW-014"), "{err}");
    }

    #[test]
    fn a_snapshot_writes_the_scene_as_svg_and_never_over_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let settings = ViewerSettings::parse("bench_seed = 3").unwrap();
        let board = synthetic_board(200, &settings).unwrap();
        let file = dir.path().join("board.json");
        std::fs::write(&file, board.to_bytes().unwrap()).unwrap();
        let name = file.to_string_lossy().into_owned();
        let target = dir.path().join("out").join("board.svg");
        let target_name = target.to_string_lossy().into_owned();
        let (code, out, err) = run_view(&["--snapshot", &target_name, &name]);
        assert_eq!(code, 0, "{err}");
        assert!(out.starts_with("wrote "), "{out}");
        let svg = std::fs::read_to_string(&target).unwrap();
        assert!(
            svg.contains("<svg ") && svg.contains("<g id=\"layer-"),
            "{svg}"
        );
        // a second run does not replace the file
        let (code, _, err) = run_view(&["--snapshot", &target_name, &name]);
        assert_eq!(code, 1);
        assert!(err.contains("cannot write"), "{err}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), svg);
        // the input is not a target
        let (code, _, err) = run_view(&["--snapshot", &name, &name]);
        assert_eq!(code, 1);
        assert!(err.contains("is the input"), "{err}");
        // a path that may not be written is refused with its code
        let (code, _, err) = run_view(&["--snapshot", "NUL", &name]);
        assert_eq!(code, 2);
        assert!(err.contains("PHOENIX-SEC-001"), "{err}");
    }

    #[test]
    fn the_snapshot_options_are_checked() {
        for args in [
            vec!["--snapshot"],
            vec!["--snapshot", "out.svg"],
            vec!["--snapshot", "out.svg", "--bench"],
            vec!["--snapshot", "out.svg", "--summary", "a.brd"],
            vec!["--snapshot", "out.svg", "--panel", "a.brd"],
        ] {
            let (code, out, err) = run_view(&args);
            assert_eq!(code, 2, "{args:?}");
            assert!(out.is_empty(), "{args:?}");
            assert!(err.contains("phoenix view"), "{args:?}");
        }
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("x.svg");
        let missing = dir.path().join("missing.brd");
        let (code, _, err) = run_view(&[
            "--snapshot",
            target.to_str().unwrap(),
            missing.to_str().unwrap(),
        ]);
        assert_eq!(code, 1);
        assert!(err.contains("PHOENIX-VIEW-001"), "{err}");
        assert!(!target.exists());
    }

    #[cfg(not(feature = "gui"))]
    #[test]
    fn without_the_gui_feature_the_window_explains_how_to_build_it() {
        let (code, out, err) = run_view(&["some.brd"]);
        assert_eq!(code, 1);
        assert!(out.is_empty());
        assert!(err.contains("PHOENIX-VIEW-008"), "{err}");
        assert!(err.contains("--features gui"), "{err}");
        let (_, _, err) = run_view(&["--lang", "fr"]);
        assert!(err.contains("La fenêtre n'est pas incluse"), "{err}");
    }
}
