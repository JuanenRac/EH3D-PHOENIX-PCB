// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/src/export/isolation.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The keep-away of a pour: the set of negative polarity that takes the copper of other nets, with
//! a gap of the clearance of the pour around it, out of the pour that is drawn before it.
//!
//! A pour is written as its outline and cutouts. A program that reads the file as filled copper
//! would cover the pads, tracks and vias of other nets that lie in it, so after each pour comes a
//! set of negative polarity (`polarity="NEGATIVE"`, which the schema of revision C defines for a
//! set) with one feature for every object of another net that takes copper from it, as large as the
//! object grown by the clearance on every side: the tracks as lines of their width plus twice the
//! clearance, the vias and pads as shapes grown by the same, and the holes that are not plated as
//! circles as wide as the hole plus twice the clearance, whatever the net. The Gerber files draw
//! the same keep-aways with clear polarity. The copper of the board is written after the pours, so
//! it stays.

use eh3d_phoenix_board::zone_order::keep_away_reaches;

use super::*;

/// How many chords an arc is cut into when it is judged against a pour.
const ARC_CHORDS: usize = 24;

/// The points of an arc cut into chords, and how far the arc can be from its chords, in
/// nanometres; `None` for an arc that has no shape.
fn arc_points(start: Point, end: Point, sweep_udeg: i64) -> Option<(Vec<Point>, i64)> {
    let (cx, cy) = arc_centre(start, end, sweep_udeg)?;
    let (sx, sy) = (start.x_nm.get() as f64 - cx, start.y_nm.get() as f64 - cy);
    let radius = sx.hypot(sy);
    let first = sy.atan2(sx);
    let sweep = sweep_udeg as f64 / 1_000_000.0 * PI / 180.0;
    let mut points = Vec::with_capacity(ARC_CHORDS + 1);
    points.push(start);
    for k in 1..ARC_CHORDS {
        let angle = first + sweep * k as f64 / ARC_CHORDS as f64;
        let x = (cx + radius * angle.cos()).round() as i64;
        let y = (cy + radius * angle.sin()).round() as i64;
        points.push(Point::from_nm(x, y).ok()?);
    }
    points.push(end);
    let half_step = sweep.abs() / ARC_CHORDS as f64 / 2.0;
    let doubt = radius * (1.0 - half_step.cos());
    Some((points, doubt.ceil() as i64 + 1))
}

/// Whether a track with a keep-away of `radius` takes copper from the pour. An arc is judged as its
/// chords, with the room that they can be off the arc; an arc that cannot be cut counts as taking.
fn track_reaches(zone: &Zone, track: &Track, radius: i64) -> bool {
    track.path.iter().any(|piece| match *piece {
        Segment::Line { start, end } => keep_away_reaches(&zone.outline, start, end, radius),
        Segment::Arc { start, end, sweep } => match arc_points(start, end, sweep.get()) {
            Some((points, doubt)) => points.windows(2).any(|w| {
                keep_away_reaches(&zone.outline, w[0], w[1], radius.saturating_add(doubt))
            }),
            None => true,
        },
    })
}

/// The width of the room that the hole of a pad that is not plated takes: its drill, or, for an
/// oblong pad, the length of the slot that may be milled for it (as the Gerber files take it).
fn hole_width(shape: PadShape, drill: i64) -> i64 {
    let PadShape::Oblong { width, height } = shape else {
        return drill;
    };
    let (long, short) = (width.get().max(height.get()), width.get().min(height.get()));
    if short <= 0 {
        return drill;
    }
    let slot = i128::from(long) * i128::from(drill) / i128::from(short);
    i64::try_from(slot).unwrap_or(i64::MAX).max(drill)
}

/// A circle of `diameter` about `at`, as a feature.
fn circle_feature(at: Point, diameter: i64) -> Element {
    el("Features")
        .push(point_attrs("Location", at))
        .push(el("Circle").with("diameter", mm(diameter)))
}

/// The keep-away of a pad: its shape grown by `grow` in each dimension, turned like the pad, and
/// how far it reaches from its centre. `mirrored` for a component on the bottom: it only shows on a
/// pad with its own outline, the plain shapes are the same in a mirror.
fn pad_keep_away(
    at: Point,
    pad: &Pad,
    angle_udeg: i64,
    mirrored: bool,
    grow: i64,
) -> (Element, i64) {
    let mut mirror = false;
    let (shape, reach) = match Shape::of(pad) {
        Shape::Circle(d) => {
            let d = d.saturating_add(grow);
            (el("Circle").with("diameter", mm(d)), d / 2 + d % 2)
        }
        Shape::Rect(w, h) => {
            let (w, h) = (w.saturating_add(grow), h.saturating_add(grow));
            (
                el("RectCenter").with("width", mm(w)).with("height", mm(h)),
                ((w as f64).hypot(h as f64) / 2.0).ceil() as i64,
            )
        }
        Shape::Oval(w, h) => {
            let (w, h) = (w.saturating_add(grow), h.saturating_add(grow));
            (
                el("Oval").with("width", mm(w)).with("height", mm(h)),
                w.max(h) / 2 + w.max(h) % 2,
            )
        }
        Shape::RoundRect(w, h, r) => {
            let (w, h) = (w.saturating_add(grow), h.saturating_add(grow));
            (
                el("RectRound")
                    .with("width", mm(w))
                    .with("height", mm(h))
                    .with("radius", mm(r.saturating_add(grow / 2)))
                    .with("upperRight", "true")
                    .with("upperLeft", "true")
                    .with("lowerRight", "true")
                    .with("lowerLeft", "true"),
                ((w as f64).hypot(h as f64) / 2.0).ceil() as i64,
            )
        }
        Shape::Contour(_) => {
            mirror = mirrored;
            // the outline of the pad in its own frame, every side moved out by half of `grow`
            let origin = Point {
                x_nm: eh3d_phoenix_model::Nm::ZERO,
                y_nm: eh3d_phoenix_model::Nm::ZERO,
            };
            let corners = pad.copper_on_board(origin, 0, false, grow / 2);
            let reach = corners
                .iter()
                .map(|p| (p.x_nm.get() as f64).hypot(p.y_nm.get() as f64).ceil() as i64)
                .max()
                .unwrap_or(0);
            (
                el("Contour").push(polygon_steps(el("Polygon"), &corners)),
                reach,
            )
        }
    };
    let turn = angle_udeg.rem_euclid(360_000_000);
    let mut features = el("Features");
    if turn != 0 || mirror {
        let mut xform = el("Xform");
        if turn != 0 {
            xform = xform.with("rotation", degrees(turn));
        }
        if mirror {
            xform = xform.with("mirror", "true");
        }
        features = features.push(xform);
    }
    (
        features.push(point_attrs("Location", at)).push(shape),
        reach,
    )
}

/// The set of negative polarity that keeps the copper of other nets out of `zone` on the layer
/// `layer`, and how many objects it holds; `None` when no object takes copper from the pour.
/// Tracks are left out when the file does not hold them (`with_tracks` false).
pub(super) fn isolation_set(
    board: &Board,
    zone: &Zone,
    layer: Id,
    with_tracks: bool,
    via_layers: &dyn Fn(&Via) -> Vec<Id>,
) -> Option<(Element, usize)> {
    if zone.outline.len() < 3 {
        return None;
    }
    // a clearance of zero (or a negative one) still keeps the pour off the copper of other nets:
    // the hole is the size of the object
    let grow = zone.clearance.get().max(0).saturating_mul(2);
    let mut set = el("Set").with("polarity", "NEGATIVE");
    let mut count = 0_usize;
    if with_tracks {
        for track in board
            .tracks
            .values()
            .filter(|t| t.layer == layer && t.net != zone.net && !t.path.is_empty())
        {
            let width = track.width.get().saturating_add(grow);
            if track_reaches(zone, track, width / 2 + width % 2) {
                set = set.push(el("Features").push(path_polyline(&track.path, width)));
                count += 1;
            }
        }
    }
    for via in board
        .vias
        .values()
        .filter(|v| v.net != zone.net && via_layers(v).contains(&layer))
    {
        let d = via.diameter.get().saturating_add(grow);
        if keep_away_reaches(&zone.outline, via.at, via.at, d / 2 + d % 2) {
            set = set.push(circle_feature(via.at, d));
            count += 1;
        }
    }
    for (component_id, component) in &board.components {
        let Some(footprint) = board.footprints.get(&component.footprint) else {
            continue;
        };
        for (pad_id, pad) in &footprint.pads {
            let pad_ref = PadRef {
                component: *component_id,
                pad: *pad_id,
            };
            // a hole that is not plated goes through every layer and no copper may reach its wall
            let hole = pad.drill.filter(|_| pad.is_npth());
            if hole.is_none()
                && (!pad.layers.contains(&layer) || board.net_of(pad_ref) == Some(zone.net))
            {
                continue;
            }
            let Some(at) = pad_position(board, pad_ref) else {
                continue;
            };
            let (feature, reach) = match hole {
                Some(drill) => {
                    let width = pad.slot.map_or_else(
                        || hole_width(pad.envelope(), drill.get()),
                        |s| s.length.get(),
                    );
                    let d = width.saturating_add(grow);
                    (circle_feature(at, d), d / 2 + d % 2)
                }
                None => pad_keep_away(
                    at,
                    pad,
                    component.pad_angle_udeg(pad.rotation),
                    component.side == Side::Bottom,
                    grow,
                ),
            };
            if keep_away_reaches(&zone.outline, at, at, reach) {
                set = set.push(feature);
                count += 1;
            }
        }
    }
    (count > 0).then_some((set, count))
}
