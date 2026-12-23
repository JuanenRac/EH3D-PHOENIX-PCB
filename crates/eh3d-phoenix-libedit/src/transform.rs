// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-libedit/src/transform.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Turning by quarters and mirroring the drawing items of a footprint or a symbol, on the integer
//! nanometres of the model. An item that cannot be turned or mirrored without guessing how the
//! file means it (an item kept as XML, and for a turn an item that is mirrored) is refused.

use serde::{Deserialize, Serialize};

use crate::codes::{LibError, VALUE_INVALID};
use crate::model::Item;
use crate::ops::COORD_LIMIT;

/// The line a mirror goes through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MirrorAxis {
    /// A vertical line: left and right change places.
    Vertical,
    /// A horizontal line: up and down change places.
    Horizontal,
}

fn refuse(detail: &str) -> LibError {
    LibError::new(VALUE_INVALID, detail.to_owned())
}

fn checked(v: i128) -> Result<i64, LibError> {
    i64::try_from(v)
        .ok()
        .filter(|v| v.unsigned_abs() <= COORD_LIMIT.unsigned_abs())
        .ok_or_else(|| refuse("a coordinate would leave the range of the design"))
}

/// The flags (`S`, `M`) and the angle of a rotation as the file writes it.
fn split_rot(rot: &str) -> (String, f64) {
    let rest = rot.trim_start_matches(['S', 'M']);
    let flags = &rot[..rot.len() - rest.len()];
    let angle = rest
        .strip_prefix('R')
        .and_then(|d| d.parse::<f64>().ok())
        .unwrap_or(0.0);
    (flags.to_owned(), angle)
}

fn join_rot(flags: &str, angle: f64) -> String {
    let angle = angle.rem_euclid(360.0);
    if flags.is_empty() && angle == 0.0 {
        String::new()
    } else {
        format!("{flags}R{angle}")
    }
}

/// Turns a point by `quarters` quarter turns counter-clockwise about `(cx, cy)`.
fn turn(x: &mut i64, y: &mut i64, quarters: u8, cx: i64, cy: i64) -> Result<(), LibError> {
    let (mut dx, mut dy) = (
        i128::from(*x) - i128::from(cx),
        i128::from(*y) - i128::from(cy),
    );
    for _ in 0..quarters {
        (dx, dy) = (-dy, dx);
    }
    *x = checked(i128::from(cx) + dx)?;
    *y = checked(i128::from(cy) + dy)?;
    Ok(())
}

fn turned_rot(rot: &str, quarters: u8) -> Result<String, LibError> {
    let (flags, angle) = split_rot(rot);
    if flags.contains('M') {
        return Err(refuse("a mirrored item is not turned"));
    }
    Ok(join_rot(&flags, angle + 90.0 * f64::from(quarters)))
}

/// Turns an item by `quarters` quarter turns counter-clockwise (taken modulo four) about
/// `(cx, cy)`.
pub fn rotate_item(item: &mut Item, quarters: i32, cx: i64, cy: i64) -> Result<(), LibError> {
    let q = u8::try_from(quarters.rem_euclid(4)).unwrap_or(0);
    match item {
        Item::Pad(p) => {
            turn(&mut p.x, &mut p.y, q, cx, cy)?;
            p.rot = turned_rot(&p.rot, q)?;
        }
        Item::Smd(p) => {
            turn(&mut p.x, &mut p.y, q, cx, cy)?;
            p.rot = turned_rot(&p.rot, q)?;
        }
        Item::Pin(p) => {
            turn(&mut p.x, &mut p.y, q, cx, cy)?;
            p.rot = turned_rot(&p.rot, q)?;
        }
        Item::Text(p) => {
            turn(&mut p.x, &mut p.y, q, cx, cy)?;
            p.rot = turned_rot(&p.rot, q)?;
        }
        Item::Hole(p) => turn(&mut p.x, &mut p.y, q, cx, cy)?,
        Item::Circle(p) => turn(&mut p.x, &mut p.y, q, cx, cy)?,
        Item::Wire(p) => {
            turn(&mut p.x1, &mut p.y1, q, cx, cy)?;
            turn(&mut p.x2, &mut p.y2, q, cx, cy)?;
        }
        Item::Rect(p) => {
            // A rectangle with an angle of its own turns about its centre; one without is
            // turned by its corners and stays upright.
            if split_rot(&p.rot).1 != 0.0 {
                return Err(refuse("a rectangle with its own angle is not turned"));
            }
            turn(&mut p.x1, &mut p.y1, q, cx, cy)?;
            turn(&mut p.x2, &mut p.y2, q, cx, cy)?;
            if p.x1 > p.x2 {
                std::mem::swap(&mut p.x1, &mut p.x2);
            }
            if p.y1 > p.y2 {
                std::mem::swap(&mut p.y1, &mut p.y2);
            }
        }
        Item::Other(_) => return Err(refuse("an item of another kind cannot be turned")),
    }
    Ok(())
}

/// Mirrors an item in the vertical line `x = at` or the horizontal line `y = at`. A text keeps its
/// angle and only its place is mirrored, so it stays readable.
pub fn mirror_item(item: &mut Item, axis: MirrorAxis, at: i64) -> Result<(), LibError> {
    let flip = |v: &mut i64| -> Result<(), LibError> {
        *v = checked(2 * i128::from(at) - i128::from(*v))?;
        Ok(())
    };
    let vertical = axis == MirrorAxis::Vertical;
    let point = |x: &mut i64, y: &mut i64| flip(if vertical { x } else { y });
    let angle_after = |rot: &str| {
        let (flags, angle) = split_rot(rot);
        let next = if vertical { 180.0 - angle } else { -angle };
        join_rot(&flags, next)
    };
    match item {
        Item::Pad(p) => {
            point(&mut p.x, &mut p.y)?;
            p.rot = angle_after(&p.rot);
        }
        Item::Smd(p) => {
            point(&mut p.x, &mut p.y)?;
            p.rot = angle_after(&p.rot);
        }
        Item::Pin(p) => {
            point(&mut p.x, &mut p.y)?;
            p.rot = angle_after(&p.rot);
        }
        Item::Text(p) => point(&mut p.x, &mut p.y)?,
        Item::Hole(p) => point(&mut p.x, &mut p.y)?,
        Item::Circle(p) => point(&mut p.x, &mut p.y)?,
        Item::Wire(p) => {
            point(&mut p.x1, &mut p.y1)?;
            point(&mut p.x2, &mut p.y2)?;
            p.curve = -p.curve;
        }
        Item::Rect(p) => {
            if split_rot(&p.rot).1 != 0.0 {
                return Err(refuse("a rectangle with its own angle is not mirrored"));
            }
            point(&mut p.x1, &mut p.y1)?;
            point(&mut p.x2, &mut p.y2)?;
            if p.x1 > p.x2 {
                std::mem::swap(&mut p.x1, &mut p.x2);
            }
            if p.y1 > p.y2 {
                std::mem::swap(&mut p.y1, &mut p.y2);
            }
        }
        Item::Other(_) => return Err(refuse("an item of another kind cannot be mirrored")),
    }
    Ok(())
}
