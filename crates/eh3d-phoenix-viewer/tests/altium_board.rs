// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/tests/altium_board.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The window on an Altium board written by the tests: it opens and draws, says what the reader
//! never reads in each language, and a project of the suite that imports it keeps the original.
//! With `EH3D_ALTIUM_SAMPLES` set to a folder, one more test opens every `.PcbDoc` under it.

#[allow(dead_code)]
#[path = "../../eh3d-phoenix-altium/tests/builder/mod.rs"]
mod builder;

use std::fs;
use std::path::{Path, PathBuf};

use eh3d_phoenix_altium::notice::{not_read_lines, not_read_title};
use eh3d_phoenix_project::pcb_branch::{read_pcb, write_pcb, NewPcbProject, PcbParts};
use eh3d_phoenix_rules::Lang;
use eh3d_phoenix_viewer::load::{altium_notice, open, read_document, Document};
use eh3d_phoenix_viewer::settings::ViewerSettings;
use eh3d_phoenix_viewer::suite_menu::{Outcome, SuiteState};

#[test]
fn an_altium_board_opens_is_drawn_and_its_original_is_kept_in_a_project() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("small.PcbDoc");
    let bytes = builder::small_board("TOP");
    fs::write(&file, &bytes).unwrap();
    let settings = ViewerSettings::default();

    let loaded = read_document(&file, &settings).unwrap();
    match &loaded.document {
        Document::Board(board) => {
            assert_eq!(board.components.len(), 1);
            assert_eq!(board.name, "small");
        }
        other => panic!("{other:?}"),
    }
    // the pour that gets a clearance of its own is counted as read in another form
    assert!(loaded.unread >= 1, "{}", loaded.unread);
    assert!(loaded.binary.is_none());
    let (scene, unread) = open(&file, &settings).unwrap();
    assert!(!scene.prims.is_empty());
    assert_eq!(unread, loaded.unread);

    // the extension may be written in any case
    let lower = folder.path().join("lower.pcbdoc");
    fs::write(&lower, &bytes).unwrap();
    assert!(read_document(&lower, &settings).is_ok());

    let project = folder.path().join("demo.eh3d");
    let named = NewPcbProject {
        name: "demo".to_owned(),
        ..NewPcbProject::default()
    };
    write_pcb(&project, None, &PcbParts::default(), &named, "0.0.0").unwrap();
    let mut suite = SuiteState::default();
    suite.adopt(&project);
    assert_eq!(suite.import(&file, None, &settings), Outcome::Done);
    let origin = read_pcb(&project).unwrap().origin.unwrap();
    assert_eq!(origin.bytes, bytes);
    assert_eq!(origin.format, "altium-pcbdoc");
    assert_eq!(fs::read(&file).unwrap(), bytes);
}

#[test]
fn a_file_that_is_not_a_board_or_is_too_large_is_refused_with_its_code() {
    let folder = tempfile::tempdir().unwrap();
    let settings = ViewerSettings::default();
    let words = folder.path().join("words.PcbDoc");
    fs::write(&words, b"these are not the bytes of a compound file").unwrap();
    let message = read_document(&words, &settings)
        .unwrap_err()
        .message(Lang::En);
    assert!(message.contains("PHOENIX-ALTIUM-001"), "{message}");
    let library = folder.path().join("parts.PcbLib");
    fs::write(&library, builder::small_board("TOP")).unwrap();
    // a library is not read as text of EAGLE either: it has another name and is not opened here
    assert!(read_document(&library, &settings).is_err());
    let small = ViewerSettings {
        max_file_bytes: 100,
        ..ViewerSettings::default()
    };
    let big = folder.path().join("big.PcbDoc");
    fs::write(&big, builder::small_board("TOP")).unwrap();
    assert!(read_document(&big, &small).is_err());
}

#[test]
fn the_window_lists_what_is_not_read_in_the_language_of_the_person() {
    let file = Path::new("board.PcbDoc");
    for (column, lang) in Lang::ALL.into_iter().enumerate() {
        let (title, lines) = altium_notice(Some(file), lang).unwrap();
        assert_eq!(title, not_read_title(column));
        assert_eq!(lines, not_read_lines(column));
        assert_eq!(lines.len(), 9);
    }
    assert!(altium_notice(Some(Path::new("A.PCBDOC")), Lang::Es).is_some());
    for other in ["board.brd", "board.json", "project.eh3d"] {
        assert!(altium_notice(Some(Path::new(other)), Lang::En).is_none());
    }
    assert!(altium_notice(None, Lang::En).is_none());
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
fn every_real_board_of_the_folder_opens_in_the_window() {
    let Some(folder) = std::env::var_os("EH3D_ALTIUM_SAMPLES") else {
        println!("SKIPPED: EH3D_ALTIUM_SAMPLES is not set");
        return;
    };
    let mut found = Vec::new();
    documents(Path::new(&folder), 0, &mut found);
    found.sort();
    assert!(!found.is_empty(), "no .PcbDoc under EH3D_ALTIUM_SAMPLES");
    let mut failed = Vec::new();
    for path in &found {
        if let Err(e) = open(path, &ViewerSettings::default()) {
            failed.push(format!("{}: {}", path.display(), e.message(Lang::En)));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
