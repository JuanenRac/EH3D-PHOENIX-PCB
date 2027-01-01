// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ulp/tests/syntax_gaps.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Shapes of the language that real programs write and that the reader once refused: texts one
//! after the other in `#usage`, `f(void)`, `enum`, `numeric` arrays, `int(x)` as a conversion, a
//! walk over a single statement, a backslash before a character that is no escape, a text that
//! goes on in the next line, and the mark that ends a file on old systems. Each program is
//! written for this test.

use eh3d_phoenix_ulp::{analyse, parse, run_source, Support, UlpSettings, World};

fn out(text: &str) -> String {
    match run_source(
        text,
        &UlpSettings::default(),
        &Support::shipped(),
        World::default(),
    ) {
        Ok(o) => o.output,
        Err(e) => panic!("{e}\n{text}"),
    }
}

fn clean(text: &str) {
    let parsed = parse(text, &UlpSettings::default()).unwrap();
    assert!(
        parsed.problems.list.is_empty(),
        "{:?}\n{text}",
        parsed.problems.list
    );
}

#[test]
fn usage_texts_one_after_the_other_are_one_text() {
    clean("#usage \"en: first\\n\"\n       \"de: second\\n\",\n       \"es: third\"\n#require 6.0\nint a = 1;\n");
}

#[test]
fn void_parameters_enums_and_numeric_arrays() {
    assert_eq!(
        out("enum { RED, GREEN = 5, BLUE };\nint two(void) { return 2; }\nnumeric string list[];\nprintf(\"%d %d %d %d\\n\", RED, GREEN, BLUE, two());"),
        "0 5 6 2\n"
    );
    assert_eq!(
        out("enum Mode { A = 1, B };\nprintf(\"%d\\n\", A + B);"),
        "3\n"
    );
}

#[test]
fn conversions_written_as_calls() {
    assert_eq!(
        out("printf(\"%d %f %s %d\\n\", int(7.9), real(3), string(42), char(65));"),
        "7 3.000000 42 65\n"
    );
}

#[test]
fn texts_with_a_backslash_before_a_plain_character_and_continued_lines() {
    assert_eq!(out("printf(\"%s\\n\", \"a\\%b\\.c\");"), "a%b.c\n");
    assert_eq!(out("printf(\"one \\\ntwo\\n\");"), "one two\n");
    assert_eq!(out("printf(\"x\\n\");\n\u{1a}"), "x\n");
}

#[test]
fn a_walk_may_run_a_single_statement() {
    let text = "int n = 0;\nschematic(S) S.parts(P) n++;\nprintf(\"%d\\n\", n);";
    let parsed = parse(text, &UlpSettings::default()).unwrap();
    assert!(
        parsed.problems.list.is_empty(),
        "{:?}",
        parsed.problems.list
    );
    let report = analyse("t.ulp", text, &UlpSettings::default(), &Support::shipped());
    assert!(report.problems.is_empty());
}

#[test]
fn a_layout_without_parentheses_holds_one_control() {
    assert_eq!(
        out("int r = dlgDialog(\"t\") { dlgHBoxLayout dlgLabel(\"x\"); dlgPushButton(\"+OK\") dlgAccept(); };\nprintf(\"%d\\n\", r);"),
        "1\n"
    );
}

#[test]
fn sort_lookup_character_tests_constants_and_file_dialogs() {
    // texts are ordered by their bytes, a numeric array as numbers, and with several arrays the
    // first one gets the order while the others stay as they are
    assert_eq!(
        out("int i[]; string k[] = { \"b\", \"c\", \"a\" };\nsort(3, i, k);\nprintf(\"%s%s%s %d%d%d\\n\", k[0], k[1], k[2], i[0], i[1], i[2]);"),
        "bca 201\n"
    );
    assert_eq!(
        out("int i[]; string a[] = { \"y\", \"x\", \"y\" }; int b[] = { 2, 9, 1 };\nsort(3, i, a, b);\nprintf(\"%d%d%d\\n\", i[0], i[1], i[2]);"),
        "120\n"
    );
    assert_eq!(
        out("numeric string n[] = { \"10\", \"9\", \"100\" };\nsort(3, n);\nprintf(\"%s %s %s\\n\", n[0], n[1], n[2]);"),
        "9 10 100\n"
    );
    assert_eq!(
        out("string t[] = { \"b\", \"a\" };\nsort(2, t);\nstring u[] = { \"x\", \"y\" };\nprintf(\"%s%s\\n\", t[0], t[1]);"),
        "ab\n"
    );
    assert_eq!(
        out("string l[] = { \"k1\\tone\\ttwo\", \"k2\\tthree\\tfour\" };\nprintf(\"%s|%s|%s\\n\", lookup(l, \"k2\", 2), lookup(l, \"k1\", 1), lookup(l, \"zz\", 1));"),
        "four|one|\n"
    );
    assert_eq!(
        out("printf(\"%d%d%d%d %d %d\\n\", isdigit('7'), isalpha('7'), isspace(' '), isupper('a'), toupper('a'), tolower('Z'));"),
        "1010 65 122\n"
    );
    assert_eq!(
        out("printf(\"%d %d %d\\n\", EXIT_SUCCESS, EXIT_FAILURE, EAGLE_VERSION >= 6);"),
        "0 1 1\n"
    );
    assert_eq!(
        out("string f = dlgFileOpen(\"Open\", \"\", \"*.txt\");\nprintf(\"[%s]\\n\", f);"),
        "[]\n"
    );
}

#[test]
fn a_character_separates_texts_and_a_search_may_start_at_a_place() {
    assert_eq!(
        out("string a[]; int n = strsplit(a, \"x\\ty\", '\\t');\nprintf(\"%d %s %s\\n\", n, a[1], strjoin(a, ';'));"),
        "2 y x;y\n"
    );
    assert_eq!(
        out("string l[] = { \"k;one\" };\nprintf(\"%s\\n\", lookup(l, \"k\", 1, ';'));"),
        "one\n"
    );
    assert_eq!(
        out("printf(\"%d %d %d %d\\n\", strchr(\"abab\", 'a', 1), strrchr(\"abab\", 'a', 1), strstr(\"abab\", \"ab\", -2), strrstr(\"abab\", \"ab\", -3));"),
        "2 0 2 0\n"
    );
}

#[test]
fn an_empty_text_is_false_as_a_condition_and_any_other_is_true() {
    assert_eq!(
        out("string e = \"\", f = \"x\";\nif (e) printf(\"e\"); if (f) printf(\"f\");\nprintf(\" %d%d\\n\", !e, !f);"),
        "f 10\n"
    );
}
