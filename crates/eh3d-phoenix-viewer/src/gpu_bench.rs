// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/gpu_bench.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The frame times of the canvas on the graphics card (feature `wgpu`), measured without a window: the
//! three synthetic boards of the benchmark are drawn into a picture of 1920 x 1080 and of 3840 x 2160 while
//! the view zooms and pans, with every layer and with one layer. What is timed is the draw of the drawing
//! and the wait for the card; the panels and the texts of the window are not in the numbers.

use std::time::Instant;

use eh3d_gpucanvas::offscreen::Offscreen;
use eh3d_gpucanvas::View;
use eh3d_phoenix_rules::Lang;

use crate::bench::synthetic_board;
use crate::canvas_engine::{FrameLog, FrameStats, P95_LARGE_MS, P95_MEDIUM_MS};
use crate::codes::{ViewError, BENCH_INVALID};
use crate::gpu_scene;
use crate::msg::Msg;
use crate::scene::Scene;
use crate::settings::ViewerSettings;
use crate::viewer::Viewer;

/// The sizes of the picture, in pixels.
const SIZES: [(f32, f32); 2] = [(1920.0, 1080.0), (3840.0, 2160.0)];
/// How many times the whole board is enlarged at the end of the zoom.
const ZOOM_SPAN: f64 = 8.0;

/// The numbers of one board at one size.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuRow {
    /// The name of the board.
    pub board: &'static str,
    /// The size of the picture.
    pub size: (u32, u32),
    /// Whether every layer is drawn, or only the first.
    pub all_layers: bool,
    /// The things drawn.
    pub drawn: usize,
    /// The milliseconds taken to make the drawing and to send it to the card: what an edit costs.
    pub build_ms: f64,
    /// The frame times.
    pub stats: FrameStats,
    /// The limit of the decision record for this board.
    pub limit_ms: f64,
}

/// The views of the measure: the zoom goes in and out again while the middle of the view moves.
fn views(viewer: &Viewer, size: (f32, f32), frames: usize) -> Vec<View> {
    let bounds = viewer.scene.bounds;
    let fit = viewer.view.scale;
    let centre = bounds.centre();
    (0..frames)
        .map(|i| {
            let t = i as f64 / frames as f64;
            let wave = 1.0 - (2.0 * t - 1.0).abs();
            let angle = t * std::f64::consts::TAU;
            View {
                centre: [
                    centre.x + bounds.width() * 0.25 * angle.sin(),
                    centre.y + bounds.height() * 0.25 * (1.0 - angle.cos()) / 2.0,
                ],
                scale: fit * ZOOM_SPAN.powf(wave),
                size: [size.0, size.1],
                pixels_per_point: 1.0,
            }
        })
        .collect()
}

fn failed(reason: String) -> ViewError {
    ViewError::new(BENCH_INVALID, reason)
}

/// Measures the three boards of the settings. Returns the name of the graphics adapter and the rows.
pub fn run(settings: &ViewerSettings) -> Result<(String, Vec<GpuRow>), ViewError> {
    let mut card = Offscreen::new().map_err(failed)?;
    let mut rows = Vec::new();
    let background = settings.colour("background");
    let frames = settings.frame_log_frames.max(1);
    for (name, target, limit_ms) in [
        ("small", settings.bench_small, P95_MEDIUM_MS),
        ("medium", settings.bench_medium, P95_MEDIUM_MS),
        ("large", settings.bench_large, P95_LARGE_MS),
    ] {
        let board = synthetic_board(target, settings)?;
        let scene = Scene::from_board(&board, settings)?;
        let mut viewer = Viewer::new(scene, settings.clone());
        for all_layers in [true, false] {
            if !all_layers {
                for layer in viewer.scene.layers.iter_mut().skip(1) {
                    layer.visible = false;
                }
            }
            let started = Instant::now();
            let drawing = gpu_scene::build(&viewer, &[]);
            let left_out = card.upload(&drawing.canvas);
            let build_ms = started.elapsed().as_secs_f64() * 1000.0;
            if left_out > 0 {
                return Err(failed(format!(
                    "{name}: {left_out} primitives do not fit in one buffer of the graphics card"
                )));
            }
            for size in SIZES {
                viewer.resize(f64::from(size.0), f64::from(size.1));
                viewer.fit();
                let times = card
                    .frame_times(&views(&viewer, size, frames), background)
                    .map_err(failed)?;
                let mut log = FrameLog::new(frames);
                for t in times {
                    log.push(t);
                }
                let Some(stats) = log.stats() else {
                    continue;
                };
                rows.push(GpuRow {
                    board: name,
                    size: (size.0 as u32, size.1 as u32),
                    all_layers,
                    drawn: drawing.canvas.len(),
                    build_ms,
                    stats,
                    limit_ms,
                });
            }
        }
    }
    Ok((card.adapter().to_owned(), rows))
}

/// The report as text: one line for each board, size and set of layers.
pub fn report(adapter: &str, rows: &[GpuRow], lang: Lang) -> String {
    let mut out = String::new();
    out.push_str(Msg::GpuBenchTitle.tr(lang));
    out.push_str(&format!(": {adapter}\n"));
    out.push_str(&format!(
        "{:<7} {:>10} {:>6} {:>8} {:>9} {:>9} {:>8} {:>8} {:>7} {:>6}\n",
        "board",
        "pixels",
        "layers",
        "drawn",
        "build_ms",
        "median_ms",
        "p95_ms",
        "p99_ms",
        "limit",
        "ok"
    ));
    for r in rows {
        out.push_str(&format!(
            "{:<7} {:>10} {:>6} {:>8} {:>9.2} {:>9.2} {:>8.2} {:>8.2} {:>7.0} {:>6}\n",
            r.board,
            format!("{}x{}", r.size.0, r.size.1),
            if r.all_layers { "all" } else { "one" },
            r.drawn,
            r.build_ms,
            r.stats.median_ms,
            r.stats.p95_ms,
            r.stats.p99_ms,
            r.limit_ms,
            if r.stats.within(r.limit_ms) {
                "yes"
            } else {
                "no"
            }
        ));
    }
    out.push_str(Msg::GpuBenchNote.tr(lang));
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_says_the_adapter_and_whether_each_row_is_within_its_limit() {
        let stats = FrameStats {
            median_ms: 2.0,
            p95_ms: 20.0,
            p99_ms: 21.0,
            frames: 10,
        };
        let row = GpuRow {
            board: "medium",
            size: (1920, 1080),
            all_layers: true,
            drawn: 7,
            build_ms: 1.0,
            stats,
            limit_ms: P95_MEDIUM_MS,
        };
        let large = GpuRow {
            board: "large",
            limit_ms: P95_LARGE_MS,
            ..row.clone()
        };
        let text = report("some card", &[row, large], Lang::Pt);
        assert!(text.contains("some card") && text.contains("1920x1080"));
        let line = |name: &str| {
            text.lines()
                .find(|l| l.starts_with(name))
                .expect("line")
                .to_owned()
        };
        assert!(line("medium").ends_with("no") && line("large").ends_with("yes"));
    }
}
