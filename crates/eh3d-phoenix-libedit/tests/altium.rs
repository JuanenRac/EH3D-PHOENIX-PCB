// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-libedit/tests/altium.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! A footprint library and a symbol library that the tests invent, made into an EAGLE library.

#[allow(dead_code)]
#[path = "../../eh3d-phoenix-altium/tests/builder/mod.rs"]
mod builder;

use builder::{arc, binary, compound, head, mil, pad, text, track, via};
use eh3d_phoenix_altium::libnote::LibNote;
use eh3d_phoenix_altium::{pcblib, schlib, Limits};
use eh3d_phoenix_libedit::altium::{convert, convert_files, AltiumOptions, Converted};
use eh3d_phoenix_libedit::model::{Item, Library};
use eh3d_phoenix_libedit::{read_library, save_new};

fn block(bytes: &[u8]) -> Vec<u8> {
    let mut out = (bytes.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(bytes);
    out
}

fn short(value: &str) -> Vec<u8> {
    let mut out = vec![value.len() as u8];
    out.extend_from_slice(value.as_bytes());
    out
}

/// A text of a footprint, in mils.
fn label(layer: u8, at: (f64, f64), content: &str) -> Vec<u8> {
    let mut b = head(60, layer, 0xFFFF, 0xFFFF);
    b[13..17].copy_from_slice(&mil(at.0).to_le_bytes());
    b[17..21].copy_from_slice(&mil(at.1).to_le_bytes());
    b[21..25].copy_from_slice(&mil(40.0).to_le_bytes());
    binary(5, &[&b, &short(content)])
}

/// A square solid area of a footprint, in mils.
fn region(layer: u8, at: (f64, f64), side: f64) -> Vec<u8> {
    let mut b = head(22, layer, 0xFFFF, 0xFFFF);
    let properties = b"KIND=0\0";
    b[18..22].copy_from_slice(&(properties.len() as u32).to_le_bytes());
    b.extend_from_slice(properties);
    b.extend(4u32.to_le_bytes());
    for (x, y) in [(0.0, 0.0), (side, 0.0), (side, side), (0.0, side)] {
        b.extend(f64::from(mil(at.0 + x)).to_le_bytes());
        b.extend(f64::from(mil(at.1 + y)).to_le_bytes());
    }
    binary(11, &[&b])
}

/// A library of one footprint with four pads (two of the same number) around (1000, 1000) mil.
fn footprints() -> Vec<u8> {
    let mut data = block(&short("MOD 4"));
    for (name, at) in [
        ("1", (900.0, 1100.0)),
        ("2", (900.0, 900.0)),
        ("3", (1100.0, 900.0)),
        ("3", (1100.0, 1100.0)),
    ] {
        data.extend(pad(name, 1, 0xFFFF, 0xFFFF, at, (60.0, 40.0)));
    }
    data.extend(track(33, 0xFFFF, (850.0, 850.0), (1150.0, 850.0), 10.0));
    data.extend(arc(33, (880.0, 1150.0), 10.0, (0.0, 360.0)));
    data.extend(track(71, 0xFFFF, (850.0, 850.0), (850.0, 1150.0), 2.0));
    data.extend(region(71, (850.0, 850.0), 10.0));
    data.extend(label(33, (900.0, 1200.0), ".Designator"));
    data.extend(via(0xFFFF, (1000.0, 1000.0), 20.0, 10.0));
    let streams = [
        ("FileHeader", block(&short("PCB 6.0 Binary Library File"))),
        ("Library/Data", Vec::new()),
        ("MOD 4/Data", data),
        (
            "MOD 4/Parameters",
            text("|PATTERN=MOD 4|DESCRIPTION=A module"),
        ),
    ];
    compound(&streams)
}

/// A binary pin: place of the body end and length in units of 10 mil.
fn pin(name: &str, number: &str, at: (i16, i16), length: i16, flags: u8, kind: u8) -> Vec<u8> {
    let mut b = 2u32.to_le_bytes().to_vec();
    b.push(0);
    b.extend(1i16.to_le_bytes());
    // view and the four marks, then an empty description and the formal type
    b.extend([0, 0, u8::from(name == "R\\S\\T\\"), 0, 0, 0, 1, kind, flags]);
    b.extend(length.to_le_bytes());
    b.extend(at.0.to_le_bytes());
    b.extend(at.1.to_le_bytes());
    b.extend([0; 4]);
    b.extend(short(name));
    b.extend(short(number));
    b.extend([0, 0, 0]);
    let mut out = (b.len() as u32 | 1 << 24).to_le_bytes().to_vec();
    out.extend(b);
    out
}

/// A library of one symbol with five pins on a box; one has no pad and one an odd length.
fn symbols(footprint: &str) -> Vec<u8> {
    let records = [
        text("|RECORD=1|LIBREFERENCE=MOD|PARTCOUNT=2|COMPONENTDESCRIPTION=Test module"),
        text("|RECORD=14|OWNERPARTID=1|LOCATION.X=100|LOCATION.Y=100|CORNER.X=200|CORNER.Y=200|LINEWIDTH=1|ISSOLID=T|TRANSPARENT=T"),
        text("|RECORD=4|OWNERPARTID=1|LOCATION.X=120|LOCATION.Y=150|TEXT=MOD"),
        text("|RECORD=5|OWNERPARTID=1|LOCATION.X=120|LOCATION.Y=150"),
        pin("GND", "1", (100, 180), 30, 0x3A, 7),
        pin("GND", "2", (100, 160), 30, 0x3A, 7),
        pin("IO", "3", (200, 180), 30, 0x38, 1),
        pin("R\\S\\T\\", "9", (200, 160), 30, 0x38, 0),
        pin("VDD", "3", (150, 200), 25, 0x39, 7),
        text("|RECORD=34|OWNERPARTID=1|TEXT=IC?|NAME=Designator"),
        text("|RECORD=44"),
        text(&format!(
            "|RECORD=45|OWNERINDEX=11|MODELNAME={footprint}|MODELTYPE=PCBLIB|ISCURRENT=T"
        )),
    ];
    let streams = [
        (
            "FileHeader",
            text("|HEADER=Protel for Windows - Schematic Library Editor Binary File Version 5.0"),
        ),
        ("MOD/Data", records.concat()),
    ];
    compound(&streams)
}

fn converted(footprint: &str, keep_origin: bool) -> Converted {
    let limits = Limits::default();
    let pcb = pcblib::read(&footprints(), &limits).unwrap();
    let sch = schlib::read(&symbols(footprint), &limits).unwrap();
    convert(
        Some(&pcb),
        Some(&sch),
        "test",
        &AltiumOptions { keep_origin },
    )
}

fn count(out: &Converted, note: LibNote) -> usize {
    out.notes
        .iter()
        .find(|n| n.note == note)
        .map_or(0, |n| n.count)
}

fn smd(library: &Library, name: &str) -> (i64, i64, i64, i64) {
    library.packages[0]
        .items
        .iter()
        .find_map(|i| match i {
            Item::Smd(s) if s.name == name => Some((s.x, s.y, s.dx, s.dy)),
            _ => None,
        })
        .unwrap()
}

fn pin_of<'a>(library: &'a Library, name: &str) -> &'a eh3d_phoenix_libedit::model::Pin {
    library.symbols[0]
        .pins()
        .map(|(_, p)| p)
        .find(|p| p.name == name)
        .unwrap()
}

#[test]
fn the_pads_are_centred_and_the_symbol_snapped_to_the_grid() {
    let out = converted("mod 4", false);
    let library = &out.library;
    // 100 mil left of the middle, 100 mil above it
    assert_eq!(
        smd(library, "1"),
        (-2_540_000, 2_540_000, 1_524_000, 1_016_000)
    );
    assert_eq!(
        smd(library, "3@2"),
        (2_540_000, 2_540_000, 1_524_000, 1_016_000)
    );
    assert_eq!(library.packages[0].name, "MOD_4");
    // the pin of 30 units leaving the box to the left
    let gnd = pin_of(library, "GND@1");
    assert_eq!((gnd.length.as_str(), gnd.rot.as_str()), ("long", ""));
    assert_eq!(
        (gnd.direction.as_str(), gnd.visible.as_str()),
        ("pwr", "both")
    );
    assert_eq!(gnd.x % 2_540_000, 0);
    let reset = pin_of(library, "!RST");
    assert_eq!(
        (reset.function.as_str(), reset.rot.as_str()),
        ("dot", "R180")
    );
    assert_eq!(pin_of(library, "VDD").rot, "R270");
}

#[test]
fn every_pin_is_connected_to_the_pad_of_its_number() {
    let out = converted("MOD 4", false);
    let set = &out.library.devicesets[0];
    assert_eq!((set.name.as_str(), set.prefix.as_str()), ("MOD", "IC"));
    let device = &set.devices[0];
    assert_eq!(device.package.as_deref(), Some("MOD_4"));
    let joined: Vec<(&str, &str)> = device
        .connects
        .iter()
        .map(|c| (c.pin.as_str(), c.pad.as_str()))
        .collect();
    assert_eq!(joined, [("GND@1", "1"), ("GND@2", "2"), ("IO", "3 3@2")]);
    assert_eq!(out.counts.connections, 3);
    assert_eq!((out.counts.pads, out.counts.pins), (4, 5));
}

#[test]
fn what_cannot_be_carried_is_said() {
    let out = converted("MOD 4", false);
    for (note, times) in [
        (LibNote::Via, 1),
        (LibNote::PinNoPad, 1),
        (LibNote::SharedPad, 1),
        (LibNote::PinLength, 1),
        (LibNote::PinRepeated, 2),
        (LibNote::PadRepeated, 1),
        (LibNote::Mechanical, 2),
        (LibNote::SymbolDrawing, 1),
        (LibNote::Renamed, 1),
    ] {
        assert_eq!(count(&out, note), times, "{note:?}: {:?}", out.notes);
    }
    let other = converted("SOMETHING ELSE", false);
    assert_eq!(count(&other, LibNote::NoFootprint), 1);
    // there is one of each, so they are still joined, and it is said
    assert_eq!(count(&other, LibNote::OneOfEach), 1);
}

#[test]
fn the_origin_can_be_kept() {
    let out = converted("MOD 4", true);
    assert_eq!(count(&out, LibNote::Origin), 0);
    assert_eq!(
        smd(&out.library, "2"),
        (22_860_000, 22_860_000, 1_524_000, 1_016_000)
    );
}

#[test]
fn the_library_is_saved_and_reads_back() {
    let out = converted("MOD 4", false);
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("mod.lbr");
    save_new(&out.library, None, &target).unwrap();
    let bytes = std::fs::read(&target).unwrap();
    let written = String::from_utf8(bytes.clone()).unwrap();
    for wanted in [
        "<!DOCTYPE eagle SYSTEM \"eagle.dtd\">",
        "<technology name=\"\"/>",
        "<polygon",
        "&gt;NAME",
        "<circle",
    ] {
        assert!(written.contains(wanted), "{wanted}");
    }
    let back = read_library(&bytes, &eh3d_phoenix_eagle::Limits::default()).unwrap();
    assert_eq!(back.packages.len(), 1);
    assert_eq!(back.devicesets[0].devices[0].connects.len(), 3);
}

#[test]
fn either_file_may_be_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let pcb = dir.path().join("m.PcbLib");
    let sch = dir.path().join("m.SCHLIB");
    std::fs::write(&pcb, footprints()).unwrap();
    std::fs::write(&sch, symbols("MOD 4")).unwrap();
    let limits = Limits::default();
    let options = AltiumOptions::default();
    let only_pads = convert_files(Some(&pcb), None, &limits, &options).unwrap();
    assert_eq!(
        (only_pads.counts.footprints, only_pads.counts.symbols),
        (1, 0)
    );
    let only_symbols = convert_files(None, Some(&sch), &limits, &options).unwrap();
    assert_eq!(
        (only_symbols.counts.footprints, only_symbols.counts.symbols),
        (0, 1)
    );
    assert_eq!(count(&only_symbols, LibNote::NoFootprint), 1);
    assert!(only_symbols.library.devicesets[0].devices[0]
        .package
        .is_none());
    // a file of the wrong kind is refused
    assert!(convert_files(Some(&sch), None, &limits, &options).is_err());
    assert!(convert_files(None, Some(&pcb), &limits, &options).is_err());
}

#[test]
fn a_damaged_symbol_library_is_refused_and_not_guessed() {
    let limits = Limits::default();
    let mut record = pin("A", "1", (0, 0), 30, 0x38, 4);
    record.truncate(20);
    record[..4].copy_from_slice(&(16u32 | 1 << 24).to_le_bytes());
    let bytes = compound(&[
        (
            "FileHeader",
            text("|HEADER=Protel for Windows - Schematic Library Editor Binary File Version 5.0"),
        ),
        ("A/Data", record),
    ]);
    assert!(schlib::read(&bytes, &limits).is_err());
}
