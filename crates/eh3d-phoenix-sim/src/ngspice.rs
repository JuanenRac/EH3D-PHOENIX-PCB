// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sim/src/ngspice.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The external engine of the comparison: **ngspice**, when a person has installed it. It is not
//! a part of this program and is never linked or distributed with it: it is started as a process
//! of its own in a new private folder, with an input file that is generated here, and the result
//! file it writes is read back.
//!
//! The input file holds only names made here (`n1`, `r1`, `dm1` ...) and numbers, so nothing of a
//! netlist of a person can reach the engine as a command of its own.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eh3d_phoenix_rf::Complex;

use crate::ac::{AcRequest, SweepKind};
use crate::circuit::{flatten_netlist, Circuit};
use crate::codes::{SimError, ENGINE_FAILED};
use crate::dc::DcRequest;
use crate::netlist::{Kind, Model, Netlist, Source, Wave};
use crate::real::Method;
use crate::settings::SimSettings;
use crate::sweep::TEMP;
use crate::tran::TranRequest;
use crate::units::format_number;

/// The environment variable that names the program of the engine.
pub const ENGINE_VARIABLE: &str = "EH3D_NGSPICE";

/// The analysis both solvers run.
#[derive(Debug, Clone, PartialEq)]
pub enum Analysis {
    /// The DC operating point.
    Op,
    /// A DC sweep of a source.
    Dc(DcRequest),
    /// A sweep of the temperature, or a nested sweep.
    Sweep {
        /// The sweep that moves fastest: a source or `temp`.
        inner: DcRequest,
        /// The sweep around it, when there is one.
        outer: Option<DcRequest>,
    },
    /// A small-signal sweep.
    Ac(AcRequest),
    /// A transient analysis.
    Tran(TranRequest),
}

/// The input file of the engine and the names that answer to the unknowns of our solver.
#[derive(Debug, Clone, PartialEq)]
pub struct Deck {
    /// The text of the file.
    pub text: String,
    /// The label of each unknown to compare and the name the engine gives it.
    pub signals: Vec<(String, String)>,
}

/// One table read from the result file of the engine.
#[derive(Debug, Clone, PartialEq)]
pub struct Plot {
    /// The names of the variables, in lower case and in the form `v(node)` or `i(element)`; the
    /// first one is the axis of the analysis.
    pub names: Vec<String>,
    /// One row per point, one value per variable (real results have no imaginary part).
    pub points: Vec<Vec<Complex>>,
}

fn n(v: f64) -> String {
    format_number(v)
}

fn source_text(source: &Source, tstop: f64) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(dc) = source.dc {
        parts.push(format!("DC {}", n(dc)));
    }
    if let Some((magnitude, phase)) = source.ac {
        parts.push(format!("AC {} {}", n(magnitude), n(phase)));
    }
    match &source.wave {
        Wave::None => {}
        Wave::Sin {
            vo,
            va,
            freq,
            td,
            theta,
            phase_deg,
        } => parts.push(format!(
            "SIN({} {} {} {} {} {})",
            n(*vo),
            n(*va),
            n(*freq),
            n(*td),
            n(*theta),
            n(*phase_deg)
        )),
        Wave::Pulse {
            v1,
            v2,
            td,
            tr,
            tf,
            pw,
            per,
        } => {
            // no period means one pulse: a period longer than the analysis says the same
            let period = if *per > 0.0 {
                *per
            } else {
                2.0 * (tstop + td + tr + pw + tf)
            };
            parts.push(format!(
                "PULSE({} {} {} {} {} {} {})",
                n(*v1),
                n(*v2),
                n(*td),
                n(*tr),
                n(*tf),
                n(*pw),
                n(period)
            ));
        }
        Wave::Pwl(points) => {
            let pairs: Vec<String> = points
                .iter()
                .map(|(t, v)| format!("{} {}", n(*t), n(*v)))
                .collect();
            parts.push(format!("PWL({})", pairs.join(" ")));
        }
    }
    if parts.is_empty() {
        parts.push("DC 0".to_string());
    }
    parts.join(" ")
}

fn model_text(name: &str, model: &Model) -> Option<String> {
    let (kind, params) = match model {
        Model::Diode(m) => {
            let mut p = format!(
                "IS={} N={} RS={} CJO={} VJ={} M={} FC={} TT={} EG={} XTI={}",
                n(m.is),
                n(m.n),
                n(m.rs),
                n(m.cjo),
                n(m.vj),
                n(m.m),
                n(m.fc),
                n(m.tt),
                n(m.eg),
                n(m.xti)
            );
            if let Some(bv) = m.bv {
                p.push_str(&format!(" BV={} IBV={} NBV={}", n(bv), n(m.ibv), n(m.nbv)));
            }
            ("D", p)
        }
        Model::Bjt(m) => {
            let mut p = format!(
                "IS={} BF={} BR={} NF={} NR={} RB={} RC={} RE={} CJE={} VJE={} MJE={} CJC={} VJC={} MJC={} FC={} TF={} TR={} EG={} XTI={} XTB={}",
                n(m.is),
                n(m.bf),
                n(m.br),
                n(m.nf),
                n(m.nr),
                n(m.rb),
                n(m.rc),
                n(m.re),
                n(m.cje),
                n(m.vje),
                n(m.mje),
                n(m.cjc),
                n(m.vjc),
                n(m.mjc),
                n(m.fc),
                n(m.tf),
                n(m.tr),
                n(m.eg),
                n(m.xti),
                n(m.xtb)
            );
            if let Some(vaf) = m.vaf {
                p.push_str(&format!(" VAF={}", n(vaf)));
            }
            (if m.pnp { "PNP" } else { "NPN" }, p)
        }
        // our level 1 model has no bulk diodes: a saturation current that is next to nothing
        // keeps the ones of the engine out of the comparison
        Model::Mos(m) => (
            if m.pmos { "PMOS" } else { "NMOS" },
            format!(
                "LEVEL=1 VTO={} KP={} LAMBDA={} PHI={} IS=1e-30",
                n(m.vto),
                n(m.kp),
                n(m.lambda),
                n(m.phi)
            ),
        ),
        Model::Opamp(_) | Model::Comparator(_) | Model::Switch(_) => return None,
    };
    Some(format!(".model {name} {kind}({params})\n"))
}

/// The input file for the engine. The inner `Err` lists the elements that have no equivalent in
/// the engine (the macromodels of an op-amp and of a comparator and the smooth switch are models
/// of our own), so the circuit cannot be compared.
pub fn deck(
    netlist: &Netlist,
    settings: &SimSettings,
    analysis: &Analysis,
) -> Result<Result<Deck, Vec<String>>, SimError> {
    // compiling first gives the errors of a circuit that is not valid, with their codes
    Circuit::compile(netlist, settings)?;
    let (elements, models) = flatten_netlist(netlist, settings)?;
    let unsupported: Vec<String> = elements
        .iter()
        .filter(|e| matches!(e.kind, Kind::Amp { .. } | Kind::Switch { .. }))
        .map(|e| e.name.clone())
        .collect();
    if !unsupported.is_empty() {
        return Ok(Err(unsupported));
    }

    let mut nodes: BTreeMap<String, String> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for element in &elements {
        for node in &element.nodes {
            if node != "0" && !nodes.contains_key(node) {
                order.push(node.clone());
                nodes.insert(node.clone(), format!("n{}", order.len()));
            }
        }
    }
    // the names of the elements, by the letter the engine asks for
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for (i, element) in elements.iter().enumerate() {
        let letter = match element.kind {
            Kind::Resistor(_) => "r",
            Kind::Capacitor { .. } => "c",
            Kind::Inductor { .. } => "l",
            Kind::Voltage(_) => "v",
            Kind::Current(_) => "i",
            Kind::Vcvs(_) => "e",
            Kind::Vccs(_) => "g",
            Kind::Cccs { .. } => "f",
            Kind::Ccvs { .. } => "h",
            Kind::Mutual { .. } => "k",
            Kind::Diode { .. } => "d",
            Kind::Bjt { .. } => "q",
            Kind::Mosfet { .. } => "m",
            Kind::Amp { .. } | Kind::Switch { .. } | Kind::Instance { .. } => "x",
        };
        names.insert(element.name.to_lowercase(), format!("{letter}{}", i + 1));
    }
    let node = |name: &str| nodes.get(name).cloned().unwrap_or_else(|| "0".to_string());
    let named = |name: &str| names.get(&name.to_lowercase()).cloned().unwrap_or_default();
    let tstop = match analysis {
        Analysis::Tran(request) => request.tstop,
        _ => 1.0,
    };

    let mut text = String::from("comparison\n");
    let mut model_lines = String::new();
    for element in &elements {
        let own = named(&element.name);
        let pins: Vec<String> = element.nodes.iter().map(|p| node(p)).collect();
        let pins = pins.join(" ");
        let ic = |ic: &Option<f64>| ic.map_or_else(String::new, |v| format!(" ic={}", n(v)));
        match &element.kind {
            Kind::Resistor(v) | Kind::Vcvs(v) | Kind::Vccs(v) => {
                text.push_str(&format!("{own} {pins} {}\n", n(*v)));
            }
            Kind::Capacitor { value, ic: i } | Kind::Inductor { value, ic: i } => {
                text.push_str(&format!("{own} {pins} {}{}\n", n(*value), ic(i)));
            }
            Kind::Voltage(source) | Kind::Current(source) => {
                text.push_str(&format!("{own} {pins} {}\n", source_text(source, tstop)));
            }
            Kind::Cccs { control, gain } => {
                text.push_str(&format!("{own} {pins} {} {}\n", named(control), n(*gain)));
            }
            Kind::Ccvs { control, rm } => {
                text.push_str(&format!("{own} {pins} {} {}\n", named(control), n(*rm)));
            }
            Kind::Mutual { l1, l2, k } => {
                text.push_str(&format!("{own} {} {} {}\n", named(l1), named(l2), n(*k)));
            }
            Kind::Diode { model } | Kind::Bjt { model } | Kind::Mosfet { model, .. } => {
                let model_name = format!("{own}mod");
                let Some(found) = models.get(model) else {
                    return Err(SimError::new(
                        ENGINE_FAILED,
                        format!("{}: the model {model} is not there", element.name),
                    ));
                };
                if let Some(line) = model_text(&model_name, found) {
                    model_lines.push_str(&line);
                }
                if let (Kind::Mosfet { w, l, .. }, Model::Mos(m)) = (&element.kind, found) {
                    // drain, gate, source; the bulk goes to the source, as our model ignores it
                    let p: Vec<String> = element.nodes.iter().map(|p| node(p)).collect();
                    text.push_str(&format!(
                        "{own} {} {} {} {} {model_name} W={} L={}\n",
                        p[0],
                        p[1],
                        p[2],
                        p[2],
                        n(w.unwrap_or(m.w)),
                        n(l.unwrap_or(m.l))
                    ));
                    if m.cgs > 0.0 {
                        text.push_str(&format!("c{own}s {} {} {}\n", p[1], p[2], n(m.cgs)));
                    }
                    if m.cgd > 0.0 {
                        text.push_str(&format!("c{own}d {} {} {}\n", p[1], p[0], n(m.cgd)));
                    }
                } else {
                    text.push_str(&format!("{own} {pins} {model_name}\n"));
                }
            }
            Kind::Amp { .. } | Kind::Switch { .. } | Kind::Instance { .. } => {}
        }
    }
    text.push_str(&model_lines);
    let t = n(settings.temperature_c);
    text.push_str(&format!(
        ".options temp={t} tnom={} reltol={} vntol={} abstol={} gmin={}\n",
        n(settings.tnom_c),
        n(settings.compare_solver_reltol),
        n(settings.vntol),
        n(settings.abstol),
        n(settings.gmin.max(1e-15))
    ));
    match analysis {
        Analysis::Op => text.push_str(".op\n"),
        Analysis::Dc(_) | Analysis::Sweep { .. } => {
            let requests: Vec<&DcRequest> = match analysis {
                Analysis::Dc(request) => vec![request],
                Analysis::Sweep { inner, outer } => std::iter::once(inner).chain(outer).collect(),
                _ => Vec::new(),
            };
            text.push_str(".dc");
            // the engine takes the fastest sweep first, and calls the temperature `temp`
            for request in requests {
                let source = if request.source.trim().eq_ignore_ascii_case(TEMP) {
                    TEMP.to_string()
                } else {
                    named(&request.source)
                };
                if source != TEMP && !source.starts_with('v') && !source.starts_with('i') {
                    return Err(SimError::new(
                        ENGINE_FAILED,
                        format!("{} is not an independent source", request.source),
                    ));
                }
                text.push_str(&format!(
                    " {source} {} {} {}",
                    n(request.start),
                    n(request.stop),
                    n(request.step)
                ));
            }
            text.push('\n');
        }
        Analysis::Ac(request) => {
            let kind = match request.kind {
                SweepKind::Linear => "lin",
                SweepKind::Decade => "dec",
                SweepKind::Octave => "oct",
            };
            text.push_str(&format!(
                ".ac {kind} {} {} {}\n",
                request.points,
                n(request.start_hz),
                n(request.stop_hz)
            ));
        }
        Analysis::Tran(request) => {
            if request.method == Method::BackwardEuler {
                text.push_str(".options method=gear maxord=1\n");
            }
            // the last number bounds the step of the engine to the one asked for
            let step = n(request.tstep);
            text.push_str(&format!(
                ".tran {step} {} 0 {step}{}\n",
                n(request.tstop),
                if request.uic { " uic" } else { "" }
            ));
        }
    }
    text.push_str(".end\n");

    let mut signals: Vec<(String, String)> = order
        .iter()
        .map(|name| (format!("v({name})"), format!("v({})", node(name))))
        .collect();
    let mut seen = BTreeSet::new();
    for element in &elements {
        let branch = matches!(
            element.kind,
            Kind::Voltage(_) | Kind::Inductor { .. } | Kind::Vcvs(_) | Kind::Ccvs { .. }
        );
        if branch && seen.insert(element.name.to_lowercase()) {
            signals.push((
                format!("i({})", element.name.to_lowercase()),
                format!("i({})", named(&element.name)),
            ));
        }
    }
    Ok(Ok(Deck { text, signals }))
}

/// The name of a variable of the engine in the form of our labels.
fn normalise(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if let Some(element) = lower.strip_suffix("#branch") {
        format!("i({element})")
    } else if lower.contains('(') || lower == "time" || lower == "frequency" {
        lower
    } else {
        format!("v({lower})")
    }
}

fn value_of(token: &str) -> Option<Complex> {
    match token.split_once(',') {
        Some((re, im)) => Some(Complex::new(re.parse().ok()?, im.parse().ok()?)),
        None => Some(Complex::new(token.parse().ok()?, 0.0)),
    }
}

/// Reads the first table of an ASCII result file of the engine.
pub fn read_plot(text: &str) -> Result<Plot, SimError> {
    let failed = |why: &str| SimError::new(ENGINE_FAILED, format!("the result file: {why}"));
    let mut variables = 0usize;
    let mut count = 0usize;
    let mut names = Vec::new();
    let mut lines = text.lines();
    loop {
        let line = lines.next().ok_or_else(|| failed("it has no values"))?;
        if let Some(rest) = line.strip_prefix("No. Variables:") {
            variables = rest.trim().parse().map_err(|_| failed("bad variables"))?;
        } else if let Some(rest) = line.strip_prefix("No. Points:") {
            count = rest.trim().parse().map_err(|_| failed("bad points"))?;
        } else if line.starts_with("Variables:") {
            for _ in 0..variables {
                let line = lines.next().ok_or_else(|| failed("it is cut short"))?;
                let name = line
                    .split_whitespace()
                    .nth(1)
                    .ok_or_else(|| failed("a variable without a name"))?;
                names.push(normalise(name));
            }
        } else if line.starts_with("Values:") {
            break;
        } else if line.starts_with("Binary:") {
            return Err(failed("it is binary and not ASCII"));
        }
    }
    if variables == 0 || names.len() != variables {
        return Err(failed("it names no variables"));
    }
    let mut tokens = lines.flat_map(str::split_whitespace);
    let mut points = Vec::new();
    for _ in 0..count {
        // the number of the point, then one value per variable
        tokens.next().ok_or_else(|| failed("it is cut short"))?;
        let mut row = Vec::with_capacity(variables);
        for _ in 0..variables {
            let token = tokens.next().ok_or_else(|| failed("it is cut short"))?;
            row.push(value_of(token).ok_or_else(|| failed("a value is not a number"))?);
        }
        points.push(row);
    }
    if points.is_empty() {
        return Err(failed("it has no points"));
    }
    Ok(Plot { names, points })
}

/// The program names of the engine, the console one first (the other one of Windows opens a
/// window).
fn program_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["ngspice_con.exe", "ngspice.exe"]
    } else {
        &["ngspice"]
    }
}

/// The first program of the engine in a list of folders. Folders that are empty or relative are
/// left out, so a program in the folder a person happens to be in is never started.
pub fn search(path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .flat_map(|folder| program_names().iter().map(move |name| folder.join(name)))
        .find(|candidate| candidate.is_file())
}

/// The program of the engine: the one of the settings (`ngspice_path`), else the one of the
/// variable `EH3D_NGSPICE`, else the first one of `PATH`. `Ok(None)` when it is not installed; a
/// program that was named and is not there is an error.
pub fn find_engine(settings: &SimSettings) -> Result<Option<PathBuf>, SimError> {
    let named = if settings.ngspice_path.is_empty() {
        std::env::var_os(ENGINE_VARIABLE)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    } else {
        Some(PathBuf::from(&settings.ngspice_path))
    };
    match named {
        Some(path) if path.is_file() => Ok(Some(path)),
        Some(path) => Err(SimError::new(
            ENGINE_FAILED,
            format!("there is no program at {}", path.display()),
        )),
        None => Ok(std::env::var_os("PATH").and_then(|p| search(&p))),
    }
}

/// A folder that is new for one run and is removed when it is dropped.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Result<Folder, SimError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = std::env::temp_dir().join(format!(
            "phoenix-ngspice-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path)
            .map_err(|e| SimError::new(ENGINE_FAILED, format!("no private folder: {e}")))?;
        Ok(Folder(path))
    }

    fn create(&self, name: &str) -> Result<File, SimError> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.0.join(name))
            .map_err(|e| SimError::new(ENGINE_FAILED, format!("{name}: {e}")))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // a folder that cannot be removed stays in the temporary folder of the system
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read_bounded(path: &Path, limit: u64) -> Result<String, SimError> {
    let failed = |why: String| SimError::new(ENGINE_FAILED, why);
    let file = File::open(path).map_err(|e| failed(format!("it wrote no result file: {e}")))?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| failed(e.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(failed(format!(
            "its result is larger than compare_max_output_bytes ({limit})"
        )));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Starts the program in a folder, waits no longer than the settings say and fails when it ends
/// with an error.
fn run_program(
    program: &Path,
    args: &[&str],
    folder: &Folder,
    settings: &SimSettings,
) -> Result<(), SimError> {
    let failed = |why: String| SimError::new(ENGINE_FAILED, why);
    let output = folder.create("output.txt")?;
    let errors = folder.create("errors.txt")?;
    let mut child = Command::new(program)
        .args(args)
        .current_dir(&folder.0)
        .env("SPICE_ASCIIRAWFILE", "1")
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(errors)
        .spawn()
        .map_err(|e| failed(format!("it did not start: {e}")))?;
    let limit = Duration::from_millis(settings.compare_timeout_ms);
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(failed(format!("it ended with {status}"))),
            Ok(None) if started.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed(format!(
                    "it did not end within compare_timeout_ms ({})",
                    settings.compare_timeout_ms
                )));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(failed(e.to_string()));
            }
        }
    }
}

/// Runs the engine on a deck and reads its table.
pub fn run_engine(program: &Path, deck: &Deck, settings: &SimSettings) -> Result<Plot, SimError> {
    let folder = Folder::new()?;
    folder
        .create("deck.cir")?
        .write_all(deck.text.as_bytes())
        .map_err(|e| SimError::new(ENGINE_FAILED, e.to_string()))?;
    run_program(
        program,
        &["-b", "-r", "result.raw", "deck.cir"],
        &folder,
        settings,
    )?;
    let text = read_bounded(
        &folder.0.join("result.raw"),
        settings.compare_max_output_bytes,
    )?;
    read_plot(&text)
}

/// The version the engine says it is (`ngspice-42`), or `ngspice` when it says nothing that can
/// be read.
pub fn engine_version(program: &Path, settings: &SimSettings) -> String {
    let read = || -> Result<String, SimError> {
        let folder = Folder::new()?;
        run_program(program, &["--version"], &folder, settings)?;
        read_bounded(&folder.0.join("output.txt"), 64 * 1024)
    };
    read()
        .ok()
        .and_then(|text| {
            text.split_whitespace()
                .find(|word| word.starts_with("ngspice-"))
                .map(|word| word.chars().take(32).collect())
        })
        .unwrap_or_else(|| "ngspice".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    fn deck_of(text: &str, analysis: &Analysis) -> Result<Deck, Vec<String>> {
        let s = SimSettings::default();
        deck(&parse(text, &s).unwrap(), &s, analysis).unwrap()
    }

    #[test]
    fn the_deck_holds_only_names_made_here() {
        let d = deck_of(
            "title .control\nV1 in 0 DC 5 AC 1\nRload in Out 1k\nL1 out x 1m\nR2 x 0 1\nD1 out 0 dm\n.model dm D(IS=1e-14)\n",
            &Analysis::Op,
        )
        .unwrap();
        assert!(d.text.starts_with("comparison\n"), "{}", d.text);
        assert!(!d.text.contains(".control"), "{}", d.text);
        assert!(!d.text.contains("Rload"), "{}", d.text);
        assert!(d.text.contains("v1 n1 0 DC 5e0 AC 1e0 0e0\n"), "{}", d.text);
        assert!(d.text.contains("r2 n1 n2 1e3\n"), "{}", d.text);
        assert!(d.text.contains(".model d5mod D(IS=1e-14"), "{}", d.text);
        assert!(d.text.ends_with(".op\n.end\n"), "{}", d.text);
        assert_eq!(
            d.signals,
            vec![
                ("v(in)".to_string(), "v(n1)".to_string()),
                ("v(out)".to_string(), "v(n2)".to_string()),
                ("v(x)".to_string(), "v(n3)".to_string()),
                ("i(v1)".to_string(), "i(v1)".to_string()),
                ("i(l1)".to_string(), "i(l3)".to_string()),
            ]
        );
    }

    #[test]
    fn a_transistor_of_a_subcircuit_and_a_mosfet_are_written() {
        let text = "t\n.model nm NMOS(VTO=1 KP=1e-3 CGS=1p)\n.subckt stage d g\nM1 d g 0 0 nm W=2u L=1u\n.ends\nV1 g 0 2\nV2 d 0 5\nX1 d g stage\n";
        let d = deck_of(
            text,
            &Analysis::Dc(DcRequest {
                source: "v1".to_string(),
                start: 0.0,
                stop: 1.0,
                step: 0.5,
            }),
        )
        .unwrap();
        assert!(d.text.contains(" 0 0 m3mod W=2e-6 L=1e-6\n"), "{}", d.text);
        assert!(d.text.contains("cm3s "), "{}", d.text);
        assert!(d.text.contains(".dc v1 0e0 1e0 5e-1\n"), "{}", d.text);
    }

    #[test]
    fn a_macromodel_has_no_equivalent() {
        let names = deck_of(
            "t\n.model o OPAMP(GAIN=1e5)\nV1 a 0 1\nU1 a b b o\nR1 b 0 1k\n",
            &Analysis::Op,
        )
        .unwrap_err();
        assert_eq!(names, vec!["U1".to_string()]);
    }

    #[test]
    fn a_result_file_is_read() {
        let real = "Title: comparison\nPlotname: Operating Point\nFlags: real\nNo. Variables: 2\nNo. Points: 1\nVariables:\n\t0\tv(n1)\tvoltage\n\t1\tv1#branch\tcurrent\nValues:\n 0\t5.0e+00\n\t-5.0e-03\n\n";
        let plot = read_plot(real).unwrap();
        assert_eq!(plot.names, vec!["v(n1)", "i(v1)"]);
        assert_eq!(plot.points[0][1], Complex::new(-5e-3, 0.0));
        let complex = "Flags: complex\nNo. Variables: 2\nNo. Points: 2\nVariables:\n\t0\tfrequency\tfrequency grid=3\n\t1\tn2\tvoltage\nValues:\n 0\t1.0e+00,0.0e+00\n\t5.0e-01,-5.0e-01\n\n 1\t1.0e+01,0.0e+00\n\t1.0e-01,-3.0e-01\n";
        let plot = read_plot(complex).unwrap();
        assert_eq!(plot.names, vec!["frequency", "v(n2)"]);
        assert_eq!(plot.points[1][1], Complex::new(0.1, -0.3));
        for bad in ["", "Binary:\n", "No. Variables: 1\nValues:\n"] {
            assert_eq!(read_plot(bad).unwrap_err().code, ENGINE_FAILED, "{bad}");
        }
    }

    #[test]
    fn a_relative_folder_of_the_path_is_not_searched() {
        assert_eq!(search(OsStr::new("")), None);
        assert_eq!(search(OsStr::new(".")), None);
        let s = SimSettings {
            ngspice_path: "no-such-program-here".to_string(),
            ..SimSettings::default()
        };
        assert_eq!(find_engine(&s).unwrap_err().code, ENGINE_FAILED);
    }
}
