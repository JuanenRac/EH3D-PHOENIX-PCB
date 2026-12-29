// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sim/src/parse.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The reader of SPICE-style netlists.
//!
//! The first line is the title. Comments start with `*` (a whole line) or `;` (the rest of a
//! line); a line that starts with `+` continues the one before. Supported: `R C L V I E G F H K
//! D Q M S U X`, `.param`, `.model` (diodes, LEDs, Zener diodes, bipolar and MOS transistors,
//! switches, op-amps and comparators; a model inside a `.subckt` belongs to it), `.subckt` /
//! `.ends` with or without parameters (see `subckt_params`), `.global`, `.temp` and `.end`. The
//! analysis directives `.op`, `.dc`, `.tran` and `.ac` are read into
//! [`Netlist::analyses`], `.step` into [`Netlist::steps`] and `.measure` into
//! [`Netlist::measures`]; `tol=5%` at the end of a resistor, capacitor or inductor line is its
//! tolerance for a Monte Carlo study ([`Netlist::tolerances`]); other directives (`.print`,
//! `.options` ...) are noted in [`Netlist::ignored`]. An `.include` or a `.lib` is refused here:
//! it is read only from a file (see [`mod@crate::include`]). Every error names its line.

use std::collections::{BTreeMap, BTreeSet};

use crate::ac::SweepKind;
use crate::codes::{
    SimError, DIRECTIVE_INVALID, DUPLICATE_NAME, INCLUDE_REFUSED, LIMIT_EXCEEDED, MC_INVALID,
    MODEL_MISMATCH, NETLIST_SYNTAX, SUBCKT_INVALID, UNDEFINED, UNSUPPORTED, VALUE_INVALID,
};
use crate::dc::DcRequest;
use crate::expr::{eval, ExprError};
use crate::measure::{parse_measure, MeasureSpec};
use crate::montecarlo::{parse_dist, parse_fraction, Tolerance};
use crate::netlist::{
    BjtModel, ComparatorModel, DiodeModel, Directive, Element, Ignored, Kind, Model, MosModel,
    Netlist, OpampModel, Source, Subckt, SwitchModel, Wave,
};
use crate::settings::SimSettings;
use crate::step::{parse_step, StepSpec};
use crate::subckt_params::{split_instance, take_templates, Expander, Pending};
use crate::sweep::TEMP;
use crate::units::parse_number;

pub(crate) struct Env<'a> {
    pub(crate) params: &'a BTreeMap<String, f64>,
    pub(crate) max_depth: usize,
}

/// Splits a logical line into tokens. Spaces, parentheses and commas separate; `=` is a token of
/// its own; a group between braces is one token.
pub(crate) fn tokenize(line: &str, number: usize) -> Result<Vec<String>, SimError> {
    let chars: Vec<char> = line.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || c == '(' || c == ')' || c == ',' {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            i += 1;
        } else if c == '=' {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            out.push("=".to_string());
            i += 1;
        } else if c == '{' {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            let mut depth = 0usize;
            let mut j = i;
            let mut closed = false;
            while j < chars.len() {
                if chars[j] == '{' {
                    depth += 1;
                } else if chars[j] == '}' {
                    depth -= 1;
                    if depth == 0 {
                        closed = true;
                        break;
                    }
                }
                j += 1;
            }
            if !closed {
                return Err(SimError::at(
                    NETLIST_SYNTAX,
                    number,
                    "a brace is not closed".to_string(),
                ));
            }
            out.push(chars[i..=j].iter().collect());
            i = j + 1;
        } else {
            current.push(c);
            i += 1;
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    Ok(out)
}

/// The value of a token: a number with a suffix, or an expression between braces.
pub(crate) fn value(token: &str, number: usize, env: &Env) -> Result<f64, SimError> {
    if let Some(inner) = token.strip_prefix('{') {
        let inner = inner.strip_suffix('}').unwrap_or(inner);
        return match eval(inner, env.params, env.max_depth) {
            Ok(v) => Ok(v),
            Err(ExprError::Syntax(why)) => Err(SimError::at(
                VALUE_INVALID,
                number,
                format!("{{{inner}}}: {why}"),
            )),
            Err(ExprError::Undefined(name)) => Err(SimError::at(
                UNDEFINED,
                number,
                format!("parameter {name} is not defined"),
            )),
        };
    }
    parse_number(token)
        .ok_or_else(|| SimError::at(VALUE_INVALID, number, format!("'{token}' is not a number")))
}

pub(crate) fn node(token: &str, number: usize) -> Result<String, SimError> {
    if token.is_empty() || token.starts_with('{') || token == "=" {
        return Err(SimError::at(
            NETLIST_SYNTAX,
            number,
            format!("'{token}' is not a node name"),
        ));
    }
    Ok(token.to_lowercase())
}

fn is_keyword(token: &str) -> bool {
    matches!(
        token.to_ascii_lowercase().as_str(),
        "dc" | "ac" | "sin" | "pulse" | "pwl"
    )
}

fn parse_source(
    name: &str,
    tokens: &[String],
    number: usize,
    env: &Env,
) -> Result<Source, SimError> {
    let syntax = |why: &str| SimError::at(NETLIST_SYNTAX, number, format!("{name}: {why}"));
    let invalid = |why: &str| SimError::at(VALUE_INVALID, number, format!("{name}: {why}"));
    let mut source = Source {
        dc: None,
        ac: None,
        wave: Wave::None,
    };
    let mut i = 0;
    while i < tokens.len() {
        let key = tokens[i].to_ascii_lowercase();
        match key.as_str() {
            "dc" => {
                let token = tokens
                    .get(i + 1)
                    .ok_or_else(|| syntax("DC needs a value"))?;
                source.dc = Some(value(token, number, env)?);
                i += 2;
            }
            "ac" => {
                let token = tokens
                    .get(i + 1)
                    .ok_or_else(|| syntax("AC needs a value"))?;
                let magnitude = value(token, number, env)?;
                i += 2;
                let mut phase = 0.0;
                if let Some(next) = tokens.get(i) {
                    if !is_keyword(next) {
                        phase = value(next, number, env)?;
                        i += 1;
                    }
                }
                source.ac = Some((magnitude, phase));
            }
            "sin" | "pulse" | "pwl" => {
                i += 1;
                let mut args: Vec<f64> = Vec::new();
                while i < tokens.len() && !is_keyword(&tokens[i]) {
                    args.push(value(&tokens[i], number, env)?);
                    i += 1;
                }
                source.wave = match key.as_str() {
                    "sin" => {
                        if !(3..=6).contains(&args.len()) {
                            return Err(syntax(
                                "SIN needs 3 to 6 values: vo va freq td theta phase",
                            ));
                        }
                        let get = |k: usize| args.get(k).copied().unwrap_or(0.0);
                        if args[2] <= 0.0 {
                            return Err(invalid("the frequency of SIN must be above zero"));
                        }
                        Wave::Sin {
                            vo: args[0],
                            va: args[1],
                            freq: args[2],
                            td: get(3),
                            theta: get(4),
                            phase_deg: get(5),
                        }
                    }
                    "pulse" => {
                        if args.len() != 7 {
                            return Err(syntax("PULSE needs 7 values: v1 v2 td tr tf pw per"));
                        }
                        let (td, tr, tf, pw, per) = (args[2], args[3], args[4], args[5], args[6]);
                        if td < 0.0 || tr < 0.0 || tf < 0.0 || pw < 0.0 || per < 0.0 {
                            return Err(invalid("the times of PULSE cannot be negative"));
                        }
                        if per > 0.0 && tr + pw + tf > per {
                            return Err(invalid("the period of PULSE is shorter than its pulse"));
                        }
                        Wave::Pulse {
                            v1: args[0],
                            v2: args[1],
                            td,
                            tr,
                            tf,
                            pw,
                            per,
                        }
                    }
                    _ => {
                        if args.len() < 2 || !args.len().is_multiple_of(2) {
                            return Err(syntax("PWL needs pairs of time and value"));
                        }
                        let points: Vec<(f64, f64)> =
                            args.chunks(2).map(|p| (p[0], p[1])).collect();
                        if points.windows(2).any(|w| w[1].0 < w[0].0) {
                            return Err(invalid("the times of PWL must not decrease"));
                        }
                        Wave::Pwl(points)
                    }
                };
            }
            _ => {
                if i == 0 {
                    source.dc = Some(value(&tokens[0], number, env)?);
                    i += 1;
                } else {
                    return Err(syntax(&format!("'{}' is not understood", tokens[i])));
                }
            }
        }
    }
    if source.dc.is_none() && source.ac.is_none() && source.wave == Wave::None {
        return Err(syntax("a source needs a value"));
    }
    Ok(source)
}

fn parse_ic(
    name: &str,
    rest: &[String],
    number: usize,
    env: &Env,
) -> Result<Option<f64>, SimError> {
    if rest.is_empty() {
        return Ok(None);
    }
    if rest.len() == 3 && rest[0].eq_ignore_ascii_case("ic") && rest[1] == "=" {
        return Ok(Some(value(&rest[2], number, env)?));
    }
    Err(SimError::at(
        NETLIST_SYNTAX,
        number,
        format!("{name}: only ic = value may follow the value"),
    ))
}

/// Reads one element line (already split into tokens).
pub(crate) fn parse_element(
    tokens: &[String],
    number: usize,
    env: &Env,
) -> Result<Element, SimError> {
    let name = tokens[0].clone();
    let letter = name.chars().next().map_or(' ', |c| c.to_ascii_lowercase());
    let syntax = |why: &str| SimError::at(NETLIST_SYNTAX, number, format!("{name}: {why}"));
    let invalid = |why: &str| SimError::at(VALUE_INVALID, number, format!("{name}: {why}"));
    let make = |nodes: Vec<String>, kind: Kind| Element {
        name: name.clone(),
        nodes,
        kind,
    };
    match letter {
        'r' | 'c' | 'l' => {
            if tokens.len() < 4 {
                return Err(syntax("needs two nodes and a value"));
            }
            let nodes = vec![node(&tokens[1], number)?, node(&tokens[2], number)?];
            let v = value(&tokens[3], number, env)?;
            let ic = parse_ic(&name, &tokens[4..], number, env)?;
            match letter {
                'r' => {
                    if tokens.len() > 4 {
                        return Err(syntax("a resistor takes no more than its value"));
                    }
                    if v <= 0.0 {
                        return Err(invalid("the resistance must be above zero"));
                    }
                    Ok(make(nodes, Kind::Resistor(v)))
                }
                'c' => {
                    if v < 0.0 {
                        return Err(invalid("the capacitance cannot be negative"));
                    }
                    Ok(make(nodes, Kind::Capacitor { value: v, ic }))
                }
                _ => {
                    if v <= 0.0 {
                        return Err(invalid("the inductance must be above zero"));
                    }
                    Ok(make(nodes, Kind::Inductor { value: v, ic }))
                }
            }
        }
        'v' | 'i' => {
            if tokens.len() < 4 {
                return Err(syntax("needs two nodes and a value"));
            }
            let nodes = vec![node(&tokens[1], number)?, node(&tokens[2], number)?];
            let source = parse_source(&name, &tokens[3..], number, env)?;
            if letter == 'v' {
                Ok(make(nodes, Kind::Voltage(source)))
            } else {
                Ok(make(nodes, Kind::Current(source)))
            }
        }
        'e' | 'g' => {
            if tokens.len() != 6 {
                return Err(syntax("needs four nodes and a gain"));
            }
            let mut nodes = Vec::new();
            for token in &tokens[1..5] {
                nodes.push(node(token, number)?);
            }
            let gain = value(&tokens[5], number, env)?;
            if letter == 'e' {
                Ok(make(nodes, Kind::Vcvs(gain)))
            } else {
                Ok(make(nodes, Kind::Vccs(gain)))
            }
        }
        'f' | 'h' => {
            if tokens.len() != 5 {
                return Err(syntax("needs two nodes, a voltage source and a gain"));
            }
            let nodes = vec![node(&tokens[1], number)?, node(&tokens[2], number)?];
            let control = tokens[3].clone();
            let gain = value(&tokens[4], number, env)?;
            if letter == 'f' {
                Ok(make(nodes, Kind::Cccs { control, gain }))
            } else {
                Ok(make(nodes, Kind::Ccvs { control, rm: gain }))
            }
        }
        'k' => {
            if tokens.len() != 4 {
                return Err(syntax("needs two inductors and a coefficient"));
            }
            let k = value(&tokens[3], number, env)?;
            if k <= 0.0 || k >= 1.0 {
                return Err(invalid(
                    "the coupling coefficient must be above 0 and below 1",
                ));
            }
            Ok(make(
                Vec::new(),
                Kind::Mutual {
                    l1: tokens[1].clone(),
                    l2: tokens[2].clone(),
                    k,
                },
            ))
        }
        'd' => {
            if tokens.len() != 4 {
                return Err(syntax("needs an anode, a cathode and a model"));
            }
            let nodes = vec![node(&tokens[1], number)?, node(&tokens[2], number)?];
            Ok(make(
                nodes,
                Kind::Diode {
                    model: tokens[3].to_lowercase(),
                },
            ))
        }
        'q' => {
            if tokens.len() == 6 {
                return Err(SimError::at(
                    UNSUPPORTED,
                    number,
                    format!("{name}: a fourth node (the substrate) is not supported"),
                ));
            }
            if tokens.len() != 5 {
                return Err(syntax("needs a collector, a base, an emitter and a model"));
            }
            let mut nodes = Vec::new();
            for token in &tokens[1..4] {
                nodes.push(node(token, number)?);
            }
            Ok(make(
                nodes,
                Kind::Bjt {
                    model: tokens[4].to_lowercase(),
                },
            ))
        }
        'm' => {
            if tokens.len() < 6 {
                return Err(syntax(
                    "needs a drain, a gate, a source, a bulk and a model",
                ));
            }
            let mut nodes = Vec::new();
            for token in &tokens[1..5] {
                nodes.push(node(token, number)?);
            }
            let rest = &tokens[6..];
            if !rest.len().is_multiple_of(3) {
                return Err(syntax("W and L are written name = value"));
            }
            let (mut w, mut l) = (None, None);
            for triple in rest.chunks(3) {
                if triple[1] != "=" {
                    return Err(syntax("W and L are written name = value"));
                }
                let v = value(&triple[2], number, env)?;
                match triple[0].to_ascii_lowercase().as_str() {
                    "w" => w = Some(v),
                    "l" => l = Some(v),
                    other => return Err(syntax(&format!("'{other}' is not understood"))),
                }
            }
            if w.is_some_and(|v| !positive(v)) || l.is_some_and(|v| !positive(v)) {
                return Err(invalid("W and L must be above zero"));
            }
            Ok(make(
                nodes,
                Kind::Mosfet {
                    model: tokens[5].to_lowercase(),
                    w,
                    l,
                },
            ))
        }
        's' => {
            if tokens.len() != 6 {
                return Err(syntax(
                    "needs two switched nodes, a positive and a negative control node and a model",
                ));
            }
            let mut nodes = Vec::new();
            for token in &tokens[1..5] {
                nodes.push(node(token, number)?);
            }
            Ok(make(
                nodes,
                Kind::Switch {
                    model: tokens[5].to_lowercase(),
                },
            ))
        }
        'u' => {
            if tokens.len() != 5 {
                return Err(syntax(
                    "needs a non-inverting input, an inverting input, an output and a model",
                ));
            }
            let mut nodes = Vec::new();
            for token in &tokens[1..4] {
                nodes.push(node(token, number)?);
            }
            Ok(make(
                nodes,
                Kind::Amp {
                    model: tokens[4].to_lowercase(),
                },
            ))
        }
        'x' => {
            if tokens.len() < 3 {
                return Err(syntax("needs nodes and the name of a subcircuit"));
            }
            let last = tokens.len() - 1;
            let mut nodes = Vec::new();
            for token in &tokens[1..last] {
                nodes.push(node(token, number)?);
            }
            Ok(make(
                nodes,
                Kind::Instance {
                    subckt: tokens[last].to_lowercase(),
                },
            ))
        }
        other => Err(SimError::at(
            UNSUPPORTED,
            number,
            format!("{name}: elements of type '{other}' are not supported"),
        )),
    }
}

fn positive(v: f64) -> bool {
    v.is_finite() && v > 0.0
}

fn not_negative(v: f64) -> bool {
    v.is_finite() && v >= 0.0
}

/// Reads the `name = value` pairs of a `.model` line, the names in lower case.
pub(crate) fn model_pairs(
    rest: &[String],
    number: usize,
    env: &Env,
) -> Result<Vec<(String, f64)>, SimError> {
    let shape = || {
        SimError::at(
            NETLIST_SYNTAX,
            number,
            "model parameters are written name = value".to_string(),
        )
    };
    if !rest.len().is_multiple_of(3) {
        return Err(shape());
    }
    let mut out = Vec::new();
    for triple in rest.chunks(3) {
        if triple[1] != "=" {
            return Err(shape());
        }
        out.push((
            triple[0].to_ascii_lowercase(),
            value(&triple[2], number, env)?,
        ));
    }
    Ok(out)
}

/// Builds a model of the type named on a `.model` line. A parameter that is not known is noted in
/// `ignored`, as SPICE programs do.
pub(crate) fn build_model(
    kind: &str,
    pairs: &[(String, f64)],
    settings: &SimSettings,
    number: usize,
    ignored: &mut Vec<Ignored>,
) -> Result<Model, SimError> {
    let bad = |why: &str| SimError::at(VALUE_INVALID, number, why.to_string());
    let mut note = |key: &str| {
        ignored.push(Ignored {
            line: number,
            text: format!("model parameter {key}"),
        })
    };
    match kind {
        "d" | "led" | "zener" => {
            let mut m = if kind == "led" {
                DiodeModel::new(settings.led_is, settings.led_n)
            } else {
                DiodeModel::new(settings.diode_is, settings.diode_n)
            };
            m.ibv = settings.diode_ibv;
            for (key, v) in pairs {
                let v = *v;
                match key.as_str() {
                    "is" => m.is = v,
                    "n" => m.n = v,
                    "rs" => m.rs = v,
                    "cjo" | "cj0" => m.cjo = v,
                    "vj" => m.vj = v,
                    "m" => m.m = v,
                    "fc" => m.fc = v,
                    "tt" => m.tt = v,
                    "bv" => m.bv = Some(v),
                    "ibv" => m.ibv = v,
                    "nbv" => m.nbv = v,
                    "eg" => m.eg = v,
                    "xti" => m.xti = v,
                    other => note(other),
                }
            }
            if !positive(m.is) || !positive(m.n) {
                return Err(bad("IS and N of a diode must be above zero"));
            }
            if !not_negative(m.rs) || !not_negative(m.cjo) || !not_negative(m.tt) {
                return Err(bad("RS, CJO and TT of a diode cannot be negative"));
            }
            if !positive(m.vj) || !not_negative(m.m) || !(0.0..1.0).contains(&m.fc) {
                return Err(bad(
                    "VJ of a diode must be above zero, M cannot be negative and FC must be in [0, 1)",
                ));
            }
            if m.bv.is_some_and(|b| !positive(b)) || !positive(m.ibv) || !positive(m.nbv) {
                return Err(bad("BV, IBV and NBV of a diode must be above zero"));
            }
            if !positive(m.eg) || !m.xti.is_finite() {
                return Err(bad("EG of a diode must be above zero and XTI a number"));
            }
            if kind == "zener" && m.bv.is_none() {
                return Err(bad("a ZENER model needs BV, the breakdown voltage"));
            }
            Ok(Model::Diode(m))
        }
        "npn" | "pnp" => {
            let mut m = BjtModel::new(
                kind == "pnp",
                settings.bjt_is,
                settings.bjt_bf,
                settings.bjt_br,
            );
            for (key, v) in pairs {
                let v = *v;
                match key.as_str() {
                    "is" => m.is = v,
                    "bf" => m.bf = v,
                    "br" => m.br = v,
                    "nf" => m.nf = v,
                    "nr" => m.nr = v,
                    "vaf" | "va" => m.vaf = Some(v),
                    "rb" => m.rb = v,
                    "rc" => m.rc = v,
                    "re" => m.re = v,
                    "cje" => m.cje = v,
                    "vje" => m.vje = v,
                    "mje" => m.mje = v,
                    "cjc" => m.cjc = v,
                    "vjc" => m.vjc = v,
                    "mjc" => m.mjc = v,
                    "fc" => m.fc = v,
                    "tf" => m.tf = v,
                    "tr" => m.tr = v,
                    "eg" => m.eg = v,
                    "xti" => m.xti = v,
                    "xtb" => m.xtb = v,
                    other => note(other),
                }
            }
            let strict = [m.is, m.bf, m.br, m.nf, m.nr, m.vje, m.vjc];
            if strict.iter().any(|v| !positive(*v)) || m.vaf.is_some_and(|v| !positive(v)) {
                return Err(bad(
                    "IS, BF, BR, NF, NR, VJE, VJC and VAF of a transistor must be above zero",
                ));
            }
            let loose = [m.rb, m.rc, m.re, m.cje, m.cjc, m.mje, m.mjc, m.tf, m.tr];
            if loose.iter().any(|v| !not_negative(*v)) || !(0.0..1.0).contains(&m.fc) {
                return Err(bad(
                    "RB, RC, RE, CJE, CJC, MJE, MJC, TF and TR of a transistor cannot be negative and FC must be in [0, 1)",
                ));
            }
            if !positive(m.eg) || !m.xti.is_finite() || !m.xtb.is_finite() {
                return Err(bad(
                    "EG of a transistor must be above zero and XTI and XTB numbers",
                ));
            }
            Ok(Model::Bjt(m))
        }
        "nmos" | "pmos" => {
            let mut m = MosModel {
                pmos: kind == "pmos",
                vto: settings.mos_vto,
                kp: settings.mos_kp,
                lambda: settings.mos_lambda,
                w: settings.mos_w,
                l: settings.mos_l,
                cgs: 0.0,
                cgd: 0.0,
                phi: 0.6,
            };
            for (key, v) in pairs {
                let v = *v;
                match key.as_str() {
                    "vto" | "vt0" => m.vto = v,
                    "kp" => m.kp = v,
                    "lambda" => m.lambda = v,
                    "w" => m.w = v,
                    "l" => m.l = v,
                    "cgs" => m.cgs = v,
                    "cgd" => m.cgd = v,
                    "phi" => m.phi = v,
                    other => note(other),
                }
            }
            if !m.vto.is_finite() || !positive(m.kp) || !positive(m.w) || !positive(m.l) {
                return Err(bad(
                    "VTO of a MOSFET must be a number and KP, W and L must be above zero",
                ));
            }
            if !not_negative(m.lambda) || !not_negative(m.cgs) || !not_negative(m.cgd) {
                return Err(bad("LAMBDA, CGS and CGD of a MOSFET cannot be negative"));
            }
            if !positive(m.phi) {
                return Err(bad("PHI of a MOSFET must be above zero"));
            }
            Ok(Model::Mos(m))
        }
        "opamp" => {
            let mut m = OpampModel {
                gain: settings.opamp_gain,
                gbw: settings.opamp_gbw,
                vpos: None,
                vneg: None,
                rout: settings.opamp_rout,
            };
            for (key, v) in pairs {
                let v = *v;
                match key.as_str() {
                    "gain" | "aol" => m.gain = v,
                    "gbw" => m.gbw = v,
                    "vpos" => m.vpos = Some(v),
                    "vneg" => m.vneg = Some(v),
                    "rout" => m.rout = v,
                    other => note(other),
                }
            }
            if !positive(m.gain) || !not_negative(m.gbw) || !positive(m.rout) {
                return Err(bad(
                    "GAIN and ROUT of an op-amp must be above zero and GBW cannot be negative",
                ));
            }
            match (m.vpos, m.vneg) {
                (None, None) => {}
                (Some(p), Some(n)) if p.is_finite() && n.is_finite() && p > n => {}
                _ => {
                    return Err(bad(
                        "VPOS and VNEG of an op-amp are given together and VPOS must be above VNEG",
                    ))
                }
            }
            Ok(Model::Opamp(m))
        }
        "comp" => {
            let mut m = ComparatorModel {
                vhigh: settings.comparator_high,
                vlow: settings.comparator_low,
                gain: settings.comparator_gain,
                rout: settings.opamp_rout,
            };
            for (key, v) in pairs {
                let v = *v;
                match key.as_str() {
                    "vhigh" => m.vhigh = v,
                    "vlow" => m.vlow = v,
                    "gain" => m.gain = v,
                    "rout" => m.rout = v,
                    other => note(other),
                }
            }
            if !m.vhigh.is_finite()
                || !m.vlow.is_finite()
                || m.vhigh <= m.vlow
                || !positive(m.gain)
                || !positive(m.rout)
            {
                return Err(bad(
                    "VHIGH of a comparator must be above VLOW and GAIN and ROUT must be above zero",
                ));
            }
            Ok(Model::Comparator(m))
        }
        "sw" => {
            let mut m = SwitchModel {
                vt: settings.sw_vt,
                vh: settings.sw_vh,
                ron: settings.sw_ron,
                roff: settings.sw_roff,
            };
            for (key, v) in pairs {
                let v = *v;
                match key.as_str() {
                    "vt" => m.vt = v,
                    "vh" => m.vh = v,
                    "ron" => m.ron = v,
                    "roff" => m.roff = v,
                    other => note(other),
                }
            }
            if !m.vt.is_finite() || !positive(m.vh) || !positive(m.ron) || !positive(m.roff) {
                return Err(bad(
                    "VT of a switch must be a number and VH, RON and ROFF must be above zero",
                ));
            }
            if m.roff <= m.ron {
                return Err(bad("ROFF of a switch must be above RON"));
            }
            Ok(Model::Switch(m))
        }
        other => Err(SimError::at(
            UNSUPPORTED,
            number,
            format!(
                "model type '{other}' is not supported (D, LED, ZENER, NPN, PNP, NMOS, PMOS, SW, OPAMP and COMP are)"
            ),
        )),
    }
}

/// Reads one element line from text (used by the export of a schematic). The parameters are the
/// ones already defined.
pub(crate) fn parse_element_line(
    text: &str,
    number: usize,
    params: &BTreeMap<String, f64>,
    settings: &SimSettings,
) -> Result<Element, SimError> {
    let tokens = tokenize(text, number)?;
    if tokens.is_empty() {
        return Err(SimError::at(
            NETLIST_SYNTAX,
            number,
            "the line is empty".to_string(),
        ));
    }
    let env = Env {
        params,
        max_depth: settings.max_expr_depth,
    };
    let tokens = if matches!(
        tokens[0].chars().next().map(|c| c.to_ascii_lowercase()),
        Some('r' | 'c' | 'l')
    ) {
        split_tolerance(tokens, number)?.0
    } else {
        tokens
    };
    parse_element(&tokens, number, &env)
}

/// An element with the line it was read from.
pub(crate) type Placed = (Element, usize);

/// The error for a model that is not there or that is of another kind.
fn check_model(
    element: &Element,
    model: &str,
    found: Option<&Model>,
    letter: char,
    number: usize,
) -> Result<(), SimError> {
    let Some(found) = found else {
        return Err(SimError::at(
            UNDEFINED,
            number,
            format!("{}: the model {model} is not defined", element.name),
        ));
    };
    let fits = matches!(
        (letter, found),
        ('d', Model::Diode(_))
            | ('q', Model::Bjt(_))
            | ('m', Model::Mos(_))
            | ('u', Model::Opamp(_))
            | ('u', Model::Comparator(_))
            | ('s', Model::Switch(_))
    );
    if fits {
        Ok(())
    } else {
        Err(SimError::at(
            MODEL_MISMATCH,
            number,
            format!(
                "{}: the model {model} is a {} and does not fit this element",
                element.name,
                found.type_name()
            ),
        ))
    }
}

/// Checks the references of the elements of one scope (the top level or one subcircuit). The
/// models of a subcircuit hide the ones of the netlist.
fn check_scope(
    elements: &[Placed],
    models: &BTreeMap<String, Model>,
    local: Option<&BTreeMap<String, Model>>,
    subckts: &BTreeMap<String, Subckt>,
) -> Result<(), SimError> {
    let mut kinds: BTreeMap<String, &Kind> = BTreeMap::new();
    for (element, _) in elements {
        kinds.insert(element.name.to_lowercase(), &element.kind);
    }
    let find = |name: &str| local.and_then(|l| l.get(name)).or_else(|| models.get(name));
    for (element, number) in elements {
        let number = *number;
        match &element.kind {
            Kind::Diode { model } => check_model(element, model, find(model), 'd', number)?,
            Kind::Bjt { model } => check_model(element, model, find(model), 'q', number)?,
            Kind::Mosfet { model, .. } => check_model(element, model, find(model), 'm', number)?,
            Kind::Amp { model } => check_model(element, model, find(model), 'u', number)?,
            Kind::Switch { model } => check_model(element, model, find(model), 's', number)?,
            Kind::Instance { subckt } => {
                let Some(sub) = subckts.get(subckt) else {
                    return Err(SimError::at(
                        UNDEFINED,
                        number,
                        format!("{}: the subcircuit {subckt} is not defined", element.name),
                    ));
                };
                if sub.ports.len() != element.nodes.len() {
                    return Err(SimError::at(
                        SUBCKT_INVALID,
                        number,
                        format!(
                            "{}: {subckt} has {} ports and the instance gives {}",
                            element.name,
                            sub.ports.len(),
                            element.nodes.len()
                        ),
                    ));
                }
            }
            Kind::Mutual { l1, l2, .. } => {
                if l1.eq_ignore_ascii_case(l2) {
                    return Err(SimError::at(
                        SUBCKT_INVALID,
                        number,
                        format!(
                            "{}: an inductor cannot be coupled with itself",
                            element.name
                        ),
                    ));
                }
                for l in [l1, l2] {
                    if !matches!(kinds.get(&l.to_lowercase()), Some(Kind::Inductor { .. })) {
                        return Err(SimError::at(
                            UNDEFINED,
                            number,
                            format!("{}: {l} is not an inductor of this circuit", element.name),
                        ));
                    }
                }
            }
            Kind::Cccs { control, .. } | Kind::Ccvs { control, .. }
                if !matches!(kinds.get(&control.to_lowercase()), Some(Kind::Voltage(_))) =>
            {
                return Err(SimError::at(
                    UNDEFINED,
                    number,
                    format!(
                        "{}: {control} is not a voltage source of this circuit",
                        element.name
                    ),
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

/// A subcircuit being read.
struct Building {
    name: String,
    ports: Vec<String>,
    elements: Vec<Placed>,
    names: BTreeSet<String>,
    models: BTreeMap<String, Model>,
    line: usize,
}

/// Reads the analysis directives `.op`, `.dc`, `.tran` and `.ac`.
fn parse_directive(
    word: &str,
    tokens: &[String],
    number: usize,
    env: &Env,
) -> Result<Directive, SimError> {
    let bad = |why: &str| SimError::at(DIRECTIVE_INVALID, number, format!("{word}: {why}"));
    let num = |token: &String| value(token, number, env);
    let rest = &tokens[1..];
    match word {
        ".op" => {
            if !rest.is_empty() {
                return Err(bad("takes no arguments"));
            }
            Ok(Directive::Op)
        }
        ".dc" => {
            if rest.len() != 4 && rest.len() != 8 {
                return Err(bad(
                    "needs a source (or temp), a start, a stop and a step, once or twice",
                ));
            }
            let mut sweeps = Vec::with_capacity(2);
            for group in rest.chunks(4) {
                let (start, stop, step) = (num(&group[1])?, num(&group[2])?, num(&group[3])?);
                if !start.is_finite() || !stop.is_finite() || !step.is_finite() || step == 0.0 {
                    return Err(bad(
                        "the start, the stop and the step must be numbers and the step cannot be zero",
                    ));
                }
                if (stop - start) / step < 0.0 {
                    return Err(bad("the step goes away from the stop value"));
                }
                sweeps.push(DcRequest {
                    source: group[0].to_lowercase(),
                    start,
                    stop,
                    step,
                });
            }
            let outer = if sweeps.len() == 2 {
                sweeps.pop()
            } else {
                None
            };
            let inner = sweeps.remove(0);
            match outer {
                Some(outer) => {
                    if outer.source == inner.source {
                        return Err(bad("the two sweeps cannot move the same thing"));
                    }
                    Ok(Directive::NestedDc { inner, outer })
                }
                None => Ok(Directive::Dc {
                    source: inner.source,
                    start: inner.start,
                    stop: inner.stop,
                    step: inner.step,
                }),
            }
        }
        ".tran" => {
            let (uic, numbers) = match rest.last() {
                Some(last) if last.eq_ignore_ascii_case("uic") => (true, &rest[..rest.len() - 1]),
                _ => (false, rest),
            };
            if numbers.len() != 2 {
                return Err(bad(
                    "needs a step and a stop time (a start time and a largest step are not read) and may end with uic",
                ));
            }
            let (tstep, tstop) = (num(&numbers[0])?, num(&numbers[1])?);
            if !positive(tstep) || !positive(tstop) {
                return Err(bad("the step and the stop time must be above zero"));
            }
            Ok(Directive::Tran { tstep, tstop, uic })
        }
        ".ac" => {
            if rest.len() != 4 {
                return Err(bad(
                    "needs lin, dec or oct, a number of points, a start and a stop frequency",
                ));
            }
            let kind = match rest[0].to_ascii_lowercase().as_str() {
                "lin" => SweepKind::Linear,
                "dec" => SweepKind::Decade,
                "oct" => SweepKind::Octave,
                _ => return Err(bad("the first word is lin, dec or oct")),
            };
            let points = num(&rest[1])?;
            let (start_hz, stop_hz) = (num(&rest[2])?, num(&rest[3])?);
            if !points.is_finite() || points < 1.0 || points.fract() != 0.0 || points > 1e9 {
                return Err(bad("the number of points is not a whole number above zero"));
            }
            if !start_hz.is_finite() || !stop_hz.is_finite() || start_hz < 0.0 || stop_hz < start_hz
            {
                return Err(bad("the frequencies must satisfy 0 <= start <= stop"));
            }
            Ok(Directive::Ac {
                kind,
                points: points as usize,
                start_hz,
                stop_hz,
            })
        }
        _ => Err(bad("is not an analysis")),
    }
}

/// Takes `tol = X` and `dist = D` out of the tokens of a resistor, capacitor or inductor line
/// (they follow the value) and gives the tolerance they make.
pub(crate) fn split_tolerance(
    tokens: Vec<String>,
    number: usize,
) -> Result<(Vec<String>, Option<Tolerance>), SimError> {
    let mut out: Vec<String> = Vec::with_capacity(tokens.len());
    let mut rel: Option<f64> = None;
    let mut dist = None;
    let mut i = 0;
    while i < tokens.len() {
        let lower = tokens[i].to_ascii_lowercase();
        let is_option = i >= 4
            && (lower == "tol" || lower == "dist")
            && i + 2 < tokens.len()
            && tokens[i + 1] == "=";
        if !is_option {
            out.push(tokens[i].clone());
            i += 1;
            continue;
        }
        let word = tokens[i + 2].as_str();
        if lower == "tol" {
            rel = Some(parse_fraction(word).ok_or_else(|| {
                SimError::at(
                    MC_INVALID,
                    number,
                    format!(
                        "{}: tol={word} is not a tolerance (such as 5% or 0.05, below 100%)",
                        tokens[0]
                    ),
                )
            })?);
        } else {
            dist = Some(parse_dist(word).ok_or_else(|| {
                SimError::at(
                    MC_INVALID,
                    number,
                    format!("{}: dist={word} is not uniform or normal", tokens[0]),
                )
            })?);
        }
        i += 3;
    }
    let tolerance = match rel {
        Some(rel) => Some(Tolerance { rel, dist }),
        None => {
            if dist.is_some() {
                return Err(SimError::at(
                    MC_INVALID,
                    number,
                    format!("{}: dist= needs a tol= too", tokens[0]),
                ));
            }
            None
        }
    };
    Ok((out, tolerance))
}

/// Reads a netlist.
pub fn parse(text: &str, settings: &SimSettings) -> Result<Netlist, SimError> {
    parse_with_params(text, settings, &BTreeMap::new())
}

/// Reads a netlist in which the `.param` lines named in `overrides` (lower case) take the value
/// given there instead of the one they are written with; this is how a `.step param` runs the
/// netlist again.
pub fn parse_with_params(
    text: &str,
    settings: &SimSettings,
    overrides: &BTreeMap<String, f64>,
) -> Result<Netlist, SimError> {
    if text.len() as u64 > settings.max_file_bytes {
        return Err(SimError::new(
            LIMIT_EXCEEDED,
            format!(
                "the netlist is larger than max_file_bytes ({})",
                settings.max_file_bytes
            ),
        ));
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut title = String::new();
    let mut logical: Vec<(usize, String)> = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        if number > settings.max_lines {
            return Err(SimError::at(
                LIMIT_EXCEEDED,
                number,
                format!("more than max_lines ({}) lines", settings.max_lines),
            ));
        }
        if index == 0 {
            title = raw.trim().to_string();
            continue;
        }
        let body = raw.split(';').next().unwrap_or("").trim();
        if body.is_empty() || body.starts_with('*') {
            continue;
        }
        if let Some(rest) = body.strip_prefix('+') {
            match logical.last_mut() {
                Some(last) => {
                    last.1.push(' ');
                    last.1.push_str(rest.trim());
                }
                None => {
                    return Err(SimError::at(
                        NETLIST_SYNTAX,
                        number,
                        "a continuation line has nothing to continue".to_string(),
                    ))
                }
            }
        } else {
            logical.push((number, body.to_string()));
        }
    }

    let mut params: BTreeMap<String, f64> = BTreeMap::new();
    let mut models: BTreeMap<String, Model> = BTreeMap::new();
    let mut subckts: BTreeMap<String, Subckt> = BTreeMap::new();
    let mut sub_lines: BTreeMap<String, Vec<Placed>> = BTreeMap::new();
    let mut top: Vec<Placed> = Vec::new();
    let mut top_names: BTreeSet<String> = BTreeSet::new();
    let mut building: Option<Building> = None;
    let mut ignored: Vec<Ignored> = Vec::new();
    let mut analyses: Vec<(usize, Directive)> = Vec::new();
    let mut element_count = 0usize;
    let mut tolerances: BTreeMap<String, Tolerance> = BTreeMap::new();
    let mut steps: Vec<StepSpec> = Vec::new();
    let mut measures: Vec<MeasureSpec> = Vec::new();
    let mut globals: BTreeSet<String> = BTreeSet::new();
    let mut temperature: Option<f64> = None;
    let mut pending: Vec<Pending> = Vec::new();
    let (logical, templates) = take_templates(logical, settings)?;

    for (number, line) in &logical {
        let number = *number;
        let head = line
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if head == ".measure" || head == ".meas" || head == ".step" {
            // these lines are read as text: `v(out)` and `from=1m` are not split into tokens
            let rest = line.trim_start()[head.len()..].trim();
            if head == ".step" {
                steps.push(parse_step(rest, Some(number))?);
            } else {
                let spec = parse_measure(rest, Some(number))?;
                if measures
                    .iter()
                    .any(|m| m.name.eq_ignore_ascii_case(&spec.name))
                {
                    return Err(SimError::at(
                        DUPLICATE_NAME,
                        number,
                        format!("the measure {} is defined twice", spec.name),
                    ));
                }
                measures.push(spec);
            }
            continue;
        }
        let tokens = tokenize(line, number)?;
        if tokens.is_empty() {
            continue;
        }
        let first = tokens[0].to_ascii_lowercase();
        if first.starts_with('.') {
            match first.as_str() {
                ".end" => break,
                ".param" => {
                    let rest = &tokens[1..];
                    if rest.is_empty() || !rest.len().is_multiple_of(3) {
                        return Err(SimError::at(
                            NETLIST_SYNTAX,
                            number,
                            ".param needs name = value".to_string(),
                        ));
                    }
                    for triple in rest.chunks(3) {
                        if triple[1] != "=" || !triple[0].starts_with(|c: char| c.is_alphabetic()) {
                            return Err(SimError::at(
                                NETLIST_SYNTAX,
                                number,
                                ".param needs name = value".to_string(),
                            ));
                        }
                        let key = triple[0].to_lowercase();
                        if params.contains_key(&key) {
                            return Err(SimError::at(
                                DUPLICATE_NAME,
                                number,
                                format!("parameter {key} is defined twice"),
                            ));
                        }
                        let env = Env {
                            params: &params,
                            max_depth: settings.max_expr_depth,
                        };
                        let v = value(&triple[2], number, &env)?;
                        let v = overrides.get(&key).copied().unwrap_or(v);
                        params.insert(key, v);
                    }
                }
                ".model" => {
                    if tokens.len() < 3 {
                        return Err(SimError::at(
                            NETLIST_SYNTAX,
                            number,
                            ".model needs a name and a type".to_string(),
                        ));
                    }
                    let key = tokens[1].to_lowercase();
                    let taken = match building.as_ref() {
                        Some(b) => b.models.contains_key(&key),
                        None => models.contains_key(&key),
                    };
                    if taken {
                        return Err(SimError::at(
                            DUPLICATE_NAME,
                            number,
                            format!("model {key} is defined twice"),
                        ));
                    }
                    let env = Env {
                        params: &params,
                        max_depth: settings.max_expr_depth,
                    };
                    let pairs = model_pairs(&tokens[3..], number, &env)?;
                    let model = build_model(
                        &tokens[2].to_ascii_lowercase(),
                        &pairs,
                        settings,
                        number,
                        &mut ignored,
                    )?;
                    match building.as_mut() {
                        Some(b) => b.models.insert(key, model),
                        None => models.insert(key, model),
                    };
                }
                ".subckt" => {
                    if building.is_some() {
                        return Err(SimError::at(
                            SUBCKT_INVALID,
                            number,
                            "a subcircuit cannot be defined inside another".to_string(),
                        ));
                    }
                    if tokens.len() < 3 {
                        return Err(SimError::at(
                            SUBCKT_INVALID,
                            number,
                            ".subckt needs a name and at least one port".to_string(),
                        ));
                    }
                    let name = tokens[1].to_lowercase();
                    if subckts.contains_key(&name) || templates.contains_key(&name) {
                        return Err(SimError::at(
                            DUPLICATE_NAME,
                            number,
                            format!("subcircuit {name} is defined twice"),
                        ));
                    }
                    let mut ports: Vec<String> = Vec::new();
                    for token in &tokens[2..] {
                        let port = node(token, number)?;
                        if settings.is_netlist_ground(&port) || ports.contains(&port) {
                            return Err(SimError::at(
                                SUBCKT_INVALID,
                                number,
                                format!("port {port} is ground or is listed twice"),
                            ));
                        }
                        ports.push(port);
                    }
                    building = Some(Building {
                        name,
                        ports,
                        elements: Vec::new(),
                        names: BTreeSet::new(),
                        models: BTreeMap::new(),
                        line: number,
                    });
                }
                ".ends" => {
                    let Some(done) = building.take() else {
                        return Err(SimError::at(
                            SUBCKT_INVALID,
                            number,
                            ".ends without .subckt".to_string(),
                        ));
                    };
                    if let Some(named) = tokens.get(1) {
                        if named.to_lowercase() != done.name {
                            return Err(SimError::at(
                                SUBCKT_INVALID,
                                number,
                                format!(".ends {named} closes {}", done.name),
                            ));
                        }
                    }
                    subckts.insert(
                        done.name.clone(),
                        Subckt {
                            ports: done.ports,
                            models: done.models,
                            elements: done.elements.iter().map(|(e, _)| e.clone()).collect(),
                        },
                    );
                    sub_lines.insert(done.name, done.elements);
                }
                ".include" | ".inc" | ".lib" => {
                    return Err(SimError::at(
                        INCLUDE_REFUSED,
                        number,
                        "an .include or a .lib is read only from a file, and only a file of an allowed folder (use the file reader or the command)".to_string(),
                    ));
                }
                ".global" => {
                    if tokens.len() < 2 {
                        return Err(SimError::at(
                            NETLIST_SYNTAX,
                            number,
                            ".global needs at least one node".to_string(),
                        ));
                    }
                    for token in &tokens[1..] {
                        globals.insert(node(token, number)?);
                    }
                }
                ".temp" => {
                    let bad = |why: &str| {
                        SimError::at(DIRECTIVE_INVALID, number, format!(".temp: {why}"))
                    };
                    if tokens.len() != 2 {
                        return Err(bad(
                            "takes one temperature; several are swept with .dc temp or .step temp",
                        ));
                    }
                    if temperature.is_some() {
                        return Err(bad("is written twice"));
                    }
                    let env = Env {
                        params: &params,
                        max_depth: settings.max_expr_depth,
                    };
                    let t = value(&tokens[1], number, &env)?;
                    if !t.is_finite() || t <= -273.15 {
                        return Err(bad("the temperature must be above absolute zero"));
                    }
                    temperature = Some(t);
                }
                word @ (".op" | ".dc" | ".tran" | ".ac") => {
                    let env = Env {
                        params: &params,
                        max_depth: settings.max_expr_depth,
                    };
                    analyses.push((number, parse_directive(word, &tokens, number, &env)?));
                }
                other => ignored.push(Ignored {
                    line: number,
                    text: other.to_string(),
                }),
            }
            continue;
        }

        let env = Env {
            params: &params,
            max_depth: settings.max_expr_depth,
        };
        let (tokens, tolerance) = if matches!(first.chars().next(), Some('r' | 'c' | 'l')) {
            split_tolerance(tokens, number)?
        } else {
            (tokens, None)
        };
        let (tokens, given) = if first.starts_with('x') {
            split_instance(tokens, number)?
        } else {
            (tokens, Vec::new())
        };
        let element = parse_element(&tokens, number, &env)?;
        element_count += 1;
        if element_count > settings.max_elements {
            return Err(SimError::at(
                LIMIT_EXCEEDED,
                number,
                format!(
                    "more than max_elements ({}) elements",
                    settings.max_elements
                ),
            ));
        }
        let key = element.name.to_lowercase();
        let own_key = key.clone();
        let names = match building.as_mut() {
            Some(b) => &mut b.names,
            None => &mut top_names,
        };
        if !names.insert(key) {
            return Err(SimError::at(
                DUPLICATE_NAME,
                number,
                format!("the element {} is defined twice", element.name),
            ));
        }
        if !given.is_empty() {
            pending.push(Pending {
                scope: building.as_ref().map(|b| b.name.clone()),
                index: match building.as_ref() {
                    Some(b) => b.elements.len(),
                    None => top.len(),
                },
                given,
                line: number,
            });
        }
        let list = match building.as_mut() {
            Some(b) => &mut b.elements,
            None => &mut top,
        };
        list.push((element, number));
        if let Some(tolerance) = tolerance {
            if building.is_some() {
                return Err(SimError::at(
                    UNSUPPORTED,
                    number,
                    "a tolerance inside a subcircuit is not supported (put tol= on an element of the top level)".to_string(),
                ));
            }
            tolerances.insert(own_key, tolerance);
        }
    }

    if let Some(open) = building {
        return Err(SimError::at(
            SUBCKT_INVALID,
            open.line,
            format!("the subcircuit {} is not closed with .ends", open.name),
        ));
    }
    {
        let mut expander = Expander::new(
            &templates,
            &params,
            settings,
            &mut subckts,
            &mut sub_lines,
            &mut ignored,
            &mut globals,
        );
        // the default values first, so that they keep the name of the definition
        for name in templates.keys() {
            expander.specialise(name, &BTreeMap::new(), 0, 0)?;
        }
        for wanted in &pending {
            let found = match &wanted.scope {
                Some(scope) => expander
                    .sub_lines
                    .get(scope)
                    .and_then(|l| l.get(wanted.index)),
                None => top.get(wanted.index),
            };
            let Some((element, _)) = found else {
                continue;
            };
            let Kind::Instance { subckt } = &element.kind else {
                continue;
            };
            if !templates.contains_key(subckt) {
                return Err(SimError::at(
                    SUBCKT_INVALID,
                    wanted.line,
                    format!("{}: {subckt} takes no parameters", element.name),
                ));
            }
            let subckt = subckt.clone();
            let values = expander.values(&wanted.given, &params, wanted.line)?;
            let variant = expander.specialise(&subckt, &values, wanted.line, 0)?;
            let kind = Kind::Instance { subckt: variant };
            match &wanted.scope {
                Some(scope) => {
                    if let Some(sub) = expander.subckts.get_mut(scope) {
                        sub.elements[wanted.index].kind = kind.clone();
                    }
                    if let Some(lines) = expander.sub_lines.get_mut(scope) {
                        lines[wanted.index].0.kind = kind;
                    }
                }
                None => top[wanted.index].0.kind = kind,
            }
        }
    }
    for (number, directive) in &analyses {
        let sources: Vec<&String> = match directive {
            Directive::Dc { source, .. } => vec![source],
            Directive::NestedDc { inner, outer } => vec![&inner.source, &outer.source],
            _ => Vec::new(),
        };
        for source in sources {
            let found = source == TEMP
                || top.iter().any(|(e, _)| {
                    e.name.eq_ignore_ascii_case(source)
                        && matches!(e.kind, Kind::Voltage(_) | Kind::Current(_))
                });
            if !found {
                return Err(SimError::at(
                    UNDEFINED,
                    *number,
                    format!(".dc: {source} is not an independent source of the netlist"),
                ));
            }
        }
    }
    check_scope(&top, &models, None, &subckts)?;
    for (name, placed) in &sub_lines {
        let local = subckts.get(name).map(|sub| &sub.models);
        check_scope(placed, &models, local, &subckts)?;
    }
    Ok(Netlist {
        title,
        params,
        models,
        subckts,
        elements: top.into_iter().map(|(e, _)| e).collect(),
        analyses: analyses.into_iter().map(|(_, d)| d).collect(),
        ignored,
        tolerances,
        steps,
        measures,
        globals: globals
            .into_iter()
            .filter(|g| !settings.is_netlist_ground(g))
            .collect(),
        temperature,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Netlist, SimError> {
        parse(text, &SimSettings::default())
    }

    #[test]
    fn a_small_netlist_is_read_with_units_comments_and_continuations() {
        let nl = read(
            "divider\n* a comment\nV1 in 0 DC 10 ; inline\nR1 in Out 1k\n+ \nR2 out 0\n+ 3k\n.op\n.end\nR9 x 0 1\n",
        )
        .unwrap();
        assert_eq!(nl.title, "divider");
        assert_eq!(nl.elements.len(), 3);
        assert_eq!(
            nl.elements[1].nodes,
            vec!["in".to_string(), "out".to_string()]
        );
        assert_eq!(nl.elements[1].kind, Kind::Resistor(1000.0));
        assert_eq!(nl.elements[2].kind, Kind::Resistor(3000.0));
        assert!(nl.ignored.is_empty());
        assert_eq!(nl.analyses, vec![Directive::Op]);
        match &nl.elements[0].kind {
            Kind::Voltage(s) => assert_eq!(s.dc, Some(10.0)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_analysis_directives_are_read_and_checked() {
        let nl = read(
            "t\nV1 a 0 1\nR1 a 0 1k\n.op\n.dc v1 0 5 0.5\n.tran 1u 1m uic\n.ac DEC 10 1 1meg\n.print dc v(a)\n",
        )
        .unwrap();
        assert_eq!(nl.analyses.len(), 4);
        assert_eq!(
            nl.analyses[1],
            Directive::Dc {
                source: "v1".to_string(),
                start: 0.0,
                stop: 5.0,
                step: 0.5
            }
        );
        assert_eq!(
            nl.analyses[2],
            Directive::Tran {
                tstep: 1e-6,
                tstop: 1e-3,
                uic: true
            }
        );
        assert_eq!(
            nl.analyses[3],
            Directive::Ac {
                kind: SweepKind::Decade,
                points: 10,
                start_hz: 1.0,
                stop_hz: 1e6
            }
        );
        assert_eq!(nl.ignored.len(), 1);
        let head = "t\nV1 a 0 1\nR1 a 0 1k\n";
        for (text, code, line) in [
            (".op 1", DIRECTIVE_INVALID, 4),
            (".dc v1 0 5", DIRECTIVE_INVALID, 4),
            (".dc v1 0 5 0", DIRECTIVE_INVALID, 4),
            (".dc v1 0 5 -1", DIRECTIVE_INVALID, 4),
            (".dc r1 0 5 1", UNDEFINED, 4),
            (".dc v9 0 5 1", UNDEFINED, 4),
            (".tran 1u", DIRECTIVE_INVALID, 4),
            (".tran 1u 1m 0 1u", DIRECTIVE_INVALID, 4),
            (".tran 0 1m", DIRECTIVE_INVALID, 4),
            (".ac log 10 1 1k", DIRECTIVE_INVALID, 4),
            (".ac dec 0 1 1k", DIRECTIVE_INVALID, 4),
            (".ac dec 10 1k 1", DIRECTIVE_INVALID, 4),
            (".ac dec 10 1 x", VALUE_INVALID, 4),
        ] {
            fails(&format!("{head}{text}\n"), code, line);
        }
    }

    #[test]
    fn an_include_is_refused_when_there_is_no_file() {
        fails("t\nR1 a 0 1\n.include models.lib\n", INCLUDE_REFUSED, 3);
        fails("t\nR1 a 0 1\n.INC models.lib\n", INCLUDE_REFUSED, 3);
    }

    #[test]
    fn a_switch_an_led_and_a_zener_are_read() {
        let nl = read(
            "t\n.model sm SW(VT=2 VH=0.5 RON=10 ROFF=1meg)\n.model led1 LED\n.model z5 ZENER(BV=5.1)\nS1 a b c 0 sm\nD1 a 0 led1\nD2 0 a z5\nR1 c 0 1k\nR2 b 0 1k\n",
        )
        .unwrap();
        match &nl.models["sm"] {
            Model::Switch(m) => assert_eq!((m.vt, m.vh, m.ron, m.roff), (2.0, 0.5, 10.0, 1e6)),
            other => panic!("{other:?}"),
        }
        let s = SimSettings::default();
        match &nl.models["led1"] {
            Model::Diode(m) => assert_eq!((m.is, m.n), (s.led_is, s.led_n)),
            other => panic!("{other:?}"),
        }
        match &nl.models["z5"] {
            Model::Diode(m) => assert_eq!(m.bv, Some(5.1)),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            nl.elements[0].kind,
            Kind::Switch {
                model: "sm".to_string()
            }
        );
        let defaults = read("t\n.model sm SW\nS1 a b c 0 sm\n").unwrap();
        match &defaults.models["sm"] {
            Model::Switch(m) => assert_eq!((m.ron, m.roff, m.vt, m.vh), (1.0, 1e9, 0.0, 0.1)),
            other => panic!("{other:?}"),
        }
        fails("t\n.model z5 ZENER\n", VALUE_INVALID, 2);
        fails("t\n.model sm SW(RON=10 ROFF=5)\n", VALUE_INVALID, 2);
        fails("t\n.model sm SW(VH=0)\n", VALUE_INVALID, 2);
        fails("t\nS1 a b c sm\n", NETLIST_SYNTAX, 2);
        fails("t\n.model dm D\nS1 a b c 0 dm\n", MODEL_MISMATCH, 3);
        fails("t\nS1 a b c 0 nope\n", UNDEFINED, 2);
    }

    #[test]
    fn parameters_and_expressions_are_resolved() {
        let nl = read("t\n.param rr=2k cc={1/(2*pi*rr*1k)}\nR1 a 0 {rr*2}\nC1 a 0 {cc} ic={0.5}\n")
            .unwrap();
        assert_eq!(nl.params["rr"], 2000.0);
        assert_eq!(nl.elements[0].kind, Kind::Resistor(4000.0));
        match &nl.elements[1].kind {
            Kind::Capacitor { value, ic } => {
                assert!(
                    (value - 1.0 / (2.0 * std::f64::consts::PI * 2000.0 * 1000.0)).abs() < 1e-20
                );
                assert_eq!(*ic, Some(0.5));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn sources_take_dc_ac_and_waveforms() {
        let nl = read(
            "t\nV1 a 0 5\nV2 b 0 DC 1 AC 2 30\nV3 c 0 SIN(0 1 1k)\nV4 d 0 PULSE(0 5 1u 1n 1n 5u 10u)\nV5 e 0 PWL(0 0 1m 1)\nI1 f 0 AC 1\n",
        )
        .unwrap();
        let source = |i: usize| match &nl.elements[i].kind {
            Kind::Voltage(s) | Kind::Current(s) => s.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(source(0).dc, Some(5.0));
        assert_eq!(source(1).ac, Some((2.0, 30.0)));
        assert!(matches!(source(2).wave, Wave::Sin { freq, .. } if freq == 1000.0));
        assert!(matches!(source(3).wave, Wave::Pulse { per, .. } if (per - 1e-5).abs() < 1e-18));
        assert_eq!(source(4).wave, Wave::Pwl(vec![(0.0, 0.0), (1e-3, 1.0)]));
        assert_eq!(source(5).ac, Some((1.0, 0.0)));
    }

    #[test]
    fn models_subcircuits_and_dependent_sources_are_read() {
        let nl = read(
            "t\n.model dm D(IS=2e-14 N=1.5 RS=1 FOO=3)\n.subckt half a b\nR1 a m 1k\nR2 m b 1k\n.ends half\nX1 in out half\nD1 in out DM\nE1 o 0 in 0 2\nG1 o 0 in 0 1m\nV1 in 0 1\nF1 o 0 V1 3\nH1 p 0 v1 100\nL1 a 0 1m\nL2 b 0 4m\nK1 L1 l2 0.99\n",
        )
        .unwrap();
        match &nl.models["dm"] {
            Model::Diode(m) => {
                assert_eq!((m.is, m.n, m.rs), (2e-14, 1.5, 1.0));
                assert_eq!(m.bv, None);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            nl.subckts["half"].ports,
            vec!["a".to_string(), "b".to_string()]
        );
        assert_eq!(nl.subckts["half"].elements.len(), 2);
        assert_eq!(nl.elements.len(), 10);
        assert!(nl.ignored.iter().any(|i| i.text.contains("foo")));
        assert!(!nl.ignored.iter().any(|i| i.text.contains("rs")));
    }

    fn fails(text: &str, code: &str, line: usize) {
        let e = read(text).unwrap_err();
        assert_eq!(e.code, code, "{text}: {e}");
        assert_eq!(e.line, Some(line), "{text}: {e}");
    }

    #[test]
    fn errors_have_a_code_and_the_line() {
        fails("t\nR1 a 0\n", NETLIST_SYNTAX, 2);
        fails("t\n\nR1 a 0 x\n", VALUE_INVALID, 3);
        fails("t\nR1 a 0 0\n", VALUE_INVALID, 2);
        fails("t\nZ1 a b c\n", UNSUPPORTED, 2);
        fails("t\nQ1 a b c npn\n", UNDEFINED, 2);
        fails("t\nQ1 a b c d npn\n", UNSUPPORTED, 2);
        fails("t\nQ1 a b npn\n", NETLIST_SYNTAX, 2);
        fails("t\nM1 a b c npn\n", NETLIST_SYNTAX, 2);
        fails("t\nU1 a b out\n", NETLIST_SYNTAX, 2);
        fails("t\n.model m1 D\nQ1 a b c m1\n", MODEL_MISMATCH, 3);
        fails("t\n.model m1 NPN\nD1 a b m1\n", MODEL_MISMATCH, 3);
        fails("t\n.model m1 NMOS\nU1 a b c m1\n", MODEL_MISMATCH, 3);
        fails("t\nR1 a 0 1\nr1 b 0 1\n", DUPLICATE_NAME, 3);
        fails("t\nD1 a 0 nomodel\n", UNDEFINED, 2);
        fails("t\nR1 a 0 {zz}\n", UNDEFINED, 2);
        fails("t\nR1 a 0 {1+}\n", VALUE_INVALID, 2);
        fails("t\nR1 a 0 {1\n", NETLIST_SYNTAX, 2);
        fails("t\n.subckt s a\nR1 a 0 1\n", SUBCKT_INVALID, 2);
        fails("t\n.ends\n", SUBCKT_INVALID, 2);
        fails("t\nX1 a b nothing\n", UNDEFINED, 2);
        fails(
            "t\n.subckt s a b\nR1 a b 1\n.ends\nX1 a s\n",
            SUBCKT_INVALID,
            5,
        );
        fails("t\nL1 a 0 1\nK1 L1 L2 0.5\n", UNDEFINED, 3);
        fails("t\nL1 a 0 1\nL2 b 0 1\nK1 L1 L2 1\n", VALUE_INVALID, 4);
        fails("t\nF1 a 0 V9 2\n", UNDEFINED, 2);
        fails("t\nV1 a 0 SIN(0 1)\n", NETLIST_SYNTAX, 2);
        fails("t\nV1 a 0 PWL(0 0 1)\n", NETLIST_SYNTAX, 2);
        fails("t\n.model m TRIAC\n", UNSUPPORTED, 2);
        fails("t\n.model m NPN(BF=0)\n", VALUE_INVALID, 2);
        fails("t\n.model m D(CJO=-1p)\n", VALUE_INVALID, 2);
        fails("t\n.model m D(FC=1)\n", VALUE_INVALID, 2);
        fails("t\n.model m NMOS(KP=0)\n", VALUE_INVALID, 2);
        fails("t\n.model m OPAMP(VPOS=5)\n", VALUE_INVALID, 2);
        fails("t\n.model m COMP(VHIGH=0 VLOW=1)\n", VALUE_INVALID, 2);
        fails("t\n.model m NPN(IS)\n", NETLIST_SYNTAX, 2);
        fails("t\n.model m D\n.model M D\n", DUPLICATE_NAME, 3);
        fails("t\nM1 a b c d nm W=0\n.model nm NMOS\n", VALUE_INVALID, 2);
        fails("t\n+ R1 a 0 1\n", NETLIST_SYNTAX, 2);
        fails("t\n.param a=1 a=2\n", DUPLICATE_NAME, 2);
        fails("t\nC1 a 0 1u foo\n", NETLIST_SYNTAX, 2);
    }

    #[test]
    fn transistors_amplifiers_and_their_models_are_read() {
        let nl = read(
            "t\n.model q1m NPN(IS=2e-15 BF=150 VAF=80 RB=10 CJE=1p TF=0.4n)\n.model q2m PNP\n.model nm NMOS(VTO=0.7 KP=1e-4 LAMBDA=0.05 CGS=2f)\n.model pm PMOS(VTO=-0.7)\n.model oa OPAMP(GAIN=2e5 GBW=2meg VPOS=12 VNEG=-12)\n.model cm COMP(VHIGH=3.3)\nQ1 c b e q1m\nQ2 c2 b e q2m\nM1 d g s s nm W=10u L=1u\nM2 d2 g s s pm\nU1 p n o oa\nU2 p n o2 cm\n",
        )
        .unwrap();
        match &nl.models["q1m"] {
            Model::Bjt(m) => {
                assert!(!m.pnp);
                assert_eq!((m.is, m.bf, m.br), (2e-15, 150.0, 1.0));
                assert_eq!(m.vaf, Some(80.0));
                assert_eq!((m.rb, m.cje), (10.0, 1e-12));
                assert!((m.tf - 0.4e-9).abs() < 1e-21);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(nl.models["q2m"].type_name(), "PNP");
        match &nl.models["nm"] {
            Model::Mos(m) => assert_eq!((m.vto, m.kp, m.lambda, m.cgs), (0.7, 1e-4, 0.05, 2e-15)),
            other => panic!("{other:?}"),
        }
        match &nl.models["oa"] {
            Model::Opamp(m) => {
                assert_eq!((m.gain, m.gbw), (2e5, 2e6));
                assert_eq!((m.vpos, m.vneg), (Some(12.0), Some(-12.0)));
            }
            other => panic!("{other:?}"),
        }
        match &nl.models["cm"] {
            Model::Comparator(m) => assert_eq!((m.vhigh, m.vlow), (3.3, 0.0)),
            other => panic!("{other:?}"),
        }
        assert_eq!(nl.elements.len(), 6);
        assert!(matches!(
            &nl.elements[2].kind,
            Kind::Mosfet { model, w: Some(w), l: Some(l) }
                if model == "nm" && (*w - 1e-5).abs() < 1e-18 && (*l - 1e-6).abs() < 1e-18
        ));
        assert!(matches!(
            &nl.elements[3].kind,
            Kind::Mosfet {
                w: None,
                l: None,
                ..
            }
        ));
        assert_eq!(nl.elements[2].nodes.len(), 4);
        assert_eq!(nl.elements[0].nodes, vec!["c", "b", "e"]);
    }

    #[test]
    fn a_model_inside_a_subcircuit_belongs_to_it_and_hides_the_global_one() {
        let nl = read(
            "t\n.model dm D(IS=1e-14)\n.subckt s a b\n.model dm D(IS=5e-15)\nD1 a b dm\n.ends\nD2 x y dm\nX1 x y s\n",
        )
        .unwrap();
        match (&nl.models["dm"], &nl.subckts["s"].models["dm"]) {
            (Model::Diode(g), Model::Diode(l)) => assert_eq!((g.is, l.is), (1e-14, 5e-15)),
            other => panic!("{other:?}"),
        }
        // the local model is not visible outside
        let e =
            read("t\n.subckt s a b\n.model only D\nD1 a b only\n.ends\nD2 x y only\n").unwrap_err();
        assert_eq!(e.code, UNDEFINED);
        assert_eq!(e.line, Some(6));
        // a model defined twice inside the same subcircuit
        let e = read("t\n.subckt s a b\n.model m D\n.model m D\nR1 a b 1\n.ends\n").unwrap_err();
        assert_eq!(e.code, DUPLICATE_NAME);
    }

    fn voltage(netlist: &Netlist, label: &str) -> f64 {
        let s = SimSettings::default();
        let circuit = crate::circuit::Circuit::compile(netlist, &s).unwrap();
        crate::dc::operating_point(&circuit, &s)
            .unwrap()
            .get(label)
            .unwrap()
    }

    #[test]
    fn a_subcircuit_takes_parameters() {
        let text = "t\n.param big=3k\n.subckt div in out params: top=1k low={big}\nR1 in out {top}\nR2 out 0 {low}\n.ends div\nV1 a 0 4\nX1 a b div\nX2 a c div low=1k\nX3 a d div params: low=1k\n";
        let nl = read(text).unwrap();
        assert!((voltage(&nl, "v(b)") - 3.0).abs() < 1e-9);
        assert!((voltage(&nl, "v(c)") - 2.0).abs() < 1e-9);
        // two instances with the same values share one subcircuit
        assert_eq!(nl.subckts.len(), 2);
        let again = read(&crate::write::to_spice(&nl)).unwrap();
        assert!((voltage(&again, "v(d)") - 2.0).abs() < 1e-9);
    }

    #[test]
    fn parameters_go_down_through_subcircuits_and_param_lines() {
        let text = "t\n.subckt one a b r=1\nR1 a b {r}\n.ends\n.subckt pair a b r=1k\n.param twice={3*r}\nX1 a m one r={r}\nX2 m b one r={twice}\n.ends\nV1 in 0 4\nX1 in 0 pair r=2k\nRs in out 8k\nX2 out 0 pair r=2k\n";
        let nl = read(text).unwrap();
        // the pair is r + 3r = 8k
        assert!((voltage(&nl, "v(out)") - 2.0).abs() < 1e-9);
    }

    #[test]
    fn a_parameter_that_is_not_there_is_refused() {
        fails(
            "t\n.subckt s a r=1\nR1 a 0 {r}\n.ends\nX1 n s q=2\n",
            SUBCKT_INVALID,
            5,
        );
        fails(
            "t\n.subckt s a\nR1 a 0 1\n.ends\nX1 n s r=2\n",
            SUBCKT_INVALID,
            5,
        );
        fails(
            "t\n.subckt s a r=1\nR1 a 0 {r} tol=5%\n.ends\nX1 n s\n",
            UNSUPPORTED,
            3,
        );
    }

    #[test]
    fn a_global_node_is_the_same_inside_a_subcircuit() {
        let text = "t\n.global VCC\nV1 vcc 0 5\n.subckt load a\nR1 vcc a 1k\n.ends\nR2 x 0 1k\nX1 x load\n";
        let nl = read(text).unwrap();
        assert_eq!(nl.globals, vec!["vcc".to_string()]);
        assert!((voltage(&nl, "v(x)") - 2.5).abs() < 1e-9);
        let again = read(&crate::write::to_spice(&nl)).unwrap();
        assert!((voltage(&again, "v(x)") - 2.5).abs() < 1e-9);
        fails("t\n.global\n", NETLIST_SYNTAX, 2);
    }

    #[test]
    fn the_temperature_and_the_nested_sweeps_are_read() {
        let text = "t\n.temp 85\nV1 a 0 1\nI1 0 a 1m\nR1 a 0 1k\n.dc V1 0 1 1 I1 0 2m 1m\n.dc temp -40 85 25\n";
        let nl = read(text).unwrap();
        assert_eq!(nl.temperature, Some(85.0));
        assert!(matches!(nl.analyses[0], Directive::NestedDc { .. }));
        assert!(matches!(&nl.analyses[1], Directive::Dc { source, .. } if source == "temp"));
        assert_eq!(read(&crate::write::to_spice(&nl)).unwrap(), nl);
        fails("t\n.temp 1 2\n", DIRECTIVE_INVALID, 2);
        fails("t\n.temp 1\n.temp 2\n", DIRECTIVE_INVALID, 3);
        fails("t\n.temp -300\n", DIRECTIVE_INVALID, 2);
        fails(
            "t\nV1 a 0 1\nR1 a 0 1\n.dc V1 0 1 1 R1 0 1 1\n",
            UNDEFINED,
            4,
        );
    }

    #[test]
    fn limits_of_the_settings_are_enforced() {
        let s =
            SimSettings::parse("max_elements = 2\nmax_lines = 4\nmax_file_bytes = 40\n").unwrap();
        assert_eq!(
            parse("t\nR1 a 0 1\nR2 a 0 1\nR3 a 0 1\n", &s)
                .unwrap_err()
                .code,
            LIMIT_EXCEEDED
        );
        let long = "t\n* x\n* x\n* x\n* x\nR1 a 0 1\n";
        assert_eq!(parse(long, &s).unwrap_err().code, LIMIT_EXCEEDED);
        let big = format!("t\n* {}\n", "x".repeat(100));
        assert_eq!(parse(&big, &s).unwrap_err().code, LIMIT_EXCEEDED);
    }

    #[test]
    fn garbage_is_an_error_and_never_a_panic() {
        let good = "t\nV1 a 0 SIN(0 1 1k)\n.model m D(IS=1e-14)\nD1 a b m\nR1 b 0 {2*3}\n.subckt s p q\nR1 p q 1\n.ends\n";
        let chars: Vec<char> = good.chars().collect();
        for cut in 0..chars.len() {
            let piece: String = chars[..cut].iter().collect();
            let _ = read(&piece);
        }
        for junk in [
            "{{{{", "}}}}", "((((", "=====", "\u{0}", ".param", ".subckt", "X", "+",
        ] {
            let _ = read(&format!("t\n{junk}\n"));
        }
    }
}
