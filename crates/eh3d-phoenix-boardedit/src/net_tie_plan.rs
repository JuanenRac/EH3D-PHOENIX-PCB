// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-boardedit/src/net_tie_plan.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The plans of the net ties (`docs/NET_TIES.md`): a click on two pads ties them or unties the
//! second one, and a whole footprint can be given its groups at once. Both end in one
//! `Operation::SetNetTies`, so that one undo restores the groups the footprint had.

use std::collections::BTreeSet;

use eh3d_phoenix_board::{Board, Footprint, Id, Operation, PadRef, TieCopper};
use eh3d_phoenix_model::{Nm, Point};

use crate::plan::{refused, single, Plan};
use crate::BoardEditError;

/// The footprint and the number of a pad of a placed component.
fn number_of(board: &Board, pad: PadRef) -> Result<(Id, String), BoardEditError> {
    let component = board
        .components
        .get(&pad.component)
        .ok_or_else(|| refused(format!("no component {}", pad.component)))?;
    let number = board
        .footprints
        .get(&component.footprint)
        .and_then(|f| f.pads.get(&pad.pad))
        .map(|p| p.number.clone())
        .ok_or_else(|| refused(format!("no pad {}.{}", pad.component, pad.pad)))?;
    Ok((component.footprint, number))
}

/// The groups after tying `a` and `b`, or after untying `b` when they are tied already.
pub(crate) fn toggled(groups: &[Vec<String>], a: &str, b: &str) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = groups.to_vec();
    let find = |out: &[Vec<String>], n: &str| out.iter().position(|g| g.iter().any(|x| x == n));
    match (find(&out, a), find(&out, b)) {
        (Some(x), Some(y)) if x == y => out[y].retain(|n| n != b),
        (Some(x), Some(y)) => {
            let moved = std::mem::take(&mut out[y]);
            out[x].extend(moved);
        }
        (Some(x), None) => out[x].push(b.to_owned()),
        (None, Some(y)) => out[y].push(a.to_owned()),
        (None, None) => out.push(vec![a.to_owned(), b.to_owned()]),
    }
    out.retain(|g| g.len() >= 2);
    out
}

/// Whether a piece is a plain strip from the centre of one pad to the centre of another: what
/// the tie tool draws, and so what it may draw again.
fn is_strip(footprint: &Footprint, piece: &TieCopper) -> bool {
    let at_pad = |p: &Point| footprint.pads.values().any(|pad| pad.at == *p);
    !piece.filled && piece.points.len() == 2 && piece.points.iter().all(at_pad)
}

/// The strips that bridge each group, pad after pad: as wide as the narrower side of the two pads,
/// on a copper layer both are on. Two pads with no such layer get no strip (the check of the board
/// says that the tie is open).
fn strips(board: &Board, footprint: &Footprint, groups: &[Vec<String>]) -> Vec<TieCopper> {
    let side = |shape: eh3d_phoenix_board::PadShape| match shape {
        eh3d_phoenix_board::PadShape::Circle { diameter } => diameter,
        eh3d_phoenix_board::PadShape::Rect { width, height }
        | eh3d_phoenix_board::PadShape::Oblong { width, height } => width.min(height),
    };
    let mut out = Vec::new();
    for group in groups {
        let pads: Vec<_> = group
            .iter()
            .filter_map(|number| footprint.pads.values().find(|p| &p.number == number))
            .collect();
        for pair in pads.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let layer = a.layers.iter().copied().find(|l| {
                b.layers.contains(l)
                    && board
                        .layers
                        .get(l)
                        .is_some_and(|x| x.kind == eh3d_phoenix_board::LayerKind::Copper)
            });
            let width: Nm = side(a.shape).min(side(b.shape));
            if let (Some(layer), true) = (layer, a.at != b.at && width.get() > 0) {
                out.push(TieCopper {
                    layer,
                    points: vec![a.at, b.at],
                    width,
                    filled: false,
                });
            }
        }
    }
    out
}

/// The operation that gives a footprint these groups and the bridge that goes with them. A bridge
/// drawn by something else (a shape read from a file) is kept as it is; the strips of the tool are
/// drawn again for the new groups; a footprint with no tie has no bridge.
fn ties_with_bridge(board: &Board, footprint: Id, groups: Vec<Vec<String>>) -> Operation {
    let ties = Operation::SetNetTies {
        footprint,
        groups: groups.clone(),
    };
    let Some(fp) = board.footprints.get(&footprint) else {
        return ties;
    };
    let before = board.tie_copper(footprint);
    let drawn: Vec<TieCopper> = before
        .iter()
        .filter(|piece| !is_strip(fp, piece))
        .cloned()
        .collect();
    let copper = if groups.iter().all(|g| g.len() < 2) {
        Vec::new()
    } else if drawn.is_empty() {
        strips(board, fp, &groups)
    } else {
        drawn
    };
    if copper == before {
        return ties;
    }
    let bridge = Operation::SetNetTieCopper { footprint, copper };
    Operation::Batch {
        ops: vec![ties, bridge],
    }
}

/// The plan that ties two pads of one footprint, or unties the second one.
pub(crate) fn tie_pair(board: &Board, a: PadRef, b: PadRef) -> Result<Plan, BoardEditError> {
    if a == b {
        return Err(refused("the two pads are the same pad"));
    }
    let ((fa, na), (fb, nb)) = (number_of(board, a)?, number_of(board, b)?);
    if fa != fb {
        return Err(refused(
            "a net tie joins pads of one footprint: the two pads are of different footprints",
        ));
    }
    if na == nb {
        return Err(refused("the two pads have the same number"));
    }
    let groups = toggled(board.net_tie_groups(fa), &na, &nb);
    Ok(single(ties_with_bridge(board, fa, groups)))
}

/// The plan that gives a footprint these groups of pad numbers.
pub(crate) fn set_groups(
    board: &Board,
    footprint: Id,
    groups: &[Vec<String>],
) -> Result<Plan, BoardEditError> {
    let fp = board
        .footprints
        .get(&footprint)
        .ok_or_else(|| refused(format!("no footprint {footprint}")))?;
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for group in groups {
        if group.len() < 2 {
            return Err(refused("a net tie holds at least two pads"));
        }
        for number in group {
            if !fp.pads.values().any(|p| &p.number == number) {
                return Err(refused(format!("the footprint has no pad {number} to tie")));
            }
            if !seen.insert(number.as_str()) {
                return Err(refused(format!("pad {number} is in more than one net tie")));
            }
        }
    }
    if board.net_tie_groups(footprint) == groups {
        return Err(refused("the footprint has these net ties already"));
    }
    Ok(single(ties_with_bridge(board, footprint, groups.to_vec())))
}

/// The groups of pad numbers written as text, `1,2;3,4`: groups apart by `;`, numbers by `,`.
/// Empty text is no group. A group with a single number is refused by the plan, not here.
pub fn parse_groups(text: &str) -> Vec<Vec<String>> {
    text.split(';')
        .map(|group| {
            group
                .split(',')
                .map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|g| !g.is_empty())
        .collect()
}

/// The groups as the text `parse_groups` reads.
pub fn groups_text(groups: &[Vec<String>]) -> String {
    groups
        .iter()
        .map(|g| g.join(","))
        .collect::<Vec<_>>()
        .join(";")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::OPERATION_REFUSED;
    use crate::edit::BoardEdit;
    use crate::ops::EditOp;
    use crate::settings::BoardEditSettings;
    use crate::testutil::{fixture, strict_rules, Fixture};

    fn editor(f: &Fixture) -> BoardEdit {
        BoardEdit::new(
            f.board.clone(),
            strict_rules(),
            BoardEditSettings::default(),
        )
        .unwrap()
    }

    fn g(list: &[&[&str]]) -> Vec<Vec<String>> {
        list.iter()
            .map(|g| g.iter().map(|n| (*n).to_owned()).collect())
            .collect()
    }

    #[test]
    fn tying_merges_adds_and_unties() {
        // nothing yet: a new group
        let one = toggled(&[], "1", "2");
        assert_eq!(one, g(&[&["1", "2"]]));
        // one pad is in a group: the other joins it, from either side
        assert_eq!(toggled(&one, "2", "3"), g(&[&["1", "2", "3"]]));
        assert_eq!(toggled(&one, "3", "1"), g(&[&["1", "2", "3"]]));
        // two groups merge
        let two = g(&[&["1", "2"], &["3", "4"]]);
        assert_eq!(toggled(&two, "2", "3"), g(&[&["1", "2", "3", "4"]]));
        // tied already: the second one leaves, and a group left with one pad goes
        assert_eq!(toggled(&one, "1", "2"), Vec::<Vec<String>>::new());
        let three = g(&[&["1", "2", "3"]]);
        assert_eq!(toggled(&three, "1", "3"), g(&[&["1", "2"]]));
    }

    #[test]
    fn the_text_of_the_groups_reads_and_writes_back() {
        assert_eq!(parse_groups("1,2; 3 ,4"), g(&[&["1", "2"], &["3", "4"]]));
        assert_eq!(parse_groups(""), Vec::<Vec<String>>::new());
        assert_eq!(parse_groups(" ; ,"), Vec::<Vec<String>>::new());
        assert_eq!(groups_text(&g(&[&["1", "2"], &["3", "4"]])), "1,2;3,4");
        assert_eq!(
            parse_groups(&groups_text(&g(&[&["A1", "B2"]]))),
            g(&[&["A1", "B2"]])
        );
    }

    #[test]
    fn two_pads_are_tied_untied_and_undone() {
        let f = fixture();
        let mut e = editor(&f);
        let (a, b) = (f.pad(f.r1, f.pad1), f.pad(f.r1, f.pad2));
        e.apply(&EditOp::NetTie { a, b }).unwrap();
        assert!(e.board().is_net_tied(f.footprint, "1", "2"));
        assert!(e.board().is_consistent(), "{:?}", e.board().validate());
        // the same click again unties
        e.apply(&EditOp::NetTie { a, b }).unwrap();
        assert!(e.board().net_ties.is_empty());
        // undo and redo bring the tie back and take it away again
        assert!(e.undo());
        assert!(e.board().is_net_tied(f.footprint, "1", "2"));
        assert!(e.undo());
        assert!(e.board().net_ties.is_empty());
        assert!(e.redo());
        assert!(e.board().is_net_tied(f.footprint, "2", "1"));
    }

    #[test]
    fn the_tool_draws_the_bridge_and_takes_it_away_with_the_tie() {
        let f = fixture();
        let mut e = editor(&f);
        let (a, b) = (f.pad(f.r1, f.pad1), f.pad(f.r1, f.pad2));
        e.apply(&EditOp::NetTie { a, b }).unwrap();
        let copper = e.board().tie_copper(f.footprint).to_vec();
        assert_eq!(copper.len(), 1);
        assert_eq!(copper[0].points.len(), 2);
        assert!(copper[0].width.get() > 0 && !copper[0].filled);
        assert!(e.board().is_consistent(), "{:?}", e.board().validate());
        // one undo takes both away, and redo brings both back
        assert!(e.undo());
        assert!(e.board().net_tie_copper.is_empty() && e.board().net_ties.is_empty());
        assert!(e.redo());
        assert_eq!(e.board().tie_copper(f.footprint), copper);
        e.apply(&EditOp::NetTie { a, b }).unwrap();
        assert!(e.board().net_tie_copper.is_empty());
    }

    #[test]
    fn the_tie_is_of_the_footprint_so_the_other_part_has_it_too() {
        let f = fixture();
        let mut e = editor(&f);
        e.apply(&EditOp::NetTie {
            a: f.pad(f.r2, f.pad1),
            b: f.pad(f.r1, f.pad2),
        })
        .unwrap();
        assert_eq!(e.board().net_tie_groups(f.footprint).len(), 1);
    }

    #[test]
    fn a_tie_that_makes_no_sense_is_refused_and_changes_nothing() {
        let f = fixture();
        let mut e = editor(&f);
        let a = f.pad(f.r1, f.pad1);
        // the same pad
        assert_eq!(
            e.apply(&EditOp::NetTie { a, b: a }).unwrap_err().code,
            OPERATION_REFUSED
        );
        // a pad that is not there
        let ghost = f.pad(f.r1, crate::testutil::id(99));
        assert_eq!(
            e.apply(&EditOp::NetTie { a, b: ghost }).unwrap_err().code,
            OPERATION_REFUSED
        );
        assert!(e.board().net_ties.is_empty());
    }

    #[test]
    fn pads_of_two_footprints_are_not_tied() {
        let mut f = fixture();
        // a second footprint with its own pad, on a second component
        let mut other = f.board.footprints.get(&f.footprint).unwrap().clone();
        other.name = "other".to_owned();
        let other_id = crate::testutil::id(70);
        let other_pad = *other.pads.keys().next().unwrap();
        f.board.footprints.insert(other_id, other);
        let mut c = f.board.components.get(&f.r2).unwrap().clone();
        c.refdes = "R3".to_owned();
        c.footprint = other_id;
        let r3 = crate::testutil::id(71);
        f.board.components.insert(r3, c);
        let mut e = editor(&f);
        let err = e
            .apply(&EditOp::NetTie {
                a: f.pad(f.r1, f.pad1),
                b: f.pad(r3, other_pad),
            })
            .unwrap_err();
        assert_eq!(err.code, OPERATION_REFUSED);
        assert!(err.detail.contains("different footprints"));
    }

    #[test]
    fn the_groups_of_a_footprint_are_set_at_once_and_checked() {
        let f = fixture();
        let mut e = editor(&f);
        let set = |groups: Vec<Vec<String>>| EditOp::SetNetTies {
            footprint: f.footprint,
            groups,
        };
        for bad in [
            g(&[&["1"]]),
            g(&[&["1", "9"]]),
            g(&[&["1", "2"], &["2", "1"]]),
        ] {
            assert_eq!(e.apply(&set(bad)).unwrap_err().code, OPERATION_REFUSED);
        }
        e.apply(&set(g(&[&["1", "2"]]))).unwrap();
        assert!(e.board().is_net_tied(f.footprint, "1", "2"));
        // the same groups again do nothing and are said
        assert_eq!(
            e.apply(&set(g(&[&["1", "2"]]))).unwrap_err().code,
            OPERATION_REFUSED
        );
        // an empty list takes them away, as one step
        e.apply(&set(Vec::new())).unwrap();
        assert!(e.board().net_ties.is_empty());
        assert!(e.undo());
        assert!(e.board().is_net_tied(f.footprint, "1", "2"));
        let missing = EditOp::SetNetTies {
            footprint: crate::testutil::id(99),
            groups: Vec::new(),
        };
        assert_eq!(e.apply(&missing).unwrap_err().code, OPERATION_REFUSED);
    }
}
