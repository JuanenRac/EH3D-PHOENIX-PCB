// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/tests/legacy_net_classes.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The net classes that the boards of KiCad 4 and 5 hold: read into `ReadPcb::net_classes` when
//! the setting `legacy_formats` is on, counted as not read when it is off. Every file is written by
//! hand for these tests.

use eh3d_phoenix_kicad::{read_pcb, sequential_ids, KicadSettings};

const BOARD: &str = "(kicad_pcb (version 20171130) (host pcbnew 5.1.6)
  (layers (0 F.Cu signal) (31 B.Cu signal) (44 Edge.Cuts user))
  (net 0 \"\")
  (net 1 GND)
  (net 2 VCC)
  (net_class Default \"This is the default net class.\" (clearance 0.2) (trace_width 0.25) (via_dia 0.8) (via_drill 0.4) (uvia_dia 0.3) (uvia_drill 0.1) (add_net GND))
  (net_class Power \"\" (clearance 0.3) (trace_width 0.5) (via_dia 1) (via_drill 0.5) (add_net VCC) (add_net +5V))
  (net_class Bare)
  (net_class))";

fn read(settings: &KicadSettings) -> eh3d_phoenix_kicad::ReadPcb {
    let mut ids = sequential_ids().unwrap();
    read_pcb(BOARD.as_bytes(), settings, &mut ids).unwrap()
}

#[test]
fn the_net_classes_are_read_with_the_setting_on() {
    let on = KicadSettings::parse("legacy_formats = 1").unwrap();
    let read = read(&on);
    assert_eq!(read.net_classes.len(), 3);
    let default = &read.net_classes[0];
    assert_eq!(default.name, "Default");
    assert_eq!(default.clearance_nm, Some(200_000));
    assert_eq!(default.track_width_nm, Some(250_000));
    assert_eq!(default.via_diameter_nm, Some(800_000));
    assert_eq!(default.via_drill_nm, Some(400_000));
    assert_eq!(read.net_classes[1].track_width_nm, Some(500_000));
    // a class that gives no limit keeps none
    assert_eq!(read.net_classes[2].clearance_nm, None);
    let count = |list: &[eh3d_phoenix_kicad::QualityItem], name: &str| {
        list.iter().find(|i| i.category == name).map(|i| i.count)
    };
    assert_eq!(count(&read.quality.kept, "net classes"), Some(3));
    assert_eq!(
        count(&read.quality.kept, "net class members (add_net)"),
        Some(3)
    );
    // the nets of each class are kept in the order of the class
    assert_eq!(read.net_class_nets.len(), 3);
    assert_eq!(read.net_class_nets[0], ["GND"]);
    assert_eq!(read.net_class_nets[1], ["VCC", "+5V"]);
    assert!(read.net_class_nets[2].is_empty());
    // the class without a name is a finding and is left out
    assert!(read
        .diagnostics
        .iter()
        .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-005")));
}

#[test]
fn the_default_leaves_them_unread_and_says_so() {
    let read = read(&KicadSettings::default());
    assert!(read.net_classes.is_empty());
    assert!(
        read.diagnostics
            .iter()
            .any(|d| d.code.as_deref() == Some("PHOENIX-KICAD-006")
                && d.message.contains("net_class"))
    );
}

#[test]
fn the_limit_of_items_and_every_cut_are_survived() {
    let tight = KicadSettings::parse("legacy_formats = 1\nmax_items = 1").unwrap();
    assert_eq!(read(&tight).net_classes.len(), 1);
    let on = KicadSettings::parse("legacy_formats = 1").unwrap();
    for cut in 0..BOARD.len() {
        let mut ids = sequential_ids().unwrap();
        let _ = read_pcb(&BOARD.as_bytes()[..cut], &on, &mut ids);
    }
}
