// SPDX-License-Identifier: GPL-3.0-or-later
//! The parts of the board made from an ODB++ job: the components with their footprints and pads,
//! the nets of the pads, and the pads and holes that belong to no component.
//!
//! * **Components.** Each component of a layer of components is a placed component: its reference,
//!   its part as the value, its place and its turn, the side of the layer (a layer of components
//!   before the first copper layer is the top, after the last one the bottom) and the footprint,
//!   named after its package in the EDA data (`PKG<n>` when the job has no such package).
//! * **Pads.** Each toeprint is a pad of the footprint, told from the copper: the flash (a pad
//!   record) of a copper layer at the same place gives its shape (through `pad_symbol`) and its
//!   turn, a hole of a drill layer at the same place gives its drill and whether it is plated, and
//!   the layers of a pad with a hole are the copper layers that have a flash there. A toeprint
//!   with no flash is left out and counted. The place of a pad in its footprint is the inverse of
//!   the placement of the component (the model mirrors a component on the bottom before it
//!   turns it), so the pad lies on the toeprint, to a nanometre, whatever turn the component has.
//!   Components with the same footprint share it.
//! * **Nets.** The net of a toeprint is the net of that number in the list of the EDA data (or the
//!   table of the netlist when the job has no EDA nets); the pad is given to it.
//! * **Free pads and holes.** A flash that no toeprint and no via uses becomes a part of its own
//!   with one pad (`ODBP<n>`), and a hole that no pad uses a part with a hole (`ODBH<n>`), when
//!   `odb_board_free_pads_as_parts` is true; otherwise they are counted and left out.

use std::collections::{BTreeMap, HashMap, HashSet};

use eh3d_phoenix_board::{Component, Footprint, Id, Net, Pad, PadMargins, PadNet, PadShape, Side};
use eh3d_phoenix_model::{Nm, Point, Udeg};

use crate::codes::{GbrError, LIMIT_EXCEEDED};
use crate::odb::OdbLayerKind;
use crate::odb_components::OdbComponent;
use crate::odb_features::{OdbFeature, OdbPoint};
use crate::odb_job::OdbLayerData;
use crate::odb_tools::OdbToolKind;

use super::{pad_symbol, shapes, Converter, PadSymbol};

const FULL_TURN: i64 = 360_000_000;

type Key = (i64, i64);

/// A pad record of a copper layer: its shape, or the name of its symbol when it has none, and its
/// turn in micro-degrees.
#[derive(Clone)]
struct Flash {
    shape: Result<PadSymbol, String>,
    turn_udeg: i64,
    /// The box of a user symbol about the place of the record, as it lies on the board before
    /// the turn; mirrored when the record says so.
    user_box: Option<[i64; 4]>,
}

impl Flash {
    /// The shape of the pad and how far its middle is from the place of the record. Only a user
    /// symbol is off its place; one with a hole is made large enough to stay on the hole.
    fn fit(&self, shape: PadShape, hole: bool) -> (PadShape, (i64, i64)) {
        let Some([x0, y0, x1, y1]) = self.user_box else {
            return (shape, (0, 0));
        };
        let centred = (x0.saturating_add(x1) / 2, y0.saturating_add(y1) / 2);
        let (w, h) = if hole {
            (
                x0.saturating_abs()
                    .max(x1.saturating_abs())
                    .saturating_mul(2),
                y0.saturating_abs()
                    .max(y1.saturating_abs())
                    .saturating_mul(2),
            )
        } else {
            (x1.saturating_sub(x0), y1.saturating_sub(y0))
        };
        let shape = match (Nm::new(w), Nm::new(h)) {
            (Ok(width), Ok(height)) => PadShape::Rect { width, height },
            _ => shape,
        };
        let offset = if hole {
            (0, 0)
        } else {
            rotate_nm(centred.0, centred.1, -self.turn_udeg)
        };
        (shape, offset)
    }
}

/// A hole of a drill layer that is not a via.
#[derive(Clone, Copy)]
struct Hole {
    diameter: i64,
    plated: bool,
}

/// The footprints already made, by what they hold: the footprint and its pads in order.
type Footprints = HashMap<String, (Id, Vec<Id>)>;

/// The turn of a point about the origin, in micro-degrees, with the right angles exact (the way the
/// model turns a pad).
fn rotate_nm(x: i64, y: i64, angle_udeg: i64) -> (i64, i64) {
    let a = angle_udeg.rem_euclid(FULL_TURN);
    match a {
        0 => (x, y),
        90_000_000 => (-y, x),
        180_000_000 => (-x, -y),
        270_000_000 => (y, -x),
        _ => {
            let rad = (a as f64) / 1_000_000.0 * std::f64::consts::PI / 180.0;
            let (s, c) = rad.sin_cos();
            let (fx, fy) = (x as f64, y as f64);
            (
                (fx * c - fy * s).round() as i64,
                (fx * s + fy * c).round() as i64,
            )
        }
    }
}

/// The kind of the tool of a drill layer that makes a hole of this diameter.
fn tool_kind(data: &OdbLayerData, diameter: i64) -> Option<&OdbToolKind> {
    data.tools
        .as_ref()
        .and_then(|t| {
            t.tools.iter().find(|tool| {
                tool.finish_size == Some(diameter) || tool.drill_size == Some(diameter)
            })
        })
        .and_then(|tool| tool.kind.as_ref())
}

impl Converter<'_> {
    /// The pad records of every copper layer, by place, in the order of the stack.
    fn flashes(&self) -> Vec<HashMap<Key, Flash>> {
        let job = self.job;
        let mut out = Vec::new();
        for (index, data) in job.step.layers.iter().enumerate() {
            let plan = &self.plans[index];
            if !(plan.board && plan.copper) {
                continue;
            }
            let mut map: HashMap<Key, Flash> = HashMap::new();
            if let (true, Some(f)) = (plan.positive, &data.features) {
                let unit = f
                    .units
                    .or(job.step.units)
                    .or(job.units)
                    .map_or(1_000, |u| u.size_nm());
                for feature in &f.features {
                    if let OdbFeature::Pad {
                        at,
                        symbol,
                        positive: true,
                        rotation_millideg,
                        mirrored,
                    } = feature
                    {
                        let mut user_box = None;
                        let shape = match f.symbol(*symbol) {
                            Some(s) => pad_symbol(&s.shape, unit)
                                .or_else(|| {
                                    let own = job.symbols.get(&s.name.to_ascii_lowercase())?;
                                    let [x0, y0, x1, y1] = shapes::symbol_box(own)?;
                                    user_box = Some(if *mirrored {
                                        [-x1, y0, -x0, y1]
                                    } else {
                                        [x0, y0, x1, y1]
                                    });
                                    Some(PadSymbol {
                                        shape: PadShape::Rect {
                                            width: Nm::new(x1.saturating_sub(x0)).ok()?,
                                            height: Nm::new(y1.saturating_sub(y0)).ok()?,
                                        },
                                        approximation: Some(
                                            "a user symbol is a pad of the rectangle that holds it",
                                        ),
                                    })
                                })
                                .ok_or_else(|| s.name.clone()),
                            None => Err("(none)".to_owned()),
                        };
                        map.entry((at.x, at.y)).or_insert(Flash {
                            shape,
                            turn_udeg: rotation_millideg.saturating_mul(1_000),
                            user_box,
                        });
                    }
                }
            }
            out.push(map);
        }
        out
    }

    /// The holes of the drill layers that are not vias, by place.
    fn holes(&self) -> BTreeMap<Key, Hole> {
        let job = self.job;
        let mut out = BTreeMap::new();
        for (index, data) in job.step.layers.iter().enumerate() {
            let plan = &self.plans[index];
            if !plan.board || plan.kind != OdbLayerKind::Drill {
                continue;
            }
            let Some(f) = &data.features else {
                continue;
            };
            for hole in f.holes() {
                let kind = tool_kind(data, hole.diameter);
                if matches!(kind, Some(OdbToolKind::Via)) {
                    continue;
                }
                out.entry((hole.at.x, hole.at.y)).or_insert(Hole {
                    diameter: hole.diameter,
                    plated: !matches!(kind, Some(OdbToolKind::NonPlated)),
                });
            }
        }
        out
    }

    /// The net that a number of the job names, made when it is first used.
    fn net_of(
        &mut self,
        number: u32,
        made: &mut HashMap<String, Id>,
    ) -> Result<Option<Id>, GbrError> {
        let job = self.job;
        let name = job
            .step
            .eda
            .as_ref()
            .and_then(|e| e.nets.get(number as usize))
            .map(|n| n.name.as_str())
            .or_else(|| job.step.netlist.as_ref().and_then(|n| n.net_name(number)))
            .filter(|n| !n.is_empty());
        let Some(name) = name else {
            return Ok(None);
        };
        if let Some(id) = made.get(name) {
            return Ok(Some(*id));
        }
        let id = self.ids.next()?;
        self.board.nets.insert(
            id,
            Net {
                name: name.to_owned(),
            },
        );
        made.insert(name.to_owned(), id);
        Ok(Some(id))
    }

    fn room(&self) -> Result<(), GbrError> {
        if self.board.components.len() >= self.lim.max_components {
            return Err(GbrError::new(
                LIMIT_EXCEEDED,
                format!(
                    "the board has more than {} components",
                    self.lim.max_components
                ),
            ));
        }
        Ok(())
    }

    /// The footprint of these pads: the one that has the same, or a new one.
    fn footprint(
        &mut self,
        name: &str,
        pads: Vec<Pad>,
        made: &mut Footprints,
    ) -> Result<(Id, Vec<Id>), GbrError> {
        let key = format!("{name}|{pads:?}");
        if let Some(found) = made.get(&key) {
            return Ok(found.clone());
        }
        let id = self.ids.next()?;
        let mut ids = Vec::with_capacity(pads.len());
        let mut map = BTreeMap::new();
        for pad in pads {
            let pad_id = self.ids.next()?;
            ids.push(pad_id);
            map.insert(pad_id, pad);
        }
        self.board.footprints.insert(
            id,
            Footprint {
                name: name.to_owned(),
                pads: map,
            },
        );
        made.insert(key, (id, ids.clone()));
        Ok((id, ids))
    }

    /// A pad shape of a flash, or what to do with a symbol that has none.
    fn flash_shape(&mut self, flash: &Flash, what: &str) -> Result<Option<PadShape>, GbrError> {
        match &flash.shape {
            Ok(s) => {
                if let Some(note) = s.approximation {
                    self.approximate(note);
                }
                Ok(Some(s.shape))
            }
            Err(name) => {
                self.unsupported(what, name)?;
                Ok(None)
            }
        }
    }

    /// The reference of a component, made different from those already used.
    fn reference(&mut self, wanted: &str, used: &mut HashSet<String>) -> String {
        let base = if wanted.is_empty() { "?" } else { wanted };
        let mut name = base.to_owned();
        let mut n = 1usize;
        while !used.insert(name.clone()) {
            n += 1;
            name = format!("{base}#{n}");
        }
        if n > 1 {
            self.approximate("a reference that was used twice was renamed");
        }
        name
    }

    /// The pad of a toeprint, with its place in the footprint of a component.
    #[allow(clippy::too_many_arguments)]
    fn pad_of(
        &mut self,
        flash: &Flash,
        shape: PadShape,
        key: Key,
        hole: Option<Hole>,
        layers: Vec<Id>,
        number: String,
        origin: (OdbPoint, i64, Side),
    ) -> Result<Pad, GbrError> {
        let (centre, turn_udeg, side) = origin;
        let (dx, dy) = (key.0 - centre.x, key.1 - centre.y);
        let (x, y) = rotate_nm(dx, dy, -turn_udeg);
        let x = if side == Side::Bottom { -x } else { x };
        // the pad is turned on the board as its flash is (the record turns clockwise)
        let on_board = (-flash.turn_udeg).rem_euclid(FULL_TURN);
        let relative = (on_board - turn_udeg).rem_euclid(FULL_TURN);
        let own = if side == Side::Bottom {
            (-relative).rem_euclid(FULL_TURN)
        } else {
            relative
        };
        Ok(Pad {
            number,
            shape,
            at: Point {
                x_nm: self.nm(x)?,
                y_nm: self.nm(y)?,
            },
            rotation: Udeg::new(own).map_err(|_| super::range_error(own))?,
            drill: match hole {
                Some(h) => Some(self.nm(h.diameter)?),
                None => None,
            },
            layers,
            roundness: 0,
            plated: hole.is_none_or(|h| h.plated),
            slot: None,
            margins: PadMargins::default(),
        })
    }

    /// One component of a layer of components, with its pads.
    #[allow(clippy::too_many_arguments)]
    fn part(
        &mut self,
        comp: &OdbComponent,
        side: Side,
        tables: &Tables<'_>,
        state: &mut State,
    ) -> Result<(), GbrError> {
        self.room()?;
        let job = self.job;
        let stack = self.copper_ids.clone();
        let home = if side == Side::Bottom {
            stack.len().saturating_sub(1)
        } else {
            0
        };
        // the model turns the other way round
        let turn = (-comp.rotation_millideg.saturating_mul(1_000)).rem_euclid(FULL_TURN);
        let mut pads: Vec<Pad> = Vec::new();
        let mut nets: Vec<Option<Id>> = Vec::new();
        for tp in &comp.toeprints {
            let key = (tp.at.x, tp.at.y);
            let found = std::iter::once(home).chain(0..stack.len()).find_map(|i| {
                tables
                    .flashes
                    .get(i)
                    .and_then(|m| m.get(&key))
                    .map(|f| (i, f))
            });
            let Some((layer, flash)) = found else {
                self.skip("a toeprint with no pad on the copper layers");
                continue;
            };
            let Some(shape) = self.flash_shape(flash, "a pad of a component")? else {
                continue;
            };
            let hole = tables.holes.get(&key).copied();
            let layers: Vec<Id> = if hole.is_some() {
                stack
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| tables.flashes.get(*i).is_some_and(|m| m.contains_key(&key)))
                    .map(|(_, id)| *id)
                    .collect()
            } else {
                vec![stack[layer]]
            };
            state.used.insert(key);
            let number = if tp.name.is_empty() {
                tp.pin.to_string()
            } else {
                tp.name.clone()
            };
            let (shape, off) = flash.fit(shape, hole.is_some());
            let pad = self.pad_of(
                flash,
                shape,
                (key.0.saturating_add(off.0), key.1.saturating_add(off.1)),
                hole,
                layers,
                number,
                (comp.at, turn, side),
            )?;
            pads.push(pad);
            nets.push(self.net_of(tp.net, &mut state.nets)?);
        }
        let package = job
            .step
            .eda
            .as_ref()
            .and_then(|e| e.packages.get(comp.package as usize))
            .map_or_else(|| format!("PKG{}", comp.package), |p| p.name.clone());
        let (footprint, pad_ids) = self.footprint(&package, pads, &mut state.footprints)?;
        let id = self.ids.next()?;
        let refdes = self.reference(&comp.reference, &mut state.refs);
        let at = self.pt(&comp.at)?;
        self.board.components.insert(
            id,
            Component {
                refdes,
                value: comp.part.clone(),
                symbol: None,
                footprint,
                at,
                rotation: Udeg::new(turn).map_err(|_| super::range_error(turn))?,
                side,
            },
        );
        for (pad, net) in pad_ids.into_iter().zip(nets) {
            if let Some(net) = net {
                self.board.pad_nets.push(PadNet {
                    component: id,
                    pad,
                    net,
                });
            }
        }
        Ok(())
    }

    /// A part made of one pad, or of one hole, that belongs to no component.
    fn lone_part(
        &mut self,
        refdes: String,
        pad: Pad,
        at: Point,
        state: &mut State,
    ) -> Result<(), GbrError> {
        self.room()?;
        let (footprint, _) = self.footprint("ODB-FREE", vec![pad], &mut state.footprints)?;
        let id = self.ids.next()?;
        self.board.components.insert(
            id,
            Component {
                refdes,
                value: String::new(),
                symbol: None,
                footprint,
                at,
                rotation: Udeg::ZERO,
                side: Side::Top,
            },
        );
        Ok(())
    }

    /// The components, their pads and nets, and the free pads and holes.
    pub(super) fn parts(&mut self) -> Result<(), GbrError> {
        let job = self.job;
        let flashes = self.flashes();
        let holes = self.holes();
        let tables = Tables {
            flashes: &flashes,
            holes: &holes,
        };
        let mut state = State {
            used: self
                .board
                .vias
                .values()
                .map(|v| (v.at.x_nm.get(), v.at.y_nm.get()))
                .collect(),
            nets: HashMap::new(),
            footprints: HashMap::new(),
            refs: HashSet::new(),
        };
        let first = self.first_copper;
        let last = self
            .plans
            .iter()
            .rposition(|p| p.board && p.copper)
            .or(first);
        for (index, data) in job.step.layers.iter().enumerate() {
            let plan = &self.plans[index];
            if !plan.board || plan.kind != OdbLayerKind::Component {
                continue;
            }
            let Some(components) = &data.components else {
                continue;
            };
            let side = match (first, last) {
                (Some(_), Some(l)) if index > l => Side::Bottom,
                _ => Side::Top,
            };
            for comp in &components.components {
                self.part(comp, side, &tables, &mut state)?;
            }
        }
        // the pads that no toeprint and no via uses
        let mut free: BTreeMap<Key, Vec<usize>> = BTreeMap::new();
        for (i, map) in flashes.iter().enumerate() {
            for key in map.keys() {
                if !state.used.contains(key) {
                    free.entry(*key).or_default().push(i);
                }
            }
        }
        let stack = self.copper_ids.clone();
        if !self.lim.free_pads_as_parts {
            self.skip_n("a pad that belongs to no component", free.len());
            let loose = holes
                .keys()
                .filter(|k| !state.used.contains(*k) && !free.contains_key(*k))
                .count();
            self.skip_n("a hole that belongs to no pad", loose);
            return Ok(());
        }
        let mut n = 0usize;
        for (key, layers) in free {
            let Some(flash) = layers
                .first()
                .and_then(|i| flashes.get(*i))
                .and_then(|m| m.get(&key))
            else {
                continue;
            };
            let Some(shape) = self.flash_shape(flash, "a pad that belongs to no component")? else {
                continue;
            };
            let hole = holes.get(&key).copied();
            let ids: Vec<Id> = layers
                .iter()
                .filter_map(|i| stack.get(*i).copied())
                .collect();
            let at = Point {
                x_nm: self.nm(key.0)?,
                y_nm: self.nm(key.1)?,
            };
            let origin = (OdbPoint { x: key.0, y: key.1 }, 0, Side::Top);
            let (shape, off) = flash.fit(shape, hole.is_some());
            let middle = (key.0.saturating_add(off.0), key.1.saturating_add(off.1));
            let pad = self.pad_of(flash, shape, middle, hole, ids, "1".to_owned(), origin)?;
            n += 1;
            self.lone_part(format!("ODBP{n}"), pad, at, &mut state)?;
            state.used.insert(key);
        }
        let mut m = 0usize;
        for (key, hole) in &holes {
            if state.used.contains(key) {
                continue;
            }
            let size = if hole.plated {
                hole.diameter
                    .saturating_add(self.lim.via_ring_nm.saturating_mul(2))
            } else {
                hole.diameter
            };
            let pad = Pad {
                number: "1".to_owned(),
                shape: PadShape::Circle {
                    diameter: self.nm(size)?,
                },
                at: Point {
                    x_nm: Nm::ZERO,
                    y_nm: Nm::ZERO,
                },
                rotation: Udeg::ZERO,
                drill: Some(self.nm(hole.diameter)?),
                layers: stack.clone(),
                roundness: 0,
                plated: hole.plated,
                slot: None,
                margins: PadMargins::default(),
            };
            let at = Point {
                x_nm: self.nm(key.0)?,
                y_nm: self.nm(key.1)?,
            };
            m += 1;
            self.lone_part(format!("ODBH{m}"), pad, at, &mut state)?;
        }
        self.board.pad_nets.sort_by_key(PadNet::pad_ref);
        Ok(())
    }
}

/// The tables that the parts are made from.
struct Tables<'a> {
    flashes: &'a [HashMap<Key, Flash>],
    holes: &'a BTreeMap<Key, Hole>,
}

/// What the parts share while they are made.
struct State {
    used: HashSet<Key>,
    nets: HashMap<String, Id>,
    footprints: Footprints,
    refs: HashSet<String>,
}
