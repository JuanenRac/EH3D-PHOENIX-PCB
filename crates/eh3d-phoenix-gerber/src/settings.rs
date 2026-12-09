// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/settings.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings of the import. Every limit and default is read from a plain `key = value` text,
//! `config/gerber_import.cfg`, and not buried in the code. A missing line keeps the default; an
//! unknown key or a value out of range is refused with its line number.

use crate::codes::{GbrError, SETTINGS_INVALID};

/// Which zeros an Excellon file leaves out when it does not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZeroOmission {
    /// The leading zeros are left out (`TZ`: the trailing zeros are written).
    Leading,
    /// The trailing zeros are left out (`LZ`: the leading zeros are written).
    Trailing,
}

/// The limits and defaults of one import. Lengths are in nanometres.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSettings {
    /// The largest file that is read, in bytes.
    pub max_file_bytes: usize,
    /// The most files of one import.
    pub max_files: usize,
    /// The most commands (blocks) of one Gerber file or lines of one Excellon file.
    pub max_commands: usize,
    /// The most apertures of a Gerber file, or tools of an Excellon file.
    pub max_apertures: usize,
    /// The most drawn objects (flashes, lines, arcs, regions, holes) of one file.
    pub max_objects: usize,
    /// The most points of the regions of one file, arcs included.
    pub max_region_points: usize,
    /// The most primitives of one aperture macro, once its variables are evaluated.
    pub max_macro_primitives: usize,
    /// The longest expression of an aperture macro, in characters.
    pub max_expression_chars: usize,
    /// The largest distance, in nanometres, between an arc and the straight pieces that replace it
    /// inside a region.
    pub arc_chord_nm: i64,
    /// The most straight pieces that replace one arc inside a region.
    pub arc_max_segments: usize,
    /// How far the two radii of an arc may differ before the arc is reported.
    pub arc_radius_tolerance_nm: i64,
    /// The largest coordinate or size that is read (absolute value).
    pub coordinate_limit_nm: i64,
    /// How far two positions may differ and still be the same in the comparison with a board.
    pub compare_tolerance_nm: i64,
    /// The most bytes that one compressed file (`.Z`) of an ODB++ job may unpack to.
    pub odb_z_max_output_bytes: usize,
    /// The most codes that one compressed file (`.Z`) of an ODB++ job may hold.
    pub odb_z_max_codes: usize,
    /// The most records (lines, pads, arcs, texts and surfaces) of all the layers of an ODB++ job
    /// that are turned into a board, and the most points of the polygons that its arcs are cut
    /// into.
    pub odb_board_max_features: usize,
    /// The most symbols of all the layers of an ODB++ job that is turned into a board.
    pub odb_board_max_symbols: usize,
    /// The most components of an ODB++ job that is turned into a board.
    pub odb_board_max_components: usize,
    /// The ring of copper around the hole of a via whose pad is not found, on each side, in
    /// nanometres.
    pub odb_board_via_ring_nm: i64,
    /// The clearance that a zone made from a surface of copper is given, in nanometres.
    pub odb_board_zone_clearance_nm: i64,
    /// Whether a record with a symbol that cannot be turned into a shape of the board is skipped
    /// (and counted) instead of refusing the job.
    pub odb_board_skip_unknown_symbols: bool,
    /// Whether a pad or a hole that belongs to no component becomes a part of its own, instead of
    /// being left out.
    pub odb_board_free_pads_as_parts: bool,
    /// The diameter of a pad of an ODB++ job whose shape cannot be read, in nanometres.
    pub odb_board_fallback_pad_nm: i64,
    /// Whether the tracks, vias and zones of an ODB++ job that is turned into a board are given
    /// the net of the pad that they touch (false leaves them all on the net `ODB-NO-NET`).
    pub odb_board_infer_nets: bool,
    /// How far two pieces of copper may be apart and still touch, in nanometres, when the nets
    /// of the tracks, vias and zones are inferred.
    pub odb_board_net_tolerance_nm: i64,
    /// The most pads, tracks, vias and zones that the inference of nets looks at.
    pub odb_board_net_max_objects: usize,
    /// The most contacts between pieces of copper that the inference of nets finds.
    pub odb_board_net_max_contacts: usize,
    /// The most steps (pairs of pieces of copper tried, cells of the grid filled, points of the
    /// polygons walked) that the inference of nets takes.
    pub odb_board_net_max_steps: u64,
    /// The zeros an Excellon file leaves out when it does not say.
    pub excellon_omission: ZeroOmission,
    /// The digits before the point of an Excellon file in inches that does not say.
    pub excellon_inch_integer_digits: u32,
    /// The digits after the point of an Excellon file in inches that does not say.
    pub excellon_inch_decimal_digits: u32,
    /// The digits before the point of an Excellon file in millimetres that does not say.
    pub excellon_metric_integer_digits: u32,
    /// The digits after the point of an Excellon file in millimetres that does not say.
    pub excellon_metric_decimal_digits: u32,
}

impl Default for ImportSettings {
    fn default() -> Self {
        ImportSettings {
            max_file_bytes: 64 * 1024 * 1024,
            max_files: 64,
            max_commands: 5_000_000,
            max_apertures: 4096,
            max_objects: 2_000_000,
            max_region_points: 2_000_000,
            max_macro_primitives: 256,
            max_expression_chars: 256,
            arc_chord_nm: 5_000,
            arc_max_segments: 4096,
            arc_radius_tolerance_nm: 5_000,
            coordinate_limit_nm: 1 << 30,
            compare_tolerance_nm: 1_000,
            odb_z_max_output_bytes: 256 * 1024 * 1024,
            odb_z_max_codes: 250_000_000,
            odb_board_max_features: 2_000_000,
            odb_board_max_symbols: 65_536,
            odb_board_max_components: 200_000,
            odb_board_via_ring_nm: 150_000,
            odb_board_zone_clearance_nm: 200_000,
            odb_board_skip_unknown_symbols: false,
            odb_board_fallback_pad_nm: 100_000,
            odb_board_free_pads_as_parts: true,
            odb_board_infer_nets: true,
            odb_board_net_tolerance_nm: 1_000,
            odb_board_net_max_objects: 2_000_000,
            odb_board_net_max_contacts: 8_000_000,
            odb_board_net_max_steps: 200_000_000,
            excellon_omission: ZeroOmission::Leading,
            excellon_inch_integer_digits: 2,
            excellon_inch_decimal_digits: 4,
            excellon_metric_integer_digits: 3,
            excellon_metric_decimal_digits: 3,
        }
    }
}

/// A switch written as `true` or `false`.
fn flag(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

impl ImportSettings {
    /// Parses a settings text. Blank lines and lines starting with `#` are ignored.
    pub fn parse(text: &str) -> Result<ImportSettings, GbrError> {
        let mut s = ImportSettings::default();
        for (index, raw) in text.lines().enumerate() {
            let line = index + 1;
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let (key, value) = trimmed.split_once('=').ok_or_else(|| {
                GbrError::new(SETTINGS_INVALID, format!("line {line}: not key = value"))
            })?;
            let (key, value) = (key.trim(), value.trim());
            let bad = || {
                GbrError::new(
                    SETTINGS_INVALID,
                    format!("line {line}: the value of {key} is not valid"),
                )
            };
            match key {
                "max_file_bytes" => s.max_file_bytes = value.parse().map_err(|_| bad())?,
                "max_files" => s.max_files = value.parse().map_err(|_| bad())?,
                "max_commands" => s.max_commands = value.parse().map_err(|_| bad())?,
                "max_apertures" => s.max_apertures = value.parse().map_err(|_| bad())?,
                "max_objects" => s.max_objects = value.parse().map_err(|_| bad())?,
                "max_region_points" => s.max_region_points = value.parse().map_err(|_| bad())?,
                "max_macro_primitives" => {
                    s.max_macro_primitives = value.parse().map_err(|_| bad())?
                }
                "max_expression_chars" => {
                    s.max_expression_chars = value.parse().map_err(|_| bad())?
                }
                "arc_chord_nm" => s.arc_chord_nm = value.parse().map_err(|_| bad())?,
                "arc_max_segments" => s.arc_max_segments = value.parse().map_err(|_| bad())?,
                "arc_radius_tolerance_nm" => {
                    s.arc_radius_tolerance_nm = value.parse().map_err(|_| bad())?
                }
                "coordinate_limit_nm" => {
                    s.coordinate_limit_nm = value.parse().map_err(|_| bad())?
                }
                "compare_tolerance_nm" => {
                    s.compare_tolerance_nm = value.parse().map_err(|_| bad())?
                }
                "odb_z_max_output_bytes" => {
                    s.odb_z_max_output_bytes = value.parse().map_err(|_| bad())?
                }
                "odb_z_max_codes" => s.odb_z_max_codes = value.parse().map_err(|_| bad())?,
                "odb_board_max_features" => {
                    s.odb_board_max_features = value.parse().map_err(|_| bad())?
                }
                "odb_board_max_symbols" => {
                    s.odb_board_max_symbols = value.parse().map_err(|_| bad())?
                }
                "odb_board_max_components" => {
                    s.odb_board_max_components = value.parse().map_err(|_| bad())?
                }
                "odb_board_via_ring_nm" => {
                    s.odb_board_via_ring_nm = value.parse().map_err(|_| bad())?
                }
                "odb_board_zone_clearance_nm" => {
                    s.odb_board_zone_clearance_nm = value.parse().map_err(|_| bad())?
                }
                "odb_board_skip_unknown_symbols" => {
                    s.odb_board_skip_unknown_symbols = flag(value).ok_or_else(bad)?
                }
                "odb_board_fallback_pad_nm" => {
                    s.odb_board_fallback_pad_nm = value.parse().map_err(|_| bad())?
                }
                "odb_board_free_pads_as_parts" => {
                    s.odb_board_free_pads_as_parts = flag(value).ok_or_else(bad)?
                }
                "odb_board_infer_nets" => s.odb_board_infer_nets = flag(value).ok_or_else(bad)?,
                "odb_board_net_tolerance_nm" => {
                    s.odb_board_net_tolerance_nm = value.parse().map_err(|_| bad())?
                }
                "odb_board_net_max_objects" => {
                    s.odb_board_net_max_objects = value.parse().map_err(|_| bad())?
                }
                "odb_board_net_max_contacts" => {
                    s.odb_board_net_max_contacts = value.parse().map_err(|_| bad())?
                }
                "odb_board_net_max_steps" => {
                    s.odb_board_net_max_steps = value.parse().map_err(|_| bad())?
                }
                "excellon_omission" => {
                    s.excellon_omission = match value {
                        "leading" => ZeroOmission::Leading,
                        "trailing" => ZeroOmission::Trailing,
                        _ => return Err(bad()),
                    }
                }
                "excellon_inch_integer_digits" => {
                    s.excellon_inch_integer_digits = value.parse().map_err(|_| bad())?
                }
                "excellon_inch_decimal_digits" => {
                    s.excellon_inch_decimal_digits = value.parse().map_err(|_| bad())?
                }
                "excellon_metric_integer_digits" => {
                    s.excellon_metric_integer_digits = value.parse().map_err(|_| bad())?
                }
                "excellon_metric_decimal_digits" => {
                    s.excellon_metric_decimal_digits = value.parse().map_err(|_| bad())?
                }
                _ => {
                    return Err(GbrError::new(
                        SETTINGS_INVALID,
                        format!("line {line}: unknown key {key}"),
                    ))
                }
            }
        }
        s.validate()?;
        Ok(s)
    }

    /// Checks the ranges that the readers rely on.
    pub fn validate(&self) -> Result<(), GbrError> {
        let fail = |what: &str| Err(GbrError::new(SETTINGS_INVALID, what.to_string()));
        if !(1..=1 << 30).contains(&self.max_file_bytes) {
            return fail("max_file_bytes must be between 1 and 2^30");
        }
        if !(1..=1024).contains(&self.max_files) {
            return fail("max_files must be between 1 and 1024");
        }
        if !(1..=100_000_000).contains(&self.max_commands) {
            return fail("max_commands must be between 1 and 100000000");
        }
        if !(1..=1_000_000).contains(&self.max_apertures) {
            return fail("max_apertures must be between 1 and 1000000");
        }
        if !(1..=100_000_000).contains(&self.max_objects) {
            return fail("max_objects must be between 1 and 100000000");
        }
        if !(1..=100_000_000).contains(&self.max_region_points) {
            return fail("max_region_points must be between 1 and 100000000");
        }
        if !(1..=4096).contains(&self.max_macro_primitives) {
            return fail("max_macro_primitives must be between 1 and 4096");
        }
        if !(8..=4096).contains(&self.max_expression_chars) {
            return fail("max_expression_chars must be between 8 and 4096");
        }
        if !(1..=1_000_000).contains(&self.arc_chord_nm) {
            return fail("arc_chord_nm must be between 1 and 1000000");
        }
        if !(1..=65_536).contains(&self.arc_max_segments) {
            return fail("arc_max_segments must be between 1 and 65536");
        }
        if !(0..=1_000_000).contains(&self.arc_radius_tolerance_nm) {
            return fail("arc_radius_tolerance_nm must be between 0 and 1000000");
        }
        if !(1..=1 << 40).contains(&self.coordinate_limit_nm) {
            return fail("coordinate_limit_nm must be between 1 and 2^40");
        }
        if !(0..=1_000_000).contains(&self.compare_tolerance_nm) {
            return fail("compare_tolerance_nm must be between 0 and 1000000");
        }
        if !(1..=1 << 30).contains(&self.odb_z_max_output_bytes) {
            return fail("odb_z_max_output_bytes must be between 1 and 2^30");
        }
        if !(1..=1 << 30).contains(&self.odb_z_max_codes) {
            return fail("odb_z_max_codes must be between 1 and 2^30");
        }
        if !(1..=100_000_000).contains(&self.odb_board_max_features) {
            return fail("odb_board_max_features must be between 1 and 100000000");
        }
        if !(1..=1_000_000).contains(&self.odb_board_max_symbols) {
            return fail("odb_board_max_symbols must be between 1 and 1000000");
        }
        if !(1..=10_000_000).contains(&self.odb_board_max_components) {
            return fail("odb_board_max_components must be between 1 and 10000000");
        }
        if !(1..=10_000_000).contains(&self.odb_board_via_ring_nm) {
            return fail("odb_board_via_ring_nm must be between 1 and 10000000");
        }
        if !(1..=10_000_000).contains(&self.odb_board_fallback_pad_nm) {
            return fail("odb_board_fallback_pad_nm must be between 1 and 10000000");
        }
        if !(0..=100_000_000).contains(&self.odb_board_zone_clearance_nm) {
            return fail("odb_board_zone_clearance_nm must be between 0 and 100000000");
        }
        if !(0..=1_000_000).contains(&self.odb_board_net_tolerance_nm) {
            return fail("odb_board_net_tolerance_nm must be between 0 and 1000000");
        }
        if !(1..=100_000_000).contains(&self.odb_board_net_max_objects) {
            return fail("odb_board_net_max_objects must be between 1 and 100000000");
        }
        if !(1..=1_000_000_000).contains(&self.odb_board_net_max_contacts) {
            return fail("odb_board_net_max_contacts must be between 1 and 1000000000");
        }
        if !(1..=1_000_000_000_000).contains(&self.odb_board_net_max_steps) {
            return fail("odb_board_net_max_steps must be between 1 and 1000000000000");
        }
        let digits = |integer: u32, decimal: u32| {
            (1..=8).contains(&integer) && (1..=8).contains(&decimal) && integer + decimal <= 15
        };
        if !digits(
            self.excellon_inch_integer_digits,
            self.excellon_inch_decimal_digits,
        ) {
            return fail("the Excellon inch digits must be 1 to 8 each and 15 at most together");
        }
        if !digits(
            self.excellon_metric_integer_digits,
            self.excellon_metric_decimal_digits,
        ) {
            return fail("the Excellon metric digits must be 1 to 8 each and 15 at most together");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_overrides() {
        assert_eq!(
            ImportSettings::parse("# nothing\n").unwrap(),
            ImportSettings::default()
        );
        let s = ImportSettings::parse(
            "max_files = 3\nexcellon_omission = trailing\narc_chord_nm = 100\n",
        )
        .unwrap();
        assert_eq!(s.max_files, 3);
        assert_eq!(s.excellon_omission, ZeroOmission::Trailing);
        assert_eq!(s.arc_chord_nm, 100);
        assert_eq!(s.max_objects, ImportSettings::default().max_objects);
        let z = ImportSettings::parse(
            "odb_z_max_output_bytes = 1000
odb_z_max_codes = 50
",
        )
        .unwrap();
        assert_eq!((z.odb_z_max_output_bytes, z.odb_z_max_codes), (1000, 50));
    }

    #[test]
    fn the_limits_of_the_board_made_from_an_odb_job_are_read() {
        let s = ImportSettings::parse(
            "odb_board_max_features = 10
odb_board_max_symbols = 20
odb_board_max_components = 30
odb_board_via_ring_nm = 40
odb_board_zone_clearance_nm = 0
odb_board_skip_unknown_symbols = true
odb_board_free_pads_as_parts = false
",
        )
        .unwrap();
        assert_eq!(
            (
                s.odb_board_max_features,
                s.odb_board_max_symbols,
                s.odb_board_max_components,
                s.odb_board_via_ring_nm,
                s.odb_board_zone_clearance_nm
            ),
            (10, 20, 30, 40, 0)
        );
        assert!(s.odb_board_skip_unknown_symbols);
        assert!(!s.odb_board_free_pads_as_parts);
    }

    #[test]
    fn the_settings_of_the_net_inference_are_read_and_kept_in_range() {
        let s = ImportSettings::parse(
            "odb_board_infer_nets = false
odb_board_net_tolerance_nm = 0
odb_board_net_max_objects = 5
odb_board_net_max_contacts = 6
odb_board_net_max_steps = 7
",
        )
        .unwrap();
        assert!(!s.odb_board_infer_nets);
        assert_eq!(
            (
                s.odb_board_net_tolerance_nm,
                s.odb_board_net_max_objects,
                s.odb_board_net_max_contacts,
                s.odb_board_net_max_steps
            ),
            (0, 5, 6, 7)
        );
        for (text, needle) in [
            ("odb_board_infer_nets = maybe", "odb_board_infer_nets"),
            (
                "odb_board_net_tolerance_nm = -1",
                "odb_board_net_tolerance_nm",
            ),
            (
                "odb_board_net_tolerance_nm = 2000000",
                "odb_board_net_tolerance_nm",
            ),
            ("odb_board_net_max_objects = 0", "odb_board_net_max_objects"),
            (
                "odb_board_net_max_contacts = 0",
                "odb_board_net_max_contacts",
            ),
            ("odb_board_net_max_steps = 0", "odb_board_net_max_steps"),
            ("odb_board_net_max_steps = many", "odb_board_net_max_steps"),
        ] {
            let e = ImportSettings::parse(text).unwrap_err();
            assert!(e.detail.contains(needle), "{text}: {}", e.detail);
        }
    }

    #[test]
    fn bad_lines_are_refused_with_their_number() {
        for (text, needle) in [
            ("max_files = many", "max_files"),
            ("max_files = 0", "max_files"),
            ("colour = red", "unknown key"),
            ("oops", "key = value"),
            ("excellon_omission = both", "excellon_omission"),
            ("arc_chord_nm = 0", "arc_chord_nm"),
            ("odb_z_max_output_bytes = 0", "odb_z_max_output_bytes"),
            ("odb_z_max_codes = 2000000000", "odb_z_max_codes"),
            ("odb_board_max_features = 0", "odb_board_max_features"),
            ("odb_board_max_symbols = 2000000", "odb_board_max_symbols"),
            ("odb_board_max_components = 0", "odb_board_max_components"),
            ("odb_board_via_ring_nm = 0", "odb_board_via_ring_nm"),
            (
                "odb_board_zone_clearance_nm = -1",
                "odb_board_zone_clearance_nm",
            ),
            (
                "odb_board_skip_unknown_symbols = yes",
                "odb_board_skip_unknown_symbols",
            ),
            (
                "odb_board_free_pads_as_parts = 1",
                "odb_board_free_pads_as_parts",
            ),
            ("max_expression_chars = 2", "max_expression_chars"),
            ("excellon_inch_integer_digits = 9", "inch digits"),
            ("excellon_metric_decimal_digits = 0", "metric digits"),
        ] {
            let e = ImportSettings::parse(text).unwrap_err();
            assert_eq!(e.code, SETTINGS_INVALID, "{text}");
            assert!(e.detail.contains(needle), "{text}: {}", e.detail);
        }
        let e = ImportSettings::parse("\n\nmax_files = x").unwrap_err();
        assert!(e.detail.starts_with("line 3"), "{}", e.detail);
    }

    #[test]
    fn the_shipped_settings_file_is_the_defaults() {
        let text = include_str!("../../../config/gerber_import.cfg");
        assert_eq!(
            ImportSettings::parse(text).unwrap(),
            ImportSettings::default()
        );
    }
}
