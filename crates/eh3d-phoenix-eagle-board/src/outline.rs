// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/src/outline.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The rings of the outline layer: wires drawn in any order and in either direction, curved wires
//! and circles.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use eh3d_phoenix_board::{arc_chords, join_ends, ArcSettings, OutlineArc, Segment};
use eh3d_phoenix_model::{Nm, Point, Udeg};

/// A closed ring: its pieces, each starting where the one before ends.
pub(crate) type Ring = Vec<Segment>;

fn place(p: Point) -> (i64, i64) {
    (p.x_nm.get(), p.y_nm.get())
}

/// The piece walked the other way: an arc turns the other way too.
fn reversed(segment: Segment) -> Segment {
    match segment {
        Segment::Line { start, end } => Segment::Line {
            start: end,
            end: start,
        },
        Segment::Arc { start, end, sweep } => match Udeg::new(-sweep.get()) {
            Ok(sweep) => Segment::Arc {
                start: end,
                end: start,
                sweep,
            },
            Err(_) => Segment::Line {
                start: end,
                end: start,
            },
        },
    }
}

/// The pieces with the ends that lie within `tolerance_nm` of each other moved to one place, so
/// that they close, and how many ends were moved. A line that has no length after that is left out.
pub(crate) fn joined(pieces: &[Segment], tolerance_nm: i64) -> (Vec<Segment>, usize) {
    let mut ends: Vec<Point> = pieces.iter().flat_map(|s| [s.start(), s.end()]).collect();
    let moved = join_ends(&mut ends, tolerance_nm);
    let out = pieces
        .iter()
        .zip(ends.chunks(2))
        .filter_map(|(piece, ends)| {
            let (start, end) = (ends[0], ends[1]);
            match *piece {
                Segment::Line { start: a, end: b } if start == end && a != b => None,
                Segment::Line { .. } => Some(Segment::Line { start, end }),
                Segment::Arc { sweep, .. } => Some(Segment::Arc { start, end, sweep }),
            }
        })
        .collect();
    (out, moved)
}

/// The pieces that cannot be part of a ring: one drawn a second time and one with an end that no
/// other piece shares, taken off one after another until none is left.
fn left_over(pieces: &[Segment]) -> Vec<bool> {
    let mut out = vec![false; pieces.len()];
    let mut seen = BTreeSet::new();
    for (i, piece) in pieces.iter().enumerate() {
        let one_way = if place(piece.start()) > place(piece.end()) {
            reversed(*piece)
        } else {
            *piece
        };
        let sweep = match one_way {
            Segment::Arc { sweep, .. } => sweep.get(),
            Segment::Line { .. } => 0,
        };
        out[i] = !seen.insert((place(one_way.start()), place(one_way.end()), sweep));
    }
    let mut at: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, piece) in pieces.iter().enumerate().filter(|(i, _)| !out[*i]) {
        at.entry(place(piece.start())).or_default().push(i);
        at.entry(place(piece.end())).or_default().push(i);
    }
    let mut degree: BTreeMap<(i64, i64), usize> =
        at.iter().map(|(p, list)| (*p, list.len())).collect();
    let mut loose: Vec<(i64, i64)> = degree
        .iter()
        .filter(|(_, n)| **n == 1)
        .map(|(p, _)| *p)
        .collect();
    while let Some(end) = loose.pop() {
        let Some(&i) = at[&end].iter().find(|&&i| !out[i]) else {
            continue;
        };
        out[i] = true;
        for point in [place(pieces[i].start()), place(pieces[i].end())] {
            if let Some(n) = degree.get_mut(&point) {
                *n = n.saturating_sub(1);
                if *n == 1 {
                    loose.push(point);
                }
            }
        }
    }
    out
}

/// Joins the pieces that share their ends into closed rings; the second value is how many pieces
/// belong to no closed ring. The time grows with the count of pieces and not with its square.
pub(crate) fn rings(pieces: &[Segment]) -> (Vec<Ring>, usize) {
    let mut ends: BTreeMap<(i64, i64), VecDeque<usize>> = BTreeMap::new();
    for (i, piece) in pieces.iter().enumerate() {
        ends.entry(place(piece.start())).or_default().push_back(i);
        ends.entry(place(piece.end())).or_default().push_back(i);
    }
    let mut used = left_over(pieces);
    let mut out = Vec::new();
    let mut open = used.iter().filter(|u| **u).count();
    for first in 0..pieces.len() {
        if used[first] {
            continue;
        }
        used[first] = true;
        let mut ring = vec![pieces[first]];
        let home = place(pieces[first].start());
        let mut at = place(pieces[first].end());
        while at != home {
            let Some(queue) = ends.get_mut(&at) else {
                break;
            };
            let mut next = None;
            while let Some(i) = queue.pop_front() {
                if !used[i] {
                    next = Some(i);
                    break;
                }
            }
            let Some(i) = next else {
                break;
            };
            used[i] = true;
            let piece = if place(pieces[i].start()) == at {
                pieces[i]
            } else {
                reversed(pieces[i])
            };
            at = place(piece.end());
            ring.push(piece);
        }
        if at == home {
            out.push(ring);
        } else {
            open += ring.len();
        }
    }
    (out, open)
}

/// A circle as four quarter turns; `None` when it has no size or does not fit.
pub(crate) fn circle(center: Point, radius: Nm) -> Option<Ring> {
    let r = radius.get();
    if r <= 0 {
        return None;
    }
    let (x, y) = place(center);
    let at = |dx: i64, dy: i64| -> Option<Point> {
        Some(Point {
            x_nm: Nm::new(x.checked_add(dx)?).ok()?,
            y_nm: Nm::new(y.checked_add(dy)?).ok()?,
        })
    };
    let corners = [at(r, 0)?, at(0, r)?, at(-r, 0)?, at(0, -r)?];
    let sweep = Udeg::new(90_000_000).ok()?;
    Some(
        (0..4)
            .map(|i| Segment::Arc {
                start: corners[i],
                end: corners[(i + 1) % 4],
                sweep,
            })
            .collect(),
    )
}

/// The corners of a ring with its curves cut into chords.
pub(crate) fn flattened(ring: &[Segment]) -> Vec<Point> {
    let mut out = Vec::with_capacity(ring.len());
    for piece in ring {
        out.push(piece.start());
        if let Segment::Arc { start, end, sweep } = *piece {
            if let Some((points, _)) = arc_chords(start, end, sweep, &ArcSettings::current()) {
                let inner = points.len().saturating_sub(2);
                out.extend(points.into_iter().skip(1).take(inner));
            }
        }
    }
    out
}

/// The two halves of a curved piece; the piece itself when its middle cannot be said.
fn halves(piece: Segment) -> Vec<Segment> {
    let Segment::Arc { start, end, sweep } = piece else {
        return vec![piece];
    };
    let (ax, ay) = (start.x_nm.get() as f64, start.y_nm.get() as f64);
    let (bx, by) = (end.x_nm.get() as f64, end.y_nm.get() as f64);
    // the middle of an arc lies off the middle of its chord, to the right of a turn to the left
    let share = 0.5 * (sweep.get() as f64 / 4_000_000.0).to_radians().tan();
    let middle = (
        (ax + bx) / 2.0 + (by - ay) * share,
        (ay + by) / 2.0 - (bx - ax) * share,
    );
    let (Ok(x_nm), Ok(y_nm), Ok(half)) = (
        Nm::new(middle.0.round() as i64),
        Nm::new(middle.1.round() as i64),
        Udeg::new(sweep.get() / 2),
    ) else {
        return vec![piece];
    };
    let middle = Point { x_nm, y_nm };
    vec![
        Segment::Arc {
            start,
            end: middle,
            sweep: half,
        },
        Segment::Arc {
            start: middle,
            end,
            sweep: half,
        },
    ]
}

/// The corners and the arcs of a ring as the outline of a board; `None` when it has fewer than
/// three corners and no curve to cut in two.
pub(crate) fn outline_of(ring: &[Segment]) -> Option<(Vec<Point>, Vec<OutlineArc>)> {
    let ring: Vec<Segment> = if ring.len() < 3 {
        ring.iter().copied().flat_map(halves).collect()
    } else {
        ring.to_vec()
    };
    if ring.len() < 3 {
        return None;
    }
    let corners = ring.iter().map(Segment::start).collect();
    let arcs = ring
        .iter()
        .zip(0u32..)
        .filter_map(|(piece, edge)| match piece {
            Segment::Arc { sweep, .. } => Some(OutlineArc {
                edge,
                sweep: *sweep,
            }),
            Segment::Line { .. } => None,
        })
        .collect();
    Some((corners, arcs))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: i64, y: i64) -> Point {
        Point {
            x_nm: Nm::new(x * 1_000_000).unwrap(),
            y_nm: Nm::new(y * 1_000_000).unwrap(),
        }
    }

    fn line(a: Point, b: Point) -> Segment {
        Segment::Line { start: a, end: b }
    }

    #[test]
    fn pieces_in_any_order_and_direction_close_a_ring_and_the_open_ones_are_counted() {
        let (a, b, c, d) = (p(0, 0), p(10, 0), p(10, 5), p(0, 5));
        let pieces = [
            line(a, b),
            line(d, c),
            line(p(20, 20), p(21, 20)),
            line(c, b),
            line(a, d),
        ];
        let (found, open) = rings(&pieces);
        assert_eq!((found.len(), open), (1, 1));
        let (corners, arcs) = outline_of(&found[0]).unwrap();
        assert_eq!(corners, vec![a, b, c, d]);
        assert!(arcs.is_empty());
    }

    #[test]
    fn a_loose_line_and_a_side_drawn_twice_do_not_lose_the_outline() {
        let (a, b, c, d) = (p(0, 0), p(10, 0), p(10, 5), p(0, 5));
        let square = [line(a, b), line(b, c), line(c, d), line(d, a)];
        // a loose line at a corner, listed before the side it would lead away from
        let mut loose = vec![line(a, b), line(b, p(12, -2))];
        loose.extend_from_slice(&square[1..]);
        let mut twice = vec![line(a, b), line(b, a)];
        twice.extend_from_slice(&square[1..]);
        for pieces in [loose, twice] {
            let (found, open) = rings(&pieces);
            assert_eq!((found.len(), open), (1, 1));
            assert_eq!(outline_of(&found[0]).unwrap().0.len(), 4);
        }
    }

    #[test]
    fn ends_that_miss_by_a_hair_close_a_ring() {
        let near = |x: i64, y: i64| Point::from_nm(x, y).unwrap();
        let (a, b, c) = (near(0, 0), near(1_000_000, 0), near(0, 1_000_000));
        let pieces = [
            line(a, b),
            line(near(1_000_011, 0), c),
            line(c, near(0, 9_000)),
        ];
        assert_eq!(rings(&pieces).0.len(), 0);
        let (closed, moved) = joined(&pieces, 10_000);
        assert_eq!(moved, 2);
        assert_eq!(rings(&closed).0.len(), 1);
    }

    #[test]
    fn two_half_circles_and_a_circle_give_four_corners_on_the_circle() {
        let turn = Udeg::new(180_000_000).unwrap();
        let pieces = [
            Segment::Arc {
                start: p(5, 0),
                end: p(-5, 0),
                sweep: turn,
            },
            Segment::Arc {
                start: p(-5, 0),
                end: p(5, 0),
                sweep: turn,
            },
        ];
        let (found, open) = rings(&pieces);
        assert_eq!((found.len(), open), (1, 0));
        let (corners, arcs) = outline_of(&found[0]).unwrap();
        // two pieces are cut in two each; the middle of the first one is above
        assert_eq!(corners, vec![p(5, 0), p(0, 5), p(-5, 0), p(0, -5)]);
        assert_eq!(arcs.len(), 4);
        let ring = circle(p(0, 0), Nm::new(5_000_000).unwrap()).unwrap();
        assert_eq!(outline_of(&ring).unwrap().0, corners);
        assert!(flattened(&ring).len() > 8);
        assert!(circle(p(0, 0), Nm::ZERO).is_none());
    }
}
