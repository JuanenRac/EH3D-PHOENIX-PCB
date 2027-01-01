// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/src/backdrill.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Back drilling: the plan and the drill files that remove the unused stub of the through vias of
//! some nets.
//!
//! A through via of a fast net joins only the layers where a track, a pad or a pour of the net
//! reaches it; the part of the barrel beyond the deepest of them is a stub. A back drill is a
//! second, wider hole made from the surface on the side of the stub, to a depth that stops short
//! of that layer. The plan reads, for each via of the nets that the settings list, the layers
//! that touch it, the stub on each side and the depth of the drill from that surface, and judges
//! the stub that is left (with the tolerance of the machine) and the copper of other nets that
//! the drill would cut. Every figure comes from `config/backdrill.cfg`: the thickness of the board
//! and the depth of each copper layer are the person's, as the stack-up of the board model holds no
//! thicknesses. Nothing comes with the program and nothing is on by default.
//!
//! The files are plain Excellon with the depth in a comment of each tool: the way a maker takes
//! the depth of a controlled-depth hole is the maker's, not a standard file function, and it is
//! to be confirmed with the maker before a board is ordered.

use std::collections::{BTreeMap, BTreeSet};

use eh3d_diagnostic::{Diagnostic, Severity};
use eh3d_phoenix_board::{Board, Id, LayerKind, Segment};
use eh3d_phoenix_model::Point;

use crate::codes;
use crate::fab::{FabFile, FabSet, FileRole};

/// The largest settings file that is read, in bytes.
pub const MAX_BACKDRILL_BYTES: usize = 1 << 16;

/// The largest length in the settings, in nanometres.
const MAX_NM: i64 = 1 << 32;

/// The settings of the back drill, read from `config/backdrill.cfg`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BackDrillSettings {
    /// The names of the nets whose through vias are back drilled; empty is off.
    pub nets: BTreeSet<String>,
    /// How much wider than the drill of the via the back drill is, in nanometres.
    pub oversize_nm: i64,
    /// How far from the centre of the deepest layer the drill stops, in nanometres.
    pub residual_nm: i64,
    /// The tolerance of the depth of the machine, in nanometres.
    pub depth_tolerance_nm: i64,
    /// A stub shorter than this is left as it is, in nanometres.
    pub min_stub_nm: i64,
    /// The longest stub that may be left, with the tolerance of the depth, in nanometres; 0 does not
    /// judge it.
    pub max_stub_after_nm: i64,
    /// The thickness of the board, in nanometres.
    pub board_thickness_nm: i64,
    /// The depth of the centre of each copper layer from the top surface, in the order of the
    /// stack, in nanometres.
    pub copper_z_nm: Vec<i64>,
    /// The distance that the back drill keeps from copper of other nets, in nanometres.
    pub clearance_nm: i64,
    /// True to write the back drill files with `phoenix export` when no file is named on the
    /// command line. Off in the file that comes with the program.
    pub on_export: bool,
}

/// A settings file that cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {message}")]
pub struct BackDrillSettingsError {
    /// The line, from 1; 0 for the whole file.
    pub line: usize,
    /// What is wrong.
    pub message: String,
}

fn bad(line: usize, message: &str) -> BackDrillSettingsError {
    BackDrillSettingsError {
        line,
        message: message.to_owned(),
    }
}

fn nm_of(text: &str) -> Option<i64> {
    let n: i64 = text.parse().ok()?;
    (0..=MAX_NM).contains(&n).then_some(n)
}

impl BackDrillSettings {
    /// Reads the settings: `key = value` lines, `#` comments; strict.
    pub fn parse(text: &str) -> Result<BackDrillSettings, BackDrillSettingsError> {
        if text.len() > MAX_BACKDRILL_BYTES {
            return Err(bad(0, "the file is too large"));
        }
        let mut s = BackDrillSettings::default();
        let mut seen = BTreeSet::new();
        for (index, raw) in text.lines().enumerate() {
            let line = index + 1;
            let t = raw.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let (key, value) = t
                .split_once('=')
                .ok_or_else(|| bad(line, "not key = value"))?;
            let (key, value) = (key.trim(), value.trim());
            if !seen.insert(key.to_owned()) {
                return Err(bad(line, &format!("the key {key} is written twice")));
            }
            let one = || {
                nm_of(value).ok_or_else(|| bad(line, &format!("the value of {key} is not valid")))
            };
            match key {
                "nets" => {
                    s.nets = value
                        .split(',')
                        .map(str::trim)
                        .filter(|n| !n.is_empty())
                        .map(str::to_owned)
                        .collect();
                }
                "oversize_nm" => s.oversize_nm = one()?,
                "residual_nm" => s.residual_nm = one()?,
                "depth_tolerance_nm" => s.depth_tolerance_nm = one()?,
                "min_stub_nm" => s.min_stub_nm = one()?,
                "max_stub_after_nm" => s.max_stub_after_nm = one()?,
                "board_thickness_nm" => s.board_thickness_nm = one()?,
                "clearance_nm" => s.clearance_nm = one()?,
                "on_export" => {
                    s.on_export = match value {
                        "yes" | "true" => true,
                        "no" | "false" => false,
                        _ => return Err(bad(line, "on_export is yes or no")),
                    }
                }
                "copper_z_nm" => {
                    let list: Option<Vec<i64>> = value.split_whitespace().map(nm_of).collect();
                    let list = list
                        .filter(|l| !l.is_empty() && l.windows(2).all(|w| w[0] < w[1]))
                        .ok_or_else(|| bad(line, "copper_z_nm must be rising lengths"))?;
                    s.copper_z_nm = list;
                }
                _ => return Err(bad(line, &format!("unknown key {key}"))),
            }
        }
        if !s.nets.is_empty() {
            if s.board_thickness_nm == 0 {
                return Err(bad(0, "board_thickness_nm is needed when nets are listed"));
            }
            if s.copper_z_nm
                .last()
                .is_some_and(|z| *z >= s.board_thickness_nm)
            {
                return Err(bad(0, "a copper layer is deeper than the board is thick"));
            }
        }
        Ok(s)
    }

    /// The settings file of the repository, which turns nothing on.
    pub fn built_in() -> BackDrillSettings {
        BackDrillSettings::parse(include_str!("../../../config/backdrill.cfg")).unwrap_or_default()
    }
}

/// The side of the board a back drill is made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DrillSide {
    /// From the top surface.
    Top,
    /// From the bottom surface.
    Bottom,
}

/// One back drill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackDrillHole {
    /// The via.
    pub via: Id,
    /// The name of its net.
    pub net: String,
    /// The surface it is drilled from.
    pub side: DrillSide,
    /// Where, in nanometres.
    pub at: (i64, i64),
    /// The diameter of the back drill, in nanometres.
    pub diameter_nm: i64,
    /// The depth from the surface, in nanometres.
    pub depth_nm: i64,
    /// The stub on that side before the drill, in nanometres.
    pub stub_before_nm: i64,
    /// The stub left on that side, with the tolerance of the depth, in nanometres.
    pub stub_after_nm: i64,
}

/// The plan: the holes and what the plan found wrong.
#[derive(Debug, Clone, Default)]
pub struct BackDrillPlan {
    /// The holes, in the order of the vias and then the top before the bottom.
    pub holes: Vec<BackDrillHole>,
    /// Vias of the nets that are not through vias, or that no layer touches: left alone.
    pub skipped: usize,
    /// What the plan found wrong.
    pub diagnostics: Vec<Diagnostic>,
}

/// A drill file: the holes of one side at one depth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackDrillFile {
    /// The surface it is drilled from.
    pub side: DrillSide,
    /// The depth from the surface, in nanometres.
    pub depth_nm: i64,
    /// The text.
    pub text: String,
}

fn dist(a: Point, b: (i64, i64)) -> f64 {
    let dx = (a.x_nm.get() - b.0) as f64;
    let dy = (a.y_nm.get() - b.1) as f64;
    dx.hypot(dy)
}

fn point_to_segment(p: (i64, i64), a: Point, b: Point) -> f64 {
    let (px, py) = (p.0 as f64, p.1 as f64);
    let (ax, ay) = (a.x_nm.get() as f64, a.y_nm.get() as f64);
    let (bx, by) = (b.x_nm.get() as f64, b.y_nm.get() as f64);
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
    };
    (px - (ax + dx * t)).hypot(py - (ay + dy * t))
}

fn inside(p: (i64, i64), ring: &[Point]) -> bool {
    let (px, py) = (p.0 as f64, p.1 as f64);
    let mut odd = false;
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (ax, ay) = (ring[i].x_nm.get() as f64, ring[i].y_nm.get() as f64);
        let (bx, by) = (ring[j].x_nm.get() as f64, ring[j].y_nm.get() as f64);
        if (ay > py) != (by > py) && px < (bx - ax) * (py - ay) / (by - ay) + ax {
            odd = !odd;
        }
        j = i;
    }
    odd
}

/// The distance from a point to the closed outline `ring`, its edges only.
fn point_to_ring(p: (i64, i64), ring: &[Point]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| point_to_segment(p, ring[i], ring[(i + 1) % n]))
        .fold(f64::MAX, f64::min)
}

/// A piece of a track as straight pieces: an arc is followed along its curve, not its chord.
fn pieces_of(segment: &Segment) -> Vec<(Point, Point)> {
    const STEPS: u32 = 32;
    let (a, b) = (segment.start(), segment.end());
    let Segment::Arc { sweep, .. } = segment else {
        return vec![(a, b)];
    };
    let angle = (sweep.get() as f64 / 1e6).to_radians();
    let (ax, ay) = (a.x_nm.get() as f64, a.y_nm.get() as f64);
    let (dx, dy) = (b.x_nm.get() as f64 - ax, b.y_nm.get() as f64 - ay);
    // the centre lies on the left of the chord for a counter-clockwise arc below half a turn
    let rise = 0.5 / (angle / 2.0).tan();
    if !rise.is_finite() {
        return vec![(a, b)];
    }
    let (cx, cy) = (ax + dx / 2.0 - dy * rise, ay + dy / 2.0 + dx * rise);
    let mut out = Vec::new();
    let mut previous = a;
    for k in 1..STEPS {
        let (sin, cos) = (angle * f64::from(k) / f64::from(STEPS)).sin_cos();
        let (rx, ry) = (ax - cx, ay - cy);
        let x = cx + rx * cos - ry * sin;
        let y = cy + rx * sin + ry * cos;
        if let Ok(p) = Point::from_nm(x.round() as i64, y.round() as i64) {
            out.push((previous, p));
            previous = p;
        }
    }
    out.push((previous, b));
    out
}

/// A copper item of the board near the via: its layer (place in the stack), net, and a way of
/// measuring its distance from a point.
struct Near {
    layer: usize,
    net: Option<Id>,
    /// The distance of the copper from the centre of the via, less its own half width.
    gap_nm: f64,
    /// True when the copper reaches the barrel of the via itself.
    touches: bool,
}

fn near_items(
    board: &Board,
    at: (i64, i64),
    net: Option<Id>,
    reach_nm: f64,
    via_radius: f64,
) -> Vec<Near> {
    let position = |id: Id| board.copper_stack.iter().position(|l| *l == id);
    let mut out = Vec::new();
    for track in board.tracks.values() {
        let Some(layer) = position(track.layer) else {
            continue;
        };
        let half = track.width.get() as f64 / 2.0;
        let mut best = f64::MAX;
        for segment in &track.path {
            for (a, b) in pieces_of(segment) {
                best = best.min(point_to_segment(at, a, b));
            }
        }
        if best - half <= reach_nm {
            out.push(Near {
                layer,
                net: Some(track.net),
                gap_nm: best - half,
                // also a track that runs through the via in the middle of a piece
                touches: best <= via_radius + half,
            });
        }
    }
    for (id, via) in &board.vias {
        let _ = id;
        let d = dist(via.at, at);
        if d == 0.0 {
            continue;
        }
        let gap = d - via.diameter.get() as f64 / 2.0;
        if gap <= reach_nm {
            for (layer, l) in board.copper_stack.iter().enumerate() {
                let (from, to) = (
                    board.copper_stack.iter().position(|x| *x == via.from_layer),
                    board.copper_stack.iter().position(|x| *x == via.to_layer),
                );
                let (Some(f), Some(t)) = (from, to) else {
                    continue;
                };
                let _ = l;
                if layer >= f.min(t) && layer <= f.max(t) {
                    out.push(Near {
                        layer,
                        net: Some(via.net),
                        gap_nm: gap,
                        touches: false,
                    });
                }
            }
        }
    }
    for (cid, component) in &board.components {
        let Some(footprint) = board.footprints.get(&component.footprint) else {
            continue;
        };
        for (pid, pad) in &footprint.pads {
            let Some(p) = eh3d_phoenix_board::connectivity::pad_position(
                board,
                eh3d_phoenix_board::PadRef {
                    component: *cid,
                    pad: *pid,
                },
            ) else {
                continue;
            };
            // how far the copper of the pad is from the centre of the via
            let gap = match pad.shape {
                eh3d_phoenix_board::PadShape::Circle { diameter } if pad.copper.is_none() => {
                    dist(p, at) - diameter.get() as f64 / 2.0
                }
                _ => {
                    let ring = pad.copper_on_board(
                        p,
                        component.pad_angle_udeg(pad.rotation),
                        component.side == eh3d_phoenix_board::Side::Bottom,
                        0,
                    );
                    if ring.len() < 3 {
                        dist(p, at)
                    } else if inside(at, &ring) {
                        0.0
                    } else {
                        point_to_ring(at, &ring)
                    }
                }
            };
            let net = board
                .pad_nets
                .iter()
                .find(|n| n.component == *cid && n.pad == *pid)
                .map(|n| n.net);
            if gap > reach_nm {
                continue;
            }
            for layer_id in &pad.layers {
                let Some(layer) = position(*layer_id) else {
                    continue;
                };
                if board
                    .layers
                    .get(layer_id)
                    .is_none_or(|l| l.kind != LayerKind::Copper)
                {
                    continue;
                }
                out.push(Near {
                    layer,
                    net,
                    gap_nm: gap,
                    touches: pad.drill.is_none() && gap <= via_radius,
                });
            }
        }
    }
    for zone in board.zones.values() {
        let Some(layer) = position(zone.layer) else {
            continue;
        };
        let filled = inside(at, &zone.outline) && !zone.cutouts.iter().any(|c| inside(at, c));
        let mut gap = if filled {
            0.0
        } else {
            zone.cutouts
                .iter()
                .map(|c| point_to_ring(at, c))
                .fold(point_to_ring(at, &zone.outline), f64::min)
        };
        // a pour of another net is written with its own clearance around the pad of the via
        if net != Some(zone.net) {
            gap = gap.max(via_radius + zone.clearance.get() as f64);
        }
        if gap <= reach_nm {
            out.push(Near {
                layer,
                net: Some(zone.net),
                gap_nm: gap,
                touches: gap <= via_radius,
            });
        }
    }
    out
}

/// Plans the back drills of a board.
pub fn plan(board: &Board, settings: &BackDrillSettings) -> BackDrillPlan {
    let mut plan = BackDrillPlan::default();
    if settings.nets.is_empty() {
        return plan;
    }
    let layers = board.copper_stack.len();
    if layers < 3 || settings.copper_z_nm.len() != layers || settings.board_thickness_nm <= 0 {
        plan.diagnostics.push(codes::diagnostic(
            codes::BACKDRILL_STACK,
            Severity::Warning,
            &format!(
                "the board has {layers} copper layers in its stack and the settings give {} depths and a thickness of {} nm",
                settings.copper_z_nm.len(),
                settings.board_thickness_nm
            ),
        ));
        return plan;
    }
    let thickness = settings.board_thickness_nm;
    for (id, via) in &board.vias {
        let Some(name) = board.nets.get(&via.net).map(|n| n.name.as_str()) else {
            continue;
        };
        if !settings.nets.contains(name) {
            continue;
        }
        let ends = (
            board.copper_stack.iter().position(|l| *l == via.from_layer),
            board.copper_stack.iter().position(|l| *l == via.to_layer),
        );
        let through = matches!(ends, (Some(a), Some(b)) if a.min(b) == 0 && a.max(b) == layers - 1);
        if !through {
            plan.skipped += 1;
            continue;
        }
        let at = (via.at.x_nm.get(), via.at.y_nm.get());
        let radius = via.diameter.get() as f64 / 2.0;
        let diameter = via.drill.get() + settings.oversize_nm;
        let drill_radius = diameter as f64 / 2.0;
        let items = near_items(
            board,
            at,
            Some(via.net),
            drill_radius + settings.clearance_nm as f64,
            radius,
        );
        let used: Vec<usize> = items
            .iter()
            .filter(|i| i.touches && i.net == Some(via.net))
            .map(|i| i.layer)
            .collect();
        let (Some(first), Some(last)) = (used.iter().min().copied(), used.iter().max().copied())
        else {
            plan.skipped += 1;
            continue;
        };
        // top side: the stub from the surface to the top-most layer that touches the via
        let z = &settings.copper_z_nm;
        let sides = [
            (DrillSide::Top, z[first], first),
            (DrillSide::Bottom, thickness - z[last], last),
        ];
        for (side, stub, reach) in sides {
            if stub < settings.min_stub_nm.max(1) || (reach == 0 && side == DrillSide::Top) {
                continue;
            }
            if reach == layers - 1 && side == DrillSide::Bottom {
                continue;
            }
            let depth = stub - settings.residual_nm;
            if depth <= 0 {
                continue;
            }
            let after = settings.residual_nm + settings.depth_tolerance_nm;
            let location = format!("via {id} on {name}");
            if settings.max_stub_after_nm > 0 && after > settings.max_stub_after_nm {
                plan.diagnostics.push(codes::diagnostic(
                    codes::BACKDRILL_STUB,
                    Severity::Warning,
                    &format!(
                        "{location}: {after} nm are left from the {side:?} side, more than the {} nm allowed",
                        settings.max_stub_after_nm
                    ),
                ));
            }
            // the copper of other nets on the layers that the drill passes
            let cut = items.iter().any(|i| {
                i.net != Some(via.net)
                    && i.gap_nm < drill_radius + settings.clearance_nm as f64
                    && match side {
                        DrillSide::Top => z[i.layer] < depth,
                        DrillSide::Bottom => z[i.layer] > thickness - depth,
                    }
            });
            if cut {
                plan.diagnostics.push(codes::diagnostic(
                    codes::BACKDRILL_CUTS,
                    Severity::Error,
                    &format!("{location}: the drill from the {side:?} side would cut copper of another net"),
                ));
                continue;
            }
            plan.holes.push(BackDrillHole {
                via: *id,
                net: name.to_owned(),
                side,
                at,
                diameter_nm: diameter,
                depth_nm: depth,
                stub_before_nm: stub,
                stub_after_nm: after,
            });
        }
    }
    plan.holes
        .sort_by_key(|h| (h.side, h.depth_nm, h.diameter_nm, h.at.1, h.at.0));
    plan
}

fn mm(nm: i64) -> String {
    format!("{:.6}", nm as f64 / 1_000_000.0)
}

/// The drill files of a plan: one for each side and depth, the tools in rising diameter and the
/// holes by Y and then X, so the same plan gives the same bytes.
pub fn files(plan: &BackDrillPlan) -> Vec<BackDrillFile> {
    let mut groups: BTreeMap<(DrillSide, i64), Vec<&BackDrillHole>> = BTreeMap::new();
    for hole in &plan.holes {
        groups
            .entry((hole.side, hole.depth_nm))
            .or_default()
            .push(hole);
    }
    let mut out = Vec::new();
    for ((side, depth), holes) in groups {
        let mut diameters: Vec<i64> = holes.iter().map(|h| h.diameter_nm).collect();
        diameters.sort_unstable();
        diameters.dedup();
        let mut text = String::new();
        text.push_str("M48\n");
        text.push_str(&format!(
            "; back drill from the {} surface, depth {} mm\n",
            if side == DrillSide::Top {
                "top"
            } else {
                "bottom"
            },
            mm(depth)
        ));
        text.push_str("; the depth is a comment: the way a maker takes it is to be confirmed with the maker\n");
        text.push_str("METRIC,TZ\n");
        for (i, d) in diameters.iter().enumerate() {
            text.push_str(&format!("T{:02}C{}\n", i + 1, mm(*d)));
        }
        text.push_str("%\n");
        for (i, d) in diameters.iter().enumerate() {
            text.push_str(&format!("T{:02}\n", i + 1));
            let mut at: Vec<(i64, i64)> = holes
                .iter()
                .filter(|h| h.diameter_nm == *d)
                .map(|h| (h.at.1, h.at.0))
                .collect();
            at.sort_unstable();
            for (y, x) in at {
                text.push_str(&format!("X{}Y{}\n", mm(x), mm(y)));
            }
        }
        text.push_str("M30\n");
        out.push(BackDrillFile {
            side,
            depth_nm: depth,
            text,
        });
    }
    out
}

/// The name of the file of a back drill in a folder: side and depth, so a name never repeats.
fn file_name(file: &BackDrillFile) -> String {
    format!(
        "backdrill_{}_{}um.drl",
        if file.side == DrillSide::Top {
            "top"
        } else {
            "bottom"
        },
        file.depth_nm / 1000
    )
}

/// Plans the back drills of `board` and adds their files to `set` (role `BackDrill`, so the
/// manifest holds their SHA-256 sums); what the plan found wrong goes to the diagnostics of `set`.
/// Returns how many files were added. Nothing is added when the settings list no net.
pub fn add_to_set(set: &mut FabSet, board: &Board, settings: &BackDrillSettings) -> usize {
    let plan = plan(board, settings);
    set.diagnostics.extend(plan.diagnostics.iter().cloned());
    let drill_files = files(&plan);
    for file in &drill_files {
        set.files.push(FabFile {
            path: format!("layers/{}", file_name(file)),
            bytes: file.text.clone().into_bytes(),
            role: FileRole::BackDrill,
        });
    }
    drill_files.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eh3d_phoenix_board::{Layer, Net, Track, Via};
    use eh3d_phoenix_model::{Nm, ObjectId};

    const MM: i64 = 1_000_000;

    fn id(n: u32) -> Id {
        ObjectId::from_parts(1_700_000_000_000, (n & 0xfff) as u16, u64::from(n)).unwrap()
    }
    fn nm(v: i64) -> Nm {
        Nm::new(v).unwrap()
    }
    fn pt(x: i64, y: i64) -> Point {
        Point::from_nm(x, y).unwrap()
    }

    /// Four copper layers, a board 1.6 mm thick and one through via on the net `S` that a track
    /// reaches on layer 2 (the first inner layer).
    fn board() -> Board {
        let mut b = Board::default();
        for n in 1..=4u32 {
            b.layers.insert(
                id(n),
                Layer {
                    name: format!("L{n}"),
                    kind: LayerKind::Copper,
                    side: None,
                },
            );
        }
        b.copper_stack = (1..=4).map(id).collect();
        b.nets.insert(id(10), Net { name: "S".into() });
        b.nets.insert(id(11), Net { name: "X".into() });
        b.vias.insert(
            id(20),
            Via {
                net: id(10),
                at: pt(5 * MM, 5 * MM),
                drill: nm(300_000),
                diameter: nm(600_000),
                from_layer: id(1),
                to_layer: id(4),
            },
        );
        b.tracks.insert(
            id(30),
            Track {
                net: id(10),
                layer: id(2),
                width: nm(150_000),
                path: vec![Segment::Line {
                    start: pt(5 * MM, 5 * MM),
                    end: pt(9 * MM, 5 * MM),
                }],
            },
        );
        b
    }

    fn settings(extra: &str) -> BackDrillSettings {
        BackDrillSettings::parse(&format!(
            "nets = S\nboard_thickness_nm = 1600000\ncopper_z_nm = 20000 300000 1300000 1580000\n\
             residual_nm = 150000\nmin_stub_nm = 200000\noversize_nm = 200000\n{extra}"
        ))
        .unwrap()
    }

    #[test]
    fn nothing_is_planned_when_no_net_is_listed() {
        let plan = plan(&board(), &BackDrillSettings::built_in());
        assert!(plan.holes.is_empty());
        assert!(plan.diagnostics.is_empty());
    }

    #[test]
    fn the_stub_below_the_deepest_layer_is_drilled_from_the_bottom() {
        let plan = plan(&board(), &settings(""));
        // the track is on layer 2 at 0.3 mm: the stub to the bottom (1.6 mm) is 1.3 mm and the
        // drill stops 0.15 mm from the layer, 1.15 mm from the bottom surface
        let bottom: Vec<_> = plan
            .holes
            .iter()
            .filter(|h| h.side == DrillSide::Bottom)
            .collect();
        assert_eq!(bottom.len(), 1);
        assert_eq!(bottom[0].depth_nm, 1_150_000);
        assert_eq!(bottom[0].stub_before_nm, 1_300_000);
        assert_eq!(bottom[0].stub_after_nm, 150_000);
        assert_eq!(bottom[0].diameter_nm, 500_000);
        // the top stub is 0.3 mm: 0.15 mm deep from the top, and the layer is not the top one
        let top: Vec<_> = plan
            .holes
            .iter()
            .filter(|h| h.side == DrillSide::Top)
            .collect();
        assert_eq!(top.len(), 1);
        assert_eq!(top[0].depth_nm, 150_000);
    }

    #[test]
    fn a_short_stub_is_left_alone() {
        let s = BackDrillSettings {
            min_stub_nm: 400_000,
            ..settings("")
        };
        let plan = plan(&board(), &s);
        assert!(plan.holes.iter().all(|h| h.side == DrillSide::Bottom));
    }

    #[test]
    fn the_tolerance_of_the_depth_is_added_to_what_is_left() {
        let s = settings("depth_tolerance_nm = 100000\nmax_stub_after_nm = 200000\n");
        let plan = plan(&board(), &s);
        assert!(plan.holes.iter().all(|h| h.stub_after_nm == 250_000));
        assert!(plan
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some(codes::BACKDRILL_STUB)));
    }

    #[test]
    fn copper_of_another_net_in_the_way_stops_the_drill() {
        let mut b = board();
        // a track of another net on layer 3 (1.3 mm) 0.1 mm beside the via
        b.tracks.insert(
            id(31),
            Track {
                net: id(11),
                layer: id(3),
                width: nm(150_000),
                path: vec![Segment::Line {
                    start: pt(5 * MM + 400_000, 4 * MM),
                    end: pt(5 * MM + 400_000, 6 * MM),
                }],
            },
        );
        let plan = plan(&b, &settings("clearance_nm = 100000\n"));
        assert!(plan.holes.iter().all(|h| h.side != DrillSide::Bottom));
        assert!(plan
            .diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some(codes::BACKDRILL_CUTS)));
    }

    #[test]
    fn a_plane_of_another_net_with_its_clearance_does_not_stop_the_drill() {
        let mut b = board();
        // a plane on layer 3 that holds the via: it is written 0.25 mm away from its pad
        b.zones.insert(
            id(33),
            eh3d_phoenix_board::Zone {
                net: id(11),
                layer: id(3),
                outline: vec![
                    pt(0, 0),
                    pt(10 * MM, 0),
                    pt(10 * MM, 10 * MM),
                    pt(0, 10 * MM),
                ],
                clearance: nm(250_000),
                cutouts: Vec::new(),
            },
        );
        let plan_of = plan(&b, &settings("clearance_nm = 100000\n"));
        assert!(plan_of.holes.iter().any(|h| h.side == DrillSide::Bottom));
        assert!(plan_of
            .diagnostics
            .iter()
            .all(|d| d.code.as_deref() != Some(codes::BACKDRILL_CUTS)));
    }

    #[test]
    fn a_track_through_the_middle_of_the_via_counts_as_used() {
        let mut b = board();
        // on the top layer, a track that passes over the via and does not end there
        b.tracks.insert(
            id(32),
            Track {
                net: id(10),
                layer: id(1),
                width: nm(150_000),
                path: vec![Segment::Line {
                    start: pt(2 * MM, 5 * MM),
                    end: pt(8 * MM, 5 * MM),
                }],
            },
        );
        let plan = plan(&b, &settings(""));
        assert!(plan.holes.iter().all(|h| h.side != DrillSide::Top));
    }

    #[test]
    fn a_board_whose_stack_the_settings_do_not_describe_is_not_planned() {
        let s = BackDrillSettings::parse(
            "nets = S\nboard_thickness_nm = 1600000\ncopper_z_nm = 0 800000 1600000\n",
        );
        // the last layer may not be as deep as the board is thick
        assert!(s.is_err());
        let s = BackDrillSettings::parse(
            "nets = S\nboard_thickness_nm = 1600000\ncopper_z_nm = 0 800000 1500000\n",
        )
        .unwrap();
        let plan = plan(&board(), &s);
        assert!(plan.holes.is_empty());
        assert_eq!(plan.diagnostics.len(), 1);
    }

    #[test]
    fn the_files_are_one_for_each_side_and_depth_and_deterministic() {
        let plan = plan(&board(), &settings(""));
        let a = files(&plan);
        let b = files(&plan);
        assert_eq!(a, b);
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].side, DrillSide::Top);
        assert!(a[1].text.contains("T01C0.500000"));
        assert!(a[1].text.contains("X5.000000Y5.000000"));
        assert!(a[1].text.contains("to be confirmed with the maker"));
        assert!(a[1].text.starts_with("M48\n") && a[1].text.ends_with("M30\n"));
    }

    #[test]
    fn the_files_go_into_the_set_and_its_manifest() {
        let board = board();
        let mut set = FabSet {
            name: "t".to_owned(),
            writer_profile: "p".to_owned(),
            files: Vec::new(),
            diagnostics: Vec::new(),
        };
        let added = add_to_set(&mut set, &board, &settings(""));
        assert_eq!(added, 2);
        assert!(set.files.iter().all(|f| f.role == FileRole::BackDrill));
        let names: Vec<&str> = set.files.iter().map(|f| f.folder_name()).collect();
        assert_eq!(
            names,
            ["backdrill_top_150um.drl", "backdrill_bottom_1150um.drl"]
        );
        let manifest = String::from_utf8(set.manifest().unwrap()).unwrap();
        assert!(
            manifest.contains("backdrill_bottom_1150um.drl"),
            "{manifest}"
        );
        // no net listed: nothing is added
        let mut empty = set.clone();
        empty.files.clear();
        assert_eq!(
            add_to_set(&mut empty, &board, &BackDrillSettings::built_in()),
            0
        );
        assert!(empty.files.is_empty());
    }

    #[test]
    fn the_export_switch_is_off_in_the_file_of_the_program_and_strict() {
        assert!(!BackDrillSettings::built_in().on_export);
        assert!(
            BackDrillSettings::parse("on_export = yes\n")
                .unwrap()
                .on_export
        );
        assert!(
            !BackDrillSettings::parse("on_export = no\n")
                .unwrap()
                .on_export
        );
        assert!(BackDrillSettings::parse("on_export = maybe\n").is_err());
    }

    #[test]
    fn the_settings_are_strict() {
        for text in [
            "nets = S\n",
            "nets = S\nboard_thickness_nm = 5\nboard_thickness_nm = 6\n",
            "bogus = 1\n",
            "oversize_nm = -1\n",
            "nets = S\nboard_thickness_nm = 1600000\ncopper_z_nm = 5 4\n",
            "no equals\n",
        ] {
            assert!(BackDrillSettings::parse(text).is_err(), "{text}");
        }
        assert!(BackDrillSettings::parse("").unwrap().nets.is_empty());
    }
}
