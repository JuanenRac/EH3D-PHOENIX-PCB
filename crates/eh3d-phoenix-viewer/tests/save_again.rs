// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/tests/save_again.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Saving again over a file that the window saved.

use std::fs;

use eh3d_phoenix_viewer::session::write_checked;

#[test]
fn a_second_save_never_writes_inside_the_file_that_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("board.json");
    write_checked(&target, b"one", None, None, ".bak").unwrap();
    // another name of the same file shows whether it was written in place
    let other = dir.path().join("other");
    fs::hard_link(&target, &other).unwrap();
    let saved = write_checked(&target, b"two", None, Some(&target), ".bak").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"two");
    assert_eq!(fs::read(&other).unwrap(), b"one");
    assert_eq!(fs::read(saved.backup.unwrap()).unwrap(), b"one");
    // no side file stays behind
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
}
