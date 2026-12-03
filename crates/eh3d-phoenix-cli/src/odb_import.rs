// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `odb-import`: read an ODB++ job from its archive (`.tgz`, `.tar.gz`, `.tar` or
//! `.zip`) as read-only data for review: the matrix with its layers and, for one step, the
//! profile, the features, the drill tools, the components, the nets, the EDA data and the zones of
//! a rigid-flex board.
//!
//! The archive is only read. `--out` writes the JSON summary to a file that does not exist yet; an
//! existing file, and the archive itself, are refused. Every file of the job that cannot be read
//! is listed with its path and its code (`PHOENIX-GBR-nnn`, in the language of `--lang`) and the
//! rest of the job is still reported.
//!
//! Exit codes: 0 done, 1 the job was read but some of its files could not be, 2 the arguments,
//! the archive (or its matrix) or the output are unusable.

use std::io::Write;

use eh3d_phoenix_gerber::codes::{GbrError, INPUT_TOO_LARGE, INPUT_UNREADABLE, OPTION_INVALID};
use eh3d_phoenix_gerber::{
    read_odb_job, ArchiveLimits, OdbAddType, OdbContext, OdbFeature, OdbFeatures, OdbJobData,
    OdbJobLimits, OdbLayerKind, OdbPoint, OdbSegment, OdbUnits, OdbZoneKind,
};
use eh3d_phoenix_rules::Lang;
use serde_json::{json, Value};

use crate::gerber_import::{load_settings, write_new};

pub(crate) const USAGE: &str = "\
phoenix odb-import [--config FILE] [--step NAME] [--json] [--lang CODE] [--out FILE]
                   <job.tgz | job.tar | job.zip>

  odb-import    read an ODB++ job from its archive as read-only data for review: the matrix with
                its layers and, for one step, the profile, the features (lines, pads, arcs, texts
                and surfaces), the drill tools, the components, the nets, the EDA data and the
                zones of a rigid-flex board, with a code for every file that could not be read;
                the archive is only read
  --config FILE the limits (default: config/gerber_import.cfg when it exists), among them the
                size that a file packed with compress (.Z) may unpack to
  --step NAME   the step to read (default: the first step of the matrix)
  --out FILE    write the JSON summary to a new file (an existing file is never replaced)
  --json        print the summary as JSON
  --lang CODE   the messages in en, es, de, fr, it, ja, zh or pt
";

#[derive(Default)]
struct Options {
    json: bool,
    lang: Option<Lang>,
    step: Option<String>,
    out: Option<String>,
    config: Option<String>,
    inputs: Vec<String>,
}

fn parse_options(args: &[&str]) -> Result<Options, GbrError> {
    let mut o = Options::default();
    let bad = |what: &str| GbrError::new(OPTION_INVALID, what.to_owned());
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| -> Result<String, GbrError> {
            iter.next()
                .map(|v| (*v).to_owned())
                .ok_or_else(|| bad(&format!("{name} needs a value")))
        };
        match *arg {
            "--json" => o.json = true,
            "--lang" => {
                let tag = value("--lang")?;
                o.lang = Some(Lang::from_tag(&tag).ok_or_else(|| bad("unknown language code"))?);
            }
            "--step" => o.step = Some(value("--step")?),
            "--out" => o.out = Some(value("--out")?),
            "--config" => o.config = Some(value("--config")?),
            other if other.starts_with("--") => {
                return Err(GbrError::new(
                    OPTION_INVALID,
                    format!("unknown option {other}"),
                ))
            }
            other => o.inputs.push(other.to_owned()),
        }
    }
    if o.inputs.len() > 1 {
        return Err(bad("one archive at a time"));
    }
    Ok(o)
}

/// The bytes of the archive, after a check of what it is and of its size.
fn read_archive_file(path: &str) -> Result<Vec<u8>, GbrError> {
    let meta = std::fs::metadata(path)
        .map_err(|e| GbrError::new(INPUT_UNREADABLE, format!("{path}: {e}")))?;
    if !meta.is_file() {
        return Err(GbrError::new(
            INPUT_UNREADABLE,
            format!("{path} is not a file"),
        ));
    }
    let limit = ArchiveLimits::default().max_input_bytes as u64;
    if meta.len() > limit {
        return Err(GbrError::new(
            INPUT_TOO_LARGE,
            format!("{path} is {} bytes, the limit is {limit}", meta.len()),
        ));
    }
    std::fs::read(path).map_err(|e| GbrError::new(INPUT_UNREADABLE, format!("{path}: {e}")))
}

fn mm(nm: i64) -> f64 {
    nm as f64 / 1_000_000.0
}

fn kind_name(kind: OdbLayerKind) -> &'static str {
    match kind {
        OdbLayerKind::Signal => "signal",
        OdbLayerKind::PowerGround => "power_ground",
        OdbLayerKind::Mixed => "mixed",
        OdbLayerKind::SolderMask => "solder_mask",
        OdbLayerKind::SolderPaste => "solder_paste",
        OdbLayerKind::SilkScreen => "silk_screen",
        OdbLayerKind::Drill => "drill",
        OdbLayerKind::Rout => "rout",
        OdbLayerKind::Document => "document",
        OdbLayerKind::Component => "component",
        OdbLayerKind::Dielectric => "dielectric",
        OdbLayerKind::Mask => "mask",
    }
}

fn add_type_name(add: &OdbAddType) -> String {
    match add {
        OdbAddType::Coverlay => "coverlay".to_owned(),
        OdbAddType::PgFlex => "pg_flex".to_owned(),
        OdbAddType::Stiffener => "stiffener".to_owned(),
        OdbAddType::Other(word) => word.to_ascii_lowercase(),
    }
}

fn units_name(units: Option<OdbUnits>) -> Value {
    match units {
        Some(OdbUnits::Inch) => json!("inch"),
        Some(OdbUnits::Mm) => json!("mm"),
        None => Value::Null,
    }
}

/// The box of the outline of a profile, in millimetres: the points of the contours (the arcs are
/// taken at their ends).
fn outline_bounds(profile: &OdbFeatures) -> Option<[f64; 4]> {
    let mut points: Vec<OdbPoint> = Vec::new();
    for feature in &profile.features {
        if let OdbFeature::Surface { contours, .. } = feature {
            for contour in contours {
                points.push(contour.start);
                for segment in &contour.segments {
                    match segment {
                        OdbSegment::Line { to } | OdbSegment::Arc { to, .. } => points.push(*to),
                    }
                }
            }
        }
    }
    let first = points.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
    for p in &points {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    Some([mm(x0), mm(y0), mm(x1), mm(y1)])
}

/// What a job holds, as JSON.
fn summary_json(job: &OdbJobData, lang: Lang) -> Value {
    let info = |key: &str| {
        job.info
            .as_ref()
            .and_then(|i| i.get(key))
            .map_or(Value::Null, |v| json!(v))
    };
    let version = match (
        job.info.as_ref().and_then(|i| i.get("ODB_VERSION_MAJOR")),
        job.info.as_ref().and_then(|i| i.get("ODB_VERSION_MINOR")),
    ) {
        (Some(major), Some(minor)) => json!(format!("{major}.{minor}")),
        (Some(major), None) => json!(major),
        _ => Value::Null,
    };
    let layers: Vec<Value> = job
        .matrix
        .layers
        .iter()
        .zip(&job.step.layers)
        .map(|(layer, data)| {
            let features = data.features.as_ref().map(|f| {
                let c = f.counts();
                json!({
                    "lines": c.lines,
                    "pads": c.pads,
                    "arcs": c.arcs,
                    "texts": c.texts,
                    "surfaces": c.surfaces,
                    "symbols": f.symbols.len(),
                })
            });
            let context = match layer.context {
                OdbContext::Board => "board",
                OdbContext::Misc => "misc",
            };
            let drills = data
                .features
                .as_ref()
                .filter(|_| layer.kind == OdbLayerKind::Drill);
            let add_type = layer.add_type.as_ref().map(add_type_name);
            let holes = drills.map(|f| f.holes().len());
            let slots = drills.map(|f| f.slots().len());
            json!({
                "row": layer.row,
                "name": layer.name,
                "context": context,
                "kind": kind_name(layer.kind),
                "add_type": add_type,
                "positive": layer.positive,
                "features": features,
                "holes": holes,
                "slots": slots,
                "tools": data.tools.as_ref().map(|t| t.tools.len()),
                "components": data.components.as_ref().map(|c| c.components.len()),
                "attributes": data.attributes.as_ref().map(|a| a.entries.len()),
            })
        })
        .collect();
    let zones: Vec<Value> = job
        .step
        .zones
        .iter()
        .map(|zone| {
            let kind = match &zone.kind {
                OdbZoneKind::Rigid => "rigid",
                OdbZoneKind::Flex => "flex",
                OdbZoneKind::Other(_) => "other",
            };
            let names: Vec<String> = zone
                .layers(&job.matrix)
                .iter()
                .map(|l| l.name.clone())
                .collect();
            json!({
                "name": zone.name,
                "kind": kind,
                "layers": names,
                "contours": zone.contours.len(),
            })
        })
        .collect();
    let findings: Vec<Value> = job
        .findings
        .iter()
        .map(|f| {
            json!({
                "path": f.path,
                "code": f.error.code,
                "line": f.error.line,
                "message": f.error.message(lang),
            })
        })
        .collect();
    json!({
        "schema": "phoenix-odb-import/1",
        "job": {
            "name": info("JOB_NAME"),
            "version": version,
            "source": info("ODB_SOURCE"),
            "units": units_name(job.units),
            "steps": job.steps,
            "step": job.step.name,
            "rigid_flex": job.matrix.is_rigid_flex(),
        },
        "layers": layers,
        "unpacked": job.unpacked,
        "profile": job.step.profile.as_ref().map(|p| json!({
            "contours": p.outline().map_or(0, <[_]>::len),
            "bounds_mm": outline_bounds(p),
        })),
        "eda": job.step.eda.as_ref().map(|e| json!({
            "layers": e.layers.len(),
            "nets": e.nets.len(),
            "packages": e.packages.len(),
        })),
        "netlist": job.step.netlist.as_ref().map(|n| json!({
            "nets": n.nets.len(),
            "points": n.points.len(),
        })),
        "zones": zones,
        "findings": findings,
    })
}

/// What a job holds, as text.
fn summary_text(job: &OdbJobData, lang: Lang) -> String {
    let mut text = String::new();
    let get = |key: &str| {
        job.info
            .as_ref()
            .and_then(|i| i.get(key))
            .unwrap_or("-")
            .to_owned()
    };
    text.push_str(&format!(
        "job {}: ODB++ {}.{}, {}, units {}\n",
        get("JOB_NAME"),
        get("ODB_VERSION_MAJOR"),
        get("ODB_VERSION_MINOR"),
        get("ODB_SOURCE"),
        match job.units {
            Some(OdbUnits::Inch) => "inch",
            Some(OdbUnits::Mm) => "mm",
            None => "-",
        }
    ));
    text.push_str(&format!(
        "step {} of {}{}\n",
        job.step.name,
        job.steps.join(", "),
        if job.matrix.is_rigid_flex() {
            ", rigid-flex"
        } else {
            ""
        }
    ));
    text.push_str(&format!("layers {}:\n", job.matrix.layers.len()));
    for (layer, data) in job.matrix.layers.iter().zip(&job.step.layers) {
        let mut line = format!(
            "  {:>3} {} {}",
            layer.row,
            layer.name,
            kind_name(layer.kind)
        );
        if let Some(add) = &layer.add_type {
            line.push_str(&format!(" ({})", add_type_name(add)));
        }
        if layer.context == OdbContext::Misc {
            line.push_str(" [not on the board]");
        }
        if let Some(f) = &data.features {
            let c = f.counts();
            line.push_str(&format!(
                ": {} lines, {} pads, {} arcs, {} texts, {} surfaces",
                c.lines, c.pads, c.arcs, c.texts, c.surfaces
            ));
            if layer.kind == OdbLayerKind::Drill {
                line.push_str(&format!(
                    ", {} holes, {} slots",
                    f.holes().len(),
                    f.slots().len()
                ));
            }
        }
        if let Some(t) = &data.tools {
            line.push_str(&format!(", {} tools", t.tools.len()));
        }
        if let Some(c) = &data.components {
            line.push_str(&format!(", {} components", c.components.len()));
        }
        text.push_str(&line);
        text.push('\n');
    }
    if let Some(p) = &job.step.profile {
        match outline_bounds(p) {
            Some([x0, y0, x1, y1]) => text.push_str(&format!(
                "profile: {} contours, {:.3} by {:.3} mm\n",
                p.outline().map_or(0, <[_]>::len),
                x1 - x0,
                y1 - y0
            )),
            None => text.push_str("profile: no outline\n"),
        }
    }
    if let Some(e) = &job.step.eda {
        text.push_str(&format!(
            "eda: {} nets, {} packages\n",
            e.nets.len(),
            e.packages.len()
        ));
    }
    if let Some(n) = &job.step.netlist {
        text.push_str(&format!(
            "netlist: {} nets, {} points\n",
            n.nets.len(),
            n.points.len()
        ));
    }
    for zone in &job.step.zones {
        let names: Vec<String> = zone
            .layers(&job.matrix)
            .iter()
            .map(|l| l.name.clone())
            .collect();
        text.push_str(&format!(
            "zone {} ({} layers: {})\n",
            zone.name,
            names.len(),
            names.join(", ")
        ));
    }
    if !job.unpacked.is_empty() {
        text.push_str(&format!("unpacked from .Z: {}\n", job.unpacked.join(", ")));
    }
    text.push_str(&format!("findings {}:\n", job.findings.len()));
    for finding in &job.findings {
        text.push_str(&format!(
            "  {}: {}\n",
            finding.path,
            finding.error.message(lang)
        ));
    }
    text
}

pub(crate) fn odb_import_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(error) => {
            let _ = writeln!(err, "error {}", error.message(Lang::En));
            let _ = err.write_all(USAGE.as_bytes());
            return 2;
        }
    };
    let lang = options.lang.unwrap_or(Lang::En);
    let Some(input) = options.inputs.first() else {
        let _ = err.write_all(USAGE.as_bytes());
        return 2;
    };
    let settings = match load_settings(options.config.as_deref()) {
        Ok(settings) => settings,
        Err(error) => {
            let _ = writeln!(err, "error {}", error.message(lang));
            return 2;
        }
    };
    let limits = OdbJobLimits {
        archive: ArchiveLimits {
            max_z_output_bytes: settings.odb_z_max_output_bytes,
            max_z_codes: settings.odb_z_max_codes,
            ..ArchiveLimits::default()
        },
        ..OdbJobLimits::default()
    };
    let result = read_archive_file(input)
        .and_then(|bytes| read_odb_job(&bytes, options.step.as_deref(), &limits));
    let job = match result {
        Ok(job) => job,
        Err(error) => {
            let _ = writeln!(err, "error {}", error.message(lang));
            return 2;
        }
    };
    let json_text =
        serde_json::to_string_pretty(&summary_json(&job, lang)).unwrap_or_default() + "\n";
    if let Some(path) = &options.out {
        if let Err(error) = write_new(path, &json_text, &options.inputs) {
            let _ = writeln!(err, "error {}", error.message(lang));
            return 2;
        }
    }
    let text = if options.json {
        json_text
    } else {
        summary_text(&job, lang)
    };
    let _ = out.write_all(text.as_bytes());
    i32::from(!job.findings.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_options_are_read_and_a_second_archive_is_refused() {
        let o = parse_options(&[
            "--json", "--step", "pcb", "--lang", "es", "--out", "x.json", "--config", "c.cfg",
            "a.tgz",
        ])
        .unwrap();
        assert_eq!(o.config.as_deref(), Some("c.cfg"));
        assert!(o.json);
        assert_eq!(o.step.as_deref(), Some("pcb"));
        assert_eq!(o.out.as_deref(), Some("x.json"));
        assert_eq!(o.inputs, vec!["a.tgz".to_owned()]);
        assert!(o.lang.is_some());
        for bad in [
            vec!["a", "b"],
            vec!["--nope"],
            vec!["--lang", "xx"],
            vec!["--step"],
            vec!["--config"],
        ] {
            assert_eq!(parse_options(&bad).err().unwrap().code, OPTION_INVALID);
        }
    }
}
