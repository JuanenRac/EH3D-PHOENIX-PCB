// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ulp/tests/design_exit.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! `exit("<commands>")`: a program asks the editor for a change of the design. The call is refused
//! while `allow_design_changes` is off (the default); when it is on, the evaluator only keeps the
//! commands, ends the run with the code 0 and carries nothing out.

use eh3d_phoenix_ulp::codes::RUN_NOT_ALLOWED;
use eh3d_phoenix_ulp::{run_source, Support, UlpSettings, World};

fn allowing() -> UlpSettings {
    UlpSettings {
        allow_design_changes: 1,
        ..UlpSettings::default()
    }
}

#[test]
fn the_call_is_refused_by_default() {
    let found = run_source(
        "exit(\"MOVE R1 (1 2);\");",
        &UlpSettings::default(),
        &Support::shipped(),
        World::default(),
    );
    assert_eq!(found.unwrap_err().code, RUN_NOT_ALLOWED);
    assert_eq!(UlpSettings::default().allow_design_changes, 0);
}

#[test]
fn the_commands_are_kept_and_the_run_ends_with_zero() {
    let o = run_source(
        "printf(\"before\"); exit(\"MOVE R1 (1 2);\"); printf(\"after\");",
        &allowing(),
        &Support::shipped(),
        World::default(),
    )
    .unwrap();
    assert_eq!(o.output, "before");
    assert_eq!(o.exit_code, 0);
    assert_eq!(o.script.as_deref(), Some("MOVE R1 (1 2);"));
}

#[test]
fn a_number_is_still_a_code_and_leaves_no_script() {
    let o = run_source(
        "exit(3);",
        &allowing(),
        &Support::shipped(),
        World::default(),
    )
    .unwrap();
    assert_eq!((o.exit_code, o.script), (3, None));
}

#[test]
fn the_setting_is_read_checked_and_written_back() {
    let on = UlpSettings::parse("allow_design_changes = 1").unwrap();
    assert_eq!(on.allow_design_changes, 1);
    assert_eq!(UlpSettings::parse(&on.to_text()).unwrap(), on);
    assert!(UlpSettings::parse("allow_design_changes = 2").is_err());
}
