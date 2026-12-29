// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sim/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! A circuit simulator of our own for EH3D-PHOENIX-PCB: linear circuits and non-linear ones
//! (diodes with series resistance, junction capacitance and breakdown, bipolar transistors,
//! MOSFETs of level 1, voltage-controlled switches, operational-amplifier macromodels and
//! comparators), solved by modified nodal analysis. It links no engine and has no dependency
//! beyond the complex numbers of the RF crate.
//!
//! * [`units`], [`expr`], [`netlist`], [`parse`] and [`write`]: the netlist in memory, and the
//!   reader and writer of SPICE-style text (`R C L V I E G F H K D Q M S U X`, `.param`, `.model`,
//!   `.subckt` with parameters, `.global`, `.temp`, the analysis directives `.op .dc .tran .ac`; the suffixes `f p n u m k meg g t
//!   mil`), with typed errors that say the line;
//! * [`mod@include`]: a netlist read from a file, with `.include` and `.lib` of files in the same
//!   folder (or in the folders the settings allow) and a separate file of models;
//! * [`sweep`], [`temperature`] and [`plot`]: nested DC sweeps and sweeps of the temperature, the
//!   temperature dependence of the semiconductor models, and the waveforms as an SVG picture;
//! * [`circuit`]: the subcircuits expanded, the nodes numbered, the elements sorted by kind, the
//!   check for nodes with no path to ground;
//! * [`linalg`]: Gaussian elimination with partial pivoting, real and complex, that names the
//!   unknown a singular matrix leaves undetermined;
//! * [`real`], [`dc`], [`tran`]: the stamps, the device equations, the Newton-Raphson iteration,
//!   the operating point (with gmin stepping and source stepping as fallbacks, and a report of
//!   the iterations and the residual), the DC sweep of a source and the transient
//!   analysis (backward Euler and trapezoidal, fixed step or adaptive step that stops at the
//!   corners of the sources, initial conditions);
//! * [`ac`] and [`noise`]: the small-signal sweep (linear, per decade, per octave) with magnitude,
//!   phase and group delay, and the noise at an output (thermal and shot noise);
//! * [`export`]: the netlist of a schematic, with a report of what could not be translated;
//! * [`schgen`], [`modeltable`], [`partvalue`] and [`netcodes`]: the netlist made from a schematic
//!   with no netlist written by hand: the model of each part from a table (`config/sim_models.cfg`)
//!   and from the attributes of the part, values written as `4k7` or `1u5`, stable names for the
//!   nets, subcircuits from `.include` files of one folder, the operating point net by net, and a
//!   report with the codes `PHOENIX-NETLIST-001` to `012` in the eight languages;
//! * [`supply`]: the skeleton of the power-supply assistant: a specification entered whole, a table of
//!   topologies with the criterion of each, and two designs, an ideal buck converter and a flyback
//!   fed from the mains, with every quantity marked as calculated, estimated or assumed and with the
//!   range of validity of its model;
//! * [`supply_report`]: the text report of those designs in the eight languages;
//! * [`sketch`]: a small schematic written as a few lines of text, for tests and reference cases;
//! * [`filter`]: the coherence check of a ladder filter of the RF crate against its simulation;
//! * [`output`]: deterministic CSV and JSON tables;
//! * [`measure`], [`step`], [`montecarlo`], [`random`], [`study`], [`poles`] and [`report`]: the
//!   advanced analyses, with no screen: `.measure` (value at an instant, extremes, mean, rms,
//!   crossings, rise and fall times, gain and phase at a frequency, bandwidth, peak, quality
//!   factor, unity-gain frequency and the phase and gain margins), `.step` of a parameter, an
//!   element or a source, Monte Carlo over the tolerances of resistors, capacitors and inductors
//!   with a generator of our own and a fixed seed, the sensitivity of a measure to a parameter,
//!   the poles and zeros of a circuit from a rational fit of its AC response, and the tables of
//!   all of them (`phoenix-sim-measure/1` and others);
//! * [`settings`] and [`codes`]: every limit and tolerance, read from `config/sim.cfg`, and the
//!   codes `PHOENIX-SIM-001` to `PHOENIX-SIM-031` with their titles in the eight languages;
//! * [`ngspice`] and [`compare`]: the comparison with ngspice, when a person has installed it: it
//!   is run as a program of its own, never linked.
//!
//! **State: prototype.** The results are an own numerical approximation: the tests use values of
//! the textbooks, properties and a set of reference circuits compared with ngspice, but nothing
//! has been compared with a measurement. The device models are simple (no high-injection
//! effects, a temperature dependence of the saturation currents, gains, mobility and threshold
//! only, no flicker noise) and the op-amp is a macromodel.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod ac;
pub mod circuit;
pub mod codes;
pub mod compare;
pub mod dc;
pub mod export;
pub mod expr;
pub mod filter;
pub mod include;
pub mod linalg;
pub mod measure;
pub mod modeltable;
pub mod montecarlo;
pub mod netcodes;
pub mod netlist;
pub mod ngspice;
pub mod noise;
pub mod output;
pub mod parse;
pub mod partvalue;
pub mod plot;
pub mod poles;
pub mod random;
pub mod real;
pub mod report;
pub mod schgen;
pub mod settings;
pub mod sketch;
pub mod step;
pub mod study;
mod subckt_params;
pub mod supply;
pub mod supply_report;
pub mod sweep;
pub mod temperature;
pub mod tran;
pub mod units;
pub mod write;

pub use ac::{ac_analysis, ac_at, AcRequest, AcResult, SweepKind};
pub use circuit::Circuit;
pub use codes::SimError;
pub use dc::{dc_sweep, operating_point, DcRequest, DcResult, OpResult};
pub use export::{netlist_from_schematic, netlist_from_schematic_json, ExportReport};
pub use filter::{compare_filter, Coherence};
pub use include::{read_netlist_file, read_netlist_file_with_params, read_netlist_text};
pub use measure::{parse_measure, MeasureKind, MeasureSpec};
pub use modeltable::{Device, ModelTable, PartProps, Rule};
pub use montecarlo::{summarize, Summary, Tolerance};
pub use netcodes::GenIssue;
pub use netlist::{Directive, Netlist};
pub use noise::{noise_analysis, NoiseContribution, NoiseResult};
pub use parse::{parse, parse_with_params};
pub use poles::{pole_zero, PoleZero};
pub use random::Rng;
pub use real::Method;
pub use schgen::{
    generate_netlist, generate_netlist_hier, operating_table, read_generated, MeterReading,
    NetlistReport, NetlistText, NodeVoltage, OpTable, SourceCurrent,
};
pub use settings::SimSettings;
pub use sketch::schematic_from_sketch;
pub use step::{parse_step, StepSpec, Target};
pub use study::{run_study, McSpec, StudyPlan, StudyTable};
pub use sweep::{sweep, SweepResult};
pub use tran::{transient, TranRequest, TranResult};
pub use write::to_spice;
