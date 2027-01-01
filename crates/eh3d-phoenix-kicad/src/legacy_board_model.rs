// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_board_model.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A board of KiCad 4 and 5 that is not an s-expression (`.brd`, `PCBNEW-BOARD Version 1`) read
//! into the board model, written from the description of the text format.
//!
//! What is read: the copper layers (from `LayerCount`), the nets (`$EQUIPOT`), the footprints with
//! their pads and the net of each pad (`$MODULE`, `$PAD`), the tracks and vias (`$TRACK`), the
//! zones (`$CZONE_OUTLINE`: outline, openings, clearance and priority), the outline drawn on
//! the edge layer (`$DRAWSEGMENT`: lines, arcs and circles) and the silkscreen of the board
//! (`$DRAWSEGMENT` and `$TEXTPCB` on layers 20 and 21; with `footprint_silk` the drawings and
//! shown texts of the footprints too). Lengths are tenths of a mil unless
//! `$GENERAL` says `Units mm`; they become whole nanometres with the y axis turned to point up.
//! Angles are tenths of a degree; the angle of a drawn arc is positive clockwise as seen.
//!
//! The file is first checked as a whole ([`crate::check_legacy_board`]): its coding (UTF-8 only),
//! its blocks and the limits of the settings. What the model cannot hold is counted in the quality
//! report and never left out in silence: other drawings and texts, footprint graphics,
//! copper without a net and keep-out areas. A board that does not hold together is refused.

use std::collections::{BTreeMap, BTreeSet};

use eh3d_diagnostic::{Diagnostic, Severity};
use eh3d_phoenix_board::{
    placed_point, pours_in_conflict, text_origin, Board, Component, DrillSlot, Footprint, HAlign,
    Id, LayerKind, Net, Pad, PadMargins, PadNet, PadShape, Segment, Side, SilkItem, Track, VAlign,
    Via, Zone,
};
use eh3d_phoenix_hub::QualityReport;
use eh3d_phoenix_model::{Nm, Point, Udeg};

use crate::arcs::ArcGeom;
use crate::conv::{to_model, Ctx, P};
use crate::error::KicadError;
use crate::layers::LayerMap;
use crate::legacy_brd::check_legacy_board;
use crate::legacy_mod::scaled;
use crate::legacy_text::{over, strict_text, tokens, LineReader};
use crate::pcb::{chain_edge, shape_path, Shape as EdgeShape};
use crate::project::NetClassLimits;
use crate::settings::KicadSettings;

/// The number of the edge layer.
const EDGE_LAYER: u32 = 28;
/// The number of the top copper layer (the bottom one is 0).
const TOP_LAYER: u32 = 15;

/// A board of KiCad 4 or 5 read into the model.
#[derive(Debug, Clone)]
pub struct LegacyBoardRead {
    /// The board.
    pub board: Board,
    /// The unit of the lengths of the file: `decimil` or `mm`.
    pub unit: String,
    /// The net classes of the file (`$NCLASS`), with the limits they give, in nanometres.
    pub net_classes: Vec<NetClassLimits>,
    /// The names of the nets that each class of `net_classes` holds, in the same order.
    pub net_class_nets: Vec<Vec<String>>,
    /// What was kept, changed and left out.
    pub quality: QualityReport,
    /// What was found, in order.
    pub diagnostics: Vec<Diagnostic>,
}

impl LegacyBoardRead {
    /// Whether something of the file is not in the board, or a finding says it may be wrong.
    pub fn is_partial(&self) -> bool {
        !self.quality.dropped.is_empty()
            || self
                .diagnostics
                .iter()
                .any(|d| d.severity != Severity::Info)
    }
}

/// One line of a block, with its number.
type Line<'a> = (usize, &'a str);

/// A block of the file: its name in capitals, the rest of its first line, its own lines and the
/// blocks inside it.
struct Block<'a> {
    name: String,
    title: &'a str,
    line: usize,
    lines: Vec<Line<'a>>,
    children: Vec<Block<'a>>,
}

/// The blocks of a file that [`check_legacy_board`] has already found whole.
fn blocks<'a>(text: &'a str, settings: &KicadSettings) -> Result<Vec<Block<'a>>, KicadError> {
    let mut reader = LineReader::new(text, settings);
    let mut stack: Vec<Block<'a>> = Vec::new();
    let mut out: Vec<Block<'a>> = Vec::new();
    let mut kept = 0usize;
    // the records of one block are bounded by what a list of items may hold, several lines each
    let max_lines = settings.max_items.saturating_mul(4);
    while let Some((n, raw)) = reader.next_line()? {
        let line = raw.trim();
        if let Some(rest) = raw.strip_prefix('$') {
            let (name, title) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let upper = name.to_ascii_uppercase();
            if upper == "ENDBOARD" {
                break;
            }
            if upper.starts_with("END") {
                if let Some(done) = stack.pop() {
                    match stack.last_mut() {
                        Some(parent) => parent.children.push(done),
                        None => out.push(done),
                    }
                }
            } else if !upper.is_empty() {
                stack.push(Block {
                    name: upper,
                    title: title.trim(),
                    line: n,
                    lines: Vec::new(),
                    children: Vec::new(),
                });
            }
        } else if let Some(block) = stack.last_mut() {
            if !line.is_empty() {
                kept += 1;
                if kept > max_lines {
                    return Err(over(
                        "the number of lines of the blocks",
                        kept,
                        max_lines,
                        n,
                    ));
                }
                block.lines.push((n, line));
            }
        }
    }
    Ok(out)
}

/// The first word of a line.
fn key(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or("")
}

/// The words of a line after the first.
fn words(line: &str) -> Vec<String> {
    let mut all = tokens(line).unwrap_or_default();
    if !all.is_empty() {
        all.remove(0);
    }
    all
}

/// The words of the first line of a block that starts with `name`.
fn field(block: &Block<'_>, name: &str) -> Option<(usize, Vec<String>)> {
    block
        .lines
        .iter()
        .find(|(_, l)| key(l) == name)
        .map(|(n, l)| (*n, words(l)))
}

/// The first quoted text of a line.
fn quoted(line: &str) -> Option<String> {
    let at = line.find('"')?;
    tokens(&line[at..]).ok()?.into_iter().next()
}

fn hex(word: Option<&String>) -> Option<u32> {
    u32::from_str_radix(word?, 16).ok()
}

fn integer(word: Option<&String>) -> Option<i64> {
    word?.parse::<i64>().ok()
}

/// An angle in tenths of a degree as micro-degrees inside one turn either way.
fn tenths(word: Option<&String>) -> Option<i64> {
    let value: f64 = word?.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    Some(((value * 100_000.0).round() as i64) % 360_000_000)
}

fn udeg(value: i64) -> Udeg {
    Udeg::new(value).unwrap_or(Udeg::ZERO)
}

/// The nets of the board, by number and by name.
#[derive(Default)]
struct Nets {
    by_code: BTreeMap<i64, Id>,
    by_name: BTreeMap<String, Id>,
}

/// What a net class gives that a via needs.
struct Setup {
    via_drill: Option<i64>,
    /// The drill of the vias of the nets of a net class, by name of net.
    class_drill: BTreeMap<String, i64>,
    mask: Option<i64>,
    paste: Option<i64>,
    /// The classes, with their limits, and the nets of each.
    classes: Vec<(NetClassLimits, Vec<String>)>,
}

/// A footprint of the model that placed copies share: its id, its pads and their ids.
type Shared = (Id, Vec<Pad>, Vec<Id>);

/// The run of track pieces that is being joined.
struct Run {
    net: Id,
    layer: Id,
    width: Nm,
    path: Vec<Segment>,
}

struct Reader {
    board: Board,
    layers: LayerMap,
    nets: Nets,
    /// Nanometres in one unit of the file.
    per_unit: i128,
    /// The copper layers of the file by their number.
    copper: BTreeMap<u32, Id>,
    setup: Setup,
    footprints: BTreeMap<String, Vec<Shared>>,
    references: BTreeSet<String>,
    edge: Vec<EdgeShape>,
    run: Option<Run>,
}

impl Reader {
    fn length(&self, word: Option<&String>) -> Option<i64> {
        let value = i64::try_from(scaled(word?, self.per_unit)?).ok()?;
        (value.unsigned_abs() < 4_000_000_000).then_some(value)
    }

    fn pair(&self, words: &[String], at: usize) -> Option<P> {
        Some((self.length(words.get(at))?, self.length(words.get(at + 1))?))
    }

    fn point(&self, words: &[String], at: usize) -> Option<Point> {
        to_model(self.pair(words, at)?)
    }

    fn invalid(ctx: &mut Ctx, line: usize, what: &str, reason: &str) {
        ctx.push(KicadError::InvalidValue {
            line,
            column: 1,
            what: what.to_owned(),
            reason: reason.to_owned(),
        });
    }

    fn net(&mut self, ctx: &mut Ctx, code: i64, name: &str) -> Option<Id> {
        if code == 0 {
            return None;
        }
        if let Some(id) = self.nets.by_code.get(&code) {
            return Some(*id);
        }
        if name.is_empty() {
            return None;
        }
        let id = match self.nets.by_name.get(name) {
            Some(id) => *id,
            None => {
                let id = ctx.id();
                self.board.nets.insert(
                    id,
                    Net {
                        name: name.to_owned(),
                    },
                );
                self.nets.by_name.insert(name.to_owned(), id);
                id
            }
        };
        self.nets.by_code.insert(code, id);
        Some(id)
    }

    fn net_name(&self, id: Id) -> &str {
        self.board.nets.get(&id).map_or("", |n| n.name.as_str())
    }

    /// The name of a layer of the file that is not copper.
    fn technical(number: u32) -> Option<&'static str> {
        Some(match number {
            18 => "B.Paste",
            19 => "F.Paste",
            20 => "B.SilkS",
            21 => "F.SilkS",
            22 => "B.Mask",
            23 => "F.Mask",
            _ => return None,
        })
    }

    fn pad_layers(&mut self, mask: u32, ctx: &mut Ctx) -> Vec<Id> {
        let mut out = Vec::new();
        // the top first, then down the stack
        for number in (0..=TOP_LAYER).rev() {
            if mask & (1 << number) != 0 {
                if let Some(id) = self.copper.get(&number) {
                    out.push(*id);
                }
            }
        }
        for number in 16..EDGE_LAYER {
            if mask & (1 << number) != 0 {
                if let Some(name) = Self::technical(number) {
                    out.push(self.layers.intern(name, ctx));
                }
            }
        }
        out
    }

    /// One pad of a footprint, as the file places it, with its net.
    fn pad(
        &mut self,
        block: &Block<'_>,
        module_angle: i64,
        margins: (Option<i64>, Option<i64>),
        ctx: &mut Ctx,
    ) -> Option<(Pad, Option<(i64, String)>)> {
        let line = block.line;
        let Some((_, shape_words)) = field(block, "Sh") else {
            Self::invalid(ctx, line, "pad", "it has no shape line (Sh)");
            return None;
        };
        let number = shape_words.first().cloned().unwrap_or_default();
        let size = self.pair(&shape_words, 2);
        let angle = tenths(shape_words.get(6)).unwrap_or(0);
        let at = field(block, "Po").and_then(|(_, w)| self.pair(&w, 0));
        let (Some((width, height)), Some(at)) = (size, at) else {
            Self::invalid(ctx, line, "pad", "its size or its place cannot be used");
            return None;
        };
        let (Ok(width), Ok(height)) = (Nm::new(width), Nm::new(height)) else {
            Self::invalid(ctx, line, "pad", "its size is outside the range");
            return None;
        };
        if width.get() <= 0 || height.get() <= 0 {
            Self::invalid(ctx, line, "pad", "its size is not positive");
            return None;
        }
        let shape = match shape_words.get(1).map(String::as_str) {
            Some("C") => PadShape::Circle { diameter: width },
            Some("R") => PadShape::Rect { width, height },
            Some("O") => PadShape::Oblong { width, height },
            Some("T") => {
                ctx.simplify("trapezoidal pad", "read as the rectangle of its size");
                PadShape::Rect { width, height }
            }
            _ => {
                Self::invalid(ctx, line, "pad", "its shape is not known");
                return None;
            }
        };
        let (kind, mask) = match field(block, "At") {
            Some((_, w)) => (w.first().cloned().unwrap_or_default(), hex(w.get(2))),
            None => (String::new(), None),
        };
        let Some(mask) = mask else {
            Self::invalid(ctx, line, "pad", "it has no layer mask (At)");
            return None;
        };
        let surface = kind == "SMD" || kind == "CONN";
        let relative = (angle - module_angle).rem_euclid(360_000_000);
        let mut drill = None;
        let mut slot = None;
        let mut offset = (0i64, 0i64);
        if let Some((_, w)) = field(block, "Dr") {
            let hole = self.length(w.first()).unwrap_or(0);
            offset = self.pair(&w, 1).unwrap_or((0, 0));
            let oval = (w.get(3).map(String::as_str) == Some("O"))
                .then(|| self.pair(&w, 4))
                .flatten();
            if !surface {
                match oval {
                    Some((a, b)) if a > 0 && b > 0 => {
                        drill = Nm::new(a.min(b)).ok();
                        slot = Nm::new(a.max(b)).ok().map(|length| DrillSlot {
                            length,
                            upright: b > a,
                        });
                    }
                    _ if hole > 0 => drill = Nm::new(hole).ok(),
                    _ => {}
                }
            }
        }
        let mut place = to_model(at)?;
        if offset != (0, 0) {
            if drill.is_some() {
                ctx.lose("pad offset of a drilled pad", 1);
            } else {
                let turn = (relative as f64 / 1e6).to_radians();
                let (x, y) = (offset.0 as f64, -(offset.1 as f64));
                let moved = Point::from_nm(
                    place.x_nm.get() + (x * turn.cos() - y * turn.sin()).round() as i64,
                    place.y_nm.get() + (x * turn.sin() + y * turn.cos()).round() as i64,
                );
                match moved {
                    Ok(p) => place = p,
                    Err(_) => Self::invalid(ctx, line, "pad", "its offset is outside the range"),
                }
            }
        }
        let own = |name: &str, fallback: Option<i64>| {
            field(block, name)
                .and_then(|(_, w)| self.length(w.first()))
                .filter(|v| *v != 0)
                .or(fallback)
                .and_then(|v| Nm::new(v).ok())
        };
        let margins = PadMargins {
            mask: own(".SolderMask", margins.0),
            paste: own(".SolderPaste", margins.1),
        };
        if block
            .lines
            .iter()
            .any(|(_, l)| key(l) == ".SolderPasteRatio")
        {
            ctx.lose("solder paste ratios", 1);
        }
        let net = field(block, "Ne")
            .and_then(|(_, w)| Some((integer(w.first())?, w.get(1).cloned().unwrap_or_default())));
        let plated = !(kind == "HOLE" && drill.is_some());
        let layers = self.pad_layers(mask, ctx);
        Some((
            Pad {
                number,
                shape,
                at: place,
                rotation: udeg(relative),
                drill,
                layers,
                roundness: 0,
                plated,
                slot,
                margins,
                copper: None,
            },
            net,
        ))
    }

    /// A reference that no other component has.
    fn reference(&mut self, wanted: &str, ctx: &mut Ctx) -> String {
        let base = if wanted.is_empty() { "REF" } else { wanted };
        let mut name = base.to_owned();
        let mut n = 1usize;
        while self.references.contains(&name) {
            n += 1;
            name = format!("{base}_{n}");
        }
        if name != wanted {
            ctx.simplify(
                "reference that is empty or repeated",
                "a number was added to tell the components apart",
            );
        }
        self.references.insert(name.clone());
        name
    }

    fn module(&mut self, block: &Block<'_>, ctx: &mut Ctx) {
        let place = field(block, "Po").and_then(|(_, w)| {
            let at = self.point(&w, 0)?;
            let angle = tenths(w.get(2)).unwrap_or(0);
            Some((at, angle, integer(w.get(3))?))
        });
        let Some((at, angle, layer)) = place else {
            Self::invalid(
                ctx,
                block.line,
                "footprint",
                "its place (Po) cannot be used",
            );
            ctx.lose("footprints that cannot be read", 1);
            return;
        };
        let bottom = layer == 0;
        let text = |name: &str| {
            block
                .lines
                .iter()
                .find(|(_, l)| key(l) == name)
                .and_then(|(_, l)| quoted(l))
                .unwrap_or_default()
        };
        let reference = text("T0");
        let value = text("T1");
        let name = field(block, "Li")
            .and_then(|(_, w)| w.first().cloned())
            .unwrap_or_else(|| block.title.to_owned());
        let margin = |name: &str, fallback: Option<i64>| {
            field(block, name)
                .and_then(|(_, w)| self.length(w.first()))
                .filter(|v| *v != 0)
                .or(fallback)
        };
        let margins = (
            margin(".SolderMask", self.setup.mask),
            margin(".SolderPaste", self.setup.paste),
        );
        let mut pads: Vec<Pad> = Vec::new();
        let mut nets: Vec<Option<(i64, String)>> = Vec::new();
        for child in &block.children {
            if child.name != "PAD" {
                continue;
            }
            match self.pad(child, angle, margins, ctx) {
                Some((mut pad, net)) => {
                    if bottom {
                        // the file holds the pads as they lie on the bottom side, the model as
                        // they are in the library
                        if let Ok(p) = Point::from_nm(-pad.at.x_nm.get(), pad.at.y_nm.get()) {
                            pad.at = p;
                        }
                        pad.rotation = udeg((-pad.rotation.get()).rem_euclid(360_000_000));
                    }
                    pads.push(pad);
                    nets.push(net);
                }
                None => ctx.lose("pads that cannot be read", 1),
            }
        }
        let extras = block
            .lines
            .iter()
            .filter(|(_, l)| {
                let k = key(l);
                matches!(k, "DS" | "DC" | "DA" | "DP")
                    || (k.starts_with('T') && k != "T0" && k != "T1")
            })
            .count()
            + block.children.iter().filter(|c| c.name != "PAD").count();
        let extras = if ctx.settings.footprint_silk {
            extras.saturating_sub(self.module_silk(block, at, angle, &reference, &value, ctx))
        } else {
            extras
        };
        if extras > 0 {
            ctx.lose("footprint graphics, texts and 3D models", extras);
        }
        // placed copies of one footprint share one footprint of the model
        let known = self
            .footprints
            .get(&name)
            .and_then(|list| list.iter().find(|(_, p, _)| *p == pads))
            .map(|(id, _, ids)| (*id, ids.clone()));
        let (footprint, pad_ids) = match known {
            Some(found) => found,
            None => {
                let mut map = BTreeMap::new();
                let mut ids = Vec::with_capacity(pads.len());
                for pad in &pads {
                    let id = ctx.id();
                    map.insert(id, pad.clone());
                    ids.push(id);
                }
                let id = ctx.id();
                self.board.footprints.insert(
                    id,
                    Footprint {
                        name: name.clone(),
                        pads: map,
                    },
                );
                self.footprints
                    .entry(name)
                    .or_default()
                    .push((id, pads, ids.clone()));
                (id, ids)
            }
        };
        let refdes = self.reference(&reference, ctx);
        let component = ctx.id();
        self.board.components.insert(
            component,
            Component {
                refdes,
                value,
                symbol: None,
                footprint,
                at,
                rotation: udeg(angle),
                side: if bottom { Side::Bottom } else { Side::Top },
            },
        );
        for (pad, net) in pad_ids.into_iter().zip(nets) {
            let Some((code, name)) = net else {
                continue;
            };
            if let Some(net) = self.net(ctx, code, &name) {
                self.board.pad_nets.push(PadNet {
                    component,
                    pad,
                    net,
                });
            }
        }
    }

    /// A stroke of the silkscreen on layer 20 or 21; false when it cannot be one.
    fn stroke(&mut self, layer: i64, width: i64, path: Vec<Segment>, ctx: &mut Ctx) -> bool {
        let name = u32::try_from(layer).ok().and_then(Self::technical);
        let (Some(name @ ("B.SilkS" | "F.SilkS")), Ok(width)) = (name, Nm::new(width)) else {
            return false;
        };
        if width.get() <= 0 || path.is_empty() {
            return false;
        }
        if self.board.silkscreen.len() >= ctx.settings.max_items {
            ctx.ignore("silkscreen item (over max_items)");
            return false;
        }
        let layer = self.layers.intern(name, ctx);
        let id = ctx.id();
        self.board
            .silkscreen
            .insert(id, SilkItem::Stroke { layer, width, path });
        true
    }

    /// A text of the silkscreen, centred on `anchor`; false when it cannot be one.
    #[allow(clippy::too_many_arguments)]
    fn legend(
        &mut self,
        layer: i64,
        anchor: Point,
        text: String,
        height: i64,
        stroke: i64,
        angle: i64,
        mirrored: bool,
        ctx: &mut Ctx,
    ) -> bool {
        let name = u32::try_from(layer).ok().and_then(Self::technical);
        let Some(name @ ("B.SilkS" | "F.SilkS")) = name else {
            return false;
        };
        let (Ok(height), Ok(stroke)) = (Nm::new(height), Nm::new(stroke)) else {
            return false;
        };
        if text.is_empty() || height.get() <= 0 || stroke.get() <= 0 {
            return false;
        }
        if self.board.silkscreen.len() >= ctx.settings.max_items {
            ctx.ignore("silkscreen item (over max_items)");
            return false;
        }
        let rotation = udeg(angle);
        let Some(at) = text_origin(
            anchor,
            &text,
            height,
            rotation,
            mirrored,
            HAlign::Center,
            VAlign::Center,
        ) else {
            return false;
        };
        let layer = self.layers.intern(name, ctx);
        let id = ctx.id();
        self.board.silkscreen.insert(
            id,
            SilkItem::Text {
                layer,
                at,
                text,
                height,
                stroke,
                rotation,
                mirrored,
            },
        );
        true
    }

    /// The silkscreen of one placed footprint: its drawings (`DS`, `DC`, `DA`, `DP`) and shown
    /// texts (`T0`, `T1`, ...), whose places are relative to the footprint and not turned, while
    /// the angle of a text is the one on the board. Returns how many of the items counted as
    /// extras of the footprint were read.
    fn module_silk(
        &mut self,
        block: &Block<'_>,
        origin: Point,
        angle: i64,
        reference: &str,
        value: &str,
        ctx: &mut Ctx,
    ) -> usize {
        let place = |local: Point| placed_point(origin, local, udeg(angle), false);
        let mut read = 0usize;
        let mut lines = block.lines.iter().peekable();
        while let Some((_, line)) = lines.next() {
            let kind = key(line);
            let w = words(line);
            if kind.starts_with('T') {
                if w.get(7).map(String::as_str) != Some("V") {
                    continue;
                }
                let (Some(layer), Some(anchor), Some(height), Some(stroke), Some(turn)) = (
                    integer(w.get(8)),
                    self.point(&w, 0).and_then(place),
                    self.length(w.get(2)),
                    self.length(w.get(5)),
                    tenths(w.get(4)),
                ) else {
                    continue;
                };
                let text = quoted(line)
                    .unwrap_or_default()
                    .replace("%R", reference)
                    .replace("%V", value);
                let mirrored = w.get(6).map(String::as_str) == Some("M");
                let made = self.legend(layer, anchor, text, height, stroke, turn, mirrored, ctx);
                read += usize::from(made && kind != "T0" && kind != "T1");
                continue;
            }
            let (found, width, layer) = match kind {
                "DS" | "DC" => {
                    let shape = if kind == "DS" { "0" } else { "3" };
                    let found = self
                        .pair(&w, 0)
                        .zip(self.pair(&w, 2))
                        .and_then(|(a, b)| drawn_shape(shape, a, b, None, ctx));
                    (found, self.length(w.get(4)), integer(w.get(5)))
                }
                "DA" => {
                    let angle = tenths(w.get(4));
                    let found = self
                        .pair(&w, 0)
                        .zip(self.pair(&w, 2))
                        .and_then(|(a, b)| drawn_shape("2", a, b, angle, ctx));
                    (found, self.length(w.get(5)), integer(w.get(6)))
                }
                "DP" => {
                    let wanted = integer(w.get(4))
                        .and_then(|n| usize::try_from(n).ok())
                        .unwrap_or(0);
                    let mut points: Vec<Point> = Vec::new();
                    let mut seen = 0usize;
                    while let Some((_, next)) = lines.peek() {
                        if key(next) != "Dl" {
                            break;
                        }
                        seen += 1;
                        points.extend(self.point(&words(next), 0));
                        lines.next();
                    }
                    let whole = points.len() >= 3 && points.len() == wanted && seen == wanted;
                    (
                        whole.then_some(EdgeShape::Ring(points)),
                        self.length(w.get(5)),
                        integer(w.get(6)),
                    )
                }
                _ => continue,
            };
            let (Some(found), Some(width), Some(layer)) = (found, width, layer) else {
                continue;
            };
            let path: Option<Vec<Segment>> = shape_path(found)
                .into_iter()
                .map(|piece| match piece {
                    Segment::Line { start, end } => place(start)
                        .zip(place(end))
                        .map(|(start, end)| Segment::Line { start, end }),
                    Segment::Arc { start, end, sweep } => place(start)
                        .zip(place(end))
                        .map(|(start, end)| Segment::Arc { start, end, sweep }),
                })
                .collect();
            read += usize::from(path.is_some_and(|p| self.stroke(layer, width, p, ctx)));
        }
        read
    }

    /// A `$TEXTPCB` block: a text of the board; only the silkscreen ones are read.
    fn board_text(&mut self, block: &Block<'_>, ctx: &mut Ctx) {
        let po = field(block, "Po").map(|(_, w)| w).unwrap_or_default();
        let de = field(block, "De").map(|(_, w)| w).unwrap_or_default();
        let text = block
            .lines
            .iter()
            .find(|(_, l)| key(l) == "Te")
            .and_then(|(_, l)| quoted(l))
            .unwrap_or_default();
        let several = block.lines.iter().any(|(_, l)| key(l) == "nl");
        let made = match (
            integer(de.first()),
            self.point(&po, 0),
            self.length(po.get(3)),
            self.length(po.get(4)),
            tenths(po.get(5)),
        ) {
            (Some(layer), Some(anchor), Some(height), Some(stroke), Some(angle)) if !several => {
                let mirrored = de.get(1).map(String::as_str) == Some("0");
                self.legend(layer, anchor, text, height, stroke, angle, mirrored, ctx)
            }
            _ => false,
        };
        if !made {
            ctx.lose(
                "drawings and texts outside the outline (silkscreen and others)",
                1,
            );
        }
    }

    fn flush(&mut self, ctx: &mut Ctx) {
        if let Some(run) = self.run.take() {
            let id = ctx.id();
            self.board.tracks.insert(
                id,
                Track {
                    net: run.net,
                    layer: run.layer,
                    width: run.width,
                    path: run.path,
                },
            );
        }
    }

    /// The records of `$TRACK`: a line `Po` and the line `De` after it.
    fn tracks(&mut self, block: &Block<'_>, ctx: &mut Ctx) {
        let mut position: Option<(usize, Vec<String>)> = None;
        for (n, line) in &block.lines {
            match key(line) {
                "Po" => {
                    if position.replace((*n, words(line))).is_some() {
                        Self::invalid(ctx, *n, "track", "a record has no `De` line");
                        ctx.lose("tracks and vias that cannot be read", 1);
                    }
                }
                "De" => match position.take() {
                    Some((at, po)) => self.record(at, &po, &words(line), ctx),
                    None => Self::invalid(ctx, *n, "track", "a `De` line has no `Po` line"),
                },
                _ => {}
            }
        }
        if let Some((n, _)) = position {
            Self::invalid(ctx, n, "track", "a record has no `De` line");
            ctx.lose("tracks and vias that cannot be read", 1);
        }
        self.flush(ctx);
    }

    fn record(&mut self, line: usize, po: &[String], de: &[String], ctx: &mut Ctx) {
        let start = self.point(po, 1);
        let end = self.point(po, 3);
        let width = self.length(po.get(5)).filter(|w| *w > 0);
        let (layer, kind, code) = (integer(de.first()), integer(de.get(1)), integer(de.get(2)));
        let (Some(start), Some(end), Some(width), Some(layer), Some(kind), Some(code)) =
            (start, end, width, layer, kind, code)
        else {
            Self::invalid(ctx, line, "track", "a number of the record cannot be used");
            ctx.lose("tracks and vias that cannot be read", 1);
            return;
        };
        let layer = u32::try_from(layer).unwrap_or(u32::MAX);
        let Some(net) = self.net(ctx, code, "") else {
            ctx.lose("tracks and vias without a net", 1);
            ctx.warn(
                "track or via without a net",
                "its copper and its hole are not in the fabrication files",
            );
            return;
        };
        let Ok(width) = Nm::new(width) else {
            ctx.lose("tracks and vias that cannot be read", 1);
            return;
        };
        if kind == 1 {
            self.flush(ctx);
            self.via(line, po, layer, net, start, width, ctx);
            return;
        }
        let Some(layer) = self.copper.get(&layer).copied() else {
            Self::invalid(ctx, line, "track", "its layer is not a copper layer");
            ctx.lose("tracks and vias that cannot be read", 1);
            return;
        };
        if start == end {
            ctx.simplify("track piece of length zero", "left out, it adds no copper");
            return;
        }
        let piece = Segment::Line { start, end };
        match &mut self.run {
            Some(run)
                if run.net == net
                    && run.layer == layer
                    && run.width == width
                    && run.path.last().map(Segment::end) == Some(start) =>
            {
                run.path.push(piece);
            }
            _ => {
                self.flush(ctx);
                self.run = Some(Run {
                    net,
                    layer,
                    width,
                    path: vec![piece],
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn via(
        &mut self,
        line: usize,
        po: &[String],
        layer: u32,
        net: Id,
        at: Point,
        diameter: Nm,
        ctx: &mut Ctx,
    ) {
        // shape 3 goes through the board; the others name their two layers in one number
        let through = po.first().map(String::as_str) == Some("3");
        let (first, last) = if through {
            (TOP_LAYER, 0)
        } else {
            let (a, b) = (layer & 15, (layer >> 4) & 15);
            (a.max(b), a.min(b))
        };
        let (Some(from_layer), Some(to_layer)) = (
            self.copper.get(&first).copied(),
            self.copper.get(&last).copied(),
        ) else {
            Self::invalid(
                ctx,
                line,
                "via",
                "its layers are not copper layers of the board",
            );
            ctx.lose("tracks and vias that cannot be read", 1);
            return;
        };
        let drill = self
            .length(po.get(6))
            .filter(|d| *d > 0)
            .or_else(|| self.setup.class_drill.get(self.net_name(net)).copied())
            .or(self.setup.via_drill)
            .filter(|d| *d > 0 && *d < diameter.get())
            .and_then(|d| Nm::new(d).ok());
        let Some(drill) = drill else {
            Self::invalid(
                ctx,
                line,
                "via",
                "it has no drill smaller than its diameter",
            );
            ctx.lose("vias without a usable drill", 1);
            return;
        };
        if from_layer == to_layer {
            Self::invalid(ctx, line, "via", "it starts and ends on one layer");
            ctx.lose("tracks and vias that cannot be read", 1);
            return;
        }
        let id = ctx.id();
        self.board.vias.insert(
            id,
            Via {
                net,
                at,
                drill,
                diameter,
                from_layer,
                to_layer,
            },
        );
    }

    fn zone(
        &mut self,
        block: &Block<'_>,
        ctx: &mut Ctx,
        corners: &mut usize,
    ) -> Result<(), KicadError> {
        if block
            .lines
            .iter()
            .any(|(_, l)| key(l).starts_with("ZKeepout"))
        {
            ctx.lose("keep-out areas", 1);
            ctx.warn(
                "keep-out area",
                "it is not kept: copper can be poured and routed where the design forbids it",
            );
            return Ok(());
        }
        let net = field(block, "ZInfo").and_then(|(_, w)| {
            let code = integer(w.get(1))?;
            self.net(ctx, code, w.get(2).map_or("", String::as_str))
        });
        let Some(net) = net else {
            ctx.lose("zones without a net", 1);
            return Ok(());
        };
        let layer = field(block, "ZLayer")
            .and_then(|(_, w)| integer(w.first()))
            .and_then(|n| u32::try_from(n).ok())
            .and_then(|n| self.copper.get(&n).copied());
        let Some(layer) = layer else {
            ctx.lose("zones on layers that are not copper", 1);
            return Ok(());
        };
        let mut contours: Vec<Vec<Point>> = Vec::new();
        let mut current: Vec<Point> = Vec::new();
        for (n, line) in &block.lines {
            if key(line) != "ZCorner" {
                continue;
            }
            *corners += 1;
            if *corners > ctx.settings.max_items {
                return Err(over(
                    "the number of corners of the zones",
                    *corners,
                    ctx.settings.max_items,
                    *n,
                ));
            }
            let w = words(line);
            let Some(p) = self.point(&w, 0) else {
                Self::invalid(ctx, *n, "zone", "a corner cannot be used");
                ctx.lose("zones that cannot be read", 1);
                return Ok(());
            };
            current.push(p);
            if w.get(2).map(String::as_str) == Some("1") {
                contours.push(std::mem::take(&mut current));
            }
        }
        contours.push(current);
        for ring in &mut contours {
            ring.dedup();
            if ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
        }
        contours.retain(|r| !r.is_empty());
        if contours.is_empty() || contours.iter().any(|r| r.len() < 3) {
            ctx.lose("zones that cannot be read", 1);
            return Ok(());
        }
        let outline = contours.remove(0);
        let clearance = field(block, "ZClearance")
            .and_then(|(_, w)| self.length(w.first()))
            .filter(|c| *c >= 0)
            .and_then(|c| Nm::new(c).ok())
            .unwrap_or(Nm::ZERO);
        // the second word says how the pads are joined; `I` is the thermal default
        if field(block, "ZClearance").is_some_and(|(_, w)| w.get(1).is_some_and(|o| o != "I")) {
            ctx.warn(
                "pad connection of a legacy zone",
                "it is read with the default pad connection",
            );
        }
        if field(block, "ZSmoothing").is_some_and(|(_, w)| w.first().is_some_and(|s| s != "0")) {
            ctx.warn(
                "smoothed corners of a legacy zone",
                "the corners are read as drawn",
            );
        }
        let priority = field(block, "ZPriority")
            .and_then(|(_, w)| integer(w.first()))
            .and_then(|p| i32::try_from(p).ok())
            .unwrap_or(0);
        let id = ctx.id();
        self.board.zones.insert(
            id,
            Zone {
                net,
                layer,
                outline,
                clearance,
                cutouts: contours,
            },
        );
        self.board.set_zone_priority(id, priority);
        Ok(())
    }

    /// A drawing of the board: those of the edge layer make the outline, those of the
    /// silkscreen layers are strokes of the board.
    fn drawing(&mut self, block: &Block<'_>, ctx: &mut Ctx) {
        let po = field(block, "Po").map(|(_, w)| w).unwrap_or_default();
        let de = field(block, "De").map(|(_, w)| w).unwrap_or_default();
        let layer = integer(de.first());
        let shape = po.first().map(String::as_str).unwrap_or("");
        let angle = tenths(de.get(2));
        let found = self
            .pair(&po, 1)
            .zip(self.pair(&po, 3))
            .and_then(|(a, b)| drawn_shape(shape, a, b, angle, ctx));
        if layer != Some(i64::from(EDGE_LAYER)) {
            if let (Some(layer), Some(width), Some(found)) = (layer, self.length(po.get(5)), found)
            {
                if self.stroke(layer, width, shape_path(found), ctx) {
                    return;
                }
            }
            if layer.is_some_and(|l| (0..=i64::from(TOP_LAYER)).contains(&l)) {
                ctx.warn(
                    "drawing or text on copper, mask or paste",
                    "it is not in the fabrication files",
                );
            }
            ctx.lose(
                "drawings and texts outside the outline (silkscreen and others)",
                1,
            );
            return;
        }
        match found {
            Some(shape) => self.edge.push(shape),
            None => {
                Self::invalid(ctx, block.line, "outline", "a drawing cannot be used");
                ctx.lose("outline pieces that cannot be read", 1);
            }
        }
    }
}

/// The shape of a drawing from its code (0 a line, 2 an arc, 3 a circle) and its two points in
/// the orientation of the file; `angle` (tenths of a degree, positive clockwise as seen) is for
/// the arc.
fn drawn_shape(shape: &str, a: P, b: P, angle: Option<i64>, ctx: &Ctx) -> Option<EdgeShape> {
    match shape {
        "0" => Some(EdgeShape::Line(to_model(a)?, to_model(b)?)),
        // the centre and the first point; a positive angle turns clockwise as seen
        "2" => {
            let arc = ArcGeom::from_centre(a, b, -angle?)?;
            Some(EdgeShape::Arc(arc, arc.point_at(0.0)?, arc.point_at(1.0)?))
        }
        // the centre and a point of the circle
        "3" => {
            let arc = ArcGeom::from_centre(a, b, 360_000_000)?;
            let n = ctx
                .settings
                .outline_arc_steps_per_quarter
                .saturating_mul(4)
                .max(4);
            let ring: Vec<Point> = (0..n)
                .filter_map(|k| arc.point_at(k as f64 / n as f64))
                .collect();
            (ring.len() == n).then_some(EdgeShape::Circle(ring))
        }
        _ => None,
    }
}

/// The unit, the number of copper layers and what the setup and the net classes give.
fn setup_of(blocks: &[Block<'_>]) -> (i128, u32, Setup) {
    let general = blocks.iter().find(|b| b.name == "GENERAL");
    let metric = general
        .and_then(|b| field(b, "Units"))
        .is_some_and(|(_, w)| w.first().map(String::as_str) == Some("mm"));
    let per_unit: i128 = if metric { 1_000_000 } else { 2_540 };
    let layers = general
        .and_then(|b| field(b, "LayerCount"))
        .and_then(|(_, w)| w.first().and_then(|v| v.parse::<u32>().ok()))
        .unwrap_or(2)
        .clamp(2, TOP_LAYER + 1);
    let length = |block: &Block<'_>, name: &str| {
        field(block, name)
            .and_then(|(_, w)| w.first().and_then(|v| scaled(v, per_unit)))
            .and_then(|v| i64::try_from(v).ok())
    };
    let setup = blocks.iter().find(|b| b.name == "SETUP");
    let mut out = Setup {
        via_drill: setup.and_then(|b| length(b, "ViaDrill")),
        class_drill: BTreeMap::new(),
        mask: setup
            .and_then(|b| length(b, "Pad2MaskClearance"))
            .filter(|v| *v != 0),
        paste: setup
            .and_then(|b| length(b, "Pad2PasteClearance"))
            .filter(|v| *v != 0),
        classes: Vec::new(),
    };
    for class in blocks.iter().filter(|b| b.name == "NCLASS") {
        let nets: Vec<String> = class
            .lines
            .iter()
            .filter(|(_, line)| key(line) == "AddNet")
            .filter_map(|(_, line)| quoted(line))
            .collect();
        let name = class
            .lines
            .iter()
            .find(|(_, line)| key(line) == "Name")
            .and_then(|(_, line)| quoted(line))
            .unwrap_or_default();
        let drill = length(class, "ViaDrill");
        if !name.is_empty() {
            out.classes.push((
                NetClassLimits {
                    name,
                    clearance_nm: length(class, "Clearance"),
                    track_width_nm: length(class, "TrackWidth"),
                    via_diameter_nm: length(class, "ViaDia"),
                    via_drill_nm: drill,
                },
                nets.clone(),
            ));
        }
        let Some(drill) = drill else {
            continue;
        };
        for net in nets {
            out.class_drill.insert(net, drill);
        }
    }
    (per_unit, layers, out)
}

/// Reads a board of KiCad 4 or 5 (`PCBNEW-BOARD`) into the model. Ids for the new objects come
/// from `new_id`. The board that is returned has passed [`Board::validate`] without an error.
pub fn read_legacy_board(
    bytes: &[u8],
    settings: &KicadSettings,
    new_id: &mut dyn FnMut() -> Id,
) -> Result<LegacyBoardRead, Diagnostic> {
    let fail = |e: KicadError| e.diagnostic();
    let check = check_legacy_board(bytes, settings).map_err(fail)?;
    let text = strict_text(bytes, settings).map_err(fail)?;
    let blocks = blocks(text, settings).map_err(fail)?;
    let mut ctx = Ctx::new(settings, new_id);
    for finding in check.findings {
        ctx.push(finding);
    }
    let (per_unit, layer_count, setup) = setup_of(&blocks);
    let mut r = Reader {
        board: Board::default(),
        layers: LayerMap::default(),
        nets: Nets::default(),
        per_unit,
        copper: BTreeMap::new(),
        setup,
        footprints: BTreeMap::new(),
        references: BTreeSet::new(),
        edge: Vec::new(),
        run: None,
    };
    // 15 is the top, 0 the bottom; the inner layers count from the bottom up
    let top = r.layers.intern("F.Cu", &mut ctx);
    r.copper.insert(TOP_LAYER, top);
    for number in 1..layer_count - 1 {
        let name = format!("In{}.Cu", layer_count - 1 - number);
        let id = r.layers.intern(&name, &mut ctx);
        r.copper.insert(number, id);
    }
    let bottom = r.layers.intern("B.Cu", &mut ctx);
    r.copper.insert(0, bottom);

    for block in blocks.iter().filter(|b| b.name == "EQUIPOT") {
        if let Some((_, w)) = field(block, "Na") {
            match integer(w.first()) {
                Some(code) => {
                    r.net(&mut ctx, code, w.get(1).map_or("", String::as_str));
                }
                None => Reader::invalid(&mut ctx, block.line, "net", "its number cannot be used"),
            }
        }
    }
    let mut corners = 0usize;
    let mut filled = false;
    let mut outlines = false;
    for block in &blocks {
        match block.name.as_str() {
            "MODULE" => r.module(block, &mut ctx),
            "TRACK" => r.tracks(block, &mut ctx),
            "CZONE_OUTLINE" => {
                outlines = true;
                r.zone(block, &mut ctx, &mut corners).map_err(fail)?;
            }
            "DRAWSEGMENT" => r.drawing(block, &mut ctx),
            // the filled copper is computed again by the tool
            "ZONE" => filled |= !block.lines.is_empty(),
            "TEXTPCB" => r.board_text(block, &mut ctx),
            "COTATION" | "MIREPCB" => {
                ctx.lose(
                    "drawings and texts outside the outline (silkscreen and others)",
                    1,
                );
            }
            "GENERAL" | "SETUP" | "NCLASS" | "EQUIPOT" | "SHEETDESCR" => {}
            other => ctx.ignore(other),
        }
    }
    if filled && !outlines {
        ctx.lose("filled zones that have no outline in the file", 1);
    }
    let edge = std::mem::take(&mut r.edge);
    chain_edge(edge, &mut r.board, &mut ctx);
    r.board.pad_nets.sort_by_key(|p| p.pad_ref());
    r.board.copper_stack = r.layers.copper_stack();
    r.board.layers = std::mem::take(&mut r.layers.layers);
    for _ in 0..pours_in_conflict(&r.board, settings.max_keepout_checks) {
        ctx.warn(
            "pair of zones of different nets and the same priority lying over each other",
            "KiCad takes one out of the other, the files do not and their copper would be joined, so the export of the copper layer stops until the priorities differ",
        );
    }
    if let Some(error) = r
        .board
        .validate()
        .into_iter()
        .find(|d| d.severity == Severity::Error)
    {
        return Err(fail(KicadError::OutputRefused {
            reason: format!(
                "the board that was read is not consistent: {}",
                error.message
            ),
        }));
    }
    let copper = r
        .board
        .layers
        .values()
        .filter(|l| l.kind == LayerKind::Copper)
        .count();
    ctx.keep("layers", r.board.layers.len());
    ctx.keep("copper layers", copper);
    ctx.keep("nets", r.board.nets.len());
    ctx.keep("footprints", r.board.footprints.len());
    ctx.keep("components", r.board.components.len());
    ctx.keep("pad nets", r.board.pad_nets.len());
    ctx.keep("tracks", r.board.tracks.len());
    ctx.keep("vias", r.board.vias.len());
    ctx.keep("zones", r.board.zones.len());
    ctx.keep("net classes", r.setup.classes.len());
    let (diagnostics, quality) = ctx.finish();
    let (net_classes, net_class_nets) = r.setup.classes.iter().cloned().unzip();
    Ok(LegacyBoardRead {
        board: r.board,
        unit: if per_unit == 2_540 { "decimil" } else { "mm" }.to_owned(),
        net_classes,
        net_class_nets,
        quality,
        diagnostics,
    })
}
