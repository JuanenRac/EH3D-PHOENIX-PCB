// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/gui/gpu.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The canvas drawn by the graphics card (feature `wgpu`, setting `canvas_engine = wgpu`): the drawing of
//! [`crate::gpu_scene`] goes to the card when it changes, and a callback of `egui_wgpu` draws it in the area
//! of the board. The texts, the lines of an edit in progress, the mark of a finding and the measures are
//! written by the painter over it.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Pos2, Rect, Stroke};
use eframe::egui_wgpu::{self, wgpu};

use crate::canvas_engine::Engine;
use crate::gpu_scene::{self, GpuScene, Key, Rat};
use crate::prim::{Shape, P};
use crate::window_gui;
use crate::workspace::Workspace;

use super::{rgba, CanvasEngine};

/// The renderer of the card and the key of the drawing it holds; kept by the window between frames.
struct Card {
    renderer: eh3d_gpucanvas::Renderer,
    uploaded: Option<u64>,
}

/// Makes the renderer of the canvas when the window draws with wgpu.
pub(super) fn install(state: &egui_wgpu::RenderState) {
    let renderer = eh3d_gpucanvas::Renderer::new(&state.device, state.target_format);
    state.renderer.write().callback_resources.insert(Card {
        renderer,
        uploaded: None,
    });
}

struct Callback {
    drawing: Arc<GpuScene>,
    number: u64,
    view: eh3d_gpucanvas::View,
}

impl egui_wgpu::CallbackTrait for Callback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(card) = resources.get_mut::<Card>() {
            if card.uploaded != Some(self.number) {
                card.renderer.upload(device, queue, &self.drawing.canvas);
                card.uploaded = Some(self.number);
            }
            let view = eh3d_gpucanvas::View {
                pixels_per_point: screen.pixels_per_point,
                ..self.view
            };
            card.renderer.set_view(queue, &view);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(card) = resources.get::<Card>() {
            card.renderer.draw(pass);
        }
    }
}

/// The drawing made last, with its key and its number.
#[derive(Default)]
struct Cache {
    key: Option<Key>,
    number: u64,
    drawing: Arc<GpuScene>,
}

#[derive(Default)]
pub(super) struct WgpuEngine {
    cache: Mutex<Cache>,
}

fn rats(workspace: &Workspace) -> Vec<Rat> {
    match workspace.board_session() {
        Some(session) if workspace.show_ratsnest => session
            .rat_segments
            .iter()
            .map(|s| (s.a, s.b, s.net))
            .collect(),
        _ => Vec::new(),
    }
}

impl CanvasEngine for WgpuEngine {
    fn engine(&self) -> Engine {
        Engine::Wgpu
    }

    fn paint(&self, workspace: &Workspace, painter: &egui::Painter, rect: Rect) {
        let viewer = &workspace.viewer;
        let rats = rats(workspace);
        let key = Key::of(viewer, &rats);
        let (drawing, number) = {
            let mut cache = self
                .cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if cache.key.as_ref() != Some(&key) {
                cache.drawing = Arc::new(gpu_scene::build(viewer, &rats));
                cache.key = Some(key);
                cache.number += 1;
            }
            (cache.drawing.clone(), cache.number)
        };
        let painter = painter.with_clip_rect(rect);
        let view = viewer.view;
        painter.add(egui_wgpu::Callback::new_paint_callback(
            rect,
            Callback {
                drawing: drawing.clone(),
                number,
                view: eh3d_gpucanvas::View {
                    centre: [view.centre.x, view.centre.y],
                    scale: view.scale,
                    size: [rect.width(), rect.height()],
                    pixels_per_point: painter.ctx().pixels_per_point(),
                },
            },
        ));
        let at = |p: P| -> Pos2 {
            let (x, y) = view.to_screen(p);
            Pos2::new(rect.min.x + x as f32, rect.min.y + y as f32)
        };
        let settings = &viewer.settings;
        let highlight = rgba(settings.colour("highlight"));
        for &index in &drawing.texts {
            let Some(prim) = viewer.scene.prims.get(index as usize) else {
                continue;
            };
            let Shape::Text {
                at: origin,
                height,
                text,
            } = &prim.shape
            else {
                continue;
            };
            let size = (*height * view.scale) as f32;
            let place = at(*origin);
            // a text that starts far outside the area is not laid out
            if f64::from(size) < settings.text_min_px
                || !rect.expand(size * text.len() as f32 + 1.0).contains(place)
            {
                continue;
            }
            let marked = (prim.net.is_some() && prim.net == viewer.highlight)
                || viewer.selected == Some(prim.item);
            let colour = if marked {
                highlight
            } else {
                rgba(viewer.scene.layers[prim.layer as usize].colour)
            };
            painter.text(
                place,
                egui::Align2::LEFT_BOTTOM,
                text,
                egui::FontId::proportional((size * 1.3).min(200.0)),
                colour,
            );
        }
        let measure_colour = rgba(settings.colour("measure"));
        for (a, b) in workspace.preview_lines() {
            painter.line_segment([at(a), at(b)], Stroke::new(1.5, measure_colour));
        }
        if let Some(p) = workspace.marker {
            painter.circle_stroke(
                at(p),
                settings.marker_radius_px as f32,
                Stroke::new(2.0, highlight),
            );
        }
        window_gui::paint_measures(&painter, viewer, &at, measure_colour);
    }
}
