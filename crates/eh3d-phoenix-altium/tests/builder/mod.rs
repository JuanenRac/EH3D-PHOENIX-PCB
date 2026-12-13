// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/tests/builder/mod.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Writes small board documents for the tests: a compound file and its records. Everything is
//! invented here; no file of another program is used.

const SECTOR: usize = 512;
const MINI: usize = 64;
const END: u32 = 0xFFFF_FFFE;
const FAT_SECTOR: u32 = 0xFFFF_FFFD;
const NONE: u32 = 0xFFFF_FFFF;

fn put16(out: &mut [u8], at: usize, v: u16) {
    out[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn put32(out: &mut [u8], at: usize, v: u32) {
    out[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

struct Node {
    name: String,
    kind: u8,
    children: Vec<usize>,
    data: Vec<u8>,
    start: u32,
    right: u32,
}

fn node(name: &str, kind: u8) -> Node {
    Node {
        name: name.to_owned(),
        kind,
        children: Vec::new(),
        data: Vec::new(),
        start: END,
        right: NONE,
    }
}

/// A compound file (version 3) with the streams given as `Storage/Stream` or `Stream`.
pub fn compound(streams: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut nodes = vec![node("Root Entry", 5)];
    for (path, data) in streams {
        let mut parent = 0;
        let parts: Vec<&str> = path.split('/').collect();
        for (i, part) in parts.iter().enumerate() {
            let last = i + 1 == parts.len();
            let found = nodes[parent]
                .children
                .iter()
                .copied()
                .find(|c| nodes[*c].name == *part);
            parent = match found {
                Some(c) => c,
                None => {
                    let c = nodes.len();
                    nodes.push(node(part, if last { 2 } else { 1 }));
                    nodes[parent].children.push(c);
                    c
                }
            };
        }
        nodes[parent].data = data.clone();
    }
    // the children of a storage are a chain to the right
    let chains: Vec<Vec<usize>> = nodes.iter().map(|n| n.children.clone()).collect();
    for children in chains {
        for pair in children.windows(2) {
            nodes[pair[0]].right = pair[1] as u32;
        }
    }
    let mut mini: Vec<u8> = Vec::new();
    let mut mini_table: Vec<u32> = Vec::new();
    for n in nodes.iter_mut() {
        if n.kind == 2 && !n.data.is_empty() && n.data.len() < 4096 {
            n.start = mini_table.len() as u32;
            let count = n.data.len().div_ceil(MINI);
            for k in 0..count {
                let next = if k + 1 == count {
                    END
                } else {
                    mini_table.len() as u32 + 1
                };
                mini_table.push(next);
            }
            mini.extend_from_slice(&n.data);
            mini.resize(mini_table.len() * MINI, 0);
        }
    }
    let directory = (nodes.len() * 128).div_ceil(SECTOR);
    let mini_table_sectors = (mini_table.len() * 4).div_ceil(SECTOR);
    let mini_sectors = mini.len().div_ceil(SECTOR);
    let big: usize = nodes
        .iter()
        .filter(|n| n.kind == 2 && n.data.len() >= 4096)
        .map(|n| n.data.len().div_ceil(SECTOR))
        .sum();
    let others = directory + mini_table_sectors + mini_sectors + big;
    let mut fats = 1;
    while fats * SECTOR / 4 < others + fats {
        fats += 1;
    }
    assert!(fats <= 109, "the test file is too large for the builder");
    let mut table = vec![FAT_SECTOR; fats];
    let mut body: Vec<u8> = Vec::new();
    let mut add = |bytes: &[u8], table: &mut Vec<u32>| -> u32 {
        if bytes.is_empty() {
            return END;
        }
        let first = table.len() as u32;
        let count = bytes.len().div_ceil(SECTOR);
        for k in 0..count {
            let next = if k + 1 == count {
                END
            } else {
                table.len() as u32 + 1
            };
            table.push(next);
        }
        let start = body.len();
        body.extend_from_slice(bytes);
        body.resize(start + count * SECTOR, 0);
        first
    };
    // the directory is written last in `body` but its sectors are reserved first
    let directory_start = add(&vec![0u8; directory * SECTOR], &mut table);
    let mini_bytes: Vec<u8> = mini_table.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut mini_bytes_full = mini_bytes;
    mini_bytes_full.resize(mini_table_sectors * SECTOR, 0xFF);
    let mini_table_start = add(&mini_bytes_full, &mut table);
    nodes[0].start = add(&mini, &mut table);
    nodes[0].data = mini.clone();
    for n in nodes.iter_mut().skip(1) {
        if n.kind == 2 && n.data.len() >= 4096 {
            n.start = add(&n.data, &mut table);
        }
    }
    let mut entries = vec![0u8; directory * SECTOR];
    for (i, n) in nodes.iter().enumerate() {
        let e = &mut entries[i * 128..(i + 1) * 128];
        let units: Vec<u16> = n.name.encode_utf16().collect();
        for (k, u) in units.iter().enumerate() {
            put16(e, k * 2, *u);
        }
        put16(e, 64, (units.len() as u16 + 1) * 2);
        e[66] = n.kind;
        put32(e, 68, NONE);
        put32(e, 72, n.right);
        put32(e, 76, n.children.first().map_or(NONE, |c| *c as u32));
        put32(e, 116, n.start);
        let size = if n.kind == 1 { 0 } else { n.data.len() as u32 };
        put32(e, 120, size);
    }
    body[..entries.len()].copy_from_slice(&entries);
    table.resize(fats * SECTOR / 4, NONE);

    let mut header = vec![0u8; SECTOR];
    header[..8].copy_from_slice(&eh3d_phoenix_altium::cfb::SIGNATURE);
    put16(&mut header, 0x18, 0x3E);
    put16(&mut header, 0x1A, 3);
    put16(&mut header, 0x1C, 0xFFFE);
    put16(&mut header, 0x1E, 9);
    put16(&mut header, 0x20, 6);
    put32(&mut header, 0x2C, fats as u32);
    put32(&mut header, 0x30, directory_start);
    put32(&mut header, 0x38, 4096);
    put32(&mut header, 0x3C, mini_table_start);
    put32(&mut header, 0x40, mini_table_sectors as u32);
    put32(&mut header, 0x44, END);
    for i in 0..109 {
        let v = if i < fats { i as u32 } else { NONE };
        put32(&mut header, 0x4C + i * 4, v);
    }
    let mut out = header;
    out.extend(table.iter().flat_map(|v| v.to_le_bytes()));
    out.extend(body);
    out
}

/// One text record.
pub fn text(pairs: &str) -> Vec<u8> {
    let mut body = pairs.as_bytes().to_vec();
    body.push(0);
    let mut out = (body.len() as u32).to_le_bytes().to_vec();
    out.extend(body);
    out
}

/// One binary record of a kind with its blocks.
pub fn binary(kind: u8, blocks: &[&[u8]]) -> Vec<u8> {
    let mut out = vec![kind];
    for b in blocks {
        out.extend((b.len() as u32).to_le_bytes());
        out.extend_from_slice(b);
    }
    out
}

/// A length in mils as the units of the binary records.
pub fn mil(v: f64) -> i32 {
    (v * 10_000.0).round() as i32
}

/// The first bytes of every binary object, in a block of `length` bytes. `0xFFFF` is "none".
pub fn head(length: usize, layer: u8, net: u16, component: u16) -> Vec<u8> {
    let mut b = vec![0u8; length];
    b[0] = layer;
    b[1] = 0x0C;
    put16(&mut b, 3, net);
    put16(&mut b, 5, 0xFFFF);
    put16(&mut b, 7, component);
    b
}

fn numbers(block: &mut [u8], at: usize, values: &[f64]) {
    for (i, v) in values.iter().enumerate() {
        let o = at + i * 4;
        block[o..o + 4].copy_from_slice(&mil(*v).to_le_bytes());
    }
}

/// A round or rectangular pad: place and size in mils, `shape` 1 round or 2 rectangle.
pub fn pad(
    name: &str,
    layer: u8,
    net: u16,
    part: u16,
    at: (f64, f64),
    size: (f64, f64),
) -> Vec<u8> {
    let mut g = head(194, layer, net, part);
    numbers(
        &mut g,
        13,
        &[at.0, at.1, size.0, size.1, size.0, size.1, size.0, size.1],
    );
    g[49] = 2;
    g[50] = 2;
    g[51] = 2;
    g[60] = 1;
    let mut n = vec![name.len() as u8];
    n.extend_from_slice(name.as_bytes());
    binary(2, &[&n, &[0], &[0], &[0], &g, &[]])
}

/// A line on a layer, in mils.
pub fn track(layer: u8, net: u16, from: (f64, f64), to: (f64, f64), width: f64) -> Vec<u8> {
    let mut b = head(49, layer, net, 0xFFFF);
    numbers(&mut b, 13, &[from.0, from.1, to.0, to.1, width]);
    binary(4, &[&b])
}

/// A via through the board.
pub fn via(net: u16, at: (f64, f64), diameter: f64, hole: f64) -> Vec<u8> {
    let mut b = head(321, 74, net, 0xFFFF);
    numbers(&mut b, 13, &[at.0, at.1, diameter, hole]);
    b[29] = 1;
    b[30] = 32;
    binary(3, &[&b])
}

/// An arc on a layer.
pub fn arc(layer: u8, center: (f64, f64), radius: f64, degrees: (f64, f64)) -> Vec<u8> {
    let mut b = head(60, layer, 0xFFFF, 0xFFFF);
    numbers(&mut b, 13, &[center.0, center.1, radius]);
    b[25..33].copy_from_slice(&degrees.0.to_le_bytes());
    b[33..41].copy_from_slice(&degrees.1.to_le_bytes());
    numbers(&mut b, 41, &[5.0]);
    binary(1, &[&b])
}

/// The text of a part that is its designator.
pub fn designator(part: u16, name: &str) -> Vec<u8> {
    let mut b = head(252, 33, 0xFFFF, part);
    b[41] = 1;
    let mut n = vec![name.len() as u8];
    n.extend_from_slice(name.as_bytes());
    binary(5, &[&b, &n])
}

/// A board of 1000 by 800 mil with two copper layers, one net, one part `R1` of two pads on the
/// side given, one track, one via, a circle on the silkscreen and one pour.
pub fn small_board(side: &str) -> Vec<u8> {
    let layer = if side == "BOTTOM" { 32 } else { 1 };
    let board = text(
        "|LAYER1NAME=Top Layer|LAYER1NEXT=32|LAYER32NAME=Bottom Layer|LAYER32NEXT=0\
         |VX0=0mil|VY0=0mil|VX1=1000mil|VY1=0mil|VX2=1000mil|VY2=800mil|VX3=0mil|VY3=800mil\
         |VX4=0mil|VY4=0mil",
    );
    let part = text(&format!(
        "|X=500mil|Y=400mil|ROTATION= 9.00000000000000E+0001|LAYER={side}|PATTERN=R0402"
    ));
    let mut pads = pad("1", layer, 0, 0, (500.0, 380.0), (20.0, 30.0));
    pads.extend(pad("2", layer, 0xFFFF, 0, (500.0, 420.0), (20.0, 30.0)));
    let pour = text(
        "|LAYER=BOTTOM|NET=0|HATCHSTYLE=Solid|POURINDEX=0\
         |VX0=10mil|VY0=10mil|VX1=200mil|VY1=10mil|VX2=200mil|VY2=200mil|VX3=10mil|VY3=200mil",
    );
    compound(&[
        ("Board6/Data", board),
        ("Nets6/Data", text("|NAME=GND")),
        ("Components6/Data", part),
        ("Polygons6/Data", pour),
        ("Texts6/Data", designator(0, "R1")),
        ("Pads6/Data", pads),
        (
            "Tracks6/Data",
            track(layer, 0, (500.0, 380.0), (600.0, 380.0), 10.0),
        ),
        ("Vias6/Data", via(0, (600.0, 380.0), 24.0, 12.0)),
        ("Arcs6/Data", arc(33, (500.0, 400.0), 50.0, (0.0, 360.0))),
    ])
}
