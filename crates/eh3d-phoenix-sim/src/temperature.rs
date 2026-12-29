// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sim/src/temperature.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The temperature dependence of the semiconductor models, from the usual equations of the
//! textbooks on semiconductor device modelling. The parameters of a model are given at the
//! nominal temperature (`tnom_c`); at another temperature
//!
//! * diode: `IS` follows `(T/Tn)^(XTI/N) exp((T/Tn - 1) EG / (N Vt))`;
//! * bipolar transistor: `IS` follows `(T/Tn)^XTI exp((T/Tn - 1) EG / Vt)` and `BF`, `BR`
//!   follow `(T/Tn)^XTB`;
//! * MOSFET: `KP` follows `(T/Tn)^-1.5`, and `VTO` moves with the surface potential `PHI` and the
//!   energy gap of silicon.
//!
//! The junction capacitances and potentials, the breakdown voltage, the parasitic resistances,
//! the resistors, capacitors and inductors, and the macromodels do not change.

use crate::codes::{SimError, ANALYSIS_INVALID};
use crate::netlist::Model;
use crate::settings::{SimSettings, BOLTZMANN, CHARGE};

const KELVIN: f64 = 273.15;

/// The energy gap of silicon in electronvolt at a temperature in kelvin.
fn silicon_gap(kelvin: f64) -> f64 {
    1.16 - 7.02e-4 * kelvin * kelvin / (kelvin + 1108.0)
}

/// Moves a model from the nominal temperature to the temperature of the settings. At the nominal
/// temperature nothing changes.
pub fn adjust(model: &mut Model, s: &SimSettings) -> Result<(), SimError> {
    if s.temperature_c == s.tnom_c {
        return Ok(());
    }
    let t = s.temperature_c + KELVIN;
    let tn = s.tnom_c + KELVIN;
    let ratio = t / tn;
    let vt = BOLTZMANN * t / CHARGE;
    let usable = |v: f64| {
        if v.is_finite() && v > 0.0 {
            Ok(v)
        } else {
            Err(SimError::new(
                ANALYSIS_INVALID,
                format!(
                    "a model cannot be taken to {} degrees Celsius",
                    s.temperature_c
                ),
            ))
        }
    };
    match model {
        Model::Diode(m) => {
            let exponent = (ratio - 1.0) * m.eg / (m.n * vt) + m.xti / m.n * ratio.ln();
            m.is = usable(m.is * exponent.exp())?;
        }
        Model::Bjt(m) => {
            let exponent = (ratio - 1.0) * m.eg / vt + m.xti * ratio.ln();
            m.is = usable(m.is * exponent.exp())?;
            let gain = ratio.powf(m.xtb);
            m.bf = usable(m.bf * gain)?;
            m.br = usable(m.br * gain)?;
        }
        Model::Mos(m) => {
            m.kp = usable(m.kp / ratio.powf(1.5))?;
            let phi =
                ratio * m.phi - 3.0 * vt * ratio.ln() - ratio * silicon_gap(tn) + silicon_gap(t);
            let sign = if m.pmos { -1.0 } else { 1.0 };
            m.vto += (silicon_gap(tn) - silicon_gap(t)) / 2.0 + sign * (phi - m.phi) / 2.0;
            m.phi = usable(phi)?;
        }
        Model::Opamp(_) | Model::Comparator(_) | Model::Switch(_) => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::circuit::Circuit;
    use crate::dc::operating_point;
    use crate::parse::parse;

    fn value(text: &str, temperature_c: f64, label: &str) -> f64 {
        let s = SimSettings {
            temperature_c,
            ..SimSettings::default()
        };
        let c = Circuit::compile(&parse(text, &s).unwrap(), &s).unwrap();
        operating_point(&c, &s).unwrap().get(label).unwrap()
    }

    #[test]
    fn the_voltage_of_a_diode_falls_about_two_millivolts_per_degree() {
        let text = "t\n.model dm D(IS=1e-14 N=1)\nI1 0 a 1m\nD1 a 0 dm\n";
        let slope = (value(text, 37.0, "v(a)") - value(text, 17.0, "v(a)")) / 20.0;
        assert!((-2.5e-3..-1.5e-3).contains(&slope), "{slope}");
    }

    #[test]
    fn nothing_moves_at_the_nominal_temperature() {
        let s = SimSettings::default();
        let nl = parse("t\n.model nm NMOS(VTO=1)\nR1 a 0 1\n", &s).unwrap();
        let mut model = nl.models["nm"].clone();
        adjust(&mut model, &s).unwrap();
        assert_eq!(model, nl.models["nm"]);
    }

    #[test]
    fn a_warm_mosfet_has_a_lower_threshold_and_less_mobility() {
        let warm = SimSettings {
            temperature_c: 125.0,
            ..SimSettings::default()
        };
        for (kind, vto, sign) in [("NMOS", 1.0, 1.0), ("PMOS", -1.0, -1.0)] {
            let nl = parse(
                &format!("t\n.model m {kind}(VTO={vto} KP=1e-4)\nR1 a 0 1\n"),
                &warm,
            )
            .unwrap();
            let mut model = nl.models["m"].clone();
            adjust(&mut model, &warm).unwrap();
            let Model::Mos(m) = model else {
                panic!("not a MOSFET");
            };
            assert!(m.kp < 0.7e-4, "{}", m.kp);
            assert!(sign * m.vto < 1.0 && sign * m.vto > 0.7, "{}", m.vto);
        }
    }
}
