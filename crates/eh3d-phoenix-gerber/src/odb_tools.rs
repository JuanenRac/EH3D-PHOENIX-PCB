// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_tools.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader of the table of tools of a drill layer of an ODB++ job
//! (`steps/<step>/layers/<layer>/tools`).
//!
//! The file is a list of `KEY=VALUE` lines and of blocks `TOOLS { ... }`, one for each tool, with
//! the number `NUM`, the type `TYPE` (`VIA`, `PLATED` or `NON_PLATED`), the sizes `FINISH_SIZE`
//! and `DRILL_SIZE` and the tolerances `MIN_TOL` and `MAX_TOL`, in mils when the units are inch and
//! in microns when they are millimetres. A line outside a block that is not `UNITS` is skipped
//! (the thickness and the parameters of the user), and so is a key of a tool that is not named
//! here. The reader refuses with `PHOENIX-GBR-020` and the line a block other than `TOOLS`, a block
//! inside a block, a line that is not `KEY=VALUE`, a tool with no number or with a number given
//! twice, a number or a size that is not one, and sizes with no units declared or given by the
//! caller.

use crate::codes::{GbrError, INPUT_TOO_LARGE, LIMIT_EXCEEDED, ODB_UNSUPPORTED};
use crate::odb_features::OdbUnits;
use crate::odb_text::decode_text;
use crate::units::decimal_to_nm;

/// The limits of the reader of the tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OdbToolLimits {
    /// The most bytes of the file.
    pub max_bytes: usize,
    /// The most lines of the file.
    pub max_lines: usize,
    /// The most characters of a line.
    pub max_line_chars: usize,
    /// The most tools.
    pub max_tools: usize,
}

impl Default for OdbToolLimits {
    fn default() -> OdbToolLimits {
        OdbToolLimits {
            max_bytes: 1 << 20,
            max_lines: 100_000,
            max_line_chars: 1024,
            max_tools: 4096,
        }
    }
}

/// What a tool drills.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OdbToolKind {
    /// A via.
    Via,
    /// A plated hole.
    Plated,
    /// A hole that is not plated.
    NonPlated,
    /// Any other word, kept in upper case.
    Other(String),
}

/// A tool of the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbTool {
    /// The number the drill layer uses.
    pub number: u32,
    /// What it drills, when the file says.
    pub kind: Option<OdbToolKind>,
    /// The size of the hole once finished, in nanometres.
    pub finish_size: Option<i64>,
    /// The size of the drill, in nanometres.
    pub drill_size: Option<i64>,
    /// The tolerance below the size, in nanometres.
    pub min_tol: Option<i64>,
    /// The tolerance above the size, in nanometres.
    pub max_tol: Option<i64>,
}

/// The table of tools of a drill layer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OdbTools {
    /// The units the file declared, or the ones the caller gave.
    pub units: Option<OdbUnits>,
    /// The tools, in the order of the file.
    pub tools: Vec<OdbTool>,
}

impl OdbTools {
    /// The tool with a number.
    pub fn tool(&self, number: u32) -> Option<&OdbTool> {
        self.tools.iter().find(|t| t.number == number)
    }
}

fn refuse(line: usize, what: impl Into<String>) -> GbrError {
    GbrError::at(ODB_UNSUPPORTED, line, what)
}

fn limit(line: usize, what: impl Into<String>) -> GbrError {
    GbrError::at(LIMIT_EXCEEDED, line, what)
}

/// The fields of a block of tool being read, as written.
#[derive(Default)]
struct Pending {
    line: usize,
    number: Option<u32>,
    kind: Option<String>,
    finish: Option<(usize, String)>,
    drill: Option<(usize, String)>,
    min_tol: Option<(usize, String)>,
    max_tol: Option<(usize, String)>,
}

/// A size in mils or microns as nanometres; `None` for an empty value.
fn size(field: &Option<(usize, String)>, units: Option<OdbUnits>) -> Result<Option<i64>, GbrError> {
    let Some((line, value)) = field else {
        return Ok(None);
    };
    if value.is_empty() {
        return Ok(None);
    }
    let Some(units) = units else {
        return Err(refuse(*line, "the units are not declared"));
    };
    decimal_to_nm(value, units.size_nm())
        .map(Some)
        .ok_or_else(|| refuse(*line, format!("{value} is not a size")))
}

/// Reads the table of tools of a drill layer. `default_units` are the units to use when the file
/// declares none (the ones of the job).
pub fn parse_tools(
    bytes: &[u8],
    default_units: Option<OdbUnits>,
    limits: &OdbToolLimits,
) -> Result<OdbTools, GbrError> {
    if bytes.len() > limits.max_bytes {
        return Err(GbrError::new(
            INPUT_TOO_LARGE,
            format!("the tools have more than {} bytes", limits.max_bytes),
        ));
    }
    let text = decode_text(bytes)?;
    let mut declared: Option<OdbUnits> = None;
    let mut open: Option<Pending> = None;
    let mut blocks: Vec<Pending> = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let no = index + 1;
        if no > limits.max_lines {
            return Err(limit(no, format!("more than {} lines", limits.max_lines)));
        }
        if raw.chars().count() > limits.max_line_chars {
            return Err(limit(
                no,
                format!("a line of more than {} characters", limits.max_line_chars),
            ));
        }
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(head) = line.strip_suffix('{') {
            if open.is_some() {
                return Err(refuse(no, "a block inside a block"));
            }
            if !head.trim().eq_ignore_ascii_case("TOOLS") {
                return Err(refuse(no, format!("the block {} is not read", head.trim())));
            }
            open = Some(Pending {
                line: no,
                ..Pending::default()
            });
        } else if line == "}" {
            let Some(done) = open.take() else {
                return Err(refuse(no, "a closing brace with no block"));
            };
            if blocks.len() >= limits.max_tools {
                return Err(limit(no, format!("more than {} tools", limits.max_tools)));
            }
            blocks.push(done);
        } else {
            let Some((key, value)) = line.split_once('=') else {
                return Err(refuse(no, "a line that is not KEY=VALUE"));
            };
            let (key, value) = (key.trim().to_ascii_uppercase(), value.trim());
            let Some(pending) = open.as_mut() else {
                if key == "UNITS" {
                    declared = Some(OdbUnits::from_word(value).ok_or_else(|| {
                        refuse(no, format!("the units {value} are not INCH or MM"))
                    })?);
                }
                continue;
            };
            let field = || Some((no, value.to_owned()));
            match key.as_str() {
                "NUM" => {
                    pending.number = Some(
                        value
                            .parse::<u32>()
                            .map_err(|_| refuse(no, format!("{value} is not a tool number")))?,
                    );
                }
                "TYPE" => pending.kind = Some(value.to_ascii_uppercase()),
                "FINISH_SIZE" => pending.finish = field(),
                "DRILL_SIZE" => pending.drill = field(),
                "MIN_TOL" => pending.min_tol = field(),
                "MAX_TOL" => pending.max_tol = field(),
                _ => {}
            }
        }
    }
    if let Some(unclosed) = open {
        return Err(refuse(
            unclosed.line,
            "the block TOOLS is not closed before the end of the file",
        ));
    }
    let units = declared.or(default_units);
    let mut tools: Vec<OdbTool> = Vec::with_capacity(blocks.len());
    for block in blocks {
        let number = block
            .number
            .ok_or_else(|| refuse(block.line, "a tool has no NUM"))?;
        if tools.iter().any(|t| t.number == number) {
            return Err(refuse(
                block.line,
                format!("the tool {number} is given twice"),
            ));
        }
        let kind = block
            .kind
            .filter(|k| !k.is_empty())
            .map(|k| match k.as_str() {
                "VIA" => OdbToolKind::Via,
                "PLATED" => OdbToolKind::Plated,
                "NON_PLATED" => OdbToolKind::NonPlated,
                _ => OdbToolKind::Other(k),
            });
        tools.push(OdbTool {
            number,
            kind,
            finish_size: size(&block.finish, units)?,
            drill_size: size(&block.drill, units)?,
            min_tol: size(&block.min_tol, units)?,
            max_tol: size(&block.max_tol, units)?,
        });
    }
    Ok(OdbTools { units, tools })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "UNITS=INCH\nTHICKNESS=0\nUSER_PARAMS=\n\nTOOLS {\n  NUM=1\n  TYPE=VIA\n  TYPE2=STANDARD\n  MIN_TOL=0\n  MAX_TOL=2.5\n  BIT=\n  FINISH_SIZE=8\n  DRILL_SIZE=10\n}\nTOOLS {\n  NUM=2\n  TYPE=non_plated\n  FINISH_SIZE=31.5\n  DRILL_SIZE=\n}\nTOOLS {\n  NUM=3\n  TYPE=BURIED\n}\n";

    fn parse(text: &str) -> Result<OdbTools, GbrError> {
        parse_tools(text.as_bytes(), None, &OdbToolLimits::default())
    }

    fn refused(text: &str) -> GbrError {
        let e = parse(text).unwrap_err();
        assert_eq!(e.code, ODB_UNSUPPORTED, "{text}: {e}");
        e
    }

    #[test]
    fn the_tools_are_read_with_their_sizes_in_nanometres() {
        let t = parse(SAMPLE).unwrap();
        assert_eq!(t.units, Some(OdbUnits::Inch));
        assert_eq!(t.tools.len(), 3);
        let one = t.tool(1).unwrap();
        assert_eq!(one.kind, Some(OdbToolKind::Via));
        assert_eq!(one.finish_size, Some(203_200));
        assert_eq!(one.drill_size, Some(254_000));
        assert_eq!(one.min_tol, Some(0));
        assert_eq!(one.max_tol, Some(63_500));
        let two = t.tool(2).unwrap();
        assert_eq!(two.kind, Some(OdbToolKind::NonPlated));
        assert_eq!(two.finish_size, Some(800_100));
        assert_eq!(two.drill_size, None);
        assert_eq!(
            t.tool(3).unwrap().kind,
            Some(OdbToolKind::Other("BURIED".to_owned()))
        );
        assert!(t.tool(9).is_none());
    }

    #[test]
    fn the_sizes_are_in_microns_for_a_metric_job_and_the_units_may_come_from_the_caller() {
        let text = "TOOLS {\n NUM=4\n FINISH_SIZE=300\n}\n";
        assert!(refused(text).detail.contains("units"));
        let t = parse_tools(
            text.as_bytes(),
            Some(OdbUnits::Mm),
            &OdbToolLimits::default(),
        )
        .unwrap();
        assert_eq!(t.tool(4).unwrap().finish_size, Some(300_000));
        let t = parse(&format!("UNITS=MM\n{text}")).unwrap();
        assert_eq!(t.tool(4).unwrap().finish_size, Some(300_000));
        // A table with no size needs no units.
        assert!(parse("TOOLS {\n NUM=1\n}\n").is_ok());
        assert!(parse("").unwrap().tools.is_empty());
    }

    #[test]
    fn what_the_reader_does_not_know_is_refused_with_its_line() {
        for (text, line, word) in [
            ("UNITS=SOME\n", 1, "SOME"),
            ("ARRAY {\n}\n", 1, "ARRAY"),
            ("TOOLS {\nTOOLS {\n", 2, "inside"),
            ("}\n", 1, "closing"),
            ("TOOLS {\n NUM 1\n}\n", 2, "KEY=VALUE"),
            ("TOOLS {\n NUM=x\n}\n", 2, "tool number"),
            ("UNITS=MM\nTOOLS {\n NUM=1\n DRILL_SIZE=big\n}\n", 4, "size"),
            ("TOOLS {\n NUM=1\n", 1, "not closed"),
            ("TOOLS {\n TYPE=VIA\n}\n", 1, "NUM"),
            ("TOOLS {\n NUM=1\n}\nTOOLS {\n NUM=1\n}\n", 4, "twice"),
            ("just words\n", 1, "KEY=VALUE"),
        ] {
            let e = refused(text);
            assert_eq!(e.line, line, "{text}: {e}");
            assert!(e.detail.contains(word), "{text}: {e}");
        }
    }

    #[test]
    fn files_that_are_not_text_and_the_limits_are_refused() {
        let limits = OdbToolLimits::default();
        for bytes in [
            &b"\x1f\x8b\x08"[..],
            &b"\xff\xfeT\x00"[..],
            &b"NUM=\xe9\n"[..],
        ] {
            assert_eq!(
                parse_tools(bytes, None, &limits).unwrap_err().code,
                ODB_UNSUPPORTED
            );
        }
        let small = |f: fn(&mut OdbToolLimits)| {
            let mut l = OdbToolLimits::default();
            f(&mut l);
            parse_tools(SAMPLE.as_bytes(), None, &l).unwrap_err().code
        };
        assert_eq!(small(|l| l.max_bytes = 10), INPUT_TOO_LARGE);
        assert_eq!(small(|l| l.max_lines = 5), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_line_chars = 8), LIMIT_EXCEEDED);
        assert_eq!(small(|l| l.max_tools = 2), LIMIT_EXCEEDED);
    }

    #[test]
    fn a_text_cut_at_every_byte_is_read_or_refused_with_a_code() {
        let bytes = SAMPLE.as_bytes();
        for cut in 0..bytes.len() {
            match parse_tools(&bytes[..cut], None, &OdbToolLimits::default()) {
                Ok(t) => assert!(t.tools.len() <= 3),
                Err(e) => assert!(
                    [ODB_UNSUPPORTED, INPUT_TOO_LARGE, LIMIT_EXCEEDED].contains(&e.code),
                    "{e}"
                ),
            }
        }
    }
}
