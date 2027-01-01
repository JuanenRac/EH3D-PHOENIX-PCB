// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-route/src/live.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The live check: the findings of the rules on a board that are proven (the confirmed list of the
//! rule check, of the net class check and the copper that touches copper of another net), and the
//! difference between two boards, so that an edit can say what it adds and what it removes.

use std::cmp::Ordering;

use eh3d_phoenix_board::Board;
use eh3d_phoenix_rules::{
    analyse_board, check_board, check_classes, codes, Finding, NetClasses, RuleValues, Severity,
};

/// The rules a board is edited under: the limits and the net classes.
#[derive(Debug, Clone, Default)]
pub struct RuleContext {
    /// The limits of the rule file.
    pub rules: RuleValues,
    /// The net classes of the rule file (the width of the tracks and the size of the vias of
    /// their nets).
    pub classes: NetClasses,
}

/// The proven findings of the rules on a board, in a fixed order.
pub fn findings(board: &Board, ctx: &RuleContext) -> Vec<Finding> {
    let mut report = check_board(board, &ctx.rules);
    if !ctx.classes.is_empty() {
        report.merge(check_classes(board, &ctx.classes, ctx.rules.min_clearance));
    }
    let mut out = report.confirmed;
    for finding in analyse_board(board, ctx.rules.connect_tolerance).confirmed {
        if finding.code == codes::COPPER_SHORT {
            out.push(finding);
        }
    }
    out.sort_by(order);
    out
}

/// The fixed order of the findings. Every field takes part, so that two lists with the same
/// findings are the same list.
pub(crate) fn order(a: &Finding, b: &Finding) -> Ordering {
    (a.rank, &a.location, a.at_nm, a.code)
        .cmp(&(b.rank, &b.location, b.at_nm, b.code))
        .then_with(|| {
            (a.rule, a.severity, a.measured_nm, a.limit_nm, &a.detail).cmp(&(
                b.rule,
                b.severity,
                b.measured_nm,
                b.limit_nm,
                &b.detail,
            ))
        })
}

/// What changed between two lists of findings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LiveDiff {
    /// Findings that the second list has and the first has not.
    pub added: Vec<Finding>,
    /// Findings that the first list has and the second has not.
    pub removed: Vec<Finding>,
}

impl LiveDiff {
    /// The added findings that are new problems or worse ones (see [`worsened`]).
    pub fn worsened(&self) -> Vec<&Finding> {
        worsened(&self.added, &self.removed)
    }

    /// True when a problem that is an error appeared or got worse.
    pub fn adds_error(&self) -> bool {
        self.worsened()
            .iter()
            .any(|f| f.severity == Severity::Error)
    }
}

/// How far a finding is from its limit; zero for one that measures nothing.
fn excess(f: &Finding) -> u64 {
    match (f.measured_nm, f.limit_nm) {
        (Some(measured), Some(limit)) => measured.abs_diff(limit),
        _ => 0,
    }
}

/// The findings of `added` that are not the same problem as one of `removed`, or a worse form of
/// it. Two findings are the same problem when rule, severity and the elements are the same; each
/// removed one stands for one added one at most. Without this, an edit that moves an error a
/// little towards its limit would count as a new error.
pub fn worsened<'a>(added: &'a [Finding], removed: &[Finding]) -> Vec<&'a Finding> {
    let mut left: Vec<&Finding> = removed.iter().collect();
    added
        .iter()
        .filter(|f| {
            let same = left
                .iter()
                .enumerate()
                .filter(|(_, old)| {
                    old.code == f.code
                        && old.rule == f.rule
                        && old.severity == f.severity
                        && old.location == f.location
                        && excess(old) >= excess(f)
                })
                .min_by_key(|(_, old)| excess(old))
                .map(|(i, _)| i);
            match same {
                Some(i) => {
                    left.swap_remove(i);
                    false
                }
                None => true,
            }
        })
        .collect()
}

/// The findings of `list` that `other` does not have, in the order of `list`.
fn only_in(list: &[Finding], other: &[Finding]) -> Vec<Finding> {
    let mut known: Vec<&Finding> = other.iter().collect();
    known.sort_by(|a, b| order(a, b));
    list.iter()
        .filter(|f| known.binary_search_by(|k| order(k, f)).is_err())
        .cloned()
        .collect()
}

/// The findings that appeared and the findings that went away.
pub fn diff(before: &[Finding], after: &[Finding]) -> LiveDiff {
    LiveDiff {
        added: only_in(after, before),
        removed: only_in(before, after),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eh3d_phoenix_board::{Id, Layer, LayerKind, Net, Track};
    use eh3d_phoenix_board::{Segment, Side};
    use eh3d_phoenix_model::{Nm, ObjectId, Point};

    fn id(n: u32) -> Id {
        ObjectId::from_parts(1_700_000_000_000, (n & 0xfff) as u16, u64::from(n)).unwrap()
    }

    fn board_with_track(width: i64) -> Board {
        let mut b = Board::default();
        b.layers.insert(
            id(1),
            Layer {
                name: "Top".into(),
                kind: LayerKind::Copper,
                side: Some(Side::Top),
            },
        );
        b.nets.insert(id(2), Net { name: "A".into() });
        b.tracks.insert(
            id(3),
            Track {
                net: id(2),
                layer: id(1),
                width: Nm::new(width).unwrap(),
                path: vec![Segment::Line {
                    start: Point::from_nm(0, 0).unwrap(),
                    end: Point::from_nm(1_000_000, 0).unwrap(),
                }],
            },
        );
        b
    }

    #[test]
    fn a_narrow_track_is_a_finding_and_widening_it_removes_it() {
        let ctx = RuleContext {
            rules: RuleValues {
                min_track_width: Nm::new(200_000).unwrap(),
                ..RuleValues::default()
            },
            classes: NetClasses::default(),
        };
        let narrow = findings(&board_with_track(100_000), &ctx);
        let wide = findings(&board_with_track(300_000), &ctx);
        let is_narrow = |f: &Finding| f.code == codes::TRACK_NARROW;
        assert_eq!(narrow.iter().filter(|f| is_narrow(f)).count(), 1);
        assert_eq!(wide.iter().filter(|f| is_narrow(f)).count(), 0);
        let d = diff(&narrow, &wide);
        assert!(d.added.is_empty() && d.removed.iter().any(is_narrow));
        assert!(!d.adds_error());
        let back = diff(&wide, &narrow);
        assert!(back.removed.is_empty() && back.adds_error());
        assert_eq!(diff(&narrow, &narrow), LiveDiff::default());
    }
}
