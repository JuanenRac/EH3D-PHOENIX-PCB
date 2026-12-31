// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/src/silk_text.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The silkscreen of an EAGLE board that is not a plain wire: the texts of the board, and (with
//! `package_silk`) the wires and texts of the packages with the names and values of the parts.

use std::collections::BTreeMap;

use eh3d_phoenix_board::{placed_point, text_origin, Board, HAlign, Id, Segment, SilkItem, VAlign};
use eh3d_phoenix_eagle::xml::Element;
use eh3d_phoenix_model::{Nm, Point, Udeg};

use crate::parse_udeg;
use crate::reader::{nm, point, rotation};

/// The stroke of a text as a share of its size, in percent, when the file gives none.
const DEFAULT_RATIO: i64 = 8;

fn alignment(word: &str) -> (HAlign, VAlign) {
    let h = if word.ends_with("left") {
        HAlign::Left
    } else if word.ends_with("right") {
        HAlign::Right
    } else {
        HAlign::Center
    };
    let v = if word.starts_with("bottom") {
        VAlign::Bottom
    } else if word.starts_with("top") {
        VAlign::Top
    } else {
        VAlign::Center
    };
    (h, v)
}

/// Where a text is anchored and how it is turned.
struct Placing {
    anchor: Point,
    angle: i64,
    mirrored: bool,
}

/// The items of the lines of a text written by `style` (its size, ratio, alignment and whether it
/// spins) and placed as `placing` says. A text that EAGLE would show upside down is turned half a
/// round and its alignment exchanged, as EAGLE does for one without `S` in its rotation. Nothing
/// when the size is missing or a value does not fit.
fn lines(style: &Element, content: &str, placing: &Placing, layer: Id) -> Vec<SilkItem> {
    let Some(height) = nm(style, "size").filter(|h| h.get() > 0) else {
        return Vec::new();
    };
    let ratio = style
        .attr("ratio")
        .and_then(|r| r.trim().parse::<i64>().ok())
        .filter(|r| (1..=100).contains(r))
        .unwrap_or(DEFAULT_RATIO);
    let Ok(stroke) = Nm::new((height.get().saturating_mul(ratio) / 100).max(1)) else {
        return Vec::new();
    };
    let (mut h, mut v) = alignment(style.attr("align").unwrap_or("bottom-left"));
    let spins = style.attr("rot").is_some_and(|r| r.trim().starts_with('S'));
    // which side up a text reads is judged by the angle as EAGLE writes it
    let sign = if placing.mirrored { -1 } else { 1 };
    let mut angle = (sign * placing.angle).rem_euclid(360_000_000);
    if !spins && angle > 90_000_000 && angle <= 270_000_000 {
        angle = (angle + 180_000_000) % 360_000_000;
        h = match h {
            HAlign::Left => HAlign::Right,
            HAlign::Right => HAlign::Left,
            HAlign::Center => HAlign::Center,
        };
        v = match v {
            VAlign::Bottom => VAlign::Top,
            VAlign::Top => VAlign::Bottom,
            VAlign::Center => VAlign::Center,
        };
    }
    let Ok(turn) = Udeg::new((sign * angle).rem_euclid(360_000_000)) else {
        return Vec::new();
    };
    let rows: Vec<&str> = content.trim_matches(['\r', '\n']).split('\n').collect();
    // the distance of the lines is half the size unless the text says another
    let distance = style
        .attr("distance")
        .and_then(|d| d.trim().parse::<i64>().ok())
        .filter(|d| (0..=1000).contains(d))
        .unwrap_or(50);
    let pitch = height.get().saturating_mul(100 + distance) / 100;
    let last = rows.len().saturating_sub(1) as i64;
    rows.iter()
        .zip(0i64..)
        .filter_map(|(row, i)| {
            let row = row.trim_end_matches('\r');
            if row.is_empty() {
                return None;
            }
            let up = match v {
                VAlign::Bottom => (last - i).saturating_mul(pitch),
                VAlign::Top => i.saturating_mul(pitch).saturating_neg(),
                VAlign::Center => (last - 2 * i).saturating_mul(pitch) / 2,
            };
            let shift = Point {
                x_nm: Nm::ZERO,
                y_nm: Nm::new(up).ok()?,
            };
            let anchor = placed_point(placing.anchor, shift, turn, false)?;
            let at = text_origin(anchor, row, height, turn, placing.mirrored, h, v)?;
            Some(SilkItem::Text {
                layer,
                at,
                text: row.to_owned(),
                height,
                stroke,
                rotation: turn,
                mirrored: placing.mirrored,
            })
        })
        .collect()
}

/// The items of a text of the plain drawing of the board.
pub(crate) fn items(element: &Element, content: &str, layer: Id) -> Vec<SilkItem> {
    let Some(anchor) = point(element, "x", "y") else {
        return Vec::new();
    };
    let (turn, mirrored) = rotation(element);
    let placing = Placing {
        anchor,
        angle: turn.get(),
        mirrored,
    };
    lines(element, content, &placing, layer)
}

fn layer_number(element: &Element) -> Option<u32> {
    element.attr("layer")?.trim().parse().ok()
}

/// The silkscreen layer that a drawing on `number` of a part goes to: the placement and name
/// layers (21, 22, 25, 26), exchanged between the sides for a mirrored part.
fn target(number: u32, mirrored: bool, layer_ids: &BTreeMap<u32, Id>) -> Option<Id> {
    let bottom = match number {
        21 | 25 => false,
        22 | 26 => true,
        _ => return None,
    };
    layer_ids
        .get(&if bottom != mirrored { 22 } else { 21 })
        .copied()
}

/// The wire of a package placed with its part, as a stroke.
fn stroke_of(wire: &Element, at: Point, turn: Udeg, mirrored: bool, layer: Id) -> Option<SilkItem> {
    let place = |p: Point| placed_point(at, p, turn, mirrored);
    let start = place(point(wire, "x1", "y1")?)?;
    let end = place(point(wire, "x2", "y2")?)?;
    let width = nm(wire, "width").filter(|w| w.get() > 0)?;
    let curve = wire
        .attr("curve")
        .and_then(parse_udeg)
        .filter(|c| c.get() != 0);
    let segment = match curve {
        Some(sweep) => {
            let sweep = if mirrored {
                Udeg::new(-sweep.get()).ok()?
            } else {
                sweep
            };
            Segment::Arc { start, end, sweep }
        }
        None => Segment::Line { start, end },
    };
    Some(SilkItem::Stroke {
        layer,
        width,
        path: vec![segment],
    })
}

/// Adds the silkscreen of the packages of the placed parts to the board. A part that is
/// `smashed` has its name and value where its `attribute` elements put them.
pub(crate) fn of_parts(
    board_element: &Element,
    layer_ids: &BTreeMap<u32, Id>,
    library_key: &dyn Fn(&str, Option<&str>) -> String,
    board: &mut Board,
    new_id: &mut dyn FnMut() -> Id,
) {
    let mut packages: BTreeMap<(String, &str), &Element> = BTreeMap::new();
    if let Some(libraries) = board_element.child("libraries") {
        for library in libraries.children_named("library") {
            let name = library_key(library.attr("name").unwrap_or(""), library.attr("urn"));
            let Some(list) = library.child("packages") else {
                continue;
            };
            for package in list.children_named("package") {
                let key = (name.clone(), package.attr("name").unwrap_or(""));
                packages.entry(key).or_insert(package);
            }
        }
    }
    let Some(elements) = board_element.child("elements") else {
        return;
    };
    for e in elements.children_named("element") {
        let key = (
            library_key(
                e.attr("library").unwrap_or(crate::writer::LIBRARY),
                e.attr("library_urn"),
            ),
            e.attr("package").unwrap_or(""),
        );
        let (Some(package), Some(at)) = (packages.get(&key), point(e, "x", "y")) else {
            continue;
        };
        let (turn, mirrored) = rotation(e);
        let name = e.attr("name").unwrap_or("");
        let value = e.attr("value").unwrap_or("");
        let smashed = e.attr("smashed") == Some("yes");
        let mut made: Vec<SilkItem> = Vec::new();
        for item in &package.children {
            let Some(layer) = layer_number(item).and_then(|n| target(n, mirrored, layer_ids))
            else {
                continue;
            };
            match item.name.as_str() {
                // only the placement layers hold the drawing of the body
                "wire" if matches!(layer_number(item), Some(21 | 22)) => {
                    made.extend(stroke_of(item, at, turn, mirrored, layer));
                }
                "text" => {
                    let written = item.text.trim();
                    let content = match written {
                        ">NAME" | ">VALUE" if smashed => continue,
                        ">NAME" => name,
                        ">VALUE" => value,
                        other => other,
                    };
                    let (own, own_mirrored) = rotation(item);
                    let Some(anchor) =
                        point(item, "x", "y").and_then(|p| placed_point(at, p, turn, mirrored))
                    else {
                        continue;
                    };
                    let placing = Placing {
                        anchor,
                        angle: if mirrored {
                            turn.get() - own.get()
                        } else {
                            turn.get() + own.get()
                        },
                        mirrored: mirrored != own_mirrored,
                    };
                    made.extend(lines(item, content, &placing, layer));
                }
                _ => {}
            }
        }
        if smashed {
            for attribute in e.children_named("attribute") {
                let content = match attribute.attr("name") {
                    Some("NAME") => name,
                    Some("VALUE") => value,
                    _ => continue,
                };
                if attribute.attr("display") == Some("off") {
                    continue;
                }
                // the attribute lies on the board: its layer says the side
                let layer = layer_number(attribute).and_then(|n| target(n, false, layer_ids));
                if let Some(layer) = layer {
                    made.extend(items(attribute, content, layer));
                }
            }
        }
        for item in made {
            board.silkscreen.insert(new_id(), item);
        }
    }
}
