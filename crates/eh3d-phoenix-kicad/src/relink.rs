// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/relink.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Replace and relink for a board of KiCad: each footprint of a `.kicad_pcb` that has a master
//! footprint (`.kicad_mod`) of the same name takes the pads, drawings and attributes of the
//! master, and stays where it is with its angle, its reference, its value, its path to the
//! schematic and the nets of its pads.
//!
//! A footprint is replaced only when the replacement can be made without guessing: every pad that
//! has a net keeps a pad of the same number, one number has one net, and neither side needs a
//! rewrite of coordinates that is not made here (a footprint on the bottom side, a zone or a group
//! inside a footprint, a board of the old `module` form against a master of the new one, a master
//! saved by a newer version than the board). Each of those is named and the footprint stays as it
//! was. Everything outside the footprints is the tree as it was read; the text is written again,
//! so its spacing may differ. Whether the rules still pass is for the caller to check.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::KicadError;
use crate::settings::KicadSettings;
use crate::sexpr::{parse, Node, Value};
use crate::write_sexpr::{fixed6, render, Sx};

/// One footprint of the board that has a master of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KicadRelinkItem {
    /// The reference of the placed part, empty when it has none.
    pub reference: String,
    /// The name of the footprint in the board, with its library.
    pub name: String,
    /// Whether it was replaced.
    pub replaced: bool,
    /// Why it was not, or how many pads it has before and after.
    pub detail: String,
}

/// What a relink did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KicadRelinked {
    /// The footprints with a master, in the order of the board.
    pub items: Vec<KicadRelinkItem>,
    /// How many footprints of the board have no master of their name (they stay as they are).
    pub without_master: usize,
    /// The text of the board after the replacements.
    pub text: String,
}

impl KicadRelinked {
    /// How many footprints were replaced.
    pub fn replaced(&self) -> usize {
        self.items.iter().filter(|i| i.replaced).count()
    }

    /// How many footprints have a master and were refused.
    pub fn refused(&self) -> usize {
        self.items.len() - self.replaced()
    }
}

/// The name of a footprint without the nickname of its library.
fn short_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn is_footprint(node: &Node) -> bool {
    matches!(node.head(), Some("footprint" | "module"))
}

/// Reads the master footprints: the pairs of name (the name of the file without `.kicad_mod`, as
/// KiCad names a footprint of a library) and bytes of each file.
pub fn read_masters(
    files: &[(String, Vec<u8>)],
    settings: &KicadSettings,
) -> Result<BTreeMap<String, Node>, (String, KicadError)> {
    let mut masters = BTreeMap::new();
    for (name, bytes) in files {
        let text = String::from_utf8_lossy(bytes);
        let root = parse(&text, settings).map_err(|e| (name.clone(), e))?;
        if !is_footprint(&root) {
            return Err((
                name.clone(),
                KicadError::NotKicad {
                    expected: "a footprint (footprint or module)".to_owned(),
                    found: root.head().unwrap_or("a list without a name").to_owned(),
                },
            ));
        }
        masters.insert(name.clone(), root);
    }
    Ok(masters)
}

fn to_sx(node: &Node) -> Sx {
    match &node.value {
        Value::Atom(t) => Sx::Atom(t.clone()),
        Value::Str(t) => Sx::Str(t.clone()),
        Value::List(items) => Sx::List(items.iter().map(to_sx).collect()),
    }
}

/// The angle of the `(at x y angle)` of a node in micro-degrees, 0 when it has none.
fn angle_of(node: &Node) -> i64 {
    node.child("at")
        .and_then(|at| at.arg_text(2))
        .and_then(|t| t.parse::<f64>().ok())
        .filter(|v| v.is_finite() && v.abs() < 1.0e6)
        .map_or(0, |v| (v * 1.0e6).round() as i64)
}

/// A pad or a text of a master with the angle of the placed footprint added to its own: a board
/// holds these angles from the page, a library from the footprint.
fn turned(node: &Node, footprint_udeg: i64) -> Sx {
    let Sx::List(mut items) = to_sx(node) else {
        return to_sx(node);
    };
    let angle = (angle_of(node) + footprint_udeg).rem_euclid(360_000_000);
    for item in &mut items {
        let Sx::List(at) = item else {
            continue;
        };
        if at.first() != Some(&Sx::Atom("at".to_owned())) || at.len() < 3 {
            continue;
        }
        let unlocked = at.iter().any(|a| *a == Sx::Atom("unlocked".to_owned()));
        at.truncate(3);
        if angle != 0 {
            at.push(Sx::Atom(fixed6(angle)));
        }
        if unlocked {
            at.push(Sx::Atom("unlocked".to_owned()));
        }
    }
    Sx::List(items)
}

/// True for the fields of a placed footprint that belong to the part and not to its library.
fn belongs_to_the_part(node: &Node) -> bool {
    match node.head() {
        Some(
            "layer" | "uuid" | "tstamp" | "tedit" | "at" | "locked" | "placed" | "path"
            | "sheetname" | "sheetfile" | "property",
        ) => true,
        Some("fp_text") => matches!(node.arg_text(0), Some("reference" | "value")),
        _ => false,
    }
}

/// The reference of a placed footprint, from its property or its text.
fn reference_of(footprint: &Node) -> String {
    let property = footprint
        .children("property")
        .find(|p| p.arg_text(0) == Some("Reference"));
    let text = footprint
        .children("fp_text")
        .find(|p| p.arg_text(0) == Some("reference"));
    property
        .or(text)
        .and_then(|n| n.arg_text(1))
        .unwrap_or_default()
        .to_owned()
}

fn pad_numbers(footprint: &Node) -> BTreeSet<String> {
    footprint
        .children("pad")
        .filter_map(|p| p.arg_text(0))
        .map(str::to_owned)
        .collect()
}

/// What a pad of the board holds that the library cannot: its net and its pin of the schematic.
fn net_parts(pad: &Node) -> Vec<Sx> {
    pad.args()
        .iter()
        .filter(|n| matches!(n.head(), Some("net" | "pinfunction" | "pintype")))
        .map(to_sx)
        .collect()
}

fn version_of(root: &Node) -> Option<u64> {
    root.child("version")?.arg_text(0)?.parse().ok()
}

/// The new footprint, or why it cannot be made.
fn replace(old: &Node, master: &Node, board_version: Option<u64>) -> Result<Sx, String> {
    if old.child("layer").and_then(|l| l.arg_text(0)) == Some("B.Cu") {
        return Err("it is on the bottom side, which is not flipped here".to_owned());
    }
    if master.child("layer").and_then(|l| l.arg_text(0)) == Some("B.Cu") {
        return Err("the master is drawn on the bottom side".to_owned());
    }
    for side in [old, master] {
        if side.child("zone").is_some() || side.child("group").is_some() {
            return Err("a zone or a group inside the footprint is not rewritten".to_owned());
        }
    }
    if old.head() != master.head() {
        return Err("the master is written in another format than the board".to_owned());
    }
    if let (Some(master), Some(board)) = (version_of(master), board_version) {
        if master > board {
            return Err(format!(
                "the master is of the newer version {master}, the board of {board}"
            ));
        }
    }
    // the net of each pad number; a number with two nets cannot be carried over
    let mut nets: BTreeMap<String, Vec<Sx>> = BTreeMap::new();
    let mut ids: BTreeMap<String, Vec<Sx>> = BTreeMap::new();
    for pad in old.children("pad") {
        let number = pad.arg_text(0).unwrap_or_default().to_owned();
        if let Some(id) = pad.child("uuid").or_else(|| pad.child("tstamp")) {
            ids.entry(number.clone()).or_default().push(to_sx(id));
        }
        if pad.child("net").is_none() {
            continue;
        }
        let parts = net_parts(pad);
        if let Some(before) = nets.get(&number) {
            if before.first() != parts.first() {
                return Err(format!("the pads numbered {number} are on different nets"));
            }
        } else {
            nets.insert(number, parts);
        }
    }
    let new_numbers = pad_numbers(master);
    let missing: Vec<&str> = nets
        .keys()
        .filter(|n| !new_numbers.contains(*n))
        .map(String::as_str)
        .collect();
    if !missing.is_empty() {
        return Err(format!("the master has no pad {}", missing.join(", ")));
    }

    let angle = angle_of(old);
    let mut items: Vec<Sx> = Vec::new();
    // the word of the list, the name the board gives it and the bare words (`locked`)
    if let Some(all) = old.list() {
        items.extend(all.iter().take(2).map(to_sx));
        items.extend(
            all.iter()
                .skip(2)
                .filter(|n| n.list().is_none() || belongs_to_the_part(n))
                .map(to_sx),
        );
    }
    for node in master.args().iter().skip(1) {
        if node.list().is_none()
            || belongs_to_the_part(node)
            || matches!(
                node.head(),
                Some("version" | "generator" | "generator_version")
            )
        {
            continue;
        }
        match node.head() {
            Some("pad") => {
                let number = node.arg_text(0).unwrap_or_default();
                let Sx::List(mut pad) = turned(node, angle) else {
                    continue;
                };
                pad.retain(|n| {
                    !matches!(n, Sx::List(l) if matches!(l.first(),
                        Some(Sx::Atom(h)) if matches!(h.as_str(),
                            "net" | "pinfunction" | "pintype" | "uuid" | "tstamp")))
                });
                if let Some(parts) = nets.get(number) {
                    pad.extend(parts.iter().cloned());
                }
                // the identifiers of the pads of this part are kept, never those of the library
                if let Some(list) = ids.get_mut(number) {
                    if !list.is_empty() {
                        pad.push(list.remove(0));
                    }
                }
                items.push(Sx::List(pad));
            }
            Some("fp_text" | "fp_text_box") => items.push(turned(node, angle)),
            _ => items.push(to_sx(node)),
        }
    }
    Ok(Sx::List(items))
}

/// Replaces, in the board `bytes`, the footprints that have a master of the same name.
pub fn relink_board(
    bytes: &[u8],
    masters: &BTreeMap<String, Node>,
    settings: &KicadSettings,
) -> Result<KicadRelinked, KicadError> {
    let text = std::str::from_utf8(bytes).map_err(|_| KicadError::NotKicad {
        expected: "a board in UTF-8".to_owned(),
        found: "bytes that are not UTF-8".to_owned(),
    })?;
    let root = parse(text, settings)?;
    if root.head() != Some("kicad_pcb") {
        return Err(KicadError::NotKicad {
            expected: "a board (kicad_pcb)".to_owned(),
            found: root.head().unwrap_or("a list without a name").to_owned(),
        });
    }
    let board_version = version_of(&root);
    let mut items = Vec::new();
    let mut without_master = 0usize;
    let mut tree: Vec<Sx> = Vec::new();
    for node in root.list().unwrap_or_default() {
        if !is_footprint(node) {
            tree.push(to_sx(node));
            continue;
        }
        let name = node.arg_text(0).unwrap_or_default();
        let Some(master) = masters.get(short_name(name)) else {
            without_master += 1;
            tree.push(to_sx(node));
            continue;
        };
        let (replaced, detail, sx) = match replace(node, master, board_version) {
            Ok(sx) => (
                true,
                format!(
                    "{} pads before, {} after",
                    node.children("pad").count(),
                    master.children("pad").count()
                ),
                sx,
            ),
            Err(why) => (false, why, to_sx(node)),
        };
        items.push(KicadRelinkItem {
            reference: reference_of(node),
            name: name.to_owned(),
            replaced,
            detail,
        });
        tree.push(sx);
    }
    Ok(KicadRelinked {
        items,
        without_master,
        text: render(&Sx::List(tree)),
    })
}
