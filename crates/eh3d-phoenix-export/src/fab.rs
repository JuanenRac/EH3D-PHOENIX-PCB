// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/src/fab.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The set of manufacturing files of a board, and where it goes.
//!
//! [`build`] makes every file in memory from the board and a [`Profile`]: one Gerber X2 file per
//! layer, the plated and not plated drill files, the placement file and the bill of materials. The
//! result is [`FabSet`]; [`FabSet::manifest`] lists every file with its SHA-256 and size (the
//! integrity record of EH3D-COMMON, written as canonical JSON) and [`FabSet::write_folder`] writes
//! the files and the manifest to a folder. Nothing reads the clock or makes a random number: the
//! same board and profile give the same bytes.

use std::path::Path;

use eh3d_container::Integrity;
use eh3d_diagnostic::{Diagnostic, Severity};
use eh3d_phoenix_board::{Board, Id, LayerKind, Side, StackFunction};
use eh3d_writer_excellon::CoordinateStyle;

use crate::assembly::{bom_csv, placement_csv};
use crate::codes;
use crate::drillmix::merge_plated_and_not_plated;
use crate::excellon::{via_layers_unknown, write_drill_files, DrillOptions};
use crate::gerber::{
    format_with_decimals, overlap_message, write_layer, LayerError, LayerFileSpec, ZoneThermal,
};
use crate::package::ExportError;
use crate::profile::{expand_name, plain_file_name, DrillStyle, Profile};

/// The name of the manifest file of a folder.
pub const MANIFEST_FILE: &str = "manifest.json";

/// What a file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRole {
    /// The Gerber file of a layer.
    Layer {
        /// The layer.
        layer: Id,
        /// Its kind.
        kind: LayerKind,
        /// Its name.
        name: String,
    },
    /// An Excellon file.
    Drill {
        /// True for the plated holes.
        plated: bool,
    },
    /// One Excellon file for the plated and the not plated holes, where every tool says whether
    /// it is plated.
    DrillMixed,
    /// An Excellon file of the blind or the buried vias that join one pair of layers.
    DrillSpan {
        /// The upper layer, counted from 1 at the top of the copper stack.
        from: usize,
        /// The lower layer.
        to: usize,
        /// True for buried vias, false for blind ones.
        buried: bool,
    },
    /// The placement file.
    Placement,
    /// The bill of materials.
    Bom,
    /// An Excellon file of back drills (`backdrill::add_to_set`): the second, wider holes made from
    /// a surface at one depth.
    BackDrill,
    /// The Gerber job file (`gbrjob::add_to_set`), only when asked for.
    Job,
}

/// The name of the drill file of the blind or buried vias between layers `from` and `to`: the name
/// of the plated file with `_blind_<from>-<to>` or `_buried_<from>-<to>` before its extension
/// (`drill_pth.drl` gives `drill_pth_blind_1-2.drl`). The name only follows the profile and the
/// layers, so the same board always gives the same names.
pub fn span_file_name(plated_file: &str, from: usize, to: usize, buried: bool) -> String {
    let kind = if buried { "buried" } else { "blind" };
    match plated_file.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => {
            format!("{stem}_{kind}_{from}-{to}.{extension}")
        }
        _ => format!("{plated_file}_{kind}_{from}-{to}"),
    }
}

/// One file of the set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FabFile {
    /// The path inside a package (`layers/...`); in a folder the file is `path` without `layers/`.
    pub path: String,
    /// The bytes.
    pub bytes: Vec<u8>,
    /// What the file is.
    pub role: FileRole,
}

impl FabFile {
    /// The name of the file in a folder.
    pub fn folder_name(&self) -> &str {
        self.path.strip_prefix("layers/").unwrap_or(&self.path)
    }

    /// The text of the file (all of them are UTF-8).
    pub fn text(&self) -> &str {
        std::str::from_utf8(&self.bytes).unwrap_or("")
    }
}

/// Every file of a board and what was found while making them.
#[derive(Debug, Clone)]
pub struct FabSet {
    /// The name of the board.
    pub name: String,
    /// The identity of the profile that made the files (`phoenix-export/1:generic`). The Gerber and
    /// Excellon files carry it as a comment; the placement file and the bill of materials, which are
    /// CSV that a maker's loader reads line by line, do not, and the manifest of a package names the
    /// profile for them.
    pub writer_profile: String,
    /// The files, in a fixed order: layers, drills, placement, bill of materials.
    pub files: Vec<FabFile>,
    /// What the files cannot say, in order.
    pub diagnostics: Vec<Diagnostic>,
}

pub(crate) fn rank(kind: LayerKind) -> u8 {
    match kind {
        LayerKind::Copper => 0,
        LayerKind::SolderMask => 1,
        LayerKind::Paste => 2,
        LayerKind::Silkscreen => 3,
        LayerKind::Outline => 4,
        LayerKind::Documentation => 5,
    }
}

pub(crate) fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let trimmed = out.trim_end_matches('_');
    if trimmed.is_empty() {
        "layer".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// What the writer of a layer needs, from the profile.
pub(crate) fn layer_spec(
    profile: &Profile,
    layer: Id,
    kind: LayerKind,
    file_function: Option<Vec<String>>,
    format: eh3d_parser_gerber::CoordinateFormat,
) -> LayerFileSpec {
    LayerFileSpec {
        layer,
        kind,
        file_function,
        polarity: polarity(kind),
        format,
        mask_expansion: profile.gerber.mask_expansion_nm,
        paste_shrink: profile.gerber.paste_shrink_nm,
        zone_thermal: ZoneThermal {
            spokes: profile.gerber.zone_thermal_spokes,
            non_round: profile.gerber.zone_thermal_non_round,
            gap_nm: profile.gerber.zone_thermal_gap_nm,
            spoke_width_nm: profile.gerber.zone_thermal_spoke_width_nm,
        },
        zone_island_min_area_nm2: profile.gerber.zone_island_min_area_nm2,
        zone_cut_island_removal: profile.gerber.zone_cut_island_removal,
        zone_edge_clearance: profile.gerber.zone_edge_clearance_nm,
        x2: profile.gerber.x2.clone(),
    }
}

fn side_name(side: Side) -> &'static str {
    match side {
        Side::Top => "Top",
        Side::Bottom => "Bot",
    }
}

pub(crate) fn file_function(board: &Board, kind: LayerKind, layer: Id) -> Option<Vec<String>> {
    let side = board.layers.get(&layer).and_then(|l| l.side);
    let on_side = |what: &str| side.map(|s| vec![what.to_owned(), side_name(s).to_owned()]);
    match kind {
        LayerKind::Copper => {
            let (number, function) = board.stack_position(layer)?;
            let position = match function {
                StackFunction::Top => "Top",
                StackFunction::Inner => "Inr",
                StackFunction::Bottom => "Bot",
            };
            Some(vec![
                "Copper".to_owned(),
                format!("L{number}"),
                position.to_owned(),
            ])
        }
        LayerKind::Outline => Some(vec!["Profile".to_owned(), "NP".to_owned()]),
        LayerKind::Silkscreen => on_side("Legend"),
        LayerKind::SolderMask => on_side("Soldermask"),
        LayerKind::Paste => on_side("Paste"),
        LayerKind::Documentation => None,
    }
}

/// The role of a layer in the names of a profile (one of `NAME_ROLES`); `None` for a layer that has
/// none (documentation, a legend, a mask or a paste layer without a side).
fn layer_role(board: &Board, kind: LayerKind, layer: Id) -> Option<&'static str> {
    let side = board.layers.get(&layer).and_then(|l| l.side);
    let by_side = |top: &'static str, bottom: &'static str| match side {
        Some(Side::Top) => Some(top),
        Some(Side::Bottom) => Some(bottom),
        None => None,
    };
    match kind {
        LayerKind::Copper => match board.stack_position(layer) {
            Some((_, StackFunction::Top)) => Some("copper_top"),
            Some((_, StackFunction::Inner)) => Some("copper_inner"),
            Some((_, StackFunction::Bottom)) => Some("copper_bottom"),
            None => by_side("copper_top", "copper_bottom"),
        },
        LayerKind::SolderMask => by_side("mask_top", "mask_bottom"),
        LayerKind::Silkscreen => by_side("silk_top", "silk_bottom"),
        LayerKind::Paste => by_side("paste_top", "paste_bottom"),
        LayerKind::Outline => Some("outline"),
        LayerKind::Documentation => None,
    }
}

/// The path of the file of a layer: the template of the profile for its role, or the numbered name
/// with the extension of the profile.
fn layer_path(
    board: &Board,
    profile: &Profile,
    kind: LayerKind,
    layer: &eh3d_phoenix_board::Layer,
    id: Id,
    board_name: &str,
    index: usize,
) -> Result<String, ExportError> {
    let role = layer_role(board, kind, id);
    let template = role.map_or("", |r| profile.gerber.names.template(r));
    if template.is_empty() {
        return Ok(format!(
            "layers/{:02}_{}.{}",
            index + 1,
            slug(&layer.name),
            profile.gerber.extension
        ));
    }
    let place = board.stack_position(id).map_or(0, |(number, _)| number);
    let name = expand_name(template, board_name, place.saturating_sub(1), place);
    if !plain_file_name(&name) {
        return Err(ExportError::Profile(format!(
            "{}: the file name '{name}' of the layer {} is not usable",
            profile.name, layer.name
        )));
    }
    Ok(format!("layers/{name}"))
}

/// The polarity attribute of a kind of layer: copper, legend and paste are drawn where the material
/// is; a solder mask file draws the openings, which are where the mask is not.
fn polarity(kind: LayerKind) -> Option<&'static str> {
    match kind {
        LayerKind::Copper | LayerKind::Silkscreen | LayerKind::Paste => Some("Positive"),
        LayerKind::SolderMask => Some("Negative"),
        LayerKind::Outline | LayerKind::Documentation => None,
    }
}

/// The number of copper layers of the board.
pub(crate) fn copper_layer_count(board: &Board) -> usize {
    if board.copper_stack.is_empty() {
        board
            .layers
            .values()
            .filter(|l| l.kind == LayerKind::Copper)
            .count()
    } else {
        board.copper_stack.len()
    }
}

/// Makes every file of the set.
pub fn build(board: &Board, profile: &Profile) -> Result<FabSet, ExportError> {
    profile.validate()?;
    if let Some(why) = via_layers_unknown(board) {
        return Err(ExportError::ViaLayers(why));
    }
    let mut diagnostics = Vec::new();
    let name = if board.name.trim().is_empty() {
        "board".to_owned()
    } else {
        board.name.clone()
    };
    let format = format_with_decimals(profile.gerber.decimal_digits);
    let board_name = slug(&name);
    let names = &profile.gerber.names;
    let mut layers: Vec<(&Id, &eh3d_phoenix_board::Layer)> = board.layers.iter().collect();
    layers.sort_by(|a, b| {
        let place =
            |l: &(&Id, &eh3d_phoenix_board::Layer)| names.rank(layer_role(board, l.1.kind, *l.0));
        (place(a), rank(a.1.kind), a.1.name.as_str(), a.0).cmp(&(
            place(b),
            rank(b.1.kind),
            b.1.name.as_str(),
            b.0,
        ))
    });
    let mut files: Vec<FabFile> = Vec::new();
    let mut copper_without_function = false;
    for (index, (id, layer)) in layers.iter().enumerate() {
        let function = file_function(board, layer.kind, **id);
        if function.is_none() {
            match layer.kind {
                LayerKind::Copper => copper_without_function = true,
                LayerKind::Silkscreen => diagnostics.push(codes::diagnostic(
                    codes::SILK_SIDE_MISSING,
                    Severity::Info,
                    &layer.name,
                )),
                LayerKind::SolderMask | LayerKind::Paste => diagnostics.push(codes::diagnostic(
                    codes::SIDE_MISSING,
                    Severity::Info,
                    &layer.name,
                )),
                LayerKind::Outline | LayerKind::Documentation => {}
            }
        }
        let spec = layer_spec(profile, **id, layer.kind, function, format);
        let (output, mut found) = write_layer(board, &spec, profile.gerber.outline_width_nm)
            .map_err(|e| match e {
                LayerError::Field(f) => ExportError::Attribute(format!("{}: {f}", layer.name)),
                LayerError::PoursOverlap(why) => ExportError::ZonesOverlap {
                    layer: layer.name.clone(),
                    message: overlap_message(&why),
                },
                other => ExportError::Layer {
                    layer: layer.name.clone(),
                    message: other.to_string(),
                },
            })?;
        diagnostics.append(&mut found);
        files.push(FabFile {
            path: layer_path(board, profile, layer.kind, layer, **id, &board_name, index)?,
            bytes: output.text.into_bytes(),
            role: FileRole::Layer {
                layer: **id,
                kind: layer.kind,
                name: layer.name.clone(),
            },
        });
    }
    if copper_without_function {
        diagnostics.push(codes::diagnostic(
            codes::STACK_ORDER_MISSING,
            Severity::Info,
            "",
        ));
    }
    let d = &profile.drill;
    let drill_options = DrillOptions {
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
        board_name: name.clone(),
    };
    let plated_file = d.plated_file.replace("{board}", &board_name);
    let non_plated_file = d.non_plated_file.replace("{board}", &board_name);
    for file in [&plated_file, &non_plated_file] {
        if !plain_file_name(file) {
            return Err(ExportError::Profile(format!(
                "{}: the file name '{file}' of the drill files is not usable",
                profile.name
            )));
        }
    }
    let mut drills = write_drill_files(board, &drill_options).map_err(|e| match e {
        LayerError::Field(f) => ExportError::Attribute(format!("drill file: {f}")),
        other => ExportError::Drill(other.to_string()),
    })?;
    diagnostics.append(&mut drills.diagnostics);
    if d.mixed {
        let mixed_file = d.mixed_file.replace("{board}", &board_name);
        if !plain_file_name(&mixed_file) {
            return Err(ExportError::Profile(format!(
                "{}: the file name '{mixed_file}' of the mixed drill file is not usable",
                profile.name
            )));
        }
        if drills.plated.is_some() || drills.non_plated.is_some() {
            let merged =
                merge_plated_and_not_plated(drills.plated.as_deref(), drills.non_plated.as_deref())
                    .map_err(|e| ExportError::Drill(format!("mixed drill file: {e}")))?;
            files.push(FabFile {
                path: format!("layers/{mixed_file}"),
                bytes: merged.into_bytes(),
                role: FileRole::DrillMixed,
            });
        }
    } else {
        for (text, file_name, plated) in [
            (drills.plated, &plated_file, true),
            (drills.non_plated, &non_plated_file, false),
        ] {
            if let Some(text) = text {
                files.push(FabFile {
                    path: format!("layers/{file_name}"),
                    bytes: text.into_bytes(),
                    role: FileRole::Drill { plated },
                });
            }
        }
    }
    for span in drills.spans {
        files.push(FabFile {
            path: format!(
                "layers/{}",
                span_file_name(&plated_file, span.from, span.to, span.buried)
            ),
            bytes: span.text.into_bytes(),
            role: FileRole::DrillSpan {
                from: span.from,
                to: span.to,
                buried: span.buried,
            },
        });
    }
    let (placement, mut found) = placement_csv(board, &profile.placement);
    diagnostics.append(&mut found);
    files.push(FabFile {
        path: format!("layers/{}", profile.placement.file),
        bytes: placement.into_bytes(),
        role: FileRole::Placement,
    });
    let (bom, _) = bom_csv(board, &profile.bom);
    files.push(FabFile {
        path: format!("layers/{}", profile.bom.file),
        bytes: bom.into_bytes(),
        role: FileRole::Bom,
    });
    for (i, file) in files.iter().enumerate() {
        if files[..i].iter().any(|other| other.path == file.path) {
            return Err(ExportError::Profile(format!(
                "{}: two files are called '{}'",
                profile.name,
                file.folder_name()
            )));
        }
    }
    let writer_profile = profile.writer_id()?;
    for file in &mut files {
        let stamp: fn(&str, &str) -> String = match file.role {
            FileRole::Layer { .. } => eh3d_phoenix_model::writer_profile::stamp_gerber,
            FileRole::Drill { .. } | FileRole::DrillMixed | FileRole::DrillSpan { .. } => {
                eh3d_phoenix_model::writer_profile::stamp_excellon
            }
            // the back drill files are added after this, by `backdrill::add_to_set`
            FileRole::Placement | FileRole::Bom | FileRole::BackDrill | FileRole::Job => continue,
        };
        let text = String::from_utf8_lossy(&file.bytes).into_owned();
        file.bytes = stamp(&text, &writer_profile).into_bytes();
    }
    Ok(FabSet {
        name,
        writer_profile,
        files,
        diagnostics,
    })
}

impl FabSet {
    /// The integrity record of the files, by their names in a folder.
    pub fn integrity(&self) -> Integrity {
        Integrity::for_entries(
            self.files
                .iter()
                .map(|f| (f.folder_name(), f.bytes.as_slice())),
        )
    }

    /// The manifest: the integrity record as canonical JSON.
    pub fn manifest(&self) -> Result<Vec<u8>, ExportError> {
        eh3d_container::to_canonical_file_bytes(&self.integrity())
            .map_err(|e| ExportError::Package(e.to_string()))
    }

    /// Writes the files and the manifest to `dir`, which is created when it is missing. A file
    /// that is already there (a link included) is never replaced: the call fails before it
    /// writes anything.
    pub fn write_folder(&self, dir: &Path) -> Result<(), ExportError> {
        use std::io::Write;
        let fail = |what: &str, e: std::io::Error| ExportError::Output(format!("{what}: {e}"));
        let manifest = self.manifest()?;
        let mut entries: Vec<(&str, &[u8])> = self
            .files
            .iter()
            .map(|f| (f.folder_name(), f.bytes.as_slice()))
            .collect();
        entries.push((MANIFEST_FILE, manifest.as_slice()));
        std::fs::create_dir_all(dir).map_err(|e| fail("the output folder", e))?;
        for &(name, _) in &entries {
            if std::fs::symlink_metadata(dir.join(name)).is_ok() {
                let exists = std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    "it exists and is never replaced",
                );
                return Err(fail(name, exists));
            }
        }
        for &(name, bytes) in &entries {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(dir.join(name))
                .map_err(|e| fail(name, e))?;
            file.write_all(bytes).map_err(|e| fail(name, e))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_safe_file_names() {
        assert_eq!(slug("Top Copper"), "top_copper");
        assert_eq!(slug("  Bottom/Silk!! "), "bottom_silk");
        assert_eq!(slug("日本語"), "layer");
        assert_eq!(slug(""), "layer");
    }

    #[test]
    fn a_folder_name_drops_the_layers_folder() {
        let file = FabFile {
            path: "layers/bom.csv".to_owned(),
            bytes: b"x".to_vec(),
            role: FileRole::Bom,
        };
        assert_eq!(file.folder_name(), "bom.csv");
        assert_eq!(file.text(), "x");
    }
}
