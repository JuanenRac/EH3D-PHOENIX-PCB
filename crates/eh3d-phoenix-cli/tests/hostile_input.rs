// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/hostile_input.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Hostile input: the files of the corpus and of the examples are changed by a generator of
//! pseudo-random numbers with a fixed seed (cut, repeat a piece, change bytes, put extreme
//! numbers, nest deeply) and every changed file is given to the readers that take such a file. A
//! reader may refuse a file. It may never panic and it may never take longer than the limit.
//!
//! The seed, the number of changed files for each reader and the limits are in
//! `config/fuzz.cfg`; the same seed always makes the same files, on every computer.

#[path = "../../eh3d-phoenix-altium/tests/builder/mod.rs"]
#[allow(dead_code)]
mod altium_builder;
#[path = "../../eh3d-phoenix-eaglebin/tests/builder/board.rs"]
#[allow(dead_code)]
mod binary_board_builder;
#[path = "../../eh3d-phoenix-eaglebin/tests/builder/mod.rs"]
#[allow(dead_code)]
mod binary_library_builder;

use std::collections::BTreeMap;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eh3d_phoenix_board::Board;
use eh3d_phoenix_corpus::suite::facts::id_source;
use eh3d_phoenix_corpus::suite::rng::XorShift;
use eh3d_phoenix_route::live::RuleContext;
use eh3d_phoenix_route::settings::RouteSettings;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The contents of `config/fuzz.cfg`.
#[derive(Debug, PartialEq, Eq)]
struct Settings {
    seed: u64,
    iterations: usize,
    max_input_bytes: usize,
    max_seconds_per_input: u64,
}

/// Reads the settings: `key = value` lines, comments and blank lines; every key once and no
/// other key.
fn parse_settings(text: &str) -> Result<Settings, String> {
    let mut found: BTreeMap<String, u64> = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {}: no '='", n + 1))?;
        let key = key.trim();
        if ![
            "seed",
            "iterations",
            "max_input_bytes",
            "max_seconds_per_input",
        ]
        .contains(&key)
        {
            return Err(format!("line {}: unknown key {key}", n + 1));
        }
        let value: u64 = value
            .trim()
            .parse()
            .map_err(|_| format!("line {}: {key} is not a whole number", n + 1))?;
        if found.insert(key.to_owned(), value).is_some() {
            return Err(format!("line {}: {key} twice", n + 1));
        }
    }
    let get = |key: &str| {
        found
            .get(key)
            .copied()
            .ok_or_else(|| format!("{key} is missing"))
    };
    let to_usize =
        |key: &str| usize::try_from(get(key)?).map_err(|_| format!("{key} is too large"));
    let settings = Settings {
        seed: get("seed")?,
        iterations: to_usize("iterations")?,
        max_input_bytes: to_usize("max_input_bytes")?,
        max_seconds_per_input: get("max_seconds_per_input")?,
    };
    if settings.iterations == 0
        || settings.max_input_bytes == 0
        || settings.max_seconds_per_input == 0
    {
        return Err(
            "iterations, max_input_bytes and max_seconds_per_input must be above 0".to_owned(),
        );
    }
    Ok(settings)
}

fn settings() -> Settings {
    let text = fs::read_to_string(root().join("config/fuzz.cfg")).unwrap();
    parse_settings(&text).unwrap()
}

// ---------------------------------------------------------------------------------------------
// the generator of changed files

const EXTREMES: [&str; 14] = [
    "9223372036854775807",
    "-9223372036854775808",
    "4294967296",
    "-1",
    "0",
    "1073741824",
    "-1073741825",
    "99999999999999999999999999",
    "1e999",
    "-1e999",
    "NaN",
    "0.00000000000000001",
    "65536",
    "340282366920938463463374607431768211455",
];

const OPENERS: [&str; 6] = ["(", "<a>", "[", "{", "<x a=\"", "(("];

fn insert_at(data: &mut Vec<u8>, at: usize, piece: &[u8]) {
    let at = at.min(data.len());
    let tail = data.split_off(at);
    data.extend_from_slice(piece);
    data.extend_from_slice(&tail);
}

/// One to three changes of `seed`, chosen and placed by `rng`; the result is cut to `cap` bytes.
fn mutate(rng: &mut XorShift, seed: &[u8], cap: usize) -> Vec<u8> {
    let mut data = seed.to_vec();
    for _ in 0..1 + rng.index(3) {
        let len = data.len();
        match rng.index(7) {
            0 => {
                // cut the file somewhere
                let at = rng.index(len + 1);
                data.truncate(at);
            }
            1 => {
                // repeat a piece of the file several times at another place
                if len > 0 {
                    let from = rng.index(len);
                    let count = 1 + rng.index((len - from).min(4096));
                    let piece = data[from..from + count].to_vec();
                    let at = rng.index(len + 1);
                    for _ in 0..1 + rng.index(8) {
                        insert_at(&mut data, at, &piece);
                    }
                }
            }
            2 => {
                // change a few bytes
                for _ in 0..1 + rng.index(8) {
                    if !data.is_empty() {
                        let at = rng.index(data.len());
                        data[at] = u8::try_from(rng.index(256)).unwrap_or(0);
                    }
                }
            }
            3 => {
                // put an extreme number
                let piece = format!(" {} ", EXTREMES[rng.index(EXTREMES.len())]);
                let at = rng.index(len + 1);
                insert_at(&mut data, at, piece.as_bytes());
            }
            4 => {
                // nest deeply
                let piece = OPENERS[rng.index(OPENERS.len())].repeat(100 + rng.index(4000));
                let at = rng.index(len + 1);
                insert_at(&mut data, at, piece.as_bytes());
            }
            5 => {
                // leave out a piece
                if len > 0 {
                    let from = rng.index(len);
                    let count = 1 + rng.index((len - from).min(512));
                    data.drain(from..from + count);
                }
            }
            _ => {
                // an extreme number in the place of a number of the file
                let start = rng.index(len.max(1)).min(len);
                if let Some(rel) = data[start..].iter().position(|b| b.is_ascii_digit()) {
                    let from = start + rel;
                    let mut to = from;
                    while to < data.len() && (data[to].is_ascii_digit() || data[to] == b'.') {
                        to += 1;
                    }
                    let tail = data.split_off(to);
                    data.truncate(from);
                    data.extend_from_slice(EXTREMES[rng.index(EXTREMES.len())].as_bytes());
                    data.extend_from_slice(&tail);
                }
            }
        }
    }
    data.truncate(cap);
    data
}

// ---------------------------------------------------------------------------------------------
// the seeds: the files of the repository, in a fixed order

type Seed = (String, Vec<u8>);

fn collect(folder: &Path, base: &Path, out: &mut Vec<Seed>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, base, out);
            continue;
        }
        let name = path
            .strip_prefix(base)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/")
            .to_lowercase();
        if name.contains("expect") || name.ends_with(".expected") {
            continue;
        }
        if let Ok(bytes) = fs::read(&path) {
            if bytes.len() <= 256 * 1024 {
                out.push((name, bytes));
            }
        }
    }
}

fn all_seeds() -> Vec<Seed> {
    let base = root();
    let mut out = Vec::new();
    for folder in ["tests/corpus", "tests/dxf", "examples", "config"] {
        collect(&base.join(folder), &base, &mut out);
    }
    out.sort();
    out
}

struct Context {
    board: Board,
}

struct Reader {
    name: &'static str,
    /// The seeds are the files whose name ends in one of these and holds `within`.
    suffixes: &'static [&'static str],
    within: &'static str,
    /// Seeds that are made here because the repository has no file of the kind.
    extra: Vec<Seed>,
    run: fn(&[u8], &Context),
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn reader(
    name: &'static str,
    suffixes: &'static [&'static str],
    run: fn(&[u8], &Context),
) -> Reader {
    Reader {
        name,
        suffixes,
        within: "",
        extra: Vec::new(),
        run,
    }
}

fn readers() -> Vec<Reader> {
    let mut list = vec![
        reader("eagle xml", &[".brd", ".sch", ".lbr"], |b, _| {
            let _ = eh3d_phoenix_eagle::read_bytes(b, &eh3d_phoenix_eagle::Limits::default());
        }),
        reader("eagle board", &[".brd"], |b, _| {
            let mut ids = id_source(1);
            let _ = eh3d_phoenix_eagle_board::read_board(&text(b), &mut ids);
        }),
        reader("eagle schematic", &[".sch"], |b, _| {
            let mut ids = id_source(1);
            let _ = eh3d_phoenix_eagle_board::read_schematic(&text(b), &BTreeMap::new(), &mut ids);
        }),
        reader("eagle deep check", &[".brd", ".sch", ".lbr"], |b, _| {
            let _ = eh3d_phoenix_eagle_deep::check_eagle(
                &text(b),
                &eh3d_phoenix_eagle_deep::LayerMap::default(),
            );
        }),
        reader("library editor", &[".lbr"], |b, _| {
            let _ = eh3d_phoenix_libedit::read_library(b, &eh3d_phoenix_eagle::Limits::default());
        }),
        reader("kicad board", &[".kicad_pcb"], |b, _| {
            let mut ids = id_source(1);
            let _ = eh3d_phoenix_kicad::read_pcb(
                b,
                &eh3d_phoenix_kicad::KicadSettings::default(),
                &mut ids,
            );
        }),
        reader("kicad schematic", &[".kicad_sch"], |b, _| {
            let mut ids = id_source(1);
            let _ = eh3d_phoenix_kicad::read_schematic(
                b,
                &eh3d_phoenix_kicad::KicadSettings::default(),
                &mut ids,
            );
        }),
        reader("kicad footprint", &[".kicad_mod"], |b, _| {
            let mut ids = id_source(1);
            let _ = eh3d_phoenix_kicad::read_footprint(
                b,
                &eh3d_phoenix_kicad::KicadSettings::default(),
                &mut ids,
            );
        }),
        reader("kicad symbols", &[".kicad_sym"], |b, _| {
            let mut ids = id_source(1);
            let _ = eh3d_phoenix_kicad::read_symbol_library(
                b,
                &eh3d_phoenix_kicad::KicadSettings::default(),
                &mut ids,
            );
        }),
        reader("kicad project", &[".kicad_pro"], |b, _| {
            let _ =
                eh3d_phoenix_kicad::read_project(b, &eh3d_phoenix_kicad::KicadSettings::default());
        }),
        reader("gerber and excellon", &[".gtl", ".gbr", ".drl"], |b, _| {
            let _ = eh3d_phoenix_gerber::import_file(
                "x.gtl",
                b,
                &eh3d_phoenix_gerber::ImportSettings::default(),
            );
        }),
        reader("dxf", &[".dxf"], |b, _| {
            let _ = eh3d_phoenix_dxf::read_dxf(&text(b), &eh3d_phoenix_dxf::DxfSettings::default());
        }),
        reader("board json", &[".board.json"], |b, _| {
            if let Ok(board) = Board::from_bytes(b) {
                let _ = board.validate();
            }
        }),
        reader("autorouter session", &[".ses"], |b, ctx| {
            let mut ids = id_source(1_000_000);
            let _ = eh3d_phoenix_route::import_ses(
                &ctx.board,
                &RuleContext::default(),
                &RouteSettings::default(),
                &text(b),
                &mut ids,
            );
        }),
        reader("spice netlist", &[".cir"], |b, _| {
            let settings = eh3d_phoenix_sim::SimSettings::default();
            if let Ok(netlist) = eh3d_phoenix_sim::parse(&text(b), &settings) {
                if let Ok(circuit) = eh3d_phoenix_sim::Circuit::compile(&netlist, &settings) {
                    let _ = eh3d_phoenix_sim::operating_point(&circuit, &settings);
                }
            }
        }),
        reader("script", &[".phs"], |b, _| {
            let settings = eh3d_phoenix_script::ScriptSettings::default();
            let source = text(b);
            let _ = eh3d_phoenix_script::parse_script(&source, &settings);
            let _ = eh3d_phoenix_script::check_text(&source, &settings);
            let _ = eh3d_phoenix_script::analyse_text("x.phs", &source, &settings);
        }),
        reader("settings files", &[".cfg"], |b, _| {
            let source = text(b);
            let _ = eh3d_phoenix_kicad::KicadSettings::parse(&source);
            let _ = eh3d_phoenix_gerber::ImportSettings::parse(&source);
            let _ = eh3d_phoenix_dxf::DxfSettings::parse(&source);
            let _ = eh3d_phoenix_sim::SimSettings::parse(&source);
            let _ = eh3d_phoenix_script::ScriptSettings::parse(&source);
            let _ = eh3d_phoenix_parts::PartsSettings::parse(&source);
            let _ = eh3d_phoenix_ipclib::IpcSettings::parse(&source);
            let _ = eh3d_phoenix_eagle_deep::LayerMap::parse(&source);
            let _ = eh3d_phoenix_eagle_deep::DruFile::parse(&source);
        }),
    ];
    let mut families = reader("footprint family", &[".json"], |b, _| {
        let _ = eh3d_phoenix_ipclib::Family::parse(&text(b));
    });
    families.within = "ipc_families";
    list.push(families);

    let mut parts_csv = reader("parts csv", &[], |b, _| {
        let _ = eh3d_phoenix_parts::parse_csv(
            &text(b),
            "x.csv",
            &eh3d_phoenix_parts::PartsSettings::default(),
        );
    });
    parts_csv.extra = vec![(
        "parts.csv".to_owned(),
        b"mpn,manufacturer,value\nRC0603FR-0710KL,Yageo,10k\n,,\n".to_vec(),
    )];
    list.push(parts_csv);

    let mut parts_json = reader("parts json", &[], |b, _| {
        let _ = eh3d_phoenix_parts::parse_json(
            &text(b),
            "x.json",
            &eh3d_phoenix_parts::PartsSettings::default(),
        );
    });
    parts_json.extra = vec![(
        "parts.json".to_owned(),
        format!(
            "{{\"format\":\"{}\",\"parts\":[{{\"mpn\":\"A\",\"manufacturer\":\"B\"}}]}}",
            eh3d_phoenix_parts::FORMAT
        )
        .into_bytes(),
    )];
    list.push(parts_json);

    let mut touchstone = reader("touchstone", &[], |b, _| {
        let _ = eh3d_phoenix_rf::Touchstone::parse(
            &text(b),
            2,
            &eh3d_phoenix_rf::RfSettings::default(),
        );
    });
    touchstone.extra = vec![(
        "two_port.s2p".to_owned(),
        b"! a thru\n# GHZ S MA R 50\n1.0 0.01 -30 1.0 90 0.01 60 0.02 -20\n2.0 0.02 -40 0.9 80 0.02 50 0.03 -10\n"
            .to_vec(),
    )];
    list.push(touchstone);

    let mut dru = reader("design rules of eagle", &[], |b, _| {
        let _ = eh3d_phoenix_eagle_deep::DruFile::parse(&text(b));
    });
    dru.extra = vec![(
        "rules.dru".to_owned(),
        b"description[en] = test\nlayerSetup = (1*16)\nmdWireWire = 6mil\nrvPadTop = 0.25\n"
            .to_vec(),
    )];
    list.push(dru);

    let mut zip = reader("fabrication package", &[], |b, _| {
        let _ = eh3d_phoenix_export::zipfile::read_zip(b);
        let _ = eh3d_phoenix_export::fabpack::verify_pack(b);
    });
    let entries = vec![
        ("a.gbr".to_owned(), b"G04 a*\nM02*\n".to_vec()),
        ("manifest.json".to_owned(), b"{}".to_vec()),
    ];
    zip.extra = vec![(
        "pack.zip".to_owned(),
        eh3d_phoenix_export::zipfile::write_zip(&entries).unwrap(),
    )];
    list.push(zip);
    list.extend(more_readers());
    list.extend(altium_readers());
    list.extend(mechanical_readers());
    list
}

// ---------------------------------------------------------------------------------------------
// the documents of Altium: compound files written here

fn altium_readers() -> Vec<Reader> {
    let mut list = Vec::new();

    let mut board = reader("altium board", &[], |b, _| {
        let limits = eh3d_phoenix_altium::Limits::default();
        let _ = eh3d_phoenix_altium::read_pcbdoc(b, "x", &limits);
    });
    board.extra = vec![(
        "board.pcbdoc".to_owned(),
        altium_builder::small_board("TOP"),
    )];
    list.push(board);

    let mut footprints = reader("altium footprint library", &[], |b, _| {
        let limits = eh3d_phoenix_altium::Limits::default();
        let _ = eh3d_phoenix_altium::read_pcblib(b, "x", &limits);
    });
    // a header block, the library stream and one footprint with a name and one pad record
    let block = |bytes: &[u8]| -> Vec<u8> {
        let mut out = u32::try_from(bytes.len()).unwrap().to_le_bytes().to_vec();
        out.extend_from_slice(bytes);
        out
    };
    let short = |s: &str| -> Vec<u8> {
        let mut out = vec![u8::try_from(s.len()).unwrap()];
        out.extend_from_slice(s.as_bytes());
        out
    };
    let mut footprint = block(&short("R"));
    footprint.extend(altium_builder::pad(
        "1",
        1,
        0xFFFF,
        0xFFFF,
        (0.0, 0.0),
        (40.0, 40.0),
    ));
    footprints.extra = vec![(
        "footprints.pcblib".to_owned(),
        altium_builder::compound(&[
            ("FileHeader", block(&short("PCB 6.0 Binary Library File"))),
            ("Library/Data", vec![0; 8]),
            ("R/Data", footprint),
            ("R/Parameters", vec![0; 4]),
        ]),
    )];
    list.push(footprints);

    let records = |header: &str, lines: &[&str]| -> Vec<u8> {
        let mut stream = altium_builder::text(header);
        for line in lines {
            stream.extend(altium_builder::text(line));
        }
        stream
    };
    let mut sheet = reader("altium schematic", &[], |b, _| {
        let limits = eh3d_phoenix_altium::Limits::default();
        let _ = eh3d_phoenix_altium::read_schdoc(b, "x", &limits);
    });
    sheet.extra = vec![(
        "sheet.schdoc".to_owned(),
        altium_builder::compound(&[(
            "FileHeader",
            records(
                "|HEADER=Protel for Windows - Schematic Capture Binary File Version 5.0",
                &[
                    "|RECORD=1|LIBREFERENCE=RES|CURRENTPARTID=1|LOCATION.X=100|LOCATION.Y=100",
                    "|RECORD=2|OWNERINDEX=0|OWNERPARTID=1|PINCONGLOMERATE=2|PINLENGTH=10|LOCATION.X=100|LOCATION.Y=100|DESIGNATOR=1",
                    "|RECORD=34|OWNERINDEX=0|TEXT=R1",
                    "|RECORD=27|LOCATIONCOUNT=2|X1=90|Y1=100|X2=60|Y2=100",
                    "|RECORD=25|LOCATION.X=60|LOCATION.Y=100|TEXT=IN",
                ],
            ),
        )]),
    )];
    list.push(sheet);

    let mut symbols = reader("altium symbol library", &[], |b, _| {
        let limits = eh3d_phoenix_altium::Limits::default();
        let _ = eh3d_phoenix_altium::schlib::read(b, &limits);
    });
    symbols.extra = vec![(
        "symbols.schlib".to_owned(),
        altium_builder::compound(&[
            (
                "FileHeader",
                records(
                    "|HEADER=Protel for Windows - Schematic Library Editor Binary File Version 5.0",
                    &[],
                ),
            ),
            (
                "RES/Data",
                records(
                    "|RECORD=1|LIBREFERENCE=RES|PARTCOUNT=2",
                    &["|RECORD=2|OWNERPARTID=1|PINLENGTH=10|LOCATION.X=0|LOCATION.Y=0|DESIGNATOR=1"],
                ),
            ),
        ]),
    )];
    list.push(symbols);
    list
}

// ---------------------------------------------------------------------------------------------
// the readers of the assembly: models, outlines of enclosures and their tables

fn mechanical_readers() -> Vec<Reader> {
    let mut list = Vec::new();

    let mut step = reader("step model", &[], |b, _| {
        let settings = eh3d_phoenix_assembly3d::AssemblySettings::default();
        let _ = eh3d_phoenix_assembly3d::read_step(&text(b), settings.max_step_entities);
    });
    let outline = [
        (0, 0),
        (20_000_000, 0),
        (20_000_000, 10_000_000),
        (0, 10_000_000),
    ];
    let holes = [
        eh3d_phoenix_assembly3d::Hole {
            at: (3_000_000, 3_000_000),
            diameter_nm: 2_000_000,
            slot: None,
        },
        eh3d_phoenix_assembly3d::Hole {
            at: (10_000_000, 5_000_000),
            diameter_nm: 1_000_000,
            slot: Some([(9_000_000, 5_000_000), (11_000_000, 5_000_000)]),
        },
    ];
    step.extra = vec![(
        "board.step".to_owned(),
        eh3d_phoenix_assembly3d::board_step(&outline, 1_600_000, &holes).into_bytes(),
    )];
    list.push(step);

    let mut outline2d = reader("outline of an enclosure", &[], |b, ctx| {
        let mut board = ctx.board.clone();
        let _ = eh3d_phoenix_assembly3d::take::take_outline(&mut board, b);
    });
    outline2d.extra = vec![(
        "outline.json".to_owned(),
        br#"{"artifact":"outline2d","version":2,"units":"nm","outline":[[0,0],[20000000,0],[20000000,10000000]],"cutouts":[[[1,1],[9,1],[9,9]]],"keepouts":[{"kind":"via","height":5,"outline":[[1,1],[9,1],[9,9]]}]}"#
            .to_vec(),
    )];
    list.push(outline2d);

    let mut models = reader("model table", &[], |b, _| {
        let _ = eh3d_phoenix_assembly3d::ModelTable::parse(&text(b), 10_000);
    });
    models.extra = vec![(
        "models.csv".to_owned(),
        b"footprint,model,rotation\nR0603,box:1.6x0.8x0.45,0\nPIN,pin.step,90\n".to_vec(),
    )];
    list.push(models);

    let mut enclosure = reader("enclosure description", &[], |b, _| {
        let _ = eh3d_phoenix_assembly3d::EnclosureSpec::parse(&text(b));
        let _ = eh3d_phoenix_assembly3d::AssemblySettings::parse(&text(b));
    });
    enclosure.extra = vec![(
        "enclosure.cfg".to_owned(),
        b"# a box\ninner = 100 x 80\nheight = 25\ncontour_layer = case\nclearance = 0.5\n".to_vec(),
    )];
    list.push(enclosure);
    list
}

// ---------------------------------------------------------------------------------------------
// the readers of the binary and archive formats, whose seeds are made here

/// A file of a tar archive as ODB++ jobs have them.
fn tar_header(path: &str, size: usize) -> [u8; 512] {
    let mut h = [0u8; 512];
    h[..path.len()].copy_from_slice(path.as_bytes());
    h[100..107].copy_from_slice(b"0000644");
    h[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
    h[156] = b'0';
    h[257..262].copy_from_slice(b"ustar");
    h[148..156].copy_from_slice(b"        ");
    let sum: u64 = h.iter().map(|b| u64::from(*b)).sum();
    h[148..155].copy_from_slice(format!("{sum:07o}").as_bytes());
    h[155] = 0;
    h
}

fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (path, data) in files {
        out.extend(tar_header(path, data.len()));
        out.extend(*data);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.extend([0u8; 1024]);
    out
}

const ODB_MATRIX: &str = "STEP {\n COL=1\n NAME=pcb\n}\nLAYER {\n ROW=1\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=top\n POLARITY=POSITIVE\n}\nLAYER {\n ROW=2\n CONTEXT=BOARD\n TYPE=DRILL\n NAME=drill\n}\n";
const ODB_FEATURES: &str = "UNITS=MM\n$0 r150\nL 1 1 5 1 0 P 0\nP 2 2 0 P 0 0\n";
const IPC_FILE: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<IPC-2581 revision=\"C\" xmlns=\"http://webstds.ipc.org/2581\">\n <Content roleRef=\"Owner\"><FunctionMode mode=\"FULL\" level=\"1\"/><StepRef name=\"b\"/></Content>\n <Ecad name=\"b\"><CadHeader units=\"MICRON\"/><CadData>\n  <Layer name=\"TOP\" layerFunction=\"SIGNAL\" side=\"TOP\" polarity=\"POSITIVE\"/>\n  <Layer name=\"DRL\" layerFunction=\"DRILL\" side=\"ALL\" polarity=\"POSITIVE\"/>\n  <Step name=\"b\" type=\"BOARD\">\n   <Component refDes=\"R1\" packageRef=\"P\" layerRef=\"TOP\" part=\"X\" mountType=\"SMT\"><Xform rotation=\"0\"/><Location x=\"1000\" y=\"2000\"/></Component>\n   <LogicalNet name=\"N1\"><PinRef componentRef=\"R1\" pin=\"1\"/></LogicalNet>\n   <LayerFeature layerRef=\"DRL\"><Set><Hole name=\"H1\" diameter=\"300\" platingStatus=\"PLATED\" x=\"10\" y=\"20\"/></Set></LayerFeature>\n  </Step>\n </CadData></Ecad>\n</IPC-2581>\n";
const LEGACY_BOARD: &str = "PCBNEW-BOARD Version 1 date Mon 01 Jan 2000\n$GENERAL\nLayerCount 2\nNmodule 3\n$EndGENERAL\n$MODULE a\n$EndMODULE a\n$EndBOARD\n";
const LEGACY_NET: &str = "(export (version D)\n  (design (source top.sch) (tool \"Eeschema\"))\n  (components\n    (comp (ref R1) (value 10k) (footprint Resistor_SMD:R_0603) (libsource (lib Device) (part R)) (sheetpath (names /) (tstamps /)) (tstamp 5A000001)))\n  (nets\n    (net (code 1) (name \"/IN\") (node (ref R1) (pin 1)) (node (ref U9) (pin 2)))))\n";
const ULP_PROGRAM: &str = "#usage \"a test\"\nint n = 0;\nstring s = \"x\";\nreal r = 1.5;\nvoid f(int a) { n += a; }\nif (board) board(B) { B.elements(E) { n++; } }\noutput(\"x.txt\", \"wt\") { printf(\"%d %s\\n\", n, s); }\n";

fn more_readers() -> Vec<Reader> {
    let mut list = Vec::new();

    let mut binary_library = reader("eagle binary library", &[], |b, _| {
        let _ = eh3d_phoenix_eaglebin::read_binary_library(
            b,
            &eh3d_phoenix_eaglebin::Limits::default(),
        );
        let _ = eh3d_phoenix_eaglebin::looks_binary(b);
    });
    binary_library.extra = vec![(
        "binary.lbr".to_owned(),
        binary_library_builder::sample().bytes(),
    )];
    list.push(binary_library);

    let mut binary_board = reader("eagle binary board", &[], |b, _| {
        let _ =
            eh3d_phoenix_eaglebin::read_binary_board(b, &eh3d_phoenix_eaglebin::Limits::default());
    });
    binary_board.extra = vec![(
        "binary.brd".to_owned(),
        binary_board_builder::BoardFile::new((4, 16)).bytes(),
    )];
    list.push(binary_board);

    let mut odb = reader("odb++ archive", &[], |b, _| {
        let limits = eh3d_phoenix_gerber::odb_archive::ArchiveLimits::default();
        let _ = eh3d_phoenix_gerber::odb_archive::read_odb_archive(b, &limits);
        let _ = eh3d_phoenix_gerber::odb_archive::read_odb_package(b, &limits);
    });
    odb.extra = vec![(
        "job.tar".to_owned(),
        tar(&[
            ("job/matrix/matrix", ODB_MATRIX.as_bytes()),
            (
                "job/misc/info",
                b"JOB_NAME=demo\nODB_VERSION_MAJOR=8\nUNITS=MM\n",
            ),
            ("job/steps/pcb/stephdr", b"UNITS=MM\n"),
            (
                "job/steps/pcb/profile",
                b"UNITS=MM\nS P 0\nOB 0 0 I\nOS 40 0\nOS 40 20\nOS 0 20\nOE\nSE\n",
            ),
            ("job/steps/pcb/layers/top/features", ODB_FEATURES.as_bytes()),
        ]),
    )];
    list.push(odb);

    let mut odb_files = reader("odb++ layer files", &[], |b, _| {
        let units = None;
        let _ = eh3d_phoenix_gerber::parse_matrix(b, &eh3d_phoenix_gerber::OdbLimits::default());
        let _ = eh3d_phoenix_gerber::parse_features(b, units, &Default::default());
        let _ = eh3d_phoenix_gerber::parse_components(b, units, &Default::default());
        let _ = eh3d_phoenix_gerber::parse_netlist(b, units, &Default::default());
        let _ = eh3d_phoenix_gerber::parse_tools(b, units, &Default::default());
        let _ =
            eh3d_phoenix_gerber::parse_zones(b, units, &Default::default(), &Default::default());
    });
    odb_files.extra = vec![
        ("matrix".to_owned(), ODB_MATRIX.as_bytes().to_vec()),
        ("features".to_owned(), ODB_FEATURES.as_bytes().to_vec()),
    ];
    list.push(odb_files);

    let mut ipc = reader("ipc-2581 file", &[], |b, _| {
        let _ = eh3d_phoenix_ipc2581::read_bytes(b, &eh3d_phoenix_ipc2581::ReadOptions::default());
    });
    ipc.extra = vec![("board.xml".to_owned(), IPC_FILE.as_bytes().to_vec())];
    list.push(ipc);

    let mut ipc_zip = reader("ipc-2581 archive", &[], |b, _| {
        let _ = eh3d_phoenix_ipc2581::read_archive(
            b,
            &eh3d_phoenix_ipc2581::ReadOptions::default(),
            &eh3d_phoenix_ipc2581::ZipLimits::default(),
        );
    });
    ipc_zip.extra = vec![(
        "board.zip".to_owned(),
        eh3d_phoenix_export::zipfile::write_zip(&[(
            "board.xml".to_owned(),
            IPC_FILE.as_bytes().to_vec(),
        )])
        .unwrap(),
    )];
    list.push(ipc_zip);

    let mut legacy = reader("kicad legacy board and netlist", &[], |b, _| {
        let settings = eh3d_phoenix_kicad::KicadSettings::default();
        let _ = eh3d_phoenix_kicad::legacy_brd::check_legacy_board(b, &settings);
        let _ = eh3d_phoenix_kicad::legacy_net::read_legacy_netlist(b, &settings);
    });
    legacy.extra = vec![
        ("old.brd".to_owned(), LEGACY_BOARD.as_bytes().to_vec()),
        ("old.net".to_owned(), LEGACY_NET.as_bytes().to_vec()),
    ];
    list.push(legacy);

    let mut ulp = reader("ulp program", &[], |b, _| {
        let _ = eh3d_phoenix_ulp::parse(&text(b), &eh3d_phoenix_ulp::UlpSettings::default());
    });
    ulp.extra = vec![("program.ulp".to_owned(), ULP_PROGRAM.as_bytes().to_vec())];
    list.push(ulp);
    list
}

fn seeds_of<'a>(reader: &'a Reader, all: &'a [Seed]) -> Vec<&'a Seed> {
    let mut out: Vec<&Seed> = all
        .iter()
        .filter(|(name, _)| {
            reader.suffixes.iter().any(|s| name.ends_with(s)) && name.contains(reader.within)
        })
        .collect();
    out.extend(reader.extra.iter());
    out
}

fn context() -> Context {
    let bytes = fs::read(root().join("tests/corpus/route/mini_pair.board.json")).unwrap();
    Context {
        board: Board::from_bytes(&bytes).unwrap(),
    }
}

fn message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "a panic without a message".to_owned()
    }
}

/// Runs `reader` on `input`; the problem found, if any.
fn try_once(reader: &Reader, input: &[u8], ctx: &Context, limit: Duration) -> Option<String> {
    let started = Instant::now();
    let result = catch_unwind(AssertUnwindSafe(|| (reader.run)(input, ctx)));
    let took = started.elapsed();
    match result {
        Err(payload) => Some(format!("panic: {}", message(payload.as_ref()))),
        Ok(()) if took > limit => Some(format!("took {} s", took.as_secs())),
        Ok(()) => None,
    }
}

#[test]
fn no_reader_panics_or_takes_too_long_on_a_changed_file_of_the_corpus() {
    let settings = settings();
    let all = all_seeds();
    assert!(all.len() > 100, "{} seed files", all.len());
    let ctx = context();
    let limit = Duration::from_secs(settings.max_seconds_per_input);
    let mut problems: Vec<String> = Vec::new();
    let mut tried = 0usize;
    for reader in readers() {
        let seeds = seeds_of(&reader, &all);
        assert!(
            !seeds.is_empty(),
            "no seed file for the reader {}",
            reader.name
        );
        // the files as they are
        for (name, bytes) in &seeds {
            tried += 1;
            if let Some(problem) = try_once(&reader, bytes, &ctx, limit) {
                problems.push(format!("{} on {name} as it is: {problem}", reader.name));
            }
        }
        // the changed files: the generator starts again for every reader, so adding a reader
        // does not change the files that the others get
        let mut rng = XorShift::new(settings.seed);
        for i in 0..settings.iterations {
            let (name, bytes) = seeds[i % seeds.len()];
            let changed = mutate(&mut rng, bytes, settings.max_input_bytes);
            tried += 1;
            if let Some(problem) = try_once(&reader, &changed, &ctx, limit) {
                problems.push(format!(
                    "{} on {name}, change {i} ({} bytes): {problem}",
                    reader.name,
                    changed.len()
                ));
            }
        }
    }
    assert!(tried > 2000, "{tried} files tried");
    assert!(
        problems.is_empty(),
        "{} problems, the first ones: {:#?}",
        problems.len(),
        &problems[..problems.len().min(10)]
    );
}

#[test]
fn the_generator_makes_the_same_files_for_the_same_seed_and_other_files_for_another() {
    let seed = b"(kicad_pcb (version 1) (net 0 \"\") (gr_line (start 1 2) (end 3 4)))".to_vec();
    let make = |s: u64| -> Vec<Vec<u8>> {
        let mut rng = XorShift::new(s);
        (0..20).map(|_| mutate(&mut rng, &seed, 1 << 20)).collect()
    };
    assert_eq!(make(7), make(7));
    assert_ne!(make(7), make(8));
    // the cap is respected
    let mut rng = XorShift::new(3);
    for _ in 0..50 {
        assert!(mutate(&mut rng, &seed, 64).len() <= 64);
    }
}

#[test]
fn the_settings_of_the_test_are_strict_and_the_shipped_ones_are_read() {
    let shipped = settings();
    assert!(shipped.iterations >= 100);
    assert!(shipped.max_input_bytes >= 1 << 16);
    let good = "seed = 1\niterations = 2\nmax_input_bytes = 3\nmax_seconds_per_input = 4\n";
    assert_eq!(
        parse_settings(good).unwrap(),
        Settings {
            seed: 1,
            iterations: 2,
            max_input_bytes: 3,
            max_seconds_per_input: 4,
        }
    );
    for bad in [
        "seed = 1\niterations = 2\nmax_input_bytes = 3\n",
        "seed = 1\nseed = 2\niterations = 2\nmax_input_bytes = 3\nmax_seconds_per_input = 4\n",
        "seed = 1\niterations = two\nmax_input_bytes = 3\nmax_seconds_per_input = 4\n",
        "seed = 1\niterations = 2\nmax_input_bytes = 3\nmax_seconds_per_input = 4\nextra = 1\n",
        "seed = 1\niterations = 0\nmax_input_bytes = 3\nmax_seconds_per_input = 4\n",
        "seed 1\n",
    ] {
        assert!(parse_settings(bad).is_err(), "{bad}");
    }
}

// ---------------------------------------------------------------------------------------------
// the same seeds cut at fixed places and repeated, made here and never kept

/// The pieces that were added to the corpus for the newer readers and writers: they must be seeds
/// of the readers that take them.
const NEWER_SEEDS: [&str; 14] = [
    "tests/corpus/kicad/outline_cutouts.kicad_pcb",
    "tests/corpus/kicad/outline_poly_hole.kicad_pcb",
    "tests/corpus/kicad/pad_shapes.kicad_pcb",
    "tests/corpus/kicad/zones_keepout.kicad_pcb",
    "tests/corpus/kicad/bus_entries.kicad_sch",
    "tests/corpus/kicad/sheets_hier.kicad_sch",
    "tests/corpus/eagle/restrict_and_pad_shapes.brd",
    "tests/corpus/eagle/buses.sch",
    "tests/corpus/route/zone_cutouts.board.json",
    "tests/dxf/stadium_holes.dxf",
    "tests/dxf/empty_entities.dxf",
    "tests/dxf/rectangle_repeated_line.dxf",
    "examples/guides/bus.sch",
    "examples/guides/cutout.brd",
];

/// A seed cut at fixed places (a quarter, a half, three quarters, one byte less), twice in a row,
/// and with its first half repeated in the middle. Nothing here is random, so every computer
/// tries the same files.
fn variants(seed: &[u8], cap: usize) -> Vec<Vec<u8>> {
    let len = seed.len();
    let mut out: Vec<Vec<u8>> = Vec::new();
    for cut in [len / 4, len / 2, len * 3 / 4, len.saturating_sub(1)] {
        out.push(seed[..cut].to_vec());
    }
    let mut twice = seed.to_vec();
    twice.extend_from_slice(seed);
    out.push(twice);
    let half = len / 2;
    let mut repeated = seed[..half].to_vec();
    repeated.extend_from_slice(&seed[..half]);
    repeated.extend_from_slice(&seed[half..]);
    out.push(repeated);
    for v in &mut out {
        v.truncate(cap);
    }
    out
}

#[test]
fn the_newer_pieces_of_the_corpus_and_the_guides_are_seeds_of_their_readers() {
    let all = all_seeds();
    for wanted in NEWER_SEEDS {
        assert!(
            all.iter().any(|(name, _)| name == wanted),
            "{wanted} is not among the seeds"
        );
    }
    let list = readers();
    let seeds_for = |reader: &str| -> Vec<String> {
        let reader = list.iter().find(|r| r.name == reader).unwrap();
        seeds_of(reader, &all)
            .into_iter()
            .map(|(name, _)| name.clone())
            .collect()
    };
    assert!(seeds_for("dxf").contains(&"tests/dxf/stadium_holes.dxf".to_owned()));
    assert!(
        seeds_for("kicad board").contains(&"tests/corpus/kicad/zones_keepout.kicad_pcb".to_owned())
    );
    assert!(seeds_for("kicad schematic")
        .contains(&"tests/corpus/kicad/bus_entries.kicad_sch".to_owned()));
    assert!(seeds_for("eagle schematic").contains(&"tests/corpus/eagle/buses.sch".to_owned()));
    assert!(
        seeds_for("board json").contains(&"tests/corpus/route/zone_cutouts.board.json".to_owned())
    );
}

#[test]
fn no_reader_panics_or_takes_too_long_on_a_seed_cut_at_fixed_places_or_repeated() {
    let settings = settings();
    let all = all_seeds();
    let ctx = context();
    let limit = Duration::from_secs(settings.max_seconds_per_input);
    let mut problems: Vec<String> = Vec::new();
    let mut tried = 0usize;
    for reader in readers() {
        for (name, bytes) in seeds_of(&reader, &all) {
            for (n, variant) in variants(bytes, settings.max_input_bytes)
                .into_iter()
                .enumerate()
            {
                tried += 1;
                if let Some(problem) = try_once(&reader, &variant, &ctx, limit) {
                    problems.push(format!(
                        "{} on {name}, variant {n} ({} bytes): {problem}",
                        reader.name,
                        variant.len()
                    ));
                }
            }
        }
    }
    assert!(tried > 1000, "{tried} files tried");
    assert!(
        problems.is_empty(),
        "{} problems, the first ones: {:#?}",
        problems.len(),
        &problems[..problems.len().min(10)]
    );
}

#[test]
fn the_variants_are_the_same_every_time_and_stay_inside_the_cap() {
    let seed = b"(kicad_pcb (version 1) (net 0 \"\") (gr_line (start 1 2) (end 3 4)))";
    let first = variants(seed, 1 << 20);
    assert_eq!(first, variants(seed, 1 << 20));
    assert_eq!(first.len(), 6);
    // a quarter, a half, three quarters, one byte less, twice, the first half repeated
    let len = seed.len();
    assert_eq!(first[0], seed[..len / 4]);
    assert_eq!(first[1], seed[..len / 2]);
    assert_eq!(first[2], seed[..len * 3 / 4]);
    assert_eq!(first[3], seed[..len - 1]);
    assert_eq!(first[4].len(), 2 * len);
    assert_eq!(first[5].len(), len + len / 2);
    for v in variants(seed, 10) {
        assert!(v.len() <= 10);
    }
    // an empty seed gives six empty files and no panic
    assert!(variants(b"", 8).iter().all(Vec::is_empty));
}
