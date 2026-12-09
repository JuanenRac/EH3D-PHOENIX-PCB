// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/tests/corpus_variants.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The ten damaged copies of a small file (empty, cut in half, cut at ten bytes, cut and padded with zeros, with garbage at the end, with a UTF-8 byte order mark, with CR LF line ends, in
//! UTF-16 of both orders and in Latin-1) given to the commands of the program that read a file: Gerber (RS-274X with file attributes, regions and aperture blocks) and Excellon, KiCad 6 to 9
//! boards, schematics, footprints, symbol libraries and projects, the older text formats of KiCad (`.sch`, `.net`, `.cmp`, `.pro`, `.brd`), EAGLE boards, schematics and libraries,
//! IPC-2581 (as XML and in a ZIP archive) and ODB++ (a tar and a zip, and a matrix in each of the ten copies). Nothing here reads a private file: the samples are the files of the corpus of
//! the repository and a few written below, small and of plain ASCII.
//!
//! What a copy must get is what the design of its reader says (`tests/corpus_helper/mod.rs` holds the table): a UTF-8 byte order mark and CR LF line ends change nothing; a text in UTF-16
//! is refused by every reader; the older formats of KiCad and the matrix of ODB++ are read strictly (UTF-16, Latin-1, garbage and zeros are refused with a stable code); the other readers
//! read text that is not UTF-8 with a note on purpose, so there it is only held that they read or refuse and never panic or take more than ten seconds. An empty file is refused.
//! Nothing was run on a real machine.

mod corpus_helper;

use corpus_helper::{judge, mutate, outcome_of_bytes, Cmd, Outcome, Policy, Variant, ALL};
use eh3d_phoenix_ipc2581::zipread::crc32;

/// How a sample is put in a file before a command reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pack {
    /// As it is.
    Plain,
    /// As the matrix of an ODB++ job in a tar.
    OdbTar,
    /// As the matrix of an ODB++ job in a zip.
    OdbZip,
}

/// A sample, the command that reads it and how its damaged copies are judged.
struct Sample {
    name: &'static str,
    ext: &'static str,
    bytes: Vec<u8>,
    cmd: Cmd,
    policy: Policy,
    pack: Pack,
    /// Whether the sample is known to be read as it is.
    must_read: bool,
}

impl Sample {
    fn new(
        name: &'static str,
        ext: &'static str,
        bytes: &[u8],
        cmd: Cmd,
        policy: Policy,
        must_read: bool,
    ) -> Sample {
        Sample {
            name,
            ext,
            bytes: bytes.to_vec(),
            cmd,
            policy,
            pack: Pack::Plain,
            must_read,
        }
    }

    fn packed(name: &'static str, pack: Pack) -> Sample {
        Sample {
            name,
            ext: if pack == Pack::OdbTar { "tar" } else { "zip" },
            bytes: MATRIX.as_bytes().to_vec(),
            cmd: Cmd::OdbImport,
            policy: Policy::OdbMatrix,
            pack,
            must_read: true,
        }
    }

    /// What the command does with these bytes in the place of the sample.
    fn run(&self, bytes: &[u8]) -> Outcome {
        match self.pack {
            Pack::Plain => outcome_of_bytes(self.cmd, self.ext, bytes),
            Pack::OdbTar => outcome_of_bytes(self.cmd, self.ext, &tar(&with_matrix(bytes))),
            Pack::OdbZip => outcome_of_bytes(self.cmd, self.ext, &stored_zip(&with_matrix(bytes))),
        }
    }
}

// ---- the files of the corpus of the repository ----

const TOP_COPPER: &[u8] = include_bytes!("../../../tests/corpus/gerber/top_copper.gtl");
const PLATED_DRILL: &[u8] = include_bytes!("../../../tests/corpus/gerber/plated.drl");
const KICAD_BOARD: &[u8] = include_bytes!("../../../tests/corpus/kicad/two_parts.kicad_pcb");
const KICAD_SCHEMATIC: &[u8] = include_bytes!("../../../tests/corpus/kicad/divider.kicad_sch");
const KICAD_FOOTPRINT: &[u8] = include_bytes!("../../../tests/corpus/kicad/r_0805.kicad_mod");
const KICAD_SYMBOLS: &[u8] = include_bytes!("../../../tests/corpus/kicad/passives.kicad_sym");
const KICAD_PROJECT: &[u8] = include_bytes!("../../../tests/corpus/kicad/board.kicad_pro");
const EAGLE_BOARD: &[u8] = include_bytes!("../../../tests/corpus/eagle/two_resistors.brd");
const EAGLE_SCHEMATIC: &[u8] = include_bytes!("../../../tests/corpus/eagle/divider.sch");
const EAGLE_LIBRARY: &[u8] = include_bytes!("../../../tests/corpus/eagle/parts.lbr");

// ---- the files written here ----

/// A Gerber file with file attributes, a region and an aperture block (which the reader skips and says so).
const GERBER_REGION: &str = "%TF.FileFunction,Copper,L1,Top*%\n%FSLAX46Y46*%\n%MOMM*%\n%ADD10C,0.1*%\nG36*\nX0Y0D02*\nG01*\nX1000000Y0D01*\nX1000000Y1000000D01*\nX0Y0D01*\nG37*\n%ABD11*%\nX5Y5D03*\n%AB*%\nD10*\nX2000000Y2000000D03*\nM02*\n";

const LEGACY_SCHEMATIC: &str = "EESchema Schematic File Version 4\nEELAYER 30 0\nEELAYER END\n$Descr A4 11693 8268\nSheet 1 2\nTitle \"Top\"\n$EndDescr\n$Comp\nL Device:R R1\nU 1 1 5A000001\nP 4000 3000\nF 0 \"R1\" H 4030 3050 50  0000 L CNN\nF 1 \"10k\" H 4030 2950 50  0000 L CNN\nF 2 \"Resistor_SMD:R_0603\" V 3930 3000 50  0001 C CNN\n$EndComp\nWire Wire Line\n\t4000 3150 4000 3350\nConnection ~ 4000 3150\nText Label 3000 3000 0 60 ~ 0\nIN\n$Sheet\nS 6000 3000 800 600\nU 5A00000A\nF0 \"power\" 50\nF1 \"power.sch\" 50\n$EndSheet\n$EndSCHEMATC\n";

const LEGACY_NETLIST: &str = "(export (version D)\n  (design (source top.sch) (tool \"Eeschema\"))\n  (components\n    (comp (ref R1) (value 10k) (footprint Resistor_SMD:R_0603) (libsource (lib Device) (part R)) (sheetpath (names /) (tstamps /)) (tstamp 5A000001)))\n  (nets\n    (net (code 1) (name \"/IN\") (node (ref R1) (pin 1)) (node (ref U9) (pin 2)))))\n";

const LEGACY_ASSIGNMENTS: &str = "Cmp-Mod V01 Created by CvPcb (5.1.6)\n\nBeginCmp\nTimeStamp = /5A000001;\nReference = R1;\nValeurCmp = 10k;\nIdModule  = Resistor_SMD:R_0603;\nEndCmp\n\nEndListe\n";

const LEGACY_PROJECT: &str = "update=Mon 01 Jan 2000\nversion=1\nlast_client=kicad\n[eeschema/libraries]\nLibName1=Device\n[pcbnew]\nversion=1\n";

const LEGACY_BOARD: &str = "PCBNEW-BOARD Version 1 date Mon 01 Jan 2000\n$GENERAL\nLayerCount 2\nNmodule 3\n$EndGENERAL\n$MODULE a\n$EndMODULE a\n$EndBOARD\n";

const IPC2581: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<IPC-2581 revision="C" xmlns="http://webstds.ipc.org/2581">
 <Content roleRef="Owner"><FunctionMode mode="FULL" level="1"/><StepRef name="b"/></Content>
 <Ecad name="b">
  <CadHeader units="MICRON">
   <Spec name="CORE"><General type="MATERIAL"><Property text="Laminate A"/></General><Dielectric type="DIELECTRIC_CONSTANT"><Property value="4.3"/></Dielectric><Dielectric type="LOSS_TANGENT"><Property value="0.019"/></Dielectric></Spec>
  </CadHeader>
  <CadData>
   <Layer name="TOP" layerFunction="SIGNAL" side="TOP" polarity="POSITIVE"/>
   <Layer name="D1" layerFunction="DIELCORE" side="INTERNAL" polarity="POSITIVE"/>
   <Layer name="BOT" layerFunction="SIGNAL" side="BOTTOM" polarity="POSITIVE"/>
   <Layer name="DRL" layerFunction="DRILL" side="ALL" polarity="POSITIVE"/>
   <Stackup name="S2" overallThickness="1600" tolPlus="100" tolMinus="100" whereMeasured="METAL">
    <StackupGroup name="G" thickness="1600">
     <StackupLayer layerOrGroupRef="TOP" thickness="35" sequence="1"/>
     <StackupLayer layerOrGroupRef="D1" thickness="1530" sequence="2"><SpecRef id="CORE"/></StackupLayer>
     <StackupLayer layerOrGroupRef="BOT" thickness="35" sequence="3"/>
    </StackupGroup>
   </Stackup>
   <Step name="b" type="BOARD">
    <Component refDes="R1" packageRef="P" layerRef="TOP" part="X" mountType="SMT"><Xform rotation="0"/><Location x="1000" y="2000"/></Component>
    <LogicalNet name="N1"><PinRef componentRef="R1" pin="1"/></LogicalNet>
    <LayerFeature layerRef="DRL"><Set><Hole name="H1" diameter="300" platingStatus="PLATED" x="10" y="20"/><Hole name="H2" diameter="600" platingStatus="NONPLATED" x="30" y="40"/></Set></LayerFeature>
    <Mystery/>
   </Step>
  </CadData>
 </Ecad>
</IPC-2581>"#;

const MATRIX: &str = "STEP {\n COL=1\n NAME=pcb\n}\nLAYER {\n ROW=1\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=top\n POLARITY=POSITIVE\n}\nLAYER {\n ROW=2\n CONTEXT=BOARD\n TYPE=DIELECTRIC\n NAME=flex_core\n ADD_TYPE=PG_FLEX\n}\nLAYER {\n ROW=3\n CONTEXT=BOARD\n TYPE=MASK\n NAME=stiff\n ADD_TYPE=STIFFENER\n}\nLAYER {\n ROW=4\n CONTEXT=BOARD\n TYPE=DRILL\n NAME=drill\n}\nLAYER {\n ROW=5\n CONTEXT=BOARD\n TYPE=SILK_SCREEN\n NAME=silk\n}\n";

/// The files of an ODB++ job; the first is the matrix.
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
    ]
}

/// The files of the job with this matrix in the place of its own.
fn with_matrix(matrix: &[u8]) -> Vec<(&str, &[u8])> {
    let mut files: Vec<(&str, &[u8])> = job_files();
    files[0] = ("job/matrix/matrix", matrix);
    files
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

/// A tar archive of the files.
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

/// A zip archive of stored entries.
fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let local = u32::try_from(out.len()).unwrap();
        let crc = crc32(data);
        let size = u32::try_from(data.len()).unwrap();
        let name_len = u16::try_from(name.len()).unwrap();
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&[0; 12]);
        central.extend_from_slice(&local.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let at = u32::try_from(out.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&u32::try_from(central.len()).unwrap().to_le_bytes());
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

// ---- the samples of each kind of file ----

fn gerber_samples() -> Vec<Sample> {
    let lossy = Policy::Lossy;
    vec![
        Sample::new(
            "gerber x2",
            "gtl",
            TOP_COPPER,
            Cmd::GerberImport,
            lossy,
            true,
        ),
        Sample::new(
            "excellon",
            "drl",
            PLATED_DRILL,
            Cmd::GerberImport,
            lossy,
            true,
        ),
        Sample::new(
            "gerber region and block",
            "gbr",
            GERBER_REGION.as_bytes(),
            Cmd::GerberImport,
            lossy,
            false,
        ),
    ]
}

fn kicad_samples() -> Vec<Sample> {
    let lossy = Policy::Lossy;
    vec![
        Sample::new(
            "board",
            "kicad_pcb",
            KICAD_BOARD,
            Cmd::KicadRead,
            lossy,
            true,
        ),
        Sample::new(
            "schematic",
            "kicad_sch",
            KICAD_SCHEMATIC,
            Cmd::KicadRead,
            lossy,
            true,
        ),
        Sample::new(
            "footprint",
            "kicad_mod",
            KICAD_FOOTPRINT,
            Cmd::KicadRead,
            lossy,
            true,
        ),
        Sample::new(
            "symbols",
            "kicad_sym",
            KICAD_SYMBOLS,
            Cmd::KicadRead,
            lossy,
            true,
        ),
        Sample::new(
            "project",
            "kicad_pro",
            KICAD_PROJECT,
            Cmd::KicadRead,
            lossy,
            true,
        ),
        Sample::new(
            "board import",
            "kicad_pcb",
            KICAD_BOARD,
            Cmd::KicadImport,
            lossy,
            true,
        ),
        Sample::new(
            "schematic import",
            "kicad_sch",
            KICAD_SCHEMATIC,
            Cmd::KicadImport,
            lossy,
            true,
        ),
    ]
}

fn legacy_samples() -> Vec<Sample> {
    let legacy = Policy::Legacy;
    let make = |name, ext, text: &str| {
        Sample::new(name, ext, text.as_bytes(), Cmd::LegacyImport, legacy, true)
    };
    vec![
        make("legacy schematic", "sch", LEGACY_SCHEMATIC),
        make("legacy netlist", "net", LEGACY_NETLIST),
        make("legacy assignments", "cmp", LEGACY_ASSIGNMENTS),
        make("legacy project", "pro", LEGACY_PROJECT),
        make("legacy board", "brd", LEGACY_BOARD),
    ]
}

fn eagle_samples() -> Vec<Sample> {
    let lossy = Policy::Lossy;
    vec![
        Sample::new(
            "eagle board",
            "brd",
            EAGLE_BOARD,
            Cmd::EagleCheck,
            lossy,
            true,
        ),
        Sample::new(
            "eagle schematic",
            "sch",
            EAGLE_SCHEMATIC,
            Cmd::EagleCheck,
            lossy,
            true,
        ),
        Sample::new(
            "eagle library",
            "lbr",
            EAGLE_LIBRARY,
            Cmd::EagleCheck,
            lossy,
            false,
        ),
    ]
}

fn ipc_samples() -> Vec<Sample> {
    let zipped = stored_zip(&[
        ("readme.txt", b"hello"),
        ("data/board.xml", IPC2581.as_bytes()),
    ]);
    vec![
        Sample::new(
            "ipc-2581 xml",
            "xml",
            IPC2581.as_bytes(),
            Cmd::Ipc2581,
            Policy::Lossy,
            true,
        ),
        Sample::new(
            "ipc-2581 zip",
            "zip",
            &zipped,
            Cmd::Ipc2581,
            Policy::Archive,
            true,
        ),
    ]
}

fn odb_samples() -> Vec<Sample> {
    let files = job_files();
    vec![
        Sample::new(
            "odb++ tar",
            "tar",
            &tar(&files),
            Cmd::OdbImport,
            Policy::Archive,
            true,
        ),
        Sample::new(
            "odb++ zip",
            "zip",
            &stored_zip(&files),
            Cmd::OdbImport,
            Policy::Archive,
            true,
        ),
        Sample::packed("odb++ matrix in a tar", Pack::OdbTar),
        Sample::packed("odb++ matrix in a zip", Pack::OdbZip),
    ]
}

// ---- the judgement ----

/// The failures of every sample and variant, as words that carry no file name.
fn failures_of(samples: &[Sample]) -> Vec<String> {
    let mut failed = Vec::new();
    for sample in samples {
        let base = sample.run(&sample.bytes);
        if matches!(base, Outcome::Panic | Outcome::Slow) {
            failed.push(format!("{} / sample: {}", sample.name, base.shown()));
        }
        for variant in ALL {
            let copy = mutate(&sample.bytes, variant);
            let got = sample.run(&copy);
            if let Some(why) = judge(sample.policy, variant, Some(&base), &got) {
                failed.push(format!("{} / {}: {why}", sample.name, variant.name()));
            }
        }
    }
    failed
}

fn every_kind() -> Vec<Sample> {
    let mut all = gerber_samples();
    all.extend(kicad_samples());
    all.extend(legacy_samples());
    all.extend(eagle_samples());
    all.extend(ipc_samples());
    all.extend(odb_samples());
    all
}

#[test]
fn the_ten_variants_are_those_of_the_suite() {
    let names: Vec<&str> = ALL.iter().map(|v| v.name()).collect();
    assert_eq!(
        names,
        [
            "vacio",
            "trunc_mitad",
            "trunc_10b",
            "nul_relleno",
            "basura_final",
            "bom_utf8",
            "crlf",
            "utf16le",
            "utf16be",
            "latin1"
        ]
    );
    for variant in ALL {
        assert_eq!(Variant::from_name(variant.name()), Some(variant));
    }
}

#[test]
fn every_sample_that_is_known_to_be_read_is_read_as_it_is() {
    for sample in every_kind().iter().filter(|s| s.must_read) {
        let got = sample.run(&sample.bytes);
        assert!(
            matches!(got, Outcome::Read(_)),
            "{}: {}",
            sample.name,
            got.shown()
        );
    }
}

#[test]
fn the_ten_copies_get_what_they_must_from_gerber_and_excellon() {
    let failed = failures_of(&gerber_samples());
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn the_ten_copies_get_what_they_must_from_the_readers_of_kicad() {
    let failed = failures_of(&kicad_samples());
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn the_ten_copies_get_what_they_must_from_the_readers_of_the_older_kicad_formats() {
    let failed = failures_of(&legacy_samples());
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn the_ten_copies_get_what_they_must_from_the_readers_of_eagle() {
    let failed = failures_of(&eagle_samples());
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn the_ten_copies_get_what_they_must_from_the_reader_of_ipc_2581() {
    let failed = failures_of(&ipc_samples());
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn the_ten_copies_get_what_they_must_from_the_reader_of_odb() {
    let failed = failures_of(&odb_samples());
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn an_empty_file_is_refused_by_every_command() {
    for sample in every_kind() {
        let got = sample.run(&[]);
        if sample.pack != Pack::Plain {
            // the matrix of a job is checked by the reader of the job, which says its own words
            assert!(
                !matches!(got, Outcome::Panic | Outcome::Slow),
                "{}: {}",
                sample.name,
                got.shown()
            );
        } else {
            assert!(
                matches!(got, Outcome::Refused(_)),
                "{}: {}",
                sample.name,
                got.shown()
            );
        }
    }
}

#[test]
fn a_utf8_mark_and_cr_lf_line_ends_change_nothing_in_gerber_and_excellon() {
    for sample in gerber_samples() {
        let base = sample.run(&sample.bytes);
        for variant in [Variant::BomUtf8, Variant::Crlf] {
            let got = sample.run(&mutate(&sample.bytes, variant));
            assert_eq!(got, base, "{} / {}", sample.name, variant.name());
        }
    }
}
