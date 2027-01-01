// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-boardedit/src/settings.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings of the board editor, read from `config/boardedit.cfg` (which is also built into
//! the program as the default). Nothing that is tuned is written in the code of the editor.

use eh3d_phoenix_board::ViaPair;
use eh3d_phoenix_route::RouteSettings;

use crate::codes::{BoardEditError, SETTINGS_INVALID};

/// The largest settings file that is read, in bytes.
pub const MAX_SETTINGS_BYTES: usize = 1 << 20;

/// The settings file of the repository, which is the default.
const BUILT_IN: &str = include_str!("../../../config/boardedit.cfg");

/// The settings of the board editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardEditSettings {
    /// The grid that points snap to, in nanometres.
    pub grid_nm: i64,
    /// Whether snapping is on.
    pub snap: bool,
    /// How far from a track or a via a click still picks it, in nanometres.
    pub pick_tolerance_nm: i64,
    /// The space added around the pads of a component to make the box that picks it.
    pub part_padding_nm: i64,
    /// Whether the design rule check runs after every operation.
    pub live_drc: bool,
    /// Whether an operation that adds a rule error is refused.
    pub reject_new_errors: bool,
    /// Whether the advanced checks (`config/drc_advanced.cfg`) run with the live check, so that
    /// the findings they add or remove are part of the report before and after an operation.
    pub advanced_drc: bool,
    /// Whether the tracks on the pads of a component follow it when it moves.
    pub follow_tracks: bool,
    /// Whether tracks may use 45-degree pieces.
    pub diagonal_routes: bool,
    /// Whether a corner goes first along x.
    pub corner_horizontal_first: bool,
    /// The width of a track whose net class asks for no other, in nanometres.
    pub track_width_nm: i64,
    /// The drill of a via, in nanometres.
    pub via_drill_nm: i64,
    /// The pad diameter of a via, in nanometres.
    pub via_diameter_nm: i64,
    /// The pairs of copper layers of blind and buried vias (the lines `via_pair`); empty: a change
    /// of layer takes a through via.
    pub via_pairs: Vec<ViaPair>,
    /// The amplitude the meanders start with, in nanometres.
    pub meander_amplitude_nm: i64,
    /// The largest amplitude of a meander, in nanometres.
    pub meander_max_amplitude_nm: i64,
    /// The run of one half period of a meander, in nanometres.
    pub meander_pitch_nm: i64,
    /// How far from the target the length of a tuned net may end, in nanometres.
    pub length_tolerance_nm: i64,
    /// How many places (the longest straight pieces) are tried before a tuning is refused.
    pub meander_candidates: usize,
    /// How many levels of tracks a push may move one after the other (the track that is pushed
    /// pushes the next one, and so on).
    pub shove_max_depth: usize,
    /// The most tracks a push may move.
    pub shove_max_moved: usize,
    /// The gap added to the clearance of the rules when a track is pushed, in nanometres.
    pub shove_margin_nm: i64,
    /// Whether a push moves the vias in its way, with the tracks that end on them.
    pub shove_vias: bool,
    /// Whether a push walks the new track and the pushed tracks around obstacles.
    pub shove_walk_around: bool,
    /// The furthest a push moves a via, in nanometres.
    pub shove_max_via_shift_nm: i64,
    /// The smallest radius of an arc in a track, in nanometres.
    pub arc_min_radius_nm: i64,
    /// How many chords an arc of a quarter turn is cut into to check it against the rules.
    pub arc_steps_per_quarter: usize,
    /// The gap added to the clearance of the rules when an arc is checked, in nanometres.
    pub arc_margin_nm: i64,
    /// The height of the text of a dimension drawn in the editor, which is also the length of its
    /// arrow heads, in nanometres.
    pub dimension_text_height_nm: i64,
    /// The width of the lines and of the strokes of the text of a dimension drawn in the editor,
    /// in nanometres.
    pub dimension_stroke_nm: i64,
    /// The step of the actions that make the selected tracks wider or narrower, in nanometres.
    pub width_step_nm: i64,
    /// How many times the advance of a route halves its search for the last place that breaks no
    /// rule (the distance is found to the nearest nanometre after about thirty).
    pub advance_iterations: usize,
    /// Whether the rules are checked while something is being dragged, before it is let go.
    pub drag_drc: bool,
    /// The largest number of components, tracks, vias and zones of a board whose drag is checked
    /// while it moves; a larger board is checked when the drag ends.
    pub drag_drc_max_objects: usize,
    /// How far from a pad, a via, an end of a track or a corner a click of the measure still
    /// snaps to it, in nanometres.
    pub measure_snap_nm: i64,
    /// How many steps of the history keep the findings of the rules of the board before them, so
    /// that undo and redo show them without checking the board again (0: always check).
    pub undo_remembered_checks: usize,
    /// Whether the check after an operation, and of a push, judges only the zone that changed
    /// when that gives the same findings as the whole board.
    pub local_checks: bool,
}

impl Default for BoardEditSettings {
    /// The settings file of the repository (`config/boardedit.cfg`).
    fn default() -> Self {
        let mut settings = BoardEditSettings::empty();
        if settings.apply(BUILT_IN).is_err() {
            return BoardEditSettings::empty();
        }
        settings
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

impl BoardEditSettings {
    fn empty() -> BoardEditSettings {
        BoardEditSettings {
            grid_nm: 1,
            snap: false,
            pick_tolerance_nm: 0,
            part_padding_nm: 0,
            live_drc: false,
            reject_new_errors: false,
            advanced_drc: false,
            follow_tracks: false,
            diagonal_routes: false,
            corner_horizontal_first: true,
            track_width_nm: 1,
            via_drill_nm: 1,
            via_diameter_nm: 1,
            via_pairs: Vec::new(),
            meander_amplitude_nm: 1,
            meander_max_amplitude_nm: 1,
            meander_pitch_nm: 1,
            length_tolerance_nm: 0,
            meander_candidates: 1,
            shove_max_depth: 1,
            shove_max_moved: 1,
            shove_margin_nm: 0,
            shove_vias: false,
            shove_walk_around: false,
            shove_max_via_shift_nm: 0,
            arc_min_radius_nm: 1,
            arc_steps_per_quarter: 1,
            arc_margin_nm: 0,
            dimension_text_height_nm: 1,
            dimension_stroke_nm: 1,
            width_step_nm: 1,
            advance_iterations: 1,
            drag_drc: false,
            drag_drc_max_objects: 1,
            measure_snap_nm: 0,
            undo_remembered_checks: 0,
            local_checks: false,
        }
    }

    /// Reads a settings text on top of the default: a line that is left out keeps the default.
    /// Blank lines and lines starting with `#` are ignored.
    pub fn parse(text: &str) -> Result<BoardEditSettings, BoardEditError> {
        let mut settings = BoardEditSettings::default();
        settings.apply(text)?;
        Ok(settings)
    }

    fn apply(&mut self, text: &str) -> Result<(), BoardEditError> {
        if text.len() > MAX_SETTINGS_BYTES {
            return Err(BoardEditError::new(
                SETTINGS_INVALID,
                format!(
                    "the file is {} bytes, the limit is {MAX_SETTINGS_BYTES}",
                    text.len()
                ),
            ));
        }
        for (index, raw) in text.lines().enumerate() {
            let line = index + 1;
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let fail = |message: String| {
                BoardEditError::new(SETTINGS_INVALID, format!("line {line}: {message}"))
            };
            let (key, value) = trimmed
                .split_once('=')
                .ok_or_else(|| fail("not key = value".to_owned()))?;
            let (key, value) = (key.trim(), value.trim());
            let bad = || fail(format!("the value of {key} is not valid"));
            match key {
                "grid_nm" => self.grid_nm = value.parse().map_err(|_| bad())?,
                "snap" => self.snap = parse_bool(value).ok_or_else(bad)?,
                "pick_tolerance_nm" => self.pick_tolerance_nm = value.parse().map_err(|_| bad())?,
                "part_padding_nm" => self.part_padding_nm = value.parse().map_err(|_| bad())?,
                "live_drc" => self.live_drc = parse_bool(value).ok_or_else(bad)?,
                "reject_new_errors" => {
                    self.reject_new_errors = parse_bool(value).ok_or_else(bad)?
                }
                "advanced_drc" => self.advanced_drc = parse_bool(value).ok_or_else(bad)?,
                "local_checks" => self.local_checks = parse_bool(value).ok_or_else(bad)?,
                "undo_remembered_checks" => {
                    self.undo_remembered_checks =
                        value.parse().ok().filter(|n| *n <= 4_096).ok_or_else(bad)?;
                }
                "follow_tracks" => self.follow_tracks = parse_bool(value).ok_or_else(bad)?,
                "diagonal_routes" => self.diagonal_routes = parse_bool(value).ok_or_else(bad)?,
                "corner_horizontal_first" => {
                    self.corner_horizontal_first = parse_bool(value).ok_or_else(bad)?;
                }
                "track_width_nm" => self.track_width_nm = value.parse().map_err(|_| bad())?,
                "via_drill_nm" => self.via_drill_nm = value.parse().map_err(|_| bad())?,
                "via_diameter_nm" => self.via_diameter_nm = value.parse().map_err(|_| bad())?,
                "via_pair" => {
                    if !ViaPair::add_to(&mut self.via_pairs, value) {
                        return Err(bad());
                    }
                }
                "meander_amplitude_nm" => {
                    self.meander_amplitude_nm = value.parse().map_err(|_| bad())?;
                }
                "meander_max_amplitude_nm" => {
                    self.meander_max_amplitude_nm = value.parse().map_err(|_| bad())?;
                }
                "meander_pitch_nm" => self.meander_pitch_nm = value.parse().map_err(|_| bad())?,
                "length_tolerance_nm" => {
                    self.length_tolerance_nm = value.parse().map_err(|_| bad())?;
                }
                "meander_candidates" => {
                    self.meander_candidates = value.parse().map_err(|_| bad())?;
                }
                "shove_max_depth" => self.shove_max_depth = value.parse().map_err(|_| bad())?,
                "shove_max_moved" => self.shove_max_moved = value.parse().map_err(|_| bad())?,
                "shove_margin_nm" => self.shove_margin_nm = value.parse().map_err(|_| bad())?,
                "shove_vias" => self.shove_vias = parse_bool(value).ok_or_else(bad)?,
                "shove_walk_around" => {
                    self.shove_walk_around = parse_bool(value).ok_or_else(bad)?;
                }
                "shove_max_via_shift_nm" => {
                    self.shove_max_via_shift_nm = value.parse().map_err(|_| bad())?;
                }
                "arc_min_radius_nm" => {
                    self.arc_min_radius_nm = value.parse().map_err(|_| bad())?;
                }
                "arc_steps_per_quarter" => {
                    self.arc_steps_per_quarter = value.parse().map_err(|_| bad())?;
                }
                "arc_margin_nm" => self.arc_margin_nm = value.parse().map_err(|_| bad())?,
                "dimension_text_height_nm" => {
                    self.dimension_text_height_nm = value.parse().map_err(|_| bad())?;
                }
                "dimension_stroke_nm" => {
                    self.dimension_stroke_nm = value.parse().map_err(|_| bad())?;
                }
                "width_step_nm" => self.width_step_nm = value.parse().map_err(|_| bad())?,
                "advance_iterations" => {
                    self.advance_iterations = value.parse().map_err(|_| bad())?;
                }
                "drag_drc" => self.drag_drc = parse_bool(value).ok_or_else(bad)?,
                "drag_drc_max_objects" => {
                    self.drag_drc_max_objects = value.parse().map_err(|_| bad())?;
                }
                "measure_snap_nm" => self.measure_snap_nm = value.parse().map_err(|_| bad())?,
                _ => return Err(fail(format!("unknown key {key}"))),
            }
        }
        self.check()
    }

    /// Checks the ranges of the values.
    fn check(&self) -> Result<(), BoardEditError> {
        let limit = 1i64 << 29;
        let ranges = [
            ("grid_nm", self.grid_nm, 1),
            ("pick_tolerance_nm", self.pick_tolerance_nm, 0),
            ("part_padding_nm", self.part_padding_nm, 0),
            ("track_width_nm", self.track_width_nm, 1),
            ("via_drill_nm", self.via_drill_nm, 1),
            ("via_diameter_nm", self.via_diameter_nm, 1),
            ("meander_amplitude_nm", self.meander_amplitude_nm, 1),
            ("meander_max_amplitude_nm", self.meander_max_amplitude_nm, 1),
            ("meander_pitch_nm", self.meander_pitch_nm, 1),
            ("length_tolerance_nm", self.length_tolerance_nm, 0),
            ("shove_margin_nm", self.shove_margin_nm, 0),
            ("shove_max_via_shift_nm", self.shove_max_via_shift_nm, 0),
            ("arc_min_radius_nm", self.arc_min_radius_nm, 1),
            ("arc_margin_nm", self.arc_margin_nm, 0),
            ("dimension_text_height_nm", self.dimension_text_height_nm, 1),
            ("dimension_stroke_nm", self.dimension_stroke_nm, 1),
            ("width_step_nm", self.width_step_nm, 1),
            ("measure_snap_nm", self.measure_snap_nm, 0),
        ];
        for (name, value, low) in ranges {
            if !(low..=limit).contains(&value) {
                return Err(BoardEditError::new(
                    SETTINGS_INVALID,
                    format!("{name} must be between {low} and {limit}"),
                ));
            }
        }
        if self.via_drill_nm >= self.via_diameter_nm {
            return Err(BoardEditError::new(
                SETTINGS_INVALID,
                "via_drill_nm must be smaller than via_diameter_nm",
            ));
        }
        if self.meander_max_amplitude_nm < self.meander_amplitude_nm {
            return Err(BoardEditError::new(
                SETTINGS_INVALID,
                "meander_max_amplitude_nm must not be smaller than meander_amplitude_nm",
            ));
        }
        if self.meander_candidates == 0 || self.meander_candidates > 64 {
            return Err(BoardEditError::new(
                SETTINGS_INVALID,
                "meander_candidates must be between 1 and 64",
            ));
        }
        let counts = [
            ("shove_max_depth", self.shove_max_depth, 16),
            ("shove_max_moved", self.shove_max_moved, 256),
            ("arc_steps_per_quarter", self.arc_steps_per_quarter, 64),
            ("advance_iterations", self.advance_iterations, 40),
            (
                "drag_drc_max_objects",
                self.drag_drc_max_objects,
                10_000_000,
            ),
        ];
        for (name, value, high) in counts {
            if !(1..=high).contains(&value) {
                return Err(BoardEditError::new(
                    SETTINGS_INVALID,
                    format!("{name} must be between 1 and {high}"),
                ));
            }
        }
        Ok(())
    }

    /// The settings of the router that the editor uses: the width of a track and the size of a
    /// via come from here, the rest is the default of the router.
    pub fn route_settings(&self) -> RouteSettings {
        RouteSettings {
            default_width_nm: self.track_width_nm,
            via_drill_nm: self.via_drill_nm,
            via_diameter_nm: self.via_diameter_nm,
            via_pairs: self.via_pairs.clone(),
            ..RouteSettings::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_via_whose_drill_is_not_smaller_than_the_via_is_refused() {
        for text in [
            "via_drill_nm = 600000\nvia_diameter_nm = 500000\n",
            "via_drill_nm = 500000\nvia_diameter_nm = 500000\n",
        ] {
            let e = BoardEditSettings::default().apply(text).unwrap_err();
            assert_eq!(e.code, SETTINGS_INVALID, "{text}");
        }
    }

    #[test]
    fn the_file_of_the_repository_is_the_default_and_is_valid() {
        let mut from_file = BoardEditSettings::empty();
        from_file.apply(BUILT_IN).unwrap();
        assert_eq!(from_file, BoardEditSettings::default());
        let s = BoardEditSettings::default();
        assert_eq!(s.grid_nm, 250_000);
        assert!(s.snap && s.live_drc && s.reject_new_errors && s.follow_tracks);
        assert!(!s.advanced_drc);
        assert!(s.local_checks);
        assert!(s.drag_drc);
        assert_eq!(s.undo_remembered_checks, 64);
        assert_eq!(
            (s.drag_drc_max_objects, s.measure_snap_nm),
            (25_000, 600_000)
        );
        assert!(s.diagonal_routes && s.corner_horizontal_first);
        assert_eq!(s.track_width_nm, 250_000);
        assert_eq!(s.meander_candidates, 3);
        assert_eq!((s.shove_max_depth, s.shove_max_moved), (3, 8));
        assert_eq!(s.shove_margin_nm, 1_000);
        assert!(s.shove_vias && s.shove_walk_around);
        assert_eq!(s.shove_max_via_shift_nm, 2_000_000);
        assert_eq!(s.arc_min_radius_nm, 500_000);
        assert_eq!(s.arc_steps_per_quarter, 8);
        assert_eq!(
            (s.dimension_text_height_nm, s.dimension_stroke_nm),
            (1_500_000, 150_000)
        );
        let route = s.route_settings();
        assert_eq!(route.default_width_nm, 250_000);
        assert_eq!(route.via_diameter_nm, 600_000);
    }

    #[test]
    fn a_line_overrides_the_default_and_the_rest_stays() {
        let s = BoardEditSettings::parse("grid_nm = 500000\nsnap = false\n").unwrap();
        assert_eq!(s.grid_nm, 500_000);
        assert!(!s.snap);
        assert!(s.live_drc);
        assert_eq!(
            BoardEditSettings::parse("# nothing\n").unwrap(),
            BoardEditSettings::default()
        );
    }

    #[test]
    fn bad_settings_are_refused_with_the_code_and_never_panic() {
        for text in [
            "nonsense",
            "unknown = 1",
            "grid_nm = x",
            "grid_nm = 0",
            "snap = maybe",
            "advanced_drc = yes",
            "undo_remembered_checks = 4097",
            "undo_remembered_checks = -1",
            "track_width_nm = 0",
            "meander_candidates = 0",
            "meander_candidates = 65",
            "meander_max_amplitude_nm = 10",
            "length_tolerance_nm = -1",
            "shove_max_depth = 0",
            "shove_max_depth = 17",
            "shove_max_moved = 0",
            "shove_max_moved = 257",
            "shove_margin_nm = -1",
            "shove_vias = yes",
            "shove_max_via_shift_nm = -1",
            "arc_min_radius_nm = 0",
            "arc_steps_per_quarter = 65",
            "arc_margin_nm = x",
        ] {
            let error = BoardEditSettings::parse(text).unwrap_err();
            assert_eq!(error.code, SETTINGS_INVALID, "{text}");
        }
        let big = " ".repeat(MAX_SETTINGS_BYTES + 1);
        assert!(BoardEditSettings::parse(&big).is_err());
    }
}
