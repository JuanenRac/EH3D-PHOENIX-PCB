// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/kicad_dru_rules.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! `phoenix kicad-rules`: the rules of a KiCad 6 to 9 project (`.kicad_pro`) and its custom rules
//! (`.kicad_dru`) as a rule file of the second format (`phoenix-rules/2`).
//!
//! What is translated is small and is said: the numeric design settings of the board, the limits
//! of the class `Default`, and the rules of the custom file that have no condition, no layer and
//! no severity other than an error. Those raise a general limit and never lower it. Everything
//! else (a condition, a layer, a net class other than `Default`, a constraint without a plain
//! minimum) is named in the notes and left out, so the file never asks for more than the source
//! asked for everywhere and never less than it asked for somewhere. Nothing was opened in KiCad.
//!
//! Exit codes: 0 done, 3 done with something left out, 1 not done, 2 wrong use.

use std::io::Write;
use std::path::Path;

use eh3d_phoenix_kicad::{read_dru, read_project, Language, NetClassLimits, ReadDru, ReadProject};
use eh3d_phoenix_model::Nm;
use eh3d_phoenix_rules::RuleValues;

use crate::gerber_import::write_new;
use crate::kicad::load_settings;
use crate::kicad_rules::{rules_of_classes, ClassRules};

/// Usage text of the command.
pub const KICAD_RULES_USAGE: &str = "\
phoenix kicad-rules [--project FILE.kicad_pro] [--dru FILE.kicad_dru] [--out FILE.json] [--settings FILE] [--lang xx]

  kicad-rules   turn the design settings of a KiCad project and its custom rules into a rule
                file: the numeric settings of the board, the limits of the class Default and the
                rules that have no condition and no layer. What a condition, a layer or another
                class would say is named and left out. Without --out nothing is written; the file
                is new and never one of the inputs. A prototype: no file of it was opened in KiCad.
                Exit code 0: done; 3: done with something left out; 1: not done; 2: wrong use
";

/// The field of the rule values that a design setting of the project sets.
fn project_slot<'a>(values: &'a mut RuleValues, key: &str) -> Option<&'a mut Nm> {
    Some(match key {
        "min_clearance" => &mut values.min_clearance,
        "min_track_width" => &mut values.min_track_width,
        "min_via_diameter" => &mut values.min_via_diameter,
        "min_through_hole_diameter" => &mut values.min_drill,
        "min_via_annular_width" => &mut values.min_annular_ring,
        "min_copper_edge_clearance" => &mut values.min_edge_clearance,
        "min_hole_clearance" => &mut values.min_hole_clearance,
        "min_hole_to_hole" => &mut values.min_drill_spacing,
        _ => return None,
    })
}

/// The field of the rule values that a constraint of the custom file sets.
fn dru_slot<'a>(values: &'a mut RuleValues, kind: &str) -> Option<&'a mut Nm> {
    Some(match kind {
        "clearance" => &mut values.min_clearance,
        "track_width" => &mut values.min_track_width,
        "via_diameter" => &mut values.min_via_diameter,
        "hole_size" => &mut values.min_drill,
        "annular_width" => &mut values.min_annular_ring,
        "edge_clearance" => &mut values.min_edge_clearance,
        "hole_clearance" => &mut values.min_hole_clearance,
        "hole_to_hole" => &mut values.min_drill_spacing,
        _ => return None,
    })
}

/// Raises a limit to `nm`; a limit never goes down. A value out of range is told.
fn raise(slot: &mut Nm, nm: i64, what: &str, notes: &mut Vec<String>) {
    match Nm::new(nm) {
        Ok(value) if nm >= 0 => {
            if value > *slot {
                *slot = value;
            }
        }
        _ => notes.push(format!("{what}: a limit that is negative or out of range")),
    }
}

/// Makes the rule file named `name` from a project and a custom rule file (either may be absent).
pub(crate) fn rules_of_kicad(
    name: &str,
    project: Option<&ReadProject>,
    dru: Option<&ReadDru>,
) -> ClassRules {
    let mut notes = Vec::new();
    let mut default_class: Vec<NetClassLimits> = Vec::new();
    if let Some(project) = project {
        for class in &project.net_classes {
            if class.name == "Default" {
                default_class.push(class.clone());
            } else {
                notes.push(format!(
                    "class {}: the nets of a class are chosen by patterns, which are not translated, the class is left out",
                    class.name
                ));
            }
        }
    }
    let empty: Vec<Vec<String>> = vec![Vec::new(); default_class.len()];
    let mut made = rules_of_classes(name, &default_class, &empty);
    notes.append(&mut made.notes);
    made.notes = notes;
    if let Some(project) = project {
        let mut left = Vec::new();
        for (key, nm) in &project.design_rules {
            match project_slot(&mut made.file.values, key) {
                Some(slot) => raise(slot, *nm, key, &mut made.notes),
                None => left.push(key.as_str()),
            }
        }
        if !left.is_empty() {
            made.notes.push(format!(
                "design settings not translated: {}",
                left.join(", ")
            ));
        }
    }
    if let Some(dru) = dru {
        for line in &dru.ignored {
            made.notes.push(format!("custom rules, {line}"));
        }
        for rule in &dru.rules {
            let who = format!("rule \"{}\"", rule.name);
            if let Some(condition) = &rule.condition {
                made.notes.push(format!(
                    "{who}: the condition `{condition}` is not translated, the rule is left out"
                ));
                continue;
            }
            if let Some(layer) = &rule.layer {
                made.notes.push(format!(
                    "{who}: the layer `{layer}` is not translated, the rule is left out"
                ));
                continue;
            }
            if rule.severity.as_deref().is_some_and(|s| s != "error") {
                made.notes.push(format!(
                    "{who}: a severity other than an error is not translated, the rule is left out"
                ));
                continue;
            }
            for constraint in &rule.constraints {
                let slot = dru_slot(&mut made.file.values, &constraint.kind);
                match (slot, constraint.min_nm) {
                    (Some(slot), Some(nm)) => raise(slot, nm, &who, &mut made.notes),
                    _ => made.notes.push(format!(
                        "{who}: the constraint `{}` has no plain minimum that a limit can take, it is left out",
                        constraint.kind
                    )),
                }
            }
        }
    }
    made
}

/// Whether a file of `--rules` is one of a KiCad project and not a rule file of this program.
pub(crate) fn is_kicad_rules(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".kicad_pro") || lower.ends_with(".kicad_dru")
}

/// The limits of a KiCad project for the checks, as `phoenix kicad-rules` makes them. With a
/// `.kicad_pro` the custom rules of the same name beside it are read too, as KiCad does.
pub(crate) fn rules_from_kicad(path: &str, language: Language) -> Result<ClassRules, String> {
    let beside = Path::new(path).with_extension("kicad_dru");
    let is_project = path.to_ascii_lowercase().ends_with(".kicad_pro");
    let (project, dru) = if is_project {
        let dru = beside
            .is_file()
            .then(|| beside.to_string_lossy().into_owned());
        (Some(path.to_owned()), dru)
    } else {
        (None, Some(path.to_owned()))
    };
    let o = Options {
        project,
        dru,
        out: None,
        settings: None,
        language,
    };
    read_rules(&o)
}

struct Options {
    project: Option<String>,
    dru: Option<String>,
    out: Option<String>,
    settings: Option<String>,
    language: Language,
}

fn options(args: &[&str]) -> Result<Options, String> {
    let mut o = Options {
        project: None,
        dru: None,
        out: None,
        settings: None,
        language: Language::En,
    };
    let mut iter = args.iter().copied();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| {
            iter.next()
                .map(str::to_owned)
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match arg {
            "--project" => o.project = Some(value(arg)?),
            "--dru" => o.dru = Some(value(arg)?),
            "--out" => o.out = Some(value(arg)?),
            "--settings" => o.settings = Some(value(arg)?),
            "--lang" => {
                o.language = Language::from_tag(&value(arg)?)
                    .ok_or("--lang needs en, es, de, fr, it, ja, zh or pt")?;
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if o.project.is_none() && o.dru.is_none() {
        return Err("--project or --dru is needed".to_owned());
    }
    Ok(o)
}

fn read_bounded(path: &str, max: u64) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path)
        .map_err(|e| format!("cannot read {path}: {e}"))?
        .len();
    if size > max {
        return Err(format!("{path} is {size} bytes, the limit is {max}"));
    }
    std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))
}

fn read_rules(o: &Options) -> Result<ClassRules, String> {
    let settings = load_settings(o.settings.as_deref(), o.language)?;
    let project = match &o.project {
        Some(path) => {
            let bytes = read_bounded(path, settings.max_project_bytes)?;
            Some(read_project(&bytes, &settings).map_err(|d| format!("{path}: {}", d.message))?)
        }
        None => None,
    };
    let dru = match &o.dru {
        Some(path) => {
            let bytes = read_bounded(path, settings.max_file_bytes)?;
            let text = String::from_utf8(bytes).map_err(|_| format!("{path} is not UTF-8"))?;
            Some(
                read_dru(&text, &settings)
                    .map_err(|e| format!("{path}: {}", e.message(o.language)))?,
            )
        }
        None => None,
    };
    let name = o
        .project
        .as_deref()
        .or(o.dru.as_deref())
        .and_then(|p| Path::new(p).file_stem())
        .and_then(|s| s.to_str())
        .unwrap_or("kicad");
    Ok(rules_of_kicad(name, project.as_ref(), dru.as_ref()))
}

fn run(o: &Options, out: &mut dyn Write, err: &mut dyn Write) -> Result<i32, String> {
    let made = read_rules(o)?;
    let name = made.file.name.clone();
    let json = made.file.to_json();
    if let Some(target) = &o.out {
        let inputs: Vec<String> = o.project.iter().chain(o.dru.iter()).cloned().collect();
        write_new(target, &json, &inputs).map_err(|e| format!("{}: {}", e.code, e.detail))?;
    }
    let values = &made.file.values;
    let _ = writeln!(
        out,
        "rules {name}: clearance {} nm, track {} nm, via {} nm, drill {} nm, annular ring {} nm, edge {} nm",
        values.min_clearance.get(),
        values.min_track_width.get(),
        values.min_via_diameter.get(),
        values.min_drill.get(),
        values.min_annular_ring.get(),
        values.min_edge_clearance.get()
    );
    match &o.out {
        Some(target) => {
            let _ = writeln!(out, "written: {target}");
        }
        None => {
            let _ = writeln!(out, "nothing written (no --out)");
        }
    }
    for note in &made.notes {
        let _ = writeln!(err, "left out: {note}");
    }
    Ok(if made.notes.is_empty() { 0 } else { 3 })
}

/// The command.
pub(crate) fn kicad_rules_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let o = match options(args) {
        Ok(o) => o,
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            let _ = err.write_all(KICAD_RULES_USAGE.as_bytes());
            return 2;
        }
    };
    match run(&o, out, err) {
        Ok(code) => code,
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eh3d_phoenix_kicad::KicadSettings;

    const PROJECT: &str = r#"{
  "meta": {"version": 1},
  "board": {"design_settings": {"rules": {
    "min_clearance": 0.2, "min_track_width": 0.15, "min_through_hole_diameter": 0.3,
    "min_via_annular_width": 0.1, "min_copper_edge_clearance": 0.5, "min_microvia_diameter": 0.2
  }}},
  "net_settings": {"classes": [
    {"name": "Default", "clearance": 0.25, "track_width": 0.25, "via_diameter": 0.8, "via_drill": 0.4},
    {"name": "Power", "clearance": 0.3, "track_width": 0.6, "via_diameter": 1.0, "via_drill": 0.5}
  ]}
}"#;

    const DRU: &str = "(version 1)
(rule \"Wide gap\" (constraint clearance (min 0.3mm)))
(rule \"Small holes\" (constraint hole_size (min 0.25mm)))
(rule \"Power\" (constraint track_width (min 0.5mm)) (condition \"A.NetClass == 'Power'\"))
(rule \"Top only\" (constraint clearance (min 1mm)) (layer F.Cu))
(rule \"Soft\" (constraint clearance (min 1mm)) (severity warning))
(rule \"Skew\" (constraint skew (max 100ps)))
";

    fn made() -> ClassRules {
        let settings = KicadSettings::default();
        let project = read_project(PROJECT.as_bytes(), &settings).unwrap();
        let dru = read_dru(DRU, &settings).unwrap();
        rules_of_kicad("demo", Some(&project), Some(&dru))
    }

    #[test]
    fn the_settings_and_the_plain_rules_raise_the_limits_and_the_rest_is_told() {
        let made = made();
        let v = &made.file.values;
        // the class Default (0.25) and the rule (0.3) over the board setting (0.2)
        assert_eq!(v.min_clearance.get(), 300_000);
        assert_eq!(v.min_track_width.get(), 250_000);
        assert_eq!(v.min_via_diameter.get(), 800_000);
        // the board setting (0.3) over the rule (0.25): a limit never goes down
        assert_eq!(v.min_drill.get(), 300_000);
        assert_eq!(v.min_annular_ring.get(), 100_000);
        assert_eq!(v.min_edge_clearance.get(), 500_000);
        assert_eq!(made.listed, 0);
        let all = made.notes.join("\n");
        for needle in [
            "class Power",
            "min_microvia_diameter",
            "rule \"Power\"",
            "rule \"Top only\"",
            "rule \"Soft\"",
            "skew",
        ] {
            assert!(all.contains(needle), "{needle} in {all}");
        }
        assert!(!all.contains("Wide gap") && !all.contains("Small holes"));
        let back = eh3d_phoenix_rules::RuleFile::from_json(&made.file.to_json()).unwrap();
        assert_eq!(back, made.file);
    }

    #[test]
    fn nothing_given_is_nothing_translated() {
        let made = rules_of_kicad("none", None, None);
        assert_eq!(made.file.values, RuleValues::default());
        assert!(made.notes.is_empty());
    }

    fn call(list: &[&str]) -> (i32, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = kicad_rules_command(list, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn wrong_use_is_code_two() {
        assert_eq!(call(&[]).0, 2);
        assert_eq!(call(&["--out"]).0, 2);
        assert_eq!(call(&["--dru", "a.kicad_dru", "--lang", "xx"]).0, 2);
        assert_eq!(call(&["stray"]).0, 2);
        assert_eq!(call(&["--dru", "no-such-file.kicad_dru"]).0, 1);
    }
}
