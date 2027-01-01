// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-assembly3d/src/shape.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The real shape of a model file: reading it (VRML 2.0 or STEP, through `eh3d-model3d`) and
//! putting its triangles on the board where the table and the footprint say.
//!
//! A point of the model is scaled by the table, turned around the x, then the y and then the z
//! axis of the footprint (counter-clockwise seen from the end of the axis) and shifted. For a
//! component on the bottom side it is then turned half a turn around the y axis, so x and the
//! height change their sign. At last it is turned by the rotation of the component and moved to its
//! place; a component on the top side stands on the top of the board.

use std::sync::Arc;

use eh3d_model3d::{ErrorKind, Format, Limits, Model, ModelError, NoteKind};

use crate::codes::{AssemblyError, LIMIT_EXCEEDED, MODEL_INVALID};
use crate::geom::{rotate, P};
use crate::models::ModelEntry;
use crate::settings::AssemblySettings;
use crate::step::{read_step, SolidKind, StepError, StepSolid};

const TURN_UDEG: i64 = 360_000_000;

/// The limits of the reader that the settings give.
pub fn reader_limits(settings: &AssemblySettings) -> Limits {
    Limits {
        max_bytes: usize::try_from(settings.max_file_bytes).unwrap_or(usize::MAX),
        max_triangles: settings.max_model_triangles,
        max_step_entities: settings.max_step_entities,
        vrml_unit_nm: settings.vrml_unit_nm,
        ..Limits::default()
    }
}

fn refusal(error: ModelError) -> AssemblyError {
    let code = match error.kind {
        ErrorKind::Limit => LIMIT_EXCEEDED,
        ErrorKind::NotRecognised | ErrorKind::Invalid | ErrorKind::Empty => MODEL_INVALID,
    };
    AssemblyError::new(code, error.detail)
}

fn of_shape(model: Model, min: [i64; 3], max: [i64; 3], kind: SolidKind) -> StepSolid {
    StepSolid {
        min,
        max,
        kind,
        unknown: Vec::new(),
        shape: Some(Arc::new(model)),
        refusal: None,
    }
}

/// Reads a model file from its bytes. A file that starts as VRML, or whose name ends in `.wrl` or
/// `.vrml`, is read as VRML; any other one as STEP. A STEP file whose shape cannot be read is
/// replaced by the box of [`read_step`], which keeps the reason.
pub fn load_model(
    name: &str,
    bytes: &[u8],
    settings: &AssemblySettings,
) -> Result<StepSolid, AssemblyError> {
    let limits = reader_limits(settings);
    let lower = name.to_ascii_lowercase();
    let text = String::from_utf8_lossy(bytes);
    if lower.ends_with(".wrl")
        || lower.ends_with(".vrml")
        || eh3d_model3d::detect(bytes) == Some(Format::Vrml)
    {
        let model = eh3d_model3d::read_vrml(&text, &limits).map_err(refusal)?;
        let (min, max) = model
            .bounds()
            .ok_or_else(|| AssemblyError::new(MODEL_INVALID, "the file has no face to show"))?;
        return Ok(of_shape(model, min, max, SolidKind::Mesh));
    }
    let simple = read_step(&text, settings.max_step_entities);
    let refused = match eh3d_model3d::read_step(&text, &limits) {
        Ok(model) => match model.bounds() {
            Some((min, max)) => {
                // a plain box that lies where the simple reader says keeps being called a box
                let plain = matches!(&simple, Ok(s)
                    if s.kind == SolidKind::Box && s.min == min && s.max == max);
                let kind = if plain {
                    SolidKind::Box
                } else {
                    SolidKind::Mesh
                };
                return Ok(of_shape(model, min, max, kind));
            }
            None => "the solids of the file have no surface".to_owned(),
        },
        Err(error) => error.detail,
    };
    let mut solid = simple.map_err(|e| match e {
        StepError::NotStep(d) | StepError::Syntax(d) => {
            AssemblyError::new(crate::codes::STEP_INVALID, d)
        }
        StepError::Unit(d) => AssemblyError::new(crate::codes::STEP_UNIT, d),
        StepError::NoGeometry => AssemblyError::new(crate::codes::STEP_EMPTY, ""),
        StepError::TooMany(n) => {
            AssemblyError::new(LIMIT_EXCEEDED, format!("more than {n} entities"))
        }
    })?;
    solid.refusal = Some(refused);
    Ok(solid)
}

/// What the notes of a reading say, in words for the detail of a finding: first what was left out,
/// then what has only been checked against files made for the tests.
pub fn note_details(model: &Model) -> (Vec<String>, Vec<String>) {
    let mut left_out = Vec::new();
    let mut unverified = Vec::new();
    for note in &model.notes {
        // some versions of the model library have more kinds of notes: they are told by name, not dropped
        #[allow(unreachable_patterns)]
        match note.kind {
            NoteKind::SkippedNode => left_out.push(format!("node {}", note.detail)),
            NoteKind::TextureIgnored => left_out.push("textures".to_owned()),
            NoteKind::VertexColours => {
                left_out.push("colours of corners (one colour for each face)".to_owned())
            }
            NoteKind::BadFace => {
                left_out.push("faces that cross themselves or are flat".to_owned())
            }
            NoteKind::PlacementUnverified => {
                unverified.push("places of the parts of the assembly".to_owned())
            }
            NoteKind::SweptSurfaceUnverified => unverified.push("swept surfaces".to_owned()),
            other => unverified.push(format!("{other:?} {}", note.detail)),
        }
    }
    (left_out, unverified)
}

fn scaled(v: i64, ppm: i64) -> i64 {
    let product = i128::from(v) * i128::from(ppm);
    let half = if product < 0 { -500_000 } else { 500_000 };
    i64::try_from((product + half) / 1_000_000).unwrap_or(0)
}

/// Turns the pair `(a, b)` by an angle; exact for a whole number of quarter turns.
fn turned(a: i64, b: i64, udeg: i64) -> (i64, i64) {
    match udeg.rem_euclid(TURN_UDEG) {
        0 => (a, b),
        90_000_000 => (-b, a),
        180_000_000 => (-a, -b),
        270_000_000 => (b, -a),
        other => {
            let (s, c) = (other as f64 / 1.0e6).to_radians().sin_cos();
            let (x, y) = (a as f64, b as f64);
            (
                (x * c - y * s).round() as i64,
                (x * s + y * c).round() as i64,
            )
        }
    }
}

/// A point of the model as the table puts it on the footprint: scaled, turned around x, y and z
/// and shifted.
pub fn on_footprint(entry: &ModelEntry, v: [i64; 3]) -> [i64; 3] {
    let [mut x, mut y, mut z] = [
        scaled(v[0], entry.scale_ppm[0]),
        scaled(v[1], entry.scale_ppm[1]),
        scaled(v[2], entry.scale_ppm[2]),
    ];
    (y, z) = turned(y, z, entry.rotation_udeg[0]);
    (z, x) = turned(z, x, entry.rotation_udeg[1]);
    (x, y) = turned(x, y, entry.rotation_udeg[2]);
    [x + entry.dx_nm, y + entry.dy_nm, z + entry.dz_nm]
}

/// Where a component stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stand {
    /// Whether it is on the bottom side.
    pub bottom: bool,
    /// Its place on the board plane, in nanometres.
    pub at: P,
    /// Its rotation, in microdegrees.
    pub rotation_udeg: i64,
    /// The thickness of the board, in nanometres.
    pub thickness_nm: i64,
}

/// The real shape of a component: the model of its file, how the table puts it on the footprint and
/// where the component stands. The corners are worked out when they are asked for, so many
/// components with the same model share it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedShape {
    /// The model of the file.
    pub model: Arc<Model>,
    /// How the table puts it on the footprint.
    pub entry: ModelEntry,
    /// Where the component stands.
    pub stand: Stand,
}

impl PlacedShape {
    /// Where a point of the model is on the board, in nanometres.
    pub fn place(&self, v: [i64; 3]) -> [i64; 3] {
        let [mut x, y, mut z] = on_footprint(&self.entry, v);
        if self.stand.bottom {
            x = -x;
            z = -z;
        } else {
            z += self.stand.thickness_nm;
        }
        let p = rotate((x, y), self.stand.rotation_udeg);
        [p.0 + self.stand.at.0, p.1 + self.stand.at.1, z]
    }

    /// The colour and the triangles of each part of the model, on the board.
    pub fn parts(&self) -> impl Iterator<Item = (Option<[u8; 3]>, Vec<[[i64; 3]; 3]>)> + '_ {
        self.model.parts.iter().map(|part| {
            let corners: Vec<[i64; 3]> = part.vertices.iter().map(|v| self.place(*v)).collect();
            let triangles = part
                .triangles
                .iter()
                .filter_map(|t| {
                    Some([
                        *corners.get(t[0] as usize)?,
                        *corners.get(t[1] as usize)?,
                        *corners.get(t[2] as usize)?,
                    ])
                })
                .collect();
            (part.colour, triangles)
        })
    }
}

/// The least and the greatest corner of a model as the table puts it on the footprint.
pub fn footprint_bounds(
    entry: &ModelEntry,
    min: [i64; 3],
    max: [i64; 3],
    model: Option<&Model>,
) -> ([i64; 3], [i64; 3]) {
    let mut low = [i64::MAX; 3];
    let mut high = [i64::MIN; 3];
    let mut take = |p: [i64; 3]| {
        for k in 0..3 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    };
    match model {
        // every corner of the shape, so that a turned model keeps a tight box
        Some(model) => model
            .parts
            .iter()
            .flat_map(|p| &p.vertices)
            .for_each(|v| take(on_footprint(entry, *v))),
        None => (0..8u8).for_each(|corner| {
            let pick = |k: usize| {
                if corner & (1 << k) == 0 {
                    min[k]
                } else {
                    max[k]
                }
            };
            take(on_footprint(entry, [pick(0), pick(1), pick(2)]));
        }),
    }
    if low[0] > high[0] {
        return ([0; 3], [0; 3]);
    }
    (low, high)
}
