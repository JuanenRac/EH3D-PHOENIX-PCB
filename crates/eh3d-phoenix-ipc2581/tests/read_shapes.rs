// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/tests/read_shapes.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The shapes, padstacks, pins and pads that the reader keeps, from a file written by hand.

use eh3d_phoenix_ipc2581::{read_str, PrimShape, ReadOptions, ShapeRef};

const FILE: &str = r#"<IPC-2581 revision="C">
<Content>
 <DictionaryStandard units="MILLIMETER">
  <EntryStandard id="ROUND"><Circle diameter="1.5"/></EntryStandard>
  <EntryStandard id="TH"><Thermal shape="ROUND" outerDiameter="2" innerDiameter="1" spokeWidth="0.25" spokeStartAngle="45"/></EntryStandard>
  <EntryStandard id="BAD"><Circle diameter="-1"/></EntryStandard>
 </DictionaryStandard>
</Content>
<Ecad name="e"><CadHeader units="MILLIMETER"/><CadData>
 <Layer name="TOP" layerFunction="SIGNAL" side="TOP" polarity="POSITIVE"/>
 <Step name="s">
  <PadStackDef name="P1">
   <PadstackHoleDef name="h" diameter="0.8" platingStatus="PLATED" plusTol="0" minusTol="0" x="0" y="0"/>
   <PadstackPadDef layerRef="TOP" padUse="REGULAR"><Location x="0.1" y="0"/><StandardPrimitiveRef id="ROUND"/></PadstackPadDef>
   <PadstackPadDef layerRef="TOP" padUse="THERMAL"><Location x="0" y="0"/><StandardPrimitiveRef id="TH"/></PadstackPadDef>
  </PadStackDef>
  <Package name="PK" type="OTHER"><Pin number="1" type="THRU"><Xform rotation="90"/><Location x="1" y="2"/><RectCenter width="1" height="0.5"/></Pin></Package>
  <LayerFeature layerRef="TOP">
   <Set net="A"><Pad padstackDefRef="P1"><Xform rotation="180" mirror="true"/><Location x="3" y="4"/><StandardPrimitiveRef id="ROUND"/><PinRef componentRef="J1" pin="1"/></Pad>
    <Pad padstackDefRef="P1"><StandardPrimitiveRef id="ROUND"/></Pad></Set>
   <Set polarity="NEGATIVE"><Pad><Location x="0" y="0"/><StandardPrimitiveRef id="ROUND"/></Pad>
    <Features><Line startX="0" startY="0" endX="1" endY="0"/></Features></Set>
  </LayerFeature>
 </Step>
</CadData></Ecad></IPC-2581>"#;

#[test]
fn the_shapes_padstacks_pins_and_pads_are_kept() {
    let doc = read_str(FILE, &ReadOptions::default()).unwrap();
    assert_eq!(
        doc.shapes.get("ROUND"),
        Some(&PrimShape::Circle {
            diameter_nm: 1_500_000
        })
    );
    assert_eq!(
        doc.shapes.get("TH"),
        Some(&PrimShape::Thermal {
            outer_nm: 2_000_000,
            inner_nm: 1_000_000,
            spokes: 4,
            spoke_width_nm: 250_000,
            round: true
        })
    );
    assert_eq!(
        doc.shapes.get("BAD"),
        Some(&PrimShape::Other("Circle".to_owned()))
    );
    let step = &doc.steps[0];
    let stack = &step.padstacks[0];
    assert_eq!(stack.holes[0].diameter_nm, 800_000);
    assert_eq!(stack.defs.len(), 2);
    assert_eq!(stack.defs[0].offset_nm, (100_000, 0));
    assert_eq!(stack.defs[1].usage, "THERMAL");
    let pin = &step.packages[0].pin_items[0];
    assert_eq!(
        (pin.number.as_str(), pin.at_nm),
        ("1", (1_000_000, 2_000_000))
    );
    assert_eq!(pin.rotation_deg, 90.0);
    assert_eq!(
        pin.shape,
        Some(ShapeRef::Inline(PrimShape::Rect {
            width_nm: 1_000_000,
            height_nm: 500_000
        }))
    );
    let content = &step.contents[0];
    // the pad without a place is counted and not kept; the negative set adds no copper
    assert_eq!(content.pads, 3);
    assert_eq!(content.pad_items.len(), 1);
    assert_eq!(content.negative_sets, 1);
    assert!(content.line_items.is_empty());
    let pad = &content.pad_items[0];
    assert_eq!(pad.at_nm, (3_000_000, 4_000_000));
    assert_eq!((pad.rotation_deg, pad.mirror), (180.0, true));
    assert_eq!(pad.net, "A");
    assert_eq!(pad.pin, Some(("J1".to_owned(), "1".to_owned())));
    assert!(matches!(
        pad.shape.as_ref().and_then(|s| doc.resolve(s)),
        Some(PrimShape::Circle { .. })
    ));
}

#[test]
fn a_padstack_written_with_the_old_element_name_keeps_its_holes_and_pads() {
    let text = FILE.replace("PadStackDef", "PadStack");
    let doc = read_str(&text, &ReadOptions::default()).unwrap();
    let step = &doc.steps[0];
    assert_eq!(step.padstacks[0].holes.len(), 1);
    assert_eq!(step.padstacks[0].defs.len(), 2);
}

#[test]
fn the_limit_of_items_holds_for_the_new_items_and_nothing_panics() {
    let options = ReadOptions {
        max_items: 2,
        ..ReadOptions::default()
    };
    assert!(read_str(FILE, &options).is_err());
    for cut in (0..FILE.len()).step_by(37) {
        if let Some(part) = FILE.get(..cut) {
            let _ = read_str(part, &ReadOptions::default());
        }
    }
}
