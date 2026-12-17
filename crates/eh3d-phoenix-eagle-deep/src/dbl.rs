// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-deep/src/dbl.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The design blocks of EAGLE (`.dbl`): an XML file whose root `eagle` holds one `designblock`
//! with a description, a list of attributes (`name` and `value`) and `drawings`; each `drawing`
//! holds the settings, the grid and the layers of an ordinary file and a `schematic`, a `board` or
//! both.
//!
//! The block is read as a tree, counted, and split into the ordinary files it is made of: for each
//! drawing a schematic file (`.sch`) and a board file (`.brd`) that the readers of the other
//! formats take as they are. Nothing is converted: the elements are copied as they were read, and
//! what the block holds besides (the description and the attributes) is told apart. The form is
//! written from files with the shape described above and has not been compared with the blocks of
//! other versions.

use eh3d_phoenix_eagle::xml::{parse, write_document, Element, Limits};

use crate::codes::{DeepError, DESIGN_BLOCK_INVALID, NOT_EAGLE_FILE};

/// The most drawings of a block that are looked at.
pub const MAX_DRAWINGS: usize = 256;

/// What one drawing of a block holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockDrawing {
    /// The number of layers it declares.
    pub layers: usize,
    /// The number of parts of its schematic, when it has one.
    pub parts: Option<usize>,
    /// The number of sheets of its schematic, when it has one.
    pub sheets: Option<usize>,
    /// Whether it holds a board.
    pub has_board: bool,
    /// The number of elements (placed parts) of its board.
    pub elements: usize,
    /// The number of signals of its board.
    pub signals: usize,
}

impl BlockDrawing {
    /// Whether it holds a schematic.
    pub fn has_schematic(&self) -> bool {
        self.parts.is_some()
    }
}

/// A design block read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesignBlock {
    /// The version of EAGLE that wrote it.
    pub version: String,
    /// The description.
    pub description: String,
    /// The attributes, in order.
    pub attributes: Vec<(String, String)>,
    /// What each drawing holds, in order.
    pub drawings: Vec<BlockDrawing>,
    root: Element,
}

fn invalid(detail: impl Into<String>) -> DeepError {
    DeepError::new(DESIGN_BLOCK_INVALID, detail)
}

fn drawing_of(element: &Element) -> BlockDrawing {
    let schematic = element.child("schematic");
    let board = element.child("board");
    BlockDrawing {
        layers: element
            .child("layers")
            .map_or(0, |l| l.children_named("layer").count()),
        parts: schematic.map(|s| s.child("parts").map_or(0, |p| p.children.len())),
        sheets: schematic.map(|s| s.child("sheets").map_or(0, |p| p.children.len())),
        has_board: board.is_some(),
        elements: board
            .and_then(|b| b.child("elements"))
            .map_or(0, |e| e.children.len()),
        signals: board
            .and_then(|b| b.child("signals"))
            .map_or(0, |e| e.children.len()),
    }
}

impl DesignBlock {
    /// Reads a block.
    pub fn parse(text: &str) -> Result<DesignBlock, DeepError> {
        let root = parse(text, &Limits::default())
            .map_err(|e| DeepError::new(NOT_EAGLE_FILE, e.to_string()))?;
        if root.name != "eagle" {
            return Err(invalid(format!("the root is {}, not eagle", root.name)));
        }
        let block = root
            .child("designblock")
            .ok_or_else(|| invalid("there is no designblock element"))?;
        let holder = block
            .child("drawings")
            .ok_or_else(|| invalid("the block has no drawings"))?;
        let drawings: Vec<&Element> = holder.children_named("drawing").collect();
        if drawings.is_empty() {
            return Err(invalid("the block has no drawing"));
        }
        if drawings.len() > MAX_DRAWINGS {
            return Err(invalid(format!(
                "the block has {} drawings, the limit is {MAX_DRAWINGS}",
                drawings.len()
            )));
        }
        let attributes = block
            .child("attributes")
            .map(|a| {
                a.children_named("attribute")
                    .map(|n| {
                        (
                            n.attr("name").unwrap_or_default().to_owned(),
                            n.attr("value").unwrap_or_default().to_owned(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(DesignBlock {
            version: root.attr("version").unwrap_or_default().to_owned(),
            description: block
                .child("description")
                .map(|d| d.text.trim().to_owned())
                .unwrap_or_default(),
            attributes,
            drawings: drawings.iter().map(|d| drawing_of(d)).collect(),
            root,
        })
    }

    /// The value of the attribute `name` (the first one of that name).
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    fn drawing(&self, index: usize) -> Option<&Element> {
        self.root
            .child("designblock")?
            .child("drawings")?
            .children_named("drawing")
            .nth(index)
    }

    /// The schematic of drawing `index` as the text of an ordinary `.sch` file: the drawing
    /// without its board. `None` when the drawing has no schematic.
    pub fn schematic_file(&self, index: usize) -> Option<String> {
        self.split(index, "schematic", "board")
    }

    /// The board of drawing `index` as the text of an ordinary `.brd` file: the drawing without
    /// its schematic. `None` when the drawing has no board.
    pub fn board_file(&self, index: usize) -> Option<String> {
        self.split(index, "board", "schematic")
    }

    fn split(&self, index: usize, keep: &str, drop: &str) -> Option<String> {
        let drawing = self.drawing(index)?;
        drawing.child(keep)?;
        let mut copy = drawing.clone();
        copy.children.retain(|c| c.name != drop);
        let mut file = Element {
            name: "eagle".to_owned(),
            attrs: vec![("version".to_owned(), self.version.clone())],
            ..Element::default()
        };
        file.children.push(copy);
        Some(write_document(&file))
    }

    /// The report: one line each for the version, the description, every attribute and every
    /// drawing.
    pub fn to_text(&self) -> String {
        let mut out = format!(
            "design block, EAGLE version {}, {} drawing(s)\n",
            self.version,
            self.drawings.len()
        );
        if !self.description.is_empty() {
            out.push_str(&format!("description: {}\n", self.description));
        }
        for (name, value) in &self.attributes {
            out.push_str(&format!("attribute {name} = {value}\n"));
        }
        for (i, d) in self.drawings.iter().enumerate() {
            out.push_str(&format!("drawing {}: {} layers", i + 1, d.layers));
            if let (Some(parts), Some(sheets)) = (d.parts, d.sheets) {
                out.push_str(&format!(", schematic of {parts} parts on {sheets} sheets"));
            }
            if d.has_board {
                out.push_str(&format!(
                    ", board of {} elements and {} signals",
                    d.elements, d.signals
                ));
            }
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE eagle SYSTEM "eagle.dtd">
<eagle version="9.5.2">
<designblock>
<description>A power stage</description>
<attributes>
<attribute name="LAYERS" value="2: 1, 16"/>
<attribute name="BOARDSIZE" value="10 x 20 mm"/>
</attributes>
<drawings>
<drawing>
<settings><setting alwaysvectorfont="no"/></settings>
<grid distance="12.5" unitdist="mil" unit="mil" style="lines" multiple="1" display="no" altdistance="0.01" altunitdist="inch" altunit="inch"/>
<layers>
<layer number="1" name="Top" color="4" fill="1" visible="no" active="no"/>
<layer number="16" name="Bottom" color="1" fill="1" visible="no" active="no"/>
</layers>
<schematic>
<libraries/>
<parts><part name="R1" library="l" deviceset="R" device="" value="1k"/><part name="R2" library="l" deviceset="R" device="" value="2k"/></parts>
<sheets><sheet><plain/><instances/><nets/></sheet></sheets>
</schematic>
<board>
<plain><wire x1="0" y1="0" x2="10" y2="0" width="0" layer="20"/></plain>
<libraries/>
<elements><element name="R1" library="l" package="P" value="1k" x="1" y="2"/></elements>
<signals><signal name="GND"/><signal name="VCC"/></signals>
</board>
</drawing>
</drawings>
</designblock>
</eagle>"#;

    #[test]
    fn a_block_is_read_and_counted() {
        let block = DesignBlock::parse(BLOCK).unwrap();
        assert_eq!(block.version, "9.5.2");
        assert_eq!(block.description, "A power stage");
        assert_eq!(block.attribute("BOARDSIZE"), Some("10 x 20 mm"));
        assert_eq!(block.attribute("NOPE"), None);
        let d = &block.drawings[0];
        assert_eq!((d.layers, d.parts, d.sheets), (2, Some(2), Some(1)));
        assert!(d.has_board && d.has_schematic());
        assert_eq!((d.elements, d.signals), (1, 2));
        assert!(block
            .to_text()
            .contains("board of 1 elements and 2 signals"));
    }

    #[test]
    fn the_block_is_split_into_ordinary_files_that_read_back() {
        let block = DesignBlock::parse(BLOCK).unwrap();
        let sch = block.schematic_file(0).unwrap();
        let brd = block.board_file(0).unwrap();
        assert!(sch.contains("<schematic>") && !sch.contains("<board>"));
        assert!(brd.contains("<board>") && !brd.contains("<schematic>"));
        let again = parse(&brd, &Limits::default()).unwrap();
        assert_eq!(again.name, "eagle");
        assert_eq!(
            again
                .child("drawing")
                .unwrap()
                .child("layers")
                .unwrap()
                .children
                .len(),
            2
        );
        assert!(block.board_file(1).is_none());
    }

    #[test]
    fn what_is_not_a_block_is_refused() {
        for text in [
            "<eagle version=\"9\"><drawing/></eagle>",
            "<eagle><designblock/></eagle>",
            "<eagle><designblock><drawings/></designblock></eagle>",
            "<library/>",
            "not xml",
        ] {
            assert!(DesignBlock::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_block_with_a_board_only_has_no_schematic_file() {
        let text = BLOCK
            .replace("<schematic>", "<x>")
            .replace("</schematic>", "</x>");
        let block = DesignBlock::parse(&text).unwrap();
        assert!(!block.drawings[0].has_schematic());
        assert!(block.schematic_file(0).is_none());
    }
}
