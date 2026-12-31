// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/exit.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The exit codes of the command line, those of the suite (EH3D-DOCS, CONVENTIONS).
//!
//! `0` done, `1` not done (a check that was not passed, or something that could not be read or
//! written), `2` wrong use, `3` fabrication files written while part of the input was not read
//! (the warnings say what). Most errors carry a stable code; the codes of this list are the ones
//! that say an option or an argument was used wrongly.

use std::cell::Cell;

/// The codes of the errors of a wrong use: an option or an argument that does not exist, does not
/// make sense or is missing, and a name of a catalogue (piece, family, variant) that is not there.
const WRONG_USE: [&str; 52] = [
    "PHOENIX-3D-014",
    "PHOENIX-AI-007",
    "PHOENIX-ALTIUM-010",
    "PHOENIX-AROUTE-002",
    "PHOENIX-BOM-014",
    "PHOENIX-CORPUS-009",
    "PHOENIX-DIFF-002",
    "PHOENIX-DXF-008",
    "PHOENIX-EAGLE-024",
    "PHOENIX-EAGLEX-022",
    "PHOENIX-ENCL-003",
    "PHOENIX-FABPACK-005",
    "PHOENIX-FIELD-006",
    "PHOENIX-GBR-018",
    "PHOENIX-HEAT-009",
    "PHOENIX-IPC-020",
    "PHOENIX-IPC-021",
    "PHOENIX-IPC-022",
    "PHOENIX-IPC-023",
    "PHOENIX-IPC-025",
    "PHOENIX-IPC2581-002",
    "PHOENIX-KIT-006",
    "PHOENIX-KIT-007",
    "PHOENIX-LEN-014",
    "PHOENIX-LIB-031",
    "PHOENIX-LIBIDX-026",
    "PHOENIX-NETS-008",
    "PHOENIX-ORACLE-009",
    "PHOENIX-PANEL-007",
    "PHOENIX-PARTS-005",
    "PHOENIX-PCBPNP-008",
    "PHOENIX-PRINT-002",
    "PHOENIX-PRINT-009",
    "PHOENIX-RF-013",
    "PHOENIX-RFGEN-002",
    "PHOENIX-RFGEN-003",
    "PHOENIX-RFGEN-013",
    "PHOENIX-ROUTE-004",
    "PHOENIX-ROUTE-017",
    "PHOENIX-SAN-012",
    "PHOENIX-SCRIPT-020",
    "PHOENIX-SERVER-002",
    "PHOENIX-SERVER-017",
    "PHOENIX-SI-014",
    "PHOENIX-SIM-016",
    "PHOENIX-SPATIAL-004",
    "PHOENIX-SPREAD-002",
    "PHOENIX-STATS-002",
    "PHOENIX-STENCIL-008",
    "PHOENIX-TP-002",
    "PHOENIX-ULP-002",
    "PHOENIX-ZONE-015",
];

thread_local! {
    static NOT_DONE: Cell<bool> = const { Cell::new(false) };
    static MISUSED: Cell<bool> = const { Cell::new(false) };
}

/// Forget what was noted by an earlier run.
pub(crate) fn reset() {
    NOT_DONE.with(|flag| flag.set(false));
    MISUSED.with(|flag| flag.set(false));
}

/// Note that the error about to be returned comes from a file that could not be used, although
/// its code is one of those of an option: it ends with 1 and not with 2.
pub(crate) fn not_done<E>(error: E) -> E {
    NOT_DONE.with(|flag| flag.set(true));
    error
}

/// Note that the error about to be returned comes from a value of the command line, although its
/// code is also the one of a bad input: it ends with 2.
pub(crate) fn misused<E>(error: E) -> E {
    MISUSED.with(|flag| flag.set(true));
    error
}

/// The exit code of an error with this stable code.
pub(crate) fn of_code(code: &str) -> i32 {
    let from_a_file = NOT_DONE.with(|flag| flag.replace(false));
    let from_an_argument = MISUSED.with(|flag| flag.replace(false));
    if from_an_argument || (!from_a_file && WRONG_USE.contains(&code)) {
        2
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_codes_of_a_wrong_use_end_with_2() {
        reset();
        assert_eq!(of_code("PHOENIX-BOM-014"), 2);
        assert_eq!(of_code("PHOENIX-BOM-002"), 1);
        assert_eq!(of_code("PHOENIX-KIT-005"), 1);
    }

    #[test]
    fn a_file_that_could_not_be_used_is_not_a_wrong_use_and_is_noted_once() {
        reset();
        let code = not_done("PHOENIX-BOM-014");
        assert_eq!(of_code(code), 1);
        assert_eq!(of_code(code), 2);
        assert_eq!(of_code(misused("PHOENIX-BOM-002")), 2);
        assert_eq!(of_code("PHOENIX-BOM-002"), 1);
    }
}
