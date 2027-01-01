// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/eagle_deep.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands `eagle-check` and `eagle-convert`, and `--rules-dru` and `--variant` of `check`,
//! `bom` and `pnp`, on the small files of `tests/corpus/eagle` and of the deep reading.

#[path = "../../eh3d-phoenix-eaglebin/tests/builder/mod.rs"]
#[allow(dead_code)]
mod library_builder;

use std::path::{Path, PathBuf};

use eh3d_phoenix_cli::run;

fn call(list: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = list.iter().map(|s| (*s).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn corpus(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/eagle")
        .join(name)
        .to_str()
        .unwrap()
        .to_owned()
}

fn data(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../eh3d-phoenix-eagle-deep/tests/data")
        .join(name)
        .to_str()
        .unwrap()
        .to_owned()
}

fn temp(dir: &Path, name: &str, text: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path.to_str().unwrap().to_owned()
}

#[test]
fn eagle_check_reports_the_rewrite_and_what_the_model_would_lose() {
    let file = corpus("variants_board.brd");
    let (code, out, err) = call(&[
        "eagle-check",
        "--layers",
        corpus("nothing.cfg").as_str(),
        file.as_str(),
    ]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(err.contains("PHOENIX-EAGLEX-024"), "{err}");

    let dir = tempfile::tempdir().unwrap();
    let layers = temp(dir.path(), "layers.cfg", "layer.100 = silk_top\n");
    let (code, out, err) = call(&["eagle-check", "--layers", layers.as_str(), file.as_str()]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.starts_with("board (version 9.6.2)"), "{out}");
    assert!(out.contains("rewrite of the tree: identical"), "{out}");
    assert!(out.contains("variants: FULL, LITE"), "{out}");
    assert!(out.contains("PHOENIX-EAGLEX-019"), "{out}");
    assert!(out.contains("[variant]"), "{out}");

    let (code, out, _) = call(&[
        "eagle-check",
        "--json",
        "--layers",
        layers.as_str(),
        file.as_str(),
    ]);
    assert_eq!(code, 0);
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["kind"], "board");
    assert_eq!(value["tree_lossless"], true);

    let (_, out, _) = call(&[
        "eagle-check",
        "--lang",
        "es",
        "--layers",
        layers.as_str(),
        file.as_str(),
    ]);
    assert!(
        out.contains("El modelo de diseño deja fuera el elemento"),
        "{out}"
    );
}

#[test]
fn eagle_check_refuses_what_is_not_an_eagle_file_with_a_code() {
    let (code, _, err) = call(&["eagle-check", corpus("not_eagle.brd").as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-EAGLEX-021"), "{err}");
    let (code, _, err) = call(&["eagle-check", "--nothing", corpus("not_eagle.brd").as_str()]);
    assert_eq!(code, 2);
    assert!(err.contains("PHOENIX-EAGLEX-022"), "{err}");
    let (code, _, err) = call(&["eagle-check"]);
    assert_eq!(code, 2);
    assert!(err.contains("phoenix eagle-check"), "{err}");
}

#[test]
fn eagle_check_reads_a_binary_library_and_says_what_it_did_not_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("old.lbr");
    std::fs::write(&path, library_builder::sample().bytes()).unwrap();
    let path = path.to_str().unwrap();
    let (code, out, err) = call(&["eagle-check", path]);
    assert!(code == 0 || code == 1, "{err}");
    assert!(!err.contains("PHOENIX-EAGLEBIN-012"), "{err}");
    assert!(!out.is_empty());
    assert!(err.contains("is a binary library of EAGLE"), "{err}");
    // a file of the binary form that is neither a board nor a library keeps the error of the board
    let mut damaged = library_builder::sample().bytes();
    damaged.truncate(40);
    let broken = folder.path().join("cut.lbr");
    std::fs::write(&broken, damaged).unwrap();
    let (code, _, err) = call(&["eagle-check", broken.to_str().unwrap()]);
    assert_eq!(code, 1, "{err}");
}

#[test]
fn a_design_rule_file_becomes_a_rule_file_and_back() {
    let dru = data("two_layer.dru");
    let (code, out, err) = call(&["eagle-convert", "dru-to-rules", dru.as_str()]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("\"min_track_width_nm\": 254000"), "{out}");
    assert!(
        out.contains("\"name\": \"The <b>design rules</b> for a two layer board.\""),
        "{out}"
    );
    assert!(err.contains("PHOENIX-EAGLEX-004"), "{err}");
    assert!(err.contains("PHOENIX-EAGLEX-003"), "{err}");

    let dir = tempfile::tempdir().unwrap();
    let rules = temp(dir.path(), "rules.json", &out);
    let target = dir.path().join("back.dru").to_str().unwrap().to_owned();
    let (code, out, _) = call(&[
        "eagle-convert",
        "rules-to-dru",
        "--base",
        dru.as_str(),
        "--out",
        target.as_str(),
        rules.as_str(),
    ]);
    assert_eq!(code, 0, "{out}");
    assert!(out.starts_with("written: "), "{out}");
    let text = std::fs::read_to_string(&target).unwrap();
    assert!(text.contains("msWidth = 0.254mm"), "{text}");
    assert!(text.contains("layerSetup = (1*16)"), "{text}");
    // an existing file is never replaced
    let (code, _, err) = call(&[
        "eagle-convert",
        "rules-to-dru",
        "--out",
        target.as_str(),
        rules.as_str(),
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-EAGLEX-023"), "{err}");
    assert_eq!(std::fs::read_to_string(target.as_str()).unwrap(), text);
}

#[test]
fn a_cam_job_becomes_a_profile_that_the_export_accepts() {
    let job = data("job_full.cam");
    let (code, out, err) = call(&[
        "eagle-convert",
        "cam-to-profile",
        "--name",
        "mine",
        job.as_str(),
    ]);
    assert_eq!(code, 0, "{err}");
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value["format"], "phoenix-export/1");
    assert_eq!(value["profiles"][0]["name"], "mine");
    assert_eq!(value["profiles"][0]["drill"]["fixed_decimal_digits"], 4);
    assert!(err.contains("PHOENIX-EAGLEX-010"), "{err}");
    assert!(err.contains("PHOENIX-EAGLEX-009"), "{err}");

    let dir = tempfile::tempdir().unwrap();
    let profiles = temp(dir.path(), "profiles.json", &out);
    let board = corpus("two_resistors.brd");
    let target = dir.path().join("fab").to_str().unwrap().to_owned();
    let (code, out, err) = call(&[
        "export",
        "--profile",
        "mine",
        "--profiles",
        profiles.as_str(),
        "--out",
        target.as_str(),
        board.as_str(),
    ]);
    // 2 would mean that the profile or the board was refused
    assert!(code == 0 || code == 1, "{code} {out}{err}");
}

#[test]
fn a_cam_job_is_run_on_a_board_and_a_section_of_several_layers_is_one_file() {
    let job = data("job_full.cam");
    let board = corpus("two_resistors.brd");
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("files").to_str().unwrap().to_owned();
    let args = [
        "eagle-convert",
        "cam-run",
        "--board",
        board.as_str(),
        "--out",
        target.as_str(),
        job.as_str(),
    ];
    let (code, out, err) = call(&args);
    assert!(code == 0 || code == 1, "{code} {out}{err}");
    let read = |ext: &str| {
        let path = Path::new(&target).join(format!("two_resistors.{ext}"));
        std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{}: {e}\n{out}{err}", path.display()))
    };
    for ext in ["cmp", "sol", "plc", "dim", "drd"] {
        assert!(
            out.contains(&format!("two_resistors.{ext}")),
            "{ext}: {out}"
        );
        assert!(!read(ext).is_empty());
    }
    // the section of the silkscreen names the outline (20) and the legend (21): one file with both
    let silk = read("plc");
    let outline = read("dim");
    assert!(silk.starts_with("G04 EH3D writer profile"));
    // every line of the outline file is in the file of the section, and it says it is a union
    let drawn: Vec<&str> = outline.lines().filter(|l| l.ends_with("D01*")).collect();
    assert!(drawn.len() >= 4, "{outline}");
    for line in &drawn {
        assert!(silk.lines().any(|l| l == *line), "{line}");
    }
    assert!(out.contains("Layers written into one file"), "{out}");
    // what the board model does not have, the devices that are not written and the options not
    // respected are named
    assert!(err.contains("PHOENIX-EAGLEX-009"), "{err}");
    assert!(err.contains("PHOENIX-EAGLEX-010"), "{err}");
    assert!(!Path::new(&target).join("two_resistors.plt").exists());
    // a folder that exists is never written into, and the board and the folder are needed
    let (again, _, err) = call(&args);
    assert_eq!(again, 1, "{err}");
    let (missing, _, _) = call(&[
        "eagle-convert",
        "cam-run",
        "--out",
        target.as_str(),
        job.as_str(),
    ]);
    assert_eq!(missing, 2);
}

#[test]
fn the_layers_and_the_variants_are_listed() {
    let (code, out, _) = call(&["eagle-convert", "layers"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("1\tTop\tcopper\n"), "{out}");
    assert!(out.contains("20\tDimension\toutline\n"));
    assert!(out.contains("99\tSpiceOrder\tspice_order\n"));

    let (code, out, err) = call(&[
        "eagle-convert",
        "layers",
        corpus("user_layers.brd").as_str(),
    ]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("100\tMilling2\tuser\n"), "{out}");
    assert!(err.contains("PHOENIX-EAGLEX-014"), "{err}");
    assert!(err.contains("PHOENIX-EAGLEX-015"), "{err}");

    let (code, out, _) = call(&[
        "eagle-convert",
        "variants",
        "--variant",
        "LITE",
        corpus("variants_board.brd").as_str(),
    ]);
    assert_eq!(code, 0);
    assert!(out.contains("variants: FULL, LITE\n"), "{out}");
    assert!(out.contains("  R1\tnot fitted\n"), "{out}");
    assert!(out.contains("  R2\tvalue 10k (was 4k7)\n"), "{out}");
    let (code, _, err) = call(&[
        "eagle-convert",
        "variants",
        "--variant",
        "NOPE",
        corpus("variants_board.brd").as_str(),
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-EAGLEX-011"), "{err}");
    let (code, _, err) = call(&["eagle-convert", "nothing", "x"]);
    assert_eq!(code, 2);
    assert!(err.contains("PHOENIX-EAGLEX-022"), "{err}");
}

#[test]
fn check_takes_the_limits_from_an_eagle_design_rule_file() {
    let dir = tempfile::tempdir().unwrap();
    let board = corpus("two_resistors.brd");
    let wide = temp(dir.path(), "wide.dru", "msWidth = 0.3mm\nstrange = 1\n");
    let (code, out, err) = call(&["check", "--rules-dru", wide.as_str(), board.as_str()]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(out.contains("PHOENIX-CHECK-001"), "{out}");
    assert!(err.contains("PHOENIX-EAGLEX-002"), "{err}");
    let thin = temp(dir.path(), "thin.dru", "msWidth = 0.1mm\n");
    let (code, out, err) = call(&["check", "--rules-dru", thin.as_str(), board.as_str()]);
    assert_eq!(code, 0, "{out}{err}");
    let rules = temp(
        dir.path(),
        "r.json",
        r#"{"format":"phoenix-rules/1","rules":{}}"#,
    );
    let (code, _, err) = call(&[
        "check",
        "--rules-dru",
        thin.as_str(),
        "--rules",
        rules.as_str(),
        board.as_str(),
    ]);
    assert_eq!(code, 2);
    assert!(err.contains("not both"), "{err}");
    let bad = temp(dir.path(), "bad.dru", "msWidth\n");
    let (code, _, err) = call(&["check", "--rules-dru", bad.as_str(), board.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-EAGLEX-001"), "{err}");
    let (code, _, err) = call(&[
        "connectivity",
        "--rules-dru",
        thin.as_str(),
        board.as_str(),
        board.as_str(),
    ]);
    assert_eq!(code, 2);
    assert!(err.contains("not to connectivity"), "{err}");
}

#[test]
fn the_bill_and_the_placement_follow_a_variant() {
    let board = corpus("variants_board.brd");
    let (code, full, err) = call(&["bom", board.as_str()]);
    assert!(code == 0 || code == 1, "{code} {err}");
    assert!(full.contains("R1"), "{full}");
    let (code, lite, err) = call(&["bom", "--variant", "LITE", board.as_str()]);
    assert!(code == 0 || code == 1, "{code} {err}");
    assert!(
        lite.starts_with("variant: LITE, left out: 1, values changed: 1\n"),
        "{lite}"
    );
    assert!(!lite.contains("R1"), "{lite}");
    assert!(lite.contains("R2"), "{lite}");
    let (code, _, err) = call(&["bom", "--variant", "NOPE", board.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-EAGLEX-011"), "{err}");
    let (code, _, err) = call(&["bom", "--variant-file", board.as_str(), board.as_str()]);
    assert_eq!(code, 2);
    assert!(err.contains("needs --variant"), "{err}");

    // a schematic that holds the part does not buy it back
    let id = |n: u16| eh3d_phoenix_model::ObjectId::from_parts(1_700_000_000_000, n, u64::from(n));
    let mut schematic = eh3d_phoenix_schematic::Schematic::default();
    schematic.symbols.insert(
        id(1).unwrap(),
        eh3d_phoenix_schematic::Symbol {
            name: "R".to_owned(),
            pins: Default::default(),
        },
    );
    schematic.parts.insert(
        id(2).unwrap(),
        eh3d_phoenix_schematic::Part {
            refdes: "R1".to_owned(),
            value: "10k".to_owned(),
            symbol: id(1).unwrap(),
            footprint: None,
            placement: None,
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let path = temp(
        dir.path(),
        "s.json",
        std::str::from_utf8(&schematic.to_bytes().unwrap()).unwrap(),
    );
    let (code, with, err) = call(&[
        "bom",
        "--variant",
        "LITE",
        "--schematic",
        path.as_str(),
        board.as_str(),
    ]);
    assert!(code == 0 || code == 1, "{code} {err}");
    assert!(!with.contains("R1"), "{with}");

    // the parts marked as not to be fitted are still listed: the command says so and ends with 3
    let (code, plain, err) = call(&["pnp", board.as_str()]);
    assert_eq!(code, 3, "{err}");
    assert!(err.contains("populate"), "{err}");
    assert!(plain.contains("top: 3 part(s)"), "{plain}");
    let (code, lite, err) = call(&["pnp", "--variant", "LITE", board.as_str()]);
    assert_eq!(code, 3, "{err}");
    assert!(lite.contains("variant: LITE, not fitted: 1\n"), "{lite}");
    assert!(lite.contains("top: 2 part(s)"), "{lite}");
}

const DESIGN_BLOCK: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE eagle SYSTEM \"eagle.dtd\">\n<eagle version=\"9.5.2\">\n<designblock>\n<description>A stage</description>\n<attributes><attribute name=\"LAYERS\" value=\"2: 1, 16\"/></attributes>\n<drawings>\n<drawing>\n<layers><layer number=\"1\" name=\"Top\" color=\"4\" fill=\"1\" visible=\"no\" active=\"no\"/></layers>\n<schematic><parts><part name=\"R1\"/></parts><sheets><sheet/></sheets></schematic>\n<board><plain/><elements/><signals><signal name=\"GND\"/></signals></board>\n</drawing>\n</drawings>\n</designblock>\n</eagle>\n";

#[test]
fn a_project_file_and_a_design_block_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let epf = temp(
        dir.path(),
        "p.epf",
        "[Eagle]\nVersion=\"09 05 02\"\nPlatform=\"Windows\"\n[Win_1]\nType=\"Board Editor\"\nFile=\"a.brd\"\n[Desktop]\nWindow=\"Win_1\"\nWindow=\"Win_7\"\n",
    );
    let (code, out, err) = call(&["eagle-convert", "project", epf.as_str()]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Win_1: Board Editor, file a.brd"), "{out}");
    assert!(
        err.contains("PHOENIX-EAGLEX-025") && err.contains("Win_7"),
        "{err}"
    );
    let bad = temp(dir.path(), "bad.epf", "[Globals]\nA=1\n");
    let (code, _, err) = call(&["eagle-convert", "project", bad.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-EAGLEX-025"), "{err}");

    let block = temp(dir.path(), "b.dbl", DESIGN_BLOCK);
    let (code, out, err) = call(&["eagle-convert", "design-block", block.as_str()]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains("schematic of 1 parts on 1 sheets, board of 0 elements and 1 signals"),
        "{out}"
    );
    assert!(!dir.path().join("b_out.brd").exists());
}

#[test]
fn a_design_block_is_written_as_ordinary_files_that_are_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let block = temp(dir.path(), "b.dbl", DESIGN_BLOCK);
    let base = dir.path().join("made").to_str().unwrap().to_owned();
    let (code, out, err) = call(&[
        "eagle-convert",
        "design-block",
        "--out",
        base.as_str(),
        block.as_str(),
    ]);
    assert_eq!(code, 0, "{out}{err}");
    let brd = std::fs::read_to_string(dir.path().join("made.brd")).unwrap();
    let sch = std::fs::read_to_string(dir.path().join("made.sch")).unwrap();
    assert!(brd.contains("<board>") && !brd.contains("<schematic>"));
    assert!(sch.contains("<schematic>") && !sch.contains("<board>"));
    // the board file is an EAGLE file that the other commands read
    let (code, out, err) = call(&[
        "eagle-convert",
        "layers",
        dir.path().join("made.brd").to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Top"), "{out}");
    // a second run refuses and writes nothing new
    let (code, _, err) = call(&[
        "eagle-convert",
        "design-block",
        "--out",
        base.as_str(),
        block.as_str(),
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-EAGLEX-023"), "{err}");
    let notblock = temp(dir.path(), "n.dbl", "<eagle><drawing/></eagle>");
    let (code, _, err) = call(&["eagle-convert", "design-block", notblock.as_str()]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-EAGLEX-026"), "{err}");
}

fn master_library(pad_width: &str, pad_x: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE eagle SYSTEM \"eagle.dtd\">\n<eagle version=\"9.6.2\">\n<drawing>\n<library>\n<packages>\n<package name=\"R0805\">\n<smd name=\"1\" x=\"-{pad_x}\" y=\"0\" dx=\"{pad_width}\" dy=\"1.3\" layer=\"1\" roundness=\"0\"/>\n<smd name=\"2\" x=\"{pad_x}\" y=\"0\" dx=\"{pad_width}\" dy=\"1.3\" layer=\"1\" roundness=\"0\"/>\n</package>\n<package name=\"PIN2\">\n<pad name=\"9\" x=\"0\" y=\"0\" drill=\"0.8\" diameter=\"1.6\" shape=\"square\"/>\n</package>\n</packages>\n</library>\n</drawing>\n</eagle>\n"
    )
}

const RULES_JSON: &str =
    "{\"format\":\"phoenix-rules/1\",\"name\":\"t\",\"rules\":{\"min_clearance_nm\":200000,\"min_edge_clearance_nm\":2000000}}";

#[test]
fn a_relink_replaces_the_footprints_and_keeps_the_parts_and_the_nets() {
    let dir = tempfile::tempdir().unwrap();
    let board = corpus("two_resistors.brd");
    let rules = temp(dir.path(), "rules.json", RULES_JSON);
    let master = temp(dir.path(), "master.lbr", &master_library("1.2", "1"));
    let target = dir.path().join("relinked.brd").to_str().unwrap().to_owned();
    let (code, out, err) = call(&[
        "eagle-convert",
        "relink",
        "--library",
        master.as_str(),
        "--rules",
        rules.as_str(),
        "--out",
        target.as_str(),
        board.as_str(),
    ]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("1 item(s) replaced, 1 refused"), "{out}");
    assert!(out.contains("rule errors: 0 before, 0 after"), "{out}");
    // the footprint with a pad too few for the board is named and left as it was
    assert!(
        err.contains("PHOENIX-EAGLEX-027") && err.contains("hand/PIN2"),
        "{err}"
    );
    let text = std::fs::read_to_string(&target).unwrap();
    assert!(text.contains("dx=\"1.2\""));
    assert!(text.contains("<element name=\"R2\" library=\"hand\" package=\"R0805\" value=\"4k7\" x=\"18\" y=\"10\" rot=\"R90\"/>"));
    assert!(text.contains("<contactref element=\"R1\" pad=\"1\"/>"));
    // a file that exists is never replaced
    let (code, _, err) = call(&[
        "eagle-convert",
        "relink",
        "--library",
        master.as_str(),
        "--rules",
        rules.as_str(),
        "--out",
        target.as_str(),
        board.as_str(),
    ]);
    assert_eq!(code, 1);
    assert!(err.contains("PHOENIX-EAGLEX-023"), "{err}");
}

#[test]
fn a_relink_that_breaks_a_rule_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let board = corpus("two_resistors.brd");
    let rules = temp(dir.path(), "rules.json", RULES_JSON);
    // pads so far from the middle that they come within 2 mm of the edge of the board
    let master = temp(dir.path(), "master.lbr", &master_library("1", "9"));
    let target = dir.path().join("never.brd").to_str().unwrap().to_owned();
    let (code, out, err) = call(&[
        "eagle-convert",
        "relink",
        "--library",
        master.as_str(),
        "--rules",
        rules.as_str(),
        "--out",
        target.as_str(),
        board.as_str(),
    ]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(err.contains("PHOENIX-EAGLEX-028"), "{err}");
    assert!(out.contains("nothing was written"), "{out}");
    assert!(!Path::new(&target).exists());
    // the master is required
    let (code, _, _) = call(&["eagle-convert", "relink", board.as_str()]);
    assert_eq!(code, 2);
}
