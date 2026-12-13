// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-altium/examples/pcbdoc.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Reads a `.PcbDoc`, says what it found and, with a second path, writes the board as JSON:
//! `cargo run -p eh3d-phoenix-altium --example pcbdoc -- board.PcbDoc [board.json]`.

use std::process::ExitCode;

use eh3d_phoenix_altium::{read_pcbdoc, Limits};

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(input) = args.next() else {
        eprintln!("use: pcbdoc FILE.PcbDoc [BOARD.json]");
        return ExitCode::from(1);
    };
    let output = args.next();
    let bytes = match std::fs::read(&input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{input}: {e}");
            return ExitCode::from(1);
        }
    };
    let import = match read_pcbdoc(&bytes, "altium", &Limits::default()) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    println!("{:?}", import.counts);
    for f in &import.findings {
        println!("{} {}: {}", f.code, f.what, f.count);
    }
    if let Some(path) = output {
        // a file that exists is never written over
        let written = import
            .board
            .to_bytes()
            .map_err(|e| e.to_string())
            .and_then(|json| {
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                    .and_then(|mut f| std::io::Write::write_all(&mut f, &json))
                    .map_err(|e| e.to_string())
            });
        if let Err(e) = written {
            eprintln!("{path}: {e}");
            return ExitCode::from(1);
        }
    }
    ExitCode::SUCCESS
}
