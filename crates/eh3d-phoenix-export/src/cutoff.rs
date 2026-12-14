// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/src/cutoff.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The copper that the clearing cuts off from its net inside one pour.
//!
//! The outline of the zone is cut into convex pieces and every shape that the file clears is taken
//! out of them. The pieces that share a stretch of border make one island. When at least one island
//! touches copper of the net (a pad, a via, a track or another pour of the net on the layer), the
//! islands that touch none are what the clearing cut off, and they are returned to be cleared too.
//! A pour with no island that touches its net is left as it is. The work is bounded: a pour that
//! would take more than [`MAX_PIECES`] pieces is not searched.

use eh3d_phoenix_board::connectivity::pad_position;
use eh3d_phoenix_board::{Board, Id, PadRef, Segment, Side, Zone};
use eh3d_phoenix_model::Point;

use crate::gerber::via_on_layer;
use crate::poly;

/// The most pieces a pour is cut into.
pub(crate) const MAX_PIECES: usize = 20_000;
/// How near two sides have to be to be the same border: the cut points are rounded to nanometres.
const NEAR_NM: f64 = 4.0;
/// A piece with less than this, in square nanometres twice, is rounding dust.
const DUST_NM2: i128 = 2_000_000;

/// What was found in one pour.
#[derive(Debug, Default)]
pub(crate) struct CutOff {
    /// The convex pieces of the islands that are cut off.
    pub pieces: Vec<Vec<Point>>,
    /// How many islands they make.
    pub islands: usize,
}

type Ring = Vec<Point>;
type Bounds = (i64, i64, i64, i64);

fn apart(a: Bounds, b: Bounds) -> bool {
    a.2 < b.0 || b.2 < a.0 || a.3 < b.1 || b.3 < a.1
}

/// The part of the convex `ring` on the left of the line from `a` to `b` (on the right when
/// `left` is false).
fn half(ring: &[Point], a: Point, b: Point, left: bool) -> Ring {
    let (ax, ay) = (a.x_nm.get() as f64, a.y_nm.get() as f64);
    let (dx, dy) = (b.x_nm.get() as f64 - ax, b.y_nm.get() as f64 - ay);
    let sign = if left { 1.0 } else { -1.0 };
    let side =
        |p: &Point| sign * (dx * (p.y_nm.get() as f64 - ay) - dy * (p.x_nm.get() as f64 - ax));
    let n = ring.len();
    let mut out: Ring = Vec::with_capacity(n + 2);
    for i in 0..n {
        let (p, q) = (ring[i], ring[(i + 1) % n]);
        let (sp, sq) = (side(&p), side(&q));
        if sp >= 0.0 {
            out.push(p);
        }
        if (sp > 0.0 && sq < 0.0) || (sp < 0.0 && sq > 0.0) {
            let t = sp / (sp - sq);
            let x = p.x_nm.get() as f64 + t * (q.x_nm.get() - p.x_nm.get()) as f64;
            let y = p.y_nm.get() as f64 + t * (q.y_nm.get() - p.y_nm.get()) as f64;
            if let Ok(cut) = Point::from_nm(x.round() as i64, y.round() as i64) {
                out.push(cut);
            }
        }
    }
    poly::tidy(out)
}

fn solid(ring: &[Point]) -> bool {
    ring.len() >= 3 && poly::double_area(ring).abs() > DUST_NM2
}

/// `piece` without the convex, counter clockwise `clip`.
fn without(piece: &Ring, clip: &[Point]) -> Vec<Ring> {
    let n = clip.len();
    let mut rest = piece.clone();
    let mut out = Vec::new();
    for i in 0..n {
        let (a, b) = (clip[i], clip[(i + 1) % n]);
        let outside = half(&rest, a, b, false);
        if solid(&outside) {
            out.push(outside);
        }
        rest = half(&rest, a, b, true);
        if !solid(&rest) {
            // nothing of the piece lies under the shape: it stays whole
            return vec![piece.clone()];
        }
    }
    out
}

/// Whether two sides run along each other for more than a rounding.
fn border(a0: Point, a1: Point, b0: Point, b1: Point) -> bool {
    let xy = |p: Point| (p.x_nm.get() as f64, p.y_nm.get() as f64);
    let ((ax, ay), (bx, by)) = (xy(a0), xy(a1));
    let (dx, dy) = (bx - ax, by - ay);
    let length = dx.hypot(dy);
    if length <= NEAR_NM {
        return false;
    }
    let off = |p: Point| (dx * (xy(p).1 - ay) - dy * (xy(p).0 - ax)).abs() / length;
    if off(b0) > NEAR_NM || off(b1) > NEAR_NM {
        return false;
    }
    let along = |p: Point| (dx * (xy(p).0 - ax) + dy * (xy(p).1 - ay)) / length;
    let (t0, t1) = (along(b0), along(b1));
    t0.max(t1).min(length) - t0.min(t1).max(0.0) > NEAR_NM
}

fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// The copper of the net of the zone on its layer.
fn anchors(board: &Board, layer: Id, zone_id: Id, zone: &Zone) -> Vec<Ring> {
    let mut out: Vec<Ring> = Vec::new();
    for (cid, component) in &board.components {
        let Some(footprint) = board.footprints.get(&component.footprint) else {
            continue;
        };
        for (pid, pad) in &footprint.pads {
            let pad_ref = PadRef {
                component: *cid,
                pad: *pid,
            };
            if !pad.layers.contains(&layer)
                || pad.is_npth()
                || board.net_of(pad_ref) != Some(zone.net)
            {
                continue;
            }
            if let Some(at) = pad_position(board, pad_ref) {
                let total = component.pad_angle_udeg(pad.rotation);
                let mirrored = component.side == Side::Bottom;
                out.push(pad.copper_on_board(at, total, mirrored, 0));
            }
        }
    }
    for via in board.vias.values() {
        if via.net == zone.net && via_on_layer(board, via, layer) {
            out.push(poly::stadium(via.at, via.at, via.diameter.get()));
        }
    }
    for track in board.tracks.values() {
        if track.net == zone.net && track.layer == layer {
            for piece in &track.path {
                let (from, to) = match piece {
                    Segment::Line { start, end } | Segment::Arc { start, end, .. } => {
                        (*start, *end)
                    }
                };
                out.push(poly::stadium(from, to, track.width.get()));
            }
        }
    }
    for (id, other) in &board.zones {
        if *id != zone_id && other.net == zone.net && other.layer == layer {
            out.push(other.outline.clone());
        }
    }
    out.retain(|ring| ring.len() >= 3);
    out
}

/// The cut off copper of `zone` once `shapes` are cleared out of it; `None` when the pour is too
/// large to be searched.
pub(crate) fn cut_off(
    board: &Board,
    layer: Id,
    zone_id: Id,
    zone: &Zone,
    shapes: &[Ring],
) -> Option<CutOff> {
    let mut pieces: Vec<(Bounds, Ring)> = poly::convex_pieces(&zone.outline)
        .into_iter()
        .map(|p| (poly::bounds(&p), p))
        .collect();
    for shape in shapes.iter().filter(|s| s.len() >= 3) {
        for clip in poly::convex_pieces(shape) {
            let room = poly::bounds(&clip);
            let mut next = Vec::with_capacity(pieces.len());
            for (bounds, piece) in pieces {
                if apart(bounds, room) {
                    next.push((bounds, piece));
                    continue;
                }
                for part in without(&piece, &clip) {
                    next.push((poly::bounds(&part), part));
                }
            }
            pieces = next;
            if pieces.len() > MAX_PIECES {
                return None;
            }
        }
    }
    // join the pieces that share a border, swept from the left
    pieces.sort_by_key(|(b, _)| b.0);
    let n = pieces.len();
    let mut parent: Vec<usize> = (0..n).collect();
    for (i, (bi, a)) in pieces.iter().enumerate() {
        for (j, (bj, b)) in pieces.iter().enumerate().skip(i + 1) {
            if bj.0 > bi.2 + NEAR_NM as i64 {
                break;
            }
            if bj.1 > bi.3 + NEAR_NM as i64 || bi.1 > bj.3 + NEAR_NM as i64 {
                continue;
            }
            let joined = (0..a.len()).any(|k| {
                (0..b.len()).any(|l| border(a[k], a[(k + 1) % a.len()], b[l], b[(l + 1) % b.len()]))
            });
            if joined {
                let (x, y) = (find(&mut parent, i), find(&mut parent, j));
                parent[x] = y;
            }
        }
    }
    let copper: Vec<(Bounds, Ring)> = anchors(board, layer, zone_id, zone)
        .into_iter()
        .map(|r| (poly::bounds(&r), r))
        .collect();
    let mut anchored = vec![false; n];
    for (i, (bounds, piece)) in pieces.iter().enumerate() {
        let root = find(&mut parent, i);
        if anchored[root] {
            continue;
        }
        anchored[root] = copper
            .iter()
            .any(|(b, ring)| !apart(*bounds, *b) && poly::meet(piece, ring));
    }
    let mut found = CutOff::default();
    if !anchored.iter().any(|a| *a) {
        return Some(found);
    }
    for (i, (_, piece)) in pieces.into_iter().enumerate() {
        let root = find(&mut parent, i);
        if !anchored[root] {
            if root == i {
                found.islands += 1;
            }
            found.pieces.push(piece);
        }
    }
    Some(found)
}
