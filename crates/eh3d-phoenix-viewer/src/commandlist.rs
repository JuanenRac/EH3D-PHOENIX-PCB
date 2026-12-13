// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/commandlist.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands of `phoenix` as the window offers them, without a screen: the list read from what
//! `phoenix help` writes, the arguments typed in one line cut into words, and the commands that the
//! lists of the ribbon open.

/// The commands that write files for other programs and for manufacturing.
pub const EXPORT_COMMANDS: [&str; 10] = [
    "export",
    "fabpack",
    "bom",
    "pnp",
    "stencil",
    "kicad-export",
    "ipc2581",
    "dxf-export",
    "print",
    "assembly3d",
];

/// The commands that read the files of other programs.
pub const IMPORT_COMMANDS: [&str; 9] = [
    "eagle-import",
    "kicad-import",
    "kicad-legacy-import",
    "odb-import",
    "altium-import",
    "gerber-import",
    "dxf-import",
    "cam-import",
    "eagle-convert",
];

/// The commands that check what goes to manufacturing.
pub const FAB_COMMANDS: [&str; 5] = ["check", "gerber-check", "panel", "boarddiff", "testpoints"];

/// The commands that calculate and simulate.
pub const ANALYSIS_COMMANDS: [&str; 8] = [
    "stackup", "field2d", "si", "rf", "rfgen", "sim", "thermal", "lengths",
];

/// Commands that the window does not offer: it is already what they open.
const NOT_OFFERED: [&str; 2] = ["help", "view"];

/// One command: the word that follows `phoenix` and what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The word of the command.
    pub name: String,
    /// What it does, in the language that was asked for.
    pub summary: String,
}

/// The commands that the listing of `phoenix help` names: the lines indented by two spaces that
/// hold a word, at least two spaces and its summary.
pub fn parse_listing(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("  ")?;
            let (name, summary) = rest.split_once("  ")?;
            let word = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
            let is_command = name.starts_with(|c: char| c.is_ascii_lowercase())
                && name.chars().all(word)
                && !NOT_OFFERED.contains(&name);
            is_command.then(|| Entry {
                name: name.to_string(),
                summary: summary.trim().to_string(),
            })
        })
        .collect()
}

/// The words of a line of arguments: spaces separate them and double quotes keep a word with
/// spaces whole. Nothing else is special (a backslash is a letter, as in the paths of Windows).
/// A quote that is not closed gives nothing.
pub fn split_arguments(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    for c in line.chars() {
        if c == '"' {
            quoted = !quoted;
            word.get_or_insert_with(String::new);
        } else if c.is_whitespace() && !quoted {
            words.extend(word.take());
        } else {
            word.get_or_insert_with(String::new).push(c);
        }
    }
    words.extend(word);
    (!quoted).then_some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_listing_gives_the_commands_and_nothing_else() {
        let text = "Title of the help\n\nTopics:\n  schematic, board, rf\n\nCommands:\n  check         the rules of a board\n  kicad-export  write the files\n  view          a window\n  help          this listing\n\nMore words.\n";
        let found = parse_listing(text);
        let names: Vec<&str> = found.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["check", "kicad-export"]);
        assert_eq!(found[0].summary, "the rules of a board");
    }

    #[test]
    fn a_line_of_arguments_is_cut_at_spaces_and_quotes_keep_a_word_whole() {
        assert_eq!(
            split_arguments(r#" --out "C:\My files\x"  a.brd "" "#),
            Some(vec![
                "--out".to_string(),
                r"C:\My files\x".to_string(),
                "a.brd".to_string(),
                String::new(),
            ])
        );
        assert_eq!(split_arguments("   "), Some(Vec::new()));
        assert_eq!(split_arguments("\"open"), None);
    }
}
