// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_eda.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader of the EDA data of a step of an ODB++ job (`steps/<step>/eda/data`): the layers,
//! the nets and the packages with their pins.
//!
//! The file has a header (`HDR <program>`, `UNITS=INCH` or `UNITS=MM`, `LYR <names>`), the nets
//! `NET <name>` each followed by its subnets `SNT ...` and the features `FID ...` that belong to
//! them, and the packages `PKG <name> <pitch> <xmin> <ymin> <xmax> <ymax>` each followed by its
//! outline (`CT ... CE`, `RC`, `CR`, `SQ`) and its pins `PIN <name> <T|B|S> <x> <y> <hole>
//! <electrical> <mount>`. The coordinates are read as integer nanometres. The subnets and the
//! features of a net are counted and not kept, as are the shapes of the outline of a package: the
//! geometry of the board is in the features of its layers.
//!
//! A record that is not named here is skipped and counted by name in `skipped`. The reader refuses
//! with `PHOENIX-GBR-020` and the line a `SNT` before the first `NET`, a `PIN` before the first
//! `PKG`, a record with too few fields, a number that is not one, a kind of pin that is not
//! `T`, `B` or `S`, and units that are not declared and not given by the caller.

use std::collections::BTreeMap;

use crate::codes::{GbrError, LIMIT_EXCEEDED};
use crate::odb_features::{coord, need, point, refuse, OdbPoint, OdbUnits};
use crate::odb_text::{check_line, guard, OdbTextLimits};

/// How a pin of a package is mounted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OdbPinKind {
    /// A through-hole pin (`T`).
    Through,
    /// A blind pin (`B`).
    Blind,
    /// A surface-mount pin (`S`).
    Surface,
}

/// A pin of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbEdaPin {
    /// The name (the number of the pin).
    pub name: String,
    /// How it is mounted.
    pub kind: OdbPinKind,
    /// The centre, in the frame of the package.
    pub at: OdbPoint,
    /// The size of the finished hole, in nanometres (zero for a surface pin).
    pub hole: i64,
}

/// A package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbEdaPackage {
    /// The name.
    pub name: String,
    /// The pitch, in nanometres.
    pub pitch: i64,
    /// The lower left corner of the box of the package.
    pub min: OdbPoint,
    /// The upper right corner of the box of the package.
    pub max: OdbPoint,
    /// The pins, in the order of the file.
    pub pins: Vec<OdbEdaPin>,
    /// How many shapes the outline of the package has (not kept).
    pub shapes: usize,
}

/// A net.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbEdaNet {
    /// The name.
    pub name: String,
    /// How many subnets it has.
    pub subnets: usize,
    /// How many features point to it.
    pub features: usize,
}

/// The EDA data of a step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OdbEda {
    /// The units the file declared, or the ones the caller gave.
    pub units: Option<OdbUnits>,
    /// The program that wrote the file, as written after `HDR`.
    pub header: Option<String>,
    /// The names of the layers, in the order of the file.
    pub layers: Vec<String>,
    /// The nets; the position is the number the features and the components use.
    pub nets: Vec<OdbEdaNet>,
    /// The packages; the position is the number the components use.
    pub packages: Vec<OdbEdaPackage>,
    /// The records that were skipped, by name and with how many there were.
    pub skipped: Vec<(String, usize)>,
}

/// The text of a record after its first word and before the attributes (`;`).
fn name_of(line: &str) -> &str {
    let rest = line.split_once(char::is_whitespace).map_or("", |(_, r)| r);
    rest.split_once(';')
        .map_or(rest, |(before, _)| before)
        .trim()
}

/// Reads the EDA data of a step. `default_units` are the units to use when the file declares none.
pub fn parse_eda(
    bytes: &[u8],
    default_units: Option<OdbUnits>,
    limits: &OdbTextLimits,
) -> Result<OdbEda, GbrError> {
    let text = guard(bytes, limits)?;
    let mut declared: Option<OdbUnits> = None;
    let mut eda = OdbEda::default();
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
        if line.starts_with('@') || line.starts_with('&') || line.starts_with('$') {
            continue;
        }
        let body = line.split_once(';').map_or(line, |(before, _)| before);
        let tokens: Vec<&str> = body.split_whitespace().collect();
        let Some(&first) = tokens.first() else {
            continue;
        };
        let word = first.to_ascii_uppercase();
        let units = declared.or(default_units);
        let need_units = || units.ok_or_else(|| refuse(no, "the units are not declared"));
        match word.as_str() {
            "HDR" => {
                eda.header = Some(body.trim_start()[3..].trim().to_owned());
            }
            "U" => {
                need(&tokens, 2, no)?;
                declared = Some(OdbUnits::from_word(tokens[1]).ok_or_else(|| {
                    refuse(no, format!("the units {} are not INCH or MM", tokens[1]))
                })?);
            }
            "LYR" => {
                eda.layers = tokens[1..].iter().map(|t| (*t).to_owned()).collect();
            }
            "NET" => {
                if eda.nets.len() >= limits.max_items {
                    return Err(GbrError::at(
                        LIMIT_EXCEEDED,
                        no,
                        format!("more than {} nets", limits.max_items),
                    ));
                }
                eda.nets.push(OdbEdaNet {
                    name: name_of(line).to_owned(),
                    subnets: 0,
                    features: 0,
                });
            }
            "SNT" => {
                let Some(net) = eda.nets.last_mut() else {
                    return Err(refuse(no, "SNT before the first NET"));
                };
                net.subnets += 1;
            }
            "FID" => match eda.nets.last_mut() {
                Some(net) => net.features += 1,
                None => *skipped.entry(word.clone()).or_insert(0) += 1,
            },
            "PKG" => {
                need(&tokens, 7, no)?;
                let u = need_units()?;
                if eda.packages.len() >= limits.max_items {
                    return Err(GbrError::at(
                        LIMIT_EXCEEDED,
                        no,
                        format!("more than {} packages", limits.max_items),
                    ));
                }
                eda.packages.push(OdbEdaPackage {
                    name: tokens[1].to_owned(),
                    pitch: coord(u, tokens[2], no)?,
                    min: point(u, tokens[3], tokens[4], no)?,
                    max: point(u, tokens[5], tokens[6], no)?,
                    pins: Vec::new(),
                    shapes: 0,
                });
            }
            "PIN" => {
                need(&tokens, 6, no)?;
                let u = need_units()?;
                let Some(package) = eda.packages.last_mut() else {
                    return Err(refuse(no, "PIN before the first PKG"));
                };
                if package.pins.len() >= limits.max_items {
                    return Err(GbrError::at(
                        LIMIT_EXCEEDED,
                        no,
                        format!("more than {} pins in a package", limits.max_items),
                    ));
                }
                let kind = match tokens[2].to_ascii_uppercase().as_str() {
                    "T" => OdbPinKind::Through,
                    "B" => OdbPinKind::Blind,
                    "S" => OdbPinKind::Surface,
                    other => {
                        return Err(refuse(
                            no,
                            format!("the kind of pin {other} is not T, B or S"),
                        ))
                    }
                };
                package.pins.push(OdbEdaPin {
                    name: tokens[1].to_owned(),
                    kind,
                    at: point(u, tokens[3], tokens[4], no)?,
                    hole: coord(u, tokens[5], no)?,
                });
            }
            "CT" | "RC" | "CR" | "SQ" => match eda.packages.last_mut() {
                Some(package) => package.shapes += 1,
                None => *skipped.entry(word.clone()).or_insert(0) += 1,
            },
            // The parts of a contour and of a figure are not counted on their own.
            "CE" | "OB" | "OS" | "OC" | "OE" | "FGR" | "PRP" => {}
            _ => *skipped.entry(word.clone()).or_insert(0) += 1,
        }
    }
    eda.units = declared.or(default_units);
    eda.skipped = skipped.into_iter().collect();
    Ok(eda)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::{INPUT_TOO_LARGE, ODB_UNSUPPORTED};

    const SAMPLE: &str = "# stamp\nHDR KiCad EDA 9.99\nUNITS=MM\nLYR b.cu f.cu f.mask\n\n#\n#Feature attribute names\n#\n#NET 0\nNET $NONE$ \nSNT TOP T 0 0\nFID C 4 3\nFID C 5 1\nSNT VIA\nFID C 0 0\n#NET 1\nNET A;;ID=9\nSNT TRC\nFID C 0 8\nSNT PLN S E 0\nFID L 1 1\nQQQ 1\n# PKG 0\nPKG R_0603 1.65 -1.50 -2.28 1.50 2.28;\nCT\nOB -1.47 0.72 I\nOS -1.47 0.72\nOE\nCE\nPIN 1 S -0.82 0.0 0 E S\nPIN 2 T 0.82 0.0 0.5 E S ID=4\nRC -1 -1 2 2\nCR 0 0 1\nSQ 0 0 1\nPRP string '1'\nPKG Empty 0 0 0 0 0\n";

    fn parse(text: &str) -> Result<OdbEda, GbrError> {
        parse_eda(text.as_bytes(), None, &OdbTextLimits::default())
    }

    fn refused(text: &str) -> GbrError {
        let e = parse(text).unwrap_err();
        assert_eq!(e.code, ODB_UNSUPPORTED, "{text}: {e}");
        e
    }

    #[test]
    fn the_layers_the_nets_and_the_packages_are_read() {
        let eda = parse(SAMPLE).unwrap();
        assert_eq!(eda.units, Some(OdbUnits::Mm));
        assert_eq!(eda.header.as_deref(), Some("KiCad EDA 9.99"));
        assert_eq!(eda.layers, vec!["b.cu", "f.cu", "f.mask"]);
        assert_eq!(eda.nets.len(), 2);
        assert_eq!(
            eda.nets[0],
            OdbEdaNet {
                name: "$NONE$".to_owned(),
                subnets: 2,
                features: 3
            }
        );
        assert_eq!(eda.nets[1].name, "A");
        assert_eq!((eda.nets[1].subnets, eda.nets[1].features), (2, 2));
        assert_eq!(eda.packages.len(), 2);
        let r = &eda.packages[0];
        assert_eq!(r.name, "R_0603");
        assert_eq!(r.pitch, 1_650_000);
        assert_eq!(
            (r.min.x, r.min.y, r.max.x, r.max.y),
            (-1_500_000, -2_280_000, 1_500_000, 2_280_000)
        );
        assert_eq!(r.shapes, 4);
        assert_eq!(r.pins.len(), 2);
        assert_eq!(r.pins[0].kind, OdbPinKind::Surface);
        assert_eq!(r.pins[1].kind, OdbPinKind::Through);
        assert_eq!(r.pins[1].hole, 500_000);
        assert_eq!(r.pins[1].at.x, 820_000);
        assert!(eda.packages[1].pins.is_empty());
        assert_eq!(eda.skipped, vec![("QQQ".to_owned(), 1)]);
    }

    #[test]
    fn the_units_come_from_the_caller_when_the_file_declares_none() {
        let text = "PKG P 1 0 0 1 1\n";
        assert!(refused(text).detail.contains("units"));
        let eda = parse_eda(
            text.as_bytes(),
            Some(OdbUnits::Inch),
            &OdbTextLimits::default(),
        )
        .unwrap();
        assert_eq!(eda.packages[0].pitch, 25_400_000);
        assert_eq!(parse("").unwrap(), OdbEda::default());
        assert_eq!(parse("U INCH\n").unwrap().units, Some(OdbUnits::Inch));
    }

    #[test]
    fn what_the_reader_does_not_know_is_refused_with_its_line() {
        for (text, line, word) in [
            ("UNITS=SOME\n", 1, "SOME"),
            ("SNT TOP\n", 1, "before the first NET"),
            ("UNITS=MM\nPIN 1 S 0 0 0\n", 2, "before the first PKG"),
            ("UNITS=MM\nPKG P 1 0 0 1\n", 2, "fields"),
            ("UNITS=MM\nPKG P x 0 0 1 1\n", 2, "coordinate"),
            ("UNITS=MM\nPKG P 1 0 0 1 1\nPIN 1 S 0 0\n", 3, "fields"),
            ("UNITS=MM\nPKG P 1 0 0 1 1\nPIN 1 Q 0 0 0\n", 3, "T, B or S"),
            (
                "UNITS=MM\nPKG P 1 0 0 1 1\nPIN 1 S a 0 0\n",
                3,
                "coordinate",
            ),
            ("U\n", 1, "fields"),
            ("U FURLONG\n", 1, "FURLONG"),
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
            &b"\xff\xfeN\x00"[..],
            &b"NET \xe9\n"[..],
        ] {
            let e = parse_eda(bytes, None, &OdbTextLimits::default()).unwrap_err();
            assert_eq!(e.code, ODB_UNSUPPORTED);
        }
        let small = |f: fn(&mut OdbTextLimits)| {
            let mut l = OdbTextLimits::default();
            f(&mut l);
            parse_eda(SAMPLE.as_bytes(), None, &l).unwrap_err().code
        };
        assert_eq!(small(|l| l.max_bytes = 10), INPUT_TOO_LARGE);
        assert_eq!(small(|l| l.max_lines = 5), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_line_chars = 15), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_items = 1), LIMIT_EXCEEDED);
    }

    #[test]
    fn a_text_cut_at_every_byte_is_read_or_refused_with_a_code() {
        let bytes = SAMPLE.as_bytes();
        for cut in 0..bytes.len() {
            match parse_eda(&bytes[..cut], None, &OdbTextLimits::default()) {
                Ok(eda) => assert!(eda.nets.len() <= 2 && eda.packages.len() <= 2),
                Err(e) => assert!(
                    [ODB_UNSUPPORTED, INPUT_TOO_LARGE, LIMIT_EXCEEDED].contains(&e.code),
                    "{e}"
                ),
            }
        }
    }
}
