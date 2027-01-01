// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/tests/library_and_schematic.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Footprint libraries and schematic sheets that the tests write themselves.

#[allow(dead_code)]
mod builder;

use builder::{compound, text};
use eh3d_phoenix_altium::codes::{self, APPROXIMATED, LEFT_OUT};
use eh3d_phoenix_altium::{read_pcblib, read_schdoc, Limits, SchematicImport};
use eh3d_phoenix_schematic::{Schematic, SchematicNet};

fn block(bytes: &[u8]) -> Vec<u8> {
    let mut out = (bytes.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(bytes);
    out
}

fn short(text: &str) -> Vec<u8> {
    let mut out = vec![text.len() as u8];
    out.extend_from_slice(text.as_bytes());
    out
}

/// A pad record: its number, place (units), size (units) and hole (units).
fn pad(number: &str, x: i32, y: i32, size: i32, hole: i32, layer: u8) -> Vec<u8> {
    let mut shape = vec![0u8; 61];
    shape[0] = layer;
    shape[3..5].copy_from_slice(&0xFFFFu16.to_le_bytes());
    shape[5..7].copy_from_slice(&0xFFFFu16.to_le_bytes());
    shape[7..9].copy_from_slice(&0xFFFFu16.to_le_bytes());
    for (at, value) in [
        (13, x),
        (17, y),
        (21, size),
        (25, size),
        (29, size),
        (33, size),
        (37, size),
        (41, size),
        (45, hole),
    ] {
        shape[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    shape[49..52].copy_from_slice(&[1, 1, 1]);
    shape[60] = 1;
    let mut out = vec![2u8];
    out.extend(block(&short(number)));
    for _ in 0..3 {
        out.extend(block(&[]));
    }
    out.extend(block(&shape));
    out.extend(block(&[]));
    out
}

/// A record of one block of kind `kind`.
fn other(kind: u8) -> Vec<u8> {
    let mut out = vec![kind];
    out.extend(block(&[0u8; 40]));
    out
}

fn footprint(name: &str, records: &[Vec<u8>]) -> Vec<u8> {
    let mut out = block(&short(name));
    for record in records {
        out.extend_from_slice(record);
    }
    out
}

fn library(footprints: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut streams: Vec<(String, Vec<u8>)> = vec![
        (
            "FileHeader".into(),
            block(&short("PCB 6.0 Binary Library File")),
        ),
        ("Library/Data".into(), vec![0; 8]),
    ];
    for (storage, data) in footprints {
        streams.push((format!("{storage}/Data"), data.clone()));
        streams.push((format!("{storage}/Parameters"), vec![0; 4]));
    }
    let borrowed: Vec<(&str, Vec<u8>)> = streams
        .iter()
        .map(|(n, d)| (n.as_str(), d.clone()))
        .collect();
    compound(&borrowed)
}

#[test]
fn a_library_is_a_board_of_footprints_with_no_part() {
    let first = footprint(
        "R0603",
        &[
            pad("1", -300_000, 0, 400_000, 0, 1),
            pad("2", 300_000, 0, 400_000, 0, 1),
            other(4),
            other(12),
        ],
    );
    let second = footprint("PIN", &[pad("1", 0, 0, 600_000, 400_000, 74)]);
    let bytes = library(&[("R0603", first), ("PIN", second)]);
    let import = read_pcblib(&bytes, "lib", &Limits::default()).unwrap();
    let board = &import.board;
    assert!(board.components.is_empty());
    assert_eq!(board.copper_stack.len(), 2);
    let names: Vec<&str> = board.footprints.values().map(|f| f.name.as_str()).collect();
    assert_eq!(names, vec!["PIN", "R0603"]);
    let resistor = board
        .footprints
        .values()
        .find(|f| f.name == "R0603")
        .unwrap();
    let places: Vec<i64> = resistor.pads.values().map(|p| p.at.x_nm.get()).collect();
    assert_eq!(places, vec![-762_000, 762_000]);
    let pin = board.footprints.values().find(|f| f.name == "PIN").unwrap();
    let through = pin.pads.values().next().unwrap();
    assert_eq!(through.layers.len(), 2);
    assert_eq!(through.drill.map(|d| d.get()), Some(1_016_000));
    let left: usize = import
        .findings
        .iter()
        .filter(|f| f.code == LEFT_OUT)
        .map(|f| f.count)
        .sum();
    assert_eq!(left, 2);
    // the same file gives the same board
    assert_eq!(read_pcblib(&bytes, "lib", &Limits::default()), Ok(import));
}

#[test]
fn a_damaged_or_foreign_library_is_refused_with_its_code() {
    let limits = Limits::default();
    let unknown = library(&[("X", footprint("X", &[other(99)]))]);
    let e = read_pcblib(&unknown, "x", &limits).unwrap_err();
    assert_eq!(e.code, codes::BAD_RECORD);
    let mut cut = footprint("X", &[pad("1", 0, 0, 10, 0, 1)]);
    cut.truncate(cut.len() - 5);
    let e = read_pcblib(&library(&[("X", cut)]), "x", &limits).unwrap_err();
    assert_eq!(e.code, codes::BAD_RECORD);
    let not_one = compound(&[("FileHeader", vec![0; 4])]);
    let e = read_pcblib(&not_one, "x", &limits).unwrap_err();
    assert_eq!(e.code, codes::NOT_PCBDOC);
    let e = read_pcblib(b"text", "x", &limits).unwrap_err();
    assert_eq!(e.code, codes::NOT_COMPOUND);
    let two = library(&[(
        "X",
        footprint("X", &[pad("1", 0, 0, 10, 0, 1), pad("2", 20, 0, 10, 0, 1)]),
    )]);
    let one = Limits {
        max_objects: 1,
        ..limits
    };
    assert_eq!(
        read_pcblib(&two, "x", &one).unwrap_err().code,
        codes::TOO_LARGE
    );
    for cut in (0..two.len()).step_by(61) {
        let _ = read_pcblib(&two[..cut], "x", &limits);
    }
}

fn sheet(records: &[&str]) -> Vec<u8> {
    let mut stream = text("|HEADER=Protel for Windows - Schematic Capture Binary File Version 5.0");
    for record in records {
        stream.extend(text(record));
    }
    compound(&[("FileHeader", stream)])
}

/// Two resistors in line: R1 from (100,100) and R2 from (200,100), a wire between their inner
/// pins, a ground on the outer pin of R1, and a label and a port on a wire from the outer pin of R2.
fn two_resistors() -> Vec<u8> {
    let part = |x: i64| {
        format!("|RECORD=1|LIBREFERENCE=RES|CURRENTPARTID=1|LOCATION.X={x}|LOCATION.Y=100")
    };
    let pin = |owner: usize, number: u8, x: i64, turn: u8| {
        format!("|RECORD=2|OWNERINDEX={owner}|OWNERPARTID=1|ELECTRICAL=4|PINCONGLOMERATE={turn}|PINLENGTH=10|LOCATION.X={x}|LOCATION.Y=100|DESIGNATOR={number}")
    };
    let records = [
        part(100),
        pin(0, 1, 100, 2),
        pin(0, 2, 120, 0),
        "|RECORD=34|OWNERINDEX=0|TEXT=R1".to_owned(),
        "|RECORD=41|OWNERINDEX=0|NAME=Comment|TEXT==Value".to_owned(),
        "|RECORD=41|OWNERINDEX=0|NAME=Value|TEXT=10k".to_owned(),
        part(200),
        pin(6, 1, 200, 2),
        pin(6, 2, 220, 0),
        "|RECORD=34|OWNERINDEX=6|TEXT=R2".to_owned(),
        "|RECORD=27|LOCATIONCOUNT=2|X1=130|Y1=100|X2=190|Y2=100".to_owned(),
        "|RECORD=17|LOCATION.X=90|LOCATION.Y=100|TEXT=GND".to_owned(),
        "|RECORD=27|LOCATIONCOUNT=2|X1=230|Y1=100|X2=300|Y2=100".to_owned(),
        "|RECORD=25|LOCATION.X=250|LOCATION.Y=100|TEXT=OUT".to_owned(),
        "|RECORD=18|LOCATION.X=300|LOCATION.Y=100|WIDTH=40|NAME=OUT".to_owned(),
        "|RECORD=22|LOCATION.X=10|LOCATION.Y=10".to_owned(),
    ];
    let borrowed: Vec<&str> = records.iter().map(String::as_str).collect();
    sheet(&borrowed)
}

fn nets(import: &SchematicImport) -> Vec<(String, Vec<String>)> {
    let s: &Schematic = &import.schematic;
    let mut out: Vec<(String, Vec<String>)> = s
        .nets
        .values()
        .map(|n: &SchematicNet| {
            let mut pins: Vec<String> = n
                .pins
                .iter()
                .map(|p| format!("{}.{}", s.parts[&p.part].refdes, s.pin_number(*p).unwrap()))
                .collect();
            pins.sort();
            (n.name.clone(), pins)
        })
        .collect();
    out.sort();
    out
}

fn owned(name: &str, pins: &[&str]) -> (String, Vec<String>) {
    (
        name.to_owned(),
        pins.iter().map(|p| (*p).to_owned()).collect(),
    )
}

#[test]
fn a_sheet_is_a_schematic_with_its_parts_and_nets() {
    let bytes = two_resistors();
    let import = read_schdoc(&bytes, "two", &Limits::default()).unwrap();
    assert_eq!(import.counts.parts, 2);
    assert_eq!(import.counts.pins, 4);
    assert_eq!(import.counts.wires, 2);
    assert_eq!(
        nets(&import),
        vec![
            owned("GND", &["R1.1"]),
            owned("N$1", &["R1.2", "R2.1"]),
            owned("OUT", &["R2.2"]),
        ]
    );
    let s = &import.schematic;
    let r1 = s.parts.values().find(|p| p.refdes == "R1").unwrap();
    assert_eq!(r1.value, "10k");
    assert_eq!(
        s.pin_kinds.len(),
        s.symbols.values().map(|x| x.pins.len()).sum::<usize>()
    );
    assert!(s.is_consistent(), "{:?}", s.validate());
    assert_eq!(
        import.findings.iter().map(|f| f.code).collect::<Vec<_>>(),
        vec![LEFT_OUT]
    );
    let again = read_schdoc(&bytes, "two", &Limits::default()).unwrap();
    assert_eq!(again, import);
    let text = import.schematic.to_bytes().unwrap();
    assert_eq!(Schematic::from_bytes(&text).unwrap(), import.schematic);
}

#[test]
fn an_end_of_a_wire_or_a_junction_in_the_middle_of_a_wire_connects_and_a_crossing_does_not() {
    let part = "|RECORD=1|LIBREFERENCE=TP|CURRENTPARTID=1|LOCATION.X=0|LOCATION.Y=0";
    let pin = |owner: usize, x: i64, y: i64| {
        format!("|RECORD=2|OWNERINDEX={owner}|PINCONGLOMERATE=0|PINLENGTH=0|LOCATION.X={x}|LOCATION.Y={y}|DESIGNATOR=1")
    };
    let wire = |x1: i64, y1: i64, x2: i64, y2: i64| {
        format!("|RECORD=27|LOCATIONCOUNT=2|X1={x1}|Y1={y1}|X2={x2}|Y2={y2}")
    };
    let named = |owner: usize, name: &str| format!("|RECORD=34|OWNERINDEX={owner}|TEXT={name}");
    let mut records = Vec::new();
    for (i, (name, x, y)) in [("A", 0, 100), ("B", 50, 0), ("C", 100, 50), ("D", 0, 50)]
        .into_iter()
        .enumerate()
    {
        records.push(part.to_owned());
        records.push(pin(i * 3, x, y));
        records.push(named(i * 3, name));
    }
    // a long wire from A; B ends on its middle; C to D crosses B without a junction
    records.push(wire(0, 100, 100, 100));
    records.push(wire(50, 0, 50, 100));
    records.push(wire(100, 50, 0, 50));
    let borrowed: Vec<&str> = records.iter().map(String::as_str).collect();
    let import = read_schdoc(&sheet(&borrowed), "t", &Limits::default()).unwrap();
    assert_eq!(
        nets(&import),
        vec![owned("N$1", &["A.1", "B.1"]), owned("N$2", &["C.1", "D.1"])]
    );
    records.push("|RECORD=29|LOCATION.X=50|LOCATION.Y=50".to_owned());
    let borrowed: Vec<&str> = records.iter().map(String::as_str).collect();
    let import = read_schdoc(&sheet(&borrowed), "t", &Limits::default()).unwrap();
    assert_eq!(
        nets(&import),
        vec![owned("N$1", &["A.1", "B.1", "C.1", "D.1"])]
    );
}

#[test]
fn a_part_that_is_not_placed_and_a_record_that_is_not_read_are_counted() {
    let records = [
        "|RECORD=1|LIBREFERENCE=OPA|CURRENTPARTID=1|PARTCOUNT=3|LOCATION.X=0|LOCATION.Y=0",
        "|RECORD=34|OWNERINDEX=0|TEXT=U1",
        "|RECORD=13|LOCATION.X=0|LOCATION.Y=0",
        "|RECORD=215|LOCATION.X=0|LOCATION.Y=0",
    ];
    let import = read_schdoc(&sheet(&records), "t", &Limits::default()).unwrap();
    let mut left: Vec<(&str, usize)> = import
        .findings
        .iter()
        .filter(|f| f.code == LEFT_OUT)
        .map(|f| (f.what, f.count))
        .collect();
    left.sort_unstable();
    assert_eq!(
        left,
        vec![
            (
                "a part of a package that is not on the sheet, with its pins",
                1
            ),
            ("a record of a kind that is not read", 1),
        ]
    );
}

#[test]
fn the_parts_of_one_package_are_one_part_and_a_shared_reference_is_numbered() {
    let part = |id: u8, y: i64| {
        format!("|RECORD=1|LIBREFERENCE=OPA|CURRENTPARTID={id}|LOCATION.X=0|LOCATION.Y={y}")
    };
    let pin = |owner: usize, of: u8, number: u8, y: i64| {
        format!("|RECORD=2|OWNERINDEX={owner}|OWNERPARTID={of}|LOCATION.X=0|LOCATION.Y={y}|DESIGNATOR={number}")
    };
    let records = [
        part(1, 0),
        pin(0, 1, 1, 0),
        pin(0, 2, 7, 10),
        "|RECORD=34|OWNERINDEX=0|TEXT=U1".to_owned(),
        part(2, 100),
        pin(4, 1, 1, 100),
        pin(4, 2, 7, 110),
        "|RECORD=34|OWNERINDEX=4|TEXT=U1".to_owned(),
        part(1, 200),
        "|RECORD=34|OWNERINDEX=8|TEXT=U1".to_owned(),
    ];
    let borrowed: Vec<&str> = records.iter().map(String::as_str).collect();
    let import = read_schdoc(&sheet(&borrowed), "u", &Limits::default()).unwrap();
    let mut references: Vec<&str> = import
        .schematic
        .parts
        .values()
        .map(|p| p.refdes.as_str())
        .collect();
    references.sort_unstable();
    assert_eq!(references, vec!["U1", "U1_2"]);
    assert_eq!(import.counts.pins, 2);
    assert!(import.findings.iter().any(|f| f.code == APPROXIMATED));
}

#[test]
fn a_damaged_or_foreign_sheet_is_refused_with_its_code() {
    let limits = Limits::default();
    let other = compound(&[("FileHeader", text("|HEADER=Something else"))]);
    for bytes in [other, compound(&[("Other", vec![1])])] {
        let e = read_schdoc(&bytes, "x", &limits).unwrap_err();
        assert_eq!(e.code, codes::NOT_PCBDOC);
    }
    let e = read_schdoc(
        &sheet(&["|RECORD=29|LOCATION.X=999999999999"]),
        "x",
        &limits,
    )
    .unwrap_err();
    assert_eq!(e.code, codes::BAD_RECORD);
    let few = Limits {
        max_objects: 2,
        ..limits
    };
    let e = read_schdoc(&two_resistors(), "x", &few).unwrap_err();
    assert_eq!(e.code, codes::TOO_LARGE);
    let slow = Limits {
        max_crossing_tests: 4,
        ..limits
    };
    let e = read_schdoc(&two_resistors(), "x", &slow).unwrap_err();
    assert_eq!(e.code, codes::TOO_LARGE);
    let bytes = two_resistors();
    for cut in (0..bytes.len()).step_by(97) {
        let _ = read_schdoc(&bytes[..cut], "x", &limits);
    }
}
