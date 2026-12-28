// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/pcb.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The objects of a board as the file says them. Places and sizes are nanometres, angles are
//! degrees counted counter-clockwise, and layers keep the numbers of the file (see
//! [`is_copper`]).

use std::collections::BTreeMap;

use crate::cfb::CompoundFile;
use crate::codes::{AltiumError, BAD_RECORD, NOT_PCBDOC, TOO_LARGE};
use crate::records::{
    binary_records, f64_at, i32_at, short_string, text_records, u16_at, u32_at, Properties,
};
use crate::Limits;

/// A place, in nanometres.
pub type Place = (i64, i64);

/// The number of the top copper layer.
pub const TOP: u8 = 1;
/// The number of the bottom copper layer.
pub const BOTTOM: u8 = 32;
/// The number of the top silkscreen layer.
pub const TOP_OVERLAY: u8 = 33;
/// The number of the bottom silkscreen layer.
pub const BOTTOM_OVERLAY: u8 = 34;
/// The number that a pad with a hole through the board gives as its layer.
pub const MULTI_LAYER: u8 = 74;

const NO_INDEX: u16 = 0xFFFF;

/// True for the numbers of the copper layers: the signal layers 1 to 32 and the internal planes
/// 39 to 54.
pub fn is_copper(layer: u8) -> bool {
    (TOP..=BOTTOM).contains(&layer) || is_plane(layer)
}

/// True for the numbers of the internal planes.
pub fn is_plane(layer: u8) -> bool {
    (39..=54).contains(&layer)
}

/// What every binary object starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Common {
    /// The layer.
    pub layer: u8,
    /// The object only keeps copper away, it is not copper.
    pub keepout: bool,
    /// The index of its net in [`PcbDoc::nets`].
    pub net: Option<usize>,
    /// It is part of the filling of a pour.
    pub in_pour: bool,
    /// The index of its part in [`PcbDoc::components`].
    pub component: Option<usize>,
}

/// An edge of a ring that is an arc.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArcEdge {
    /// The centre.
    pub center: Place,
    /// Where the arc starts, counter-clockwise.
    pub start_deg: f64,
    /// Where it ends.
    pub end_deg: f64,
}

/// A corner of a ring and the edge that leaves it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    /// The corner.
    pub at: Place,
    /// The edge to the next corner, when it is not straight.
    pub arc: Option<ArcEdge>,
}

/// A placed part.
#[derive(Debug, Clone, PartialEq)]
pub struct PcbComponent {
    /// Its origin.
    pub at: Place,
    /// Its turn.
    pub rotation_deg: f64,
    /// It is on the bottom side.
    pub bottom: bool,
    /// The name of its footprint.
    pub pattern: String,
    /// Its reference (`R1`).
    pub designator: String,
    /// Its comment, usually the value.
    pub comment: String,
}

/// A pad.
#[derive(Debug, Clone, PartialEq)]
pub struct PcbPad {
    /// Layer, net and part.
    pub common: Common,
    /// The number or name of the pin.
    pub number: String,
    /// Its centre on the board.
    pub at: Place,
    /// Width and height on the top layer, before the turn.
    pub top: (i64, i64),
    /// Width and height on the inner layers.
    pub inner: (i64, i64),
    /// Width and height on the bottom layer.
    pub bottom: (i64, i64),
    /// The diameter of the hole, 0 for none.
    pub hole: i64,
    /// The shape on the top, inner and bottom layers: 1 round, 2 rectangle, 3 octagon.
    pub shapes: [u8; 3],
    /// The turn of the pad on the board.
    pub rotation_deg: f64,
    /// The hole is plated.
    pub plated: bool,
    /// The length of a slot and its turn inside the pad.
    pub slot: Option<(i64, f64)>,
    /// The hole is square.
    pub square_hole: bool,
    /// The corner radius of a rounded rectangle on the top layer, in percent of half the shorter
    /// side.
    pub round_top: Option<u8>,
    /// The same on the bottom layer.
    pub round_bottom: Option<u8>,
}

/// A via.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcbVia {
    /// Layer and net.
    pub common: Common,
    /// Its centre.
    pub at: Place,
    /// The diameter of its pad.
    pub diameter: i64,
    /// The diameter of its hole.
    pub hole: i64,
    /// The first layer it joins.
    pub from: u8,
    /// The last layer it joins.
    pub to: u8,
}

/// A straight line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcbTrack {
    /// Layer, net and part.
    pub common: Common,
    /// One end.
    pub from: Place,
    /// The other end.
    pub to: Place,
    /// Its width.
    pub width: i64,
}

/// An arc, drawn counter-clockwise from its start to its end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PcbArc {
    /// Layer, net and part.
    pub common: Common,
    /// The centre.
    pub center: Place,
    /// The radius.
    pub radius: i64,
    /// Where it starts.
    pub start_deg: f64,
    /// Where it ends; the same as the start (or a full turn more) is a circle.
    pub end_deg: f64,
    /// The width of the line.
    pub width: i64,
}

/// A solid rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PcbFill {
    /// Layer, net and part.
    pub common: Common,
    /// One corner.
    pub a: Place,
    /// The opposite corner.
    pub b: Place,
    /// The turn about the middle of the rectangle.
    pub rotation_deg: f64,
}

/// A solid area with holes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcbRegion {
    /// Layer, net and part.
    pub common: Common,
    /// 0 for copper; other values are cutouts of pours and the like.
    pub kind: i64,
    /// It is an opening of the board.
    pub board_cutout: bool,
    /// Its edge.
    pub outline: Vec<Place>,
    /// Its holes.
    pub holes: Vec<Vec<Place>>,
}

/// A pour as the designer drew it.
#[derive(Debug, Clone, PartialEq)]
pub struct PcbPolygon {
    /// The layer, `None` when its name is not the one of a copper layer.
    pub layer: Option<u8>,
    /// The index of its net.
    pub net: Option<usize>,
    /// It only keeps copper away.
    pub keepout: bool,
    /// It is filled with a pattern of lines and not solid.
    pub hatched: bool,
    /// The order in which the pours are filled; the lowest first.
    pub order: i64,
    /// Its edge.
    pub outline: Vec<Vertex>,
}

/// A text.
#[derive(Debug, Clone, PartialEq)]
pub struct PcbText {
    /// Layer, net and part.
    pub common: Common,
    /// Its anchor.
    pub at: Place,
    /// The height of the letters.
    pub height: i64,
    /// Its turn.
    pub rotation_deg: f64,
    /// It is written mirrored.
    pub mirrored: bool,
    /// It stands for the comment (value) of the part.
    pub is_comment: bool,
    /// It stands for the designator of the part.
    pub is_designator: bool,
    /// What it says.
    pub content: String,
}

/// A board document.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PcbDoc {
    /// The names of the layers by number.
    pub layer_names: BTreeMap<u8, String>,
    /// The copper layers from the top of the board to the bottom.
    pub copper: Vec<u8>,
    /// The outline of the board.
    pub outline: Vec<Vertex>,
    /// The names of the nets.
    pub nets: Vec<String>,
    /// The parts.
    pub components: Vec<PcbComponent>,
    /// The pads.
    pub pads: Vec<PcbPad>,
    /// The vias.
    pub vias: Vec<PcbVia>,
    /// The lines.
    pub tracks: Vec<PcbTrack>,
    /// The arcs.
    pub arcs: Vec<PcbArc>,
    /// The solid rectangles.
    pub fills: Vec<PcbFill>,
    /// The solid areas.
    pub regions: Vec<PcbRegion>,
    /// The pours.
    pub polygons: Vec<PcbPolygon>,
    /// Objects that are not read at all, by what they are.
    pub not_read: Vec<(&'static str, usize)>,
}

struct Budget {
    objects: usize,
    points: usize,
}

impl Budget {
    fn objects(&mut self, n: usize) -> Result<(), AltiumError> {
        self.objects = self
            .objects
            .checked_sub(n)
            .ok_or_else(|| AltiumError::new(TOO_LARGE, "more objects than max_objects"))?;
        Ok(())
    }

    fn points(&mut self, n: usize) -> Result<(), AltiumError> {
        self.points = self
            .points
            .checked_sub(n)
            .ok_or_else(|| AltiumError::new(TOO_LARGE, "more points than max_points"))?;
        Ok(())
    }
}

fn short(what: &str) -> AltiumError {
    AltiumError::new(BAD_RECORD, format!("{what} is shorter than its fields"))
}

/// A length of a binary record (1/10000 of a mil, 2.54 nm) in nanometres, rounded to the
/// nearest.
pub fn nm_of_units(units: i32) -> i64 {
    let hundredths = i64::from(units) * 254;
    (hundredths + 50 * hundredths.signum()) / 100
}

fn nm_of_float(units: f64) -> Option<i64> {
    let nm = units * 2.54;
    (nm.is_finite() && nm.abs() < 1e15).then(|| nm.round() as i64)
}

fn length(block: &[u8], at: usize, what: &str) -> Result<i64, AltiumError> {
    i32_at(block, at)
        .map(nm_of_units)
        .ok_or_else(|| short(what))
}

fn place(block: &[u8], at: usize, what: &str) -> Result<Place, AltiumError> {
    Ok((length(block, at, what)?, length(block, at + 4, what)?))
}

fn angle(block: &[u8], at: usize, what: &str) -> Result<f64, AltiumError> {
    let value = f64_at(block, at).ok_or_else(|| short(what))?;
    Ok(if value.is_finite() {
        value % 360.0
    } else {
        0.0
    })
}

fn index(value: u16) -> Option<usize> {
    (value != NO_INDEX).then(|| usize::from(value))
}

fn common(block: &[u8], what: &str) -> Result<Common, AltiumError> {
    match (
        block.first(),
        block.get(2),
        u16_at(block, 3),
        u16_at(block, 5),
        u16_at(block, 7),
    ) {
        (Some(layer), Some(flags), Some(net), Some(pour), Some(component)) => Ok(Common {
            layer: *layer,
            keepout: *flags & 2 != 0,
            net: index(net),
            in_pour: pour != NO_INDEX,
            component: index(component),
        }),
        _ => Err(short(what)),
    }
}

fn stream(file: &CompoundFile<'_>, storage: &str) -> Result<Vec<u8>, AltiumError> {
    Ok(file.read(&format!("{storage}/Data"))?.unwrap_or_default())
}

fn texts_of(
    file: &CompoundFile<'_>,
    storage: &str,
    budget: &mut Budget,
) -> Result<Vec<Properties>, AltiumError> {
    let records = text_records(&stream(file, storage)?, budget.objects)?;
    budget.objects(records.len())?;
    Ok(records)
}

/// The corners `VX0`, `VY0`... of a text record, with the arcs of the edges that say `KIND=1`.
fn vertices(record: &Properties, budget: &mut Budget) -> Result<Vec<Vertex>, AltiumError> {
    let mut out = Vec::new();
    for i in 0usize.. {
        let (Some(x), Some(y)) = (
            record.length_nm(&format!("VX{i}")),
            record.length_nm(&format!("VY{i}")),
        ) else {
            break;
        };
        budget.points(1)?;
        let arc = if record.integer(&format!("KIND{i}")) == Some(1) {
            match (
                record.length_nm(&format!("CX{i}")),
                record.length_nm(&format!("CY{i}")),
                record.number(&format!("SA{i}")),
                record.number(&format!("EA{i}")),
            ) {
                (Some(cx), Some(cy), Some(start), Some(end)) => Some(ArcEdge {
                    center: (cx, cy),
                    start_deg: start,
                    end_deg: end,
                }),
                _ => None,
            }
        } else {
            None
        };
        out.push(Vertex { at: (x, y), arc });
    }
    Ok(out)
}

/// The copper layers in the order of the stack: the list that starts at the top layer and follows
/// `LAYER<n>NEXT`. The top layer is always first and the bottom layer always in it.
fn copper_chain(board: &Properties) -> Vec<u8> {
    let mut chain = vec![TOP];
    let mut at = TOP;
    while chain.len() < 64 {
        let next = board
            .integer(&format!("LAYER{at}NEXT"))
            .and_then(|n| u8::try_from(n).ok());
        match next {
            Some(n) if n != 0 && !chain.contains(&n) => {
                chain.push(n);
                at = n;
            }
            _ => break,
        }
    }
    chain.retain(|l| is_copper(*l));
    if !chain.contains(&BOTTOM) {
        chain.push(BOTTOM);
    }
    chain
}

fn layer_of_name(name: &str) -> Option<u8> {
    let name = name.to_ascii_uppercase();
    match name.as_str() {
        "TOP" => Some(TOP),
        "BOTTOM" => Some(BOTTOM),
        _ => {
            if let Some(n) = name.strip_prefix("MID") {
                let n: u8 = n.parse().ok()?;
                (1..=30).contains(&n).then(|| n + 1)
            } else {
                let n: u8 = name.strip_prefix("PLANE")?.parse().ok()?;
                (1..=16).contains(&n).then(|| n + 38)
            }
        }
    }
}

fn read_board(
    file: &CompoundFile<'_>,
    doc: &mut PcbDoc,
    budget: &mut Budget,
) -> Result<(), AltiumError> {
    let records = texts_of(file, "Board6", budget)?;
    let board = records
        .first()
        .ok_or_else(|| AltiumError::new(NOT_PCBDOC, "the board record is empty"))?;
    for layer in 1..=u8::MAX {
        if let Some(name) = board.get(&format!("LAYER{layer}NAME")) {
            doc.layer_names.insert(layer, name.to_owned());
        }
    }
    doc.copper = copper_chain(board);
    doc.outline = vertices(board, budget)?;
    Ok(())
}

fn read_text_objects(
    file: &CompoundFile<'_>,
    doc: &mut PcbDoc,
    budget: &mut Budget,
) -> Result<(), AltiumError> {
    for record in texts_of(file, "Nets6", budget)? {
        doc.nets
            .push(record.get("NAME").unwrap_or_default().to_owned());
    }
    for record in texts_of(file, "Components6", budget)? {
        let (Some(x), Some(y)) = (record.length_nm("X"), record.length_nm("Y")) else {
            return Err(AltiumError::new(BAD_RECORD, "a part has no place"));
        };
        doc.components.push(PcbComponent {
            at: (x, y),
            rotation_deg: record.number("ROTATION").unwrap_or(0.0) % 360.0,
            bottom: record
                .get("LAYER")
                .is_some_and(|l| l.eq_ignore_ascii_case("BOTTOM")),
            pattern: record.get("PATTERN").unwrap_or_default().to_owned(),
            designator: String::new(),
            comment: String::new(),
        });
    }
    for record in texts_of(file, "Polygons6", budget)? {
        let outline = vertices(&record, budget)?;
        doc.polygons.push(PcbPolygon {
            layer: record.get("LAYER").and_then(layer_of_name),
            net: record
                .integer("NET")
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n < usize::from(NO_INDEX)),
            keepout: record.is_true("KEEPOUT"),
            hatched: record
                .get("HATCHSTYLE")
                .is_some_and(|s| !s.eq_ignore_ascii_case("Solid")),
            order: record.integer("POURINDEX").unwrap_or(0),
            outline,
        });
    }
    Ok(())
}

/// The texts of the board. The one of a part that is marked as its designator or as its comment
/// is kept with the part; the others are counted.
fn read_texts(
    file: &CompoundFile<'_>,
    doc: &mut PcbDoc,
    budget: &mut Budget,
) -> Result<(), AltiumError> {
    let bytes = stream(file, "Texts6")?;
    let records = binary_records(&bytes, 5, 2, budget.objects)?;
    budget.objects(records.len())?;
    let mut others = 0usize;
    for record in records {
        let head = common(record[0], "a text")?;
        let is_comment = record[0].get(40) == Some(&1);
        let is_designator = record[0].get(41) == Some(&1);
        let part = head.component.and_then(|i| doc.components.get_mut(i));
        match part {
            Some(part) if is_designator => part.designator = short_string(record[1]),
            Some(part) if is_comment => part.comment = short_string(record[1]),
            _ => others += 1,
        }
    }
    if others > 0 {
        doc.not_read.push(("a text of the board", others));
    }
    Ok(())
}

pub(crate) fn pad_of(record: &[&[u8]]) -> Result<PcbPad, AltiumError> {
    const WHAT: &str = "a pad";
    let shape = record[4];
    let more = record[5];
    let head = common(shape, WHAT)?;
    let (Some(shapes), Some(plated)) = (shape.get(49..52), shape.get(60)) else {
        return Err(short(WHAT));
    };
    // the sixth block, when it is there, says the kind of hole and the rounded corners
    let hole_kind = more.get(262).copied().unwrap_or(0);
    let slot = match (hole_kind, i32_at(more, 263), f64_at(more, 267)) {
        (2, Some(units), Some(turn)) if turn.is_finite() => Some((nm_of_units(units), turn)),
        _ => None,
    };
    let rounded = more.get(531).is_some_and(|b| *b != 0);
    let round = |place: usize| match (more.get(532 + place), more.get(564 + place)) {
        (Some(9), Some(percent)) if rounded => Some(*percent),
        _ => None,
    };
    Ok(PcbPad {
        common: head,
        number: short_string(record[0]),
        at: place(shape, 13, WHAT)?,
        top: place(shape, 21, WHAT)?,
        inner: place(shape, 29, WHAT)?,
        bottom: place(shape, 37, WHAT)?,
        hole: length(shape, 45, WHAT)?,
        shapes: [shapes[0], shapes[1], shapes[2]],
        rotation_deg: angle(shape, 52, WHAT)?,
        plated: *plated != 0,
        slot,
        square_hole: hole_kind == 1,
        round_top: round(0),
        round_bottom: round(31),
    })
}

fn read_copper_objects(
    file: &CompoundFile<'_>,
    doc: &mut PcbDoc,
    budget: &mut Budget,
) -> Result<(), AltiumError> {
    let bytes = stream(file, "Pads6")?;
    let records = binary_records(&bytes, 2, 6, budget.objects)?;
    budget.objects(records.len())?;
    for record in records {
        doc.pads.push(pad_of(&record)?);
    }

    let bytes = stream(file, "Vias6")?;
    let records = binary_records(&bytes, 3, 1, budget.objects)?;
    budget.objects(records.len())?;
    for record in records {
        doc.vias.push(via_of(record[0])?);
    }

    let bytes = stream(file, "Tracks6")?;
    let records = binary_records(&bytes, 4, 1, budget.objects)?;
    budget.objects(records.len())?;
    for record in records {
        doc.tracks.push(track_of(record[0])?);
    }

    let bytes = stream(file, "Arcs6")?;
    let records = binary_records(&bytes, 1, 1, budget.objects)?;
    budget.objects(records.len())?;
    for record in records {
        doc.arcs.push(arc_of(record[0])?);
    }

    let bytes = stream(file, "Fills6")?;
    let records = binary_records(&bytes, 6, 1, budget.objects)?;
    budget.objects(records.len())?;
    for record in records {
        doc.fills.push(fill_of(record[0])?);
    }
    Ok(())
}

/// The via of its block.
pub(crate) fn via_of(block: &[u8]) -> Result<PcbVia, AltiumError> {
    let (Some(from), Some(to)) = (block.get(29), block.get(30)) else {
        return Err(short("a via"));
    };
    Ok(PcbVia {
        common: common(block, "a via")?,
        at: place(block, 13, "a via")?,
        diameter: length(block, 21, "a via")?,
        hole: length(block, 25, "a via")?,
        from: *from,
        to: *to,
    })
}

/// The line of its block.
pub(crate) fn track_of(block: &[u8]) -> Result<PcbTrack, AltiumError> {
    Ok(PcbTrack {
        common: common(block, "a line")?,
        from: place(block, 13, "a line")?,
        to: place(block, 21, "a line")?,
        width: length(block, 29, "a line")?,
    })
}

/// The arc of its block.
pub(crate) fn arc_of(block: &[u8]) -> Result<PcbArc, AltiumError> {
    Ok(PcbArc {
        common: common(block, "an arc")?,
        center: place(block, 13, "an arc")?,
        radius: length(block, 21, "an arc")?,
        start_deg: f64_at(block, 25)
            .filter(|v| v.is_finite())
            .ok_or_else(|| short("an arc"))?,
        end_deg: f64_at(block, 33)
            .filter(|v| v.is_finite())
            .ok_or_else(|| short("an arc"))?,
        width: length(block, 41, "an arc")?,
    })
}

/// The solid rectangle of its block.
pub(crate) fn fill_of(block: &[u8]) -> Result<PcbFill, AltiumError> {
    Ok(PcbFill {
        common: common(block, "a fill")?,
        a: place(block, 13, "a fill")?,
        b: place(block, 21, "a fill")?,
        rotation_deg: angle(block, 29, "a fill")?,
    })
}

/// The text of its two blocks.
pub(crate) fn text_of(record: &[&[u8]]) -> Result<PcbText, AltiumError> {
    const WHAT: &str = "a text";
    let (Some(head), Some(content)) = (record.first(), record.get(1)) else {
        return Err(short(WHAT));
    };
    Ok(PcbText {
        common: common(head, WHAT)?,
        at: place(head, 13, WHAT)?,
        height: length(head, 21, WHAT)?,
        rotation_deg: angle(head, 27, WHAT)?,
        mirrored: head.get(35) == Some(&1),
        is_comment: head.get(40) == Some(&1),
        is_designator: head.get(41) == Some(&1),
        content: short_string(content),
    })
}

/// A count of points and then the points, each two floats. Returns them and where they end.
fn ring_at(
    block: &[u8],
    at: usize,
    budget: &mut Budget,
) -> Result<(Vec<Place>, usize), AltiumError> {
    const WHAT: &str = "a region";
    let count = u32_at(block, at).ok_or_else(|| short(WHAT))? as usize;
    let end = count
        .checked_mul(16)
        .and_then(|bytes| bytes.checked_add(at + 4))
        .filter(|end| *end <= block.len())
        .ok_or_else(|| short(WHAT))?;
    budget.points(count)?;
    let mut ring = Vec::with_capacity(count);
    for i in 0..count {
        let from = at + 4 + i * 16;
        let x = f64_at(block, from).and_then(nm_of_float);
        let y = f64_at(block, from + 8).and_then(nm_of_float);
        match (x, y) {
            (Some(x), Some(y)) => ring.push((x, y)),
            _ => {
                return Err(AltiumError::new(
                    BAD_RECORD,
                    "a point of a region is not a number",
                ))
            }
        }
    }
    Ok((ring, end))
}

fn read_regions(
    file: &CompoundFile<'_>,
    doc: &mut PcbDoc,
    budget: &mut Budget,
) -> Result<(), AltiumError> {
    let bytes = stream(file, "Regions6")?;
    let records = binary_records(&bytes, 11, 1, budget.objects)?;
    budget.objects(records.len())?;
    for record in records {
        doc.regions.push(region_of(record[0], budget)?);
    }
    Ok(())
}

fn region_of(block: &[u8], budget: &mut Budget) -> Result<PcbRegion, AltiumError> {
    const WHAT: &str = "a region";
    let head = common(block, WHAT)?;
    let holes = u16_at(block, 14).ok_or_else(|| short(WHAT))?;
    let text = u32_at(block, 18).ok_or_else(|| short(WHAT))? as usize;
    let properties = 22usize
        .checked_add(text)
        .and_then(|end| block.get(22..end))
        .map(Properties::parse)
        .ok_or_else(|| short(WHAT))?;
    let (outline, mut at) = ring_at(block, 22 + text, budget)?;
    let mut inner = Vec::new();
    for _ in 0..holes {
        let (ring, end) = ring_at(block, at, budget)?;
        inner.push(ring);
        at = end;
    }
    Ok(PcbRegion {
        common: head,
        kind: properties.integer("KIND").unwrap_or(0),
        board_cutout: properties.is_true("ISBOARDCUTOUT"),
        outline,
        holes: inner,
    })
}

/// The region of a footprint; `points` is what is left of `max_points`.
pub(crate) fn footprint_region(block: &[u8], points: &mut usize) -> Result<PcbRegion, AltiumError> {
    let mut budget = Budget {
        objects: 0,
        points: *points,
    };
    let region = region_of(block, &mut budget);
    *points = budget.points;
    region
}

/// The number that the `Header` stream of a storage gives: how many objects it holds.
fn count_of(file: &CompoundFile<'_>, storage: &str) -> Result<usize, AltiumError> {
    let header = file.read(&format!("{storage}/Header"))?.unwrap_or_default();
    Ok(u32_at(&header, 0).map_or(0, |n| n as usize))
}

/// Reads a `.PcbDoc` held in memory.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<PcbDoc, AltiumError> {
    let file = CompoundFile::open(bytes, limits)?;
    if !file.has("Board6/Data") {
        return Err(AltiumError::new(
            NOT_PCBDOC,
            "it has no stream Board6/Data (a library, a schematic or another program wrote it)",
        ));
    }
    let mut budget = Budget {
        objects: limits.max_objects,
        points: limits.max_points,
    };
    let mut doc = PcbDoc::default();
    read_board(&file, &mut doc, &mut budget)?;
    read_text_objects(&file, &mut doc, &mut budget)?;
    read_texts(&file, &mut doc, &mut budget)?;
    read_copper_objects(&file, &mut doc, &mut budget)?;
    read_regions(&file, &mut doc, &mut budget)?;
    for (storage, what) in [
        ("Dimensions6", "a dimension"),
        ("ComponentBodies6", "a 3D body of a part"),
        ("Rules6", "a design rule"),
        ("Classes6", "a class of nets or parts"),
        ("DifferentialPairs6", "a differential pair"),
        ("EmbeddedBoards6", "an array of boards"),
    ] {
        let n = count_of(&file, storage)?;
        if n > 0 {
            doc.not_read.push((what, n));
        }
    }
    Ok(doc)
}
