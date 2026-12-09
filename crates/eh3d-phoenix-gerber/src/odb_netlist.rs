// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_netlist.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader of the netlist of a step of an ODB++ job (`steps/<step>/netlists/cadnet/netlist`).
//!
//! The file has a header (`UNITS=INCH` or `UNITS=MM`, the line `H optimize ...`), the table of the
//! nets `$<n> <name>` and then the netlist points, one on each line:
//! `<net> <radius> <x> <y> <T|B|D> ...` (the fields after the side, which say the width and the
//! height of a rectangular point, the kind of the point and whether it is exposed, are not read).
//! The radius and the coordinates are read as integer nanometres.
//!
//! The reader refuses with `PHOENIX-GBR-020` and the line a record that is neither a header line,
//! a net nor a point, a point with too few fields or with a number that is not one or with a side
//! that is not `T`, `B` or `D`, a net that is given twice or has no name, and units that are not
//! declared and not given by the caller; a file over the limits is `PHOENIX-GBR-002` or
//! `PHOENIX-GBR-003`.

use std::collections::BTreeSet;

use crate::codes::{GbrError, LIMIT_EXCEEDED};
use crate::odb_features::{coord, need, point, refuse, whole, OdbPoint, OdbUnits};
use crate::odb_text::{check_line, guard, OdbTextLimits};

/// The side of the board where a point of the netlist is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OdbNetSide {
    /// The top side (`T`).
    Top,
    /// The bottom side (`B`).
    Bottom,
    /// Both sides (`D`, a point that goes through the board).
    Both,
}

/// A point of the netlist: a place of the board where a net is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OdbNetPoint {
    /// The number of the net.
    pub net: u32,
    /// The radius of the point, in nanometres (zero for a rectangular point).
    pub radius: i64,
    /// The place.
    pub at: OdbPoint,
    /// The side.
    pub side: OdbNetSide,
}

/// The netlist of a step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OdbNetlist {
    /// The units the file declared, or the ones the caller gave.
    pub units: Option<OdbUnits>,
    /// The nets, with their numbers, in the order of the file.
    pub nets: Vec<(u32, String)>,
    /// The points, in the order of the file.
    pub points: Vec<OdbNetPoint>,
}

impl OdbNetlist {
    /// The name of a net.
    pub fn net_name(&self, number: u32) -> Option<&str> {
        self.nets
            .iter()
            .find(|(n, _)| *n == number)
            .map(|(_, name)| name.as_str())
    }
}

/// Reads the netlist of a step. `default_units` are the units to use when the file declares none.
pub fn parse_netlist(
    bytes: &[u8],
    default_units: Option<OdbUnits>,
    limits: &OdbTextLimits,
) -> Result<OdbNetlist, GbrError> {
    let text = guard(bytes, limits)?;
    let mut declared: Option<OdbUnits> = None;
    let mut nets: Vec<(u32, String)> = Vec::new();
    let mut known: BTreeSet<u32> = BTreeSet::new();
    let mut points: Vec<OdbNetPoint> = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let no = index + 1;
        check_line(limits, no, raw)?;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim().eq_ignore_ascii_case("UNITS") {
                declared = Some(OdbUnits::from_word(value).ok_or_else(|| {
                    refuse(no, format!("the units {} are not INCH or MM", value.trim()))
                })?);
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix('$') {
            let (number, name) = rest
                .split_once(char::is_whitespace)
                .map_or((rest, ""), |(n, v)| (n, v.trim()));
            let number = whole(number, no)?;
            if name.is_empty() {
                return Err(refuse(no, "a net with no name"));
            }
            if !known.insert(number) {
                return Err(refuse(no, format!("the net {number} is given twice")));
            }
            if nets.len() >= limits.max_items {
                return Err(GbrError::at(
                    LIMIT_EXCEEDED,
                    no,
                    format!("more than {} nets", limits.max_items),
                ));
            }
            nets.push((number, name.to_owned()));
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens[0].eq_ignore_ascii_case("H") {
            continue;
        }
        if !tokens[0].bytes().all(|b| b.is_ascii_digit()) {
            return Err(refuse(no, format!("the record {} is not read", tokens[0])));
        }
        need(&tokens, 5, no)?;
        let units = declared
            .or(default_units)
            .ok_or_else(|| refuse(no, "the units are not declared"))?;
        if points.len() >= limits.max_items {
            return Err(GbrError::at(
                LIMIT_EXCEEDED,
                no,
                format!("more than {} points", limits.max_items),
            ));
        }
        points.push(OdbNetPoint {
            net: whole(tokens[0], no)?,
            radius: coord(units, tokens[1], no)?,
            at: point(units, tokens[2], tokens[3], no)?,
            side: match tokens[4].to_ascii_uppercase().as_str() {
                "T" => OdbNetSide::Top,
                "B" => OdbNetSide::Bottom,
                "D" => OdbNetSide::Both,
                other => return Err(refuse(no, format!("the side {other} is not T, B or D"))),
            },
        });
    }
    Ok(OdbNetlist {
        units: declared.or(default_units),
        nets,
        points,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::{INPUT_TOO_LARGE, ODB_UNSUPPORTED};

    const SAMPLE: &str = "UNITS=MM\nH optimize n staggered n\n$0 $NONE$\n$1 Net with spaces\n#\n#Netlist points\n#\n0 0.30 120.0 -102.0 B e c staggered 0 0 0 v\n0 0 124.38 -90.90 T 0.80 0.95 e s\n1 1.14 112.20 -65.35 B e e staggered 0 0 0 ld=5\n1 0.5 3 3 D e e staggered\n";

    fn parse(text: &str) -> Result<OdbNetlist, GbrError> {
        parse_netlist(text.as_bytes(), None, &OdbTextLimits::default())
    }

    fn refused(text: &str) -> GbrError {
        let e = parse(text).unwrap_err();
        assert_eq!(e.code, ODB_UNSUPPORTED, "{text}: {e}");
        e
    }

    #[test]
    fn the_nets_and_the_points_are_read() {
        let n = parse(SAMPLE).unwrap();
        assert_eq!(n.units, Some(OdbUnits::Mm));
        assert_eq!(n.nets.len(), 2);
        assert_eq!(n.net_name(1), Some("Net with spaces"));
        assert_eq!(n.net_name(0), Some("$NONE$"));
        assert_eq!(n.net_name(7), None);
        assert_eq!(n.points.len(), 4);
        assert_eq!(
            n.points[0],
            OdbNetPoint {
                net: 0,
                radius: 300_000,
                at: OdbPoint {
                    x: 120_000_000,
                    y: -102_000_000
                },
                side: OdbNetSide::Bottom
            }
        );
        assert_eq!(n.points[1].side, OdbNetSide::Top);
        assert_eq!(n.points[3].side, OdbNetSide::Both);
        assert_eq!(n.points[1].radius, 0);
        assert_eq!(n.points[2].net, 1);
    }

    #[test]
    fn the_units_come_from_the_caller_when_the_file_declares_none() {
        let text = "$0 A\n0 1 2 3 T\n";
        assert!(refused(text).detail.contains("units"));
        let n = parse_netlist(
            text.as_bytes(),
            Some(OdbUnits::Inch),
            &OdbTextLimits::default(),
        )
        .unwrap();
        assert_eq!(n.points[0].at.x, 50_800_000);
        assert!(parse("").unwrap().points.is_empty());
    }

    #[test]
    fn what_the_reader_does_not_know_is_refused_with_its_line() {
        for (text, line, word) in [
            ("UNITS=SOME\n", 1, "SOME"),
            ("UNITS=MM\nwords 1 2\n", 2, "not read"),
            ("UNITS=MM\n$0\n", 2, "no name"),
            ("UNITS=MM\n$x A\n", 2, "whole"),
            ("UNITS=MM\n$0 A\n$0 B\n", 3, "twice"),
            ("UNITS=MM\n0 1 2 3\n", 2, "fields"),
            ("UNITS=MM\n0 r 2 3 T\n", 2, "coordinate"),
            ("UNITS=MM\n0 1 2 3 X\n", 2, "T, B or D"),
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
            &b"\xff\xfe0\x00"[..],
            &b"$0 \xe9\n"[..],
        ] {
            let e = parse_netlist(bytes, None, &OdbTextLimits::default()).unwrap_err();
            assert_eq!(e.code, ODB_UNSUPPORTED);
        }
        let small = |f: fn(&mut OdbTextLimits)| {
            let mut l = OdbTextLimits::default();
            f(&mut l);
            parse_netlist(SAMPLE.as_bytes(), None, &l).unwrap_err().code
        };
        assert_eq!(small(|l| l.max_bytes = 10), INPUT_TOO_LARGE);
        assert_eq!(small(|l| l.max_lines = 5), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_line_chars = 20), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_items = 1), LIMIT_EXCEEDED);
    }

    #[test]
    fn a_text_cut_at_every_byte_is_read_or_refused_with_a_code() {
        let bytes = SAMPLE.as_bytes();
        for cut in 0..bytes.len() {
            match parse_netlist(&bytes[..cut], None, &OdbTextLimits::default()) {
                Ok(n) => assert!(n.points.len() <= 4),
                Err(e) => assert!(
                    [ODB_UNSUPPORTED, INPUT_TOO_LARGE, LIMIT_EXCEEDED].contains(&e.code),
                    "{e}"
                ),
            }
        }
    }
}
