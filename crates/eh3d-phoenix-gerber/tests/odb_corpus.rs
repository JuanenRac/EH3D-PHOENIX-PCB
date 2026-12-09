// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/tests/odb_corpus.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Every ODB++ package of a private corpus read and turned into a board: no panic, and the numbers
//! of the board agree with those of the job. The corpus is not in the repository; the folder
//! comes from `EH3D_CORPUS` and the test does nothing without it. A message names a package only
//! by a short hash of its bytes and says nothing of its name, its path or its content.
//!
//! The corpus holds archives that are no ODB++ job (they have no `matrix/matrix`) and, in the
//! folder `rechazo_generados`, files damaged on purpose. Both are read, to see that nothing
//! panics, and are counted apart. When there is anything else, at least one board must be made.

use std::fs;
use std::path::{Path, PathBuf};

use eh3d_phoenix_gerber::{odb_job_to_board, read_odb_job, OdbBoardLimits, OdbJobLimits};

/// The folder of the files damaged on purpose.
const DAMAGED: &str = "rechazo_generados";

/// A short hash of bytes (FNV-1a, 32 bits), in hexadecimal.
fn short_hash(bytes: &[u8]) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in bytes {
        h ^= u32::from(*b);
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

/// The archives under a folder, to a depth of five folders, in a fixed order.
fn archives(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = read.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if depth < 5 {
                archives(&path, depth + 1, out);
            }
            continue;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if [".tgz", ".tar.gz", ".tar", ".zip"]
            .iter()
            .any(|ext| name.ends_with(ext))
        {
            out.push(path);
        }
    }
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn every_package_of_the_corpus_is_read_and_turned_into_a_board_without_a_panic() {
    let Some(root) = std::env::var_os("EH3D_CORPUS") else {
        // the workflow of the private samples sets EH3D_CORPUS_REQUIRED: there a missing folder is a failure
        assert!(
            std::env::var_os("EH3D_CORPUS_REQUIRED").is_none(),
            "EH3D_CORPUS is not set and EH3D_CORPUS_REQUIRED is"
        );
        eprintln!("SKIPPED: EH3D_CORPUS is not set");
        return;
    };
    let mut files = Vec::new();
    archives(Path::new(&root), 0, &mut files);
    // with the folder named, a folder with no package proves nothing: the test fails
    assert!(
        !files.is_empty(),
        "no package was found in the private folder"
    );
    // jobs that were read, boards made, packages refused, archives that are no job, damaged files
    let (mut read, mut made, mut refused, mut other, mut damaged) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut unreadable = 0usize;
    for path in &files {
        let Ok(bytes) = fs::read(path) else {
            unreadable += 1;
            continue;
        };
        let id = short_hash(&bytes);
        let on_purpose = path.components().any(|c| c.as_os_str() == DAMAGED);
        let result = read_odb_job(&bytes, None, &OdbJobLimits::default());
        if on_purpose {
            damaged += 1;
            if let Ok(job) = result {
                let _ = odb_job_to_board(&job, &OdbBoardLimits::default());
            }
            continue;
        }
        match result {
            Err(e) if e.detail.contains("there is no matrix/matrix") => other += 1,
            Err(e) => {
                eprintln!("ODB {id}: not read {}", e.code);
                refused += 1;
            }
            Ok(job) => {
                read += 1;
                match odb_job_to_board(&job, &OdbBoardLimits::default()) {
                    Err(e) => {
                        eprintln!("ODB {id}: no board {}", e.code);
                        refused += 1;
                    }
                    Ok(board) => {
                        made += 1;
                        let c = board.counts;
                        // the numbers of the board are those of the board
                        assert_eq!(c.tracks, board.board.tracks.len(), "ODB {id}");
                        assert_eq!(c.components, board.board.components.len(), "ODB {id}");
                        assert_eq!(c.pad_nets, board.board.pad_nets.len(), "ODB {id}");
                        // the copper that was given a net is in the nets of the board
                        assert!(c.tracks_on_nets <= c.tracks, "ODB {id}");
                        assert!(c.vias_on_nets <= c.vias, "ODB {id}");
                        assert!(c.zones_on_nets <= c.zones, "ODB {id}");
                        assert!(
                            board
                                .board
                                .tracks
                                .values()
                                .all(|t| board.board.nets.contains_key(&t.net)),
                            "ODB {id}"
                        );
                        eprintln!(
                            "ODB {id}: copper on a net: tracks {} vias {} zones {} possible shorts {}",
                            c.tracks_on_nets, c.vias_on_nets, c.zones_on_nets, c.net_conflicts
                        );
                        eprintln!(
                            "ODB {id}: approximated pads {}",
                            board.approximated_pads.len()
                        );
                        eprintln!(
                            "ODB {id}: board layers {} tracks {} zones {} vias {} components {} pads {} notes {}",
                            c.layers,
                            c.tracks,
                            c.zones,
                            c.vias,
                            c.components,
                            c.pads,
                            board.notes.len()
                        );
                    }
                }
            }
        }
    }
    eprintln!(
        "ODB corpus: {} archives, {read} jobs read, {made} boards, {refused} refused, {other} no ODB++ job, {damaged} damaged on purpose",
        files.len()
    );
    assert_eq!(
        unreadable, 0,
        "{unreadable} packages of the private folder could not be read"
    );
    assert!(
        read + refused > 0,
        "no ODB++ job was found in the packages of the private folder"
    );
    assert!(made > 0, "no board was made from the jobs of the corpus");
}
