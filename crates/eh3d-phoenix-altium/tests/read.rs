// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/tests/read.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The reader on board documents written by the tests, and on damaged ones.

mod builder;

use builder::{compound, small_board, text, track};
use eh3d_phoenix_altium::cfb::CompoundFile;
use eh3d_phoenix_altium::codes::{self, REGISTRY};
use eh3d_phoenix_altium::{read_pcbdoc, Limits};
use eh3d_phoenix_board::connectivity::pad_position;
use eh3d_phoenix_board::{PadRef, Segment, Side};

fn code_of(bytes: &[u8], limits: &Limits) -> &'static str {
    read_pcbdoc(bytes, "t", limits)
        .expect_err("the file should be refused")
        .code
}

/// Mils as nanometres.
fn nm(mils: i64) -> i64 {
    mils * 25_400
}

#[test]
fn short_and_long_streams_come_back_as_they_were_written() {
    let short: Vec<u8> = (0..100u32).map(|i| (i % 251) as u8).collect();
    let long: Vec<u8> = (0..9000u32).map(|i| (i % 253) as u8).collect();
    let bytes = compound(&[
        ("A/Data", short.clone()),
        ("B/Data", long.clone()),
        ("Top", Vec::new()),
    ]);
    let file = CompoundFile::open(&bytes, &Limits::default()).unwrap();
    assert_eq!(file.read("A/Data").unwrap(), Some(short));
    assert_eq!(file.read("B/Data").unwrap(), Some(long));
    assert_eq!(file.read("Top").unwrap(), Some(Vec::new()));
    assert_eq!(file.read("C/Data").unwrap(), None);
    assert_eq!(file.paths().count(), 3);
}

#[test]
fn a_small_board_is_read() {
    let import = read_pcbdoc(&small_board("TOP"), "small", &Limits::default()).unwrap();
    let c = import.counts;
    assert_eq!(
        (c.copper_layers, c.outline_corners, c.nets, c.components),
        (2, 4, 1, 1)
    );
    assert_eq!(
        (c.pads, c.pad_nets, c.tracks, c.vias, c.zones, c.strokes),
        (2, 1, 1, 1, 1, 1)
    );
    let board = &import.board;
    assert!(board.is_consistent());
    let component = board.components.values().next().unwrap();
    assert_eq!(component.refdes, "R1");
    assert_eq!(component.side, Side::Top);
    assert_eq!(component.rotation.get(), 90_000_000);
    // a circle of the silkscreen is two halves
    let strokes: Vec<usize> = board
        .silkscreen
        .values()
        .map(|s| match s {
            eh3d_phoenix_board::SilkItem::Stroke { path, .. } => path.len(),
            _ => 0,
        })
        .collect();
    assert_eq!(strokes, vec![2]);
}

#[test]
fn the_pads_land_where_the_file_says_on_both_sides() {
    for side in ["TOP", "BOTTOM"] {
        let import = read_pcbdoc(&small_board(side), "small", &Limits::default()).unwrap();
        let board = &import.board;
        let (cid, component) = board.components.iter().next().unwrap();
        let footprint = &board.footprints[&component.footprint];
        let mut places: Vec<(String, i64, i64)> = footprint
            .pads
            .iter()
            .map(|(pid, pad)| {
                let at = pad_position(
                    board,
                    PadRef {
                        component: *cid,
                        pad: *pid,
                    },
                )
                .unwrap();
                (pad.number.clone(), at.x_nm.get(), at.y_nm.get())
            })
            .collect();
        places.sort();
        assert_eq!(
            places,
            vec![
                ("1".to_owned(), nm(500), nm(380)),
                ("2".to_owned(), nm(500), nm(420))
            ],
            "{side}"
        );
        // the turn of the pad on the board is the one of the file: none
        for pad in footprint.pads.values() {
            assert_eq!(component.pad_angle_udeg(pad.rotation), 0, "{side}");
        }
    }
}

#[test]
fn a_track_keeps_its_ends_and_width() {
    let import = read_pcbdoc(&small_board("TOP"), "small", &Limits::default()).unwrap();
    let track = import.board.tracks.values().next().unwrap();
    assert_eq!(track.width.get(), nm(10));
    let Segment::Line { start, end } = track.path[0] else {
        panic!("a straight piece");
    };
    assert_eq!((start.x_nm.get(), start.y_nm.get()), (nm(500), nm(380)));
    assert_eq!((end.x_nm.get(), end.y_nm.get()), (nm(600), nm(380)));
}

#[test]
fn the_same_file_gives_the_same_board() {
    let bytes = small_board("TOP");
    let a = read_pcbdoc(&bytes, "small", &Limits::default()).unwrap();
    let b = read_pcbdoc(&bytes, "small", &Limits::default()).unwrap();
    assert_eq!(a, b);
}

#[test]
fn what_is_not_a_board_document_is_refused_with_its_code() {
    let limits = Limits::default();
    assert_eq!(code_of(b"", &limits), codes::NOT_COMPOUND);
    assert_eq!(code_of(&[0u8; 4096], &limits), codes::NOT_COMPOUND);
    let library = compound(&[("Library/Data", text("|A=1"))]);
    assert_eq!(code_of(&library, &limits), codes::NOT_PCBDOC);
}

#[test]
fn a_record_that_is_cut_is_refused() {
    let board = text("|LAYER1NEXT=32|LAYER32NEXT=0");
    let mut tracks = track(1, 0xFFFF, (0.0, 0.0), (10.0, 0.0), 5.0);
    tracks.truncate(tracks.len() - 3);
    let bytes = compound(&[("Board6/Data", board.clone()), ("Tracks6/Data", tracks)]);
    assert_eq!(code_of(&bytes, &Limits::default()), codes::BAD_RECORD);
    // a length far past the end of the stream
    let bytes = compound(&[
        ("Board6/Data", board),
        ("Nets6/Data", vec![0xFF, 0xFF, 0xFF, 0x00, b'|']),
    ]);
    assert_eq!(code_of(&bytes, &Limits::default()), codes::BAD_RECORD);
}

#[test]
fn the_limits_hold() {
    let bytes = small_board("TOP");
    let base = Limits::default();
    for limits in [
        Limits {
            max_file_bytes: 1000,
            ..base
        },
        Limits {
            max_objects: 2,
            ..base
        },
        Limits {
            max_points: 3,
            ..base
        },
        Limits {
            max_crossing_tests: 1,
            ..base
        },
    ] {
        assert_eq!(code_of(&bytes, &limits), codes::TOO_LARGE, "{limits:?}");
    }
}

#[test]
fn a_chain_of_sectors_that_loops_is_refused() {
    let mut bytes = small_board("TOP");
    // the allocation table is sector 0 and the directory starts at sector 1: make it point to itself
    bytes[512 + 4..512 + 8].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(code_of(&bytes, &Limits::default()), codes::BAD_CONTAINER);
}

#[test]
fn damaged_copies_never_panic() {
    let bytes = small_board("TOP");
    let limits = Limits::default();
    for cut in (0..bytes.len()).step_by(61) {
        let _ = read_pcbdoc(&bytes[..cut], "t", &limits);
    }
    // a fixed sequence of changed bytes
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    for _ in 0..3000 {
        let mut copy = bytes.clone();
        for _ in 0..4 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let at = (state % copy.len() as u64) as usize;
            copy[at] ^= (state >> 32) as u8;
        }
        let _ = read_pcbdoc(&copy, "t", &limits);
    }
}

#[test]
fn every_code_is_unique_and_documented() {
    let doc = include_str!("../../../docs/ERROR_CODES.md");
    let mut seen = std::collections::BTreeSet::new();
    for (code, title) in REGISTRY {
        assert!(seen.insert(*code));
        let row = doc
            .lines()
            .find(|l| l.starts_with(&format!("| {code} |")))
            .unwrap_or_else(|| panic!("{code} is not documented"));
        assert!(row.contains(title), "{code}: {row}");
    }
}
