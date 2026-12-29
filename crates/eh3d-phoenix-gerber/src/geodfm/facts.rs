// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/geodfm/facts.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Measuring apart from judging: the figures of a set of files are measured once, without any
//! profile, and each profile then judges the same figures.

use eh3d_phoenix_rules::DfmProfile;

use super::more::island_at;
use super::*;

/// The figures measured on a set of files. `None` means that nothing to measure was found, or
/// that it was not measured.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GeoFacts {
    /// How many files were read.
    pub files: usize,
    /// How many copper layers.
    pub copper_layers: usize,
    /// The narrowest pen of a track or an arc of copper.
    pub min_track_nm: Option<i64>,
    /// The smaller side of the smallest round, rectangular or oblong flash of an outer copper
    /// layer that has no hole inside it.
    pub min_smd_pad_nm: Option<i64>,
    /// How many round holes.
    pub holes: usize,
    /// The smallest hole.
    pub min_drill_nm: Option<i64>,
    /// The largest hole.
    pub max_drill_nm: Option<i64>,
    /// The thinnest web between two holes that do not overlap.
    pub min_hole_web_nm: Option<i64>,
    /// The thinnest ring round a plated hole on the outer layers, in the worst case. Not measured
    /// over `measure_max_rings` plated holes.
    pub min_ring_nm: Option<i64>,
    /// The copper that the mask leaves open, top and bottom, in square micrometres.
    pub exposed_um2: [Option<i64>; 2],
    /// Flashes whose `.AperFunction` says they are fiducials.
    pub fiducials: usize,
    /// What could not be measured, in English.
    pub skipped: Vec<String>,
}

/// One figure of a profile against the measured one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judgement {
    /// The key of the figure in the profile.
    pub rule: &'static str,
    /// What was measured; `None` when it was not.
    pub measured: Option<i64>,
    /// The figure of the profile.
    pub limit: i64,
    /// True when the measured figure is within it; `None` when it was not measured.
    pub ok: Option<bool>,
}

/// Measure the figures of a set of files.
pub fn measure_set(set: &ImportedSet, s: &GeoSettings) -> GeoFacts {
    let ctx = context(s);
    let mut col = Collector {
        s,
        findings: Vec::new(),
        dropped: Vec::new(),
    };
    let loaded = load(&ctx, &mut col, set);
    let mut f = GeoFacts {
        files: loaded.files,
        copper_layers: loaded.coppers.len(),
        holes: loaded.holes.len(),
        ..GeoFacts::default()
    };
    for side in &loaded.coppers {
        let narrowest = side.prims.iter().filter_map(|p| p.width_nm).min();
        f.min_track_nm = [f.min_track_nm, narrowest].into_iter().flatten().min();
        f.fiducials += side.fiducials;
    }
    let drills = loaded.holes.iter().map(|h| h.d_nm).filter(|d| *d > 0);
    f.min_drill_nm = drills.clone().min();
    f.max_drill_nm = drills.max();
    f.min_hole_web_nm = thinnest_web(&ctx, &mut col, &loaded.holes);
    let plated: Vec<&Hole> = loaded
        .holes
        .iter()
        .filter(|h| h.plated && h.d_nm > 0)
        .collect();
    let too_many = plated.len() > s.measure_max_rings;
    if too_many {
        f.skipped.push(format!(
            "annular ring: {} plated holes, the limit is {}",
            plated.len(),
            s.measure_max_rings
        ));
    }
    for (n, index) in [loaded.top, loaded.bottom].into_iter().enumerate() {
        let Some(index) = index else { continue };
        let side = &loaded.coppers[index];
        let small = side
            .smd
            .iter()
            .filter(|(at, _)| {
                !loaded
                    .holes
                    .iter()
                    .any(|h| (h.at.0 - at.0).hypot(h.at.1 - at.1) <= mm(h.d_nm) / 2.0)
            })
            .map(|(_, size)| *size)
            .min();
        f.min_smd_pad_nm = [f.min_smd_pad_nm, small].into_iter().flatten().min();
        if !too_many {
            for hole in &plated {
                if island_at(&side.copper, hole.at).is_none() {
                    continue;
                }
                let reach = mm(hole.d_nm) / 2.0 + mm(s.measure_ring_reach_nm);
                let ring = worst_ring(&ctx, side, hole, reach).max(0);
                f.min_ring_nm = Some(f.min_ring_nm.map_or(ring, |r| r.min(ring)));
            }
        }
        if let Some(mask) = &loaded.masks[n] {
            match intersection(&side.copper, &mask.region, &ctx.bo) {
                Ok(open) => f.exposed_um2[n] = Some((open.area() * 1.0e6).round() as i64),
                Err(e) => f.skipped.push(format!("exposed copper: {e}")),
            }
        }
    }
    f.skipped.extend(
        col.findings
            .iter()
            .filter(|x| x.code == text::SKIPPED)
            .map(|x| x.detail.clone()),
    );
    f
}

fn thinnest_web(ctx: &Ctx, col: &mut Collector, holes: &[Hole]) -> Option<i64> {
    let mut order: Vec<&Hole> = holes.iter().filter(|h| h.d_nm > 0).collect();
    order.sort_by(|a, b| a.at.0.total_cmp(&b.at.0));
    let widest = order.iter().map(|h| h.d_nm).max().unwrap_or(0);
    let mut best: Option<i64> = None;
    let mut tests = 0usize;
    for (i, a) in order.iter().enumerate() {
        for b in &order[i + 1..] {
            // nothing farther along X can give a thinner web than the best one
            if best.is_some_and(|w| nm(b.at.0 - a.at.0) - widest >= w) {
                break;
            }
            tests += 1;
            if tests > ctx.s.max_pair_tests {
                col.skipped("", "web between holes", "too many pairs of holes");
                return None;
            }
            let web = nm((a.at.0 - b.at.0).hypot(a.at.1 - b.at.1)) - (a.d_nm + b.d_nm) / 2;
            if web >= 0 && best.is_none_or(|w| web < w) {
                best = Some(web);
            }
        }
    }
    best
}

/// Judge measured figures against a profile. A figure of the profile that is zero asks nothing
/// and is left out.
pub fn judge(f: &GeoFacts, profile: &DfmProfile) -> Vec<Judgement> {
    let mut out = Vec::new();
    let mut add = |rule, measured: Option<i64>, limit: i64, at_least: bool| {
        if limit > 0 {
            out.push(Judgement {
                rule,
                measured,
                limit,
                ok: measured.map(|m| if at_least { m >= limit } else { m <= limit }),
            });
        }
    };
    let r = &profile.rules;
    add(
        "min_track_width_nm",
        f.min_track_nm,
        r.min_track_width.into(),
        true,
    );
    add("min_drill_nm", f.min_drill_nm, r.min_drill.into(), true);
    add(
        "min_drill_spacing_nm",
        f.min_hole_web_nm,
        r.min_drill_spacing.into(),
        true,
    );
    add(
        "min_annular_ring_nm",
        f.min_ring_nm,
        r.min_annular_ring.into(),
        true,
    );
    add(
        "min_smd_pad_nm",
        f.min_smd_pad_nm,
        profile.min_smd_pad_nm,
        true,
    );
    add("max_drill_nm", f.max_drill_nm, profile.max_drill_nm, false);
    add(
        "max_holes",
        Some(f.holes as i64),
        profile.max_holes as i64,
        false,
    );
    add(
        "max_copper_layers",
        Some(f.copper_layers as i64),
        i64::from(profile.max_copper_layers),
        false,
    );
    out
}
