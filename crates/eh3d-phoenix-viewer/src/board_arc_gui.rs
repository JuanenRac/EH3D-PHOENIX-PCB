// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/board_arc_gui.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The arc tool of the board editor in the window (built with the `gui` feature): the edge the
//! first click took, and the arc the pointer would make. Every decision is taken in
//! `eh3d-phoenix-boardedit` (`arc_tool`), in code that is tested; this file has not been seen on a
//! screen and has not been used with a mouse.

use eframe::egui::{self, Pos2, Stroke};
use eh3d_phoenix_boardedit::arc_tool::{arc_points, edge_ends};
use eh3d_phoenix_boardedit::{EditState, Tool};
use eh3d_phoenix_model::Point;

use crate::gui::{ui_accent, ui_dim};

/// The chords an arc is drawn with.
const PIECES: u32 = 48;

/// Draws, with the arc tool chosen, the edge that was taken as a line in the accent colour and,
/// with the pointer over the board, the arc through the pointer.
pub fn draw(
    painter: &egui::Painter,
    state: &EditState,
    pointer: Option<Point>,
    to_screen: &dyn Fn(Point) -> Pos2,
) {
    if state.tool != Tool::Arc {
        return;
    }
    let Some(taken) = state.arc_edge else {
        return;
    };
    let Some((a, b)) = edge_ends(state.board(), taken) else {
        return;
    };
    painter.line_segment([to_screen(a), to_screen(b)], Stroke::new(1.0, ui_dim()));
    painter.circle_filled(to_screen(a), 3.0, ui_accent());
    painter.circle_filled(to_screen(b), 3.0, ui_accent());
    let Some((_, sweep)) = pointer.and_then(|p| state.arc_preview(p)) else {
        return;
    };
    if let Some(points) = arc_points(a, b, sweep, PIECES) {
        let line: Vec<Pos2> = points.into_iter().map(to_screen).collect();
        painter.add(egui::Shape::line(line, Stroke::new(2.0, ui_accent())));
    }
}
