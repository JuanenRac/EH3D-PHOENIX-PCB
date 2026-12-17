// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-rules/src/advanced/creep_path.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The shortest path along the surface of the board between two pieces of copper, going round the
//! cutouts that the settings say are followed along their walls and never leaving the outline.
//!
//! The path is worked out on the centre lines of the items in floating point (nanometres), as the
//! shortest path in a visibility graph whose nodes are the corners of the outline and of the
//! followed cutouts. The length is given as a lower and an upper bound, so that a finding is
//! proven only when even the upper bound is under the limit, and a pass is claimed only when the
//! lower bound is over it.

use eh3d_phoenix_model::Point;

/// A point in nanometres.
type P = (f64, f64);

/// The walls the path cannot cross: the outline and the cutouts that are followed.
pub(crate) struct Barriers {
    /// Every wall as a piece, in nanometres.
    walls: Vec<(P, P)>,
    /// The corners of the walls, where a path can bend.
    corners: Vec<P>,
    outline: Vec<P>,
    followed: Vec<Vec<P>>,
}

/// The length of the shortest path between two items, in nanometres between centre lines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PathLength {
    /// A path that exists, so the true length is not more than this.
    pub(crate) upper: f64,
    /// The true length is not less than this.
    pub(crate) lower: f64,
    /// True when a wall stands between the two nearest points.
    pub(crate) blocked: bool,
}

fn xy(p: Point) -> P {
    (p.x_nm.get() as f64, p.y_nm.get() as f64)
}

fn sub(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}

fn cross(a: P, b: P) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn dot(a: P, b: P) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

fn norm(a: P) -> f64 {
    dot(a, a).sqrt()
}

fn dist(a: P, b: P) -> f64 {
    norm(sub(a, b))
}

/// The point of the piece `a`-`b` nearest to `p`.
fn nearest_on(p: P, a: P, b: P) -> P {
    let d = sub(b, a);
    let len2 = dot(d, d);
    if len2 == 0.0 {
        return a;
    }
    let t = (dot(sub(p, a), d) / len2).clamp(0.0, 1.0);
    (a.0 + d.0 * t, a.1 + d.1 * t)
}

/// The nearest pair of points of two pieces.
fn nearest_pair(a: (P, P), b: (P, P)) -> (P, P) {
    let mut best = (a.0, b.0);
    let mut best_d = f64::MAX;
    let mut consider = |p: P, q: P| {
        let d = dist(p, q);
        if d < best_d {
            best_d = d;
            best = (p, q);
        }
    };
    for p in [a.0, a.1] {
        consider(p, nearest_on(p, b.0, b.1));
    }
    for q in [b.0, b.1] {
        consider(nearest_on(q, a.0, a.1), q);
    }
    // crossing pieces
    let (r, s) = (sub(a.1, a.0), sub(b.1, b.0));
    let denom = cross(r, s);
    if denom != 0.0 {
        let qp = sub(b.0, a.0);
        let t = cross(qp, s) / denom;
        let u = cross(qp, r) / denom;
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
            let at = (a.0 .0 + r.0 * t, a.0 .1 + r.1 * t);
            consider(at, at);
        }
    }
    best
}

/// Do the pieces cross each other properly (not merely touch at an end or run along each other)?
fn crosses(p: P, q: P, e1: P, e2: P) -> bool {
    let tol = 1e-9 * norm(sub(q, p)) * norm(sub(e2, e1));
    let d1 = cross(sub(q, p), sub(e1, p));
    let d2 = cross(sub(q, p), sub(e2, p));
    let d3 = cross(sub(e2, e1), sub(p, e1));
    let d4 = cross(sub(e2, e1), sub(q, e1));
    ((d1 > tol && d2 < -tol) || (d1 < -tol && d2 > tol))
        && ((d3 > tol && d4 < -tol) || (d3 < -tol && d4 > tol))
}

fn inside(p: P, ring: &[P]) -> bool {
    let mut odd = false;
    let n = ring.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (ring[i], ring[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            odd = !odd;
        }
        j = i;
    }
    odd
}

/// The narrowest width of a polygon, over the directions of its edges, in nanometres.
pub(crate) fn min_width(ring: &[Point]) -> f64 {
    let pts: Vec<P> = ring.iter().map(|p| xy(*p)).collect();
    let n = pts.len();
    let mut best = f64::MAX;
    for i in 0..n {
        let e = sub(pts[(i + 1) % n], pts[i]);
        let len = norm(e);
        if len == 0.0 {
            continue;
        }
        let normal = (-e.1 / len, e.0 / len);
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for p in &pts {
            let v = dot(*p, normal);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        best = best.min(hi - lo);
    }
    if best == f64::MAX {
        0.0
    } else {
        best
    }
}

impl Barriers {
    /// The outline and the cutouts whose narrowest width is at least `follow_nm` (none when it
    /// is 0). An outline of fewer than three points has no walls.
    pub(crate) fn new(outline: &[Point], cutouts: &[Vec<Point>], follow_nm: i64) -> Barriers {
        let outline_p: Vec<P> = outline.iter().map(|p| xy(*p)).collect();
        let mut followed: Vec<Vec<P>> = Vec::new();
        if follow_nm > 0 {
            for ring in cutouts {
                if ring.len() >= 3 && min_width(ring) >= follow_nm as f64 {
                    followed.push(ring.iter().map(|p| xy(*p)).collect());
                }
            }
        }
        let mut walls = Vec::new();
        let mut corners = Vec::new();
        let rings = std::iter::once(&outline_p)
            .filter(|r| r.len() >= 3)
            .chain(followed.iter());
        for ring in rings {
            let n = ring.len();
            for i in 0..n {
                walls.push((ring[i], ring[(i + 1) % n]));
                corners.push(ring[i]);
            }
        }
        Barriers {
            walls,
            corners,
            outline: outline_p,
            followed,
        }
    }

    /// Whether a wall stands in the way of the straight piece `p`-`q`.
    fn blocks(&self, p: P, q: P) -> bool {
        if p == q {
            return false;
        }
        if self.walls.iter().any(|(a, b)| crosses(p, q, *a, *b)) {
            return true;
        }
        let mid = ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
        // along a wall: allowed
        if self
            .walls
            .iter()
            .any(|(a, b)| dist(mid, nearest_on(mid, *a, *b)) < 1e-3)
        {
            return false;
        }
        if self.outline.len() >= 3 && !inside(mid, &self.outline) {
            return true;
        }
        self.followed.iter().any(|c| inside(mid, c))
    }

    /// Whether there are walls to go round at all.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.walls.is_empty()
    }
}

/// The pieces of an item as pairs of points.
fn pieces(list: &[(Point, Point)]) -> Vec<(P, P)> {
    list.iter().map(|(a, b)| (xy(*a), xy(*b))).collect()
}

/// The shortest path between the centre lines of two items.
pub(crate) fn shortest(
    a: &[(Point, Point)],
    b: &[(Point, Point)],
    barriers: &Barriers,
) -> Option<PathLength> {
    let (a, b) = (pieces(a), pieces(b));
    // the nearest pair of points of the two items
    let mut straight = f64::MAX;
    let mut pair = None;
    for pa in &a {
        for pb in &b {
            let (p, q) = nearest_pair(*pa, *pb);
            let d = dist(p, q);
            if d < straight {
                straight = d;
                pair = Some((p, q));
            }
        }
    }
    let (p, q) = pair?;
    if !barriers.blocks(p, q) {
        return Some(PathLength {
            upper: straight,
            lower: straight,
            blocked: false,
        });
    }
    // a path round the corners
    let n = barriers.corners.len();
    let mut exact = true;
    let mut start = vec![f64::INFINITY; n];
    let mut goal = vec![f64::INFINITY; n];
    for (i, c) in barriers.corners.iter().enumerate() {
        start[i] = side(&a, *c, barriers, &mut exact);
        goal[i] = side(&b, *c, barriers, &mut exact);
    }
    let mut best = vec![f64::INFINITY; n];
    let mut done = vec![false; n];
    best[..n].copy_from_slice(&start[..n]);
    for _ in 0..n {
        let Some(u) = (0..n)
            .filter(|i| !done[*i] && best[*i].is_finite())
            .min_by(|x, y| best[*x].total_cmp(&best[*y]))
        else {
            break;
        };
        done[u] = true;
        for v in 0..n {
            if done[v] {
                continue;
            }
            let (cu, cv) = (barriers.corners[u], barriers.corners[v]);
            if !barriers.blocks(cu, cv) {
                let d = best[u] + dist(cu, cv);
                if d < best[v] {
                    best[v] = d;
                }
            }
        }
    }
    let upper = (0..n)
        .map(|i| best[i] + goal[i])
        .fold(f64::INFINITY, f64::min);
    if !upper.is_finite() {
        return Some(PathLength {
            upper: f64::INFINITY,
            lower: straight,
            blocked: true,
        });
    }
    Some(PathLength {
        upper,
        lower: if exact { upper.max(straight) } else { straight },
        blocked: true,
    })
}

/// The shortest way from a corner to an item along a visible line: to the nearest point when it
/// is seen, and otherwise to the nearest of the ends (which makes the answer only an upper bound).
fn side(item: &[(P, P)], corner: P, barriers: &Barriers, exact: &mut bool) -> f64 {
    let mut seen = f64::INFINITY;
    let mut hidden_nearest = f64::INFINITY;
    for (a, b) in item {
        let at = nearest_on(corner, *a, *b);
        let d = dist(corner, at);
        hidden_nearest = hidden_nearest.min(d);
        if !barriers.blocks(corner, at) {
            seen = seen.min(d);
        } else {
            for end in [*a, *b] {
                if !barriers.blocks(corner, end) {
                    seen = seen.min(dist(corner, end));
                }
            }
        }
    }
    if seen.is_finite() && (seen - hidden_nearest).abs() > 1e-6 {
        *exact = false;
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: i64, y: i64) -> Point {
        Point::from_nm(x, y).unwrap()
    }

    fn board() -> Vec<Point> {
        vec![
            pt(0, 0),
            pt(100_000_000, 0),
            pt(100_000_000, 40_000_000),
            pt(0, 40_000_000),
        ]
    }

    fn dot_at(x: i64, y: i64) -> Vec<(Point, Point)> {
        vec![(pt(x, y), pt(x, y))]
    }

    fn slot() -> Vec<Point> {
        // a slot 2 mm wide and 30 mm long across the middle, with 5 mm of board at each end
        vec![
            pt(49_000_000, 5_000_000),
            pt(51_000_000, 5_000_000),
            pt(51_000_000, 35_000_000),
            pt(49_000_000, 35_000_000),
        ]
    }

    #[test]
    fn a_straight_line_is_the_path_when_nothing_is_in_the_way() {
        let walls = Barriers::new(&board(), &[], 0);
        let p = shortest(
            &dot_at(10_000_000, 10_000_000),
            &dot_at(20_000_000, 10_000_000),
            &walls,
        )
        .unwrap();
        assert!(!p.blocked);
        assert_eq!(p.upper, 10_000_000.0);
        assert_eq!(p.lower, 10_000_000.0);
    }

    #[test]
    fn a_followed_slot_makes_the_path_go_round_its_end() {
        let walls = Barriers::new(&board(), &[slot()], 1_000_000);
        let p = shortest(
            &dot_at(40_000_000, 10_000_000),
            &dot_at(60_000_000, 10_000_000),
            &walls,
        )
        .unwrap();
        assert!(p.blocked);
        // up along the left of the slot to its top corner, across 2 mm, and down again
        let expected = 2.0 * (dist((40e6, 10e6), (49e6, 5e6))) + 2e6;
        assert!(p.upper > 20_000_000.0);
        assert!((p.upper - expected).abs() < 1.0, "{} {}", p.upper, expected);
        assert!(p.lower > 20_000_000.0);
    }

    #[test]
    fn a_slot_that_is_not_followed_is_crossed() {
        let walls = Barriers::new(&board(), &[slot()], 0);
        let p = shortest(
            &dot_at(40_000_000, 10_000_000),
            &dot_at(60_000_000, 10_000_000),
            &walls,
        )
        .unwrap();
        assert!(!p.blocked);
        assert_eq!(p.upper, 20_000_000.0);
        // a slot narrower than the limit is crossed too
        let narrow = Barriers::new(&board(), &[slot()], 3_000_000);
        let q = shortest(
            &dot_at(40_000_000, 10_000_000),
            &dot_at(60_000_000, 10_000_000),
            &narrow,
        )
        .unwrap();
        assert!(!q.blocked);
    }

    #[test]
    fn the_narrowest_width_of_a_slot_is_its_short_side() {
        assert!((min_width(&slot()) - 2_000_000.0).abs() < 1e-6);
    }

    #[test]
    fn a_notch_of_the_outline_is_a_wall_even_when_no_slot_is_followed() {
        // an L shaped board: the corner piece is missing
        let l = vec![
            pt(0, 0),
            pt(100_000_000, 0),
            pt(100_000_000, 20_000_000),
            pt(20_000_000, 20_000_000),
            pt(20_000_000, 40_000_000),
            pt(0, 40_000_000),
        ];
        let walls = Barriers::new(&l, &[], 0);
        let p = shortest(
            &dot_at(10_000_000, 35_000_000),
            &dot_at(90_000_000, 10_000_000),
            &walls,
        )
        .unwrap();
        assert!(p.blocked);
        let direct = dist((10e6, 35e6), (90e6, 10e6));
        assert!(p.upper > direct);
    }

    #[test]
    fn two_items_that_touch_are_a_path_of_nothing() {
        let walls = Barriers::new(&board(), &[], 0);
        let a = vec![(pt(10_000_000, 10_000_000), pt(30_000_000, 10_000_000))];
        let b = vec![(pt(20_000_000, 0), pt(20_000_000, 20_000_000))];
        let p = shortest(&a, &b, &walls).unwrap();
        assert_eq!(p.upper, 0.0);
    }

    #[test]
    fn a_board_without_an_outline_has_no_walls() {
        let walls = Barriers::new(&[], &[], 0);
        assert!(walls.is_empty());
        let p = shortest(&dot_at(0, 0), &dot_at(3_000_000, 4_000_000), &walls).unwrap();
        assert_eq!(p.upper, 5_000_000.0);
    }
}
