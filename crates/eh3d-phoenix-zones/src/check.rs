// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-zones/src/check.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The check of a fill: the polygons of copper are measured against the board by exact integer
//! distances, independently of the way they were made.
//!
//! For each filled zone it proves, with a tolerance of the cut points rounded to the nanometre:
//! that every polygon lies inside the outline of the zone and inside the board, that every side of
//! every polygon keeps the clearance from the copper of other nets (and from the pads and vias of
//! its own net that are not joined) and from the edge of the board, that no such copper is inside
//! a polygon, and that no island is smaller or narrower than the limits of the zone. An island
//! that touches no copper of the net is a warning.

use std::collections::BTreeSet;

use eh3d_phoenix_board::{Board, Id};

use crate::codes::{
    Finding, Severity, ZoneError, CLEARANCE_VIOLATED, FILL_MISMATCH, ISLAND_NARROW, ISLAND_SMALL,
    ISLAND_UNCONNECTED, OUTSIDE_OUTLINE, OUT_OF_RANGE,
};
use crate::fill::{
    islands, join_points, judge, keeps_apart, Ctx, FillFile, FilledZone, FILL_FORMAT,
};
use crate::geom::{
    bbox, bbox_grow, bbox_overlap, inside_polygon, make_ccw, point_seg_ge, seg_seg_ge, separated,
    vertex_mean, P,
};
use crate::items::collect;
use crate::rules::ZoneRules;
use crate::settings::{IslandAction, ZoneSettings};

/// The largest coordinate a polygon may have, as for the rest of the design.
const COORD_LIMIT: i64 = (1 << 30) - 1;

fn error(code: &'static str, zone: Id, detail: String) -> Finding {
    Finding::new(code, Severity::Error, Some(zone), detail)
}

/// The polygons of a filled zone as lists of points, or why they cannot be used.
fn read_polygons(fz: &FilledZone) -> Result<Vec<Vec<P>>, Finding> {
    let mut out: Vec<Vec<P>> = Vec::with_capacity(fz.polygons.len());
    for (k, polygon) in fz.polygons.iter().enumerate() {
        if polygon.len() < 3 {
            return Err(error(
                FILL_MISMATCH,
                fz.zone,
                format!("polygon {k} has fewer than three points"),
            ));
        }
        let mut points: Vec<P> = Vec::with_capacity(polygon.len());
        for xy in polygon {
            if xy[0].abs() > COORD_LIMIT || xy[1].abs() > COORD_LIMIT {
                return Err(error(
                    OUT_OF_RANGE,
                    fz.zone,
                    format!("polygon {k} has a coordinate outside the design range"),
                ));
            }
            points.push((xy[0], xy[1]));
        }
        make_ccw(&mut points);
        out.push(points);
    }
    Ok(out)
}

/// True when the point is inside the polygon or no farther than `tol` from its border.
fn inside_or_near(p: P, polygon: &[P], tol: i64) -> bool {
    if inside_polygon(p, polygon) {
        return true;
    }
    let n = polygon.len();
    polygon
        .iter()
        .enumerate()
        .any(|(i, &a)| !point_seg_ge(p, a, polygon[(i + 1) % n], i128::from(tol) + 1))
}

/// True when the polygon and the ring share more than the rounding of the cut points: a corner
/// of one deeper than `tol` in the other, or two sides that cross farther than `tol` from their
/// ends.
fn enters(polygon: &[P], ring: &[P], tol: i64) -> bool {
    let deep = |p: P, of: &[P]| {
        inside_polygon(p, of)
            && (0..of.len())
                .all(|i| point_seg_ge(p, of[i], of[(i + 1) % of.len()], i128::from(tol) + 1))
    };
    let apart = |p: P, a: P, b: P| point_seg_ge(p, a, b, i128::from(tol) + 1);
    let turn = |o: P, a: P, b: P| {
        let (ax, ay) = (i128::from(a.0 - o.0), i128::from(a.1 - o.1));
        let (bx, by) = (i128::from(b.0 - o.0), i128::from(b.1 - o.1));
        (ax * by - ay * bx).signum()
    };
    let cross = |a: P, b: P, c: P, d: P| {
        turn(a, b, c) * turn(a, b, d) < 0
            && turn(c, d, a) * turn(c, d, b) < 0
            && apart(a, c, d)
            && apart(b, c, d)
            && apart(c, a, b)
            && apart(d, a, b)
    };
    let (n, m) = (polygon.len(), ring.len());
    polygon.iter().any(|&v| deep(v, ring))
        || ring.iter().any(|&v| deep(v, polygon))
        || deep(vertex_mean(polygon), ring)
        || (0..n).any(|i| {
            (0..m).any(|j| cross(polygon[i], polygon[(i + 1) % n], ring[j], ring[(j + 1) % m]))
        })
}

/// True when every side of the polygon is at least `limit` from the segment `ab`.
fn polygon_clear(polygon: &[P], a: P, b: P, limit: i128) -> bool {
    let n = polygon.len();
    polygon
        .iter()
        .enumerate()
        .all(|(i, &p)| seg_seg_ge(p, polygon[(i + 1) % n], a, b, limit))
}

/// Measures a fill against the board and the rules. A finding of severity error is a proven break
/// of a rule. The fill must have been made for a board of the same name and the same zones.
pub fn check_fill(
    board: &Board,
    rules: &ZoneRules,
    settings: &ZoneSettings,
    file: &FillFile,
) -> Result<Vec<Finding>, ZoneError> {
    settings.validate()?;
    if file.format != FILL_FORMAT {
        return Err(ZoneError::new(
            FILL_MISMATCH,
            format!("the format of the fill must be {FILL_FORMAT}"),
        ));
    }
    if file.board != board.name {
        return Err(ZoneError::new(
            FILL_MISMATCH,
            "the fill was made for a board of another name",
        ));
    }
    let items = collect(board, settings.arc_piece_degrees);
    let ctx = Ctx::new(board, rules, settings, &items);
    let tol = settings.snap_tolerance_nm;
    let mut findings: Vec<Finding> = Vec::new();
    for fz in &file.zones {
        let Some(zone) = board.zones.get(&fz.zone) else {
            findings.push(error(
                FILL_MISMATCH,
                fz.zone,
                "the zone is not on the board".to_owned(),
            ));
            continue;
        };
        if zone.net != fz.net || zone.layer != fz.layer {
            findings.push(error(
                FILL_MISMATCH,
                fz.zone,
                "the net or the layer of the zone changed".to_owned(),
            ));
            continue;
        }
        let polygons = match read_polygons(fz) {
            Ok(p) => p,
            Err(finding) => {
                findings.push(finding);
                continue;
            }
        };
        let outline: Vec<P> = zone
            .outline
            .iter()
            .map(|p| (p.x_nm.get(), p.y_nm.get()))
            .collect();
        // inside the zone and inside the board
        for (k, polygon) in polygons.iter().enumerate() {
            let in_zone = polygon.iter().all(|&v| inside_or_near(v, &outline, tol));
            let in_board = ctx.board_outline.is_empty()
                || polygon
                    .iter()
                    .all(|&v| inside_or_near(v, &ctx.board_outline, tol));
            if !in_zone || !in_board {
                findings.push(error(
                    OUTSIDE_OUTLINE,
                    fz.zone,
                    format!("polygon {k} leaves the zone or the board"),
                ));
            }
        }
        // clearance from the copper of other nets
        let mut reported: BTreeSet<String> = BTreeSet::new();
        if let Some(list) = items.get(&fz.layer) {
            for item in list {
                if !keeps_apart(item, fz.net, fz.connection, settings.via_connection) {
                    continue;
                }
                let need = if item.hole {
                    rules.hole_clearance(fz.clearance_nm, fz.net)
                } else {
                    rules.clearance(fz.clearance_nm, fz.net, item.net)
                };
                let reach = bbox_grow(item.bounds, need);
                let limit = i128::from(item.half) + i128::from(need) - i128::from(tol);
                for polygon in &polygons {
                    if !bbox_overlap(bbox(polygon), reach) {
                        continue;
                    }
                    let clear = item
                        .segs
                        .iter()
                        .all(|&(a, b)| polygon_clear(polygon, a, b, limit))
                        && !item.centres.iter().any(|&c| inside_polygon(c, polygon));
                    if !clear && reported.insert(item.label.clone()) {
                        findings.push(error(
                            CLEARANCE_VIOLATED,
                            fz.zone,
                            format!("{} is closer than {} nm", item.label, need),
                        ));
                    }
                }
            }
        }
        // nothing inside an opening of the board or a route keep-out of the layer
        let keepouts = ctx.keepouts_on(fz.layer);
        for (rings, what) in [
            (&ctx.holes, "an opening of the board"),
            (&keepouts, "a route keep-out"),
        ] {
            if polygons
                .iter()
                .any(|polygon| rings.iter().any(|ring| enters(polygon, ring, tol)))
            {
                findings.push(error(
                    CLEARANCE_VIOLATED,
                    fz.zone,
                    format!("copper is inside {what}"),
                ));
            }
        }
        // ... and the openings are edges of the board
        let edge = rules.min_edge_clearance_nm;
        if edge > 0 {
            let limit = i128::from(edge) - i128::from(tol);
            let close = ctx.holes.iter().any(|hole| {
                (0..hole.len()).any(|i| {
                    let (a, b) = (hole[i], hole[(i + 1) % hole.len()]);
                    polygons
                        .iter()
                        .any(|polygon| !polygon_clear(polygon, a, b, limit))
                })
            });
            if close {
                findings.push(error(
                    CLEARANCE_VIOLATED,
                    fz.zone,
                    format!("copper is closer than {edge} nm to an opening of the board"),
                ));
            }
        }
        // clearance from the edge of the board
        let n = ctx.board_outline.len();
        if n >= 3 && rules.min_edge_clearance_nm > 0 {
            let limit = i128::from(rules.min_edge_clearance_nm) - i128::from(tol);
            let mut close = false;
            for (i, &a) in ctx.board_outline.iter().enumerate() {
                let b = ctx.board_outline[(i + 1) % n];
                if polygons
                    .iter()
                    .any(|polygon| !polygon_clear(polygon, a, b, limit))
                {
                    close = true;
                }
            }
            if close {
                findings.push(error(
                    CLEARANCE_VIOLATED,
                    fz.zone,
                    format!(
                        "copper is closer than {} nm to the edge of the board",
                        rules.min_edge_clearance_nm
                    ),
                ));
            }
        }
        // islands
        let groups = islands(&polygons, tol);
        let join = join_points(
            &ctx,
            fz.net,
            fz.layer,
            fz.connection,
            settings.via_connection,
        );
        for info in judge(&polygons, groups, fz.min_width_nm, &join) {
            let area = info.area2 / 2;
            if area < i128::from(fz.min_island_area_nm2) {
                findings.push(error(
                    ISLAND_SMALL,
                    fz.zone,
                    format!("an island of {area} square nm"),
                ));
            }
            if info.narrow {
                findings.push(error(
                    ISLAND_NARROW,
                    fz.zone,
                    format!("an island of {} pieces", info.members.len()),
                ));
            }
            if !info.connected && settings.island_action() != IslandAction::Keep {
                findings.push(Finding::new(
                    ISLAND_UNCONNECTED,
                    Severity::Warning,
                    Some(fz.zone),
                    format!("an island of {} pieces", info.members.len()),
                ));
            }
        }
    }
    between_zones(rules, file, tol, &mut findings);
    findings.extend(crate::fill::broken_joins(&ctx, &file.zones));
    Ok(findings)
}

/// No two filled zones of different nets on one layer may share copper or come closer than the
/// smaller of their two clearances (the one the fill keeps at least).
fn between_zones(rules: &ZoneRules, file: &FillFile, tol: i64, findings: &mut Vec<Finding>) {
    let filled: Vec<(&FilledZone, Vec<Vec<P>>)> = file
        .zones
        .iter()
        .filter_map(|fz| read_polygons(fz).ok().map(|p| (fz, p)))
        .collect();
    for (i, (a, pa)) in filled.iter().enumerate() {
        for (b, pb) in &filled[i + 1..] {
            if a.layer != b.layer || a.net == b.net {
                continue;
            }
            let need = rules
                .clearance(a.clearance_nm, a.net, Some(b.net))
                .min(rules.clearance(b.clearance_nm, b.net, Some(a.net)));
            // both sides may be rounded to the nanometre
            let limit = i128::from(need) - 2 * i128::from(tol);
            let close = pa.iter().any(|x| {
                let reach = bbox_grow(bbox(x), need);
                pb.iter().any(|y| {
                    bbox_overlap(bbox(y), reach)
                        && (!separated(x, y)
                            || (0..y.len())
                                .any(|k| !polygon_clear(x, y[k], y[(k + 1) % y.len()], limit)))
                })
            });
            if close {
                findings.push(error(
                    CLEARANCE_VIOLATED,
                    a.zone,
                    format!("the fill of zone {} is closer than {} nm", b.zone, need),
                ));
            }
        }
    }
}

/// True when a finding is a proven break of a rule.
pub fn has_errors(findings: &[Finding]) -> bool {
    findings.iter().any(|f| f.severity == Severity::Error)
}
