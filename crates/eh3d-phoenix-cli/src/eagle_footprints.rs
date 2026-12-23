// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/eagle_footprints.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The packages of an EAGLE library (`.lbr`, XML or the binary form of versions 3 to 5) as
//! footprints of the board model, with the same reading of pads as the packages of an EAGLE board:
//! the packages are put in a board of no parts and that board is read. The layers get the names of
//! KiCad, so that footprints of both programs share them.

use eh3d_phoenix_board::Id;
use eh3d_phoenix_eagle::xml::{parse, write_document, Element, Limits};
use eh3d_phoenix_eagle_board::{read_board_with_limits, Diagnostic, Severity};
use eh3d_phoenix_kicad::ReadFootprint;
use eh3d_phoenix_libedit::LibSettings;

/// The EAGLE layers a pad can lie on, with the names the footprints of KiCad use.
const LAYERS: [(u32, &str); 6] = [
    (1, "F.Cu"),
    (16, "B.Cu"),
    (29, "F.Mask"),
    (30, "B.Mask"),
    (31, "F.Paste"),
    (32, "B.Paste"),
];

/// What a library gave.
pub(crate) struct EagleFootprints {
    pub(crate) footprints: Vec<ReadFootprint>,
    /// The warnings of the reading of the pads.
    pub(crate) diagnostics: Vec<Diagnostic>,
}

fn element(name: &str, attrs: &[(&str, &str)], children: Vec<Element>) -> Element {
    Element {
        name: name.to_owned(),
        attrs: attrs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        text: String::new(),
        children,
    }
}

/// A board with no parts that holds the packages of the library.
fn board_around(library_text: &str) -> Result<String, String> {
    let root = parse(library_text, &Limits::default()).map_err(|e| e.to_string())?;
    let packages = root
        .child("drawing")
        .and_then(|d| d.child("library"))
        .and_then(|l| l.child("packages"))
        .cloned()
        .ok_or_else(|| "there are no packages in the file".to_owned())?;
    let layers = LAYERS
        .iter()
        .map(|(n, name)| {
            let number = n.to_string();
            element("layer", &[("number", &number), ("name", name)], Vec::new())
        })
        .collect();
    let library = element("library", &[("name", "L")], vec![packages]);
    let board = element("board", &[], vec![element("libraries", &[], vec![library])]);
    let drawing = element("drawing", &[], vec![element("layers", &[], layers), board]);
    Ok(write_document(&element(
        "eagle",
        &[("version", "9.6.2")],
        vec![drawing],
    )))
}

/// The footprints of the bytes of a library, in the order of their names.
pub(crate) fn read(
    bytes: &[u8],
    new_id: &mut dyn FnMut() -> Id,
) -> Result<EagleFootprints, String> {
    let (library, _) = eh3d_phoenix_eaglebin::read_any_library(bytes, &LibSettings::default())
        .map_err(|e| e.to_string())?;
    let text = board_around(&eh3d_phoenix_libedit::to_text(&library))?;
    let active = crate::limits::active();
    let read = read_board_with_limits(&text, new_id, &active.eagle).map_err(|d| d.message)?;
    let layers = read.board.layers;
    let mut footprints: Vec<ReadFootprint> = read
        .board
        .footprints
        .into_iter()
        .map(|(id, footprint)| ReadFootprint {
            id,
            footprint,
            layers: layers.clone(),
            reference: String::new(),
            value: String::new(),
            net_ties: Vec::new(),
            tie_copper: Vec::new(),
            version: String::new(),
            generator: String::new(),
            quality: Default::default(),
            diagnostics: Vec::new(),
        })
        .collect();
    footprints.sort_by(|a, b| a.footprint.name.cmp(&b.footprint.name));
    Ok(EagleFootprints {
        footprints,
        diagnostics: read
            .diagnostics
            .into_iter()
            .filter(|d| d.severity != Severity::Info)
            .collect(),
    })
}
