// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/src/shapes.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The shapes of the pads of an IPC-2581 file: the standard primitives of the dictionary and the
//! ones written in place. Sizes are whole nanometres; a shape that lacks a size, or has one that
//! is not above zero, is kept as [`PrimShape::Other`] so that nothing is made up.

use crate::pull::Node;
use crate::units::{to_nm, Unit};

/// A standard primitive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrimShape {
    /// `Circle`.
    Circle {
        /// The diameter.
        diameter_nm: i64,
    },
    /// `RectCenter`.
    Rect {
        /// The width.
        width_nm: i64,
        /// The height.
        height_nm: i64,
    },
    /// `RectRound`.
    RoundRect {
        /// The width.
        width_nm: i64,
        /// The height.
        height_nm: i64,
        /// The radius of the corners.
        radius_nm: i64,
    },
    /// `Contour` with straight sides only.
    Polygon {
        /// The corners about the position of the pad.
        points_nm: Vec<(i64, i64)>,
    },
    /// `Oval`.
    Oval {
        /// The width.
        width_nm: i64,
        /// The height.
        height_nm: i64,
    },
    /// `Donut`.
    Donut {
        /// The outer diameter.
        outer_nm: i64,
        /// The inner diameter.
        inner_nm: i64,
    },
    /// `Thermal`: a thermal relief.
    Thermal {
        /// The outer diameter.
        outer_nm: i64,
        /// The inner diameter.
        inner_nm: i64,
        /// The number of spokes.
        spokes: u32,
        /// The width of the spokes, zero when the file does not say.
        spoke_width_nm: i64,
        /// Whether the shape is round.
        round: bool,
    },
    /// Any other primitive (or one without its sizes), by its element name.
    Other(String),
}

/// The shape that a pad, a pin or a padstack gives: a name of the dictionary or a primitive
/// written in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapeRef {
    /// `StandardPrimitiveRef id=...`.
    Named(String),
    /// A primitive written in place.
    Inline(PrimShape),
}

/// The names of the standard primitives of the schema.
const PRIMITIVES: [&str; 16] = [
    "Butterfly",
    "Circle",
    "Contour",
    "Diamond",
    "Donut",
    "Ellipse",
    "Hexagon",
    "Moire",
    "Octagon",
    "Oval",
    "RectCenter",
    "RectCham",
    "RectCorner",
    "RectRound",
    "Thermal",
    "Triangle",
];

/// Whether an element is a standard primitive.
pub fn is_primitive(name: &str) -> bool {
    PRIMITIVES.contains(&name)
}

/// The primitive that an element is, with the lengths in `unit`.
pub fn primitive(node: &Node<'_>, unit: Unit) -> PrimShape {
    let size = |key: &str| {
        node.attr(key)
            .and_then(|v| to_nm(v, unit))
            .filter(|v| *v > 0)
    };
    let other = || PrimShape::Other(node.name().to_owned());
    match node.name() {
        "Circle" => {
            size("diameter").map_or_else(other, |diameter_nm| PrimShape::Circle { diameter_nm })
        }
        "RectCenter" | "Oval" | "RectRound" => {
            let (Some(width_nm), Some(height_nm)) = (size("width"), size("height")) else {
                return other();
            };
            match node.name() {
                "Oval" => PrimShape::Oval {
                    width_nm,
                    height_nm,
                },
                "RectRound" => match size("radius") {
                    Some(radius_nm) => PrimShape::RoundRect {
                        width_nm,
                        height_nm,
                        radius_nm,
                    },
                    None => PrimShape::Rect {
                        width_nm,
                        height_nm,
                    },
                },
                _ => PrimShape::Rect {
                    width_nm,
                    height_nm,
                },
            }
        }
        "Contour" => {
            contour(node, unit).map_or_else(other, |points_nm| PrimShape::Polygon { points_nm })
        }
        "Donut" => match size("outerDiameter") {
            Some(outer_nm) => PrimShape::Donut {
                outer_nm,
                inner_nm: size("innerDiameter").unwrap_or(0),
            },
            None => other(),
        },
        "Thermal" => match size("outerDiameter") {
            Some(outer_nm) => PrimShape::Thermal {
                outer_nm,
                inner_nm: size("innerDiameter").unwrap_or(0),
                spokes: node
                    .attr("spokeCount")
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(4),
                spoke_width_nm: size("spokeWidth").unwrap_or(0),
                round: node
                    .attr("shape")
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case("ROUND")),
            },
            None => other(),
        },
        _ => other(),
    }
}

/// The corners of a `Contour` with no curve and no cutout; `None` for any other.
fn contour(node: &Node<'_>, unit: Unit) -> Option<Vec<(i64, i64)>> {
    let mut children = node.children.iter();
    let polygon = children.next().filter(|c| c.name() == "Polygon")?;
    if children.next().is_some() {
        return None;
    }
    let mut points = Vec::new();
    for step in &polygon.children {
        if !matches!(step.name(), "PolyBegin" | "PolyStepSegment") {
            return None;
        }
        let at = |key: &str| step.attr(key).and_then(|v| to_nm(v, unit));
        points.push((at("x")?, at("y")?));
    }
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    (points.len() >= 3).then_some(points)
}

/// The shape that an element gives with one of its children: a `StandardPrimitiveRef` or a
/// primitive written in place.
pub fn shape_of(node: &Node<'_>, unit: Unit) -> Option<ShapeRef> {
    node.children.iter().find_map(|child| {
        if child.name() == "StandardPrimitiveRef" {
            child.attr("id").map(|id| ShapeRef::Named(id.to_owned()))
        } else if is_primitive(child.name()) {
            Some(ShapeRef::Inline(primitive(child, unit)))
        } else {
            None
        }
    })
}
