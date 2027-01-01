// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/sim.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `sim`: circuit simulation with the solver of our own. It reads a SPICE-style
//! netlist, or the schematic of a project and translates it, and runs one analysis: the
//! operating point, a DC sweep, an AC sweep or a transient (named on the command line, or else
//! the first one the netlist asks for with `.op`, `.dc`, `.ac` or `.tran`). A file of models can
//! be read with it (`--model`). It can also print the netlist of a schematic, and check a ladder
//! filter of the RF tools against its simulation. Nothing is written unless `--out` is given.
//!
//! The advanced analyses work on the same input: `--step` and `.step` (a parameter, an element or
//! a source takes a list of values), `--measure` and `.measure` (values taken from the results),
//! `--mc` with `--seed` (Monte Carlo over the tolerances), `--sens` (sensitivity of the measures
//! to a parameter), and on an AC sweep `--noise`, `--poles` and `--figures`.
//!
//! Exit codes: 0 done, 1 the simulation disagrees with the RF filter (`--check-filter`), 1 too
//! when the settings or the input could not be used or the circuit cannot be solved, 2 wrong use.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use eh3d_phoenix_rf::filter::{design, prototype, Approximation, Band, Position};
use eh3d_phoenix_rf::RfSettings;
use eh3d_phoenix_rules::Lang;
use eh3d_phoenix_sim::codes::{SimError, INPUT_UNREADABLE, OPTION_INVALID, SETTINGS_INVALID};
use eh3d_phoenix_sim::compare::compare;
use eh3d_phoenix_sim::filter::check_frequencies;
use eh3d_phoenix_sim::measure::figures;
use eh3d_phoenix_sim::montecarlo::parse_default_tolerances;
use eh3d_phoenix_sim::ngspice::Analysis as EngineAnalysis;
use eh3d_phoenix_sim::output::{
    ac_csv, ac_json, dc_csv, dc_json, op_csv, op_json, select, tran_csv, tran_json, write_outputs,
    write_plot,
};
use eh3d_phoenix_sim::plot::{ac_svg, dc_svg, sweep_svg, tran_svg};
use eh3d_phoenix_sim::report::{
    figures_csv, figures_json, noise_csv, noise_json, poles_csv, poles_json, study_csv, study_json,
};
use eh3d_phoenix_sim::step::parse_target;
use eh3d_phoenix_sim::sweep::{sweep_csv, sweep_json, TEMP};
use eh3d_phoenix_sim::units::parse_number;
use eh3d_phoenix_sim::{
    ac_analysis, compare_filter, dc_sweep, netlist_from_schematic_json, noise_analysis,
    operating_point, parse_measure, parse_step, pole_zero, read_generated, read_netlist_file,
    read_netlist_file_with_params, run_study, sweep, to_spice, transient, AcRequest, Circuit,
    DcRequest, Directive, McSpec, Method, Netlist, SimSettings, StudyPlan, SweepKind, TranRequest,
};

use crate::netlist::{prepare, Inputs};

pub(crate) const USAGE: &str = "\
phoenix sim [--config FILE] [--lang xx] [--json] [--out BASE] [--probe LIST] [--model FILE] <input> [<analysis>]
phoenix sim [--config FILE] [--lang xx] [--json] [--out BASE] [--probe LIST] [--models FILE]
            [--erc-config FILE] [--no-erc] --schematic <schematic> <analysis>
phoenix sim [--config FILE] [--lang xx] --check-filter FAMILY ORDER BAND F1 [F2] [--ripple-db DB] [--z0 OHM]
phoenix sim [options] <input> [<analysis>] [--step TEXT]... [--measure TEXT]... [--mc [N] [--seed S]
            [--tol R=1%,C=5%]] [--sens TARGET[,TARGET]]
phoenix sim [options] <input> --ac KIND N F1 F2 --noise SIGNAL | --poles SIGNAL [--pole-order N] |
            --figures SIGNAL
phoenix sim --config FILE [--lang xx] [--json] [--out BASE] <input> [<analysis>] --compare-ngspice

  sim         simulate a circuit with the solver of this program (modified nodal analysis; a
              prototype). <input> is a SPICE-style netlist, or the schematic of a project (a .json
              file), which is translated first and reported on
  --compare-ngspice       run the analysis in ngspice too and compare every voltage and current;
                          ngspice must be installed and the settings must allow it
                          (ngspice_allowed = true); the report says whether it ran
  --op                    the DC operating point (Newton-Raphson for the non-linear devices; the
                          iterations, the strategy and the residual are reported in the JSON)
  --dc SRC START STOP STEP [SRC2 START2 STOP2 STEP2]
                          sweep an independent source and solve the operating point at each value
                          (a negative STEP sweeps downwards); `temp` in the place of a source
                          sweeps the temperature in degrees Celsius; a second sweep repeats the
                          first one for each of its values
  --ac KIND N F1 F2       an AC sweep; KIND is lin (N points), dec (N per decade) or oct (N per
                          octave); the magnitude, dB, phase and group delay are written
  --tran STEP STOP        a transient analysis; add --uic to start from the initial conditions,
                          --adaptive for an adaptive step (STEP is then the largest) and
                          --method be|trap (trapezoidal by default)
  --netlist               print the netlist (useful for a schematic) and stop
  --schematic FILE        simulate a schematic (an EAGLE .sch file, a KiCad .kicad_sch file or the
                          JSON of the design model) with no netlist file in between: the netlist
                          is made from a table of models (config/sim_models.cfg, or --models FILE),
                          after the electrical rule check (--no-erc skips it, --erc-config sets
                          it), and an error of the report (PHOENIX-NETLIST-<NNN>) stops the run
  (no analysis)           the first .op, .dc, .ac or .tran line of the netlist is run
  --model FILE            read a file of .model and .subckt lines before the netlist; it is only
                          read, never changed. An .include or .lib in a netlist may read only a
                          file of the same folder or of the folders of include_dirs
  --plot FILE.svg         draw the waveforms of a DC sweep, an AC sweep or a transient to a picture
                          that a web browser opens
  --probe LIST            the unknowns to write, such as v(out),i(v1); all by default
  --out BASE              write BASE.csv and BASE.json instead of printing
  --json                  print JSON instead of CSV
  --step TEXT             run the circuit again for a list of values (same text as a `.step` line,
                          without the word): `R1 lin 1k 10k 1k`, `param rl dec 10 10 1k`,
                          `C1 list 1n 2n 5n`; several make a grid, the first the outermost; the
                          table needs a measure
  --measure TEXT          a value taken from the results (same text as a `.measure` line, without
                          the word): `tran rise10 rise v(out)`, `tran vmax max v(out) from=1m`,
                          `ac fc bw v(out)`, `ac pm phasemargin v(out)`; the table is written as
                          CSV or as JSON (phoenix-sim-measure/1)
  --mc [N]                Monte Carlo: N runs (config/sim.cfg: mc_runs) in which every resistor,
                          capacitor and inductor with a tolerance (`tol=5%` on its line, SIM.TOL
                          or `tol=` in the table of models, or --tol) changes by a random factor;
                          the table ends with the mean, deviation, extremes and percentiles
  --seed S                the seed of the generator (config/sim.cfg: mc_seed); the same seed gives
                          the same table on every machine
  --tol LIST              a tolerance by letter for the elements that have none, such as
                          R=1%,C=10%,L=20%
  --sens TARGET[,...]     the sensitivity of each measure to a parameter (an element, or
                          param:NAME): the derivative and the relative sensitivity
  --noise SIGNAL          the noise at a node of an AC sweep: the density in V/sqrt(Hz), the
                          contribution of each source and the total in the band
  --poles SIGNAL          the poles and zeros of the response of a signal, from a rational fit of
                          the AC sweep (refused when no model of up to max_pole_order poles fits);
                          --pole-order N fixes the number of poles
  --figures SIGNAL        the figures of merit of the response: gain, peak, -3 dB cutoff, quality
                          factors, unity-gain frequency and the phase and gain margins
  --check-filter ...      simulate a ladder filter of the RF tools and compare its magnitude,
                          phase and group delay with the RF crate (FAMILY is butterworth,
                          chebyshev or bessel; BAND is lowpass, highpass, bandpass or bandstop;
                          F1 and F2 are the edges in Hz; chebyshev needs --ripple-db)
  --config FILE           a settings file (config/sim.cfg shows every key)
  --lang                  one of en, es, de, fr, it, ja, zh, pt
  numbers take the suffixes of SPICE: 1k, 10meg, 4.7u
";

/// The largest settings file that is read, in bytes.
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

enum Analysis {
    Op,
    Dc(DcRequest, Option<DcRequest>),
    Ac(SweepKind, usize, f64, f64),
    Tran(f64, f64, bool),
    Netlist,
    CheckFilter(Vec<String>),
}

struct Options {
    lang: Lang,
    config: Option<String>,
    json: bool,
    out: Option<String>,
    probes: Vec<String>,
    input: Option<String>,
    model: Option<String>,
    schematic: Option<String>,
    table: Option<String>,
    erc_config: Option<String>,
    no_erc: bool,
    analysis: Option<Analysis>,
    uic: bool,
    adaptive: bool,
    method: Method,
    ripple_db: Option<f64>,
    z0: f64,
    steps: Vec<String>,
    measures: Vec<String>,
    mc: bool,
    mc_runs: Option<usize>,
    seed: Option<u64>,
    tol: Option<String>,
    sens: Vec<String>,
    noise: Option<String>,
    poles: Option<String>,
    pole_order: Option<usize>,
    figures: Option<String>,
    compare: bool,
    plot: Option<String>,
}

fn bad(why: impl Into<String>) -> SimError {
    SimError::new(OPTION_INVALID, why)
}

fn number(text: &str, what: &str) -> Result<f64, SimError> {
    parse_number(text).ok_or_else(|| bad(format!("{what} is not a number: {text}")))
}

fn parse_options(args: &[&str]) -> Result<Options, SimError> {
    let mut options = Options {
        lang: Lang::En,
        config: None,
        json: false,
        out: None,
        probes: Vec::new(),
        input: None,
        model: None,
        schematic: None,
        table: None,
        erc_config: None,
        no_erc: false,
        analysis: None,
        uic: false,
        adaptive: false,
        method: Method::Trapezoidal,
        ripple_db: None,
        z0: 50.0,
        steps: Vec::new(),
        measures: Vec::new(),
        mc: false,
        mc_runs: None,
        seed: None,
        tol: None,
        sens: Vec::new(),
        noise: None,
        poles: None,
        pole_order: None,
        figures: None,
        compare: false,
        plot: None,
    };
    let mut iter = args.iter();
    let take = |what: &str, iter: &mut std::slice::Iter<'_, &str>| -> Result<String, SimError> {
        iter.next()
            .map(|s| (*s).to_string())
            .ok_or_else(|| bad(format!("{what} needs a value")))
    };
    while let Some(arg) = iter.next() {
        match *arg {
            "--json" => options.json = true,
            "--uic" => options.uic = true,
            "--compare-ngspice" => options.compare = true,
            "--adaptive" => options.adaptive = true,
            "--op" => options.analysis = Some(Analysis::Op),
            "--netlist" => options.analysis = Some(Analysis::Netlist),
            "--config" => options.config = Some(take("--config", &mut iter)?),
            "--model" => options.model = Some(take("--model", &mut iter)?),
            "--schematic" => options.schematic = Some(take("--schematic", &mut iter)?),
            "--models" => options.table = Some(take("--models", &mut iter)?),
            "--erc-config" => options.erc_config = Some(take("--erc-config", &mut iter)?),
            "--no-erc" => options.no_erc = true,
            "--dc" => {
                let request = |iter: &mut std::slice::Iter<'_, &str>| {
                    Ok::<_, SimError>(DcRequest {
                        source: take("--dc", iter)?,
                        start: number(&take("--dc", iter)?, "the start value")?,
                        stop: number(&take("--dc", iter)?, "the stop value")?,
                        step: number(&take("--dc", iter)?, "the step")?,
                    })
                };
                let first = request(&mut iter)?;
                // a second sweep is there when a name and three numbers follow
                let ahead: Vec<&str> = iter.clone().take(4).copied().collect();
                let nested = ahead.len() == 4
                    && !ahead[0].starts_with("--")
                    && ahead[1..].iter().all(|w| parse_number(w).is_some());
                let second = if nested {
                    Some(request(&mut iter)?)
                } else {
                    None
                };
                options.analysis = Some(Analysis::Dc(first, second));
            }
            "--plot" => options.plot = Some(take("--plot", &mut iter)?),
            "--out" => options.out = Some(take("--out", &mut iter)?),
            "--lang" => {
                let value = take("--lang", &mut iter)?;
                options.lang = Lang::from_tag(&value)
                    .ok_or_else(|| bad("--lang is not a language of the suite"))?;
            }
            "--probe" => {
                let value = take("--probe", &mut iter)?;
                options.probes = value
                    .split(',')
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect();
            }
            "--method" => {
                options.method = match take("--method", &mut iter)?.as_str() {
                    "be" => Method::BackwardEuler,
                    "trap" => Method::Trapezoidal,
                    _ => return Err(bad("--method is be or trap")),
                };
            }
            "--ac" => {
                let kind = match take("--ac", &mut iter)?.as_str() {
                    "lin" => SweepKind::Linear,
                    "dec" => SweepKind::Decade,
                    "oct" => SweepKind::Octave,
                    _ => return Err(bad("--ac needs lin, dec or oct first")),
                };
                let points = number(&take("--ac", &mut iter)?, "the number of points")?;
                if points < 1.0 || points.fract() != 0.0 || points > 1e9 {
                    return Err(bad("the number of points is not a whole number above zero"));
                }
                let start = number(&take("--ac", &mut iter)?, "the start frequency")?;
                let stop = number(&take("--ac", &mut iter)?, "the stop frequency")?;
                options.analysis = Some(Analysis::Ac(kind, points as usize, start, stop));
            }
            "--tran" => {
                let step = number(&take("--tran", &mut iter)?, "the time step")?;
                let stop = number(&take("--tran", &mut iter)?, "the stop time")?;
                options.analysis = Some(Analysis::Tran(step, stop, false));
            }
            "--check-filter" => {
                // FAMILY ORDER BAND F1 and, for the two-edge bands, F2
                let mut words = Vec::new();
                for _ in 0..4 {
                    words.push(take("--check-filter", &mut iter)?);
                }
                if words[2] == "bandpass" || words[2] == "bandstop" {
                    words.push(take("--check-filter", &mut iter)?);
                }
                options.analysis = Some(Analysis::CheckFilter(words));
            }
            "--ripple-db" => {
                options.ripple_db = Some(number(&take("--ripple-db", &mut iter)?, "the ripple")?)
            }
            "--z0" => options.z0 = number(&take("--z0", &mut iter)?, "the source impedance")?,
            "--step" => options.steps.push(take("--step", &mut iter)?),
            "--measure" => options.measures.push(take("--measure", &mut iter)?),
            "--mc" => {
                options.mc = true;
                // the number of runs is optional: the next word is it when it is a number
                let next = iter.clone().next().map(|word| (*word).to_string());
                if let Some(word) = next {
                    if !word.starts_with("--") && parse_number(&word).is_some() {
                        let runs = number(&take("--mc", &mut iter)?, "the number of runs")?;
                        if runs < 1.0 || runs.fract() != 0.0 || runs > 1e9 {
                            return Err(bad("the number of runs is not a whole number above zero"));
                        }
                        options.mc_runs = Some(runs as usize);
                    }
                }
            }
            "--seed" => {
                let seed = number(&take("--seed", &mut iter)?, "the seed")?;
                if seed < 0.0 || seed.fract() != 0.0 || seed > 9e15 {
                    return Err(bad("the seed is not a whole number from 0 to 9e15"));
                }
                options.seed = Some(seed as u64);
            }
            "--tol" => options.tol = Some(take("--tol", &mut iter)?),
            "--sens" => options.sens.push(take("--sens", &mut iter)?),
            "--noise" => options.noise = Some(take("--noise", &mut iter)?),
            "--poles" => options.poles = Some(take("--poles", &mut iter)?),
            "--figures" => options.figures = Some(take("--figures", &mut iter)?),
            "--pole-order" => {
                let order = number(&take("--pole-order", &mut iter)?, "the order")?;
                if order < 1.0 || order.fract() != 0.0 || order > 1e6 {
                    return Err(bad("the order is not a whole number above zero"));
                }
                options.pole_order = Some(order as usize);
            }
            other if other.starts_with("--") => {
                return Err(bad(format!("unknown option {other}")));
            }
            input => {
                if options.input.is_some() {
                    return Err(bad("only one input"));
                }
                options.input = Some(input.to_string());
            }
        }
    }
    Ok(options)
}

fn read_settings(path: &str) -> Result<SimSettings, SimError> {
    let invalid = |detail: String| SimError::new(SETTINGS_INVALID, detail);
    let length = std::fs::metadata(path)
        .map_err(|e| invalid(e.to_string()))?
        .len();
    if length > MAX_CONFIG_BYTES {
        return Err(invalid(format!(
            "the file is larger than {MAX_CONFIG_BYTES} bytes"
        )));
    }
    let text = std::fs::read_to_string(path).map_err(|e| invalid(e.to_string()))?;
    SimSettings::parse(&text)
}

/// Reads the input as a netlist, translating a schematic when it is a `.json` file. The report
/// of a translation is written to `err`.
fn load(
    path: &str,
    model: Option<&str>,
    settings: &SimSettings,
    lang: Lang,
    err: &mut dyn Write,
) -> Result<Netlist, SimError> {
    let unreadable = |why: String| SimError::new(INPUT_UNREADABLE, format!("{path}: {why}"));
    let length = std::fs::metadata(path)
        .map_err(|e| unreadable(e.to_string()))?
        .len();
    if length > settings.max_file_bytes {
        return Err(unreadable(format!(
            "the file is larger than max_file_bytes ({})",
            settings.max_file_bytes
        )));
    }
    let is_json = Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    if is_json {
        if model.is_some() {
            return Err(bad(
                "--model applies to a netlist file; a schematic has no place for a file of models",
            ));
        }
        let bytes = std::fs::read(path).map_err(|e| unreadable(e.to_string()))?;
        let (netlist, report) = netlist_from_schematic_json(&bytes, settings)?;
        let _ = err.write_all(report.to_text(lang).as_bytes());
        Ok(netlist)
    } else {
        read_netlist_file(Path::new(path), model.map(Path::new), settings)
    }
}

/// The analysis a directive of the netlist asks for.
fn from_directive(d: &Directive) -> Analysis {
    match d {
        Directive::Op => Analysis::Op,
        Directive::Dc {
            source,
            start,
            stop,
            step,
        } => Analysis::Dc(
            DcRequest {
                source: source.clone(),
                start: *start,
                stop: *stop,
                step: *step,
            },
            None,
        ),
        Directive::NestedDc { inner, outer } => Analysis::Dc(inner.clone(), Some(outer.clone())),
        Directive::Tran { tstep, tstop, uic } => Analysis::Tran(*tstep, *tstop, *uic),
        Directive::Ac {
            kind,
            points,
            start_hz,
            stop_hz,
        } => Analysis::Ac(*kind, *points, *start_hz, *stop_hz),
    }
}

fn is_json_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

/// The AC sweep the advanced options read: the one named on the command line, or else the first
/// `.ac` line of the netlist.
fn find_ac(options: &Options, netlist: &Netlist, what: &str) -> Result<AcRequest, SimError> {
    let from = |kind: SweepKind, points: usize, start: f64, stop: f64| AcRequest {
        kind,
        points,
        start_hz: start,
        stop_hz: stop,
    };
    match &options.analysis {
        Some(Analysis::Ac(kind, points, start, stop)) => Ok(from(*kind, *points, *start, *stop)),
        Some(_) => Err(bad(format!(
            "{what} reads an AC sweep: give --ac KIND N F1 F2 (or leave the analysis out and use the .ac line of the netlist)"
        ))),
        None => netlist
            .analyses
            .iter()
            .find_map(|d| match d {
                Directive::Ac {
                    kind,
                    points,
                    start_hz,
                    stop_hz,
                } => Some(from(*kind, *points, *start_hz, *stop_hz)),
                _ => None,
            })
            .ok_or_else(|| {
                bad(format!(
                    "{what} reads an AC sweep: give --ac KIND N F1 F2 or write a .ac line in the netlist"
                ))
            }),
    }
}

/// `--noise`, `--poles` and `--figures`: they read the AC sweep of one signal.
fn advanced_ac(
    options: &Options,
    netlist: &Netlist,
    settings: &SimSettings,
    out: &mut dyn Write,
) -> Result<i32, SimError> {
    let circuit = Circuit::compile(netlist, settings)?;
    if let Some(signal) = &options.noise {
        let request = find_ac(options, netlist, "--noise")?;
        let result = noise_analysis(&circuit, settings, signal, &request)?;
        emit(
            options,
            settings,
            noise_csv(&result),
            noise_json(&result),
            out,
        )?;
        return Ok(0);
    }
    let (signal, what) = match (&options.poles, &options.figures) {
        (Some(signal), _) => (signal, "--poles"),
        (None, Some(signal)) => (signal, "--figures"),
        (None, None) => return Ok(0),
    };
    let request = find_ac(options, netlist, what)?;
    let result = ac_analysis(&circuit, settings, &request)?;
    let wanted = signal.trim().to_lowercase();
    let Some(series) = result.series(&wanted) else {
        return Err(bad(format!(
            "there is no {signal} in this circuit; the unknowns are {}",
            circuit.labels().join(", ")
        )));
    };
    if options.poles.is_some() {
        let found = pole_zero(&result.freqs, &series, options.pole_order, settings)?;
        emit(
            options,
            settings,
            poles_csv(&found),
            poles_json(&found),
            out,
        )?;
    } else {
        let values = figures(&result.freqs, &series);
        emit(
            options,
            settings,
            figures_csv(&values),
            figures_json(&wanted, &values),
            out,
        )?;
    }
    Ok(0)
}

/// The study the options and the netlist ask for: steps, measures, Monte Carlo, sensitivity.
fn study_command(
    options: &Options,
    netlist: &Netlist,
    settings: &SimSettings,
    file_input: Option<&str>,
    out: &mut dyn Write,
) -> Result<i32, SimError> {
    let mut plan = StudyPlan::from_netlist(netlist);
    for text in &options.steps {
        plan.steps.push(parse_step(text, None)?);
    }
    for text in &options.measures {
        plan.measures.push(parse_measure(text, None)?);
    }
    match &options.analysis {
        Some(Analysis::Tran(step, stop, uic)) => {
            plan.tran = Some(TranRequest {
                tstep: *step,
                tstop: *stop,
                method: options.method,
                adaptive: options.adaptive,
                uic: options.uic || *uic,
            });
        }
        Some(Analysis::Ac(kind, points, start, stop)) => {
            plan.ac = Some(AcRequest {
                kind: *kind,
                points: *points,
                start_hz: *start,
                stop_hz: *stop,
            });
        }
        Some(Analysis::Dc(first, None)) => plan.dc = Some(first.clone()),
        Some(Analysis::Dc(_, Some(_))) => {
            return Err(bad("a study takes one sweep, not a nested one"));
        }
        _ => {}
    }
    if options.mc {
        plan.mc = Some(McSpec {
            runs: options.mc_runs.unwrap_or(settings.mc_runs),
            seed: options.seed.unwrap_or(settings.mc_seed),
        });
    } else if options.seed.is_some() || options.tol.is_some() {
        return Err(bad("--seed and --tol apply to --mc"));
    }
    if let Some(text) = &options.tol {
        plan.default_tolerances = parse_default_tolerances(text)?;
    }
    for text in &options.sens {
        for part in text.split(',').filter(|p| !p.trim().is_empty()) {
            plan.sensitivity.push(parse_target(part)?);
        }
    }
    let model = options.model.as_deref();
    let build = |overrides: &BTreeMap<String, f64>| -> Result<Netlist, SimError> {
        match file_input {
            Some(path) => read_netlist_file_with_params(
                Path::new(path),
                model.map(Path::new),
                settings,
                overrides,
            ),
            None if overrides.is_empty() => Ok(netlist.clone()),
            None => Err(bad(
                "a .step on a parameter needs a netlist file: the netlist of a schematic has no .param to read again",
            )),
        }
    };
    let table = run_study(&plan, &build, settings)?;
    emit(
        options,
        settings,
        study_csv(&table),
        study_json(&table),
        out,
    )?;
    Ok(0)
}

fn emit(
    options: &Options,
    settings: &SimSettings,
    csv: String,
    json: String,
    out: &mut dyn Write,
) -> Result<(), SimError> {
    if let Some(base) = &options.out {
        for path in write_outputs(Path::new(base), &csv, &json, settings)? {
            let _ = writeln!(out, "written: {}", path.display());
        }
    } else if options.json {
        let _ = out.write_all(json.as_bytes());
    } else {
        let _ = out.write_all(csv.as_bytes());
    }
    Ok(())
}

fn check_filter(
    words: &[String],
    options: &Options,
    settings: &SimSettings,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32, SimError> {
    let rf = RfSettings::default();
    let approximation = match words[0].as_str() {
        "butterworth" => Approximation::Butterworth,
        "chebyshev" => Approximation::Chebyshev,
        "bessel" => Approximation::Bessel,
        other => return Err(bad(format!("unknown family {other}"))),
    };
    let order = number(&words[1], "the order")?;
    if order < 1.0 || order.fract() != 0.0 || order > 1e6 {
        return Err(bad("the order is not a whole number above zero"));
    }
    let f1 = number(&words[3], "the first edge")?;
    let band = match words[2].as_str() {
        "lowpass" => Band::LowPass { cutoff_hz: f1 },
        "highpass" => Band::HighPass { cutoff_hz: f1 },
        "bandpass" | "bandstop" => {
            let f2 = number(
                words
                    .get(4)
                    .ok_or_else(|| bad("this band needs two edges"))?,
                "the second edge",
            )?;
            if words[2] == "bandpass" {
                Band::BandPass {
                    low_hz: f1,
                    high_hz: f2,
                }
            } else {
                Band::BandStop {
                    low_hz: f1,
                    high_hz: f2,
                }
            }
        }
        other => return Err(bad(format!("unknown band {other}"))),
    };
    if approximation == Approximation::Chebyshev && options.ripple_db.is_none() {
        return Err(bad("a chebyshev filter needs --ripple-db"));
    }
    let ripple = if approximation == Approximation::Chebyshev {
        options.ripple_db
    } else {
        None
    };
    let rf_error = |e: eh3d_phoenix_rf::RfError| bad(e.to_string());
    let proto =
        prototype(approximation, order as usize, ripple, Position::Shunt, &rf).map_err(rf_error)?;
    let filter = design(&proto, band, options.z0, &rf).map_err(rf_error)?;
    let freqs = check_frequencies(&filter, settings);
    let coherence = compare_filter(&filter, &freqs, settings)?;
    let _ = out.write_all(coherence.to_text().as_bytes());
    match coherence.verify(settings) {
        Ok(()) => Ok(0),
        Err(e) => {
            let _ = writeln!(err, "error: {}", e.message(options.lang));
            Ok(1)
        }
    }
}

/// `--compare-ngspice`: the analysis run by both solvers. The text says whether it ran; 0 only
/// when it ran and agrees.
fn compare_command(
    options: &Options,
    analysis: &Analysis,
    netlist: &Netlist,
    settings: &SimSettings,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32, SimError> {
    let analysis = match analysis {
        Analysis::Op => EngineAnalysis::Op,
        Analysis::Dc(first, None) if !is_temperature(first) => EngineAnalysis::Dc(first.clone()),
        Analysis::Dc(first, second) => EngineAnalysis::Sweep {
            inner: first.clone(),
            outer: second.clone(),
        },
        Analysis::Ac(kind, points, start, stop) => EngineAnalysis::Ac(AcRequest {
            kind: *kind,
            points: *points,
            start_hz: *start,
            stop_hz: *stop,
        }),
        Analysis::Tran(step, stop, uic) => EngineAnalysis::Tran(TranRequest {
            tstep: *step,
            tstop: *stop,
            method: options.method,
            adaptive: options.adaptive,
            uic: options.uic || *uic,
        }),
        Analysis::Netlist | Analysis::CheckFilter(_) => {
            return Err(bad("--compare-ngspice needs --op, --dc, --ac or --tran"))
        }
    };
    let found = compare(netlist, settings, &analysis)?;
    if options.json || options.out.is_some() {
        emit(options, settings, found.to_csv(), found.to_json(), out)?;
    }
    if !options.json {
        let _ = out.write_all(found.to_text(options.lang).as_bytes());
    }
    if let Err(e) = found.verify() {
        let _ = writeln!(err, "error: {}", e.message(options.lang));
    }
    Ok(if found.agrees() { 0 } else { 1 })
}

fn is_temperature(request: &DcRequest) -> bool {
    request.source.trim().eq_ignore_ascii_case(TEMP)
}

/// Writes the picture of `--plot`, when it was asked for.
fn plot(
    options: &Options,
    settings: &SimSettings,
    svg: impl FnOnce() -> String,
    err: &mut dyn Write,
) -> Result<(), SimError> {
    if let Some(file) = &options.plot {
        write_plot(Path::new(file), &svg(), settings)?;
        let _ = writeln!(err, "written: {file}");
    }
    Ok(())
}

fn run_inner(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> Result<i32, SimError> {
    let options = parse_options(args)?;
    let settings = match &options.config {
        Some(path) => read_settings(path)?,
        None => SimSettings::default(),
    };
    if options.analysis.is_none() && options.input.is_none() && options.schematic.is_none() {
        let _ = err.write_all(USAGE.as_bytes());
        return Err(bad(
            "an analysis is needed: --op, --dc, --ac, --tran, --netlist or --check-filter",
        ));
    }
    if let Some(Analysis::CheckFilter(words)) = &options.analysis {
        if options.input.is_some() {
            return Err(bad("--check-filter takes no input file"));
        }
        return check_filter(words, &options, &settings, out, err);
    }
    let netlist = if let Some(path) = &options.schematic {
        if options.input.is_some() {
            return Err(bad(
                "--schematic and an input file cannot be given together",
            ));
        }
        if options.model.is_some() {
            return Err(bad(
                "--model applies to a netlist file; give the models of a schematic with --models",
            ));
        }
        let prepared = prepare(
            &Inputs {
                schematic: path,
                models: options.table.as_deref(),
                erc_config: options.erc_config.as_deref(),
                no_erc: options.no_erc,
            },
            &settings,
            options.lang,
        )
        .map_err(|why| SimError::new(INPUT_UNREADABLE, why))?;
        let report = &prepared.generated.report;
        let _ = err.write_all(report.to_text(options.lang).as_bytes());
        if report.has_errors() {
            let _ = writeln!(
                err,
                "error: the netlist of the schematic has errors (listed above); nothing was simulated"
            );
            return Ok(1);
        }
        read_generated(&prepared.generated, Some(&prepared.folder), &settings)?
    } else {
        if options.table.is_some() || options.erc_config.is_some() || options.no_erc {
            return Err(bad(
                "--models, --erc-config and --no-erc apply to --schematic",
            ));
        }
        let Some(input) = &options.input else {
            let _ = err.write_all(USAGE.as_bytes());
            return Err(bad("an input file is needed"));
        };
        load(
            input,
            options.model.as_deref(),
            &settings,
            options.lang,
            err,
        )?
    };
    // a .temp line of the netlist sets the temperature
    let settings = settings.for_netlist(&netlist);
    let file_input: Option<&str> = match (&options.schematic, &options.input) {
        (None, Some(path)) if !is_json_path(path) => Some(path.as_str()),
        _ => None,
    };
    let advanced = [&options.noise, &options.poles, &options.figures]
        .iter()
        .filter(|o| o.is_some())
        .count();
    let extra = advanced > 0
        || !options.steps.is_empty()
        || !options.measures.is_empty()
        || options.mc
        || !options.sens.is_empty();
    if options.compare && extra {
        return Err(bad(
            "--compare-ngspice compares one analysis: --op, --dc, --ac or --tran alone",
        ));
    }
    if advanced > 1 {
        return Err(bad(
            "--noise, --poles and --figures cannot be given together",
        ));
    }
    if options.plot.is_some() && (extra || options.compare) {
        return Err(bad("--plot draws one analysis: --dc, --ac or --tran alone"));
    }
    if advanced == 1 {
        return advanced_ac(&options, &netlist, &settings, out);
    }
    if options.pole_order.is_some() {
        return Err(bad("--pole-order applies to --poles"));
    }
    let study_asked = !options.steps.is_empty()
        || !options.measures.is_empty()
        || options.mc
        || !options.sens.is_empty()
        || (!options.compare && options.analysis.is_none() && !netlist.measures.is_empty());
    if study_asked && options.plot.is_some() {
        return Err(bad("--plot draws one analysis: --dc, --ac or --tran alone"));
    }
    if study_asked {
        return study_command(&options, &netlist, &settings, file_input, out);
    }
    if options.seed.is_some() || options.tol.is_some() {
        return Err(bad("--seed and --tol apply to --mc"));
    }
    let from_netlist;
    let analysis = match &options.analysis {
        Some(analysis) => analysis,
        None => {
            let Some(first) = netlist.analyses.first() else {
                let _ = err.write_all(USAGE.as_bytes());
                return Err(bad(
                    "an analysis is needed: --op, --dc, --ac, --tran, --netlist or --check-filter (the netlist asks for none)",
                ));
            };
            if netlist.analyses.len() > 1 {
                let _ = writeln!(
                    err,
                    "note: the netlist asks for {} analyses; the first one is run (name another with --op, --dc, --ac or --tran)",
                    netlist.analyses.len()
                );
            }
            from_netlist = from_directive(first);
            &from_netlist
        }
    };
    if let Analysis::Netlist = analysis {
        let _ = out.write_all(to_spice(&netlist).as_bytes());
        return Ok(0);
    }
    if options.compare {
        return compare_command(&options, analysis, &netlist, &settings, out, err);
    }
    if options.plot.is_some() && matches!(analysis, Analysis::Op) {
        return Err(bad("--plot needs --dc, --ac or --tran"));
    }
    let circuit = Circuit::compile(&netlist, &settings)?;
    let labels = circuit.labels();
    let selected = select(&labels, &options.probes)?;
    match analysis {
        Analysis::Op => {
            let result = operating_point(&circuit, &settings)?;
            emit(
                &options,
                &settings,
                op_csv(&result, &selected),
                op_json(&result, &selected),
                out,
            )?;
        }
        Analysis::Dc(first, second) if second.is_some() || is_temperature(first) => {
            let result = sweep(&netlist, &settings, first, second.as_ref())?;
            plot(&options, &settings, || sweep_svg(&result, &selected), err)?;
            emit(
                &options,
                &settings,
                sweep_csv(&result, &selected),
                sweep_json(&result, &selected),
                out,
            )?;
        }
        Analysis::Dc(request, _) => {
            let result = dc_sweep(&circuit, &settings, request)?;
            plot(&options, &settings, || dc_svg(&result, &selected), err)?;
            emit(
                &options,
                &settings,
                dc_csv(&result, &selected),
                dc_json(&result, &selected),
                out,
            )?;
        }
        Analysis::Ac(kind, points, start, stop) => {
            let request = AcRequest {
                kind: *kind,
                points: *points,
                start_hz: *start,
                stop_hz: *stop,
            };
            let result = ac_analysis(&circuit, &settings, &request)?;
            plot(&options, &settings, || ac_svg(&result, &selected), err)?;
            emit(
                &options,
                &settings,
                ac_csv(&result, &selected),
                ac_json(&result, &selected),
                out,
            )?;
        }
        Analysis::Tran(step, stop, uic) => {
            let request = TranRequest {
                tstep: *step,
                tstop: *stop,
                method: options.method,
                adaptive: options.adaptive,
                uic: options.uic || *uic,
            };
            let result = transient(&circuit, &settings, &request)?;
            for note in &result.notes {
                let _ = writeln!(err, "warning: {}", note.message(options.lang));
            }
            plot(&options, &settings, || tran_svg(&result, &selected), err)?;
            emit(
                &options,
                &settings,
                tran_csv(&result, &selected),
                tran_json(&result, &selected),
                out,
            )?;
        }
        Analysis::Netlist | Analysis::CheckFilter(_) => {}
    }
    Ok(0)
}

/// Runs the command with the arguments that follow its name. Returns the exit code.
pub(crate) fn sim_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match run_inner(args, out, err) {
        Ok(code) => code,
        Err(e) => {
            // the language is the one asked for, or English when the arguments were not read
            let lang = args
                .iter()
                .position(|a| *a == "--lang")
                .and_then(|i| args.get(i + 1))
                .and_then(|tag| Lang::from_tag(tag))
                .unwrap_or(Lang::En);
            let _ = writeln!(err, "error: {}", e.message(lang));
            // an analysis, a step or a measure written on the command line that does not make
            // sense is wrong use; the same in the netlist file is work not done
            let asked = |names: &[&str]| args.iter().any(|a| names.contains(a));
            let wrong_use = match e.code {
                "PHOENIX-SIM-012" => asked(&["--dc", "--tran", "--ac"]),
                "PHOENIX-SIM-025" => asked(&["--step"]),
                "PHOENIX-SIM-026" => asked(&["--step", "--measure"]),
                _ => false,
            };
            if wrong_use {
                2
            } else {
                crate::exit::of_code(e.code)
            }
        }
    }
}
