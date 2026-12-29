// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/ulp_design.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a user program may change in a design, and the record that takes the change back.
//!
//! The first reversible step is narrow: the place, angle, name (reference designator) and value of
//! the components, and the silkscreen texts that are already on the board. The check compares the
//! result with the board that was read, whatever commands made it: with those fields put back, the
//! two boards must be the same byte for byte.

use std::io::{Read, Write};

use eh3d_phoenix_board::{Board, Operation, SilkItem};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The name of the form of the undo record.
const FORMAT: &str = "phoenix-ulp-undo/1";

/// The largest undo record that is read.
const MAX_RECORD_BYTES: u64 = 16 * 1024 * 1024;

/// The record that takes one step back: the operation, and the boards it goes from and to.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format: String,
    changed_sha256: String,
    original_sha256: String,
    undo: Operation,
}

fn digest(board: &Board) -> Result<String, String> {
    let bytes = board
        .to_bytes()
        .map_err(|e| format!("the board cannot be written: {e}"))?;
    Ok(Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// How many components and silkscreen texts differ between `before` and `after`, when nothing else
/// does. Anything else (an object added or removed, a track, a net, a footprint, a side) is an
/// error.
pub(crate) fn changed_objects(before: &Board, after: &Board) -> Result<usize, String> {
    const OTHER: &str = "a program may only change the place, angle, name and value of components \
                         and the silkscreen texts that are already there";
    let mut rest = after.clone();
    let mut changed = 0;
    for (id, old) in &before.components {
        let Some(new) = rest.components.get_mut(id) else {
            return Err(OTHER.to_owned());
        };
        if new != old {
            if new.footprint != old.footprint || new.side != old.side || new.symbol != old.symbol {
                return Err(OTHER.to_owned());
            }
            *new = old.clone();
            changed += 1;
        }
    }
    for (id, old) in &before.silkscreen {
        let Some(new) = rest.silkscreen.get_mut(id) else {
            return Err(OTHER.to_owned());
        };
        if new != old {
            if !matches!((old, &*new), (SilkItem::Text { .. }, SilkItem::Text { .. })) {
                return Err(OTHER.to_owned());
            }
            *new = old.clone();
            changed += 1;
        }
    }
    if digest(&rest)? != digest(before)? {
        return Err(OTHER.to_owned());
    }
    Ok(changed)
}

/// The text of the record that turns `changed` back into `original` with `undo`.
pub(crate) fn record(
    original: &Board,
    changed: &Board,
    undo: &Operation,
) -> Result<String, String> {
    let record = Record {
        format: FORMAT.to_owned(),
        changed_sha256: digest(changed)?,
        original_sha256: digest(original)?,
        undo: undo.clone(),
    };
    let mut text = serde_json::to_string_pretty(&record)
        .map_err(|e| format!("the undo record cannot be written: {e}"))?;
    text.push('\n');
    Ok(text)
}

/// Takes a step back: the board must be exactly the one the step left, the operation must change
/// only what a program may change, and the result must be exactly the board before the step.
pub(crate) fn take_back(changed: &Board, path: &str) -> Result<Board, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_RECORD_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{path}: {e}"))?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err(format!("{path}: the undo record is too large"));
    }
    let record: Record =
        serde_json::from_slice(&bytes).map_err(|e| format!("{path}: not an undo record: {e}"))?;
    if record.format != FORMAT {
        return Err(format!("{path}: not an undo record of this form"));
    }
    if record.changed_sha256 != digest(changed)? {
        return Err("the board is not the one that the step left".to_owned());
    }
    let mut back = changed.clone();
    back.apply(&record.undo)
        .map_err(|e| format!("the undo cannot be applied: {e}"))?;
    changed_objects(changed, &back)?;
    if record.original_sha256 != digest(&back)? {
        return Err("the undo does not give the board of before".to_owned());
    }
    Ok(back)
}

/// Writes a file that must not exist.
pub(crate) fn write_new(path: &str, bytes: &[u8]) -> Result<(), String> {
    if eh3d_phoenix_model::output_path_problem(path).is_some() {
        return Err(format!("{path}: the path is refused"));
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| file.write_all(bytes))
        .map_err(|e| format!("{path}: {e}"))
}
