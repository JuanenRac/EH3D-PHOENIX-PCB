// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_board_model_tests.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the reading of a `PCBNEW-BOARD` file into the model, on a board written by hand.

use eh3d_phoenix_board::{PadShape, Segment, Side};

use crate::legacy_board_model::{read_legacy_board, LegacyBoardRead};
use crate::sequential_ids;
use crate::settings::KicadSettings;

/// A board of 4 layers in millimetres: a resistor on top and one on the bottom, two joined track
/// pieces, a through via, a blind via, a zone with an opening, an outline of lines with one
/// rounded corner and a circle inside it.
const BRD: &str = r#"PCBNEW-BOARD Version 1 date Mon 01 Jan 2000
$GENERAL
encoding utf-8
Units mm
LayerCount 4
$EndGENERAL
$SETUP
ViaDrill 0.4
Pad2MaskClearance 0.05
$EndSETUP
$EQUIPOT
Na 0 ""
St ~
$EndEQUIPOT
$EQUIPOT
Na 1 "GND"
$EndEQUIPOT
$EQUIPOT
Na 2 "SIG"
$EndEQUIPOT
$MODULE R_0603
Po 20 10 900 15 00000000 00000000 ~~
Li R_0603
T0 0 -1.4 1 1 900 0.15 N V 21 N "R1"
T1 0 1.4 1 1 900 0.15 N V 21 N "10k"
DS -0.8 -0.4 0.8 -0.4 0.1 21
$PAD
Sh "1" R 0.8 0.9 0 0 900
Dr 0 0 0
At SMD N 00888000
Ne 2 "SIG"
Po -0.8 0
$EndPAD
$PAD
Sh "2" C 1.6 1.6 0 0 900
Dr 0.8 0 0
At STD N 00E0FFFF
Ne 1 "GND"
Po 0.8 0.5
$EndPAD
$EndMODULE R_0603
$MODULE R_0603
Po 30 10 0 0 00000000 00000000 ~~
Li R_0603B
T0 0 -1.4 1 1 0 0.15 M V 20 N "R2"
T1 0 1.4 1 1 0 0.15 M V 20 N "4k7"
$PAD
Sh "1" O 0.8 1.2 0 0 0
Dr 0.4 0 0 O 0.4 0.8
At STD N 00E0FFFF
Ne 2 "SIG"
Po -0.8 0.25
$EndPAD
$EndMODULE R_0603
$DRAWSEGMENT
Po 0 0 0 48 0 0.1
De 28 0 900 0 0
$EndDRAWSEGMENT
$DRAWSEGMENT
Po 2 48 2 48 0 0.1
De 28 0 900 0 0
$EndDRAWSEGMENT
$DRAWSEGMENT
Po 0 50 2 50 30 0.1
De 28 0 900 0 0
$EndDRAWSEGMENT
$DRAWSEGMENT
Po 0 50 30 0 30 0.1
De 28 0 900 0 0
$EndDRAWSEGMENT
$DRAWSEGMENT
Po 0 0 30 0 0 0.1
De 28 0 900 0 0
$EndDRAWSEGMENT
$DRAWSEGMENT
Po 3 10 20 12 20 0.1
De 28 0 900 0 0
$EndDRAWSEGMENT
$TRACK
Po 0 20 10 25 10 0.25 -1
De 15 0 2 0 0
Po 0 25 10 25 15 0.25 -1
De 15 0 2 0 0
Po 3 25 15 25 15 0.8 -1
De 15 1 2 0 0
Po 2 22 12 22 12 0.6 0.3
De 47 1 1 0 0
$EndTRACK
$CZONE_OUTLINE
ZInfo 0 1 "GND"
ZLayer 0
ZAux 4 E
ZClearance 0.3 X
ZPriority 2
ZCorner 1 1 0
ZCorner 40 1 0
ZCorner 40 25 0
ZCorner 1 25 1
ZCorner 5 5 0
ZCorner 8 5 0
ZCorner 8 8 1
$endCZONE_OUTLINE
$EndBOARD
"#;

fn read(text: &str) -> LegacyBoardRead {
    let mut ids = sequential_ids().unwrap();
    read_legacy_board(text.as_bytes(), &KicadSettings::default(), &mut ids).unwrap()
}

fn dropped(read: &LegacyBoardRead, name: &str) -> Option<usize> {
    read.quality
        .dropped
        .iter()
        .find(|i| i.category == name)
        .map(|i| i.count)
}

#[test]
fn the_parts_of_a_board_are_read_into_the_model() {
    let r = read(BRD);
    let b = &r.board;
    assert_eq!(r.unit, "mm");
    assert_eq!(b.copper_stack.len(), 4);
    let names: Vec<&str> = b
        .copper_stack
        .iter()
        .map(|id| b.layers[id].name.as_str())
        .collect();
    assert_eq!(names, vec!["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"]);
    assert_eq!(b.nets.len(), 2);
    assert_eq!(b.components.len(), 2);
    assert_eq!(b.footprints.len(), 2);
    assert_eq!(b.pad_nets.len(), 3);
    assert_eq!(b.tracks.len(), 1);
    assert_eq!(b.tracks.values().next().unwrap().path.len(), 2);
    assert_eq!(b.vias.len(), 2);
    assert_eq!(b.zones.len(), 1);
    let zone = b.zones.values().next().unwrap();
    assert_eq!((zone.outline.len(), zone.cutouts.len()), (4, 1));
    assert_eq!(zone.clearance.get(), 300_000);
    assert_eq!(b.zone_priority(*b.zones.keys().next().unwrap()), 2);
    assert_eq!(
        dropped(&r, "footprint graphics, texts and 3D models"),
        Some(1)
    );
    assert!(r.is_partial());
}

#[test]
fn the_places_follow_the_turn_and_the_side() {
    let r = read(BRD);
    let b = &r.board;
    let part = |name: &str| b.components.values().find(|c| c.refdes == name).unwrap();
    let one = part("R1");
    assert_eq!(
        (one.at.x_nm.get(), one.at.y_nm.get()),
        (20_000_000, -10_000_000)
    );
    assert_eq!((one.rotation.get(), one.side), (90_000_000, Side::Top));
    assert_eq!(one.value, "10k");
    let pads = &b.footprints[&one.footprint].pads;
    let first = pads.values().find(|p| p.number == "1").unwrap();
    assert_eq!(first.rotation.get(), 0);
    assert_eq!((first.at.x_nm.get(), first.drill), (-800_000, None));
    let second = pads.values().find(|p| p.number == "2").unwrap();
    assert_eq!(second.at.y_nm.get(), -500_000);
    assert_eq!(second.drill.map(|d| d.get()), Some(800_000));
    assert_eq!(second.margins.mask.map(|m| m.get()), Some(50_000));
    let two = part("R2");
    assert_eq!(two.side, Side::Bottom);
    let pad = b.footprints[&two.footprint].pads.values().next().unwrap();
    // mirrored back into the footprint as the library holds it
    assert_eq!((pad.at.x_nm.get(), pad.at.y_nm.get()), (800_000, -250_000));
    assert!(matches!(pad.shape, PadShape::Oblong { .. }));
    let slot = pad.long_slot().unwrap();
    assert_eq!((slot.length.get(), slot.upright), (800_000, true));
}

#[test]
fn the_outline_keeps_its_arc_and_its_opening_and_the_vias_their_layers() {
    let r = read(BRD);
    let b = &r.board;
    assert_eq!(b.outline_arcs.len(), 1);
    // from the right end of the top edge down to the right side: clockwise
    assert_eq!(b.outline_arcs[0].sweep.get().abs(), 90_000_000);
    assert_eq!(b.outline_cutouts.len(), 1);
    let layer = |id: eh3d_phoenix_board::Id| b.layers[&id].name.clone();
    let through = b
        .vias
        .values()
        .find(|v| v.diameter.get() == 800_000)
        .unwrap();
    assert_eq!(through.drill.get(), 400_000);
    assert_eq!(
        (layer(through.from_layer), layer(through.to_layer)),
        ("F.Cu".to_owned(), "B.Cu".to_owned())
    );
    // 47 is 0x2F: from the top (15) to the inner layer 2
    let blind = b
        .vias
        .values()
        .find(|v| v.diameter.get() == 600_000)
        .unwrap();
    assert_eq!(
        (layer(blind.from_layer), layer(blind.to_layer)),
        ("F.Cu".to_owned(), "In1.Cu".to_owned())
    );
    let track = b.tracks.values().next().unwrap();
    assert!(matches!(track.path[0], Segment::Line { .. }));
}

#[test]
fn lengths_without_a_unit_are_tenths_of_a_mil() {
    let text = "PCBNEW-BOARD Version 1\n$EQUIPOT\nNa 1 \"A\"\n$EndEQUIPOT\n$TRACK\nPo 0 0 0 10000 0 100 -1\nDe 0 0 1 0 0\n$EndTRACK\n$EndBOARD\n";
    let r = read(text);
    assert_eq!(r.unit, "decimil");
    let track = r.board.tracks.values().next().unwrap();
    assert_eq!(track.width.get(), 254_000);
    assert_eq!(track.path[0].end().x_nm.get(), 25_400_000);
}

#[test]
fn what_cannot_be_held_is_counted_and_not_guessed() {
    let text = "PCBNEW-BOARD Version 1\n$TRACK\nPo 0 0 0 10 0 100 -1\nDe 0 0 0 0 0\nPo 0 a 0 10 0 100 -1\nDe 0 0 1 0 0\n$EndTRACK\n$TEXTPCB\nTe \"x\"\n$EndTEXTPCB\n$STRANGE\n$EndSTRANGE\n$EndBOARD\n";
    let r = read(text);
    assert!(r.board.tracks.is_empty());
    assert_eq!(dropped(&r, "tracks and vias without a net"), Some(1));
    assert_eq!(dropped(&r, "tracks and vias that cannot be read"), Some(1));
    assert!(r.is_partial());
    assert!(r
        .diagnostics
        .iter()
        .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-005")));
}

#[test]
fn other_codings_and_limits_are_refused_and_no_cut_panics() {
    let mut ids = sequential_ids().unwrap();
    let settings = KicadSettings::default();
    let mut utf16 = vec![0xFF, 0xFE];
    utf16.extend(BRD.encode_utf16().flat_map(u16::to_le_bytes));
    let e = read_legacy_board(&utf16, &settings, &mut ids).unwrap_err();
    assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-012"));
    let few = KicadSettings {
        max_items: 3,
        ..KicadSettings::default()
    };
    let e = read_legacy_board(BRD.as_bytes(), &few, &mut ids).unwrap_err();
    assert_eq!(e.code.as_deref(), Some("PHOENIX-KICAD-002"));
    for cut in (0..BRD.len()).step_by(7) {
        let _ = read_legacy_board(&BRD.as_bytes()[..cut], &settings, &mut ids);
    }
    for (from, to) in [("Po 20 10", "Po x 10"), ("LayerCount 4", "LayerCount 99")] {
        let _ = read_legacy_board(BRD.replace(from, to).as_bytes(), &settings, &mut ids);
    }
}

#[test]
fn the_silkscreen_of_the_board_and_of_the_footprints_is_read() {
    let text = "PCBNEW-BOARD Version 1\n$GENERAL\nUnits mm\n$EndGENERAL\n\
$DRAWSEGMENT\nPo 0 0 0 10 0 0.1\nDe 21 0 0 0 0\n$EndDRAWSEGMENT\n\
$DRAWSEGMENT\nPo 3 5 5 7 5 0.1\nDe 20 0 0 0 0\n$EndDRAWSEGMENT\n\
$TEXTPCB\nTe \"REV A\"\nPo 5 8 1 1 0.15 0\nDe 21 1 0 Normal\n$EndTEXTPCB\n\
$MODULE M\nPo 20 10 900 15 00000000 00000000 ~~\nLi M\n\
T0 0 -2 1 1 900 0.15 N V 21 N \"U1\"\nT1 0 2 1 1 900 0.15 N I 21 N \"x\"\n\
DS 0 0 1 0 0.1 21\nDC 0 0 1 0 0.1 21\n\
DP 0 0 0 0 3 0.1 21\nDl 0 0\nDl 1 0\nDl 1 1\n\
$EndMODULE M\n$EndBOARD\n";
    // only the board itself without the setting
    assert_eq!(read(text).board.silkscreen.len(), 3);
    let asked = KicadSettings {
        footprint_silk: true,
        ..KicadSettings::default()
    };
    let mut ids = sequential_ids().unwrap();
    let made = read_legacy_board(text.as_bytes(), &asked, &mut ids).unwrap();
    // the line, the circle and the text of the board, and the shown reference, the line, the
    // circle and the polygon of the footprint
    assert_eq!(made.board.silkscreen.len(), 7);
    // the circles are four quarter arcs each
    let round = made
        .board
        .silkscreen
        .values()
        .filter(|item| {
            matches!(item, eh3d_phoenix_board::SilkItem::Stroke { path, .. }
                if path.len() == 4 && path.iter().all(|s| matches!(s, Segment::Arc { .. })))
        })
        .count();
    assert_eq!(round, 2);
    assert_eq!(
        dropped(&made, "footprint graphics, texts and 3D models"),
        None
    );
}

#[test]
fn the_net_classes_of_a_board_are_read_with_their_limits_and_nets() {
    let class = "$NCLASS\nName \"Default\"\nClearance 0.2\nTrackWidth 0.25\nViaDia 0.8\nViaDrill 0.4\nAddNet \"GND\"\nAddNet \"SIG\"\n$EndNCLASS\n$NCLASS\nName \"Power\"\nClearance 0.3\nAddNet \"VCC\"\n$EndNCLASS\n$NCLASS\nName \"\"\n$EndNCLASS\n";
    let text = BRD.replacen("$EQUIPOT", &format!("{class}$EQUIPOT"), 1);
    let r = read(&text);
    assert_eq!(r.net_classes.len(), 2);
    assert_eq!(r.net_classes[0].name, "Default");
    assert_eq!(r.net_classes[0].clearance_nm, Some(200_000));
    assert_eq!(r.net_classes[0].track_width_nm, Some(250_000));
    assert_eq!(r.net_classes[0].via_diameter_nm, Some(800_000));
    assert_eq!(r.net_classes[0].via_drill_nm, Some(400_000));
    assert_eq!(r.net_class_nets[0], ["GND", "SIG"]);
    assert_eq!(r.net_classes[1].track_width_nm, None);
    assert_eq!(r.net_class_nets[1], ["VCC"]);
    assert!(read(BRD).net_classes.is_empty());
}

#[test]
fn a_zone_pad_connection_that_is_not_the_default_is_told() {
    let told = |text: &str| {
        read(text)
            .diagnostics
            .iter()
            .any(|d| d.message.contains("pad connection of a legacy zone"))
    };
    assert!(told(BRD));
    assert!(!told(&BRD.replacen(
        "ZClearance 0.3 X",
        "ZClearance 0.3 I",
        1
    )));
}
