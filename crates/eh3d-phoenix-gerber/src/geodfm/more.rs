// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/geodfm/more.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The checks that are off unless the settings ask for them: the width of copper measured in the
//! geometry, the web between holes, the density of holes, pads without an opening of the mask and
//! tracks left open by an opening, hatched copper, and the policy of a via inside a pad.

use super::*;

/// The smallest ring of a region that holds a point, when the point is inside an odd number of
/// rings (that is, on copper): its index and its area.
pub(super) fn island_at(region: &Region, p: Pt) -> Option<(usize, f64)> {
    let mut inside = 0usize;
    let mut best: Option<(usize, f64)> = None;
    for (i, ring) in region.rings.iter().enumerate() {
        if ring.len() < 3 || eh3d_geometry::polygon::ring_contains(ring, p) == Containment::Outside
        {
            continue;
        }
        inside += 1;
        let area = signed_area(ring).abs();
        if best.is_none_or(|(_, a)| area < a) {
            best = Some((i, area));
        }
    }
    best.filter(|_| inside % 2 == 1)
}

fn finding(
    code: &'static str,
    severity: GeoSeverity,
    layer: &str,
    at: Pt,
    measured_nm: i64,
    limit_nm: i64,
    detail: String,
) -> GeoFinding {
    GeoFinding {
        code,
        severity,
        layer: layer.to_owned(),
        x_nm: nm(at.0),
        y_nm: nm(at.1),
        measured_nm,
        limit_nm,
        detail,
    }
}

/// A neck: copper of the layer that an opening by half the limit takes away, larger than what the
/// rounded corners of the operation leave.
pub(super) fn measured_width(ctx: &Ctx, col: &mut Collector, side: &Side, limit_nm: i64) {
    let limit = mm(limit_nm);
    // a little under half the limit, so that copper of exactly the limit is not found
    let r = limit / 2.0 - mm(ctx.s.offset_tolerance_nm + ctx.s.grid_nm);
    if r <= 0.0 {
        return;
    }
    let thin = offset(&side.copper, -r, &ctx.oo)
        .and_then(|eroded| offset(&eroded, r, &ctx.oo))
        .map_err(|e| e.to_string())
        .and_then(|opened| difference(&side.copper, &opened, &ctx.bo).map_err(|e| e.to_string()));
    match thin {
        Ok(thin) => {
            let floor = limit * limit * ctx.s.corner_area_factor_x1000 as f64 / 1000.0;
            let spots = spots_of(&thin, floor.max(area_floor(ctx.s)));
            col.spots(text::NECK, &side.name, &spots, limit_nm, |p| p.width);
        }
        Err(why) => col.skipped(&side.name, "measured width", &why),
    }
}

/// The web between neighbouring holes, and holes that overlap, over every round hole read.
pub(super) fn hole_web(ctx: &Ctx, col: &mut Collector, holes: &[Hole], limit_nm: i64) {
    let mut order: Vec<&Hole> = holes.iter().filter(|h| h.d_nm > 0).collect();
    order.sort_by(|a, b| a.at.0.total_cmp(&b.at.0).then(a.at.1.total_cmp(&b.at.1)));
    let widest = order.iter().map(|h| h.d_nm).max().unwrap_or(0);
    let reach = mm(widest + limit_nm);
    let mut tests = 0usize;
    for (i, a) in order.iter().enumerate() {
        for b in &order[i + 1..] {
            if b.at.0 - a.at.0 > reach {
                break;
            }
            if (b.at.1 - a.at.1).abs() > reach {
                continue;
            }
            tests += 1;
            if tests > ctx.s.max_pair_tests {
                col.skipped(
                    "",
                    "web between holes",
                    "too many pairs of holes close to each other",
                );
                return;
            }
            let distance = (a.at.0 - b.at.0).hypot(a.at.1 - b.at.1);
            let web = nm(distance) - (a.d_nm + b.d_nm) / 2;
            let mid = ((a.at.0 + b.at.0) / 2.0, (a.at.1 + b.at.1) / 2.0);
            if web < 0 {
                col.push(finding(
                    text::HOLE_OVERLAP,
                    GeoSeverity::Warning,
                    "",
                    mid,
                    0,
                    limit_nm,
                    String::new(),
                ));
            } else if web < limit_nm {
                col.push(finding(
                    text::HOLE_WEB,
                    GeoSeverity::Error,
                    "",
                    mid,
                    web,
                    limit_nm,
                    String::new(),
                ));
            }
        }
    }
}

/// Square cells with more holes than allowed.
pub(super) fn drill_density(col: &mut Collector, holes: &[Hole], cell_nm: i64, most: usize) {
    let mut cells: std::collections::BTreeMap<(i64, i64), usize> = Default::default();
    for h in holes {
        let key = (
            nm(h.at.0).div_euclid(cell_nm),
            nm(h.at.1).div_euclid(cell_nm),
        );
        *cells.entry(key).or_default() += 1;
    }
    for ((x, y), count) in cells {
        if count > most {
            let centre = |k: i64| mm(k.saturating_mul(cell_nm).saturating_add(cell_nm / 2));
            col.push(finding(
                text::DENSITY,
                GeoSeverity::Warning,
                "",
                (centre(x), centre(y)),
                0,
                0,
                format!("{count} > {most}"),
            ));
        }
    }
}

/// The policy of a via inside a pad: the vias of one opened pad that are many, or small beside a
/// large pad, are a thermal field and are left open; the others are to be filled and capped.
pub(super) fn via_policy(
    ctx: &Ctx,
    col: &mut Collector,
    layer: &str,
    exposed: &Region,
    holes: &[Hole],
    forbidden: bool,
) {
    let mut pads: std::collections::BTreeMap<usize, (f64, Vec<&Hole>)> = Default::default();
    for hole in holes.iter().filter(|h| h.via) {
        if let Some((index, area)) = island_at(exposed, hole.at) {
            pads.entry(index).or_insert((area, Vec::new())).1.push(hole);
        }
    }
    let s = ctx.s;
    for (area, vias) in pads.values() {
        let holes_area: f64 = vias
            .iter()
            .map(|h| std::f64::consts::PI * (mm(h.d_nm) / 2.0).powi(2))
            .sum();
        let by_count = s.thermal_min_vias > 0 && vias.len() >= s.thermal_min_vias;
        let by_area = s.thermal_area_factor > 0
            && *area >= holes_area * s.thermal_area_factor as f64
            && *area >= s.thermal_min_area_nm2 as f64 / 1.0e12;
        if by_count || by_area {
            let first = vias[0];
            col.push(finding(
                text::THERMAL_FIELD,
                GeoSeverity::Info,
                layer,
                first.at,
                0,
                0,
                format!("{} vias, {area:.3} mm2", vias.len()),
            ));
            continue;
        }
        let severity = if forbidden {
            GeoSeverity::Error
        } else {
            GeoSeverity::Warning
        };
        for via in vias {
            col.push(finding(
                text::VIA_FILL,
                severity,
                layer,
                via.at,
                via.d_nm,
                0,
                "IPC-4761 VII".to_owned(),
            ));
        }
    }
}

/// Pads and plated holes (not vias) without an opening of the mask, and tracks that an opening
/// leaves bare though they reach no pad.
pub(super) fn mask_openings(
    ctx: &Ctx,
    col: &mut Collector,
    side: &Side,
    mask: &Layer,
    holes: &[Hole],
) {
    if mask.has_clear {
        col.skipped(&side.name, "mask openings", "the layer has clear polarity");
        return;
    }
    let via_at = |p: Pt| {
        holes
            .iter()
            .any(|h| h.via && (h.at.0 - p.0).hypot(h.at.1 - p.1) <= mm(h.d_nm) / 2.0)
    };
    let mut seen: std::collections::BTreeSet<(i64, i64)> = Default::default();
    let pads = side
        .pads
        .iter()
        .copied()
        .chain(holes.iter().filter(|h| h.plated && !h.via).map(|h| h.at));
    for at in pads {
        if via_at(at) || mask.region.contains(at) != Containment::Outside {
            continue;
        }
        if seen.insert((nm(at.0), nm(at.1))) {
            col.push(finding(
                text::NO_OPENING,
                GeoSeverity::Warning,
                &side.name,
                at,
                0,
                0,
                String::new(),
            ));
        }
    }
    let exposed = side
        .prims
        .iter()
        .filter(|p| p.width_nm.is_some())
        .map(|p| grown(ctx, p, 0.0))
        .collect::<Result<Vec<_>, _>>()
        .and_then(|tracks| union_all(&tracks, &ctx.bo).map_err(|e| e.to_string()))
        .and_then(|tracks| intersection(&tracks, &mask.region, &ctx.bo).map_err(|e| e.to_string()));
    let exposed = match exposed {
        Ok(r) => r,
        Err(why) => {
            col.skipped(&side.name, "mask over tracks", &why);
            return;
        }
    };
    for spot in spots_of(&exposed, area_floor(ctx.s)) {
        // a piece that holds a flash, or lies beside one, is the track of that pad
        let near = |p: &Pt| {
            p.0 >= spot.bounds.0
                && p.0 <= spot.bounds.2
                && p.1 >= spot.bounds.1
                && p.1 <= spot.bounds.3
        };
        if !side.pads.iter().any(near) {
            col.push(finding(
                text::TRACK_EXPOSED,
                GeoSeverity::Error,
                &side.name,
                (spot.x, spot.y),
                nm(spot.width).max(0),
                0,
                String::new(),
            ));
        }
    }
}

/// A family of parallel lines of one width at a regular pitch.
struct Family {
    angle: i64,
    width_nm: i64,
    pitch_nm: i64,
    bounds: (f64, f64, f64, f64),
}

/// Lines by direction (half degrees) and width: each one its offset across and its box.
type LineGroups = std::collections::BTreeMap<(i64, i64), Vec<(i64, (f64, f64, f64, f64))>>;

/// The families of at least `least` lines: lines of one width and one direction (to half a degree)
/// whose offsets across the direction step by the same pitch (to the chord tolerance).
fn families(ctx: &Ctx, prims: &[Prim], least: usize) -> Vec<Family> {
    let mut groups = LineGroups::new();
    for prim in prims {
        let (Some(width), Grow::Stroke(path, _)) = (prim.width_nm, &prim.grow) else {
            continue;
        };
        let &[a, b] = path.as_slice() else { continue };
        let length = (b.0 - a.0).hypot(b.1 - a.1);
        if length <= 0.0 {
            continue;
        }
        let mut angle = (b.1 - a.1).atan2(b.0 - a.0).to_degrees().rem_euclid(180.0);
        if angle > 179.75 {
            angle = 0.0;
        }
        let half_degrees = (angle * 2.0).round() as i64;
        let turned = (half_degrees as f64 / 2.0).to_radians();
        let across = -a.0 * turned.sin() + a.1 * turned.cos();
        groups
            .entry((half_degrees, width))
            .or_default()
            .push((nm(across), prim.bbox));
    }
    let tolerance = ctx.s.arc_chord_nm;
    let mut out = Vec::new();
    for ((angle, width_nm), mut lines) in groups {
        lines.sort_by_key(|l| l.0);
        lines.dedup_by(|a, b| (a.0 - b.0).abs() <= tolerance);
        let mut start = 0;
        while start + 1 < lines.len() {
            let pitch = lines[start + 1].0 - lines[start].0;
            let mut end = start + 1;
            while end + 1 < lines.len()
                && (lines[end + 1].0 - lines[end].0 - pitch).abs() <= tolerance
            {
                end += 1;
            }
            if end - start + 1 >= least {
                let bounds = lines[start..=end]
                    .iter()
                    .fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, (_, l)| {
                        (b.0.min(l.0), b.1.min(l.1), b.2.max(l.2), b.3.max(l.3))
                    });
                out.push(Family {
                    angle,
                    width_nm,
                    pitch_nm: pitch,
                    bounds,
                });
                start = end;
            } else {
                start += 1;
            }
        }
    }
    out
}

/// Hatched copper (two crossing families of regular lines) whose line or whose opening is under
/// the figures of the profile.
pub(super) fn hatch(ctx: &Ctx, col: &mut Collector, side: &Side, track: i64, clearance: i64) {
    let found = families(ctx, &side.prims, ctx.s.hatch_min_lines.max(3));
    for (i, a) in found.iter().enumerate() {
        let crossed = found.iter().enumerate().any(|(j, b)| {
            i != j
                && a.angle != b.angle
                && a.bounds.0 < b.bounds.2
                && b.bounds.0 < a.bounds.2
                && a.bounds.1 < b.bounds.3
                && b.bounds.1 < a.bounds.3
        });
        if !crossed {
            continue;
        }
        let gap = a.pitch_nm - a.width_nm;
        let at = (
            (a.bounds.0 + a.bounds.2) / 2.0,
            (a.bounds.1 + a.bounds.3) / 2.0,
        );
        // an opening of zero or less is solid copper, not hatching
        for (measured, limit, what) in [(a.width_nm, track, "line"), (gap, clearance, "opening")] {
            if gap > 0 && measured < limit {
                col.push(finding(
                    text::HATCH,
                    GeoSeverity::Error,
                    &side.name,
                    at,
                    measured,
                    limit,
                    format!("{what}, pitch {:.3} mm", mm(a.pitch_nm)),
                ));
            }
        }
    }
}

/// Acid traps: two tracks (or arcs) that leave one point at an acute angle. A point under a round
/// or oblong flash is not one, because the pad fills the corner. Two pieces along the same
/// direction lie over each other and make no corner.
pub(super) fn acid_traps(ctx: &Ctx, col: &mut Collector, side: &Side) {
    let limit = ctx.s.acid_trap_min_angle_deg as f64;
    let touch = mm(ctx.s.touch_nm);
    // every end of a track, with the direction the track leaves it in
    let mut ends: Vec<(Pt, Pt)> = Vec::new();
    for prim in &side.prims {
        let (Some(_), Grow::Stroke(path, _)) = (prim.width_nm, &prim.grow) else {
            continue;
        };
        let n = path.len();
        if n < 2 {
            continue;
        }
        for (at, next) in [(path[0], path[1]), (path[n - 1], path[n - 2])] {
            let (dx, dy) = (next.0 - at.0, next.1 - at.1);
            let length = dx.hypot(dy);
            if length > touch {
                ends.push((at, (dx / length, dy / length)));
            }
        }
    }
    ends.sort_by(|a, b| a.0 .0.total_cmp(&b.0 .0).then(a.0 .1.total_cmp(&b.0 .1)));
    // the sharpest corner of each point
    let mut corners: std::collections::BTreeMap<(i64, i64), (f64, Pt)> = Default::default();
    let mut tests = 0usize;
    for (i, (at, along)) in ends.iter().enumerate() {
        for (other, away) in ends[i + 1..]
            .iter()
            .take_while(|(p, _)| p.0 - at.0 <= touch)
        {
            tests += 1;
            if tests > ctx.s.max_pair_tests {
                col.skipped(
                    &side.name,
                    "acid traps",
                    "too many ends close to each other",
                );
                return;
            }
            if (other.1 - at.1).abs() > touch {
                continue;
            }
            let cos = (along.0 * away.0 + along.1 * away.1).clamp(-1.0, 1.0);
            let angle = cos.acos().to_degrees();
            if angle <= 1.0 || angle >= limit {
                continue;
            }
            let key = (
                nm(at.0).div_euclid(ctx.s.touch_nm),
                nm(at.1).div_euclid(ctx.s.touch_nm),
            );
            let corner = corners.entry(key).or_insert((angle, *at));
            if angle < corner.0 {
                corner.0 = angle;
            }
        }
    }
    for (angle, at) in corners.into_values() {
        let under_pad = side.prims.iter().any(|p| match (p.width_nm, &p.grow) {
            (None, Grow::Disc(c, r)) => (at.0 - c.0).hypot(at.1 - c.1) <= *r,
            (None, Grow::Stroke(path, w)) => path
                .iter()
                .any(|c| (at.0 - c.0).hypot(at.1 - c.1) <= w / 2.0),
            _ => false,
        });
        if under_pad {
            continue;
        }
        col.push(finding(
            text::ACID_TRAP,
            GeoSeverity::Warning,
            &side.name,
            at,
            0,
            0,
            format!("{angle:.0} < {limit:.0} deg"),
        ));
    }
}
