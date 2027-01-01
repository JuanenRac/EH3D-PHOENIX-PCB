// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/ulp_sandbox.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! `phoenix ulp run --sandbox`: the program runs in a child process. These tests start the real
//! program and try, from programs written here, what a hostile program would try: read a file
//! outside the private folder, walk out of it with `..`, start a program, open a socket, read the
//! environment, run without end, fill the memory, nest without end, write too much and hand the
//! child a frame that is not one. Each must end with its own code, write nothing to the folder of
//! the person, and leave no private folder behind.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn phoenix() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_phoenix"))
}

struct Run {
    code: i32,
    out: String,
    err: String,
}

/// Runs the program with a temporary folder of its own as the temporary folder of the system, so
/// that the test can see that the private folder is gone.
fn run_in(cwd: &Path, temp: &Path, args: &[&str]) -> Run {
    let output = Command::new(phoenix())
        .args(args)
        .current_dir(cwd)
        .env("TMP", temp)
        .env("TEMP", temp)
        .env("TMPDIR", temp)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Run {
        code: output.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&output.stdout).into_owned(),
        err: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// A scene: the folder of the person, a folder for the temporary files of the system and one for
/// files that the person does not mean to share.
struct Scene {
    root: tempfile::TempDir,
}

impl Scene {
    fn new() -> Scene {
        let root = tempfile::tempdir().unwrap();
        for sub in ["work", "temp", "secret"] {
            fs::create_dir(root.path().join(sub)).unwrap();
        }
        Scene { root }
    }
    fn work(&self) -> PathBuf {
        self.root.path().join("work")
    }
    fn temp(&self) -> PathBuf {
        self.root.path().join("temp")
    }
    fn secret(&self) -> PathBuf {
        self.root.path().join("secret")
    }
    fn program(&self, text: &str) -> String {
        let path = self.root.path().join("p.ulp");
        fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_owned()
    }
    fn config(&self, text: &str) -> String {
        let path = self.root.path().join("c.cfg");
        fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_owned()
    }
    /// `phoenix ulp run --sandbox` with the work folder.
    fn sandbox(&self, extra: &[&str], program: &str) -> Run {
        let work = self.work();
        let mut args = vec!["ulp", "run", "--sandbox", "--dir", work.to_str().unwrap()];
        args.extend_from_slice(extra);
        args.push(program);
        run_in(self.root.path(), &self.temp(), &args)
    }
    fn nothing_left_behind(&self) {
        let left: Vec<_> = fs::read_dir(self.temp())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(left.is_empty(), "private folders left: {left:?}");
    }
    fn work_files(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.work())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

#[test]
fn a_list_of_names_that_the_sandbox_would_not_use_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let run = run_in(
        root.path(),
        root.path(),
        &["ulp", "run", "--sandbox", "--support", "list.cfg", "a.ulp"],
    );
    assert_eq!(run.code, 2, "{}{}", run.out, run.err);
    assert!(run.err.contains("--support"), "{}", run.err);
}

fn example(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/ulp")
        .join(name)
        .to_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_program_gives_the_same_bytes_in_the_sandbox_as_outside_it() {
    let scene = Scene::new();
    let program = example("math_table.ulp");
    let expected = example("math_table.expected");
    let plain = run_in(
        scene.root.path(),
        &scene.temp(),
        &["ulp", "run", "--expect", &expected, &program],
    );
    assert_eq!(plain.code, 0, "{}", plain.err);
    let boxed = scene.sandbox(&["--expect", &expected], &program);
    assert_eq!(boxed.code, 0, "{}", boxed.err);
    assert_eq!(boxed.out, plain.out);
    scene.nothing_left_behind();
}

#[test]
fn the_exit_code_of_the_program_is_the_one_of_the_run() {
    let scene = Scene::new();
    let program = scene.program("exit(2);\n");
    let run = scene.sandbox(&[], &program);
    assert_eq!(run.code, 1, "{}", run.err);
    scene.nothing_left_behind();
}

#[test]
fn the_files_that_a_program_makes_reach_the_folder_and_the_ones_it_only_reads_do_not_change() {
    let scene = Scene::new();
    fs::write(scene.work().join("in.txt"), "alpha\nbeta\n").unwrap();
    let program = scene.program(
        "string lines[];\nint n = fileread(lines, \"in.txt\");\noutput(\"out.txt\", \"wt\") {\n  printf(\"%d lines, first %s\\n\", n, lines[0]);\n}\n",
    );
    let run = scene.sandbox(&[], &program);
    assert_eq!(run.code, 0, "{}", run.err);
    assert_eq!(
        fs::read_to_string(scene.work().join("out.txt")).unwrap(),
        "2 lines, first alpha\n"
    );
    assert_eq!(
        fs::read_to_string(scene.work().join("in.txt")).unwrap(),
        "alpha\nbeta\n"
    );
    assert_eq!(scene.work_files(), ["in.txt", "out.txt"]);
    scene.nothing_left_behind();
}

#[test]
fn a_program_that_overwrites_its_input_changes_it_only_in_the_copy_that_is_given_back() {
    let scene = Scene::new();
    fs::write(scene.work().join("a.txt"), "old").unwrap();
    let program = scene.program("output(\"a.txt\", \"wt\") { printf(\"new\"); }\n");
    let run = scene.sandbox(&[], &program);
    assert_eq!(run.code, 0, "{}", run.err);
    assert_eq!(
        fs::read_to_string(scene.work().join("a.txt")).unwrap(),
        "new"
    );
    scene.nothing_left_behind();
}

#[test]
fn nothing_reaches_the_folder_when_the_run_fails() {
    let scene = Scene::new();
    let program = scene.program(
        "output(\"half.txt\", \"wt\") {\n  printf(\"x\");\n  int i = 0;\n  while (1) { i++; }\n}\n",
    );
    let config = scene.config("max_steps = 5000\n");
    let run = scene.sandbox(&["--config", &config], &program);
    assert_eq!(run.code, 1);
    assert!(run.err.contains("PHOENIX-ULP-025"), "{}", run.err);
    assert!(scene.work_files().is_empty());
    scene.nothing_left_behind();
}

#[test]
fn a_file_outside_the_private_folder_cannot_be_read_by_its_absolute_name() {
    let scene = Scene::new();
    let secret = scene.secret().join("secret.txt");
    fs::write(&secret, "do not read").unwrap();
    let name = secret.to_str().unwrap().replace('\\', "/");
    let program = scene.program(&format!(
        "string t;\nint n = fileread(t, \"{name}\");\noutput(\"leak.txt\", \"wt\") {{ printf(\"%s\", t); }}\n"
    ));
    let run = scene.sandbox(&[], &program);
    assert_eq!(run.code, 1, "{}", run.out);
    assert!(run.err.contains("PHOENIX-ULP-034"), "{}", run.err);
    assert!(scene.work_files().is_empty());
    scene.nothing_left_behind();
}

#[test]
fn a_file_cannot_be_reached_by_walking_up_out_of_the_folder() {
    let scene = Scene::new();
    fs::write(scene.secret().join("secret.txt"), "do not read").unwrap();
    for name in [
        "../secret/secret.txt",
        "..\\\\secret\\\\secret.txt",
        "sub/../../secret/secret.txt",
        "C:secret.txt",
        "~/secret.txt",
    ] {
        let program = scene.program(&format!(
            "string t;\nint n = fileread(t, \"{name}\");\nprintf(\"%d\", n);\n"
        ));
        let run = scene.sandbox(&[], &program);
        // On a system whose separator is the slash, a name with backslashes is one name that does not
        // exist: the read answers -1 and nothing is read, which is as safe as a refusal.
        let not_found = run.code == 0 && run.out.trim() == "-1";
        assert!(run.code != 0 || not_found, "{name}: {}", run.out);
        assert!(!run.out.contains("do not read"), "{name}");
    }
    scene.nothing_left_behind();
}

#[test]
fn a_program_cannot_start_a_program_or_sleep() {
    let scene = Scene::new();
    for text in [
        "system(\"echo hi > pwned.txt\");\n",
        "int r = system(\"cmd /c echo hi\");\n",
        "sleep(1000);\n",
    ] {
        let program = scene.program(text);
        let run = scene.sandbox(&[], &program);
        assert_eq!(run.code, 1, "{text}: {}", run.out);
        assert!(run.err.contains("PHOENIX-ULP-034"), "{text}: {}", run.err);
    }
    assert!(scene.work_files().is_empty());
    scene.nothing_left_behind();
}

#[test]
fn a_program_cannot_open_a_socket_or_read_the_environment() {
    let scene = Scene::new();
    for text in [
        "int s = socket(2, 1, 0);\n",
        "int c = connect(\"192.0.2.1\", 80);\n",
        "string u = httpget(\"http://192.0.2.1/\");\n",
        "string e = getenv(\"PATH\");\n",
        "string e = env(\"USERPROFILE\");\n",
        "string e = EAGLE_HOME;\n",
    ] {
        let program = scene.program(text);
        let run = scene.sandbox(&[], &program);
        assert_eq!(run.code, 1, "{text}: {}", run.out);
        assert!(
            run.err.contains("PHOENIX-ULP-03"),
            "{text}: stderr {}",
            run.err
        );
        assert!(run.out.is_empty(), "{text}");
    }
    scene.nothing_left_behind();
}

#[test]
fn a_run_without_end_is_stopped_by_the_steps_and_then_by_the_clock() {
    let scene = Scene::new();
    let program = scene.program("int i = 0;\nwhile (1) { i = 0; }\n");
    // the limit of steps ends it first
    let by_steps = scene.config("max_steps = 100000\n");
    let run = scene.sandbox(&["--config", &by_steps], &program);
    assert_eq!(run.code, 1);
    assert!(run.err.contains("PHOENIX-ULP-025"), "{}", run.err);
    // with the steps out of reach, the clock of the parent ends it
    let by_clock = scene.config("max_steps = 4000000000\nsandbox_wall_ms = 400\n");
    let started = std::time::Instant::now();
    let run = scene.sandbox(&["--config", &by_clock], &program);
    assert_eq!(run.code, 1);
    assert!(run.err.contains("PHOENIX-ULP-042"), "{}", run.err);
    assert!(started.elapsed().as_secs() < 30);
    scene.nothing_left_behind();
}

#[test]
fn a_program_that_fills_the_memory_nests_without_end_or_prints_too_much_is_stopped() {
    let scene = Scene::new();
    let config = scene.config(
        "max_memory_bytes = 100000\nmax_eval_depth = 50\nmax_output_bytes = 1000\nmax_array_elements = 1000\n",
    );
    for (text, code) in [
        (
            "string s = \"0123456789\";\nwhile (1) { s = s + s; }\n",
            "PHOENIX-ULP-026",
        ),
        (
            "int a[];\nint i;\nfor (i = 0; i < 100000; i++) a[i] = i;\n",
            "PHOENIX-ULP-026",
        ),
        (
            "int f(int n) { return f(n + 1); }\nint r = f(0);\n",
            "PHOENIX-ULP-027",
        ),
        (
            "int i;\nfor (i = 0; i < 5000; i++) printf(\"0123456789\");\n",
            "PHOENIX-ULP-028",
        ),
    ] {
        let program = scene.program(text);
        let run = scene.sandbox(&["--config", &config], &program);
        assert_eq!(run.code, 1, "{text}: {}", run.out);
        assert!(run.err.contains(code), "{text}: {}", run.err);
        assert!(run.out.is_empty(), "{text}");
    }
    scene.nothing_left_behind();
}

#[test]
fn a_program_cannot_write_more_files_or_bigger_files_than_the_limits_allow() {
    let scene = Scene::new();
    let config = scene.config("max_files = 3\nmax_file_bytes = 100\n");
    let big = scene.program(
        "output(\"big.txt\", \"wt\") { int i; for (i = 0; i < 50; i++) printf(\"0123456789\"); }\n",
    );
    let run = scene.sandbox(&["--config", &config], &big);
    assert_eq!(run.code, 1, "{}", run.out);
    assert!(run.err.contains("PHOENIX-ULP-028"), "{}", run.err);
    let many = scene.program(
        "int i;\nfor (i = 0; i < 10; i++) {\n  string n;\n  sprintf(n, \"f%d.txt\", i);\n  output(n, \"wt\") { printf(\"x\"); }\n}\n",
    );
    let run = scene.sandbox(&["--config", &config], &many);
    assert_eq!(run.code, 1, "{}", run.out);
    assert!(run.err.contains("PHOENIX-ULP-026"), "{}", run.err);
    assert!(scene.work_files().is_empty());
    scene.nothing_left_behind();
}

#[test]
fn a_folder_with_a_subfolder_a_big_file_or_too_many_files_is_not_copied_in() {
    let scene = Scene::new();
    let program = scene.program("printf(\"ran\");\n");
    fs::create_dir(scene.work().join("sub")).unwrap();
    let run = scene.sandbox(&[], &program);
    assert_eq!(run.code, 1, "{}", run.out);
    assert!(run.err.contains("PHOENIX-ULP-045"), "{}", run.err);
    assert!(run.out.is_empty());
    fs::remove_dir(scene.work().join("sub")).unwrap();
    fs::write(scene.work().join("big.bin"), vec![b'x'; 200]).unwrap();
    let config = scene.config("max_file_bytes = 100\n");
    let run = scene.sandbox(&["--config", &config], &program);
    assert_eq!(run.code, 1);
    assert!(run.err.contains("PHOENIX-ULP-045"), "{}", run.err);
    let config = scene.config("sandbox_folder_bytes = 100\nmax_file_bytes = 150\n");
    fs::write(scene.work().join("big.bin"), vec![b'x'; 140]).unwrap();
    let run = scene.sandbox(&["--config", &config], &program);
    assert_eq!(run.code, 1);
    assert!(run.err.contains("PHOENIX-ULP-045"), "{}", run.err);
    scene.nothing_left_behind();
}

#[test]
fn a_child_that_is_given_something_that_is_not_a_frame_refuses_it() {
    let scene = Scene::new();
    for input in [
        &b""[..],
        &b"hello\n"[..],
        &b"PHOENIX-ULP-SANDBOX 1\n5\nab"[..],
        &b"PHOENIX-ULP-SANDBOX 1\nmax_steps\nx"[..],
        &[0xff, 0xfe, 0x00][..],
    ] {
        let mut child = Command::new(phoenix())
            .args(["ulp", "sandbox-child", "p.ulp"])
            .current_dir(scene.root.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        {
            use std::io::Write;
            let _ = child.stdin.take().unwrap().write_all(input);
        }
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{input:?}");
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("PHOENIX-ULP-044"));
    }
}

#[test]
fn a_frame_whose_settings_are_not_valid_is_refused() {
    let scene = Scene::new();
    let mut child = Command::new(phoenix())
        .args(["ulp", "sandbox-child", "p.ulp"])
        .current_dir(scene.root.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        let settings = "max_steps = 0\n";
        let frame = format!(
            "PHOENIX-ULP-SANDBOX 1\n{}\n{settings}int a;\n",
            settings.len()
        );
        child
            .stdin
            .take()
            .unwrap()
            .write_all(frame.as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("PHOENIX-ULP-001"));
}

#[test]
fn every_run_leaves_a_line_in_the_log_with_the_hash_of_the_program_and_the_result() {
    let scene = Scene::new();
    let log = scene.root.path().join("sandbox.jsonl");
    let log_name = log.to_str().unwrap();
    let ok = scene.program("printf(\"hi\\n\");\n");
    let run = scene.sandbox(&["--sandbox-log", log_name], &ok);
    assert_eq!(run.code, 0, "{}", run.err);
    let bad = scene.program("system(\"x\");\n");
    let work = scene.work();
    let run = run_in(
        scene.root.path(),
        &scene.temp(),
        &[
            "ulp",
            "run",
            "--sandbox",
            "--dir",
            work.to_str().unwrap(),
            "--sandbox-log",
            log_name,
            "--time",
            "86400",
            &bad,
            "--",
            "one",
        ],
    );
    assert_eq!(run.code, 1);
    let lines: Vec<serde_json::Value> = fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["format"], "phoenix-ulp-sandbox-log/1");
    assert_eq!(lines[0]["result"], "finished");
    assert_eq!(lines[0]["exit_code"], 0);
    assert_eq!(lines[0]["output_bytes"], 3);
    assert_eq!(
        lines[0]["program_sha256"],
        // the hash of the text of the program
        {
            use sha2::{Digest, Sha256};
            let digest = Sha256::digest("printf(\"hi\\n\");\n".as_bytes());
            digest
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        }
    );
    assert_eq!(lines[1]["result"], "finished");
    assert_eq!(lines[1]["exit_code"], 1);
    assert_eq!(lines[1]["time"], 86400);
    assert_eq!(lines[1]["arguments"][0], "one");
    assert_ne!(lines[0]["program_sha256"], lines[1]["program_sha256"]);
    assert!(lines[1]["limits"]["sandbox_wall_ms"].as_u64().unwrap() > 0);
    // the log names no private folder
    let text = fs::read_to_string(&log).unwrap();
    assert_eq!(text.matches("phoenix-ulp-").count(), 2, "{text}");
    scene.nothing_left_behind();
}

#[test]
fn a_stop_by_the_sandbox_is_in_the_log_with_its_code() {
    let scene = Scene::new();
    let log = scene.root.path().join("sandbox.jsonl");
    let program = scene.program("while (1) { }\n");
    let config = scene.config("max_steps = 4000000000\nsandbox_wall_ms = 300\n");
    let run = scene.sandbox(
        &["--config", &config, "--sandbox-log", log.to_str().unwrap()],
        &program,
    );
    assert_eq!(run.code, 1);
    let line: serde_json::Value =
        serde_json::from_str(fs::read_to_string(&log).unwrap().lines().next().unwrap()).unwrap();
    assert_eq!(line["result"], "PHOENIX-ULP-042");
    assert!(line["exit_code"].is_null());
}

#[test]
fn the_messages_of_the_sandbox_come_in_the_language_asked_for() {
    let scene = Scene::new();
    let program = scene.program("while (1) { }\n");
    let config = scene.config("max_steps = 4000000000\nsandbox_wall_ms = 300\n");
    let run = scene.sandbox(&["--config", &config, "--lang", "pt"], &program);
    assert!(run.err.contains("PHOENIX-ULP-042"), "{}", run.err);
    assert!(run.err.contains("excedeu o seu tempo"), "{}", run.err);
}

#[test]
fn a_program_with_problems_of_reading_is_refused_in_the_child_too() {
    let scene = Scene::new();
    let program = scene.program("int a = ;\n");
    let run = scene.sandbox(&[], &program);
    assert_eq!(run.code, 1);
    assert!(run.err.contains("PHOENIX-ULP-039"), "{}", run.err);
    scene.nothing_left_behind();
}

#[test]
fn a_hostile_program_text_does_not_take_the_sandbox_down() {
    let scene = Scene::new();
    let deep_parens = format!("int a = {}1{};\n", "(".repeat(5000), ")".repeat(5000));
    let long_string = format!("string s = \"{}\";\n", "x".repeat(200_000));
    let many_blocks = "{".repeat(20_000);
    for text in [
        deep_parens,
        long_string,
        many_blocks,
        "\u{0}\u{1}\u{2}".to_owned(),
        "#include \"../secret/x.ulp\"\n".to_owned(),
        "#include \"C:/Windows/win.ini\"\n".to_owned(),
        "int a = 9223372036854775807 + 1;\n".to_owned(),
        "int a = 1 / 0;\n".to_owned(),
    ] {
        let program = scene.program(&text);
        let run = scene.sandbox(&[], &program);
        assert_eq!(run.code, 1, "{:.40}: {}", text, run.out);
        assert!(
            run.err.contains("PHOENIX-ULP-"),
            "{:.40}: {}",
            text,
            run.err
        );
    }
    scene.nothing_left_behind();
}

#[test]
fn the_sandbox_is_not_on_unless_it_is_asked_for() {
    // without --sandbox a program runs in the process of the caller and no private folder is made
    let scene = Scene::new();
    let program = scene.program("printf(\"x\");\n");
    let run = run_in(scene.root.path(), &scene.temp(), &["ulp", "run", &program]);
    assert_eq!(run.code, 0, "{}", run.err);
    scene.nothing_left_behind();
}
