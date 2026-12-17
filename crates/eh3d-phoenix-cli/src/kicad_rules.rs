// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/kicad_rules.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The net classes of a board of KiCad 4 or 5 as a rule file of the second format
//! (`phoenix-rules/2`).
//!
//! The class named `Default` holds every net that no other class holds, so its limits become the
//! general rules (track width, clearance and via diameter) and it is not listed as a class. Every
//! other class is listed with its nets and its limits. A limit the file does not give stays zero,
//! which leaves it to the general rules. Nothing is guessed: a net that two classes both hold, or
//! a limit that is out of range, is told and the class is left out.

use eh3d_phoenix_kicad::NetClassLimits;
use eh3d_phoenix_model::Nm;
use eh3d_phoenix_rules::{NetClass, NetClasses, RuleFile, RuleValues};

/// The rule file that the classes give, and what could not be put into it.
pub(crate) struct ClassRules {
    /// The rule file.
    pub file: RuleFile,
    /// How many classes are listed in the file (the class `Default` is not).
    pub listed: usize,
    /// What was left out, one line each.
    pub notes: Vec<String>,
}

fn length(value: Option<i64>) -> Result<Nm, String> {
    match value {
        None => Ok(Nm::ZERO),
        Some(v) if v < 0 => Err("a negative limit".to_owned()),
        Some(v) => Nm::new(v).map_err(|_| "a limit out of range".to_owned()),
    }
}

/// Makes the rule file named `name` from the net classes and the nets of each (`nets` has one
/// item for each class).
pub(crate) fn rules_of_classes(
    name: &str,
    classes: &[NetClassLimits],
    nets: &[Vec<String>],
) -> ClassRules {
    let mut notes = Vec::new();
    let mut values = RuleValues::default();
    let mut listed: Vec<NetClass> = Vec::new();
    let mut taken: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (index, class) in classes.iter().enumerate() {
        let members = nets.get(index).cloned().unwrap_or_default();
        let limits = (
            length(class.track_width_nm),
            length(class.clearance_nm),
            length(class.via_diameter_nm),
            length(class.via_drill_nm),
        );
        let (Ok(track), Ok(clearance), Ok(via), Ok(drill)) = limits else {
            notes.push(format!(
                "class {}: a limit is negative or out of range, the class is left out",
                class.name
            ));
            continue;
        };
        if class.name == "Default" {
            values.min_track_width = track;
            values.min_clearance = clearance;
            values.min_via_diameter = via;
            continue;
        }
        if let Some(twice) = members.iter().find(|n| taken.contains(*n)) {
            notes.push(format!(
                "class {}: the net {twice} is already in another class, the class is left out",
                class.name
            ));
            continue;
        }
        if listed.iter().any(|c| c.name == class.name) {
            notes.push(format!(
                "class {}: a second class with this name is left out",
                class.name
            ));
            continue;
        }
        taken.extend(members.iter().cloned());
        listed.push(NetClass {
            name: class.name.clone(),
            nets: members,
            min_track_width: track,
            min_clearance: clearance,
            min_via_diameter: via,
            min_via_drill: drill,
        });
    }
    let count = listed.len();
    let classes = match NetClasses::new(listed) {
        Ok(classes) => classes,
        Err(_) => {
            notes.push("the classes do not hold together, none is listed".to_owned());
            NetClasses::default()
        }
    };
    let listed = classes.classes().len();
    debug_assert!(listed <= count);
    ClassRules {
        file: RuleFile {
            name: name.to_owned(),
            values,
            classes,
        },
        listed,
        notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(name: &str, track: Option<i64>) -> NetClassLimits {
        NetClassLimits {
            name: name.to_owned(),
            clearance_nm: Some(200_000),
            track_width_nm: track,
            via_diameter_nm: Some(800_000),
            via_drill_nm: Some(400_000),
        }
    }

    #[test]
    fn the_default_class_gives_the_general_rules_and_the_others_are_listed() {
        let made = rules_of_classes(
            "board",
            &[
                class("Default", Some(250_000)),
                class("Power", Some(500_000)),
            ],
            &[vec!["GND".to_owned()], vec!["VCC".to_owned()]],
        );
        assert!(made.notes.is_empty());
        assert_eq!(made.listed, 1);
        assert_eq!(made.file.values.min_track_width.get(), 250_000);
        assert_eq!(made.file.values.min_clearance.get(), 200_000);
        let power = &made.file.classes.classes()[0];
        assert_eq!(power.nets, ["VCC"]);
        assert_eq!(power.min_via_drill.get(), 400_000);
        // the file reads back as it was written
        let back = RuleFile::from_json(&made.file.to_json()).unwrap();
        assert_eq!(back, made.file);
    }

    #[test]
    fn a_net_in_two_classes_and_a_bad_limit_are_told_and_left_out() {
        let made = rules_of_classes(
            "board",
            &[
                class("A", Some(300_000)),
                class("B", Some(300_000)),
                class("C", Some(-1)),
            ],
            &[
                vec!["N1".to_owned()],
                vec!["N1".to_owned()],
                vec!["N2".to_owned()],
            ],
        );
        assert_eq!(made.listed, 1);
        assert_eq!(made.notes.len(), 2);
        assert!(made.notes[0].contains("N1"));
        assert!(made.notes[1].contains("negative"));
    }

    #[test]
    fn a_limit_that_is_not_given_stays_off() {
        let made = rules_of_classes("b", &[class("Fine", None)], &[vec![]]);
        assert_eq!(made.file.classes.classes()[0].min_track_width.get(), 0);
    }
}
