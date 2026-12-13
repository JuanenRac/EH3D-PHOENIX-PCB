// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/src/limits.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The limits of the readers of EAGLE board and schematic files, read from `config/eagle_board.cfg`.
//!
//! They bound the work that is not bounded by the size of the file alone: the tests of rings
//! against each other grow with the square of their number. What goes over a limit is not read
//! and is counted in a `PHOENIX-EAGLE-022` note that names the limit.

/// The limits of the readers of EAGLE files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EagleLimits {
    /// The most closed rings of the outline layer (the outline and its openings) that are kept
    /// and tested for lying inside the largest one.
    pub max_outline_rings: usize,
    /// The most point-in-polygon tests (points of a restrict area times points of a pour) made
    /// while the restrict areas are given to the pours.
    pub max_restrict_checks: u64,
    /// The most tests of an end of a net against a wire of a bus made while the entries of the
    /// buses of a schematic are found.
    pub max_bus_checks: u64,
    /// Whether a hatched pour is read as a solid one. When it is not, it is left out: the files
    /// would hold copper between the lines of the hatch, where the design has none.
    pub hatched_pours_solid: bool,
    /// A solder mask frame of the design rules smaller than this is given to the pad as its
    /// margin, so that its opening is not made larger than the rules say.
    pub stop_frame_applied_below_nm: u64,
    /// Two ends of the wires of the outline layer no further apart than this (nanometres) are one
    /// corner.
    pub outline_join_tolerance_nm: u64,
    /// Whether the silkscreen wires and texts of the packages (and the names and values of the
    /// parts) are read as silkscreen of the board.
    pub package_silk: bool,
    /// The most XML nodes (elements, attributes and texts) a board or a schematic may have; a
    /// file with more is refused before it fills the memory (about 185 bytes a node).
    pub max_xml_nodes: usize,
    /// The most memory, in megabytes, that the tree of a board or a schematic may take by the
    /// estimate of the XML parser (about 185 bytes a node plus the text of the file); a file over
    /// it is refused before it fills the memory.
    pub max_xml_memory_mb: usize,
}

/// The most that a limit may be set to.
const CEILING: u64 = 1_000_000_000_000;

impl Default for EagleLimits {
    fn default() -> Self {
        EagleLimits {
            max_outline_rings: 10_000,
            max_restrict_checks: 100_000_000,
            max_bus_checks: 100_000_000,
            hatched_pours_solid: false,
            stop_frame_applied_below_nm: 50_000,
            outline_join_tolerance_nm: 10_000,
            package_silk: false,
            max_xml_nodes: 5_000_000,
            max_xml_memory_mb: 2048,
        }
    }
}

impl EagleLimits {
    /// Reads the limits from a settings text of `key = value` lines. Blank lines and lines that
    /// start with `#` are ignored and a missing key keeps its default. An unknown key, a line
    /// that is not `key = value` and a value that is not a whole number from 1 to
    /// 1000000000000 are errors that name the line.
    pub fn parse(text: &str) -> Result<EagleLimits, String> {
        let mut limits = EagleLimits::default();
        for (index, raw) in text.lines().enumerate() {
            let line = index + 1;
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let (key, value) = trimmed
                .split_once('=')
                .ok_or_else(|| format!("line {line}: not key = value"))?;
            let (key, value) = (key.trim(), value.trim());
            let number = || -> Result<u64, String> {
                let n: u64 = value
                    .parse()
                    .map_err(|_| format!("line {line}: {key} is not a whole number"))?;
                if n == 0 || n > CEILING {
                    return Err(format!("line {line}: {key} must be from 1 to {CEILING}"));
                }
                Ok(n)
            };
            match key {
                "max_outline_rings" => {
                    limits.max_outline_rings = usize::try_from(number()?)
                        .map_err(|_| format!("line {line}: {key} is too large"))?;
                }
                "max_restrict_checks" => limits.max_restrict_checks = number()?,
                "max_bus_checks" => limits.max_bus_checks = number()?,
                "hatched_pours_solid" => {
                    limits.hatched_pours_solid = match value {
                        "0" => false,
                        "1" => true,
                        _ => return Err(format!("line {line}: {key} must be 0 or 1")),
                    };
                }
                "stop_frame_applied_below_nm" => limits.stop_frame_applied_below_nm = number()?,
                "outline_join_tolerance_nm" => limits.outline_join_tolerance_nm = number()?,
                "package_silk" => {
                    limits.package_silk = match value {
                        "0" => false,
                        "1" => true,
                        _ => return Err(format!("line {line}: {key} must be 0 or 1")),
                    };
                }
                "max_xml_nodes" => {
                    limits.max_xml_nodes = usize::try_from(number()?)
                        .map_err(|_| format!("line {line}: {key} is too large"))?;
                }
                "max_xml_memory_mb" => {
                    limits.max_xml_memory_mb = usize::try_from(number()?)
                        .map_err(|_| format!("line {line}: {key} is too large"))?;
                }
                _ => return Err(format!("line {line}: unknown key {key}")),
            }
        }
        Ok(limits)
    }

    /// The limits of the XML parser that these limits set.
    pub fn xml_limits(&self) -> eh3d_phoenix_eagle::Limits {
        eh3d_phoenix_eagle::Limits {
            max_nodes: self.max_xml_nodes,
            max_memory_bytes: self.max_xml_memory_mb.saturating_mul(1024 * 1024),
            ..eh3d_phoenix_eagle::Limits::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_limits_are_the_default() {
        let shipped = include_str!("../../../config/eagle_board.cfg");
        assert_eq!(EagleLimits::parse(shipped), Ok(EagleLimits::default()));
    }

    #[test]
    fn a_line_changes_one_value_and_the_rest_keep_the_default() {
        let l = EagleLimits::parse("# note\n\nmax_bus_checks = 7\n").unwrap();
        assert_eq!(l.max_bus_checks, 7);
        assert_eq!(
            l.max_outline_rings,
            EagleLimits::default().max_outline_rings
        );
        assert_eq!(
            l.max_restrict_checks,
            EagleLimits::default().max_restrict_checks
        );
    }

    #[test]
    fn the_settings_are_strict() {
        for (text, line) in [
            ("max_bus_checks = 0", 1),
            ("max_bus_checks = 1000000000001", 1),
            ("\nmax_outline_rings = x", 2),
            ("max_restrict_checks = -1", 1),
            ("max_outline_rings", 1),
            ("\n\nwhat = 3", 3),
            ("hatched_pours_solid = 2", 1),
            ("outline_join_tolerance_nm = 0", 1),
            ("package_silk = 2", 1),
        ] {
            let e = EagleLimits::parse(text).unwrap_err();
            assert!(e.starts_with(&format!("line {line}:")), "{text}: {e}");
        }
    }
}
