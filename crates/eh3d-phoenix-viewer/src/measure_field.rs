// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/measure_field.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The decimals of a field with a measure. A field reads back the text that it shows when it is
//! left, so a field that shows fewer decimals than its value has rounds it without being changed.

use eframe::egui;
use std::ops::RangeInclusive;

/// A millimetre holds six decimals: the model measures in nanometres.
const EXACT: usize = 6;

/// A field that shows at least `shown` decimals and as many as its value needs.
pub(crate) trait Exact {
    /// The field with those decimals.
    fn exact(self, shown: usize) -> Self;
}

impl Exact for egui::DragValue<'_> {
    fn exact(self, shown: usize) -> Self {
        self.min_decimals(shown)
            .max_decimals(EXACT)
            .custom_formatter(|value, decimals| text_of(value, decimals))
    }
}

/// The value with the fewest decimals of the range that read back as the same measure. The own
/// formatting of the field compares in single precision, which drops decimals of a large value.
fn text_of(value: f64, decimals: RangeInclusive<usize>) -> String {
    let most = *decimals.end();
    decimals
        .map(|d| format!("{value:.d$}"))
        .find(|text| {
            text.parse::<f64>()
                .is_ok_and(|read| (read - value).abs() < 1e-9)
        })
        .unwrap_or_else(|| format!("{value:.most$}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ctx: &egui::Context, value: &mut f64) -> egui::Id {
        let mut id = egui::Id::NULL;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            id = ui.add(egui::DragValue::new(value).speed(0.01).exact(3)).id;
        });
        // nothing paints here: the texture changes of the frame are dropped on purpose
        output.textures_delta.clear();
        id
    }

    #[test]
    fn entering_and_leaving_a_field_keeps_the_value_exactly() {
        for start in [0.3175_f64, 0.1524, 53.130102] {
            let ctx = egui::Context::default();
            let mut value = start;
            let id = frame(&ctx, &mut value);
            ctx.memory_mut(|m| m.request_focus(id));
            frame(&ctx, &mut value);
            frame(&ctx, &mut value);
            ctx.memory_mut(|m| m.surrender_focus(id));
            frame(&ctx, &mut value);
            frame(&ctx, &mut value);
            assert_eq!(value, start);
        }
    }
}
