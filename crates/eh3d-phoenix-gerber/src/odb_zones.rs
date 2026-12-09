// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_zones.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader of the zones of a step of an ODB++ job (`steps/<step>/zones`): the parts of a
//! rigid-flex board that are rigid and the parts that are flexible.
//!
//! The file has a header (`UNITS=INCH` or `UNITS=MM`, or the old `U INCH`, `ID=`) and then, for
//! each zone, a line `ZONE <name>`, a line `LYR <row> <row> ...` that lists the rows of the matrix
//! of the layers the zone has, and the outline of the zone as a surface `S P 0`, `OB`, `OS`, `OC`,
//! `OE`, `SE`, written as in a features file. The attributes after a `;` are skipped.
//!
//! A zone called `rigid` is [`OdbZoneKind::Rigid`], one called `flex` is [`OdbZoneKind::Flex`] (in
//! any case), and any other name is kept as written. The reader refuses with `PHOENIX-GBR-020` and
//! the line a record that is not one of these, a `LYR` or a surface before the first `ZONE`, a row
//! that is not a positive whole number, a zone with no `LYR` or with no outline, a surface that
//! the reader of the features refuses (with the line of the zone file), and units that are not
//! declared and not given by the caller.

use crate::codes::{GbrError, ODB_UNSUPPORTED};
use crate::odb::{OdbLayer, OdbMatrix};
use crate::odb_features::{
    parse_features, refuse, OdbContour, OdbFeature, OdbFeatureLimits, OdbUnits,
};
use crate::odb_text::{check_line, guard, OdbTextLimits};

/// What a zone is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OdbZoneKind {
    /// A rigid part of the board.
    Rigid,
    /// A flexible part of the board.
    Flex,
    /// A zone with another name, kept as written.
    Other(String),
}

/// A zone of a rigid-flex step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbZone {
    /// The name as written.
    pub name: String,
    /// What the zone is, told from its name.
    pub kind: OdbZoneKind,
    /// The rows of the matrix of the layers the zone has, in the order of the file.
    pub rows: Vec<u32>,
    /// The contours of the outline of the zone (islands and holes), in nanometres.
    pub contours: Vec<OdbContour>,
}

impl OdbZone {
    /// The layers of the zone, found in the matrix by their rows (a row that the matrix does not
    /// have is left out).
    pub fn layers<'a>(&self, matrix: &'a OdbMatrix) -> Vec<&'a OdbLayer> {
        self.rows
            .iter()
            .filter_map(|row| matrix.layers.iter().find(|l| l.row == *row))
            .collect()
    }
}

/// The zones of a step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OdbZones {
    /// The units the file declared, or the ones the caller gave.
    pub units: Option<OdbUnits>,
    /// The zones, in the order of the file.
    pub zones: Vec<OdbZone>,
}

/// A zone that is being read.
struct Open {
    line: usize,
    name: String,
    rows: Option<Vec<u32>>,
    /// The lines of the outline and the line of the file each one came from.
    outline: Vec<(usize, String)>,
}

fn kind_of(name: &str) -> OdbZoneKind {
    if name.eq_ignore_ascii_case("rigid") {
        OdbZoneKind::Rigid
    } else if name.eq_ignore_ascii_case("flex") {
        OdbZoneKind::Flex
    } else {
        OdbZoneKind::Other(name.to_owned())
    }
}

/// The zone, made from what was read of it.
fn close(
    open: Open,
    units: Option<OdbUnits>,
    features: &OdbFeatureLimits,
) -> Result<OdbZone, GbrError> {
    let Some(rows) = open.rows else {
        return Err(refuse(open.line, "a zone has no LYR"));
    };
    if open.outline.is_empty() {
        return Err(refuse(open.line, "a zone has no outline"));
    }
    let mut text = String::new();
    for (_, line) in &open.outline {
        text.push_str(line);
        text.push('\n');
    }
    let read = parse_features(text.as_bytes(), units, features).map_err(|mut e| {
        if e.line > 0 {
            e.line = open
                .outline
                .get(e.line - 1)
                .map_or(open.line, |(no, _)| *no);
        }
        e
    })?;
    let mut contours = Vec::new();
    for feature in read.features {
        if let OdbFeature::Surface { contours: c, .. } = feature {
            contours.extend(c);
        }
    }
    Ok(OdbZone {
        kind: kind_of(&open.name),
        name: open.name,
        rows,
        contours,
    })
}

/// Reads the zones of a step. `default_units` are the units to use when the file declares none
/// (the ones of the step).
pub fn parse_zones(
    bytes: &[u8],
    default_units: Option<OdbUnits>,
    limits: &OdbTextLimits,
    features: &OdbFeatureLimits,
) -> Result<OdbZones, GbrError> {
    let text = guard(bytes, limits)?;
    let mut declared: Option<OdbUnits> = None;
    let mut zones: Vec<OdbZone> = Vec::new();
    let mut open: Option<Open> = None;
    for (index, raw) in text.lines().enumerate() {
        let no = index + 1;
        check_line(limits, no, raw)?;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            match key.trim().to_ascii_uppercase().as_str() {
                "UNITS" => {
                    declared = Some(OdbUnits::from_word(value).ok_or_else(|| {
                        refuse(no, format!("the units {} are not INCH or MM", value.trim()))
                    })?);
                    continue;
                }
                "ID" => continue,
                _ => {}
            }
        }
        let body = line.split_once(';').map_or(line, |(before, _)| before);
        let tokens: Vec<&str> = body.split_whitespace().collect();
        let Some(&first) = tokens.first() else {
            return Err(refuse(no, "a line with no record"));
        };
        match first.to_ascii_uppercase().as_str() {
            "U" => {
                let Some(word) = tokens.get(1) else {
                    return Err(refuse(no, "U has no units"));
                };
                declared =
                    Some(OdbUnits::from_word(word).ok_or_else(|| {
                        refuse(no, format!("the units {word} are not INCH or MM"))
                    })?);
            }
            "ZONE" => {
                if let Some(done) = open.take() {
                    zones.push(close(done, declared.or(default_units), features)?);
                }
                if zones.len() >= limits.max_items {
                    return Err(GbrError::at(
                        crate::codes::LIMIT_EXCEEDED,
                        no,
                        format!("more than {} zones", limits.max_items),
                    ));
                }
                let name = body.trim_start()[4..].trim();
                if name.is_empty() {
                    return Err(refuse(no, "a zone has no name"));
                }
                open = Some(Open {
                    line: no,
                    name: name.to_owned(),
                    rows: None,
                    outline: Vec::new(),
                });
            }
            "LYR" => {
                let Some(current) = open.as_mut() else {
                    return Err(refuse(no, "LYR before the first ZONE"));
                };
                let mut rows = Vec::with_capacity(tokens.len().saturating_sub(1));
                for token in &tokens[1..] {
                    rows.push(
                        token
                            .parse::<u32>()
                            .ok()
                            .filter(|r| *r >= 1)
                            .ok_or_else(|| {
                                refuse(no, format!("{token} is not a row of the matrix"))
                            })?,
                    );
                }
                current.rows = Some(rows);
            }
            "S" | "OB" | "OS" | "OC" | "OE" | "SE" => {
                let Some(current) = open.as_mut() else {
                    return Err(refuse(no, "an outline before the first ZONE"));
                };
                current.outline.push((no, line.to_owned()));
            }
            other => {
                return Err(GbrError::at(
                    ODB_UNSUPPORTED,
                    no,
                    format!("the record {other} is not read"),
                ))
            }
        }
    }
    if let Some(done) = open.take() {
        zones.push(close(done, declared.or(default_units), features)?);
    }
    Ok(OdbZones {
        units: declared.or(default_units),
        zones,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::{INPUT_TOO_LARGE, LIMIT_EXCEEDED};
    use crate::odb::{parse_matrix, OdbLimits};
    use crate::odb_features::OdbSegment;

    const SAMPLE: &str = "UNITS=INCH\nID=5\n\n#rigid\nZONE rigid;UID=7\nLYR 1 2 3 \nS P 0;ID=8\nOB 0 0 I\nOC 1 0 0.5 0 N\nOS 1 1\nOS 0 1\nOE\nSE\n#flex\nZONE Flex\nLYR 2\nS P 0\nOB 1 0 I\nOS 2 0\nOS 2 1\nOE\nOB 1.5 0.5 H\nOS 1.6 0.5\nOS 1.6 0.6\nOE\nSE\nZONE stiffener\nLYR 4 5\nS P 0\nOB 0 0 I\nOS 1 1\nOE\nSE\n";

    fn parse(text: &str) -> Result<OdbZones, GbrError> {
        parse_zones(
            text.as_bytes(),
            None,
            &OdbTextLimits::default(),
            &OdbFeatureLimits::default(),
        )
    }

    fn refused(text: &str) -> GbrError {
        let e = parse(text).unwrap_err();
        assert_eq!(e.code, ODB_UNSUPPORTED, "{text}: {e}");
        e
    }

    #[test]
    fn the_zones_with_their_rows_and_outlines_are_read() {
        let z = parse(SAMPLE).unwrap();
        assert_eq!(z.units, Some(OdbUnits::Inch));
        assert_eq!(z.zones.len(), 3);
        assert_eq!(z.zones[0].kind, OdbZoneKind::Rigid);
        assert_eq!(z.zones[0].name, "rigid");
        assert_eq!(z.zones[0].rows, vec![1, 2, 3]);
        assert_eq!(z.zones[0].contours.len(), 1);
        assert!(matches!(
            z.zones[0].contours[0].segments[0],
            OdbSegment::Arc {
                clockwise: false,
                ..
            }
        ));
        assert_eq!(z.zones[1].kind, OdbZoneKind::Flex);
        assert_eq!(z.zones[1].contours.len(), 2);
        assert!(z.zones[1].contours[0].island && !z.zones[1].contours[1].island);
        assert_eq!(z.zones[1].contours[0].start.x, 25_400_000);
        assert_eq!(z.zones[2].kind, OdbZoneKind::Other("stiffener".to_owned()));
    }

    #[test]
    fn the_layers_of_a_zone_are_found_in_the_matrix() {
        let matrix = "LAYER {\n ROW=1\n TYPE=SIGNAL\n NAME=top\n}\nLAYER {\n ROW=2\n TYPE=DIELECTRIC\n NAME=flex_base\n}\nLAYER {\n ROW=3\n TYPE=SIGNAL\n NAME=bottom\n}\n";
        let m = parse_matrix(matrix.as_bytes(), &OdbLimits::default()).unwrap();
        let z = parse(SAMPLE).unwrap();
        let names = |zone: &OdbZone| -> Vec<String> {
            zone.layers(&m).iter().map(|l| l.name.clone()).collect()
        };
        assert_eq!(names(&z.zones[0]), vec!["top", "flex_base", "bottom"]);
        assert_eq!(names(&z.zones[1]), vec!["flex_base"]);
        assert!(names(&z.zones[2]).is_empty());
    }

    #[test]
    fn the_units_come_from_the_caller_when_the_file_declares_none() {
        let text = "ZONE rigid\nLYR 1\nS P 0\nOB 1 1 I\nOS 2 2\nOE\nSE\n";
        assert!(refused(text).detail.contains("units"));
        let z = parse_zones(
            text.as_bytes(),
            Some(OdbUnits::Mm),
            &OdbTextLimits::default(),
            &OdbFeatureLimits::default(),
        )
        .unwrap();
        assert_eq!(z.zones[0].contours[0].start.x, 1_000_000);
        assert!(parse("").unwrap().zones.is_empty());
        assert_eq!(parse("U MM\n").unwrap().units, Some(OdbUnits::Mm));
    }

    #[test]
    fn what_the_reader_does_not_know_is_refused_with_the_line_of_the_zone_file() {
        for (text, line, word) in [
            ("UNITS=SOME\n", 1, "SOME"),
            ("U\n", 1, "no units"),
            ("LYR 1\n", 1, "before the first ZONE"),
            ("S P 0\n", 1, "before the first ZONE"),
            ("ZONE\n", 1, "no name"),
            ("UNITS=MM\nZONE a\nLYR 1 x\n", 3, "not a row"),
            ("UNITS=MM\nZONE a\nLYR 0\n", 3, "not a row"),
            (
                "UNITS=MM\nZONE a\nS P 0\nOB 0 0 I\nOS 1 1\nOE\nSE\n",
                2,
                "no LYR",
            ),
            ("UNITS=MM\nZONE a\nLYR 1\n", 2, "no outline"),
            (
                "UNITS=MM\nZONE a\nLYR 1\nS P 0\nOB 0 0 I\nOS 1 q\nOE\nSE\n",
                6,
                "coordinate",
            ),
            (
                "UNITS=MM\nZONE a\nLYR 1\nS P 0\nOB 0 0 I\nOE\n",
                4,
                "not closed",
            ),
            ("UNITS=MM\nHOLE 3\n", 2, "not read"),
            ("UNITS=MM\n;x\n", 2, "no record"),
        ] {
            let e = refused(text);
            assert_eq!(e.line, line, "{text}: {e}");
            assert!(e.detail.contains(word), "{text}: {e}");
        }
    }

    #[test]
    fn files_that_are_not_text_and_the_limits_are_refused() {
        for bytes in [
            &b"\x1f\x8b\x08"[..],
            &b"\xff\xfeZ\x00"[..],
            &b"ZONE \xe9\n"[..],
        ] {
            let e = parse_zones(
                bytes,
                None,
                &OdbTextLimits::default(),
                &OdbFeatureLimits::default(),
            )
            .unwrap_err();
            assert_eq!(e.code, ODB_UNSUPPORTED);
        }
        let small = |f: fn(&mut OdbTextLimits)| {
            let mut l = OdbTextLimits::default();
            f(&mut l);
            parse_zones(SAMPLE.as_bytes(), None, &l, &OdbFeatureLimits::default())
                .unwrap_err()
                .code
        };
        assert_eq!(small(|l| l.max_bytes = 10), INPUT_TOO_LARGE);
        assert_eq!(small(|l| l.max_lines = 5), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_line_chars = 10), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_items = 1), LIMIT_EXCEEDED);
    }

    #[test]
    fn a_text_cut_at_every_byte_is_read_or_refused_with_a_code() {
        let bytes = SAMPLE.as_bytes();
        for cut in 0..bytes.len() {
            match parse_zones(
                &bytes[..cut],
                None,
                &OdbTextLimits::default(),
                &OdbFeatureLimits::default(),
            ) {
                Ok(z) => assert!(z.zones.len() <= 3),
                Err(e) => assert!(
                    [ODB_UNSUPPORTED, INPUT_TOO_LARGE, LIMIT_EXCEEDED].contains(&e.code),
                    "{e}"
                ),
            }
        }
    }
}
