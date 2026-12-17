// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-boardedit/src/arc_tool.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The arc tool of the window: a click takes an edge of the outline or of one of its openings, the
//! pointer then bends the edge into an arc through the point it is at, and a second click makes
//! the arc (the operation `outline_arc`, so it is one step of the history). A click with the shift
//! key on an edge that is an arc makes it straight again.
//!
//! The sweep follows from the three points: the two corners of the edge and the point the pointer
//! is at. With `h` the distance of that point from the chord, positive on the right of the chord
//! as it runs from the first corner to the next, and `c` the length of the chord, the sweep is
//! `4 * atan(2h / c)`: positive (counter-clockwise, which bulges outwards on a counter-clockwise
//! outline) with the pointer on the right. A bend of less than one degree is no arc. An arc is
//! taken by its chord or by the highest point of its curve.

use eh3d_phoenix_board::Board;
use eh3d_phoenix_model::Point;

use crate::codes::{BoardEditError, OPERATION_REFUSED};
use crate::hit::distance_squared;
use crate::ops::EditOp;
use crate::tool::EditState;

/// The smallest bend that makes an arc, in micro-degrees.
pub const MIN_SWEEP_UDEG: i64 = 1_000_000;
/// The largest sweep the tool makes, in micro-degrees (a full turn is refused by the board).
const MAX_SWEEP_UDEG: i64 = 359_000_000;

/// An edge of the outline (`cutout` is `None`) or of one of its openings, by the corner where it
/// starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArcEdge {
    /// The index of the opening, or the outline itself.
    pub cutout: Option<u32>,
    /// The index of the corner where the edge starts.
    pub edge: u32,
}

/// The two corners of an edge.
pub fn edge_ends(board: &Board, e: ArcEdge) -> Option<(Point, Point)> {
    let ring: &[Point] = match e.cutout {
        None => &board.outline,
        Some(k) => board.outline_cutouts.get(k as usize)?,
    };
    let a = *ring.get(e.edge as usize)?;
    let b = *ring.get((e.edge as usize + 1) % ring.len())?;
    Some((a, b))
}

/// The sweep of the arc an edge already is, in micro-degrees.
pub fn current_sweep(board: &Board, e: ArcEdge) -> Option<i64> {
    match e.cutout {
        None => board
            .outline_arcs
            .iter()
            .find(|a| a.edge == e.edge)
            .map(|a| a.sweep.get()),
        Some(k) => board
            .cutout_arcs
            .iter()
            .find(|a| a.cutout == k && a.edge == e.edge)
            .map(|a| a.sweep.get()),
    }
}

fn float(p: Point) -> (f64, f64) {
    (p.x_nm.get() as f64, p.y_nm.get() as f64)
}

/// The highest point of the curve of an edge that is an arc: the middle of the chord moved by the
/// sagitta to the side the sweep bulges to.
fn apex(a: Point, b: Point, sweep_udeg: i64) -> Option<(f64, f64)> {
    let (ax, ay) = float(a);
    let (bx, by) = float(b);
    let (dx, dy) = (bx - ax, by - ay);
    let chord = dx.hypot(dy);
    if chord == 0.0 {
        return None;
    }
    let sagitta = chord / 2.0 * (sweep_udeg as f64 / 4_000_000.0).to_radians().tan();
    // the right of the chord, as it runs from `a` to `b`
    let (rx, ry) = (dy / chord, -dx / chord);
    Some((
        (ax + bx) / 2.0 + rx * sagitta,
        (ay + by) / 2.0 + ry * sagitta,
    ))
}

/// The edge of the outline or of an opening that is within `tolerance_nm` of `p`, the nearest
/// first; an arc is measured to its chord and to its highest point.
pub fn edge_at(board: &Board, p: Point, tolerance_nm: i64) -> Option<ArcEdge> {
    let limit = (tolerance_nm.max(0) as f64).powi(2);
    let mut best: Option<(f64, ArcEdge)> = None;
    let mut rings: Vec<(Option<u32>, &[Point])> = vec![(None, board.outline.as_slice())];
    for (k, ring) in board.outline_cutouts.iter().enumerate() {
        rings.push((Some(k as u32), ring.as_slice()));
    }
    for (cutout, ring) in rings {
        for i in 0..ring.len() {
            let edge = ArcEdge {
                cutout,
                edge: i as u32,
            };
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let mut d2 = distance_squared(p, a, b) as f64;
            if let Some((x, y)) = current_sweep(board, edge).and_then(|s| apex(a, b, s)) {
                let (px, py) = float(p);
                d2 = d2.min((px - x).powi(2) + (py - y).powi(2));
            }
            if d2 <= limit && best.is_none_or(|(old, _)| d2 < old) {
                best = Some((d2, edge));
            }
        }
    }
    best.map(|(_, e)| e)
}

/// The sweep, in micro-degrees, of the arc from `a` to `b` that goes through `through`; none when
/// the three points are on a line (or `a` is `b`), or the bend is under [`MIN_SWEEP_UDEG`].
pub fn sweep_through(a: Point, b: Point, through: Point) -> Option<i64> {
    let (ax, ay) = float(a);
    let (bx, by) = float(b);
    let (px, py) = float(through);
    let (dx, dy) = (bx - ax, by - ay);
    let chord = dx.hypot(dy);
    if chord == 0.0 {
        return None;
    }
    // the distance of the point from the chord, positive on the right
    let h = ((px - ax) * dy - (py - ay) * dx) / chord;
    let degrees = 4.0 * (2.0 * h / chord).atan().to_degrees();
    let udeg = (degrees * 1_000_000.0).round() as i64;
    if udeg.abs() < MIN_SWEEP_UDEG {
        return None;
    }
    Some(udeg.clamp(-MAX_SWEEP_UDEG, MAX_SWEEP_UDEG))
}

impl EditState {
    /// The edge the arc tool took with its first click, with the sweep the pointer at `pointer`
    /// would make; none before a click or when the pointer makes no bend. For drawing.
    pub fn arc_preview(&self, pointer: Point) -> Option<(ArcEdge, i64)> {
        let e = self.arc_edge?;
        let (a, b) = edge_ends(self.board(), e)?;
        Some((e, sweep_through(a, b, pointer)?))
    }

    /// The pointer went down with the arc tool. The first click takes the edge under it; the second
    /// makes the arc through the point of the click. With `shift`, an edge that is an arc becomes
    /// straight.
    pub(crate) fn press_arc(&mut self, p: Point, shift: bool) {
        let tolerance = self.edit.settings.pick_tolerance_nm;
        if shift {
            let Some(e) = edge_at(self.board(), p, tolerance) else {
                self.fail(BoardEditError::new(
                    OPERATION_REFUSED,
                    "click an edge of the outline or of an opening",
                ));
                return;
            };
            if current_sweep(self.board(), e).is_none() {
                self.fail(BoardEditError::new(
                    OPERATION_REFUSED,
                    "that edge is straight already",
                ));
                return;
            }
            self.arc_edge = None;
            self.run(&EditOp::OutlineArc {
                cutout: e.cutout,
                edge: e.edge,
                sweep_udeg: None,
            });
            return;
        }
        let Some(e) = self.arc_edge else {
            match edge_at(self.board(), p, tolerance) {
                Some(e) => {
                    self.arc_edge = Some(e);
                    self.error = None;
                }
                None => self.fail(BoardEditError::new(
                    OPERATION_REFUSED,
                    "click an edge of the outline or of an opening",
                )),
            }
            return;
        };
        let Some((a, b)) = edge_ends(self.board(), e) else {
            self.arc_edge = None;
            return;
        };
        match sweep_through(a, b, p) {
            Some(sweep) => {
                if self.run(&EditOp::OutlineArc {
                    cutout: e.cutout,
                    edge: e.edge,
                    sweep_udeg: Some(sweep),
                }) {
                    self.arc_edge = None;
                }
            }
            None => self.fail(BoardEditError::new(
                OPERATION_REFUSED,
                "move the pointer away from the edge to bend it",
            )),
        }
    }
}

/// The points of the arc from `a` to `b` of the signed sweep, cut into `pieces` chords, both end
/// points included, for drawing; none when the arc has no shape. The first and last points are
/// `a` and `b` themselves.
pub fn arc_points(a: Point, b: Point, sweep_udeg: i64, pieces: u32) -> Option<Vec<Point>> {
    if pieces == 0 || sweep_udeg == 0 {
        return None;
    }
    let (ax, ay) = float(a);
    let (bx, by) = float(b);
    let (dx, dy) = (bx - ax, by - ay);
    let chord = dx.hypot(dy);
    if chord == 0.0 {
        return None;
    }
    let sweep = (sweep_udeg as f64 / 1_000_000.0).to_radians();
    let radius = chord / (2.0 * (sweep / 2.0).sin().abs());
    // the left of the chord, as it runs from `a` to `b`
    let (lx, ly) = (-dy / chord, dx / chord);
    let along = sweep.signum() * radius * (sweep / 2.0).cos();
    let (cx, cy) = ((ax + bx) / 2.0 + lx * along, (ay + by) / 2.0 + ly * along);
    let start = (ay - cy).atan2(ax - cx);
    let mut out = Vec::with_capacity(pieces as usize + 1);
    out.push(a);
    for i in 1..pieces {
        let angle = start + sweep * f64::from(i) / f64::from(pieces);
        out.push(
            Point::from_nm(
                (cx + radius * angle.cos()).round() as i64,
                (cy + radius * angle.sin()).round() as i64,
            )
            .ok()?,
        );
    }
    out.push(b);
    Some(out)
}
