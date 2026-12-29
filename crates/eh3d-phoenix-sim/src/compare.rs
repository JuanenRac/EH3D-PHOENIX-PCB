// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-sim/src/compare.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The comparison of the solver of our own with the external engine of [`crate::ngspice`]: both
//! run the same analysis and every node voltage and branch current is compared, point by point,
//! within the tolerances of the settings. The report always says whether the comparison ran.

use std::path::Path;

use eh3d_phoenix_rf::Complex;
use eh3d_phoenix_rules::Lang;

use crate::ac::ac_analysis;
use crate::circuit::Circuit;
use crate::codes::{column, SimError, COMPARE_DIFFERENCE, ENGINE_FAILED};
use crate::dc::{dc_sweep, operating_point};
use crate::netlist::Netlist;
use crate::ngspice::{deck, engine_version, find_engine, run_engine, Analysis, Plot};
use crate::settings::SimSettings;
use crate::sweep::sweep;
use crate::tran::transient;

/// The schema of the JSON of a comparison.
pub const SCHEMA: &str = "phoenix-sim-compare/1";

/// Why a comparison did not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRun {
    /// The settings do not allow to start another program (`ngspice_allowed`).
    NotAllowed,
    /// The engine is not installed.
    NotInstalled,
    /// These elements have no equivalent in the engine.
    NoEquivalent(Vec<String>),
}

/// One unknown of the circuit in both results.
#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    /// The unknown, `v(node)` or `i(element)`.
    pub label: String,
    /// The number of points compared.
    pub points: usize,
    /// The largest difference.
    pub difference: f64,
    /// The difference that was allowed where the largest one (as a fraction of it) was found.
    pub allowed: f64,
    /// The time, frequency or swept value there; zero for an operating point.
    pub at: f64,
    /// True when every point is within its tolerance.
    pub agrees: bool,
}

/// What a comparison gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    /// The version of the engine, when it ran.
    pub engine: Option<String>,
    /// Why it did not run, when it did not.
    pub not_run: Option<NotRun>,
    /// The unknowns, when it ran.
    pub signals: Vec<Signal>,
}

/// The values of our solver: the axis and one series per unknown.
struct Ours {
    axis: Vec<f64>,
    series: Vec<(String, Vec<Complex>)>,
}

/// How the points of the two results are matched and tolerated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Matching {
    /// One point each.
    Single,
    /// The same values of the axis (a DC sweep or the frequencies of an AC sweep).
    Grid,
    /// The times differ: the engine is read by a straight line between its points.
    Interpolated,
    /// The same points in the same order (a nested sweep, whose axis repeats).
    Index,
}

fn solve(netlist: &Netlist, settings: &SimSettings, analysis: &Analysis) -> Result<Ours, SimError> {
    let circuit = Circuit::compile(netlist, settings)?;
    let real = |v: f64| Complex::new(v, 0.0);
    let by_unknown = |labels: Vec<String>, rows: &[Vec<Complex>]| {
        labels
            .into_iter()
            .enumerate()
            .map(|(i, label)| (label, rows.iter().map(|row| row[i]).collect()))
            .collect()
    };
    let complex_rows = |rows: &[Vec<f64>]| -> Vec<Vec<Complex>> {
        rows.iter()
            .map(|row| row.iter().map(|v| real(*v)).collect())
            .collect()
    };
    Ok(match analysis {
        Analysis::Op => {
            let r = operating_point(&circuit, settings)?;
            let rows = complex_rows(std::slice::from_ref(&r.values));
            Ours {
                axis: vec![0.0],
                series: by_unknown(r.labels, &rows),
            }
        }
        Analysis::Dc(request) => {
            let r = dc_sweep(&circuit, settings, request)?;
            let rows = complex_rows(&r.values);
            Ours {
                axis: r.sweep,
                series: by_unknown(r.labels, &rows),
            }
        }
        Analysis::Sweep { inner, outer } => {
            let r = sweep(netlist, settings, inner, outer.as_ref())?;
            let rows = complex_rows(&r.values);
            let passes = r.outer.len().max(1);
            Ours {
                axis: r.inner.repeat(passes),
                series: by_unknown(r.labels, &rows),
            }
        }
        Analysis::Ac(request) => {
            let r = ac_analysis(&circuit, settings, request)?;
            Ours {
                axis: r.freqs,
                series: by_unknown(r.labels, &r.values),
            }
        }
        Analysis::Tran(request) => {
            let r = transient(&circuit, settings, request)?;
            let rows = complex_rows(&r.values);
            Ours {
                axis: r.times,
                series: by_unknown(r.labels, &rows),
            }
        }
    })
}

fn magnitude(v: Complex) -> f64 {
    v.re.hypot(v.im)
}

/// The value of the engine at a point of our axis, or `None` when it has no point there.
fn engine_at(axis: &[f64], values: &[Complex], x: f64, matching: Matching) -> Option<Complex> {
    let close = |a: f64| (a - x).abs() <= 1e-6 * a.abs().max(x.abs()) + 1e-15;
    match matching {
        Matching::Single => values.first().copied(),
        // matched by position, not by the value of the axis
        Matching::Index => None,
        Matching::Grid => axis.iter().position(|a| close(*a)).map(|i| values[i]),
        Matching::Interpolated => {
            let after = axis.partition_point(|a| *a < x);
            if after == 0 {
                return axis.first().filter(|a| close(**a)).map(|_| values[0]);
            }
            if after == axis.len() {
                return axis
                    .last()
                    .filter(|a| close(**a))
                    .and(values.last().copied());
            }
            let (a, b) = (axis[after - 1], axis[after]);
            let part = if b > a { (x - a) / (b - a) } else { 1.0 };
            let (from, to) = (values[after - 1], values[after]);
            Some(Complex::new(
                from.re + part * (to.re - from.re),
                from.im + part * (to.im - from.im),
            ))
        }
    }
}

fn compare_signals(
    ours: &Ours,
    plot: &Plot,
    signals: &[(String, String)],
    matching: Matching,
    settings: &SimSettings,
) -> Result<Vec<Signal>, SimError> {
    let failed = |why: String| SimError::new(ENGINE_FAILED, why);
    let axis: Vec<f64> = plot.points.iter().map(|row| row[0].re).collect();
    let relative = match matching {
        Matching::Interpolated => settings.compare_tran_reltol,
        _ => settings.compare_reltol,
    };
    let mut out = Vec::new();
    for (label, engine_name) in signals {
        let Some(index) = plot.names.iter().position(|n| n == engine_name) else {
            return Err(failed(format!("it gave no value for {label}")));
        };
        let Some((_, series)) = ours.series.iter().find(|(l, _)| l == label) else {
            continue;
        };
        let values: Vec<Complex> = plot.points.iter().map(|row| row[index]).collect();
        let floor = if label.starts_with('i') {
            settings.compare_itol
        } else {
            settings.compare_vtol
        };
        // a waveform is judged against its own size: an edge moved by a part of a step would
        // otherwise be a large relative difference where the value is small
        let scale = values.iter().map(|v| magnitude(*v)).fold(0.0, f64::max);
        let mut signal = Signal {
            label: label.clone(),
            points: 0,
            difference: 0.0,
            allowed: floor,
            at: 0.0,
            agrees: true,
        };
        let mut worst = -1.0;
        if matching == Matching::Index && values.len() != series.len() {
            return Err(failed(format!(
                "it gave {} points for {label} and not {}",
                values.len(),
                series.len()
            )));
        }
        for (k, (x, mine)) in ours.axis.iter().zip(series).enumerate() {
            let found = if matching == Matching::Index {
                values.get(k).copied()
            } else {
                engine_at(&axis, &values, *x, matching)
            };
            let Some(theirs) = found else {
                continue;
            };
            let size = match matching {
                Matching::Interpolated => scale,
                _ => magnitude(*mine).max(magnitude(theirs)),
            };
            let allowed = floor + relative * size;
            let difference = magnitude(Complex::new(mine.re - theirs.re, mine.im - theirs.im));
            signal.points += 1;
            let ratio = difference / allowed;
            // a value that is not a number never agrees
            if ratio.is_nan() || ratio > 1.0 {
                signal.agrees = false;
            }
            if ratio.is_nan() || ratio > worst {
                worst = ratio;
                signal.difference = difference;
                signal.allowed = allowed;
                signal.at = *x;
            }
        }
        if signal.points == 0 {
            return Err(failed(format!("it has no point in common for {label}")));
        }
        out.push(signal);
    }
    Ok(out)
}

/// Runs both solvers and compares them. `Ok` with [`Comparison::not_run`] when the comparison
/// could not be made for a reason that is not an error (not allowed, not installed, no
/// equivalent).
pub fn compare(
    netlist: &Netlist,
    settings: &SimSettings,
    analysis: &Analysis,
) -> Result<Comparison, SimError> {
    let skipped = |why: NotRun| {
        Ok(Comparison {
            engine: None,
            not_run: Some(why),
            signals: Vec::new(),
        })
    };
    if !settings.ngspice_allowed {
        return skipped(NotRun::NotAllowed);
    }
    let Some(program) = find_engine(settings)? else {
        return skipped(NotRun::NotInstalled);
    };
    compare_with(&program, netlist, settings, analysis)
}

/// The comparison with a program that was already found.
pub fn compare_with(
    program: &Path,
    netlist: &Netlist,
    settings: &SimSettings,
    analysis: &Analysis,
) -> Result<Comparison, SimError> {
    let deck = match deck(netlist, settings, analysis)? {
        Ok(deck) => deck,
        Err(names) => {
            return Ok(Comparison {
                engine: None,
                not_run: Some(NotRun::NoEquivalent(names)),
                signals: Vec::new(),
            })
        }
    };
    let mut tight = settings.clone();
    tight.reltol = settings.compare_solver_reltol;
    let ours = solve(netlist, &tight, analysis)?;
    let plot = run_engine(program, &deck, settings)?;
    let matching = match analysis {
        Analysis::Op => Matching::Single,
        Analysis::Dc(_) | Analysis::Ac(_) | Analysis::Sweep { outer: None, .. } => Matching::Grid,
        Analysis::Sweep { .. } => Matching::Index,
        Analysis::Tran(_) => Matching::Interpolated,
    };
    let signals = compare_signals(&ours, &plot, &deck.signals, matching, settings)?;
    Ok(Comparison {
        engine: Some(engine_version(program, settings)),
        not_run: None,
        signals,
    })
}

/// The words of the report: English, Spanish, German, French, Italian, Japanese, Chinese and
/// European Portuguese.
struct Words {
    ran: [&'static str; 8],
    not_run: [&'static str; 8],
    not_allowed: [&'static str; 8],
    not_installed: [&'static str; 8],
    no_equivalent: [&'static str; 8],
    points: [&'static str; 8],
    difference: [&'static str; 8],
    allowed: [&'static str; 8],
    agrees: [&'static str; 8],
    differs: [&'static str; 8],
}

const WORDS: Words = Words {
    ran: [
        "Compared with the external engine",
        "Comparado con el motor externo",
        "Mit der externen Engine verglichen",
        "Comparé avec le moteur externe",
        "Confrontato con il motore esterno",
        "外部エンジンと比較しました",
        "已与外部引擎比较",
        "Comparado com o motor externo",
    ],
    not_run: [
        "NOT compared with ngspice",
        "NO se ha comparado con ngspice",
        "NICHT mit ngspice verglichen",
        "NON comparé avec ngspice",
        "NON confrontato con ngspice",
        "ngspice とは比較していません",
        "未与 ngspice 比较",
        "NÃO foi comparado com o ngspice",
    ],
    not_allowed: [
        "the settings do not allow another program to be started (ngspice_allowed = false)",
        "la configuración no permite lanzar otro programa (ngspice_allowed = false)",
        "die Einstellungen erlauben keinen Programmstart (ngspice_allowed = false)",
        "les réglages ne permettent pas de lancer un autre programme (ngspice_allowed = false)",
        "le impostazioni non consentono di avviare un altro programma (ngspice_allowed = false)",
        "設定で他のプログラムの起動が許可されていません（ngspice_allowed = false）",
        "设置不允许启动其他程序（ngspice_allowed = false）",
        "as definições não permitem lançar outro programa (ngspice_allowed = false)",
    ],
    not_installed: [
        "it is not installed (set ngspice_path or EH3D_NGSPICE, or add it to PATH)",
        "no está instalado (indique ngspice_path o EH3D_NGSPICE, o añádalo al PATH)",
        "es ist nicht installiert (ngspice_path oder EH3D_NGSPICE setzen oder in PATH aufnehmen)",
        "il n'est pas installé (définir ngspice_path ou EH3D_NGSPICE, ou l'ajouter au PATH)",
        "non è installato (impostare ngspice_path o EH3D_NGSPICE, o aggiungerlo al PATH)",
        "インストールされていません（ngspice_path か EH3D_NGSPICE を設定するか PATH に追加してください）",
        "未安装（请设置 ngspice_path 或 EH3D_NGSPICE，或将其加入 PATH）",
        "não está instalado (defina ngspice_path ou EH3D_NGSPICE, ou adicione-o ao PATH)",
    ],
    no_equivalent: [
        "these elements have no equivalent in it",
        "estos elementos no tienen equivalente en él",
        "diese Elemente haben darin keine Entsprechung",
        "ces éléments n'y ont pas d'équivalent",
        "questi elementi non hanno un equivalente in esso",
        "次の素子には対応するものがありません",
        "以下元件在其中没有对应项",
        "estes elementos não têm equivalente nele",
    ],
    points: [
        "points",
        "puntos",
        "Punkte",
        "points",
        "punti",
        "点",
        "个点",
        "pontos",
    ],
    difference: [
        "largest difference",
        "mayor diferencia",
        "größte Abweichung",
        "plus grand écart",
        "differenza massima",
        "最大差",
        "最大差值",
        "maior diferença",
    ],
    allowed: [
        "allowed",
        "admitida",
        "zulässig",
        "admis",
        "ammessa",
        "許容値",
        "允许值",
        "admitida",
    ],
    agrees: [
        "agrees", "coincide", "stimmt", "concorde", "coincide", "一致", "一致", "coincide",
    ],
    differs: [
        "differs", "difiere", "weicht ab", "diffère", "differisce", "不一致", "不一致", "difere",
    ],
};

impl Comparison {
    /// True when the comparison ran and every unknown agrees.
    pub fn agrees(&self) -> bool {
        self.not_run.is_none() && !self.signals.is_empty() && self.signals.iter().all(|s| s.agrees)
    }

    /// The error of a comparison that ran and found a difference.
    pub fn verify(&self) -> Result<(), SimError> {
        let names: Vec<&str> = self
            .signals
            .iter()
            .filter(|s| !s.agrees)
            .map(|s| s.label.as_str())
            .collect();
        if names.is_empty() {
            Ok(())
        } else {
            Err(SimError::new(COMPARE_DIFFERENCE, names.join(", ")))
        }
    }

    /// The report in a language.
    pub fn to_text(&self, lang: Lang) -> String {
        let c = column(lang);
        if let Some(why) = &self.not_run {
            let reason = match why {
                NotRun::NotAllowed => WORDS.not_allowed[c].to_string(),
                NotRun::NotInstalled => WORDS.not_installed[c].to_string(),
                NotRun::NoEquivalent(names) => {
                    format!("{}: {}", WORDS.no_equivalent[c], names.join(", "))
                }
            };
            return format!("{}: {reason}\n", WORDS.not_run[c]);
        }
        let engine = self.engine.as_deref().unwrap_or("ngspice");
        let mut out = format!("{}: {engine}\n", WORDS.ran[c]);
        for s in &self.signals {
            out.push_str(&format!(
                "{}: {} {}, {} {:.3e}, {} {:.3e}, {}\n",
                s.label,
                s.points,
                WORDS.points[c],
                WORDS.difference[c],
                s.difference,
                WORDS.allowed[c],
                s.allowed,
                if s.agrees {
                    WORDS.agrees[c]
                } else {
                    WORDS.differs[c]
                }
            ));
        }
        out
    }

    /// The report as CSV; a comparison that did not run has the header alone.
    pub fn to_csv(&self) -> String {
        let mut out = String::from("signal,points,difference,allowed,at,agrees\n");
        for s in &self.signals {
            out.push_str(&format!(
                "{},{},{:e},{:e},{:e},{}\n",
                s.label, s.points, s.difference, s.allowed, s.at, s.agrees
            ));
        }
        out
    }

    /// The report as JSON (`phoenix-sim-compare/1`); `ran` says whether the engine ran.
    pub fn to_json(&self) -> String {
        let reason = self.not_run.as_ref().map(|why| match why {
            NotRun::NotAllowed => "not-allowed",
            NotRun::NotInstalled => "not-installed",
            NotRun::NoEquivalent(_) => "no-equivalent",
        });
        let elements = match &self.not_run {
            Some(NotRun::NoEquivalent(names)) => names.clone(),
            _ => Vec::new(),
        };
        let signals: Vec<serde_json::Value> = self
            .signals
            .iter()
            .map(|s| {
                serde_json::json!({
                    "signal": s.label,
                    "points": s.points,
                    "difference": s.difference,
                    "allowed": s.allowed,
                    "at": s.at,
                    "agrees": s.agrees,
                })
            })
            .collect();
        let value = serde_json::json!({
            "schema": SCHEMA,
            "ran": self.not_run.is_none(),
            "engine": self.engine,
            "reason": reason,
            "elements": elements,
            "agrees": self.agrees(),
            "signals": signals,
        });
        format!("{value:#}\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    fn plot(names: &[&str], points: &[&[f64]]) -> Plot {
        Plot {
            names: names.iter().map(|s| (*s).to_string()).collect(),
            points: points
                .iter()
                .map(|row| row.iter().map(|v| Complex::new(*v, 0.0)).collect())
                .collect(),
        }
    }

    fn ours(axis: &[f64], values: &[f64]) -> Ours {
        Ours {
            axis: axis.to_vec(),
            series: vec![(
                "v(a)".to_string(),
                values.iter().map(|v| Complex::new(*v, 0.0)).collect(),
            )],
        }
    }

    fn names() -> Vec<(String, String)> {
        vec![("v(a)".to_string(), "v(n1)".to_string())]
    }

    #[test]
    fn times_that_differ_are_read_between_the_points() {
        let s = SimSettings::default();
        let engine = plot(&["time", "v(n1)"], &[&[0.0, 0.0], &[2.0, 4.0]]);
        let found = compare_signals(
            &ours(&[0.0, 1.0, 2.0], &[0.0, 2.0, 4.0]),
            &engine,
            &names(),
            Matching::Interpolated,
            &s,
        )
        .unwrap();
        assert!(found[0].agrees, "{found:?}");
        assert_eq!(found[0].points, 3);
    }

    #[test]
    fn a_nested_sweep_is_matched_point_by_point() {
        let s = SimSettings::default();
        // the axis starts again for each value of the outer sweep
        let engine = plot(
            &["v-sweep", "v(n1)"],
            &[&[0.0, 1.0], &[1.0, 2.0], &[0.0, 3.0], &[1.0, 4.0]],
        );
        let mine = ours(&[0.0, 1.0, 0.0, 1.0], &[1.0, 2.0, 3.0, 4.0]);
        let found = compare_signals(&mine, &engine, &names(), Matching::Index, &s).unwrap();
        assert!(found[0].agrees, "{found:?}");
        assert_eq!(found[0].points, 4);
        let short = ours(&[0.0, 1.0], &[1.0, 2.0]);
        let e = compare_signals(&short, &engine, &names(), Matching::Index, &s).unwrap_err();
        assert_eq!(e.code, ENGINE_FAILED);
    }

    #[test]
    fn a_difference_above_the_tolerance_is_found_where_it_is() {
        let s = SimSettings::default();
        let engine = plot(&["v-sweep", "v(n1)"], &[&[0.0, 1.0], &[1.0, 2.0]]);
        let found = compare_signals(
            &ours(&[0.0, 1.0], &[1.0, 2.5]),
            &engine,
            &names(),
            Matching::Grid,
            &s,
        )
        .unwrap();
        assert!(!found[0].agrees);
        assert_eq!((found[0].at, found[0].difference), (1.0, 0.5));
        let nan = compare_signals(
            &ours(&[0.0], &[f64::NAN]),
            &engine,
            &names(),
            Matching::Grid,
            &s,
        )
        .unwrap();
        assert!(!nan[0].agrees);
        let none = compare_signals(&ours(&[9.0], &[1.0]), &engine, &names(), Matching::Grid, &s);
        assert_eq!(none.unwrap_err().code, ENGINE_FAILED);
    }

    #[test]
    fn a_comparison_that_is_not_allowed_says_so_in_every_language() {
        let s = SimSettings::default();
        let netlist = parse("t\nV1 a 0 1\nR1 a 0 1k\n", &s).unwrap();
        let c = compare(&netlist, &s, &Analysis::Op).unwrap();
        assert_eq!(c.not_run, Some(NotRun::NotAllowed));
        assert!(!c.agrees());
        assert!(c.to_json().contains("\"ran\": false"), "{}", c.to_json());
        let english = c.to_text(Lang::En);
        assert!(
            english.starts_with("NOT compared with ngspice"),
            "{english}"
        );
        for lang in Lang::ALL {
            let text = c.to_text(lang);
            assert!(text.contains("ngspice_allowed"), "{text}");
            assert!(lang == Lang::En || text != english, "{text}");
        }
    }
}
