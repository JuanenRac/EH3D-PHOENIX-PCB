// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sim/src/plot.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The basic viewer of waveforms: the results of a DC sweep, an AC sweep or a transient drawn
//! as one SVG picture that any web browser opens. Voltages and currents have their own panel; an
//! AC sweep has the magnitude in dB and the phase over a logarithmic frequency. The picture is
//! deterministic and holds no script.

use std::fmt::Write as _;

use crate::ac::AcResult;
use crate::dc::DcResult;
use crate::sweep::SweepResult;
use crate::tran::TranResult;

const WIDTH: f64 = 900.0;
const PANEL: f64 = 320.0;
const LEFT: f64 = 80.0;
const RIGHT: f64 = 190.0;
const TOP: f64 = 30.0;
const BOTTOM: f64 = 46.0;
/// The most traces of one panel; the ones beyond are counted in the legend.
const MAX_TRACES: usize = 16;
/// The most horizontal slices a long trace is reduced to; each keeps its smallest and largest.
const SLICES: usize = 700;
const COLOURS: [&str; 8] = [
    "#1f77b4", "#d62728", "#2ca02c", "#ff7f0e", "#9467bd", "#8c564b", "#17becf", "#7f7f7f",
];

struct Trace {
    name: String,
    points: Vec<(f64, f64)>,
}

struct Panel {
    y_label: &'static str,
    traces: Vec<Trace>,
}

fn escape(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            other => other.to_string(),
        })
        .collect()
}

/// A short number for a tick.
fn tick(v: f64) -> String {
    if v == 0.0 {
        return "0".to_string();
    }
    let size = v.abs();
    if (1e-3..1e5).contains(&size) {
        let text = format!("{v:.4}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        format!("{v:.2e}")
    }
}

/// The smallest and the largest finite value, widened when they are the same.
fn range(values: impl Iterator<Item = f64>) -> (f64, f64) {
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    for v in values.filter(|v| v.is_finite()) {
        low = low.min(v);
        high = high.max(v);
    }
    if low > high {
        (0.0, 1.0)
    } else if high - low <= 1e-12 * high.abs().max(low.abs()) {
        let pad = if low == 0.0 { 1.0 } else { low.abs() * 0.1 };
        (low - pad, high + pad)
    } else {
        (low, high)
    }
}

/// Keeps the first, the smallest, the largest and the last point of each slice of a long trace.
fn reduce(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    if points.len() <= 4 * SLICES {
        return points.to_vec();
    }
    let size = points.len().div_ceil(SLICES);
    let mut out = Vec::with_capacity(4 * SLICES);
    for slice in points.chunks(size) {
        let mut keep = vec![0, slice.len() - 1];
        let by_y = |a: &usize, b: &usize| slice[*a].1.total_cmp(&slice[*b].1);
        keep.extend((0..slice.len()).min_by(by_y));
        keep.extend((0..slice.len()).max_by(by_y));
        keep.sort_unstable();
        keep.dedup();
        out.extend(keep.into_iter().map(|i| slice[i]));
    }
    out
}

fn draw(x_label: &str, log_x: bool, panels: &[Panel]) -> String {
    let panels: Vec<&Panel> = panels.iter().filter(|p| !p.traces.is_empty()).collect();
    let height = PANEL * panels.len().max(1) as f64;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{WIDTH}\" height=\"{height}\" viewBox=\"0 0 {WIDTH} {height}\" font-family=\"sans-serif\" font-size=\"11\">"
    );
    let _ = writeln!(
        out,
        "<rect width=\"{WIDTH}\" height=\"{height}\" fill=\"#ffffff\"/>"
    );
    let along = |x: f64| if log_x { x.log10() } else { x };
    let usable = |x: f64| !log_x || x > 0.0;
    let (x_low, x_high) = range(
        panels
            .iter()
            .flat_map(|p| p.traces.iter())
            .flat_map(|t| t.points.iter())
            .filter(|p| usable(p.0))
            .map(|p| along(p.0)),
    );
    let plot_width = WIDTH - LEFT - RIGHT;
    let plot_height = PANEL - TOP - BOTTOM;
    for (index, panel) in panels.iter().enumerate() {
        let top = index as f64 * PANEL + TOP;
        let (y_low, y_high) = range(
            panel
                .traces
                .iter()
                .flat_map(|t| t.points.iter())
                .map(|p| p.1),
        );
        let px = |x: f64| LEFT + (along(x) - x_low) / (x_high - x_low) * plot_width;
        let py = |y: f64| top + (y_high - y) / (y_high - y_low) * plot_height;
        for k in 0..=5 {
            let part = k as f64 / 5.0;
            let x = LEFT + part * plot_width;
            let y = top + part * plot_height;
            let at = x_low + part * (x_high - x_low);
            let x_value = if log_x { 10f64.powf(at) } else { at };
            let y_value = y_high - part * (y_high - y_low);
            let _ = writeln!(
                out,
                "<path d=\"M{x:.2} {top:.2}V{:.2}M{LEFT:.2} {y:.2}H{:.2}\" stroke=\"#dddddd\" fill=\"none\"/>",
                top + plot_height,
                LEFT + plot_width
            );
            let _ = writeln!(
                out,
                "<text x=\"{x:.2}\" y=\"{:.2}\" text-anchor=\"middle\">{}</text>",
                top + plot_height + 15.0,
                tick(x_value)
            );
            let _ = writeln!(
                out,
                "<text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"end\">{}</text>",
                LEFT - 6.0,
                y + 4.0,
                tick(y_value)
            );
        }
        let _ = writeln!(
            out,
            "<rect x=\"{LEFT:.2}\" y=\"{top:.2}\" width=\"{plot_width:.2}\" height=\"{plot_height:.2}\" fill=\"none\" stroke=\"#444444\"/>"
        );
        let _ = writeln!(
            out,
            "<text x=\"{LEFT:.2}\" y=\"{:.2}\">{}</text>",
            top - 8.0,
            escape(panel.y_label)
        );
        let _ = writeln!(
            out,
            "<text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"middle\">{}</text>",
            LEFT + plot_width / 2.0,
            top + plot_height + 32.0,
            escape(x_label)
        );
        for (n, trace) in panel.traces.iter().take(MAX_TRACES).enumerate() {
            let colour = COLOURS[n % COLOURS.len()];
            let dash = if n / COLOURS.len() == 0 {
                ""
            } else {
                " stroke-dasharray=\"6 3\""
            };
            let mut path = String::new();
            let mut drawing = false;
            for (x, y) in reduce(&trace.points) {
                if !usable(x) || !x.is_finite() || !y.is_finite() {
                    drawing = false;
                    continue;
                }
                let command = if drawing { 'L' } else { 'M' };
                let _ = write!(path, "{command}{:.2} {:.2}", px(x), py(y));
                drawing = true;
            }
            let _ = writeln!(
                out,
                "<path d=\"{path}\" fill=\"none\" stroke=\"{colour}\" stroke-width=\"1.5\"{dash}/>"
            );
            let legend_y = top + 10.0 + 14.0 * n as f64;
            let _ = writeln!(
                out,
                "<path d=\"M{:.2} {:.2}h18\" stroke=\"{colour}\" stroke-width=\"2\"{dash}/><text x=\"{:.2}\" y=\"{:.2}\">{}</text>",
                LEFT + plot_width + 10.0,
                legend_y - 4.0,
                LEFT + plot_width + 34.0,
                legend_y,
                escape(&trace.name)
            );
        }
        if panel.traces.len() > MAX_TRACES {
            let _ = writeln!(
                out,
                "<text x=\"{:.2}\" y=\"{:.2}\">+{}</text>",
                LEFT + plot_width + 10.0,
                top + 10.0 + 14.0 * MAX_TRACES as f64,
                panel.traces.len() - MAX_TRACES
            );
        }
    }
    out.push_str("</svg>\n");
    out
}

/// The voltage and the current panels of results given row by row, for the selected unknowns.
fn by_unit(
    labels: &[String],
    selected: &[usize],
    trace: impl Fn(usize) -> Vec<Trace>,
) -> [Panel; 2] {
    let panel = |prefix: char, y_label: &'static str| Panel {
        y_label,
        traces: selected
            .iter()
            .filter(|&&i| labels[i].starts_with(prefix))
            .flat_map(|&i| trace(i))
            .collect(),
    };
    [panel('v', "V"), panel('i', "A")]
}

/// The waveforms of a transient analysis.
pub fn tran_svg(r: &TranResult, selected: &[usize]) -> String {
    let panels = by_unit(&r.labels, selected, |i| {
        vec![Trace {
            name: r.labels[i].clone(),
            points: r
                .times
                .iter()
                .zip(r.values.iter())
                .map(|(t, row)| (*t, row[i]))
                .collect(),
        }]
    });
    draw("time (s)", false, &panels)
}

/// The curves of a DC sweep.
pub fn dc_svg(r: &DcResult, selected: &[usize]) -> String {
    let panels = by_unit(&r.labels, selected, |i| {
        vec![Trace {
            name: r.labels[i].clone(),
            points: r
                .sweep
                .iter()
                .zip(r.values.iter())
                .map(|(x, row)| (*x, row[i]))
                .collect(),
        }]
    });
    draw(&r.source, false, &panels)
}

/// The curves of a nested sweep or of a sweep of the temperature: one curve for each value of
/// the outer sweep.
pub fn sweep_svg(r: &SweepResult, selected: &[usize]) -> String {
    let width = r.inner.len().max(1);
    let panels = by_unit(&r.labels, selected, |i| {
        r.values
            .chunks(width)
            .enumerate()
            .map(|(pass, rows)| Trace {
                name: match (&r.outer_name, r.outer.get(pass)) {
                    (Some(name), Some(v)) => format!("{} {name}={}", r.labels[i], tick(*v)),
                    _ => r.labels[i].clone(),
                },
                points: r
                    .inner
                    .iter()
                    .zip(rows.iter())
                    .map(|(x, row)| (*x, row[i]))
                    .collect(),
            })
            .collect()
    });
    draw(&r.inner_name, false, &panels)
}

/// The magnitude and the phase of an AC sweep.
pub fn ac_svg(r: &AcResult, selected: &[usize]) -> String {
    let panel = |y_label: &'static str, phase: bool| Panel {
        y_label,
        traces: selected
            .iter()
            .map(|&i| Trace {
                name: r.labels[i].clone(),
                points: r
                    .freqs
                    .iter()
                    .zip(r.values.iter())
                    .map(|(f, row)| {
                        let v = row[i];
                        (*f, if phase { v.arg_deg() } else { v.db20() })
                    })
                    .collect(),
            })
            .collect(),
    };
    draw(
        "frequency (Hz)",
        r.freqs.iter().all(|f| *f > 0.0),
        &[panel("dB", false), panel("degrees", true)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tran(labels: &[&str], points: usize) -> TranResult {
        TranResult {
            labels: labels.iter().map(|l| (*l).to_string()).collect(),
            node_count: 1,
            times: (0..points).map(|k| k as f64 * 1e-6).collect(),
            values: (0..points)
                .map(|k| labels.iter().map(|_| (k % 7) as f64).collect())
                .collect(),
            accepted: points,
            rejected: 0,
            iterations: 0,
            notes: Vec::new(),
        }
    }

    #[test]
    fn voltages_and_currents_have_their_own_panel() {
        let r = tran(&["v(out)", "i(v1)"], 20);
        let svg = tran_svg(&r, &[0, 1]);
        assert!(svg.starts_with("<svg xmlns="), "{svg}");
        assert!(svg.ends_with("</svg>\n"));
        assert!(svg.contains("height=\"640\""), "{svg}");
        assert!(svg.contains(">v(out)</text>") && svg.contains(">i(v1)</text>"));
        assert_eq!(svg, tran_svg(&r, &[0, 1]));
        assert!(tran_svg(&r, &[0]).contains("height=\"320\""));
    }

    #[test]
    fn a_name_cannot_add_markup_and_a_long_trace_is_reduced() {
        let r = tran(&["v(<a&>)"], 100_000);
        let svg = tran_svg(&r, &[0]);
        assert!(svg.contains("v(&lt;a&amp;&gt;)"));
        assert!(!svg.contains("<a&"));
        assert!(svg.len() < 200_000, "{}", svg.len());
    }

    #[test]
    fn a_flat_trace_and_values_that_are_not_numbers_are_drawn_without_panic() {
        let mut r = tran(&["v(a)"], 3);
        r.values = vec![vec![1.0], vec![f64::NAN], vec![1.0]];
        let svg = tran_svg(&r, &[0]);
        assert!(!svg.contains("NaN"), "{svg}");
    }
}
