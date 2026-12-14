// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/tests/models3d.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The models that the footprints of a KiCad file name, written as the table of the 3D assembly
//! and read back by the reader of that table. The files are written by hand for these tests.

use eh3d_phoenix_assembly3d::{ModelSource, ModelTable};
use eh3d_phoenix_kicad::{read_footprint_models, KicadSettings, ModelImportOptions};

const BOARD: &str = r#"(kicad_pcb (version 20211014) (generator pcbnew)
  (footprint "Resistor_SMD:R_0603_1608Metric" (layer "F.Cu")
    (at 10 10 90)
    (model "${KICAD6_3DMODEL_DIR}/Resistor_SMD.3dshapes/R_0603_1608Metric.wrl"
      (offset (xyz 0.25 -0.5 0.1))
      (scale (xyz 1 1 1))
      (rotate (xyz 0 0 -90))))
  (footprint "Package_SO:SOIC-8" (layer "F.Cu")
    (model "${KICAD6_3DMODEL_DIR}/Package_SO.3dshapes/SOIC-8.step"
      (offset (xyz 0 0 0))
      (scale (xyz 1 1 1))
      (rotate (xyz 0 0 0))))
  (footprint "Connector:Hidden" (layer "F.Cu")
    (model "${KICAD6_3DMODEL_DIR}/hidden.wrl" (hide)))
  (footprint "Connector:Absolute" (layer "F.Cu")
    (model "/opt/models/absolute.wrl")))"#;

#[test]
fn the_table_that_is_written_is_read_back_by_the_assembly() {
    let found = read_footprint_models(
        BOARD.as_bytes(),
        &KicadSettings::default(),
        &ModelImportOptions::default(),
    )
    .unwrap();
    assert_eq!(found.models.len(), 2);
    assert_eq!(found.skipped.len(), 2);
    let table = ModelTable::parse(&found.to_table(), 100).unwrap();
    assert_eq!(table.entries.len(), 2);
    let resistor = &table.entries["Resistor_SMD:R_0603_1608Metric"];
    assert_eq!(
        resistor.source,
        ModelSource::File("Resistor_SMD.3dshapes/R_0603_1608Metric.wrl".to_owned())
    );
    assert_eq!(
        (resistor.dx_nm, resistor.dy_nm, resistor.dz_nm),
        (250_000, -500_000, 100_000)
    );
    // -90 degrees of KiCad with the sign of the default are 90 degrees of the table
    assert_eq!(resistor.rotation_udeg, [0, 0, 90_000_000]);
    assert_eq!(resistor.scale_ppm, [1_000_000; 3]);
    let soic = &table.entries["Package_SO:SOIC-8"];
    assert_eq!(
        soic.source,
        ModelSource::File("Package_SO.3dshapes/SOIC-8.step".to_owned())
    );
    assert_eq!(soic.rotation_udeg, [0; 3]);
}

#[test]
fn an_empty_result_is_a_table_with_only_its_header() {
    let found = read_footprint_models(
        b"(footprint \"X\" (layer \"F.Cu\"))",
        &KicadSettings::default(),
        &ModelImportOptions::default(),
    )
    .unwrap();
    assert!(found.models.is_empty());
    let table = ModelTable::parse(&found.to_table(), 10).unwrap();
    assert!(table.entries.is_empty());
}

/// A model of KiCad 5 writes its shift with `at`, in inches: 0.2 is the 5.08 mm of the pitch of a
/// terminal block.
#[test]
fn the_shift_of_kicad_5_is_read_in_inches() {
    let text = br#"(module TerminalBlock (layer F.Cu)
  (model ${KISYS3DMOD}/Terminal_Blocks.3dshapes/TerminalBlock_bornier-3_P5.08mm.wrl
    (at (xyz 0.2 0 0))
    (scale (xyz 1 1 1))
    (rotate (xyz 0 0 0))))"#;
    let found = read_footprint_models(
        text,
        &KicadSettings::default(),
        &ModelImportOptions::default(),
    )
    .unwrap();
    assert!((found.models[0].offset_mm[0] - 5.08).abs() < 1e-9);
}
