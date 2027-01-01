// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-board/src/pad_form.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The copper of a pad that is not the plain shape centred on the pad: a chamfered, octagonal,
//! trapezoidal or custom form, and copper that is offset from the hole.
//!
//! The pad keeps its `shape` as the nominal size (for a custom form, a rectangle that holds the
//! points) and carries the rest in [`PadCopper`], so that a board without it reads and writes as
//! before. All points are in the frame of the pad (x right, y up, before the turn of the pad).
//! Code that only needs room for the pad takes [`Pad::envelope`], a rectangle about the pad that
//! holds all the copper; code that writes the copper takes [`Pad::copper_ring`].

use eh3d_phoenix_model::{Nm, Point};
use serde::{Deserialize, Serialize};

use crate::model::{Pad, PadShape};

/// The bit of the corner at top left in [`PadForm::Chamfered`].
pub const CORNER_TOP_LEFT: u8 = 1;
/// The bit of the corner at top right.
pub const CORNER_TOP_RIGHT: u8 = 2;
/// The bit of the corner at bottom left.
pub const CORNER_BOTTOM_LEFT: u8 = 4;
/// The bit of the corner at bottom right.
pub const CORNER_BOTTOM_RIGHT: u8 = 8;
/// The most points of a custom pad.
pub const MAX_CUSTOM_POINTS: usize = 4096;

/// A form of pad that the three shapes cannot say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "form", rename_all = "snake_case")]
pub enum PadForm {
    /// A rectangle with cut corners.
    Chamfered {
        /// The cut is this many two-thousandths of the shorter side along each edge (1000 is half
        /// the shorter side), as the roundness counts.
        ratio: u16,
        /// Which corners are cut (`CORNER_*` bits).
        corners: u8,
    },
    /// An octagon inside the size of the pad: all corners cut by the shorter side over
    /// `2 + sqrt(2)`, a regular octagon when the sides are equal.
    Octagon,
    /// A trapezoid: the bottom edge is `width + dx` long and the top one `width - dx`, the right
    /// edge `height + dy` and the left one `height - dy`. Only one of the two is not zero.
    Trapezoid {
        /// How much longer than the width the bottom edge is.
        dx: Nm,
        /// How much longer than the height the right edge is.
        dy: Nm,
    },
    /// Any simple polygon.
    Custom {
        /// The corners, about the centre of the copper.
        points: Vec<Point>,
    },
}

/// What the copper of a pad is when it is not its shape centred on it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadCopper {
    /// The form; `None` is the plain shape of the pad.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<PadForm>,
    /// Where the centre of the copper is, from the position of the pad (where its hole is).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<Point>,
}

impl PadCopper {
    /// The same copper in a mirror: x is negated.
    pub fn mirrored(&self) -> PadCopper {
        let flip = |p: &Point| Point::from_nm(-p.x_nm.get(), p.y_nm.get()).unwrap_or(*p);
        let form = self.form.as_ref().map(|f| match f {
            PadForm::Chamfered { ratio, corners } => {
                let c = *corners;
                let left = c & (CORNER_TOP_LEFT | CORNER_BOTTOM_LEFT);
                let right = c & (CORNER_TOP_RIGHT | CORNER_BOTTOM_RIGHT);
                PadForm::Chamfered {
                    ratio: *ratio,
                    corners: (left << 1) | (right >> 1),
                }
            }
            PadForm::Octagon => PadForm::Octagon,
            PadForm::Trapezoid { dx, dy } => PadForm::Trapezoid {
                dx: *dx,
                dy: Nm::new(-dy.get()).unwrap_or(*dy),
            },
            PadForm::Custom { points } => PadForm::Custom {
                points: points.iter().rev().map(flip).collect(),
            },
        });
        PadCopper {
            form,
            offset: self.offset.as_ref().map(flip),
        }
    }
}

/// The cut of the corners of an octagon whose shorter side is `shorter`.
fn octagon_cut(shorter: i64) -> i64 {
    (shorter as f64 / (2.0 + std::f64::consts::SQRT_2)).round() as i64
}

/// A circle of `radius` about `(cx, cy)` as `sides` chords that hold it.
fn arc(
    out: &mut Vec<(i64, i64)>,
    centre: (i64, i64),
    radius: i64,
    from_deg: f64,
    sweep_deg: f64,
    steps: u32,
) {
    let step = sweep_deg / f64::from(steps);
    // the middle points sit a little outside so that the chords hold the circle
    let outer = radius as f64 / (step.to_radians() / 2.0).cos();
    let mut put = |deg: f64, r: f64| {
        let (s, c) = deg.to_radians().sin_cos();
        out.push((
            centre.0 + (r * c).round() as i64,
            centre.1 + (r * s).round() as i64,
        ));
    };
    put(from_deg, radius as f64);
    for i in 0..steps {
        put(from_deg + step * (f64::from(i) + 0.5), outer);
    }
    put(from_deg + sweep_deg, radius as f64);
}

impl Pad {
    /// The outline of the copper in the frame of the pad, counter clockwise, offset included.
    /// Round parts are polygons that hold them.
    pub fn copper_ring(&self) -> Vec<Point> {
        let copper = self.copper.as_ref();
        let (ox, oy) = copper
            .and_then(|c| c.offset)
            .map_or((0, 0), |p| (p.x_nm.get(), p.y_nm.get()));
        let mut pts: Vec<(i64, i64)> = Vec::new();
        let (w, h) = match self.shape {
            PadShape::Circle { diameter } => (diameter.get(), diameter.get()),
            PadShape::Rect { width, height } | PadShape::Oblong { width, height } => {
                (width.get(), height.get())
            }
        };
        let (hw, hh) = (w / 2, h / 2);
        let cut_ring = |pts: &mut Vec<(i64, i64)>, cut: i64, corners: u8| {
            let cut = cut.clamp(0, hw.min(hh));
            let has = |bit: u8| corners & bit != 0 && cut > 0;
            if has(CORNER_BOTTOM_RIGHT) {
                pts.extend([(hw - cut, -hh), (hw, -hh + cut)]);
            } else {
                pts.push((hw, -hh));
            }
            if has(CORNER_TOP_RIGHT) {
                pts.extend([(hw, hh - cut), (hw - cut, hh)]);
            } else {
                pts.push((hw, hh));
            }
            if has(CORNER_TOP_LEFT) {
                pts.extend([(-hw + cut, hh), (-hw, hh - cut)]);
            } else {
                pts.push((-hw, hh));
            }
            if has(CORNER_BOTTOM_LEFT) {
                pts.extend([(-hw, -hh + cut), (-hw + cut, -hh)]);
            } else {
                pts.push((-hw, -hh));
            }
        };
        match copper.and_then(|c| c.form.as_ref()) {
            Some(PadForm::Chamfered { ratio, corners }) => {
                let cut = i128::from(w.min(h)) * i128::from((*ratio).min(1000)) / 2000;
                cut_ring(&mut pts, i64::try_from(cut).unwrap_or(0), *corners);
            }
            Some(PadForm::Octagon) => cut_ring(&mut pts, octagon_cut(w.min(h)), 15),
            Some(PadForm::Trapezoid { dx, dy }) => {
                let (dx, dy) = (dx.get() / 2, dy.get() / 2);
                pts.extend([
                    (hw + dx, -hh - dy),
                    (hw - dx, hh + dy),
                    (-hw + dx, hh - dy),
                    (-hw - dx, -hh + dy),
                ]);
            }
            Some(PadForm::Custom { points }) => {
                pts.extend(points.iter().map(|p| (p.x_nm.get(), p.y_nm.get())));
                let twice: i128 = (0..pts.len())
                    .map(|i| {
                        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                        i128::from(a.0) * i128::from(b.1) - i128::from(b.0) * i128::from(a.1)
                    })
                    .sum();
                if twice < 0 {
                    pts.reverse();
                }
            }
            None => match self.shape {
                PadShape::Circle { .. } => {
                    for quarter in 0..4 {
                        arc(&mut pts, (0, 0), hw, f64::from(quarter) * 90.0, 90.0, 8);
                    }
                }
                PadShape::Oblong { .. } => {
                    let r = hw.min(hh);
                    let (lx, ly) = (hw - r, hh - r);
                    arc(&mut pts, (lx, -ly), r, -90.0, 90.0, 8);
                    arc(&mut pts, (lx, ly), r, 0.0, 90.0, 8);
                    arc(&mut pts, (-lx, ly), r, 90.0, 90.0, 8);
                    arc(&mut pts, (-lx, -ly), r, 180.0, 90.0, 8);
                }
                PadShape::Rect { .. } => match self.corner_radius_nm() {
                    Some(r) => {
                        let (lx, ly) = (hw - r, hh - r);
                        arc(&mut pts, (lx, -ly), r, -90.0, 90.0, 6);
                        arc(&mut pts, (lx, ly), r, 0.0, 90.0, 6);
                        arc(&mut pts, (-lx, ly), r, 90.0, 90.0, 6);
                        arc(&mut pts, (-lx, -ly), r, 180.0, 90.0, 6);
                    }
                    None => cut_ring(&mut pts, 0, 0),
                },
            },
        }
        let mut ring: Vec<Point> = pts
            .into_iter()
            .filter_map(|(x, y)| Point::from_nm(x + ox, y + oy).ok())
            .collect();
        ring.dedup();
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        ring
    }

    /// The box of the copper in the frame of the pad: `(centre_x, centre_y, width, height)`.
    pub fn copper_box(&self) -> (i64, i64, i64, i64) {
        if self.copper.is_none() {
            let (w, h) = match self.shape {
                PadShape::Circle { diameter } => (diameter.get(), diameter.get()),
                PadShape::Rect { width, height } | PadShape::Oblong { width, height } => {
                    (width.get(), height.get())
                }
            };
            return (0, 0, w, h);
        }
        let ring = self.copper_ring();
        let xs = ring.iter().map(|p| p.x_nm.get());
        let ys = ring.iter().map(|p| p.y_nm.get());
        let (x0, x1) = (xs.clone().min().unwrap_or(0), xs.max().unwrap_or(0));
        let (y0, y1) = (ys.clone().min().unwrap_or(0), ys.max().unwrap_or(0));
        ((x0 + x1) / 2, (y0 + y1) / 2, x1 - x0, y1 - y0)
    }

    /// A shape about the position of the pad that holds all its copper: the shape itself when the
    /// pad says nothing more, else a rectangle. It never has less room than the copper.
    pub fn envelope(&self) -> PadShape {
        if self.copper.is_none() {
            return self.shape;
        }
        let ring = self.copper_ring();
        let reach = |v: &dyn Fn(&Point) -> i64| {
            let most = ring.iter().map(|p| v(p).saturating_abs()).max();
            Nm::new(most.unwrap_or(0).saturating_mul(2)).unwrap_or(Nm::ZERO)
        };
        PadShape::Rect {
            width: reach(&|p| p.x_nm.get()),
            height: reach(&|p| p.y_nm.get()),
        }
    }

    /// The outline of the copper on the board, for a pad at `at` turned by `angle_udeg` (the
    /// angle of [`crate::Component::pad_angle_udeg`]); `mirrored` for a component on the bottom.
    /// Each side is moved out by `grow` nanometres (in when negative).
    pub fn copper_on_board(
        &self,
        at: Point,
        angle_udeg: i64,
        mirrored: bool,
        grow: i64,
    ) -> Vec<Point> {
        let mut ring = self.copper_ring();
        if mirrored {
            ring = ring
                .iter()
                .rev()
                .filter_map(|p| Point::from_nm(-p.x_nm.get(), p.y_nm.get()).ok())
                .collect();
        }
        if grow != 0 {
            ring = grow_ring(&ring, grow);
        }
        ring.iter()
            .filter_map(|p| {
                let (x, y) = turn(p.x_nm.get(), p.y_nm.get(), angle_udeg);
                Point::from_nm(at.x_nm.get().checked_add(x)?, at.y_nm.get().checked_add(y)?).ok()
            })
            .collect()
    }

    /// Why the copper of the pad cannot be used, `None` when it can.
    pub fn copper_fault(&self) -> Option<&'static str> {
        let copper = self.copper.as_ref()?;
        if copper.form.is_none() && copper.offset.is_none() {
            return Some("it says neither a form nor an offset");
        }
        let form = copper.form.as_ref()?;
        let PadShape::Rect { width, height } = self.shape else {
            return Some("a form needs a rectangle as its shape");
        };
        match form {
            PadForm::Chamfered { ratio, corners } => {
                if *ratio == 0 || *ratio > 1000 || *corners == 0 || *corners > 15 {
                    return Some("the cut or the corners of a chamfered pad are out of range");
                }
            }
            PadForm::Octagon => {}
            PadForm::Trapezoid { dx, dy } => {
                let (dx, dy) = (dx.get().saturating_abs(), dy.get().saturating_abs());
                if (dx == 0) == (dy == 0) || dx >= width.get() || dy >= height.get() {
                    return Some("a trapezoid needs one difference smaller than its side");
                }
            }
            PadForm::Custom { points } => {
                if points.len() < 3 || points.len() > MAX_CUSTOM_POINTS {
                    return Some("a custom pad needs from 3 to 4096 points");
                }
                let inside = points.iter().all(|p| {
                    p.x_nm.get().saturating_abs() <= width.get() / 2 + 1
                        && p.y_nm.get().saturating_abs() <= height.get() / 2 + 1
                });
                if !inside {
                    return Some("a point of a custom pad is outside its size");
                }
            }
        }
        None
    }

    /// Twice the narrowest copper around the hole of a pad with [`PadCopper`].
    pub(crate) fn copper_ring2_nm(&self) -> Option<i64> {
        let drill = self.drill?.get();
        let ring = self.copper_ring();
        if ring.len() < 3 {
            return Some(-drill);
        }
        let half = (self.hole_length_nm()? - drill) / 2;
        let ends = if self.long_slot().is_some_and(|s| s.upright) {
            [(0, -half), (0, half)]
        } else {
            [(-half, 0), (half, 0)]
        };
        let xy = |p: &Point| (p.x_nm.get() as f64, p.y_nm.get() as f64);
        let mut least = f64::MAX;
        for end in ends {
            let (x, y) = (end.0 as f64, end.1 as f64);
            let mut inside = false;
            for i in 0..ring.len() {
                let (a, b) = (xy(&ring[i]), xy(&ring[(i + 1) % ring.len()]));
                if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0) {
                    inside = !inside;
                }
                least = least.min(distance((x, y), a, b));
            }
            if !inside {
                return Some(-drill);
            }
        }
        // corners of the outline that come near the middle of a slot
        let (from, to) = (
            (ends[0].0 as f64, ends[0].1 as f64),
            (ends[1].0 as f64, ends[1].1 as f64),
        );
        for p in &ring {
            least = least.min(distance(xy(p), from, to));
        }
        Some((2.0 * least).round() as i64 - drill)
    }
}

fn distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length2 = dx * dx + dy * dy;
    let t = if length2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

fn turn(x: i64, y: i64, udeg: i64) -> (i64, i64) {
    match udeg.rem_euclid(360_000_000) {
        0 => (x, y),
        90_000_000 => (-y, x),
        180_000_000 => (-x, -y),
        270_000_000 => (y, -x),
        a => {
            let (s, c) = (a as f64 / 1_000_000.0).to_radians().sin_cos();
            (
                (x as f64 * c - y as f64 * s).round() as i64,
                (x as f64 * s + y as f64 * c).round() as i64,
            )
        }
    }
}

/// The counter clockwise ring with every side moved `by` nanometres outwards (inwards when
/// negative). A corner too sharp to keep its point is cut. A shrink that turns the ring inside
/// out leaves nothing: the ring given back is empty.
pub fn grow_ring(ring: &[Point], by: i64) -> Vec<Point> {
    let n = ring.len();
    if n < 3 {
        return ring.to_vec();
    }
    let xy = |p: &Point| (p.x_nm.get() as f64, p.y_nm.get() as f64);
    // the outward unit normal of the side from a to b
    let normal = |a: (f64, f64), b: (f64, f64)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx.hypot(dy).max(1.0);
        (dy / l, -dx / l)
    };
    let d = by as f64;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b, c) = (
            xy(&ring[(i + n - 1) % n]),
            xy(&ring[i]),
            xy(&ring[(i + 1) % n]),
        );
        let (p, q) = (normal(a, b), normal(b, c));
        let dot = 1.0 + p.0 * q.0 + p.1 * q.1;
        let corner = if dot > 0.25 {
            vec![(b.0 + d * (p.0 + q.0) / dot, b.1 + d * (p.1 + q.1) / dot)]
        } else {
            vec![
                (b.0 + d * p.0, b.1 + d * p.1),
                (b.0 + d * q.0, b.1 + d * q.1),
            ]
        };
        for (x, y) in corner {
            if let Ok(point) = Point::from_nm(x.round() as i64, y.round() as i64) {
                out.push(point);
            }
        }
    }
    if by < 0 {
        // twice the signed area: positive for a counter clockwise ring
        let area = |r: &[Point]| -> i128 {
            r.iter()
                .zip(r.iter().cycle().skip(1))
                .map(|(a, b)| {
                    i128::from(a.x_nm.get()) * i128::from(b.y_nm.get())
                        - i128::from(b.x_nm.get()) * i128::from(a.y_nm.get())
                })
                .sum()
        };
        let left = area(&out);
        if left <= 0 || left >= area(ring) {
            return Vec::new();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shrink_that_turns_a_ring_inside_out_leaves_nothing() {
        let at = |x: i64, y: i64| Point::from_nm(x, y).unwrap();
        // an L with arms 150 um wide, counter clockwise
        let ring = [
            at(0, 0),
            at(1_000_000, 0),
            at(1_000_000, 150_000),
            at(150_000, 150_000),
            at(150_000, 1_000_000),
            at(0, 1_000_000),
        ];
        assert_eq!(grow_ring(&ring, -50_000).len(), 6);
        assert!(grow_ring(&ring, -100_000).is_empty());
    }
}
