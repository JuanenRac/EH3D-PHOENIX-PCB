// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/tests/samples.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The reader over a folder of real board documents kept outside the repository. With
//! `EH3D_ALTIUM_SAMPLES` unset the test says that it was skipped.

use std::path::{Path, PathBuf};

use eh3d_phoenix_altium::{read_pcbdoc, Limits};

fn documents(folder: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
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
fn every_real_board_of_the_folder_is_read() {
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
