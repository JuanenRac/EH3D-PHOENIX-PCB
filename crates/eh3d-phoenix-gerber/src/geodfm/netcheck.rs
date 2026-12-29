// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/geodfm/netcheck.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Opens and shorts: the copper that the Gerber files join, through the plated holes of the drill
//! files, against the nets of an IPC-D-356 netlist.
//!
//! The netlist and the files must share one origin. Slots join at their two ends only.

use std::collections::{BTreeMap, BTreeSet};

use eh3d_phoenix_ipc2581::{D356File, D356Record};

use super::more::island_at;
use super::*;

/// The name a pad on no net has in the netlist.
const UNCONNECTED: &str = "N/C";

/// The points tried round a hole.
const PROBES: usize = 16;

fn ring_probes(at: Pt, radius: f64) -> impl Iterator<Item = Pt> {
    (0..PROBES).map(move |i| {
        let a = std::f64::consts::TAU * i as f64 / PROBES as f64;
        (at.0 + radius * a.cos(), at.1 + radius * a.sin())
    })
}

struct Nodes {
    ids: BTreeMap<(usize, usize), usize>,
    parent: Vec<usize>,
}

impl Nodes {
    fn id(&mut self, layer: usize, ring: usize) -> usize {
        let next = self.parent.len();
        let id = *self.ids.entry((layer, ring)).or_insert(next);
        if id == next {
            self.parent.push(next);
        }
        id
    }

    fn join(&mut self, a: usize, b: usize) {
        let (ra, rb) = (find(&mut self.parent, a), find(&mut self.parent, b));
        self.parent[ra] = rb;
    }
}

/// The islands (layer, ring) a probe of a place touches in one layer.
fn touched(copper: &Region, at: Pt, radius: Option<f64>) -> BTreeSet<usize> {
    match radius {
        None => island_at(copper, at).map(|(i, _)| i).into_iter().collect(),
        Some(r) => ring_probes(at, r)
            .filter_map(|p| island_at(copper, p).map(|(i, _)| i))
            .collect(),
    }
}

/// A join of the layers `first..=last` (positions in `coppers`) at a place.
pub(super) struct Joint {
    pub at: Pt,
    pub drill_nm: i64,
    pub first: usize,
    pub last: usize,
}

fn net_finding(code: &'static str, layer: &str, r: &D356Record, detail: String) -> GeoFinding {
    GeoFinding {
        code,
        severity: GeoSeverity::Error,
        layer: layer.to_owned(),
        x_nm: r.x_nm,
        y_nm: r.y_nm,
        measured_nm: 0,
        limit_nm: 0,
        detail,
    }
}

/// `coppers` are in the order of the stack, the top first.
pub(super) fn compare(
    ctx: &Ctx,
    col: &mut Collector,
    coppers: &[&Side],
    joints: &[Joint],
    netlist: &D356File,
) {
    if coppers.is_empty() {
        col.skipped("", "netlist", "there is no copper layer");
        return;
    }
    let margin = mm(ctx.s.netlist_probe_nm);
    let last = coppers.len() - 1;
    let mut nodes = Nodes {
        ids: BTreeMap::new(),
        parent: Vec::new(),
    };
    for joint in joints {
        let radius = mm(joint.drill_nm) / 2.0 + margin;
        let mut first: Option<usize> = None;
        let count = (joint.last.min(last) + 1).saturating_sub(joint.first);
        for (layer, side) in coppers.iter().enumerate().skip(joint.first).take(count) {
            for ring in touched(&side.copper, joint.at, Some(radius)) {
                let id = nodes.id(layer, ring);
                match first {
                    Some(other) => nodes.join(other, id),
                    None => first = Some(id),
                }
            }
        }
    }
    // where each record lands
    let mut placed: Vec<(&D356Record, usize, usize)> = Vec::new();
    for r in &netlist.records {
        let at = (mm(r.x_nm), mm(r.y_nm));
        let layers: Vec<usize> = match r.access {
            0 if last == 0 => vec![0],
            0 => vec![0, last],
            1 => vec![0],
            // the writer of this repository says 02 for the bottom of any stack
            2 => vec![last],
            n => vec![(n as usize - 1).min(last)],
        };
        let mut found = None;
        for layer in layers {
            let side = coppers[layer];
            let radius = r.hole_nm.map(|h| mm(h) / 2.0 + margin);
            let ring = island_at(&side.copper, at)
                .map(|(i, _)| i)
                .or_else(|| touched(&side.copper, at, radius).into_iter().next());
            if let Some(ring) = ring {
                found = Some((layer, nodes.id(layer, ring)));
                break;
            }
        }
        match found {
            Some((layer, id)) => placed.push((r, layer, id)),
            None => col.push(net_finding(
                text::NET_NO_COPPER,
                "",
                r,
                format!("{} {}-{}", r.net, r.refdes, r.pin),
            )),
        }
    }
    let mut by_net: BTreeMap<&str, BTreeMap<usize, (&D356Record, usize)>> = BTreeMap::new();
    let mut by_copper: BTreeMap<usize, BTreeMap<&str, (&D356Record, usize)>> = BTreeMap::new();
    for (r, layer, id) in placed {
        let root = find(&mut nodes.parent, id);
        if r.net != UNCONNECTED {
            by_net
                .entry(r.net.as_str())
                .or_default()
                .entry(root)
                .or_insert((r, layer));
        }
        by_copper
            .entry(root)
            .or_default()
            .entry(r.net.as_str())
            .or_insert((r, layer));
    }
    for (net, groups) in by_net {
        for (r, layer) in groups.values().skip(1) {
            col.push(net_finding(
                text::NET_OPEN,
                &coppers[*layer].name,
                r,
                format!("{net} ({}-{})", r.refdes, r.pin),
            ));
        }
    }
    for nets in by_copper.values() {
        if nets.len() < 2 {
            continue;
        }
        let Some((r, layer)) = nets.values().next_back() else {
            continue;
        };
        let names: Vec<&str> = nets.keys().copied().take(8).collect();
        col.push(net_finding(
            text::NET_SHORT,
            &coppers[*layer].name,
            r,
            names.join(" + "),
        ));
    }
}
