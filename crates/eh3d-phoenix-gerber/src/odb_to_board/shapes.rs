// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_to_board/shapes.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Two shapes of an ODB++ job that the model of a board has no place for: a user symbol, which
//! becomes the rectangle that holds its positive records, and a surface that joins its holes to
//! its outline with a cut, which is split into rings.

use std::collections::HashMap;
use std::f64::consts::TAU;

use eh3d_phoenix_model::{segments_intersect, Point};

use crate::odb_features::{
    OdbContour, OdbFeature, OdbFeatures, OdbPoint, OdbSegment, OdbSymbolShape,
};

/// The box `[x0, y0, x1, y1]` that is being made.
#[derive(Default)]
struct Bounds(Option<[i64; 4]>);

impl Bounds {
    fn take(&mut self, x: i64, y: i64, reach: (i64, i64)) {
        let new = [
            x.saturating_sub(reach.0),
            y.saturating_sub(reach.1),
            x.saturating_add(reach.0),
            y.saturating_add(reach.1),
        ];
        let b = self.0.get_or_insert(new);
        *b = [
            b[0].min(new[0]),
            b[1].min(new[1]),
            b[2].max(new[2]),
            b[3].max(new[3]),
        ];
    }

    /// An arc: its ends and the points where it reaches furthest right, up, left and down.
    fn arc(&mut self, from: OdbPoint, to: OdbPoint, c: OdbPoint, cw: bool, reach: (i64, i64)) {
        self.take(from.x, from.y, reach);
        self.take(to.x, to.y, reach);
        let angle = |p: OdbPoint| ((p.y - c.y) as f64).atan2((p.x - c.x) as f64);
        let radius = ((from.x - c.x) as f64).hypot((from.y - c.y) as f64);
        // counter-clockwise from `a` to `b`
        let (a, b) = if cw { (to, from) } else { (from, to) };
        let first = angle(a);
        let mut sweep = (angle(b) - first).rem_euclid(TAU);
        if sweep == 0.0 {
            sweep = TAU;
        }
        for (quarter, (ux, uy)) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)]
            .into_iter()
            .enumerate()
        {
            let at = (quarter as f64) * TAU / 4.0;
            if (at - first).rem_euclid(TAU) <= sweep {
                self.take(
                    c.x.saturating_add((radius * ux).round() as i64),
                    c.y.saturating_add((radius * uy).round() as i64),
                    reach,
                );
            }
        }
    }

    fn contour(&mut self, c: &OdbContour) {
        let mut from = c.start;
        self.take(from.x, from.y, (0, 0));
        for segment in &c.segments {
            match segment {
                OdbSegment::Line { to } => {
                    self.take(to.x, to.y, (0, 0));
                    from = *to;
                }
                OdbSegment::Arc {
                    to,
                    center,
                    clockwise,
                } => {
                    self.arc(from, *to, *center, *clockwise, (0, 0));
                    from = *to;
                }
            }
        }
    }
}

/// Half the width and half the height of a symbol that is not a user symbol.
fn reach(f: &OdbFeatures, symbol: u32) -> Option<(i64, i64)> {
    let (w, h) = match f.symbol(symbol)?.shape {
        OdbSymbolShape::Round { diameter } => (diameter, diameter),
        OdbSymbolShape::Square { side } => (side, side),
        OdbSymbolShape::Rect { width, height, .. }
        | OdbSymbolShape::Oval { width, height }
        | OdbSymbolShape::Diamond { width, height } => (width, height),
        OdbSymbolShape::Donut { outer, .. } => (outer, outer),
        OdbSymbolShape::Other(_) => return None,
    };
    Some((w / 2, h / 2))
}

/// The box `[x0, y0, x1, y1]` of the positive records of a user symbol, about its origin. `None`
/// when it has none, or when one of them uses a symbol whose size is not known, or a text.
pub(super) fn symbol_box(f: &OdbFeatures) -> Option<[i64; 4]> {
    let mut b = Bounds::default();
    for feature in &f.features {
        match feature {
            OdbFeature::Line {
                start,
                end,
                symbol,
                positive: true,
            } => {
                let r = reach(f, *symbol)?;
                b.take(start.x, start.y, r);
                b.take(end.x, end.y, r);
            }
            OdbFeature::Arc {
                start,
                end,
                center,
                symbol,
                positive: true,
                clockwise,
            } => b.arc(*start, *end, *center, *clockwise, reach(f, *symbol)?),
            OdbFeature::Pad {
                at,
                symbol,
                positive: true,
                rotation_millideg,
                ..
            } => {
                let (w, h) = reach(f, *symbol)?;
                // a turn that is not a right angle: the circle around the symbol
                let r = match rotation_millideg.rem_euclid(180_000) {
                    0 => (w, h),
                    90_000 => (h, w),
                    _ => {
                        let r = (w as f64).hypot(h as f64).ceil() as i64;
                        (r, r)
                    }
                };
                b.take(at.x, at.y, r);
            }
            OdbFeature::Surface {
                positive: true,
                contours,
            } => {
                for contour in contours.iter().filter(|c| c.island) {
                    b.contour(contour);
                }
            }
            OdbFeature::Text { positive: true, .. } => return None,
            _ => {}
        }
    }
    b.0.filter(|b| b[2] > b[0] && b[3] > b[1])
}

/// The ring without the points that are less than a micrometre from the one kept before them.
pub(super) fn merge_close(ring: &[Point]) -> Vec<Point> {
    let near = |a: &Point, b: &Point| {
        a.x_nm.get().abs_diff(b.x_nm.get()) < 1_000 && a.y_nm.get().abs_diff(b.y_nm.get()) < 1_000
    };
    let mut out: Vec<Point> = Vec::with_capacity(ring.len());
    for p in ring {
        if out.last().is_none_or(|q| !near(p, q)) {
            out.push(*p);
        }
    }
    while out.len() > 1 && near(&out[0], &out[out.len() - 1]) {
        out.pop();
    }
    out
}

/// The most points of a ring that is tested for crossing (as many as the checks of the model).
const MAX_CROSS_POINTS: usize = 10_000;

/// True when the checks of the model would say that the ring crosses itself or repeats a point.
pub(super) fn crosses_itself(ring: &[Point]) -> bool {
    let n = ring.len();
    if (0..n).any(|i| ring[i] == ring[(i + 1) % n]) {
        return true;
    }
    if n > MAX_CROSS_POINTS {
        return false;
    }
    (0..n).any(|i| {
        (i + 2..n)
            .filter(|&j| !(i == 0 && j == n - 1))
            .any(|j| segments_intersect(ring[i], ring[(i + 1) % n], ring[j], ring[(j + 1) % n]))
    })
}

/// Twice the area of a ring, positive when it turns counter-clockwise.
fn area2(ring: &[Point]) -> i128 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            i128::from(a.x_nm.get()) * i128::from(b.y_nm.get())
                - i128::from(b.x_nm.get()) * i128::from(a.y_nm.get())
        })
        .sum()
}

/// Splits a polygon that comes back to some of its points (the holes of a surface joined to its
/// outline by a cut that is walked both ways) into the rings it is made of: the largest first,
/// then each other one with whether it turns the other way (a hole of the largest). Rings with
/// no area, the cuts themselves, are left out.
pub(super) fn split_cuts(points: &[Point]) -> Vec<(Vec<Point>, bool)> {
    let mut walk: Vec<Point> = Vec::with_capacity(points.len());
    let mut seen: HashMap<(i64, i64), usize> = HashMap::new();
    let mut rings: Vec<Vec<Point>> = Vec::new();
    let key = |p: &Point| (p.x_nm.get(), p.y_nm.get());
    for p in points {
        if let Some(&at) = seen.get(&key(p)) {
            let mut ring = vec![*p];
            for q in walk.drain(at + 1..) {
                seen.remove(&key(&q));
                ring.push(q);
            }
            rings.push(ring);
        } else {
            seen.insert(key(p), walk.len());
            walk.push(*p);
        }
    }
    rings.push(walk);
    let mut rings: Vec<(i128, Vec<Point>)> = rings
        .into_iter()
        .filter(|r| r.len() >= 3)
        .map(|r| (area2(&r), r))
        .filter(|(a, _)| *a != 0)
        .collect();
    rings.sort_by_key(|(a, _)| std::cmp::Reverse(a.unsigned_abs()));
    let main = rings.first().map_or(0, |(a, _)| a.signum());
    rings
        .into_iter()
        .map(|(a, r)| (r, a.signum() != main))
        .collect()
}
