// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/eagle_cam_run.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! `phoenix eagle-convert cam-run`: runs an output job of EAGLE (`.cam`) on a board and writes the
//! files of its sections into a new folder. A section that names several layers is one Gerber
//! file with the union of them (`eh3d_phoenix_export::camjob`), as the job asks, and not one file
//! for each layer as the export of a profile writes. This module turns the sections into the files
//! to write: which layer of the board each number of EAGLE stands for, and the name of each file.
//!
//! What a job asks that is not done (the mirror, the scale, the offsets, the aperture wheel...) is
//! named in a finding, as `cam-to-profile` names it; the files are written as the profile of the
//! job says (the digits and the extension) with the layers of each section.

use eh3d_phoenix_board::{Board, Id, LayerKind, Side};
use eh3d_phoenix_eagle_deep::cam::{layer_role, CamSection};
use eh3d_phoenix_eagle_deep::codes::{CAM_DEVICE_UNSUPPORTED, CAM_INVALID, CAM_LAYER_NOT_EXPORTED};
use eh3d_phoenix_eagle_deep::{Finding, LayerMap, LayerRole, Severity};
use eh3d_phoenix_export::camjob::{copper_in_order, JobContent, JobFile};

/// What a layer number of EAGLE stands for in the board.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Standing {
    /// This layer of the board.
    Layer(Id),
    /// Part of what the copper layers hold (the pads and the vias): nothing to add.
    InCopper,
    /// Nothing in the board model.
    Nothing(&'static str),
}

fn first_of(board: &Board, kind: LayerKind, side: Option<Side>) -> Option<Id> {
    board
        .layers
        .iter()
        .find(|(_, l)| l.kind == kind && l.side == side)
        .map(|(id, _)| *id)
}

fn standing(board: &Board, role: LayerRole, number: u32) -> Standing {
    let by_side = |kind: LayerKind, side: Side, what: &'static str| {
        first_of(board, kind, Some(side)).map_or(Standing::Nothing(what), Standing::Layer)
    };
    match role {
        LayerRole::Copper => {
            let order = copper_in_order(board);
            let at = match number {
                1 => Some(0),
                16 if order.len() >= 2 => Some(order.len() - 1),
                n if (2..=15).contains(&n) && (n as usize) < order.len() => Some(n as usize - 1),
                _ => None,
            };
            at.and_then(|i| order.get(i).copied()).map_or(
                Standing::Nothing("the board has no such copper layer"),
                Standing::Layer,
            )
        }
        LayerRole::Pads | LayerRole::Vias => Standing::InCopper,
        LayerRole::Outline => first_of(board, LayerKind::Outline, None)
            .or_else(|| {
                board
                    .layers
                    .iter()
                    .find(|(_, l)| l.kind == LayerKind::Outline)
                    .map(|(id, _)| *id)
            })
            .map_or(Standing::Nothing("the board has no outline layer"), |id| {
                Standing::Layer(id)
            }),
        LayerRole::SilkTop => by_side(LayerKind::Silkscreen, Side::Top, "no top silkscreen"),
        LayerRole::SilkBottom => {
            by_side(LayerKind::Silkscreen, Side::Bottom, "no bottom silkscreen")
        }
        LayerRole::MaskTop => by_side(LayerKind::SolderMask, Side::Top, "no top solder mask"),
        LayerRole::MaskBottom => {
            by_side(LayerKind::SolderMask, Side::Bottom, "no bottom solder mask")
        }
        LayerRole::PasteTop => by_side(LayerKind::Paste, Side::Top, "no top paste"),
        LayerRole::PasteBottom => by_side(LayerKind::Paste, Side::Bottom, "no bottom paste"),
        _ => Standing::Nothing("the board model has no such layer"),
    }
}

/// The name of a file from the pattern of a section: `%N` is the name of the board file without its
/// extension. A pattern with any other `%` is not understood.
fn file_name(pattern: &str, stem: &str) -> Result<String, String> {
    let name = pattern.trim().replace("%N", stem);
    if name.is_empty() {
        return Err("the section has no file name".to_owned());
    }
    if name.contains('%') {
        return Err(format!("the file name {pattern} has a % that is not known"));
    }
    Ok(name)
}

/// The files of a job, with what was found while planning them.
pub(crate) struct Plan {
    /// The section of each file and the file.
    pub files: Vec<(String, JobFile)>,
    /// What could not be done, or was done differently.
    pub findings: Vec<Finding>,
}

/// Plans the files of the sections on a board. `stem` is the name of the board file without its
/// extension.
pub(crate) fn plan(board: &Board, sections: &[CamSection], map: &LayerMap, stem: &str) -> Plan {
    let mut files: Vec<(String, JobFile)> = Vec::new();
    let mut findings = Vec::new();
    for section in sections {
        let device = section.device.to_ascii_uppercase();
        let name = match file_name(&section.output, stem) {
            Ok(name) => name,
            Err(why) => {
                findings.push(Finding::new(
                    CAM_INVALID,
                    Severity::Error,
                    Some(&section.name),
                    why,
                ));
                continue;
            }
        };
        if files
            .iter()
            .any(|(_, f)| f.name.eq_ignore_ascii_case(&name))
        {
            findings.push(Finding::new(
                CAM_INVALID,
                Severity::Error,
                Some(&section.name),
                format!("the file {name} is named by two sections"),
            ));
            continue;
        }
        if device.starts_with("GERBER_RS274X") {
            let mut ids: Vec<Id> = Vec::new();
            let mut lost: Vec<String> = Vec::new();
            for number in &section.layers {
                let role = layer_role(map, u16::try_from(*number).unwrap_or(u16::MAX));
                match standing(board, role, *number) {
                    Standing::Layer(id) => {
                        if !ids.contains(&id) {
                            ids.push(id);
                        }
                    }
                    Standing::InCopper => {}
                    Standing::Nothing(why) => lost.push(format!("{number} ({why})")),
                }
            }
            if !lost.is_empty() {
                findings.push(Finding::new(
                    CAM_LAYER_NOT_EXPORTED,
                    Severity::Warning,
                    Some(&section.name),
                    format!("layers {}", lost.join(", ")),
                ));
            }
            if ids.is_empty() {
                findings.push(Finding::new(
                    CAM_LAYER_NOT_EXPORTED,
                    Severity::Warning,
                    Some(&section.name),
                    "no layer of the board is left for this file; it is not written",
                ));
                continue;
            }
            files.push((
                section.name.clone(),
                JobFile {
                    name,
                    content: JobContent::Layers(ids),
                },
            ));
        } else if device.starts_with("EXCELLON") {
            let layer_role_of = |n: &u32| layer_role(map, u16::try_from(*n).unwrap_or(u16::MAX));
            let plated = section
                .layers
                .iter()
                .any(|n| layer_role_of(n) == LayerRole::Drill);
            let non_plated = section
                .layers
                .iter()
                .any(|n| layer_role_of(n) == LayerRole::Hole);
            if !plated && !non_plated {
                findings.push(Finding::new(
                    CAM_LAYER_NOT_EXPORTED,
                    Severity::Warning,
                    Some(&section.name),
                    "the drill section names neither the drills (44) nor the holes (45); it is not written",
                ));
                continue;
            }
            files.push((
                section.name.clone(),
                JobFile {
                    name,
                    content: JobContent::Drill { plated, non_plated },
                },
            ));
        } else {
            findings.push(Finding::new(
                CAM_DEVICE_UNSUPPORTED,
                Severity::Warning,
                Some(&section.name),
                format!(
                    "{} is neither a Gerber nor an Excellon device; it is not written",
                    section.device
                ),
            ));
        }
    }
    Plan { files, findings }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eh3d_phoenix_board::{Layer, LayerKind};
    use eh3d_phoenix_model::ObjectId;

    fn id(n: u16) -> Id {
        ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
    }

    fn board() -> Board {
        let mut b = Board::default();
        for (n, name, kind, side) in [
            (1, "Top", LayerKind::Copper, None),
            (2, "Bottom", LayerKind::Copper, None),
            (3, "tPlace", LayerKind::Silkscreen, Some(Side::Top)),
            (4, "tStop", LayerKind::SolderMask, Some(Side::Top)),
            (6, "Dimension", LayerKind::Outline, None),
        ] {
            b.layers.insert(
                id(n),
                Layer {
                    name: name.into(),
                    kind,
                    side,
                },
            );
        }
        b.copper_stack = vec![id(1), id(2)];
        b
    }

    fn section(name: &str, device: &str, output: &str, layers: &[u32]) -> CamSection {
        CamSection {
            name: name.into(),
            device: device.into(),
            output: output.into(),
            layers: layers.to_vec(),
            ..CamSection::default()
        }
    }

    #[test]
    fn the_layer_numbers_become_the_layers_of_the_board_and_the_pads_and_vias_add_nothing() {
        let b = board();
        let map = LayerMap::default();
        let sections = [
            section("Top", "GERBER_RS274X", "%N.cmp", &[1, 17, 18, 21]),
            section("Bottom", "GERBER_RS274X", "%N.sol", &[16, 17, 18]),
            section("Outline", "GERBER_RS274X", "%N.gko", &[20]),
        ];
        let done = plan(&b, &sections, &map, "demo");
        let names: Vec<&str> = done.files.iter().map(|(_, f)| f.name.as_str()).collect();
        assert_eq!(names, ["demo.cmp", "demo.sol", "demo.gko"]);
        assert_eq!(
            done.files[0].1.content,
            JobContent::Layers(vec![id(1), id(3)])
        );
        assert_eq!(done.files[1].1.content, JobContent::Layers(vec![id(2)]));
        assert_eq!(done.files[2].1.content, JobContent::Layers(vec![id(6)]));
        assert!(done.findings.is_empty(), "{:?}", done.findings);
    }

    #[test]
    fn what_the_board_does_not_have_and_what_cannot_be_written_is_named_and_left_out() {
        let b = board();
        let map = LayerMap::default();
        let sections = [
            // the bottom silkscreen and the names of the parts are not in the board
            section("Silk", "GERBER_RS274X", "%N.plc", &[21, 22, 25]),
            // nothing left
            section("Names", "GERBER_RS274X", "%N.nam", &[26]),
            section("Odd", "HPGL", "%N.plt", &[1]),
            section("Twice", "GERBER_RS274X", "%N.PLC", &[21]),
            section("Pattern", "GERBER_RS274X", "%X.gbr", &[1]),
            section("Drills", "EXCELLON_24", "%N.drd", &[44, 45]),
            section("Plated", "EXCELLON_24", "%N.pth", &[44]),
            section("None", "EXCELLON_24", "%N.nul", &[1]),
        ];
        let done = plan(&b, &sections, &map, "demo");
        let kept: Vec<(&str, &str)> = done
            .files
            .iter()
            .map(|(s, f)| (s.as_str(), f.name.as_str()))
            .collect();
        assert_eq!(
            kept,
            [
                ("Silk", "demo.plc"),
                ("Drills", "demo.drd"),
                ("Plated", "demo.pth")
            ]
        );
        assert_eq!(done.files[0].1.content, JobContent::Layers(vec![id(3)]));
        assert_eq!(
            done.files[1].1.content,
            JobContent::Drill {
                plated: true,
                non_plated: true
            }
        );
        let about = |name: &str| {
            done.findings
                .iter()
                .filter(|f| f.subject.as_deref() == Some(name))
                .count()
        };
        assert_eq!(about("Silk"), 1);
        assert_eq!(about("Names"), 2);
        assert_eq!(about("Odd"), 1);
        assert_eq!(about("Twice"), 1);
        assert_eq!(about("Pattern"), 1);
        assert_eq!(about("None"), 1);
        assert!(done
            .findings
            .iter()
            .any(|f| f.subject.as_deref() == Some("Twice") && f.severity == Severity::Error));
    }

    #[test]
    fn inner_layers_follow_the_stack_up_and_a_single_layer_board_has_no_bottom() {
        let mut b = board();
        b.layers.insert(
            id(8),
            Layer {
                name: "Inner".into(),
                kind: LayerKind::Copper,
                side: None,
            },
        );
        b.copper_stack = vec![id(1), id(8), id(2)];
        let map = LayerMap::default();
        let s = [section("In", "GERBER_RS274X", "%N.in", &[2, 15, 16])];
        let done = plan(&b, &s, &map, "x");
        assert_eq!(
            done.files[0].1.content,
            JobContent::Layers(vec![id(8), id(2)])
        );
        // layer 15 has no copper layer behind it
        assert_eq!(done.findings.len(), 1);
        b.copper_stack = vec![id(1)];
        let s = [section("Bot", "GERBER_RS274X", "%N.b", &[16])];
        assert!(plan(&b, &s, &map, "x").files.is_empty());
    }
}
