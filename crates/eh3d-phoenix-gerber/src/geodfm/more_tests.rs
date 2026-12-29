// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/geodfm/more_tests.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the checks that the settings ask for, of the netlist comparison, of the measured
//! figures and of the markers, on small files written by hand.

use super::*;
use crate::import::{import_files, ImportedSet};
use crate::settings::ImportSettings;
use eh3d_phoenix_ipc2581::read_d356;

const HEAD: &str = "%FSLAX46Y46*%\n%MOMM*%\n";

fn gerber(function: &str, body: &str) -> Vec<u8> {
    format!("{HEAD}%TF.FileFunction,{function}*%\n{body}M02*\n").into_bytes()
}

fn top(body: &str) -> (String, Vec<u8>) {
    ("top.gtl".to_owned(), gerber("Copper,L1,Top", body))
}

fn bottom(body: &str) -> (String, Vec<u8>) {
    ("bottom.gbl".to_owned(), gerber("Copper,L2,Bot", body))
}

fn mask(body: &str) -> (String, Vec<u8>) {
    ("top.gts".to_owned(), gerber("Soldermask,Top", body))
}

fn drill(tool_mm: f64, places: &[(f64, f64)]) -> (String, Vec<u8>) {
    let mut text = format!("M48\nMETRIC\nT1C{tool_mm:.3}\n%\nT1\n");
    for (x, y) in places {
        text.push_str(&format!("X{x:.3}Y{y:.3}\n"));
    }
    text.push_str("M30\n");
    ("plated.drl".to_owned(), text.into_bytes())
}

fn set(files: &[(String, Vec<u8>)]) -> ImportedSet {
    let set = import_files(files, &ImportSettings::default()).unwrap();
    assert_eq!(set.files.len(), files.len());
    set
}

fn profile(text: &str) -> DfmProfile {
    DfmProfile::parse(&format!("verified = true\n{text}")).unwrap()
}

fn settings(extra: &str) -> GeoSettings {
    GeoSettings::parse(&format!(
        "offset_tolerance_nm = 500\ngrid_nm = 1\nmax_edges = 2000000\narc_chord_nm = 5000\n\
         touch_nm = 1000\nmax_pair_tests = 100000\nzip_max_entries = 10\n\
         zip_max_total_bytes = 1000000\nzip_max_ratio = 100\nmax_findings = 100\n\
         max_holes = 1000\nmax_anchors = 1000\narea_floor_nm2 = 1000000\n\
         corner_area_factor_x1000 = 250\nvia_max_drill_nm = 450000\n{extra}"
    ))
    .unwrap()
}

fn run(files: &[(String, Vec<u8>)], rules: &str, extra: &str) -> GeoReport {
    check_set(&set(files), &profile(rules), &settings(extra))
}

#[test]
fn every_new_check_is_off_unless_asked_for() {
    let s = GeoSettings::standard();
    assert_eq!(
        (
            s.via_pad_policy,
            s.measured_width_check,
            s.drill_web_check,
            s.mask_opening_check,
            s.hatch_min_lines
        ),
        (0, 0, 0, 0, 0)
    );
    assert_eq!((s.drill_density_cell_nm, s.drill_density_max_holes), (0, 0));
    assert_eq!(settings("").thermal_min_vias, 4);
}

#[test]
fn a_neck_in_a_region_is_found_only_when_asked_for() {
    // two squares of 2 mm joined by a bridge 0.1 mm wide
    let body = "G36*\nX0Y0D02*\nX2000000Y0D01*\nX2000000Y950000D01*\nX4000000Y950000D01*\n\
                X4000000Y0D01*\nX6000000Y0D01*\nX6000000Y2000000D01*\nX4000000Y2000000D01*\n\
                X4000000Y1050000D01*\nX2000000Y1050000D01*\nX2000000Y2000000D01*\n\
                X0Y2000000D01*\nX0Y0D01*\nG37*\n";
    let files = [top(body)];
    let off = run(&files, "min_track_width_nm = 200000\n", "");
    assert_eq!(off.count(text::NECK), 0, "{:?}", off.findings);
    let on = run(
        &files,
        "min_track_width_nm = 200000\n",
        "measured_width_check = 1\n",
    );
    assert_eq!(on.count(text::NECK), 1, "{:?}", on.findings);
    let wide = run(
        &files,
        "min_track_width_nm = 80000\n",
        "measured_width_check = 1\n",
    );
    assert_eq!(wide.count(text::NECK), 0, "{:?}", wide.findings);
}

#[test]
fn vias_of_a_pad_are_a_thermal_field_or_to_be_filled() {
    let pad = "%ADD10R,3.000000X3.000000*%\nD10*\nX5000000Y5000000D03*\n";
    let lone = [top(pad), mask(pad), drill(0.3, &[(5.0, 5.0), (5.5, 5.0)])];
    let r = run(&lone, "", "via_pad_policy = 1\nthermal_area_factor = 0\n");
    assert_eq!(r.count(text::VIA_FILL), 2, "{:?}", r.findings);
    assert!(r.passed(), "a warning unless the profile forbids it");
    let r = run(
        &lone,
        "forbid_via_in_pad = true\n",
        "via_pad_policy = 1\nthermal_area_factor = 0\n",
    );
    assert!(!r.passed());
    assert_eq!(r.count(text::VIA_IN_PAD), 0, "the policy replaces it");
    let field = [
        top(pad),
        mask(pad),
        drill(0.3, &[(4.5, 4.5), (5.5, 4.5), (4.5, 5.5), (5.5, 5.5)]),
    ];
    let r = run(
        &field,
        "forbid_via_in_pad = true\n",
        "via_pad_policy = 1\nthermal_area_factor = 0\n",
    );
    assert_eq!(r.count(text::THERMAL_FIELD), 1, "{:?}", r.findings);
    assert_eq!(r.count(text::VIA_FILL), 0);
    assert!(r.passed());
}

#[test]
fn the_web_between_holes_the_overlaps_and_the_density_are_told() {
    let files = [drill(
        1.0,
        &[(0.0, 0.0), (1.1, 0.0), (10.0, 0.0), (10.5, 0.0)],
    )];
    let off = run(&files, "min_drill_spacing_nm = 200000\n", "");
    assert_eq!(off.count(text::HOLE_WEB), 0);
    let r = run(
        &files,
        "min_drill_spacing_nm = 200000\n",
        "drill_web_check = 1\ndrill_density_cell_nm = 20000000\ndrill_density_max_holes = 3\n",
    );
    assert_eq!(r.count(text::HOLE_WEB), 1, "{:?}", r.findings);
    assert_eq!(r.count(text::HOLE_OVERLAP), 1);
    assert_eq!(r.count(text::DENSITY), 1);
}

#[test]
fn a_pad_without_opening_and_a_bare_track_are_told() {
    let copper = "%ADD10R,1.000000X1.000000*%\n%ADD11C,0.200000*%\nD10*\nX2000000Y2000000D03*\n\
                  X8000000Y2000000D03*\nD11*\nX0Y4000000D02*\nX10000000Y4000000D01*\n";
    // only the first pad is open; a second opening lies over the track, far from any pad
    let opening = "%ADD10R,1.200000X1.200000*%\nD10*\nX2000000Y2000000D03*\nX5000000Y4000000D03*\n";
    let files = [top(copper), mask(opening)];
    let r = run(&files, "", "mask_opening_check = 1\n");
    assert_eq!(r.count(text::NO_OPENING), 1, "{:?}", r.findings);
    assert_eq!(r.count(text::TRACK_EXPOSED), 1, "{:?}", r.findings);
    let off = run(&files, "", "");
    assert_eq!(
        off.count(text::NO_OPENING) + off.count(text::TRACK_EXPOSED),
        0
    );
}

#[test]
fn hatched_copper_with_a_small_opening_is_told() {
    let mut body = String::from("%ADD10C,0.200000*%\nD10*\n");
    for k in 0..6 {
        let at = k * 300_000;
        body.push_str(&format!("X0Y{at}D02*\nX1500000Y{at}D01*\n"));
        body.push_str(&format!("X{at}Y0D02*\nX{at}Y1500000D01*\n"));
    }
    let files = [top(&body)];
    // 0.2 mm lines every 0.3 mm leave openings of 0.1 mm
    let r = run(
        &files,
        "min_clearance_nm = 150000\nmin_track_width_nm = 100000\n",
        "hatch_min_lines = 4\n",
    );
    assert!(r.count(text::HATCH) >= 1, "{:?}", r.findings);
    assert_eq!(
        r.findings
            .iter()
            .find(|f| f.code == text::HATCH)
            .unwrap()
            .measured_nm,
        100_000
    );
    let fine = run(
        &files,
        "min_clearance_nm = 90000\n",
        "hatch_min_lines = 4\n",
    );
    assert_eq!(fine.count(text::HATCH), 0, "{:?}", fine.findings);
}

fn record(net: &str, pin: u32, access: u32, hole: bool, x_um: i64, y_um: i64) -> String {
    let (operation, hole) = if hole {
        ("317", "D0400P")
    } else {
        ("327", "      ")
    };
    format!(
        "{operation}{net:<14} R1    -{pin:<4} {hole}A{access:02}X{x_um:+07}Y{y_um:+07}X1000Y1000R000 S0\n"
    )
}

#[test]
fn opens_and_shorts_are_found_against_a_netlist() {
    let pad = "%ADD10C,1.000000*%\n%ADD11C,0.200000*%\n";
    // pads at x = 1, 5 and 9 mm; a track joins the first two on top
    let copper = format!(
        "{pad}D10*\nX1000000Y1000000D03*\nX5000000Y1000000D03*\nX9000000Y1000000D03*\n\
         D11*\nX1000000Y1000000D02*\nX5000000Y1000000D01*\n"
    );
    // the bottom joins the pads at 5 and 9 mm through the holes at both
    let under = format!(
        "{pad}D10*\nX5000000Y1000000D03*\nX9000000Y1000000D03*\n\
         D11*\nX5000000Y1000000D02*\nX9000000Y1000000D01*\n"
    );
    let holes = drill(0.4, &[(5.0, 1.0), (9.0, 1.0)]);
    let good = format!(
        "P  UNITS CUST 1\n{}{}{}999\n",
        record("A", 1, 1, false, 1000, 1000),
        record("A", 2, 0, true, 5000, 1000),
        record("A", 3, 0, true, 9000, 1000)
    );
    let files = [top(&copper), bottom(&under), holes.clone()];
    let netlist = read_d356(&good).unwrap();
    let r = check_set_with_netlist(&set(&files), &profile(""), &settings(""), Some(&netlist));
    assert!(
        r.findings.iter().all(|f| f.code != text::NET_OPEN
            && f.code != text::NET_SHORT
            && f.code != text::NET_NO_COPPER),
        "{:?}",
        r.findings
    );
    // without the drill the bottom track is not joined: the third pad is open
    let files = [top(&copper), bottom(&under)];
    let r = check_set_with_netlist(&set(&files), &profile(""), &settings(""), Some(&netlist));
    assert_eq!(r.count(text::NET_OPEN), 1, "{:?}", r.findings);
    // two names on joined copper are a short, a point in the air is told
    let bad = format!(
        "P  UNITS CUST 1\n{}{}{}999\n",
        record("A", 1, 1, false, 1000, 1000),
        record("B", 2, 1, false, 5000, 1000),
        record("C", 3, 1, false, 7000, 3000)
    );
    let files = [top(&copper), bottom(&under), holes];
    let netlist = read_d356(&bad).unwrap();
    let r = check_set_with_netlist(&set(&files), &profile(""), &settings(""), Some(&netlist));
    assert_eq!(r.count(text::NET_SHORT), 1, "{:?}", r.findings);
    assert_eq!(r.count(text::NET_NO_COPPER), 1);
    assert!(!r.passed());
}

#[test]
fn the_figures_are_measured_once_and_judged_by_each_profile() {
    let copper = "%TA.AperFunction,FiducialPad,Global*%\n%ADD10C,1.000000*%\n%TD*%\n\
                  %ADD11C,0.150000*%\nD10*\nX1000000Y1000000D03*\nD11*\nX3000000Y1000000D02*\n\
                  X6000000Y1000000D01*\n";
    let files = [
        top(copper),
        mask("%ADD10C,1.200000*%\nD10*\nX1000000Y1000000D03*\n"),
        drill(0.5, &[(8.0, 8.0), (9.0, 8.0)]),
    ];
    let f = measure_set(&set(&files), &settings(""));
    assert_eq!(f.min_track_nm, Some(150_000));
    assert_eq!(f.min_drill_nm, Some(500_000));
    assert_eq!(f.min_hole_web_nm, Some(500_000));
    assert_eq!(f.holes, 2);
    assert_eq!(f.fiducials, 1);
    assert!(f.exposed_um2[0].unwrap() > 700_000, "{f:?}");
    assert_eq!(f.exposed_um2[1], None);
    let loose = judge(&f, &profile("min_track_width_nm = 100000\n"));
    assert_eq!(loose.len(), 1);
    assert_eq!(loose[0].ok, Some(true));
    let tight = judge(
        &f,
        &profile("min_track_width_nm = 200000\nmin_annular_ring_nm = 1\n"),
    );
    assert_eq!(tight[0].ok, Some(false));
    assert_eq!(tight[1].ok, None, "no plated hole on copper");
    let json = text::facts_json(&f, &[("p".to_owned(), tight.clone())]);
    assert_eq!(json["format"], "phoenix-gerber-facts/1");
    for lang in eh3d_phoenix_rules::Lang::ALL {
        let t = text::facts_text(&f, &[("p".to_owned(), tight.clone())], lang);
        assert!(t.contains("min_track_width_nm = 150000"), "{t}");
    }
}

#[test]
fn the_markers_are_numbered_by_face_and_the_report_has_one_level() {
    let thin = "%ADD10C,0.050000*%\nD10*\nX0Y0D02*\nX2000000Y0D01*\n";
    let files = [top(thin), bottom(thin)];
    let files_set = set(&files);
    let r = check_set(
        &files_set,
        &profile("min_track_width_nm = 100000\n"),
        &settings(""),
    );
    assert_eq!(report_level(&r), GeoLevel::Block);
    let marks = markers(&r, &files_set);
    let faces: Vec<BoardFace> = marks
        .iter()
        .filter(|m| m.level == GeoLevel::Block)
        .map(|m| m.face)
        .collect();
    assert_eq!(faces, [BoardFace::Top, BoardFace::Bottom]);
    assert_eq!(marks.first().map(|m| m.number), Some(1));
    let json = text::summary_json(&r, &marks);
    assert_eq!(json["level"], "block");
    assert_eq!(json["markers"][0]["face"], "top");
    let pt = text::summary_text(&r, &marks, eh3d_phoenix_rules::Lang::Pt);
    assert!(
        pt.starts_with("REPROVADO") && pt.contains("[superior]"),
        "{pt}"
    );
}

#[test]
fn tracks_that_meet_at_an_acute_angle_are_found_only_when_asked_for() {
    // from one point a track to the right and one at about 27 degrees above it
    let corner = "%ADD11C,0.200000*%\nD11*\nX0Y0D02*\nX5000000Y0D01*\n\
                  X0Y0D02*\nX4000000Y2000000D01*\n";
    let asked = "acid_trap_min_angle_deg = 45\n";
    let off = run(&[top(corner)], "", "");
    assert_eq!(off.count(text::ACID_TRAP), 0, "{:?}", off.findings);
    let on = run(&[top(corner)], "", asked);
    assert_eq!(on.count(text::ACID_TRAP), 1, "{:?}", on.findings);
    assert!(on.passed(), "a warning");
    let blunt = run(&[top(corner)], "", "acid_trap_min_angle_deg = 20\n");
    assert_eq!(blunt.count(text::ACID_TRAP), 0, "{:?}", blunt.findings);
    // a round pad on the point fills the corner
    let padded = format!("{corner}%ADD12C,1.000000*%\nD12*\nX0Y0D03*\n");
    let under = run(&[top(&padded)], "", asked);
    assert_eq!(under.count(text::ACID_TRAP), 0, "{:?}", under.findings);
    assert!(GeoSettings::parse("acid_trap_min_angle_deg = 91\n").is_err());
    assert_eq!(GeoSettings::standard().acid_trap_min_angle_deg, 0);
}
