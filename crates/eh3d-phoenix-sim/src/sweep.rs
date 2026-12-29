// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sim/src/sweep.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The DC sweeps that need more than one circuit: a sweep of the temperature (`temp` in the place
//! of a source) and a nested sweep, in which an inner sweep is run again for each value of an
//! outer one.

use serde_json::json;

use crate::circuit::Circuit;
use crate::codes::{SimError, ANALYSIS_INVALID, LIMIT_EXCEEDED, UNDEFINED};
use crate::dc::{dc_sweep, operating_point, sweep_values, DcRequest, DcResult};
use crate::netlist::{Kind, Netlist};
use crate::output::KIND;
use crate::settings::SimSettings;
use crate::step::set_element;
use crate::units::format_number;

/// The name that stands for the temperature in a sweep, in degrees Celsius.
pub const TEMP: &str = "temp";

/// The result of a sweep.
#[derive(Debug, Clone, PartialEq)]
pub struct SweepResult {
    /// The labels of the unknowns.
    pub labels: Vec<String>,
    /// How many of the labels are node voltages.
    pub node_count: usize,
    /// What the inner sweep moves: a source in lower case, or `temp`.
    pub inner_name: String,
    /// The values of the inner sweep.
    pub inner: Vec<f64>,
    /// What the outer sweep moves, when there is one.
    pub outer_name: Option<String>,
    /// The values of the outer sweep (empty without one).
    pub outer: Vec<f64>,
    /// The unknowns at each point, the inner sweep moving fastest.
    pub values: Vec<Vec<f64>>,
    /// The largest residual over all the points.
    pub residual: f64,
}

impl SweepResult {
    /// The result without its outer sweep, as a plain DC sweep.
    pub fn to_dc(&self) -> DcResult {
        DcResult {
            labels: self.labels.clone(),
            node_count: self.node_count,
            source: self.inner_name.clone(),
            sweep: self.inner.clone(),
            values: self.values.clone(),
            iterations: 0,
            restarts: 0,
            residual: self.residual,
        }
    }
}

fn check_temperature(value: f64) -> Result<(), SimError> {
    if value.is_finite() && value > -273.15 {
        Ok(())
    } else {
        Err(SimError::new(
            ANALYSIS_INVALID,
            "DC sweep: the temperature must be above absolute zero".to_string(),
        ))
    }
}

/// Runs a DC sweep of a source or of the temperature, alone or inside an outer one.
pub fn sweep(
    netlist: &Netlist,
    settings: &SimSettings,
    inner: &DcRequest,
    outer: Option<&DcRequest>,
) -> Result<SweepResult, SimError> {
    let name = |r: &DcRequest| r.source.trim().to_lowercase();
    let inner_name = name(inner);
    let outer_name = outer.map(name);
    if outer_name.as_ref() == Some(&inner_name) {
        return Err(SimError::new(
            ANALYSIS_INVALID,
            "DC sweep: the two sweeps cannot move the same thing".to_string(),
        ));
    }
    let inner_values = sweep_values(inner, settings.max_dc_points)?;
    let outer_values = match outer {
        Some(request) => sweep_values(request, settings.max_dc_points)?,
        None => Vec::new(),
    };
    if let Some(source) = outer_name.as_ref().filter(|n| *n != TEMP) {
        let independent = netlist.elements.iter().any(|e| {
            e.name.eq_ignore_ascii_case(source)
                && matches!(e.kind, Kind::Voltage(_) | Kind::Current(_))
        });
        if !independent {
            return Err(SimError::new(
                UNDEFINED,
                format!("DC sweep: {source} is not an independent source of the circuit"),
            ));
        }
    }
    let points = inner_values.len().saturating_mul(outer_values.len().max(1));
    if points > settings.max_dc_points {
        return Err(SimError::new(
            LIMIT_EXCEEDED,
            format!(
                "the DC sweep has more than max_dc_points ({}) points",
                settings.max_dc_points
            ),
        ));
    }

    let mut out = SweepResult {
        labels: Vec::new(),
        node_count: 0,
        inner_name: inner_name.clone(),
        inner: inner_values.clone(),
        outer_name: outer_name.clone(),
        outer: outer_values.clone(),
        values: Vec::new(),
        residual: 0.0,
    };
    let passes = outer_values.len().max(1);
    for pass in 0..passes {
        let mut at = settings.clone();
        let mut changed = netlist.clone();
        if let (Some(target), Some(value)) = (&outer_name, outer_values.get(pass)) {
            if target == TEMP {
                check_temperature(*value)?;
                at.temperature_c = *value;
            } else {
                set_element(&mut changed, target, *value)?;
            }
        }
        if inner_name == TEMP {
            for t in &inner_values {
                check_temperature(*t)?;
                at.temperature_c = *t;
                let circuit = Circuit::compile(&changed, &at)?;
                let point = operating_point(&circuit, &at)?;
                out.residual = out.residual.max(point.residual);
                out.node_count = point.node_count;
                out.labels = point.labels;
                push(&mut out.values, point.values, settings)?;
            }
        } else {
            let circuit = Circuit::compile(&changed, &at)?;
            let found = dc_sweep(&circuit, &at, inner)?;
            out.residual = out.residual.max(found.residual);
            out.node_count = found.node_count;
            out.labels = found.labels;
            for row in found.values {
                push(&mut out.values, row, settings)?;
            }
        }
    }
    Ok(out)
}

fn push(values: &mut Vec<Vec<f64>>, row: Vec<f64>, settings: &SimSettings) -> Result<(), SimError> {
    if (values.len() + 1).saturating_mul(row.len()) > settings.max_result_cells {
        return Err(SimError::new(
            LIMIT_EXCEEDED,
            format!(
                "the DC sweep result is larger than max_result_cells ({})",
                settings.max_result_cells
            ),
        ));
    }
    values.push(row);
    Ok(())
}

/// The sweep as a table: the outer value when there is one, the inner value, then each selected
/// unknown.
pub fn sweep_csv(r: &SweepResult, selected: &[usize]) -> String {
    let mut header: Vec<String> = Vec::new();
    if let Some(name) = &r.outer_name {
        header.push(format!("sweep({name})"));
    }
    header.push(format!("sweep({})", r.inner_name));
    header.extend(selected.iter().map(|&i| r.labels[i].clone()));
    let mut out = header.join(",");
    out.push('\n');
    let width = r.inner.len().max(1);
    for (k, row) in r.values.iter().enumerate() {
        let mut fields: Vec<String> = Vec::new();
        if r.outer_name.is_some() {
            fields.push(format_number(r.outer[k / width]));
        }
        fields.push(format_number(r.inner[k % width]));
        fields.extend(selected.iter().map(|&i| format_number(row[i])));
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    out
}

/// The sweep as JSON.
pub fn sweep_json(r: &SweepResult, selected: &[usize]) -> String {
    let labels: Vec<&String> = selected.iter().map(|&i| &r.labels[i]).collect();
    let values: Vec<Vec<f64>> = r
        .values
        .iter()
        .map(|row| selected.iter().map(|&i| row[i]).collect())
        .collect();
    let value = json!({
        "analysis": "dc",
        "kind": KIND,
        "source": r.inner_name,
        "sweep": r.inner,
        "outer_source": r.outer_name,
        "outer_sweep": r.outer,
        "labels": labels,
        "values": values,
        "residual": r.residual,
    });
    let mut text = serde_json::to_string_pretty(&value).unwrap_or_default();
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    fn request(source: &str, start: f64, stop: f64, step: f64) -> DcRequest {
        DcRequest {
            source: source.to_string(),
            start,
            stop,
            step,
        }
    }

    #[test]
    fn a_nested_sweep_of_two_sources_adds_them() {
        let s = SimSettings::default();
        let nl = parse("t\nV1 a 0 0\nV2 b a 0\nR1 b 0 1k\n", &s).unwrap();
        let r = sweep(
            &nl,
            &s,
            &request("V1", 0.0, 2.0, 1.0),
            Some(&request("v2", 0.0, 10.0, 10.0)),
        )
        .unwrap();
        let out = r.labels.iter().position(|l| l == "v(b)").unwrap();
        let got: Vec<f64> = r.values.iter().map(|row| row[out]).collect();
        for (a, b) in got.iter().zip([0.0, 1.0, 2.0, 10.0, 11.0, 12.0]) {
            assert!((a - b).abs() < 1e-9, "{got:?}");
        }
        let csv = sweep_csv(&r, &[out]);
        assert!(
            csv.starts_with("sweep(v2),sweep(v1),v(b)\n0e0,0e0,"),
            "{csv}"
        );
        assert_eq!(csv.lines().count(), 7);
        assert!(sweep_json(&r, &[out]).contains("\"outer_source\": \"v2\""));
    }

    #[test]
    fn the_temperature_is_swept_alone_and_around_a_source() {
        let s = SimSettings::default();
        let nl = parse("t\n.model dm D\nV1 in 0 5\nR1 in a 1k\nD1 a 0 dm\n", &s).unwrap();
        let alone = sweep(&nl, &s, &request("temp", -40.0, 85.0, 25.0), None).unwrap();
        let a = alone.to_dc().series("v(a)").unwrap();
        assert_eq!(a.len(), 6);
        assert!(a.windows(2).all(|w| w[1] < w[0]), "{a:?}");
        let around = sweep(
            &nl,
            &s,
            &request("v1", 1.0, 5.0, 4.0),
            Some(&request("temp", 0.0, 50.0, 50.0)),
        )
        .unwrap();
        assert_eq!(around.values.len(), 4);
        assert_eq!(around.outer, vec![0.0, 50.0]);
    }

    #[test]
    fn a_bad_sweep_is_refused() {
        let s = SimSettings::default();
        let nl = parse("t\nV1 a 0 1\nR1 a 0 1k\n", &s).unwrap();
        let code = |inner: DcRequest, outer: Option<DcRequest>| {
            sweep(&nl, &s, &inner, outer.as_ref()).unwrap_err().code
        };
        let v1 = || request("v1", 0.0, 1.0, 1.0);
        assert_eq!(code(v1(), Some(v1())), ANALYSIS_INVALID);
        assert_eq!(code(v1(), Some(request("r1", 1.0, 2.0, 1.0))), UNDEFINED);
        assert_eq!(
            code(request("temp", -300.0, 0.0, 100.0), None),
            ANALYSIS_INVALID
        );
        assert_eq!(
            code(
                request("v1", 0.0, 999.0, 1.0),
                Some(request("temp", 0.0, 999.0, 1.0))
            ),
            LIMIT_EXCEEDED
        );
    }
}
