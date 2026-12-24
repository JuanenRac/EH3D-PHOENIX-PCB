// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-schematic/tests/unknown_members.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Members of a schematic that this program does not know are ignored and written back.

use eh3d_phoenix_schematic::Schematic;

const FILE: &str = "{\"later\":1,\"name\":\"s\",\"nets\":{},\"parts\":{},\"symbols\":\
{\"01890000-0000-7000-8000-000000000001\":{\"name\":\"R\",\"pins\":\
{\"01890000-0000-7000-8000-000000000002\":{\"number\":\"1\",\"swap\":2}},\"style\":\"eu\"}}}\n";

#[test]
fn the_file_is_written_back_byte_for_byte() {
    let schematic = Schematic::from_bytes(FILE.as_bytes()).unwrap();
    assert!(!schematic.unknown.is_empty());
    assert_eq!(
        String::from_utf8(schematic.to_bytes().unwrap()).unwrap(),
        FILE
    );
}
