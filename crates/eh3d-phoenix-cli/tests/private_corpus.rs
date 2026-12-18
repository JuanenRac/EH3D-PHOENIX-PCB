// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/private_corpus.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The same ten damaged copies, made from files of a private folder of samples, and the damaged files that were made from them beforehand. The folder is named by the environment variable
//! `EH3D_CORPUS`; without it every test here is ignored and, if it is run anyway, says `SKIPPED` and passes
//! (or fails when `EH3D_CORPUS_REQUIRED` is set). With the folder named, a test that reads no sample, or meets a file it cannot read, fails. Nothing in the folder is copied into the repository, and a failure says only the
//! variant, a stable code and a short hash of the sample, never the name of a file.
//!
//! Run them with `EH3D_CORPUS=<folder> cargo test -p eh3d-phoenix-cli --test private_corpus -- --ignored`. The samples are the files of the folders `kicad` (KiCad 6 to 9 and the older
//! formats), `eagle`, `pcb` (Gerber, Excellon, ODB++ archives and IPC-2581) and `drill`, each read by the commands that take its extension; the folder `rechazo_generados` has a folder for
//! each extension, whose files are named `<sample>__<variant>.<extension>`. The ODB++ job of the private folder is read by `crates/eh3d-phoenix-gerber/tests/odb_corpus.rs`, which is not
//! repeated here.

mod corpus_helper;

use std::path::Path;

use corpus_helper::{
    files_in, is_binary_eagle, judge, label, mutate, outcome_of_bytes, quiet_panics,
    require_samples, root_or_skip, routes, short_hash, Cmd, Outcome, Policy, Variant, ALL,
};

/// The folders of the private folder that hold samples.
const SAMPLE_FOLDERS: [&str; 4] = ["kicad", "eagle", "pcb", "drill"];

/// The extensions of the samples that are read.
const SAMPLE_EXTENSIONS: [&str; 24] = [
    "kicad_pcb",
    "kicad_sch",
    "kicad_mod",
    "kicad_sym",
    "kicad_pro",
    "sch",
    "brd",
    "pro",
    "net",
    "cmp",
    "lbr",
    "gbr",
    "gtl",
    "gbl",
    "gts",
    "gbs",
    "gto",
    "gbo",
    "gko",
    "drl",
    "xml",
    "zip",
    "tgz",
    "tar",
];

/// The extensions of the folders of the damaged files made beforehand.
const GENERATED_EXTENSIONS: [&str; 8] = [
    "kicad_pcb",
    "kicad_sch",
    "brd",
    "sch",
    "xml",
    "zip",
    "nc",
    "drl",
];

/// The most samples of a folder and an extension that are read.
const SAMPLES_PER_FOLDER: usize = 40;

/// The largest sample that is read, in bytes.
const MAX_BYTES: usize = 1024 * 1024;

/// The most damaged files of an extension that are read.
const GENERATED_PER_EXTENSION: usize = 400;

/// The policy to judge the copies of a sample with: the strict ones only hold for a file that the strict reader reads as it is (a file of another kind that has the same extension is
/// held to what every reader is held to). The copies of a binary file are only held to no panic, no slow reading and an empty file refused.
fn policy_for(policy: Policy, bytes: &[u8], base: &Outcome) -> Policy {
    if is_binary_eagle(bytes) {
        return Policy::Archive;
    }
    match (policy, base) {
        (Policy::Legacy | Policy::OdbMatrix, Outcome::Refused(_)) => Policy::Lossy,
        (other, _) => other,
    }
}

/// Prints each failure and then fails. The panics are silent here (see `quiet_panics`), the one of an assertion too, so the lines are printed before it; they hold only the variant, the
/// command, stable codes and the short hash of the sample.
fn report(failed: &[String]) {
    for line in failed {
        eprintln!("failure: {line}");
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn the_copies_of_a_binary_file_are_not_held_to_what_the_sample_got() {
    let mut bytes = vec![0x10, 0x80];
    bytes.resize(96, 0);
    let base = outcome_of_bytes(Cmd::EagleCheck, "lbr", &bytes);
    let policy = policy_for(Policy::Lossy, &bytes, &base);
    for variant in ALL {
        let got = outcome_of_bytes(Cmd::EagleCheck, "lbr", &mutate(&bytes, variant));
        assert_eq!(judge(policy, variant, Some(&base), &got), None);
    }
}

#[test]
fn a_mark_and_other_line_ends_do_not_recode_a_sample_that_is_not_utf8() {
    assert_eq!(mutate(b"a\xe9\nb\r\n", Variant::Crlf), b"a\xe9\r\nb\r\n");
    assert_eq!(mutate(b"\xe9", Variant::BomUtf8), b"\xef\xbb\xbf\xe9");
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn the_samples_of_the_private_folders_get_the_ten_copies() {
    let Some(root) = root_or_skip("the_samples_of_the_private_folders_get_the_ten_copies") else {
        return;
    };
    quiet_panics();
    let mut failed = Vec::new();
    let mut samples = 0usize;
    let mut unreadable = 0usize;
    for folder in SAMPLE_FOLDERS {
        for ext in SAMPLE_EXTENSIONS {
            let commands = routes(folder, ext);
            if commands.is_empty() {
                continue;
            }
            let mut taken = 0usize;
            for path in files_in(&root, folder, ext) {
                if taken >= SAMPLES_PER_FOLDER {
                    break;
                }
                let Ok(bytes) = std::fs::read(&path) else {
                    unreadable += 1;
                    continue;
                };
                if bytes.len() > MAX_BYTES {
                    continue;
                }
                taken += 1;
                samples += 1;
                for (cmd, policy) in &commands {
                    let base = outcome_of_bytes(*cmd, ext, &bytes);
                    if matches!(base, Outcome::Panic | Outcome::Slow) {
                        failed.push(format!(
                            "sample: {cmd:?}: {} ({})",
                            base.shown(),
                            short_hash(&bytes)
                        ));
                    }
                    let policy = policy_for(*policy, &bytes, &base);
                    for variant in ALL {
                        let got = outcome_of_bytes(*cmd, ext, &mutate(&bytes, variant));
                        if let Some(why) = judge(policy, variant, Some(&base), &got) {
                            failed.push(label(variant, &format!("{cmd:?}: {why}"), &bytes));
                        }
                    }
                }
            }
        }
    }
    eprintln!("{samples} samples, {} failures", failed.len());
    report(&failed);
    require_samples(
        "the_samples_of_the_private_folders_get_the_ten_copies",
        samples,
        unreadable,
    );
}

/// The variant that the name of a damaged file made beforehand says: the word after the last `__` of its stem.
fn variant_of(path: &Path) -> Option<Variant> {
    let stem = path.file_stem()?.to_str()?;
    let (_, word) = stem.rsplit_once("__")?;
    Variant::from_name(word)
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn the_damaged_files_made_beforehand_are_refused_or_read_and_nothing_panics() {
    let Some(root) =
        root_or_skip("the_damaged_files_made_beforehand_are_refused_or_read_and_nothing_panics")
    else {
        return;
    };
    quiet_panics();
    let mut failed = Vec::new();
    let mut files = 0usize;
    let mut unreadable = 0usize;
    for ext in GENERATED_EXTENSIONS {
        // the sample a file was made from is not at hand and the folder does not say what kind it was: a `.sch` is one of EAGLE or of KiCad 4 and 5, so both readers are given it
        let mut commands = routes("eagle", ext);
        for item in routes("kicad", ext) {
            if !commands.contains(&item) {
                commands.push(item);
            }
        }
        let mut taken = 0usize;
        for path in files_in(&root, &format!("rechazo_generados/{ext}"), ext) {
            if taken >= GENERATED_PER_EXTENSION {
                break;
            }
            let Some(variant) = variant_of(&path) else {
                continue;
            };
            let Ok(bytes) = std::fs::read(&path) else {
                unreadable += 1;
                continue;
            };
            if bytes.len() > MAX_BYTES {
                continue;
            }
            taken += 1;
            files += 1;
            for (cmd, _) in &commands {
                // only what every reader is held to: no panic, an empty file and UTF-16 refused
                let got = outcome_of_bytes(*cmd, ext, &bytes);
                if let Some(why) = judge(Policy::Lossy, variant, None, &got) {
                    failed.push(label(variant, &format!("{cmd:?}: {why}"), &bytes));
                }
            }
        }
    }
    eprintln!(
        "{files} damaged files made beforehand, {} failures",
        failed.len()
    );
    report(&failed);
    require_samples(
        "the_damaged_files_made_beforehand_are_refused_or_read_and_nothing_panics",
        files,
        unreadable,
    );
}

/// The largest sample whose rate is measured, in bytes (the libraries of EAGLE can be large).
const RATE_MAX_BYTES: u64 = 64 * 1024 * 1024;

/// The most samples of a folder and an extension whose rate is measured.
const RATE_SAMPLES_PER_FOLDER: usize = 400;

/// One row of the table of rates: how a command read the samples of one folder and extension.
#[derive(Default)]
struct Rate {
    samples: usize,
    read: usize,
    read_with_findings: usize,
    refused: std::collections::BTreeMap<String, usize>,
    panics: usize,
    slow: usize,
    largest: u64,
    millis: u128,
}

impl Rate {
    /// The row as it is printed: counts, percentages and codes, never a name, a path or a hash.
    fn row(&self, folder: &str, ext: &str, cmd: Cmd) -> String {
        let percent = |n: usize| {
            if self.samples == 0 {
                0.0
            } else {
                100.0 * n as f64 / self.samples as f64
            }
        };
        let refused: usize = self.refused.values().sum();
        let codes: Vec<String> = self
            .refused
            .iter()
            .map(|(c, n)| format!("{c}={n}"))
            .collect();
        format!(
            "RATE {folder}/{ext} {cmd:?} samples={} L0={:.1}% (clean {} with findings {}) refused={refused} [{}] panics={} slow={} largest_bytes={} millis={}",
            self.samples,
            percent(self.read + self.read_with_findings),
            self.read,
            self.read_with_findings,
            codes.join(" "),
            self.panics,
            self.slow,
            self.largest,
            self.millis
        )
    }
}

#[test]
#[ignore = "needs EH3D_CORPUS"]
fn the_rates_of_reading_the_samples_by_folder_extension_and_command() {
    let Some(root) =
        root_or_skip("the_rates_of_reading_the_samples_by_folder_extension_and_command")
    else {
        return;
    };
    quiet_panics();
    let mut rows = Vec::new();
    let mut samples = 0usize;
    let mut unreadable = 0usize;
    let mut panics = 0usize;
    let mut too_big = 0usize;
    for folder in SAMPLE_FOLDERS {
        for ext in SAMPLE_EXTENSIONS {
            let commands = routes(folder, ext);
            if commands.is_empty() {
                continue;
            }
            let paths = files_in(&root, folder, ext);
            for (cmd, _) in &commands {
                let mut rate = Rate::default();
                for path in paths.iter().take(RATE_SAMPLES_PER_FOLDER) {
                    let size = std::fs::metadata(path).map_or(u64::MAX, |m| m.len());
                    if size > RATE_MAX_BYTES {
                        too_big += 1;
                        continue;
                    }
                    let Ok(bytes) = std::fs::read(path) else {
                        unreadable += 1;
                        continue;
                    };
                    let started = std::time::Instant::now();
                    let got = outcome_of_bytes(*cmd, ext, &bytes);
                    rate.millis += started.elapsed().as_millis();
                    rate.samples += 1;
                    rate.largest = rate.largest.max(size);
                    match got {
                        Outcome::Read(0) => rate.read += 1,
                        Outcome::Read(_) => rate.read_with_findings += 1,
                        Outcome::Refused(code) => *rate.refused.entry(code).or_default() += 1,
                        Outcome::Panic => rate.panics += 1,
                        Outcome::Slow => rate.slow += 1,
                    }
                }
                if rate.samples > 0 {
                    samples += rate.samples;
                    panics += rate.panics;
                    rows.push(rate.row(folder, ext, *cmd));
                }
            }
        }
    }
    // the table of rates: counts only, so that the log can be kept (there is no threshold: the aim is the most that can be read, and each refusal is looked at by its code)
    for row in &rows {
        println!("{row}");
    }
    println!("RATE-SKIPPED larger than the limit: {too_big}");
    assert_eq!(panics, 0, "a sample made a command panic");
    require_samples(
        "the_rates_of_reading_the_samples_by_folder_extension_and_command",
        samples,
        unreadable,
    );
}

/// The row of a table of rates holds counts and codes only.
#[test]
fn a_row_of_the_table_of_rates_holds_no_name() {
    let mut rate = Rate {
        samples: 4,
        read: 2,
        read_with_findings: 1,
        largest: 1234,
        ..Rate::default()
    };
    rate.refused.insert("PHOENIX-IO-006".to_owned(), 1);
    let row = rate.row("kicad", "kicad_pcb", Cmd::KicadRead);
    assert_eq!(
        row,
        "RATE kicad/kicad_pcb KicadRead samples=4 L0=75.0% (clean 2 with findings 1) refused=1 [PHOENIX-IO-006=1] panics=0 slow=0 largest_bytes=1234 millis=0"
    );
    assert!(Rate::default()
        .row("a", "b", Cmd::EagleCheck)
        .contains("L0=0.0%"));
}
