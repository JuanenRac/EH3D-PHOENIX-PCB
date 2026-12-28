// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/altium_import.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `altium-import` on files that the tests write themselves (the writer is the one of
//! the tests of the reader), and the refusals of files that are not what their name says. With
//! `EH3D_ALTIUM_SAMPLES` set to a folder, one more test reads every `.PcbDoc` under it; the
//! samples are never copied anywhere.

#[allow(dead_code)]
#[path = "../../eh3d-phoenix-altium/tests/builder/mod.rs"]
mod builder;

use std::fs;
use std::path::{Path, PathBuf};

use builder::{compound, small_board, text};
use eh3d_phoenix_altium::notice::{not_read_lines, not_read_title};
use eh3d_phoenix_board::Board;
use eh3d_phoenix_cli::run;

fn call(args: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn put(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> String {
    let path = dir.path().join(name);
    fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_owned()
}

/// A board with a copper stack and an outline and nothing else: nothing of it is left out.
fn bare_board() -> Vec<u8> {
    compound(&[(
        "Board6/Data",
        text(
            "|LAYER1NAME=Top Layer|LAYER1NEXT=32|LAYER32NAME=Bottom Layer|LAYER32NEXT=0\
             |VX0=0mil|VY0=0mil|VX1=1000mil|VY1=0mil|VX2=1000mil|VY2=800mil|VX3=0mil|VY3=800mil\
             |VX4=0mil|VY4=0mil",
        ),
    )])
}

#[test]
fn a_board_is_read_and_the_report_says_what_was_changed_and_what_is_never_read() {
    let dir = tempfile::tempdir().unwrap();
    let file = put(&dir, "small.PcbDoc", &small_board("TOP"));
    let (code, out, err) = call(&["altium-import", &file]);
    // the pour gets a clearance of its own: something was changed
    assert_eq!((code, err.as_str()), (3, ""), "{out}");
    assert!(out.contains("2 copper layers"), "{out}");
    assert!(out.contains("1 components with 2 pads"), "{out}");
    assert!(out.contains("PHOENIX-ALTIUM-008"), "{out}");
    assert!(out.contains(not_read_title(0)), "{out}");
    for line in not_read_lines(0) {
        assert!(out.contains(&format!("  - {line}\n")), "{line}");
    }
}

#[test]
fn a_board_with_nothing_left_out_exits_with_zero() {
    let dir = tempfile::tempdir().unwrap();
    let file = put(&dir, "bare.PcbDoc", &bare_board());
    let (code, out, err) = call(&["altium-import", &file]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert!(out.contains("findings 0:"), "{out}");
    // the list of what is not read is said all the same
    assert!(out.contains(not_read_title(0)), "{out}");
}

#[test]
fn the_json_report_has_the_counts_the_findings_and_what_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let file = put(&dir, "small.PcbDoc", &small_board("TOP"));
    let (code, out, _) = call(&["altium-import", "--json", &file]);
    assert_eq!(code, 3);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["schema"], "phoenix-altium-to-board/1");
    assert_eq!(v["partial"], true);
    assert_eq!(v["counts"]["components"], 1);
    assert_eq!(v["counts"]["pads"], 2);
    assert_eq!(v["counts"]["tracks"], 1);
    assert!(v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["code"] == "PHOENIX-ALTIUM-008"));
    assert_eq!(v["not_read"].as_array().unwrap().len(), 9);
    assert!(v["written"].is_null());
}

#[test]
fn what_is_not_read_comes_in_each_of_the_eight_languages() {
    let dir = tempfile::tempdir().unwrap();
    let file = put(&dir, "bare.PcbDoc", &bare_board());
    for (column, tag) in ["en", "es", "de", "fr", "it", "ja", "zh", "pt"]
        .into_iter()
        .enumerate()
    {
        let (code, out, _) = call(&["altium-import", "--lang", tag, &file]);
        assert_eq!(code, 0, "{tag}");
        assert!(out.contains(not_read_title(column)), "{tag}: {out}");
        for line in not_read_lines(column) {
            assert!(out.contains(line), "{tag}: {line}");
        }
    }
    let (_, es, _) = call(&["altium-import", "--lang", "es", &file]);
    assert!(es.contains("Lo que el lector de archivos de Altium no lee:"));
    let (_, pt, _) = call(&["altium-import", "--lang", "pt-PT", &file]);
    assert!(pt.contains("O que o leitor de ficheiros do Altium não lê:"));
}

#[test]
fn the_board_is_written_to_a_new_file_and_never_over_a_file_that_exists() {
    let dir = tempfile::tempdir().unwrap();
    let file = put(&dir, "small.PcbDoc", &small_board("TOP"));
    let target = dir.path().join("board.json");
    let target = target.to_str().unwrap();
    let (code, out, err) = call(&["altium-import", "--to-board", target, &file]);
    assert_eq!((code, err.as_str()), (3, ""), "{out}");
    assert!(out.contains("written to"), "{out}");
    let board = Board::from_bytes(&fs::read(target).unwrap()).unwrap();
    assert_eq!(board.name, "small");
    assert_eq!(board.components.len(), 1);
    // the same output again, and the input as the output, are refused and change nothing
    let before = fs::read(target).unwrap();
    let (code, _, err) = call(&["altium-import", "--to-board", target, &file]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-ALTIUM-010"), "{err}");
    assert_eq!(fs::read(target).unwrap(), before);
    let input_before = fs::read(&file).unwrap();
    let (code, _, err) = call(&["altium-import", "--to-board", &file, &file]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-ALTIUM-010"), "{err}");
    assert_eq!(fs::read(&file).unwrap(), input_before);
    // the board that was written is the same one every time
    let again = dir.path().join("again.json");
    let again = again.to_str().unwrap();
    call(&["altium-import", "--to-board", again, &file]);
    assert_eq!(fs::read(again).unwrap(), before);
}

#[test]
fn what_is_not_a_board_document_is_refused_with_its_code() {
    let dir = tempfile::tempdir().unwrap();
    let words = put(
        &dir,
        "words.PcbDoc",
        b"these are not the bytes of a compound file",
    );
    let (code, out, err) = call(&["altium-import", &words]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("PHOENIX-ALTIUM-001"), "{err}");
    let library = put(
        &dir,
        "parts.PcbDoc",
        &compound(&[("Library/Data", text("|A=1"))]),
    );
    let (code, _, err) = call(&["altium-import", &library]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-ALTIUM-004"), "{err}");
    for name in [
        "parts.PcbLib",
        "sheet.SchDoc",
        "project.PrjPcb",
        "all.IntLib",
    ] {
        let other = put(&dir, name, &bare_board());
        let (code, _, err) = call(&["altium-import", &other]);
        assert_eq!(code, 1, "{name}");
        assert!(err.contains("PHOENIX-ALTIUM-004"), "{name}: {err}");
    }
    let missing = dir.path().join("nothing.PcbDoc");
    let (code, _, err) = call(&["altium-import", missing.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-ALTIUM-010"), "{err}");
}

#[test]
fn the_arguments_are_checked() {
    let (code, out, err) = call(&["altium-import"]);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(err.contains("phoenix altium-import"), "{err}");
    for args in [
        vec!["altium-import", "--nope", "a.PcbDoc"],
        vec!["altium-import", "--lang", "xx", "a.PcbDoc"],
        vec!["altium-import", "--to-board"],
        vec!["altium-import", "a.PcbDoc", "b.PcbDoc"],
    ] {
        let (code, _, err) = call(&args);
        assert_eq!(code, 2, "{args:?}");
        assert!(err.contains("PHOENIX-ALTIUM-010"), "{args:?}: {err}");
    }
}

#[test]
fn the_limits_come_from_the_settings_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = put(&dir, "small.PcbDoc", &small_board("TOP"));
    // a file larger than max_file_bytes is refused before it is read
    let small = put(&dir, "small.cfg", b"max_file_bytes = 1000\n");
    let (code, _, err) = call(&["altium-import", "--settings", &small, &file]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-ALTIUM-003"), "{err}");
    assert!(err.contains("max_file_bytes"), "{err}");
    // one that is within it is read
    let roomy = put(&dir, "roomy.cfg", b"# a note\nmax_file_bytes = 1000000\n");
    let (code, _, err) = call(&["altium-import", "--settings", &roomy, &file]);
    assert_eq!((code, err.as_str()), (3, ""));
    for (text, line) in [
        ("max_file_bytes = 0\n", "line 1"),
        ("# a\nno_such_key = 3\n", "line 2"),
        ("max_file_bytes\n", "line 1"),
    ] {
        let bad = put(&dir, "bad.cfg", text.as_bytes());
        let (code, _, err) = call(&["altium-import", "--settings", &bad, &file]);
        assert_eq!(code, 1, "{text}");
        assert!(err.contains("PHOENIX-ALTIUM-009"), "{text}: {err}");
        assert!(err.contains(line), "{text}: {err}");
    }
    let (code, _, err) = call(&["altium-import", "--settings", "no-such.cfg", &file]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-ALTIUM-009"), "{err}");
}

#[test]
fn the_shipped_settings_file_is_valid_and_has_the_defaults() {
    let text = include_str!("../../../config/altium.cfg");
    assert_eq!(
        eh3d_phoenix_altium::Limits::parse(text),
        Ok(eh3d_phoenix_altium::Limits::default())
    );
}

#[test]
fn the_commands_that_take_a_board_read_it_and_say_that_part_of_it_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let file = put(&dir, "small.PcbDoc", &small_board("TOP"));
    let (code, _, err) = call(&["ratsnest", &file]);
    assert_ne!(code, 2, "{err}");
    assert!(err.contains("is an Altium board"), "{err}");
    assert!(err.contains("phoenix altium-import"), "{err}");
    // the board holds no rules of the program: the limits must be named
    let (code, _, err) = call(&["check", &file]);
    assert_eq!(code, 2);
    assert!(err.contains("--rules"), "{err}");
}

fn documents(folder: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && depth < 8 {
            documents(&path, depth + 1, out);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pcbdoc"))
        {
            out.push(path);
        }
    }
}

#[test]
fn every_real_board_of_the_folder_is_imported_by_the_command() {
    let Some(folder) = std::env::var_os("EH3D_ALTIUM_SAMPLES") else {
        println!("SKIPPED: EH3D_ALTIUM_SAMPLES is not set");
        return;
    };
    let mut found = Vec::new();
    documents(Path::new(&folder), 0, &mut found);
    found.sort();
    assert!(!found.is_empty(), "no .PcbDoc under EH3D_ALTIUM_SAMPLES");
    let dir = tempfile::tempdir().unwrap();
    let mut failed = Vec::new();
    for (n, path) in found.iter().enumerate() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let target = dir.path().join(format!("{n}.json"));
        let (code, out, err) = call(&[
            "altium-import",
            "--to-board",
            target.to_str().unwrap(),
            path.to_str().unwrap(),
        ]);
        println!("{name}: exit {code}");
        if code > 1 || !out.contains(not_read_title(0)) || !target.is_file() {
            failed.push(format!("{name}: exit {code} {err}"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn a_sheet_is_written_as_a_schematic_and_a_library_as_a_board_of_footprints() {
    let dir = tempfile::tempdir().unwrap();
    let mut stream = text("|HEADER=Protel for Windows - Schematic Capture Binary File Version 5.0");
    for record in [
        "|RECORD=1|LIBREFERENCE=TP|CURRENTPARTID=1|LOCATION.X=10|LOCATION.Y=10",
        "|RECORD=2|OWNERINDEX=0|LOCATION.X=10|LOCATION.Y=10|DESIGNATOR=1",
        "|RECORD=34|OWNERINDEX=0|TEXT=TP1",
        "|RECORD=17|LOCATION.X=10|LOCATION.Y=10|TEXT=GND",
    ] {
        stream.extend(text(record));
    }
    let sheet = put(&dir, "one.SchDoc", &compound(&[("FileHeader", stream)]));
    let target = dir.path().join("sheet.json");
    let target = target.to_str().unwrap();
    let (code, out, err) = call(&["altium-import", "--to-board", target, &sheet]);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(err.contains("PHOENIX-ALTIUM-010"), "{err}");
    assert!(!Path::new(target).exists());
    let (code, out, err) = call(&["altium-import", "--to-schematic", target, &sheet]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    assert!(out.contains("1 parts with 1 pins, 1 nets"), "{out}");
    for line in eh3d_phoenix_altium::notice::schematic_not_read_lines(0) {
        assert!(out.contains(&format!("  - {line}\n")), "{line}");
    }
    let schematic =
        eh3d_phoenix_schematic::Schematic::from_bytes(&fs::read(target).unwrap()).unwrap();
    assert_eq!(schematic.name, "one");
    assert!(schematic.nets.values().any(|n| n.name == "GND"));

    // a footprint with no pad and no other record
    let footprint = [&[3u8, 0, 0, 0, 2][..], b"FP"].concat();
    let library = put(
        &dir,
        "one.PcbLib",
        &compound(&[
            ("FileHeader", b"PCB 6.0 Binary Library File".to_vec()),
            ("Library/Data", vec![0; 8]),
            ("FP/Data", footprint),
            ("FP/Parameters", vec![0; 4]),
        ]),
    );
    let (code, out, err) = call(&["altium-import", "--json", &library]);
    assert_eq!((code, err.as_str()), (0, ""), "{out}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["schema"], "phoenix-altium-library/1");
    assert_eq!(v["counts"]["footprints"], 1);
    assert_eq!(v["not_read"].as_array().unwrap().len(), 3);
    let (code, _, err) = call(&["altium-import", "--to-schematic", target, &library]);
    assert_eq!(code, 2);
    assert!(err.contains("PHOENIX-ALTIUM-010"), "{err}");
}

/// A footprint library of one footprint with one pad.
fn one_footprint() -> Vec<u8> {
    let block = |bytes: &[u8]| {
        let mut out = (bytes.len() as u32).to_le_bytes().to_vec();
        out.extend_from_slice(bytes);
        out
    };
    let mut data = block(b"\x01P");
    data.extend(builder::pad(
        "1",
        1,
        0xFFFF,
        0xFFFF,
        (0.0, 0.0),
        (20.0, 30.0),
    ));
    compound(&[
        ("FileHeader", block(b"\x1bPCB 6.0 Binary Library File")),
        ("Library/Data", Vec::new()),
        ("P/Data", data),
        ("P/Parameters", text("|PATTERN=P")),
    ])
}

#[test]
fn the_libraries_are_written_as_an_eagle_library_that_is_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let library = put(&dir, "p.PcbLib", &one_footprint());
    let target = dir.path().join("p.lbr");
    let target = target.to_str().unwrap();
    let (code, out, err) = call(&[
        "altium-import",
        "--to-lbr",
        target,
        "--lang",
        "es",
        &library,
    ]);
    // texts are added and the paste of the pad is not read: something was changed
    assert_eq!((code, err.as_str()), (3, ""), "{out}");
    assert!(out.contains("1 footprints with 1 pads"), "{out}");
    assert!(out.contains(">NAME y >VALUE"), "{out}");
    assert!(fs::read_to_string(target)
        .unwrap()
        .contains("<package name=\"P\">"));
    let (code, _, err) = call(&["altium-import", "--to-lbr", target, &library]);
    assert_eq!(code, 1, "{err}");
    for bad in [
        vec!["altium-import", "--to-lbr", "x.lbr"],
        vec!["altium-import", "--to-lbr", "x.txt", library.as_str()],
        vec![
            "altium-import",
            "--to-lbr",
            "x.lbr",
            library.as_str(),
            library.as_str(),
        ],
        vec!["altium-import", "--keep-origin", library.as_str()],
        vec!["altium-import", "x.SchLib"],
    ] {
        assert_eq!(call(&bad).0, 2, "{bad:?}");
    }
}
