// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-kicad/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Readers of KiCad files (versions 6 to 9) into the design model of EH3D-PHOENIX-PCB. They only
//! read.
//!
//! * [`sexpr`]: a bounded reader of the s-expressions KiCad writes, with the line and the column of
//!   every item, limits of size, depth and nodes from the settings, and typed errors;
//! * [`symbols`]: `.kicad_sym` libraries into the symbols of the schematic model;
//! * [`footprint`]: `.kicad_mod` files into the footprints of the board model;
//! * [`models3d`]: the 3D models that the footprints name (`.kicad_mod` and `.kicad_pcb` files) as
//!   the table of models of the 3D assembly, with the offset, the scale and the turn of each one;
//! * [`schematic`]: `.kicad_sch` files, with their sheets, into the schematic model, with the nets
//!   computed from the drawing;
//! * [`pcb`]: `.kicad_pcb` files into the board model, in integer nanometres;
//! * [`project`]: `.kicad_pro` files (JSON) into the net classes and the design rules;
//! * [`import`]: the importer of the format hub, with the quality report and the fidelity level;
//! * [`set`]: the files of a whole project (project file, schematic with its sheets and board)
//!   read together, with one report, one fidelity level and one JSON document;
//! * [`settings`]: the limits, read from `config/kicad.cfg`;
//! * [`mod@write_pcb`], [`write_sch`] and [`write_lib`]: the design model written as KiCad 8 boards,
//!   schematics, footprints and symbol libraries, with [`write_sexpr`] for the text,
//!   [`write_settings`] for the values read from `config/kicad_export.cfg` and [`write_codes`] for
//!   the report and the codes `PHOENIX-KICADX-001` to `PHOENIX-KICADX-007`;
//! * [`legacy`]: the older text formats of KiCad (version 5 and before), found from their first
//!   bytes and refused with `PHOENIX-KICAD-018` by every reader, never read as something else;
//! * [`legacy_lib`]: the symbol libraries of KiCad 5 and before (`.lib`), read into the same symbols
//!   as a `.kicad_sym` file, and their descriptions (`.dcm`), when the setting `legacy_formats` is
//!   on;
//! * [`legacy_mod`]: the footprint libraries of KiCad 5 and before (`.mod`), read into the same
//!   footprints as a `.kicad_mod` file when the setting `legacy_formats` is on;
//! * [`legacy_board_model`]: the boards of KiCad 4 and 5 (`.brd`, `PCBNEW-BOARD`) read into the
//!   board model;
//! * [`legacy_sch_model`]: a schematic of KiCad 4 or 5 read into the schematic of the model, with
//!   its parts, places, wires and the nets that were computed;
//! * [`legacy_sch`], [`legacy_net`], [`legacy_cmp`], [`legacy_pro`] and [`legacy_brd`]: the schematics
//!   (`.sch`, with their sheets), the netlists (`.net`), the footprint assignments (`.cmp`), the
//!   projects (`.pro`) and the boards (`.brd`, checked and counted) of KiCad 5 and before,
//!   read as data for review, not into the design model (`phoenix kicad-legacy-import`);
//!   [`legacy_sch_nets`] computes the nets of a schematic with its symbol libraries; the text
//!   must be UTF-8, and the limits of every file are read from `config/kicad.cfg`;
//! * [`error`]: typed errors with the codes `PHOENIX-KICAD-001` to `PHOENIX-KICAD-020` and their
//!   titles in the eight languages of the suite.
//!
//! **State: prototype.** The readers are written from the public description of the file formats
//! and tried on files written by hand for the tests (versions 6, 7 and 8 and damaged files). They
//! have not been compared with KiCad itself, nor with a public collection of designs: what is
//! called a net here is computed by this code, and `docs/KICAD.md` says what is read and what is
//! not.
//!
//! Nothing here opens a file, a window or the network (the sheets of a schematic are read through a
//! function the caller gives), and nothing panics on its input.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod arcs;
mod conv;
pub mod dru;
pub mod error;
pub mod footprint;
pub mod import;
mod layers;
pub mod legacy;
pub mod legacy_board_model;
#[cfg(test)]
mod legacy_board_model_tests;
pub mod legacy_brd;
pub mod legacy_cmp;
pub mod legacy_info;
pub mod legacy_lib;
pub mod legacy_mod;
pub mod legacy_net;
pub mod legacy_net_model;
pub mod legacy_parts;
pub mod legacy_pro;
pub mod legacy_sch;
pub mod legacy_sch_model;
pub mod legacy_sch_nets;
mod legacy_text;
pub mod models3d;
pub mod pcb;
pub mod project;
pub mod relink;
pub mod relink_text;
pub mod schematic;
pub mod set;
pub mod settings;
pub mod sexpr;
pub mod symbols;
pub mod write_codes;
pub mod write_lib;
pub mod write_pcb;
pub mod write_sch;
pub mod write_settings;
pub mod write_sexpr;

pub use conv::is_safe_relative_name;
pub use dru::{length_nm, read_dru, DruConstraint, DruRule, ReadDru};
pub use eh3d_phoenix_hub::QualityItem;
pub use error::{title, KicadError, Language};
pub use footprint::{read_footprint, ReadFootprint};
pub use import::{detect_kind, fidelity_of, Fidelity, KicadImporter, KicadKind};
pub use legacy::{detect_legacy, LegacyKind};
pub use legacy_board_model::{read_legacy_board, LegacyBoardRead};
pub use legacy_brd::{check_legacy_board, LegacyBoardCheck};
pub use legacy_cmp::{read_legacy_assignments, Assignment, LegacyAssignments};
pub use legacy_info::{read_legacy_info, LegacyInfo};
pub use legacy_lib::{read_legacy_symbol_docs, read_legacy_symbols, ReadSymbolDocs, SymbolDoc};
pub use legacy_mod::{read_legacy_footprints, ReadFootprintLibrary};
pub use legacy_net::{read_legacy_netlist, LegacyNetlist};
pub use legacy_net_model::legacy_netlist_to_model;
pub use legacy_parts::legacy_parts_to_board;
pub use legacy_pro::{read_legacy_project, LegacyProject};
pub use legacy_sch::{
    read_legacy_schematic, read_legacy_schematic_tree, LegacySchematic, LegacySheet,
};
pub use legacy_sch_model::{legacy_schematic_to_model, LegacySchematicModel};
pub use legacy_sch_nets::{
    legacy_schematic_nets, LegacySchematicNet, LegacySchematicNets, LegacySymbolLibrary,
};
pub use models3d::{
    read_footprint_models, FootprintModel, FootprintModels, ModelImportOptions, SkippedModel,
};
pub use pcb::{read_pcb, ReadPcb};
pub use project::{read_project, NetClassLimits, ReadProject};
pub use relink::{read_masters, relink_board, KicadRelinkItem, KicadRelinked};
pub use relink_text::{detail_text, RelinkFact};
pub use schematic::{read_schematic, read_schematic_with_sheets, ReadSchematic};
pub use set::{read_design, DesignFiles, DesignImport};
pub use settings::KicadSettings;
pub use symbols::{read_symbol_library, ReadSymbols};
pub use write_codes::{export_title, Export, ExportFile, ExportReport};
pub use write_lib::write_symbol_library;
pub use write_pcb::{write_footprints, write_pcb};
pub use write_sch::write_schematic;
pub use write_settings::WriteSettings;

use eh3d_phoenix_board::Id;

/// Ids for the objects read from a file: the same file always gives the same ids, one after the
/// other. Real ids come from the caller's generator; this is for tools that only look.
pub fn sequential_ids() -> Result<impl FnMut() -> Id, KicadError> {
    const BASE_MS: u64 = 1_700_000_000_000;
    let mut last = Id::from_parts(BASE_MS, 0, 0).map_err(|e| KicadError::Derived {
        detail: format!("cannot make an id: {e:?}"),
    })?;
    let mut n: u64 = 0;
    Ok(move || {
        n += 1;
        if let Ok(id) = Id::from_parts(BASE_MS + n, 0, n) {
            last = id;
        }
        last
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ids_are_distinct_and_in_order() {
        let mut ids = sequential_ids().unwrap();
        let a = ids();
        let b = ids();
        let c = ids();
        assert!(a < b && b < c);
        let mut again = sequential_ids().unwrap();
        assert_eq!(again(), a);
    }
}
