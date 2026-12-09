// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-board/src/import_aids.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the readers of the files of other programs share: closing outlines whose ends miss each
//! other by a hair, placing the drawings of a part on the board, finding where a text starts from
//! the point it is anchored at, and telling bare holes from parts.

use std::collections::BTreeMap;

use eh3d_phoenix_model::{Nm, Point, Udeg};

use crate::connectivity::rotate;
use crate::model::{Board, Component};

/// Which part of a text, along its line, lies on the anchor point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HAlign {
    /// The start of the line.
    Left,
    /// The middle.
    Center,
    /// The end of the line.
    Right,
}

/// Which part of a text, across its line, lies on the anchor point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VAlign {
    /// The base line.
    Bottom,
    /// Half the height of a capital.
    Center,
    /// The top of a capital.
    Top,
}

/// Where the lower left corner of a text of the built-in font is (the `at` of
/// [`crate::SilkItem::Text`]) when the point `anchor` is the part of it that `h` and `v` name.
/// `None` when a value does not fit the coordinate range.
pub fn text_origin(
    anchor: Point,
    text: &str,
    height: Nm,
    rotation: Udeg,
    mirrored: bool,
    h: HAlign,
    v: VAlign,
) -> Option<Point> {
    let chars = i64::try_from(text.chars().count()).ok()?;
    // a character is 4 units wide in a cell of 5, a capital 6 units high
    let units = if chars == 0 {
        0
    } else {
        chars.checked_mul(5)?.checked_sub(1)?
    };
    let width = i64::try_from(i128::from(units) * i128::from(height.get()) / 6).ok()?;
    let mut x = match h {
        HAlign::Left => 0,
        HAlign::Center => width / 2,
        HAlign::Right => width,
    };
    let y = match v {
        VAlign::Bottom => 0,
        VAlign::Center => height.get() / 2,
        VAlign::Top => height.get(),
    };
    if mirrored {
        x = -x;
    }
    let (rx, ry) = rotate(x, y, rotation);
    Point::from_nm(
        anchor.x_nm.get().checked_sub(rx)?,
        anchor.y_nm.get().checked_sub(ry)?,
    )
    .ok()
}

/// The place on the board of a point `local` of a drawing of a part that stands at `at`, turned by
/// `rotation`. A mirrored part (one on the bottom) is mirrored before it is turned.
pub fn placed_point(at: Point, local: Point, rotation: Udeg, mirrored: bool) -> Option<Point> {
    let x = local.x_nm.get();
    let x = if mirrored { x.checked_neg()? } else { x };
    let (rx, ry) = rotate(x, local.y_nm.get(), rotation);
    Point::from_nm(
        at.x_nm.get().checked_add(rx)?,
        at.y_nm.get().checked_add(ry)?,
    )
    .ok()
}

/// Gives the points that lie within `tolerance_nm` of each other one place, the one of the first of
/// them in the order given, and says how many points were moved. The time grows with the number of
/// points and not with its square. A tolerance of 0 changes nothing.
pub fn join_ends(points: &mut [Point], tolerance_nm: i64) -> usize {
    if tolerance_nm <= 0 {
        return 0;
    }
    let reach = i128::from(tolerance_nm) * i128::from(tolerance_nm);
    let mut cells: BTreeMap<(i64, i64), Vec<(i64, i64)>> = BTreeMap::new();
    let mut moved = 0;
    for point in points.iter_mut() {
        let (x, y) = (point.x_nm.get(), point.y_nm.get());
        let (cx, cy) = (x.div_euclid(tolerance_nm), y.div_euclid(tolerance_nm));
        let mut best: Option<(i128, (i64, i64))> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                let cell = (cx.saturating_add(dx), cy.saturating_add(dy));
                for &(px, py) in cells.get(&cell).into_iter().flatten() {
                    let (ex, ey) = (i128::from(px - x), i128::from(py - y));
                    let distance = ex * ex + ey * ey;
                    if distance <= reach && best.is_none_or(|(d, _)| distance < d) {
                        best = Some((distance, (px, py)));
                    }
                }
            }
        }
        match best {
            Some((0, _)) => {}
            Some((_, (px, py))) => {
                if let Ok(joined) = Point::from_nm(px, py) {
                    *point = joined;
                    moved += 1;
                }
            }
            None => cells.entry((cx, cy)).or_default().push((x, y)),
        }
    }
    moved
}

impl Board {
    /// Whether the component is only a feature of the bare board and not a part that is bought or
    /// placed: it has no value and no schematic part, and its footprint has either nothing but
    /// holes that are not plated (a mounting hole), or is the one that the ODB++ reader gives to a
    /// pad or hole that belongs to no component. The bill of materials and the placement files
    /// leave these out; the drill and copper files keep them.
    pub fn is_bare_feature(&self, component: &Component) -> bool {
        if !component.value.is_empty() || component.symbol.is_some() {
            return false;
        }
        self.footprints.get(&component.footprint).is_some_and(|f| {
            !f.pads.is_empty()
                && (f.name.starts_with("ODB-FREE") || f.pads.values().all(|p| p.is_npth()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: i64, y: i64) -> Point {
        Point::from_nm(x, y).unwrap()
    }

    #[test]
    fn ends_within_the_tolerance_take_the_place_of_the_first() {
        let mut points = vec![p(0, 0), p(11, 0), p(20_000, 0), p(20_000, 9_999), p(0, 0)];
        assert_eq!(join_ends(&mut points, 10_000), 2);
        assert_eq!(
            points,
            vec![p(0, 0), p(0, 0), p(20_000, 0), p(20_000, 0), p(0, 0)]
        );
        let mut far = vec![p(0, 0), p(10_001, 0), p(-7_072, -7_072)];
        assert_eq!(join_ends(&mut far, 10_000), 0);
        let mut off = vec![p(0, 0), p(1, 0)];
        assert_eq!(join_ends(&mut off, 0), 0);
        // across the edge of a cell, also below zero
        let mut near = vec![p(-1, -1), p(1, 1)];
        assert_eq!(join_ends(&mut near, 10), 1);
        assert_eq!(near[1], p(-1, -1));
    }

    #[test]
    fn a_text_starts_where_its_anchor_says() {
        // two characters, 6 high: 9 units wide
        let height = Nm::new(6_000).unwrap();
        let at = |rotation: i64, mirrored, h, v| {
            text_origin(
                p(0, 0),
                "AB",
                height,
                Udeg::new(rotation).unwrap(),
                mirrored,
                h,
                v,
            )
            .unwrap()
        };
        assert_eq!(at(0, false, HAlign::Left, VAlign::Bottom), p(0, 0));
        assert_eq!(
            at(0, false, HAlign::Center, VAlign::Center),
            p(-4_500, -3_000)
        );
        assert_eq!(at(0, false, HAlign::Right, VAlign::Top), p(-9_000, -6_000));
        assert_eq!(at(0, true, HAlign::Right, VAlign::Bottom), p(9_000, 0));
        assert_eq!(
            at(90_000_000, false, HAlign::Center, VAlign::Center),
            p(3_000, -4_500)
        );
    }

    #[test]
    fn a_point_of_a_part_is_mirrored_and_then_turned() {
        let quarter = Udeg::new(90_000_000).unwrap();
        assert_eq!(
            placed_point(p(10, 20), p(1, 0), quarter, false),
            Some(p(10, 21))
        );
        assert_eq!(
            placed_point(p(10, 20), p(1, 0), quarter, true),
            Some(p(10, 19))
        );
    }
}
