// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-rfgen/tests/short_stub.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A short-circuited stub in the fabrication files: the via at its end must reach the copper of
//! the reference plane, or the stub is made open.

use eh3d_parser_gerber::{Operation, Polarity};
use eh3d_phoenix_export::{build as fab, verify, FileRole, Profile};
use eh3d_phoenix_model::{DeterministicRandom, IdGenerator, StepClock};
use eh3d_phoenix_rfgen::{
    generate, new_board, parse_stackup_file, Environment, Kind, Params, Request, RfgenSettings,
};
use eh3d_phoenix_stackup::StackupSettings;

const STACKUP: &str = r#"{"stackup": {"name": "two-layer", "layers": [
  {"kind": "copper", "name": "top", "thickness": {"um": 35.0}},
  {"kind": "core", "name": "core", "thickness_nm": 1600000, "material": "fr4"},
  {"kind": "copper", "name": "bottom", "thickness": {"um": 35.0}}]},
  "materials": [
  {"name": "fr4", "dk_points": [[0.001, 4.4], [200.0, 4.4]], "df_points": [[0.001, 0.02], [200.0, 0.02]]}
]}"#;

fn short_cases() -> Vec<(Kind, Params)> {
    vec![
        (Kind::StubShort, Params::new()),
        (
            Kind::StubMatch,
            Params::new()
                .with("load_re", "30")
                .with("load_im", "20")
                .with("termination", "short"),
        ),
    ]
}

#[test]
fn the_via_of_a_short_stub_reaches_the_reference_plane_in_the_gerber_files() {
    let (stackup, materials) = parse_stackup_file(STACKUP).unwrap();
    let settings = RfgenSettings {
        ground_pour: true,
        ..RfgenSettings::default()
    };
    let env = Environment::new(
        &stackup,
        &materials,
        None,
        1.0,
        settings,
        StackupSettings::default(),
    )
    .unwrap();
    for (kind, params) in short_cases() {
        let mut generator = IdGenerator::new(
            StepClock::new(1_700_000_000_000, 1),
            DeterministicRandom::new(5),
        );
        let mut next = move || generator.generate().unwrap();
        let board = new_board(&env, "stub", &mut next).unwrap();
        let made = generate(&env, &board, &Request::new(kind, params), &mut next).unwrap();
        let rules = made.report.rules.as_ref().unwrap();
        assert!(rules.passes, "{:?}", rules.findings);

        let via = made.board.vias.values().next().unwrap();
        let set = fab(&made.board, &Profile::default()).unwrap();
        assert!(verify(&made.board, &Profile::default(), &set).is_empty());
        let plane = set
            .files
            .iter()
            .find(|f| matches!(f.role, FileRole::Layer { layer, .. } if layer == via.to_layer))
            .unwrap();
        let read = eh3d_parser_gerber::parse(plane.text());
        let (x, y) = (
            via.at.x_nm.get() as f64 * 1.0e-6,
            via.at.y_nm.get() as f64 * 1.0e-6,
        );
        let mut clear = false;
        let mut at_the_via = 0;
        for command in &read.commands {
            match &command.op {
                Operation::Polarity(polarity) => clear = *polarity == Polarity::Clear,
                Operation::Flash { at }
                    if (at.x - x).abs() < 1.0e-5 && (at.y - y).abs() < 1.0e-5 =>
                {
                    assert!(
                        !clear,
                        "{}: the plane is cleared around the via",
                        kind.name()
                    );
                    at_the_via += 1;
                }
                _ => {}
            }
        }
        assert_eq!(at_the_via, 1, "{}: the via itself", kind.name());
        assert_eq!(made.board.nets[&via.net].name, "GND", "{}", kind.name());
    }
}
