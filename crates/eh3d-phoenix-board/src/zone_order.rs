// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-board/src/zone_order.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The order in which the pours of a layer are written and which of them win over which: one rule
//! for every file that holds copper pours (Gerber, IPC-2581), so that no file joins two pours of
//! different nets.
//!
//! A pour of a higher priority that lies over a pour of another net keeps its copper; the pour of
//! the lower priority is cut back from it. Two pours of different nets and the same priority that
//! lie over each other cannot be told apart in a file, and the answer is the text that says which.

use std::collections::BTreeSet;

use eh3d_phoenix_model::{segments_intersect, Point};

use crate::connectivity::{point_in_polygon, zones_overlap};
use crate::model::{Board, Id, Zone};

/// A pour of a layer with the pours that win over it where they lie over it.
pub type PlacedZone<'a> = (Id, &'a Zone, Vec<&'a Zone>);

fn bounds(ring: &[Point]) -> (i64, i64, i64, i64) {
    let xs = ring.iter().map(|p| p.x_nm.get());
    let ys = ring.iter().map(|p| p.y_nm.get());
    (
        xs.clone().min().unwrap_or(0),
        ys.clone().min().unwrap_or(0),
        xs.max().unwrap_or(0),
        ys.max().unwrap_or(0),
    )
}

/// Twice the absolute area of a ring.
fn double_area(ring: &[Point]) -> i128 {
    let n = ring.len();
    let sum: i128 = (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            i128::from(a.x_nm.get()) * i128::from(b.y_nm.get())
                - i128::from(b.x_nm.get()) * i128::from(a.y_nm.get())
        })
        .sum();
    sum.abs()
}

/// How two pours of different nets lie: over each other, or apart by less than the larger of their
/// two clearances.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Relation {
    Over,
    Near,
}

/// The distance from a point to a segment, in nanometres.
fn point_to_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
}

fn xy(p: Point) -> (f64, f64) {
    (p.x_nm.get() as f64, p.y_nm.get() as f64)
}

/// The least distance between the edges of two rings, in nanometres; 0 where two edges meet.
fn ring_gap(a: &[Point], b: &[Point]) -> f64 {
    let mut least = f64::MAX;
    for (k, &a0) in a.iter().enumerate() {
        let a1 = a[(k + 1) % a.len()];
        for (l, &b0) in b.iter().enumerate() {
            let b1 = b[(l + 1) % b.len()];
            if segments_intersect(a0, a1, b0, b1) {
                return 0.0;
            }
            let (pa0, pa1, pb0, pb1) = (xy(a0), xy(a1), xy(b0), xy(b1));
            least = least
                .min(point_to_segment(pa0, pb0, pb1))
                .min(point_to_segment(pa1, pb0, pb1))
                .min(point_to_segment(pb0, pa0, pa1))
                .min(point_to_segment(pb1, pa0, pa1));
        }
    }
    least
}

/// How the pours `a` and `b` (with the boxes `p` and `q` of their outlines) lie, when they are of
/// different nets and either lie over each other or are closer than the larger of their two
/// clearances; `None` otherwise.
fn relation(
    a: &Zone,
    b: &Zone,
    p: (i64, i64, i64, i64),
    q: (i64, i64, i64, i64),
) -> Option<Relation> {
    if a.net == b.net {
        return None;
    }
    let reach = a.clearance.get().max(b.clearance.get()).max(0);
    if p.0 > q.2.saturating_add(reach)
        || q.0 > p.2.saturating_add(reach)
        || p.1 > q.3.saturating_add(reach)
        || q.1 > p.3.saturating_add(reach)
    {
        return None;
    }
    if zones_overlap(a, b) {
        return Some(Relation::Over);
    }
    (reach > 0 && ring_gap(&a.outline, &b.outline) < reach as f64).then_some(Relation::Near)
}

/// Whether a keep-away of `radius` about the straight piece from `a` to `b` (a point when both are
/// the same) takes copper from a pour with this outline: an end inside it, the piece across its
/// border, or nearer to the border than the radius. It never says no when it does (one nanometre
/// more for the rounding of the distance), so a file that holds only the keep-aways that take
/// copper never misses one.
pub fn keep_away_reaches(outline: &[Point], a: Point, b: Point, radius: i64) -> bool {
    if outline.len() < 3 {
        return false;
    }
    if point_in_polygon(a, outline) || point_in_polygon(b, outline) {
        return true;
    }
    let reach = radius.max(0) as f64 + 1.0;
    let n = outline.len();
    outline.iter().enumerate().any(|(i, &p)| {
        let q = outline[(i + 1) % n];
        segments_intersect(a, b, p, q)
            || point_to_segment(xy(a), xy(p), xy(q)) <= reach
            || point_to_segment(xy(b), xy(p), xy(q)) <= reach
            || point_to_segment(xy(p), xy(a), xy(b)) <= reach
            || point_to_segment(xy(q), xy(a), xy(b)) <= reach
    })
}

/// The borders of the copper of a pour: its outline and the edges of its cutouts.
fn borders(zone: &Zone) -> impl Iterator<Item = &[Point]> {
    std::iter::once(zone.outline.as_slice()).chain(
        zone.cutouts
            .iter()
            .map(Vec::as_slice)
            .filter(|ring| ring.len() >= 3),
    )
}

/// The pairs of pours of different nets on one layer that do not lie over each other but are
/// closer than the larger of their two clearances and that the files cannot keep apart: pours of
/// one priority, along their outlines or along the edge of a cutout that holds one of them, and
/// pours of two priorities along the edge of a cutout. The files keep both as they are and the
/// gap is smaller than asked.
pub fn pours_too_close(board: &Board, zones: &[(Id, &Zone)]) -> Vec<(Id, Id)> {
    let boxes: Vec<(i64, i64, i64, i64)> = zones.iter().map(|(_, z)| bounds(&z.outline)).collect();
    let mut found = Vec::new();
    for (i, &(ia, a)) in zones.iter().enumerate() {
        for (j, &(ib, b)) in zones.iter().enumerate().skip(i + 1) {
            let reach = a.clearance.get().max(b.clearance.get()).max(0);
            let (p, q) = (boxes[i], boxes[j]);
            if a.net == b.net
                || reach == 0
                || p.0 > q.2.saturating_add(reach)
                || q.0 > p.2.saturating_add(reach)
                || p.1 > q.3.saturating_add(reach)
                || q.1 > p.3.saturating_add(reach)
                || zones_overlap(a, b)
            {
                continue;
            }
            // pours of two priorities whose outlines are near are cut back from each other; one
            // that is near only along the edge of a cutout is not, and is told here
            if board.zone_priority(ia) != board.zone_priority(ib)
                && ring_gap(&a.outline, &b.outline) < reach as f64
            {
                continue;
            }
            if borders(a).any(|x| borders(b).any(|y| ring_gap(x, y) < reach as f64)) {
                found.push((ia, ib));
            }
        }
    }
    found
}

/// The pours of a layer in the order they are drawn, each with the pours of a higher priority and
/// another net that lie over it or are closer than the larger of their two clearances. The order is by id, but a pour that lies inside the outline of a
/// larger one (in one of its cutouts) comes after it, so that the cutout of the larger pour does
/// not take the smaller one away, and a pour comes before the pours of a higher priority that
/// lie over it, which cut it back. Two pours of different nets and the same priority that lie over
/// each other cannot be told apart in the files: the answer is the text that says which.
pub fn pour_order<'a>(
    board: &Board,
    zones: Vec<(Id, &'a Zone)>,
) -> Result<Vec<PlacedZone<'a>>, String> {
    let n = zones.len();
    let boxes: Vec<(i64, i64, i64, i64)> = zones.iter().map(|(_, z)| bounds(&z.outline)).collect();
    let areas: Vec<i128> = zones.iter().map(|(_, z)| double_area(&z.outline)).collect();
    let contains = |j: usize, i: usize| {
        areas[j] > areas[i]
            && boxes[j].0 <= boxes[i].0
            && boxes[j].1 <= boxes[i].1
            && boxes[j].2 >= boxes[i].2
            && boxes[j].3 >= boxes[i].3
            && zones[i]
                .1
                .outline
                .iter()
                .all(|p| point_in_polygon(*p, &zones[j].1.outline))
    };
    let depth: Vec<usize> = (0..n)
        .map(|i| (0..n).filter(|&j| contains(j, i)).count())
        .collect();
    let mut base: Vec<usize> = (0..n).collect();
    base.sort_unstable_by_key(|&i| (depth[i], i));
    // `after[a]` holds the pours that must be drawn after pour `a`
    let mut after: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut winners: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut fights: BTreeSet<(usize, usize)> = BTreeSet::new();
    for i in 0..n {
        for j in i + 1..n {
            let ((ia, a), (ib, b)) = (zones[i], zones[j]);
            let Some(how) = relation(a, b, boxes[i], boxes[j]) else {
                continue;
            };
            let (pa, pb) = (board.zone_priority(ia), board.zone_priority(ib));
            if pa == pb {
                if how == Relation::Over {
                    return Err(format!("zones {ia} and {ib} have the priority {pa}"));
                }
                // too close and nothing to say which gives way: left as they are
                continue;
            }
            let (low, high) = if pa < pb { (i, j) } else { (j, i) };
            after[low].push(high);
            winners[low].push(high);
            fights.insert((i, j));
        }
    }
    for i in 0..n {
        for (j, later) in after.iter_mut().enumerate() {
            if i != j && contains(j, i) && !fights.contains(&(i.min(j), i.max(j))) {
                later.push(i);
            }
        }
    }
    let mut waiting = vec![0usize; n];
    for list in &after {
        for &b in list {
            waiting[b] += 1;
        }
    }
    let mut done = vec![false; n];
    let mut order: Vec<usize> = Vec::with_capacity(n);
    while order.len() < n {
        let Some(i) = base.iter().copied().find(|&i| !done[i] && waiting[i] == 0) else {
            return Err(
                "the order of the pours cannot be settled, they cut each other back".to_owned(),
            );
        };
        done[i] = true;
        order.push(i);
        for &b in &after[i] {
            waiting[b] -= 1;
        }
    }
    Ok(order
        .into_iter()
        .map(|i| {
            let higher: Vec<&'a Zone> = winners[i].iter().map(|&w| zones[w].1).collect();
            (zones[i].0, zones[i].1, higher)
        })
        .collect())
}
