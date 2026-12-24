// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/commandform.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The form of a command of `phoenix`, without a screen: the fields read from the lines of usage
//! that `phoenix help <command>` writes (the action of a command that has several, a flag, an
//! option with a value and the arguments that name a file), the values typed in them and the list
//! of arguments they make. A field is required when it is outside every bracket in each line of
//! usage of the command.
//!
//! The usage text is the program's own, so the form follows it without a table of its own; a
//! command whose usage cannot be read, or says less than the command takes (`[options]`, `...`
//! after the action), gives no fields and the window keeps the line of arguments.

/// What a field asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldKind {
    /// The words that follow the command (`fill|check`): one of them is chosen.
    Action(Vec<String>),
    /// An option without a value (`--json`): on or off.
    Flag,
    /// An option with a value (`--csv FILE`); the word is what the usage calls the value.
    Value(String),
    /// An argument that stands alone (`<board.brd>`).
    Positional,
}

/// One field of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// The option (`--csv`), the word of the argument (`board.brd`) or the actions.
    pub name: String,
    /// What it asks for.
    pub kind: FieldKind,
    /// True when every line of usage has it outside the brackets.
    pub required: bool,
}

/// The most fields of one form; a usage that has more is not read as a form.
pub const MAX_FIELDS: usize = 64;

/// The lines of usage at the start of a paragraph of `phoenix help <command>`: the lines that
/// start with `phoenix <command>` and the lines indented under them, up to the first blank line.
fn usage_lines(usage: &str, command: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in usage.lines() {
        if line.trim().is_empty() {
            if lines.is_empty() {
                continue;
            }
            break;
        }
        if let Some(rest) = line.strip_prefix("phoenix ") {
            let rest = rest.strip_prefix("[--config FILE] ").unwrap_or(rest);
            if rest.split(' ').next() == Some(command) {
                lines.push(rest[command.len()..].to_owned());
            } else if !lines.is_empty() {
                break;
            }
        } else if line.starts_with(' ') && !lines.is_empty() {
            if let Some(last) = lines.last_mut() {
                last.push(' ');
                last.push_str(line.trim());
            }
        } else if !lines.is_empty() {
            break;
        }
    }
    lines
}

/// The tokens of a line of usage with the depth of brackets each one stands at. A bracket or a
/// bar that stands alone in the text is cut away.
fn tokens(line: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    // the name of an argument may hold a space (`<old board>`): its words are one
    let mut words: Vec<String> = Vec::new();
    let mut open = false;
    for word in line.split_whitespace() {
        if open {
            if let Some(last) = words.last_mut() {
                last.push(' ');
                last.push_str(word);
            }
        } else {
            words.push(word.to_owned());
        }
        let trimmed = words.last().map_or("", |w| w.trim_start_matches('['));
        open = trimmed.starts_with('<') && !trimmed.contains('>');
    }
    for word in words.iter().map(String::as_str) {
        // the dots that repeat a word (`FILE]...`) stand after its closing brackets
        let word = match word.strip_suffix("...") {
            Some(rest) if !rest.is_empty() => rest,
            _ => word,
        };
        let opens = word.chars().take_while(|c| *c == '[').count();
        // brackets inside the word (`FOOTPRINT[:PREFIX]`) close themselves
        let inner = word[opens..].matches('[').count();
        let ends = word.chars().rev().take_while(|c| *c == ']').count();
        let closes = ends.min(word.len() - opens).saturating_sub(inner);
        let core = &word[opens..word.len() - closes];
        // the dots of a list of values (`A,B,...`) are part of its name
        let core = core
            .strip_suffix("...")
            .filter(|c| !c.is_empty() && !c.ends_with(','))
            .unwrap_or(core);
        let at = depth + opens;
        depth = (depth + opens).saturating_sub(closes);
        if core.is_empty() || core == "|" {
            continue;
        }
        out.push((core.to_owned(), at));
    }
    out
}

/// Whether a word is what a usage line calls the value of an option (`FILE`, `NEW.lbr`,
/// `svg|pdf`, `<GHz>`, the `xx` of a language).
fn is_placeholder(word: &str) -> bool {
    let word = word.strip_prefix('<').unwrap_or(word);
    word.starts_with(|c: char| c.is_ascii_uppercase())
        || (word.contains('|') && !word.starts_with('-') && !word.contains([' ', '>']))
        || word == "xx"
}

/// Whether a word is an action, or several of them (`export-dsn|import-ses|run`).
fn is_action(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_lowercase())
        && word
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '|'))
}

/// How many words of a line of usage, at its start and outside every bracket, are actions.
fn action_words(toks: &[(String, usize)]) -> usize {
    toks.iter()
        .take_while(|(word, depth)| *depth == 0 && is_action(word))
        .count()
}

/// The actions of a line of usage (`match l|pi|t` gives `match l`, `match pi` and `match t`).
fn actions_of(toks: &[(String, usize)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (word, _) in &toks[..action_words(toks)] {
        let choices = word.split('|');
        out = if out.is_empty() {
            choices.map(str::to_owned).collect()
        } else {
            out.iter()
                .flat_map(|head| choices.clone().map(move |tail| format!("{head} {tail}")))
                .collect()
        };
    }
    out
}

/// Whether a line of usage says less than the command takes, so that a form made from it would
/// leave something out: `[options]`, `--`, `--<name>` or dots right after the action.
fn is_open(toks: &[(String, usize)]) -> bool {
    let actions = action_words(toks);
    toks.iter().enumerate().any(|(i, (word, depth))| {
        (word == "options" && *depth > 0)
            || word == "--"
            || word.starts_with("--<")
            || (word == "..." && i == actions && actions > 0)
    })
}

/// The fields of one line of usage, each with the depth it stands at.
fn line_fields(toks: &[(String, usize)]) -> Vec<(Field, usize)> {
    let mut out: Vec<(Field, usize)> = Vec::new();
    let mut i = action_words(toks);
    while i < toks.len() {
        let (word, depth) = (&toks[i].0, toks[i].1);
        if word.starts_with("--") || (word.starts_with('-') && word.len() == 2) {
            // a word in angle brackets is the value only when it stands beside the option:
            // in `[--json] <board>` it is an argument of its own
            let value = toks
                .get(i + 1)
                .filter(|(w, d)| is_placeholder(w) || (w.starts_with('<') && *d == depth))
                .map(|(w, _)| w.clone());
            if value.is_some() {
                i += 1;
            }
            out.push((
                Field {
                    name: word.clone(),
                    kind: value.map_or(FieldKind::Flag, FieldKind::Value),
                    required: false,
                },
                depth,
            ));
        } else if let Some(inner) = word.strip_prefix('<') {
            let name = inner.trim_end_matches('>').to_owned();
            out.push((
                Field {
                    name,
                    kind: FieldKind::Positional,
                    required: false,
                },
                depth,
            ));
        }
        i += 1;
    }
    out
}

/// The fields of a command, from the usage that `phoenix help <command>` wrote: its actions first,
/// then the union of the fields of its lines of usage in the order they first appear. An empty
/// list when the usage has no line for the command, when a line says less than the command takes
/// or when there are more than [`MAX_FIELDS`] fields.
pub fn fields_of(usage: &str, command: &str) -> Vec<Field> {
    let lines: Vec<Vec<(String, usize)>> = usage_lines(usage, command)
        .iter()
        .map(|l| tokens(l))
        .collect();
    if lines.is_empty() || lines.iter().any(|l| is_open(l)) {
        return Vec::new();
    }
    let per_line: Vec<Vec<(Field, usize)>> = lines.iter().map(|l| line_fields(l)).collect();
    let mut fields: Vec<Field> = Vec::new();
    for found in per_line.iter().flatten() {
        match fields.iter_mut().find(|f| f.name == found.0.name) {
            // a word that is a flag in one line and takes a value in another takes a value
            Some(field) if field.kind == FieldKind::Flag => field.kind = found.0.kind.clone(),
            Some(_) => {}
            None => fields.push(found.0.clone()),
        }
    }
    for field in &mut fields {
        field.required = per_line.iter().all(|line| {
            line.iter()
                .any(|(f, depth)| f.name == field.name && *depth == 0)
        });
    }
    let mut actions: Vec<String> = Vec::new();
    for action in lines.iter().flat_map(|l| actions_of(l)) {
        if !actions.contains(&action) {
            actions.push(action);
        }
    }
    if !actions.is_empty() {
        let action = Field {
            name: actions.join("|"),
            kind: FieldKind::Action(actions),
            required: lines.iter().all(|l| action_words(l) > 0),
        };
        fields.insert(0, action);
    }
    if fields.len() > MAX_FIELDS {
        return Vec::new();
    }
    fields
}

/// The values typed in a form.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Form {
    /// The fields.
    pub fields: Vec<Field>,
    /// The value of each field, in the same order; a flag is `"1"` when it is on.
    pub values: Vec<String>,
}

impl Form {
    /// A form with empty values.
    pub fn new(fields: Vec<Field>) -> Form {
        let values = vec![String::new(); fields.len()];
        Form { fields, values }
    }

    /// Whether every required field has a value.
    pub fn ready(&self) -> bool {
        self.fields
            .iter()
            .zip(&self.values)
            .all(|(f, v)| !f.required || !v.trim().is_empty())
    }

    /// The names of the required fields that are still empty.
    pub fn missing(&self) -> Vec<&str> {
        self.fields
            .iter()
            .zip(&self.values)
            .filter(|(f, v)| f.required && v.trim().is_empty())
            .map(|(f, _)| f.name.as_str())
            .collect()
    }

    /// The arguments the form makes, in the order of its fields: the words of the action, an
    /// option that is on, an option with its value (a value with spaces is one argument), an
    /// argument that stands alone.
    pub fn arguments(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (field, value) in self.fields.iter().zip(&self.values) {
            let value = value.trim();
            match &field.kind {
                FieldKind::Action(_) => out.extend(value.split_whitespace().map(str::to_owned)),
                FieldKind::Flag => {
                    if value == "1" {
                        out.push(field.name.clone());
                    }
                }
                FieldKind::Value(_) => {
                    if !value.is_empty() {
                        out.push(field.name.clone());
                        out.push(value.to_owned());
                    }
                }
                FieldKind::Positional => {
                    if !value.is_empty() {
                        out.push(value.to_owned());
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARDDIFF: &str = "phoenix boarddiff [--config FILE] [--csv FILE] [--json] [--lang CODE] <old board> <new board>\n\n  boarddiff     the comparison of two revisions\n  --json        print the report\n";

    const CHECK: &str = "phoenix check --gerber-dfm FOLDER|ZIP --profile NAME|FILE [--config FILE] [--json] [--csv FILE] [--lang CODE]\nphoenix check --ipc2581 FILE [--json] [--lang CODE] [--html FILE]\nphoenix check [--rules FILE | --rules-dru FILE] [--advanced] [--json | --sarif] [--time] [--lang CODE] <board.brd>\n\n  check         with --gerber-dfm FOLDER|ZIP: check the geometry\n";

    fn names(fields: &[Field]) -> Vec<&str> {
        fields.iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn the_flags_the_options_and_the_files_of_a_usage_become_fields() {
        let fields = fields_of(BOARDDIFF, "boarddiff");
        assert_eq!(
            names(&fields),
            [
                "--config",
                "--csv",
                "--json",
                "--lang",
                "old board",
                "new board"
            ]
        );
    }

    #[test]
    fn a_field_is_required_only_when_it_is_outside_every_bracket_in_every_line() {
        let fields = fields_of(CHECK, "check");
        let get = |name: &str| fields.iter().find(|f| f.name == name).unwrap();
        assert_eq!(
            get("--gerber-dfm").kind,
            FieldKind::Value("FOLDER|ZIP".into())
        );
        assert!(!get("--gerber-dfm").required);
        assert!(!get("--json").required);
        assert_eq!(get("--json").kind, FieldKind::Flag);
        assert_eq!(get("--rules").kind, FieldKind::Value("FILE".into()));
        assert_eq!(get("board.brd").kind, FieldKind::Positional);
        // the board stands outside the brackets in the last line only
        assert!(!get("board.brd").required);
    }

    #[test]
    fn a_single_line_of_usage_gives_the_required_fields() {
        let usage =
            "phoenix demo --in FILE [--out FILE] [--force] <board.brd>\n\n  demo  does it\n";
        let fields = fields_of(usage, "demo");
        assert_eq!(names(&fields), ["--in", "--out", "--force", "board.brd"]);
        let required: Vec<bool> = fields.iter().map(|f| f.required).collect();
        assert_eq!(required, [true, false, false, true]);
    }

    #[test]
    fn the_arguments_follow_the_fields_and_a_value_with_spaces_stays_one_argument() {
        let usage =
            "phoenix demo --in FILE [--out FILE] [--force] <board.brd>\n\n  demo  does it\n";
        let mut form = Form::new(fields_of(usage, "demo"));
        assert!(!form.ready());
        assert_eq!(form.missing(), ["--in", "board.brd"]);
        form.values[0] = "C:\\My files\\a.txt".into();
        form.values[2] = "1".into();
        form.values[3] = " b.brd ".into();
        assert!(form.ready());
        assert!(form.missing().is_empty());
        assert_eq!(
            form.arguments(),
            ["--in", "C:\\My files\\a.txt", "--force", "b.brd"]
        );
        form.values[2] = "0".into();
        assert_eq!(form.arguments(), ["--in", "C:\\My files\\a.txt", "b.brd"]);
    }

    #[test]
    fn continuation_lines_are_read_and_another_command_ends_the_paragraph() {
        let usage = "phoenix bom [--csv FILE]\n            [--json] <board>\nphoenix other --x\n\n  bom  the bill\n";
        let fields = fields_of(usage, "bom");
        assert_eq!(names(&fields), ["--csv", "--json", "board"]);
        assert!(fields_of(usage, "nothing").is_empty());
    }

    #[test]
    fn the_actions_of_a_command_are_one_field_that_goes_first() {
        let usage = "phoenix zones fill [--out FILE] <board>\nphoenix zones check [--fill FILE]\n                    <board>\n\n  zones  does it\n";
        let mut form = Form::new(fields_of(usage, "zones"));
        assert_eq!(
            names(&form.fields),
            ["fill|check", "--out", "board", "--fill"]
        );
        assert_eq!(
            form.fields[0].kind,
            FieldKind::Action(vec!["fill".into(), "check".into()])
        );
        assert!(form.fields[0].required);
        assert_eq!(form.missing(), ["fill|check", "board"]);
        form.values[0] = "check".into();
        form.values[2] = "b.brd".into();
        assert_eq!(form.arguments(), ["check", "b.brd"]);
        // several words in an action, and alternatives in one of them
        let fields = fields_of("phoenix rf match l|pi --load Z\nphoenix rf filter\n", "rf");
        assert_eq!(
            fields[0].kind,
            FieldKind::Action(vec!["match l".into(), "match pi".into(), "filter".into()])
        );
        let mut form = Form::new(fields);
        form.values[0] = "match pi".into();
        assert_eq!(form.arguments(), ["match", "pi"]);
    }

    #[test]
    fn an_option_takes_a_value_however_the_usage_calls_it() {
        let usage = "phoenix demo [--lang xx] --apply OPERATIONS.json [--out NEW.lbr] [--kind svg|pdf] [--freq-ghz <GHz>] [--dnp R1,R2,...] [--json] <board>\n";
        let fields = fields_of(usage, "demo");
        for field in &fields[..6] {
            assert!(matches!(field.kind, FieldKind::Value(_)), "{}", field.name);
        }
        assert_eq!(fields[6].kind, FieldKind::Flag);
        assert_eq!(fields[7].kind, FieldKind::Positional);
        // a flag in one line that takes a value in another takes a value
        let fields = fields_of(
            "phoenix demo --library list\nphoenix demo --library <ID>\n",
            "demo",
        );
        assert_eq!(fields[0].kind, FieldKind::Value("<ID>".into()));
    }

    #[test]
    fn the_dots_that_repeat_an_option_do_not_hide_its_bracket() {
        let usage = "phoenix demo [--symbol NAME=PINS.csv]... [--device SET=SYMBOL:FOOTPRINT[:PREFIX]]... <library.lbr> [<name>...]\n";
        let fields = fields_of(usage, "demo");
        assert_eq!(
            names(&fields),
            ["--symbol", "--device", "library.lbr", "name"]
        );
        let required: Vec<bool> = fields.iter().map(|f| f.required).collect();
        assert_eq!(required, [false, false, true, false]);
    }

    #[test]
    fn a_usage_that_says_less_than_the_command_takes_keeps_the_line_of_arguments() {
        for usage in [
            "phoenix demo search|show [--base PATH] [options] (run it alone)\n",
            "phoenix demo list|show ...\n",
            "phoenix demo reduce --out FILE -- COMMAND...\n",
            "phoenix demo <type> [--<parameter> VALUE ...]\n",
        ] {
            assert!(fields_of(usage, "demo").is_empty(), "{usage}");
        }
        // dots after a file repeat the file only
        let usage = "phoenix demo [--json] <file or folder> ...\n";
        assert_eq!(
            names(&fields_of(usage, "demo")),
            ["--json", "file or folder"]
        );
    }

    #[test]
    fn a_usage_without_a_line_for_the_command_gives_no_fields() {
        assert!(fields_of("", "x").is_empty());
        assert!(fields_of("  x   does it\n", "x").is_empty());
    }
}
