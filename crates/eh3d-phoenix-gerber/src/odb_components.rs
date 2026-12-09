// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_components.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader of the components of a side of an ODB++ job
//! (`steps/<step>/layers/<layer>/components`, the layer of the kind `COMPONENT`).
//!
//! The file has a header (`UNITS=INCH` or `UNITS=MM`, or the old `U INCH`, `ID=`, the names and
//! texts of attributes `@<n>` and `&<n>`) and then, for each component, a line
//! `CMP <package> <x> <y> <turn> <N|M> <reference> <part>` followed by its properties
//! `PRP <name> '<value>'` and its toeprints `TOP <pin> <x> <y> <turn> <N|M> <net> <subnet> <name>`.
//! The attributes after a `;` of a `CMP` or a `TOP` are skipped. The package is the number of the
//! package in the list of the file `eda/data`. The turns are in thousandths of a degree.
//!
//! The other records that tools write after a component (the part numbers and the vendors of the
//! bill of materials) are skipped and counted by name in `skipped`. The reader refuses with
//! `PHOENIX-GBR-020` and the line a `PRP` or a `TOP` before the first `CMP`, a record with too few
//! fields, a number that is not one, a mirror flag that is not `N` or `M`, units that are not
//! declared and not given by the caller, and text that is not UTF-8.

use std::collections::BTreeMap;

use crate::codes::{GbrError, LIMIT_EXCEEDED};
use crate::odb_features::{flag, need, point, refuse, whole, OdbPoint, OdbUnits};
use crate::odb_text::{check_line, guard, OdbTextLimits};
use crate::units::decimal_to_nm;

/// A toeprint: the place where a pin of a component meets the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbToeprint {
    /// The number of the pin.
    pub pin: u32,
    /// The place.
    pub at: OdbPoint,
    /// The turn, in thousandths of a degree, from 0 up to 360000.
    pub rotation_millideg: i64,
    /// True when it is mirrored.
    pub mirrored: bool,
    /// The number of the net.
    pub net: u32,
    /// The number of the subnet.
    pub subnet: u32,
    /// The name of the toeprint (the name of the pin of the package).
    pub name: String,
}

/// A component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbComponent {
    /// The number of the package in the list of `eda/data`.
    pub package: u32,
    /// The place.
    pub at: OdbPoint,
    /// The turn, in thousandths of a degree, from 0 up to 360000.
    pub rotation_millideg: i64,
    /// True when it is on the bottom side (mirrored).
    pub mirrored: bool,
    /// The reference designator.
    pub reference: String,
    /// The name of the part.
    pub part: String,
    /// The properties, in the order of the file.
    pub properties: Vec<(String, String)>,
    /// The toeprints, in the order of the file.
    pub toeprints: Vec<OdbToeprint>,
}

/// The components of a side.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OdbComponents {
    /// The units the file declared, or the ones the caller gave.
    pub units: Option<OdbUnits>,
    /// The components, in the order of the file.
    pub components: Vec<OdbComponent>,
    /// The records that were skipped, by name and with how many there were.
    pub skipped: Vec<(String, usize)>,
}

/// A turn in degrees, as thousandths of a degree from 0 up to 360000.
fn turn(token: &str, line: usize) -> Result<i64, GbrError> {
    decimal_to_nm(token, 1_000)
        .map(|v| v.rem_euclid(360_000))
        .ok_or_else(|| refuse(line, format!("{token} is not an angle")))
}

/// The value of a property: the text between the first and the last single quote of the rest of
/// the line, or the rest when it is not quoted.
fn property_value(rest: &str) -> String {
    let rest = rest.trim();
    match (rest.find('\''), rest.rfind('\'')) {
        (Some(first), Some(last)) if last > first => rest[first + 1..last].to_owned(),
        _ => rest.to_owned(),
    }
}

/// Reads the components of a side. `default_units` are the units to use when the file declares
/// none (the ones of the job or of the step).
pub fn parse_components(
    bytes: &[u8],
    default_units: Option<OdbUnits>,
    limits: &OdbTextLimits,
) -> Result<OdbComponents, GbrError> {
    let text = guard(bytes, limits)?;
    let mut declared: Option<OdbUnits> = None;
    let mut components: Vec<OdbComponent> = Vec::new();
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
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
        if line.starts_with('@') || line.starts_with('&') {
            continue;
        }
        let word = line
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        let units = declared.or(default_units);
        let need_units = || units.ok_or_else(|| refuse(no, "the units are not declared"));
        match word.as_str() {
            "U" => {
                let tokens: Vec<&str> = line.split_whitespace().collect();
                need(&tokens, 2, no)?;
                declared = Some(OdbUnits::from_word(tokens[1]).ok_or_else(|| {
                    refuse(no, format!("the units {} are not INCH or MM", tokens[1]))
                })?);
            }
            "CMP" => {
                let body = line.split_once(';').map_or(line, |(before, _)| before);
                let tokens: Vec<&str> = body.split_whitespace().collect();
                need(&tokens, 8, no)?;
                let u = need_units()?;
                if components.len() >= limits.max_items {
                    return Err(GbrError::at(
                        LIMIT_EXCEEDED,
                        no,
                        format!("more than {} components", limits.max_items),
                    ));
                }
                components.push(OdbComponent {
                    package: whole(tokens[1], no)?,
                    at: point(u, tokens[2], tokens[3], no)?,
                    rotation_millideg: turn(tokens[4], no)?,
                    mirrored: flag(tokens[5], 'M', 'N', no)?,
                    reference: tokens[6].to_owned(),
                    part: tokens[7].to_owned(),
                    properties: Vec::new(),
                    toeprints: Vec::new(),
                });
            }
            "PRP" => {
                let Some(current) = components.last_mut() else {
                    return Err(refuse(no, "PRP before the first CMP"));
                };
                let rest = line["PRP".len()..].trim_start();
                let (name, value) = rest
                    .split_once(char::is_whitespace)
                    .map_or((rest, ""), |(n, v)| (n, v));
                if name.is_empty() {
                    return Err(refuse(no, "a PRP with no name"));
                }
                current
                    .properties
                    .push((name.to_owned(), property_value(value)));
            }
            "TOP" => {
                let body = line.split_once(';').map_or(line, |(before, _)| before);
                let tokens: Vec<&str> = body.split_whitespace().collect();
                need(&tokens, 9, no)?;
                let u = need_units()?;
                let Some(current) = components.last_mut() else {
                    return Err(refuse(no, "TOP before the first CMP"));
                };
                current.toeprints.push(OdbToeprint {
                    pin: whole(tokens[1], no)?,
                    at: point(u, tokens[2], tokens[3], no)?,
                    rotation_millideg: turn(tokens[4], no)?,
                    mirrored: flag(tokens[5], 'M', 'N', no)?,
                    net: whole(tokens[6], no)?,
                    subnet: whole(tokens[7], no)?,
                    name: tokens[8].to_owned(),
                });
            }
            _ => *skipped.entry(word.clone()).or_insert(0) += 1,
        }
    }
    Ok(OdbComponents {
        units: declared.or(default_units),
        components,
        skipped: skipped.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::{INPUT_TOO_LARGE, ODB_UNSUPPORTED};

    const SAMPLE: &str = "UNITS=MM\n#\n#Feature attribute names\n#\n@0 .comp_mount_type\n\n#\n# CMP 0\nCMP 0 125.20 -90.90 0 N R1 Resistor_SMD_R_0603 ;0=1\nPRP Datasheet '~'\nPRP Description 'Resistor; 5 % = fine'\nPRP Value ''\nTOP 0 124.38 -90.90 0.0 N 0 0 1\nTOP 1 126.02 -90.90 0.0 N 0 1 2\n#\n# CMP 1\nCMP 1 88.30 -68.90 90.0 M P2 _bornier2 ;0=2\nCPN TESTPOINT\nIPN\nMPN 0 Y LQP03TN2N5B02\nMPN 0 Y OTHER\nTOP 0 99.50 -65.35 -90 M 1 0 1\n";

    fn parse(text: &str) -> Result<OdbComponents, GbrError> {
        parse_components(text.as_bytes(), None, &OdbTextLimits::default())
    }

    fn refused(text: &str) -> GbrError {
        let e = parse(text).unwrap_err();
        assert_eq!(e.code, ODB_UNSUPPORTED, "{text}: {e}");
        e
    }

    #[test]
    fn the_components_their_properties_and_their_toeprints_are_read() {
        let c = parse(SAMPLE).unwrap();
        assert_eq!(c.units, Some(OdbUnits::Mm));
        assert_eq!(c.components.len(), 2);
        let r1 = &c.components[0];
        assert_eq!((r1.package, r1.reference.as_str()), (0, "R1"));
        assert_eq!(r1.part, "Resistor_SMD_R_0603");
        assert_eq!(
            r1.at,
            OdbPoint {
                x: 125_200_000,
                y: -90_900_000
            }
        );
        assert_eq!((r1.rotation_millideg, r1.mirrored), (0, false));
        assert_eq!(
            r1.properties,
            vec![
                ("Datasheet".to_owned(), "~".to_owned()),
                ("Description".to_owned(), "Resistor; 5 % = fine".to_owned()),
                ("Value".to_owned(), String::new()),
            ]
        );
        assert_eq!(r1.toeprints.len(), 2);
        assert_eq!(r1.toeprints[1].pin, 1);
        assert_eq!((r1.toeprints[1].net, r1.toeprints[1].subnet), (0, 1));
        assert_eq!(r1.toeprints[1].name, "2");
        let p2 = &c.components[1];
        assert_eq!((p2.rotation_millideg, p2.mirrored), (90_000, true));
        assert_eq!(p2.toeprints[0].rotation_millideg, 270_000);
        assert!(p2.toeprints[0].mirrored);
    }

    #[test]
    fn the_records_that_are_not_read_are_counted_by_name() {
        let c = parse(SAMPLE).unwrap();
        assert_eq!(
            c.skipped,
            vec![
                ("CPN".to_owned(), 1),
                ("IPN".to_owned(), 1),
                ("MPN".to_owned(), 2)
            ]
        );
    }

    #[test]
    fn the_units_come_from_the_caller_or_from_the_old_record() {
        let text = "CMP 0 1 2 0 N R1 X\n";
        assert!(refused(text).detail.contains("units"));
        let c = parse_components(
            text.as_bytes(),
            Some(OdbUnits::Inch),
            &OdbTextLimits::default(),
        )
        .unwrap();
        assert_eq!(c.components[0].at.x, 25_400_000);
        let c = parse("U MM\nCMP 0 1 2 0 N R1 X\n").unwrap();
        assert_eq!(c.components[0].at.x, 1_000_000);
        assert_eq!(c.units, Some(OdbUnits::Mm));
    }

    #[test]
    fn what_the_reader_does_not_know_is_refused_with_its_line() {
        for (text, line, word) in [
            ("UNITS=SOME\n", 1, "SOME"),
            ("UNITS=MM\nPRP A 'b'\n", 2, "before the first CMP"),
            ("UNITS=MM\nTOP 0 1 1 0 N 0 0 1\n", 2, "before the first CMP"),
            ("UNITS=MM\nCMP 0 1 2 0 N R1\n", 2, "fields"),
            ("UNITS=MM\nCMP x 1 2 0 N R1 X\n", 2, "whole"),
            ("UNITS=MM\nCMP 0 a 2 0 N R1 X\n", 2, "coordinate"),
            ("UNITS=MM\nCMP 0 1 2 up N R1 X\n", 2, "angle"),
            ("UNITS=MM\nCMP 0 1 2 0 Q R1 X\n", 2, "M or N"),
            ("UNITS=MM\nCMP 0 1 2 0 N R1 X\nPRP\n", 3, "no name"),
            (
                "UNITS=MM\nCMP 0 1 2 0 N R1 X\nTOP 0 1 1 0 N 0 0\n",
                3,
                "fields",
            ),
            ("U\n", 1, "fields"),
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
            &b"\xff\xfeC\x00"[..],
            &b"CMP \xe9\n"[..],
        ] {
            let e = parse_components(bytes, None, &OdbTextLimits::default()).unwrap_err();
            assert_eq!(e.code, ODB_UNSUPPORTED);
        }
        let small = |f: fn(&mut OdbTextLimits)| {
            let mut l = OdbTextLimits::default();
            f(&mut l);
            parse_components(SAMPLE.as_bytes(), None, &l)
                .unwrap_err()
                .code
        };
        assert_eq!(small(|l| l.max_bytes = 10), INPUT_TOO_LARGE);
        assert_eq!(small(|l| l.max_lines = 5), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_line_chars = 12), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_items = 1), LIMIT_EXCEEDED);
    }

    #[test]
    fn a_text_cut_at_every_byte_is_read_or_refused_with_a_code() {
        let bytes = SAMPLE.as_bytes();
        for cut in 0..bytes.len() {
            match parse_components(&bytes[..cut], None, &OdbTextLimits::default()) {
                Ok(c) => assert!(c.components.len() <= 2),
                Err(e) => assert!(
                    [ODB_UNSUPPORTED, INPUT_TOO_LARGE, LIMIT_EXCEEDED].contains(&e.code),
                    "{e}"
                ),
            }
        }
    }
}
