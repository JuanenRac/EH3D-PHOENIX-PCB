// SPDX-License-Identifier: GPL-3.0-or-later
//! The order in which the pours of a layer are written and which of them win over which: one rule
//! for every file that holds copper pours (Gerber, IPC-2581), so that no file joins two pours of
//! different nets.
//!
//! A pour of a higher priority that lies over a pour of another net keeps its copper; the pour of
//! the lower priority is cut back from it. Two pours of different nets and the same priority that
//! lie over each other cannot be told apart in a file, and the answer is the text that says which.

use std::collections::BTreeSet;

use eh3d_phoenix_model::Point;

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

/// The pours of a layer in the order they are drawn, each with the pours of a higher priority and
/// another net that lie over it. The order is by id, but a pour that lies inside the outline of a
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
            let (p, q) = (boxes[i], boxes[j]);
            if a.net == b.net
                || p.0 > q.2
                || q.0 > p.2
                || p.1 > q.3
                || q.1 > p.3
                || !zones_overlap(a, b)
            {
                continue;
            }
            let (pa, pb) = (board.zone_priority(ia), board.zone_priority(ib));
            if pa == pb {
                return Err(format!("zones {ia} and {ib} have the priority {pa}"));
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
