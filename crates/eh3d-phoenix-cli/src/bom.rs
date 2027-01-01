// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/bom.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command `bom`: the bill of materials of a board with the cost of the parts and of the
//! boards.
//!
//! Exit codes: 0 done, 1 the bill has an error finding (a component whose footprint is not on the
//! board), 1 too when the input could not be used, 2 wrong use. Nothing is written unless `--csv`,
//! `--json-file` or `--html` name a new file; an existing file is never replaced, and none is
//! written when one of them exists.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use eh3d_phoenix_bom::assembler::{assembler_csv, AssemblerSettings};
use eh3d_phoenix_bom::codes::{FILE_TOO_LARGE, INPUT_UNREADABLE, OPTION_INVALID, OUTPUT_FAILED};
use eh3d_phoenix_bom::report::counts;
use eh3d_phoenix_bom::{
    bom_csv_with, bom_html, bom_json, bom_text, build_bom, equivalent_groups, equivalents_json,
    equivalents_text, import_as, plan_sourcing, sourcing_json, sourcing_text, BomError, BomInputs,
    CostSettings, ImportFormat, ImportMap, PartsFile, PriceBook,
};
use eh3d_phoenix_parts::{entries_of, link_bom, load as load_parts, PartsSettings};
use eh3d_phoenix_rules::Lang;
use eh3d_phoenix_schematic::Schematic;
use eh3d_phoenix_stackup::StackupJob;

use crate::export::read_board_file;

/// The settings file that is read when `--config` is not given and the file exists.
const DEFAULT_CONFIG: &str = "config/costs.cfg";

/// The map of the columns of an imported bill that is read when `--import-map` is not given and
/// the file exists.
const DEFAULT_IMPORT_MAP: &str = "config/bom_import.cfg";

/// The formats of the files for an assembler that are read when `--assembler-config` is not given
/// and the file exists.
const DEFAULT_ASSEMBLER_CONFIG: &str = "config/assembler.cfg";

pub(crate) const USAGE: &str = "\
phoenix bom [--config FILE] [--prices FILE] [--parts FILE] [--import FILE [--import-format NAME] [--import-map FILE]] [--parts-out FILE] [--parts-db PATH] [--schematic FILE] [--sourcing] [--equivalents]
            [--stackup FILE] [--boards N] [--variant NAME [--variant-file FILE]] [--csv FILE] [--json-file FILE] [--html FILE]
            [--assembler NAME --assembler-file FILE [--assembler-config FILE]] [--json] [--lang CODE]
            <board>

  bom           the bill of materials of a board: the parts grouped by value, footprint, maker and
                part number with their references, the cheapest supplier for the batch from a
                local price file (a CSV or JSON file with quantity breaks; nothing is fetched from
                a network), the cost per board and per batch with the waste, and an estimate of
                the cost of the boards from the size, the layers and the tariffs of the settings
                (an example, not a quote). Parts without a price or without a footprint are
                listed. Without --csv, --json-file and --html nothing is written; each of them
                writes a new file (an existing file is never replaced and none is written when
                one exists). --json prints the JSON on the screen instead of the text
  --config      the rates, percentages and limits (default: config/costs.cfg when it exists)
  --prices      the file of prices by quantity break
  --parts       a CSV with the maker, the part number and the parts that are not fitted
  --import      the bill of materials of another program (see --import-format): its maker, part number and
                parts that are not fitted are used for the references that --parts does not name,
                and the report lists the parts that the bill and the board disagree about (a part
                on one side only, a value that differs), a quantity that is not the number of its
                references and a reference in two lines. --import-map is the map of the columns
                (default: config/bom_import.cfg when it exists); nothing is read from a network.
                A cell of references may hold a range such as R1-R5, which is expanded to the
                single parts (a range badly formed, upside down or longer than max_range of the
                map is refused, PHOENIX-BOM-022 to 024; a dash after a part name with an end that
                is no number, such as C1-A, is kept as one reference and warned about with
                PHOENIX-BOM-022)
  --import-format
                the format of the imported bill: auto (the default: an EAGLE partlist, a KiCad XML
                file or else a CSV file), csv (the columns named in the map), eagle (the partlist
                that EAGLE writes), kicad-csv or kicad-xml (the bills of KiCad); the other formats
                have their own column names and take only the limits and the separators from the map
  --parts-out   write the data of the imported bill as a file of part data (a new file), to use
                later as --parts
  --parts-db    the local parts base (a file or a folder, see `phoenix parts`): the maker, the part
                number and the prices of each part are completed from it by value and footprint,
                or by the part number that --parts gives; what --parts and --prices say wins. The
                text ends with the parts without a match or with several, and with the
                alternatives proposed for the parts that are obsolete (nothing is changed)
  --schematic   a JSON schematic: its parts that are not on the board are added
  --sourcing    add the supplier assistant: for each supplier of the list `suppliers` of the settings
                (every supplier of the price file when the list is empty) what the whole bill costs
                with its shipping and its least order, the cheapest single supplier and a split
                purchase (a line may be priced through one of its alternative part numbers); with
                --json the plan is the key `sourcing`
  --equivalents list the lines of the bill that can be bought as one: lines whose part number, or
                an alternative of the file of part data, is a part number of another line (in any
                case, also through a third line), with the part numbers, the parts of a board and
                the parts the batch needs in all of them, and a warning for a set whose lines do
                not all have the same value and footprint; the lines themselves are not changed;
                with --json the sets are the key `equivalents`
  --stackup     a stack-up job file (the file of `phoenix stackup`) for the thickness of the board
  --boards N    the number of boards of the batch (default: the settings)
  --variant     an assembly variant of an EAGLE file: the parts it does not fit are left out and the
                values it changes replace the values of the board; the variants are read from the
                board file when it is an EAGLE .brd or .sch, otherwise from --variant-file
  --assembler   also write the bill as the CSV file an assembler asks for, in the format of that
                name from the settings (jlcpcb and pcbway come with the program; they have never
                been sent to an assembler and are not verified), to the new file of
                --assembler-file; --assembler-config is the file of the formats (default:
                config/assembler.cfg when it exists)
  --lang CODE   the messages in en, es, de, fr, it, ja, zh or pt
";

struct Options {
    json: bool,
    lang: Lang,
    config: Option<String>,
    prices: Option<String>,
    parts: Option<String>,
    import: Option<String>,
    import_map: Option<String>,
    import_format: Option<String>,
    parts_out: Option<String>,
    parts_db: Option<String>,
    schematic: Option<String>,
    stackup: Option<String>,
    sourcing: bool,
    equivalents: bool,
    boards: Option<u64>,
    variant: Option<String>,
    variant_file: Option<String>,
    csv: Option<String>,
    json_file: Option<String>,
    html: Option<String>,
    assembler: Option<String>,
    assembler_file: Option<String>,
    assembler_config: Option<String>,
    files: Vec<String>,
}

fn parse_options(args: &[&str]) -> Result<Options, BomError> {
    let mut options = Options {
        json: false,
        lang: Lang::En,
        config: None,
        prices: None,
        parts: None,
        import: None,
        import_map: None,
        import_format: None,
        parts_out: None,
        parts_db: None,
        schematic: None,
        stackup: None,
        sourcing: false,
        equivalents: false,
        boards: None,
        variant: None,
        variant_file: None,
        csv: None,
        json_file: None,
        html: None,
        assembler: None,
        assembler_file: None,
        assembler_config: None,
        files: Vec::new(),
    };
    let bad = |what: &str| BomError::new(OPTION_INVALID, what.to_owned());
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |what: &str| -> Result<String, BomError> {
            iter.next()
                .map(|v| (*v).to_owned())
                .ok_or_else(|| bad(what))
        };
        match *arg {
            "--json" => options.json = true,
            "--lang" => {
                let tag = value("--lang needs a language code")?;
                options.lang = Lang::from_tag(&tag).ok_or_else(|| bad("unknown language code"))?;
            }
            "--config" => options.config = Some(value("--config needs a file")?),
            "--prices" => options.prices = Some(value("--prices needs a file")?),
            "--parts" => options.parts = Some(value("--parts needs a file")?),
            "--import" => options.import = Some(value("--import needs a file")?),
            "--import-map" => options.import_map = Some(value("--import-map needs a file")?),
            "--import-format" => {
                options.import_format = Some(value("--import-format needs a format name")?)
            }
            "--parts-out" => options.parts_out = Some(value("--parts-out needs a file")?),
            "--parts-db" => options.parts_db = Some(value("--parts-db needs a path")?),
            "--schematic" => options.schematic = Some(value("--schematic needs a file")?),
            "--stackup" => options.stackup = Some(value("--stackup needs a file")?),
            "--sourcing" => options.sourcing = true,
            "--equivalents" => options.equivalents = true,
            "--boards" => {
                let n = value("--boards needs a number")?;
                options.boards = Some(
                    n.parse::<u64>()
                        .ok()
                        .filter(|n| (1..=1_000_000).contains(n))
                        .ok_or_else(|| bad("--boards is a whole number from 1 to 1000000"))?,
                );
            }
            "--variant" => options.variant = Some(value("--variant needs a name")?),
            "--variant-file" => options.variant_file = Some(value("--variant-file needs a file")?),
            "--csv" => options.csv = Some(value("--csv needs a file")?),
            "--json-file" => options.json_file = Some(value("--json-file needs a file")?),
            "--html" => options.html = Some(value("--html needs a file")?),
            "--assembler" => options.assembler = Some(value("--assembler needs a format name")?),
            "--assembler-file" => {
                options.assembler_file = Some(value("--assembler-file needs a file")?)
            }
            "--assembler-config" => {
                options.assembler_config = Some(value("--assembler-config needs a file")?)
            }
            other if other.starts_with("--") => {
                return Err(BomError::new(
                    OPTION_INVALID,
                    format!("unknown option {other}"),
                ))
            }
            other => options.files.push(other.to_owned()),
        }
    }
    Ok(options)
}

/// Reads a text file that is no larger than `limit` bytes.
fn read_limited(path: &str, limit: u64) -> Result<String, BomError> {
    let unreadable = |e: std::io::Error| BomError::new(INPUT_UNREADABLE, format!("{path}: {e}"));
    let size = std::fs::metadata(path).map_err(unreadable)?.len();
    if size > limit {
        return Err(BomError::new(
            FILE_TOO_LARGE,
            format!("{path} is {size} bytes, the limit is {limit}"),
        ));
    }
    std::fs::read_to_string(path).map_err(unreadable)
}

/// Reads a text file that is UTF-8 or else one byte for each character (Latin-1), as the programs
/// that write a bill of materials leave it.
fn read_limited_any(path: &str, limit: u64) -> Result<String, BomError> {
    let unreadable = |e: std::io::Error| BomError::new(INPUT_UNREADABLE, format!("{path}: {e}"));
    let size = std::fs::metadata(path).map_err(unreadable)?.len();
    if size > limit {
        return Err(BomError::new(
            FILE_TOO_LARGE,
            format!("{path} is {size} bytes, the limit is {limit}"),
        ));
    }
    let bytes = std::fs::read(path).map_err(unreadable)?;
    Ok(match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) => e.into_bytes().iter().map(|b| char::from(*b)).collect(),
    })
}

fn load_settings(path: Option<&str>) -> Result<CostSettings, BomError> {
    let path = path.or_else(|| {
        Path::new(DEFAULT_CONFIG)
            .is_file()
            .then_some(DEFAULT_CONFIG)
    });
    match path {
        None => Ok(CostSettings::default()),
        Some(path) => {
            let text = read_limited(path, 1024 * 1024)?;
            CostSettings::parse(&text)
        }
    }
}

fn load_assembler_settings(path: Option<&str>) -> Result<AssemblerSettings, BomError> {
    let path = path.or_else(|| {
        Path::new(DEFAULT_ASSEMBLER_CONFIG)
            .is_file()
            .then_some(DEFAULT_ASSEMBLER_CONFIG)
    });
    match path {
        None => Ok(AssemblerSettings::default()),
        Some(path) => AssemblerSettings::parse(&read_limited(path, 1024 * 1024)?),
    }
}

fn fail(err: &mut dyn Write, error: &BomError, lang: Lang) -> i32 {
    let _ = writeln!(err, "error: {}", error.message(lang));
    crate::exit::of_code(error.code)
}

/// Checks that none of the outputs exists or is named twice, then writes each as a new file.
fn write_new_files(files: &[(&str, String)]) -> Result<(), BomError> {
    for (i, (path, _)) in files.iter().enumerate() {
        if Path::new(path).exists() {
            return Err(BomError::new(
                OUTPUT_FAILED,
                format!("{path} exists and is never replaced"),
            ));
        }
        if files[..i].iter().any(|(other, _)| other == path) {
            return Err(crate::exit::misused(BomError::new(
                OUTPUT_FAILED,
                format!("{path} is named for two outputs"),
            )));
        }
    }
    for (path, text) in files {
        let failed = |e: std::io::Error| BomError::new(OUTPUT_FAILED, format!("{path}: {e}"));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(failed)?;
        file.write_all(text.as_bytes()).map_err(failed)?;
    }
    Ok(())
}

fn bom(options: &Options, out: &mut dyn Write) -> Result<i32, BomError> {
    let [board_path] = options.files.as_slice() else {
        return Err(BomError::new(OPTION_INVALID, "give exactly one board file"));
    };
    if options.assembler.is_some() != options.assembler_file.is_some()
        || (options.assembler_config.is_some() && options.assembler.is_none())
    {
        return Err(BomError::new(
            OPTION_INVALID,
            "--assembler and --assembler-file go together, and --assembler-config needs them",
        ));
    }
    let assembler = if options.assembler.is_some() {
        load_assembler_settings(options.assembler_config.as_deref())?
    } else {
        AssemblerSettings::default()
    };
    if let Some(name) = &options.assembler {
        if assembler.format(name).is_none() {
            return Err(BomError::new(
                OPTION_INVALID,
                format!(
                    "unknown assembler format {name} (the formats: {})",
                    assembler.names()
                ),
            ));
        }
    }
    let mut settings = load_settings(options.config.as_deref())?;
    if let Some(boards) = options.boards {
        settings.boards = boards;
    }
    settings.validate()?;
    let unreadable = |what: String| BomError::new(INPUT_UNREADABLE, what);
    let mut board = read_board_file(board_path).map_err(unreadable)?;
    let mut variant_note = String::new();
    let mut variant = None;
    if let Some(name) = &options.variant {
        let source = options.variant_file.as_deref().unwrap_or(board_path);
        let view = crate::eagle_deep::variant_view(source, name, options.lang)
            .map_err(|message| crate::exit::not_done(BomError::new(OPTION_INVALID, message)))?;
        let applied = eh3d_phoenix_eagle_deep::apply_to_board(&mut board, &view);
        variant_note = format!(
            "variant: {name}, left out: {}, values changed: {}
",
            applied.removed.len(),
            applied.revalued.len()
        );
        variant = Some(view);
    } else if options.variant_file.is_some() {
        return Err(BomError::new(
            OPTION_INVALID,
            "--variant-file needs --variant",
        ));
    }
    let prices = match &options.prices {
        Some(path) => PriceBook::parse(
            &read_limited(path, settings.max_file_bytes)?,
            settings.max_items,
        )?,
        None => PriceBook::default(),
    };
    let mut parts = match &options.parts {
        Some(path) => PartsFile::parse_with(
            &read_limited(path, settings.max_file_bytes)?,
            settings.max_items,
            settings.max_alternatives,
        )?,
        None => PartsFile::default(),
    };
    if (options.import_map.is_some()
        || options.import_format.is_some()
        || options.parts_out.is_some())
        && options.import.is_none()
    {
        return Err(BomError::new(
            OPTION_INVALID,
            "--import-map, --import-format and --parts-out need --import",
        ));
    }
    let format = match &options.import_format {
        Some(name) => ImportFormat::parse(name).ok_or_else(|| {
            BomError::new(
                OPTION_INVALID,
                format!(
                    "unknown import format {name} (the formats: {})",
                    ImportFormat::NAMES
                ),
            )
        })?,
        None => ImportFormat::Auto,
    };
    let imported = match &options.import {
        Some(path) => {
            let map_path = options.import_map.as_deref().or_else(|| {
                Path::new(DEFAULT_IMPORT_MAP)
                    .is_file()
                    .then_some(DEFAULT_IMPORT_MAP)
            });
            let map = match map_path {
                Some(p) => ImportMap::parse(&read_limited(p, 1024 * 1024)?)?,
                None => ImportMap::default(),
            };
            let bill = import_as(
                &read_limited_any(path, settings.max_file_bytes)?,
                format,
                &map,
            )?;
            parts.merge_missing(&bill.parts_file());
            Some(bill)
        }
        None => None,
    };
    let schematic = match &options.schematic {
        Some(path) => {
            if !path.to_ascii_lowercase().ends_with(".json") {
                return Err(BomError::new(
                    OPTION_INVALID,
                    "--schematic is a JSON schematic file",
                ));
            }
            let text = read_limited(path, settings.max_file_bytes)?;
            Some(
                Schematic::from_bytes(text.as_bytes())
                    .map_err(|e| unreadable(format!("{path}: {e}")))?,
            )
        }
        None => None,
    };
    let stackup = match &options.stackup {
        Some(path) => {
            let text = read_limited(path, settings.max_file_bytes)?;
            Some(
                StackupJob::parse(&text)
                    .map_err(|e| unreadable(format!("{path}: {e}")))?
                    .stackup,
            )
        }
        None => None,
    };
    // the parts of the schematic follow the variant too: what is not fitted is not bought back
    let schematic = schematic.map(|mut schematic| {
        if let Some(view) = &variant {
            schematic.parts.retain(|_, part| {
                view.parts
                    .get(&part.refdes)
                    .is_none_or(|seen| seen.populated)
            });
            for part in schematic.parts.values_mut() {
                if let Some(seen) = view.parts.get(&part.refdes) {
                    part.value.clone_from(&seen.value);
                }
            }
        }
        schematic
    });
    let (parts, prices, link) = match &options.parts_db {
        Some(path) => {
            let db = load_parts(Path::new(path), &PartsSettings::default())
                .map_err(|e| unreadable(e.to_string()))?;
            // the bill would carry the number and the price of the other part of that id
            if let Some(id) = db.repeated_id() {
                return Err(unreadable(format!(
                    "{path}: two parts of the base have the id `{id}`"
                )));
            }
            let entries = entries_of(&board, schematic.as_ref());
            let linked = link_bom(&db, &entries, &parts, &prices);
            (linked.parts, linked.prices, Some(linked.report))
        }
        None => (parts, prices, None),
    };
    let mut bom = build_bom(&BomInputs {
        board: &board,
        schematic: schematic.as_ref(),
        parts: &parts,
        prices: &prices,
        settings: &settings,
        stackup: stackup.as_ref(),
    })?;

    if let Some(bill) = &imported {
        let on_board: Vec<(String, String)> = board
            .components
            .values()
            .map(|c| (c.refdes.clone(), c.value.clone()))
            .collect();
        bom.findings.extend(bill.findings.iter().cloned());
        bom.findings.extend(bill.compare(&on_board));
    }
    let mut files: Vec<(&str, String)> = Vec::new();
    if let (Some(path), Some(bill)) = (&options.parts_out, &imported) {
        files.push((path.as_str(), bill.parts_csv()));
    }
    if let Some(path) = &options.csv {
        files.push((path.as_str(), bom_csv_with(&bom, &settings.csv_columns)));
    }
    if let Some(path) = &options.json_file {
        files.push((path.as_str(), bom_json(&bom)));
    }
    if let Some(path) = &options.html {
        files.push((path.as_str(), bom_html(&bom, options.lang)));
    }
    if let (Some(name), Some(path)) = (&options.assembler, &options.assembler_file) {
        if let Some(format) = assembler.format(name) {
            files.push((path.as_str(), assembler_csv(&bom.lines, format, &assembler)));
        }
    }
    write_new_files(&files)?;

    let plan = options
        .sourcing
        .then(|| plan_sourcing(&bom, &prices, &settings));
    let groups = options.equivalents.then(|| equivalent_groups(&bom.lines));
    let text = if options.json {
        let json = bom_json(&bom);
        match serde_json::from_str::<serde_json::Value>(&json) {
            Ok(serde_json::Value::Object(mut map)) if plan.is_some() || groups.is_some() => {
                if let Some(plan) = &plan {
                    map.insert("sourcing".to_owned(), sourcing_json(plan, &bom));
                }
                if let Some(groups) = &groups {
                    map.insert("equivalents".to_owned(), equivalents_json(groups));
                }
                let mut text =
                    serde_json::to_string_pretty(&serde_json::Value::Object(map)).unwrap_or(json);
                text.push('\n');
                text
            }
            _ => json,
        }
    } else {
        let mut text = variant_note;
        text.push_str(&bom_text(&bom, options.lang));
        if let Some(plan) = &plan {
            text.push_str(&sourcing_text(plan, &bom));
        }
        if let Some(groups) = &groups {
            text.push_str(&equivalents_text(&bom.lines, groups, options.lang));
        }
        for (path, _) in &files {
            text.push_str(&format!("written: {path}\n"));
        }
        if let Some(link) = &link {
            text.push_str(&link.to_text(options.lang));
        }
        text
    };
    let _ = out.write_all(text.as_bytes());
    let (errors, _, _) = counts(&bom.findings);
    Ok(i32::from(errors > 0))
}

pub(crate) fn bom_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    if args.is_empty() {
        let _ = err.write_all(USAGE.as_bytes());
        return 2;
    }
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(error) => {
            let _ = err.write_all(USAGE.as_bytes());
            return fail(err, &error, Lang::En);
        }
    };
    match bom(&options, out) {
        Ok(code) => code,
        Err(error) => fail(err, &error, options.lang),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eh3d_phoenix_bom::codes::SETTINGS_INVALID;

    #[test]
    fn the_options_are_read_and_the_wrong_ones_refused() {
        let o =
            parse_options(&["--boards", "25", "--csv", "a.csv", "--lang", "pt", "b.json"]).unwrap();
        assert_eq!(o.boards, Some(25));
        assert_eq!(o.csv.as_deref(), Some("a.csv"));
        assert_eq!(o.lang, Lang::Pt);
        assert_eq!(o.files, vec!["b.json".to_owned()]);
        for bad in [
            vec!["--boards", "0"],
            vec!["--boards", "x"],
            vec!["--boards"],
            vec!["--lang", "xx"],
            vec!["--nope"],
            vec!["--csv"],
            vec!["--assembler"],
            vec!["--assembler-file"],
            vec!["--assembler-config"],
        ] {
            let e = parse_options(&bad).err().unwrap();
            assert_eq!(e.code, OPTION_INVALID, "{bad:?}");
        }
    }

    #[test]
    fn a_bad_settings_file_is_a_settings_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("costs.cfg");
        std::fs::write(&path, "nope = 1\n").unwrap();
        let e = load_settings(path.to_str()).unwrap_err();
        assert_eq!(e.code, SETTINGS_INVALID);
    }
}
