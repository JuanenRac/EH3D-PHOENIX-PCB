// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/tests/samples.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The readers over a folder of real files kept outside the repository. With
//! `EH3D_ALTIUM_SAMPLES` unset the test says that it was skipped.

use std::path::{Path, PathBuf};

use eh3d_phoenix_altium::{read_pcbdoc, read_pcblib, read_schdoc, Limits};

fn documents(folder: &Path, extension: &str, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && depth < 8 {
            documents(&path, extension, depth + 1, out);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(extension))
        {
            out.push(path);
        }
    }
}

#[test]
fn every_real_board_of_the_folder_is_read() {
    let Some(folder) = std::env::var_os("EH3D_ALTIUM_SAMPLES") else {
        println!("SKIPPED: EH3D_ALTIUM_SAMPLES is not set");
        return;
    };
    let mut found = Vec::new();
    documents(Path::new(&folder), "pcbdoc", 0, &mut found);
    found.sort();
    assert!(!found.is_empty(), "no .PcbDoc under EH3D_ALTIUM_SAMPLES");
    let mut failed = Vec::new();
    for path in &found {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let bytes = std::fs::read(path).unwrap();
        match read_pcbdoc(&bytes, "sample", &Limits::default()) {
            Ok(import) => {
                println!("{name}: {:?}", import.counts);
                for f in &import.findings {
                    println!("  {} {}: {}", f.code, f.what, f.count);
                }
                // figures that the fabrication files exported with two of the samples confirm
                let c = import.counts;
                let expected = match name.as_str() {
                    "PCB_RemoteControl.PcbDoc" => Some((90, 120)),
                    "PCB_NexusCard.PcbDoc" => Some((110, 170)),
                    _ => None,
                };
                if let Some(expected) = expected {
                    assert_eq!((c.pads, c.tracks), expected, "{name}");
                }
            }
            Err(e) => failed.push(format!("{name}: {e}")),
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Reads every file of an extension under the folder; a folder with none is not a failure, as a
/// collection may hold only boards.
fn every(extension: &str, read: impl Fn(&[u8]) -> Result<String, String>) {
    let Some(folder) = std::env::var_os("EH3D_ALTIUM_SAMPLES") else {
        println!("SKIPPED: EH3D_ALTIUM_SAMPLES is not set");
        return;
    };
    let mut found = Vec::new();
    documents(Path::new(&folder), extension, 0, &mut found);
    found.sort();
    println!("{} .{extension} files", found.len());
    let mut failed = Vec::new();
    // a sample is told by its place in the sorted list, never by its name
    for (i, path) in found.iter().enumerate() {
        match read(&std::fs::read(path).unwrap()) {
            Ok(said) => println!("{i}: {said}"),
            Err(e) => failed.push(format!("{i}: {e}")),
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn every_real_library_of_the_folder_is_read() {
    every("pcblib", |bytes| {
        let import = read_pcblib(bytes, "sample", &Limits::default()).map_err(|e| e.to_string())?;
        Ok(format!(
            "{} footprints, {} left out or changed",
            import.board.footprints.len(),
            import.finding_count()
        ))
    });
}

#[test]
fn every_real_sheet_of_the_folder_is_read() {
    every("schdoc", |bytes| {
        let import = read_schdoc(bytes, "sample", &Limits::default()).map_err(|e| e.to_string())?;
        let c = import.counts;
        let joined: usize = import.schematic.nets.values().map(|n| n.pins.len()).sum();
        Ok(format!(
            "{c:?}, {joined} pins on nets, {:?}",
            import.findings.len()
        ))
    });
}
