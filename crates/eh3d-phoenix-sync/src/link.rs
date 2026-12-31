// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sync/src/link.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which component is which part. The link the board holds comes first; a document read from
//! another program holds none, so a reference designator that exactly one part and one component
//! without a link bear pairs them. Once the documents hold links, a part and a component without
//! one are taken for one another only when they also have the same value: a new part named like a
//! component that the board already had on its own is a clash, not that component.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use eh3d_phoenix_board::{Board, Id};
use eh3d_phoenix_schematic::Schematic;

/// The pairs of parts and components of two documents.
pub(crate) struct Links {
    /// The component of each part that has one.
    pub component_of: BTreeMap<Id, Id>,
    /// The second and further components that hold the link of one part.
    pub second: BTreeSet<Id>,
    /// The reference designators that were paired by name.
    pub by_name: Vec<String>,
}

/// The only id that bears each reference designator; `None` for one that several bear.
fn unique<'a>(all: impl Iterator<Item = (&'a str, Id)>) -> BTreeMap<&'a str, Option<Id>> {
    let mut found: BTreeMap<&str, Option<Id>> = BTreeMap::new();
    for (refdes, id) in all {
        found
            .entry(refdes)
            .and_modify(|one| *one = None)
            .or_insert(Some(id));
    }
    found
}

/// Pairs the parts of the schematic with the components of the board.
pub(crate) fn links(schematic: &Schematic, board: &Board) -> Links {
    let mut component_of: BTreeMap<Id, Id> = BTreeMap::new();
    let mut second: BTreeSet<Id> = BTreeSet::new();
    for (cid, component) in &board.components {
        let Some(pid) = component.symbol else {
            continue;
        };
        if !schematic.parts.contains_key(&pid) {
            continue;
        }
        match component_of.entry(pid) {
            Entry::Occupied(_) => {
                second.insert(*cid);
            }
            Entry::Vacant(slot) => {
                slot.insert(*cid);
            }
        }
    }
    let parts = unique(
        schematic
            .parts
            .iter()
            .filter(|(id, _)| !component_of.contains_key(*id))
            .map(|(id, p)| (p.refdes.as_str(), *id)),
    );
    let components = unique(
        board
            .components
            .iter()
            .filter(|(_, c)| c.symbol.is_none())
            .map(|(id, c)| (c.refdes.as_str(), *id)),
    );
    let none_linked = component_of.is_empty();
    let mut by_name = Vec::new();
    for (refdes, part) in parts {
        let (Some(part), Some(Some(component))) = (part, components.get(refdes)) else {
            continue;
        };
        let same_value = schematic.parts[&part].value == board.components[component].value;
        if !refdes.is_empty() && (none_linked || same_value) {
            component_of.insert(part, *component);
            by_name.push(refdes.to_owned());
        }
    }
    Links {
        component_of,
        second,
        by_name,
    }
}

/// The reference designators of the parts and components that no link joins and that are taken
/// for one another because they are named the same.
pub fn paired_by_name(schematic: &Schematic, board: &Board) -> Vec<String> {
    links(schematic, board).by_name
}

/// Why a schematic with sheet symbols is neither compared nor transferred.
pub const HIERARCHY_NOT_EXPANDED: &str = "the schematic has sheet symbols, which the transfer does not expand yet: the parts and connections of the sheets would be missing, so nothing is compared or changed";
