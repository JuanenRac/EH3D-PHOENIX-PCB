// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/src/codes.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Stable diagnostic codes of the manufacturing export, `PHOENIX-EXPORT-<NNN>`.
//!
//! The table [`REGISTRY`] is the list that `docs/ERROR_CODES.md` repeats; a test keeps them in
//! agreement.

use eh3d_diagnostic::{Category, Diagnostic, Recoverability, Severity};

/// Not given any more: pads at any angle are written turned. The number is not used again.
pub const PAD_ROTATION: &str = "PHOENIX-EXPORT-001";
/// A zone was written as its outline, not poured.
pub const ZONE_NOT_POURED: &str = "PHOENIX-EXPORT-002";
/// The board does not give the stack order of its copper layers, so no copper file function was written.
pub const STACK_ORDER_MISSING: &str = "PHOENIX-EXPORT-003";
/// An arc has no centre that can be computed and was left out.
pub const ARC_SKIPPED: &str = "PHOENIX-EXPORT-004";
/// A file could not be written by the writer of its format.
pub const WRITE_FAILED: &str = "PHOENIX-EXPORT-005";
/// A drill is written as a round hole although its pad is not round.
pub const SLOT_AS_HOLE: &str = "PHOENIX-EXPORT-006";
/// The package could not be assembled.
pub const PACKAGE_FAILED: &str = "PHOENIX-EXPORT-007";

/// A silkscreen layer does not say which side of the board it is on, so its file has no function.
pub const SILK_SIDE_MISSING: &str = "PHOENIX-EXPORT-008";
/// Characters of a silkscreen text that the font does not have were written as boxes.
pub const SILK_NO_GLYPH: &str = "PHOENIX-EXPORT-009";
/// A silkscreen item that cannot be drawn was left out.
pub const SILK_UNDRAWN: &str = "PHOENIX-EXPORT-010";

/// An export profile is not valid.
pub const PROFILE_INVALID: &str = "PHOENIX-EXPORT-011";
/// The profile asked for is not in the profile file.
pub const PROFILE_NOT_FOUND: &str = "PHOENIX-EXPORT-012";
/// The output could not be written to its folder.
pub const OUTPUT_FAILED: &str = "PHOENIX-EXPORT-013";
/// A written file does not agree with the model.
pub const VERIFY_MISMATCH: &str = "PHOENIX-EXPORT-014";
/// The board has no placed component, so the assembly files are empty.
pub const NO_COMPONENTS: &str = "PHOENIX-EXPORT-015";
/// Not given any more: slots are written at any angle. The number is not used again.
pub const SLOT_ROTATION: &str = "PHOENIX-EXPORT-016";
/// A solder mask or paste layer does not say which side of the board it is on, so its file has no function.
pub const SIDE_MISSING: &str = "PHOENIX-EXPORT-017";
/// A written file could not be read back by the check.
pub const VERIFY_UNREADABLE: &str = "PHOENIX-EXPORT-018";

/// A text for an attribute field held a character the field may not hold, and was written with an
/// escape.
pub const ATTRIBUTE_ESCAPED: &str = "PHOENIX-EXPORT-019";
/// A text for an attribute field held a character the field may not hold and could not be written
/// (strict mode, or a character without an escape).
pub const ATTRIBUTE_REJECTED: &str = "PHOENIX-EXPORT-020";

/// The zones of an island smaller than the minimum of the profile were left out of a layer file.
pub const ISLAND_LEFT_OUT: &str = "PHOENIX-EXPORT-021";
/// Not given any more: turned pads get their relief. The number is not used again.
pub const RELIEF_NOT_MADE: &str = "PHOENIX-EXPORT-022";

/// Pours of different nets and the same priority lie over each other: the export stops.
pub const ZONES_OVERLAP: &str = "PHOENIX-EXPORT-023";
/// A pour was cut back from a pour of a higher priority that lies over it.
pub const ZONE_CUT_BACK: &str = "PHOENIX-EXPORT-024";
/// A pour was cut back where the pour of a higher priority has a cutout, which is not given back.
pub const ZONE_CUT_AT_HOLE: &str = "PHOENIX-EXPORT-025";
/// Pours of different nets and the same priority are closer than their clearance and none can give
/// way: both are written as they are.
pub const ZONES_TOO_CLOSE: &str = "PHOENIX-EXPORT-026";
/// Copper that the clearing cut off from its net inside a pour was left out.
pub const CUT_OFF_LEFT_OUT: &str = "PHOENIX-EXPORT-027";
/// A pour is too large to look for copper that is cut off: it is written as it is.
pub const CUT_OFF_NOT_SEARCHED: &str = "PHOENIX-EXPORT-028";

/// Several layers were asked for one file and more than one of them clears copper: the union is
/// refused.
pub const MERGE_CLEARS: &str = "PHOENIX-EXPORT-029";
/// Several layers were written into one file; its attributes are the ones of the first layer and it
/// has no file function of its own.
pub const LAYERS_MERGED: &str = "PHOENIX-EXPORT-030";

/// The back drill was not planned: the settings do not describe the copper stack of the board.
pub const BACKDRILL_STACK: &str = "PHOENIX-EXPORT-031";
/// A back drill leaves a longer stub than the settings allow, with the tolerance of the depth.
pub const BACKDRILL_STUB: &str = "PHOENIX-EXPORT-032";
/// A back drill would cut copper of another net on the layers it passes: it is not planned.
pub const BACKDRILL_CUTS: &str = "PHOENIX-EXPORT-033";
/// The layers a via joins cannot be told on a board of more than two copper layers: the export
/// stops.
pub const VIA_LAYERS_UNKNOWN: &str = "PHOENIX-EXPORT-034";

/// The shrink of a layer takes the whole of a pad of its own shape: the pad has no opening.
pub const PAD_NO_OPENING: &str = "PHOENIX-EXPORT-035";

/// The codes of this crate with their titles.
pub const REGISTRY: &[(&str, &str)] = &[
    (PAD_ROTATION, "Pad rotation is not a right angle"),
    (ZONE_NOT_POURED, "Zone written as its outline"),
    (STACK_ORDER_MISSING, "Copper stack order not given"),
    (ARC_SKIPPED, "Arc left out"),
    (WRITE_FAILED, "File could not be written"),
    (SLOT_AS_HOLE, "Non-round pad drilled as a round hole"),
    (PACKAGE_FAILED, "Package could not be assembled"),
    (SILK_SIDE_MISSING, "Silkscreen side not given"),
    (SILK_NO_GLYPH, "Silkscreen characters without a glyph"),
    (SILK_UNDRAWN, "Silkscreen item left out"),
    (PROFILE_INVALID, "Export profile is not valid"),
    (PROFILE_NOT_FOUND, "Export profile not found"),
    (OUTPUT_FAILED, "Output could not be written"),
    (VERIFY_MISMATCH, "Written file differs from the model"),
    (NO_COMPONENTS, "Board has no components"),
    (SLOT_ROTATION, "Slot pad not on a right angle"),
    (SIDE_MISSING, "Layer side not given"),
    (VERIFY_UNREADABLE, "Written file could not be read back"),
    (ATTRIBUTE_ESCAPED, "Attribute text written with escapes"),
    (ATTRIBUTE_REJECTED, "Attribute text not allowed"),
    (ISLAND_LEFT_OUT, "Small copper island left out"),
    (RELIEF_NOT_MADE, "Thermal relief not made for a turned pad"),
    (ZONES_OVERLAP, "Pours of different nets overlap"),
    (
        ZONE_CUT_BACK,
        "Pour cut back from a pour of higher priority",
    ),
    (
        ZONE_CUT_AT_HOLE,
        "Pour cut back where a pour of higher priority has a cutout",
    ),
    (
        ZONES_TOO_CLOSE,
        "Pours of different nets closer than their clearance",
    ),
    (CUT_OFF_LEFT_OUT, "Cut off copper of a pour left out"),
    (CUT_OFF_NOT_SEARCHED, "Pour not searched for cut off copper"),
    (MERGE_CLEARS, "Merged layers clear each other"),
    (LAYERS_MERGED, "Layers written into one file"),
    (
        BACKDRILL_STACK,
        "Back drill not planned: stack not described",
    ),
    (
        BACKDRILL_STUB,
        "Back drill leaves a longer stub than allowed",
    ),
    (BACKDRILL_CUTS, "Back drill would cut copper of another net"),
    (VIA_LAYERS_UNKNOWN, "Layers of a via cannot be told"),
    (PAD_NO_OPENING, "Pad left without an opening"),
];

/// Builds the diagnostic of `code` (which must be in [`REGISTRY`]) with a detail.
pub fn diagnostic(code: &'static str, severity: Severity, detail: &str) -> Diagnostic {
    let title = REGISTRY
        .iter()
        .find(|(c, _)| *c == code)
        .map_or("Unregistered code", |(_, t)| t);
    let message = if detail.is_empty() {
        title.to_owned()
    } else {
        format!("{title}: {detail}")
    };
    Diagnostic::new(0, severity, message)
        .with_code(code)
        .with_category(Category::Format)
        .with_recoverability(if severity == Severity::Error {
            Recoverability::Unrecoverable
        } else {
            Recoverability::Recoverable
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_are_unique_and_well_formed() {
        let mut seen = std::collections::BTreeSet::new();
        for (code, title) in REGISTRY {
            let parts: Vec<&str> = code.split('-').collect();
            assert_eq!(parts.len(), 3, "{code}");
            assert_eq!((parts[0], parts[1]), ("PHOENIX", "EXPORT"));
            assert!(parts[2].len() == 3 && parts[2].bytes().all(|b| b.is_ascii_digit()));
            assert!(!title.is_empty());
            assert!(seen.insert(*code));
        }
    }

    #[test]
    fn the_documented_table_has_every_code_of_this_crate() {
        let doc = include_str!("../../../docs/ERROR_CODES.md");
        for (code, title) in REGISTRY {
            let row = doc
                .lines()
                .find(|l| l.starts_with(&format!("| {code} |")))
                .unwrap_or_else(|| panic!("{code} is not documented"));
            assert!(row.contains(title), "{code}: {row}");
        }
    }
}
