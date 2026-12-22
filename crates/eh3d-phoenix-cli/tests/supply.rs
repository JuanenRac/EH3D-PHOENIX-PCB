// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/supply.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! `phoenix supply` run as a program on specification files written by the test.

use eh3d_phoenix_cli::run as run_cli;
use std::path::PathBuf;

const FLYBACK: &str = r#"{
  "topology": "flyback",
  "specification": {"vac_min": 90, "vac_max": 264, "line_hz": 50, "bulk_capacitance": 1e-4,
    "vout": 12, "iout_max": 2, "diode_drop": 0.5, "efficiency": 0.8, "switching_hz": 100000,
    "duty_max": 0.45, "ripple_factor": 0.5},
  "ranges": {"duty": [0.1, 0.5], "ripple_factor": [0.25, 1.0], "min_valley_ratio": 0.7}
}"#;

fn file(name: &str, text: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("phoenix-supply-test-{name}.json"));
    std::fs::write(&path, text).unwrap();
    path
}

struct Output {
    status: Status,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

struct Status(i32);

impl Status {
    fn code(&self) -> Option<i32> {
        Some(self.0)
    }
}

fn run(args: &[&str]) -> Output {
    let mut list = vec!["supply".to_owned()];
    list.extend(args.iter().map(|a| (*a).to_owned()));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run_cli(&list, &mut out, &mut err);
    Output {
        status: Status(code),
        stdout: out,
        stderr: err,
    }
}

#[test]
fn the_report_of_a_flyback_in_the_language_asked_for() {
    let path = file("flyback", FLYBACK);
    let path_text = path.to_str().unwrap();
    let out = run(&["--lang", "es", path_text]);
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.starts_with("Convertidor flyback"), "{text}");
    assert!(text.contains("inductancia del primario"), "{text}");
    let out = run(&["--json", path_text]);
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["topology"], "flyback");
    assert_eq!(value["quantities"][0]["name"], "input_power");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn outside_the_model_is_said_and_a_broken_file_is_refused() {
    let path = file(
        "outside",
        &FLYBACK.replace("\"ripple_factor\": 0.5}", "\"ripple_factor\": 1.5}"),
    );
    let out = run(&[path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("discontinuous conduction"), "{text}");
    std::fs::remove_file(path).unwrap();

    for (name, broken, said) in [
        (
            "unknown",
            FLYBACK.replace("\"line_hz\"", "\"line\""),
            "not known",
        ),
        (
            "missing",
            FLYBACK.replace("\"line_hz\": 50, ", ""),
            "needs line_hz",
        ),
        ("small", FLYBACK.replace("1e-4", "1e-6"), "bulk capacitor"),
    ] {
        let path = file(name, &broken);
        let out = run(&[path.to_str().unwrap()]);
        assert_eq!(out.status.code(), Some(1), "{name}");
        assert!(out.stdout.is_empty());
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(message.contains(said), "{message}");
        std::fs::remove_file(path).unwrap();
    }
    assert_eq!(run(&[]).status.code(), Some(2));
}
