// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-board/tests/unknown_members.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Members of a board that this program does not know are ignored, survive changes of the board
//! and are written back.

use eh3d_phoenix_board::{Board, History, Operation};
use eh3d_phoenix_model::ObjectId;

const NET: &str = "01890000-0000-7000-8000-000000000001";
const LAYER: &str = "01890000-0000-7000-8000-000000000002";

fn file() -> Vec<u8> {
    let text = format!(
        "{{\"components\":{{}},\"footprints\":{{}},\"later\":{{\"a\":true}},\"layers\":{{\"{LAYER}\":{{\"kind\":\"copper\",\
         \"later\":[1,2],\"name\":\"Top\"}}}},\"name\":\"b\",\
         \"nets\":{{\"{NET}\":{{\"colour\":\"red\",\"name\":\"N\"}}}},\"outline\":[{{\"tag\":1,\
         \"x_nm\":0,\"y_nm\":0}},{{\"x_nm\":1000,\"y_nm\":0}},{{\"x_nm\":0,\"y_nm\":1000}}],\
         \"pad_nets\":[],\"silkscreen\":{{\"01890000-0000-7000-8000-000000000003\":{{\"kind\":\"stroke\",\
         \"layer\":\"{LAYER}\",\"path\":[{{\"end\":{{\"x_nm\":5,\"y_nm\":0}},\"kind\":\"line\",\
         \"start\":{{\"x_nm\":0,\"y_nm\":0}},\"why\":\"new\"}}],\"style\":\"dashed\",\"width\":100}}}},\
         \"tracks\":{{}},\"vias\":{{}},\"zones\":{{}}}}\n"
    );
    text.into_bytes()
}

#[test]
fn the_file_is_written_back_byte_for_byte() {
    let board = Board::from_bytes(&file()).unwrap();
    assert!(!board.unknown.is_empty());
    assert_eq!(
        String::from_utf8(board.to_bytes().unwrap()).unwrap(),
        String::from_utf8(file()).unwrap()
    );
}

#[test]
fn a_change_keeps_what_is_not_known_and_a_removed_object_takes_its_own() {
    let mut board = Board::from_bytes(&file()).unwrap();
    let other: ObjectId = serde_json::from_str("\"01890000-0000-7000-8000-000000000009\"").unwrap();
    let mut history = History::new();
    history
        .execute(
            &mut board,
            Operation::AddNet {
                id: other,
                name: "M".into(),
            },
        )
        .unwrap();
    let text = String::from_utf8(board.to_bytes().unwrap()).unwrap();
    for kept in ["later", "colour", "tag", "style", "why"] {
        assert!(text.contains(kept), "{kept} is lost: {text}");
    }
    let net: ObjectId = serde_json::from_str(&format!("\"{NET}\"")).unwrap();
    history
        .execute(&mut board, Operation::RemoveNet { id: net })
        .unwrap();
    let text = String::from_utf8(board.to_bytes().unwrap()).unwrap();
    assert!(!text.contains("colour"), "{text}");
    assert!(history.undo(&mut board));
    assert!(String::from_utf8(board.to_bytes().unwrap())
        .unwrap()
        .contains("colour"));
}
