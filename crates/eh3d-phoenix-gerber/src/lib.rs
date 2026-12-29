// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-gerber/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only import of Gerber RS-274X and Excellon files, for review.
//!
//! * [`parse`]: the Gerber reader (apertures `C`, `R`, `O`, `P` and macros, polarity, regions,
//!   lines, flashes and arcs, the file attributes);
//! * [`core_adapter`]: the first step of the move to the shared reader of EH3D-CORE-LIBS, an
//!   adapter to the model of this crate with the comparison of both readings (the reader of
//!   [`parse`] is not replaced yet);
//! * [`geodfm`]: geometric checks of imported files against a capability profile of a maker (spacing,
//!   width, annular ring, copper at the edge, mask bridge, legend over pads, via in pad, floating
//!   copper), with the codes `PHOENIX-GDF-<NNN>` in [`geodfm_text`];
//! * [`macros`]: the aperture macros, with their expressions and basic primitives;
//! * [`drill`]: the Excellon reader (tools, units, zeros, holes, slots and routed paths);
//! * [`identify`]: the layer a file belongs to, from its X2 attributes or its name (EAGLE,
//!   Protel and KiCad);
//! * [`odb`]: a basic reader of the matrix file of an ODB++ job (the steps and the layers), strict
//!   and with an ordered refusal of whatever it does not read;
//! * [`odb_archive`]: the bounded reader of the archive of an ODB++ job (`.tgz` or tar) for the basic
//!   subset: the entries, the steps and the matrix, with the dangerous paths and the bombs refused;
//! * [`odb_features`]: the reader of the features of a layer of an ODB++ job and of the profile of a
//!   step (lines, pads, arcs, texts and surfaces, with the table of symbols), in nanometres;
//! * [`odb_tools`]: the reader of the table of tools of a drill layer of an ODB++ job;
//! * [`odb_components`], [`odb_netlist`] and [`odb_eda`]: the readers of the components of a side,
//!   of the netlist of a step and of the EDA data of a step (nets, packages and pins) of an ODB++ job;
//! * [`odb_zones`]: the reader of the zones of a rigid-flex step (the rigid and the flexible parts);
//! * [`odb_job`]: the whole job read from its archive (`.tgz`, `.tar` or `.zip`), one step with its
//!   layers, tools, components, nets and zones, the files that are refused kept as findings;
//! * [`odb_to_board`]: the step of a job that was read turned into a board of the design model
//!   (the layers in the order of the matrix, the outline, tracks, zones, vias and legend strokes),
//!   with the limits of `config/gerber_import.cfg`, a note for everything that is left out and the
//!   codes `PHOENIX-GBR-021` to `PHOENIX-GBR-027`;
//! * [`odb_keys`]: the reader of the `KEY=VALUE` files of a job (the information, the header of a
//!   step and the attributes of a layer);
//! * [`import`]: a set of files read together, each kept with its error when it cannot be read; a
//!   drill program also gets the codes `PHOENIX-GBR-028` to `PHOENIX-GBR-030` for holes drilled
//!   twice, holes that overlap and tools that drill nothing;
//! * [`compare`]: the round trip, the files that the export writes for a board read back and
//!   compared with that board;
//! * [`report`]: the summary as text and as JSON;
//! * [`settings`]: the limits and defaults, read from `config/gerber_import.cfg`;
//! * [`x2check`]: a basic check of the structure of Gerber X2 and Excellon files, with the stable
//!   codes `PHOENIX-GX2-<NNN>` (the command `phoenix gerber-check`);
//! * [`codes`]: the stable codes `PHOENIX-GBR-<NNN>` with their titles in the eight languages.
//!
//! The geometry of an import is kept apart from the board model: nothing is merged into a board
//! and nothing is written, except by the conversion of an ODB++ job (`odb_to_board`), which makes
//! a new board. Coordinates are integer nanometres; a coordinate that fits the declared format is
//! exact. Not read: negative image polarity and the obsolete image commands whose values change
//! the image, incremental coordinates, and arcs and repeats in drill files.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod codes;
pub mod compare;
pub mod core_adapter;
pub mod drill;
mod drill_checks;
pub mod geodfm;
pub mod geodfm_text;
pub mod identify;
pub mod import;
pub mod macros;
pub mod model;
pub mod odb;
pub mod odb_archive;
pub mod odb_components;
pub mod odb_eda;
pub mod odb_features;
pub mod odb_job;
pub mod odb_keys;
pub mod odb_lzw;
pub mod odb_netlist;
#[cfg(test)]
mod odb_tests;
mod odb_text;
pub mod odb_to_board;
#[cfg(test)]
mod odb_to_board_nets_tests;
#[cfg(test)]
mod odb_to_board_tests;
pub mod odb_tools;
pub mod odb_zones;
pub mod parse;
pub mod report;
pub mod settings;
mod transform;
pub mod units;
pub mod x2check;

pub use codes::{title, Finding, GbrError, Severity, TITLES};
pub use compare::{compare_files, compare_files_with, round_trip, Difference, RoundTrip};
pub use core_adapter::{adapt_gerber, compare_layers, Adapted, CoreNote, Equivalence};
pub use drill::parse_drill;
pub use geodfm::{
    check_set, check_set_with_netlist, judge, markers, measure_set, report_level, BoardFace,
    GeoFacts, GeoFinding, GeoLevel, GeoReport, GeoSettings, GeoSeverity, GeoVerdict, Judgement,
    Marker,
};
pub use identify::{drill_span, identify, DrillSpan, Identified, Role, Source};
pub use import::{import_file, import_files, Content, ImportedFile, ImportedSet};
pub use model::{
    Aperture, ApertureShape, DrillFile, GerberLayer, Hit, Item, MacroShape, Slot, Units, P,
};
pub use odb::{parse_matrix, OdbAddType, OdbContext, OdbLayer, OdbLayerKind, OdbLimits, OdbMatrix};
pub use odb_archive::{
    read_odb_archive, read_odb_package, ArchiveEntry, ArchiveLimits, OdbJob, OdbPackage,
};
pub use odb_components::{parse_components, OdbComponent, OdbComponents, OdbToeprint};
pub use odb_eda::{parse_eda, OdbEda, OdbEdaNet, OdbEdaPackage, OdbEdaPin, OdbPinKind};
pub use odb_features::{
    parse_features, symbol_shape, OdbContour, OdbFeature, OdbFeatureCounts, OdbFeatureLimits,
    OdbFeatures, OdbHole, OdbPoint, OdbSegment, OdbSlot, OdbSymbol, OdbSymbolShape, OdbUnits,
};
pub use odb_job::{read_odb_job, OdbFinding, OdbJobData, OdbJobLimits, OdbLayerData, OdbStepData};
pub use odb_keys::{parse_keys, OdbKeys};
pub use odb_lzw::decompress_z;
pub use odb_netlist::{parse_netlist, OdbNetPoint, OdbNetSide, OdbNetlist};
pub use odb_text::OdbTextLimits;
pub use odb_to_board::{
    odb_job_to_board, pad_symbol, AddedRing, ApproximatedPad, OdbBoard, OdbBoardCounts,
    OdbBoardLimits, PadSymbol, NO_NET,
};
pub use odb_tools::{parse_tools, OdbTool, OdbToolKind, OdbToolLimits, OdbTools};
pub use odb_zones::{parse_zones, OdbZone, OdbZoneKind, OdbZones};
pub use parse::parse_gerber;
pub use settings::{ImportSettings, ZeroOmission};
