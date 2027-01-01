// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/odb_job.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The whole of an ODB++ job read from its archive (`.tgz`, `.tar.gz`, `.tar` or `.zip`): the
//! matrix, the information of the job and, for one step, its header, its profile, the features,
//! tools, components and attributes of its layers, its EDA data, its netlist and its zones (the
//! rigid and flexible parts of a rigid-flex board).
//!
//! The matrix is the one file that must be read: a job whose matrix is refused is refused. Every
//! other file is read on its own, and one that is refused is not lost silently: it is kept as a
//! finding with its path and its error, and the rest of the job is still read. A file that the
//! step does not have is simply absent. The files of the layers are looked for by the lower case
//! name of the layer in the matrix. A file that is compressed with the Unix `compress` tool
//! (`features.Z`) is unpacked in memory and read under its name without `.Z` (see `odb_lzw`);
//! one that cannot be unpacked is a finding with its path and its error.
//!
//! A file that says no units takes those of the step or of the job; when none of them says
//! units, inches are taken, as the format says, and the job says that it was so
//! (`units_assumed`).
//!
//! One step is read: the one asked for, or the first step of the matrix that has a folder in the
//! archive. The number of records of all the layers together is limited.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::codes::{GbrError, LIMIT_EXCEEDED, ODB_UNSUPPORTED};
use crate::odb::{OdbLayerKind, OdbMatrix};
use crate::odb_archive::{read_odb_package, ArchiveLimits, OdbPackage};
use crate::odb_components::{parse_components, OdbComponents};
use crate::odb_eda::{parse_eda, OdbEda};
use crate::odb_features::{
    parse_features, OdbFeatureLimits, OdbFeatures, OdbSymbolShape, OdbUnits,
};
use crate::odb_keys::{parse_keys, OdbKeys};
use crate::odb_netlist::{parse_netlist, OdbNetlist};
use crate::odb_text::OdbTextLimits;
use crate::odb_tools::{parse_tools, OdbToolLimits, OdbTools};
use crate::odb_zones::{parse_zones, OdbZone};

/// The limits of the reader of a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OdbJobLimits {
    /// The limits of the archive.
    pub archive: ArchiveLimits,
    /// The limits of a file of features.
    pub features: OdbFeatureLimits,
    /// The limits of a table of tools.
    pub tools: OdbToolLimits,
    /// The limits of the other text files.
    pub text: OdbTextLimits,
    /// The most records of all the files of features together.
    pub max_total_records: usize,
}

impl Default for OdbJobLimits {
    fn default() -> OdbJobLimits {
        OdbJobLimits {
            archive: ArchiveLimits::default(),
            features: OdbFeatureLimits::default(),
            tools: OdbToolLimits::default(),
            text: OdbTextLimits::default(),
            max_total_records: 8_000_000,
        }
    }
}

/// A file of the job that could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbFinding {
    /// The path of the file in the archive, below the folder of the job.
    pub path: String,
    /// Why it was refused.
    pub error: GbrError,
}

/// What a layer holds in the step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbLayerData {
    /// The name of the layer in the matrix.
    pub name: String,
    /// The kind of the layer in the matrix.
    pub kind: OdbLayerKind,
    /// The features, when the layer has them.
    pub features: Option<OdbFeatures>,
    /// The table of tools of a drill layer.
    pub tools: Option<OdbTools>,
    /// The components of a component layer.
    pub components: Option<OdbComponents>,
    /// The attributes of the layer.
    pub attributes: Option<OdbKeys>,
}

/// A step of the job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbStepData {
    /// The name of the step.
    pub name: String,
    /// The header of the step.
    pub header: Option<OdbKeys>,
    /// The steps that the header places inside this one (`STEP-REPEAT`), as a panel does.
    pub repeated: Vec<String>,
    /// The units of the step.
    pub units: Option<OdbUnits>,
    /// The profile (the outline of the step).
    pub profile: Option<OdbFeatures>,
    /// The layers of the matrix, in order.
    pub layers: Vec<OdbLayerData>,
    /// The EDA data.
    pub eda: Option<OdbEda>,
    /// The netlist.
    pub netlist: Option<OdbNetlist>,
    /// The rigid and flexible zones of a rigid-flex step; none for a board that is not.
    pub zones: Vec<OdbZone>,
}

/// An ODB++ job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OdbJobData {
    /// The folder of the job in the archive, empty at the top.
    pub root: String,
    /// The information of the job (`misc/info`).
    pub info: Option<OdbKeys>,
    /// The units of the job.
    pub units: Option<OdbUnits>,
    /// The matrix.
    pub matrix: OdbMatrix,
    /// The steps that have a folder in the archive.
    pub steps: Vec<String>,
    /// The step that was read.
    pub step: OdbStepData,
    /// The compressed files (`.Z`) that were unpacked, by their path below the folder of the job.
    pub unpacked: Vec<String>,
    /// The files that were refused.
    pub findings: Vec<OdbFinding>,
    /// True when neither the job, the step nor a file of features says the units, so that
    /// inches, the units of the format when none are said, were taken.
    pub units_assumed: bool,
    /// The files of components and EDA data that were not UTF-8 and were read as Latin-1, by
    /// their path below the folder of the job.
    pub latin1: Vec<String>,
    /// The features of the user symbols that the layers of the step name, by name in lower case.
    pub symbols: BTreeMap<String, OdbFeatures>,
}

/// True when a text file says its units (`UNITS=...`, or the old `U ...`).
fn declares_units(bytes: &[u8]) -> bool {
    bytes.split(|b| *b == b'\n').any(|line| {
        let line = line.trim_ascii();
        let line = line.strip_prefix(&[0xef, 0xbb, 0xbf][..]).unwrap_or(line);
        line.get(..5)
            .is_some_and(|w| w.eq_ignore_ascii_case(b"UNITS"))
            || line.starts_with(b"U ")
    })
}

fn units_of(keys: &Option<OdbKeys>) -> Option<OdbUnits> {
    keys.as_ref()
        .and_then(|k| k.get("UNITS"))
        .and_then(OdbUnits::from_word)
}

/// The names of the steps that the `STEP-REPEAT` blocks of a step header place, once each.
fn repeated_steps(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut names: Vec<String> = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if !inside {
            inside = line.ends_with('{') && line.to_ascii_uppercase().starts_with("STEP-REPEAT");
        } else if line == "}" {
            inside = false;
        } else if let Some((key, value)) = line.split_once('=') {
            let name: String = value.trim().chars().take(80).collect();
            if key.trim().eq_ignore_ascii_case("NAME") && !name.is_empty() && !names.contains(&name)
            {
                names.push(name);
            }
        }
    }
    names
}

/// What a file gave: the value, or nothing with a finding.
fn take<T>(
    findings: &mut Vec<OdbFinding>,
    path: &str,
    read: Option<Result<T, GbrError>>,
) -> Option<T> {
    match read? {
        Ok(value) => Some(value),
        Err(error) => {
            findings.push(OdbFinding {
                path: path.to_owned(),
                error,
            });
            None
        }
    }
}

/// The bytes as UTF-8: a file that is not is taken as Latin-1 (some programs write the values of
/// the parts so, a micro or an ohm sign) and its path is kept. A byte order mark of UTF-16 and
/// compressed data are left as they are, to be refused.
fn as_utf8<'a>(bytes: &'a [u8], path: &str, latin1: &mut Vec<String>) -> Cow<'a, [u8]> {
    let binary = bytes.contains(&0)
        || bytes.starts_with(&[0xff, 0xfe])
        || bytes.starts_with(&[0xfe, 0xff])
        || bytes.starts_with(&[0x1f]);
    if binary || std::str::from_utf8(bytes).is_ok() {
        return Cow::Borrowed(bytes);
    }
    latin1.push(path.to_owned());
    let text: String = bytes.iter().map(|b| char::from(*b)).collect();
    Cow::Owned(text.into_bytes())
}

fn read_file<T>(
    package: &OdbPackage,
    path: &str,
    read: impl FnOnce(&[u8]) -> Result<T, GbrError>,
) -> Option<Result<T, GbrError>> {
    package.file(path).map(read)
}

/// Reads an ODB++ job from its archive. `step` is the step to read; when it is `None`, the first
/// step of the matrix that has a folder in the archive.
pub fn read_odb_job(
    bytes: &[u8],
    step: Option<&str>,
    limits: &OdbJobLimits,
) -> Result<OdbJobData, GbrError> {
    let package = read_odb_package(bytes, &limits.archive)?;
    let mut findings: Vec<OdbFinding> = package
        .refused
        .iter()
        .map(|(path, error)| OdbFinding {
            path: path.clone(),
            error: error.clone(),
        })
        .collect();
    let info = take(
        &mut findings,
        "misc/info",
        read_file(&package, "misc/info", |b| parse_keys(b, &limits.text)),
    );
    let job_units = units_of(&info);
    let matrix = package.job.matrix.clone();
    let folders = package.job.steps.clone();
    let chosen = match step {
        Some(name) => folders
            .iter()
            .find(|s| s.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or_else(|| {
                GbrError::new(
                    ODB_UNSUPPORTED,
                    format!("the step {name} has no folder in the archive"),
                )
            })?,
        None => matrix
            .steps
            .iter()
            .find_map(|s| folders.iter().find(|f| f.eq_ignore_ascii_case(s)).cloned())
            .or_else(|| folders.first().cloned())
            .ok_or_else(|| GbrError::new(ODB_UNSUPPORTED, "the job has no step"))?,
    };
    let base = format!("steps/{}", chosen.to_ascii_lowercase());
    let header = take(
        &mut findings,
        &format!("{base}/stephdr"),
        read_file(&package, &format!("{base}/stephdr"), |b| {
            parse_keys(b, &limits.text)
        }),
    );
    let repeated = package
        .file(&format!("{base}/stephdr"))
        .map(repeated_steps)
        .unwrap_or_default();
    let units = units_of(&header).or(job_units);
    // the units of the files that say none: those of the step or the job, else inches
    let read_units = units.or(Some(OdbUnits::Inch));
    let silent = |path: &str| package.file(path).is_some_and(|b| !declares_units(b));
    let units_assumed = units.is_none()
        && (silent(&format!("{base}/profile"))
            || matrix.layers.iter().any(|l| {
                // every file of a layer that holds lengths
                ["features", "tools", "components"].iter().any(|file| {
                    silent(&format!(
                        "{base}/layers/{}/{file}",
                        l.name.to_ascii_lowercase()
                    ))
                })
            }));
    let mut total = 0usize;
    let mut count = |f: &OdbFeatures| -> Result<(), GbrError> {
        total = total.saturating_add(f.features.len());
        if total > limits.max_total_records {
            return Err(GbrError::new(
                LIMIT_EXCEEDED,
                format!(
                    "the files hold more than {} records",
                    limits.max_total_records
                ),
            ));
        }
        Ok(())
    };
    let profile = take(
        &mut findings,
        &format!("{base}/profile"),
        read_file(&package, &format!("{base}/profile"), |b| {
            parse_features(b, read_units, &limits.features)
        }),
    );
    if let Some(p) = &profile {
        count(p)?;
    }
    let mut latin1 = Vec::new();
    let mut layers = Vec::with_capacity(matrix.layers.len());
    for layer in &matrix.layers {
        let dir = format!("{base}/layers/{}", layer.name.to_ascii_lowercase());
        let features_path = format!("{dir}/features");
        let features = take(
            &mut findings,
            &features_path,
            read_file(&package, &features_path, |b| {
                parse_features(b, read_units, &limits.features)
            }),
        );
        if let Some(f) = &features {
            count(f)?;
        }
        let tools = if layer.kind == OdbLayerKind::Drill {
            let path = format!("{dir}/tools");
            take(
                &mut findings,
                &path,
                read_file(&package, &path, |b| {
                    parse_tools(b, read_units, &limits.tools)
                }),
            )
        } else {
            None
        };
        let components = if layer.kind == OdbLayerKind::Component {
            let path = format!("{dir}/components");
            take(
                &mut findings,
                &path,
                read_file(&package, &path, |b| {
                    let b = as_utf8(b, &path, &mut latin1);
                    parse_components(&b, read_units, &limits.text)
                }),
            )
        } else {
            None
        };
        let attr_path = format!("{dir}/attrlist");
        let attributes = take(
            &mut findings,
            &attr_path,
            read_file(&package, &attr_path, |b| parse_keys(b, &limits.text)),
        );
        layers.push(OdbLayerData {
            name: layer.name.clone(),
            kind: layer.kind,
            features,
            tools,
            components,
            attributes,
        });
    }
    // the user symbols that the layers name, from the folder `symbols` of the job
    let mut symbols = BTreeMap::new();
    for layer in &layers {
        for symbol in layer.features.iter().flat_map(|f| &f.symbols) {
            if !matches!(symbol.shape, OdbSymbolShape::Other(_)) {
                continue;
            }
            let name = symbol.name.to_ascii_lowercase();
            if symbols.contains_key(&name) {
                continue;
            }
            let path = format!("symbols/{name}/features");
            let read = take(
                &mut findings,
                &path,
                read_file(&package, &path, |b| {
                    parse_features(b, read_units, &limits.features)
                }),
            );
            if let Some(f) = read {
                count(&f)?;
                symbols.insert(name, f);
            }
        }
    }
    let eda_path = format!("{base}/eda/data");
    let eda = take(
        &mut findings,
        &eda_path,
        read_file(&package, &eda_path, |b| {
            let b = as_utf8(b, &eda_path, &mut latin1);
            parse_eda(&b, read_units, &limits.text)
        }),
    );
    let netlist_path = format!("{base}/netlists/cadnet/netlist");
    let netlist = take(
        &mut findings,
        &netlist_path,
        read_file(&package, &netlist_path, |b| {
            parse_netlist(b, read_units, &limits.text)
        }),
    );
    let zones = take(
        &mut findings,
        &format!("{base}/zones"),
        read_file(&package, &format!("{base}/zones"), |b| {
            parse_zones(b, read_units, &limits.text, &limits.features)
        }),
    )
    .map(|z| z.zones)
    .unwrap_or_default();
    Ok(OdbJobData {
        root: package.job.root.clone(),
        info,
        units: job_units,
        matrix,
        steps: folders,
        step: OdbStepData {
            name: chosen,
            header,
            repeated,
            units,
            profile,
            layers,
            eda,
            netlist,
            zones,
        },
        unpacked: package.unpacked.clone(),
        findings,
        units_assumed,
        latin1,
        symbols,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::INPUT_TOO_LARGE;
    use crate::odb::OdbAddType;
    use crate::odb_features::OdbFeature;
    use eh3d_phoenix_ipc2581::zipread::crc32;

    fn header(path: &str, size: usize, kind: u8) -> [u8; 512] {
        let mut h = [0u8; 512];
        h[..path.len()].copy_from_slice(path.as_bytes());
        h[100..107].copy_from_slice(b"0000644");
        h[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
        h[156] = kind;
        h[257..262].copy_from_slice(b"ustar");
        h[148..156].copy_from_slice(b"        ");
        let sum: u64 = h.iter().map(|b| u64::from(*b)).sum();
        h[148..155].copy_from_slice(format!("{sum:07o}").as_bytes());
        h[155] = 0;
        h
    }

    fn tar(files: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (path, text) in files {
            out.extend(header(path, text.len(), b'0'));
            out.extend(text.as_bytes());
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
        out.extend([0u8; 1024]);
        out
    }

    fn gzip_stored(data: &[u8]) -> Vec<u8> {
        let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
        let chunks: Vec<&[u8]> = data.chunks(65_535).collect();
        let last = chunks.len() - 1;
        for (i, chunk) in chunks.iter().enumerate() {
            out.push(u8::from(i == last));
            out.extend((chunk.len() as u16).to_le_bytes());
            out.extend((!(chunk.len() as u16)).to_le_bytes());
            out.extend(*chunk);
        }
        out.extend(crc32(data).to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out
    }

    const MATRIX: &str = "STEP {\n COL=1\n NAME=pcb\n}\nSTEP {\n COL=2\n NAME=panel\n}\nLAYER {\n ROW=1\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=Top\n POLARITY=POSITIVE\n}\nLAYER {\n ROW=2\n CONTEXT=BOARD\n TYPE=DIELECTRIC\n NAME=flex_core\n ADD_TYPE=PG_FLEX\n}\nLAYER {\n ROW=3\n CONTEXT=BOARD\n TYPE=DRILL\n NAME=drill\n}\nLAYER {\n ROW=4\n CONTEXT=BOARD\n TYPE=COMPONENT\n NAME=comp_top\n}\nLAYER {\n ROW=5\n CONTEXT=BOARD\n TYPE=SILK_SCREEN\n NAME=silk\n}\n";

    fn files() -> Vec<(&'static str, &'static str)> {
        vec![
            ("job/matrix/matrix", MATRIX),
            ("job/misc/info", "JOB_NAME=job\nUNITS=MM\n"),
            ("job/steps/pcb/stephdr", "UNITS=MM\nX_DATUM=0\n"),
            (
                "job/steps/pcb/profile",
                "UNITS=MM\nF 1\nS P 0\nOB 0 0 I\nOS 10 0\nOS 10 5\nOS 0 5\nOS 0 0\nOE\nSE\n",
            ),
            (
                "job/steps/pcb/layers/top/features",
                "UNITS=MM\n$0 r150\nL 1 1 5 1 0 P 0\nP 2 2 0 P 0 0\n",
            ),
            ("job/steps/pcb/layers/top/attrlist", ".copper_weight=1.0\n"),
            ("job/steps/pcb/layers/drill/features", "UNITS=MM\n$0 r300\nP 3 3 0 P 0 0\nP 4 3 0 P 0 0\n"),
            (
                "job/steps/pcb/layers/drill/tools",
                "UNITS=MM\nTOOLS {\n NUM=1\n TYPE=PLATED\n DRILL_SIZE=300\n}\n",
            ),
            (
                "job/steps/pcb/layers/comp_top/components",
                "UNITS=MM\nCMP 0 2 2 0 N R1 Part\nTOP 0 1.5 2 0 N 0 0 1\n",
            ),
            ("job/steps/pcb/layers/silk/features", "UNITS=MM\n$0 r100\nQ nonsense\n"),
            (
                "job/steps/pcb/eda/data",
                "UNITS=MM\nLYR top\nNET A\nSNT TOP T 0 0\nPKG P 1 0 0 1 1\nPIN 1 S 0 0 0 E S\n",
            ),
            (
                "job/steps/pcb/netlists/cadnet/netlist",
                "UNITS=MM\n$0 A\n0 0.1 2 2 T e e\n",
            ),
            (
                "job/steps/pcb/zones",
                "UNITS=MM\nZONE rigid\nLYR 1 3\nS P 0\nOB 0 0 I\nOS 5 0\nOS 5 5\nOE\nSE\nZONE flex\nLYR 2\nS P 0\nOB 5 0 I\nOS 10 0\nOS 10 5\nOE\nSE\n",
            ),
            ("job/steps/panel/stephdr", "UNITS=MM\n"),
        ]
    }

    #[test]
    fn a_whole_job_is_read_with_its_layers_tools_components_nets_and_zones() {
        let job =
            read_odb_job(&gzip_stored(&tar(&files())), None, &OdbJobLimits::default()).unwrap();
        assert_eq!(job.root, "job");
        assert_eq!(job.units, Some(OdbUnits::Mm));
        assert_eq!(job.steps, vec!["panel", "pcb"]);
        assert_eq!(job.step.name, "pcb");
        assert!(job.matrix.is_rigid_flex());
        assert_eq!(job.matrix.layers[1].add_type, Some(OdbAddType::PgFlex));
        assert_eq!(job.step.layers.len(), 5);
        let top = &job.step.layers[0];
        assert_eq!(top.name, "Top");
        assert_eq!(top.features.as_ref().unwrap().counts().lines, 1);
        assert_eq!(
            top.attributes.as_ref().unwrap().get(".copper_weight"),
            Some("1.0")
        );
        let drill = &job.step.layers[2];
        assert_eq!(drill.features.as_ref().unwrap().holes().len(), 2);
        assert_eq!(
            drill.tools.as_ref().unwrap().tool(1).unwrap().drill_size,
            Some(300_000)
        );
        let comp = &job.step.layers[3];
        assert_eq!(
            comp.components.as_ref().unwrap().components[0].reference,
            "R1"
        );
        assert!(job.step.layers[1].features.is_none());
        assert_eq!(
            job.step.profile.as_ref().unwrap().outline().unwrap().len(),
            1
        );
        assert_eq!(job.step.eda.as_ref().unwrap().packages[0].pins.len(), 1);
        assert_eq!(job.step.netlist.as_ref().unwrap().points.len(), 1);
        assert_eq!(job.step.zones.len(), 2);
        let flex = &job.step.zones[1];
        assert_eq!(
            flex.layers(&job.matrix)[0].add_type,
            Some(OdbAddType::PgFlex)
        );
    }

    #[test]
    fn a_file_that_is_refused_is_a_finding_and_the_rest_is_still_read() {
        let job = read_odb_job(&tar(&files()), None, &OdbJobLimits::default()).unwrap();
        assert_eq!(job.findings.len(), 1);
        assert_eq!(job.findings[0].path, "steps/pcb/layers/silk/features");
        assert_eq!(job.findings[0].error.code, ODB_UNSUPPORTED);
        assert!(job.step.layers[4].features.is_none());
        assert_eq!(job.step.layers.len(), 5);
    }

    #[test]
    fn components_written_in_latin1_are_read_and_said_so() {
        let mut list: Vec<(&str, Vec<u8>)> = files()
            .into_iter()
            .map(|(p, t)| (p, t.as_bytes().to_vec()))
            .collect();
        for (path, data) in &mut list {
            if path.ends_with("comp_top/components") {
                data.extend(b"PRP Value '4.7\xb5F'\n");
            }
        }
        let job = read_odb_job(&tar_bytes(&list), None, &OdbJobLimits::default()).unwrap();
        assert_eq!(job.latin1, ["steps/pcb/layers/comp_top/components"]);
        let comps = job.step.layers[3].components.as_ref().unwrap();
        assert_eq!(comps.components[0].properties[0].1, "4.7\u{b5}F");
    }

    #[test]
    fn a_job_that_says_no_units_is_read_in_inches_and_says_so() {
        let list = [
            ("job/matrix/matrix", MATRIX),
            (
                "job/steps/pcb/profile",
                "S P 0\nOB 0 0 I\nOS 1 0\nOS 1 1\nOS 0 0\nOE\nSE\n",
            ),
            (
                "job/steps/pcb/layers/top/features",
                "$0 r10\nP 2 1 0 P 0 0\n",
            ),
        ];
        let job = read_odb_job(&tar(&list), None, &OdbJobLimits::default()).unwrap();
        assert!(job.findings.is_empty(), "{:?}", job.findings);
        assert!(job.units_assumed);
        assert_eq!(job.step.units, None);
        let top = job.step.layers[0].features.as_ref().unwrap();
        assert_eq!(top.units, Some(OdbUnits::Inch));
        assert_eq!(top.holes()[0].at.x, 50_800_000);
        assert_eq!(top.holes()[0].diameter, 254_000);
        let said = read_odb_job(&tar(&files()), None, &OdbJobLimits::default()).unwrap();
        assert!(!said.units_assumed);
    }

    #[test]
    fn a_step_can_be_asked_for_by_name_and_a_missing_one_is_refused() {
        let panel = read_odb_job(&tar(&files()), Some("PANEL"), &OdbJobLimits::default()).unwrap();
        assert_eq!(panel.step.name, "panel");
        assert!(panel.step.profile.is_none());
        assert!(panel.step.layers.iter().all(|l| l.features.is_none()));
        let e = read_odb_job(&tar(&files()), Some("nope"), &OdbJobLimits::default()).unwrap_err();
        assert_eq!(e.code, ODB_UNSUPPORTED);
        assert!(e.detail.contains("nope"));
    }

    #[test]
    fn a_job_with_no_step_folder_or_no_matrix_is_refused() {
        let e = read_odb_job(
            &tar(&[("job/matrix/matrix", MATRIX)]),
            None,
            &OdbJobLimits::default(),
        )
        .unwrap_err();
        assert!(e.detail.contains("no step"), "{e}");
        let e = read_odb_job(
            &tar(&[("job/misc/info", "UNITS=MM\n")]),
            None,
            &OdbJobLimits::default(),
        )
        .unwrap_err();
        assert_eq!(e.code, ODB_UNSUPPORTED);
        assert!(read_odb_job(b"", None, &OdbJobLimits::default()).is_err());
    }

    #[test]
    fn a_compressed_features_file_is_a_finding() {
        let mut list = files();
        list.retain(|(p, _)| *p != "job/steps/pcb/layers/silk/features");
        list.push(("job/steps/pcb/layers/silk/features.Z", "x"));
        let job = read_odb_job(&tar(&list), None, &OdbJobLimits::default()).unwrap();
        assert_eq!(job.findings.len(), 1);
        assert!(job.findings[0].error.detail.contains(".Z"));
        assert_eq!(job.findings[0].path, "steps/pcb/layers/silk/features.Z");
    }

    fn tar_bytes(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (path, data) in files {
            out.extend(header(path, data.len(), b'0'));
            out.extend(data);
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
        out.extend([0u8; 1024]);
        out
    }

    /// The files of the job with the features of the silk layer packed as a `.Z` file.
    fn packed_job(features: &str) -> Vec<(&'static str, Vec<u8>)> {
        let mut list: Vec<(&'static str, Vec<u8>)> = files()
            .into_iter()
            .filter(|(p, _)| *p != "job/steps/pcb/layers/silk/features")
            .map(|(p, t)| (p, t.as_bytes().to_vec()))
            .collect();
        list.push((
            "job/steps/pcb/layers/silk/features.Z",
            crate::odb_lzw::tests::pack(features.as_bytes(), 16, true, None),
        ));
        list
    }

    #[test]
    fn features_compressed_with_compress_are_read_as_features() {
        let text = "UNITS=MM\n$0 r100\nL 0 0 5 0 0 P 0\nL 0 1 5 1 0 P 0\nP 2 2 0 P 0 0\n";
        let list = packed_job(text);
        for bytes in [tar_bytes(&list), gzip_stored(&tar_bytes(&list))] {
            let job = read_odb_job(&bytes, None, &OdbJobLimits::default()).unwrap();
            assert!(job.findings.is_empty(), "{:?}", job.findings);
            assert_eq!(job.unpacked, ["steps/pcb/layers/silk/features.Z"]);
            let silk = job.step.layers[4].features.as_ref().unwrap();
            assert_eq!(silk.counts().lines, 2);
            assert_eq!(silk.counts().pads, 1);
        }
        // The file that is not packed wins when both are there.
        let mut both = packed_job("UNITS=MM\n$0 r100\nP 2 2 0 P 0 0\n");
        both.push((
            "job/steps/pcb/layers/silk/features",
            b"UNITS=MM\n$0 r100\nL 0 0 5 0 0 P 0\n".to_vec(),
        ));
        let job = read_odb_job(&tar_bytes(&both), None, &OdbJobLimits::default()).unwrap();
        assert!(job.unpacked.is_empty());
        let counts = job.step.layers[4].features.as_ref().unwrap().counts();
        assert_eq!((counts.lines, counts.pads), (1, 0));
    }

    #[test]
    fn a_compressed_file_that_is_damaged_or_too_big_is_a_finding_and_the_rest_is_read() {
        let text = "UNITS=MM\n$0 r100\nL 0 0 5 0 0 P 0\n";
        let good = packed_job(text);
        // Damaged: the header says 17 bits.
        let mut bad = good.clone();
        let last = bad.len() - 1;
        bad[last].1[2] = 0x91;
        let job = read_odb_job(&tar_bytes(&bad), None, &OdbJobLimits::default()).unwrap();
        assert_eq!(job.findings.len(), 1);
        assert_eq!(job.findings[0].error.code, ODB_UNSUPPORTED);
        assert_eq!(job.findings[0].path, "steps/pcb/layers/silk/features.Z");
        assert!(job.step.layers[4].features.is_none());
        assert!(job.step.layers[0].features.is_some());
        assert!(job.unpacked.is_empty());
        // Too big: the result is longer than the limit of a compressed file.
        let big = format!("UNITS=MM\n$0 r100\n{}", "L 0 0 5 0 0 P 0\n".repeat(2000));
        let list = packed_job(&big);
        let limits = OdbJobLimits {
            archive: ArchiveLimits {
                max_z_output_bytes: 1000,
                ..ArchiveLimits::default()
            },
            ..OdbJobLimits::default()
        };
        let job = read_odb_job(&tar_bytes(&list), None, &limits).unwrap();
        assert_eq!(job.findings.len(), 1);
        assert_eq!(job.findings[0].error.code, LIMIT_EXCEEDED);
        assert!(job.step.layers[0].features.is_some());
        let limits = OdbJobLimits {
            archive: ArchiveLimits {
                max_z_codes: 3,
                ..ArchiveLimits::default()
            },
            ..OdbJobLimits::default()
        };
        let job = read_odb_job(&tar_bytes(&list), None, &limits).unwrap();
        assert_eq!(job.findings[0].error.code, LIMIT_EXCEEDED);
        let job = read_odb_job(&tar_bytes(&list), None, &OdbJobLimits::default()).unwrap();
        assert!(job.findings.is_empty());
        assert_eq!(
            job.step.layers[4].features.as_ref().unwrap().counts().lines,
            2000
        );
    }

    #[test]
    fn the_total_of_records_and_the_size_are_limited() {
        let limits = OdbJobLimits {
            max_total_records: 3,
            ..OdbJobLimits::default()
        };
        let e = read_odb_job(&tar(&files()), None, &limits).unwrap_err();
        assert_eq!(e.code, LIMIT_EXCEEDED);
        let limits = OdbJobLimits {
            archive: ArchiveLimits {
                max_input_bytes: 100,
                ..ArchiveLimits::default()
            },
            ..OdbJobLimits::default()
        };
        assert_eq!(
            read_odb_job(&tar(&files()), None, &limits)
                .unwrap_err()
                .code,
            INPUT_TOO_LARGE
        );
    }

    #[test]
    fn the_features_the_job_gives_are_those_of_the_reader() {
        let job = read_odb_job(&tar(&files()), None, &OdbJobLimits::default()).unwrap();
        let top = job.step.layers[0].features.as_ref().unwrap();
        assert!(matches!(top.features[1], OdbFeature::Pad { .. }));
    }

    #[test]
    fn a_components_file_with_no_units_is_said_as_an_assumption_too() {
        let list = [
            ("job/matrix/matrix", MATRIX),
            (
                "job/steps/pcb/profile",
                "UNITS=MM\nS P 0\nOB 0 0 I\nOS 1 0\nOS 1 1\nOS 0 0\nOE\nSE\n",
            ),
            (
                "job/steps/pcb/layers/comp_top/components",
                "CMP 0 2 2 0 N R1 Part\nTOP 0 1.5 2 0 N 0 0 1\n",
            ),
        ];
        let job = read_odb_job(&tar(&list), None, &OdbJobLimits::default()).unwrap();
        assert!(job.units_assumed);
    }
}
