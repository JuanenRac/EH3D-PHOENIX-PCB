// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-rules/src/advanced/checks_creep.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The clearance in the air and the creepage along the surface of the board between copper of
//! two nets with a voltage between them, against a table that the person enters in the settings
//! (`creepage_row`) and names after the standard it came from (`creepage_standard`). No table and
//! no figure of a standard comes with the program.
//!
//! The clearance is the gap between the copper on one layer, as in the isolation check. The
//! creepage is the shortest path along the surface between the copper, which goes round the
//! cutouts that the settings say are followed (`creepage_slot_follow_nm`) and never leaves the
//! outline; where no wall is in the way it is the same as the clearance.

use super::checks::{both, judge, net_name, shares_layer, Ctx, Verdict};
use super::creep_path::{shortest, Barriers};
use super::{make, not_judged, R_CREEPAGE};
use crate::report::Report;
use eh3d_phoenix_board::ArcSettings;

/// A margin in nanometres under which the paths in floating point are not told apart from the
/// limit.
const PATH_MARGIN_NM: f64 = 2.0;

fn volts_of(ctx: &Ctx<'_>, net: Option<eh3d_phoenix_board::Id>) -> Option<i64> {
    let name = net_name(ctx.board, net)?;
    ctx.cfg.voltages.get(name).copied()
}

/// The standard named in the settings, for the text of a finding.
fn basis(ctx: &Ctx<'_>) -> String {
    let name = if ctx.cfg.creepage_standard.is_empty() {
        "a standard that is not named"
    } else {
        ctx.cfg.creepage_standard.as_str()
    };
    if ctx.cfg.creepage_confirmed {
        format!("the table entered for {name}")
    } else {
        format!("the table entered for {name}, to be confirmed against the standard")
    }
}

/// Clearance and creepage of the pairs of nets that have a voltage between them.
pub(super) fn creepage(ctx: &Ctx<'_>, out: &mut Report) {
    let Some(severity) = ctx.cfg.creepage_level else {
        return;
    };
    let cfg = ctx.cfg;
    if cfg.voltages.len() < 2 {
        return;
    }
    if cfg.creepage_rows.is_empty() {
        out.inconclusive.push(not_judged(
            "clearance and creepage".to_owned(),
            "the check is on but the settings have no creepage_row: no table of a standard comes with the program",
        ));
        return;
    }
    let margin = cfg
        .creepage_rows
        .iter()
        .map(|r| r.clearance_nm.max(r.creepage_nm))
        .max()
        .unwrap_or(0);
    let outline = ctx.board.outline_polygon(&ArcSettings::current());
    let cutouts = ctx.board.cutout_polygons(&ArcSettings::current());
    let walls = Barriers::new(&outline, &cutouts, cfg.creepage_slot_follow_nm);
    let volts: Vec<Option<i64>> = ctx.items.iter().map(|c| volts_of(ctx, c.net)).collect();
    // a path is never shorter than the straight gap, so a pair whose gap is over the largest
    // limit cannot be under it by the path either
    for (i, j) in ctx.pairs(i128::from(margin)) {
        let (a, b) = (&ctx.items[i], &ctx.items[j]);
        let (Some(va), Some(vb)) = (volts[i], volts[j]) else {
            continue;
        };
        let dv = (va - vb).abs();
        if a.net == b.net || dv == 0 || !shares_layer(a, b) || a.tied_with(b) {
            continue;
        }
        let location = both(&a.label, &b.label);
        let at = a.prim.first_point();
        let (x, y) = (at.x_nm.get(), at.y_nm.get());
        let Some(row) = cfg.creepage_rows.iter().find(|r| r.up_to_volts >= dv) else {
            out.inconclusive.push(
                not_judged(
                    location,
                    &format!(
                        "{dv} V between the nets is above the last row of the table of creepage"
                    ),
                )
                .at(x, y),
            );
            continue;
        };
        // clearance in the air: the gap on the layer
        match judge(&a.prim, &b.prim, i128::from(row.clearance_nm)) {
            Verdict::Violates(gap) => out.confirmed.push(
                make(&R_CREEPAGE, severity, location.clone())
                    .at(x, y)
                    .values(gap, row.clearance_nm)
                    .why(&format!(
                        "clearance in the air, {dv} V between the nets, by {}",
                        basis(ctx)
                    )),
            ),
            Verdict::Maybe | Verdict::Unknown => out.inconclusive.push(
                not_judged(
                    location.clone(),
                    "the shape is too coarse, or the numbers too large, to judge the clearance",
                )
                .at(x, y)
                .limit(row.clearance_nm),
            ),
            Verdict::Clear => {}
        }
        // creepage along the surface
        let required = row.creepage_nm;
        if required <= 0 {
            continue;
        }
        let straight = judge(&a.prim, &b.prim, i128::from(required));
        if matches!(straight, Verdict::Clear) {
            // the path is never shorter than the straight gap
            continue;
        }
        let paths = shortest(&a.prim.centre_lines(), &b.prim.centre_lines(), &walls);
        let Some(path) = paths else {
            continue;
        };
        if !path.blocked {
            // no wall in the way: the creepage is the gap, and the exact test above decides
            match straight {
                Verdict::Violates(gap) => out.confirmed.push(
                    make(&R_CREEPAGE, severity, location)
                        .at(x, y)
                        .values(gap, required)
                        .why(&format!(
                            "creepage along the surface, {dv} V between the nets, by {}",
                            basis(ctx)
                        )),
                ),
                Verdict::Maybe | Verdict::Unknown => out.inconclusive.push(
                    not_judged(
                        location,
                        "the shape is too coarse, or the numbers too large, to judge the creepage",
                    )
                    .at(x, y)
                    .limit(required),
                ),
                Verdict::Clear => {}
            }
            continue;
        }
        let half = |p: &crate::geometry::Prim, wide: bool| -> f64 {
            (if wide { p.hi } else { p.lo }) as f64 / 2.0
        };
        let upper = path.upper - half(&a.prim, false) - half(&b.prim, false);
        let lower = path.lower - half(&a.prim, true) - half(&b.prim, true);
        let limit = required as f64;
        if upper + PATH_MARGIN_NM < limit {
            out.confirmed.push(
                make(&R_CREEPAGE, severity, location)
                    .at(x, y)
                    .values(upper.round().max(0.0) as i64, required)
                    .why(&format!(
                        "creepage along the surface round the slots, {dv} V between the nets, by {}",
                        basis(ctx)
                    )),
            );
        } else if lower - PATH_MARGIN_NM < limit {
            out.inconclusive.push(
                not_judged(
                    location,
                    "the path round the slots is within the margin of the limit, or only an upper bound of it was found",
                )
                .at(x, y)
                .limit(required),
            );
        }
    }
}
