// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/src/codes.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The stable codes of the reader, `PHOENIX-ALTIUM-<NNN>`.

use std::fmt;

/// The file does not start as a compound file.
pub const NOT_COMPOUND: &str = "PHOENIX-ALTIUM-001";
/// The compound file is cut or damaged.
pub const BAD_CONTAINER: &str = "PHOENIX-ALTIUM-002";
/// A limit of the reader is passed.
pub const TOO_LARGE: &str = "PHOENIX-ALTIUM-003";
/// The compound file is not the binary document that is read.
pub const NOT_PCBDOC: &str = "PHOENIX-ALTIUM-004";
/// A record is cut or does not have the expected shape.
pub const BAD_RECORD: &str = "PHOENIX-ALTIUM-005";
/// The file cannot be made into a board or a schematic that the checks of the model accept.
pub const BOARD_INVALID: &str = "PHOENIX-ALTIUM-006";
/// Part of the file is not carried into the design.
pub const LEFT_OUT: &str = "PHOENIX-ALTIUM-007";
/// Part of the file is carried in another form.
pub const APPROXIMATED: &str = "PHOENIX-ALTIUM-008";
/// The settings text of the limits is not valid.
pub const INVALID_SETTINGS: &str = "PHOENIX-ALTIUM-009";
/// The file cannot be read from disk, or an option or the output of the command cannot be used.
pub const OPTION_UNUSABLE: &str = "PHOENIX-ALTIUM-010";

/// Every code of this crate with its title, in order.
pub const REGISTRY: &[(&str, &str)] = &[
    (NOT_COMPOUND, "The file is not a compound file"),
    (BAD_CONTAINER, "The compound file is damaged"),
    (TOO_LARGE, "A limit of the reader is passed"),
    (
        NOT_PCBDOC,
        "The file is not a binary document of the kind that is read",
    ),
    (BAD_RECORD, "A record is damaged"),
    (BOARD_INVALID, "The file cannot be made into a design"),
    (LEFT_OUT, "Part of the file is not carried into the design"),
    (APPROXIMATED, "Part of the file is carried in another form"),
    (INVALID_SETTINGS, "The settings of the reader are not valid"),
    (
        OPTION_UNUSABLE,
        "The file, an option or the output cannot be used",
    ),
];

/// Why a file was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AltiumError {
    /// The stable code.
    pub code: &'static str,
    /// What was found, in a few words.
    pub detail: String,
}

impl AltiumError {
    /// An error with a code and its detail.
    pub fn new(code: &'static str, detail: impl Into<String>) -> AltiumError {
        AltiumError {
            code,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for AltiumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let title = REGISTRY
            .iter()
            .find(|(code, _)| *code == self.code)
            .map_or("", |(_, title)| *title);
        write!(f, "{} {title}: {}", self.code, self.detail)
    }
}

impl std::error::Error for AltiumError {}

/// Something of the file that is not in the board as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// [`LEFT_OUT`] or [`APPROXIMATED`].
    pub code: &'static str,
    /// What it is, in a few words.
    pub what: &'static str,
    /// How many.
    pub count: usize,
}
