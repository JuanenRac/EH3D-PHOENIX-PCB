// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-ulp/src/xml.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The functions of the language that read an XML text: `xmlelement`, `xmlelements`,
//! `xmlattribute`, `xmlattributes`, `xmltags` and `xmltext`. An element is addressed by the names
//! from the root down, separated by `/` (`eagle/drawing/layers`); the first element in the order of
//! the text answers the functions that give one. The empty path stands for the whole text, whose
//! one sub-element is the root. The parser is the bounded one of the board reader.

use eh3d_phoenix_eagle::xml::{parse, Element, Limits};

use crate::codes::{RUN_ARGUMENTS, RUN_MEMORY_LIMIT};
use crate::world::Fault;

/// The names of the functions.
pub const FUNCTIONS: &[&str] = &[
    "xmlattribute",
    "xmlattributes",
    "xmlelement",
    "xmlelements",
    "xmltags",
    "xmltext",
];

/// Deepest nesting of a text that a program reads.
const MAX_DEPTH: usize = 64;
/// Most elements of a text that a program reads.
const MAX_NODES: usize = 100_000;

/// A text read into its tree, with no root when the program gave an empty text.
pub fn read(text: &str, max_bytes: usize, max_memory: usize) -> Result<Option<Element>, Fault> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let limits = Limits {
        max_bytes,
        max_depth: MAX_DEPTH,
        max_nodes: MAX_NODES,
        max_memory_bytes: max_memory,
    };
    parse(text, &limits).map(Some).map_err(|e| {
        let text = e.to_string();
        let code = if text.starts_with("limit") {
            RUN_MEMORY_LIMIT
        } else {
            RUN_ARGUMENTS
        };
        (code, text)
    })
}

/// The elements that a path names, in the order of the text.
pub fn find<'a>(root: &'a Element, path: &str) -> Vec<&'a Element> {
    let mut names = path.split('/').filter(|n| !n.is_empty());
    let Some(first) = names.next() else {
        return vec![root];
    };
    let mut found: Vec<&Element> = if root.name == first {
        vec![root]
    } else {
        Vec::new()
    };
    for name in names {
        found = found
            .into_iter()
            .flat_map(|e| e.children.iter().filter(|c| c.name == name))
            .collect();
    }
    found
}

/// The text of an element and of the elements inside it, its own first.
pub fn text_of(element: &Element) -> String {
    let mut all = element.text.clone();
    for child in &element.children {
        all.push_str(&text_of(child));
    }
    all
}

/// The names of the sub-elements of the first element of a path; for the empty path, the root.
pub fn tags(root: &Element, path: &str) -> Vec<String> {
    if path.split('/').all(str::is_empty) {
        return vec![root.name.clone()];
    }
    match find(root, path).first() {
        Some(e) => e.children.iter().map(|c| c.name.clone()).collect(),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = r#"<?xml version="1.0"?>
<job name="a &amp; b"><layer n="1">Top</layer><layer n="16">Bottom</layer><out><file>x.gbr</file></out></job>"#;

    fn tree() -> Element {
        read(TEXT, 10_000, 1_000_000).unwrap().unwrap()
    }

    #[test]
    fn a_path_names_elements_from_the_root() {
        let root = tree();
        assert_eq!(find(&root, "job/layer").len(), 2);
        assert_eq!(find(&root, "/job/out/file/")[0].text, "x.gbr");
        assert!(find(&root, "other/layer").is_empty());
        assert!(find(&root, "job/none").is_empty());
        assert_eq!(find(&root, "")[0].name, "job");
        assert_eq!(root.attr("name"), Some("a & b"));
    }

    #[test]
    fn the_tags_and_the_text_go_down_the_tree() {
        let root = tree();
        assert_eq!(tags(&root, ""), ["job"]);
        assert_eq!(tags(&root, "job"), ["layer", "layer", "out"]);
        assert_eq!(text_of(find(&root, "job/out")[0]).trim(), "x.gbr");
    }

    #[test]
    fn a_text_that_is_not_xml_is_an_error_and_an_empty_one_has_no_root() {
        assert!(read("  ", 100, 1000).unwrap().is_none());
        assert_eq!(read("<a>", 100, 100_000).unwrap_err().0, RUN_ARGUMENTS);
        assert_eq!(read("<a></a>", 3, 100_000).unwrap_err().0, RUN_MEMORY_LIMIT);
    }
}
