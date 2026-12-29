// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/ulp_design.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! `phoenix ulp run --design-out`: a user program that ends with `exit("<commands>")` asks for a
//! change of the design. It is refused unless the settings allow it; when they do, the commands
//! are applied to a copy of the board as one reversible step and the result goes to a new file.

use std::fs;
use std::path::{Path, PathBuf};

use eh3d_phoenix_cli::run;

fn command(args: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn board() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/guides/bom_four.brd")
        .to_str()
        .unwrap()
        .to_owned()
}

struct Scene {
    dir: tempfile::TempDir,
}

impl Scene {
    fn new() -> Scene {
        Scene {
            dir: tempfile::tempdir().unwrap(),
        }
    }
    fn path(&self, name: &str) -> String {
        self.dir.path().join(name).to_str().unwrap().to_owned()
    }
    fn file(&self, name: &str, text: &str) -> String {
        let path = self.path(name);
        fs::write(&path, text).unwrap();
        path
    }
    fn config(&self, allow: u8) -> String {
        self.file("ulp.cfg", &format!("allow_design_changes = {allow}\n"))
    }
    fn program(&self, name: &str, commands: &str) -> String {
        self.file(name, &format!("exit(\"{commands}\");\n"))
    }
}

#[test]
fn the_shipped_settings_keep_the_design_changes_off() {
    let shipped = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../config/ulp.cfg");
    let text = fs::read_to_string(shipped).unwrap();
    assert!(
        text.lines().any(|l| l.trim() == "allow_design_changes = 0"),
        "the line is not there"
    );
}

#[test]
fn a_program_that_asks_for_a_change_is_refused_while_the_setting_is_off() {
    let scene = Scene::new();
    let program = scene.program("move.ulp", "MOVE R1 (7 6);");
    let target = scene.path("changed.json");
    let (code, _, err) = command(&[
        "ulp",
        "run",
        "--config",
        &scene.config(0),
        "--board",
        &board(),
        "--design-out",
        &target,
        &program,
    ]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("denied"), "{err}");
    assert!(!Path::new(&target).exists());
}

#[test]
fn without_design_out_the_request_is_reported_and_nothing_is_applied() {
    let scene = Scene::new();
    let program = scene.program("move.ulp", "MOVE R1 (7 6);");
    let (code, out, err) = command(&[
        "ulp",
        "run",
        "--config",
        &scene.config(1),
        "--board",
        &board(),
        &program,
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(out.is_empty());
    assert!(err.contains("nothing was changed"), "{err}");
}

#[test]
fn the_commands_are_applied_to_a_copy_as_a_checked_step_and_the_board_is_not_touched() {
    let scene = Scene::new();
    let config = scene.config(1);
    let before = fs::read(board()).unwrap();
    let moved = scene.path("moved.json");
    let same = scene.path("same.json");
    let (code, out, err) = command(&[
        "ulp",
        "run",
        "--config",
        &config,
        "--board",
        &board(),
        "--design-out",
        &moved,
        &scene.program("a.ulp", "MOVE R1 (7 6);"),
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(out.is_empty());
    assert!(err.contains("the undo was checked"), "{err}");
    // a command that puts the part where it already is gives the board as it was
    let (code, _, err) = command(&[
        "ulp",
        "run",
        "--config",
        &config,
        "--board",
        &board(),
        "--design-out",
        &same,
        &scene.program("b.ulp", "MOVE R1 (6 6);"),
    ]);
    assert_eq!(code, 0, "{err}");
    let (moved_text, same_text) = (fs::read(&moved).unwrap(), fs::read(&same).unwrap());
    assert_ne!(moved_text, same_text);
    for text in [&moved_text, &same_text] {
        assert!(serde_json::from_slice::<serde_json::Value>(text).is_ok());
    }
    // the board that was read is as it was, and a file that is there is never written over
    assert_eq!(fs::read(board()).unwrap(), before);
    let (code, _, err) = command(&[
        "ulp",
        "run",
        "--config",
        &config,
        "--board",
        &board(),
        "--design-out",
        &moved,
        &scene.program("c.ulp", "MOVE R2 (1 1);"),
    ]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(fs::read(&moved).unwrap(), moved_text);
}

#[test]
fn commands_that_fail_change_nothing_and_write_nothing() {
    let scene = Scene::new();
    let config = scene.config(1);
    for commands in ["MOVE R9 (1 1);", "MOVE R1 (7 6); MOVE R9 (1 1);"] {
        let target = scene.path("never.json");
        let (code, _, err) = command(&[
            "ulp",
            "run",
            "--config",
            &config,
            "--board",
            &board(),
            "--design-out",
            &target,
            &scene.program("bad.ulp", commands),
        ]);
        assert_eq!(code, 1, "{commands}: {err}");
        assert!(
            err.contains("the design was not changed"),
            "{commands}: {err}"
        );
        assert!(!Path::new(&target).exists(), "{commands}");
    }
}

/// `ulp run` on a board with the design changes switched on.
fn step(scene: &Scene, config: &str, board: &str, commands: &str, more: &[&str]) -> (i32, String) {
    let program = scene.program("step.ulp", commands);
    let mut args = vec!["ulp", "run", "--config", config, "--board", board];
    args.extend_from_slice(more);
    args.push(&program);
    let (code, _, err) = command(&args);
    (code, err)
}

fn value(path: &str) -> serde_json::Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn a_step_is_taken_back_with_its_record() {
    let scene = Scene::new();
    let config = scene.config(1);
    let (changed, record) = (scene.path("changed.json"), scene.path("undo.json"));
    // the same step twice from the board of the example: one that changes nothing is the
    // board as the model writes it
    let same = scene.path("same.json");
    let (code, err) = step(
        &scene,
        &config,
        &board(),
        "MOVE R1 (6 6);",
        &["--design-out", &same],
    );
    assert_eq!(code, 0, "{err}");
    let (code, err) = step(
        &scene,
        &config,
        &same,
        "MOVE R1 (7 6); ROTATE R90 R1; VALUE R1 '22k'; NAME R1 R10;",
        &["--design-out", &changed, "--undo-out", &record],
    );
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("1 objects changed"), "{err}");
    let back = scene.path("back.json");
    let (code, _, err) = command(&[
        "ulp",
        "undo",
        "--board",
        &changed,
        "--undo",
        &record,
        "--design-out",
        &back,
    ]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(value(&back), value(&same));
    // the record is of the board the step left and of no other
    let never = scene.path("never.json");
    let (code, _, err) = command(&[
        "ulp",
        "undo",
        "--board",
        &same,
        "--undo",
        &record,
        "--design-out",
        &never,
    ]);
    assert_eq!(code, 1, "{err}");
    assert!(!Path::new(&never).exists());
}

#[test]
fn a_program_deletes_draws_and_wires_and_the_step_is_taken_back() {
    let scene = Scene::new();
    let config = scene.config(1);
    // the board as the model writes it
    let same = scene.path("same.json");
    let (code, err) = step(
        &scene,
        &config,
        &board(),
        "MOVE R1 (6 6);",
        &["--design-out", &same],
    );
    assert_eq!(code, 0, "{err}");
    let (changed, record) = (scene.path("changed.json"), scene.path("undo.json"));
    let (code, err) = step(
        &scene,
        &config,
        &same,
        "DELETE R2; LAYER Top; WIRE 'NEW' 0.3 (1 1) (5 1); VIA 'NEW' 0.8 (5 1); \
         LAYER tPlace; TEXT 'new' (1 1);",
        &["--design-out", &changed, "--undo-out", &record],
    );
    assert_eq!(code, 0, "{err}");
    let after = value(&changed);
    assert_eq!(after["components"].as_object().unwrap().len(), 3);
    assert_eq!(after["tracks"].as_object().unwrap().len(), 1);
    assert_eq!(after["vias"].as_object().unwrap().len(), 1);
    let back = scene.path("back.json");
    let (code, _, err) = command(&[
        "ulp",
        "undo",
        "--board",
        &changed,
        "--undo",
        &record,
        "--design-out",
        &back,
    ]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(fs::read(&back).unwrap(), fs::read(&same).unwrap());
}

#[test]
fn the_commands_of_a_program_reach_no_file() {
    let scene = Scene::new();
    let config = scene.config(1);
    let target = scene.path("never.json");
    let record = scene.path("never-undo.json");
    for commands in ["WRITE 'x.json';", "OPEN 'x.json';", "SCRIPT 'x.scr';"] {
        let (code, err) = step(
            &scene,
            &config,
            &board(),
            commands,
            &["--design-out", &target, "--undo-out", &record],
        );
        assert_eq!(code, 1, "{commands}: {err}");
        assert!(
            err.contains("the design was not changed"),
            "{commands}: {err}"
        );
        assert!(!Path::new(&target).exists(), "{commands}");
        assert!(!Path::new(&record).exists(), "{commands}");
    }
}

#[test]
fn more_changes_than_the_ceiling_change_nothing() {
    let scene = Scene::new();
    let config = scene.file(
        "low.cfg",
        "allow_design_changes = 1\nmax_design_changes = 1\n",
    );
    let target = scene.path("never.json");
    let (code, err) = step(
        &scene,
        &config,
        &board(),
        "MOVE R1 (7 6); MOVE R2 (1 1);",
        &["--design-out", &target],
    );
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("max_design_changes"), "{err}");
    assert!(!Path::new(&target).exists());
}

#[test]
fn undo_needs_its_three_files_and_no_program() {
    let (code, _, err) = command(&["ulp", "undo", "--board", &board()]);
    assert_eq!(code, 2, "{err}");
    let scene = Scene::new();
    let program = scene.program("move.ulp", "MOVE R1 (7 6);");
    let record = scene.path("u.json");
    let (code, _, err) = command(&["ulp", "run", "--undo-out", &record, &program]);
    assert_eq!(code, 2, "{err}");
}

#[test]
fn design_out_needs_a_board_and_refuses_the_sandbox() {
    let scene = Scene::new();
    let program = scene.program("move.ulp", "MOVE R1 (7 6);");
    let target = scene.path("x.json");
    let (code, _, err) = command(&["ulp", "run", "--design-out", &target, &program]);
    assert_eq!(code, 2, "{err}");
    let (code, _, err) = command(&[
        "ulp",
        "run",
        "--sandbox",
        "--board",
        &board(),
        "--design-out",
        &target,
        &program,
    ]);
    assert_eq!(code, 2, "{err}");
    assert!(!Path::new(&target).exists());
}
