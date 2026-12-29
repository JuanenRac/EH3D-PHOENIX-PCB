// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/drill_checks.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! What is doubtful in a drill program that was read without trouble: a hole drilled twice at the
//! same centre, holes whose walls cut into one another, and tools that drill nothing. Only the
//! round holes are compared with one another; the slots are not.

use std::collections::BTreeSet;

use crate::codes::{
    Finding, Severity, DRILL_DUPLICATE, DRILL_OVERLAP, DRILL_TOOL_UNUSED, FEATURE_SKIPPED,
};
use crate::model::{DrillFile, P};
use crate::report::mm_text;

/// The most pairs of holes compared, so that a file made to be slow is not.
const MAX_PAIRS: usize = 5_000_000;

/// The most tool numbers named in the finding of the unused tools.
const MAX_NAMED: usize = 10;

fn place(p: P) -> String {
    format!("({}, {})", mm_text(p.x), mm_text(p.y))
}

/// The findings of a drill program, at most one for each kind.
pub fn drill_findings(file: &DrillFile) -> Vec<Finding> {
    let mut out = Vec::new();
    holes(file, MAX_PAIRS, &mut out);
    unused_tools(file, &mut out);
    out
}

fn holes(file: &DrillFile, max_pairs: usize, out: &mut Vec<Finding>) {
    let mut order: Vec<(P, i64)> = file
        .hits
        .iter()
        .map(|h| (h.at, file.diameter(h.tool)))
        .collect();
    order.sort_by_key(|(at, _)| (at.x, at.y));
    let widest = order.iter().map(|(_, d)| *d).max().unwrap_or(0);
    let mut again = vec![false; order.len()];
    let mut first_again: Option<P> = None;
    let mut overlaps = 0usize;
    let mut first_overlap: Option<P> = None;
    let mut pairs = 0usize;
    'holes: for (i, (at, diameter)) in order.iter().enumerate() {
        for (j, (other, size)) in order.iter().enumerate().skip(i + 1) {
            // sorted by x: no later hole can reach this one
            if other.x.saturating_sub(at.x) > widest {
                break;
            }
            pairs += 1;
            if pairs > max_pairs {
                out.push(Finding::new(
                    FEATURE_SKIPPED,
                    Severity::Info,
                    0,
                    "too many holes close together: the rest were not compared",
                ));
                break 'holes;
            }
            if other == at {
                again[j] = true;
                first_again.get_or_insert(*at);
                continue;
            }
            // the walls cut into one another when the centres are closer than the two radii
            let dx = i128::from(other.x) - i128::from(at.x);
            let dy = i128::from(other.y) - i128::from(at.y);
            let reach = i128::from(*diameter) + i128::from(*size);
            if 4 * (dx * dx + dy * dy) < reach * reach {
                overlaps += 1;
                first_overlap.get_or_insert(*at);
            }
        }
    }
    let repeated = again.iter().filter(|a| **a).count();
    if let Some(at) = first_again {
        out.push(Finding::new(
            DRILL_DUPLICATE,
            Severity::Warning,
            0,
            format!(
                "{repeated} holes drilled again at a centre already drilled, the first at {} mm",
                place(at)
            ),
        ));
    }
    if let Some(at) = first_overlap {
        out.push(Finding::new(
            DRILL_OVERLAP,
            Severity::Warning,
            0,
            format!(
                "{overlaps} pairs of holes overlap, the first at {} mm",
                place(at)
            ),
        ));
    }
}

fn unused_tools(file: &DrillFile, out: &mut Vec<Finding>) {
    let used: BTreeSet<u32> = file
        .hits
        .iter()
        .map(|h| h.tool)
        .chain(file.slots.iter().map(|s| s.tool))
        .collect();
    let unused: Vec<u32> = file
        .tools
        .keys()
        .copied()
        .filter(|t| !used.contains(t))
        .collect();
    if unused.is_empty() {
        return;
    }
    let mut names: Vec<String> = unused
        .iter()
        .take(MAX_NAMED)
        .map(|t| format!("T{t}"))
        .collect();
    if unused.len() > MAX_NAMED {
        names.push("...".to_owned());
    }
    out.push(Finding::new(
        DRILL_TOOL_UNUSED,
        Severity::Info,
        0,
        format!(
            "{} tools with no hole and no slot: {}",
            unused.len(),
            names.join(", ")
        ),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drill::parse_drill;
    use crate::settings::ImportSettings;

    fn read(body: &str) -> DrillFile {
        let text = format!("M48\nMETRIC,TZ\nT1C0.8\nT2C1.0\n%\n{body}M30\n");
        parse_drill(&text, &ImportSettings::default()).unwrap()
    }

    fn codes(file: &DrillFile) -> Vec<&'static str> {
        drill_findings(file).iter().map(|f| f.code).collect()
    }

    #[test]
    fn holes_apart_and_tangent_holes_are_fine() {
        // 0.8 and 1.0 mm: the walls touch at 0.9 mm between the centres
        let file = read("T1\nX0.0Y0.0\nX5.0Y0.0\nT2\nX0.9Y0.0\n");
        assert_eq!(codes(&file), Vec::<&str>::new());
    }

    #[test]
    fn a_hole_drilled_twice_and_holes_that_cut_into_one_another_are_told_apart() {
        let file = read("T1\nX2.0Y3.0\nX2.0Y3.0\nX10.0Y0.0\nT2\nX2.0Y3.0\nX10.0Y0.899\n");
        let found = drill_findings(&file);
        assert_eq!(codes(&file), [DRILL_DUPLICATE, DRILL_OVERLAP]);
        assert_eq!(
            found[0].detail,
            "2 holes drilled again at a centre already drilled, the first at (2.000000, 3.000000) mm"
        );
        assert_eq!(
            found[1].detail,
            "1 pairs of holes overlap, the first at (10.000000, 0.000000) mm"
        );
    }

    #[test]
    fn a_tool_that_drills_nothing_is_named() {
        let file = read("T1\nX0.0Y0.0\n");
        let found = drill_findings(&file);
        assert_eq!(codes(&file), [DRILL_TOOL_UNUSED]);
        assert_eq!(found[0].detail, "1 tools with no hole and no slot: T2");
        // a slot uses its tool
        let slot = read("T1\nX0.0Y0.0\nT2\nX3.0Y0.0G85X5.0Y0.0\n");
        assert_eq!(codes(&slot), Vec::<&str>::new());
    }

    #[test]
    fn the_comparison_stops_at_its_limit_and_says_so() {
        let file = read("T1\nX0.0Y0.0\nX0.0Y9.0\nX0.0Y18.0\n");
        let mut out = Vec::new();
        holes(&file, 1, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].code, FEATURE_SKIPPED);
    }
}
