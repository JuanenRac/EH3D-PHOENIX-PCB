// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-webcanvas/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A test page of the canvas of the graphics card (`eh3d-gpucanvas`) in a browser, and the numbers
//! of its measure. It is not part of the programs and changes no default. See `docs/WEB_CANVAS.md`.

#![warn(missing_docs)]

#[cfg(all(target_arch = "wasm32", feature = "web"))]
mod web;

/// The frame times of a run, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    /// How many frames were measured.
    pub frames: usize,
    /// The median time between two frames.
    pub median_ms: f64,
    /// The 95th percentile.
    pub p95_ms: f64,
    /// Frames per second at the median time.
    pub fps: f64,
}

/// The summary of the times between frames; `None` when there is no positive time.
pub fn summary(times_ms: &[f64]) -> Option<Summary> {
    let mut sorted: Vec<f64> = times_ms
        .iter()
        .copied()
        .filter(|t| t.is_finite() && *t > 0.0)
        .collect();
    sorted.sort_by(f64::total_cmp);
    let at = |percent: usize| {
        // the value at or above this share of the frames
        let rank = (sorted.len() * percent).div_ceil(100).max(1);
        sorted.get(rank - 1).copied()
    };
    let median_ms = at(50)?;
    Some(Summary {
        frames: sorted.len(),
        median_ms,
        p95_ms: at(95)?,
        fps: 1000.0 / median_ms,
    })
}

impl Summary {
    /// The line that the page shows and that a test reads.
    pub fn line(&self, items: usize, adapter: &str) -> String {
        format!(
            "OK items={items} frames={} median_ms={:.2} p95_ms={:.2} fps={:.1} adapter={adapter}",
            self.frames, self.median_ms, self.p95_ms, self.fps
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_takes_the_median_and_the_95th_percentile() {
        let times: Vec<f64> = (1..=100).map(f64::from).collect();
        let s = summary(&times).unwrap();
        assert_eq!((s.frames, s.median_ms, s.p95_ms), (100, 50.0, 95.0));
        assert!((s.fps - 20.0).abs() < 1e-9);
        assert_eq!(
            s.line(3, "card"),
            "OK items=3 frames=100 median_ms=50.00 p95_ms=95.00 fps=20.0 adapter=card"
        );
    }

    #[test]
    fn times_that_say_nothing_are_left_out() {
        assert_eq!(summary(&[]), None);
        assert_eq!(summary(&[0.0, -1.0, f64::NAN]), None);
        assert_eq!(summary(&[0.0, 4.0]).unwrap().frames, 1);
    }
}
