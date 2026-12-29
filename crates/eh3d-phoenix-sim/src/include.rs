// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sim/src/include.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading a netlist from a file, with `.include`, `.lib` and a separate file of models.
//!
//! An `.include` or a `.lib` may read a file that sits in the same folder as the file that names
//! it (a plain file name: no folder, no `..`, no drive), or a file of the folders listed in the
//! setting `include_dirs` (none by default), given by its plain name or by an absolute path
//! inside one of them. Once its links are resolved the file must still be where it was looked
//! for.
//!
//! `.lib file section` reads only the lines between `.lib section` and `.endl` of that file;
//! `.lib file` reads the file as `.include` does, leaving its sections out. The depth of the nesting and
//! the number of files are bounded by the settings (`max_include_depth`, `max_include_files`),
//! which also stops a file that includes itself. The text of the files is put in place of the
//! `.include` or `.lib` line and read as one netlist; an error then names the line of the file it comes
//! from, and the file when it is not the main one.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::codes::{SimError, INCLUDE_REFUSED, INPUT_UNREADABLE};
use crate::netlist::Netlist;
use crate::parse::{parse, parse_with_params};
use crate::settings::SimSettings;

/// Where a line of the expanded text comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Origin {
    /// The name of the file as written (the path for the main file).
    file: String,
    /// The line in that file, counted from 1.
    line: usize,
}

/// The expanded lines and the files read so far.
struct Expansion {
    lines: Vec<(String, Origin)>,
    files: usize,
}

fn unreadable(path: &Path, why: impl std::fmt::Display) -> SimError {
    SimError::new(INPUT_UNREADABLE, format!("{}: {why}", path.display()))
}

fn read_text(path: &Path, settings: &SimSettings) -> Result<String, SimError> {
    let length = fs::metadata(path).map_err(|e| unreadable(path, e))?.len();
    if length > settings.max_file_bytes {
        return Err(unreadable(
            path,
            format!(
                "the file is larger than max_file_bytes ({})",
                settings.max_file_bytes
            ),
        ));
    }
    let bytes = fs::read(path).map_err(|e| unreadable(path, e))?;
    String::from_utf8(bytes).map_err(|_| unreadable(path, "the file is not UTF-8 text"))
}

/// What a line asks to be read.
enum Asked {
    /// `.include file`.
    Include(String),
    /// `.lib name` (a file, or the start of a section) or `.lib file section`.
    Lib(Vec<String>),
}

fn asked(line: &str) -> Option<Asked> {
    let body = line.split(';').next().unwrap_or("").trim();
    let first = body.split_whitespace().next()?.to_ascii_lowercase();
    let rest = body[first.len()..].trim();
    match first.as_str() {
        ".include" | ".inc" => Some(Asked::Include(rest.trim_matches(['"', '\'']).to_string())),
        ".lib" => {
            let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''));
            let quoted = quote.and_then(|q| rest[1..].split_once(q));
            let mut words = Vec::new();
            let after = match quoted {
                Some((name, after)) => {
                    words.push(name.to_string());
                    after
                }
                None => rest,
            };
            words.extend(after.split_whitespace().map(str::to_string));
            Some(Asked::Lib(words))
        }
        _ => None,
    }
}

/// True when the first word of the line is `word`.
fn starts_with_word(line: &str, word: &str) -> bool {
    let body = line.split(';').next().unwrap_or("");
    body.split_whitespace()
        .next()
        .is_some_and(|w| w.eq_ignore_ascii_case(word))
}

/// The name of the section a line starts, when it is `.lib name` and an `.endl` closes it before
/// another `.lib name`.
fn section_start(lines: &[&str], index: usize) -> Option<String> {
    let one_name = |line: &str| match asked(line) {
        Some(Asked::Lib(mut words)) if words.len() == 1 => words.pop(),
        _ => None,
    };
    let name = one_name(lines[index])?;
    lines[index + 1..]
        .iter()
        .find_map(|line| {
            if starts_with_word(line, ".endl") {
                Some(true)
            } else {
                one_name(line).map(|_| false)
            }
        })
        .unwrap_or(false)
        .then_some(name)
}

/// Finds the file a line names, in the folder of the file that names it or in an allowed folder.
fn resolve(
    dir: &Path,
    name: &str,
    origin: &Origin,
    settings: &SimSettings,
) -> Result<PathBuf, SimError> {
    let refuse = |why: &str| {
        SimError::at(
            INCLUDE_REFUSED,
            origin.line,
            format!("{}: .include {name}: {why}", origin.file),
        )
    };
    if name.is_empty() || name.contains('\0') {
        return Err(refuse("a file name is needed"));
    }
    let not_allowed = "only a file of the same folder (a plain file name, no folder, no '..', no drive) or of a folder of include_dirs is allowed";
    let plain = !name.contains(['/', '\\', ':']) && name != "." && !name.contains("..");
    let allowed: Vec<PathBuf> = settings
        .include_dirs
        .iter()
        .map(PathBuf::from)
        .filter(|d| d.is_absolute())
        .collect();
    let (path, folders, deeper) = if plain {
        let own = dir.join(name);
        let other = allowed.iter().find(|d| d.join(name).is_file());
        match other {
            Some(folder) if !own.exists() => (folder.join(name), vec![folder.clone()], false),
            _ => (own, vec![dir.to_path_buf()], false),
        }
    } else {
        let path = PathBuf::from(name);
        if !path.is_absolute() || name.contains("..") || allowed.is_empty() {
            return Err(refuse(not_allowed));
        }
        let mut folders = allowed;
        folders.push(dir.to_path_buf());
        (path, folders, true)
    };
    let found = path
        .canonicalize()
        .map_err(|e| refuse(&format!("the file cannot be found ({e})")))?;
    if !found.is_file() {
        return Err(refuse("it is not a file"));
    }
    let inside = folders.iter().any(|folder| {
        folder.canonicalize().is_ok_and(|folder| {
            if deeper {
                found.starts_with(&folder)
            } else {
                found.parent() == Some(folder.as_path())
            }
        })
    });
    if !inside {
        return Err(refuse(not_allowed));
    }
    Ok(path)
}

/// Reads the file a line asks for into the expansion. `Ok(false)` when the line asks for none.
fn follow(
    dir: &Path,
    raw: &str,
    origin: &Origin,
    depth: usize,
    settings: &SimSettings,
    out: &mut Expansion,
) -> Result<bool, SimError> {
    let refuse = |why: String| {
        SimError::at(
            INCLUDE_REFUSED,
            origin.line,
            format!("{}: {why}", origin.file),
        )
    };
    let (name, section) = match asked(raw) {
        None => return Ok(false),
        Some(Asked::Include(name)) => (name, None),
        Some(Asked::Lib(words)) => match words.as_slice() {
            [name] => (name.clone(), None),
            [name, section] => (name.clone(), Some(section.clone())),
            _ => {
                return Err(refuse(
                    ".lib needs a file, and may name a section".to_string(),
                ))
            }
        },
    };
    if depth >= settings.max_include_depth {
        return Err(refuse(format!(
            ".include {name}: nested deeper than max_include_depth ({}); does a file include itself?",
            settings.max_include_depth
        )));
    }
    let target = resolve(dir, &name, origin, settings)?;
    expand(
        &target,
        &name,
        false,
        depth + 1,
        section.as_deref(),
        settings,
        out,
    )?;
    Ok(true)
}

/// Adds the lines of a file, replacing each `.include` and `.lib` by the lines of its file. With
/// `is_main` the first line is the title and is kept as it is; an included file contributes all
/// its lines except its `.end` and its sections, or only the lines of the section asked for.
fn expand(
    path: &Path,
    shown: &str,
    is_main: bool,
    depth: usize,
    section: Option<&str>,
    settings: &SimSettings,
    out: &mut Expansion,
) -> Result<(), SimError> {
    out.files += 1;
    if out.files > settings.max_include_files {
        return Err(SimError::new(
            INCLUDE_REFUSED,
            format!(
                "{shown}: more than max_include_files ({}) files are read",
                settings.max_include_files
            ),
        ));
    }
    let text = read_text(path, settings)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let dir = path
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let lines: Vec<&str> = text.lines().collect();
    let mut inside: Option<String> = None;
    let mut found = false;
    for (index, raw) in lines.iter().enumerate() {
        let origin = Origin {
            file: shown.to_string(),
            line: index + 1,
        };
        if is_main && index == 0 {
            out.lines.push((raw.to_string(), origin));
            continue;
        }
        if inside.is_none() {
            if let Some(name) = section_start(&lines, index) {
                found |= section.is_some_and(|s| s.eq_ignore_ascii_case(&name));
                inside = Some(name);
                continue;
            }
        } else if starts_with_word(raw, ".endl") {
            inside = None;
            continue;
        }
        let wanted = match (section, &inside) {
            (Some(wanted), Some(name)) => wanted.eq_ignore_ascii_case(name),
            (None, None) => true,
            _ => false,
        };
        if !wanted {
            continue;
        }
        if follow(&dir, raw, &origin, depth, settings, out)? {
            continue;
        }
        if !is_main && starts_with_word(raw, ".end") {
            continue;
        }
        if out.lines.len() >= settings.max_lines {
            return Err(SimError::at(
                crate::codes::LIMIT_EXCEEDED,
                origin.line,
                format!(
                    "{shown}: more than max_lines ({}) lines",
                    settings.max_lines
                ),
            ));
        }
        out.lines.push((raw.to_string(), origin));
    }
    match section {
        Some(name) if !found => Err(SimError::new(
            INCLUDE_REFUSED,
            format!("{shown}: it has no section {name}"),
        )),
        _ => Ok(()),
    }
}

/// Reads a netlist from a file. `.include` lines are replaced by the files they name (same folder
/// only). With `models` the lines of that file (any folder; its own `.include` lines follow the
/// same rule relative to it) are put right after the title, before the netlist: a library of
/// `.model` and `.subckt` lines that the netlist uses.
pub fn read_netlist_file(
    path: &Path,
    models: Option<&Path>,
    settings: &SimSettings,
) -> Result<Netlist, SimError> {
    read_netlist_file_with_params(path, models, settings, &BTreeMap::new())
}

/// Reads a netlist from a file like [`read_netlist_file`], with the `.param` lines named in
/// `overrides` (lower case) taking the values given there; a `.step param` of a study reads the
/// file again this way.
pub fn read_netlist_file_with_params(
    path: &Path,
    models: Option<&Path>,
    settings: &SimSettings,
    overrides: &BTreeMap<String, f64>,
) -> Result<Netlist, SimError> {
    let shown = path.display().to_string();
    let mut main = Expansion {
        lines: Vec::new(),
        files: 0,
    };
    expand(path, &shown, true, 0, None, settings, &mut main)?;
    let mut lines = main.lines;
    if let Some(library) = models {
        let mut extra = Expansion {
            lines: Vec::new(),
            files: main.files,
        };
        expand(
            library,
            &library.display().to_string(),
            false,
            0,
            None,
            settings,
            &mut extra,
        )?;
        let at = lines.len().min(1);
        lines.splice(at..at, extra.lines);
    }
    parse_expanded(&lines, &shown, settings, overrides)
}

/// Reads the expanded lines as one netlist; an error names the line of the file it comes from.
fn parse_expanded(
    lines: &[(String, Origin)],
    shown: &str,
    settings: &SimSettings,
    overrides: &BTreeMap<String, f64>,
) -> Result<Netlist, SimError> {
    let mut text = String::new();
    for (line, _) in lines {
        text.push_str(line);
        text.push('\n');
    }
    parse_with_params(&text, settings, overrides).map_err(|mut error| {
        if let Some(number) = error.line {
            if let Some((_, origin)) = lines.get(number - 1) {
                error.line = Some(origin.line);
                if origin.file != shown {
                    error.detail = format!("[{}] {}", origin.file, error.detail);
                }
            }
        }
        error
    })
}

/// Reads a netlist that is held in memory (the first line is the title). With a `folder`, an
/// `.include` is replaced by the file it names in that folder, under the rules of
/// [`read_netlist_file`]; without one, an `.include` is refused.
pub fn read_netlist_text(
    text: &str,
    folder: Option<&Path>,
    settings: &SimSettings,
) -> Result<Netlist, SimError> {
    let Some(dir) = folder else {
        return parse(text, settings);
    };
    let shown = "netlist";
    let mut main = Expansion {
        lines: Vec::new(),
        files: 0,
    };
    for (index, raw) in text.lines().enumerate() {
        let origin = Origin {
            file: shown.to_string(),
            line: index + 1,
        };
        if index > 0 && follow(dir, raw, &origin, 0, settings, &mut main)? {
            continue;
        }
        if main.lines.len() >= settings.max_lines {
            return Err(SimError::at(
                crate::codes::LIMIT_EXCEEDED,
                origin.line,
                format!("more than max_lines ({}) lines", settings.max_lines),
            ));
        }
        main.lines.push((raw.to_string(), origin));
    }
    parse_expanded(&main.lines, shown, settings, &BTreeMap::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::{DUPLICATE_NAME, NETLIST_SYNTAX, UNDEFINED};

    /// A folder of its own for one test.
    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("phoenix-sim-include-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(dir: &Path, name: &str, text: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, text).unwrap();
        path
    }

    fn read(path: &Path) -> Result<Netlist, SimError> {
        read_netlist_file(path, None, &SimSettings::default())
    }

    #[test]
    fn a_file_in_the_same_folder_is_included() {
        let dir = folder("same");
        put(&dir, "parts.lib", "* models\n.model dm D(IS=1e-14)\n.end\n");
        let main = put(
            &dir,
            "main.cir",
            "t\n.include parts.lib\nV1 a 0 5\nR1 a d 1k\nD1 d 0 dm\n",
        );
        let nl = read(&main).unwrap();
        assert!(nl.models.contains_key("dm"));
        assert_eq!(nl.elements.len(), 3);
        // the same with quotes and the short form
        let quoted = put(
            &dir,
            "quoted.cir",
            "t\n.INC \"parts.lib\"\nV1 a 0 5\nR1 a d 1k\nD1 d 0 dm\n",
        );
        assert_eq!(read(&quoted).unwrap(), nl);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_error_names_the_line_and_the_file_it_comes_from() {
        let dir = folder("lines");
        put(&dir, "bad.lib", "* one\n* two\n.model dm D(IS=oops)\n");
        let main = put(&dir, "main.cir", "t\nR1 a 0 1k\n.include bad.lib\n");
        let e = read(&main).unwrap_err();
        assert_eq!(e.code, crate::codes::VALUE_INVALID);
        assert_eq!(e.line, Some(3));
        assert!(e.detail.starts_with("[bad.lib]"), "{}", e.detail);
        // an error of the main file keeps its own line even after an include above it
        put(&dir, "ok.lib", "* a\n* b\n* c\n");
        let after = put(&dir, "after.cir", "t\n.include ok.lib\nR1 a 0\n");
        let e = read(&after).unwrap_err();
        assert_eq!(e.code, NETLIST_SYNTAX);
        assert_eq!(e.line, Some(3));
        assert!(!e.detail.starts_with('['), "{}", e.detail);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn other_folders_and_odd_names_are_refused() {
        let dir = folder("refused");
        fs::create_dir_all(dir.join("sub")).unwrap();
        put(&dir.join("sub"), "x.lib", "* x\n");
        put(&dir, "ok.lib", "* x\n");
        for name in [
            "sub/x.lib",
            "sub\\x.lib",
            "../x.lib",
            "..\\x.lib",
            "..",
            ".",
            "/etc/passwd",
            "C:x.lib",
            "C:\\x.lib",
            "",
        ] {
            let main = put(
                &dir,
                "main.cir",
                &format!("t\nR1 a 0 1k\n.include {name}\n"),
            );
            let e = read(&main).unwrap_err();
            assert_eq!(e.code, INCLUDE_REFUSED, "{name}: {e}");
            assert_eq!(e.line, Some(3), "{name}");
        }
        let missing = put(&dir, "missing.cir", "t\nR1 a 0 1k\n.include nothing.lib\n");
        assert_eq!(read(&missing).unwrap_err().code, INCLUDE_REFUSED);
        let folder_name = put(&dir, "folder.cir", "t\nR1 a 0 1k\n.include sub\n");
        assert_eq!(read(&folder_name).unwrap_err().code, INCLUDE_REFUSED);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_includes_itself_and_too_many_files_are_stopped() {
        let dir = folder("loops");
        let main = put(&dir, "loop.cir", "t\nR1 a 0 1k\n.include loop.cir\n");
        let e = read(&main).unwrap_err();
        assert_eq!(e.code, INCLUDE_REFUSED);
        assert!(e.detail.contains("max_include_depth"), "{}", e.detail);
        let s = SimSettings {
            max_include_depth: 8,
            max_include_files: 3,
            ..SimSettings::default()
        };
        let e = read_netlist_file(&main, None, &s).unwrap_err();
        assert_eq!(e.code, INCLUDE_REFUSED);
        assert!(e.detail.contains("max_include_files"), "{}", e.detail);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_section_of_a_library_is_the_only_part_that_is_read() {
        let dir = folder("sections");
        put(
            &dir,
            "corners.lib",
            "* corners\n.lib tt\n.model dm D(IS=1e-14)\n.endl tt\n.lib ff\n.model dm D(IS=2e-14)\n.endl\n.model other D\n",
        );
        let main = put(
            &dir,
            "main.cir",
            "t\n.lib corners.lib FF\nV1 a 0 5\nR1 a d 1k\nD1 d 0 dm\n",
        );
        let nl = read(&main).unwrap();
        assert_eq!(nl.models.len(), 1);
        assert!(format!("{:?}", nl.models["dm"]).contains("2e-14"));
        // the whole file leaves its sections out
        let whole = put(&dir, "whole.cir", "t\n.lib \"corners.lib\"\nD1 d 0 other\n");
        let nl = read(&whole).unwrap();
        assert_eq!(nl.models.len(), 1);
        assert!(nl.models.contains_key("other"));
        let missing = put(&dir, "missing.cir", "t\n.lib corners.lib ss\nR1 a 0 1\n");
        let e = read(&missing).unwrap_err();
        assert_eq!(e.code, INCLUDE_REFUSED);
        assert!(e.detail.contains("no section ss"), "{}", e.detail);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_of_an_allowed_folder_is_read_only_when_the_setting_names_it() {
        let dir = folder("allowed");
        let library = dir.join("library");
        let project = dir.join("project");
        fs::create_dir_all(library.join("deeper")).unwrap();
        fs::create_dir_all(&project).unwrap();
        put(&library, "shared.lib", ".model dm D\n");
        put(&library.join("deeper"), "far.lib", ".model far D\n");
        put(&dir, "outside.lib", ".model out D\n");
        let allowed = SimSettings {
            include_dirs: vec![library.display().to_string()],
            ..SimSettings::default()
        };
        let by_name = put(&project, "a.cir", "t\n.include shared.lib\nD1 a 0 dm\n");
        assert!(read(&by_name).is_err());
        assert!(read_netlist_file(&by_name, None, &allowed).is_ok());
        let far = library.join("deeper").join("far.lib");
        let by_path = put(
            &project,
            "b.cir",
            &format!("t\n.include \"{}\"\nD1 a 0 far\n", far.display()),
        );
        assert!(read(&by_path).is_err());
        assert!(read_netlist_file(&by_path, None, &allowed).is_ok());
        let outside = dir.join("outside.lib");
        let refused = put(
            &project,
            "c.cir",
            &format!("t\n.include \"{}\"\nD1 a 0 out\n", outside.display()),
        );
        let e = read_netlist_file(&refused, None, &allowed).unwrap_err();
        assert_eq!(e.code, INCLUDE_REFUSED);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_model_file_goes_in_after_the_title() {
        let dir = folder("models");
        let library = put(
            &dir,
            "models.lib",
            "* library\n.model dm D(IS=1e-14)\n.model nm NMOS(VTO=1)\n",
        );
        let main = put(&dir, "main.cir", "t\nV1 a 0 5\nR1 a d 1k\nD1 d 0 dm\n");
        let s = SimSettings::default();
        let nl = read_netlist_file(&main, Some(&library), &s).unwrap();
        assert_eq!(nl.title, "t");
        assert_eq!(nl.models.len(), 2);
        // without it the model is not there, and the error names the line of the main file
        let e = read_netlist_file(&main, None, &s).unwrap_err();
        assert_eq!(e.code, UNDEFINED);
        assert_eq!(e.line, Some(4));
        // a model defined in both files is a duplicate and names the file of the second one
        let twice = put(&dir, "twice.cir", "t\n.model dm D\nD1 a 0 dm\nR1 a 0 1\n");
        let e = read_netlist_file(&twice, Some(&library), &s).unwrap_err();
        assert_eq!(e.code, DUPLICATE_NAME);
        assert_eq!(e.line, Some(2));
        // an unreadable model file is an input error
        let e = read_netlist_file(&main, Some(&dir.join("nothing.lib")), &s).unwrap_err();
        assert_eq!(e.code, INPUT_UNREADABLE);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_netlist_held_in_memory_includes_the_files_of_its_folder() {
        let dir = folder("memory");
        put(&dir, "parts.lib", "* models\n.model dm D(IS=1e-14)\n.end\n");
        let s = SimSettings::default();
        let text = "t\n.include parts.lib\nV1 a 0 5\nR1 a d 1k\nD1 d 0 dm\n.end\n";
        let nl = read_netlist_text(text, Some(&dir), &s).unwrap();
        assert!(nl.models.contains_key("dm"));
        assert_eq!(nl.elements.len(), 3);
        // without a folder an include is refused, and so is a file outside the folder
        assert!(read_netlist_text(text, None, &s).is_err());
        let outside = "t\n.include ../parts.lib\nV1 a 0 5\nR1 a 0 1k\n";
        let e = read_netlist_text(outside, Some(&dir), &s).unwrap_err();
        assert_eq!(e.code, INCLUDE_REFUSED);
        assert_eq!(e.line, Some(2));
        // a line of the text that is wrong is named by its own number
        let wrong = "t\n.include parts.lib\nR1 a\n";
        let e = read_netlist_text(wrong, Some(&dir), &s).unwrap_err();
        assert_eq!(e.code, NETLIST_SYNTAX);
        assert_eq!(e.line, Some(3));
        fs::remove_dir_all(&dir).unwrap();
    }
}
