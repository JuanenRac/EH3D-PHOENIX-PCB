// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/gpu_scene.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The drawing of the scene for the canvas on the graphics card (feature `wgpu`): the same primitives that
//! the painter draws, as the lines, discs, rings and triangles of [`eh3d_gpucanvas`], in millimetres. It is made
//! again only when what it shows changes ([`Key`]); a pan or a zoom does not make it again. Nothing here needs a
//! window.
//!
//! The texts are not part of it: the window writes them over the drawing.

use std::hash::{DefaultHasher, Hash, Hasher};

use eh3d_gpucanvas::Canvas;

use crate::prim::{arc_points, triangulate, Shape, P};
use crate::viewer::Viewer;

/// The pixels of a millimetre at which the arcs are still round: they are cut into lines once, not at
/// every zoom.
const ARC_SCALE: f64 = 100.0;

/// One connection still to be routed: its ends and its net.
pub type Rat = (P, P, u32);

/// Everything that changes what the drawing holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    revision: u64,
    highlight: Option<u32>,
    selected: Option<u32>,
    layers: Vec<([u8; 4], bool)>,
    highlight_colour: [u8; 4],
    ratsnest_colour: [u8; 4],
    ratsnest_width: u64,
    rats: u64,
}

impl Key {
    /// The key of what a viewer shows, with these connections to be routed (none when they are hidden).
    pub fn of(viewer: &Viewer, rats: &[Rat]) -> Key {
        let mut hasher = DefaultHasher::new();
        for (a, b, net) in rats {
            for v in [a.x, a.y, b.x, b.y] {
                v.to_bits().hash(&mut hasher);
            }
            net.hash(&mut hasher);
        }
        Key {
            revision: viewer.revision(),
            highlight: viewer.highlight,
            selected: viewer.selected,
            layers: viewer
                .scene
                .layers
                .iter()
                .map(|l| (l.colour, l.visible))
                .collect(),
            highlight_colour: viewer.settings.colour("highlight"),
            ratsnest_colour: viewer.settings.colour("ratsnest"),
            ratsnest_width: viewer.settings.ratsnest_width_px.to_bits(),
            rats: hasher.finish(),
        }
    }
}

/// The drawing of the visible layers and the indices of the texts among their primitives.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GpuScene {
    /// What goes to the card.
    pub canvas: Canvas,
    /// The primitives that are texts, to be written by the window.
    pub texts: Vec<u32>,
}

fn xy(p: P) -> [f64; 2] {
    [p.x, p.y]
}

/// Makes the drawing: the layers in their order, then the connections to be routed.
pub fn build(viewer: &Viewer, rats: &[Rat]) -> GpuScene {
    let settings = &viewer.settings;
    let highlight = settings.colour("highlight");
    let scene = &viewer.scene;
    let centre = if scene.bounds.is_empty() {
        P::default()
    } else {
        scene.bounds.centre()
    };
    let mut canvas = Canvas::new(xy(centre));
    let mut texts = Vec::new();
    // the order of drawing is the order of the layers, and inside a layer the order of the primitives
    let mut order: Vec<u32> = (0..scene.prims.len() as u32)
        .filter(|i| scene.layers[scene.prims[*i as usize].layer as usize].visible)
        .collect();
    order.sort_by_key(|i| scene.prims[*i as usize].layer);
    for index in order {
        let prim = &scene.prims[index as usize];
        let layer = &scene.layers[prim.layer as usize];
        let marked = (prim.net.is_some() && prim.net == viewer.highlight)
            || viewer.selected == Some(prim.item);
        let colour = if marked { highlight } else { layer.colour };
        let min_width = if marked { 2.0 } else { 1.0 };
        match &prim.shape {
            Shape::Line { a, b } => canvas.line(xy(*a), xy(*b), prim.width, min_width, colour),
            Shape::Circle { centre, radius } => {
                if prim.filled {
                    canvas.disc(xy(*centre), *radius, 0.6, colour);
                } else {
                    canvas.ring(xy(*centre), *radius, prim.width, min_width, colour);
                }
            }
            Shape::Arc {
                centre,
                radius,
                start,
                sweep,
            } => {
                let points: Vec<[f64; 2]> = arc_points(
                    *centre,
                    *radius,
                    *start,
                    *sweep,
                    settings.arc_max_error_px / ARC_SCALE,
                    settings.arc_min_segments,
                    settings.arc_max_segments,
                )
                .into_iter()
                .map(xy)
                .collect();
                canvas.polyline(&points, false, prim.width, min_width, colour);
            }
            Shape::Polygon { points } => {
                let triangles = if prim.filled && points.len() <= settings.max_fill_points {
                    triangulate(points)
                } else {
                    Vec::new()
                };
                if triangles.is_empty() {
                    let line: Vec<[f64; 2]> = points.iter().map(|p| xy(*p)).collect();
                    canvas.polyline(&line, true, prim.width, min_width, colour);
                } else {
                    for t in triangles {
                        let [a, b, c] = t.map(|i| xy(points[i as usize]));
                        canvas.triangle(a, b, c, colour);
                    }
                }
            }
            Shape::Text { .. } => texts.push(index),
        }
    }
    let thin = settings.colour("ratsnest");
    let width = settings.ratsnest_width_px as f32;
    for (a, b, net) in rats {
        let (colour, w) = if viewer.highlight == Some(*net) {
            (highlight, width * 2.0)
        } else {
            (thin, width)
        };
        canvas.line(xy(*a), xy(*b), 0.0, w, colour);
    }
    GpuScene { canvas, texts }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;
    use crate::scene::Scene;
    use crate::settings::ViewerSettings;

    fn viewer() -> Viewer {
        let settings = ViewerSettings::default();
        let scene = Scene::from_board(&sample::board(), &settings).unwrap();
        Viewer::new(scene, settings)
    }

    #[test]
    fn a_pan_or_a_zoom_keeps_the_key_and_what_changes_the_drawing_changes_it() {
        let mut v = viewer();
        let before = Key::of(&v, &[]);
        v.view.pan_px(10.0, 5.0);
        v.view.scale *= 2.0;
        assert_eq!(Key::of(&v, &[]), before);
        v.highlight = Some(0);
        assert_ne!(Key::of(&v, &[]), before);
        v.highlight = None;
        v.scene.layers[0].visible = false;
        assert_ne!(Key::of(&v, &[]), before);
        v.scene.layers[0].visible = true;
        assert_ne!(
            Key::of(&v, &[(P::new(0.0, 0.0), P::new(1.0, 1.0), 0)]),
            before
        );
        let scene = Scene::from_board(&sample::board(), &v.settings).unwrap();
        v.replace_scene(scene);
        assert_ne!(Key::of(&v, &[]), before);
        assert_ne!(viewer().revision(), viewer().revision());
    }

    #[test]
    fn the_drawing_holds_the_visible_layers_and_keeps_the_texts_apart() {
        let mut v = viewer();
        let all = build(&v, &[]);
        let texts = v
            .scene
            .prims
            .iter()
            .filter(|p| matches!(p.shape, Shape::Text { .. }))
            .count();
        assert_eq!(all.texts.len(), texts);
        assert!(all.canvas.len() >= v.scene.prims.len() - texts);
        let with_rat = build(&v, &[(P::new(0.0, 0.0), P::new(1.0, 1.0), 0)]);
        assert_eq!(with_rat.canvas.len(), all.canvas.len() + 1);
        for layer in &mut v.scene.layers {
            layer.visible = false;
        }
        let none = build(&v, &[]);
        assert!(none.canvas.is_empty() && none.texts.is_empty());
    }

    /// Needs a graphics adapter: without one it says so and ends, and `EH3D_GPU_REQUIRED=1` (the CI) makes that a failure.
    #[test]
    fn the_sample_board_is_drawn_off_screen_in_the_colours_of_its_layers() {
        let mut card = match eh3d_gpucanvas::offscreen::Offscreen::new() {
            Ok(card) => card,
            Err(reason) => {
                assert!(
                    std::env::var("EH3D_GPU_REQUIRED").as_deref() != Ok("1"),
                    "no graphics adapter: {reason}"
                );
                return;
            }
        };
        let mut v = viewer();
        v.resize(800.0, 600.0);
        v.fit();
        assert_eq!(card.upload(&build(&v, &[]).canvas), 0);
        let background = v.settings.colour("background");
        let picture = card
            .render(
                &eh3d_gpucanvas::View {
                    centre: [v.view.centre.x, v.view.centre.y],
                    scale: v.view.scale,
                    size: [800.0, 600.0],
                    pixels_per_point: 1.0,
                },
                background,
            )
            .unwrap();
        let painted = picture
            .rgba
            .chunks(4)
            .filter(|p| p[..3] != background[..3])
            .count();
        assert!(painted > 500, "{painted} pixels painted");
        let has = |colour: [u8; 4]| picture.rgba.chunks(4).any(|p| p[..3] == colour[..3]);
        assert!(v
            .scene
            .layers
            .iter()
            .any(|l| l.visible && l.colour[3] == 255 && has(l.colour)));
    }
}
