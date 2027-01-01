// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-autoroute/src/engine.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The run: the connections of the ratsnest, in the order of the settings, each searched on the
//! grid; a connection that finds no way is searched again through the copper of the other nets,
//! and the nets it crosses are torn up and put back in the queue (rip-up and reroute), within the
//! limits of the settings. Then the result goes to [`crate::plan`] to be judged by the rules.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

mod couple;
#[cfg(test)]
mod snap_tests;

pub use couple::PairSpec;

use eh3d_phoenix_board::connectivity::Item;
use eh3d_phoenix_board::via_span_for;
use eh3d_phoenix_board::{ArcSettings, Board, Id, PadShape};
use eh3d_phoenix_model::Point;
use eh3d_phoenix_route::{
    copper_layers, item_label, ratsnest, track_width, via_size, via_size_for,
};
use eh3d_phoenix_route::{RouteSettings, RuleContext};

use crate::codes::{
    AutorouteError, BOARD_NOT_ROUTABLE, EXPANSION_LIMIT, GRID_TOO_LARGE, LAYER_UNKNOWN, NET_LIMIT,
    NET_SETTING_UNUSED, NET_UNKNOWN, NO_PATH, NO_TERMINAL, PAIR_MANY_LAYERS, PAIR_UNCOUPLED,
    PAIR_WITH_VIA, REJECTED_BY_RULES, RIPUP_LIMIT, TOO_MANY_CONNECTIONS, VIA_SNAPPED,
};
use crate::config::{AutorouteConfig, NetOrder, DEFAULT_WEIGHT};
use crate::fast::Fast;
use crate::geom::{half_up, isqrt_ceil, pair, turn, P};
use crate::obstacles::{build, BuildParams, Obs, Spec, ViaSpec, World};
use crate::plan::{
    finish, AutoroutePlan, NetOutcome, NetStats, PlannedTrack, PlannedVia, Totals, Unrouted,
};
use crate::search::{search, stub_len, terminals, Endpoint, Found, Grid, Job, Miss, Terminal};

/// What to route: the nets and the layers, by name. Empty means all of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    /// The names of the nets; empty for every net with an open connection.
    pub nets: Vec<String>,
    /// The names of the copper layers the tracks may use; empty for all of them.
    pub layers: Vec<String>,
}

struct NetInfo {
    id: Id,
    name: String,
    width: i64,
    gap: i64,
    drill: i64,
    diameter: i64,
    /// The span and the sizes of the via of every change between two layers of the stack, by the
    /// two layers with the upper one first.
    vias: ViaChoices,
}

/// The layers a via spans, its drill and its pad diameter.
pub(crate) type ViaChoices = std::collections::HashMap<(usize, usize), (usize, usize, i64, i64)>;

struct Conn {
    net: usize,
    a: Endpoint,
    b: Endpoint,
    a_label: String,
    b_label: String,
    len: i64,
}

struct Run {
    layer: usize,
    pts: Vec<P>,
}

struct ViaItem {
    at: P,
    lo: usize,
    hi: usize,
    drill: i64,
    diameter: i64,
}

struct Assembled {
    runs: Vec<Run>,
    vias: Vec<ViaItem>,
    nodes: Vec<(usize, i64, i64)>,
    /// How many existing vias off the grid the route joins by a short piece.
    snapped: usize,
}

/// An existing via of a net that is within reach of a node of the grid.
struct NearVia {
    dist2: i128,
    id: Id,
    net: usize,
    node: (i64, i64),
    at: P,
    span: (usize, usize),
}

/// For each net, the vias of it by node of the grid, with the first and the last place in the
/// copper stack they join.
type ViaSpans = Vec<HashMap<(i64, i64), (usize, usize)>>;

/// For each net, where a via really is when it is not on its node of the grid.
type ViaOffsets = Vec<HashMap<(i64, i64), P>>;

/// The vias of each net (`ids`, sorted) that are already on the board and can be used as a free
/// change of layer: the ones on a node of the grid and, when `reach` is more than 0, the ones at
/// most `reach` nanometres from the nearest node. Of several vias for one node the nearest to it
/// is kept, then the one with the lowest id.
fn index_vias(
    board: &Board,
    ids: &[Id],
    grid: &Grid,
    copper: &[Id],
    reach: i64,
) -> (ViaSpans, ViaOffsets) {
    let mut free_vias: ViaSpans = vec![HashMap::new(); ids.len()];
    let mut via_off: ViaOffsets = vec![HashMap::new(); ids.len()];
    let limit = i128::from(reach) * i128::from(reach);
    let mut near: Vec<NearVia> = Vec::new();
    for (id, via) in &board.vias {
        let Ok(n) = ids.binary_search(&via.net) else {
            continue;
        };
        let at = pair(via.at);
        let (dx, dy) = (at.0 - grid.ox, at.1 - grid.oy);
        let ix = (dx + grid.pitch / 2).div_euclid(grid.pitch);
        let iy = (dy + grid.pitch / 2).div_euclid(grid.pitch);
        if ix < 0 || iy < 0 || ix >= grid.nx || iy >= grid.ny {
            continue;
        }
        let node = grid.point(ix, iy);
        let (ex, ey) = (i128::from(at.0 - node.0), i128::from(at.1 - node.1));
        let dist2 = ex * ex + ey * ey;
        if dist2 > limit {
            continue;
        }
        let ends = [via.from_layer, via.to_layer].map(|l| copper.iter().position(|c| *c == l));
        if let [Some(a), Some(b)] = ends {
            near.push(NearVia {
                dist2,
                id: *id,
                net: n,
                node: (ix, iy),
                at,
                span: (a.min(b), a.max(b)),
            });
        }
    }
    near.sort_by_key(|v| (v.dist2, v.id));
    for v in &near {
        if free_vias[v.net].contains_key(&v.node) {
            continue;
        }
        free_vias[v.net].insert(v.node, v.span);
        if v.dist2 > 0 {
            via_off[v.net].insert(v.node, v.at);
        }
    }
    (free_vias, via_off)
}

/// The way from a node of the grid to a via near it, the node left out: one piece when they share
/// a coordinate, else a step along x and a step along y (both along an axis).
fn dogleg(node: P, via: P) -> Vec<P> {
    if node.0 == via.0 || node.1 == via.1 {
        vec![via]
    } else {
        vec![(via.0, node.1), via]
    }
}

struct Routed {
    assembled: Assembled,
    handles: Vec<(usize, usize)>,
}

enum Attempt {
    Found(Found, Vec<Terminal>, Vec<Terminal>),
    Missed(&'static str, String),
}

struct Engine<'a> {
    cfg: &'a AutorouteConfig,
    grid: Grid,
    slots: Vec<usize>,
    world: World,
    nets: Vec<NetInfo>,
    conns: Vec<Conn>,
    routed: Vec<Option<Routed>>,
    history: Fast<(usize, i64, i64), u32>,
    /// For each net, the vias of it that are on the board and sit on a node of the grid.
    free_vias: ViaSpans,
    /// For each net, where those vias really are when that is not the node itself.
    via_off: ViaOffsets,
    drill_gap: i64,
    expansions: u64,
    ripups: u32,
    /// The weight of each net in percent.
    weights: Vec<i64>,
    /// The nodes the searches for each net have expanded.
    net_exp: Vec<u64>,
    /// The limit of expanded nodes of each net (0: none).
    net_limit: Vec<u64>,
    /// True while a pass looks for a cheaper way: a step against the preferred direction of its
    /// layer then costs no more than any other, because everything is routed already.
    relaxed: bool,
    /// True while room is made for the connections that are left.
    rescuing: bool,
}

/// The length of the tracks of a route.
fn length_of(route: &Assembled) -> i64 {
    route.runs.iter().map(|r| stub_len(&r.pts)).sum()
}

/// The corners of the tracks of a route.
fn corners_of(route: &Assembled) -> usize {
    route
        .runs
        .iter()
        .map(|r| r.pts.len().saturating_sub(2))
        .sum()
}

/// Removes the middle point of three that are on one line and the repeated points.
fn simplify(points: &[P]) -> Vec<P> {
    let mut out: Vec<P> = Vec::new();
    for p in points {
        if out.last() == Some(p) {
            continue;
        }
        while out.len() >= 2 && turn(out[out.len() - 2], out[out.len() - 1], *p) == 0 {
            out.pop();
        }
        // a piece that goes out and comes back leaves the point it came from, once
        if out.last() == Some(p) {
            continue;
        }
        out.push(*p);
    }
    out
}

fn assemble(
    found: &Found,
    sources: &[Terminal],
    targets: &[Terminal],
    slots: &[usize],
    grid: &Grid,
    free_vias: &HashMap<(i64, i64), (usize, usize)>,
    off_grid: &HashMap<(i64, i64), P>,
) -> Assembled {
    let first = found.nodes[0];
    let mut runs: Vec<Run> = Vec::new();
    let mut vias: Vec<ViaItem> = Vec::new();
    let mut snapped = 0_usize;
    let mut current = Run {
        layer: slots[first.slot],
        pts: sources[found.src].stub.clone(),
    };
    for w in found.nodes.windows(2) {
        let (a, b) = (w[0], w[1]);
        let at = grid.point(b.ix, b.iy);
        if a.slot == b.slot {
            current.pts.push(at);
        } else {
            let (x, y) = (slots[a.slot], slots[b.slot]);
            // a via of the net that is already there is not put down again
            let there = free_vias
                .get(&(a.ix, a.iy))
                .is_some_and(|&(lo, hi)| (lo..=hi).contains(&x) && (lo..=hi).contains(&y));
            if !there {
                // the span and the sizes of the via are set by the engine, which knows them
                vias.push(ViaItem {
                    at: grid.point(a.ix, a.iy),
                    lo: x.min(y),
                    hi: x.max(y),
                    drill: 0,
                    diameter: 0,
                });
            }
            // a via that is not on the node is joined to it by a short piece on both layers
            let mut start = vec![at];
            if let Some(&via_at) = off_grid.get(&(a.ix, a.iy)).filter(|_| there) {
                let way = dogleg(at, via_at);
                current.pts.extend_from_slice(&way);
                start = way.iter().rev().copied().collect();
                start.push(at);
                snapped += 1;
            }
            runs.push(current);
            current = Run {
                layer: slots[b.slot],
                pts: start,
            };
        }
    }
    let tail: Vec<P> = targets[found.dst]
        .stub
        .iter()
        .rev()
        .skip(1)
        .copied()
        .collect();
    current.pts.extend(tail);
    runs.push(current);
    let runs: Vec<Run> = runs
        .into_iter()
        .map(|r| Run {
            layer: r.layer,
            pts: simplify(&r.pts),
        })
        .filter(|r| r.pts.len() >= 2)
        .collect();
    Assembled {
        runs,
        vias,
        nodes: found.nodes.iter().map(|n| (n.slot, n.ix, n.iy)).collect(),
        snapped,
    }
}

impl Engine<'_> {
    /// The route of a search as runs of tracks and vias.
    fn assembled(
        &self,
        c: usize,
        found: &Found,
        sources: &[Terminal],
        targets: &[Terminal],
    ) -> Assembled {
        let net = self.conns[c].net;
        let mut out = assemble(
            found,
            sources,
            targets,
            &self.slots,
            &self.grid,
            &self.free_vias[net],
            &self.via_off[net],
        );
        for via in &mut out.vias {
            *via = self.via_item(net, via.at, via.lo, via.hi);
        }
        out
    }

    /// What a route costs in nanometres of track: its length, its vias and its corners, the last
    /// two with the weight of the net.
    fn cost(&self, c: usize, route: &Assembled) -> i64 {
        let weight = self.weights[self.conns[c].net];
        let via = self.cfg.via_penalty_nm * weight / DEFAULT_WEIGHT;
        let corner = self.cfg.corner_penalty_nm * weight / DEFAULT_WEIGHT;
        length_of(route)
            .saturating_add(via.saturating_mul(route.vias.len() as i64))
            .saturating_add(corner.saturating_mul(corners_of(route) as i64))
    }

    /// True when there is nothing worth looking for again: no more vias than the ends need, at
    /// most two corners and a length within a step of the grid of the shortest way there is.
    fn is_direct(&self, c: usize, route: &Assembled) -> bool {
        let conn = &self.conns[c];
        let apart = !conn.a.slots.iter().any(|s| conn.b.slots.contains(s));
        let (dx, dy) = (
            (conn.a.at.0 - conn.b.at.0).abs(),
            (conn.a.at.1 - conn.b.at.1).abs(),
        );
        let shortest = if self.cfg.diagonal {
            dx.max(dy) + dx.min(dy) * 414 / 1000
        } else {
            dx + dy
        };
        route.vias.len() <= usize::from(apart)
            && corners_of(route) <= 2
            && length_of(route) <= shortest.saturating_add(self.grid.pitch)
    }

    /// Routes a connection again with all the others in place and keeps the way that costs less;
    /// true when it changed.
    fn improve(&mut self, c: usize) -> bool {
        let Some(old) = self.routed[c].take() else {
            return false;
        };
        for (layer, id) in &old.handles {
            self.world.take(*layer, *id);
        }
        // what was torn up during the run does not count against a place any more
        let history = std::mem::take(&mut self.history);
        self.relaxed = true;
        let attempt = self.attempt(c, false);
        self.relaxed = false;
        self.history = history;
        if let Attempt::Found(found, sources, targets) = attempt {
            let new = self.assembled(c, &found, &sources, &targets);
            if self.cost(c, &new) < self.cost(c, &old.assembled) {
                self.commit(c, new);
                return true;
            }
        }
        self.commit(c, old.assembled);
        false
    }

    /// The passes after the run: the routes that could be better are routed again, and the
    /// connections that found no way are tried once more in the room that is there now. The
    /// connections of `kept` stay as they are.
    fn optimise(
        &mut self,
        order: &[usize],
        kept: &BTreeSet<usize>,
        failures: &mut BTreeMap<usize, (&'static str, String)>,
    ) {
        let mut moved = self.ripups > 0;
        for _ in 0..self.cfg.optimize_passes {
            let mut changed = false;
            for &c in order {
                if self.expansions >= self.cfg.max_expansions_total {
                    return;
                }
                let worth = !kept.contains(&c)
                    && self.routed[c]
                        .as_ref()
                        .is_some_and(|r| !self.is_direct(c, &r.assembled));
                if worth && self.improve(c) {
                    changed = true;
                }
            }
            moved |= changed;
            if !changed {
                break;
            }
        }
        if self.cfg.optimize_passes == 0 || !moved {
            return;
        }
        for &c in order {
            let again = failures
                .get(&c)
                .is_some_and(|(code, _)| *code == NO_PATH || *code == RIPUP_LIMIT);
            if !again || self.expansions >= self.cfg.max_expansions_total {
                continue;
            }
            if let Attempt::Found(found, sources, targets) = self.attempt(c, false) {
                let new = self.assembled(c, &found, &sources, &targets);
                self.commit(c, new);
                failures.remove(&c);
            }
        }
    }

    fn spec(&self, net: usize) -> Spec {
        let info = &self.nets[net];
        Spec {
            net: info.id,
            half: half_up(info.width),
            gap: info.gap,
        }
    }

    fn via_spec(&self, net: usize) -> ViaSpec {
        let info = &self.nets[net];
        ViaSpec {
            half: half_up(info.diameter),
            drill_half: half_up(info.drill),
            drill_gap: self.drill_gap,
            in_pad: self.cfg.via_in_pad,
        }
    }

    /// The via of a net that changes between the layers `a` and `b` of the stack, with its span
    /// and its sizes.
    fn via_item(&self, net: usize, at: P, a: usize, b: usize) -> ViaItem {
        let info = &self.nets[net];
        let (lo, hi) = (a.min(b), a.max(b));
        let (lo, hi, drill, diameter) =
            info.vias
                .get(&(lo, hi))
                .copied()
                .unwrap_or((lo, hi, info.drill, info.diameter));
        ViaItem {
            at,
            lo,
            hi,
            drill,
            diameter,
        }
    }

    /// The largest via a net may take, for the places that must hold any of them.
    fn widest_via(&self, net: usize) -> ViaSpec {
        let mut spec = self.via_spec(net);
        for &(_, _, drill, diameter) in self.nets[net].vias.values() {
            spec.half = spec.half.max(half_up(diameter));
            spec.drill_half = spec.drill_half.max(half_up(drill));
        }
        spec
    }

    /// The spans of a net for a search of one circle around the two vias of a pair.
    fn pair_spans(&self, net: usize, around: ViaSpec) -> ViaChoices {
        self.nets[net]
            .vias
            .iter()
            .map(|(k, &(lo, hi, _, _))| (*k, (lo, hi, 2 * around.drill_half, 2 * around.half)))
            .collect()
    }

    /// One search for a connection, through the copper of the other nets or not.
    fn attempt(&mut self, c: usize, soft: bool) -> Attempt {
        let net = self.conns[c].net;
        let spec = self.spec(net);
        let via = self.via_spec(net);
        let (a, b) = (self.conns[c].a.clone(), self.conns[c].b.clone());
        let labels = (self.conns[c].a_label.clone(), self.conns[c].b_label.clone());
        for (end, label) in [(&a, &labels.0), (&b, &labels.1)] {
            if end.slots.is_empty() {
                return Attempt::Missed(
                    NO_TERMINAL,
                    format!("{label} is on no layer that may be used"),
                );
            }
        }
        let sources = terminals(
            &self.world,
            &self.grid,
            self.cfg,
            &self.slots,
            &a,
            &spec,
            soft,
        );
        if sources.is_empty() {
            return Attempt::Missed(NO_TERMINAL, format!("no free place near {}", labels.0));
        }
        let targets = terminals(
            &self.world,
            &self.grid,
            self.cfg,
            &self.slots,
            &b,
            &spec,
            soft,
        );
        if targets.is_empty() {
            return Attempt::Missed(NO_TERMINAL, format!("no free place near {}", labels.1));
        }
        let remaining = self
            .cfg
            .max_expansions_total
            .saturating_sub(self.expansions);
        // the vias and the corners of a net of more weight cost more
        let base: &AutorouteConfig = self.cfg;
        let weight = self.weights[net];
        let scaled;
        let cfg: &AutorouteConfig = if weight == DEFAULT_WEIGHT && !self.relaxed {
            base
        } else {
            scaled = AutorouteConfig {
                via_penalty_nm: base.via_penalty_nm * weight / DEFAULT_WEIGHT,
                corner_penalty_nm: base.corner_penalty_nm * weight / DEFAULT_WEIGHT,
                wrong_way_percent: if self.relaxed {
                    0
                } else {
                    base.wrong_way_percent
                },
                ..base.clone()
            };
            &scaled
        };
        // a search that makes room for a connection that is left has a limit of its own
        let own = if self.rescuing {
            base.rescue_search_expansions
        } else {
            u64::MAX
        };
        let shared = base.max_expansions_per_search.min(remaining).min(own);
        let net_left = match self.net_limit[net] {
            0 => u64::MAX,
            limit => limit.saturating_sub(self.net_exp[net]),
        };
        let result = {
            let job = Job {
                vias: &self.nets[net].vias,
                world: &self.world,
                grid: &self.grid,
                cfg,
                spec,
                via,
                slots: &self.slots,
                sources: &sources,
                targets: &targets,
                soft,
                history: &self.history,
                limit: shared.min(net_left),
                free_vias: &self.free_vias[net],
            };
            search(&job)
        };
        match result {
            Ok(found) => {
                self.expansions += found.expansions;
                self.net_exp[net] += found.expansions;
                Attempt::Found(found, sources, targets)
            }
            Err(Miss::Exhausted(n)) => {
                self.expansions += n;
                self.net_exp[net] += n;
                Attempt::Missed(NO_PATH, format!("no way after {n} expanded nodes"))
            }
            Err(Miss::Limit(n)) => {
                self.expansions += n;
                self.net_exp[net] += n;
                if net_left < shared {
                    let limit = self.net_limit[net];
                    return Attempt::Missed(
                        NET_LIMIT,
                        format!("the net reached its limit of {limit} expanded nodes"),
                    );
                }
                Attempt::Missed(EXPANSION_LIMIT, format!("stopped after {n} expanded nodes"))
            }
        }
    }

    /// The nets of the run that an assembled route would cross.
    fn crossing(&self, c: usize, route: &Assembled) -> BTreeSet<Id> {
        let net = self.conns[c].net;
        let spec = self.spec(net);
        let mut out = BTreeSet::new();
        for run in &route.runs {
            for w in run.pts.windows(2) {
                self.world.blockers(run.layer, w[0], w[1], &spec, &mut out);
            }
        }
        for v in &route.vias {
            let on_copper = Spec {
                half: half_up(v.diameter),
                ..spec
            };
            let hole = Spec {
                half: half_up(v.drill),
                gap: self.drill_gap,
                ..spec
            };
            for layer in v.lo..=v.hi {
                self.world.blockers(layer, v.at, v.at, &on_copper, &mut out);
            }
            self.world
                .blockers(self.world.copper_layers(), v.at, v.at, &hole, &mut out);
        }
        out
    }

    /// Puts a route down as obstacles.
    fn commit(&mut self, c: usize, assembled: Assembled) {
        let net = self.conns[c].net;
        let spec = self.spec(net);
        let via = self.via_spec(net);
        let mut handles: Vec<(usize, usize)> = Vec::new();
        for run in &assembled.runs {
            for w in run.pts.windows(2) {
                let obs = Obs::piece(spec.net, w[0], w[1], spec.half, spec.gap);
                handles.push((run.layer, self.world.put(run.layer, obs)));
            }
        }
        let holes = self.world.copper_layers();
        for v in &assembled.vias {
            for layer in v.lo..=v.hi {
                let obs = Obs::round(Some(spec.net), v.at, half_up(v.diameter), spec.gap);
                handles.push((layer, self.world.put(layer, obs)));
            }
            let mut hole = Obs::round(Some(spec.net), v.at, half_up(v.drill), via.drill_gap);
            hole.hole = true;
            handles.push((holes, self.world.put(holes, hole)));
        }
        self.routed[c] = Some(Routed { assembled, handles });
    }

    /// Takes a route away and remembers where it was.
    fn rip(&mut self, c: usize) {
        let Some(assembled) = self.remove(c) else {
            return;
        };
        for (slot, ix, iy) in assembled.nodes {
            *self.history.entry((slot, ix, iy)).or_insert(0) += 1;
        }
    }

    /// Takes a route away and hands it back.
    fn remove(&mut self, c: usize) -> Option<Assembled> {
        let routed = self.routed[c].take()?;
        for (layer, id) in routed.handles {
            self.world.take(layer, id);
        }
        Some(routed.assembled)
    }

    /// The connections whose copper is in the way of an assembled route: only the routes that
    /// really are in it, not every route of their nets.
    fn blocking(&self, c: usize, route: &Assembled) -> Vec<usize> {
        let net = self.conns[c].net;
        let spec = self.spec(net);
        let holes = self.world.copper_layers();
        let in_way = |layer: usize, id: usize| -> bool {
            let track = route
                .runs
                .iter()
                .filter(|run| run.layer == layer)
                .any(|run| {
                    run.pts
                        .windows(2)
                        .any(|w| self.world.hits(layer, id, w[0], w[1], &spec))
                });
            track
                || route.vias.iter().any(|v| {
                    let on_copper = Spec {
                        half: half_up(v.diameter),
                        ..spec
                    };
                    let hole = Spec {
                        half: half_up(v.drill),
                        gap: self.drill_gap,
                        ..spec
                    };
                    if layer == holes {
                        self.world.hits(layer, id, v.at, v.at, &hole)
                    } else {
                        (v.lo..=v.hi).contains(&layer)
                            && self.world.hits(layer, id, v.at, v.at, &on_copper)
                    }
                })
        };
        (0..self.conns.len())
            .filter(|k| {
                *k != c
                    && self.routed[*k]
                        .as_ref()
                        .is_some_and(|r| r.handles.iter().any(|(l, id)| in_way(*l, *id)))
            })
            .collect()
    }

    /// Makes room for one connection that is left: it is routed through the routes in its way,
    /// which are torn up and routed again, and so on for what they cross in turn. The change is
    /// kept only when every connection that was torn up found a way again, so that it can only
    /// add a connection. The number of routes torn up, or `None` when nothing changed; the
    /// connections that have another route are added to `moved`.
    fn make_room(
        &mut self,
        c: usize,
        kept: &BTreeSet<usize>,
        moved: &mut BTreeSet<usize>,
    ) -> Option<u32> {
        let mut originals: Vec<(usize, Assembled)> = Vec::new();
        let mut placed: BTreeSet<usize> = BTreeSet::new();
        let mut todo: VecDeque<usize> = VecDeque::from([c]);
        let mut torn = 0_u32;
        while let Some(x) = todo.pop_front() {
            if let Attempt::Found(found, sources, targets) = self.attempt(x, false) {
                let new = self.assembled(x, &found, &sources, &targets);
                self.commit(x, new);
                placed.insert(x);
                continue;
            }
            let Attempt::Found(found, sources, targets) = self.attempt(x, true) else {
                todo.push_front(x);
                break;
            };
            let new = self.assembled(x, &found, &sources, &targets);
            let victims = self.blocking(x, &new);
            let count = u32::try_from(victims.len()).unwrap_or(u32::MAX);
            if victims.is_empty()
                || torn.saturating_add(count) > self.cfg.rescue_rips
                || victims.iter().any(|v| *v == c || kept.contains(v))
            {
                todo.push_front(x);
                break;
            }
            torn += count;
            for v in victims {
                let Some(assembled) = self.remove(v) else {
                    continue;
                };
                for node in &assembled.nodes {
                    *self.history.entry(*node).or_insert(0) += 1;
                }
                // a route made by this chain is only thrown away: its first one is kept already
                if !placed.remove(&v) {
                    originals.push((v, assembled));
                }
                todo.push_back(v);
            }
            self.commit(x, new);
            placed.insert(x);
        }
        if todo.is_empty() {
            moved.extend(placed);
            return Some(torn);
        }
        for x in placed {
            self.remove(x);
        }
        for (k, assembled) in originals {
            self.commit(k, assembled);
        }
        None
    }

    /// The passes that make room for the connections that are left, within the limits of the
    /// settings; the connections that have another route after them.
    fn rescue(
        &mut self,
        order: &[usize],
        kept: &BTreeSet<usize>,
        failures: &mut BTreeMap<usize, (&'static str, String)>,
    ) -> BTreeSet<usize> {
        let mut moved = BTreeSet::new();
        if self.cfg.max_ripup_iterations == 0 || self.cfg.rescue_rips == 0 {
            return moved;
        }
        let start = self.expansions;
        for _ in 0..self.cfg.rescue_passes {
            let left: Vec<usize> = order
                .iter()
                .copied()
                .filter(|c| {
                    failures.get(c).is_some_and(|(code, _)| {
                        *code == NO_PATH || *code == RIPUP_LIMIT || *code == NO_TERMINAL
                    }) && !kept.contains(c)
                })
                .collect();
            if left.is_empty() {
                break;
            }
            for c in left {
                if self.expansions >= self.cfg.max_expansions_total
                    || self.expansions - start >= self.cfg.rescue_max_expansions
                {
                    return moved;
                }
                if let Some(torn) = self.make_room(c, kept, &mut moved) {
                    self.ripups = self.ripups.saturating_add(torn);
                    failures.remove(&c);
                }
            }
        }
        moved
    }

    /// One look for a cheaper way at each of the routes that making room changed.
    fn polish(&mut self, order: &[usize], moved: &BTreeSet<usize>) {
        if self.cfg.optimize_passes == 0 {
            return;
        }
        for &c in order.iter().filter(|c| moved.contains(c)) {
            if self.expansions >= self.cfg.max_expansions_total {
                return;
            }
            let worth = self.routed[c]
                .as_ref()
                .is_some_and(|r| !self.is_direct(c, &r.assembled));
            if worth {
                self.improve(c);
            }
        }
    }
}

fn find_net(board: &Board, name: &str) -> Option<Id> {
    board
        .nets
        .iter()
        .find(|(_, net)| net.name == name)
        .map(|(id, _)| *id)
}

/// The routing slots of the end of a connection: the layers it is on that the run may use.
fn end_of(board: &Board, item: Item, at: Point, slots: &[usize], copper: &[Id]) -> Endpoint {
    let index_of = |layer: Id| copper.iter().position(|l| *l == layer);
    let slot_of = |stack: usize| slots.iter().position(|s| *s == stack);
    let mut on: Vec<usize> = Vec::new();
    let mut extent = 0_i64;
    match item {
        Item::Pad(pad_ref) => {
            let pad = board
                .components
                .get(&pad_ref.component)
                .and_then(|c| board.footprints.get(&c.footprint))
                .and_then(|f| f.pads.get(&pad_ref.pad));
            if let Some(pad) = pad {
                if pad.drill.is_some() {
                    on = (0..slots.len()).collect();
                } else {
                    on = pad
                        .layers
                        .iter()
                        .filter_map(|l| index_of(*l))
                        .filter_map(slot_of)
                        .collect();
                }
                extent = match pad.envelope() {
                    PadShape::Circle { diameter } => half_up(diameter.get()),
                    PadShape::Rect { width, height } | PadShape::Oblong { width, height } => {
                        let (w, h) = (i128::from(width.get()), i128::from(height.get()));
                        i64::try_from(isqrt_ceil(w * w + h * h) / 2 + 1).unwrap_or(0)
                    }
                };
            }
        }
        Item::Via(id) => {
            if let Some(via) = board.vias.get(&id) {
                for layer in board.via_layers(via) {
                    if let Some(slot) = index_of(layer).and_then(slot_of) {
                        on.push(slot);
                    }
                }
            }
        }
        Item::Track(id) => {
            if let Some(track) = board.tracks.get(&id) {
                on.extend(index_of(track.layer).and_then(slot_of));
            }
        }
        Item::Zone(id) => {
            if let Some(zone) = board.zones.get(&id) {
                on.extend(index_of(zone.layer).and_then(slot_of));
            }
        }
    }
    on.sort_unstable();
    on.dedup();
    Endpoint {
        at: pair(at),
        slots: on,
        extent,
    }
}

fn failure(outcome_net: &NetInfo, conn: &Conn, code: &'static str, detail: String) -> Unrouted {
    Unrouted {
        net: outcome_net.name.clone(),
        from: conn.a_label.clone(),
        to: conn.b_label.clone(),
        code,
        detail,
    }
}

/// Routes the open connections of a board and returns the plan.
pub fn autoroute(
    board: &Board,
    ctx: &RuleContext,
    route: &RouteSettings,
    cfg: &AutorouteConfig,
    request: &Request,
) -> Result<AutoroutePlan, AutorouteError> {
    autoroute_with_pairs(board, ctx, route, cfg, request, &[])
}

/// Routes the open connections of a board like [`autoroute`], and each differential pair of
/// `pairs` as two coupled tracks side by side when there is room for them (one connection for
/// each net, a layer that the four pads share, no change of layer); a pair that cannot be coupled
/// is routed as two ordinary nets and the report says why (`PHOENIX-AROUTE-017`).
pub fn autoroute_with_pairs(
    board: &Board,
    ctx: &RuleContext,
    route: &RouteSettings,
    cfg: &AutorouteConfig,
    request: &Request,
    pairs: &[PairSpec],
) -> Result<AutoroutePlan, AutorouteError> {
    let first = route_once(board, ctx, route, cfg, request, pairs)?;
    if cfg.refine_grid_nm <= 0
        || cfg.refine_grid_nm >= cfg.grid_nm
        || first.report.unrouted.is_empty()
    {
        return Ok(first);
    }
    // the connections that are left are tried again, on the board with the first routes, on the
    // finer grid and on the nets that have them
    let mut nets: Vec<String> = first
        .report
        .unrouted
        .iter()
        .map(|u| u.net.clone())
        .collect();
    nets.sort();
    nets.dedup();
    let fine = AutorouteConfig {
        grid_nm: cfg.refine_grid_nm,
        refine_grid_nm: 0,
        ..cfg.clone()
    };
    let again = Request {
        nets,
        layers: request.layers.clone(),
    };
    match route_once(&first.board_after, ctx, route, &fine, &again, &[]) {
        Ok(second) => Ok(first.with_refinement(second, cfg.refine_grid_nm)),
        Err(error) => {
            let mut first = first;
            first.report.notes.push(format!(
                "the second pass on a grid of {} nm could not be made: {}",
                cfg.refine_grid_nm, error.detail
            ));
            Ok(first)
        }
    }
}

/// One run of the search on the grid of the settings.
fn route_once(
    board: &Board,
    ctx: &RuleContext,
    route: &RouteSettings,
    cfg: &AutorouteConfig,
    request: &Request,
    pairs: &[PairSpec],
) -> Result<AutoroutePlan, AutorouteError> {
    let copper = copper_layers(board);
    if board.outline.len() < 3 || copper.is_empty() {
        return Err(AutorouteError::new(
            BOARD_NOT_ROUTABLE,
            "the board needs a closed outline and a copper layer",
        ));
    }
    let mut slots: Vec<usize> = Vec::new();
    if request.layers.is_empty() {
        slots = (0..copper.len()).collect();
    } else {
        for name in &request.layers {
            let found = copper
                .iter()
                .position(|l| board.layers.get(l).is_some_and(|layer| layer.name == *name));
            match found {
                Some(index) => slots.push(index),
                None => {
                    return Err(AutorouteError::new(
                        LAYER_UNKNOWN,
                        format!("no copper layer named {name}"),
                    ));
                }
            }
        }
        slots.sort_unstable();
        slots.dedup();
    }
    let wanted: Option<BTreeSet<Id>> = if request.nets.is_empty() {
        None
    } else {
        let mut set = BTreeSet::new();
        for name in &request.nets {
            match find_net(board, name) {
                Some(id) => {
                    set.insert(id);
                }
                None => {
                    return Err(AutorouteError::new(
                        NET_UNKNOWN,
                        format!("no net named {name}"),
                    ));
                }
            }
        }
        Some(set)
    };
    let lines =
        ratsnest(board, route).map_err(|e| AutorouteError::new(TOO_MANY_CONNECTIONS, e.detail))?;
    let lines: Vec<_> = lines
        .into_iter()
        .filter(|l| wanted.as_ref().is_none_or(|set| set.contains(&l.net)))
        .collect();
    if lines.len() > cfg.max_connections {
        return Err(AutorouteError::new(
            TOO_MANY_CONNECTIONS,
            format!(
                "{} connections, the limit max_connections is {}",
                lines.len(),
                cfg.max_connections
            ),
        ));
    }
    // the grid
    let polygon = board.outline_polygon(&ArcSettings::current());
    let xs: Vec<i64> = polygon.iter().map(|p| p.x_nm.get()).collect();
    let ys: Vec<i64> = polygon.iter().map(|p| p.y_nm.get()).collect();
    let (min_x, max_x) = (
        xs.iter().copied().min().unwrap_or(0),
        xs.iter().copied().max().unwrap_or(0),
    );
    let (min_y, max_y) = (
        ys.iter().copied().min().unwrap_or(0),
        ys.iter().copied().max().unwrap_or(0),
    );
    let pitch = cfg.grid_nm;
    let ox = min_x.div_euclid(pitch) * pitch;
    let oy = min_y.div_euclid(pitch) * pitch;
    let grid = Grid {
        ox,
        oy,
        pitch,
        nx: (max_x - ox) / pitch + 1,
        ny: (max_y - oy) / pitch + 1,
    };
    let nodes = (grid.nx as u64)
        .saturating_mul(grid.ny as u64)
        .saturating_mul(slots.len() as u64);
    if nodes > cfg.max_nodes {
        return Err(AutorouteError::new(
            GRID_TOO_LARGE,
            format!(
                "{nodes} nodes at {pitch} nm, the limit max_nodes is {}",
                cfg.max_nodes
            ),
        ));
    }
    // the nets
    let rules = &ctx.rules;
    let base_gap = rules
        .min_clearance
        .get()
        .max(rules.connect_tolerance.get() + 1)
        + route.clearance_margin_nm;
    let edge_gap = rules.min_edge_clearance.get().max(base_gap);
    let mut net_gap: BTreeMap<Id, i64> = BTreeMap::new();
    for (id, net) in &board.nets {
        let class = ctx
            .classes
            .class_of(&net.name)
            .map_or(0, |c| c.min_clearance.get());
        if class > base_gap {
            net_gap.insert(*id, class);
        }
    }
    let params = BuildParams {
        base_gap,
        edge_gap,
        zones_block: cfg.zones_block,
        net_gap: &net_gap,
        drill_gap: rules.min_drill_spacing.get(),
    };
    let world = build(board, &copper, &params, pitch * 8)?;
    let mut ids: Vec<Id> = lines.iter().map(|l| l.net).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut nets: Vec<NetInfo> = Vec::new();
    for id in &ids {
        let name = board
            .nets
            .get(id)
            .map(|n| n.name.clone())
            .unwrap_or_default();
        let (drill, diameter) = via_size(ctx, route, &name);
        let mut vias = ViaChoices::new();
        for a in 0..copper.len() {
            for b in a + 1..copper.len() {
                let (lo, hi) = via_span_for(&route.via_pairs, copper.len(), a, b);
                let (drill, diameter) = via_size_for(ctx, route, &name, lo, hi);
                vias.insert((a, b), (lo, hi, drill, diameter));
            }
        }
        nets.push(NetInfo {
            vias,
            id: *id,
            width: track_width(ctx, route, &name),
            gap: net_gap.get(id).copied().unwrap_or(base_gap),
            drill,
            diameter,
            name,
        });
    }
    // the vias of each net that are already on the board and sit on a node of the grid, or within
    // `via_snap_nm` of the nearest node
    let (free_vias, via_off) = index_vias(board, &ids, &grid, &copper, cfg.via_snap_nm);
    // the weight of each net: its own, else the one of its class, else the default
    let weights: Vec<i64> = nets
        .iter()
        .map(|n| {
            cfg.net_weight
                .get(&n.name)
                .copied()
                .or_else(|| {
                    let class = ctx.classes.class_of(&n.name)?;
                    cfg.class_weight.get(&class.name).copied()
                })
                .unwrap_or(DEFAULT_WEIGHT)
        })
        .collect();
    let net_limit: Vec<u64> = nets
        .iter()
        .map(|n| {
            cfg.net_max_expansions
                .get(&n.name)
                .copied()
                .unwrap_or(cfg.max_expansions_per_net)
        })
        .collect();
    let mut conns: Vec<Conn> = Vec::new();
    for line in &lines {
        let net = ids.binary_search(&line.net).unwrap_or(0);
        conns.push(Conn {
            net,
            a: end_of(board, line.from, line.from_at, &slots, &copper),
            b: end_of(board, line.to, line.to_at, &slots, &copper),
            a_label: item_label(board, line.from),
            b_label: item_label(board, line.to),
            len: line.length_nm,
        });
    }
    // the order
    let mut total_len: Vec<i64> = vec![0; nets.len()];
    for conn in &conns {
        total_len[conn.net] += conn.len;
    }
    let key = |net: usize| -> (i64, i64, i64, usize) {
        let info = &nets[net];
        // the nets of more weight go first, whatever the order
        let heavy = -weights[net];
        match cfg.order {
            NetOrder::Shortest => (heavy, 0, total_len[net], net),
            NetOrder::Widest => (heavy, -info.width, total_len[net], net),
            NetOrder::Critical => {
                let first = cfg.critical_nets.contains(&info.name);
                (heavy, i64::from(!first), total_len[net], net)
            }
        }
    };
    let mut order: Vec<usize> = (0..conns.len()).collect();
    order.sort_by_key(|c| {
        let conn = &conns[*c];
        (key(conn.net), conn.len, conn.a.at, conn.b.at, *c)
    });
    // the place of each net in the order, from 1
    let mut net_rank: Vec<usize> = vec![0; nets.len()];
    let mut net_order: Vec<String> = Vec::new();
    for c in &order {
        let n = conns[*c].net;
        if net_rank[n] == 0 {
            net_order.push(nets[n].name.clone());
            net_rank[n] = net_order.len();
        }
    }
    let mut engine = Engine {
        cfg,
        grid,
        slots,
        world,
        nets,
        routed: (0..conns.len()).map(|_| None).collect(),
        conns,
        history: Fast::default(),
        free_vias,
        via_off,
        drill_gap: rules.min_drill_spacing.get(),
        expansions: 0,
        ripups: 0,
        net_exp: vec![0; weights.len()],
        weights,
        net_limit,
        relaxed: false,
        rescuing: false,
    };
    let mut notes: Vec<String> = Vec::new();
    // a weight or a limit that names a net or a class that is not in this run
    let in_run = |name: &str| engine.nets.iter().any(|n| n.name == name);
    let unused = |what: String| format!("{NET_SETTING_UNUSED}: {what}: no connection to route");
    for name in cfg.net_weight.keys().filter(|k| !in_run(k.as_str())) {
        notes.push(unused(format!("net_weight.{name}")));
    }
    for name in cfg
        .net_max_expansions
        .keys()
        .filter(|k| !in_run(k.as_str()))
    {
        notes.push(unused(format!("net_max_expansions.{name}")));
    }
    for class in cfg.class_weight.keys() {
        let used = engine.nets.iter().any(|n| {
            ctx.classes
                .class_of(&n.name)
                .is_some_and(|c| c.name == *class)
        });
        if !used {
            notes.push(unused(format!("net_class_weight.{class}")));
        }
    }
    // the differential pairs, coupled when there is room
    let mut coupled: Vec<String> = Vec::new();
    let mut paired: BTreeSet<usize> = BTreeSet::new();
    let mut couples: Vec<Couple> = Vec::new();
    for spec in pairs {
        let (Some(p), Some(n)) = (
            find_net(board, &spec.positive),
            find_net(board, &spec.negative),
        ) else {
            return Err(AutorouteError::new(
                NET_UNKNOWN,
                format!("a net of the pair {} does not exist", spec.name),
            ));
        };
        let (Ok(np), Ok(nn)) = (ids.binary_search(&p), ids.binary_search(&n)) else {
            continue;
        };
        let of = |net: usize| -> Vec<usize> {
            (0..engine.conns.len())
                .filter(|c| engine.conns[*c].net == net)
                .collect()
        };
        let (cp, cn) = (of(np), of(nn));
        let uncoupled = |why: &str| format!("{PAIR_UNCOUPLED}: pair {}: {why}", spec.name);
        if cp.len() != 1 || cn.len() != 1 {
            notes.push(uncoupled("each net needs exactly one open connection"));
            continue;
        }
        let before = engine.expansions;
        let verdict = engine.couple(cp[0], cn[0], spec.gap_nm);
        // the nodes the pair took are shared between its two nets
        let spent = engine.expansions - before;
        engine.net_exp[np] += spent - spent / 2;
        engine.net_exp[nn] += spent / 2;
        if verdict.is_ok() {
            paired.extend([cp[0], cn[0]]);
            couples.push(Couple {
                name: spec.name.clone(),
                conns: [cp[0], cn[0]],
                nets: [engine.nets[np].name.clone(), engine.nets[nn].name.clone()],
            });
        }
        match verdict {
            Ok(0) => coupled.push(spec.name.clone()),
            Ok(1) => {
                coupled.push(spec.name.clone());
                notes.push(format!(
                    "{PAIR_WITH_VIA}: pair {}: one via for each track",
                    spec.name
                ));
            }
            Ok(changes) => {
                coupled.push(spec.name.clone());
                notes.push(format!(
                    "{PAIR_MANY_LAYERS}: pair {}: {changes} changes of layer, one via for each track at each",
                    spec.name
                ));
            }
            Err(why) => notes.push(uncoupled(&why)),
        }
    }
    let mut failures: BTreeMap<usize, (&'static str, String)> = BTreeMap::new();
    let mut rips: Vec<u32> = vec![0; engine.conns.len()];
    let mut queue: VecDeque<usize> = order.iter().copied().collect();
    while let Some(c) = queue.pop_front() {
        if engine.routed[c].is_some() || failures.contains_key(&c) {
            continue;
        }
        if engine.expansions >= cfg.max_expansions_total {
            failures.insert(
                c,
                (
                    EXPANSION_LIMIT,
                    "the limit of expanded nodes of the run was reached".to_owned(),
                ),
            );
            continue;
        }
        let owner = engine.conns[c].net;
        if engine.net_limit[owner] > 0 && engine.net_exp[owner] >= engine.net_limit[owner] {
            let limit = engine.net_limit[owner];
            failures.insert(
                c,
                (
                    NET_LIMIT,
                    format!("the net reached its limit of {limit} expanded nodes"),
                ),
            );
            continue;
        }
        match engine.attempt(c, false) {
            Attempt::Found(found, sources, targets) => {
                let assembled = engine.assembled(c, &found, &sources, &targets);
                engine.commit(c, assembled);
            }
            Attempt::Missed(code, detail) => {
                let may_rip = code != NO_TERMINAL
                    && code != NET_LIMIT
                    && engine.ripups < cfg.max_ripup_iterations
                    && rips[c] < cfg.max_rips_per_connection;
                if !may_rip {
                    let (code, detail) = if code != NO_TERMINAL
                        && code != NET_LIMIT
                        && (engine.ripups >= cfg.max_ripup_iterations
                            || rips[c] >= cfg.max_rips_per_connection)
                    {
                        (RIPUP_LIMIT, format!("{detail}; rip-up is at its limit"))
                    } else {
                        (code, detail)
                    };
                    failures.insert(c, (code, detail));
                    continue;
                }
                rips[c] += 1;
                match engine.attempt(c, true) {
                    Attempt::Found(found, sources, targets) => {
                        let assembled = engine.assembled(c, &found, &sources, &targets);
                        let crossed = engine.crossing(c, &assembled);
                        if !crossed.is_empty() {
                            engine.ripups += 1;
                            let victims: Vec<usize> = (0..engine.conns.len())
                                .filter(|k| {
                                    engine.routed[*k].is_some()
                                        && *k != c
                                        && crossed.contains(&engine.nets[engine.conns[*k].net].id)
                                })
                                .collect();
                            for k in victims {
                                if engine.routed[k].is_none() {
                                    continue;
                                }
                                engine.rip(k);
                                queue.push_back(k);
                                // a pair with one track taken up is no longer a pair
                                let Some(gone) = take_couple(&mut couples, k) else {
                                    continue;
                                };
                                for other in gone.conns {
                                    paired.remove(&other);
                                    if other != k && engine.routed[other].is_some() {
                                        engine.rip(other);
                                        queue.push_back(other);
                                    }
                                }
                                coupled.retain(|name| *name != gone.name);
                                notes.push(format!(
                                    "{PAIR_UNCOUPLED}: pair {}: its tracks were taken up to make room for another net",
                                    gone.name
                                ));
                            }
                        }
                        engine.commit(c, assembled);
                    }
                    Attempt::Missed(code, detail) => {
                        failures.insert(c, (code, detail));
                    }
                }
            }
        }
    }
    // the tracks of a coupled pair stay side by side: the passes leave them as they are
    engine.optimise(&order, &paired, &mut failures);
    // room is made for what is left, and the routes that moved are looked at once more
    engine.rescuing = true;
    let moved = engine.rescue(&order, &paired, &mut failures);
    engine.rescuing = false;
    engine.polish(&order, &moved);
    // the result, net by net
    let mut outcomes: Vec<NetOutcome> = Vec::new();
    let mut unrouted: Vec<Unrouted> = Vec::new();
    for (n, info) in engine.nets.iter().enumerate() {
        let mut outcome = NetOutcome {
            name: info.name.clone(),
            total: 0,
            routed: Vec::new(),
            tracks: Vec::new(),
            vias: Vec::new(),
        };
        let mut seen: BTreeSet<(i64, i64, usize, usize)> = BTreeSet::new();
        let net_order: Vec<usize> = order
            .iter()
            .copied()
            .filter(|c| engine.conns[*c].net == n)
            .collect();
        for c in net_order {
            let conn = &engine.conns[c];
            outcome.total += 1;
            let Some(routed) = &engine.routed[c] else {
                let (code, detail) = failures
                    .get(&c)
                    .cloned()
                    .unwrap_or((NO_PATH, "not routed".to_owned()));
                unrouted.push(failure(info, conn, code, detail));
                continue;
            };
            outcome
                .routed
                .push((conn.a_label.clone(), conn.b_label.clone()));
            for run in &routed.assembled.runs {
                let points: Vec<Point> = run
                    .pts
                    .iter()
                    .filter_map(|p| Point::from_nm(p.0, p.1).ok())
                    .collect();
                if points.len() >= 2 {
                    outcome.tracks.push(PlannedTrack {
                        net: info.id,
                        layer: copper[run.layer],
                        width_nm: info.width,
                        points,
                    });
                }
            }
            for v in &routed.assembled.vias {
                if !seen.insert((v.at.0, v.at.1, v.lo, v.hi)) {
                    continue;
                }
                if let Ok(at) = Point::from_nm(v.at.0, v.at.1) {
                    outcome.vias.push(PlannedVia {
                        net: info.id,
                        at,
                        from_layer: copper[v.lo],
                        to_layer: copper[v.hi],
                        drill_nm: v.drill,
                        diameter_nm: v.diameter,
                    });
                }
            }
        }
        outcomes.push(outcome);
    }
    let limited: BTreeSet<usize> = failures
        .iter()
        .filter(|(_, (code, _))| *code == NET_LIMIT)
        .map(|(c, _)| engine.conns[*c].net)
        .collect();
    for n in limited {
        notes.push(format!(
            "{NET_LIMIT}: net {}: the limit of {} expanded nodes was reached",
            engine.nets[n].name, engine.net_limit[n]
        ));
    }
    let stats: Vec<NetStats> = engine
        .nets
        .iter()
        .enumerate()
        .map(|(n, info)| NetStats {
            name: info.name.clone(),
            weight_percent: engine.weights[n],
            order: net_rank[n],
            expansions: engine.net_exp[n],
            rips: (0..engine.conns.len())
                .filter(|c| engine.conns[*c].net == n)
                .map(|c| rips[c])
                .sum(),
            corners: 0,
            max_expansions: engine.net_limit[n],
        })
        .collect();
    let snapped: usize = engine
        .routed
        .iter()
        .flatten()
        .map(|r| r.assembled.snapped)
        .sum();
    if snapped > 0 {
        notes.push(format!(
            "{VIA_SNAPPED}: {snapped} existing via(s) off the grid joined to a node"
        ));
    }
    let mut plan = finish(
        board,
        ctx,
        route,
        cfg.diagonal,
        outcomes,
        unrouted,
        &Totals {
            ripups: engine.ripups,
            expansions: engine.expansions,
            notes,
            pairs_coupled: coupled,
            stats,
            net_order,
        },
    )?;
    // a net that the final rules left out has no track, so its pair is not coupled
    for couple in &couples {
        let left_out = plan
            .report
            .unrouted
            .iter()
            .any(|u| u.code == REJECTED_BY_RULES && couple.nets.contains(&u.net));
        if left_out {
            plan.report
                .pairs_coupled
                .retain(|name| *name != couple.name);
        }
    }
    Ok(plan)
}

/// A pair that was routed coupled: its name, its two connections and the names of its nets.
struct Couple {
    name: String,
    conns: [usize; 2],
    nets: [String; 2],
}

/// Takes out the pair that has the connection, when there is one.
fn take_couple(couples: &mut Vec<Couple>, conn: usize) -> Option<Couple> {
    let at = couples.iter().position(|c| c.conns.contains(&conn))?;
    Some(couples.remove(at))
}

#[cfg(test)]
mod couple_tests {
    use super::{take_couple, Couple};

    #[test]
    fn a_connection_of_a_pair_takes_the_whole_pair_out() {
        let mut couples = vec![Couple {
            name: "PAIR".to_owned(),
            conns: [1, 2],
            nets: ["P".to_owned(), "N".to_owned()],
        }];
        assert!(take_couple(&mut couples, 0).is_none());
        let gone = take_couple(&mut couples, 2).map(|c| (c.name, c.conns));
        assert_eq!(gone, Some(("PAIR".to_owned(), [1, 2])));
        assert!(couples.is_empty());
    }
}
