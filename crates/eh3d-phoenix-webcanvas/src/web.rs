// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-webcanvas/src/web.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The page: it draws a made-up board on the `<canvas id="board">`, moves the view for a number of
//! frames, and writes the frame times into `<pre id="result">`. The query of the address sets
//! `items` (default 20000) and `frames` (default 120). Frames follow the screen
//! (`requestAnimationFrame`), so the rate is at most the one of the screen.

// the code that `wasm_bindgen` makes for the start function uses unsafe; none is written here
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use eh3d_gpucanvas::{Canvas, Renderer, View};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

use crate::summary;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const MAX_ITEMS: usize = 1_000_000;
const MAX_FRAMES: usize = 10_000;

fn window() -> Result<web_sys::Window, JsValue> {
    web_sys::window().ok_or_else(|| JsValue::from_str("no window"))
}

fn write_result(text: &str) {
    if let Some(element) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("result"))
    {
        element.set_text_content(Some(text));
    }
}

fn number(name: &str, default: usize, most: usize) -> usize {
    window()
        .ok()
        .and_then(|w| w.location().search().ok())
        .and_then(|q| web_sys::UrlSearchParams::new_with_str(&q).ok())
        .and_then(|p| p.get(name))
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
        .clamp(1, most)
}

/// Tracks, pads and vias in rows, from fixed formulas, on a board of 200 by 120 mm.
fn made_up_board(items: usize) -> Canvas {
    let mut canvas = Canvas::new([100.0, 60.0]);
    let columns = 200;
    for i in 0..items {
        let x = (i % columns) as f64;
        let y = ((i / columns) % 120) as f64;
        match i % 4 {
            0 => canvas.line([x, y], [x + 0.9, y], 0.25, 1.0, [200, 60, 60, 255]),
            1 => canvas.line([x, y], [x + 0.6, y + 0.6], 0.25, 1.0, [60, 120, 200, 255]),
            2 => canvas.disc([x, y], 0.3, 0.6, [210, 180, 60, 255]),
            _ => canvas.ring([x, y], 0.3, 0.1, 1.0, [120, 200, 120, 255]),
        }
    }
    canvas
}

type Callback = Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>>;

fn next_frame(callback: &Callback) -> Result<(), JsValue> {
    if let Some(closure) = callback.borrow().as_ref() {
        window()?.request_animation_frame(closure.as_ref().unchecked_ref())?;
    }
    Ok(())
}

async fn run() -> Result<(), JsValue> {
    let text = |e: &dyn std::fmt::Display| JsValue::from_str(&e.to_string());
    let element = window()?
        .document()
        .and_then(|d| d.get_element_by_id("board"))
        .ok_or_else(|| JsValue::from_str("the page has no canvas with the id board"))?
        .dyn_into::<web_sys::HtmlCanvasElement>()?;
    element.set_width(WIDTH);
    element.set_height(HEIGHT);
    // WebGPU where it works, WebGL2 elsewhere
    let instance = wgpu::util::new_instance_with_webgpu_detection(
        wgpu::InstanceDescriptor::new_without_display_handle(),
    )
    .await;
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(element))
        .map_err(|e| text(&e))?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        })
        .await
        .map_err(|e| text(&e))?;
    let info = adapter.get_info();
    let adapter_name = format!("{:?} {}", info.backend, info.name);
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                .using_resolution(adapter.limits()),
            ..Default::default()
        })
        .await
        .map_err(|e| text(&e))?;
    let config = surface
        .get_default_config(&adapter, WIDTH, HEIGHT)
        .ok_or_else(|| JsValue::from_str("the card cannot draw on this canvas"))?;
    surface.configure(&device, &config);
    let mut renderer = Renderer::new(&device, config.format);
    let items = number("items", 20_000, MAX_ITEMS);
    let wanted = number("frames", 120, MAX_FRAMES);
    let left_out = renderer.upload(&device, &queue, &made_up_board(items));

    let callback: Callback = Rc::new(RefCell::new(None));
    let again = callback.clone();
    let mut times: Vec<f64> = Vec::with_capacity(wanted);
    let mut last: Option<f64> = None;
    let mut frame = 0_u32;
    *callback.borrow_mut() = Some(Closure::new(move |now: f64| {
        if let Some(before) = last {
            times.push(now - before);
        }
        last = Some(now);
        // the view moves and zooms, so every frame is drawn anew
        let turn = f64::from(frame) / 20.0;
        frame = frame.wrapping_add(1);
        renderer.set_view(
            &queue,
            &View {
                centre: [100.0 + 10.0 * turn.sin(), 60.0 + 6.0 * turn.cos()],
                scale: 6.0 + 2.0 * turn.sin(),
                size: [WIDTH as f32, HEIGHT as f32],
                pixels_per_point: 1.0,
            },
        );
        match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(picture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(picture) => {
                let target = picture
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let mut encoder =
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("eh3d web canvas"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &target,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    });
                    renderer.draw(&mut pass);
                }
                queue.submit([encoder.finish()]);
                queue.present(picture);
            }
            _ => surface.configure(&device, &config),
        }
        if times.len() < wanted {
            if next_frame(&again).is_err() {
                write_result("ERROR the next frame could not be asked for");
            }
        } else {
            match summary(&times) {
                Some(s) => write_result(&format!(
                    "{} left_out={left_out}",
                    s.line(items, &adapter_name)
                )),
                None => write_result("ERROR no frame time was measured"),
            }
        }
    }));
    next_frame(&callback)
}

/// Starts the page when the module is loaded.
#[wasm_bindgen(start)]
pub fn start() {
    wasm_bindgen_futures::spawn_local(async {
        if let Err(error) = run().await {
            write_result(&format!(
                "ERROR {}",
                error.as_string().unwrap_or_else(|| format!("{error:?}"))
            ));
        }
    });
}
