// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/ulp_design.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The record that takes back the design step of a user program, and the count of what the step
//! changed.
//!
//! A program may change whatever the commands of the script language can change. The step is safe
//! because it works on a copy and can be taken back, not because it forbids anything.

use std::collections::BTreeSet;
use std::io::{Read, Write};

use eh3d_phoenix_board::{Board, Operation};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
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

/// How many objects differ between `before` and `after`: a component, track, via, zone, net,
/// silkscreen item or any other object added, removed or changed counts one, and so does any other
/// member of the board that differs.
pub(crate) fn changed_objects(before: &Board, after: &Board) -> Result<usize, String> {
    let (before, after) = (members(before)?, members(after)?);
    let names: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    Ok(names
        .into_iter()
        .map(|name| difference(before.get(name), after.get(name)))
        .sum())
}

fn members(board: &Board) -> Result<Map<String, Value>, String> {
    let bytes = board
        .to_bytes()
        .map_err(|e| format!("the board cannot be written: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("the board cannot be read back: {e}"))
}

/// The count for one member of the board. A member that is not written is an empty one.
fn difference(before: Option<&Value>, after: Option<&Value>) -> usize {
    if before == after {
        return 0;
    }
    match (before, after) {
        (Some(Value::Object(_)) | None, Some(Value::Object(_)))
        | (Some(Value::Object(_)), None) => {
            let empty = Map::new();
            let old = before.and_then(Value::as_object).unwrap_or(&empty);
            let new = after.and_then(Value::as_object).unwrap_or(&empty);
            let ids: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
            ids.into_iter()
                .filter(|id| old.get(*id) != new.get(*id))
                .count()
        }
        (Some(Value::Array(_)) | None, Some(Value::Array(_))) | (Some(Value::Array(_)), None) => {
            let old = before
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            let new = after
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            let gone = old.iter().filter(|item| !new.contains(item)).count();
            let come = new.iter().filter(|item| !old.contains(item)).count();
            gone.max(come).max(1)
        }
        _ => 1,
    }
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
    // a record that `undo` would refuse is not written at all
    if text.len() as u64 > MAX_RECORD_BYTES {
        return Err("the undo record would be too large".to_owned());
    }
    Ok(text)
}

/// Takes a step back: the board must be exactly the one the step left, and the result must be
/// exactly the board before the step.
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
