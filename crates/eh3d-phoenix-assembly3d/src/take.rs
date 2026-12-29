// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-assembly3d/src/take.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Takes the outline, the cutouts and the keep-out areas of an `outline2d` artifact (versions 1
//! and 2) into a board: the way back from the programs of enclosures.
//!
//! Nothing is ever taken off the board: a cutout or a keep-out that the file does not have stays,
//! and is counted so that the person can see it. Parts, holes and connectors are not taken.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;

use eh3d_phoenix_board::{ArcSettings, Board, Keepout, KeepoutKind, KeepoutSide};
use eh3d_phoenix_model::{Nm, Point};
use serde::Deserialize;

use crate::codes::{AssemblyError, INPUT_UNREADABLE};

/// The most bytes a file of the artifact may have.
const MAX_BYTES: u64 = 16 * 1024 * 1024;
/// The most cutouts, and the most keep-outs, that are read.
const MAX_AREAS: usize = 10_000;
/// The most points of one polygon.
const MAX_POINTS: usize = 100_000;

#[derive(Deserialize)]
struct FileKeepout {
    kind: KeepoutKind,
    #[serde(default)]
    side: KeepoutSide,
    #[serde(default)]
    height: Option<i64>,
    outline: Vec<[i64; 2]>,
}

#[derive(Deserialize)]
struct FileOutline {
    artifact: String,
    version: u32,
    units: String,
    outline: Vec<[i64; 2]>,
    #[serde(default)]
    cutouts: Vec<Vec<[i64; 2]>>,
    #[serde(default)]
    keepouts: Vec<FileKeepout>,
}

/// What taking a file changed, and what the board has that the file does not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TakeReport {
    /// The outline of the board was replaced by the one of the file.
    pub outline_replaced: bool,
    /// Cutouts the board did not have.
    pub cutouts_added: usize,
    /// Cutouts of the board that the file does not have; they stay.
    pub cutouts_only_on_board: usize,
    /// Keep-outs the board did not have.
    pub keepouts_added: usize,
    /// Keep-outs of the board that the file does not have; they stay.
    pub keepouts_only_on_board: usize,
}

fn bad(why: impl Into<String>) -> AssemblyError {
    AssemblyError::new(INPUT_UNREADABLE, why)
}

fn ring(points: &[[i64; 2]]) -> Result<Vec<Point>, AssemblyError> {
    if points.len() < 3 || points.len() > MAX_POINTS {
        return Err(bad(
            "a polygon needs three points or more, within the limit",
        ));
    }
    points
        .iter()
        .map(|p| Point::from_nm(p[0], p[1]).map_err(|_| bad("a coordinate is out of range")))
        .collect()
}

/// The points of a ring from its smallest one, in the direction that is smaller, so that the
/// same polygon written from another corner or the other way round compares equal.
fn canonical(points: &[Point]) -> Vec<(i64, i64)> {
    let mut list: Vec<(i64, i64)> = points
        .iter()
        .map(|p| (p.x_nm.get(), p.y_nm.get()))
        .collect();
    list.dedup();
    while list.len() > 1 && list.first() == list.last() {
        list.pop();
    }
    let Some(start) = (0..list.len()).min_by_key(|&i| list[i]) else {
        return list;
    };
    list.rotate_left(start);
    let mut back = list.clone();
    back[1..].reverse();
    list.min(back)
}

/// Takes the artifact in `bytes` into `board`. The board is not changed when the file cannot be
/// used.
pub fn take_outline(board: &mut Board, bytes: &[u8]) -> Result<TakeReport, AssemblyError> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(bad("the file is too large"));
    }
    let file: FileOutline =
        serde_json::from_slice(bytes).map_err(|e| bad(format!("not an outline2d: {e}")))?;
    if file.artifact != "outline2d" || file.units != "nm" {
        return Err(bad("not an outline2d in nanometres"));
    }
    if file.version != 1 && file.version != 2 {
        return Err(bad(format!(
            "version {} of the outline is not known",
            file.version
        )));
    }
    if file.cutouts.len() > MAX_AREAS || file.keepouts.len() > MAX_AREAS {
        return Err(bad("too many cutouts or keep-outs"));
    }
    let outline = ring(&file.outline)?;
    let cutouts = file
        .cutouts
        .iter()
        .map(|c| ring(c))
        .collect::<Result<Vec<_>, _>>()?;
    let mut keepouts = Vec::with_capacity(file.keepouts.len());
    for k in &file.keepouts {
        let height = match k.height {
            None => None,
            Some(h) if h > 0 => Some(Nm::new(h).map_err(|_| bad("a height is out of range"))?),
            Some(_) => return Err(bad("a height must be positive")),
        };
        keepouts.push(Keepout {
            kind: k.kind,
            side: k.side,
            height,
            outline: ring(&k.outline)?,
        });
    }

    let settings = ArcSettings::default();
    let mut report = TakeReport::default();
    if canonical(&board.outline_polygon(&settings)) != canonical(&outline) {
        board.outline = outline;
        board.outline_arcs = Vec::new();
        report.outline_replaced = true;
    }
    // the polygons are compared by their canonical points, made once and looked up in sets: a
    // file may hold as many areas as the limit
    let have: Vec<_> = board
        .cutout_polygons(&settings)
        .iter()
        .map(|c| canonical(c))
        .collect();
    let given: Vec<_> = cutouts.iter().map(|c| canonical(c)).collect();
    let in_file: BTreeSet<_> = given.iter().collect();
    report.cutouts_only_on_board = have.iter().filter(|c| !in_file.contains(c)).count();
    let mut present: BTreeSet<_> = have.into_iter().collect();
    for (cutout, key) in cutouts.into_iter().zip(given) {
        if present.insert(key) {
            board.push_cutout(cutout, &[]);
            report.cutouts_added += 1;
        }
    }
    // the keep-outs of one outline, told apart by the rest of what they say
    type Rest = (KeepoutKind, KeepoutSide, Option<Nm>);
    let rest = |k: &Keepout| -> Rest { (k.kind, k.side, k.height) };
    let mut new_in_file: BTreeMap<Vec<(i64, i64)>, Vec<Rest>> = BTreeMap::new();
    for k in &keepouts {
        new_in_file
            .entry(canonical(&k.outline))
            .or_default()
            .push(rest(k));
    }
    let mut on_board: BTreeMap<Vec<(i64, i64)>, Vec<Rest>> = BTreeMap::new();
    for k in &board.keepouts {
        let key = canonical(&k.outline);
        if !new_in_file
            .get(&key)
            .is_some_and(|list| list.contains(&rest(k)))
        {
            report.keepouts_only_on_board += 1;
        }
        on_board.entry(key).or_default().push(rest(k));
    }
    for keepout in keepouts {
        let list = on_board.entry(canonical(&keepout.outline)).or_default();
        if !list.contains(&rest(&keepout)) {
            list.push(rest(&keepout));
            board.keepouts.push(keepout);
            report.keepouts_added += 1;
        }
    }
    Ok(report)
}

/// Like [`take_outline`] with the artifact in a file.
pub fn take_outline_file(board: &mut Board, path: &Path) -> Result<TakeReport, AssemblyError> {
    let fail = |why: std::io::Error| bad(format!("{}: {why}", path.display()));
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(fail)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    take_outline(board, &bytes)
}
