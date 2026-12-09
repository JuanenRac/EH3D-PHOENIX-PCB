// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ipc2581/src/export/legend.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The silkscreen of a board as the lines it prints.
//!
//! A stroke is its own run of lines and arcs; a text is the runs of the characters of the stroke
//! font. Each run of pieces that follow one another is one polyline with round ends.

use eh3d_phoenix_board::{Board, Id, Segment};
use eh3d_phoenix_eagle::Element;

use super::{el, path_polyline, Build};

/// The layer feature of the silkscreen layer `layer`, named `name` in the file, and how many items
/// of the board it holds. `None` when it would hold nothing; an item that cannot be drawn is not
/// counted.
pub(super) fn layer_feature(board: &Board, layer: Id, name: &str) -> (Option<Element>, usize) {
    let mut set = el("Set");
    let mut written = 0_usize;
    for item in board.silkscreen.values().filter(|i| i.layer() == layer) {
        let Ok(drawn) = item.drawn() else {
            continue;
        };
        written += 1;
        for run in runs(&drawn.pieces) {
            set = set.push(el("Features").push(path_polyline(run, drawn.width.get())));
        }
    }
    let feature =
        (!set.children.is_empty()).then(|| el("LayerFeature").with("layerRef", name).push(set));
    (feature, written)
}

/// The pieces cut where one does not start where the one before ends.
fn runs(pieces: &[Segment]) -> Vec<&[Segment]> {
    let mut out = Vec::new();
    let mut from = 0;
    for i in 1..pieces.len() {
        if pieces[i].start() != pieces[i - 1].end() {
            out.push(&pieces[from..i]);
            from = i;
        }
    }
    if from < pieces.len() {
        out.push(&pieces[from..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use eh3d_phoenix_model::Point;

    use super::*;

    fn line(a: i64, b: i64) -> Segment {
        Segment::Line {
            start: Point::from_nm(a, 0).unwrap(),
            end: Point::from_nm(b, 0).unwrap(),
        }
    }

    #[test]
    fn the_pieces_are_cut_where_they_do_not_follow() {
        let pieces = [line(0, 1), line(1, 2), line(5, 6), line(8, 9), line(9, 10)];
        let sizes: Vec<usize> = runs(&pieces).iter().map(|r| r.len()).collect();
        assert_eq!(sizes, [2, 1, 2]);
        assert!(runs(&[]).is_empty());
    }
}
