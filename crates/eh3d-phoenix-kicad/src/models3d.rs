// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/models3d.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The 3D models that the footprints of a KiCad file name, written as the table of models of the
//! 3D assembly (`docs/ASSEMBLY3D.md`).
//!
//! A footprint of KiCad 6 and later carries `(model "file" (offset (xyz x y z)) (scale (xyz x y z))
//! (rotate (xyz x y z)))`; a footprint of KiCad 5 writes `(at (xyz x y z))` where the later files
//! write `offset`. What the format says in public, and what this reader does with it:
//!
//! * the offset of the later files is in millimetres, and the `at` of KiCad 5 is in inches
//!   (25.4 mm each); the 3D assembly takes millimetres;
//! * the rotation is in degrees around the x, the y and the z axis of the model; KiCad turns the
//!   model with the z axis last and the x axis first, and its dialog counts the angles the other
//!   way round from the table of the assembly (clockwise seen from the end of the axis), so each
//!   angle changes its sign ([`ModelImportOptions::rotation_sign`]);
//! * the scale is a factor for each axis, as the table has it;
//! * the file is named with a variable of the installation of KiCad at its start
//!   (`${KICAD6_3DMODEL_DIR}/Package_SO.3dshapes/SOIC-8.wrl`): the variable is taken off and the
//!   rest is the relative name that the table needs, to be found under the folder of the table.
//!
//! The unit of KiCad 5 agrees with real boards: the `at` of the terminal block of 5.08 mm pitch is
//! 0.2 along x, which is one pitch in inches. The sense of the turn is written from the
//! documentation of the format, not checked with a model that shows it: a real footprint with a
//! turned model has to be looked at in the 3D view before the table is trusted.

use eh3d_diagnostic::Diagnostic;

use crate::conv::decode;
use crate::error::KicadError;
use crate::settings::KicadSettings;
use crate::sexpr::{parse, Node};

/// The millimetres in an inch, the unit of the `at` of KiCad 5.
const MM_PER_INCH: f64 = 25.4;
/// The largest shift or turn that is read, as a guard against a number that is not a measure.
const LIMIT: f64 = 1.0e6;
/// The largest scale of the table.
const MAX_SCALE: f64 = 1000.0;
/// The columns of the table that is written.
const HEADER: &str =
    "footprint,model,dx_mm,dy_mm,dz_mm,rot_x_deg,rot_y_deg,rot_z_deg,scale_x,scale_y,scale_z";

/// How the models are read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelImportOptions {
    /// The factor that the angle of each axis is multiplied by (1 or -1) to go from the angle of
    /// KiCad to the angle of the table. The default is -1 for the three axes; it has not been
    /// checked with a real file.
    pub rotation_sign: [f64; 3],
}

impl Default for ModelImportOptions {
    fn default() -> Self {
        ModelImportOptions {
            rotation_sign: [-1.0, -1.0, -1.0],
        }
    }
}

/// The model of a footprint as it goes in the table.
#[derive(Debug, Clone, PartialEq)]
pub struct FootprintModel {
    /// The name of the footprint as the file gives it.
    pub footprint: String,
    /// The relative name of the model file, with `/` between the folders.
    pub file: String,
    /// The shift along x, y and z in millimetres.
    pub offset_mm: [f64; 3],
    /// The turn around x, y and z in degrees of the table, from 0 to below 360.
    pub rotation_deg: [f64; 3],
    /// The scale along x, y and z.
    pub scale: [f64; 3],
}

/// A model of a footprint that is not in the table, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedModel {
    /// The name of the footprint.
    pub footprint: String,
    /// The file as the footprint names it.
    pub file: String,
    /// Why it is not in the table.
    pub reason: String,
}

/// The models found in a file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FootprintModels {
    /// The models for the table, in the order of the file, one for each footprint name.
    pub models: Vec<FootprintModel>,
    /// The models that were left out.
    pub skipped: Vec<SkippedModel>,
}

/// A number of the file, finite and within [`LIMIT`].
fn number(text: &str) -> Option<f64> {
    let value: f64 = text.parse().ok()?;
    (value.is_finite() && value.abs() <= LIMIT).then_some(value)
}

/// The three numbers of `(name (xyz x y z))` under `node`, `None` when the node is not there.
/// A node that is there but is not three numbers gives `Some(Err(()))`.
fn xyz(node: &Node, name: &str) -> Option<Result<[f64; 3], ()>> {
    let inner = node.child(name)?;
    let Some(triple) = inner.child("xyz") else {
        return Some(Err(()));
    };
    let read = |i: usize| triple.arg_text(i).and_then(number);
    Some(match (read(0), read(1), read(2)) {
        (Some(x), Some(y), Some(z)) => Ok([x, y, z]),
        _ => Err(()),
    })
}

/// The name of a model file without the variable of KiCad at its start, with `/` between the
/// folders; `None` when what is left is not a relative name under a folder.
fn relative_file(path: &str) -> Option<String> {
    let mut rest = path.trim();
    let mut variable = false;
    for (open, close) in [("${", '}'), ("$(", ')')] {
        if let Some(after) = rest.strip_prefix(open) {
            let end = after.find(close)?;
            rest = &after[end + 1..];
            variable = true;
            break;
        }
    }
    let mut name = rest.replace('\\', "/");
    if variable {
        // the slash that follows the variable is not the root of a drive
        name = name.trim_start_matches('/').to_owned();
    }
    crate::conv::is_safe_relative_name(&name).then_some(name)
}

/// Whether a model file is one the table reads: STEP or VRML 2.0.
fn readable_extension(file: &str) -> bool {
    let lower = file.to_ascii_lowercase();
    [".wrl", ".step", ".stp"].iter().any(|e| lower.ends_with(e))
}

/// The angle of the table for an angle of KiCad: the sign of the axis applied, inside one turn.
fn turned(angle: f64, sign: f64) -> f64 {
    let value = (angle * sign).rem_euclid(360.0);
    if value == 0.0 {
        0.0
    } else {
        value
    }
}

/// Reads one `(model ...)` node of the footprint `footprint`.
fn read_model(
    footprint: &str,
    node: &Node,
    options: &ModelImportOptions,
) -> Result<FootprintModel, SkippedModel> {
    let file = node.arg_text(0).unwrap_or("").to_owned();
    let skip = |reason: &str| SkippedModel {
        footprint: footprint.to_owned(),
        file: file.clone(),
        reason: reason.to_owned(),
    };
    // `(hide no)` is the way of saying that it is shown
    if node.has_word("hide")
        || node
            .child("hide")
            .is_some_and(|h| h.arg_text(0) != Some("no"))
    {
        return Err(skip("the model is hidden in the footprint"));
    }
    let Some(name) = relative_file(&file) else {
        return Err(skip(
            "the file is not a name under a folder (an absolute path, a drive or ..)",
        ));
    };
    if !readable_extension(&name) {
        return Err(skip("only STEP and VRML 2.0 (.wrl) files are read"));
    }
    let shift = match (xyz(node, "offset"), xyz(node, "at")) {
        (Some(Ok(v)), _) => v,
        (Some(Err(())), _) | (None, Some(Err(()))) => {
            return Err(skip("the offset is not three numbers"))
        }
        (None, Some(Ok(v))) => [v[0] * MM_PER_INCH, v[1] * MM_PER_INCH, v[2] * MM_PER_INCH],
        (None, None) => [0.0; 3],
    };
    let turn = match xyz(node, "rotate") {
        Some(Ok(v)) => v,
        Some(Err(())) => return Err(skip("the rotation is not three numbers")),
        None => [0.0; 3],
    };
    let scale = match xyz(node, "scale") {
        Some(Ok(v)) => v,
        Some(Err(())) => return Err(skip("the scale is not three numbers")),
        None => [1.0; 3],
    };
    if scale.iter().any(|s| *s <= 0.0 || *s > MAX_SCALE) {
        return Err(skip(
            "the scale is not above 0 and up to 1000 (a mirrored model is not read)",
        ));
    }
    Ok(FootprintModel {
        footprint: footprint.to_owned(),
        file: name,
        offset_mm: shift,
        rotation_deg: [
            turned(turn[0], options.rotation_sign[0]),
            turned(turn[1], options.rotation_sign[1]),
            turned(turn[2], options.rotation_sign[2]),
        ],
        scale,
    })
}

/// Adds the models of one footprint node to the result.
fn add_footprint(node: &Node, options: &ModelImportOptions, into: &mut FootprintModels) {
    let Some(name) = node.arg_text(0) else {
        return;
    };
    let mut first = true;
    for model in node.children("model") {
        let file = model.arg_text(0).unwrap_or("").to_owned();
        if !first {
            into.skipped.push(SkippedModel {
                footprint: name.to_owned(),
                file,
                reason: "the table holds one model for each footprint; the first one is used"
                    .to_owned(),
            });
            continue;
        }
        match read_model(name, model, options) {
            Ok(found) => {
                first = false;
                if let Some(old) = into.models.iter().find(|m| m.footprint == name) {
                    // a board holds the footprint once for each part: the same model is the same row
                    if *old != found {
                        into.skipped.push(SkippedModel {
                            footprint: name.to_owned(),
                            file,
                            reason: "another footprint of the same name has a different model"
                                .to_owned(),
                        });
                    }
                } else {
                    into.models.push(found);
                }
            }
            Err(skipped) => {
                // a model that is left out does not stop the next one of the footprint from being read
                into.skipped.push(skipped);
            }
        }
    }
}

/// Reads the models of the footprints of a `.kicad_mod` file or of a `.kicad_pcb` board.
pub fn read_footprint_models(
    bytes: &[u8],
    settings: &KicadSettings,
    options: &ModelImportOptions,
) -> Result<FootprintModels, Diagnostic> {
    let fail = |e: KicadError| e.diagnostic();
    let (text, _) = decode(bytes, settings).map_err(fail)?;
    let root = parse(&text, settings).map_err(fail)?;
    let mut found = FootprintModels::default();
    match root.head() {
        Some("footprint" | "module") => add_footprint(&root, options, &mut found),
        Some("kicad_pcb") => {
            for node in root.args() {
                if matches!(node.head(), Some("footprint" | "module")) {
                    add_footprint(node, options, &mut found);
                }
            }
        }
        other => {
            let shown: String = other.unwrap_or("").chars().take(40).collect();
            return Err(fail(KicadError::NotKicad {
                expected: "a footprint or a board".to_owned(),
                found: if shown.is_empty() {
                    "a list without a name".to_owned()
                } else {
                    shown
                },
            }));
        }
    }
    Ok(found)
}

/// A number as the table reads it: up to six decimals, no trailing zeros, no exponent.
fn written(value: f64) -> String {
    let text = format!("{value:.6}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-" || trimmed == "-0" {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// A text as a cell of the table, between quotes.
fn cell(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

impl FootprintModels {
    /// The table of models of the 3D assembly: a header and one line for each model.
    pub fn to_table(&self) -> String {
        let mut out = String::from(HEADER);
        out.push('\n');
        for m in &self.models {
            let numbers: Vec<String> = m
                .offset_mm
                .iter()
                .chain(m.rotation_deg.iter())
                .chain(m.scale.iter())
                .map(|v| written(*v))
                .collect();
            out.push_str(&format!(
                "{},{},{}\n",
                cell(&m.footprint),
                cell(&m.file),
                numbers.join(",")
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOOTPRINT: &str = r#"(footprint "R_0603_1608Metric" (version 20211014) (generator pcbnew)
  (layer "F.Cu")
  (pad "1" smd roundrect (at -0.825 0) (size 0.8 0.95) (layers "F.Cu" "F.Paste" "F.Mask"))
  (model "${KICAD6_3DMODEL_DIR}/Resistor_SMD.3dshapes/R_0603_1608Metric.wrl"
    (offset (xyz 0.1 -0.2 0.3))
    (scale (xyz 1 1 1))
    (rotate (xyz 0 0 90))))"#;

    fn read(text: &str) -> FootprintModels {
        read_footprint_models(
            text.as_bytes(),
            &KicadSettings::default(),
            &ModelImportOptions::default(),
        )
        .unwrap()
    }

    #[test]
    fn a_model_of_a_footprint_is_read_with_its_offset_scale_and_rotation() {
        let found = read(FOOTPRINT);
        assert!(found.skipped.is_empty(), "{:?}", found.skipped);
        assert_eq!(found.models.len(), 1);
        let m = &found.models[0];
        assert_eq!(m.footprint, "R_0603_1608Metric");
        assert_eq!(m.file, "Resistor_SMD.3dshapes/R_0603_1608Metric.wrl");
        assert_eq!(m.offset_mm, [0.1, -0.2, 0.3]);
        assert_eq!(m.scale, [1.0; 3]);
        // 90 degrees of KiCad are 270 of the table with the default sign
        assert_eq!(m.rotation_deg, [0.0, 0.0, 270.0]);
    }

    #[test]
    fn a_model_that_says_hide_no_is_shown() {
        let shown = FOOTPRINT.replace("(offset", "(hide no) (offset");
        assert_eq!(read(&shown).models.len(), 1);
        let hidden = FOOTPRINT.replace("(offset", "(hide yes) (offset");
        assert!(read(&hidden).models.is_empty());
    }

    #[test]
    fn the_sense_of_the_turn_can_be_kept_as_it_is_written() {
        let options = ModelImportOptions {
            rotation_sign: [1.0; 3],
        };
        let found =
            read_footprint_models(FOOTPRINT.as_bytes(), &KicadSettings::default(), &options)
                .unwrap();
        assert_eq!(found.models[0].rotation_deg, [0.0, 0.0, 90.0]);
    }

    #[test]
    fn an_angle_goes_inside_one_turn_and_a_zero_has_no_sign() {
        assert_eq!(turned(-90.0, 1.0), 270.0);
        assert_eq!(turned(450.0, 1.0), 90.0);
        assert_eq!(turned(0.0, -1.0), 0.0);
        assert!(turned(0.0, -1.0).is_sign_positive());
        assert_eq!(turned(360.0, -1.0), 0.0);
    }

    #[test]
    fn the_at_of_kicad_5_is_in_inches() {
        let text = r#"(module "C_0805" (layer F.Cu)
  (model "${KISYS3DMOD}/Capacitor_SMD.3dshapes/C_0805.wrl"
    (at (xyz 0.1 0 0.02))
    (scale (xyz 1 1 1))
    (rotate (xyz -90 0 180))))"#;
        let found = read(text);
        let m = &found.models[0];
        assert!((m.offset_mm[0] - 2.54).abs() < 1e-9);
        assert_eq!(m.offset_mm[1], 0.0);
        assert!((m.offset_mm[2] - 0.508).abs() < 1e-9);
        assert_eq!(m.rotation_deg, [90.0, 0.0, 180.0]);
    }

    #[test]
    fn a_model_with_no_offset_scale_or_rotation_takes_the_identity() {
        let found = read(r#"(footprint "X" (model "a/b.step"))"#);
        let m = &found.models[0];
        assert_eq!(m.file, "a/b.step");
        assert_eq!(m.offset_mm, [0.0; 3]);
        assert_eq!(m.rotation_deg, [0.0; 3]);
        assert_eq!(m.scale, [1.0; 3]);
    }

    #[test]
    fn the_variable_of_the_installation_is_taken_off_in_both_forms() {
        assert_eq!(
            relative_file("${KICAD7_3DMODEL_DIR}/P.3dshapes/A.step").as_deref(),
            Some("P.3dshapes/A.step")
        );
        assert_eq!(
            relative_file("$(KISYS3DMOD)/P.3dshapes\\A.wrl").as_deref(),
            Some("P.3dshapes/A.wrl")
        );
        assert_eq!(relative_file("a/b.wrl").as_deref(), Some("a/b.wrl"));
    }

    #[test]
    fn a_path_that_leaves_its_folder_is_left_out_with_the_reason() {
        for path in [
            "/usr/share/a.wrl",
            "C:/models/a.wrl",
            "../a.wrl",
            "${X}/../a.wrl",
            "${X",
            "",
        ] {
            let text = format!(r#"(footprint "X" (model "{path}"))"#);
            let found = read(&text);
            assert!(found.models.is_empty(), "{path}");
            assert_eq!(found.skipped.len(), 1, "{path}");
        }
    }

    #[test]
    fn a_model_the_table_cannot_read_or_use_is_left_out() {
        for (text, why) in [
            (r#"(footprint "X" (model "a.stpz"))"#, "STEP and VRML"),
            (r#"(footprint "X" (model "a.wrl" hide))"#, "hidden"),
            (
                r#"(footprint "X" (model "a.wrl" (scale (xyz 1 -1 1))))"#,
                "scale",
            ),
            (
                r#"(footprint "X" (model "a.wrl" (scale (xyz 0 1 1))))"#,
                "scale",
            ),
            (
                r#"(footprint "X" (model "a.wrl" (offset (xyz 1 2))))"#,
                "offset",
            ),
            (
                r#"(footprint "X" (model "a.wrl" (rotate (xyz 1 nan 3))))"#,
                "rotation",
            ),
        ] {
            let found = read(text);
            assert!(found.models.is_empty(), "{text}");
            assert_eq!(found.skipped.len(), 1, "{text}");
            assert!(found.skipped[0].reason.contains(why), "{text}");
        }
    }

    #[test]
    fn a_footprint_with_two_models_uses_the_first_and_says_so() {
        let found = read(r#"(footprint "X" (model "a.wrl") (model "b.wrl"))"#);
        assert_eq!(found.models.len(), 1);
        assert_eq!(found.models[0].file, "a.wrl");
        assert_eq!(found.skipped.len(), 1);
        assert_eq!(found.skipped[0].file, "b.wrl");
    }

    #[test]
    fn a_board_gives_each_footprint_once_and_keeps_the_names_apart() {
        let board = r#"(kicad_pcb (version 20211014) (generator pcbnew)
  (footprint "R" (layer "F.Cu") (model "r.wrl" (offset (xyz 1 0 0))))
  (footprint "R" (layer "F.Cu") (model "r.wrl" (offset (xyz 1 0 0))))
  (footprint "R" (layer "F.Cu") (model "other.wrl"))
  (footprint "C" (layer "F.Cu") (model "c.step"))
  (footprint "NoModel" (layer "F.Cu")))"#;
        let found = read(board);
        let names: Vec<&str> = found.models.iter().map(|m| m.footprint.as_str()).collect();
        assert_eq!(names, vec!["R", "C"]);
        assert_eq!(found.skipped.len(), 1);
        assert_eq!(found.skipped[0].file, "other.wrl");
    }

    #[test]
    fn a_file_that_is_not_a_footprint_or_a_board_is_refused() {
        let result = read_footprint_models(
            b"(kicad_sch (version 1))",
            &KicadSettings::default(),
            &ModelImportOptions::default(),
        );
        assert!(result.is_err());
        let result = read_footprint_models(
            b"(footprint \"X\"",
            &KicadSettings::default(),
            &ModelImportOptions::default(),
        );
        assert!(result.is_err());
    }

    #[test]
    fn the_table_has_the_columns_of_the_assembly_and_quotes_its_names() {
        let found = read(FOOTPRINT);
        let table = found.to_table();
        let mut lines = table.lines();
        assert_eq!(lines.next().unwrap(), HEADER);
        assert_eq!(
            lines.next().unwrap(),
            "\"R_0603_1608Metric\",\"Resistor_SMD.3dshapes/R_0603_1608Metric.wrl\",0.1,-0.2,0.3,0,0,270,1,1,1"
        );
        assert!(lines.next().is_none());
        let odd = FootprintModels {
            models: vec![FootprintModel {
                footprint: "A,\"B\"".to_owned(),
                file: "x.wrl".to_owned(),
                offset_mm: [0.0; 3],
                rotation_deg: [0.0; 3],
                scale: [2.5, 1.0, 1.0],
            }],
            skipped: Vec::new(),
        };
        assert!(odd.to_table().contains("\"A,\"\"B\"\"\",\"x.wrl\""));
        assert!(odd.to_table().contains(",2.5,1,1\n"));
    }

    #[test]
    fn numbers_are_written_without_noise() {
        assert_eq!(written(0.0), "0");
        assert_eq!(written(-0.0), "0");
        assert_eq!(written(-0.0000001), "0");
        assert_eq!(written(1.5), "1.5");
        assert_eq!(written(-2.0), "-2");
        assert_eq!(written(0.1 + 0.2), "0.3");
        assert_eq!(written(25.4 * 0.1), "2.54");
    }
}
