// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-script/tests/cam_drills.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which drill file of an output job holds which holes.

use eh3d_phoenix_script::{import_cam, ScriptSettings};

fn section(name: &str, layers: &str) -> String {
    format!("[Section]\nName={name}\nDevice=EXCELLON\nLayers={layers}\n")
}

#[test]
fn the_layers_of_a_section_say_its_holes_whatever_the_order() {
    let text = section("holes.ncd", "45") + &section("drills.drd", "44");
    let job = import_cam("job", &text, &ScriptSettings::default()).unwrap();
    assert_eq!(job.profile.drill.plated_file, "drills.drd");
    assert_eq!(job.profile.drill.non_plated_file, "holes.ncd");
}

#[test]
fn a_section_with_both_layers_asks_for_one_mixed_file() {
    let job = import_cam(
        "job",
        &section("all.drd", "44 45"),
        &ScriptSettings::default(),
    )
    .unwrap();
    assert!(job.profile.drill.mixed);
    assert_eq!(job.profile.drill.mixed_file, "all.drd");
    assert!(job.profile.validate().is_ok());
}
