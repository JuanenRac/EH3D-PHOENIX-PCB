// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/ai.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! `phoenix ai`: the bounded assistance. These tests start the real program, with a provider that
//! is the same program in a mode made for the tests (`ai selftest-bridge`); nothing is run against
//! a service and nothing opens a connection. They check that the assistance is off by default, that
//! nothing is sent without the confirmation code of the exact data, that the key reaches the
//! provider but never the screen, the log or the proposal, and that a provider that is slow, loud,
//! broken or asks for something that is not allowed gives nothing.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const KEY: &str = "sk-test-KEY-0123456789";

fn phoenix() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_phoenix"))
}

struct Run {
    code: i32,
    out: String,
    err: String,
}

fn run(args: &[&str]) -> Run {
    let output = Command::new(phoenix())
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Run {
        code: output.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&output.stdout).into_owned(),
        err: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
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
    /// A settings file whose provider is this program in the mode `mode` of the bridge of the
    /// tests, with a key and a log, and `extra` lines.
    fn config(&self, mode: &str, extra: &str) -> String {
        let key = self.path("key.txt");
        fs::write(&key, format!("{KEY}\n")).unwrap();
        let text = format!(
            "provider = command\ncommand = {}\narg = ai\narg = selftest-bridge\narg = {mode}\nkey_file = {key}\nlog_file = {}\n{extra}\n",
            phoenix().to_str().unwrap(),
            self.path("log.jsonl"),
        );
        let path = self.path("ai.cfg");
        fs::write(&path, text).unwrap();
        path
    }
    fn log(&self) -> String {
        fs::read_to_string(self.path("log.jsonl")).unwrap_or_default()
    }
}

/// The confirmation code that `preview` prints: the last line of its output.
fn code_of(preview: &Run) -> String {
    preview.out.lines().last().unwrap().trim().to_owned()
}

fn nothing_of_the_key(runs: &[&Run], scene: &Scene) {
    for r in runs {
        assert!(!r.out.contains(KEY), "{}", r.out);
        assert!(!r.err.contains(KEY), "{}", r.err);
    }
    assert!(!scene.log().contains(KEY));
}

#[test]
fn the_assistance_is_off_by_default_and_asks_nothing() {
    let scene = Scene::new();
    let empty = scene.path("empty.cfg");
    fs::write(&empty, "# nothing\n").unwrap();
    let status = run(&["ai", "status", "--config", &empty]);
    assert_eq!(status.code, 0, "{}", status.err);
    assert!(status.out.contains("provider = off"), "{}", status.out);
    let preview = run(&["ai", "preview", "--task", "hello", "--config", &empty]);
    assert_eq!(preview.code, 0, "{}", preview.err);
    assert!(preview.out.contains("Nothing was sent."));
    assert!(preview.out.contains("\"task\":\"hello\""));
    let ask = run(&[
        "ai",
        "ask",
        "--task",
        "hello",
        "--confirm",
        &code_of(&preview),
        "--config",
        &empty,
    ]);
    assert_eq!(ask.code, 1);
    assert!(ask.err.contains("PHOENIX-AI-001"), "{}", ask.err);
    // the settings that ship are off too
    let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/ai.cfg");
    let status = run(&["ai", "status", "--config", shipped.to_str().unwrap()]);
    assert!(status.out.contains("provider = off"), "{}", status.out);
}

#[test]
fn nothing_is_sent_without_the_code_of_the_exact_data() {
    let scene = Scene::new();
    let config = scene.config("reply", "");
    let preview = run(&["ai", "preview", "--task", "check", "--config", &config]);
    assert_eq!(preview.code, 0, "{}", preview.err);
    let code = code_of(&preview);
    assert_eq!(code.len(), 12, "{}", preview.out);
    for args in [
        vec!["ai", "ask", "--task", "check", "--config", &config],
        vec![
            "ai",
            "ask",
            "--task",
            "check",
            "--confirm",
            "000000000000",
            "--config",
            &config,
        ],
        vec![
            "ai",
            "ask",
            "--task",
            "check another",
            "--confirm",
            &code,
            "--config",
            &config,
        ],
    ] {
        let ask = run(&args);
        assert_eq!(ask.code, 1, "{args:?}");
        assert!(ask.err.contains("PHOENIX-AI-002"), "{}", ask.err);
        assert!(ask.err.contains("Nothing was sent."), "{}", ask.err);
    }
    // the provider was never started: its log does not exist
    assert_eq!(scene.log(), "");
}

#[test]
fn a_confirmed_operation_reaches_the_provider_with_the_key_and_an_empty_environment() {
    let scene = Scene::new();
    let config = scene.config("reply", "");
    let preview = run(&["ai", "preview", "--task", "check", "--config", &config]);
    let proposal = scene.path("proposal.json");
    let ask = run(&[
        "ai",
        "ask",
        "--task",
        "check",
        "--confirm",
        &code_of(&preview),
        "--out",
        &proposal,
        "--config",
        &config,
        "--lang",
        "pt",
    ]);
    assert_eq!(ask.code, 0, "{}", ask.err);
    assert!(ask.out.contains("Proposta a rever"), "{}", ask.out);
    assert!(ask.out.contains("key yes"), "{}", ask.out);
    // the environment of the provider holds the key and little else
    let variables: usize = ask
        .out
        .split(" variables")
        .next()
        .unwrap()
        .rsplit(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(variables <= 3, "{variables} variables");
    let written = fs::read_to_string(&proposal).unwrap();
    assert!(written.contains("\"applied\": false"), "{written}");
    // a proposal is never written over
    let again = run(&[
        "ai",
        "ask",
        "--task",
        "check",
        "--confirm",
        &code_of(&preview),
        "--out",
        &proposal,
        "--config",
        &config,
    ]);
    assert_eq!(again.code, 1);
    assert!(again.err.contains("PHOENIX-AI-010"), "{}", again.err);
    // the log holds one line per sent operation, with a hash and no data
    let log = scene.log();
    assert_eq!(log.lines().count(), 2, "{log}");
    assert!(log.contains("payload_sha256"));
    assert!(!log.contains("check"));
    nothing_of_the_key(&[&ask, &again], &scene);
    assert!(!written.contains(KEY));
}

#[test]
fn a_provider_that_prints_the_key_to_its_error_output_does_not_show_it() {
    let scene = Scene::new();
    let config = scene.config("leak", "");
    let preview = run(&["ai", "preview", "--task", "check", "--config", &config]);
    let ask = run(&[
        "ai",
        "ask",
        "--task",
        "check",
        "--confirm",
        &code_of(&preview),
        "--config",
        &config,
    ]);
    assert_eq!(ask.code, 1);
    assert!(ask.err.contains("PHOENIX-AI-004"), "{}", ask.err);
    assert!(ask.out.is_empty());
    nothing_of_the_key(&[&preview, &ask], &scene);
    assert!(scene.log().contains("PHOENIX-AI-004"));
}

#[test]
fn a_provider_that_is_slow_loud_broken_or_asks_for_a_job_gives_nothing() {
    for (mode, extra, code) in [
        ("slow", "timeout_ms = 400", "PHOENIX-AI-005"),
        ("big", "max_reply_bytes = 1024", "PHOENIX-AI-006"),
        ("invalid", "", "PHOENIX-AI-006"),
        ("job", "", "PHOENIX-AI-006"),
        ("nothing-like-it", "", "PHOENIX-AI-004"),
    ] {
        let scene = Scene::new();
        let config = scene.config(mode, extra);
        let preview = run(&["ai", "preview", "--task", "check", "--config", &config]);
        let proposal = scene.path("proposal.json");
        let ask = run(&[
            "ai",
            "ask",
            "--task",
            "check",
            "--confirm",
            &code_of(&preview),
            "--out",
            &proposal,
            "--config",
            &config,
        ]);
        assert_eq!(ask.code, 1, "{mode}");
        assert!(ask.err.contains(code), "{mode}: {}", ask.err);
        assert!(ask.out.is_empty(), "{mode}");
        assert!(!Path::new(&proposal).exists(), "{mode}");
        assert!(scene.log().contains(code), "{mode}");
    }
}

#[test]
fn a_rule_suggestion_is_written_down_and_never_applied() {
    let scene = Scene::new();
    let config = scene.config("rule", "");
    let preview = run(&["ai", "preview", "--task", "gaps", "--config", &config]);
    let ask = run(&[
        "ai",
        "ask",
        "--task",
        "gaps",
        "--confirm",
        &code_of(&preview),
        "--config",
        &config,
    ]);
    assert_eq!(ask.code, 0, "{}", ask.err);
    assert!(ask.out.contains("min_clearance = 150000 nm"), "{}", ask.out);
}

#[test]
fn the_simulated_provider_answers_on_this_computer() {
    let scene = Scene::new();
    let config = scene.path("sim.cfg");
    fs::write(&config, "provider = simulated\n").unwrap();
    let preview = run(&["ai", "preview", "--task", "abc", "--config", &config]);
    let ask = run(&[
        "ai",
        "ask",
        "--task",
        "abc",
        "--confirm",
        &code_of(&preview),
        "--config",
        &config,
        "--lang",
        "de",
    ]);
    assert_eq!(ask.code, 0, "{}", ask.err);
    assert!(ask.out.contains("Vorschlag zur Prüfung"), "{}", ask.out);
    assert!(ask.out.contains("3 characters"), "{}", ask.out);
}

#[test]
fn a_key_inside_a_repository_and_a_key_in_the_settings_are_refused() {
    let scene = Scene::new();
    let repo = scene.dir.path().join("repo");
    fs::create_dir_all(repo.join(".git")).unwrap();
    let key = repo.join("key.txt");
    fs::write(&key, KEY).unwrap();
    let config = scene.path("c.cfg");
    fs::write(
        &config,
        format!(
            "provider = command\ncommand = {}\narg = ai\narg = selftest-bridge\narg = reply\nkey_file = {}\n",
            phoenix().to_str().unwrap(),
            key.to_str().unwrap()
        ),
    )
    .unwrap();
    let preview = run(&["ai", "preview", "--task", "x", "--config", &config]);
    let ask = run(&[
        "ai",
        "ask",
        "--task",
        "x",
        "--confirm",
        &code_of(&preview),
        "--config",
        &config,
    ]);
    assert_eq!(ask.code, 1);
    assert!(ask.err.contains("PHOENIX-AI-008"), "{}", ask.err);
    nothing_of_the_key(&[&preview, &ask], &scene);
    let inline = scene.path("inline.cfg");
    fs::write(&inline, format!("api_key = {KEY}\n")).unwrap();
    let status = run(&["ai", "status", "--config", &inline]);
    assert_eq!(status.code, 2);
    assert!(status.err.contains("PHOENIX-AI-007"), "{}", status.err);
    nothing_of_the_key(&[&status], &scene);
}

#[test]
fn only_counts_of_a_board_can_leave() {
    let scene = Scene::new();
    let config = scene.path("sim.cfg");
    fs::write(&config, "provider = simulated\n").unwrap();
    let board = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/guides/bom_four.brd");
    let board = board.to_str().unwrap();
    let preview = run(&[
        "ai", "preview", "--task", "x", "--board", board, "--config", &config,
    ]);
    assert_eq!(preview.code, 0, "{}", preview.err);
    assert!(preview.out.contains("\"board\":{"), "{}", preview.out);
    assert!(preview.out.contains("\"components\":"), "{}", preview.out);
    // none of the names, values or files of the board is in what would leave
    for secret in ["R1", "R2", "R0805", "10k", "guide", "bom_four"] {
        assert!(!preview.out.contains(secret), "{secret}: {}", preview.out);
    }
    // a file that is not a board is told, and nothing is sent
    let broken = scene.path("board.json");
    fs::write(&broken, "not a board").unwrap();
    let bad = run(&[
        "ai", "preview", "--task", "x", "--board", &broken, "--config", &config,
    ]);
    assert_eq!(bad.code, 1);
    assert!(bad.err.contains("PHOENIX-AI-009"), "{}", bad.err);
}

#[test]
fn a_wrong_use_ends_with_2_and_shows_the_usage() {
    for args in [
        vec!["ai"],
        vec!["ai", "send"],
        vec!["ai", "preview"],
        vec!["ai", "preview", "--task", ""],
        vec!["ai", "status", "--task", "x"],
    ] {
        let found = run(&args);
        assert_eq!(found.code, 2, "{args:?}");
        assert!(found.err.contains("phoenix ai"), "{}", found.err);
    }
}
