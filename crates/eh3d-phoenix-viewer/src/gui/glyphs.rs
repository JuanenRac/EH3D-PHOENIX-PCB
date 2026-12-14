// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/gui/glyphs.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The drawings that are only of this program, for the tools that the shared set of drawings does
//! not tell apart: the via (a ring of copper with its hole and the two tracks that reach it) and the
//! search (a magnifying glass). Each has its big button and its small one with words, with the look
//! of the shared ones and the fill of a button that is held down. This file has not been seen on a
//! screen.

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, Vec2};
use eh3d_dock::controls::{Tint, BIG_HEIGHT, BIG_WIDTH};
use eh3d_dock::icons::Mark;
use eh3d_dock::tokens::{BODY, ICON, SMALL, TOOL};

/// A drawing of this program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Glyph {
    Via,
    Magnifier,
}

impl Glyph {
    #[cfg(test)]
    pub(crate) const ALL: [Glyph; 2] = [Glyph::Via, Glyph::Magnifier];

    /// What it is made of, in a square of side 1.
    pub(crate) fn marks(self) -> &'static [Mark] {
        match self {
            Glyph::Via => &[
                Mark::Ring([0.5, 0.5], 0.32),
                Mark::Dot([0.5, 0.5], 0.12),
                Mark::Line(&[[0.02, 0.5], [0.18, 0.5]]),
                Mark::Line(&[[0.82, 0.5], [0.98, 0.5]]),
            ],
            Glyph::Magnifier => &[
                Mark::Ring([0.4, 0.4], 0.3),
                Mark::Line(&[[0.62, 0.62], [0.92, 0.92]]),
            ],
        }
    }
}

fn paint(painter: &egui::Painter, square: Rect, glyph: Glyph, ink: Color32) {
    let side = square.width();
    let at = |p: [f32; 2]| Pos2::new(square.left() + p[0] * side, square.top() + p[1] * side);
    let stroke = Stroke::new((side / 14.0).max(1.2), ink);
    for mark in glyph.marks() {
        match *mark {
            Mark::Line(points) => {
                painter.line(points.iter().map(|p| at(*p)).collect(), stroke);
            }
            Mark::Ring(centre, radius) => {
                painter.circle_stroke(at(centre), radius * side, stroke);
            }
            Mark::Dot(centre, radius) => {
                painter.circle_filled(at(centre), radius * side, ink);
            }
            Mark::Fill(points) => {
                painter.add(egui::Shape::convex_polygon(
                    points.iter().map(|p| at(*p)).collect(),
                    ink,
                    Stroke::NONE,
                ));
            }
        }
    }
}

/// The fill of a button: in use, held down, under the pointer, or none.
fn fill_of(v: &egui::Visuals, response: &Response, on: bool, enabled: bool) -> Color32 {
    if on || (enabled && response.is_pointer_button_down_on()) {
        v.widgets.active.bg_fill
    } else if enabled && response.hovered() {
        v.widgets.hovered.bg_fill
    } else {
        Color32::TRANSPARENT
    }
}

/// A big button with its drawing over its words.
pub(crate) fn big(
    ui: &mut egui::Ui,
    glyph: Glyph,
    words: &str,
    tint: Tint,
    on: bool,
    enabled: bool,
) -> Response {
    let enabled = enabled && ui.is_enabled();
    let font = egui::FontId::proportional(SMALL);
    let galley = ui
        .painter()
        .layout_no_wrap(words.to_string(), font, Color32::PLACEHOLDER);
    let size = Vec2::new((galley.size().x + 8.0).max(BIG_WIDTH), BIG_HEIGHT);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let v = ui.visuals();
    let (ink, text) = if enabled {
        (tint.colour(v), v.widgets.inactive.fg_stroke.color)
    } else {
        let faint = v.weak_text_color().gamma_multiply(0.6);
        (faint, faint)
    };
    let outline = if on || response.has_focus() {
        v.selection.stroke
    } else {
        Stroke::NONE
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(5),
        fill_of(v, &response, on, enabled),
        outline,
        egui::StrokeKind::Inside,
    );
    let side = 27.0;
    let square = Rect::from_min_size(
        Pos2::new(rect.center().x - side / 2.0, rect.top() + 4.0),
        Vec2::splat(side),
    );
    paint(ui.painter(), square, glyph, ink);
    let at = Pos2::new(
        rect.center().x - galley.size().x / 2.0,
        rect.bottom() - galley.size().y - 2.0,
    );
    ui.painter().galley(at, galley, text);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, words));
    response
}

/// A small tool with its drawing and its words beside it.
pub(crate) fn labelled(ui: &mut egui::Ui, glyph: Glyph, words: &str, enabled: bool) -> bool {
    let enabled = enabled && ui.is_enabled();
    let font = egui::FontId::proportional(BODY);
    let galley = ui
        .painter()
        .layout_no_wrap(words.to_string(), font, Color32::PLACEHOLDER);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let size = Vec2::new(ICON + galley.size().x + 18.0, TOOL);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let v = ui.visuals();
    let ink = if enabled {
        v.widgets.inactive.fg_stroke.color
    } else {
        v.weak_text_color().gamma_multiply(0.6)
    };
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(4),
        fill_of(v, &response, false, enabled),
    );
    let square = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.center().y - ICON / 2.0),
        Vec2::splat(ICON),
    );
    paint(ui.painter(), square, glyph, ink);
    let at = Pos2::new(
        square.right() + 6.0,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(at, galley, ink);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, words));
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every mark of every drawing is inside its square.
    #[test]
    fn every_drawing_stays_in_its_square() {
        let inside = |p: [f32; 2], r: f32| p.iter().all(|c| c - r >= 0.0 && c + r <= 1.0);
        for glyph in Glyph::ALL {
            assert!(!glyph.marks().is_empty());
            for mark in glyph.marks() {
                let ok = match *mark {
                    Mark::Line(points) | Mark::Fill(points) => {
                        points.iter().all(|p| inside(*p, 0.0))
                    }
                    Mark::Ring(c, r) | Mark::Dot(c, r) => inside(c, r),
                };
                assert!(ok, "{glyph:?}: {mark:?}");
            }
        }
    }
}
