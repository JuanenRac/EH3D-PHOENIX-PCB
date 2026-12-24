// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/odb_import.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `odb-import` on archives of ODB++ jobs written by the test itself, and the
//! refusals of files that are empty, cut, in another coding or damaged.

use std::fs;
use std::path::Path;

use eh3d_phoenix_cli::run;

fn command(args: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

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

fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (path, data) in files {
        out.extend(header(path, data.len(), b'0'));
        out.extend(*data);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.extend([0u8; 1024]);
    out
}

const MATRIX: &str = "STEP {\n COL=1\n NAME=pcb\n}\nLAYER {\n ROW=1\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=top\n POLARITY=POSITIVE\n}\nLAYER {\n ROW=2\n CONTEXT=BOARD\n TYPE=DIELECTRIC\n NAME=flex_core\n ADD_TYPE=PG_FLEX\n}\nLAYER {\n ROW=3\n CONTEXT=BOARD\n TYPE=MASK\n NAME=stiff\n ADD_TYPE=STIFFENER\n}\nLAYER {\n ROW=4\n CONTEXT=BOARD\n TYPE=DRILL\n NAME=drill\n}\nLAYER {\n ROW=5\n CONTEXT=BOARD\n TYPE=SILK_SCREEN\n NAME=silk\n}\n";

fn job_files() -> Vec<(&'static str, &'static [u8])> {
    vec![
        ("job/matrix/matrix", MATRIX.as_bytes()),
        ("job/misc/info", b"JOB_NAME=demo\nODB_VERSION_MAJOR=8\nODB_VERSION_MINOR=1\nODB_SOURCE=A tool\nUNITS=MM\n"),
        ("job/steps/pcb/stephdr", b"UNITS=MM\n"),
        (
            "job/steps/pcb/profile",
            b"UNITS=MM\nS P 0\nOB 0 0 I\nOS 40 0\nOS 40 20\nOS 0 20\nOE\nSE\n",
        ),
        (
            "job/steps/pcb/layers/top/features",
            b"UNITS=MM\n$0 r150\nL 1 1 5 1 0 P 0\nP 2 2 0 P 0 0\n",
        ),
        (
            "job/steps/pcb/layers/drill/features",
            b"UNITS=MM\n$0 r300\nP 3 3 0 P 0 0\n",
        ),
        (
            "job/steps/pcb/layers/drill/tools",
            b"UNITS=MM\nTOOLS {\n NUM=1\n TYPE=PLATED\n DRILL_SIZE=300\n}\n",
        ),
        ("job/steps/pcb/layers/silk/features", b"UNITS=MM\nQ nonsense\n"),
        (
            "job/steps/pcb/zones",
            b"UNITS=MM\nZONE rigid\nLYR 1 4\nS P 0\nOB 0 0 I\nOS 20 0\nOS 20 20\nOE\nSE\nZONE flex\nLYR 2 3\nS P 0\nOB 20 0 I\nOS 40 0\nOS 40 20\nOE\nSE\n",
        ),
    ]
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> String {
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn a_job_is_reported_as_text_with_its_layers_zones_and_findings() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "demo.tar", &tar(&job_files()));
    let (code, text, err) = command(&["odb-import", path.as_str()]);
    assert_eq!(code, 1, "{err}");
    assert!(
        text.contains("job demo: ODB++ 8.1, A tool, units mm"),
        "{text}"
    );
    assert!(text.contains("step pcb of pcb, rigid-flex"), "{text}");
    assert!(text.contains("layers 5:"), "{text}");
    assert!(text.contains("1 lines, 1 pads"), "{text}");
    assert!(text.contains("flex_core dielectric (pg_flex)"), "{text}");
    assert!(text.contains("stiff mask (stiffener)"), "{text}");
    assert!(text.contains("1 holes, 0 slots, 1 tools"), "{text}");
    assert!(
        text.contains("profile: 1 contours, 40.000 by 20.000 mm"),
        "{text}"
    );
    assert!(
        text.contains("zone flex (2 layers: flex_core, stiff)"),
        "{text}"
    );
    assert!(text.contains("findings 1:"), "{text}");
    assert!(
        text.contains("steps/pcb/layers/silk/features: PHOENIX-GBR-020"),
        "{text}"
    );
}

#[test]
fn the_json_summary_has_the_schema_and_the_parts_of_the_job() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "demo.tar", &tar(&job_files()));
    let (code, text, _) = command(&["odb-import", "--json", path.as_str()]);
    assert_eq!(code, 1);
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["schema"], "phoenix-odb-import/1");
    assert_eq!(v["job"]["name"], "demo");
    assert_eq!(v["job"]["version"], "8.1");
    assert_eq!(v["job"]["units"], "mm");
    assert_eq!(v["job"]["step"], "pcb");
    assert_eq!(v["job"]["rigid_flex"], true);
    assert_eq!(v["layers"].as_array().unwrap().len(), 5);
    assert_eq!(v["layers"][2]["kind"], "mask");
    assert_eq!(v["layers"][2]["add_type"], "stiffener");
    assert_eq!(v["layers"][3]["holes"], 1);
    assert_eq!(v["layers"][3]["tools"], 1);
    assert_eq!(v["profile"]["bounds_mm"][2], 40.0);
    assert_eq!(v["zones"].as_array().unwrap().len(), 2);
    assert_eq!(v["zones"][1]["kind"], "flex");
    assert_eq!(v["findings"][0]["code"], "PHOENIX-GBR-020");
    assert_eq!(v["findings"][0]["path"], "steps/pcb/layers/silk/features");
}

#[test]
fn a_job_with_no_bad_file_gives_exit_0_and_the_messages_follow_the_language() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = job_files();
    files.retain(|(p, _)| !p.ends_with("silk/features"));
    let path = write(dir.path(), "ok.tar", &tar(&files));
    let (code, text, err) = command(&["odb-import", path.as_str()]);
    assert_eq!(code, 0, "{err}");
    assert!(text.contains("findings 0:"), "{text}");
    let bad = write(dir.path(), "demo.tar", &tar(&job_files()));
    let (_, es, _) = command(&["odb-import", "--lang", "es", bad.as_str()]);
    assert!(es.contains("El archivo ODB++ no es válido"), "{es}");
}

#[test]
fn a_step_can_be_chosen_and_the_summary_written_to_a_new_file_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "demo.tar", &tar(&job_files()));
    let (code, _, err) = command(&["odb-import", "--step", "nope", path.as_str()]);
    assert_eq!(code, 1);
    assert!(
        err.contains("PHOENIX-GBR-020") && err.contains("nope"),
        "{err}"
    );
    let out = dir.path().join("summary.json");
    let out = out.to_string_lossy().into_owned();
    let (code, _, err) = command(&["odb-import", "--out", out.as_str(), path.as_str()]);
    assert_eq!(code, 1, "{err}");
    let written: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(written["job"]["name"], "demo");
    let (code, _, err) = command(&["odb-import", "--out", out.as_str(), path.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-GBR-018"), "{err}");
    let (code, _, err) = command(&["odb-import", "--out", path.as_str(), path.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("is one of the inputs"), "{err}");
}

#[test]
fn the_arguments_and_the_files_that_are_not_usable_are_exit_2() {
    let dir = tempfile::tempdir().unwrap();
    let (code, _, err) = command(&["odb-import"]);
    assert_eq!(code, 2);
    assert!(err.contains("phoenix odb-import"), "{err}");
    let (code, _, err) = command(&["odb-import", "--nope", "a"]);
    assert_eq!(code, 2);
    assert!(err.contains("PHOENIX-GBR-018"), "{err}");
    let missing = dir
        .path()
        .join("missing.tgz")
        .to_string_lossy()
        .into_owned();
    let (code, _, err) = command(&["odb-import", missing.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-GBR-015"), "{err}");
    let folder = dir.path().to_string_lossy().into_owned();
    let (code, _, err) = command(&["odb-import", folder.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-GBR-015"), "{err}");
    let (code, _, err) = command(&["odb-import", "a.tgz", "b.tgz"]);
    assert_eq!(code, 2);
    assert!(err.contains("one archive"), "{err}");
}

#[test]
fn archives_that_are_empty_cut_damaged_or_not_archives_are_refused_without_a_panic() {
    let dir = tempfile::tempdir().unwrap();
    let good = tar(&job_files());
    let mut cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty.tgz", Vec::new()),
        ("zeros.tar", vec![0u8; 2048]),
        ("text.tgz", b"this is not an archive at all".to_vec()),
        ("cut.tar", good[..1500].to_vec()),
        ("gz.tgz", vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff]),
        ("zip.zip", b"PK\x03\x04 and nothing else".to_vec()),
        ("bz2.tar", b"BZh91AY&SY".to_vec()),
    ];
    let mut flipped = good.clone();
    flipped[10] ^= 0xff;
    cases.push(("flipped.tar", flipped));
    for (name, bytes) in &cases {
        let path = write(dir.path(), name, bytes);
        let (code, text, err) = command(&["odb-import", path.as_str()]);
        assert_eq!(code, 1, "{name}: {text}{err}");
        assert!(err.contains("error PHOENIX-GBR-"), "{name}: {err}");
    }
}

#[test]
fn a_matrix_in_another_coding_or_with_a_mark_or_a_nul_is_refused_or_read_by_the_rules() {
    let dir = tempfile::tempdir().unwrap();
    let with = |matrix: &[u8]| {
        let mut files: Vec<(&str, &[u8])> = job_files();
        files[0] = ("job/matrix/matrix", matrix);
        tar(&files)
    };
    let mut utf16 = vec![0xff, 0xfe];
    for unit in MATRIX.encode_utf16() {
        utf16.extend(unit.to_le_bytes());
    }
    let mut latin1 = MATRIX.as_bytes().to_vec();
    latin1.splice(0..0, *b"# caf\xe9\n");
    let mut nul = MATRIX.as_bytes().to_vec();
    nul.insert(10, 0);
    for (name, matrix, word) in [
        ("utf16.tar", utf16, "UTF-16"),
        ("latin1.tar", latin1, "UTF-8"),
        ("nul.tar", nul, "control"),
    ] {
        let path = write(dir.path(), name, &with(&matrix));
        let (code, _, err) = command(&["odb-import", path.as_str()]);
        assert_eq!(code, 1, "{name}");
        assert!(
            err.contains("PHOENIX-GBR-020") && err.contains(word),
            "{name}: {err}"
        );
    }
    let mut marked = vec![0xef, 0xbb, 0xbf];
    marked.extend(MATRIX.as_bytes());
    let path = write(dir.path(), "bom.tar", &with(&marked));
    let (code, text, err) = command(&["odb-import", path.as_str()]);
    assert_eq!(code, 1, "{err}");
    assert!(text.contains("layers 5:"), "{text}");
}

/// A file as the Unix `compress` tool writes it, for short data: 9-bit codes, block mode, no
/// table clear and no width change (the data is shorter than the table of 9 bits).
fn compress(data: &[u8]) -> Vec<u8> {
    let mut table: std::collections::HashMap<(u16, u8), u16> = std::collections::HashMap::new();
    let mut next = 257u16;
    let mut codes: Vec<u16> = Vec::new();
    let mut entry = u16::from(data[0]);
    for &byte in &data[1..] {
        if let Some(&n) = table.get(&(entry, byte)) {
            entry = n;
        } else {
            codes.push(entry);
            table.insert((entry, byte), next);
            next += 1;
            entry = u16::from(byte);
        }
    }
    codes.push(entry);
    assert!(next < 511, "the sample is too long for 9-bit codes");
    let mut out = vec![0x1f, 0x9d, 0x90];
    let mut bits = 0u32;
    let mut count = 0u32;
    for code in codes {
        bits |= u32::from(code) << count;
        count += 9;
        while count >= 8 {
            out.push((bits & 0xff) as u8);
            bits >>= 8;
            count -= 8;
        }
    }
    if count > 0 {
        out.push((bits & 0xff) as u8);
    }
    out
}

fn packed_job() -> Vec<u8> {
    let mut files: Vec<(&str, Vec<u8>)> = job_files()
        .into_iter()
        .filter(|(p, _)| *p != "job/steps/pcb/layers/silk/features")
        .map(|(p, d)| (p, d.to_vec()))
        .collect();
    files.push((
        "job/steps/pcb/layers/silk/features.Z",
        compress(b"UNITS=MM\n$0 r100\nL 0 0 5 0 0 P 0\nL 0 1 5 1 0 P 0\nP 2 2 0 P 0 0\n"),
    ));
    let mut out = Vec::new();
    for (path, data) in &files {
        out.extend(header(path, data.len(), b'0'));
        out.extend(data);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.extend([0u8; 1024]);
    out
}

#[test]
fn a_features_file_packed_with_compress_is_read_and_reported() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "packed.tar", &packed_job());
    let (code, text, err) = command(&["odb-import", path.as_str()]);
    assert_eq!(code, 0, "{err}\n{text}");
    assert!(
        text.contains("unpacked from .Z: steps/pcb/layers/silk/features.Z"),
        "{text}"
    );
    assert!(text.contains("2 lines, 1 pads"), "{text}");
    assert!(text.contains("findings 0:"), "{text}");
    let (code, json, _) = command(&["odb-import", "--json", path.as_str()]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["unpacked"][0], "steps/pcb/layers/silk/features.Z");
    assert_eq!(v["findings"].as_array().unwrap().len(), 0);
}

#[test]
fn the_size_a_packed_file_may_unpack_to_comes_from_the_settings_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "packed.tar", &packed_job());
    let config = write(dir.path(), "limits.cfg", b"odb_z_max_output_bytes = 20\n");
    let (code, json, err) = command(&[
        "odb-import",
        "--json",
        "--config",
        config.as_str(),
        path.as_str(),
    ]);
    assert_eq!(code, 1, "{err}");
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["findings"][0]["code"], "PHOENIX-GBR-003");
    assert_eq!(v["findings"][0]["path"], "steps/pcb/layers/silk/features.Z");
    assert_eq!(v["unpacked"].as_array().unwrap().len(), 0);
    let bad = write(dir.path(), "bad.cfg", b"odb_z_max_output_bytes = 0\n");
    let (code, _, err) = command(&["odb-import", "--config", bad.as_str(), path.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-GBR-"), "{err}");
    let (code, _, _) = command(&["odb-import", "--config", "nope.cfg", path.as_str()]);
    assert_eq!(code, 1);
}

const CLEAN_MATRIX: &str = "STEP {\n COL=1\n NAME=pcb\n}\nLAYER {\n ROW=1\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=top\n}\nLAYER {\n ROW=2\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=bottom\n}\n";

const CLEAN_PROFILE: &[u8] =
    b"UNITS=MM\nS P 0\nOB 0 0 I\nOS 40 0\nOS 40 20\nOS 0 20\nOS 0 0\nOE\nSE\n";

/// A job that the conversion into a board takes whole: two copper layers, a profile and a track
/// on each layer.
fn clean_files() -> Vec<(&'static str, &'static [u8])> {
    vec![
        ("job/matrix/matrix", CLEAN_MATRIX.as_bytes()),
        ("job/steps/pcb/stephdr", b"UNITS=MM\n"),
        ("job/steps/pcb/profile", CLEAN_PROFILE),
        (
            "job/steps/pcb/layers/top/features",
            b"UNITS=MM\n$0 r150\nL 1 1 5 1 0 P 0\n",
        ),
        (
            "job/steps/pcb/layers/bottom/features",
            b"UNITS=MM\n$0 r150\nL 2 2 6 2 0 P 0\n",
        ),
    ]
}

#[test]
fn a_whole_job_is_written_as_a_board_and_the_exit_is_0() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "clean.tar", &tar(&clean_files()));
    let board = dir.path().join("board.json").to_string_lossy().into_owned();
    let (code, text, err) = command(&["odb-import", "--to-board", board.as_str(), path.as_str()]);
    assert_eq!(code, 0, "{err}\n{text}");
    assert!(text.contains("board written to"), "{text}");
    assert!(text.contains("2 layers (2 copper)"), "{text}");
    assert!(text.contains("2 tracks"), "{text}");
    assert!(text.contains("board notes 0:"), "{text}");
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&board).unwrap()).unwrap();
    assert_eq!(v["name"], "pcb");
    assert_eq!(v["outline"].as_array().unwrap().len(), 4);
    assert_eq!(v["tracks"].as_object().unwrap().len(), 2);
    assert_eq!(v["copper_stack"].as_array().unwrap().len(), 2);
    // the same archive gives the same bytes
    let again = dir.path().join("again.json").to_string_lossy().into_owned();
    let (code, _, _) = command(&["odb-import", "--to-board", again.as_str(), path.as_str()]);
    assert_eq!(code, 0);
    assert_eq!(fs::read(&board).unwrap(), fs::read(&again).unwrap());
}

#[test]
fn the_json_summary_carries_the_counts_and_the_notes_of_the_board() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "clean.tar", &tar(&clean_files()));
    let board = dir.path().join("board.json").to_string_lossy().into_owned();
    let (code, text, err) = command(&[
        "odb-import",
        "--json",
        "--to-board",
        board.as_str(),
        path.as_str(),
    ]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["board"]["schema"], "phoenix-odb-to-board/1");
    assert_eq!(v["board"]["written"], board.as_str());
    assert_eq!(v["board"]["partial"], false);
    assert_eq!(v["board"]["counts"]["tracks"], 2);
    assert_eq!(v["board"]["counts"]["copper_layers"], 2);
    // no pad of the job is on a net, so no copper takes one and nothing is a short circuit
    assert_eq!(v["board"]["counts"]["tracks_on_nets"], 0);
    assert_eq!(v["board"]["counts"]["vias_on_nets"], 0);
    assert_eq!(v["board"]["counts"]["zones_on_nets"], 0);
    assert_eq!(v["board"]["counts"]["net_conflicts"], 0);
    assert!(v["board"]["notes"].as_array().unwrap().is_empty());
}

#[test]
fn what_is_left_out_of_the_board_is_listed_and_the_exit_is_1() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "demo.tar", &tar(&job_files()));
    let board = dir.path().join("board.json").to_string_lossy().into_owned();
    let (code, text, err) = command(&[
        "odb-import",
        "--lang",
        "es",
        "--to-board",
        board.as_str(),
        path.as_str(),
    ]);
    assert_eq!(code, 1, "{err}");
    assert!(board_exists(&board));
    assert!(text.contains("PHOENIX-GBR-024"), "{text}");
    assert!(
        text.contains("Una parte del trabajo ODB++ no pasó a la placa"),
        "{text}"
    );
    assert!(text.contains("a zone of a rigid-flex job"), "{text}");
    // the pad of the copper layer belongs to no component: a part of its own
    assert!(text.contains("2 components with"), "{text}");
    let v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&board).unwrap()).unwrap();
    assert_eq!(v["components"].as_object().unwrap().len(), 2);
}

fn board_exists(path: &str) -> bool {
    Path::new(path).is_file()
}

#[test]
fn a_job_that_cannot_be_a_board_writes_nothing_and_is_exit_2() {
    let dir = tempfile::tempdir().unwrap();
    let board = dir.path().join("board.json").to_string_lossy().into_owned();
    let summary = dir
        .path()
        .join("summary.json")
        .to_string_lossy()
        .into_owned();
    // no profile
    let mut files = clean_files();
    files.retain(|(p, _)| !p.ends_with("/profile"));
    let path = write(dir.path(), "noprofile.tar", &tar(&files));
    let args = [
        "odb-import",
        "--to-board",
        board.as_str(),
        "--out",
        summary.as_str(),
        path.as_str(),
    ];
    let (code, _, err) = command(&args);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-GBR-023"), "{err}");
    assert!(!board_exists(&board) && !board_exists(&summary));
    // a coordinate that is not a number leaves the profile out
    let mut files = clean_files();
    for (p, text) in &mut files {
        if p.ends_with("/profile") {
            *text = &b"UNITS=MM\nS P 0\nOB 0 0 I\nOS nan 0\nOS 40 20\nOE\nSE\n"[..];
        }
    }
    let path = write(dir.path(), "nan.tar", &tar(&files));
    let (code, _, err) = command(&["odb-import", "--to-board", board.as_str(), path.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-GBR-023"), "{err}");
    assert!(!board_exists(&board));
    // a symbol that has no shape in the board
    let mut files = clean_files();
    for (p, text) in &mut files {
        if p.ends_with("top/features") {
            *text = &b"UNITS=MM\n$0 hex120\nL 1 1 5 1 0 P 0\n"[..];
        }
    }
    let path = write(dir.path(), "symbol.tar", &tar(&files));
    let (code, _, err) = command(&["odb-import", "--to-board", board.as_str(), path.as_str()]);
    assert_eq!(code, 1);
    assert!(
        err.contains("PHOENIX-GBR-021") && err.contains("hex120"),
        "{err}"
    );
    // the refusal is an error of the command, not the list of approximated pads of the window
    let shown = eh3d_phoenix_viewer::command_notices::notices_of(&err);
    assert!(shown.is_empty(), "{shown:?}");
    assert!(!board_exists(&board));
    // the limits of the settings file
    let config = write(dir.path(), "limits.cfg", b"odb_board_max_features = 1\n");
    let path = write(dir.path(), "clean.tar", &tar(&clean_files()));
    let (code, _, err) = command(&[
        "odb-import",
        "--config",
        config.as_str(),
        "--to-board",
        board.as_str(),
        path.as_str(),
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-GBR-003"), "{err}");
    assert!(!board_exists(&board));
    // a symbol that has no shape is skipped when the settings say so
    let config = write(
        dir.path(),
        "lenient.cfg",
        b"odb_board_skip_unknown_symbols = true\n",
    );
    let path = write(dir.path(), "symbol.tar", &tar(&files));
    let (code, text, err) = command(&[
        "odb-import",
        "--config",
        config.as_str(),
        "--to-board",
        board.as_str(),
        path.as_str(),
    ]);
    assert_eq!(code, 3, "{err}");
    assert!(
        text.contains("a symbol that has no shape in the board: 1"),
        "{text}"
    );
    assert!(board_exists(&board));
}

#[test]
fn a_board_is_never_written_over_a_file_or_over_the_archive() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "clean.tar", &tar(&clean_files()));
    let existing = write(dir.path(), "board.json", b"keep");
    let (code, _, err) = command(&["odb-import", "--to-board", existing.as_str(), path.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-GBR-018"), "{err}");
    assert_eq!(fs::read(&existing).unwrap(), b"keep");
    let (code, _, err) = command(&["odb-import", "--to-board", path.as_str(), path.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("is one of the inputs"), "{err}");
    // the summary and the board are two files
    let (code, _, err) = command(&[
        "odb-import",
        "--out",
        existing.as_str(),
        "--to-board",
        existing.as_str(),
        path.as_str(),
    ]);
    assert_eq!(code, 2);
    assert!(err.contains("PHOENIX-GBR-018"), "{err}");
    // an existing summary stops the job before the board is written
    let fresh = dir.path().join("fresh.json").to_string_lossy().into_owned();
    let (code, _, err) = command(&[
        "odb-import",
        "--out",
        existing.as_str(),
        "--to-board",
        fresh.as_str(),
        path.as_str(),
    ]);
    assert_eq!(code, 1, "{err}");
    assert!(!board_exists(&fresh));
}
