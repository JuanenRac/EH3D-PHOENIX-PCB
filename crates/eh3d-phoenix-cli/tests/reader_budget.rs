// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/reader_budget.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The budget of the readers: a file just inside a limit is read, a file just over it is refused
//! with the limit and not with a panic, and both take less than the time limit of
//! `config/fuzz.cfg` (`max_seconds_per_input`). The limits are lowered for the test, so that the
//! files stay small and the test stays fast; the files are made here from fixed formulas and
//! nothing is kept.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use eh3d_phoenix_eagle::xml::{parse, Limits, NODE_BYTES};
use eh3d_phoenix_eaglebin::read_any_library;
use eh3d_phoenix_gerber::odb_archive::{read_odb_archive, ArchiveLimits};
use eh3d_phoenix_ipc2581::{read_bytes, ReadOptions};
use eh3d_phoenix_libedit::LibSettings;

/// The time limit of one input, from `config/fuzz.cfg`.
fn time_limit() -> Duration {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/fuzz.cfg");
    let text = fs::read_to_string(path).unwrap();
    let seconds = text
        .lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == "max_seconds_per_input")
        .map(|(_, v)| v.trim().parse::<u64>().unwrap())
        .unwrap();
    Duration::from_secs(seconds)
}

/// Runs `f`, checks that it took less than the time limit and gives its result.
fn timed<T>(f: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let result = f();
    assert!(started.elapsed() < time_limit(), "took too long");
    result
}

/// An XML file of `elements` empty elements in one root.
fn xml_of(elements: usize) -> String {
    let mut text = String::from("<eagle>");
    for _ in 0..elements {
        text.push_str("<a/>");
    }
    text.push_str("</eagle>");
    text
}

#[test]
fn the_eagle_xml_reader_stops_at_the_estimated_memory_and_not_before() {
    let elements = 20_000;
    let text = xml_of(elements);
    // the estimate of the whole file: its nodes (the root and the elements) and its text
    let estimate = Limits::estimated_memory(elements + 1, text.len());
    let at = Limits {
        max_memory_bytes: estimate,
        ..Limits::default()
    };
    assert!(timed(|| parse(&text, &at)).is_ok());
    let under = Limits {
        max_memory_bytes: estimate - 1,
        ..Limits::default()
    };
    let error = timed(|| parse(&text, &under)).unwrap_err();
    assert!(error.to_string().contains("estimated memory"), "{error}");
    // a node costs what the constant says, so the limit of the nodes and the one of the memory agree
    assert_eq!(Limits::estimated_memory(1, 0), NODE_BYTES);
    // the libraries have their own, lower limit, which is a setting; XML and binary
    let library = format!(
        "<eagle><drawing><library><packages>{}</packages></library></drawing></eagle>",
        "<package name=\"p\"/>".repeat(6000)
    );
    let mut binary = vec![0u8; 24 * 6000];
    binary[0] = 0x10;
    binary[4..8].copy_from_slice(&6000u32.to_le_bytes());
    binary[8] = 4;
    let tight = LibSettings {
        xml_max_memory_mb: 1,
        ..LibSettings::default()
    };
    for bytes in [library.as_bytes(), binary.as_slice()] {
        let error = timed(|| read_any_library(bytes, &tight)).unwrap_err();
        assert!(
            error.detail.contains("estimated memory") && error.detail.contains("xml_max_memory_mb"),
            "{}",
            error.detail
        );
    }
    assert!(timed(|| read_any_library(library.as_bytes(), &LibSettings::default())).is_ok());
}

#[test]
fn the_ipc2581_reader_stops_at_its_limits_without_a_panic() {
    let mut text = String::from(
        "<?xml version=\"1.0\"?><IPC-2581 revision=\"C\"><Content roleRef=\"Owner\"/><Ecad name=\"b\"><CadHeader units=\"MICRON\"/><CadData><Step name=\"b\" type=\"BOARD\">",
    );
    for n in 0..2000 {
        text.push_str(&format!(
            "<Component refDes=\"R{n}\" packageRef=\"P\" layerRef=\"TOP\" part=\"X\" mountType=\"SMT\"/>"
        ));
    }
    text.push_str("</Step></CadData></Ecad></IPC-2581>");
    let bytes = text.as_bytes();
    // inside every limit
    assert!(timed(|| read_bytes(bytes, &ReadOptions::default())).is_ok());
    // one byte over the limit of the size
    let size = ReadOptions {
        max_bytes: bytes.len() - 1,
        ..ReadOptions::default()
    };
    assert!(timed(|| read_bytes(bytes, &size)).is_err());
    // the limit of the size is exact
    let exact = ReadOptions {
        max_bytes: bytes.len(),
        ..ReadOptions::default()
    };
    assert!(timed(|| read_bytes(bytes, &exact)).is_ok());
    // far fewer elements than the file has
    let few = ReadOptions {
        max_elements: 100,
        ..ReadOptions::default()
    };
    assert!(timed(|| read_bytes(bytes, &few)).is_err());
}

/// Many stack-ups over many layers, and many references to many specifications: a reader that
/// walks all the layers for each stack-up, or all the specifications for each reference, takes
/// far longer than the time limit on this file of a few megabytes.
#[test]
fn the_ipc2581_reader_is_linear_in_layers_stackups_and_specifications() {
    const MANY: usize = 50_000;
    const STACKUPS: usize = 5_000;
    let mut text =
        String::from("<IPC-2581 revision=\"C\"><Ecad name=\"b\"><CadHeader units=\"MICRON\">");
    for n in 0..MANY {
        text.push_str(&format!("<Spec name=\"s{n}\"/>"));
    }
    text.push_str("</CadHeader><CadData>");
    for n in 0..MANY {
        text.push_str(&format!("<Layer name=\"l{n}\"/>"));
    }
    for _ in 0..STACKUPS {
        text.push_str(
            "<Stackup><StackupGroup name=\"g\"><StackupLayer layerOrGroupRef=\"g\"><SpecRef id=\"s0\"/></StackupLayer></StackupGroup></Stackup>",
        );
    }
    text.push_str("<Stackup><StackupLayer layerOrGroupRef=\"l0\">");
    for _ in 0..MANY {
        text.push_str(&format!("<SpecRef id=\"s{}\"/>", MANY - 1));
    }
    text.push_str("</StackupLayer></Stackup></CadData></Ecad></IPC-2581>");
    let doc = timed(|| read_bytes(text.as_bytes(), &ReadOptions::default())).unwrap();
    assert_eq!(doc.stackups.len(), STACKUPS + 1);
    assert!(doc.stackups[STACKUPS].layers[0].spec.is_some());
}

fn header(path: &str, size: usize) -> [u8; 512] {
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

fn tar(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (path, data) in files {
        out.extend(header(path, data.len()));
        out.extend(data);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.extend([0u8; 1024]);
    out
}

/// The reading was refused for a limit, with the code of a limit.
fn assert_limit(
    result: Result<eh3d_phoenix_gerber::odb_archive::OdbJob, eh3d_phoenix_gerber::GbrError>,
) {
    let error = result.unwrap_err();
    assert!(
        error.code == eh3d_phoenix_gerber::codes::LIMIT_EXCEEDED
            || error.code == eh3d_phoenix_gerber::codes::INPUT_TOO_LARGE,
        "{}: {}",
        error.code,
        error.detail
    );
}

#[test]
fn the_odb_archive_reader_stops_at_the_size_of_an_entry_and_of_the_input() {
    let big = vec![b'x'; 64 * 1024];
    let bytes = tar(&[
        ("job/misc/info", b"JOB_NAME=demo\n".to_vec()),
        ("job/steps/pcb/layers/top/features", big),
    ]);
    // each limit lowered under the file in turn: the file is refused with a code, never a panic
    let input = ArchiveLimits {
        max_input_bytes: bytes.len() - 1,
        ..ArchiveLimits::default()
    };
    assert_limit(timed(|| read_odb_archive(&bytes, &input)));
    let entry = ArchiveLimits {
        max_entry_bytes: 1024,
        ..ArchiveLimits::default()
    };
    assert_limit(timed(|| read_odb_archive(&bytes, &entry)));
    let total = ArchiveLimits {
        max_total_bytes: 1024,
        ..ArchiveLimits::default()
    };
    assert_limit(timed(|| read_odb_archive(&bytes, &total)));
    let entries = ArchiveLimits {
        max_entries: 1,
        ..ArchiveLimits::default()
    };
    assert_limit(timed(|| read_odb_archive(&bytes, &entries)));
}
