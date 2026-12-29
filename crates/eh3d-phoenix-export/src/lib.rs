// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-export/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
//! Manufacturing export of a board.
//!
//! * [`gerber`]: one layer as a Gerber X2 file (copper, solder mask, paste, legend, profile), through
//!   the deterministic writer of EH3D-CORE-LIBS, with the attributes `.GenerationSoftware`,
//!   `.FileFunction` and `.FilePolarity`;
//! * [`excellon`]: the holes as Excellon files, plated and not plated apart, with slots (`G85`);
//! * [`drillmix`]: the two drill files joined into one mixed file, where every tool says whether it
//!   is plated, for the makers that take a single drill file;
//! * [`assembly`]: the placement (pick and place) file and the bill of materials, as CSV;
//! * [`profile`]: the export profiles, read from a JSON file (`config/export_profiles.json`), and
//!   those of the manufacturers that come with the program (the names of the files, the formats
//!   and the order of the files of their CAM jobs);
//! * [`fab`]: the whole set of files of a board, its manifest of SHA-256 sums and the folder it is
//!   written to;
//! * [`package`]: an `.eh3dproj` 1.0.0 package (EH3D-COMMON) with those files, written without
//!   the clock and without randomness, so the same board and options give the same bytes;
//! * [`verify`]: the check that reads the files back and compares them with the model;
//! * [`x2`]: the Gerber X2 attributes of the files (file, aperture and object attributes, their
//!   twins in the drill files, the escapes of the text fields), chosen by the profile;
//! * [`pnp`]: the pick and place file of each face (CSV and JSON `phoenix-pnp/1`) with the centre of
//!   every part worked out from its pads, the origin, the unit and the table of extra rotations of
//!   `config/pnp_rotations.cfg`;
//! * [`stencil`]: the openings of the solder paste stencil of each face as Gerber files, reduced and
//!   split into windows by `config/stencil.cfg`, with the checks of the aspect and area ratios and a
//!   report of every opening;
//! * [`fabpack`] and [`zipfile`]: the fabrication package, a deterministic `.zip` (or a new folder)
//!   with a manifest `phoenix-fab-package/1`, written with no dependency and read back to check it;
//! * [`fabcodes`] and [`fabutil`]: the codes `PHOENIX-PCBPNP-<NNN>`, `PHOENIX-STENCIL-<NNN>` and
//!   `PHOENIX-FABPACK-<NNN>` with their titles in the eight languages, and the small helpers of those
//!   modules;
//! * [`codes`] and [`messages`]: the stable codes `PHOENIX-EXPORT-<NNN>` for what the files cannot
//!   say, with their titles in the eight languages.
//!
//! Not done: copper pours made by the export (a zone is written as its outline), clearances, blind and buried vias,
//! the component attributes of X2 beyond the reference, the pin and the net and any check
//! against a reference tool or a manufacturer. All of it has been tried on boards made by hand only.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod assembly;
pub mod backdrill;
pub mod camjob;
pub mod codes;
mod cutoff;
pub mod drillmix;
pub mod excellon;
pub mod fab;
pub mod fabcodes;
pub mod fabpack;
pub mod fabutil;
pub mod gbrjob;
pub mod gerber;
pub mod islands;
pub mod messages;
pub mod package;
pub mod pnp;
mod poly;
pub mod profile;
pub mod relief;
pub mod stencil;
pub mod verify;
pub mod x2;
pub mod zipfile;

pub use fab::{build, FabFile, FabSet, FileRole};
pub use messages::Lang;
pub use package::{
    export_package, export_package_reproducible, export_package_with, package_of, ExportError,
    ExportOptions, Exported,
};
pub use profile::{maker_names, maker_profile, FileNames, Profile, ProfileSet};
pub use verify::verify;
