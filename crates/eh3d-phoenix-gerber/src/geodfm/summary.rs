// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/geodfm/summary.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! One level for a whole report, and its places as numbered markers by face of the board, in the
//! order in which they can be visited one after another.

use super::*;

/// The face a marker belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BoardFace {
    /// The top.
    Top,
    /// The bottom.
    Bottom,
    /// An inner layer, both faces (holes) or not told.
    Other,
}

/// The level of a finding or of a whole report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GeoLevel {
    /// Nothing found.
    Ok,
    /// A note.
    Info,
    /// Worth a look, or a check that could not be made.
    Warn,
    /// The files do not pass.
    Block,
}

/// A finding that has a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    /// Its number, from 1, in the order of the visit.
    pub number: usize,
    /// The face.
    pub face: BoardFace,
    /// The level.
    pub level: GeoLevel,
    /// The index of the finding in the report.
    pub finding: usize,
}

fn level(s: GeoSeverity) -> GeoLevel {
    match s {
        GeoSeverity::Error => GeoLevel::Block,
        GeoSeverity::Warning => GeoLevel::Warn,
        GeoSeverity::Info => GeoLevel::Info,
    }
}

/// The face of the layer a file name belongs to in a set.
fn face_of(set: &ImportedSet, layer: &str) -> BoardFace {
    let role = set
        .files
        .iter()
        .find(|f| f.name == layer)
        .and_then(|f| f.identified)
        .map(|i| i.role);
    match role {
        Some(Role::CopperTop | Role::MaskTop | Role::LegendTop) => BoardFace::Top,
        Some(Role::CopperBottom | Role::MaskBottom | Role::LegendBottom) => BoardFace::Bottom,
        _ => BoardFace::Other,
    }
}

/// The level of a report: the worst of its findings.
pub fn report_level(report: &GeoReport) -> GeoLevel {
    report
        .findings
        .iter()
        .map(|f| level(f.severity))
        .max()
        .unwrap_or(GeoLevel::Ok)
}

/// The findings that have a place (not the notes about checks that could not be made), numbered:
/// the top first, then the bottom, then the rest; the worst first on each face, then by place.
pub fn markers(report: &GeoReport, set: &ImportedSet) -> Vec<Marker> {
    let mut out: Vec<Marker> = report
        .findings
        .iter()
        .enumerate()
        .filter(|(_, f)| !f.is_inconclusive())
        .map(|(i, f)| Marker {
            number: 0,
            face: face_of(set, &f.layer),
            level: level(f.severity),
            finding: i,
        })
        .collect();
    out.sort_by_key(|m| {
        let f = &report.findings[m.finding];
        (
            m.face,
            std::cmp::Reverse(m.level),
            f.y_nm,
            f.x_nm,
            m.finding,
        )
    });
    for (n, m) in out.iter_mut().enumerate() {
        m.number = n + 1;
    }
    out
}
