// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/tests/to_board.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A file written by hand turned into a board.

use eh3d_phoenix_ipc2581::codes::{BOARD_INVALID, READ_LIMIT};
use eh3d_phoenix_ipc2581::{read_str, to_board, BoardOptions, ReadOptions};

const FILE: &str = r#"<IPC-2581 revision="C">
<Content><DictionaryStandard units="MILLIMETER">
 <EntryStandard id="C"><Circle diameter="0.8"/></EntryStandard>
 <EntryStandard id="R"><RectCenter width="1" height="0.6"/></EntryStandard>
</DictionaryStandard></Content>
<Ecad name="e"><CadHeader units="MILLIMETER"/><CadData>
 <Layer name="TOP" layerFunction="SIGNAL" side="TOP" polarity="POSITIVE"/>
 <Layer name="BOT" layerFunction="SIGNAL" side="BOTTOM" polarity="POSITIVE"/>
 <Step name="s">
  <Profile><Polygon><PolyBegin x="0" y="0"/><PolyStepSegment x="20" y="0"/><PolyStepSegment x="20" y="10"/><PolyStepSegment x="0" y="10"/><PolyStepSegment x="0" y="0"/></Polygon></Profile>
  <PadStackDef name="V"><PadstackHoleDef name="h" diameter="0.4" platingStatus="VIA" plusTol="0" minusTol="0" x="0" y="0"/></PadStackDef>
  <Package name="PK" type="OTHER"><Pin number="1" type="THRU"><Location x="-1" y="0"/><StandardPrimitiveRef id="R"/></Pin></Package>
  <Component refDes="R1" packageRef="PK" part="10k" layerRef="TOP" mountType="SMT"><Location x="5" y="5"/></Component>
  <LogicalNet name="A"><PinRef componentRef="R1" pin="1"/></LogicalNet>
  <LayerFeature layerRef="TOP">
   <Set net="A">
    <Pad><Location x="4" y="5"/><StandardPrimitiveRef id="R"/><PinRef componentRef="R1" pin="1"/></Pad>
    <Pad padstackDefRef="V"><Location x="10" y="5"/><StandardPrimitiveRef id="C"/></Pad>
    <Features><Polyline><PolyBegin x="4" y="5"/><PolyStepSegment x="10" y="5"/><LineDesc lineWidth="0.25"/></Polyline></Features>
    <Features><Line startX="10" startY="5" endX="12" endY="5"><LineDesc lineWidth="0.25"/></Line></Features>
    <Features><Contour><Polygon><PolyBegin x="13" y="2"/><PolyStepSegment x="18" y="2"/><PolyStepSegment x="18" y="8"/><PolyStepSegment x="13" y="2"/></Polygon></Contour></Features>
   </Set>
  </LayerFeature>
  <LayerFeature layerRef="BOT">
   <Set net="A"><Pad padstackDefRef="V"><Location x="10" y="5"/><StandardPrimitiveRef id="C"/></Pad></Set>
  </LayerFeature>
 </Step>
</CadData></Ecad></IPC-2581>"#;

fn doc(text: &str) -> eh3d_phoenix_ipc2581::IpcDoc {
    read_str(text, &ReadOptions::default()).unwrap()
}

#[test]
fn the_board_holds_the_layers_part_via_tracks_and_zone_of_the_file() {
    let made = to_board(&doc(FILE), &BoardOptions::default()).unwrap();
    let c = made.counts;
    assert_eq!((c.layers, c.copper_layers, c.outline_corners), (2, 2, 4));
    assert_eq!(
        (c.components, c.footprints, c.pads, c.pad_nets),
        (1, 1, 1, 1)
    );
    assert_eq!((c.vias, c.tracks, c.zones, c.nets), (1, 2, 1, 1));
    let pad = made.board.footprints.values().next().unwrap();
    let pad = pad.pads.values().next().unwrap();
    assert_eq!(pad.at.x_nm.get(), -1_000_000);
    let via = made.board.vias.values().next().unwrap();
    assert_eq!((via.drill.get(), via.diameter.get()), (400_000, 800_000));
    assert!(!made.is_partial(), "{:?}", made.findings);
    // the same file gives the same board
    let again = to_board(&doc(FILE), &BoardOptions::default()).unwrap();
    assert_eq!(
        again.board.to_bytes().unwrap(),
        made.board.to_bytes().unwrap()
    );
}

#[test]
fn a_file_with_no_profile_or_over_a_limit_is_refused_with_its_code() {
    let none = FILE.replace("Profile>", "NoProfile>");
    let error = to_board(&doc(&none), &BoardOptions::default()).unwrap_err();
    assert_eq!(error.code, BOARD_INVALID);
    let options = BoardOptions {
        max_objects: 2,
        ..BoardOptions::default()
    };
    assert_eq!(to_board(&doc(FILE), &options).unwrap_err().code, READ_LIMIT);
    let options = BoardOptions {
        coordinate_limit_nm: 1_000_000,
        ..BoardOptions::default()
    };
    assert_eq!(
        to_board(&doc(FILE), &options).unwrap_err().code,
        BOARD_INVALID
    );
}

#[test]
fn a_negative_layer_is_left_out_and_said() {
    let text = FILE.replacen(
        r#"side="BOTTOM" polarity="POSITIVE""#,
        r#"side="BOTTOM" polarity="NEGATIVE""#,
        1,
    );
    let made = to_board(&doc(&text), &BoardOptions::default()).unwrap();
    assert!(made.is_partial());
}

#[test]
fn damaged_copies_never_panic() {
    let broken = [
        FILE.replace("x=\"10\"", "x=\"1e400\""),
        FILE.replace("x=\"10\"", "x=\"NaN\""),
        FILE.replace("x=\"10\"", "x=\"99999999999\""),
        FILE.replace("diameter=\"0.8\"", "diameter=\"0\""),
        FILE.replace("lineWidth=\"0.25\"", "lineWidth=\"-3\""),
        FILE.replace("layerRef=\"TOP\"", "layerRef=\"NONE\""),
    ];
    for text in broken {
        if let Ok(read) = read_str(&text, &ReadOptions::default()) {
            let _ = to_board(&read, &BoardOptions::default());
        }
    }
}

#[test]
fn a_hole_that_is_not_plated_stays_a_hole_and_a_through_pin_gets_no_copper_made_up() {
    let text = FILE
        .replace(
            "<LayerFeature layerRef=\"BOT\">",
            "<LayerFeature layerRef=\"TOP\"><Set><Hole name=\"m\" diameter=\"3\" \
             platingStatus=\"NONPLATED\" plusTol=\"0\" minusTol=\"0\" x=\"2\" y=\"2\"/></Set>\
             </LayerFeature><LayerFeature layerRef=\"BOT\">",
        )
        .replace(
            "<Component refDes=\"R1\"",
            "<Component refDes=\"M1\" packageRef=\"PK\" part=\"\" layerRef=\"TOP\" \
             mountType=\"THMT\"><Location x=\"8\" y=\"8\"/></Component><Component refDes=\"R1\"",
        );
    let made = to_board(&doc(&text), &BoardOptions::default()).unwrap();
    assert!(made.is_partial());
    let mut names: Vec<&str> = made
        .board
        .components
        .values()
        .map(|c| c.refdes.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["HOLE1", "R1"]);
    let hole = made
        .board
        .components
        .values()
        .find(|c| c.refdes == "HOLE1")
        .unwrap();
    assert!(made.board.is_bare_feature(hole));
}

/// True when a finding of the board says `words`.
fn said(made: &eh3d_phoenix_ipc2581::IpcBoard, words: &str) -> bool {
    made.findings.iter().any(|f| f.detail.contains(words))
}

fn made_of(text: &str) -> eh3d_phoenix_ipc2581::IpcBoard {
    to_board(&doc(text), &BoardOptions::default()).unwrap()
}

#[test]
fn a_shape_put_on_copper_outside_a_pad_is_said() {
    let text = FILE.replace(
        "<Set net=\"A\">\n    <Pad>",
        "<Set><LocalFiducial><Location x=\"15\" y=\"8\"/><StandardPrimitiveRef id=\"C\"/>\
         </LocalFiducial></Set><Set net=\"A\">\n    <Pad>",
    );
    let made = made_of(&text);
    assert!(made.is_partial(), "{:?}", made.findings);
    assert!(said(&made, "shape or fiducial"), "{:?}", made.findings);
}

#[test]
fn names_that_differ_after_eighty_characters_stay_two_names() {
    let name = format!("{}-LAST", "N".repeat(90));
    let text = FILE
        .replace("net=\"A\"", &format!("net=\"{name}\""))
        .replace(
            "<LogicalNet name=\"A\">",
            &format!("<LogicalNet name=\"{name}\">"),
        );
    let made = made_of(&text);
    assert!(made.board.nets.values().any(|n| n.name == name));
}

#[test]
fn a_pad_that_is_not_at_the_place_of_its_package_pin_stays_where_it_is() {
    let text = FILE.replace(
        "<Pad><Location x=\"4\" y=\"5\"/>",
        "<Pad><Location x=\"4.5\" y=\"5\"/>",
    );
    let made = made_of(&text);
    let footprint = made.board.footprints.values().next().unwrap();
    let pad = footprint.pads.values().next().unwrap();
    assert_eq!(pad.at.x_nm.get(), -500_000);
    assert!(said(&made, "not where the pin"), "{:?}", made.findings);
}

#[test]
fn a_pin_pad_with_another_shape_on_another_layer_is_said() {
    let text = FILE.replace(
        "<Set net=\"A\"><Pad padstackDefRef=\"V\">",
        "<Set net=\"A\"><Pad><Location x=\"4\" y=\"5\"/><StandardPrimitiveRef id=\"C\"/>\
         <PinRef componentRef=\"R1\" pin=\"1\"/></Pad><Pad padstackDefRef=\"V\">",
    );
    let made = made_of(&text);
    assert!(
        said(&made, "shape differs between layers"),
        "{:?}",
        made.findings
    );
}

#[test]
fn blind_vias_of_other_layers_at_one_place_are_all_made() {
    let drills =
        "<Layer name=\"IN1\" layerFunction=\"SIGNAL\" side=\"INTERNAL\" polarity=\"POSITIVE\"/>\
        <Layer name=\"IN2\" layerFunction=\"SIGNAL\" side=\"INTERNAL\" polarity=\"POSITIVE\"/>\
        <Layer name=\"BOT\" layerFunction=\"SIGNAL\" side=\"BOTTOM\" polarity=\"POSITIVE\"/>\
        <Layer name=\"D1\" layerFunction=\"DRILL\" side=\"ALL\" polarity=\"POSITIVE\">\
        <Span fromLayer=\"TOP\" toLayer=\"IN1\"/></Layer>\
        <Layer name=\"D2\" layerFunction=\"DRILL\" side=\"ALL\" polarity=\"POSITIVE\">\
        <Span fromLayer=\"IN2\" toLayer=\"BOT\"/></Layer>";
    let hole = "<Set><Hole name=\"h\" diameter=\"0.3\" platingStatus=\"VIA\" plusTol=\"0\" \
        minusTol=\"0\" x=\"15\" y=\"8\"/></Set>";
    let text = FILE
        .replace(
            " <Layer name=\"BOT\" layerFunction=\"SIGNAL\" side=\"BOTTOM\" polarity=\"POSITIVE\"/>",
            drills,
        )
        .replace(
            "<LayerFeature layerRef=\"BOT\">",
            &format!(
                "<LayerFeature layerRef=\"D1\">{hole}</LayerFeature>\
                 <LayerFeature layerRef=\"D2\">{hole}</LayerFeature>\
                 <LayerFeature layerRef=\"BOT\">"
            ),
        );
    let made = made_of(&text);
    let here = made
        .board
        .vias
        .values()
        .filter(|v| v.at.x_nm.get() == 15_000_000)
        .count();
    assert_eq!(here, 2, "{:?}", made.findings);
}

#[test]
fn a_via_of_a_drill_layer_keeps_the_net_of_its_set() {
    let text = FILE.replace(
        "<LayerFeature layerRef=\"BOT\">",
        "<LayerFeature layerRef=\"TOP\"><Set net=\"A\"><Hole name=\"h\" diameter=\"0.3\" \
         platingStatus=\"VIA\" plusTol=\"0\" minusTol=\"0\" x=\"15\" y=\"8\"/></Set>\
         </LayerFeature><LayerFeature layerRef=\"BOT\">",
    );
    let made = made_of(&text);
    let via = made
        .board
        .vias
        .values()
        .find(|v| v.at.x_nm.get() == 15_000_000)
        .unwrap();
    assert_eq!(made.board.nets[&via.net].name, "A");
}

#[test]
fn a_pad_of_the_old_form_of_a_padstack_is_said() {
    let text = FILE.replace(
        "  <LayerFeature layerRef=\"TOP\">",
        "  <PadStack net=\"A\"><LayerPad layerRef=\"TOP\"><Location x=\"15\" y=\"8\"/>\
         <StandardPrimitiveRef id=\"C\"/></LayerPad></PadStack>\n  <LayerFeature layerRef=\"TOP\">",
    );
    let made = made_of(&text);
    assert!(said(&made, "old form of a padstack"), "{:?}", made.findings);
}

#[test]
fn a_surface_pad_on_the_bottom_is_probed_from_the_bottom() {
    // the part is on top, its only pad is drawn on the bottom copper
    let pad = "<Pad><Location x=\"4\" y=\"5\"/><StandardPrimitiveRef id=\"R\"/>\
               <PinRef componentRef=\"R1\" pin=\"1\"/></Pad>";
    let text = FILE.replace(pad, "").replace(
        "<Set net=\"A\"><Pad padstackDefRef=\"V\">",
        &format!("<Set net=\"A\">{pad}<Pad padstackDefRef=\"V\">"),
    );
    let made = made_of(&text);
    let file = eh3d_phoenix_ipc2581::d356(&made.board, &Default::default()).unwrap();
    let records = eh3d_phoenix_ipc2581::read_d356(&file.text).unwrap().records;
    let of_part = records.iter().find(|r| r.refdes == "R1").unwrap();
    assert_eq!(of_part.access, 2);
}

#[test]
fn many_footprints_with_one_name_are_named_apart_without_a_walk_over_the_others() {
    let mut text = FILE.to_owned();
    let mut parts = String::new();
    for k in 0..360 {
        parts.push_str(&format!(
            "<Component refDes=\"Q{k}\" packageRef=\"PK\" part=\"x\" layerRef=\"TOP\" mountType=\"SMT\"><Xform rotation=\"{k}\"/><Location x=\"5\" y=\"5\"/></Component>"
        ));
    }
    text = text.replacen("<LogicalNet", &format!("{parts}<LogicalNet"), 1);
    let started = std::time::Instant::now();
    let made = to_board(&doc(&text), &BoardOptions::default()).unwrap();
    assert!(started.elapsed().as_secs() < 20);
    let mut names: Vec<&str> = made
        .board
        .footprints
        .values()
        .map(|f| f.name.as_str())
        .collect();
    let count = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), count);
}
