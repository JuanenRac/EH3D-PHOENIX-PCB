// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/no_network.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The program opens no network connection and starts no other program, except where this file
//! says so. The test reads the source of every crate of the workspace and fails on a use of the
//! network or of processes that the list below does not allow, and on an allowance that nothing
//! uses any more; it also reads `Cargo.lock` and fails on a library of networking. The one TLS
//! library allowed is the one of the client of the suite (rustls with ring, at fixed versions).
//!
//! The words are built from pieces so that this file does not contain them.

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// What is searched for in the source.
fn words() -> Vec<String> {
    vec![
        concat!("std", "::net").to_owned(),
        concat!("Tcp", "Stream").to_owned(),
        concat!("Tcp", "Listener").to_owned(),
        concat!("Udp", "Socket").to_owned(),
        concat!("Command", "::new").to_owned(),
        concat!("std", "::process").to_owned(),
        concat!("req", "west").to_owned(),
        concat!("u", "req").to_owned(),
        concat!("hyp", "er::").to_owned(),
        concat!("cu", "rl::").to_owned(),
        concat!("lib", "curl").to_owned(),
    ]
}

/// The allowances: the file, the word and why. Nothing else may use the word.
fn allowed() -> Vec<(String, String, &'static str)> {
    let process = concat!("std", "::process").to_owned();
    let command = concat!("Command", "::new").to_owned();
    let mut list = vec![
        (
            "crates/eh3d-phoenix-route/src/autorouter.rs".to_owned(),
            process.clone(),
            "the adapter of an external autorouter: off by default, needs enabled = true and --execute, starts the program directly with an empty environment and opens no connection",
        ),
        (
            "crates/eh3d-phoenix-route/src/autorouter.rs".to_owned(),
            command.clone(),
            "the same adapter: the only place that starts a program",
        ),
        (
            "crates/eh3d-phoenix-route/tests/autoroute.rs".to_owned(),
            process.clone(),
            "the tests of the same adapter: the test binary is the program that it starts",
        ),
        (
            "crates/eh3d-phoenix-route/tests/autoroute.rs".to_owned(),
            command.clone(),
            "the same tests: the program that is started tries to start another one, which a confined run refuses",
        ),
        (
            "crates/eh3d-phoenix-cli/src/main.rs".to_owned(),
            process.clone(),
            "ends the program with its exit code",
        ),
        (
            "crates/eh3d-phoenix-cli/src/corpus.rs".to_owned(),
            process.clone(),
            "the number of the process in the name of a temporary folder of a test",
        ),
        (
            "crates/eh3d-phoenix-altium/examples/pcbdoc.rs".to_owned(),
            process.clone(),
            "the example program of the Altium reader ends with its exit code",
        ),
        (
            "crates/eh3d-phoenix-project/tests/project.rs".to_owned(),
            process.clone(),
            "the number of the process in the name of a temporary folder of a test",
        ),
        (
            "crates/eh3d-phoenix-sim/src/include.rs".to_owned(),
            process.clone(),
            "the number of the process in the name of a temporary folder of a test",
        ),
        (
            "crates/eh3d-phoenix-sim/src/output.rs".to_owned(),
            process.clone(),
            "the number of the process in the name of a temporary folder of a test",
        ),
        (
            "crates/eh3d-phoenix-server/src/settings.rs".to_owned(),
            process.clone(),
            "the number of the process in the name of a temporary folder of a test",
        ),
        (
            "crates/eh3d-phoenix-viewer/src/session.rs".to_owned(),
            process.clone(),
            "the number of the process in the name of the part file written beside a saved file before it is renamed over it",
        ),
        (
            "crates/eh3d-phoenix-ulp/src/eval/io.rs".to_owned(),
            process.clone(),
            "the number of the process in the name of the file written beside an output file of a user program before it is renamed over it",
        ),
        (
            "crates/eh3d-phoenix-sim/src/schgen.rs".to_owned(),
            process,
            "the number of the process in the name of a temporary folder of a test",
        ),
    ];
    // the comparison of the simulator starts an ngspice that the person has installed, only when
    // the settings allow it (`ngspice_allowed`, false as shipped) and the command asks for it
    for word in [concat!("std", "::process"), concat!("Command", "::new")] {
        list.push((
            "crates/eh3d-phoenix-sim/src/ngspice.rs".to_owned(),
            word.to_owned(),
            "the comparison of the simulator (`phoenix sim --compare-ngspice`) starts the installed ngspice directly, with no shell, on a deck written by this program in a private folder and with a time limit, only when the settings allow it; this program opens no connection",
        ));
    }
    // the sandbox of the user programs starts this same program, and no other, as a child with an
    // empty environment and a private folder; its tests start the program that was built
    for word in [concat!("std", "::process"), concat!("Command", "::new")] {
        for file in [
            "crates/eh3d-phoenix-cli/src/ulp_sandbox.rs",
            "crates/eh3d-phoenix-cli/tests/ulp_sandbox.rs",
        ] {
            list.push((
                file.to_owned(),
                word.to_owned(),
                "the sandbox of the user programs (`phoenix ulp run --sandbox`) starts this same program as a child with an empty environment, a private folder and a time limit, and opens no connection; its tests start the program that was built",
            ));
        }
    }
    // the bridge of the bounded assistance starts the one program that the person names in the
    // settings, only for an operation confirmed with its code and only when the provider of the
    // settings is `command` (it is `off` unless the person changes it); this program opens no
    // connection in it; its tests start the program that was built, as that bridge
    for word in [concat!("std", "::process"), concat!("Command", "::new")] {
        for file in [
            "crates/eh3d-phoenix-cli/src/ai_bridge.rs",
            "crates/eh3d-phoenix-cli/tests/ai.rs",
        ] {
            list.push((
                file.to_owned(),
                word.to_owned(),
                "the bridge of the bounded assistance (`phoenix ai ask`) starts the program named in the settings with an empty environment, a time limit and a limit of the reply, off unless the settings say so and the operation is confirmed; this program opens no connection; its tests start the program that was built as that bridge",
            ));
        }
    }
    // the crate that sets the limits of the system on that child holds its handle and, in its
    // test, starts a short program of the system to put under the limits
    for word in [concat!("std", "::process"), concat!("Command", "::new")] {
        list.push((
            "crates/eh3d-phoenix-jail/src/lib.rs".to_owned(),
            word.to_owned(),
            "the limits of the system on the child of the sandbox of the user programs; its test starts a short program of the system to put under them, and nothing opens a connection",
        ));
    }
    // the same crate: its test tries to open one connection, from a child that has put the limits
    // on itself, to check that the system refuses it
    for word in [concat!("std", "::net"), concat!("Tcp", "Stream")] {
        list.push((
            "crates/eh3d-phoenix-jail/src/lib.rs".to_owned(),
            word.to_owned(),
            "the test of the limits of the system on Linux tries one connection to the local machine from a child under them and expects the system to refuse it; nothing else opens a connection",
        ));
    }
    // the window of all the commands runs this same program, and no other, when the person opens
    // it or asks to run a command
    for word in [concat!("std", "::process"), concat!("Command", "::new")] {
        list.push((
            "crates/eh3d-phoenix-viewer/src/gui/toolbox.rs".to_owned(),
            word.to_owned(),
            "the window of all the commands starts the program that is running, only when its name is phoenix, for its help and for the command the person runs",
        ));
    }
    // the tests of the server mode talk to a small server on the loopback address of this
    // computer; the program itself reaches the network only through the client of the suite,
    // which is not in this workspace, and only when the settings and the command both ask
    for file in [
        "crates/eh3d-phoenix-server/tests/loopback.rs",
        "crates/eh3d-phoenix-cli/tests/server.rs",
    ] {
        for word in [
            concat!("std", "::net"),
            concat!("Tcp", "Stream"),
            concat!("Tcp", "Listener"),
        ] {
            list.push((
                file.to_owned(),
                word.to_owned(),
                "a test that serves the routes of the work queue on the loopback address of this computer, so that the server mode is tried over a real connection and nothing leaves the computer",
            ));
        }
    }
    list
}

fn files_below(folder: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            files_below(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

fn relative(path: &Path) -> String {
    let base = root().canonicalize().unwrap();
    path.canonicalize()
        .unwrap()
        .strip_prefix(&base)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn no_source_file_opens_the_network_or_starts_a_program_outside_the_list() {
    let mut files = Vec::new();
    files_below(&root().join("crates"), &mut files);
    assert!(files.len() > 400, "{} files", files.len());
    let words = words();
    let allowed = allowed();
    let mut used: Vec<bool> = vec![false; allowed.len()];
    let mut problems = Vec::new();
    for path in &files {
        let name = relative(path);
        let text = fs::read_to_string(path).unwrap();
        for word in &words {
            if !text.contains(word.as_str()) {
                continue;
            }
            match allowed
                .iter()
                .position(|(file, w, _)| *file == name && w == word)
            {
                Some(i) => used[i] = true,
                None => problems.push(format!("{name}: {word}")),
            }
        }
    }
    assert!(problems.is_empty(), "not allowed: {problems:#?}");
    let stale: Vec<String> = allowed
        .iter()
        .zip(&used)
        .filter(|(_, used)| !**used)
        .map(|((file, word, _), _)| format!("{file}: {word}"))
        .collect();
    assert!(
        stale.is_empty(),
        "allowed and not used any more: {stale:#?}"
    );
}

#[test]
fn every_allowance_says_why() {
    for (file, word, why) in allowed() {
        assert!(why.len() > 20, "{file}: {word}");
        assert!(root().join(&file).is_file(), "{file}");
    }
}

#[test]
fn the_lock_file_holds_no_library_of_networking() {
    let lock = fs::read_to_string(root().join("Cargo.lock")).unwrap();
    let names: Vec<&str> = lock
        .lines()
        .filter_map(|l| l.strip_prefix("name = \""))
        .filter_map(|l| l.strip_suffix('"'))
        .collect();
    assert!(names.len() > 50, "{} packages", names.len());
    for banned in [
        "req\u{77}est",
        "u\u{72}eq",
        "hyp\u{65}r",
        "cu\u{72}l",
        "curl-sys",
        "tokio",
        "mio",
        "socket2",
        "h2",
        "openssl",
        "openssl-sys",
        "native-tls",
        "isahc",
        "attohttpc",
        "surf",
    ] {
        // the lock of the window lists the graphics backend that eframe can use instead of glow (wgpu) and the async runtime
        // that backend brings along; the window is built on glow and neither is compiled in
        let optional_backend =
            banned == "tokio" && names.contains(&"eframe") && names.contains(&"wgpu");
        if optional_backend {
            continue;
        }
        assert!(!names.contains(&banned), "{banned} is in Cargo.lock");
    }
}

/// The version of a package in `Cargo.lock`, when it is there once.
fn locked_versions(lock: &str, package: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut lines = lock.lines();
    let wanted = format!("name = \"{package}\"");
    while let Some(line) = lines.next() {
        if line == wanted {
            if let Some(v) = lines
                .next()
                .and_then(|l| l.strip_prefix("version = \""))
                .and_then(|l| l.strip_suffix('"'))
            {
                found.push(v.to_owned());
            }
        }
    }
    found
}

#[test]
fn the_only_tls_library_is_the_one_of_the_suite_at_its_fixed_version() {
    // the client of the suite reaches an https:// address with the certificate of the server
    // pinned: rustls with the ring backend, at the versions every other program of the suite
    // uses; no other TLS library and no other version may come in
    let lock = fs::read_to_string(root().join("Cargo.lock")).unwrap();
    assert_eq!(
        locked_versions(&lock, concat!("rust", "ls")),
        ["0.23.46"],
        "rustls"
    );
    assert_eq!(locked_versions(&lock, "ring"), ["0.17.14"], "ring");
    let manifest = fs::read_to_string(root().join("../EH3D-COMMON/crates/serverclient/Cargo.toml"));
    if let Ok(manifest) = manifest {
        // the client next to this repository fixes the same versions
        assert!(manifest.contains("version = \"=0.23.46\""), "rustls");
        assert!(manifest.contains("version = \"=0.17.14\""), "ring");
    }
}

#[test]
fn the_server_mode_sends_nothing_in_the_settings_that_ship() {
    let text = fs::read_to_string(root().join("config/server.cfg")).unwrap();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    for wanted in [
        "allow_network = false",
        "server_address =",
        "server_token =",
    ] {
        assert!(lines.contains(&wanted), "{wanted}");
    }
}

#[test]
fn the_autorouter_is_off_in_the_settings_that_ship() {
    let text = fs::read_to_string(root().join("config/autorouter.cfg")).unwrap();
    let enabled: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("enabled"))
        .collect();
    assert_eq!(enabled, ["enabled = false"]);
}
