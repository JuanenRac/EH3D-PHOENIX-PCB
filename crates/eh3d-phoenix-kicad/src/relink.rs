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
//! has a net keeps a pad of the same number, one number has one net, and the master is not drawn
//! on the bottom side, is of the same form as the board (`footprint` or the old `module`) and is
//! not saved by a newer version than the board. Each of those is named and the footprint stays as
//! it was.
//!
//! A footprint on the bottom side is replaced by the master flipped top to bottom, the way KiCad
//! stores a bottom footprint (y negated, the turn of each pad reversed, the layers of the front and the
//! back exchanged, the texts mirrored). The zones of a footprint stay as drawn in the board and the
//! zones of the master are not copied (their place on the page is not worked out here); the groups
//! of a footprint keep the members that still exist, with the identifiers of the old drawings
//! given to the new ones in order. Each of these is said in the detail of the footprint. Everything outside the footprints is the tree as it was read; the text is written again,
//! so its spacing may differ. Whether the rules still pass is for the caller to check.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::{KicadError, Language};
use crate::relink_text::{detail_text, RelinkFact};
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
    /// Why it was not, or how many pads it has before and after (English).
    pub detail: String,
    /// The same detail as facts, to say it in another language with [`Self::detail_in`].
    pub facts: Vec<RelinkFact>,
}

impl KicadRelinkItem {
    /// The detail in the given language.
    pub fn detail_in(&self, language: Language) -> String {
        detail_text(&self.facts, language)
    }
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

/// The same number with the opposite sign, as text, so that no digit changes.
fn negated(text: &str) -> String {
    if let Some(rest) = text.strip_prefix('-') {
        rest.to_owned()
    } else if text.parse::<f64>().is_ok_and(|v| v == 0.0) {
        text.to_owned()
    } else {
        format!("-{text}")
    }
}

/// The layer on the other side of the board: `F.` and `B.` exchanged, any other name as it is.
fn other_side(name: &str) -> String {
    if let Some(rest) = name.strip_prefix("F.") {
        format!("B.{rest}")
    } else if let Some(rest) = name.strip_prefix("B.") {
        format!("F.{rest}")
    } else {
        name.to_owned()
    }
}

fn text_of(sx: &Sx) -> Option<&str> {
    match sx {
        Sx::Atom(t) | Sx::Str(t) => Some(t),
        Sx::List(_) => None,
    }
}

/// Mirrors a drawing of a master for the bottom side: y of every point is negated, the layers are
/// exchanged and a text is mirrored. The `at` of pads and texts is not touched here.
fn mirrored(sx: Sx) -> Sx {
    let mut items = match sx {
        Sx::List(items) => items,
        other => return other,
    };
    let head = items.first().and_then(text_of).map(str::to_owned);
    match head.as_deref() {
        Some("start" | "end" | "center" | "mid" | "xy" | "offset" | "pos") => {
            if let Some(Sx::Atom(y)) = items.get_mut(2) {
                *y = negated(y);
            }
        }
        // the sweep of an arc of the older form runs the other way round in a mirror
        Some("angle") => {
            if let Some(Sx::Atom(sweep)) = items.get_mut(1) {
                *sweep = negated(sweep);
            }
        }
        Some("layer") => {
            if let Some(name) = items.get_mut(1) {
                match name {
                    Sx::Atom(n) | Sx::Str(n) => *n = other_side(n),
                    Sx::List(_) => {}
                }
            }
        }
        Some("layers") => {
            for name in items.iter_mut().skip(1) {
                if let Sx::Atom(n) | Sx::Str(n) = name {
                    *n = other_side(n);
                }
            }
        }
        Some("effects") => {
            let mut found = false;
            for item in &mut items {
                if let Sx::List(inner) = item {
                    if inner.first().and_then(text_of) == Some("justify") {
                        found = true;
                        if !inner.iter().any(|a| text_of(a) == Some("mirror")) {
                            inner.push(Sx::Atom("mirror".to_owned()));
                        }
                    }
                }
            }
            if !found {
                items.push(Sx::List(vec![
                    Sx::Atom("justify".to_owned()),
                    Sx::Atom("mirror".to_owned()),
                ]));
            }
        }
        _ => {}
    }
    Sx::List(items.into_iter().map(mirrored).collect())
}

/// A pad or a text of a master with the angle of the placed footprint added to its own: a board
/// holds these angles from the page, a library from the footprint. On the bottom side the drawing
/// is flipped top to bottom, as KiCad does it: y is negated, the own turn of a pad is reversed and
/// that of a text is taken from a half turn (the text is mirrored from left to right).
fn turned(node: &Node, footprint_udeg: i64, bottom: bool) -> Sx {
    let Sx::List(mut items) = to_sx(node) else {
        return to_sx(node);
    };
    let half_turn = if items.first().and_then(text_of) == Some("pad") {
        0
    } else {
        180_000_000
    };
    let angle = if bottom {
        (footprint_udeg + half_turn - angle_of(node)).rem_euclid(360_000_000)
    } else {
        (angle_of(node) + footprint_udeg).rem_euclid(360_000_000)
    };
    for item in &mut items {
        let Sx::List(at) = item else {
            continue;
        };
        if at.first() != Some(&Sx::Atom("at".to_owned())) || at.len() < 3 {
            continue;
        }
        let unlocked = at.iter().any(|a| *a == Sx::Atom("unlocked".to_owned()));
        at.truncate(3);
        if bottom {
            if let Some(Sx::Atom(y)) = at.get_mut(2) {
                *y = negated(y);
            }
        }
        if angle != 0 {
            at.push(Sx::Atom(fixed6(angle)));
        }
        if unlocked {
            at.push(Sx::Atom("unlocked".to_owned()));
        }
    }
    let turned = Sx::List(items);
    if bottom {
        mirrored(turned)
    } else {
        turned
    }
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
fn replace(
    old: &Node,
    master: &Node,
    board_version: Option<u64>,
) -> Result<(Sx, Vec<RelinkFact>), RelinkFact> {
    let bottom = old.child("layer").and_then(|l| l.arg_text(0)) == Some("B.Cu");
    if master.child("layer").and_then(|l| l.arg_text(0)) == Some("B.Cu") {
        return Err(RelinkFact::MasterOnBottom);
    }
    let mut notes: Vec<RelinkFact> = Vec::new();
    if old.head() != master.head() {
        return Err(RelinkFact::OtherFormat);
    }
    if let (Some(master), Some(board)) = (version_of(master), board_version) {
        if master > board {
            return Err(RelinkFact::NewerMaster { master, board });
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
                return Err(RelinkFact::DifferentNets {
                    number: number.clone(),
                });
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
        return Err(RelinkFact::MissingPads {
            numbers: missing.join(", "),
        });
    }

    let angle = angle_of(old);
    // the identifiers of the drawings of the old footprint by kind, in order, for the new ones
    let mut old_ids: BTreeMap<String, Vec<Sx>> = BTreeMap::new();
    for node in old.args().iter().skip(1) {
        let Some(head) = node.head() else {
            continue;
        };
        if matches!(head, "pad" | "zone" | "group" | "property") || belongs_to_the_part(node) {
            continue;
        }
        if let Some(id) = node.child("uuid").or_else(|| node.child("tstamp")) {
            old_ids.entry(head.to_owned()).or_default().push(to_sx(id));
        }
    }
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
    let mut master_zones = 0usize;
    let mut master_groups = 0usize;
    let mut model_left = false;
    for node in master.args().iter().skip(1) {
        if node.head() == Some("zone") {
            master_zones += 1;
            continue;
        }
        if node.head() == Some("group") {
            master_groups += 1;
            continue;
        }
        if bottom && node.head() == Some("model") {
            model_left = true;
        }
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
                let Sx::List(mut pad) = turned(node, angle, bottom) else {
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
            Some("fp_text" | "fp_text_box") => items.push(turned(node, angle, bottom)),
            Some("model") => items.push(to_sx(node)),
            Some(head) => {
                let drawn = if bottom {
                    mirrored(to_sx(node))
                } else {
                    to_sx(node)
                };
                let Sx::List(mut drawn) = drawn else {
                    continue;
                };
                // the identifier of the drawing in the same place of the old footprint
                drawn.retain(|n| {
                    !matches!(n, Sx::List(l) if matches!(l.first(),
                        Some(Sx::Atom(h)) if matches!(h.as_str(), "uuid" | "tstamp")))
                });
                if let Some(list) = old_ids.get_mut(head) {
                    if !list.is_empty() {
                        drawn.push(list.remove(0));
                    }
                }
                items.push(Sx::List(drawn));
            }
            None => items.push(to_sx(node)),
        }
    }
    // the zones of the board stay as they were drawn, the groups keep the members that exist
    let mut zones = 0usize;
    for node in old.args().iter().skip(1) {
        if node.head() == Some("zone") {
            items.push(to_sx(node));
            zones += 1;
        }
    }
    let present: BTreeSet<String> = items.iter().flat_map(identifiers).collect();
    for node in old.args().iter().skip(1) {
        if node.head() != Some("group") {
            continue;
        }
        let Sx::List(mut group) = to_sx(node) else {
            continue;
        };
        let name = node.arg_text(0).unwrap_or_default().to_owned();
        let mut lost = 0usize;
        let mut kept = 0usize;
        for part in &mut group {
            let Sx::List(members) = part else {
                continue;
            };
            if members.first().and_then(text_of) != Some("members") {
                continue;
            }
            let before = members.len() - 1;
            members.retain(|m| match m {
                Sx::Atom(id) | Sx::Str(id) => id == "members" || present.contains(id),
                Sx::List(_) => true,
            });
            kept = members.len() - 1;
            lost = before - kept;
        }
        if kept == 0 {
            notes.push(RelinkFact::GroupLeftOut {
                name: name.to_string(),
            });
        } else {
            if lost > 0 {
                notes.push(RelinkFact::GroupLost {
                    name: name.to_string(),
                    lost,
                });
            }
            items.push(Sx::List(group));
        }
    }
    if bottom {
        notes.push(RelinkFact::Mirrored);
    }
    if zones > 0 {
        notes.push(RelinkFact::ZonesKept(zones));
    }
    if master_zones > 0 {
        notes.push(RelinkFact::MasterZonesNotCopied(master_zones));
    }
    if master_groups > 0 {
        notes.push(RelinkFact::MasterGroupsNotCopied(master_groups));
    }
    if model_left {
        notes.push(RelinkFact::ModelNotFlipped);
    }
    Ok((Sx::List(items), notes))
}

/// The identifiers (`uuid` and `tstamp`) of a tree, as text.
fn identifiers(sx: &Sx) -> Vec<String> {
    let mut out = Vec::new();
    if let Sx::List(items) = sx {
        if matches!(items.first().and_then(text_of), Some("uuid" | "tstamp")) {
            if let Some(id) = items.get(1).and_then(text_of) {
                out.push(id.to_owned());
            }
        }
        for item in items {
            out.extend(identifiers(item));
        }
    }
    out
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
        let (replaced, facts, sx) = match replace(node, master, board_version) {
            Ok((sx, notes)) => {
                let mut facts = vec![RelinkFact::PadCounts {
                    before: node.children("pad").count(),
                    after: master.children("pad").count(),
                }];
                facts.extend(notes);
                (true, facts, sx)
            }
            Err(why) => (false, vec![why], to_sx(node)),
        };
        items.push(KicadRelinkItem {
            reference: reference_of(node),
            name: name.to_owned(),
            replaced,
            detail: detail_text(&facts, Language::En),
            facts,
        });
        tree.push(sx);
    }
    Ok(KicadRelinked {
        items,
        without_master,
        text: render(&Sx::List(tree)),
    })
}
