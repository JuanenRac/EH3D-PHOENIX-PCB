// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-board/src/stack.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The checks of the ordered stack of copper layers (`Board::copper_stack`).
//!
//! The stack says which copper layer is the top one, which are inner and which is the bottom one.
//! It may be empty (the order is not given); when it is not, it must list every copper layer of
//! the board exactly once and nothing else.

use std::collections::BTreeSet;

use eh3d_diagnostic::{Category, Diagnostic, Recoverability, Severity};

use crate::model::{Board, Id, LayerKind, Via};

/// The stack names a layer that does not exist, is not copper or is listed twice.
pub const STACK_ENTRY_INVALID: &str = "PHOENIX-BOARD-012";
/// The stack is given but leaves out a copper layer of the board.
pub const STACK_INCOMPLETE: &str = "PHOENIX-BOARD-013";

/// The codes of this module with their titles.
pub const REGISTRY: &[(&str, &str)] = &[
    (STACK_ENTRY_INVALID, "Copper stack entry is invalid"),
    (STACK_INCOMPLETE, "Copper stack leaves out a copper layer"),
];

fn make(code: &'static str, detail: String) -> Diagnostic {
    let title = REGISTRY
        .iter()
        .find(|(c, _)| *c == code)
        .map_or("", |(_, t)| *t);
    Diagnostic::new(0, Severity::Error, format!("{title}: {detail}"))
        .with_code(code)
        .with_category(Category::Geometric)
        .with_recoverability(Recoverability::Unrecoverable)
}

/// The largest layer number a pair of layers may name.
pub const MAX_PAIR_LAYER: usize = 64;

/// What a via is in a stack of copper layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViaKind {
    /// From the first copper layer to the last one.
    Through,
    /// From one outer layer to an inner one.
    Blind,
    /// Between two inner layers.
    Buried,
}

/// The kind of a via that joins the layers `lo` to `hi` (counted from 0 at the top) of a stack of
/// `layers` copper layers.
pub fn via_kind(lo: usize, hi: usize, layers: usize) -> ViaKind {
    match (lo == 0, hi + 1 >= layers) {
        (true, true) => ViaKind::Through,
        (false, false) => ViaKind::Buried,
        _ => ViaKind::Blind,
    }
}

/// A pair of copper layers that vias may be drilled between, counted from 1 at the top of the
/// stack, with the drill and the pad diameter of such a via when they differ from the usual ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViaPair {
    /// The upper layer, from 1.
    pub from: usize,
    /// The lower layer, above `from`.
    pub to: usize,
    /// The drill of a via of this pair in nanometres.
    pub drill_nm: Option<i64>,
    /// The pad diameter of a via of this pair in nanometres.
    pub diameter_nm: Option<i64>,
}

impl ViaPair {
    /// Reads `FROM-TO` or `FROM-TO,DRILL_NM,DIAMETER_NM` (`1-2,100000,300000`).
    pub fn parse(text: &str) -> Option<ViaPair> {
        let mut parts = text.split(',').map(str::trim);
        let (from, to) = parts.next()?.split_once('-')?;
        let from: usize = from.trim().parse().ok()?;
        let to: usize = to.trim().parse().ok()?;
        if from < 1 || to <= from || to > MAX_PAIR_LAYER {
            return None;
        }
        let (drill_nm, diameter_nm) = match (parts.next(), parts.next(), parts.next()) {
            (None, _, _) => (None, None),
            (Some(drill), Some(diameter), None) => {
                let drill: i64 = drill.parse().ok()?;
                let diameter: i64 = diameter.parse().ok()?;
                if drill < 1 || diameter <= drill || diameter >= 1 << 30 {
                    return None;
                }
                (Some(drill), Some(diameter))
            }
            _ => return None,
        };
        Some(ViaPair {
            from,
            to,
            drill_nm,
            diameter_nm,
        })
    }

    /// Adds the pair written in `text` to a list; false when it cannot be read or the same two
    /// layers are in the list already.
    pub fn add_to(list: &mut Vec<ViaPair>, text: &str) -> bool {
        match ViaPair::parse(text) {
            Some(p) if !list.iter().any(|q| (q.from, q.to) == (p.from, p.to)) => {
                list.push(p);
                true
            }
            _ => false,
        }
    }

    /// The pair of a list that joins exactly the layers `lo` and `hi`, counted from 0.
    pub fn of(list: &[ViaPair], lo: usize, hi: usize) -> Option<&ViaPair> {
        list.iter().find(|p| p.from == lo + 1 && p.to == hi + 1)
    }
}

/// The span (from 0, the upper layer first) of the via that changes between the layers `a` and `b`
/// of a stack of `layers`: the shortest listed pair that holds both, the upper one among equals,
/// and the through via when no listed pair does. A pair below the last layer of the stack is not
/// used.
pub fn via_span_for(pairs: &[ViaPair], layers: usize, a: usize, b: usize) -> (usize, usize) {
    let (lo, hi) = (a.min(b), a.max(b));
    pairs
        .iter()
        .filter(|p| p.to <= layers && p.from <= lo + 1 && p.to > hi)
        .min_by_key(|p| (p.to - p.from, p.from))
        .map_or((0, layers.saturating_sub(1).max(hi)), |p| {
            (p.from - 1, p.to - 1)
        })
}

impl Board {
    /// The places in the stack (from 0, the upper first) of the two ends of a via; none when the
    /// stack does not place both.
    pub fn via_span(&self, via: &Via) -> Option<(usize, usize)> {
        let place = |id: Id| self.copper_stack.iter().position(|l| *l == id);
        let (a, b) = (place(via.from_layer)?, place(via.to_layer)?);
        Some((a.min(b), a.max(b)))
    }

    /// The copper layers a via has copper on: every layer of the stack between its two ends, or
    /// its two ends when the stack does not place them. A through via of a board of four layers
    /// is also on the two inner ones.
    pub fn via_layers(&self, via: &Via) -> Vec<Id> {
        let place = |id: Id| self.copper_stack.iter().position(|l| *l == id);
        match (place(via.from_layer), place(via.to_layer)) {
            (Some(a), Some(b)) => self.copper_stack[a.min(b)..=a.max(b)].to_vec(),
            _ => vec![via.from_layer, via.to_layer],
        }
    }

    /// The problems of the copper stack, in a fixed order. Nothing when the stack is empty.
    pub fn stack_problems(&self) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        if self.copper_stack.is_empty() {
            return out;
        }
        let mut seen = BTreeSet::new();
        for layer in &self.copper_stack {
            match self.layers.get(layer) {
                None => out.push(make(
                    STACK_ENTRY_INVALID,
                    format!("layer {layer} does not exist"),
                )),
                Some(l) if l.kind != LayerKind::Copper => out.push(make(
                    STACK_ENTRY_INVALID,
                    format!("layer {layer} is not a copper layer"),
                )),
                Some(_) => {}
            }
            if !seen.insert(*layer) {
                out.push(make(
                    STACK_ENTRY_INVALID,
                    format!("layer {layer} is listed twice"),
                ));
            }
        }
        for (id, layer) in &self.layers {
            if layer.kind == LayerKind::Copper && !seen.contains(id) {
                out.push(make(
                    STACK_INCOMPLETE,
                    format!("copper layer {id} is not in the stack"),
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Id, Layer};
    use crate::ops::Operation;
    use eh3d_phoenix_model::ObjectId;

    fn id(n: u16) -> Id {
        ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
    }

    fn board() -> (Board, [Id; 4]) {
        let ids = [id(1), id(2), id(3), id(4)];
        let mut b = Board::default();
        for (i, kind) in [
            (0, LayerKind::Copper),
            (1, LayerKind::Copper),
            (2, LayerKind::Copper),
            (3, LayerKind::Silkscreen),
        ] {
            b.layers.insert(
                ids[i],
                Layer {
                    name: format!("L{i}"),
                    kind,
                    side: None,
                },
            );
        }
        (b, ids)
    }

    #[test]
    fn pairs_of_layers_are_read_and_bad_ones_refused() {
        let p = ViaPair::parse("1-2").unwrap();
        assert_eq!((p.from, p.to, p.drill_nm), (1, 2, None));
        let p = ViaPair::parse(" 2-3, 100000, 300000 ").unwrap();
        assert_eq!((p.drill_nm, p.diameter_nm), (Some(100_000), Some(300_000)));
        for bad in [
            "",
            "1",
            "2-1",
            "1-1",
            "0-2",
            "1-65",
            "1-2,100",
            "1-2,300,300",
            "1-2,0,5",
            "1-2,1,2,3",
        ] {
            assert!(ViaPair::parse(bad).is_none(), "{bad}");
        }
        let mut list = Vec::new();
        assert!(ViaPair::add_to(&mut list, "1-2"));
        assert!(!ViaPair::add_to(&mut list, "1-2,100000,300000"));
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn the_span_of_a_change_of_layer_follows_the_listed_pairs() {
        let pairs: Vec<ViaPair> = ["1-2", "1-3", "3-4", "5-6"]
            .iter()
            .map(|t| ViaPair::parse(t).unwrap())
            .collect();
        assert_eq!(via_span_for(&[], 4, 0, 1), (0, 3));
        assert_eq!(via_span_for(&pairs, 4, 1, 0), (0, 1));
        assert_eq!(via_span_for(&pairs, 4, 1, 2), (0, 2));
        assert_eq!(via_span_for(&pairs, 4, 2, 3), (2, 3));
        assert_eq!(via_span_for(&pairs, 4, 0, 3), (0, 3));
        // the pair 5-6 does not exist on a board of four layers
        assert_eq!(via_span_for(&pairs, 4, 1, 3), (0, 3));
        assert_eq!(via_kind(0, 3, 4), ViaKind::Through);
        assert_eq!(via_kind(0, 1, 4), ViaKind::Blind);
        assert_eq!(via_kind(2, 3, 4), ViaKind::Blind);
        assert_eq!(via_kind(1, 2, 4), ViaKind::Buried);
    }

    #[test]
    fn an_empty_stack_is_allowed_and_a_complete_one_is_clean() {
        let (mut b, ids) = board();
        assert!(b.stack_problems().is_empty());
        assert!(b
            .validate()
            .iter()
            .all(|d| d.code.as_deref() != Some(STACK_INCOMPLETE)));
        b.copper_stack = vec![ids[0], ids[1], ids[2]];
        assert!(b.stack_problems().is_empty());
        assert!(b.is_consistent());
    }

    #[test]
    fn the_place_in_the_stack_gives_the_function() {
        use crate::model::StackFunction::{Bottom, Inner, Top};
        let (mut b, ids) = board();
        assert_eq!(b.stack_position(ids[0]), None);
        b.copper_stack = vec![ids[2]];
        assert_eq!(b.stack_position(ids[2]), Some((1, Top)));
        b.copper_stack = vec![ids[0], ids[1], ids[2]];
        assert_eq!(b.stack_position(ids[0]), Some((1, Top)));
        assert_eq!(b.stack_position(ids[1]), Some((2, Inner)));
        assert_eq!(b.stack_position(ids[2]), Some((3, Bottom)));
        assert_eq!(b.stack_position(ids[3]), None);
    }

    #[test]
    fn each_kind_of_problem_has_its_code() {
        let (mut b, ids) = board();
        let codes = |b: &Board| -> Vec<String> {
            b.stack_problems()
                .iter()
                .filter_map(|d| d.code.as_deref().map(str::to_owned))
                .collect()
        };
        b.copper_stack = vec![ids[0], ids[1]];
        assert_eq!(codes(&b), vec![STACK_INCOMPLETE]);
        b.copper_stack = vec![ids[0], ids[1], ids[2], ids[3]];
        assert_eq!(codes(&b), vec![STACK_ENTRY_INVALID]);
        b.copper_stack = vec![ids[0], ids[1], ids[2], id(99)];
        assert_eq!(codes(&b), vec![STACK_ENTRY_INVALID]);
        b.copper_stack = vec![ids[0], ids[1], ids[2], ids[0]];
        assert_eq!(codes(&b), vec![STACK_ENTRY_INVALID]);
        assert!(!b.is_consistent());
    }

    #[test]
    fn setting_the_stack_is_an_operation_with_an_exact_inverse() {
        let (mut b, ids) = board();
        let before = b.clone();
        let undo = b
            .apply(&Operation::SetCopperStack {
                stack: vec![ids[0], ids[1], ids[2]],
            })
            .unwrap();
        assert_eq!(b.copper_stack.len(), 3);
        b.apply(&undo).unwrap();
        assert_eq!(b, before);
        // refused: a missing layer, a layer that is not copper, a repeated layer; the board stays
        for bad in [vec![id(99)], vec![ids[3]], vec![ids[0], ids[0]]] {
            assert!(b.apply(&Operation::SetCopperStack { stack: bad }).is_err());
            assert_eq!(b, before);
        }
    }

    #[test]
    fn the_stack_is_additive_in_the_file() {
        let (mut b, ids) = board();
        let without = String::from_utf8(b.to_bytes().unwrap()).unwrap();
        assert!(
            !without.contains("copper_stack"),
            "an empty stack is not written"
        );
        assert_eq!(Board::from_bytes(without.as_bytes()).unwrap(), b);
        b.copper_stack = vec![ids[0], ids[1], ids[2]];
        let with = b.to_bytes().unwrap();
        assert!(String::from_utf8(with.clone())
            .unwrap()
            .contains("copper_stack"));
        assert_eq!(Board::from_bytes(&with).unwrap(), b);
    }

    #[test]
    fn the_documented_table_has_every_code_of_this_module() {
        let doc = include_str!("../../../docs/ERROR_CODES.md");
        for (code, title) in REGISTRY {
            let row = doc
                .lines()
                .find(|l| l.starts_with(&format!("| {code} |")))
                .unwrap_or_else(|| panic!("{code} is not documented"));
            assert!(row.contains(title), "{code}: {row}");
        }
    }
}
