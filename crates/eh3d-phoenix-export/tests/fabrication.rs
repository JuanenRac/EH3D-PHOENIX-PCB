// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/tests/fabrication.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! The full set of manufacturing files: profiles, Gerber X2 attributes, mask and paste openings,
//! plated and not plated drill files with slots, the placement file and the bill of materials, the
//! manifest, the folder, the package and the check that reads the files back.

use std::collections::BTreeMap;

use eh3d_parser_gerber::Aperture;
use eh3d_phoenix_board::{
    Board, Component, Footprint, Id, Layer, LayerKind, Net, Pad, PadRef, PadShape, Segment, Side,
    Track, Via, Zone,
};
use eh3d_phoenix_export::assembly::parse_csv;
use eh3d_phoenix_export::profile::{BottomRotation, FiducialScope, ObjectAttribute, X2Level};
use eh3d_phoenix_export::x2::derived_project_id;
use eh3d_phoenix_export::{
    build, codes, export_package_reproducible, export_package_with, verify, ExportOptions, FabSet,
    FileRole, Profile, ProfileSet,
};
use eh3d_phoenix_model::{Nm, ObjectId, Point, Udeg};

fn id(n: u16) -> Id {
    ObjectId::from_parts(1_700_000_000_000, n, u64::from(n)).unwrap()
}
fn pt(x: i64, y: i64) -> Point {
    Point::from_nm(x, y).unwrap()
}
fn nm(v: i64) -> Nm {
    Nm::new(v).unwrap()
}

fn pad(number: &str, shape: PadShape, at: Point, drill: Option<i64>, layers: Vec<Id>) -> Pad {
    Pad {
        number: number.into(),
        shape,
        at,
        rotation: Udeg::ZERO,
        drill: drill.map(nm),
        layers,
        roundness: 0,
        plated: true,
        slot: None,
        margins: Default::default(),
        copper: None,
    }
}

fn component(
    refdes: &str,
    value: &str,
    footprint: Id,
    at: Point,
    rot: i64,
    side: Side,
) -> Component {
    Component {
        refdes: refdes.into(),
        value: value.into(),
        symbol: None,
        footprint,
        at,
        rotation: Udeg::new(rot).unwrap(),
        side,
    }
}

/// A four-layer-name board (two copper, mask, paste, silkscreen, outline) with two footprints: "SOIC"
/// has a plated round pad, a rectangular SMD pad, a plated oblong pad and a mounting hole; "0603"
/// has one SMD pad. R1 is on top, R2 is on the bottom turned by 30 degrees, C10 and C2 are on top.
fn fixture() -> Board {
    let (top, bottom, mask, paste, silk, outline) = (id(1), id(2), id(3), id(4), id(5), id(6));
    let net = id(7);
    let mut b = Board {
        name: "Fab board".into(),
        outline: vec![
            pt(0, 0),
            pt(30_000_000, 0),
            pt(30_000_000, 20_000_000),
            pt(0, 20_000_000),
        ],
        copper_stack: vec![top, bottom],
        ..Board::default()
    };
    for (l, name, kind, side) in [
        (top, "Top copper", LayerKind::Copper, None),
        (bottom, "Bottom copper", LayerKind::Copper, None),
        (mask, "Top mask", LayerKind::SolderMask, Some(Side::Top)),
        (paste, "Top paste", LayerKind::Paste, Some(Side::Top)),
        (silk, "Top silk", LayerKind::Silkscreen, Some(Side::Top)),
        (outline, "Outline", LayerKind::Outline, None),
    ] {
        b.layers.insert(
            l,
            Layer {
                name: name.into(),
                kind,
                side,
            },
        );
    }
    b.nets.insert(net, Net { name: "N".into() });
    let (soic, small) = (id(10), id(11));
    let mut pads = BTreeMap::new();
    pads.insert(
        id(20),
        pad(
            "1",
            PadShape::Circle {
                diameter: nm(1_600_000),
            },
            pt(0, 0),
            Some(800_000),
            vec![top, bottom, mask],
        ),
    );
    pads.insert(
        id(21),
        pad(
            "2",
            PadShape::Rect {
                width: nm(1_000_000),
                height: nm(2_000_000),
            },
            pt(5_000_000, 0),
            None,
            vec![top, mask, paste],
        ),
    );
    pads.insert(
        id(22),
        pad(
            "3",
            PadShape::Oblong {
                width: nm(3_000_000),
                height: nm(1_500_000),
            },
            pt(0, 4_000_000),
            Some(1_000_000),
            vec![top, bottom, mask],
        ),
    );
    pads.insert(
        id(23),
        pad(
            "MH",
            PadShape::Circle {
                diameter: nm(3_200_000),
            },
            pt(-3_000_000, 0),
            Some(3_200_000),
            vec![mask],
        ),
    );
    b.footprints.insert(
        soic,
        Footprint {
            name: "SOIC".into(),
            pads,
        },
    );
    let mut small_pads = BTreeMap::new();
    small_pads.insert(
        id(24),
        pad(
            "1",
            PadShape::Rect {
                width: nm(800_000),
                height: nm(900_000),
            },
            pt(0, 0),
            None,
            vec![top, mask, paste],
        ),
    );
    b.footprints.insert(
        small,
        Footprint {
            name: "0603".into(),
            pads: small_pads,
        },
    );
    for (cid, c) in [
        (
            id(30),
            component("R1", "10k", soic, pt(10_000_000, 10_000_000), 0, Side::Top),
        ),
        (
            id(31),
            component(
                "R2",
                "10k",
                soic,
                pt(20_000_000, 10_000_000),
                30_000_000,
                Side::Bottom,
            ),
        ),
        (
            id(32),
            component(
                "C10",
                "100n",
                small,
                pt(5_000_000, 15_000_000),
                90_000_000,
                Side::Top,
            ),
        ),
        (
            id(33),
            component("C2", "100n", small, pt(8_000_000, 15_000_000), 0, Side::Top),
        ),
    ] {
        b.components.insert(cid, c);
    }
    b.tracks.insert(
        id(40),
        Track {
            net,
            layer: top,
            width: nm(250_000),
            path: vec![
                Segment::Line {
                    start: pt(5_000_000, 12_000_000),
                    end: pt(10_000_000, 12_000_000),
                },
                Segment::Arc {
                    start: pt(10_000_000, 12_000_000),
                    end: pt(12_000_000, 14_000_000),
                    sweep: Udeg::new(90_000_000).unwrap(),
                },
            ],
        },
    );
    for (vid, x) in [(id(41), 12_000_000), (id(42), 14_000_000)] {
        b.vias.insert(
            vid,
            Via {
                net,
                at: pt(x, 17_000_000),
                drill: nm(300_000),
                diameter: nm(600_000),
                from_layer: top,
                to_layer: bottom,
            },
        );
    }
    b.zones.insert(
        id(50),
        Zone {
            net,
            layer: bottom,
            outline: vec![
                pt(1_000_000, 1_000_000),
                pt(29_000_000, 1_000_000),
                pt(29_000_000, 19_000_000),
            ],
            clearance: nm(200_000),
            cutouts: Vec::new(),
        },
    );
    b
}

fn file<'a>(set: &'a FabSet, path: &str) -> &'a str {
    set.files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no file {path}"))
        .text()
}

fn codes_of(set: &FabSet) -> Vec<String> {
    set.diagnostics
        .iter()
        .filter_map(|d| d.code.as_deref().map(str::to_owned))
        .collect()
}

#[test]
fn the_layer_files_carry_the_x2_attributes() {
    let f = fixture();
    let set = build(&f, &Profile::default()).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let top = file(&set, "layers/02_top_copper.gbr");
    assert!(top.contains(&format!(
        "%TF.GenerationSoftware,EH3D,PHOENIX-PCB,{version}*%"
    )));
    assert!(top.contains("%TF.FileFunction,Copper,L1,Top*%"));
    assert!(top.contains("%TF.FilePolarity,Positive*%"));
    assert!(file(&set, "layers/01_bottom_copper.gbr").contains("%TF.FileFunction,Copper,L2,Bot*%"));
    let mask = file(&set, "layers/03_top_mask.gbr");
    assert!(mask.contains("%TF.FileFunction,Soldermask,Top*%"));
    assert!(mask.contains("%TF.FilePolarity,Negative*%"));
    let paste = file(&set, "layers/04_top_paste.gbr");
    assert!(paste.contains("%TF.FileFunction,Paste,Top*%"));
    assert!(paste.contains("%TF.FilePolarity,Positive*%"));
    assert!(file(&set, "layers/05_top_silk.gbr").contains("%TF.FileFunction,Legend,Top*%"));
    let outline = file(&set, "layers/06_outline.gbr");
    assert!(outline.contains("%TF.FileFunction,Profile,NP*%"));
    assert!(!outline.contains("FilePolarity"));
    // the attributes are read back as file attributes
    let read = eh3d_parser_gerber::parse(top);
    let names: Vec<&str> = read.attributes.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(
        names,
        vec![".GenerationSoftware", ".FileFunction", ".FilePolarity"]
    );
}

#[test]
fn mask_openings_grow_and_paste_openings_shrink_by_the_profile() {
    let f = fixture();
    let mut profile = Profile::default();
    profile.gerber.mask_expansion_nm = 50_000;
    profile.gerber.paste_shrink_nm = 100_000;
    let set = build(&f, &profile).unwrap();
    let has_rect = |text: &str, w: f64, h: f64| {
        let read = eh3d_parser_gerber::parse(text);
        assert!(read.is_clean(), "{:?}", read.diagnostics);
        read.apertures.values().any(|a| {
            matches!(a, Aperture::Rectangle { x, y, .. }
                if (x - w).abs() < 1e-9 && (y - h).abs() < 1e-9)
        })
    };
    // the 1.0 x 2.0 mm pad: 0.05 mm more per side in the mask, 0.1 mm less per side in the paste
    assert!(has_rect(file(&set, "layers/03_top_mask.gbr"), 1.1, 2.1));
    assert!(has_rect(file(&set, "layers/04_top_paste.gbr"), 0.8, 1.8));
    assert!(has_rect(file(&set, "layers/02_top_copper.gbr"), 1.0, 2.0));
}

#[test]
fn the_decimals_of_the_profile_change_the_coordinates() {
    let f = fixture();
    let mut profile = Profile::default();
    profile.gerber.decimal_digits = 3;
    let set = build(&f, &profile).unwrap();
    let text = file(&set, "layers/02_top_copper.gbr");
    assert!(text.contains("%FSLAX43Y43*%"));
    assert!(text.contains("X10000Y12000D01*"), "{text}");
    assert!(verify(&f, &profile, &set).is_empty());
}

#[test]
fn drills_go_to_a_plated_and_a_not_plated_file() {
    let f = fixture();
    let set = build(&f, &Profile::default()).unwrap();
    // plated: 2 vias, and per component with the SOIC footprint a round and an oblong pad
    let plated = eh3d_parser_excellon::parse(file(&set, "layers/drill_pth.drl"));
    assert!(plated.is_clean(), "{:?}", plated.diagnostics);
    assert_eq!(plated.drills.len(), 2 + 2 * 2);
    assert!(plated.slots.is_empty());
    let diameters: Vec<f64> = plated.tools.values().map(|t| t.diameter).collect();
    assert_eq!(diameters.len(), 3);
    assert!(diameters.windows(2).all(|w| w[0] < w[1]), "{diameters:?}");
    assert!((diameters[0] - 0.3).abs() < 1e-9);
    // not plated: the mounting hole of the two components
    let not_plated = eh3d_parser_excellon::parse(file(&set, "layers/drill_npth.drl"));
    assert_eq!(not_plated.drills.len(), 2);
    assert!((not_plated.tools[&1].diameter - 3.2).abs() < 1e-9);
    let text = file(&set, "layers/drill_pth.drl");
    assert!(text.contains("TF.FileFunction,Plated,1,2,PTH"));
    assert!(text.contains("TF.GenerationSoftware,EH3D,PHOENIX-PCB,"));
    assert!(text.contains("METRIC"));
    assert!(file(&set, "layers/drill_npth.drl").contains("TF.FileFunction,NonPlated,1,2,NPTH"));
    assert!(codes_of(&set).contains(&codes::SLOT_AS_HOLE.to_string()));
}

#[test]
fn an_oblong_pad_is_a_slot_when_the_profile_asks_for_it() {
    let f = fixture();
    let mut profile = Profile::default();
    profile.drill.oblong_as_slot = true;
    let set = build(&f, &profile).unwrap();
    let text = file(&set, "layers/drill_pth.drl");
    assert!(text.contains("G85"));
    let plated = eh3d_parser_excellon::parse(text);
    assert!(plated.is_clean(), "{:?}", plated.diagnostics);
    // R1 is on a right angle and R2 is turned by 30 degrees: both give a slot
    assert_eq!(plated.slots.len(), 2);
    assert_eq!(plated.drills.len(), 2 + 2);
    // R2 is on the bottom: its pad (0, 4) is mirrored and turned to (-2, 3.4641) from (20, 10)
    // and the slot of 1.0 mm between its ends lies at 30 degrees
    let tilted = plated
        .slots
        .iter()
        .find(|s| s.from.x > 14.0)
        .expect("the slot of R2");
    for (found, expected) in [
        (tilted.from.x, 17.566_987),
        (tilted.from.y, 13.214_102),
        (tilted.to.x, 18.433_013),
        (tilted.to.y, 13.714_102),
    ] {
        assert!((found - expected).abs() < 2e-6, "{found} {expected}");
    }
    let slot = *plated
        .slots
        .iter()
        .find(|s| s.from.x < 14.0)
        .expect("the slot of R1");
    // the pad is 3.0 x 1.5 mm with a 1.0 mm drill: a slot 2.0 mm long, along X, at (10, 14)
    assert!((slot.from.y - 14.0).abs() < 1e-9 && (slot.to.y - 14.0).abs() < 1e-9);
    assert!((slot.to.x - slot.from.x - 1.0).abs() < 1e-9);
    assert!(!codes_of(&set).contains(&codes::SLOT_ROTATION.to_string()));
    assert!(verify(&f, &profile, &set).is_empty());
}

#[test]
fn the_fixed_style_declares_its_format() {
    let f = fixture();
    let mut profile = Profile::default();
    profile.drill.style = eh3d_phoenix_export::profile::DrillStyle::Fixed;
    let set = build(&f, &profile).unwrap();
    let text = file(&set, "layers/drill_pth.drl");
    assert!(text.contains("FILE_FORMAT=3:3"), "{text}");
    assert!(verify(&f, &profile, &set).is_empty());
}

fn placement_rows(set: &FabSet, path: &str) -> Vec<Vec<String>> {
    parse_csv(file(set, path), ',')
}

#[test]
fn the_placement_file_orders_the_parts_and_applies_the_bottom_rule() {
    let f = fixture();
    let rows_for = |rule: BottomRotation| {
        let mut profile = Profile::default();
        profile.placement.bottom_rotation = rule;
        let set = build(&f, &profile).unwrap();
        placement_rows(&set, "layers/placement.csv")
    };
    let keep = rows_for(BottomRotation::Keep);
    assert_eq!(
        keep[0],
        vec!["Ref", "Value", "Package", "X_mm", "Y_mm", "Rotation", "Side"]
    );
    let refs: Vec<&str> = keep.iter().skip(1).map(|r| r[0].as_str()).collect();
    assert_eq!(refs, vec!["C2", "C10", "R1", "R2"]);
    assert_eq!(
        keep[1],
        vec!["C2", "100n", "0603", "8.0000", "15.0000", "0.00", "top"]
    );
    assert_eq!(keep[2][5], "90.00");
    let r2 = |rows: &[Vec<String>]| rows[4].clone();
    assert_eq!(
        r2(&keep),
        vec!["R2", "10k", "SOIC", "20.0000", "10.0000", "30.00", "bottom"]
    );
    assert_eq!(r2(&rows_for(BottomRotation::Mirror))[5], "330.00");
    assert_eq!(r2(&rows_for(BottomRotation::HalfTurn))[5], "210.00");
    // the top parts do not change with the rule
    assert_eq!(rows_for(BottomRotation::HalfTurn)[3][5], "0.00");
}

#[test]
fn the_origin_of_the_placement_can_be_the_corner_of_the_outline() {
    let mut f = fixture();
    f.outline = vec![
        pt(1_000_000, 2_000_000),
        pt(30_000_000, 2_000_000),
        pt(30_000_000, 20_000_000),
    ];
    let mut profile = Profile::default();
    profile.placement.origin = eh3d_phoenix_export::profile::Origin::OutlineMin;
    let set = build(&f, &profile).unwrap();
    let rows = placement_rows(&set, "layers/placement.csv");
    assert_eq!(rows[3][3], "9.0000");
    assert_eq!(rows[3][4], "8.0000");
}

#[test]
fn the_bill_of_materials_groups_by_value_and_package() {
    let f = fixture();
    let set = build(&f, &Profile::default()).unwrap();
    let rows = parse_csv(file(&set, "layers/bom.csv"), ',');
    assert_eq!(
        rows,
        vec![
            vec!["Designators", "Quantity", "Value", "Package"],
            vec!["C2 C10", "2", "100n", "0603"],
            vec!["R1 R2", "2", "10k", "SOIC"],
        ]
    );
}

#[test]
fn a_board_without_components_gives_files_with_only_a_header() {
    let set = build(&Board::default(), &Profile::default()).unwrap();
    assert!(codes_of(&set).contains(&codes::NO_COMPONENTS.to_string()));
    assert_eq!(placement_rows(&set, "layers/placement.csv").len(), 1);
    assert_eq!(placement_rows(&set, "layers/bom.csv").len(), 1);
    assert!(set
        .files
        .iter()
        .all(|f| !matches!(f.role, FileRole::Drill { .. })));
    assert!(verify(&Board::default(), &Profile::default(), &set).is_empty());
}

#[test]
fn the_same_board_gives_the_same_bytes_in_every_form() {
    let profile = Profile::default();
    let a = build(&fixture(), &profile).unwrap();
    let b = build(&fixture(), &profile).unwrap();
    assert_eq!(a.files, b.files);
    assert_eq!(a.manifest().unwrap(), b.manifest().unwrap());
    let pa = export_package_reproducible(&fixture(), &profile).unwrap();
    let pb = export_package_reproducible(&fixture(), &profile).unwrap();
    assert_eq!(
        pa.package.to_bytes().unwrap(),
        pb.package.to_bytes().unwrap()
    );
    // another board gives another identity
    let mut other = fixture();
    other.components.get_mut(&id(30)).unwrap().value = "22k".into();
    let pc = export_package_reproducible(&other, &profile).unwrap();
    assert_ne!(pa.package.metadata.id, pc.package.metadata.id);
}

#[test]
fn the_manifest_lists_every_file_with_its_sum() {
    let f = fixture();
    let set = build(&f, &Profile::default()).unwrap();
    let manifest: serde_json::Value = serde_json::from_slice(&set.manifest().unwrap()).unwrap();
    assert_eq!(manifest["algorithm"], "sha256");
    let files = manifest["files"].as_object().unwrap();
    assert_eq!(files.len(), set.files.len());
    for file in &set.files {
        let entry = &files[file.folder_name()];
        assert_eq!(entry["sha256"], eh3d_container::sha256_hex(&file.bytes));
        assert_eq!(entry["size"], file.bytes.len());
    }
}

#[test]
fn the_folder_holds_the_files_and_the_manifest() {
    let f = fixture();
    let set = build(&f, &Profile::default()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("fab");
    set.write_folder(&out).unwrap();
    for file in &set.files {
        assert_eq!(
            std::fs::read(out.join(file.folder_name())).unwrap(),
            file.bytes
        );
    }
    assert_eq!(
        std::fs::read(out.join("manifest.json")).unwrap(),
        set.manifest().unwrap()
    );
    // a path below a file cannot be created
    let blocked = out.join("manifest.json").join("inside");
    let error = set.write_folder(&blocked).unwrap_err();
    assert_eq!(error.code(), codes::OUTPUT_FAILED);
}

#[test]
fn a_file_that_is_already_in_the_folder_is_never_replaced() {
    let f = fixture();
    let set = build(&f, &Profile::default()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let name = set.files.last().unwrap().folder_name().to_owned();
    std::fs::write(dir.path().join(&name), b"mine").unwrap();
    let error = set.write_folder(dir.path()).unwrap_err();
    assert_eq!(error.code(), codes::OUTPUT_FAILED);
    assert_eq!(std::fs::read(dir.path().join(&name)).unwrap(), b"mine");
    // nothing else was written before the refusal
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    // a second write into the folder of a first one is refused too
    let out = dir.path().join("fab");
    set.write_folder(&out).unwrap();
    assert!(set.write_folder(&out).is_err());
}

#[test]
fn the_package_has_the_layers_and_the_assembly_files() {
    let f = fixture();
    let options = ExportOptions {
        project_id: uuid::Uuid::from_u128(7),
        created: chrono::DateTime::UNIX_EPOCH,
        outline_width: nm(100_000),
    };
    let out = export_package_with(&f, &options, &Profile::default()).unwrap();
    let names: Vec<&str> = out.package.entry_names().collect();
    for expected in [
        "layers/01_bottom_copper.gbr",
        "layers/drill_pth.drl",
        "layers/drill_npth.drl",
        "layers/placement.csv",
        "layers/bom.csv",
    ] {
        assert!(names.contains(&expected), "{expected}");
    }
    // the layers and the drills are named in the metadata, the CSV files are not
    assert_eq!(out.package.metadata.layers.len(), 8);
    let bytes = out.package.to_bytes().unwrap();
    let read = eh3d_common::Package::read(std::io::Cursor::new(bytes)).unwrap();
    assert_eq!(read.entry_names().count(), 10);
}

#[test]
fn the_check_finds_nothing_in_a_good_set_and_finds_what_is_lost() {
    let f = fixture();
    let profile = Profile::default();
    let set = build(&f, &profile).unwrap();
    assert!(verify(&f, &profile, &set).is_empty());

    let found = |set: &FabSet| -> Vec<String> {
        verify(&f, &profile, set)
            .iter()
            .filter_map(|d| d.code.as_ref().map(|c| c.to_string()))
            .collect()
    };
    let edit = |set: &mut FabSet, path: &str, change: &dyn Fn(&str) -> String| {
        let file = set.files.iter_mut().find(|f| f.path == path).unwrap();
        file.bytes = change(file.text()).into_bytes();
    };

    // a pad lost from the top copper
    let mut lost = set.clone();
    edit(&mut lost, "layers/02_top_copper.gbr", &|t: &str| {
        let at = t.find("D03*\n").unwrap();
        let start = t[..at].rfind('\n').unwrap() + 1;
        format!("{}{}", &t[..start], &t[at + 5..])
    });
    assert_eq!(found(&lost), vec![codes::VERIFY_MISMATCH]);

    // a zone lost from the bottom copper
    let mut no_zone = set.clone();
    edit(&mut no_zone, "layers/01_bottom_copper.gbr", &|t: &str| {
        let start = t.find("G36*\n").unwrap();
        let end = t.find("G37*\n").unwrap() + 5;
        format!("{}{}", &t[..start], &t[end..])
    });
    assert!(found(&no_zone).iter().any(|c| c == codes::VERIFY_MISMATCH));

    // an outline that is larger than the board
    let mut wide = set.clone();
    edit(&mut wide, "layers/06_outline.gbr", &|t: &str| {
        t.replace("X30000000", "X31000000")
    });
    assert!(found(&wide).iter().any(|c| c == codes::VERIFY_MISMATCH));

    // a drill file lost, a drill file emptied
    let mut no_drill = set.clone();
    no_drill
        .files
        .retain(|f| f.role != FileRole::Drill { plated: true });
    assert_eq!(found(&no_drill), vec![codes::VERIFY_MISMATCH]);
    let mut empty_drill = set.clone();
    edit(&mut empty_drill, "layers/drill_pth.drl", &|_: &str| {
        "garbage".to_owned()
    });
    assert!(!found(&empty_drill).is_empty());

    // a part lost from the placement file and from the bill of materials
    let mut short = set.clone();
    edit(&mut short, "layers/placement.csv", &|t: &str| {
        t.lines()
            .take(3)
            .map(|l| format!("{l}\n"))
            .collect::<String>()
    });
    assert!(found(&short).iter().any(|c| c == codes::VERIFY_MISMATCH));
    let mut thin = set.clone();
    edit(&mut thin, "layers/bom.csv", &|t: &str| {
        t.lines()
            .take(2)
            .map(|l| format!("{l}\n"))
            .collect::<String>()
    });
    assert!(found(&thin).iter().any(|c| c == codes::VERIFY_MISMATCH));
}

#[test]
fn profiles_come_from_the_file_and_errors_have_their_codes() {
    let text = include_str!("../../../config/export_profiles.json");
    let set = ProfileSet::from_json(text).unwrap();
    let jlc = set.get("jlc-like").unwrap();
    let f = fixture();
    let built = build(&f, jlc).unwrap();
    assert!(verify(&f, jlc, &built).is_empty());
    let rows = parse_csv(file(&built, "layers/positions.csv"), ',');
    assert_eq!(
        rows[0],
        vec![
            "Designator",
            "Val",
            "Package",
            "Mid X",
            "Mid Y",
            "Rotation",
            "Layer"
        ]
    );
    // R2: bottom, 30 degrees, a half turn added, written without decimals
    assert_eq!(
        rows[4],
        vec!["R2", "10k", "SOIC", "20.0000", "10.0000", "210", "Bottom"]
    );
    let bom = parse_csv(file(&built, "layers/bom_assembly.csv"), ',');
    assert_eq!(bom[1], vec!["100n", "C2,C10", "0603", "2"]);
    // the oblong pad of R1 is a slot in this profile
    assert!(file(&built, "layers/drill_pth.drl").contains("G85"));

    let missing = set.get("nothing").unwrap_err();
    assert_eq!(missing.code(), codes::PROFILE_NOT_FOUND);
    assert_eq!(
        missing.diagnostic().code.as_deref(),
        Some(codes::PROFILE_NOT_FOUND)
    );
    let mut bad = Profile::default();
    bad.gerber.decimal_digits = 0;
    assert_eq!(build(&f, &bad).unwrap_err().code(), codes::PROFILE_INVALID);
}

fn with_level(level: X2Level) -> Profile {
    let mut profile = Profile::default();
    profile.gerber.x2.level = level;
    profile
}

fn layer_files(set: &FabSet) -> Vec<&str> {
    set.files
        .iter()
        .filter(|f| matches!(f.role, FileRole::Layer { .. }))
        .map(|f| f.text())
        .collect()
}

#[test]
fn the_default_level_writes_what_it_always_wrote() {
    let f = fixture();
    let set = build(&f, &Profile::default()).unwrap();
    for text in layer_files(&set) {
        assert!(!text.contains("%TA"), "{text}");
        assert!(!text.contains("%TO"), "{text}");
        assert!(!text.contains("%TD"), "{text}");
        assert!(!text.contains(".ProjectId"), "{text}");
        assert!(!text.contains(".Part"), "{text}");
    }
    let drill = file(&set, "layers/drill_pth.drl");
    assert!(!drill.contains("TA."));
    assert!(drill.contains("TF.FileFunction,Plated,1,2,PTH\n"));
    // the other levels keep the layers, the order and the geometry of the default level
    let full = build(&f, &with_level(X2Level::Full)).unwrap();
    assert_eq!(full.files.len(), set.files.len());
    for (a, b) in set.files.iter().zip(&full.files) {
        assert_eq!(a.path, b.path);
    }
}

#[test]
fn plain_x1_has_no_attribute_at_all() {
    let f = fixture();
    let profile = with_level(X2Level::X1);
    let set = build(&f, &profile).unwrap();
    for text in layer_files(&set) {
        assert!(!text.contains("%T"), "{text}");
        assert!(text.ends_with("M02*\n"));
    }
    assert!(!file(&set, "layers/drill_pth.drl").contains("#@!"));
    assert!(!file(&set, "layers/drill_npth.drl").contains("#@!"));
    assert!(verify(&f, &profile, &set).is_empty());
}

#[test]
fn the_file_level_adds_the_project_the_coordinates_and_the_part() {
    let f = fixture();
    let profile = with_level(X2Level::File);
    let set = build(&f, &profile).unwrap();
    let id = derived_project_id("Fab board").hyphenated().to_string();
    let top = file(&set, "layers/02_top_copper.gbr");
    assert!(
        top.contains(&format!("%TF.ProjectId,Fab board,{id},1*%")),
        "{top}"
    );
    assert!(top.contains("%TF.SameCoordinates,Original*%"));
    assert!(top.contains("%TF.Part,Single*%"));
    assert!(!top.contains("CreationDate"));
    assert!(!top.contains("%TA"));
    assert!(!top.contains("%TO"));
    let names: Vec<String> = eh3d_parser_gerber::parse(top)
        .attributes
        .iter()
        .map(|a| a.name.clone())
        .collect();
    assert_eq!(
        names,
        vec![
            ".GenerationSoftware",
            ".ProjectId",
            ".SameCoordinates",
            ".FileFunction",
            ".FilePolarity",
            ".Part"
        ]
    );
    // the outline has no polarity; the drill file has the same project and no polarity
    assert!(!file(&set, "layers/06_outline.gbr").contains("FilePolarity"));
    let drill = file(&set, "layers/drill_pth.drl");
    assert!(drill.contains(&format!("TF.ProjectId,Fab board,{id},1")));
    assert!(drill.contains("TF.FileFunction,Plated,1,2,PTH,Drill"));
    assert!(drill.contains("TF.Part,Single"));
    assert!(!drill.contains("FilePolarity"));
    assert!(verify(&f, &profile, &set).is_empty());
}

#[test]
fn the_creation_date_only_appears_when_the_profile_gives_it() {
    let f = fixture();
    let mut profile = with_level(X2Level::File);
    let set = build(&f, &profile).unwrap();
    assert!(layer_files(&set)
        .iter()
        .all(|t| !t.contains("CreationDate")));
    profile.gerber.x2.creation_date = Some("2000-01-01T00:00:00+00:00".to_owned());
    profile.gerber.x2.project_id = Some("123e4567-e89b-12d3-a456-426614174000".to_owned());
    let set = build(&f, &profile).unwrap();
    let top = file(&set, "layers/02_top_copper.gbr");
    assert!(top.contains("%TF.CreationDate,2000-01-01T00:00:00+00:00*%"));
    assert!(top.contains("123e4567-e89b-12d3-a456-426614174000"));
    assert!(
        file(&set, "layers/drill_pth.drl").contains("TF.CreationDate,2000-01-01T00:00:00+00:00")
    );
}

#[test]
fn the_aperture_level_names_the_function_of_each_aperture() {
    let f = fixture();
    let profile = with_level(X2Level::Aperture);
    let set = build(&f, &profile).unwrap();
    let top = file(&set, "layers/02_top_copper.gbr");
    for function in ["Conductor", "ViaPad", "ComponentPad", "SMDPad,CuDef"] {
        assert!(
            top.contains(&format!("%TA.AperFunction,{function}*%\n%ADD")),
            "{function}"
        );
    }
    assert!(!top.contains("%TO"));
    let outline = file(&set, "layers/06_outline.gbr");
    assert!(outline.contains("%TA.AperFunction,Profile*%\n%ADD10C,0.1*%\n%TD.AperFunction*%\n"));
    // every definition follows the attribute of its function and the attribute is deleted after
    let read = eh3d_parser_gerber::parse(top);
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    let kinds: Vec<&str> = read.attributes.iter().map(|a| a.kind.as_str()).collect();
    assert_eq!(kinds.last(), Some(&"TD"));
    // the five functions of the apertures, and the two pads of R2, which are turned and so
    // written as regions with their function
    assert_eq!(kinds.iter().filter(|k| **k == "TA").count(), 7);
    // the silkscreen has no function for its strokes
    assert!(!file(&set, "layers/05_top_silk.gbr").contains("%TA"));
    assert!(verify(&f, &profile, &set).is_empty());
}

#[test]
fn the_full_level_puts_the_net_pin_and_component_on_each_object() {
    let f = fixture();
    let profile = with_level(X2Level::Full);
    let set = build(&f, &profile).unwrap();
    let top = file(&set, "layers/02_top_copper.gbr");
    assert!(top.contains("%TO.N,N*%\n"), "{top}");
    assert!(top.contains("%TO.N,N/C*%\n"));
    assert!(top.contains("%TO.P,R1,1*%\n%TO.C,R1*%\n"));
    // eight pads are on the top copper, four components
    assert_eq!(top.matches("%TO.P,").count(), 8);
    assert_eq!(top.matches("%TO.C,").count(), 4);
    assert_eq!(top.matches("%TO.N,").count(), 2);
    assert!(top.ends_with("%TD.N*%\n%TD.P*%\n%TD.C*%\nM02*\n"), "{top}");
    let read = eh3d_parser_gerber::parse(top);
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    // the mask file names the pins but not the nets; the outline has no object attribute
    let mask = file(&set, "layers/03_top_mask.gbr");
    assert!(mask.contains("%TO.P,R1,MH*%"));
    assert!(!mask.contains("%TO.N,"));
    assert!(!file(&set, "layers/06_outline.gbr").contains("%TO"));
    // the zone of the bottom copper carries its net
    let bottom = file(&set, "layers/01_bottom_copper.gbr");
    assert!(bottom.contains("%TO.N,N*%\nG36*\n"), "{bottom}");
    assert!(verify(&f, &profile, &set).is_empty());
}

#[test]
fn the_object_attributes_can_be_chosen() {
    let f = fixture();
    let mut profile = with_level(X2Level::Full);
    profile.gerber.x2.object_attributes = vec![ObjectAttribute::Net];
    let set = build(&f, &profile).unwrap();
    let top = file(&set, "layers/02_top_copper.gbr");
    assert!(top.contains("%TO.N,"));
    assert!(!top.contains("%TO.P,") && !top.contains("%TO.C,"));
    profile.gerber.x2.object_attributes = vec![ObjectAttribute::Component];
    let set = build(&f, &profile).unwrap();
    let top = file(&set, "layers/02_top_copper.gbr");
    assert!(!top.contains("%TO.N,") && !top.contains("%TO.P,"));
    assert!(top.contains("%TO.C,C10*%"));
    profile.gerber.x2.object_attributes = Vec::new();
    let set = build(&f, &profile).unwrap();
    assert!(!file(&set, "layers/02_top_copper.gbr").contains("%TO"));
}

#[test]
fn pads_that_are_fiducials_or_heatsinks_get_their_function() {
    let mut f = fixture();
    let footprint = id(11);
    f.footprints.get_mut(&footprint).unwrap().name = "Fiducial 1mm".into();
    let mut profile = with_level(X2Level::Aperture);
    let set = build(&f, &profile).unwrap();
    assert!(file(&set, "layers/02_top_copper.gbr").contains("%TA.AperFunction,FiducialPad,Local*%"));
    profile.gerber.x2.fiducial_scope = FiducialScope::Global;
    let set = build(&f, &profile).unwrap();
    assert!(
        file(&set, "layers/02_top_copper.gbr").contains("%TA.AperFunction,FiducialPad,Global*%")
    );
    let mut g = fixture();
    let soic = id(10);
    g.footprints
        .get_mut(&soic)
        .unwrap()
        .pads
        .get_mut(&id(21))
        .unwrap()
        .number = "EP".into();
    let set = build(&g, &with_level(X2Level::Aperture)).unwrap();
    assert!(file(&set, "layers/02_top_copper.gbr").contains("%TA.AperFunction,HeatsinkPad*%"));
}

/// The fixture with the reference of the part C2 changed.
fn with_reference(refdes: &str) -> Board {
    let mut f = fixture();
    for c in f.components.values_mut() {
        if c.refdes == "C2" {
            c.refdes = refdes.into();
        }
    }
    f
}

#[test]
fn pads_of_test_points_get_their_function() {
    let f = with_reference("TP2");
    let profile = with_level(X2Level::Aperture);
    let set = build(&f, &profile).unwrap();
    let top = file(&set, "layers/02_top_copper.gbr");
    assert!(top.contains("%TA.AperFunction,TestPad*%"), "{top}");
    assert!(verify(&f, &profile, &set).is_empty());
    let read = eh3d_parser_gerber::parse(top);
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    // the board without a test point has no such function
    let plain = build(&fixture(), &profile).unwrap();
    assert!(!file(&plain, "layers/02_top_copper.gbr").contains("TestPad"));
    // a letter after the prefix: a chip and not a test point
    let chip = build(&with_reference("TPS5"), &profile).unwrap();
    assert!(!file(&chip, "layers/02_top_copper.gbr").contains("TestPad"));
    // below the level of the aperture attributes nothing is written
    let legacy = build(&f, &Profile::default()).unwrap();
    assert!(!file(&legacy, "layers/02_top_copper.gbr").contains("TestPad"));
    // the words of the profile decide, and an empty list switches the function off
    let mut other = with_level(X2Level::Aperture);
    other.gerber.x2.testpoint_prefixes = vec!["J".to_owned()];
    assert!(!file(&build(&f, &other).unwrap(), "layers/02_top_copper.gbr").contains("TestPad"));
    assert!(file(
        &build(&with_reference("J4"), &other).unwrap(),
        "layers/02_top_copper.gbr"
    )
    .contains("%TA.AperFunction,TestPad*%"));
    let mut off = with_level(X2Level::Aperture);
    off.gerber.x2.testpoint_prefixes = Vec::new();
    assert!(!file(&build(&f, &off).unwrap(), "layers/02_top_copper.gbr").contains("TestPad"));
}

#[test]
fn a_pad_the_board_marks_gets_the_test_pad_function_whatever_its_part_is_called() {
    let mut f = fixture();
    let (component, footprint) = f
        .components
        .iter()
        .find(|(_, c)| c.refdes == "C2")
        .map(|(id, c)| (*id, c.footprint))
        .unwrap();
    let pad = *f.footprints[&footprint].pads.keys().next().unwrap();
    assert!(f.mark_test_point(PadRef { component, pad }));
    // an empty list of words does not switch off a pad that is marked
    let mut profile = with_level(X2Level::Aperture);
    profile.gerber.x2.testpoint_prefixes = Vec::new();
    profile.gerber.x2.testpoint_names = Vec::new();
    let set = build(&f, &profile).unwrap();
    let top = file(&set, "layers/02_top_copper.gbr");
    assert!(top.contains("%TA.AperFunction,TestPad*%"), "{top}");
    assert!(verify(&f, &profile, &set).is_empty());
    // the same board without the mark has no such function
    f.unmark_test_point(PadRef { component, pad });
    let plain = build(&f, &profile).unwrap();
    assert!(!file(&plain, "layers/02_top_copper.gbr").contains("TestPad"));
}

#[test]
fn pads_of_a_footprint_named_as_a_test_point_get_their_function() {
    let mut f = fixture();
    f.footprints.get_mut(&id(11)).unwrap().name = "TestPoint_Pad_1.5mm".into();
    let profile = with_level(X2Level::Aperture);
    let set = build(&f, &profile).unwrap();
    assert!(file(&set, "layers/02_top_copper.gbr").contains("%TA.AperFunction,TestPad*%"));
    assert!(verify(&f, &profile, &set).is_empty());
}

#[test]
fn the_drill_tools_get_a_function_and_equal_diameters_get_two_tools() {
    let mut f = fixture();
    // a via drilled as the plated hole of pad 1
    f.vias.get_mut(&id(41)).unwrap().drill = nm(800_000);
    let profile = with_level(X2Level::Aperture);
    let set = build(&f, &profile).unwrap();
    let pth = file(&set, "layers/drill_pth.drl");
    assert!(
        pth.contains("; #@! TA.AperFunction,Plated,PTH,ViaDrill\nT01C0.3"),
        "{pth}"
    );
    assert!(
        pth.contains("; #@! TA.AperFunction,Plated,PTH,ViaDrill\nT02C0.8"),
        "{pth}"
    );
    assert!(
        pth.contains("; #@! TA.AperFunction,Plated,PTH,ComponentDrill\nT03C0.8"),
        "{pth}"
    );
    assert!(pth.contains("; #@! TD.AperFunction\n%\n"));
    let read = eh3d_parser_excellon::parse(pth);
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    assert_eq!(read.tools.len(), 4);
    let npth = file(&set, "layers/drill_npth.drl");
    assert!(
        npth.contains("; #@! TA.AperFunction,NonPlated,NPTH,MechanicalDrill\nT01C3.2"),
        "{npth}"
    );
    assert!(npth.contains("TF.FileFunction,NonPlated,1,2,NPTH,Drill"));
    assert!(verify(&f, &profile, &set).is_empty());
    // a slot makes the file a mixed one
    let mut slots = with_level(X2Level::Aperture);
    slots.drill.oblong_as_slot = true;
    let set = build(&fixture(), &slots).unwrap();
    assert!(file(&set, "layers/drill_pth.drl").contains("TF.FileFunction,Plated,1,2,PTH,Mixed"));
}

#[test]
fn text_that_a_field_cannot_hold_is_escaped_or_refused() {
    let mut f = fixture();
    f.nets.get_mut(&id(7)).unwrap().name = "A,B".into();
    let mut profile = with_level(X2Level::Full);
    let set = build(&f, &profile).unwrap();
    let top = file(&set, "layers/02_top_copper.gbr");
    assert!(top.contains("%TO.N,A\\u002CB*%"), "{top}");
    assert!(codes_of(&set).contains(&codes::ATTRIBUTE_ESCAPED.to_string()));
    assert!(verify(&f, &profile, &set).is_empty());
    profile.gerber.x2.strict = true;
    let error = build(&f, &profile).unwrap_err();
    assert_eq!(error.code(), codes::ATTRIBUTE_REJECTED);
    assert!(error.to_string().contains("U+002C"), "{error}");
    // a name that needs no escape is fine in strict mode
    assert!(build(&fixture(), &profile).is_ok());
    // below the object level the net names are not written, so nothing is refused
    let mut file_level = with_level(X2Level::File);
    file_level.gerber.x2.strict = true;
    assert!(build(&f, &file_level).is_ok());
}

#[test]
fn every_level_gives_the_same_bytes_every_time() {
    let f = fixture();
    for level in [
        X2Level::Legacy,
        X2Level::X1,
        X2Level::File,
        X2Level::Aperture,
        X2Level::Full,
    ] {
        let profile = with_level(level);
        let a = build(&f, &profile).unwrap();
        let b = build(&f, &profile).unwrap();
        for (x, y) in a.files.iter().zip(&b.files) {
            assert_eq!(x.bytes, y.bytes, "{}", x.path);
        }
        assert_eq!(a.manifest().unwrap(), b.manifest().unwrap());
    }
}

#[test]
fn the_x2_choices_of_a_profile_file_are_checked() {
    let ok = r#"{"format": "phoenix-export/1", "profiles": [{"name": "a", "gerber": {"x2": {
        "level": "full", "object_attributes": ["net", "pin"], "strict": true,
        "creation_date": "2000-01-01T00:00:00Z", "project_revision": "B",
        "same_coordinates": "", "fiducial_names": ["fid"], "fiducial_scope": "global",
        "heatsink_pad_numbers": ["EP", "TAB"],
        "testpoint_prefixes": ["TP", "J"], "testpoint_names": ["tp pad"]}}}]}"#;
    let set = ProfileSet::from_json(ok).unwrap();
    let x2 = &set.get("a").unwrap().gerber.x2;
    assert_eq!(x2.level, X2Level::Full);
    assert!(x2.strict && x2.writes(ObjectAttribute::Pin) && !x2.writes(ObjectAttribute::Component));
    assert_eq!(x2.fiducial_scope, FiducialScope::Global);
    assert_eq!(x2.testpoint_prefixes, vec!["TP".to_owned(), "J".to_owned()]);
    assert_eq!(x2.testpoint_names, vec!["tp pad".to_owned()]);
    for text in [
        r#"{"level": "everything"}"#,
        r#"{"unknown": 1}"#,
        r#"{"creation_date": "yesterday"}"#,
        r#"{"project_id": "not-a-uuid"}"#,
        r#"{"project_revision": ""}"#,
        r#"{"project_revision": "a,b"}"#,
        r#"{"same_coordinates": "a*b"}"#,
        r#"{"object_attributes": ["net", "net"]}"#,
        r#"{"object_attributes": ["colour"]}"#,
        r#"{"fiducial_names": [" "]}"#,
        r#"{"heatsink_pad_numbers": [""]}"#,
        r#"{"testpoint_prefixes": [""]}"#,
        r#"{"testpoint_names": [" "]}"#,
    ] {
        let json = format!(
            r#"{{"format": "phoenix-export/1", "profiles": [{{"name": "a", "gerber": {{"x2": {text}}}}}]}}"#
        );
        let error = ProfileSet::from_json(&json).unwrap_err();
        assert_eq!(error.code(), codes::PROFILE_INVALID, "{text}");
    }
    let shipped =
        ProfileSet::from_json(include_str!("../../../config/export_profiles.json")).unwrap();
    assert_eq!(
        shipped.get("x2-full").unwrap().gerber.x2.level,
        X2Level::Full
    );
    assert_eq!(shipped.get("x1").unwrap().gerber.x2.level, X2Level::X1);
    assert_eq!(
        shipped.get("generic").unwrap().gerber.x2.level,
        X2Level::Legacy
    );
}

#[test]
fn the_mixed_profile_writes_one_drill_file_with_the_tools_of_both_kinds() {
    let f = fixture();
    let mut profile = with_level(X2Level::Aperture);
    profile.drill.mixed = true;
    profile.drill.mixed_file = "all.drl".to_owned();
    let set = build(&f, &profile).unwrap();
    assert!(set
        .files
        .iter()
        .all(|x| !matches!(x.role, FileRole::Drill { .. })));
    let mixed: Vec<_> = set
        .files
        .iter()
        .filter(|x| x.role == FileRole::DrillMixed)
        .collect();
    assert_eq!(mixed.len(), 1);
    assert_eq!(mixed[0].path, "layers/all.drl");
    let text = file(&set, "layers/all.drl");
    assert!(text.contains("TF.FileFunction,MixedPlating,1,2"), "{text}");
    assert!(!text.contains("TF.FileFunction,Plated"), "{text}");
    assert!(text.contains("TA.AperFunction,Plated,PTH"));
    assert!(text.contains("TA.AperFunction,NonPlated,NPTH"));
    let read = eh3d_parser_excellon::parse(text);
    assert!(read.is_clean(), "{:?}", read.diagnostics);
    // 2 vias and 4 pads that are plated, the 2 mounting holes that are not; 3 + 1 tools
    assert_eq!(read.drills.len(), 2 + 2 * 2 + 2);
    assert_eq!(read.tools.len(), 4);
    assert!((read.tools[&4].diameter - 3.2).abs() < 1e-9);
    assert!(verify(&f, &profile, &set).is_empty());
}

#[test]
fn the_mixed_file_is_the_two_files_joined_and_always_the_same_bytes() {
    let f = fixture();
    let mut separate = with_level(X2Level::Aperture);
    let apart = build(&f, &separate).unwrap();
    let joined = eh3d_phoenix_export::drillmix::merge_plated_and_not_plated(
        Some(file(&apart, "layers/drill_pth.drl")),
        Some(file(&apart, "layers/drill_npth.drl")),
    )
    .unwrap();
    separate.drill.mixed = true;
    separate.drill.mixed_file = "all.drl".to_owned();
    let once = build(&f, &separate).unwrap();
    let twice = build(&f, &separate).unwrap();
    assert_eq!(file(&once, "layers/all.drl"), joined);
    assert_eq!(
        file(&once, "layers/all.drl"),
        file(&twice, "layers/all.drl")
    );
    let bytes = |s: &FabSet| -> Vec<(String, Vec<u8>)> {
        s.files
            .iter()
            .map(|x| (x.path.clone(), x.bytes.clone()))
            .collect()
    };
    assert_eq!(bytes(&once), bytes(&twice));
}

#[test]
fn the_mixed_profile_needs_the_level_that_names_the_tools_and_a_file_of_its_own() {
    let mut profile = Profile::default();
    profile.drill.mixed = true;
    let e = profile.validate().unwrap_err().to_string();
    assert!(e.contains("drill.mixed needs the X2 level"), "{e}");
    profile.gerber.x2.level = X2Level::Aperture;
    assert!(profile.validate().is_ok());
    profile.drill.mixed_file = "../x.drl".to_owned();
    assert!(profile.validate().is_err());
    profile.drill.mixed_file = "drill_pth.drl".to_owned();
    let e = profile.validate().unwrap_err().to_string();
    assert!(e.contains("used twice"), "{e}");
    // a profile file can ask for it by two keys
    let text = r#"{"format": "phoenix-export/1", "profiles": [{"name": "m", "gerber": {"x2": {"level": "full"}}, "drill": {"mixed": true}}]}"#;
    let set = ProfileSet::from_json(text).unwrap();
    let m = set.get("m").unwrap();
    assert!(m.drill.mixed);
    assert_eq!(m.drill.mixed_file, "{board}.drl");
}

#[test]
fn the_mixed_file_is_in_the_package_and_a_lost_mixed_file_is_found() {
    let f = fixture();
    let mut profile = with_level(X2Level::Aperture);
    profile.drill.mixed = true;
    let set = build(&f, &profile).unwrap();
    let mut lost = set.clone();
    lost.files.retain(|x| x.role != FileRole::DrillMixed);
    let found = verify(&f, &profile, &lost);
    assert!(
        found.iter().any(|d| d.message.contains("no file for them")),
        "{found:?}"
    );
}

// ---- the name of the writer profile in every file ----------------------------------------------------

/// The text of a file without the line that names the writer profile.
fn without_stamp(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|l| !l.contains(eh3d_phoenix_model::writer_profile::LABEL))
        .collect()
}

#[test]
fn every_gerber_and_excellon_file_carries_the_profile_once_and_the_csv_files_do_not() {
    let set = build(&fixture(), &Profile::default()).unwrap();
    assert_eq!(set.writer_profile, "phoenix-export/1:generic");
    let mut stamped = 0;
    for f in &set.files {
        let text = f.text();
        match f.role {
            FileRole::Placement | FileRole::Bom => {
                assert_eq!(
                    eh3d_phoenix_model::writer_profile::count(text),
                    0,
                    "{}",
                    f.path
                );
            }
            _ => {
                stamped += 1;
                assert_eq!(
                    eh3d_phoenix_model::writer_profile::count(text),
                    1,
                    "{}",
                    f.path
                );
                assert_eq!(
                    eh3d_phoenix_model::writer_profile::find(text).as_deref(),
                    Some("phoenix-export/1:generic"),
                    "{}",
                    f.path
                );
            }
        }
    }
    // the layers and the two drill files of the fixture
    assert!(stamped >= 8, "{stamped}");
}

#[test]
fn the_profile_is_the_first_line_of_a_gerber_file_and_the_line_after_m48_of_a_drill_file() {
    let set = build(&fixture(), &Profile::default()).unwrap();
    for f in &set.files {
        let first_two: Vec<&str> = f.text().lines().take(2).collect();
        match f.role {
            FileRole::Layer { .. } => assert_eq!(
                first_two[0], "G04 EH3D writer profile: phoenix-export/1:generic*",
                "{}",
                f.path
            ),
            FileRole::Drill { .. } | FileRole::DrillMixed | FileRole::DrillSpan { .. } => {
                assert_eq!(first_two[0], "M48", "{}", f.path);
                assert_eq!(
                    first_two[1], "; EH3D writer profile: phoenix-export/1:generic",
                    "{}",
                    f.path
                );
            }
            _ => {}
        }
    }
}

#[test]
fn the_comment_says_the_profile_and_nothing_else() {
    let set = build(&fixture(), &Profile::default()).unwrap();
    for f in &set.files {
        for line in f.text().lines() {
            if line.contains(eh3d_phoenix_model::writer_profile::LABEL) {
                assert!(
                    line == "G04 EH3D writer profile: phoenix-export/1:generic*"
                        || line == "; EH3D writer profile: phoenix-export/1:generic",
                    "{}: {line}",
                    f.path
                );
            }
        }
    }
}

#[test]
fn the_files_with_the_profile_are_the_same_bytes_every_time_and_a_check_reads_them() {
    let f = fixture();
    let profile = Profile::default();
    let a = build(&f, &profile).unwrap();
    let b = build(&f, &profile).unwrap();
    for (x, y) in a.files.iter().zip(&b.files) {
        assert_eq!(x.path, y.path);
        assert_eq!(x.bytes, y.bytes, "{}", x.path);
    }
    assert_eq!(a.manifest().unwrap(), b.manifest().unwrap());
    // the files with the comment are read back by the check and by the parser of Gerber files
    assert!(verify(&f, &profile, &a).is_empty());
    let top = eh3d_parser_gerber::parse(file(&a, "layers/02_top_copper.gbr"));
    let names: Vec<&str> = top.attributes.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(
        names,
        vec![".GenerationSoftware", ".FileFunction", ".FilePolarity"]
    );
}

#[test]
fn another_name_changes_the_comment_and_nothing_else() {
    let f = fixture();
    let other = Profile {
        name: "my-maker_2.0".to_owned(),
        ..Profile::default()
    };
    let a = build(&f, &Profile::default()).unwrap();
    let b = build(&f, &other).unwrap();
    assert_eq!(b.writer_profile, "phoenix-export/1:my-maker_2.0");
    assert_eq!(a.files.len(), b.files.len());
    for (x, y) in a.files.iter().zip(&b.files) {
        assert_eq!(x.path, y.path);
        assert_eq!(
            without_stamp(x.text()),
            without_stamp(y.text()),
            "{}",
            x.path
        );
        match x.role {
            FileRole::Placement | FileRole::Bom => assert_eq!(x.bytes, y.bytes),
            _ => assert_ne!(x.bytes, y.bytes, "{}", x.path),
        }
    }
}

#[test]
fn the_profiles_of_the_files_and_of_the_makers_each_stamp_their_own_name() {
    let f = fixture();
    let own = ProfileSet::from_json(include_str!("../../../config/export_profiles.json")).unwrap();
    let makers =
        ProfileSet::from_json(include_str!("../../../config/export_profiles_makers.json")).unwrap();
    let mut seen = 0;
    for profile in own.profiles.iter().chain(&makers.profiles) {
        let set = build(&f, profile).unwrap();
        let want = format!("phoenix-export/1:{}", profile.name);
        assert_eq!(set.writer_profile, want);
        for file in &set.files {
            if !matches!(file.role, FileRole::Placement | FileRole::Bom) {
                assert_eq!(
                    eh3d_phoenix_model::writer_profile::find(file.text()).as_deref(),
                    Some(want.as_str()),
                    "{} in {}",
                    file.path,
                    profile.name
                );
            }
        }
        seen += 1;
    }
    assert!(seen >= 20, "{seen}");
}

#[test]
fn a_name_that_cannot_be_written_is_a_profile_error_and_not_a_file() {
    let f = fixture();
    for name in ["a b", "a*b", "a%b", "a--b", "é", &"a".repeat(65)] {
        let profile = Profile {
            name: name.to_owned(),
            ..Profile::default()
        };
        let error = build(&f, &profile).unwrap_err();
        assert_eq!(error.code(), codes::PROFILE_INVALID, "{name:?}");
        assert!(profile.writer_id().is_err());
    }
}

#[test]
fn names_drawn_with_a_fixed_seed_are_stamped_or_refused_by_the_one_rule() {
    // names from a generator with a fixed seed: the ones the rule accepts are stamped as they are, the
    // others are refused before any file is made
    let mut seed = 0x024_u64;
    let mut next = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        seed >> 33
    };
    let alphabet = b"abcXYZ019._- *%,";
    let f = fixture();
    let (mut accepted, mut refused) = (0, 0);
    for _ in 0..60 {
        let len = (next() % 10 + 1) as usize;
        let name: String = (0..len)
            .map(|_| char::from(alphabet[(next() as usize) % alphabet.len()]))
            .collect();
        let profile = Profile {
            name: name.clone(),
            ..Profile::default()
        };
        let usable =
            eh3d_phoenix_model::writer_profile::identity("phoenix-export/1", &name).is_ok();
        match build(&f, &profile) {
            Ok(set) => {
                assert!(usable, "{name:?}");
                assert_eq!(set.writer_profile, format!("phoenix-export/1:{name}"));
                accepted += 1;
            }
            Err(e) => {
                assert!(!usable, "{name:?}");
                assert_eq!(e.code(), codes::PROFILE_INVALID);
                refused += 1;
            }
        }
    }
    assert!(accepted > 0 && refused > 0, "{accepted} {refused}");
}

#[test]
fn the_package_of_a_board_is_the_same_bytes_with_the_profile_and_holds_it_in_every_layer_file() {
    let profile = Profile::default();
    let a = export_package_reproducible(&fixture(), &profile).unwrap();
    let b = export_package_reproducible(&fixture(), &profile).unwrap();
    assert_eq!(a.package.to_bytes().unwrap(), b.package.to_bytes().unwrap());
    let set = build(&fixture(), &profile).unwrap();
    for f in &set.files {
        if matches!(f.role, FileRole::Layer { .. }) {
            let entry = a
                .package
                .entry(&f.path)
                .expect("the entry is in the package");
            let text = String::from_utf8_lossy(entry);
            assert_eq!(
                eh3d_phoenix_model::writer_profile::count(&text),
                1,
                "{}",
                f.path
            );
        }
    }
}
