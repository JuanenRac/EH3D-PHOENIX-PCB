// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-boardedit/src/outline_arc_edit.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The operation `outline_arc`: an edge of the outline of the board, or of one of its openings,
//! becomes a circular arc of a given sweep, or a straight edge again. Only the arcs change, the
//! corners stay where they are, so the plan is one reversible operation of the board.

use eh3d_phoenix_board::{Board, CutoutArc, Operation, OutlineArc};
use eh3d_phoenix_model::Udeg;

use crate::codes::BoardEditError;
use crate::plan::{geometry, refused, single, Plan};

/// Plans the arc (or the straight edge) of one edge.
pub(crate) fn plan_outline_arc(
    board: &Board,
    cutout: Option<u32>,
    edge: u32,
    sweep_udeg: Option<i64>,
) -> Result<Plan, BoardEditError> {
    let sweep = match sweep_udeg {
        Some(value) => Some(Udeg::new(value).map_err(|e| geometry(e.to_string()))?),
        None => None,
    };
    let ring: &[eh3d_phoenix_model::Point] = match cutout {
        None => &board.outline,
        Some(k) => board
            .outline_cutouts
            .get(k as usize)
            .ok_or_else(|| refused(format!("the outline has no opening {k}")))?,
    };
    if edge as usize >= ring.len() {
        return Err(refused(format!(
            "the edge {edge} is not an edge of a ring of {} corners",
            ring.len()
        )));
    }
    let wanted = sweep.map(|s| OutlineArc { edge, sweep: s });
    if let Some(arc) = &wanted {
        let at = |k: usize| ring.get(k % ring.len()).copied();
        if let Some(why) = eh3d_phoenix_board::arc_problem(
            ring.len(),
            arc,
            at(edge as usize),
            at(edge as usize + 1),
        ) {
            return Err(geometry(why));
        }
    }
    let mut plan = match cutout {
        None => {
            let mut arcs: Vec<OutlineArc> = board
                .outline_arcs
                .iter()
                .copied()
                .filter(|a| a.edge != edge)
                .collect();
            arcs.extend(wanted);
            arcs.sort_by_key(|a| a.edge);
            if arcs == board.outline_arcs {
                return Err(refused("the edge is as it was asked to be"));
            }
            single(Operation::SetOutlineArcs { arcs })
        }
        Some(k) => {
            let mut arcs: Vec<CutoutArc> = board
                .cutout_arcs
                .iter()
                .copied()
                .filter(|a| !(a.cutout == k && a.edge == edge))
                .collect();
            if let Some(s) = sweep {
                arcs.push(CutoutArc {
                    cutout: k,
                    edge,
                    sweep: s,
                });
            }
            arcs.sort_by_key(|a| (a.cutout, a.edge));
            if arcs == board.cutout_arcs {
                return Err(refused("the edge is as it was asked to be"));
            }
            single(Operation::SetOutlineCutouts {
                cutouts: board.outline_cutouts.clone(),
                arcs,
            })
        }
    };
    plan.notes.push(match sweep {
        Some(s) => format!(
            "edge {edge} is an arc of {:.3} degrees",
            s.get() as f64 / 1_000_000.0
        ),
        None => format!("edge {edge} is a straight edge"),
    });
    Ok(plan)
}
