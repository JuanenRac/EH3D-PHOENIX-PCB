// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/transform.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The aperture transforms of a Gerber file (`LM`, `LR`, `LS`): mirroring, then rotation, then
//! scaling, about the origin of the aperture, applied to points and to apertures.

use std::f64::consts::PI;

use crate::model::{Aperture, ApertureShape, MacroShape, P};

/// A whole turn in micro-degrees.
const TURN: i64 = 360_000_000;

/// The mirroring, rotation and scaling in force.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Transform {
    /// True when the x coordinates change sign.
    pub mirror_x: bool,
    /// True when the y coordinates change sign.
    pub mirror_y: bool,
    /// Counter-clockwise, in micro-degrees, from 0 to a whole turn.
    pub rotation: i64,
    /// Greater than 0.
    pub scale: f64,
}

impl Transform {
    pub const IDENTITY: Transform = Transform {
        mirror_x: false,
        mirror_y: false,
        rotation: 0,
        scale: 1.0,
    };

    pub fn is_identity(&self) -> bool {
        *self == Transform::IDENTITY
    }

    /// True when the transform turns clockwise arcs into counter-clockwise ones.
    pub fn flips(&self) -> bool {
        self.mirror_x != self.mirror_y
    }

    /// The same transform as a key that can be ordered.
    pub fn key(&self) -> (bool, bool, i64, u64) {
        (
            self.mirror_x,
            self.mirror_y,
            self.rotation,
            self.scale.to_bits(),
        )
    }

    /// A length scaled.
    pub fn length(&self, value: i64) -> i64 {
        if self.scale == 1.0 {
            value
        } else {
            (value as f64 * self.scale).round() as i64
        }
    }

    fn mirrored(&self, p: P) -> P {
        P {
            x: if self.mirror_x { -p.x } else { p.x },
            y: if self.mirror_y { -p.y } else { p.y },
        }
    }

    /// A point relative to the origin of the aperture, transformed. Quarter turns are exact.
    pub fn point(&self, p: P) -> P {
        let m = self.mirrored(p);
        let r = match self.rotation {
            0 => m,
            90_000_000 => P { x: -m.y, y: m.x },
            180_000_000 => P { x: -m.x, y: -m.y },
            270_000_000 => P { x: m.y, y: -m.x },
            udeg => {
                let (sin, cos) = (udeg as f64 * 1.0e-6 * PI / 180.0).sin_cos();
                P {
                    x: (m.x as f64 * cos - m.y as f64 * sin).round() as i64,
                    y: (m.x as f64 * sin + m.y as f64 * cos).round() as i64,
                }
            }
        };
        P {
            x: self.length(r.x),
            y: self.length(r.y),
        }
    }

    /// The aperture as it is flashed under this transform. A hole stays round; a rectangle or an
    /// obround turned by other than a quarter turn becomes a macro shape.
    pub fn aperture(&self, aperture: &Aperture) -> Aperture {
        let shape = match &aperture.shape {
            ApertureShape::Circle { diameter } => ApertureShape::Circle {
                diameter: self.length(*diameter),
            },
            ApertureShape::Rect { width, height } => {
                self.sides(self.length(*width), self.length(*height), false)
            }
            ApertureShape::Obround { width, height } => {
                self.sides(self.length(*width), self.length(*height), true)
            }
            ApertureShape::Polygon {
                diameter,
                vertices,
                rotation,
            } => {
                let mirrored = match (self.mirror_x, self.mirror_y) {
                    (true, false) => 180_000_000 - rotation,
                    (false, true) => -rotation,
                    (true, true) => rotation + 180_000_000,
                    (false, false) => *rotation,
                };
                ApertureShape::Polygon {
                    diameter: self.length(*diameter),
                    vertices: *vertices,
                    rotation: (mirrored + self.rotation).rem_euclid(TURN),
                }
            }
            ApertureShape::Macro { name, shapes } => ApertureShape::Macro {
                name: name.clone(),
                shapes: shapes.iter().map(|s| self.primitive(s)).collect(),
            },
        };
        Aperture {
            shape,
            hole: aperture.hole.map(|h| self.length(h)),
        }
    }

    /// A rectangle (or an obround when `round`) of already scaled sides, turned. Both are symmetric,
    /// so mirroring does not change them.
    fn sides(&self, width: i64, height: i64, round: bool) -> ApertureShape {
        let quarter = self.rotation % 180_000_000;
        if quarter == 0 || quarter == 90_000_000 {
            let (width, height) = if quarter == 0 {
                (width, height)
            } else {
                (height, width)
            };
            return if round {
                ApertureShape::Obround { width, height }
            } else {
                ApertureShape::Rect { width, height }
            };
        }
        let rotation = self.rotation;
        let bar = |width: i64, height: i64| MacroShape::CenterLine {
            exposure: true,
            width,
            height,
            centre: P { x: 0, y: 0 },
            rotation,
        };
        let shapes = if round {
            let diameter = width.min(height);
            let half = (width.max(height) - diameter) / 2;
            let end = |sign: i64| MacroShape::Circle {
                exposure: true,
                diameter,
                centre: if width >= height {
                    P {
                        x: sign * half,
                        y: 0,
                    }
                } else {
                    P {
                        x: 0,
                        y: sign * half,
                    }
                },
                rotation,
            };
            let middle = if width >= height {
                bar(width - diameter, height)
            } else {
                bar(width, height - diameter)
            };
            vec![middle, end(-1), end(1)]
        } else {
            vec![bar(width, height)]
        };
        ApertureShape::Macro {
            name: "rotated".to_owned(),
            shapes,
        }
    }

    /// A primitive of a macro under this transform. The primitive keeps its own rotation about the
    /// origin, which a single mirroring reverses.
    fn primitive(&self, shape: &MacroShape) -> MacroShape {
        let local = |p: P| {
            let m = self.mirrored(p);
            P {
                x: self.length(m.x),
                y: self.length(m.y),
            }
        };
        let turn = |own: i64| {
            let own = if self.flips() { -own } else { own };
            (self.rotation + own).rem_euclid(TURN)
        };
        match shape {
            MacroShape::Circle {
                exposure,
                diameter,
                centre,
                rotation,
            } => MacroShape::Circle {
                exposure: *exposure,
                diameter: self.length(*diameter),
                centre: local(*centre),
                rotation: turn(*rotation),
            },
            MacroShape::VectorLine {
                exposure,
                width,
                start,
                end,
                rotation,
            } => MacroShape::VectorLine {
                exposure: *exposure,
                width: self.length(*width),
                start: local(*start),
                end: local(*end),
                rotation: turn(*rotation),
            },
            MacroShape::CenterLine {
                exposure,
                width,
                height,
                centre,
                rotation,
            } => MacroShape::CenterLine {
                exposure: *exposure,
                width: self.length(*width),
                height: self.length(*height),
                centre: local(*centre),
                rotation: turn(*rotation),
            },
            MacroShape::Outline {
                exposure,
                points,
                rotation,
            } => MacroShape::Outline {
                exposure: *exposure,
                points: points.iter().map(|p| local(*p)).collect(),
                rotation: turn(*rotation),
            },
            MacroShape::Polygon {
                exposure,
                vertices,
                centre,
                diameter,
                rotation,
            } => {
                // a regular polygon with an odd number of corners, mirrored in x, no longer starts
                // at its own x axis: it is written as an outline
                if self.mirror_x && vertices % 2 == 1 {
                    let radius = *diameter as f64 / 2.0;
                    let points = (0..=*vertices)
                        .map(|k| {
                            let angle = 2.0 * PI * f64::from(k % vertices) / f64::from(*vertices);
                            local(P {
                                x: centre.x + (radius * angle.cos()).round() as i64,
                                y: centre.y + (radius * angle.sin()).round() as i64,
                            })
                        })
                        .collect();
                    MacroShape::Outline {
                        exposure: *exposure,
                        points,
                        rotation: turn(*rotation),
                    }
                } else {
                    // with an even number the mirrored polygon is the same; mirrored in y only, too
                    MacroShape::Polygon {
                        exposure: *exposure,
                        vertices: *vertices,
                        centre: local(*centre),
                        diameter: self.length(*diameter),
                        rotation: turn(*rotation),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(rotation: i64) -> Transform {
        Transform {
            rotation,
            ..Transform::IDENTITY
        }
    }

    #[test]
    fn points_are_mirrored_then_turned_then_scaled() {
        let t = Transform {
            mirror_x: true,
            mirror_y: false,
            rotation: 90_000_000,
            scale: 2.0,
        };
        assert_eq!(t.point(P { x: 10, y: 3 }), P { x: -6, y: -20 });
        assert_eq!(
            turned(45_000_000).point(P { x: 1_000_000, y: 0 }),
            P {
                x: 707_107,
                y: 707_107
            }
        );
    }

    #[test]
    fn rectangles_swap_their_sides_or_become_shapes() {
        let rect = Aperture {
            shape: ApertureShape::Rect {
                width: 400,
                height: 200,
            },
            hole: Some(10),
        };
        assert_eq!(
            turned(90_000_000).aperture(&rect).shape,
            ApertureShape::Rect {
                width: 200,
                height: 400
            }
        );
        let ApertureShape::Macro { shapes, .. } = turned(30_000_000).aperture(&rect).shape else {
            panic!("a turned rectangle is a shape");
        };
        assert_eq!(shapes.len(), 1);
        let obround = Aperture {
            shape: ApertureShape::Obround {
                width: 400,
                height: 200,
            },
            hole: None,
        };
        let ApertureShape::Macro { shapes, .. } = turned(30_000_000).aperture(&obround).shape
        else {
            panic!("a turned obround is shapes");
        };
        assert_eq!(shapes.len(), 3);
    }

    #[test]
    fn mirroring_turns_polygons_and_macro_primitives() {
        let mirror = Transform {
            mirror_x: true,
            ..Transform::IDENTITY
        };
        let triangle = Aperture {
            shape: ApertureShape::Polygon {
                diameter: 100,
                vertices: 3,
                rotation: 0,
            },
            hole: None,
        };
        assert_eq!(
            mirror.aperture(&triangle).shape,
            ApertureShape::Polygon {
                diameter: 100,
                vertices: 3,
                rotation: 180_000_000
            }
        );
        let primitive = MacroShape::Polygon {
            exposure: true,
            vertices: 3,
            centre: P { x: 100, y: 0 },
            diameter: 20,
            rotation: 30_000_000,
        };
        let MacroShape::Outline {
            points, rotation, ..
        } = mirror.primitive(&primitive)
        else {
            panic!("an odd polygon mirrored in x is an outline");
        };
        assert_eq!(points.len(), 4);
        assert_eq!(points[0], P { x: -110, y: 0 });
        assert_eq!(rotation, 330_000_000);
    }
}
