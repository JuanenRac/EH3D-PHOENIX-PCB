// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/dru.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The custom design rules of KiCad 6 to 9 (`.kicad_dru`), read from their public description.
//!
//! The file is a version line and a list of rules:
//!
//! ```text
//! (version 1)
//! (rule "name"
//!   (constraint clearance (min 0.2mm))
//!   (condition "A.NetClass == 'Power'")
//!   (layer outer))
//! ```
//!
//! What is read is the name of each rule, its constraints with the lengths they give (`min`, `opt`
//! and `max`, in nanometres), its condition and its layer and severity as text. The condition is
//! kept as text: what a condition means is decided by the caller, which translates the few it
//! understands and says that it left out the others. Nothing is run.

use crate::error::KicadError;
use crate::settings::KicadSettings;
use crate::sexpr::{parse, Node};

/// One constraint of a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DruConstraint {
    /// The kind (`clearance`, `track_width`, `hole_size`, `length`, `disallow`, ...).
    pub kind: String,
    /// The least value, when the constraint gives one that is a length.
    pub min_nm: Option<i64>,
    /// The preferred value, when it is a length.
    pub opt_nm: Option<i64>,
    /// The greatest value, when it is a length.
    pub max_nm: Option<i64>,
    /// Whether the constraint gives a value that is not a length (a count, an angle, a word).
    pub other_value: bool,
}

/// One rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DruRule {
    /// The name of the rule.
    pub name: String,
    /// The line of the rule in the file.
    pub line: u32,
    /// The constraints, in order.
    pub constraints: Vec<DruConstraint>,
    /// The text of the condition, when there is one.
    pub condition: Option<String>,
    /// The text of the layer, when there is one.
    pub layer: Option<String>,
    /// The text of the severity, when there is one.
    pub severity: Option<String>,
}

/// A rule file read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadDru {
    /// The version the file declares.
    pub version: Option<i64>,
    /// The rules, in order.
    pub rules: Vec<DruRule>,
    /// What was found in the file that this reader does not read, one line each.
    pub ignored: Vec<String>,
}

/// A length such as `0.2mm`, `8mil`, `0.008in` or `150um`, as integer nanometres. A number without
/// a unit is not a length here: the file says which unit it means only by writing it.
pub fn length_nm(text: &str) -> Option<i64> {
    const UNITS: [(&str, f64); 4] = [
        ("mil", 25_400.0),
        ("mm", 1_000_000.0),
        ("um", 1_000.0),
        ("in", 25_400_000.0),
    ];
    let text = text.trim();
    let (number, factor) = UNITS
        .iter()
        .find_map(|(suffix, factor)| text.strip_suffix(suffix).map(|n| (n, *factor)))?;
    let value: f64 = number.trim().parse().ok()?;
    let nm = value * factor;
    // inside the range of the model (plus or minus 2^30 nanometres)
    (nm.is_finite() && nm.abs() < 1_073_741_000.0).then_some(nm.round() as i64)
}

fn constraint_of(node: &Node) -> Option<DruConstraint> {
    let kind = node.arg_text(0)?.to_owned();
    let mut found = DruConstraint {
        kind,
        min_nm: None,
        opt_nm: None,
        max_nm: None,
        other_value: false,
    };
    for part in node.args().iter().skip(1) {
        let (Some(head), Some(value)) = (part.head(), part.arg_text(0)) else {
            found.other_value = true;
            continue;
        };
        let slot = match head {
            "min" => &mut found.min_nm,
            "opt" => &mut found.opt_nm,
            "max" => &mut found.max_nm,
            _ => {
                found.other_value = true;
                continue;
            }
        };
        match length_nm(value) {
            Some(nm) => *slot = Some(nm),
            None => found.other_value = true,
        }
    }
    Some(found)
}

fn rule_of(node: &Node) -> Option<DruRule> {
    let name = node.arg_text(0)?.to_owned();
    let text_of = |head: &str| {
        node.child(head)
            .and_then(|c| c.arg_text(0))
            .map(str::to_owned)
    };
    Some(DruRule {
        name,
        line: node.line,
        constraints: node
            .children("constraint")
            .filter_map(constraint_of)
            .collect(),
        condition: text_of("condition"),
        layer: text_of("layer"),
        severity: text_of("severity"),
    })
}

/// The text with every comment line emptied, so that the line numbers stay: a line whose first
/// character that is not a blank is `#`, outside a quoted text.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut quoted = false;
    for line in text.split_inclusive('\n') {
        if !quoted && line.trim_start().starts_with('#') {
            if line.ends_with('\n') {
                out.push('\n');
            }
            continue;
        }
        let mut escaped = false;
        for c in line.chars() {
            if escaped {
                escaped = false;
            } else if c == '\\' && quoted {
                escaped = true;
            } else if c == '"' {
                quoted = !quoted;
            }
        }
        out.push_str(line);
    }
    out
}

/// Reads the text of a `.kicad_dru` file. A text that is not made of well-formed lists is refused
/// with the error of the reader of lists; a rule that has no name is left out and listed in
/// [`ReadDru::ignored`].
pub fn read_dru(text: &str, settings: &KicadSettings) -> Result<ReadDru, KicadError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // the file holds several lists one after the other; the reader takes one, so they are wrapped
    let wrapped = format!("(rules {}\n)", without_comments(text));
    let root = parse(&wrapped, settings)?;
    let mut read = ReadDru {
        version: None,
        rules: Vec::new(),
        ignored: Vec::new(),
    };
    for node in root.args() {
        match node.head() {
            Some("version") => {
                read.version = node.arg_text(0).and_then(|v| v.parse::<i64>().ok());
            }
            Some("rule") => {
                if read.rules.len() >= settings.max_items {
                    read.ignored
                        .push(format!("line {}: more rules than the limit", node.line));
                    continue;
                }
                match rule_of(node) {
                    Some(rule) => read.rules.push(rule),
                    None => read
                        .ignored
                        .push(format!("line {}: a rule without a name", node.line)),
                }
            }
            Some(other) => read
                .ignored
                .push(format!("line {}: `{other}` is not read", node.line)),
            None => read
                .ignored
                .push(format!("line {}: an item that is not a list", node.line)),
        }
    }
    Ok(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "(version 1)
(rule \"Power width\"
  (constraint track_width (min 0.5mm) (opt 0.6mm))
  (condition \"A.NetClass == 'Power'\")
  (layer outer))
(rule \"General gap\"
  (constraint clearance (min 8mil)))
(rule \"Holes\"
  (constraint hole_size (min 0.3mm) (max 6.3mm))
  (severity warning))
(rule \"Skew\"
  (constraint skew (max 100ps)))
";

    fn read(text: &str) -> Result<ReadDru, KicadError> {
        read_dru(text, &KicadSettings::default())
    }

    #[test]
    fn the_rules_are_read_with_their_lengths_in_nanometres() {
        let dru = read(SAMPLE).unwrap();
        assert_eq!(dru.version, Some(1));
        assert_eq!(dru.rules.len(), 4);
        assert!(dru.ignored.is_empty(), "{:?}", dru.ignored);
        let power = &dru.rules[0];
        assert_eq!(power.name, "Power width");
        assert_eq!(power.constraints[0].kind, "track_width");
        assert_eq!(power.constraints[0].min_nm, Some(500_000));
        assert_eq!(power.constraints[0].opt_nm, Some(600_000));
        assert_eq!(power.condition.as_deref(), Some("A.NetClass == 'Power'"));
        assert_eq!(power.layer.as_deref(), Some("outer"));
        assert_eq!(dru.rules[1].constraints[0].min_nm, Some(203_200));
        assert_eq!(dru.rules[1].condition, None);
        assert_eq!(dru.rules[2].severity.as_deref(), Some("warning"));
        assert_eq!(dru.rules[2].constraints[0].max_nm, Some(6_300_000));
        // a value that is not a length is told, not guessed
        assert!(dru.rules[3].constraints[0].other_value);
        assert_eq!(dru.rules[3].constraints[0].max_nm, None);
    }

    #[test]
    fn the_units_are_read_and_a_number_without_a_unit_is_not_a_length() {
        assert_eq!(length_nm("0.2mm"), Some(200_000));
        assert_eq!(length_nm("8mil"), Some(203_200));
        assert_eq!(length_nm("0.008in"), Some(203_200));
        assert_eq!(length_nm("150um"), Some(150_000));
        assert_eq!(length_nm(" 1 mm "), Some(1_000_000));
        for bad in ["0.2", "mm", "abc", "1e400mm", "NaNmm", "99999999mm", ""] {
            assert_eq!(length_nm(bad), None, "{bad}");
        }
    }

    #[test]
    fn damaged_text_and_unknown_items_are_told() {
        assert!(read("(rule \"a\" (constraint clearance (min 0.2mm))").is_err());
        assert!(read("(rule \"a\"").is_err());
        let dru = read("(version 1)\n(rule (constraint clearance))\n(unknown 1)\nword\n").unwrap();
        assert!(dru.rules.is_empty());
        assert_eq!(dru.ignored.len(), 3, "{:?}", dru.ignored);
        assert_eq!(read("").unwrap().rules.len(), 0);
        let tight = KicadSettings {
            max_items: 1,
            ..KicadSettings::default()
        };
        let two = "(rule \"a\" (constraint clearance (min 1mm)))(rule \"b\" (constraint clearance (min 1mm)))";
        let dru = read_dru(two, &tight).unwrap();
        assert_eq!(dru.rules.len(), 1);
        assert_eq!(dru.ignored.len(), 1);
    }

    #[test]
    fn a_line_that_begins_with_a_hash_is_a_comment() {
        let read = read(
            "(version 1)\n# (rule \"off\" (constraint clearance (min 1mm)))\n  # a \" lone ( quote\n(rule \"on\"\n  (constraint clearance (min 8mil)))\n",
        )
        .unwrap();
        let names: Vec<&str> = read.rules.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["on"]);
        assert_eq!(read.rules[0].line, 4);
    }
}
