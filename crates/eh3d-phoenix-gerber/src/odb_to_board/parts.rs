// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_to_board/parts.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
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
//!   turn (a mirrored record is turned first and mirrored then, as the format says), a hole of a
//!   drill layer at the same place gives its drill and whether it is plated, and the layers of a
//!   pad with a hole are the copper layers that have a flash there. A toeprint
//!   with no flash is left out and counted. The place of a pad in its footprint is the inverse of
//!   the placement of the component (the model mirrors a component on the bottom before it
//!   turns it), so the pad lies on the toeprint, to a nanometre, whatever turn the component has.
//!   Components with the same footprint share it.
//! * **The bottom.** The side is told by the name of the layer of components (`comp_+_bot`). A
//!   component of the bottom is turned and then mirrored; some programs store the package already
//!   mirrored instead, which the places of the pins of the packages tell for the whole job.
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
use crate::odb_features::{OdbFeature, OdbPoint, OdbSymbolShape};
use crate::odb_job::OdbLayerData;
use crate::odb_tools::OdbToolKind;

use super::{pad_symbol, shapes, AddedRing, ApproximatedPad, Converter, PadSymbol};

const FULL_TURN: i64 = 360_000_000;

type Key = (i64, i64);

/// How far apart, in x and in y, two places of the files of a job may be and still be one place:
/// the components are written with fewer decimals than the features by some programs.
const SNAP_NM: i64 = 1_000;

/// The place of the map that is the nearest to `key`, no further than [`SNAP_NM`].
pub(super) fn near<V>(map: &BTreeMap<Key, V>, key: Key) -> Option<(Key, &V)> {
    if let Some(value) = map.get(&key) {
        return Some((key, value));
    }
    let from = (key.0.saturating_sub(SNAP_NM), i64::MIN);
    let to = (key.0.saturating_add(SNAP_NM), i64::MAX);
    map.range(from..=to)
        .filter(|(k, _)| k.1.abs_diff(key.1) <= SNAP_NM.unsigned_abs())
        .min_by_key(|(k, _)| k.0.abs_diff(key.0) + k.1.abs_diff(key.1))
        .map(|(k, v)| (*k, v))
}

/// A symbol with no shape in the board: the size of a diamond, when it is one.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Unread {
    diamond: Option<(i64, i64)>,
}

/// A pad record of a copper layer: its shape, when it has one, and its turn.
#[derive(Clone)]
struct Flash {
    shape: Result<PadSymbol, Unread>,
    /// The name of the symbol.
    symbol: String,
    /// The turn of the pad on the board, counter-clockwise.
    angle_udeg: i64,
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
            rotate_nm(centred.0, centred.1, self.angle_udeg)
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

/// What a pad of a flash is: its shape and, when it is not the one of the job, what it is instead.
struct Fitted {
    shape: PadShape,
    /// The round corners of a rectangle.
    roundness: u16,
    note: Option<&'static str>,
    /// True when the shape may be larger than the copper of the job.
    enlarged: bool,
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
    /// The pad records of every copper layer, by place, in the order of the stack, and how many
    /// records were dropped because another pad of the same layer is at their place.
    fn flashes(&self) -> (Vec<BTreeMap<Key, Flash>>, usize) {
        let job = self.job;
        let mut out = Vec::new();
        let mut dropped = 0usize;
        for &index in &self.copper_order {
            let (Some(data), Some(plan)) = (job.step.layers.get(index), self.plans.get(index))
            else {
                continue;
            };
            let mut map: BTreeMap<Key, Flash> = BTreeMap::new();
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
                        let found = f.symbol(*symbol);
                        let diamond = match found.map(|s| &s.shape) {
                            Some(OdbSymbolShape::Diamond { width, height }) => {
                                Some((*width, *height))
                            }
                            _ => None,
                        };
                        let shape = match found {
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
                                        roundness: 0,
                                    })
                                })
                                .ok_or(Unread { diamond }),
                            None => Err(Unread { diamond }),
                        };
                        // a record is turned clockwise and then mirrored left to right, which is
                        // the mirrored symbol turned counter-clockwise
                        let turn = rotation_millideg.saturating_mul(1_000);
                        let flash = Flash {
                            shape,
                            symbol: found.map_or_else(|| "(none)".to_owned(), |s| s.name.clone()),
                            angle_udeg: if *mirrored { turn } else { -turn },
                            user_box,
                        };
                        if let Some(first) = map.get(&(at.x, at.y)) {
                            if first.symbol != flash.symbol || first.angle_udeg != flash.angle_udeg
                            {
                                dropped += 1;
                            }
                        } else {
                            map.insert((at.x, at.y), flash);
                        }
                    }
                }
            }
            out.push(map);
        }
        (out, dropped)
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
            // the net of the pins that are connected to nothing is no net
            .filter(|n| !n.is_empty() && *n != "$NONE$");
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

    /// The shape of the pad of a flash. A symbol with no shape gives a pad that is never larger
    /// than the copper of the job: the hole, the rectangle inside a diamond, or a small circle.
    fn flash_shape(&mut self, flash: &Flash, hole: Option<Hole>) -> Result<Fitted, GbrError> {
        match &flash.shape {
            Ok(s) => {
                if let Some(note) = s.approximation {
                    self.approximate(note);
                }
                let user = flash.user_box.is_some();
                Ok(Fitted {
                    shape: s.shape,
                    roundness: s.roundness,
                    note: user.then_some("the rectangle that holds the symbol"),
                    enlarged: user,
                })
            }
            Err(unread) => {
                let (shape, note) = match (hole, unread.diamond) {
                    (Some(h), _) => (
                        PadShape::Circle {
                            diameter: self.nm(h.diameter)?,
                        },
                        "a circle of the size of its hole",
                    ),
                    (None, Some((w, h))) if w >= 2 && h >= 2 => (
                        PadShape::Rect {
                            width: self.nm(w / 2)?,
                            height: self.nm(h / 2)?,
                        },
                        "the rectangle inside the diamond",
                    ),
                    _ => (
                        PadShape::Circle {
                            diameter: self.nm(self.lim.fallback_pad_nm)?,
                        },
                        "a small circle",
                    ),
                };
                Ok(Fitted {
                    shape,
                    roundness: 0,
                    note: Some(note),
                    enlarged: false,
                })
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
        (shape, roundness): (PadShape, u16),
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
        // the pad is turned on the board as its flash is
        let on_board = flash.angle_udeg.rem_euclid(FULL_TURN);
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
            roundness,
            plated: hole.is_none_or(|h| h.plated),
            slot: None,
            margins: PadMargins::default(),
            copper: None,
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
        // the model turns the other way round, and mirrors a part of the bottom before it turns it
        let record = comp.rotation_millideg.saturating_mul(1_000);
        let turn = if side == Side::Bottom && !state.packages_mirrored {
            record.rem_euclid(FULL_TURN)
        } else {
            (-record).rem_euclid(FULL_TURN)
        };
        // the number, the symbol and what it became, of the approximated pads; their places
        let mut approximated: Vec<(String, String, &'static str)> = Vec::new();
        let mut enlarged: Vec<usize> = Vec::new();
        let mut pads: Vec<Pad> = Vec::new();
        let mut nets: Vec<Option<Id>> = Vec::new();
        for tp in &comp.toeprints {
            let key = (tp.at.x, tp.at.y);
            let found = std::iter::once(home).chain(0..stack.len()).find_map(|i| {
                tables
                    .flashes
                    .get(i)
                    .and_then(|m| near(m, key))
                    .map(|(at, f)| (i, at, f))
            });
            let Some((layer, at, flash)) = found else {
                self.skip("a toeprint with no pad on the copper layers");
                continue;
            };
            let drilled = near(tables.holes, key).map(|(k, h)| (k, *h));
            let hole = drilled.map(|(_, h)| h);
            let fitted = self.flash_shape(flash, hole)?;
            let layers: Vec<Id> = if hole.is_some() {
                stack
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| {
                        tables
                            .flashes
                            .get(*i)
                            .is_some_and(|m| near(m, at).is_some())
                    })
                    .map(|(_, id)| *id)
                    .collect()
            } else {
                vec![stack[layer]]
            };
            if hole.is_some() && differs_between_layers(tables.flashes, at, flash) {
                self.skip("a pad whose shape differs between copper layers (one shape was taken)");
            }
            state.taken.insert(at, ());
            state.taken.insert(key, ());
            // every record of this place is used, on every layer and in the drill layers
            state.used.insert(at, ());
            state.used.insert(key, ());
            if let Some((place, _)) = drilled {
                state.used.insert(place, ());
            }
            let number = if tp.name.is_empty() {
                tp.pin.to_string()
            } else {
                tp.name.clone()
            };
            if let Some(note) = fitted.note {
                approximated.push((number.clone(), flash.symbol.clone(), note));
            }
            if fitted.enlarged {
                enlarged.push(pads.len());
            }
            let (shape, off) = flash.fit(fitted.shape, hole.is_some());
            let pad = self.pad_of(
                flash,
                (shape, fitted.roundness),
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
        for place in enlarged {
            if let Some(pad) = pad_ids.get(place) {
                self.enlarged.insert((id, *pad));
            }
        }
        for (pad, symbol, shape) in approximated {
            self.approximated_pads.push(ApproximatedPad {
                reference: refdes.clone(),
                pad,
                symbol,
                shape,
            });
        }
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
    ) -> Result<(Id, Id), GbrError> {
        self.room()?;
        let (footprint, pads) = self.footprint("ODB-FREE", vec![pad], &mut state.footprints)?;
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
        let first = pads.first().copied().unwrap_or(id);
        Ok((id, first))
    }

    /// True when the packages of the job are stored as they are seen from the top once they are on
    /// the bottom: the places of the pins then agree with a turn alone, and not with a turn and a
    /// mirror.
    fn packages_mirrored(&self, bottom: &[&OdbComponent]) -> bool {
        let Some(eda) = self.job.step.eda.as_ref() else {
            return false;
        };
        let (mut turned, mut mirrored) = (0usize, 0usize);
        let near = |a: (i64, i64), b: (i64, i64)| {
            a.0.abs_diff(b.0) <= 10_000 && a.1.abs_diff(b.1) <= 10_000
        };
        for comp in bottom {
            let Some(package) = eda.packages.get(comp.package as usize) else {
                continue;
            };
            let angle = comp.rotation_millideg.saturating_mul(1_000);
            for tp in &comp.toeprints {
                let Some(pin) = package.pins.get(tp.pin as usize) else {
                    continue;
                };
                let got = (
                    tp.at.x.saturating_sub(comp.at.x),
                    tp.at.y.saturating_sub(comp.at.y),
                );
                if near(got, rotate_nm(pin.at.x, pin.at.y, -angle)) {
                    turned += 1;
                }
                if near(got, rotate_nm(-pin.at.x, pin.at.y, angle)) {
                    mirrored += 1;
                }
            }
        }
        turned > mirrored
    }

    /// The components, their pads and nets, and the free pads and holes.
    pub(super) fn parts(&mut self) -> Result<(), GbrError> {
        let job = self.job;
        let (flashes, dropped) = self.flashes();
        self.skip_n(
            "a pad on top of another pad of the same layer (only the first one is kept)",
            dropped,
        );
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
                .map(|v| ((v.at.x_nm.get(), v.at.y_nm.get()), ()))
                .collect(),
            nets: HashMap::new(),
            footprints: HashMap::new(),
            refs: HashSet::new(),
            packages_mirrored: false,
            taken: BTreeMap::new(),
        };
        let first = self.first_copper;
        let last = self.copper_order.last().copied().or(first);
        let mut sides: Vec<(Side, &OdbComponent)> = Vec::new();
        for (index, data) in job.step.layers.iter().enumerate() {
            let plan = &self.plans[index];
            if !plan.board || plan.kind != OdbLayerKind::Component {
                continue;
            }
            let Some(components) = &data.components else {
                continue;
            };
            // the name of the layer says the side; the place in the matrix when it does not
            let name = data.name.to_ascii_lowercase();
            let side = if name.ends_with("_bot") {
                Side::Bottom
            } else if name.ends_with("_top") {
                Side::Top
            } else {
                match (first, last) {
                    (Some(_), Some(l)) if index > l => Side::Bottom,
                    _ => Side::Top,
                }
            };
            sides.extend(components.components.iter().map(|c| (side, c)));
        }
        let bottom: Vec<&OdbComponent> = sides
            .iter()
            .filter(|(side, _)| *side == Side::Bottom)
            .map(|(_, c)| *c)
            .collect();
        state.packages_mirrored = self.packages_mirrored(&bottom);
        for (side, comp) in sides {
            self.part(comp, side, &tables, &mut state)?;
        }
        // a via carries its round ring only: any other pad at its place is not in the board
        let lost = self
            .board
            .vias
            .values()
            .filter(|v| {
                let key = (v.at.x_nm.get(), v.at.y_nm.get());
                let ring = PadShape::Circle {
                    diameter: v.diameter,
                };
                near(&state.taken, key).is_none()
                    && flashes
                        .iter()
                        .filter_map(|m| near(m, key))
                        .any(|(_, f)| f.shape.as_ref().ok().map(|s| s.shape) != Some(ring))
            })
            .count();
        self.skip_n(
            "a pad at a via that is not the round ring of the via (only the ring is kept)",
            lost,
        );
        // the pads that no toeprint and no via uses
        let mut free: BTreeMap<Key, Vec<usize>> = BTreeMap::new();
        for (i, map) in flashes.iter().enumerate() {
            for key in map.keys() {
                if near(&state.used, *key).is_none() {
                    free.entry(*key).or_default().push(i);
                }
            }
        }
        let stack = self.copper_ids.clone();
        if !self.lim.free_pads_as_parts {
            self.skip_n("a pad that belongs to no component", free.len());
            let loose = holes
                .keys()
                .filter(|k| near(&state.used, **k).is_none() && near(&free, **k).is_none())
                .count();
            self.skip_n("a hole that belongs to no pad", loose);
            return Ok(());
        }
        let mut n = 0usize;
        for (key, layers) in free {
            // the same place written a little apart on another layer is already a part
            if near(&state.used, key).is_some() {
                continue;
            }
            let Some(flash) = layers
                .first()
                .and_then(|i| flashes.get(*i))
                .and_then(|m| m.get(&key))
            else {
                continue;
            };
            let drilled = near(&holes, key).map(|(k, h)| (k, *h));
            let hole = drilled.map(|(_, h)| h);
            if hole.is_some() && differs_between_layers(&flashes, key, flash) {
                self.skip("a pad whose shape differs between copper layers (one shape was taken)");
            }
            let fitted = self.flash_shape(flash, hole)?;
            let ids: Vec<Id> = flashes
                .iter()
                .enumerate()
                .filter(|(_, m)| near(m, key).is_some())
                .filter_map(|(i, _)| stack.get(i).copied())
                .collect();
            let at = Point {
                x_nm: self.nm(key.0)?,
                y_nm: self.nm(key.1)?,
            };
            let origin = (OdbPoint { x: key.0, y: key.1 }, 0, Side::Top);
            let (shape, off) = flash.fit(fitted.shape, hole.is_some());
            let middle = (key.0.saturating_add(off.0), key.1.saturating_add(off.1));
            let pad = self.pad_of(
                flash,
                (shape, fitted.roundness),
                middle,
                hole,
                ids,
                "1".to_owned(),
                origin,
            )?;
            n += 1;
            let reference = format!("ODBP{n}");
            let placed = self.lone_part(reference.clone(), pad, at, &mut state)?;
            if fitted.enlarged {
                self.enlarged.insert(placed);
            }
            if let Some(shape) = fitted.note {
                self.approximated_pads.push(ApproximatedPad {
                    reference,
                    pad: "1".to_owned(),
                    symbol: flash.symbol.clone(),
                    shape,
                });
            }
            state.used.insert(key, ());
            if let Some((place, _)) = drilled {
                state.used.insert(place, ());
            }
        }
        let mut m = 0usize;
        for (key, hole) in &holes {
            if near(&state.used, *key).is_some() {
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
                copper: None,
            };
            let at = Point {
                x_nm: self.nm(key.0)?,
                y_nm: self.nm(key.1)?,
            };
            m += 1;
            if hole.plated {
                self.added_rings.push(AddedRing {
                    of: format!("ODBH{m}"),
                    at,
                    drill: self.nm(hole.diameter)?,
                    diameter: self.nm(size)?,
                });
            }
            self.lone_part(format!("ODBH{m}"), pad, at, &mut state)?;
        }
        self.board.pad_nets.sort_by_key(PadNet::pad_ref);
        Ok(())
    }
}

/// True when a copper layer has at this place a pad of another shape than `flash`.
fn differs_between_layers(flashes: &[BTreeMap<Key, Flash>], at: Key, flash: &Flash) -> bool {
    flashes
        .iter()
        .filter_map(|m| near(m, at))
        .any(|(_, other)| other.shape.as_ref().ok() != flash.shape.as_ref().ok())
}

/// The tables that the parts are made from.
struct Tables<'a> {
    flashes: &'a [BTreeMap<Key, Flash>],
    holes: &'a BTreeMap<Key, Hole>,
}

/// What the parts share while they are made.
struct State {
    used: BTreeMap<Key, ()>,
    nets: HashMap<String, Id>,
    footprints: Footprints,
    refs: HashSet<String>,
    packages_mirrored: bool,
    /// The places of the pads that the toeprints of the components use.
    taken: BTreeMap<Key, ()>,
}
