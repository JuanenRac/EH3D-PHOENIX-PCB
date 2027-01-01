// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-panel/src/compose.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The board of the panel: N copies of the boards of a plan, each moved to its place, turned and
//! mirrored as the plan says, with new ids for everything, and the marks of the panel (fiducials,
//! tooling holes and mouse bite holes) as parts of their own. The export of the layers
//! (`eh3d-phoenix-export`) then writes this board like any other, so the panel gets the copper,
//! the solder mask, the paste, the legend and the drill files of the boards without a second
//! writer of those files.
//!
//! A mirrored copy is the board seen from its other side: its positions are mirrored about the
//! vertical axis of its box, its layers change sides (the top copper layer becomes the bottom one,
//! the second layer the one before the last, a top legend layer the bottom one), its components
//! change sides and its text is written back to front.

use std::collections::BTreeMap;

use eh3d_phoenix_board::{
    Board, Component, Dimension, DimensionKind, Footprint, Id, Keepout, KeepoutSide, Layer,
    LayerKind, Net, Pad, PadNet, PadRef, PadShape, Segment, Side, SilkItem, TieCopper, Track, Via,
    Zone,
};
use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};

use crate::codes::{PanelError, LAYERS_DIFFER, PANEL_TOO_LARGE};
use crate::layout::{local_map, too_large, BoardShape, PanelPlan, Pt};
use crate::settings::PanelSettings;

const FULL_TURN_UDEG: i64 = 360_000_000;

/// Makes ids for the parts of the panel: the same plan always gives the same ids.
struct Ids {
    next: u64,
}

impl Ids {
    fn make(&mut self) -> Result<Id, PanelError> {
        self.next += 1;
        ObjectId::from_parts(1_900_000_000_000, (self.next & 0xfff) as u16, self.next)
            .map_err(|e| PanelError::new(PANEL_TOO_LARGE, format!("no id for a part: {e:?}")))
    }
}

/// Where the parts of one copy go.
struct Xf {
    source: Pt,
    width: i64,
    height: i64,
    rotation_deg: u32,
    mirror: bool,
    dest: Pt,
}

impl Xf {
    fn point(&self, p: Point) -> Result<Point, PanelError> {
        let q = local_map(
            p.x_nm.get() - self.source.x,
            p.y_nm.get() - self.source.y,
            self.width,
            self.height,
            self.rotation_deg,
            self.mirror,
        );
        Point::from_nm(self.dest.x + q.x, self.dest.y + q.y)
            .map_err(|_| too_large("a point leaves the coordinate range"))
    }

    /// The rotation of a component or of a text.
    fn angle(&self, angle: Udeg) -> Result<Udeg, PanelError> {
        let turn = i64::from(self.rotation_deg) * 1_000_000;
        let value = if self.mirror {
            turn - angle.get()
        } else {
            angle.get() + turn
        };
        Udeg::new(value.rem_euclid(FULL_TURN_UDEG))
            .map_err(|_| too_large("an angle leaves the range"))
    }

    /// Closed polygons (the cutouts of an outline or of a zone) moved, turned and mirrored.
    fn rings(&self, rings: &[Vec<Point>]) -> Result<Vec<Vec<Point>>, PanelError> {
        let mut out = Vec::with_capacity(rings.len());
        for ring in rings {
            let mut moved = Vec::with_capacity(ring.len());
            for p in ring {
                moved.push(self.point(*p)?);
            }
            out.push(moved);
        }
        Ok(out)
    }

    /// A dimension moved, turned and mirrored, on the layer `layer` of the panel. A quarter turn
    /// makes a horizontal dimension vertical and the other way round.
    fn dimension(&self, item: &Dimension, layer: Id) -> Result<Dimension, PanelError> {
        let from = self.point(item.from)?;
        let turned = self.rotation_deg % 180 == 90;
        let kind = match (item.kind, turned) {
            (DimensionKind::Horizontal, true) => DimensionKind::Vertical,
            (DimensionKind::Vertical, true) => DimensionKind::Horizontal,
            (kind, _) => kind,
        };
        let offset = match item.kind {
            // left of the line becomes right of it in a mirror
            DimensionKind::Aligned if self.mirror => nm(-item.offset.get())?,
            DimensionKind::Horizontal | DimensionKind::Vertical => {
                // a point of the dimension line says where the line goes
                let (mut x, mut y) = (item.from.x_nm.get(), item.from.y_nm.get());
                if item.kind == DimensionKind::Horizontal {
                    y += item.offset.get();
                } else {
                    x += item.offset.get();
                }
                let on_line = Point::from_nm(x, y)
                    .map_err(|_| too_large("a point leaves the coordinate range"))?;
                let moved = self.point(on_line)?;
                nm(if kind == DimensionKind::Horizontal {
                    moved.y_nm.get() - from.y_nm.get()
                } else {
                    moved.x_nm.get() - from.x_nm.get()
                })?
            }
            _ => item.offset,
        };
        Ok(Dimension {
            layer,
            kind,
            from,
            to: self.point(item.to)?,
            third: item.third.map(|p| self.point(p)).transpose()?,
            offset,
            text_height: item.text_height,
            stroke: item.stroke,
        })
    }

    fn path(&self, path: &[Segment]) -> Result<Vec<Segment>, PanelError> {
        let mut out = Vec::with_capacity(path.len());
        for piece in path {
            out.push(match piece {
                Segment::Line { start, end } => Segment::Line {
                    start: self.point(*start)?,
                    end: self.point(*end)?,
                },
                Segment::Arc { start, end, sweep } => Segment::Arc {
                    start: self.point(*start)?,
                    end: self.point(*end)?,
                    sweep: if self.mirror {
                        Udeg::new(-sweep.get())
                            .map_err(|_| too_large("a sweep leaves the range"))?
                    } else {
                        *sweep
                    },
                },
            });
        }
        Ok(out)
    }
}

fn nm(value: i64) -> Result<Nm, PanelError> {
    Nm::new(value).map_err(|_| too_large("a length leaves the range"))
}

fn point(x: i64, y: i64) -> Result<Point, PanelError> {
    Point::from_nm(x, y).map_err(|_| too_large("a point leaves the coordinate range"))
}

/// For each layer of a board (but the outline), the layer of the first board that is the same:
/// same kind, name and side.
fn layer_map(base: &Board, other: &Board, number: usize) -> Result<BTreeMap<Id, Id>, PanelError> {
    let mut map = BTreeMap::new();
    for (id, layer) in &other.layers {
        if layer.kind == LayerKind::Outline {
            continue;
        }
        let found = base
            .layers
            .iter()
            .find(|(_, b)| b.kind == layer.kind && b.name == layer.name && b.side == layer.side);
        match found {
            Some((base_id, _)) => {
                map.insert(*id, *base_id);
            }
            None => {
                return Err(PanelError::new(
                    LAYERS_DIFFER,
                    format!(
                        "board {number} has a layer {:?} that the first board does not have",
                        layer.name
                    ),
                ))
            }
        }
    }
    Ok(map)
}

/// The layer that a layer becomes on the other side of the board.
fn mirror_layers(panel: &Board) -> BTreeMap<Id, Id> {
    let mut map = BTreeMap::new();
    let n = panel.copper_stack.len();
    for (i, id) in panel.copper_stack.iter().enumerate() {
        map.insert(*id, panel.copper_stack[n - 1 - i]);
    }
    for (id, layer) in &panel.layers {
        if map.contains_key(id) {
            continue;
        }
        let other = layer.side.and_then(|side| {
            panel
                .layers
                .iter()
                .find(|(_, o)| o.kind == layer.kind && o.side.is_some() && o.side != Some(side))
                .map(|(other_id, _)| *other_id)
        });
        map.insert(*id, other.unwrap_or(*id));
    }
    map
}

/// The layers of the first board that the copies use, with the maps of the others.
struct Layers {
    maps: Vec<BTreeMap<Id, Id>>,
    mirror: BTreeMap<Id, Id>,
}

impl Layers {
    fn of(&self, board: usize, mirrored: bool, layer: Id) -> Option<Id> {
        let id = self.maps.get(board)?.get(&layer).copied()?;
        if mirrored {
            self.mirror.get(&id).copied()
        } else {
            Some(id)
        }
    }

    fn need(&self, board: usize, mirrored: bool, layer: Id) -> Result<Id, PanelError> {
        self.of(board, mirrored, layer).ok_or_else(|| {
            PanelError::new(
                LAYERS_DIFFER,
                format!(
                    "a part of board {} is on a layer that has no twin",
                    board + 1
                ),
            )
        })
    }
}

/// The top or bottom copper layer and the solder mask layer of a side.
fn side_layers(panel: &Board, side: Side) -> (Option<Id>, Option<Id>) {
    let by_side = |kind: LayerKind| {
        panel
            .layers
            .iter()
            .find(|(_, l)| l.kind == kind && l.side == Some(side))
            .map(|(id, _)| *id)
    };
    let copper = match (side, panel.copper_stack.len()) {
        (_, 0) => by_side(LayerKind::Copper),
        (Side::Top, _) => panel.copper_stack.first().copied(),
        (Side::Bottom, 1) => None,
        (Side::Bottom, _) => panel.copper_stack.last().copied(),
    };
    (copper, by_side(LayerKind::SolderMask))
}

fn plain_pad(
    ids: &mut Ids,
    shape_nm: i64,
    drill: Option<i64>,
    layers: Vec<Id>,
) -> Result<(Id, Pad), PanelError> {
    let pad = Pad {
        number: "1".to_owned(),
        shape: PadShape::Circle {
            diameter: nm(shape_nm)?,
        },
        at: point(0, 0)?,
        rotation: Udeg::ZERO,
        drill: drill.map(nm).transpose()?,
        layers,
        roundness: 0,
        plated: true,
        slot: None,
        margins: Default::default(),
        copper: None,
    };
    Ok((ids.make()?, pad))
}

/// A part of the panel that is not a part of a board: a fiducial, a tooling hole or a mouse bite
/// hole.
struct Hardware<'a> {
    out: &'a mut Board,
    ids: &'a mut Ids,
    footprints: BTreeMap<(u8, i64), Id>,
}

impl Hardware<'_> {
    fn place(&mut self, refdes: String, footprint: Id, at: Pt) -> Result<(), PanelError> {
        let id = self.ids.make()?;
        self.out.components.insert(
            id,
            Component {
                refdes,
                value: String::new(),
                symbol: None,
                footprint,
                at: point(at.x, at.y)?,
                rotation: Udeg::ZERO,
                side: Side::Top,
            },
        );
        Ok(())
    }

    /// The footprint of a hole of a diameter: one pad with a drill and on no layer, so it is a
    /// hole that is not plated and draws nothing.
    fn hole(&mut self, diameter: i64) -> Result<Id, PanelError> {
        if let Some(id) = self.footprints.get(&(0, diameter)) {
            return Ok(*id);
        }
        let (pad_id, mut pad) = plain_pad(self.ids, diameter, Some(diameter), Vec::new())?;
        // so that every file, the netlist of the tester too, says that it is not plated
        pad.plated = false;
        let id = self.ids.make()?;
        self.out.footprints.insert(
            id,
            Footprint {
                name: "PANEL_HOLE".to_owned(),
                pads: BTreeMap::from([(pad_id, pad)]),
            },
        );
        self.footprints.insert((0, diameter), id);
        Ok(id)
    }

    /// The footprint of a fiducial on a side: a copper circle and a solder mask opening around it.
    /// The opening is drawn larger than its pad by the expansion of the export, so the pad is
    /// smaller by as much.
    fn fiducial(
        &mut self,
        side: Side,
        copper_nm: i64,
        mask_nm: i64,
        expansion_nm: i64,
    ) -> Result<Option<Id>, PanelError> {
        let key = (if side == Side::Top { 1 } else { 2 }, copper_nm);
        if let Some(id) = self.footprints.get(&key) {
            return Ok(Some(*id));
        }
        let (copper, mask) = side_layers(self.out, side);
        let Some(copper) = copper else {
            return Ok(None);
        };
        let mut pads = BTreeMap::new();
        let (pad_id, pad) = plain_pad(self.ids, copper_nm, None, vec![copper])?;
        pads.insert(pad_id, pad);
        if let Some(mask) = mask {
            let opening = mask_nm
                .saturating_sub(expansion_nm.saturating_mul(2))
                .max(1);
            let (pad_id, mut pad) = plain_pad(self.ids, opening, None, vec![mask])?;
            pad.number = "2".to_owned();
            pads.insert(pad_id, pad);
        }
        let id = self.ids.make()?;
        self.out.footprints.insert(
            id,
            Footprint {
                name: "PANEL_FIDUCIAL".to_owned(),
                pads,
            },
        );
        self.footprints.insert(key, id);
        Ok(Some(id))
    }
}

/// The net of a copy that stands for a net of the board; a part that is on a net the board does not
/// have gets a net of the copy that has no name.
fn net_for(net_ids: &mut BTreeMap<Id, Id>, ids: &mut Ids, net: Id) -> Result<Id, PanelError> {
    if let Some(found) = net_ids.get(&net) {
        return Ok(*found);
    }
    let made = ids.make()?;
    net_ids.insert(net, made);
    Ok(made)
}

fn copy_suffix(settings: &PanelSettings, number: usize) -> String {
    if settings.copy_suffix {
        format!("{}{}", settings.copy_suffix_separator, number)
    } else {
        String::new()
    }
}

fn with_suffix(name: &str, suffix: &str) -> String {
    if name.is_empty() {
        String::new()
    } else {
        format!("{name}{suffix}")
    }
}

/// The openings that the boards have inside their outlines, as closed contours in the coordinates
/// of the panel (moved, turned and mirrored as the plan says), for the routed outline and the
/// drawings of the panel.
pub fn panel_openings(boards: &[Board], plan: &PanelPlan) -> Result<Vec<Vec<Pt>>, PanelError> {
    let mut shapes = Vec::with_capacity(boards.len());
    for board in boards {
        // the plan has already said whether rounded corners are taken
        shapes.push(BoardShape::from_board_with(board, true)?.0);
    }
    let mut out: Vec<Vec<Pt>> = Vec::new();
    for copy in &plan.copies {
        let (Some(source), Some(shape)) = (boards.get(copy.board), shapes.get(copy.board)) else {
            return Err(PanelError::new(
                LAYERS_DIFFER,
                format!(
                    "the plan names board {} of {}",
                    copy.board + 1,
                    boards.len()
                ),
            ));
        };
        let xf = Xf {
            source: shape.origin,
            width: shape.width,
            height: shape.height,
            rotation_deg: copy.rotation_deg,
            mirror: copy.mirror,
            dest: copy.origin,
        };
        let openings = source.cutout_polygons(&eh3d_phoenix_board::ArcSettings::current());
        for ring in xf.rings(&openings)? {
            out.push(
                ring.iter()
                    .map(|p| Pt {
                        x: p.x_nm.get(),
                        y: p.y_nm.get(),
                    })
                    .collect(),
            );
        }
    }
    Ok(out)
}

/// Makes the board of the panel from the boards of the plan. With `hardware` the fiducials, the
/// tooling holes and the mouse bite holes are parts of the board too; without it the board holds
/// only the copies (for the placement file and the bill of materials of the panel).
///
/// The first board gives the layers: every other board needs a layer of the same kind, name and
/// side for each of its own layers, and the same number of copper layers.
pub fn compose(
    boards: &[Board],
    plan: &PanelPlan,
    settings: &PanelSettings,
    mask_expansion_nm: i64,
    hardware: bool,
) -> Result<Board, PanelError> {
    let Some(base) = boards.first() else {
        return Err(PanelError::new(LAYERS_DIFFER, "there is no board"));
    };
    let mut shapes: Vec<BoardShape> = Vec::new();
    let mut maps: Vec<BTreeMap<Id, Id>> = Vec::new();
    for (index, board) in boards.iter().enumerate() {
        if board.copper_stack.len() != base.copper_stack.len() {
            return Err(PanelError::new(
                LAYERS_DIFFER,
                format!(
                    "board {} has {} copper layers in its stack and the first one {}",
                    index + 1,
                    board.copper_stack.len(),
                    base.copper_stack.len()
                ),
            ));
        }
        shapes.push(BoardShape::from_board_with(board, settings.box_rounded_corners)?.0);
        maps.push(layer_map(base, board, index + 1)?);
    }
    let mut out = Board {
        name: if base.name.trim().is_empty() {
            "panel".to_owned()
        } else {
            format!("{}_panel", base.name)
        },
        outline: vec![
            point(0, 0)?,
            point(plan.width, 0)?,
            point(plan.width, plan.height)?,
            point(0, plan.height)?,
        ],
        // Every field is named here: a new field of the board does not compile until it is
        // decided what the panel does with it. Those left empty are filled from the copies.
        outline_cutouts: Vec::new(),
        // the outline of the panel is a rectangle
        outline_arcs: Vec::new(),
        cutout_arcs: Vec::new(),
        keepouts: Vec::new(),
        layers: BTreeMap::new(),
        copper_stack: Vec::new(),
        nets: BTreeMap::new(),
        footprints: BTreeMap::new(),
        components: BTreeMap::new(),
        pad_nets: Vec::new(),
        tracks: BTreeMap::new(),
        vias: BTreeMap::new(),
        zones: BTreeMap::new(),
        silkscreen: BTreeMap::new(),
        test_points: Vec::new(),
        dimensions: BTreeMap::new(),
        zone_priorities: BTreeMap::new(),
        zone_reliefs: BTreeMap::new(),
        net_ties: BTreeMap::new(),
        net_tie_copper: BTreeMap::new(),
        unknown: Default::default(),
    };
    for (id, layer) in &base.layers {
        if layer.kind != LayerKind::Outline {
            out.layers.insert(
                *id,
                Layer {
                    name: layer.name.clone(),
                    kind: layer.kind,
                    side: layer.side,
                },
            );
        }
    }
    out.copper_stack = base.copper_stack.clone();
    let layers = Layers {
        maps,
        mirror: mirror_layers(&out),
    };
    let mut ids = Ids { next: 0 };
    let mut footprint_ids: BTreeMap<(usize, Id, bool), Id> = BTreeMap::new();
    let mut pad_nets: Vec<PadNet> = Vec::new();
    let mut test_points: Vec<PadRef> = Vec::new();
    for (index, copy) in plan.copies.iter().enumerate() {
        let source = boards.get(copy.board).ok_or_else(|| {
            PanelError::new(
                LAYERS_DIFFER,
                format!(
                    "the plan names board {} of {}",
                    copy.board + 1,
                    boards.len()
                ),
            )
        })?;
        let shape = &shapes[copy.board];
        let xf = Xf {
            source: shape.origin,
            width: shape.width,
            height: shape.height,
            rotation_deg: copy.rotation_deg,
            mirror: copy.mirror,
            dest: copy.origin,
        };
        let suffix = copy_suffix(settings, index + 1);
        let mut net_ids: BTreeMap<Id, Id> = BTreeMap::new();
        for (net_id, net) in &source.nets {
            let id = ids.make()?;
            net_ids.insert(*net_id, id);
            out.nets.insert(
                id,
                Net {
                    name: with_suffix(&net.name, &suffix),
                },
            );
        }
        let mut component_ids: BTreeMap<Id, Id> = BTreeMap::new();
        for (component_id, component) in &source.components {
            let Some(source_footprint) = source.footprints.get(&component.footprint) else {
                continue;
            };
            let key = (copy.board, component.footprint, copy.mirror);
            let footprint = match footprint_ids.get(&key) {
                Some(id) => *id,
                None => {
                    let mut pads = BTreeMap::new();
                    for (pad_id, pad) in &source_footprint.pads {
                        let mut on = Vec::new();
                        for layer in &pad.layers {
                            if let Some(found) = layers.of(copy.board, copy.mirror, *layer) {
                                on.push(found);
                            }
                        }
                        pads.insert(
                            *pad_id,
                            Pad {
                                number: pad.number.clone(),
                                shape: pad.shape,
                                at: pad.at,
                                // the footprint is the same part: a mirrored copy changes the side of
                                // the component, which already mirrors its pads
                                rotation: pad.rotation,
                                drill: pad.drill,
                                layers: on,
                                roundness: pad.roundness,
                                plated: pad.plated,
                                slot: pad.slot,
                                margins: pad.margins,
                                copper: pad.copper.clone(),
                            },
                        );
                    }
                    let id = ids.make()?;
                    out.footprints.insert(
                        id,
                        Footprint {
                            name: source_footprint.name.clone(),
                            pads,
                        },
                    );
                    // the bridge of a net tie is in the coordinates of the footprint: like the
                    // pads, only its layers change in a mirrored copy
                    out.set_net_ties(id, source.net_tie_groups(component.footprint).to_vec());
                    let mut bridge = Vec::new();
                    for piece in source.tie_copper(component.footprint) {
                        bridge.push(TieCopper {
                            layer: layers.need(copy.board, copy.mirror, piece.layer)?,
                            ..piece.clone()
                        });
                    }
                    out.set_tie_copper(id, bridge);
                    footprint_ids.insert(key, id);
                    id
                }
            };
            let id = ids.make()?;
            component_ids.insert(*component_id, id);
            out.components.insert(
                id,
                Component {
                    refdes: with_suffix(&component.refdes, &suffix),
                    value: component.value.clone(),
                    symbol: component.symbol,
                    footprint,
                    at: xf.point(component.at)?,
                    rotation: xf.angle(component.rotation)?,
                    side: match (component.side, copy.mirror) {
                        (Side::Top, true) => Side::Bottom,
                        (Side::Bottom, true) => Side::Top,
                        (side, false) => side,
                    },
                },
            );
        }
        for pad_net in &source.pad_nets {
            if let (Some(component), Some(net)) = (
                component_ids.get(&pad_net.component),
                net_ids.get(&pad_net.net),
            ) {
                pad_nets.push(PadNet {
                    component: *component,
                    pad: pad_net.pad,
                    net: *net,
                });
            }
        }
        for mark in &source.test_points {
            if let Some(component) = component_ids.get(&mark.component) {
                test_points.push(PadRef {
                    component: *component,
                    pad: mark.pad,
                });
            }
        }
        for track in source.tracks.values() {
            let net = net_for(&mut net_ids, &mut ids, track.net)?;
            let id = ids.make()?;
            out.tracks.insert(
                id,
                Track {
                    net,
                    layer: layers.need(copy.board, copy.mirror, track.layer)?,
                    width: track.width,
                    path: xf.path(&track.path)?,
                },
            );
        }
        for via in source.vias.values() {
            let net = net_for(&mut net_ids, &mut ids, via.net)?;
            let id = ids.make()?;
            out.vias.insert(
                id,
                Via {
                    net,
                    at: xf.point(via.at)?,
                    drill: via.drill,
                    diameter: via.diameter,
                    from_layer: layers.need(copy.board, copy.mirror, via.from_layer)?,
                    to_layer: layers.need(copy.board, copy.mirror, via.to_layer)?,
                },
            );
        }
        for (source_zone, zone) in &source.zones {
            let net = net_for(&mut net_ids, &mut ids, zone.net)?;
            let mut outline = Vec::with_capacity(zone.outline.len());
            for p in &zone.outline {
                outline.push(xf.point(*p)?);
            }
            let cutouts = xf.rings(&zone.cutouts)?;
            let id = ids.make()?;
            out.zones.insert(
                id,
                Zone {
                    net,
                    layer: layers.need(copy.board, copy.mirror, zone.layer)?,
                    outline,
                    clearance: zone.clearance,
                    cutouts,
                },
            );
            out.set_zone_priority(id, source.zone_priority(*source_zone));
            out.set_zone_relief(id, source.zone_relief(*source_zone));
        }
        let before = out.outline_cutouts.len();
        out.outline_cutouts
            .extend(xf.rings(&source.outline_cutouts)?);
        for arc in &source.cutout_arcs {
            if arc.cutout as usize >= source.outline_cutouts.len() {
                continue;
            }
            let cutout = u32::try_from(before + arc.cutout as usize)
                .map_err(|_| too_large("there are too many cutouts"))?;
            // a mirrored copy turns the other way
            let sweep = if copy.mirror {
                Udeg::new(-arc.sweep.get()).map_err(|_| too_large("a sweep leaves the range"))?
            } else {
                arc.sweep
            };
            out.cutout_arcs.push(eh3d_phoenix_board::CutoutArc {
                cutout,
                edge: arc.edge,
                sweep,
            });
        }
        for keepout in &source.keepouts {
            // a mirrored copy swaps the two faces
            let side = match (keepout.side, copy.mirror) {
                (KeepoutSide::Top, true) => KeepoutSide::Bottom,
                (KeepoutSide::Bottom, true) => KeepoutSide::Top,
                (side, _) => side,
            };
            for outline in xf.rings(std::slice::from_ref(&keepout.outline))? {
                out.keepouts.push(Keepout {
                    kind: keepout.kind,
                    side,
                    height: keepout.height,
                    outline,
                });
            }
        }
        for item in source.silkscreen.values() {
            let moved = match item {
                SilkItem::Text {
                    layer,
                    at,
                    text,
                    height,
                    stroke,
                    rotation,
                    mirrored,
                } => SilkItem::Text {
                    layer: layers.need(copy.board, copy.mirror, *layer)?,
                    at: xf.point(*at)?,
                    text: text.clone(),
                    height: *height,
                    stroke: *stroke,
                    rotation: xf.angle(*rotation)?,
                    mirrored: *mirrored != copy.mirror,
                },
                SilkItem::Stroke { layer, width, path } => SilkItem::Stroke {
                    layer: layers.need(copy.board, copy.mirror, *layer)?,
                    width: *width,
                    path: xf.path(path)?,
                },
            };
            let id = ids.make()?;
            out.silkscreen.insert(id, moved);
        }
        for item in source.dimensions.values() {
            let layer = layers.need(copy.board, copy.mirror, item.layer)?;
            let id = ids.make()?;
            out.dimensions.insert(id, xf.dimension(item, layer)?);
        }
    }
    pad_nets.sort_by_key(PadNet::pad_ref);
    out.pad_nets = pad_nets;
    test_points.sort();
    out.test_points = test_points;

    if hardware {
        let mut parts = Hardware {
            out: &mut out,
            ids: &mut ids,
            footprints: BTreeMap::new(),
        };
        let mut tooling = 0usize;
        let mut bites = 0usize;
        for hole in &plan.holes {
            let (prefix, counter) = match hole.kind {
                crate::layout::HoleKind::Tooling => ("TOOL", &mut tooling),
                crate::layout::HoleKind::MouseBite => ("MB", &mut bites),
                _ => continue,
            };
            *counter += 1;
            let footprint = parts.hole(hole.diameter)?;
            parts.place(format!("{prefix}{counter}"), footprint, hole.at)?;
        }
        let sides: &[(Side, &str)] = if settings.fiducials_both_sides {
            &[(Side::Top, ""), (Side::Bottom, "B")]
        } else {
            &[(Side::Top, "")]
        };
        let marks = plan
            .fiducials
            .iter()
            .map(|m| ("FID", m))
            .chain(plan.local_fiducials.iter().map(|m| ("FIDL", m)));
        let mut counts = (0usize, 0usize);
        for (prefix, mark) in marks {
            let counter = if prefix == "FID" {
                &mut counts.0
            } else {
                &mut counts.1
            };
            *counter += 1;
            let number = *counter;
            for (side, tail) in sides {
                let Some(footprint) = parts.fiducial(
                    *side,
                    mark.copper_diameter,
                    mark.mask_diameter,
                    mask_expansion_nm,
                )?
                else {
                    continue;
                };
                parts.place(format!("{prefix}{number}{tail}"), footprint, mark.at)?;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::plan;

    const MM: i64 = 1_000_000;

    fn id(n: u64) -> Id {
        ObjectId::from_parts(1_700_000_000_000, (n & 0xfff) as u16, n).unwrap()
    }

    fn pt(x: i64, y: i64) -> Point {
        Point::from_nm(x * MM, y * MM).unwrap()
    }

    /// A board of 30 by 20 mm with two copper layers, a mask and a legend on each side, one
    /// resistor with two pads, a through-hole pad, a track, a via, a zone and a text.
    fn sample(name: &str) -> Board {
        let (top, bottom, mask_top, mask_bottom, silk_top, silk_bottom, outline_layer) =
            (id(1), id(2), id(3), id(4), id(5), id(6), id(7));
        let mut b = Board {
            name: name.to_owned(),
            outline: vec![pt(0, 0), pt(30, 0), pt(30, 20), pt(0, 20)],
            ..Board::default()
        };
        for (layer, text, kind, side) in [
            (top, "Top", LayerKind::Copper, Some(Side::Top)),
            (bottom, "Bottom", LayerKind::Copper, Some(Side::Bottom)),
            (mask_top, "Mask top", LayerKind::SolderMask, Some(Side::Top)),
            (
                mask_bottom,
                "Mask bottom",
                LayerKind::SolderMask,
                Some(Side::Bottom),
            ),
            (
                silk_top,
                "Legend top",
                LayerKind::Silkscreen,
                Some(Side::Top),
            ),
            (
                silk_bottom,
                "Legend bottom",
                LayerKind::Silkscreen,
                Some(Side::Bottom),
            ),
            (outline_layer, "Outline", LayerKind::Outline, None),
        ] {
            b.layers.insert(
                layer,
                Layer {
                    name: text.to_owned(),
                    kind,
                    side,
                },
            );
        }
        b.copper_stack = vec![top, bottom];
        let net = id(10);
        b.nets.insert(
            net,
            Net {
                name: "SIG".to_owned(),
            },
        );
        let (smd, thru) = (id(20), id(21));
        let pad = |number: &str, x: i64, drill: Option<i64>, layers: Vec<Id>| Pad {
            number: number.to_owned(),
            shape: PadShape::Rect {
                width: Nm::new(1_200_000).unwrap(),
                height: Nm::new(1_000_000).unwrap(),
            },
            at: Point::from_nm(x, 0).unwrap(),
            rotation: Udeg::ZERO,
            drill: drill.map(|d| Nm::new(d).unwrap()),
            layers,
            roundness: 0,
            plated: true,
            slot: None,
            margins: Default::default(),
            copper: None,
        };
        b.footprints.insert(
            smd,
            Footprint {
                name: "R0603".to_owned(),
                pads: BTreeMap::from([
                    (id(30), pad("1", -800_000, None, vec![top, mask_top])),
                    (id(31), pad("2", 800_000, None, vec![top, mask_top])),
                ]),
            },
        );
        b.footprints.insert(
            thru,
            Footprint {
                name: "HEADER".to_owned(),
                pads: BTreeMap::from([(
                    id(32),
                    pad(
                        "1",
                        0,
                        Some(900_000),
                        vec![top, bottom, mask_top, mask_bottom],
                    ),
                )]),
            },
        );
        b.components.insert(
            id(40),
            Component {
                refdes: "R1".to_owned(),
                value: "10k".to_owned(),
                symbol: None,
                footprint: smd,
                at: pt(10, 5),
                rotation: Udeg::ZERO,
                side: Side::Top,
            },
        );
        b.components.insert(
            id(41),
            Component {
                refdes: "J1".to_owned(),
                value: String::new(),
                symbol: None,
                footprint: thru,
                at: pt(25, 15),
                rotation: Udeg::new(90_000_000).unwrap(),
                side: Side::Top,
            },
        );
        b.pad_nets = vec![
            PadNet {
                component: id(40),
                pad: id(30),
                net,
            },
            PadNet {
                component: id(41),
                pad: id(32),
                net,
            },
        ];
        b.pad_nets.sort_by_key(PadNet::pad_ref);
        b.tracks.insert(
            id(50),
            Track {
                net,
                layer: top,
                width: Nm::new(250_000).unwrap(),
                path: vec![Segment::Line {
                    start: pt(10, 5),
                    end: pt(25, 15),
                }],
            },
        );
        b.vias.insert(
            id(51),
            Via {
                net,
                at: pt(5, 5),
                drill: Nm::new(300_000).unwrap(),
                diameter: Nm::new(600_000).unwrap(),
                from_layer: top,
                to_layer: bottom,
            },
        );
        b.zones.insert(
            id(52),
            Zone {
                net,
                layer: bottom,
                outline: vec![pt(1, 1), pt(9, 1), pt(9, 9), pt(1, 9)],
                clearance: Nm::new(200_000).unwrap(),
                cutouts: Vec::new(),
            },
        );
        b.silkscreen.insert(
            id(53),
            SilkItem::Text {
                layer: silk_top,
                at: pt(2, 17),
                text: "R1".to_owned(),
                height: Nm::new(1_000_000).unwrap(),
                stroke: Nm::new(150_000).unwrap(),
                rotation: Udeg::ZERO,
                mirrored: false,
            },
        );
        b
    }

    fn panel_of(board: &Board, text: &str) -> (PanelSettings, PanelPlan) {
        let settings = PanelSettings::parse(text).unwrap();
        let (shape, _) = BoardShape::from_board(board).unwrap();
        let plan = plan(&shape, &settings).unwrap();
        (settings, plan)
    }

    #[test]
    fn a_matrix_holds_n_copies_of_every_part_with_new_ids() {
        let board = sample("one");
        let (settings, plan) = panel_of(&board, "columns = 3\nrows = 2\n");
        let panel = compose(
            std::slice::from_ref(&board),
            &plan,
            &settings,
            50_000,
            false,
        )
        .unwrap();
        assert_eq!(panel.name, "one_panel");
        assert_eq!(panel.components.len(), 6 * 2);
        assert_eq!(panel.tracks.len(), 6);
        assert_eq!(panel.vias.len(), 6);
        assert_eq!(panel.zones.len(), 6);
        assert_eq!(panel.silkscreen.len(), 6);
        assert_eq!(panel.nets.len(), 6);
        assert_eq!(panel.pad_nets.len(), 12);
        // no outline layer, the same other layers
        assert_eq!(panel.layers.len(), board.layers.len() - 1);
        assert_eq!(panel.copper_stack, board.copper_stack);
        // the pad nets are sorted, so the net of a pad can be found
        assert!(panel
            .pad_nets
            .windows(2)
            .all(|w| w[0].pad_ref() < w[1].pad_ref()));
        // a copy is the board moved: the first copy of the via is at the origin of the first box
        let origin = plan.copies[0].origin;
        assert!(panel
            .vias
            .values()
            .any(|v| v.at.x_nm.get() == origin.x + 5 * MM && v.at.y_nm.get() == origin.y + 5 * MM));
        // the same plan gives the same panel
        let again = compose(&[board], &plan, &settings, 50_000, false).unwrap();
        assert_eq!(panel, again);
    }

    #[test]
    fn the_plan_counts_a_hole_that_is_not_plated_as_such_even_on_copper() {
        let mut board = sample("one");
        let (before, _) = crate::layout::BoardShape::from_board(&board).unwrap();
        for footprint in board.footprints.values_mut() {
            if footprint.name == "HEADER" {
                for pad in footprint.pads.values_mut() {
                    pad.plated = false;
                }
            }
        }
        let (after, _) = crate::layout::BoardShape::from_board(&board).unwrap();
        let plated =
            |holes: &[(bool, crate::layout::Pt, i64)]| holes.iter().filter(|h| h.0).count();
        assert_eq!(after.holes.len(), before.holes.len());
        assert!(plated(&after.holes) < plated(&before.holes));
    }

    #[test]
    fn a_copy_keeps_the_holes_not_plated_the_round_corners_and_the_turn_of_its_pads() {
        let mut board = sample("one");
        for footprint in board.footprints.values_mut() {
            for pad in footprint.pads.values_mut() {
                if footprint.name == "HEADER" {
                    pad.plated = false;
                } else {
                    pad.roundness = 500;
                    pad.rotation = Udeg::new(30_000_000).unwrap();
                }
            }
        }
        for text in [
            "columns = 2
rows = 1
",
            "columns = 1
rows = 1
copy_mirror = true
",
        ] {
            let (settings, plan) = panel_of(&board, text);
            let panel = compose(std::slice::from_ref(&board), &plan, &settings, 0, true).unwrap();
            let header = panel
                .footprints
                .values()
                .find(|f| f.name == "HEADER")
                .unwrap();
            assert!(header.pads.values().all(Pad::is_npth), "{text}");
            // and the holes of the rails, when there are any
            assert!(panel
                .footprints
                .values()
                .filter(|f| f.name == "PANEL_HOLE")
                .all(|f| f.pads.values().all(Pad::is_npth)));
            let smd = panel
                .footprints
                .values()
                .find(|f| f.name == "R0603")
                .unwrap();
            // the same part: the component changes side, the footprint does not
            assert!(smd
                .pads
                .values()
                .all(|p| p.roundness == 500 && p.rotation.get() == 30_000_000));
        }
    }

    #[test]
    fn the_test_point_marks_go_to_every_copy() {
        let mut board = sample("one");
        let (component, footprint) = board
            .components
            .iter()
            .next()
            .map(|(id, c)| (*id, c.footprint))
            .unwrap();
        let pad = *board.footprints[&footprint].pads.keys().next().unwrap();
        assert!(board.mark_test_point(PadRef { component, pad }));
        let (settings, plan) = panel_of(&board, "columns = 3\nrows = 2\n");
        let panel = compose(
            std::slice::from_ref(&board),
            &plan,
            &settings,
            50_000,
            false,
        )
        .unwrap();
        assert_eq!(panel.test_points.len(), 6);
        assert!(panel.test_points.windows(2).all(|w| w[0] < w[1]));
        for mark in &panel.test_points {
            let has = panel
                .components
                .get(&mark.component)
                .and_then(|c| panel.footprints.get(&c.footprint))
                .is_some_and(|f| f.pads.contains_key(&mark.pad));
            assert!(has, "{mark:?}");
        }
    }

    #[test]
    fn the_copies_can_carry_their_number_on_the_names() {
        let board = sample("one");
        let (settings, plan) = panel_of(&board, "columns = 2\nrows = 1\ncopy_suffix = true\n");
        let panel = compose(std::slice::from_ref(&board), &plan, &settings, 0, false).unwrap();
        let mut refdes: Vec<&str> = panel
            .components
            .values()
            .map(|c| c.refdes.as_str())
            .collect();
        refdes.sort_unstable();
        assert_eq!(refdes, ["J1_1", "J1_2", "R1_1", "R1_2"]);
        let mut nets: Vec<&str> = panel.nets.values().map(|n| n.name.as_str()).collect();
        nets.sort_unstable();
        assert_eq!(nets, ["SIG_1", "SIG_2"]);
        let plain = PanelSettings::parse("columns = 2\nrows = 1\n").unwrap();
        let panel = compose(&[board], &plan, &plain, 0, false).unwrap();
        assert!(
            panel
                .components
                .values()
                .filter(|c| c.refdes == "R1")
                .count()
                == 2
        );
    }

    #[test]
    fn a_turned_copy_moves_its_pads_where_the_turned_board_has_them() {
        let board = sample("one");
        let (settings, plan) = panel_of(&board, "columns = 1\nrows = 1\ncopy_rotation_deg = 90\n");
        let panel = compose(std::slice::from_ref(&board), &plan, &settings, 0, false).unwrap();
        // the resistor R1 at (10, 5) of a box of 30 by 20, turned 90 degrees: (20 - 5, 10) = (15, 10)
        let origin = plan.copies[0].origin;
        let r1 = panel
            .components
            .values()
            .find(|c| c.refdes == "R1")
            .unwrap();
        assert_eq!(
            (r1.at.x_nm.get(), r1.at.y_nm.get()),
            (origin.x + 15 * MM, origin.y + 10 * MM)
        );
        assert_eq!(r1.rotation.get(), 90_000_000);
        let j1 = panel
            .components
            .values()
            .find(|c| c.refdes == "J1")
            .unwrap();
        assert_eq!(j1.rotation.get(), 180_000_000);
        assert_eq!(plan.copies[0].width, 20 * MM);
    }

    #[test]
    fn a_mirrored_copy_is_the_board_seen_from_the_other_side() {
        let board = sample("one");
        let (settings, plan) = panel_of(&board, "columns = 1\nrows = 1\ncopy_mirror = true\n");
        let panel = compose(std::slice::from_ref(&board), &plan, &settings, 0, false).unwrap();
        let origin = plan.copies[0].origin;
        // the via at (5, 5) in a box 30 wide goes to (25, 5) and its layers change sides
        let via = panel.vias.values().next().unwrap();
        assert_eq!(via.at.x_nm.get(), origin.x + 25 * MM);
        assert_eq!(via.from_layer, id(2));
        assert_eq!(via.to_layer, id(1));
        // the track was on the top layer and is now on the bottom layer
        assert_eq!(panel.tracks.values().next().unwrap().layer, id(2));
        // the text is on the bottom legend, written back to front
        match panel.silkscreen.values().next().unwrap() {
            SilkItem::Text {
                layer, mirrored, ..
            } => {
                assert_eq!(*layer, id(6));
                assert!(*mirrored);
            }
            other => panic!("{other:?}"),
        }
        // the components are on the other side and the pads of their footprints on the other layers
        assert!(panel.components.values().all(|c| c.side == Side::Bottom));
        let smd = panel
            .footprints
            .values()
            .find(|f| f.name == "R0603")
            .unwrap();
        assert!(smd.pads.values().all(|p| p.layers == [id(2), id(4)]));
        // the zone was on the bottom layer and is now on the top one
        assert_eq!(panel.zones.values().next().unwrap().layer, id(1));
    }

    #[test]
    fn the_cutouts_of_the_outline_and_of_a_zone_go_to_every_copy_moved_and_mirrored() {
        let mut board = sample("one");
        board.outline_cutouts = vec![vec![pt(10, 5), pt(14, 5), pt(14, 9), pt(10, 9)]];
        board
            .zones
            .values_mut()
            .next()
            .unwrap()
            .cutouts
            .push(vec![pt(2, 2), pt(4, 2), pt(4, 4)]);
        let (settings, plan) = panel_of(&board, "columns = 2\nrows = 1\n");
        let panel = compose(std::slice::from_ref(&board), &plan, &settings, 0, false).unwrap();
        // one opening and one zone cutout for each of the two copies
        assert_eq!(panel.outline_cutouts.len(), 2);
        assert!(panel.zones.values().all(|z| z.cutouts.len() == 1));
        let o = plan.copies[0].origin;
        let xs: Vec<i64> = panel.outline_cutouts[0]
            .iter()
            .map(|p| p.x_nm.get())
            .collect();
        assert_eq!(
            xs,
            vec![o.x + 10 * MM, o.x + 14 * MM, o.x + 14 * MM, o.x + 10 * MM]
        );
        let again = compose(std::slice::from_ref(&board), &plan, &settings, 0, false).unwrap();
        assert_eq!(panel, again);
        // seen from the other side, x goes to 30 - x: the opening spans 16 to 20 mm
        let (settings, plan) = panel_of(&board, "columns = 1\nrows = 1\ncopy_mirror = true\n");
        let mirrored = compose(std::slice::from_ref(&board), &plan, &settings, 0, false).unwrap();
        let o = plan.copies[0].origin;
        let mut xs: Vec<i64> = mirrored.outline_cutouts[0]
            .iter()
            .map(|p| p.x_nm.get())
            .collect();
        xs.sort_unstable();
        assert_eq!((xs[0], xs[3]), (o.x + 16 * MM, o.x + 20 * MM));
        // the triangle of the zone: 2 to 4 mm becomes 26 to 28 mm
        let zone = mirrored.zones.values().next().unwrap();
        let mut zx: Vec<i64> = zone.cutouts[0].iter().map(|p| p.x_nm.get()).collect();
        zx.sort_unstable();
        assert_eq!((zx[0], zx[2]), (o.x + 26 * MM, o.x + 28 * MM));
    }

    #[test]
    fn the_keep_outs_go_to_every_copy_and_a_mirrored_one_swaps_the_faces() {
        let mut board = sample("one");
        board.keepouts.push(Keepout {
            kind: eh3d_phoenix_board::KeepoutKind::Route,
            side: KeepoutSide::Top,
            height: None,
            outline: vec![pt(10, 5), pt(14, 5), pt(14, 9)],
        });
        let (settings, plan) = panel_of(&board, "columns = 2\nrows = 1\n");
        let panel = compose(std::slice::from_ref(&board), &plan, &settings, 0, false).unwrap();
        assert_eq!(panel.keepouts.len(), 2);
        assert!(panel.keepouts.iter().all(|k| k.side == KeepoutSide::Top));
        let (settings, plan) = panel_of(&board, "columns = 1\nrows = 1\ncopy_mirror = true\n");
        let mirrored = compose(std::slice::from_ref(&board), &plan, &settings, 0, false).unwrap();
        assert_eq!(mirrored.keepouts[0].side, KeepoutSide::Bottom);
    }

    /// The sample with a bridge of a net tie between the two pads of its resistor.
    fn tied() -> Board {
        let mut board = sample("tied");
        board.set_net_ties(id(20), vec![vec!["1".to_owned(), "2".to_owned()]]);
        board.set_tie_copper(
            id(20),
            vec![TieCopper {
                layer: id(1),
                points: vec![
                    Point::from_nm(-800_000, 0).unwrap(),
                    Point::from_nm(800_000, 0).unwrap(),
                ],
                width: Nm::new(300_000).unwrap(),
                filled: false,
            }],
        );
        board
    }

    #[test]
    fn the_bridge_of_a_net_tie_goes_to_every_copy() {
        let board = tied();
        for (text, mirrored) in [
            ("columns = 2\nrows = 1\n", false),
            (
                "columns = 2\nrows = 1\ncopy_rotation_deg = 90\ncopy_mirror = true\n",
                true,
            ),
        ] {
            let (settings, plan) = panel_of(&board, text);
            let panel = compose(std::slice::from_ref(&board), &plan, &settings, 0, true).unwrap();
            let bridges = eh3d_phoenix_board::placed_tie_copper(&panel);
            assert_eq!(bridges.len(), 2, "{text}");
            for bridge in &bridges {
                let part = &panel.components[&bridge.component];
                assert!(panel.is_net_tied(part.footprint, "1", "2"), "{text}");
                // the bridge is on the face of its part and reaches the centres of its pads
                let layer = if mirrored { id(2) } else { id(1) };
                assert_eq!(bridge.layer, layer, "{text}");
                let footprint = &panel.footprints[&part.footprint];
                let mut centres: Vec<(i64, i64)> = footprint
                    .pads
                    .keys()
                    .map(|pad| {
                        let at = eh3d_phoenix_board::connectivity::pad_position(
                            &panel,
                            PadRef {
                                component: bridge.component,
                                pad: *pad,
                            },
                        )
                        .unwrap();
                        (at.x_nm.get(), at.y_nm.get())
                    })
                    .collect();
                let mut ends: Vec<(i64, i64)> = bridge
                    .points
                    .iter()
                    .map(|p| (p.x_nm.get(), p.y_nm.get()))
                    .collect();
                centres.sort_unstable();
                ends.sort_unstable();
                assert_eq!(ends, centres, "{text}");
            }
        }
    }

    #[test]
    fn the_dimensions_go_to_every_copy_turned_and_mirrored_with_their_line() {
        let mut board = sample("one");
        board.layers.insert(
            id(8),
            Layer {
                name: "Documentation".to_owned(),
                kind: LayerKind::Documentation,
                side: None,
            },
        );
        let dimension = |kind| Dimension {
            layer: id(8),
            kind,
            from: pt(2, 3),
            to: pt(12, 7),
            third: None,
            offset: Nm::new(2 * MM).unwrap(),
            text_height: Nm::new(1_000_000).unwrap(),
            stroke: Nm::new(150_000).unwrap(),
        };
        board
            .dimensions
            .insert(id(60), dimension(DimensionKind::Horizontal));
        board
            .dimensions
            .insert(id(61), dimension(DimensionKind::Aligned));
        let one = |text: &str| {
            let (settings, plan) = panel_of(&board, text);
            let panel = compose(std::slice::from_ref(&board), &plan, &settings, 0, false).unwrap();
            let found: Vec<Dimension> = panel.dimensions.values().cloned().collect();
            (plan.copies[0].origin, found)
        };
        let (_, two) = one("columns = 2\nrows = 1\n");
        assert_eq!(two.len(), 4);
        // a quarter turn: (x, y) goes to (20 - y, x), so the line at y = 5 mm is at x = 15 mm
        let (o, turned) = one("columns = 1\nrows = 1\ncopy_rotation_deg = 90\n");
        assert_eq!(turned[0].kind, DimensionKind::Vertical);
        assert_eq!(turned[0].from.x_nm.get(), o.x + 17 * MM);
        assert_eq!(turned[0].from.y_nm.get(), o.y + 2 * MM);
        assert_eq!(turned[0].offset.get(), -2 * MM);
        assert_eq!(turned[1].kind, DimensionKind::Aligned);
        assert_eq!(turned[1].offset.get(), 2 * MM);
        // in a mirror the horizontal line stays above and the aligned one changes its side
        let (_, mirrored) = one("columns = 1\nrows = 1\ncopy_mirror = true\n");
        assert_eq!(mirrored[0].kind, DimensionKind::Horizontal);
        assert_eq!(mirrored[0].offset.get(), 2 * MM);
        assert_eq!(mirrored[1].offset.get(), -2 * MM);
    }

    #[test]
    fn the_openings_of_the_panel_are_the_cutouts_of_the_copies_in_nanometres() {
        let mut board = sample("one");
        board.outline_cutouts = vec![vec![pt(10, 5), pt(14, 5), pt(14, 9)]];
        let (_, plan) = panel_of(&board, "columns = 2\nrows = 1\n");
        let rings = panel_openings(std::slice::from_ref(&board), &plan).unwrap();
        assert_eq!(rings.len(), 2);
        assert_eq!(rings[1].len(), 3);
        let o = plan.copies[1].origin;
        assert_eq!(
            rings[1][2],
            Pt {
                x: o.x + 14 * MM,
                y: o.y + 9 * MM
            }
        );
        // the same openings as the board of the panel has
        let (settings, _) = panel_of(&board, "columns = 2\nrows = 1\n");
        let panel = compose(std::slice::from_ref(&board), &plan, &settings, 0, false).unwrap();
        let from_panel: Vec<Vec<Pt>> = panel
            .outline_cutouts
            .iter()
            .map(|r| {
                r.iter()
                    .map(|p| Pt {
                        x: p.x_nm.get(),
                        y: p.y_nm.get(),
                    })
                    .collect()
            })
            .collect();
        assert_eq!(rings, from_panel);
        // a board without openings gives none
        let plain = sample("two");
        let (_, plan) = panel_of(&plain, "columns = 2\nrows = 1\n");
        assert!(panel_openings(&[plain], &plan).unwrap().is_empty());
    }

    #[test]
    fn the_marks_are_parts_of_the_panel_only_when_asked_for() {
        let board = sample("one");
        let (settings, plan) =
            panel_of(&board, "columns = 2\nrows = 1\nlocal_fiducial_count = 2\n");
        let bare = compose(
            std::slice::from_ref(&board),
            &plan,
            &settings,
            50_000,
            false,
        )
        .unwrap();
        let full = compose(&[board], &plan, &settings, 50_000, true).unwrap();
        // 3 global fiducials, 4 tooling holes, 4 local fiducials on 2 boards, and the mouse bites
        let bites = plan
            .holes
            .iter()
            .filter(|h| h.kind == crate::layout::HoleKind::MouseBite)
            .count();
        assert_eq!(
            full.components.len(),
            bare.components.len() + 3 + 4 + 4 + bites
        );
        assert!(full.footprints.values().any(|f| f.name == "PANEL_FIDUCIAL"));
        let fiducial = full
            .footprints
            .values()
            .find(|f| f.name == "PANEL_FIDUCIAL")
            .unwrap();
        // the opening is 2 mm; the export adds 0.05 mm on each side, so the pad is 1.9 mm
        assert!(fiducial.pads.values().any(
            |p| matches!(p.shape, PadShape::Circle { diameter } if diameter.get() == 1_900_000)
        ));
        let hole = full
            .footprints
            .values()
            .find(|f| f.name == "PANEL_HOLE")
            .unwrap();
        assert!(hole
            .pads
            .values()
            .all(|p| p.layers.is_empty() && p.drill.is_some()));
    }

    #[test]
    fn boards_with_other_layers_are_refused() {
        let first = sample("one");
        let mut second = sample("two");
        let layer = second.layers.get_mut(&id(3)).unwrap();
        layer.name = "Other".to_owned();
        let settings = PanelSettings::parse("frame = none\n").unwrap();
        let shapes = [
            BoardShape::from_board(&first).unwrap().0,
            BoardShape::from_board(&second).unwrap().0,
        ];
        let items = crate::mixed::items_from_settings(2, &settings);
        let plan = crate::mixed::plan_items(&shapes, &items, &settings).unwrap();
        let e = compose(&[first.clone(), second], &plan, &settings, 0, false).unwrap_err();
        assert_eq!(e.code, LAYERS_DIFFER);
        let mut third = sample("three");
        third.copper_stack.pop();
        let e = compose(&[first, third], &plan, &settings, 0, false).unwrap_err();
        assert_eq!(e.code, LAYERS_DIFFER);
    }
}
