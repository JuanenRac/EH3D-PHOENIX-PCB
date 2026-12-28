// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/altium_lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The state of «make an EAGLE library of the libraries of Altium Designer» in the panel of the
//! libraries, without a screen: the two files, the choice of the origin and what the last
//! conversion changed or left out. The library it makes is opened in the library editor, which
//! saves it as a new file.

use std::path::{Path, PathBuf};

use eh3d_phoenix_altium::Limits;
use eh3d_phoenix_libedit::altium::{convert_files, ConvertCounts, ConvertNote};
use eh3d_phoenix_libedit::{AltiumOptions, Library};
use eh3d_phoenix_rules::Lang;

use crate::codes::column;
use crate::library_text::LibText;

/// What the panel keeps.
#[derive(Debug, Default)]
pub struct AltiumForm {
    /// The footprint library (`.PcbLib`), empty for none.
    pub footprints: String,
    /// The symbol library (`.SchLib`), empty for none.
    pub symbols: String,
    /// Keep the origin of the files.
    pub keep_origin: bool,
    /// Why the last conversion failed.
    pub error: Option<String>,
    done: Option<(ConvertCounts, Vec<ConvertNote>)>,
}

/// A path as typed, `None` when nothing is typed.
fn typed(text: &str) -> Option<&Path> {
    let text = text.trim().trim_matches('"');
    (!text.is_empty()).then(|| Path::new(text))
}

/// The name of the library to save: next to the input, and not one that exists.
pub fn suggested_library(input: &Path) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "library".to_owned());
    let mut out = input.with_file_name(format!("{stem}.lbr"));
    let mut n = 1;
    while out.exists() {
        n += 1;
        out = input.with_file_name(format!("{stem}_{n}.lbr"));
    }
    out
}

impl AltiumForm {
    /// True when there is something to convert.
    pub fn ready(&self) -> bool {
        typed(&self.footprints).is_some() || typed(&self.symbols).is_some()
    }

    /// Converts the files; the library and the name to save it with, or `None` with
    /// [`AltiumForm::error`] set.
    pub fn convert(&mut self, limits: &Limits) -> Option<(Library, PathBuf)> {
        let (footprints, symbols) = (typed(&self.footprints), typed(&self.symbols));
        let first = footprints.or(symbols)?;
        let options = AltiumOptions {
            keep_origin: self.keep_origin,
        };
        match convert_files(footprints, symbols, limits, &options) {
            Ok(converted) => {
                let target = suggested_library(first);
                self.done = Some((converted.counts, converted.notes));
                self.error = None;
                Some((converted.library, target))
            }
            Err(e) => {
                self.done = None;
                self.error = Some(e.to_string());
                None
            }
        }
    }

    /// The report of the last conversion in a language: the counts and then one line per kind of
    /// change or loss.
    pub fn report(&self, lang: Lang) -> Vec<String> {
        let Some((c, notes)) = &self.done else {
            return Vec::new();
        };
        let mut lines = vec![format!(
            "{}: {} ({}: {}) · {}: {} ({}: {}) · {}: {}",
            LibText::Footprints.tr(lang),
            c.footprints,
            LibText::AltiumPads.tr(lang),
            c.pads,
            LibText::Symbols.tr(lang),
            c.symbols,
            LibText::AltiumPins.tr(lang),
            c.pins,
            LibText::AltiumConnections.tr(lang),
            c.connections
        )];
        for n in notes {
            let examples = if n.examples.is_empty() {
                String::new()
            } else {
                format!(" [{}]", n.examples.join(", "))
            };
            lines.push(format!(
                "{} {}: {}{examples}",
                n.note.code(),
                n.note.text(column(lang)),
                n.count
            ));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_typed_converts_nothing() {
        let mut form = AltiumForm::default();
        assert!(!form.ready());
        assert!(form.convert(&Limits::default()).is_none());
        assert!(form.error.is_none());
        assert!(form.report(Lang::Es).is_empty());
    }

    #[test]
    fn a_file_that_cannot_be_read_says_why() {
        let mut form = AltiumForm {
            footprints: "\"no-such-folder/x.PcbLib\"".to_owned(),
            ..AltiumForm::default()
        };
        assert!(form.ready());
        assert!(form.convert(&Limits::default()).is_none());
        assert!(form.error.unwrap().contains("PHOENIX-ALTIUM-010"));
    }

    #[test]
    fn the_library_to_save_never_names_a_file_that_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("part.PcbLib");
        assert_eq!(suggested_library(&input), dir.path().join("part.lbr"));
        std::fs::write(dir.path().join("part.lbr"), "x").unwrap();
        assert_eq!(suggested_library(&input), dir.path().join("part_2.lbr"));
    }
}
