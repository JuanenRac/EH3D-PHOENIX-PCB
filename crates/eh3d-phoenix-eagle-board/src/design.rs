// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-board/src/design.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the design rules and the net classes of a board file say of the shape of the pads, of the
//! solder mask and paste openings and of the distances of the pours.

use std::collections::BTreeSet;

use eh3d_phoenix_eagle::xml::Element;

use crate::parse_nm;
use crate::restring::rule_length;

/// The clearances of the design rules between two pieces of copper.
const CLEARANCES: [&str; 9] = [
    "mdWireWire",
    "mdWirePad",
    "mdWireVia",
    "mdPadPad",
    "mdPadVia",
    "mdViaVia",
    "mdSmdPad",
    "mdSmdVia",
    "mdSmdSmd",
];

/// One mil, in nanometres.
const MIL: i64 = 25_400;

/// The shape of a through-hole pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    Round,
    Square,
    Long,
    Octagon,
    Offset,
}

impl Form {
    /// The shape of the `shape` attribute of a pad; round when there is none or it is unknown.
    pub(crate) fn of(text: Option<&str>) -> Form {
        match text {
            Some("square") => Form::Square,
            Some("long") => Form::Long,
            Some("octagon") => Form::Octagon,
            Some("offset") => Form::Offset,
            _ => Form::Round,
        }
    }
}

/// The design rules of a board.
#[derive(Clone, Copy)]
pub(crate) struct DesignRules<'a> {
    board: &'a Element,
}

impl<'a> DesignRules<'a> {
    pub(crate) fn of(board: &'a Element) -> DesignRules<'a> {
        DesignRules { board }
    }

    /// Whether the board carries design rules at all.
    pub(crate) fn given(self) -> bool {
        self.board.child("designrules").is_some()
    }

    pub(crate) fn value(self, wanted: &str) -> Option<&'a str> {
        self.board
            .child("designrules")?
            .children_named("param")
            .find(|p| p.attr("name") == Some(wanted))?
            .attr("value")
    }

    /// A length of the rules in nanometres.
    pub(crate) fn length(self, name: &str) -> Option<i64> {
        rule_length(self.value(name)?.split_whitespace().next()?)
    }

    fn share(self, name: &str) -> Option<f64> {
        self.value(name)?
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| (0.0..=10.0).contains(v))
    }

    /// The shape that a setting of the rules (`psTop`, `psBottom`, `psFirst`) forces: `0` is
    /// square, `1` round and `2` octagon; `-1` leaves the pad as in its library.
    fn forced(self, name: &str) -> Option<Form> {
        match self.value(name)?.trim() {
            "0" => Some(Form::Square),
            "1" => Some(Form::Round),
            "2" => Some(Form::Octagon),
            _ => None,
        }
    }

    /// The shapes of a pad on the top and on the bottom side. `first` is a pad marked as the
    /// first one of its package.
    pub(crate) fn pad_forms(self, library: Form, first: bool) -> (Form, Form) {
        if let Some(form) = self.forced("psFirst").filter(|_| first) {
            return (form, form);
        }
        (
            self.forced("psTop").unwrap_or(library),
            self.forced("psBottom").unwrap_or(library),
        )
    }

    /// How much smaller than a surface pad its paste opening is, per side.
    pub(crate) fn cream_frame(self, smaller_side: i64) -> i64 {
        let share = self.share("mvCreamFrame").unwrap_or(0.0);
        let lowest = self.length("mlMinCreamFrame").unwrap_or(0);
        let highest = self.length("mlMaxCreamFrame").unwrap_or(0).max(lowest);
        ((smaller_side as f64 * share).round() as i64)
            .clamp(lowest, highest)
            .max(0)
    }

    /// How much larger than a pad its solder mask opening is, per side, when the rules say it.
    pub(crate) fn stop_frame(self, smaller_side: i64) -> Option<i64> {
        let share = self.share("mvStopFrame");
        let lowest = self.length("mlMinStopFrame");
        let highest = self.length("mlMaxStopFrame");
        if share.is_none() && lowest.is_none() && highest.is_none() {
            return None;
        }
        let lowest = lowest.unwrap_or(4 * MIL);
        let highest = highest.unwrap_or(4 * MIL).max(lowest);
        Some(((smaller_side as f64 * share.unwrap_or(1.0)).round() as i64).clamp(lowest, highest))
    }

    /// Whether the rules round the corners of the surface pads.
    pub(crate) fn rounds_smds(self) -> bool {
        self.share("srRoundness").is_some_and(|v| v > 0.0)
            || self.length("srMinRoundness").is_some_and(|v| v > 0)
    }

    /// The distance a pour keeps to other copper by the rules and the net classes that the
    /// signals of the board use: the largest of them, 0 when the file says nothing.
    pub(crate) fn pour_clearance(self) -> i64 {
        let rules = CLEARANCES
            .iter()
            .filter_map(|name| self.length(name))
            .max()
            .unwrap_or(0);
        let used: BTreeSet<&str> = self
            .board
            .child("signals")
            .map(|signals| {
                signals
                    .children_named("signal")
                    .map(|s| s.attr("class").unwrap_or("0"))
                    .collect()
            })
            .unwrap_or_default();
        let classes = self
            .board
            .child("classes")
            .map(|classes| {
                classes
                    .children_named("class")
                    .filter(|c| used.contains(c.attr("number").unwrap_or("0")))
                    .flat_map(|c| c.children_named("clearance"))
                    .filter_map(|c| parse_nm(c.attr("value")?).map(|v| v.get()))
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0);
        rules.max(classes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eh3d_phoenix_eagle::xml::{parse, Limits};

    fn board(params: &str) -> Element {
        parse(
            &format!("<board><designrules name=\"d\">{params}</designrules></board>"),
            &Limits::default(),
        )
        .unwrap()
    }

    #[test]
    fn the_settings_of_the_shapes_force_a_form_on_a_side_or_leave_the_library() {
        let b = board(
            "<param name=\"psTop\" value=\"0\"/><param name=\"psBottom\" value=\"-1\"/>\
             <param name=\"psFirst\" value=\"2\"/>",
        );
        let rules = DesignRules::of(&b);
        assert_eq!(
            rules.pad_forms(Form::Round, false),
            (Form::Square, Form::Round)
        );
        assert_eq!(
            rules.pad_forms(Form::Round, true),
            (Form::Octagon, Form::Octagon)
        );
        let none = board("");
        assert_eq!(
            DesignRules::of(&none).pad_forms(Form::Long, true),
            (Form::Long, Form::Long)
        );
    }

    #[test]
    fn the_frames_are_a_share_of_the_pad_between_two_lengths() {
        let b = board(
            "<param name=\"mvCreamFrame\" value=\"0.1\"/>\
             <param name=\"mlMinCreamFrame\" value=\"0mil\"/>\
             <param name=\"mlMaxCreamFrame\" value=\"0.05mm\"/>\
             <param name=\"mlMinStopFrame\" value=\"0mil\"/>\
             <param name=\"mlMaxStopFrame\" value=\"0mil\"/>",
        );
        let rules = DesignRules::of(&b);
        assert_eq!(rules.cream_frame(200_000), 20_000);
        assert_eq!(rules.cream_frame(2_000_000), 50_000);
        assert_eq!(rules.stop_frame(1_000_000), Some(0));
        let none = board("");
        assert_eq!(DesignRules::of(&none).cream_frame(1_000_000), 0);
        assert_eq!(DesignRules::of(&none).stop_frame(1_000_000), None);
    }
}
