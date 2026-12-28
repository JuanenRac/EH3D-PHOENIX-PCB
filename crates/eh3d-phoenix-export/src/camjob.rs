// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/src/camjob.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The files of an output job of the old workflow (`.cam`): each section of the job is one file,
//! and a section that names several layers is one Gerber file with the union of them (what the
//! files of those layers draw, one after the other, `gerber::write_layers`), where the export of a
//! profile writes one file for each layer. The sections are read by `eh3d-phoenix-eagle-deep` and
//! turned into [`JobFile`]s by the command, which knows the numbers of the layers of EAGLE; this
//! module only writes: the same board and the same files give the same bytes.

use eh3d_diagnostic::Diagnostic;
use eh3d_phoenix_board::{Board, Id, LayerKind};
use eh3d_writer_excellon::CoordinateStyle;

use crate::drillmix::merge_plated_and_not_plated;
use crate::excellon::{via_layers_unknown, write_drill_files, DrillOptions};
use crate::fab::{copper_layer_count, file_function, layer_spec, span_file_name};
use crate::gerber::{format_with_decimals, write_layers, LayerError};
use crate::package::ExportError;
use crate::profile::{plain_file_name, DrillStyle, Profile};

/// What a file of the job holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobContent {
    /// A Gerber file with the union of these layers, in the order given.
    Layers(Vec<Id>),
    /// An Excellon drill file: the holes that are plated, the ones that are not, or both together
    /// in one file.
    Drill {
        /// The plated holes (the through vias and the plated pads) are in the file.
        plated: bool,
        /// The holes that are not plated are in the file.
        non_plated: bool,
    },
}

/// One file of the job: its name and what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobFile {
    /// The name of the file, a plain name (letters, digits, `.`, `_` and `-`).
    pub name: String,
    /// What it holds.
    pub content: JobContent,
}

/// A file written for the job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobOutput {
    /// The name of the file.
    pub name: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// The files of a job and what was found while writing them.
#[derive(Debug, Clone, Default)]
pub struct JobResult {
    /// The files, in the order of the job; a drill file with no holes in it is not among them. The
    /// drill files of blind and buried vias, which a job has no section for, follow the first file
    /// with plated holes that was asked for, named after it.
    pub files: Vec<JobOutput>,
    /// What the files cannot say, in order.
    pub diagnostics: Vec<Diagnostic>,
}

/// Writes the files of a job with the settings of `profile` (the digits of the coordinates, the
/// attributes, the margins of the mask and the paste, the pours and the drill style). The names
/// must be plain file names and different from each other.
pub fn write_job(
    board: &Board,
    profile: &Profile,
    files: &[JobFile],
) -> Result<JobResult, ExportError> {
    profile.validate()?;
    let mut seen = std::collections::BTreeSet::new();
    for file in files {
        if !plain_file_name(&file.name) {
            return Err(ExportError::Profile(format!(
                "{}: the file name '{}' is not usable",
                profile.name, file.name
            )));
        }
        if !seen.insert(file.name.to_ascii_lowercase()) {
            return Err(ExportError::Profile(format!(
                "{}: the file name '{}' is used twice",
                profile.name, file.name
            )));
        }
    }
    let needs_vias = files.iter().any(|file| match &file.content {
        JobContent::Drill { plated, .. } => *plated,
        JobContent::Layers(ids) => ids.iter().any(|id| {
            board
                .layers
                .get(id)
                .is_some_and(|l| l.kind == LayerKind::Copper)
        }),
    });
    if let Some(why) = needs_vias.then(|| via_layers_unknown(board)).flatten() {
        return Err(ExportError::ViaLayers(why));
    }
    let format = format_with_decimals(profile.gerber.decimal_digits);
    // the files carry the identity of the writer profile, as the files of the export do
    let writer_profile = profile.writer_id()?;
    let mut result = JobResult::default();
    let mut drills = None;
    let mut spans_written = false;
    for file in files {
        match &file.content {
            JobContent::Layers(ids) => {
                let specs: Vec<_> = ids
                    .iter()
                    .filter_map(|id| {
                        let layer = board.layers.get(id)?;
                        let function = file_function(board, layer.kind, *id);
                        Some(layer_spec(profile, *id, layer.kind, function, format))
                    })
                    .collect();
                let (output, mut found) =
                    write_layers(board, &specs, profile.gerber.outline_width_nm).map_err(|e| {
                        match e {
                            LayerError::Field(f) => {
                                ExportError::Attribute(format!("{}: {f}", file.name))
                            }
                            LayerError::PoursOverlap(why) => ExportError::ZonesOverlap {
                                layer: file.name.clone(),
                                message: crate::gerber::overlap_message(&why),
                            },
                            LayerError::ClearsMixed(_) => ExportError::LayersClear {
                                file: file.name.clone(),
                                message: e.to_string(),
                            },
                            other => ExportError::Layer {
                                layer: file.name.clone(),
                                message: other.to_string(),
                            },
                        }
                    })?;
                result.diagnostics.append(&mut found);
                result.files.push(JobOutput {
                    name: file.name.clone(),
                    bytes: eh3d_phoenix_model::writer_profile::stamp_gerber(
                        &output.text,
                        &writer_profile,
                    )
                    .into_bytes(),
                });
            }
            JobContent::Drill { plated, non_plated } => {
                if drills.is_none() {
                    let d = &profile.drill;
                    let options = DrillOptions {
                        style: match d.style {
                            DrillStyle::Decimal => CoordinateStyle::Decimal {
                                decimals: d.decimals,
                            },
                            DrillStyle::Fixed => CoordinateStyle::Fixed {
                                integer_digits: d.fixed_integer_digits,
                                decimal_digits: d.fixed_decimal_digits,
                            },
                        },
                        oblong_as_slot: d.oblong_as_slot,
                        copper_layers: copper_layer_count(board),
                        x2: profile.gerber.x2.clone(),
                        board_name: board.name.clone(),
                    };
                    let mut written = write_drill_files(board, &options)
                        .map_err(|e| ExportError::Drill(e.to_string()))?;
                    result.diagnostics.append(&mut written.diagnostics);
                    drills = Some(written);
                }
                let Some(written) = drills.as_ref() else {
                    continue;
                };
                let text = match (*plated, *non_plated) {
                    (true, false) => written.plated.clone(),
                    (false, true) => written.non_plated.clone(),
                    (true, true) => {
                        if written.plated.is_none() && written.non_plated.is_none() {
                            None
                        } else {
                            Some(
                                merge_plated_and_not_plated(
                                    written.plated.as_deref(),
                                    written.non_plated.as_deref(),
                                )
                                .map_err(|e| {
                                    ExportError::Drill(format!("mixed drill file: {e}"))
                                })?,
                            )
                        }
                    }
                    (false, false) => None,
                };
                if let Some(text) = text {
                    result.files.push(JobOutput {
                        name: file.name.clone(),
                        bytes: eh3d_phoenix_model::writer_profile::stamp_excellon(
                            &text,
                            &writer_profile,
                        )
                        .into_bytes(),
                    });
                }
                // a blind or buried via has a file of its own: without it the via is not drilled
                if *plated && !spans_written {
                    spans_written = true;
                    for span in &written.spans {
                        let name = span_file_name(&file.name, span.from, span.to, span.buried);
                        if !seen.insert(name.to_ascii_lowercase()) {
                            return Err(ExportError::Profile(format!(
                                "{}: the file name '{name}' is used twice",
                                profile.name
                            )));
                        }
                        result.files.push(JobOutput {
                            name,
                            bytes: eh3d_phoenix_model::writer_profile::stamp_excellon(
                                &span.text,
                                &writer_profile,
                            )
                            .into_bytes(),
                        });
                    }
                }
            }
        }
    }
    Ok(result)
}

/// The copper layers of a board in the order of the stack-up, top first; a board that does not
/// give the order has its copper layers by side (the top one first, the bottom one last) and then
/// by id.
pub fn copper_in_order(board: &Board) -> Vec<Id> {
    if !board.copper_stack.is_empty() {
        return board.copper_stack.clone();
    }
    let mut copper: Vec<(Id, Option<eh3d_phoenix_board::Side>)> = board
        .layers
        .iter()
        .filter(|(_, l)| l.kind == LayerKind::Copper)
        .map(|(id, l)| (*id, l.side))
        .collect();
    copper.sort_by_key(|(id, side)| {
        (
            match side {
                Some(eh3d_phoenix_board::Side::Top) => 0,
                None => 1,
                Some(eh3d_phoenix_board::Side::Bottom) => 2,
            },
            *id,
        )
    });
    copper.into_iter().map(|(id, _)| id).collect()
}
