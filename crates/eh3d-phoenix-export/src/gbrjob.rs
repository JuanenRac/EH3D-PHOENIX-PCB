// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/src/gbrjob.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The Gerber job file (`.gbrjob`) of a set of files: the size of the board, the number of copper
//! layers and, for every Gerber file, its function and polarity, as the file itself says them.
//!
//! It is only written when asked for. It carries no date (the same board gives the same bytes) and
//! no material stack-up, because the board does not hold the thicknesses.

use eh3d_phoenix_board::{Board, LayerKind};
use serde_json::{json, Value};

use crate::fab::{slug, FabFile, FabSet, FileRole};
use crate::gerber::GENERATION_SOFTWARE;

/// The values of the X2 file attribute `name` in the text of a Gerber file, written as an
/// attribute command or as the comment that stands for it.
fn attribute<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("TF.{name},");
    let from = text.find(&key)? + key.len();
    let rest = &text[from..];
    Some(&rest[..rest.find('*')?])
}

/// The width and the height of the box of the outline, in millimetres.
fn size(board: &Board) -> Option<(f64, f64)> {
    let xs = board.outline.iter().map(|p| p.x_nm.get());
    let ys = board.outline.iter().map(|p| p.y_nm.get());
    let width = xs.clone().max()? - xs.min()?;
    let height = ys.clone().max()? - ys.min()?;
    Some((width as f64 / 1.0e6, height as f64 / 1.0e6))
}

/// The job file of the Gerber files of `set`.
fn job(set: &FabSet, board: &Board) -> Value {
    let mut files = Vec::new();
    let mut copper = 0usize;
    for file in &set.files {
        let FileRole::Layer { kind, .. } = &file.role else {
            continue;
        };
        copper += usize::from(*kind == LayerKind::Copper);
        let mut entry = serde_json::Map::new();
        entry.insert("Path".to_owned(), json!(file.folder_name()));
        for name in ["FileFunction", "FilePolarity"] {
            if let Some(value) = attribute(file.text(), name) {
                entry.insert(name.to_owned(), json!(value));
            }
        }
        files.push(Value::Object(entry));
    }
    let [vendor, application, version] = GENERATION_SOFTWARE;
    let mut general = json!({
        "ProjectId": { "Name": set.name },
        "LayerNumber": copper,
    });
    if let Some((x, y)) = size(board) {
        general["Size"] = json!({ "X": x, "Y": y });
    }
    json!({
        "Header": {
            "GenerationSoftware": {
                "Vendor": vendor,
                "Application": application,
                "Version": version,
            },
        },
        "GeneralSpecs": general,
        "FilesAttributes": files,
    })
}

/// Adds the job file to `set` (role `Job`, so the manifest holds its SHA-256 sum). Call it after
/// `verify`, which compares the files that are made from the board.
pub fn add_to_set(set: &mut FabSet, board: &Board) {
    let mut text = format!("{:#}", job(set, board));
    text.push('\n');
    set.files.push(FabFile {
        path: format!("layers/{}-job.gbrjob", slug(&set.name)),
        bytes: text.into_bytes(),
        role: FileRole::Job,
    });
}
