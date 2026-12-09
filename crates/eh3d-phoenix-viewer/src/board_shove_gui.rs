// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/board_shove_gui.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The push tool of the board editor in the window (built with the `gui` feature). It draws the
//! state of [`ShoveTool`] with egui, with a preview of the tracks that the push would move, and
//! passes on the clicks; every decision is taken in `board_shove` and in `eh3d-phoenix-boardedit`,
//! in code that is tested. This file has not been seen on a screen and has not been used with a
//! mouse.

use eframe::egui::{self, Color32, Pos2, Stroke};
use eh3d_phoenix_boardedit::EditState;
use eh3d_phoenix_model::Point;
use eh3d_phoenix_rules::Lang;

use crate::board_shove::ShoveTool;
use crate::board_shove_text::ShoveMsg;
use crate::gui::{ui_accent, ui_dim};

const MOVED: Color32 = Color32::from_rgb(0x5f, 0xd0, 0xb0);

/// Draws the points of the new track, the line through them and the preview: the tracks that
/// would move in their place now (thin, dim) and where the push would put them (thick).
pub fn draw(painter: &egui::Painter, tool: &ShoveTool, to_screen: &dyn Fn(Point) -> Pos2) {
    if !tool.on {
        return;
    }
    if let Some(preview) = &tool.preview {
        for moved in &preview.moves {
            for piece in &moved.before {
                painter.line_segment(
                    [to_screen(piece.start()), to_screen(piece.end())],
                    Stroke::new(1.0, ui_dim()),
                );
            }
            for piece in &moved.after {
                painter.line_segment(
                    [to_screen(piece.start()), to_screen(piece.end())],
                    Stroke::new(2.5, MOVED),
                );
            }
        }
        for moved in &preview.vias {
            // the radius on the screen, measured between two points of the board
            let side = Point::from_nm(
                moved.after.x_nm.get() + moved.diameter.get() / 2,
                moved.after.y_nm.get(),
            );
            let at = to_screen(moved.after);
            let radius = side.map_or(4.0, |p| to_screen(p).distance(at));
            painter.circle_stroke(to_screen(moved.before), radius, Stroke::new(1.0, ui_dim()));
            painter.circle_stroke(at, radius, Stroke::new(2.5, MOVED));
        }
    }
    if tool.points.is_empty() {
        return;
    }
    let points: Vec<Pos2> = tool.points.iter().map(|p| to_screen(*p)).collect();
    for p in &points {
        painter.circle_stroke(*p, 4.0, Stroke::new(1.0, ui_accent()));
    }
    if points.len() >= 2 {
        painter.add(egui::Shape::line(points, Stroke::new(1.5, ui_accent())));
    }
}

/// The section of the panel of the tools for the push.
pub fn panel(ui: &mut egui::Ui, tool: &mut ShoveTool, state: &mut EditState, lang: Lang) {
    ui.separator();
    ui.checkbox(&mut tool.on, ShoveMsg::Mode.tr(lang));
    if !tool.on {
        return;
    }
    let nets = ShoveTool::nets(state);
    if nets.is_empty() {
        ui.label(egui::RichText::new(ShoveMsg::NoNets.tr(lang)).color(ui_dim()));
        return;
    }
    let before = tool.selected.min(nets.len() - 1);
    let mut chosen = before;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(ShoveMsg::NetLabel.tr(lang)).color(ui_dim()));
        egui::ComboBox::from_id_salt("board-shove")
            .selected_text(nets[chosen].1.clone())
            .show_ui(ui, |ui| {
                for (i, (_, name)) in nets.iter().enumerate() {
                    ui.selectable_value(&mut chosen, i, name.as_str());
                }
            });
    });
    tool.selected = chosen;
    if chosen != before {
        tool.refresh(state);
    }
    ui.label(
        egui::RichText::new(format!(
            "{} {} · {}",
            tool.points.len(),
            ShoveMsg::Points.tr(lang),
            ShoveMsg::Hint.tr(lang)
        ))
        .color(ui_dim()),
    );
    if tool.preview.is_some() {
        let text = match (tool.moved(), tool.moved_vias()) {
            (0, 0) => ShoveMsg::Nothing.tr(lang).to_owned(),
            (tracks, 0) => format!("{tracks} {}", ShoveMsg::Moves.tr(lang)),
            (tracks, vias) => format!(
                "{tracks} {} · {vias} {}",
                ShoveMsg::Moves.tr(lang),
                ShoveMsg::Vias.tr(lang)
            ),
        };
        ui.label(egui::RichText::new(text).color(MOVED));
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(ShoveMsg::Apply.tr(lang)).clicked() {
            tool.accept(state);
        }
        if ui.button(ShoveMsg::RemoveLast.tr(lang)).clicked() {
            tool.remove_last(state);
        }
        if ui.button(ShoveMsg::Clear.tr(lang)).clicked() {
            tool.clear();
        }
    });
}
