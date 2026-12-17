// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-eagle-deep/src/relink.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Replace and relink: the footprints (`package`) of the copy of the libraries that a board of
//! EAGLE carries, and the symbols of the one that a schematic carries, are replaced by the item of
//! the same name in a master library, and every placed part stays where it is and keeps its name,
//! its value and its nets.
//!
//! An item is replaced only when it holds together afterwards: every pad that a net of the board
//! uses (`contactref`) must exist, by name, in the new footprint, and every pin that a symbol of
//! the old copy has must exist in the new one. An item that would lose a pad or a pin is left as it
//! was and named. Nothing else of the file is touched: what is outside the items stays as the tree
//! read it. The checks of the rules before and after belong to the caller, who has the board model
//! (`phoenix relink`): this module only changes the tree.

use eh3d_phoenix_eagle::xml::Element;

/// What kind of file is relinked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelinkKind {
    /// A board: the footprints of its embedded libraries.
    Board,
    /// A schematic: the symbols of its embedded libraries.
    Schematic,
}

/// One item that was looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelinkItem {
    /// The library of the file that holds it.
    pub library: String,
    /// The name of the footprint or symbol.
    pub name: String,
    /// Whether it was replaced.
    pub replaced: bool,
    /// Why it was not, or what the replacement changes.
    pub detail: String,
}

/// What a relink did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Relinked {
    /// The items that have a master of the same name, in the order of the file.
    pub items: Vec<RelinkItem>,
    /// How many items of the file have no master of that name (they stay as they are).
    pub without_master: usize,
}

impl Relinked {
    /// How many items were replaced.
    pub fn replaced(&self) -> usize {
        self.items.iter().filter(|i| i.replaced).count()
    }

    /// How many items have a master and were refused.
    pub fn refused(&self) -> usize {
        self.items.len() - self.replaced()
    }
}

fn names_of(item: &Element, tags: &[&str], key: &str) -> Vec<String> {
    let mut out: Vec<String> = item
        .children
        .iter()
        .filter(|c| tags.contains(&c.name.as_str()))
        .filter_map(|c| c.attr(key))
        .map(str::to_owned)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The names of the pads of the elements (placed parts) of the board that use the footprint
/// `package` of the library `library`, as the nets name them.
fn used_pads(board: &Element, library: &str, package: &str) -> Vec<String> {
    let Some(elements) = board.child("elements") else {
        return Vec::new();
    };
    let users: Vec<&str> = elements
        .children_named("element")
        .filter(|e| e.attr("library") == Some(library) && e.attr("package") == Some(package))
        .filter_map(|e| e.attr("name"))
        .collect();
    let mut out: Vec<String> = Vec::new();
    if let Some(signals) = board.child("signals") {
        for signal in signals.children_named("signal") {
            for contact in signal.children_named("contactref") {
                if contact.attr("element").is_some_and(|e| users.contains(&e)) {
                    if let Some(pad) = contact.attr("pad") {
                        out.push(pad.to_owned());
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The library element of a master file: `eagle/drawing/library`.
fn master_library(master: &Element) -> Option<&Element> {
    master.child("drawing")?.child("library")
}

fn find_item<'a>(
    library: &'a Element,
    group: &str,
    tag: &'a str,
    name: &str,
) -> Option<&'a Element> {
    library
        .child(group)?
        .children_named(tag)
        .find(|i| i.attr("name") == Some(name))
}

/// Replaces, in the file `file` (the root `eagle` of a board or a schematic), the items that the
/// master library `master` (the root `eagle` of a `.lbr`) has under the same name. `only` limits
/// the libraries of the file to the one of that name.
pub fn relink(
    file: &mut Element,
    master: &Element,
    kind: RelinkKind,
    only: Option<&str>,
) -> Relinked {
    let mut done = Relinked::default();
    let Some(master) = master_library(master) else {
        return done;
    };
    let (group, tag, holder) = match kind {
        RelinkKind::Board => ("packages", "package", "board"),
        RelinkKind::Schematic => ("symbols", "symbol", "schematic"),
    };
    let Some(drawing) = file.children.iter_mut().find(|c| c.name == "drawing") else {
        return done;
    };
    let Some(holder) = drawing.children.iter_mut().find(|c| c.name == holder) else {
        return done;
    };
    // the parts of the board that the footprints are looked up from, read before the libraries
    // are borrowed to be changed
    let board_view = Element {
        name: holder.name.clone(),
        children: holder
            .children
            .iter()
            .filter(|c| c.name == "elements" || c.name == "signals")
            .cloned()
            .collect(),
        ..Element::default()
    };
    let Some(libraries) = holder.children.iter_mut().find(|c| c.name == "libraries") else {
        return done;
    };
    for library in libraries
        .children
        .iter_mut()
        .filter(|c| c.name == "library")
    {
        let library_name = library.attr("name").unwrap_or_default().to_owned();
        if only.is_some_and(|o| o != library_name) {
            continue;
        }
        let Some(items) = library.children.iter_mut().find(|c| c.name == group) else {
            continue;
        };
        for slot in items.children.iter_mut().filter(|c| c.name == tag) {
            let name = slot.attr("name").unwrap_or_default().to_owned();
            let Some(new) = find_item(master, group, tag, &name) else {
                done.without_master += 1;
                continue;
            };
            let (old_names, new_names, needed) = match kind {
                RelinkKind::Board => (
                    names_of(slot, &["pad", "smd"], "name"),
                    names_of(new, &["pad", "smd"], "name"),
                    used_pads(&board_view, &library_name, &name),
                ),
                RelinkKind::Schematic => {
                    let old = names_of(slot, &["pin"], "name");
                    (old.clone(), names_of(new, &["pin"], "name"), old)
                }
            };
            let missing: Vec<&String> = needed.iter().filter(|n| !new_names.contains(n)).collect();
            let what = match kind {
                RelinkKind::Board => "pad",
                RelinkKind::Schematic => "pin",
            };
            if !missing.is_empty() {
                done.items.push(RelinkItem {
                    library: library_name.clone(),
                    name,
                    replaced: false,
                    detail: format!(
                        "the master has no {what} {}",
                        missing
                            .iter()
                            .map(|m| m.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                });
                continue;
            }
            let same = *slot == *new;
            let added = new_names.iter().filter(|n| !old_names.contains(n)).count();
            *slot = new.clone();
            done.items.push(RelinkItem {
                library: library_name.clone(),
                name,
                replaced: true,
                detail: if same {
                    "the same as the master".to_owned()
                } else {
                    format!(
                        "{} {what}s before, {} after",
                        old_names.len(),
                        old_names.len() + added
                    )
                },
            });
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use eh3d_phoenix_eagle::xml::{parse, Limits};

    const BOARD: &str = r#"<eagle version="9.6.2"><drawing><board>
<plain/>
<libraries><library name="l"><packages>
<package name="P1"><smd name="1" x="0" y="0" dx="1" dy="1" layer="1"/><smd name="2" x="2" y="0" dx="1" dy="1" layer="1"/></package>
<package name="P2"><smd name="A" x="0" y="0" dx="1" dy="1" layer="1"/><smd name="B" x="2" y="0" dx="1" dy="1" layer="1"/></package>
<package name="ONLY_HERE"><smd name="1" x="0" y="0" dx="1" dy="1" layer="1"/></package>
</packages></library></libraries>
<elements><element name="R1" library="l" package="P1" value="1k" x="5" y="5"/><element name="U1" library="l" package="P2" value="" x="9" y="9"/></elements>
<signals><signal name="N"><contactref element="R1" pad="1"/><contactref element="U1" pad="A"/></signal><signal name="M"><contactref element="R1" pad="2"/><contactref element="U1" pad="B"/></signal></signals>
</board></drawing></eagle>"#;

    const MASTER: &str = r#"<eagle version="9.6.2"><drawing><library><packages>
<package name="P1"><smd name="1" x="0" y="0" dx="2" dy="1" layer="1"/><smd name="2" x="3" y="0" dx="2" dy="1" layer="1"/></package>
<package name="P2"><smd name="A" x="0" y="0" dx="1" dy="1" layer="1"/></package>
<package name="NOT_IN_FILE"><smd name="1" x="0" y="0" dx="1" dy="1" layer="1"/></package>
</packages></library></drawing></eagle>"#;

    fn tree(text: &str) -> Element {
        parse(text, &Limits::default()).unwrap()
    }

    #[test]
    fn a_footprint_is_replaced_and_the_parts_stay_where_they_are() {
        let mut board = tree(BOARD);
        let before = board.clone();
        let done = relink(&mut board, &tree(MASTER), RelinkKind::Board, None);
        assert_eq!(
            (done.replaced(), done.refused(), done.without_master),
            (1, 1, 1)
        );
        let p1 = &done.items[0];
        assert!((p1.name.as_str(), p1.replaced) == ("P1", true), "{p1:?}");
        let text = board.to_xml();
        assert!(text.contains("dx=\"2\""), "the new shape is in the file");
        // the elements and the nets are as they were
        let place = |e: &Element| {
            e.child("drawing")
                .unwrap()
                .child("board")
                .unwrap()
                .child("elements")
                .cloned()
        };
        assert_eq!(place(&board), place(&before));
        let signals = |e: &Element| {
            e.child("drawing")
                .unwrap()
                .child("board")
                .unwrap()
                .child("signals")
                .cloned()
        };
        assert_eq!(signals(&board), signals(&before));
    }

    #[test]
    fn a_footprint_that_would_lose_a_pad_in_use_is_left_as_it_was() {
        let mut board = tree(BOARD);
        let done = relink(&mut board, &tree(MASTER), RelinkKind::Board, None);
        let p2 = done.items.iter().find(|i| i.name == "P2").unwrap();
        assert!(!p2.replaced);
        assert!(p2.detail.contains("no pad B"), "{}", p2.detail);
        let drawing = board.child("drawing").unwrap().child("board").unwrap();
        let lib = drawing
            .child("libraries")
            .unwrap()
            .child("library")
            .unwrap();
        let packages = lib.child("packages").unwrap();
        let p2 = packages
            .children_named("package")
            .find(|p| p.attr("name") == Some("P2"))
            .unwrap();
        assert_eq!(p2.children.len(), 2);
    }

    #[test]
    fn a_library_of_another_name_is_not_touched() {
        let mut board = tree(BOARD);
        let done = relink(&mut board, &tree(MASTER), RelinkKind::Board, Some("other"));
        assert!(done.items.is_empty());
        assert_eq!(board, tree(BOARD));
    }

    #[test]
    fn a_symbol_is_replaced_when_it_keeps_its_pins() {
        let schematic = r#"<eagle><drawing><schematic><libraries><library name="l"><symbols>
<symbol name="S1"><pin name="A" x="0" y="0"/><pin name="B" x="5" y="0"/></symbol>
<symbol name="S2"><pin name="A" x="0" y="0"/><pin name="B" x="5" y="0"/></symbol>
</symbols></library></libraries></schematic></drawing></eagle>"#;
        let master = r#"<eagle><drawing><library><symbols>
<symbol name="S1"><pin name="A" x="0" y="0"/><pin name="B" x="7" y="0"/><pin name="C" x="9" y="0"/></symbol>
<symbol name="S2"><pin name="A" x="0" y="0"/></symbol>
</symbols></library></drawing></eagle>"#;
        let mut file = tree(schematic);
        let done = relink(&mut file, &tree(master), RelinkKind::Schematic, None);
        assert_eq!((done.replaced(), done.refused()), (1, 1));
        assert!(file.to_xml().contains("x=\"7\""));
        assert!(done.items[1].detail.contains("no pin B"));
    }

    #[test]
    fn a_file_without_what_it_needs_is_not_changed() {
        let mut other = tree("<eagle><drawing><library/></drawing></eagle>");
        let done = relink(&mut other, &tree(MASTER), RelinkKind::Board, None);
        assert_eq!(done, Relinked::default());
        let mut board = tree(BOARD);
        let done = relink(&mut board, &tree("<eagle/>"), RelinkKind::Board, None);
        assert_eq!(done, Relinked::default());
    }
}
