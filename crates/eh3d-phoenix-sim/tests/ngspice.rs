// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sim/tests/ngspice.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Reference circuits with a closed-form answer, checked always, and compared with ngspice when
//! it is installed. The output says whether the comparison ran (`--nocapture` shows it); with
//! `EH3D_NGSPICE_REQUIRED=1` a machine without the engine fails the test.

use std::f64::consts::PI;

use eh3d_phoenix_sim::compare::compare_with;
use eh3d_phoenix_sim::ngspice::{find_engine, Analysis};
use eh3d_phoenix_sim::{
    ac_analysis, dc_sweep, operating_point, parse, read_netlist_file, transient, AcRequest,
    Circuit, DcRequest, Method, SimSettings, SweepKind, TranRequest,
};

fn settings() -> SimSettings {
    SimSettings::default()
}

fn circuit(text: &str) -> Circuit {
    let s = settings();
    Circuit::compile(&parse(text, &s).unwrap(), &s).unwrap()
}

const DIVIDER: &str = "divider\nV1 in 0 DC 10\nR1 in out 1k\nR2 out 0 3k\n";
const LOW_PASS: &str = "low pass\nV1 in 0 DC 0 AC 1\nR1 in out 1k\nC1 out 0 1u\n";
const CHARGE: &str = "rc step\nV1 in 0 PULSE(0 5 0 1u 1u 1 2)\nR1 in out 1k\nC1 out 0 1u\n";
const DIODE: &str = "diode\nV1 in 0 DC 5\nR1 in a 1k\nD1 a 0 dm\n.model dm D(IS=1e-14 N=1)\n";
const AMPLIFIER: &str = "common emitter\nVcc vcc 0 DC 12\nVin in 0 DC 0.65 AC 1\nRb in b 1k\nRc vcc c 1k\nQ1 c b 0 qm\n.model qm NPN(IS=1e-15 BF=100 VAF=100)\n";
const INVERTER: &str = "nmos inverter\nVdd vdd 0 DC 5\nVin in 0 DC 0\nRd vdd out 10k\nM1 out in 0 0 nm W=10u L=1u\n.model nm NMOS(VTO=1 KP=5e-5 LAMBDA=0.01)\n";
const RLC: &str =
    "rlc\nV1 in 0 DC 0 AC 1 SIN(0 1 5k)\nR1 in a 50\nL1 a out 1m ic=0\nC1 out 0 1u\nR2 out 0 10k\n";

#[test]
fn the_divider_and_the_filter_match_their_formulas() {
    let s = settings();
    let op = operating_point(&circuit(DIVIDER), &s).unwrap();
    let out = op.labels.iter().position(|l| l == "v(out)").unwrap();
    assert!((op.values[out] - 7.5).abs() < 1e-9);

    let c = circuit(LOW_PASS);
    let corner = 1.0 / (2.0 * PI * 1e3 * 1e-6);
    let request = AcRequest {
        kind: SweepKind::Linear,
        points: 1,
        start_hz: corner,
        stop_hz: corner,
    };
    let ac = ac_analysis(&c, &s, &request).unwrap();
    let v = ac.series("v(out)").unwrap()[0];
    assert!((v.re - 0.5).abs() < 1e-9 && (v.im + 0.5).abs() < 1e-9);
}

#[test]
fn the_charge_of_a_capacitor_and_a_diode_match_their_formulas() {
    let s = settings();
    let request = TranRequest {
        tstep: 1e-5,
        tstop: 1e-3,
        method: Method::Trapezoidal,
        adaptive: false,
        uic: false,
    };
    let tran = transient(&circuit(CHARGE), &s, &request).unwrap();
    let out = tran.labels.iter().position(|l| l == "v(out)").unwrap();
    let last = tran.values.last().unwrap()[out];
    // one time constant, the ramp of the edge moves the start by half of it
    let exact = 5.0 * (1.0 - (-(1e-3 - 0.5e-6) / 1e-3f64).exp());
    assert!((last - exact).abs() < 2e-3, "{last} {exact}");

    let c = circuit(DIODE);
    let op = operating_point(&c, &s).unwrap();
    let a = op.labels.iter().position(|l| l == "v(a)").unwrap();
    let v = op.values[a];
    let shockley = 1e-14 * ((v / s.thermal_voltage()).exp() - 1.0);
    assert!(((5.0 - v) / 1e3 - shockley).abs() < 1e-6, "{v}");

    let sweep = DcRequest {
        source: "vin".to_string(),
        start: 0.0,
        stop: 0.5,
        step: 0.5,
    };
    let dc = dc_sweep(&circuit(INVERTER), &s, &sweep).unwrap();
    let out = dc.labels.iter().position(|l| l == "v(out)").unwrap();
    assert!((dc.values[1][out] - 5.0).abs() < 1e-6, "cut off");
}

#[test]
fn the_reference_circuits_agree_with_ngspice_when_it_is_installed() {
    let s = settings();
    let required = std::env::var("EH3D_NGSPICE_REQUIRED").is_ok_and(|v| v == "1");
    let Some(program) = find_engine(&s).unwrap() else {
        assert!(!required, "ngspice is required here and was not found");
        println!("ngspice: NOT installed, the comparison did NOT run");
        return;
    };
    let tran = |tstep: f64, tstop: f64| {
        Analysis::Tran(TranRequest {
            tstep,
            tstop,
            method: Method::Trapezoidal,
            adaptive: false,
            uic: false,
        })
    };
    let ac = |start_hz: f64, stop_hz: f64| {
        Analysis::Ac(AcRequest {
            kind: SweepKind::Decade,
            points: 10,
            start_hz,
            stop_hz,
        })
    };
    let dc = |source: &str, stop: f64, step: f64| {
        Analysis::Dc(DcRequest {
            source: source.to_string(),
            start: 0.0,
            stop,
            step,
        })
    };
    let cases = [
        ("divider op", DIVIDER, Analysis::Op),
        ("divider dc", DIVIDER, dc("v1", 10.0, 1.0)),
        ("low pass ac", LOW_PASS, ac(1.0, 1e5)),
        ("rc step", CHARGE, tran(1e-5, 3e-3)),
        ("diode op", DIODE, Analysis::Op),
        ("diode sweep", DIODE, dc("v1", 5.0, 0.25)),
        ("amplifier op", AMPLIFIER, Analysis::Op),
        ("amplifier ac", AMPLIFIER, ac(10.0, 1e6)),
        ("inverter transfer", INVERTER, dc("vin", 5.0, 0.25)),
        ("rlc ac", RLC, ac(100.0, 1e5)),
        ("rlc sine", RLC, tran(1e-6, 1e-3)),
    ];
    let mut wrong = Vec::new();
    for (name, text, analysis) in cases {
        let netlist = parse(text, &s).unwrap();
        let comparison = compare_with(&program, &netlist, &s, &analysis).unwrap();
        println!(
            "== {name}\n{}",
            comparison.to_text(eh3d_phoenix_rules::Lang::En)
        );
        if !comparison.agrees() {
            wrong.push(name);
        }
    }
    println!("ngspice: the comparison ran");
    assert!(wrong.is_empty(), "differ from ngspice: {wrong:?}");
}

const PARAMETERS: &str = "parameters\n.global vcc\n.subckt div out params: top=1k low=3k\nR1 vcc out {top}\nR2 out 0 {low}\n.ends\n.subckt pair a b r=1k\nX1 a div top={r}\nX2 b div top={2*r} low={r}\n.ends\nV1 vcc 0 12\nX1 a b pair r=2k\nX2 c div\n";
const WARM: &str =
    "warm diode\n.temp 85\nV1 in 0 DC 5\nR1 in a 1k\nD1 a 0 dm\n.model dm D(IS=1e-14 N=1.2)\n";
const BIPOLAR: &str = "common emitter\nVcc vcc 0 DC 12\nVin in 0 DC 0.6\nRb in b 1k\nRc vcc c 1k\nQ1 c b 0 qm\n.model qm NPN(IS=1e-15 BF=100 VAF=100 XTB=1.5)\n";
const PMOS: &str = "pmos inverter\nVdd vdd 0 DC 5\nVin in 0 DC 0\nRd out 0 10k\nM1 out in vdd vdd pm W=10u L=1u\n.model pm PMOS(VTO=-1 KP=3e-5 LAMBDA=0.01)\n";

fn sweep(source: &str, start: f64, stop: f64, step: f64) -> DcRequest {
    DcRequest {
        source: source.to_string(),
        start,
        stop,
        step,
    }
}

fn alone(inner: DcRequest) -> Analysis {
    Analysis::Sweep { inner, outer: None }
}

fn nested(inner: DcRequest, outer: DcRequest) -> Analysis {
    Analysis::Sweep {
        inner,
        outer: Some(outer),
    }
}

#[test]
fn parameters_temperature_and_nested_sweeps_agree_with_ngspice_when_it_is_installed() {
    let s = settings();
    let required = std::env::var("EH3D_NGSPICE_REQUIRED").is_ok_and(|v| v == "1");
    let Some(program) = find_engine(&s).unwrap() else {
        assert!(!required, "ngspice is required here and was not found");
        println!("ngspice: NOT installed, the comparison did NOT run");
        return;
    };
    let temperature = || sweep("temp", -40.0, 85.0, 25.0);
    let cases = [
        ("parameters and a global node", PARAMETERS, Analysis::Op),
        ("diode at .temp 85", WARM, Analysis::Op),
        ("diode over temperature", DIODE, alone(temperature())),
        ("bipolar over temperature", BIPOLAR, alone(temperature())),
        ("nmos over temperature", INVERTER, alone(temperature())),
        (
            "diode curve at three temperatures",
            DIODE,
            nested(sweep("v1", 0.0, 5.0, 0.25), sweep("temp", 0.0, 100.0, 50.0)),
        ),
        (
            "nmos transfer at three supplies",
            INVERTER,
            nested(sweep("vin", 0.0, 5.0, 0.5), sweep("vdd", 3.0, 5.0, 1.0)),
        ),
        (
            "pmos transfer at two temperatures",
            PMOS,
            nested(
                sweep("vin", 0.0, 5.0, 0.5),
                sweep("temp", -20.0, 100.0, 120.0),
            ),
        ),
        (
            "bipolar transfer over temperature",
            BIPOLAR,
            nested(
                sweep("temp", -20.0, 80.0, 50.0),
                sweep("vin", 0.5, 0.7, 0.1),
            ),
        ),
    ];
    let mut wrong = Vec::new();
    for (name, text, analysis) in cases {
        let netlist = parse(text, &s).unwrap();
        let settings = s.for_netlist(&netlist);
        let comparison = compare_with(&program, &netlist, &settings, &analysis).unwrap();
        println!(
            "== {name}\n{}",
            comparison.to_text(eh3d_phoenix_rules::Lang::En)
        );
        if !comparison.agrees() {
            wrong.push(name);
        }
    }

    // netlists read from files: a corner of a library, and the netlists of the tutorials
    let folder = std::env::temp_dir().join(format!("phoenix-sim-real-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("corners.lib"),
        ".lib typical\n.model dm D(IS=1e-14 RS=1)\n.endl\n.lib fast\n.model dm D(IS=4e-14 RS=0.5)\n.endl\n",
    )
    .unwrap();
    let main = folder.join("main.cir");
    std::fs::write(
        &main,
        "corner\n.lib corners.lib fast\n.global in\n.subckt clamp out params: r=1k\nR1 in out {r}\nD1 out 0 dm\n.ends\nV1 in 0 DC 5\nX1 a clamp\nX2 b clamp r=220\n",
    )
    .unwrap();
    let tutorial = |name: &str| {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/tutorials")
            .join(name)
    };
    let tran = Analysis::Tran(TranRequest {
        tstep: 1e-5,
        tstop: 3e-3,
        method: Method::Trapezoidal,
        adaptive: false,
        uic: false,
    });
    let low_pass = Analysis::Ac(AcRequest {
        kind: SweepKind::Decade,
        points: 10,
        start_hz: 10.0,
        stop_hz: 1e5,
    });
    let files = [
        ("library corner", main, Analysis::Op),
        ("tutorial rc_ac", tutorial("rc_ac.cir"), low_pass),
        ("tutorial rc_step", tutorial("rc_step.cir"), tran),
    ];
    for (name, path, analysis) in files {
        let netlist = read_netlist_file(&path, None, &s).unwrap();
        let comparison = compare_with(&program, &netlist, &s, &analysis).unwrap();
        println!(
            "== {name}\n{}",
            comparison.to_text(eh3d_phoenix_rules::Lang::En)
        );
        if !comparison.agrees() {
            wrong.push(name);
        }
    }
    std::fs::remove_dir_all(&folder).unwrap();
    println!("ngspice: the comparison of the new features ran");
    assert!(wrong.is_empty(), "differ from ngspice: {wrong:?}");
}
