// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/supply.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! `phoenix supply`: reads the specification of a supply from a JSON file, designs a buck or a
//! flyback converter and writes the report in one of the eight languages, or as JSON with fixed
//! English keys. The file is read whole: a key that is missing or that is not known is refused,
//! because nothing has a default.
//!
//! Exit codes: 0 done, 3 done with quantities outside the range of the model, 1 not done, 2
//! wrong use.

use std::io::Write;

use eh3d_phoenix_rules::Lang;
use eh3d_phoenix_sim::supply::{
    design_buck, design_flyback, BuckRanges, Design, FlybackRanges, FlybackSpec, SpecError,
    SupplySpec, Validity,
};
use eh3d_phoenix_sim::supply_report::{report_text, ReportOf};
use serde_json::{json, Map, Value};

pub const SUPPLY_USAGE: &str = "\
phoenix supply [--lang xx] [--json] <specification.json>

  supply        design a power supply from a specification file: an ideal buck converter, or a
                flyback converter fed from the mains, with each quantity marked as calculated,
                estimated or assumed and as inside or outside the range of its model. The file
                holds \"topology\" (\"buck\" or \"flyback\"), \"specification\" and \"ranges\", all
                of them whole (docs/SIM_ADVANCED.md). A prototype compared with no real supply.
                Exit code 0: done; 3: done with quantities outside the model; 1: not done;
                2: wrong use
";

/// The largest specification file that is read, in bytes.
const MAX_BYTES: u64 = 64 * 1024;

/// An object of the file, with exactly the keys of `keys`.
fn object<'a>(
    value: Option<&'a Value>,
    what: &str,
    keys: &[&str],
) -> Result<&'a Map<String, Value>, String> {
    let map = value
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{what} must be an object"))?;
    if let Some(unknown) = map.keys().find(|k| !keys.contains(&k.as_str())) {
        return Err(format!("{what} has a key that is not known: {unknown}"));
    }
    if let Some(missing) = keys.iter().find(|k| !map.contains_key(**k)) {
        return Err(format!("{what} needs {missing}"));
    }
    Ok(map)
}

fn number(map: &Map<String, Value>, key: &str) -> Result<f64, String> {
    map.get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("{key} must be a number"))
}

/// A range written as `[lowest, highest]`.
fn range(map: &Map<String, Value>, key: &str) -> Result<(f64, f64), String> {
    let wrong = || format!("{key} must be [lowest, highest]");
    match map.get(key).and_then(Value::as_array).map(Vec::as_slice) {
        Some([low, high]) => {
            let low = low.as_f64().ok_or_else(wrong)?;
            let high = high.as_f64().ok_or_else(wrong)?;
            if low > high {
                return Err(wrong());
            }
            Ok((low, high))
        }
        _ => Err(wrong()),
    }
}

fn refused(error: SpecError) -> String {
    match error {
        SpecError::NotPositive(name) => format!("{name} must be a number above zero"),
        SpecError::InputRangeReversed => "the lowest input is above the highest one".to_owned(),
        SpecError::AboveOne(name) => format!("{name} is too large: it is a part of one"),
        SpecError::BulkTooSmall => {
            "the bulk capacitor cannot give the power for half a period of the line".to_owned()
        }
    }
}

fn design(text: &str) -> Result<(ReportOf, Design), String> {
    let value: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let file = object(
        Some(&value),
        "the file",
        &["topology", "specification", "ranges"],
    )?;
    match file.get("topology").and_then(Value::as_str) {
        Some("buck") => {
            let s = object(
                file.get("specification"),
                "specification",
                &[
                    "vin_min",
                    "vin_max",
                    "vout",
                    "iout_max",
                    "ripple_current_ratio",
                    "ripple_voltage",
                    "switching_hz",
                ],
            )?;
            let r = object(
                file.get("ranges"),
                "ranges",
                &["duty", "ripple_ratio", "min_load_ratio"],
            )?;
            let spec = SupplySpec {
                vin_min: number(s, "vin_min")?,
                vin_max: number(s, "vin_max")?,
                vout: number(s, "vout")?,
                iout_max: number(s, "iout_max")?,
                ripple_current_ratio: number(s, "ripple_current_ratio")?,
                ripple_voltage: number(s, "ripple_voltage")?,
                switching_hz: number(s, "switching_hz")?,
            };
            let ranges = BuckRanges {
                duty: range(r, "duty")?,
                ripple_ratio: range(r, "ripple_ratio")?,
                min_load_ratio: number(r, "min_load_ratio")?,
            };
            let design = design_buck(&spec, &ranges).map_err(refused)?;
            Ok((ReportOf::Buck, design))
        }
        Some("flyback") => {
            let s = object(
                file.get("specification"),
                "specification",
                &[
                    "vac_min",
                    "vac_max",
                    "line_hz",
                    "bulk_capacitance",
                    "vout",
                    "iout_max",
                    "diode_drop",
                    "efficiency",
                    "switching_hz",
                    "duty_max",
                    "ripple_factor",
                ],
            )?;
            let r = object(
                file.get("ranges"),
                "ranges",
                &["duty", "ripple_factor", "min_valley_ratio"],
            )?;
            let spec = FlybackSpec {
                vac_min: number(s, "vac_min")?,
                vac_max: number(s, "vac_max")?,
                line_hz: number(s, "line_hz")?,
                bulk_capacitance: number(s, "bulk_capacitance")?,
                vout: number(s, "vout")?,
                iout_max: number(s, "iout_max")?,
                diode_drop: number(s, "diode_drop")?,
                efficiency: number(s, "efficiency")?,
                switching_hz: number(s, "switching_hz")?,
                duty_max: number(s, "duty_max")?,
                ripple_factor: number(s, "ripple_factor")?,
            };
            let ranges = FlybackRanges {
                duty: range(r, "duty")?,
                ripple_factor: range(r, "ripple_factor")?,
                min_valley_ratio: number(r, "min_valley_ratio")?,
            };
            let design = design_flyback(&spec, &ranges).map_err(refused)?;
            Ok((ReportOf::Flyback, design))
        }
        _ => Err("topology must be \"buck\" or \"flyback\"".to_owned()),
    }
}

fn as_json(of: ReportOf, design: &Design) -> String {
    let quantities: Vec<Value> = design
        .quantities
        .iter()
        .map(|q| {
            json!({
                "name": q.name,
                "value": q.value,
                "unit": q.unit,
                "kind": format!("{:?}", q.kind).to_lowercase(),
                "outside": match q.validity {
                    Validity::Inside => Value::Null,
                    Validity::Outside(reason) => Value::from(format!("{reason:?}")),
                },
            })
        })
        .collect();
    let value = json!({
        "schema": "phoenix-supply/1",
        "topology": format!("{of:?}").to_lowercase(),
        "compared_with_a_real_supply": false,
        "quantities": quantities,
    });
    format!("{value:#}\n")
}

fn run(args: &[&str]) -> Result<(String, i32), (String, i32)> {
    let mut language = Lang::En;
    let mut json = false;
    let mut file = None;
    let mut iter = args.iter().copied();
    while let Some(arg) = iter.next() {
        match arg {
            "--json" => json = true,
            "--lang" => {
                language = iter.next().and_then(Lang::from_tag).ok_or((
                    "--lang needs en, es, de, fr, it, ja, zh or pt".to_owned(),
                    2,
                ))?;
            }
            other if other.starts_with("--") => return Err((format!("unknown option {other}"), 2)),
            other => {
                if file.replace(other).is_some() {
                    return Err(("only one specification at a time".to_owned(), 2));
                }
            }
        }
    }
    let file = file.ok_or(("a specification file is needed".to_owned(), 2))?;
    let unread = |e: std::io::Error| (format!("cannot read {file}: {e}"), 1);
    let size = std::fs::metadata(file).map_err(unread)?.len();
    if size > MAX_BYTES {
        return Err((
            format!("{file} is {size} bytes, the limit is {MAX_BYTES}"),
            1,
        ));
    }
    let text = std::fs::read_to_string(file).map_err(unread)?;
    let (of, design) = design(&text).map_err(|e| (e, 1))?;
    let report = if json {
        as_json(of, &design)
    } else {
        report_text(of, &design, language)
    };
    let code = if design.all_inside() { 0 } else { 3 };
    Ok((report, code))
}

/// The command.
pub(crate) fn supply_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match run(args) {
        Ok((report, code)) => {
            let _ = out.write_all(report.as_bytes());
            code
        }
        Err((message, code)) => {
            let _ = writeln!(err, "error: {message}");
            if code == 2 {
                let _ = err.write_all(SUPPLY_USAGE.as_bytes());
            }
            code
        }
    }
}
