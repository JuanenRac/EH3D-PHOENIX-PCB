// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/gerber_dfm.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The mode `phoenix check --gerber-dfm FOLDER|ZIP --profile NAME`: read the Gerber and Excellon
//! files of a folder or of a ZIP archive and check their geometry against a capability profile of a
//! maker (spacing, width, annular ring in the worst case, copper at the edge, mask bridge, legend
//! over pads, via in pad, floating copper).
//!
//! Exit codes of this mode: 0 the files pass, 1 the verification is not passed (at least one error
//! finding) or the command could not run (unusable input), 2 wrong use.

use std::io::Write;
use std::path::Path;

use eh3d_phoenix_gerber::geodfm::{GeoFinding, GeoSeverity};
use eh3d_phoenix_gerber::geodfm_text::{
    facts_json, facts_text, report_csv, report_json, report_text, summary_json, summary_text,
    SKIPPED,
};
use eh3d_phoenix_gerber::{
    check_set_with_netlist, import_files, judge, markers, measure_set, Content, GeoSettings,
    ImportSettings, Role,
};
use eh3d_phoenix_ipc2581::d356_read::{read_d356, MAX_BYTES};
use eh3d_phoenix_ipc2581::zipread::{list, looks_like_zip, unpack, ZipLimits};
use eh3d_phoenix_rules::{builtin_names, builtin_profile, DfmProfile, Lang};

pub(crate) const USAGE: &str = "\
phoenix check --gerber-dfm FOLDER|ZIP --profile NAME|FILE [--config FILE] [--json] [--csv FILE] [--lang CODE]
                                                       [--d356 FILE] [--summary]
phoenix check --gerber-dfm FOLDER|ZIP --measure [--profile NAME|FILE,...] [--config FILE] [--json] [--lang CODE]

  --gerber-dfm PATH  a folder of Gerber and Excellon files, or a ZIP archive of them, checked by their
                     geometry: spacing, conductor width, annular ring in the worst case, copper at the
                     edge, mask bridge, legend over pads, via in a pad and floating copper
  --profile NAME     the capability profile of a maker: a name that comes with the program or a file
                     (its figures are the ones of the profile and are not verified unless it says so)
  --config FILE      the settings of the checks (default config/gerber_dfm.cfg)
  --json             print the report as JSON
  --csv FILE         also write the findings as CSV to a new file
  --lang CODE        en, es, de, fr, it, ja, zh or pt (Portuguese of Portugal)
  --d356 FILE        also compare the copper with an IPC-D-356 netlist of the same origin: opens,
                     shorts and points that are not on copper
  --summary          add one level for the report and its places numbered by face of the board
  --measure          measure the figures of the files once and judge them against every profile
                     given (names or files, separated by commas); without one they are only measured

Exit code 0: the files pass. 2: the verification is not passed. 1: the command could not run.
";

struct Options<'a> {
    path: &'a str,
    profile: Option<&'a str>,
    d356: Option<&'a str>,
    summary: bool,
    measure: bool,
    config: Option<&'a str>,
    json: bool,
    csv: Option<&'a str>,
    lang: Lang,
}

fn parse<'a>(args: &[&'a str]) -> Result<Options<'a>, String> {
    let mut path = None;
    let mut profile = None;
    let mut config = None;
    let mut json = false;
    let mut csv = None;
    let mut lang = Lang::En;
    let mut d356 = None;
    let mut summary = false;
    let mut measure = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match *arg {
            "--gerber-dfm" => {
                path = Some(*iter.next().ok_or("--gerber-dfm needs a folder or a ZIP")?)
            }
            "--profile" => profile = Some(*iter.next().ok_or("--profile needs a name or a file")?),
            "--config" => config = Some(*iter.next().ok_or("--config needs a file")?),
            "--json" => json = true,
            "--d356" => d356 = Some(*iter.next().ok_or("--d356 needs a file")?),
            "--summary" => summary = true,
            "--measure" => measure = true,
            "--csv" => csv = Some(*iter.next().ok_or("--csv needs a file to write")?),
            "--lang" => {
                let tag = iter.next().ok_or("--lang needs a language code")?;
                lang = Lang::from_tag(tag).ok_or_else(|| format!("unknown language {tag}"))?;
            }
            other => return Err(format!("{other} cannot be given with --gerber-dfm")),
        }
    }
    if measure && (d356.is_some() || summary || csv.is_some()) {
        return Err("--measure cannot be given with --d356, --summary or --csv".to_owned());
    }
    if !measure && profile.is_none() {
        return Err("--gerber-dfm needs --profile".to_owned());
    }
    Ok(Options {
        path: path.ok_or("--gerber-dfm needs a folder or a ZIP")?,
        profile,
        d356,
        summary,
        measure,
        config,
        json,
        csv,
        lang,
    })
}

fn small_text(path: &str) -> Result<String, String> {
    let length = std::fs::metadata(path)
        .map_err(|e| format!("{path}: {e}"))?
        .len();
    if length > 1024 * 1024 {
        return Err(format!("{path}: a settings or profile file over 1 MiB"));
    }
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

fn load_profile(name: &str) -> Result<DfmProfile, String> {
    let text = match builtin_profile(name) {
        Some(text) => text.to_owned(),
        None if Path::new(name).is_file() => small_text(name)?,
        None => {
            return Err(format!(
                "no profile named {name}; the names are {}, or give a file",
                builtin_names()
            ))
        }
    };
    DfmProfile::parse(&text).map_err(|e| format!("profile {name}: {e}"))
}

/// Whether a file of this name is one a maker would use: a layer or a drill file.
fn fabrication_name(name: &str) -> bool {
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    let extension = extension.to_ascii_lowercase();
    let inner = |prefix: &str| {
        extension
            .strip_prefix(prefix)
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    [
        "gbr", "ger", "gtl", "gbl", "gts", "gbs", "gto", "gbo", "gtp", "gbp", "gko", "gml", "drl",
        "xln", "exc", "art", "pho",
    ]
    .contains(&extension.as_str())
        || inner("g")
        || inner("gp")
        || inner("gm")
}

/// The files to read, as (name, bytes): the files of a folder, or the entries of a ZIP archive
/// unpacked in memory (a name with a folder keeps only its last part).
fn inputs(
    path: &str,
    limits: &ZipLimits,
    max_file_bytes: u64,
    max_files: usize,
    unread: &mut Vec<(String, String)>,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let p = Path::new(path);
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    if p.is_dir() {
        let mut names: Vec<std::path::PathBuf> = Vec::new();
        for entry in std::fs::read_dir(p).map_err(|e| format!("{path}: {e}"))? {
            let file = entry.map_err(|e| format!("{path}: {e}"))?.path();
            if file.is_file() {
                names.push(file);
            }
        }
        names.sort();
        if names.len() > max_files {
            return Err(format!("{} files, the limit is {max_files}", names.len()));
        }
        for file in names {
            let name = file
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let length = std::fs::metadata(&file).map_or(0, |m| m.len());
            if length > max_file_bytes {
                unread.push((name, format!("larger than {max_file_bytes} bytes")));
                continue;
            }
            match std::fs::read(&file) {
                Ok(bytes) => out.push((name, bytes)),
                Err(e) => unread.push((name, e.to_string())),
            }
        }
        return Ok(out);
    }
    let length = std::fs::metadata(p)
        .map_err(|e| format!("{path}: {e}"))?
        .len();
    if length > limits.max_total_bytes {
        return Err(format!("{path}: larger than the limit of the archive"));
    }
    let bytes = std::fs::read(p).map_err(|e| format!("{path}: {e}"))?;
    if !looks_like_zip(&bytes) {
        return Err(format!("{path} is neither a folder nor a ZIP archive"));
    }
    let entries = list(&bytes, limits).map_err(|e| format!("{path}: {e}"))?;
    for entry in entries.iter().filter(|e| !e.is_folder()) {
        if out.len() >= max_files {
            return Err(format!("more than {max_files} files in the archive"));
        }
        let data = unpack(&bytes, entry, limits).map_err(|e| format!("{path}: {e}"))?;
        let name = entry
            .name
            .rsplit('/')
            .next()
            .unwrap_or(&entry.name)
            .to_owned();
        out.push((name, data));
    }
    Ok(out)
}

pub(crate) fn check_gerber_dfm(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let options = match parse(args) {
        Ok(options) => options,
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            let _ = err.write_all(USAGE.as_bytes());
            return 1;
        }
    };
    let found = crate::check::settings_file(options.config, "config/gerber_dfm.cfg", err);
    let run = |options: &Options| -> Result<(String, bool), String> {
        let settings = match found.as_deref() {
            Some(file) => GeoSettings::parse(&small_text(file)?)?,
            None => GeoSettings::standard(),
        };
        let import = ImportSettings::default();
        let limits = ZipLimits {
            max_entries: settings.zip_max_entries,
            max_total_bytes: settings.zip_max_total_bytes,
            max_entry_bytes: import.max_file_bytes as u64,
            max_ratio: settings.zip_max_ratio,
        };
        let mut unread = Vec::new();
        let files = inputs(
            options.path,
            &limits,
            import.max_file_bytes as u64,
            import.max_files,
            &mut unread,
        )?;
        let set = import_files(&files, &import).map_err(|e| e.to_string())?;
        // a file that was not checked is told, and a layer or a drill file among them fails
        for file in &set.files {
            match (&file.content, file.identified) {
                (Content::Failed(e), _) => {
                    unread.push((file.name.clone(), format!("could not be read: {e:?}")));
                }
                (_, None) => unread.push((file.name.clone(), "not recognised".to_owned())),
                _ => {}
            }
        }
        let copper = set.files.iter().any(|f| {
            matches!(f.content, Content::Gerber(_))
                && f.identified.is_some_and(|i| {
                    matches!(
                        i.role,
                        Role::CopperTop | Role::CopperBottom | Role::CopperInner(_)
                    )
                })
        });
        let mut skipped: Vec<(String, String, bool)> = unread
            .into_iter()
            .map(|(name, why)| {
                let fails = fabrication_name(&name);
                (name, why, fails)
            })
            .collect();
        if !copper {
            skipped.push((String::new(), "no copper layer was read".to_owned(), true));
        }
        if options.measure {
            let facts = measure_set(&set, &settings);
            let mut judged = Vec::new();
            for name in options.profile.into_iter().flat_map(|p| p.split(',')) {
                let profile = load_profile(name.trim())?;
                judged.push((profile.name.clone(), judge(&facts, &profile)));
            }
            let passed = judged
                .iter()
                .all(|(_, list)| list.iter().all(|j| j.ok != Some(false)));
            let mut text = if options.json {
                let mut text = serde_json::to_string_pretty(&facts_json(&facts, &judged))
                    .map_err(|e| e.to_string())?;
                text.push('\n');
                text
            } else {
                facts_text(&facts, &judged, options.lang)
            };
            if !options.json {
                for (name, why, _) in &skipped {
                    text.push_str(&format!("not checked: {name}: {why}\n"));
                }
            }
            return Ok((text, passed && skipped.iter().all(|(_, _, fails)| !fails)));
        }
        let profile = load_profile(options.profile.unwrap_or_default())?;
        let netlist = match options.d356 {
            Some(file) => {
                let length = std::fs::metadata(file)
                    .map_err(|e| format!("{file}: {e}"))?
                    .len();
                if length > MAX_BYTES as u64 {
                    return Err(format!("{file}: a netlist over {MAX_BYTES} bytes"));
                }
                let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
                Some(read_d356(&text).map_err(|e| format!("{file}: {e}"))?)
            }
            None => None,
        };
        let mut report = check_set_with_netlist(&set, &profile, &settings, netlist.as_ref());
        for (name, why, fails) in skipped {
            report.findings.push(GeoFinding {
                code: SKIPPED,
                severity: if fails {
                    GeoSeverity::Error
                } else {
                    GeoSeverity::Warning
                },
                layer: name,
                x_nm: 0,
                y_nm: 0,
                measured_nm: 0,
                limit_nm: 0,
                detail: why,
            });
        }
        if let Some(csv) = options.csv {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(csv)
                .map_err(|e| {
                    if Path::new(csv).exists() {
                        format!("{csv} exists; a file is never replaced")
                    } else {
                        format!("{csv}: {e}")
                    }
                })?;
            file.write_all(report_csv(&report, options.lang).as_bytes())
                .map_err(|e| format!("{csv}: {e}"))?;
        }
        let marks = if options.summary {
            markers(&report, &set)
        } else {
            Vec::new()
        };
        let text = if options.json {
            let mut json = report_json(&report);
            if options.summary {
                json["summary"] = summary_json(&report, &marks);
            }
            let mut text = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?;
            text.push('\n');
            text
        } else {
            let mut text = report_text(&report, options.lang);
            if options.summary {
                text.push_str(&summary_text(&report, &marks, options.lang));
            }
            text
        };
        Ok((text, report.passed()))
    };
    match run(&options) {
        Ok((text, passed)) => {
            let _ = out.write_all(text.as_bytes());
            if passed {
                0
            } else {
                1
            }
        }
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COPPER: &str = "%FSLAX46Y46*%\n%MOMM*%\n%TF.FileFunction,Copper,L1,Top*%\n%ADD10C,0.100000*%\nD10*\nX1000000Y1000000D02*\nX9000000Y1000000D01*\nM02*\n";

    fn run(args: &[&str]) -> (i32, String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = check_gerber_dfm(args, &mut out, &mut err);
        (
            code,
            String::from_utf8_lossy(&out).into_owned(),
            String::from_utf8_lossy(&err).into_owned(),
        )
    }

    fn folder_with_board() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("board-F_Cu.gtl"), COPPER).unwrap();
        let profile = dir.path().join("maker.cfg");
        std::fs::write(&profile, "name = test maker\nmin_track_width_nm = 150000\n").unwrap();
        let folder = dir.path().join("gerbers");
        std::fs::create_dir(&folder).unwrap();
        std::fs::copy(
            dir.path().join("board-F_Cu.gtl"),
            folder.join("board-F_Cu.gtl"),
        )
        .unwrap();
        let profile = profile.to_string_lossy().into_owned();
        (dir, profile)
    }

    #[test]
    fn a_folder_that_breaks_the_profile_exits_with_1_and_one_that_passes_with_0() {
        let (dir, profile) = folder_with_board();
        let folder = dir.path().join("gerbers").to_string_lossy().into_owned();
        let (code, out, err) = run(&["--gerber-dfm", &folder, "--profile", &profile]);
        assert_eq!(code, 1, "{out}{err}");
        assert!(out.starts_with("FAIL"), "{out}");
        assert!(out.contains("PHOENIX-GDF-002"), "{out}");
        let (code, out, _) = run(&[
            "--gerber-dfm",
            &folder,
            "--profile",
            &profile,
            "--lang",
            "pt",
        ]);
        assert_eq!(code, 1);
        assert!(out.starts_with("REPROVADO"), "{out}");
        std::fs::write(&profile, "name = test maker\nmin_track_width_nm = 90000\n").unwrap();
        let (code, out, err) = run(&["--gerber-dfm", &folder, "--profile", &profile]);
        assert_eq!(code, 0, "{out}{err}");
        assert!(out.starts_with("PASS"), "{out}");
    }

    #[test]
    fn a_layer_that_cannot_be_read_fails_the_check_and_is_named() {
        let (dir, profile) = folder_with_board();
        std::fs::write(&profile, "name = test maker\nmin_track_width_nm = 90000\n").unwrap();
        let folder = dir.path().join("gerbers");
        let utf16: Vec<u8> = "%FSLAX46Y46*%\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        std::fs::write(folder.join("board.gbl"), utf16).unwrap();
        let folder = folder.to_string_lossy().into_owned();
        let (code, out, err) = run(&["--gerber-dfm", &folder, "--profile", &profile]);
        assert_eq!(code, 1, "{out}{err}");
        assert!(out.contains("board.gbl"), "{out}");
        let empty = dir.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        let empty = empty.to_string_lossy().into_owned();
        let (code, out, _) = run(&["--gerber-dfm", &empty, "--profile", &profile]);
        assert_eq!(code, 1, "{out}");
    }

    #[test]
    fn the_json_and_the_csv_are_written_and_a_csv_is_never_replaced() {
        let (dir, profile) = folder_with_board();
        let folder = dir.path().join("gerbers").to_string_lossy().into_owned();
        let csv = dir.path().join("out.csv").to_string_lossy().into_owned();
        let (code, out, err) = run(&[
            "--gerber-dfm",
            &folder,
            "--profile",
            &profile,
            "--json",
            "--csv",
            &csv,
        ]);
        assert_eq!(code, 1, "{err}");
        let value: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(value["passed"], false);
        assert_eq!(value["format"], "phoenix-gerber-dfm/1");
        let text = std::fs::read_to_string(&csv).unwrap();
        assert!(text.starts_with("code,severity,layer,"));
        assert!(text.contains("PHOENIX-GDF-002"));
        let (code, _, err) = run(&[
            "--gerber-dfm",
            &folder,
            "--profile",
            &profile,
            "--csv",
            &csv,
        ]);
        assert_eq!(code, 1);
        assert!(err.contains("exists"), "{err}");
    }

    #[test]
    fn measure_summary_and_netlist_are_asked_for_on_the_command_line() {
        let (dir, profile) = folder_with_board();
        let folder = dir.path().join("gerbers").to_string_lossy().into_owned();
        let (code, out, err) = run(&["--gerber-dfm", &folder, "--measure"]);
        assert_eq!(code, 0, "{out}{err}");
        assert!(out.contains("min_track_width_nm = 100000"), "{out}");
        let both = format!("{profile},jlcpcb");
        let (code, out, err) = run(&[
            "--gerber-dfm",
            &folder,
            "--measure",
            "--profile",
            &both,
            "--json",
        ]);
        assert_eq!(code, 1, "{out}{err}");
        let value: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(value["profiles"][0]["rules"][0]["ok"], false);
        assert_eq!(value["profiles"].as_array().map(Vec::len), Some(2));
        let netlist = dir.path().join("board.ipc").to_string_lossy().into_owned();
        let pad = "327GND            R1    -1          A01X+050000Y+050000X1000Y1000R000 S1";
        std::fs::write(&netlist, format!("P  UNITS CUST 1\n{pad}\n999\n")).unwrap();
        let (code, out, err) = run(&[
            "--gerber-dfm",
            &folder,
            "--profile",
            &profile,
            "--d356",
            &netlist,
            "--summary",
        ]);
        assert_eq!(code, 1, "{out}{err}");
        assert!(out.contains("PHOENIX-GDF-023"), "{out}");
        assert!(out.contains("[top]"), "{out}");
        let (code, _, err) = run(&["--gerber-dfm", &folder, "--measure", "--summary"]);
        assert_eq!(code, 1);
        assert!(err.contains("--measure"), "{err}");
    }

    #[test]
    fn a_wrong_call_exits_with_1_and_says_why() {
        let (code, _, err) = run(&["--gerber-dfm", "x"]);
        assert_eq!(code, 1);
        assert!(err.contains("--profile"), "{err}");
        let (code, _, err) = run(&["--gerber-dfm", "/no/such/folder", "--profile", "jlcpcb"]);
        assert_eq!(code, 1, "{err}");
        let (code, _, err) = run(&["--gerber-dfm", ".", "--profile", "no-such-maker"]);
        assert_eq!(code, 1);
        assert!(err.contains("no profile named"), "{err}");
        let (code, _, _) = run(&["--gerber-dfm", ".", "--profile", "jlcpcb", "--lang", "xx"]);
        assert_eq!(code, 1);
    }
}
