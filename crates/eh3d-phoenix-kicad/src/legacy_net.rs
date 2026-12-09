// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/legacy_net.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Netlists of KiCad: a `.net` file written as an s-expression,
//! `(export (version D) (design ...) (components (comp ...)) (nets (net (code 1) (name "GND")
//! (node (ref R1) (pin 1)))))`, read as data for review (the parts and the nets as the file lists
//! them), not into the design model.
//!
//! The file is read with the bounded s-expression reader of this crate, so its size, its depth,
//! its number of nodes and the length of a text are limited; the number of components and of
//! nodes is limited too (`legacy_max_components` and `max_items`), and the text must be UTF-8.
//! What is read of a component is its reference, value, footprint, the library and the name of its
//! symbol (`libsource`), the sheet it is on (`sheetpath`) and its timestamp; of a net, its code,
//! its name and its nodes (reference and pin, with the name and the type of the pin when the file
//! gives them). The parts of the libraries (`libparts`) and the libraries are counted. A node that
//! names a reference that no component has, two components with one reference and a net code that
//! is not a number are findings; any other child of `export` is counted under its name.
//!
//! The older netlist that is not an s-expression (`# EESchema Netlist Version 1.1`) is not read.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::KicadError;
use crate::legacy_text::{over, strict_text, Notes};
use crate::settings::KicadSettings;
use crate::sexpr::{parse, Node};

/// A component of the netlist.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetComponent {
    /// The reference (`R1`).
    pub reference: String,
    /// The value (`10k`).
    pub value: String,
    /// The footprint assigned, empty when none is.
    pub footprint: String,
    /// The library of the symbol.
    pub library: String,
    /// The name of the symbol in its library.
    pub part: String,
    /// The path of the sheet the component is on (`/`, `/power/`).
    pub sheet: String,
    /// The timestamp that names the component.
    pub timestamp: String,
    /// The line of the component in the file.
    pub line: u32,
}

/// A node of a net: one pin of one component.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetNode {
    /// The reference of the component.
    pub reference: String,
    /// The number of the pin.
    pub pin: String,
    /// The name of the pin, empty when the file gives none.
    pub pin_function: String,
    /// The electrical type of the pin, empty when the file gives none.
    pub pin_type: String,
}

/// A net of the netlist.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Net {
    /// The code of the net.
    pub code: u32,
    /// The name (`GND`, `Net-(R1-Pad1)`).
    pub name: String,
    /// The pins on it.
    pub nodes: Vec<NetNode>,
    /// The line of the net in the file.
    pub line: u32,
}

/// A netlist read from a `.net` file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LegacyNetlist {
    /// The version of the format (`D`, `E`).
    pub version: String,
    /// The schematic the list was made from.
    pub source: String,
    /// The date the file says.
    pub date: String,
    /// The program that wrote it.
    pub tool: String,
    /// The components.
    pub components: Vec<NetComponent>,
    /// The nets.
    pub nets: Vec<Net>,
    /// The parts of the libraries that the file lists.
    pub libparts: usize,
    /// The libraries that the file lists.
    pub libraries: usize,
    /// What was wrong in the file, in order.
    pub findings: Vec<KicadError>,
    /// The findings that were not listed because of `max_diagnostics`.
    pub suppressed: usize,
    /// The children of `export` that are not known, by name.
    pub ignored: BTreeMap<String, usize>,
}

impl LegacyNetlist {
    /// The number of nodes of all the nets.
    pub fn node_count(&self) -> usize {
        self.nets.iter().map(|n| n.nodes.len()).sum()
    }

    /// The component with a reference.
    pub fn component(&self, reference: &str) -> Option<&NetComponent> {
        self.components.iter().find(|c| c.reference == reference)
    }

    /// The net with a name.
    pub fn net(&self, name: &str) -> Option<&Net> {
        self.nets.iter().find(|n| n.name == name)
    }
}

fn text_of(node: &Node, name: &str) -> String {
    node.child(name)
        .and_then(|n| n.arg_text(0))
        .unwrap_or("")
        .to_owned()
}

fn read_component(node: &Node) -> NetComponent {
    let source = node.child("libsource");
    NetComponent {
        reference: text_of(node, "ref"),
        value: text_of(node, "value"),
        footprint: text_of(node, "footprint"),
        library: source.map(|s| text_of(s, "lib")).unwrap_or_default(),
        part: source.map(|s| text_of(s, "part")).unwrap_or_default(),
        sheet: node
            .child("sheetpath")
            .map(|s| text_of(s, "names"))
            .unwrap_or_default(),
        timestamp: text_of(node, "tstamp"),
        line: node.line,
    }
}

/// Reads a netlist of KiCad (`.net`, an s-expression `(export ...)`).
pub fn read_legacy_netlist(
    bytes: &[u8],
    settings: &KicadSettings,
) -> Result<LegacyNetlist, KicadError> {
    let text = strict_text(bytes, settings)?;
    if text.trim_start().starts_with("# EESchema Netlist") {
        return Err(KicadError::NotKicad {
            expected: "a netlist written as an s-expression, `(export ...)`".to_owned(),
            found: "the older text netlist (`# EESchema Netlist Version`), which is not read"
                .to_owned(),
        });
    }
    let root = parse(text, settings)?;
    if root.head() != Some("export") {
        return Err(KicadError::NotKicad {
            expected: "a netlist of KiCad, `(export ...)`".to_owned(),
            found: match root.head() {
                Some(head) => format!(
                    "a list called `{}`",
                    head.chars().take(40).collect::<String>()
                ),
                None => "a list with no name".to_owned(),
            },
        });
    }
    let mut notes = Notes::new(settings);
    let mut out = LegacyNetlist {
        version: text_of(&root, "version"),
        ..LegacyNetlist::default()
    };
    if let Some(design) = root.child("design") {
        out.source = text_of(design, "source");
        out.date = text_of(design, "date");
        out.tool = text_of(design, "tool");
    }
    if out.version.is_empty() {
        notes.add(KicadError::MissingReference {
            what: "the netlist declares no (version ...)".to_owned(),
            line: root.line as usize,
        });
    }
    let mut seen_components = false;
    let mut seen_nets = false;
    for child in root.args() {
        let Some(name) = child.head() else {
            notes.ignore("(item that is not a list)");
            continue;
        };
        match name {
            "version" | "design" => {}
            "components" => {
                seen_components = true;
                for comp in child.children("comp") {
                    if out.components.len() >= settings.legacy_max_components {
                        return Err(over(
                            "the number of components",
                            out.components.len() + 1,
                            settings.legacy_max_components,
                            comp.line as usize,
                        ));
                    }
                    let c = read_component(comp);
                    if c.reference.is_empty() {
                        notes.invalid(comp.line as usize, "component", "it has no (ref ...)");
                    }
                    out.components.push(c);
                }
            }
            "libparts" => out.libparts = child.children("libpart").count(),
            "libraries" => out.libraries = child.children("library").count(),
            "nets" => {
                seen_nets = true;
                let mut nodes_total = 0usize;
                for net in child.children("net") {
                    if out.nets.len() >= settings.max_items {
                        return Err(over(
                            "the number of nets",
                            out.nets.len() + 1,
                            settings.max_items,
                            net.line as usize,
                        ));
                    }
                    let code_text = text_of(net, "code");
                    let code = code_text.parse::<u32>().unwrap_or_else(|_| {
                        notes.invalid(net.line as usize, "net code", "not a whole number");
                        0
                    });
                    let mut n = Net {
                        code,
                        name: text_of(net, "name"),
                        nodes: Vec::new(),
                        line: net.line,
                    };
                    for node in net.children("node") {
                        nodes_total += 1;
                        if nodes_total > settings.max_items {
                            return Err(over(
                                "the number of nodes",
                                nodes_total,
                                settings.max_items,
                                node.line as usize,
                            ));
                        }
                        n.nodes.push(NetNode {
                            reference: text_of(node, "ref"),
                            pin: text_of(node, "pin"),
                            pin_function: text_of(node, "pinfunction"),
                            pin_type: text_of(node, "pintype"),
                        });
                    }
                    out.nets.push(n);
                }
            }
            other => notes.ignore(other),
        }
    }
    if !seen_components {
        notes.add(KicadError::MissingReference {
            what: "the netlist has no (components ...)".to_owned(),
            line: root.line as usize,
        });
    }
    if !seen_nets {
        notes.add(KicadError::MissingReference {
            what: "the netlist has no (nets ...)".to_owned(),
            line: root.line as usize,
        });
    }
    let mut references: BTreeSet<&str> = BTreeSet::new();
    for c in &out.components {
        if !c.reference.is_empty() && !references.insert(c.reference.as_str()) {
            notes.invalid(
                c.line as usize,
                "component",
                &format!(
                    "the reference `{}` is used by more than one component",
                    c.reference.chars().take(40).collect::<String>()
                ),
            );
        }
    }
    let mut missing: BTreeSet<&str> = BTreeSet::new();
    for net in &out.nets {
        for node in &net.nodes {
            if !references.contains(node.reference.as_str())
                && missing.insert(node.reference.as_str())
            {
                notes.add(KicadError::MissingReference {
                    what: format!(
                        "net `{}` names the component `{}`, which the netlist does not list",
                        net.name.chars().take(40).collect::<String>(),
                        node.reference.chars().take(40).collect::<String>()
                    ),
                    line: net.line as usize,
                });
            }
        }
    }
    out.findings = notes.findings;
    out.suppressed = notes.suppressed;
    out.ignored = notes.ignored;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NET: &str = r#"(export (version D)
  (design
    (source /home/a/b/c.sch)
    (date "Mon 01 Jan 2000")
    (tool "Eeschema 5.1"))
  (components
    (comp (ref R1)
      (value 10k)
      (footprint Resistor_SMD:R_0603)
      (libsource (lib Device) (part R) (description "a \"resistor\""))
      (sheetpath (names /) (tstamps /))
      (tstamp 5A000001))
    (comp (ref "U 2")
      (value ATtiny)
      (libsource (lib mcu) (part ATtiny))
      (sheetpath (names /power/) (tstamps /5A/))
      (tstamp 5A000002)))
  (libparts
    (libpart (lib Device) (part R) (pins (pin (num 1) (name ~) (type passive)))))
  (libraries
    (library (logical Device) (uri /x/Device.lib)))
  (nets
    (net (code 1) (name "GND")
      (node (ref R1) (pin 1))
      (node (ref "U 2") (pin 4) (pinfunction GND) (pintype power_in)))
    (net (code 2) (name "Net-(R1-Pad2)")
      (node (ref R1) (pin 2)))))
"#;

    fn settings() -> KicadSettings {
        KicadSettings::default()
    }

    #[test]
    fn a_netlist_is_read_with_its_components_and_nets() {
        let n = read_legacy_netlist(NET.as_bytes(), &settings()).unwrap();
        assert_eq!(n.version, "D");
        assert_eq!(n.source, "/home/a/b/c.sch");
        assert_eq!(n.date, "Mon 01 Jan 2000");
        assert_eq!(n.tool, "Eeschema 5.1");
        assert_eq!(n.components.len(), 2);
        let r = n.component("R1").unwrap();
        assert_eq!(
            (
                r.value.as_str(),
                r.footprint.as_str(),
                r.library.as_str(),
                r.part.as_str()
            ),
            ("10k", "Resistor_SMD:R_0603", "Device", "R")
        );
        assert_eq!((r.sheet.as_str(), r.timestamp.as_str()), ("/", "5A000001"));
        let u = n.component("U 2").unwrap();
        assert_eq!((u.sheet.as_str(), u.footprint.as_str()), ("/power/", ""));
        assert_eq!(n.nets.len(), 2);
        let gnd = n.net("GND").unwrap();
        assert_eq!(gnd.code, 1);
        assert_eq!(gnd.nodes.len(), 2);
        assert_eq!(gnd.nodes[1].reference, "U 2");
        assert_eq!(
            (
                gnd.nodes[1].pin_function.as_str(),
                gnd.nodes[1].pin_type.as_str()
            ),
            ("GND", "power_in")
        );
        assert_eq!(n.node_count(), 3);
        assert_eq!((n.libparts, n.libraries), (1, 1));
        assert!(n.findings.is_empty(), "{:?}", n.findings);
        assert!(n.ignored.is_empty());
    }

    #[test]
    fn a_byte_order_mark_and_crlf_do_not_matter() {
        let text = format!("\u{feff}{}", NET.replace('\n', "\r\n"));
        let n = read_legacy_netlist(text.as_bytes(), &settings()).unwrap();
        assert_eq!(n.components.len(), 2);
        assert!(n.findings.is_empty());
    }

    #[test]
    fn a_node_of_a_missing_component_and_a_repeated_reference_are_findings() {
        let text = NET
            .replace(
                "(node (ref R1) (pin 2))",
                "(node (ref C9) (pin 2)) (node (ref C9) (pin 1))",
            )
            .replace(
                "(ref \"U 2\")\n      (value ATtiny)",
                "(ref R1)\n      (value ATtiny)",
            );
        let n = read_legacy_netlist(text.as_bytes(), &settings()).unwrap();
        let codes: Vec<&str> = n.findings.iter().map(KicadError::code).collect();
        // the repeated reference, then the missing component (named once)
        assert_eq!(
            codes,
            vec![
                "PHOENIX-KICAD-005",
                "PHOENIX-KICAD-008",
                "PHOENIX-KICAD-008"
            ]
        );
        assert!(n.findings[1].to_string().contains("U 2"));
        assert!(n.findings[2].to_string().contains("C9"));
    }

    #[test]
    fn a_net_code_that_is_not_a_number_and_a_component_without_a_reference_are_findings() {
        let text = NET
            .replace("(code 2)", "(code x)")
            .replace("(comp (ref R1)", "(comp (refx R1)");
        let n = read_legacy_netlist(text.as_bytes(), &settings()).unwrap();
        assert!(n.findings.len() >= 2);
        assert!(n
            .findings
            .iter()
            .any(|f| f.to_string().contains("net code")));
        assert!(n
            .findings
            .iter()
            .any(|f| f.to_string().contains("no (ref ...)")));
        assert_eq!(n.nets[1].code, 0);
    }

    #[test]
    fn unknown_children_are_counted_and_missing_sections_are_findings() {
        let n = read_legacy_netlist(
            b"(export (version E) (extra 1) (extra 2) \"loose\")",
            &settings(),
        )
        .unwrap();
        assert_eq!(n.ignored["extra"], 2);
        assert_eq!(n.ignored["(item that is not a list)"], 1);
        let codes: Vec<&str> = n.findings.iter().map(KicadError::code).collect();
        assert_eq!(codes, vec!["PHOENIX-KICAD-008", "PHOENIX-KICAD-008"]);
        let none = read_legacy_netlist(b"(export)", &settings()).unwrap();
        assert_eq!(none.findings.len(), 3);
    }

    #[test]
    fn the_wrong_kind_of_file_is_refused() {
        for (bytes, code) in [
            (&b"(kicad_pcb (version 20221018))"[..], "PHOENIX-KICAD-003"),
            (b"# EESchema Netlist Version 1.1\n(\n", "PHOENIX-KICAD-003"),
            (b"hello", "PHOENIX-KICAD-001"),
            (b"", "PHOENIX-KICAD-001"),
            (b"(export (version D)", "PHOENIX-KICAD-004"),
            (b"(export (version D)))", "PHOENIX-KICAD-001"),
            (b"((export))", "PHOENIX-KICAD-003"),
        ] {
            let e = read_legacy_netlist(bytes, &settings()).unwrap_err();
            assert_eq!(e.code(), code, "{}", String::from_utf8_lossy(bytes));
        }
    }

    #[test]
    fn utf16_and_latin1_are_refused() {
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(NET.encode_utf16().flat_map(u16::to_le_bytes));
        let latin1 = NET.replace("Mon", "M\u{f3}n");
        let latin1: Vec<u8> = latin1.chars().map(|c| c as u32 as u8).collect();
        for bytes in [&utf16[..], &latin1[..]] {
            assert_eq!(
                read_legacy_netlist(bytes, &settings()).unwrap_err().code(),
                "PHOENIX-KICAD-012"
            );
        }
    }

    #[test]
    fn a_file_cut_anywhere_never_panics_and_is_never_complete() {
        let full = NET.trim_end();
        let mut refused = 0;
        for cut in 0..full.len() {
            if !full.is_char_boundary(cut) {
                continue;
            }
            if read_legacy_netlist(&full.as_bytes()[..cut], &settings()).is_err() {
                refused += 1;
            } else {
                panic!("a cut at {cut} was accepted");
            }
        }
        assert!(refused > 200);
        assert!(read_legacy_netlist(full.as_bytes(), &settings()).is_ok());
    }

    #[test]
    fn the_limits_of_the_settings_are_hard() {
        let few = KicadSettings {
            legacy_max_components: 1,
            ..settings()
        };
        assert_eq!(
            read_legacy_netlist(NET.as_bytes(), &few)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let nets = KicadSettings {
            max_items: 1,
            ..settings()
        };
        assert_eq!(
            read_legacy_netlist(NET.as_bytes(), &nets)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let nodes = KicadSettings {
            max_items: 2,
            ..settings()
        };
        assert_eq!(
            read_legacy_netlist(NET.as_bytes(), &nodes)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let deep = KicadSettings {
            max_depth: 3,
            ..settings()
        };
        assert_eq!(
            read_legacy_netlist(NET.as_bytes(), &deep)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
        let size = KicadSettings {
            max_file_bytes: 100,
            ..settings()
        };
        assert_eq!(
            read_legacy_netlist(NET.as_bytes(), &size)
                .unwrap_err()
                .code(),
            "PHOENIX-KICAD-002"
        );
    }

    #[test]
    fn hostile_text_never_panics() {
        let mut state = 0xD1B5_4A32_D192_ED03u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..2000 {
            let mut bytes = NET.as_bytes().to_vec();
            for _ in 0..(1 + next() % 4) {
                let at = (next() as usize) % bytes.len();
                match next() % 3 {
                    0 => bytes[at] = b"()\" \n\\x1"[(next() % 8) as usize],
                    1 => {
                        bytes.remove(at);
                    }
                    _ => bytes.insert(at, (next() >> 24) as u8),
                }
            }
            let _ = read_legacy_netlist(&bytes, &settings());
        }
    }
}
