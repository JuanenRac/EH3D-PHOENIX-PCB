// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-autoroute/tests/quality.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The quality and the time of the autorouter on a set of boards that the test makes itself from
//! fixed formulas: pads on a lattice, nets of two to four pads that lie near each other, a part of
//! the pads through the board. For each board the test counts the connections routed, the vias,
//! the length of the tracks, the nodes expanded and the tracks torn up.
//!
//! The quick test routes the small board and holds it to a floor; the table of all the boards is
//! printed by the test that is left out of a normal run:
//! `cargo test --release -p eh3d-phoenix-autoroute --test quality -- --ignored --nocapture`.

use std::time::Instant;

use eh3d_phoenix_autoroute::synthetic::{board_of, rules, Case, CASES};
use eh3d_phoenix_autoroute::{autoroute, AutorouteConfig, AutoroutePlan, Request};
use eh3d_phoenix_route::RouteSettings;

fn route(case: &Case) -> (AutoroutePlan, u128) {
    let board = board_of(case);
    let started = Instant::now();
    let plan = autoroute(
        &board,
        &rules(),
        &RouteSettings::default(),
        &AutorouteConfig::default(),
        &Request::default(),
    )
    .unwrap();
    (plan, started.elapsed().as_millis())
}

fn line(case: &Case, plan: &AutoroutePlan, ms: u128) -> String {
    let r = &plan.report;
    format!(
        "AUTOROUTE {}: connections {}/{} ({:.1} %), vias {}, length {:.1} mm, expansions {}, ripups {}, errors {}->{}, {} ms",
        case.name,
        r.connections_routed,
        r.connections_total,
        100.0 * r.connections_routed as f64 / r.connections_total.max(1) as f64,
        r.vias_added,
        r.length_nm as f64 / 1e6,
        r.expansions,
        r.ripups,
        r.errors_before,
        r.errors_after,
        ms
    )
}

#[test]
fn making_room_for_what_is_left_never_loses_a_connection() {
    let mut gained = 0;
    for seed in [3_u64, 7, 19] {
        let case = Case {
            name: "crowded",
            width_mm: 16,
            height_mm: 16,
            pitch_nm: 2_000_000,
            nets: 22,
            seed,
        };
        let board = board_of(&case);
        let run = |rescue_rips: u32| {
            let cfg = AutorouteConfig {
                rescue_rips,
                ..AutorouteConfig::default()
            };
            autoroute(
                &board,
                &rules(),
                &RouteSettings::default(),
                &cfg,
                &Request::default(),
            )
            .unwrap()
        };
        let (without, with) = (run(0), run(AutorouteConfig::default().rescue_rips));
        let (a, b) = (&without.report, &with.report);
        println!(
            "RESCUE seed {seed}: {} -> {} of {}",
            a.connections_routed, b.connections_routed, b.connections_total
        );
        assert!(b.connections_routed >= a.connections_routed, "seed {seed}");
        assert!(b.errors_after <= b.errors_before, "seed {seed}");
        assert_eq!(
            run(AutorouteConfig::default().rescue_rips).board_after,
            with.board_after
        );
        gained += b.connections_routed - a.connections_routed;
    }
    println!("RESCUE gained {gained}");
}

#[test]
fn the_small_board_of_the_set_is_routed_the_same_twice_and_adds_no_rule_error() {
    let case = &CASES[0];
    let (first, ms) = route(case);
    println!("{}", line(case, &first, ms));
    let (second, _) = route(case);
    assert_eq!(first.report, second.report);
    assert_eq!(first.board_after, second.board_after);
    let r = &first.report;
    assert!(
        r.errors_after <= r.errors_before,
        "{}",
        line(case, &first, ms)
    );
    assert!(
        r.connections_routed * 100 >= r.connections_total * 80,
        "{}",
        line(case, &first, ms)
    );
}

#[test]
#[ignore = "the table of the whole set takes long in a debug build"]
fn the_table_of_the_boards_of_the_set() {
    for case in &CASES {
        let (plan, ms) = route(case);
        println!("{}", line(case, &plan, ms));
    }
    let none = AutorouteConfig {
        optimize_passes: 0,
        ..AutorouteConfig::default()
    };
    for case in &CASES {
        let board = board_of(case);
        let started = Instant::now();
        let plan = autoroute(
            &board,
            &rules(),
            &RouteSettings::default(),
            &none,
            &Request::default(),
        )
        .unwrap();
        println!(
            "no pass: {}",
            line(case, &plan, started.elapsed().as_millis())
        );
    }
}
