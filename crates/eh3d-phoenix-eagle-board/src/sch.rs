// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/src/sch.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Writing a schematic as an EAGLE XML file (`.sch`).
//!
//! The file embeds the library of [`crate::write_library`] (packages for the footprints of the
//! board, symbols and device sets for the symbols of the schematic), one `part` for every part, and
//! one `sheet` for every sheet with the instances of the parts placed on it and the nets with their
//! pin references and wires. A wire belongs to the net of the pins it reaches, directly or through
//! other wires. A schematic without sheets is written as one sheet that holds every net.
//!
//! Not kept: the name and size of a sheet, the ids, the net list of a pin that has no part. What is
//! not kept is reported (`PHOENIX-EAGLE-020`, `PHOENIX-EAGLE-021`). No EAGLE has opened the file.

use std::collections::{BTreeMap, BTreeSet};

use eh3d_diagnostic::Severity;
use eh3d_phoenix_board::{Board, Id};
use eh3d_phoenix_eagle::write_document;
use eh3d_phoenix_eagle::xml::{parse, Element, Limits};
use eh3d_phoenix_schematic::{NetPin, Schematic};

use crate::codes::{self, ITEM_LEFT_OUT, ITEM_SIMPLIFIED};
use crate::decimal;
use crate::layers::{assign, name_of};
use crate::library::{symbol_names, write_library};
use crate::writer::{el, package_names, Written, LIBRARY};

const VERSION: &str = "9.6.2";

fn rot_text(micro_degrees: i64) -> String {
    format!("R{}", decimal(micro_degrees.rem_euclid(360_000_000)))
}

/// The length of the stub of a bus entry and of a bus that has no entry, in nanometres.
const BUS_STUB_NM: i64 = 2_540_000;

/// Whether a bus can be written as an EAGLE bus: a vector name such as `D[0..7]`.
fn is_vector_bus(spec: &str) -> bool {
    spec.contains('[')
        && !spec.contains(['{', '}', ':', ','])
        && eh3d_phoenix_schematic::expand_spec(spec, &BTreeMap::new()).is_ok()
}

fn bus_wire(
    a: eh3d_phoenix_model::Point,
    b: eh3d_phoenix_model::Point,
    width: &str,
    layer: &str,
) -> Element {
    el(
        "wire",
        vec![
            ("x1", decimal(a.x_nm.get())),
            ("y1", decimal(a.y_nm.get())),
            ("x2", decimal(b.x_nm.get())),
            ("y2", decimal(b.y_nm.get())),
            ("width", width.to_owned()),
            ("layer", layer.to_owned()),
        ],
        Vec::new(),
    )
}

/// The `bus` element of a bus, a line from its anchor through the point of each of its entries,
/// and one short net for each entry, named as its member, that starts at the point of the entry
/// (the reader takes the entry from the end of a net that touches the bus).
fn write_bus(
    schematic: &Schematic,
    id: Id,
    bus: &eh3d_phoenix_schematic::Bus,
) -> (Element, Vec<Element>) {
    let entries: Vec<&eh3d_phoenix_schematic::BusEntry> = schematic
        .bus_entries
        .values()
        .filter(|e| e.bus == id)
        .collect();
    let mut points = vec![bus.at];
    points.extend(bus.path.iter().copied());
    for entry in &entries {
        if points.last() != Some(&entry.at) {
            points.push(entry.at);
        }
    }
    let mut wires: Vec<Element> = points
        .windows(2)
        .map(|w| bus_wire(w[0], w[1], "0.762", "92"))
        .collect();
    if wires.is_empty() {
        if let Ok(end) = eh3d_phoenix_model::Point::from_nm(
            bus.at.x_nm.get().saturating_add(BUS_STUB_NM),
            bus.at.y_nm.get(),
        ) {
            wires.push(bus_wire(bus.at, end, "0.762", "92"));
        }
    }
    let bus_element = el(
        "bus",
        vec![("name", bus.spec.clone())],
        vec![el("segment", Vec::new(), wires)],
    );
    let stubs = entries
        .iter()
        .filter_map(|entry| {
            let end = eh3d_phoenix_model::Point::from_nm(
                entry.at.x_nm.get().saturating_add(BUS_STUB_NM),
                entry.at.y_nm.get(),
            )
            .ok()?;
            Some(el(
                "net",
                vec![("name", entry.member.clone()), ("class", "0".to_owned())],
                vec![el(
                    "segment",
                    Vec::new(),
                    vec![bus_wire(entry.at, end, "0.1524", "91")],
                )],
            ))
        })
        .collect();
    (bus_element, stubs)
}

/// Writes `schematic` as an EAGLE schematic file; `board` supplies the footprints of the library.
pub fn write_schematic(board: &Board, schematic: &Schematic) -> Written {
    let library = write_library(board, schematic);
    let mut diagnostics = library.diagnostics;
    let read_back = parse(&library.text, &Limits::default())
        .map_err(|e| e.to_string())
        .and_then(|root| {
            root.child("drawing")
                .and_then(|d| d.child("library"))
                .cloned()
                .ok_or_else(|| "it has no library element".to_owned())
        });
    // without the library the parts would point to one that is not in the file: an error
    let mut library_element = read_back.unwrap_or_else(|why| {
        diagnostics.push(codes::diagnostic(
            codes::UNREADABLE,
            Severity::Error,
            &format!(
                "the library of the schematic cannot be read back, and it is left empty: {why}"
            ),
        ));
        Element::default()
    });
    library_element
        .attrs
        .push(("name".to_owned(), LIBRARY.to_owned()));

    // a vector bus (`D[0..7]`) is written as a bus; a group or an alias has no form in EAGLE
    let writable_buses: BTreeSet<Id> = schematic
        .buses
        .iter()
        .filter(|(_, bus)| is_vector_bus(&bus.spec))
        .map(|(id, _)| *id)
        .collect();
    let left_out_buses = schematic.buses.len() - writable_buses.len();
    if left_out_buses > 0 {
        diagnostics.push(codes::diagnostic(
            ITEM_LEFT_OUT,
            Severity::Warning,
            &format!("{left_out_buses} bus(es) that are groups or aliases are not written"),
        ));
    }

    let mut ignored = Vec::new();
    let package_of = package_names(board, &mut ignored);
    let symbol_of = symbol_names(schematic, &mut ignored);

    // parts
    let mut parts = Vec::new();
    for part in schematic.parts.values() {
        let Some(deviceset) = symbol_of.get(&part.symbol) else {
            diagnostics.push(codes::diagnostic(
                ITEM_LEFT_OUT,
                Severity::Warning,
                &format!("part {} has no symbol", part.refdes),
            ));
            continue;
        };
        let device = part
            .footprint
            .and_then(|f| package_of.get(&f))
            .cloned()
            .unwrap_or_default();
        parts.push(el(
            "part",
            vec![
                ("name", part.refdes.clone()),
                ("library", LIBRARY.to_owned()),
                ("deviceset", deviceset.clone()),
                ("device", device),
                ("value", part.value.clone()),
            ],
            Vec::new(),
        ));
    }

    // the sheets: the model's, or one that holds everything
    let sheet_ids: Vec<Option<Id>> = if schematic.sheets.is_empty() {
        vec![None]
    } else {
        schematic.sheets.keys().map(|s| Some(*s)).collect()
    };
    if !schematic.sheets.is_empty() {
        diagnostics.push(codes::diagnostic(
            ITEM_SIMPLIFIED,
            Severity::Info,
            "the names and sizes of the sheets are not written",
        ));
    }
    let on_sheet = |placement_sheet: Option<Id>, sheet: Option<Id>| -> bool {
        match sheet {
            None => true,
            Some(s) => placement_sheet == Some(s),
        }
    };

    // the net of each pin and of each point of a wire
    let net_of_pin: BTreeMap<NetPin, Id> = schematic
        .nets
        .iter()
        .flat_map(|(nid, n)| n.pins.iter().map(move |p| (*p, *nid)))
        .collect();
    let positions = schematic.pin_positions();
    type Key = (Id, i64, i64);
    let key =
        |sheet: Id, p: eh3d_phoenix_model::Point| -> Key { (sheet, p.x_nm.get(), p.y_nm.get()) };
    let mut point_net: BTreeMap<Key, Id> = BTreeMap::new();
    for (pin, sheet, at) in &positions {
        if let Some(net) = net_of_pin.get(pin) {
            point_net.insert(key(*sheet, *at), *net);
        }
    }
    let mut wire_net: BTreeMap<Id, Id> = BTreeMap::new();
    loop {
        let mut changed = false;
        for (wid, wire) in &schematic.wires {
            if wire_net.contains_key(wid) {
                continue;
            }
            let found = wire
                .path
                .iter()
                .find_map(|p| point_net.get(&key(wire.sheet, *p)).copied());
            if let Some(net) = found {
                wire_net.insert(*wid, net);
                for p in &wire.path {
                    point_net.insert(key(wire.sheet, *p), net);
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for (wid, _) in schematic
        .wires
        .iter()
        .filter(|(wid, _)| !wire_net.contains_key(wid))
    {
        diagnostics.push(codes::diagnostic(
            ITEM_LEFT_OUT,
            Severity::Warning,
            &format!("wire {wid} reaches no pin of a net"),
        ));
    }

    let mut sheets = Vec::new();
    for sheet in &sheet_ids {
        let mut instances = Vec::new();
        // the parts of this sheet: those placed on it, or every part when there are no sheets
        let placed_here: BTreeSet<Id> = schematic
            .parts
            .iter()
            .filter(|(_, part)| on_sheet(part.placement.map(|p| p.sheet), *sheet))
            .map(|(pid, _)| *pid)
            .collect();
        for part in schematic.parts.values() {
            if let Some(place) = part.placement {
                if on_sheet(Some(place.sheet), *sheet) {
                    instances.push(el(
                        "instance",
                        vec![
                            ("part", part.refdes.clone()),
                            ("gate", "G$1".to_owned()),
                            ("x", decimal(place.at.x_nm.get())),
                            ("y", decimal(place.at.y_nm.get())),
                            ("rot", rot_text(place.rotation.get())),
                        ],
                        Vec::new(),
                    ));
                }
            }
        }
        let mut nets = Vec::new();
        for (nid, net) in &schematic.nets {
            let mut children = Vec::new();
            for pin in &net.pins {
                let Some(part) = schematic.parts.get(&pin.part) else {
                    continue;
                };
                if !placed_here.contains(&pin.part) {
                    continue;
                }
                let Some(number) = schematic.pin_number(*pin) else {
                    continue;
                };
                children.push(el(
                    "pinref",
                    vec![
                        ("part", part.refdes.clone()),
                        ("gate", "G$1".to_owned()),
                        ("pin", number.to_owned()),
                    ],
                    Vec::new(),
                ));
            }
            for (wid, wire) in &schematic.wires {
                if wire_net.get(wid) != Some(nid) || !on_sheet(Some(wire.sheet), *sheet) {
                    continue;
                }
                for w in wire.path.windows(2) {
                    children.push(el(
                        "wire",
                        vec![
                            ("x1", decimal(w[0].x_nm.get())),
                            ("y1", decimal(w[0].y_nm.get())),
                            ("x2", decimal(w[1].x_nm.get())),
                            ("y2", decimal(w[1].y_nm.get())),
                            ("width", "0.1524".to_owned()),
                            ("layer", "91".to_owned()),
                        ],
                        Vec::new(),
                    ));
                }
            }
            if children.is_empty() {
                continue;
            }
            nets.push(el(
                "net",
                vec![("name", net.name.clone()), ("class", "0".to_owned())],
                vec![el("segment", Vec::new(), children)],
            ));
        }
        let mut busses = Vec::new();
        for (bid, bus) in &schematic.buses {
            if !writable_buses.contains(bid) || !on_sheet(Some(bus.sheet), *sheet) {
                continue;
            }
            let (bus_element, stubs) = write_bus(schematic, *bid, bus);
            busses.push(bus_element);
            nets.extend(stubs);
        }
        sheets.push(el(
            "sheet",
            Vec::new(),
            vec![
                el("plain", Vec::new(), Vec::new()),
                el("instances", Vec::new(), instances),
                el("busses", Vec::new(), busses),
                el("nets", Vec::new(), nets),
            ],
        ));
    }

    let (numbers, _) = assign(board);
    let mut used: BTreeSet<u32> = numbers.values().copied().collect();
    used.extend([91, 93, 94, 95, 96]);
    let layers: Vec<Element> = used
        .iter()
        .map(|n| {
            el(
                "layer",
                vec![
                    ("number", n.to_string()),
                    ("name", name_of(*n)),
                    ("color", "1".to_owned()),
                    ("fill", "1".to_owned()),
                    ("visible", "yes".to_owned()),
                    ("active", "yes".to_owned()),
                ],
                Vec::new(),
            )
        })
        .collect();
    let schematic_element = el(
        "schematic",
        Vec::new(),
        vec![
            el("libraries", Vec::new(), vec![library_element]),
            el("attributes", Vec::new(), Vec::new()),
            el("variantdefs", Vec::new(), Vec::new()),
            el(
                "classes",
                Vec::new(),
                vec![el(
                    "class",
                    vec![
                        ("number", "0".to_owned()),
                        ("name", "default".to_owned()),
                        ("width", "0".to_owned()),
                        ("drill", "0".to_owned()),
                    ],
                    Vec::new(),
                )],
            ),
            el("parts", Vec::new(), parts),
            el("sheets", Vec::new(), sheets),
        ],
    );
    let root = el(
        "eagle",
        vec![("version", VERSION.to_owned())],
        vec![el(
            "drawing",
            Vec::new(),
            vec![
                el("settings", Vec::new(), Vec::new()),
                el("layers", Vec::new(), layers),
                schematic_element,
            ],
        )],
    );
    Written {
        text: write_document(&root),
        diagnostics,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eh3d_phoenix_board::{Footprint, Layer, LayerKind, Pad, PadShape};
    use eh3d_phoenix_eagle::{read_bytes, DocumentKind};
    use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};
    use eh3d_phoenix_schematic::{Part, Pin, Placement, SchematicNet, Sheet, Symbol, Wire};

    fn id(n: u16) -> Id {
        ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
    }
    fn pt(x: i64, y: i64) -> Point {
        Point::from_nm(x, y).unwrap()
    }

    /// Two resistors of one footprint on one sheet, joined by a wire through a middle point.
    fn fixture() -> (Board, Schematic) {
        let (top, fp) = (id(1), id(2));
        let mut board = Board::default();
        board.layers.insert(
            top,
            Layer {
                name: "Top".into(),
                kind: LayerKind::Copper,
                side: None,
            },
        );
        let mut pads = BTreeMap::new();
        for (pid, number) in [(id(3), "1"), (id(4), "2")] {
            pads.insert(
                pid,
                Pad {
                    number: number.into(),
                    shape: PadShape::Circle {
                        diameter: Nm::new(800_000).unwrap(),
                    },
                    at: pt(0, 0),
                    rotation: Udeg::ZERO,
                    drill: None,
                    layers: vec![top],
                    roundness: 0,
                    plated: true,
                    slot: None,
                    margins: Default::default(),
                    copper: None,
                },
            );
        }
        board.footprints.insert(
            fp,
            Footprint {
                name: "R0805".into(),
                pads,
            },
        );
        let (sym, pin1, pin2, sheet) = (id(10), id(11), id(12), id(13));
        let mut s = Schematic::default();
        let mut pins = BTreeMap::new();
        pins.insert(
            pin1,
            Pin {
                number: "1".into(),
                at: Some(pt(-2_540_000, 0)),
            },
        );
        pins.insert(
            pin2,
            Pin {
                number: "2".into(),
                at: Some(pt(2_540_000, 0)),
            },
        );
        s.symbols.insert(
            sym,
            Symbol {
                name: "R".into(),
                pins,
            },
        );
        s.sheets.insert(
            sheet,
            Sheet {
                name: "S1".into(),
                width: Nm::new(297_000_000).unwrap(),
                height: Nm::new(210_000_000).unwrap(),
            },
        );
        for (pid, refdes, x) in [(id(20), "R1", 20_000_000), (id(21), "R2", 40_000_000)] {
            s.parts.insert(
                pid,
                Part {
                    refdes: refdes.into(),
                    value: "10k".into(),
                    symbol: sym,
                    footprint: Some(fp),
                    placement: Some(Placement {
                        sheet,
                        at: pt(x, 20_000_000),
                        rotation: Udeg::ZERO,
                    }),
                },
            );
        }
        let mut net_pins = vec![
            NetPin {
                part: id(20),
                pin: pin2,
            },
            NetPin {
                part: id(21),
                pin: pin1,
            },
        ];
        net_pins.sort();
        s.nets.insert(
            id(30),
            SchematicNet {
                name: "N1".into(),
                pins: net_pins,
            },
        );
        s.wires.insert(
            id(31),
            Wire {
                sheet,
                path: vec![
                    pt(22_540_000, 20_000_000),
                    pt(30_000_000, 20_000_000),
                    pt(37_460_000, 20_000_000),
                ],
            },
        );
        (board, s)
    }

    #[test]
    fn the_schematic_reads_back_with_its_parts_sheets_and_nets() {
        let (board, s) = fixture();
        let written = write_schematic(&board, &s);
        let reading = read_bytes(written.text.as_bytes(), &Limits::default());
        let summary = reading.summary.expect("an EAGLE document");
        assert_eq!(summary.kind, DocumentKind::Schematic);
        assert_eq!(summary.parts, 2);
        assert_eq!(summary.sheets, 1);
        assert_eq!(summary.nets, 1);
        assert_eq!(summary.routed_items, 1);
        assert_eq!(summary.embedded_libraries, 1);
        assert!(reading
            .diagnostics
            .iter()
            .all(|d| d.severity != Severity::Error));
        // the wire is two pieces in the net, and both pins are referenced
        assert_eq!(written.text.matches("<wire ").count(), 2);
        assert_eq!(written.text.matches("<pinref ").count(), 2);
        assert_eq!(written.text.matches("<instance ").count(), 2);
    }

    #[test]
    fn the_types_of_the_pins_come_back_through_the_file_and_untyped_pins_stay_untyped() {
        let (board, mut s) = fixture();
        let pins: Vec<Id> = s
            .symbols
            .values()
            .flat_map(|sy| sy.pins.keys().copied())
            .collect();
        assert!(pins.len() >= 2);
        // the first pin gets a type, the others do not
        s.pin_kinds
            .insert(pins[0], eh3d_phoenix_schematic::PinKind::PowerOut);
        let text = write_schematic(&board, &s).text;
        let footprints: BTreeMap<String, Id> = board
            .footprints
            .iter()
            .map(|(fid, f)| (f.name.clone(), *fid))
            .collect();
        let mut n = 2000u16;
        let mut ids = move || {
            n += 1;
            id(n)
        };
        let read = crate::read_schematic(&text, &footprints, &mut ids).unwrap();
        assert_eq!(read.schematic.pin_kinds.len(), 1);
        let kind = read.schematic.pin_kinds.values().next().copied();
        assert_eq!(kind, Some(eh3d_phoenix_schematic::PinKind::PowerOut));
        let typed: Vec<&str> = read
            .schematic
            .symbols
            .values()
            .flat_map(|sy| sy.pins.iter())
            .filter(|(pid, _)| read.schematic.pin_kinds.contains_key(*pid))
            .map(|(_, p)| p.number.as_str())
            .collect();
        let original = s
            .symbols
            .values()
            .flat_map(|sy| sy.pins.get(&pins[0]))
            .next();
        assert_eq!(typed, [original.map(|p| p.number.as_str()).unwrap_or("")]);
    }

    #[test]
    fn the_schematic_comes_back_identical_through_the_file() {
        let (board, s) = fixture();
        let text = write_schematic(&board, &s).text;
        let footprints: BTreeMap<String, Id> = board
            .footprints
            .iter()
            .map(|(fid, f)| (f.name.clone(), *fid))
            .collect();
        let mut n = 1000u16;
        let mut ids = move || {
            n += 1;
            id(n)
        };
        let read = crate::read_schematic(&text, &footprints, &mut ids).unwrap();
        assert_eq!(
            crate::schematic_signature(&read.schematic),
            crate::schematic_signature(&s)
        );
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
        // the read schematic is consistent and has the drawn wire as one wire of two pieces
        assert!(
            read.schematic.is_consistent(),
            "{:?}",
            read.schematic.validate()
        );
        assert_eq!(read.schematic.wires.len(), 1);
        // and writing it again gives the same file
        assert_eq!(write_schematic(&board, &read.schematic).text, text);
    }

    #[test]
    fn a_file_that_is_not_a_schematic_is_an_error_and_damaged_text_never_panics() {
        let mut n = 2000u16;
        let mut ids = move || {
            n += 1;
            id(n)
        };
        let none = BTreeMap::new();
        for bad in ["not xml", "<eagle><drawing/></eagle>", "<other/>"] {
            let e = crate::read_schematic(bad, &none, &mut ids).unwrap_err();
            assert_eq!(e.code.as_deref(), Some(crate::UNREADABLE));
        }
        let (board, s) = fixture();
        let text = write_schematic(&board, &s).text;
        for cut in (0..text.len()).step_by(89) {
            if text.is_char_boundary(cut) {
                let _ = crate::read_schematic(&text[..cut], &none, &mut ids);
            }
        }
    }

    #[test]
    fn the_same_schematic_gives_the_same_text() {
        let (board, s) = fixture();
        assert_eq!(
            write_schematic(&board, &s).text,
            write_schematic(&board, &s).text
        );
    }

    #[test]
    fn a_wire_that_reaches_no_net_is_left_out_with_a_warning() {
        let (board, mut s) = fixture();
        let sheet = id(13);
        s.wires.insert(
            id(32),
            Wire {
                sheet,
                path: vec![pt(1_000_000, 1_000_000), pt(2_000_000, 1_000_000)],
            },
        );
        let written = write_schematic(&board, &s);
        assert_eq!(written.text.matches("<wire ").count(), 2);
        assert!(written.diagnostics.iter().any(|d| {
            d.code.as_deref() == Some(crate::ITEM_LEFT_OUT) && d.severity == Severity::Warning
        }));
    }

    #[test]
    fn a_schematic_without_sheets_is_written_as_one_sheet() {
        let (board, mut s) = fixture();
        s.sheets.clear();
        s.wires.clear();
        for part in s.parts.values_mut() {
            part.placement = None;
        }
        let written = write_schematic(&board, &s);
        let summary = read_bytes(written.text.as_bytes(), &Limits::default())
            .summary
            .unwrap();
        assert_eq!((summary.sheets, summary.parts), (1, 2));
        assert_eq!(written.text.matches("<pinref ").count(), 2);
        assert_eq!(written.text.matches("<instance ").count(), 0);
    }

    fn bus(spec: &str, at: Point) -> eh3d_phoenix_schematic::Bus {
        eh3d_phoenix_schematic::Bus {
            sheet: id(13),
            at,
            spec: spec.to_owned(),
            path: Vec::new(),
        }
    }

    #[test]
    fn a_group_bus_is_reported_as_not_written_and_a_vector_bus_is_not() {
        let (board, mut s) = fixture();
        let plain = write_schematic(&board, &s);
        assert!(plain.diagnostics.iter().all(|d| !d.message.contains("bus")));
        s.buses.insert(id(70), bus("USB{DP DM}", pt(0, 0)));
        s.buses.insert(id(71), bus("D[0..3]", pt(0, 0)));
        let written = write_schematic(&board, &s);
        assert!(written.diagnostics.iter().any(|d| {
            d.code.as_deref() == Some(crate::ITEM_LEFT_OUT)
                && d.severity == Severity::Warning
                && d.message.contains("1 bus(es) that are groups or aliases")
        }));
        assert_eq!(written.text.matches("<bus ").count(), 1);
        assert!(written.text.contains(r#"<bus name="D[0..3]">"#));
    }

    #[test]
    fn a_vector_bus_and_its_entries_are_written_and_read_back() {
        let (board, mut s) = fixture();
        s.buses
            .insert(id(70), bus("D[0..3]", pt(5_000_000, 40_000_000)));
        for (n, member, y) in [(71u16, "D1", 45_000_000), (72, "D2", 50_000_000)] {
            s.bus_entries.insert(
                id(n),
                eh3d_phoenix_schematic::BusEntry {
                    bus: id(70),
                    at: pt(5_000_000, y),
                    member: member.to_owned(),
                },
            );
        }
        let written = write_schematic(&board, &s);
        assert!(written
            .diagnostics
            .iter()
            .all(|d| d.severity != Severity::Error));
        assert_eq!(written.text.matches("<bus ").count(), 1);
        let footprints: BTreeMap<String, Id> = board
            .footprints
            .iter()
            .map(|(fid, f)| (f.name.clone(), *fid))
            .collect();
        let mut n = 3000u16;
        let mut ids = move || {
            n += 1;
            id(n)
        };
        let read = crate::read_schematic(&written.text, &footprints, &mut ids).unwrap();
        let (_, back) = read.schematic.buses.iter().next().expect("the bus");
        assert_eq!(
            (back.spec.as_str(), back.at),
            ("D[0..3]", pt(5_000_000, 40_000_000))
        );
        let mut members: Vec<(&str, Point)> = read
            .schematic
            .bus_entries
            .values()
            .map(|e| (e.member.as_str(), e.at))
            .collect();
        members.sort_by_key(|(name, _)| *name);
        assert_eq!(
            members,
            [
                ("D1", pt(5_000_000, 45_000_000)),
                ("D2", pt(5_000_000, 50_000_000))
            ]
        );
    }

    #[test]
    fn the_points_a_bus_is_drawn_through_are_written_as_its_wires() {
        let (board, mut s) = fixture();
        let mut drawn = bus("D[0..3]", pt(5_000_000, 40_000_000));
        drawn.path = vec![pt(5_000_000, 50_000_000), pt(25_000_000, 50_000_000)];
        s.buses.insert(id(70), drawn);
        let written = write_schematic(&board, &s);
        // two pieces of the line and no stub: the bus has no entry
        let bus_text = &written.text[written.text.find("<bus ").unwrap()..];
        let bus_text = &bus_text[..bus_text.find("</bus>").unwrap()];
        assert_eq!(bus_text.matches("<wire ").count(), 2, "{bus_text}");
        let mut n = 3000u16;
        let mut ids = move || {
            n += 1;
            id(n)
        };
        let read = crate::read_schematic(&written.text, &BTreeMap::new(), &mut ids).unwrap();
        let (_, back) = read.schematic.buses.iter().next().expect("the bus");
        assert_eq!(back.at, pt(5_000_000, 40_000_000));
    }

    #[test]
    fn a_bus_without_an_entry_is_written_with_a_wire_so_that_it_is_read_back() {
        let (board, mut s) = fixture();
        s.buses
            .insert(id(70), bus("A[0..1]", pt(1_000_000, 2_000_000)));
        let written = write_schematic(&board, &s);
        let mut n = 3000u16;
        let mut ids = move || {
            n += 1;
            id(n)
        };
        let read = crate::read_schematic(&written.text, &BTreeMap::new(), &mut ids).unwrap();
        assert_eq!(read.schematic.buses.len(), 1);
        assert!(read.schematic.bus_entries.is_empty());
    }
}
