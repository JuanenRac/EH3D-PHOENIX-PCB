// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/tests/fabrication_attributes.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! What of a KiCad board changes the fabrication files: the margins of the openings, the holes
//! and the fill of the zones, the shapes of the pads and what is not applied. The boards are
//! written by hand for these tests.

use eh3d_diagnostic::Severity;
use eh3d_phoenix_board::{Id, LayerKind, Pad, PadShape};
use eh3d_phoenix_kicad::{read_pcb, KicadSettings, ReadPcb};
use eh3d_phoenix_model::ObjectId;

fn ids() -> impl FnMut() -> Id {
    let mut n = 4000u16;
    move || {
        n += 1;
        ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
    }
}

fn read_with(body: &str, settings: &KicadSettings) -> ReadPcb {
    let text = format!(
        "(kicad_pcb (version 20221018) (generator pcbnew)\
         (layers (0 \"F.Cu\" signal) (31 \"B.Cu\" signal) (38 \"B.Mask\" user)\
         (39 \"F.Mask\" user) (35 \"F.Paste\" user) (44 \"Edge.Cuts\" user))\
         (net 1 \"A\") (net 2 \"B\") {body})"
    );
    read_pcb(text.as_bytes(), settings, &mut ids()).unwrap()
}

fn read(body: &str) -> ReadPcb {
    read_with(body, &KicadSettings::default())
}

fn warned(read: &ReadPcb, what: &str) -> bool {
    read.diagnostics
        .iter()
        .any(|d| d.severity == Severity::Warning && d.message.contains(what))
}

fn pad<'a>(read: &'a ReadPcb, number: &str) -> &'a Pad {
    read.board
        .footprints
        .values()
        .flat_map(|f| f.pads.values())
        .find(|p| p.number == number)
        .unwrap()
}

fn has_paste(read: &ReadPcb, number: &str) -> bool {
    pad(read, number)
        .layers
        .iter()
        .any(|l| read.board.layers[l].kind == LayerKind::Paste)
}

#[test]
fn the_margins_of_the_openings_come_from_the_pad_then_the_footprint_then_the_setup() {
    let read = read(
        r#"(setup (pad_to_mask_clearance 0.1) (pad_to_paste_clearance -0.02))
        (footprint "F" (layer "F.Cu") (at 0 0) (solder_paste_margin -0.05)
          (pad "1" smd rect (at 0 0) (size 1 2) (layers "F.Cu" "F.Paste" "F.Mask")
            (solder_mask_margin 0.5))
          (pad "2" smd rect (at 3 0) (size 1 2) (layers "F.Cu" "F.Paste" "F.Mask")
            (solder_paste_margin_ratio -0.1))
          (pad "3" smd rect (at 6 0) (size 1 2) (layers "F.Cu" "F.Paste" "F.Mask")
            (solder_paste_margin -0.6)))"#,
    );
    let margins = |n: &str| {
        let m = pad(&read, n).margins;
        (m.mask.map(|v| v.get()), m.paste.map(|v| v.get()))
    };
    assert_eq!(margins("1"), (Some(500_000), Some(-50_000)));
    // the length of the footprint and a tenth of each side: the longer side takes more
    assert_eq!(margins("2"), (Some(100_000), Some(-250_000)));
    assert!(has_paste(&read, "1") && has_paste(&read, "2"));
    // a margin that takes the whole pad leaves no opening
    assert!(!has_paste(&read, "3"));
}

const SQUARE: &str = "(polygon (pts (xy 0 0) (xy 20 0) (xy 20 20) (xy 0 20)))";

#[test]
fn the_holes_of_a_zone_are_cutouts_and_a_hatched_zone_is_not_filled() {
    let body = format!(
        "(zone (net 1) (layer \"F.Cu\") (connect_pads no (clearance 0.2)) {SQUARE}\
           (polygon (pts (xy 5 5) (xy 8 5) (xy 8 8))))\
         (zone (net 1) (layer \"B.Cu\") (connect_pads (clearance 0.2))\
           (fill yes (mode hatch)) {SQUARE})"
    );
    let by_default = read(&body);
    assert_eq!(by_default.board.zones.len(), 1);
    let zone = by_default.board.zones.values().next().unwrap();
    assert_eq!(zone.cutouts.len(), 1);
    assert_eq!(zone.cutouts[0].len(), 3);
    assert!(warned(&by_default, "hatched zone"));
    // the zone says in the model that it joins no pads
    let said = by_default.board.zones.keys().next().unwrap();
    assert_eq!(
        by_default.board.zone_relief(*said).connection,
        Some(eh3d_phoenix_board::ZoneConnection::None)
    );
    let settings = KicadSettings {
        hatched_zones_solid: true,
        ..KicadSettings::default()
    };
    assert_eq!(read_with(&body, &settings).board.zones.len(), 2);
}

#[test]
fn an_arc_of_a_zone_is_followed_and_zones_over_each_other_are_said() {
    let read = read(&format!(
        "(zone (net 1) (layer \"F.Cu\") (connect_pads (clearance 0.2))\
           (polygon (pts (arc (start 0 10) (mid 10 0) (end 20 10)) (xy 20 20) (xy 0 20))))\
         (zone (net 2) (layer \"F.Cu\") (connect_pads (clearance 0.2)) {SQUARE})"
    ));
    assert!(read.board.zones.values().any(|z| z.outline.len() > 10));
    assert!(warned(&read, "lying over each other"));
}

#[test]
fn pads_never_get_more_copper_than_they_have_without_saying_it() {
    let read = read(
        r#"(footprint "F" (layer "F.Cu") (at 0 0) (attr smd dnp)
          (fp_line (start 0 0) (end 1 0) (layer "F.Cu") (width 0.2))
          (pad "1" smd trapezoid (at 0 0) (size 2 1) (rect_delta 0 0.4) (layers "F.Cu"))
          (pad "2" smd custom (at 3 0) (size 1 1) (options (anchor circle)) (layers "F.Cu")
            (clearance 0.5))
          (pad "3" thru_hole circle (at 6 0) (size 2 2) (drill 1) (layers "*.Cu")
            (remove_unused_layers yes) (zone_connect 0)))
        (gr_line (start 0 0) (end 1 1) (layer "F.Cu") (width 0.2))"#,
    );
    let size = |n: &str| match pad(&read, n).shape {
        PadShape::Rect { width, height } => (width.get(), height.get()),
        PadShape::Circle { diameter } => (diameter.get(), 0),
        PadShape::Oblong { .. } => (0, 0),
    };
    // the trapezoid is kept as one: its size and how much its sides differ
    assert_eq!(size("1"), (2_000_000, 1_000_000));
    assert!(pad(&read, "1").copper.is_some());
    assert_eq!(size("2"), (1_000_000, 0));
    for what in [
        "not fitted",
        "drawing or zone of a footprint",
        "custom pad",
        "clearance of its own",
        "without rings on unused layers",
        "joins no pour",
        "drawing or text on copper",
    ] {
        assert!(warned(&read, what), "{what}: {:?}", read.diagnostics);
    }
}
