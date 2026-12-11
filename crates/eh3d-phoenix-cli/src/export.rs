// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/export.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `export`: read a board, make the manufacturing files with a profile, check them
//! against the board and write them to a folder with a manifest of SHA-256 sums.
//!
//! Exit codes: 0 done, 1 the check found a difference between the files and the board (nothing is
//! written), 2 the arguments, the board, the profile or the output folder are unusable.

use std::io::Write;
use std::path::Path;

use eh3d_phoenix_board::Board;
use eh3d_phoenix_eagle_board::read_board_with_limits;
use eh3d_phoenix_export::messages::{localize, written};
use eh3d_phoenix_export::{
    build, export_package_reproducible, maker_profile, verify, ExportError, Lang, Profile,
    ProfileSet,
};

use crate::check::{id_source, read_text};

/// The profile file that is read when `--profiles` is not given and the file exists.
const DEFAULT_PROFILES: &str = "config/export_profiles.json";

/// The largest board or profile file that is read, in bytes.
const MAX_INPUT_BYTES: u64 = 256 * 1024 * 1024;

pub(crate) const USAGE: &str = "\
phoenix export [--profile NAME] [--profiles FILE] [--lang CODE] [--eh3dproj FILE] --out <folder> <board>

  export        make the manufacturing files of a board: Gerber X2 for every layer, the drill files
                (plated and not plated), the placement file, the bill of materials and manifest.json
                with the SHA-256 of each file. <board> is an EAGLE board (.brd) or the JSON board of
                a project (.json). The files are read back and compared with the board before
                anything is written (exit 1 when they differ)
  --profile     the profile to use (default: generic; a name of a manufacturer such as
                jlcpcb-2l-cam, oshpark-4l-cam or isocam-cam when the default file has none of that
                name, see docs/FAB_PROFILES.md); --profiles FILE is the JSON file that holds
                the profiles (default: config/export_profiles.json when it exists)
  --eh3dproj    also write the files as a reproducible .eh3dproj package
  --lang CODE   the messages in en, es, de, fr, it, ja, zh or pt
";

struct Options {
    out: Option<String>,
    profile: String,
    profiles: Option<String>,
    package: Option<String>,
    lang: Lang,
    files: Vec<String>,
}

fn parse_options(args: &[&str]) -> Result<Options, String> {
    let mut options = Options {
        out: None,
        profile: "generic".to_owned(),
        profiles: None,
        package: None,
        lang: Lang::En,
        files: Vec::new(),
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match *arg {
            "--out" => options.out = Some((*iter.next().ok_or("--out needs a folder")?).to_owned()),
            "--profile" => {
                options.profile = (*iter.next().ok_or("--profile needs a name")?).to_owned()
            }
            "--profiles" => {
                options.profiles = Some((*iter.next().ok_or("--profiles needs a file")?).to_owned())
            }
            "--eh3dproj" => {
                options.package = Some((*iter.next().ok_or("--eh3dproj needs a file")?).to_owned())
            }
            "--lang" => {
                let tag = iter.next().ok_or("--lang needs a language code")?;
                options.lang = Lang::from_tag(tag).ok_or("unknown language code")?;
            }
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other => options.files.push(other.to_owned()),
        }
    }
    Ok(options)
}

pub(crate) fn read_board_file(path: &str) -> Result<Board, String> {
    if path.to_ascii_lowercase().ends_with(".eh3d") {
        // the branch pcb/ of a project of the suite; the container bounds what is read
        let parts = eh3d_phoenix_project::read_pcb(std::path::Path::new(path))
            .map_err(|e| format!("{path}: {e}"))?;
        let bytes = parts
            .board
            .ok_or_else(|| format!("{path}: the branch pcb/ holds no board"))?;
        return Board::from_bytes(&bytes).map_err(|e| format!("{path}: {e}"));
    }
    if path.to_ascii_lowercase().ends_with(".json") {
        let size = std::fs::metadata(path)
            .map_err(|e| format!("cannot read {path}: {e}"))?
            .len();
        if size > MAX_INPUT_BYTES {
            return Err(format!(
                "{path} is {size} bytes, the limit is {MAX_INPUT_BYTES}"
            ));
        }
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        return Board::from_bytes(&bytes).map_err(|e| format!("{path}: {e}"));
    }
    if path.to_ascii_lowercase().ends_with(".kicad_pcb") {
        let mut new_id = id_source()?;
        return crate::kicad_import::read_kicad_board(path, &mut new_id);
    }
    if path.to_ascii_lowercase().ends_with(".pcbdoc") {
        return crate::altium_import::read_altium_board(path);
    }
    let text = read_text(path)?;
    let mut new_id = id_source()?;
    read_board_with_limits(&text, &mut new_id, &crate::limits::active().eagle)
        .map(|read| read.board)
        .map_err(|diagnostic| diagnostic.message)
}

fn profile_of(options: &Options) -> Result<Profile, ExportError> {
    load_profile(&options.profile, options.profiles.as_deref())
}

/// The export profile `name` from the JSON file `file`, or from `config/export_profiles.json` when
/// that exists; the generic profile when there is no file at all. A name that the default file does
/// not hold (the file is not named on the command line) is looked for among the manufacturers that
/// come with the program (`jlcpcb-2l-cam`, `oshpark-4l-cam`, ...).
pub(crate) fn load_profile(name: &str, file: Option<&str>) -> Result<Profile, ExportError> {
    let path = file.or_else(|| {
        Path::new(DEFAULT_PROFILES)
            .is_file()
            .then_some(DEFAULT_PROFILES)
    });
    let Some(path) = path else {
        return if name == "generic" {
            Ok(Profile::default())
        } else {
            maker_profile(name).ok_or_else(|| ExportError::ProfileNotFound(name.to_owned()))
        };
    };
    let text = read_text(path).map_err(ExportError::Profile)?;
    match ProfileSet::from_json(&text)?.get(name).cloned() {
        Err(ExportError::ProfileNotFound(_)) if file.is_none() => {
            maker_profile(name).ok_or_else(|| ExportError::ProfileNotFound(name.to_owned()))
        }
        other => other,
    }
}

fn error_line(error: &ExportError, lang: Lang) -> String {
    let code = error.code();
    format!(
        "error {code}: {}",
        localize(code, &error.diagnostic().message, lang)
    )
}

pub(crate) fn export(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            let _ = err.write_all(USAGE.as_bytes());
            return 2;
        }
    };
    let ([board_path], Some(out_dir)) = (options.files.as_slice(), options.out.as_deref()) else {
        let _ = err.write_all(USAGE.as_bytes());
        return 2;
    };
    let lang = options.lang;
    let profile = match profile_of(&options) {
        Ok(profile) => profile,
        Err(error) => {
            let _ = writeln!(err, "{}", error_line(&error, lang));
            return 2;
        }
    };
    let board = match read_board_file(board_path) {
        Ok(board) => board,
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            return 2;
        }
    };
    let set = match build(&board, &profile) {
        Ok(set) => set,
        Err(error) => {
            let _ = writeln!(err, "{}", error_line(&error, lang));
            return 2;
        }
    };
    let differences = verify(&board, &profile, &set);
    if !differences.is_empty() {
        for d in &differences {
            let code = d.code.as_deref().unwrap_or("");
            let _ = writeln!(err, "error {code}: {}", localize(code, &d.message, lang));
        }
        return 1;
    }
    if let Err(error) = set.write_folder(Path::new(out_dir)) {
        let _ = writeln!(err, "{}", error_line(&error, lang));
        return 2;
    }
    if let Some(path) = &options.package {
        let result = export_package_reproducible(&board, &profile).and_then(|exported| {
            exported
                .package
                .write_to_path(Path::new(path))
                .map_err(|e| ExportError::Output(e.to_string()))
        });
        if let Err(error) = result {
            let _ = writeln!(err, "{}", error_line(&error, lang));
            return 2;
        }
    }
    let _ = writeln!(out, "{}: {out_dir}", written(set.files.len() + 1, lang));
    for file in &set.files {
        let _ = writeln!(out, "  {}", file.folder_name());
    }
    let _ = writeln!(out, "  {}", eh3d_phoenix_export::fab::MANIFEST_FILE);
    for d in &set.diagnostics {
        let code = d.code.as_deref().unwrap_or("");
        let _ = writeln!(err, "note {code}: {}", localize(code, &d.message, lang));
    }
    0
}
