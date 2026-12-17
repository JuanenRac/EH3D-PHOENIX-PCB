// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ulp/tests/each_function.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! One program for each function that the evaluator runs, with its exact output, and a guard that
//! every name the evaluator runs is called by a program of the examples, of the starter kit or of
//! these tests: a function added to the evaluator without a test fails here.

use std::fs;
use std::path::Path;

use eh3d_phoenix_ulp::builtins::{PURE, WITH_VARIABLES};
use eh3d_phoenix_ulp::{run_source_with, RunEnv, Support, UlpSettings, World};

fn run(text: &str, settings: &UlpSettings) -> String {
    match run_source_with(
        text,
        settings,
        &Support::shipped(),
        World::default(),
        &RunEnv::default(),
    ) {
        Ok(o) => o.output,
        Err(e) => panic!("{e}\n{text}"),
    }
}

/// A function, a program that calls it and the output the program must give.
const CASES: &[(&str, &str, &str)] = &[
    ("acos", "printf(\"%.3f\", acos(0.5));", "1.047"),
    ("asin", "printf(\"%.3f\", asin(0.5));", "0.524"),
    ("atan", "printf(\"%.3f\", atan(1.0));", "0.785"),
    ("ceil", "printf(\"%d %d\", ceil(1.2), ceil(-1.2));", "2 -1"),
    (
        "cos",
        "printf(\"%.3f %.3f\", cos(0.0), cos(PI));",
        "1.000 -1.000",
    ),
    (
        "exp",
        "printf(\"%.3f %.3f\", exp(0.0), exp(1.0));",
        "1.000 2.718",
    ),
    (
        "floor",
        "printf(\"%d %d\", floor(1.8), floor(-1.5));",
        "1 -2",
    ),
    ("frac", "printf(\"%.3f\", frac(2.25));", "0.250"),
    (
        "log",
        "printf(\"%.3f %.3f\", log(1.0), log(exp(2.0)));",
        "0.000 2.000",
    ),
    ("log10", "printf(\"%.3f\", log10(1000.0));", "3.000"),
    ("max", "printf(\"%d %d\", max(2, 5), max(-2, -5));", "5 -2"),
    ("min", "printf(\"%d %d\", min(2, 5), min(-2, -5));", "2 -5"),
    ("pow", "printf(\"%.3f\", pow(2.0, 10.0));", "1024.000"),
    (
        "trunc",
        "printf(\"%d %d\", trunc(1.9), trunc(-1.9));",
        "1 -1",
    ),
    (
        "sin",
        "printf(\"%.3f %.3f\", sin(0.0), sin(PI / 2));",
        "0.000 1.000",
    ),
    ("tan", "printf(\"%.3f\", tan(PI / 4));", "1.000"),
    ("u2inch", "printf(\"%.3f\", u2inch(25400000));", "1.000"),
    ("u2mic", "printf(\"%.3f\", u2mic(1500));", "1.500"),
    ("inch2u", "printf(\"%d\", inch2u(1.0));", "25400000"),
    ("mic2u", "printf(\"%d\", mic2u(2.0));", "2000"),
    ("mil2u", "printf(\"%d\", mil2u(1.0));", "25400"),
    (
        "isalnum",
        "printf(\"%d %d %d\", isalnum('a') != 0, isalnum('7') != 0, isalnum('-') != 0);",
        "1 1 0",
    ),
    (
        "islower",
        "printf(\"%d %d\", islower('a') != 0, islower('A') != 0);",
        "1 0",
    ),
    (
        "ispunct",
        "printf(\"%d %d\", ispunct('!') != 0, ispunct('a') != 0);",
        "1 0",
    ),
    (
        "isxdigit",
        "printf(\"%d %d\", isxdigit('f') != 0, isxdigit('g') != 0);",
        "1 0",
    ),
    (
        "isgraph",
        "printf(\"%d %d\", isgraph('a') != 0, isgraph(' ') != 0);",
        "1 0",
    ),
    (
        "isprint",
        "printf(\"%d %d\", isprint(' ') != 0, isprint('\\n') != 0);",
        "1 0",
    ),
    (
        "iscntrl",
        "printf(\"%d %d\", iscntrl('\\n') != 0, iscntrl('a') != 0);",
        "1 0",
    ),
    ("strlwr", "printf(\"%s\", strlwr(\"AbC\"));", "abc"),
    (
        "strrstr",
        "printf(\"%d %d\", strrstr(\"abcb\", \"b\"), strrstr(\"abc\", \"z\"));",
        "3 -1",
    ),
    ("language", "printf(\"%s\", language());", "en"),
];

#[test]
fn each_of_these_functions_gives_its_output() {
    let settings = UlpSettings::default();
    for (name, program, expected) in CASES {
        assert!(program.contains(&format!("{name}(")), "{name}");
        assert_eq!(run(program, &settings), *expected, "{name}: {program}");
    }
}

#[test]
fn filetime_answers_minus_one_for_a_file_that_is_not_there_and_a_time_for_one_that_is() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "x").unwrap();
    let settings = UlpSettings {
        file_dir: dir.path().to_str().unwrap().to_owned(),
        ..UlpSettings::default()
    };
    let out = run(
        "printf(\"%d %d\", filetime(\"none.txt\"), filetime(\"a.txt\") > 1000000000);",
        &settings,
    );
    assert_eq!(out, "-1 1");
}

/// Every name that the evaluator runs as a function.
fn names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = PURE.iter().chain(WITH_VARIABLES).copied().collect();
    names.extend([
        "printf",
        "exit",
        "output",
        "library",
        "time",
        "t2string",
        "t2year",
        "t2month",
        "t2day",
        "t2hour",
        "t2minute",
        "t2second",
        "t2dayofweek",
        "sort",
        "fileread",
        "fileglob",
        "filesize",
        "filetime",
        "country",
        "language",
    ]);
    names.sort_unstable();
    names.dedup();
    names
}

fn text_of(dir: &Path, extensions: &[&str], into: &mut String) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let wanted = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| extensions.contains(&e));
        if wanted {
            if let Ok(text) = fs::read_to_string(&path) {
                into.push_str(&text);
                into.push('\n');
            }
        }
    }
}

#[test]
fn every_function_the_evaluator_runs_is_called_by_some_test_program() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut corpus = String::new();
    text_of(&root.join("../../examples/ulp"), &["ulp"], &mut corpus);
    text_of(&root.join("../../kit/ulp"), &["ulp"], &mut corpus);
    text_of(&root.join("tests"), &["rs"], &mut corpus);
    let names = names();
    assert!(names.len() > 80, "{}", names.len());
    let missing: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| {
            let call = format!("{name}(");
            !corpus.match_indices(&call).any(|(at, _)| {
                // a call, not the tail of a longer name
                corpus[..at]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
            })
        })
        .collect();
    assert!(missing.is_empty(), "no program calls: {missing:?}");
}
