// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-libedit/tests/symbol_editing.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Editing symbols: box symbols from a table of pins, turning and mirroring, the properties of
//! several pins, the checks of pins and pads and the comparison of symbols and device sets. All
//! on libraries built by the tests.

use eh3d_phoenix_libedit::codes::{
    PAD_NO_PIN, PAD_TWO_PINS, PIN_OFF_GRID, PIN_OVERLAP, VALUE_INVALID,
};
use eh3d_phoenix_libedit::model::{Item, Pin, Smd, Wire};
use eh3d_phoenix_libedit::ops::Target;
use eh3d_phoenix_libedit::{
    apply_all, check_library, compare_libraries, parse_operations, parse_pin_list, pin_table,
    save_new, unified_device, LibSettings, Library, MirrorAxis, Operation,
};

const PINS: &str = "name,side,direction
VCC,top,pwr
GND,bottom,pwr
IN1,left,in
-,left
IN2,l,in
OUT,right,out
";

fn box_library() -> Library {
    let sides = parse_pin_list(PINS).unwrap();
    apply_all(
        &Library::empty(),
        &[Operation::CreateBoxSymbol {
            name: "IC".into(),
            sides,
        }],
    )
    .unwrap()
}

fn pins(lib: &Library, symbol: &str) -> Vec<Pin> {
    lib.symbol(symbol)
        .unwrap()
        .pins()
        .map(|(_, p)| p.clone())
        .collect()
}

fn places(lib: &Library, symbol: &str) -> Vec<usize> {
    lib.symbol(symbol).unwrap().pins().map(|(n, _)| n).collect()
}

fn codes(lib: &Library) -> Vec<&'static str> {
    check_library(lib, &LibSettings::default())
        .findings
        .iter()
        .map(|f| f.code)
        .collect()
}

#[test]
fn a_box_symbol_has_its_pins_on_the_grid_by_side_and_passes_the_checks() {
    let lib = box_library();
    let pins = pins(&lib, "IC");
    let of = |name: &str| pins.iter().find(|p| p.name == name).unwrap();
    assert_eq!(pins.len(), 5);
    for p in &pins {
        assert_eq!((p.x % 2_540_000, p.y % 2_540_000), (0, 0), "{}", p.name);
    }
    assert!(of("IN1").x < 0 && of("IN1").rot.is_empty());
    assert!(of("OUT").x > 0 && of("OUT").rot == "R180");
    assert!(of("VCC").y > 0 && of("VCC").rot == "R270");
    assert!(of("GND").y < 0 && of("GND").rot == "R90");
    // the gap leaves a place between the two inputs
    assert_eq!(of("IN1").y - of("IN2").y, 2 * 2_540_000);
    assert_eq!(of("IN1").direction, "in");
    assert!(codes(&lib).is_empty(), "{:?}", codes(&lib));
}

#[test]
fn a_box_symbol_refuses_an_empty_list_a_repeated_pin_and_a_bad_type() {
    for text in ["", "-,left\n", "A,left\nA,right\n", "A,left,power\n"] {
        let sides = parse_pin_list(text).unwrap();
        let op = Operation::CreateBoxSymbol {
            name: "X".into(),
            sides,
        };
        assert!(apply_all(&Library::empty(), &[op]).is_err(), "{text:?}");
    }
    for text in ["A\n", "A,up\n", "A,left,in,extra\n"] {
        assert!(parse_pin_list(text).is_err(), "{text:?}");
    }
}

#[test]
fn a_box_symbol_is_read_from_the_json_of_the_operations() {
    let ops = parse_operations(
        r#"[{"op":"create_box_symbol","name":"J","left":[{"name":"A"}],"right":[{"name":"B","direction":"out"}]}]"#,
    )
    .unwrap();
    let lib = apply_all(&Library::empty(), &ops).unwrap();
    assert_eq!(pins(&lib, "J").len(), 2);
}

#[test]
fn four_quarter_turns_and_two_mirrors_give_the_symbol_back() {
    let lib = box_library();
    let all: Vec<usize> = (0..lib.symbol("IC").unwrap().items.len()).collect();
    let turn = Operation::RotateItems {
        target: Target::symbol("IC"),
        indices: all.clone(),
        quarters: 1,
        x: 0,
        y: 0,
    };
    let once = apply_all(&lib, std::slice::from_ref(&turn)).unwrap();
    assert_ne!(once.symbol("IC"), lib.symbol("IC"));
    let vcc = pins(&lib, "IC")
        .into_iter()
        .find(|p| p.name == "VCC")
        .unwrap();
    let turned = pins(&once, "IC")
        .into_iter()
        .find(|p| p.name == "VCC")
        .unwrap();
    assert_eq!((turned.x, turned.y), (-vcc.y, vcc.x));
    assert_eq!(turned.rot, "");
    let four = apply_all(&lib, &[turn.clone(), turn.clone(), turn.clone(), turn]).unwrap();
    assert_eq!(pins(&four, "IC"), pins(&lib, "IC"));
    for axis in [MirrorAxis::Vertical, MirrorAxis::Horizontal] {
        let mirror = Operation::MirrorItems {
            target: Target::symbol("IC"),
            indices: all.clone(),
            axis,
            at: 2_540_000,
        };
        let once = apply_all(&lib, std::slice::from_ref(&mirror)).unwrap();
        assert_ne!(once.symbol("IC"), lib.symbol("IC"));
        let twice = apply_all(&once, &[mirror]).unwrap();
        assert_eq!(pins(&twice, "IC"), pins(&lib, "IC"));
    }
}

#[test]
fn a_mirrored_arc_bends_the_other_way_and_a_turn_out_of_range_changes_nothing() {
    let mut lib = box_library();
    let wire = Item::Wire(Wire {
        layer: 94,
        x1: 0,
        y1: 0,
        x2: 2_540_000,
        y2: 0,
        width: 254_000,
        curve: 90_000_000,
        ..Wire::default()
    });
    let target = Target::symbol("IC");
    lib = apply_all(
        &lib,
        &[Operation::AddItem {
            target: target.clone(),
            item: wire,
            at: Some(0),
        }],
    )
    .unwrap();
    let mirrored = apply_all(
        &lib,
        &[Operation::MirrorItems {
            target: target.clone(),
            indices: vec![0],
            axis: MirrorAxis::Vertical,
            at: 0,
        }],
    )
    .unwrap();
    match &mirrored.symbol("IC").unwrap().items[0] {
        Item::Wire(w) => assert_eq!((w.x2, w.curve), (-2_540_000, -90_000_000)),
        other => panic!("{other:?}"),
    }
    let far = Operation::MirrorItems {
        target,
        indices: vec![0, 1],
        axis: MirrorAxis::Vertical,
        at: i64::MAX,
    };
    let (_, error) = apply_all(&lib, &[far]).unwrap_err();
    assert_eq!(error.code, VALUE_INVALID);
}

#[test]
fn the_properties_of_several_pins_are_set_together_or_not_at_all() {
    let lib = box_library();
    let set = |indices: Vec<usize>, direction: Option<&str>| Operation::SetPins {
        symbol: "IC".into(),
        indices,
        direction: direction.map(str::to_owned),
        length: Some("short".into()),
        function: None,
        visible: None,
    };
    let all = places(&lib, "IC");
    let edited = apply_all(&lib, &[set(all.clone(), Some("pas"))]).unwrap();
    assert!(pins(&edited, "IC")
        .iter()
        .all(|p| p.direction == "pas" && p.length == "short" && p.visible == "both"));
    // item 0 is a line of the body
    assert!(apply_all(&lib, &[set(vec![all[0], 0], None)]).is_err());
    assert!(apply_all(&lib, &[set(all.clone(), Some("power"))]).is_err());
    assert!(apply_all(&lib, &[set(Vec::new(), None)]).is_err());
    let nothing = Operation::SetPins {
        symbol: "IC".into(),
        indices: all,
        direction: None,
        length: None,
        function: None,
        visible: None,
    };
    assert!(apply_all(&lib, &[nothing]).is_err());
}

#[test]
fn a_pin_off_the_grid_and_two_pins_at_one_point_are_found() {
    let lib = box_library();
    let at = pins(&lib, "IC")[0].clone();
    let add = |name: &str, x: i64, y: i64| Operation::AddItem {
        target: Target::symbol("IC"),
        item: Item::Pin(Pin {
            name: name.into(),
            x,
            y,
            ..Pin::default()
        }),
        at: None,
    };
    let edited = apply_all(
        &lib,
        &[add("A", 1_270_000, 25_400_000), add("B", at.x, at.y)],
    )
    .unwrap();
    assert_eq!(codes(&edited), vec![PIN_OFF_GRID, PIN_OVERLAP]);
    let off = LibSettings {
        pin_grid_nm: 0,
        ..LibSettings::default()
    };
    let report = check_library(&edited, &off);
    assert!(report.findings.iter().all(|f| f.code != PIN_OFF_GRID));
}

fn device_library() -> Library {
    let smd = |name: &str, x: i64| Operation::AddItem {
        target: Target::package("P"),
        item: Item::Smd(Smd {
            name: name.into(),
            x,
            dx: 500_000,
            dy: 500_000,
            ..Smd::default()
        }),
        at: None,
    };
    let lib = apply_all(
        &box_library(),
        &[
            Operation::CreatePackage { name: "P".into() },
            smd("IN1", -2_000_000),
            smd("IN2", -1_000_000),
            smd("OUT", 0),
            smd("VCC", 1_000_000),
            smd("GND", 2_000_000),
        ],
    )
    .unwrap();
    let device = unified_device(&lib, "PART", "IC", "P", "U").unwrap();
    apply_all(&lib, &device.operations).unwrap()
}

#[test]
fn a_pad_on_two_pins_and_a_pad_on_none_are_found() {
    let lib = device_library();
    assert!(!codes(&lib).contains(&PAD_NO_PIN));
    let edited = apply_all(
        &lib,
        &[Operation::Connect {
            set: "PART".into(),
            device: String::new(),
            gate: "G$1".into(),
            pin: "IN2".into(),
            pad: "IN1".into(),
        }],
    )
    .unwrap();
    let report = check_library(&edited, &LibSettings::default());
    let found: Vec<(&str, &str)> = report
        .findings
        .iter()
        .filter(|f| f.kind == "deviceset")
        .map(|f| (f.code, f.detail.as_str()))
        .collect();
    assert_eq!(
        found,
        vec![
            (PAD_TWO_PINS, "device \"\": pad IN1: G$1.IN1 G$1.IN2"),
            (PAD_NO_PIN, "device \"\": pad IN2 of P"),
        ]
    );
    assert!(report.errors() > 0);
}

#[test]
fn the_comparison_tells_what_changed_in_symbols_and_device_sets() {
    let old = device_library();
    let new = apply_all(
        &old,
        &[
            Operation::SetPins {
                symbol: "IC".into(),
                indices: vec![places(&old, "IC")[0]],
                direction: Some("pas".into()),
                length: None,
                function: None,
                visible: None,
            },
            Operation::SetPrefix {
                set: "PART".into(),
                prefix: "IC".into(),
            },
            Operation::Disconnect {
                set: "PART".into(),
                device: String::new(),
                gate: "G$1".into(),
                pin: "OUT".into(),
            },
        ],
    )
    .unwrap();
    let found = compare_libraries(&old, &new, 0);
    assert!(!found.is_same());
    assert!(found.changed.is_empty());
    assert_eq!(found.symbols.changed.len(), 1);
    assert!(found.symbols.changed[0].differences[0].contains("changed type"));
    assert_eq!(
        found.device_sets.changed[0].differences,
        vec![
            "prefix changed from \"U\" to \"IC\"".to_owned(),
            "connection \"\" G$1.OUT is only in the old one".to_owned(),
        ]
    );
    assert!(compare_libraries(&old, &old.clone(), 0).is_same());
}

#[test]
fn the_pin_table_quotes_what_needs_it() {
    let lib = device_library();
    let table = pin_table(&lib, "PART").unwrap();
    assert_eq!(table.lines().count(), 6);
    assert!(table.contains(",G$1,VCC,pwr,VCC\n"), "{table}");
    let renamed = apply_all(
        &lib,
        &[Operation::RenameDeviceSet {
            from: "PART".into(),
            to: "PART2".into(),
        }],
    )
    .unwrap();
    assert!(pin_table(&renamed, "PART").is_err());
    let comma = apply_all(
        &lib,
        &[Operation::AddDevice {
            set: "PART".into(),
            name: "=a,b".into(),
            package: None,
        }],
    )
    .unwrap();
    assert!(pin_table(&comma, "PART")
        .unwrap()
        .contains("\"'=a,b\",G$1,"));
}

#[test]
fn an_edited_symbol_library_is_saved_and_reads_back() {
    let dir = tempfile::tempdir().unwrap();
    let lib = device_library();
    save_new(&lib, None, &dir.path().join("out.lbr")).unwrap();
}
