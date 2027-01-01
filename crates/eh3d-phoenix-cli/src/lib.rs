// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/lib.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command line of EH3D-PHOENIX-PCB. Its first commands are `inventory`, `eagle-rate`,
//! `stackup`, `materials`, `check`, `connectivity`, `erc`, `sync`, `export`, `rf`, `rfgen`, `kicad-read`, `sanitize`,
//! `sim`, `route`, `ratsnest`, `script`, `cam-import`, `schedit` and `view`; the others are added
//! below, and the table in `commands.rs` holds them all.
//!
//! The editor of boards adds the command `boardedit`. The editor of libraries adds the commands `libedit` and `footprint`, and the routing through an
//! external autorouter adds `autoroute`, the filling of copper zones adds `zones` and the lengths
//! of nets and pairs add `lengths`; the import of Gerber and Excellon files adds `gerber-import`
//! and the check of their structure adds `gerber-check`; the layout of a panel of boards adds `panel`; the bill of materials with costs adds `bom`
//! and the 3D assembly of the board with the models of its components adds `assembly3d`; the run of
//! the reference cases of the calculations adds `oracle`, and the run of the own corpus of small
//! hand-written pieces adds `corpus`. The signal integrity estimates add `si`. The two-dimensional
//! field solver of the cross section of a line adds `field2d`, and the heating of tracks and vias
//! by the current of their net adds `thermal`, and the statistics of a board add `stats`.
//! The test points of a board add `testpoints`, and the IPC-2581 file of a board adds `ipc2581`.
//! The report of a board made by the station of EH3D-SERVER adds `server`, and the comparison of two revisions of a board adds `boarddiff`.
//! The reader, the compatibility report and the evaluator of the user programs of the reference tool add `ulp`.
//! The starter kit that comes with the releases adds `kit`.
//! The bounded assistance, which is off and sends nothing without a confirmation of each operation, adds `ai`.
//! The nets of a board as a text netlist, and their comparison with a netlist file, add `nets`.
//! The writing of boards, schematics and libraries as KiCad 8 files adds `kicad-export`.
//! The simulation netlist of a schematic, made from a table of models, adds `netlist`.
//! The annotation back into the schematic, as a plan that is read before it is applied, adds
//! `annotate`.
//! The own library of footprints by the method of IPC-7351B adds `ipc`, and the bulk import of
//! EAGLE and KiCad libraries into an index adds `libindex`.
//! The pick and place files, the solder paste stencil and the fabrication package add `pnp`,
//! `stencil` and `fabpack`.
//! The local parts base adds `parts`, and the bill of materials takes its data from it.
//! The hierarchy of sheets and the buses of a schematic add `hier`.
//! The printing of schematics, boards and panels as SVG and PDF adds `print`.
//! DXF drawings add `dxf-import` (the outline of a board from the contours of a drawing) and
//! `dxf-export` (a board or a panel as a drawing), and the check of a board against the box of
//! its enclosure adds `enclosure`.
//! The deep reading of EAGLE files adds `eagle-check` and `eagle-convert`, and `check`, `bom` and
//! `pnp` take design rule files and assembly variants of them.
//! The reading of Altium Designer boards (`.PcbDoc`) adds `altium-import`.
//!
//! The help in the eight languages adds `help` and `--help`, which read the table of the commands in
//! `commands.rs`, the table that `run` dispatches from.
//!
//! Exit codes: 0 done, 1 `stackup` could not compute one or more of the lines it was asked for,
//! `check`, `connectivity` and `erc` proved an error, or `sync` or `annotate` found changes to
//! make, 1 too when the input could not be used, 2 wrong use.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod ai;
mod ai_bridge;
pub mod ai_codes;
mod altium_import;
mod annotate;
mod assembly3d;
mod autoroute;
mod autoroute_compare;
mod autoroute_native;
mod boarddiff;
mod boardedit;
mod bom;
pub mod bounded;
mod check;
pub mod commands;
mod corpus;
mod design;
mod dxf_export;
mod dxf_import;
mod eagle_cam_run;
mod eagle_deep;
mod eagle_footprints;
mod eagle_import;
mod enclosure;
mod exit;
mod export;
mod fabpack;
mod field2d;
mod gerber_check;
mod gerber_dfm;
mod gerber_import;
mod help;
mod help_topics;
mod hier;
mod ipc2581;
mod ipc2581_read;
mod ipclib;
mod kicad;
mod kicad_dru_rules;
mod kicad_export;
mod kicad_import;
mod kicad_legacy_import;
mod kicad_relink;
mod kicad_relink_text;
mod kicad_rules;
mod kit;
pub mod kit_codes;
pub mod launch;
mod lengths;
mod libedit;
mod limits;
mod materials;
mod netlist;
mod nets;
mod odb_import;
mod oracle;
mod pairs;
mod panel;
mod parts;
mod perf;
mod pnp;
mod print;
mod rf;
mod rfgen;
mod rfx;
mod rfx_text;
mod route;
mod router_texts;
mod sanitize;
mod schedit;
mod script;
pub mod sec_codes;
mod server;
mod si;
mod sim;
mod spread;
mod stackup_library;
mod stats;
mod stencil;
mod supply;
mod testpoints;
mod thermal;
mod ulp;
mod ulp_design;
mod ulp_sandbox;
mod view;
pub mod window_args;
#[cfg(feature = "gui")]
pub mod window_run;
mod zones;

use eh3d_phoenix_corpus::{inventory, InventoryConfig};
use eh3d_phoenix_stackup::{
    report_json, report_text, stackup_html, Language, StackupJob, StackupSettings,
};
use std::io::Write;
use std::path::Path;

const USAGE: &str = "\
phoenix [--config FILE] inventory [--json] <folder>

  inventory   count the design files of a private corpus without showing any name or value:
              files by extension, kind and declared version, and one fingerprint of the content

phoenix eagle-rate <folder of originals> <new folder for the copies>

  eagle-rate  copy the .lbr, .brd and .sch files of a folder (the originals are only read, each copy
              is checked by SHA-256) and measure how many the EAGLE reader reads: counts, versions
              and diagnostic codes only, never a name or a value

phoenix stackup <job.json> --freq-ghz <GHz> [--material ID ...] [--settings FILE] [--field2d] [--html FILE] [--lang xx] [--json]
phoenix stackup --library list [--layers N] [--json]
phoenix stackup --library <ID> [--width-um W | --target-ohm Z] [--freq-ghz GHz] [--settings FILE] [--lang xx] [--json]

  stackup     compute the transmission lines of a stack-up (microstrip, stripline, coplanar
              waveguide, coupled pairs): impedance, effective permittivity, losses, delay and
              guided wavelength at a frequency, or the track width for a target impedance; the
              job file holds the layers, the materials and the lines; --material adds a material
              of the database (for example isola/370hr or rogers/ro4350b) that the layers name
              by its identifier, its Dk and Df taken from the published points; --field2d adds
              the result of the two-dimensional field solver of `phoenix field2d` on the same
              lines; --html writes the layers of the stack-up as a page of HTML to a new file.
              --library list shows the typical stack-ups of 6, 8 and 10 layers that come with the
              program (the figures of a public guideline, not verified with the maker) and
              --library ID computes a microstrip on each outer layer and a stripline on each inner
              one of one of them, for a width (--width-um) or for an impedance (--target-ohm, 50
              ohm unless given), at --freq-ghz (1 GHz unless given)
              (one that exists is never replaced); a prototype estimate, not a simulation;
              --lang is one of en, es, de, fr, it, ja, zh, pt

phoenix spread [--config FILE] --kind microstrip|stripline --width-um W --height-um H --er DK [--thickness-um T]
               [--tol-width-um X] [--tol-height-um X] [--tol-er X] [--target OHM [--percent P] [--max-width-tolerance]] [--json] [--lang xx]

  spread      the lowest and the highest impedance of a microstrip or a centred stripline when the
              width, the height of the dielectric and the permittivity are off by their tolerances,
              and with --target whether the whole box is within a per cent of that impedance (exit
              code 1 when it is not) and the largest tolerance of the width that fits; a
              quasi-static estimate, not a simulation, with the defaults in config/spread.cfg

phoenix materials list [--manufacturer NAME] [--kind KIND] [--min-tg C] [--min-dk X] [--max-dk X]
                       [--min-df X] [--max-df X] [--at-ghz F] [--phoenix] [--json]
phoenix materials show <id> [--at-ghz F] [--json]

  materials   the board materials database of the suite, every value as its datasheet publishes
              it: list filters by manufacturer, kind, glass transition, Dk and Df (at a
              frequency) and, with --phoenix, keeps the materials that serve the design tool;
              show prints one record (run `phoenix materials` alone for the kinds)

phoenix check [--rules FILE | --rules-dru FILE | --dfm FILE] [--advanced] [--drc-config FILE] [--limits FILE] [--json | --sarif] [--csv FILE] [--html FILE] [--time] [--lang xx] <board.brd>
phoenix connectivity [--rules FILE] [--limits FILE] [--json] [--csv FILE] [--html FILE] [--time] [--lang xx] <schematic.sch> <board.brd>

  check         the design rules of a board (run `phoenix check` alone for every option); a polygon
                over max_polygon_points is told as information and never changes the exit code

  check         run the design rules of FILE (JSON, phoenix-rules/1), of an EAGLE design rule file
                (--rules-dru, a .dru) or of the board on an EAGLE board
  connectivity  shorts and unrouted nets of the board, and the board against the schematic
                (exit 1 when an error is proven; the report keeps confirmed and inconclusive apart)

phoenix erc [--config FILE] [--json] [--lang xx] [--advanced] [--severity RULE=LEVEL] [--matrix KIND.KIND=LEVEL] [--power-flag NET] <schematic> [<board>]
phoenix sync [--config FILE] [--json | --package] [--lang xx] [--backward] [--apply --out FILE] <schematic> <board>
phoenix sync --diff [--json] [--lang xx] <schematic> <board>
phoenix annotate [--config FILE] [--json] [--lang xx] [--renumber] [--apply --confirm CODE --out FILE [--board-out FILE]] <schematic> <board>

  erc           the electrical rule check of a schematic (pins on no net, pin types by a matrix in a
                settings file, inputs without a driver, supplies without a source, net names that
                look alike, references used twice, empty values, parts without a footprint, loose
                wires, nets that nothing drives, decoupling of chip power pins, typing mistakes in
                net names, labels that touch nothing); the report keeps confirmed and inconclusive
                findings apart
  sync          what the transfer of the schematic to the board (or, with --backward, the annotation
                back into the schematic) would change, by the identity of the parts; a dry run
                unless --apply writes the result to --out, and an input file is never overwritten;
                --diff lists the differences and conflicts of the two documents in both directions
  annotate      the annotation back into the schematic as a plan read before it is applied
                (references, renumbering by position, values, footprints, swaps of equivalent
                pins and gates); each change has a state and the plan a confirmation code; --apply
                needs the code and writes a NEW file, never an input or a file that exists

phoenix export [--profile NAME] [--profiles FILE] [--gbrjob] [--lang xx] [--eh3dproj FILE] --out <folder> <board>

  export        the manufacturing files of a board (Gerber X2, plated and not plated drills,
                placement, bill of materials) and manifest.json with their SHA-256, made with a
                profile of a JSON file and checked against the board before they are written
                (exit 1 when they differ)

phoenix rf touchstone|match|filter ...

  rf            everyday RF tools: Touchstone files, impedance matching and ladder filters
                (run `phoenix rf` alone for its usage)

phoenix rfgen --list [--json]
phoenix rfgen <type> --stackup FILE --freq-ghz GHZ [--board FILE] [--out FILE] [--<parameter> VALUE ...]

  rfgen         draw a microstrip RF structure (line, bend, curve, taper, stubs, matching networks,
                low-pass and band-pass filters, Wilkinson divider, branch-line coupler, patch and
                dipole antennas, SMA launch with a via fence) from the stack-up and the frequency
                and put it on a board as reversible operations, with a report of the dimensions,
                the formulas, the warnings and the rule check; a prototype never compared with an
                electromagnetic simulator (run `phoenix rfgen` alone for its options)

phoenix kicad-read [--settings FILE] [--lang xx] [--redacted] <file>

  kicad-read    read a KiCad 6 to 9 file (schematic with its sheets, board, symbol library,
                footprint or project) into the design model and summarise it: what was kept,
                changed and left out, the findings with their codes and the fidelity level

phoenix kicad-import [--settings FILE] [--lang xx] [--json] [--out FILE.json] <project>

  kicad-import  read a whole KiCad 6 to 9 project (the .kicad_pro with the .kicad_sch and the
                .kicad_pcb of the same name, a folder with one project, or one schematic or
                board) into the design model with one report; a dry run unless --out names a new
                .json file, never over an input; a prototype. The commands that take a board or
                a schematic also take a .kicad_pcb or a .kicad_sch file

phoenix kicad-legacy-import [--config FILE] [--json] [--lang xx] [--to-board FILE] [--cmp FILE] [--footprints FILE]... [--lbr FILE]... [--symbols FILE]... <file>

  kicad-legacy-import  report what a file of the older text formats of KiCad (version 5 and
                before) holds, as read-only data: a schematic (.sch) with the sheets it names, a
                netlist (.net), the footprint assignments (.cmp), a project (.pro) or a board
                (.brd, checked and counted); the kind is told from the first lines, the text
                must be UTF-8, the limits come from config/kicad.cfg, and --to-board makes a new board of
                the design model (from a .brd, .net, .cmp or .sch); a prototype, run `phoenix kicad-legacy-import` alone for its options

phoenix kicad-export [--settings FILE] [--lang xx] [--json] [--board FILE] [--out PATH]
                     <board|schematic|library> <input>

  kicad-export  write a board, a schematic (one file for each sheet) or the footprints or symbols
                of a design as KiCad 8 files, with a report of what was written, changed and left
                out; a dry run unless --out names a folder (or the one file to write), never over
                an input or over a file that exists; a prototype never opened in KiCad

phoenix kicad-relink --library FOLDER|FILE.kicad_mod [--rules FILE] [--out FILE] [--lang xx] <board.kicad_pcb>

  kicad-relink  replace and relink: the footprints of a KiCad board take the pads and drawings of
                the .kicad_mod of the same name, keeping place, angle, reference, value and nets;
                the rules are checked before and after; a prototype never opened in KiCad (run
                `phoenix kicad-relink` alone for its options)

phoenix kicad-rules [--project FILE.kicad_pro] [--dru FILE.kicad_dru] [--out FILE.json] [--lang xx]

  kicad-rules   turn the design settings of a KiCad project and its custom rules into a rule file;
                what a condition, a layer or another net class would say is named and left out;
                a prototype never opened in KiCad (run `phoenix kicad-rules` alone for its options)

phoenix supply [--lang xx] [--json] <specification.json>

  supply        design a buck converter or a flyback from the mains from a specification file, with
                each quantity marked as calculated, estimated or assumed and inside or outside its
                model; a prototype compared with no real supply (run `phoenix supply` alone)

phoenix sanitize [--out BASE] [--threshold N] [--config FILE] [--lang xx] [--json] <folder>

  sanitize      find the footprints, symbols and device sets that are duplicated or nearly
                duplicated in a folder of EAGLE libraries: an inventory, a canonical geometric
                hash, a score against a threshold, groups to confirm by hand, an HTML and a JSON
                report and a plan of the master library that is never applied; the libraries
                are only read

phoenix sim <netlist or schematic.json> --op | --dc SRC START STOP STEP | --ac KIND N F1 F2 | --tran STEP STOP
              [--model FILE] [options]
phoenix sim --schematic <schematic> --op | --dc SRC START STOP STEP | --ac KIND N F1 F2 | --tran STEP STOP
              [--models FILE] [--no-erc] [options]
phoenix sim --check-filter FAMILY ORDER BAND F1 [F2] [options]
phoenix sim --config FILE <netlist> [<analysis>] --compare-ngspice

  sim           simulate a circuit with the solver of this program (modified nodal analysis, a
                prototype that can be compared with an installed ngspice): the DC operating
                point, a DC sweep, an AC sweep with group delay or a transient analysis of a SPICE-style netlist (diodes,
                LEDs, Zener diodes, bipolar and MOS transistors, switches, op-amps; a file of
                models with --model; the .op, .dc, .ac or .tran line of the netlist when no
                analysis is named) or of a schematic, as CSV or JSON; run `phoenix sim` alone
                for its options. With --schematic the netlist is made from the schematic
                and a table of models and chained to the solver with no file in between

phoenix netlist [--models FILE] [--out NEW.cir] [--json] [--lang xx] [--no-erc] <schematic>

  netlist       make the simulation netlist of a schematic (EAGLE, KiCad or the design model)
                with no netlist written by hand: the model of each part from a table (by value,
                symbol name or designator prefix) or from its attributes, values such as 4k7 or
                1u5, stable names for the nets and a report of what cannot be simulated with
                codes PHOENIX-NETLIST-<NNN>, after the electrical rule check; a dry run that
                writes only to a new file named with --out, a prototype, run `phoenix netlist`
                alone for its options

phoenix hier [--config FILE] [--json] [--lang xx] <schematic>

  hier          the hierarchy of sheets of a schematic: the sheets and the sheet symbols that show
                them, the instances (a sheet shown N times is N instances, with references such
                as U1/R1), the nets by hierarchical name with the instances where they have a
                pin, and the problems of the sheet symbols, pins, ports and buses with codes
                PHOENIX-HIER-<NNN> and PHOENIX-BUS-<NNN>; it only reads, a prototype, run
                `phoenix hier` alone for its options

phoenix ratsnest [--settings FILE] [--json] [--lang xx] <board>
phoenix route [--settings FILE] [--rules FILE] [--layer NAME] [--mode around|stop] [--json]
              [--lang xx] --from ELEMENT --to ELEMENT [--out FILE] <board>

  ratsnest      the connections still to be routed on a board, net by net
  route         one track (and the vias it needs) between two elements of a net, at 0, 45 and 90
                degrees, keeping the clearances of the rules; writes the board with the track to
                a new file given with --out (an existing file is never replaced); a prototype,
                run `phoenix route` alone for its options

phoenix autoroute export-dsn|import-ses|run [--rules FILE] [--out FILE] [--lang xx] <board> [<session>]
phoenix autoroute native [--nets N1,N2] [--layers L1,L2] [--config FILE] [--push] [--out FILE] <board>
phoenix autoroute compare [--synthetic] [--execute] [--out FILE] [<board>...]

  autoroute     routing by an external autorouter through files: write the board as a Specctra
                DSN file, read a Specctra session as a plan checked against the rules (all or
                nothing) and, only when config/autorouter.cfg switches it on and --execute is
                given, start the program; a dry run by default, a prototype, run
                `phoenix autoroute` alone for its options. `native` routes with the
                autorouter that needs no outside program (a grid, a search per layer with
                vias, rip-up and reroute within limits that count nodes); a dry run unless
                --out names a new file; `compare` reports both on the same boards

phoenix gerber-import [--config FILE] [--json] [--lang xx] [--out FILE] <file or folder> ...
phoenix gerber-import [--config FILE] [--json] [--lang xx] [--profile NAME] [--profiles FILE]
                      --roundtrip <board>
phoenix gerber-check [--config FILE] [--json] [--lang xx] <file or folder> ...
phoenix odb-import [--config FILE] [--step NAME] [--to-board FILE] [--json] [--lang xx]
                   [--out FILE] <job.tgz|job.tar|job.zip>
phoenix panel [--config FILE] [--columns N] [--rows N] [--boards A,B,...] [--profile NAME]
              [--json] [--lang xx] [--out FOLDER] [<board>]

  gerber-import read Gerber RS-274X and Excellon files as read-only geometry for review (the layer
                of each file from its attributes or its name, apertures and macros, polarity,
                regions, arcs, drill tools, holes and slots), with a code for what cannot be read;
                the files are only read, and --roundtrip exports a board and compares the files
                read back with it; a prototype, run `phoenix gerber-import` alone for its options
  gerber-check  check the structure of Gerber X2 and Excellon files (end command, definitions
                before use, regions, attributes) with the codes PHOENIX-GX2-nnn; the files are
                only read, a prototype, run `phoenix gerber-check` alone for its options
  odb-import    read an ODB++ job from its archive (.tgz, .tar or .zip) as read-only data: the
                layers of the matrix and, for one step, the profile, the features, the drill
                tools, the components, the nets and the zones of a rigid-flex board, with a code
                for each file that cannot be read, and the files packed with `compress` (.Z)
                that were unpacked, and with --to-board a board of the design model made
                from the step (layers, outline, tracks, zones, vias, legend) with a note for
                what is left out; the archive is only read, a prototype, run
                `phoenix odb-import` alone for its options
  panel         lay a board out in a matrix, or a list of different boards, with a gap, a frame,
                tabs with mouse bite holes or V-score lines, fiducials and tooling holes from
                config/panel.cfg, and write the copper, solder mask, paste, legend and drills of
                every copy and the outline of the panel; a dry run unless --out names a new
                folder, a prototype, run `phoenix panel` alone for its options

phoenix altium-import [--settings FILE] [--to-board FILE | --to-schematic FILE] [--json]
                      [--lang xx] <board.PcbDoc | library.PcbLib | sheet.SchDoc>

  altium-import read a binary file of Altium Designer into the design model: a board (.PcbDoc:
                layers, outline, nets, parts with their pads, tracks, arcs, vias, pours and
                silkscreen strokes), the footprints of a library (.PcbLib: their pads) or a
                schematic sheet (.SchDoc: parts, pins, wires, labels, power ports and nets); what
                is left out or changed is counted with the codes PHOENIX-ALTIUM-<NNN>, the report
                always lists what the reader never reads, the limits come from config/altium.cfg,
                and --to-board or --to-schematic write a new file; the commands that take a board
                also take a .PcbDoc; a prototype never compared with Altium Designer, run
                `phoenix altium-import` alone for its options

phoenix script run [--config FILE] [--rules FILE] [--parts FILE] [--dry-run] [--out FILE] [--json]
                   [--lang xx] <script> [<board or schematic> | --board FILE | --schematic FILE
                   | --library FILE]
phoenix script check [--config FILE] [--json] [--lang xx] <script>
phoenix script list [--json] [--show NAME]
phoenix script help
phoenix script report [--config FILE] [--json] [--html FILE] [--lang xx] <folder or script>
phoenix cam-import [--config FILE] [--json] [--out FILE] [--lang xx] <job.cam>

  script        run a script of the old command language, or of the second version (its first
                line is phoenix-script/2: variables, bounded loops and conditions on measures,
                queries and the operations of the editors on a board, a schematic or a library,
                all of them one step, in a sandbox with limits), on a copy of a document (a dry
                run unless --out is given; all or nothing, never replaces a file); check one of
                the second version without running it; list the example scripts; print the
                reference of the language; or report for each command of each script of the old
                language whether it is equivalent, adapted or pending, without running it; a
                prototype, run `phoenix script` alone for its options
  cam-import    read an output job into an export profile and report what could be translated

phoenix ulp check|report [--config FILE] [--support FILE] [--json] [--lang xx] <program>...
phoenix ulp run [--config FILE] [--board FILE] [--schematic FILE] [--expect FILE] <program>
phoenix ulp undo --board FILE --undo FILE --design-out FILE

  ulp           the user programs of the reference tool (files .ulp): check lists what is wrong
                with their shape, with line and column and the codes PHOENIX-ULP-<NNN>; report
                says what each program uses and what the list of allowed names
                (config/ulp_support.cfg) covers, with a verdict of covered, partly covered or not
                covered, and whether the evaluator runs it; run runs one program (pure
                computation and read-only walks over a board and a schematic, with limits of
                steps, memory and output; no file, no process, nothing written to the design
                unless the settings allow a design step, off by default, that undo takes back)
                and prints what it prints; exit code 0 ran, 1 the verification (--expect, or exit
                with a number other than 0) did not pass, 1 it could not be run; a prototype, the
                sandbox in a process of its own is not written, run `phoenix ulp` alone for its
                options

phoenix schedit [--erc-config FILE] [--json] [--lang xx] --apply OPERATIONS.json [--out FILE]
                <schematic>

  schedit       apply a file of editing operations (place, move, turn, mirror and delete parts,
                copy and paste, values and references, wires, net labels, power ports, bus labels)
                to a schematic, all or nothing, make the nets again from the drawing and run the
                electrical rule check on the result; a dry run unless --out names a new file
                (.json or .sch), and an input file is never written over (run `phoenix schedit`
                alone for its options)

phoenix boardedit [--rules FILE] [--settings FILE] [--json] [--lang xx] --apply OPERATIONS.json
                  [--out FILE] <board>

  boardedit     apply a file of editing operations to a board (place, move, turn, mirror, lock and
                remove components, orthogonal and 45-degree tracks, vias, change of layer, delete a
                stretch or a net, paste a net with the shortest route between two pads, tune a net
                to a length with meanders), all or nothing, with the design rules checked after
                each one: an operation that adds a rule error is refused unless it is forced; a
                dry run unless --out names a new file (.json or .brd), and an input file is never
                written over (run `phoenix boardedit` alone for its options); a prototype
                that also draws, tunes and corrects differential pairs (route_pair, tune_pair and
                fix_pair_gap)

phoenix pairs [--config FILE] [--pairs FILE] [--stackup FILE] [--json] [--lang xx] <board>

  pairs         check the differential pairs of a board: the gap, the symmetry, the uncoupled
                stretch, the lengths, the vias, the width and the impedance, with codes
                PHOENIX-PAIR-<NNN>; a dry run that writes nothing, a prototype, run `phoenix pairs`
                alone for its options

phoenix libedit [--apply OPERATIONS.json] [--symbol NAME=PINS.csv]...
                [--device SET=SYMBOL:FOOTPRINT[:PREFIX]]... [--plan SANITIZER.plan.json]
                [--out NEW.lbr] [--config FILE] [--json] [--lang xx] <library.lbr>
phoenix libedit --pin-table SET <library.lbr>
phoenix libedit --compare NEW.lbr [--config FILE] [--json] [--lang xx] <old library.lbr>
phoenix footprint <family> [--param NAME=VALUE ...] [--config FILE] [--into LIBRARY.lbr]
                  [--out NEW.lbr] [--json] [--lang xx]

  libedit       edit an EAGLE library with a file of operations (symbols, footprints, devices,
                pads, pins, openings and connections), all or nothing, check it and, with --out,
                save it as a new library that is read back and compared, with a copy of the
                original; a dry run otherwise, and a file that exists is never written over;
                --symbol makes a box symbol from a CSV of pins, --device joins a symbol and a
                footprint in a device set, --pin-table prints the pins and pads of one; with
                --compare it lists the footprints, symbols and device sets that differ between
                two libraries, exit code 1 when they differ
  footprint     make a footprint (chip, SOIC, TSSOP, QFN, QFP, DIP, header) from parameters by the
                method of IPC-7351B with the values of config/footprints.cfg, a prototype that is
                not checked against a datasheet (run either command alone for its options)

phoenix ipc list|show|generate|check|compare ...
phoenix libindex <folder> [--json] [--out INDEX.json] [--config FILE] [--lang xx]

  ipc           the own library of footprints by the method of IPC-7351B: families (chip, MELF,
                SOD, SOT, SOIC, SSOP, TSSOP, QFN, DFN, QFP, BGA, DIP, headers and connectors)
                with their dimensions in data files, three density levels and the canonical
                names (RESC1608X55N, SOIC127P600X175-8N); list, show, generate (a dry run unless
                --out names a new .lbr or .kicad_mod file), check the library and compare a
                footprint of yours with the generated one as a report; the dimensions are a
                prototype, not checked against a datasheet (run `phoenix ipc` alone for its
                options)
  libindex      walk a folder of EAGLE (.lbr) and KiCad (.kicad_mod, .kicad_sym) libraries, judge
                every footprint and symbol and make a deterministic index, phoenix-libindex/1,
                with the hash of each item, without copying the files; a dry run unless --out
                names a new file, a prototype

phoenix zones fill [--config FILE] [--rules FILE] [--zones FILE] [--out FILE] [--json]
                   [--lang xx] <board>
phoenix zones check [--config FILE] [--rules FILE] [--zones FILE] [--fill FILE] [--json]
                    [--lang xx] <board>
phoenix lengths [--config FILE] [--stackup FILE] [--groups FILE] [--out FILE] [--json]
                [--lang xx] <board>

  zones         fill the copper zones of a board (clearance from the rules, thermal reliefs on
                the pads of the net, islands judged by area, width and connection) or measure a
                fill against the board; a dry run unless --out names a new file, a prototype,
                run `phoenix zones` alone for its options
  lengths       the copper length and the delay of the nets of a board, groups of nets that
                must match in length and differential pairs; a prototype, run `phoenix lengths`
                alone for its options

phoenix si <crosstalk|reflect|eye|check> [--stackup FILE] [--net NAME] [--config FILE]
           [--out FILE] [--json] [--lang xx] <board>

  si            signal integrity estimates of a board: the crosstalk between parallel tracks, the
                reflections and terminations by the method of Bergeron with the slowing of the
                edge by the loss, a simplified eye diagram and the return path of the tracks, with
                the codes PHOENIX-SI-<NNN>; quasi-static, a prototype, a dry run unless --out names
                a new file, run `phoenix si` alone for its options

phoenix field2d <config|board> [--stackup FILE] [--net NAME] [--settings FILE] [--freq-ghz GHZ]
                [--refine N] [--out FILE] [--json] [--lang xx]

  field2d       the impedance, effective permittivity, inductance, delay and dielectric loss of the
                cross section of a line, and for a pair the differential and common impedance and
                the mutual capacitance and inductance, by a two-dimensional field solver (a mesh
                refined at the edges of the tracks, Laplace by finite differences), set beside the
                closed formulas of `stackup` with the difference in percent, with the codes
                PHOENIX-FIELD-<NNN>; a prototype, a dry run unless --out names a new file, run
                `phoenix field2d` alone for its options

phoenix thermal --currents FILE [--stackup FILE] [--net NAME] [--settings FILE] [--out FILE]
                [--json] [--lang xx] <board>

  thermal       the temperature rise that the current of each net (a file of `net = amps` lines)
                gives to its tracks and vias, by the fit of IPC-2221 and by the convection model of
                EH3D-THERMAL-LAB, with a warning above a limit of the settings and the codes
                PHOENIX-HEAT-<NNN>; a prototype, a dry run unless --out names a new file, run
                `phoenix thermal` alone for its options

phoenix stats [--config FILE] [--out FILE] [--json] [--lang xx] <board>

  stats         the statistics of a board: its size and area, the counts of parts, pads, tracks,
                vias and zones, the copper of each layer and the share of the board it covers, the
                balance of the layers that mirror each other, the drills by diameter and the
                density per square centimetre, with the codes PHOENIX-STATS-<NNN>; a dry run
                unless --out names a new file, a prototype whose copper is an upper bound, run
                `phoenix stats` alone for its options

phoenix testpoints [--config FILE] [--out FILE] [--json] [--lang xx] <board>

  testpoints    the test points of a board: the pads of the parts whose reference starts with TP
                or whose footprint is named as a test point, the nets that no test point reaches
                on the side that is probed, and the test points that are too small, too close to
                each other or too near the edge, with the codes PHOENIX-TP-<NNN>; a dry run unless
                --out names a new file, a prototype, run `phoenix testpoints` alone for its options

phoenix nets [--config FILE] [--out FILE] [--csv FILE] [--compare NETLIST] [--import NETLIST] [--lint] [--net PATTERNS] [--part REF] [--top N] [--json] [--lang xx] [<board>]

  nets          the nets of a board as a text netlist, one line for each net (`NET GND U1.1 C1.2`),
                the reading and checking of such a file against the limits of config/nets.cfg, the
                comparison of a file with a board or with another file (nets on one side only, a
                pin on another net or on none, a net under another name), a lint of the nets (one
                pin or none, names alike, and what the settings ask for), the size of the netlist
                (--top), the nets that match a pattern (--net), the pins of one part (--part) and
                the pins as CSV, with the codes PHOENIX-NETS-<NNN>; a
                dry run unless --out or --csv names a new file, a prototype, run `phoenix nets`
                alone for its options

phoenix ipc2581 [--config FILE] [--out FILE] [--d356 FILE] [--overwrite] [--json] [--lang xx] <board>
phoenix ipc2581 --read FILE [--config FILE] [--html FILE] [--stackup-out FILE] [--overwrite] [--json] [--lang xx]

  ipc2581       a board as an IPC-2581 file (revision C, a subset): the layers, the outline and
                its cutouts, the pads with their padstacks, the vias, the tracks, the outlines of
                the zones, the nets and a basic bill of materials, as an XML document that is the
                same every time, with the list of what it leaves out, with the codes
                PHOENIX-IPC2581-<NNN>; a dry run unless --out names the file, which is replaced
                only with --overwrite, a prototype that no viewer has opened; with --d356 it also
                writes the netlist of the board as an IPC-D-356A test file, a prototype whose
                columns have not been compared with the standard; with --read it reads an IPC-2581
                file of revision A, B or C instead (layers, stack-up with materials, holes, parts,
                nets, copper, what was left out) and can write the stack-up as HTML (--html) and as
                a job file for `phoenix stackup` (--stackup-out), run `phoenix ipc2581` alone for
                its options

phoenix server [--config FILE] [--kind rules|drill|bom|inspect] [--send] [--json] [--lang xx] <board | measurements>
phoenix server [--config FILE] --health [--json] [--lang xx]
phoenix server [--config FILE] --job ID [--json] [--lang xx]
phoenix server [--config FILE] --save-project PROJECT [--name NAME] [--tag TAG] [--json] [--lang xx] <file>
phoenix server [--config FILE] --load-project PROJECT --name NAME --out FILE [--version N] [--json] [--lang xx]

  server        a report of a board made by the station of EH3D-SERVER, the server that the
                machines and the other programs of the suite share: the rules of the maker against
                the tracks, the gaps and the holes, the drilling, the parts list, or an inspection
                of measurements, with the codes PHOENIX-SERVER-<NNN>; a dry run that shows the
                request unless --send is given and allow_network is true in the settings, --health
                asks whether the server is there, --job reads a job that is on it and
                --save-project and --load-project keep a file of a board in the project store of
                the server and read it back, a save over a file that exists naming the version it
                was made from (--tag), a prototype that has never talked to a running server, run
                `phoenix server` alone for its options

phoenix boarddiff [--config FILE] [--csv FILE] [--json] [--lang xx] <old board> <new board>

  boarddiff     the comparison of two revisions of a board: the layers, nets and parts that only
                one has, the parts with another value, footprint, place, turn or side, the pins
                on another net, the copper of each net on each layer, the vias, the zones and the
                outline, in a fixed order, with the codes PHOENIX-DIFF-<NNN>; parts are matched by
                reference and never by the ids of the objects, exit code 1 when the boards
                differ, a dry run unless --csv names a new file, a prototype, run
                `phoenix boarddiff` alone for its options

phoenix bom [--config FILE] [--prices FILE] [--parts FILE] [--schematic FILE] [--sourcing] [--equivalents] [--stackup FILE]
            [--boards N] [--variant NAME [--variant-file FILE]] [--csv FILE] [--json-file FILE]
            [--html FILE] [--assembler NAME --assembler-file FILE [--assembler-config FILE]]
            [--json] [--lang xx] <board>
phoenix assembly3d [--config FILE] --models FILE [--stackup FILE] [--obj FILE] [--step FILE]
                   [--json-file FILE] [--json] [--lang xx] <board>

  bom           the bill of materials of a board grouped by value, footprint and maker, with the
                cheapest supplier from a local price file, the cost per board and per batch with
                the waste, and an estimate of the cost of the boards from example tariffs (with
                --sourcing also where to buy it: each supplier, the cheapest single one and a
                split purchase, with --equivalents the lines that can be bought as one); CSV, JSON and HTML are written only to new files, a prototype, run `phoenix bom`
                alone for its options
  assembly3d    the board and its components as a 3D scene from the models of a table (STEP files
                or boxes), with collisions and a height limit checked on the boxes and a
                simplified OBJ and STEP export written only to new files, a prototype, run
                `phoenix assembly3d` alone for its options

phoenix parts search|show|check|import|export [--base PATH] [options] (run `phoenix parts` alone)

  parts         the local parts base: components kept in JSON and CSV files of your own (value,
                tolerance, power, voltage, footprint, symbol, maker, part number, parameters,
                simulation model, suppliers with prices by quantity break, state and
                alternatives), searched by text, value, footprint and part number, checked
                (footprints that do not exist, part numbers with other data, prices without a
                currency, price breaks out of order), imported from CSV into a new base and
                exported to a new file; nothing is fetched from a network, a prototype

phoenix pnp [--config FILE] [--maker NAME] [--parts FILE] [--dnp R1,R2,...] [--origin WORD]
            [--variant NAME [--variant-file FILE]] [--units mm|mil] [--lang xx] [--out FOLDER] <board>
phoenix stencil [--config FILE] [--profile NAME] [--profiles FILE] [--lang xx] [--out FOLDER]
                <board>
phoenix fabpack [--profile NAME] [--profiles FILE] [--pnp-config FILE] [--stencil-config FILE]
                [--costs FILE] [--parts FILE] [--prices FILE] [--maker NAME] [--panel-boards N]
                [--dnp R1,R2,...] [--lang xx] [--out FOLDER|FILE.zip] <board>

  pnp           the pick and place files of a board, one for each face, as CSV and JSON, with the
                centre of each part from its pads, extra rotations by footprint and maker from
                config/pnp_rotations.cfg and the origin and unit of your choice; a dry run unless
                --out names a new folder, a prototype, run `phoenix pnp` alone for its options
  stencil       the solder paste stencil of a board as Gerber files with reduced openings, large
                pads split into windows and the IPC-7525 ratios checked, from config/stencil.cfg;
                a dry run unless --out names a new folder, a prototype, run `phoenix stencil`
                alone for its options
  fabpack       the fabrication package of a board: Gerber, Excellon, pick and place, bills of
                materials of the assembly and stencil in one deterministic zip file or new folder
                with a manifest of SHA-256 sums; a dry run unless --out names a new destination,
                a prototype, run `phoenix fabpack` alone for its options

phoenix oracle run  [--dir FOLDER] [--suite NAME] [--out FILE] [--json] [--lang xx]
phoenix oracle list [--dir FOLDER] [--suite NAME]

  oracle        run the reference cases (published values with their source and tolerance)
                against the real calculations of the stack-up, RF, simulator, rules, lengths
                and zones, or list them; nothing is written unless --out names a new file, a
                prototype that does not compare anything with EAGLE, KiCad or a measurement,
                run `phoenix oracle` alone for its options

phoenix corpus run   [--dir FOLDER] [--filter TEXT] [--properties] [--settings FILE] [--out FILE] [--json] [--lang xx]
phoenix corpus list  [--dir FOLDER] [--filter TEXT] [--settings FILE]
phoenix corpus check [--dir FOLDER] [--settings FILE] [--lang xx]
phoenix corpus reduce --input FILE --out FILE [--max-runs N] [--lang xx] -- COMMAND... {}...

  corpus        run the own corpus (small hand-written boards, schematics, libraries and
                manufacturing files in the formats the suite reads or writes, with expectations
                worked out by hand, adversarial files, round trips between formats and, with
                --properties, properties on boards made from seeds), list it, or check that it
                is consistent, or reduce a file on which a command fails to a smaller one that fails
                in the same way; nothing is written unless --out names a new file, a prototype
                that holds no file of a maker, run `phoenix corpus` alone for its options

phoenix print <schematic|board|panel> [--kind svg|pdf] [--out FOLDER|FILE] [--paper A4]
              [--scale N] [--layers LIST] [--side top|bottom] [--lang xx] [--config FILE] <file>

  print         print a schematic (a page for each sheet), a board (the assembly plan of each side
                and its layers) or a panel of boards as SVG or as a PDF made by hand, with a
                border, a title block in the language chosen and a scale bar; a dry run unless
                --out names a file or a folder that does not exist yet, a prototype whose PDF has
                not been opened in real readers, run `phoenix print` alone for its options

phoenix dxf-import <drawing.dxf> --board BOARD [--layer LAYER] [--join-tolerance-mm N]
                   [--config FILE] [--rules FILE] [--force] [--out FILE.json] [--json] [--lang xx]
phoenix dxf-export <board|panel> [--out FILE.dxf] [--config FILE] [--silk] [--dimensions] [--json] [--lang xx] <file>
phoenix enclosure <board> --enclosure FILE [--models FILE] [--stackup FILE] [--config FILE]
                  [--step FILE] [--json] [--lang xx]
phoenix perf <board> [--config FILE] [--clearance-mm N] [--json] [--lang xx]

  dxf-import    the outline of a board from the contours of a DXF drawing: the pieces are joined
                into closed contours, the outer one becomes the outline and the contours inside it
                its cutouts; what is not understood is listed; all or nothing, checked by the
                design rules before and after; a dry run unless --out names a new .json file, a
                prototype, run `phoenix dxf-import` alone for its options
  dxf-export    a board (outline and cutouts, holes, outlines of the pads, silkscreen) or a panel (frame,
                scores, tabs, holes, fiducials) as a DXF drawing on layers with the names of
                config/dxf.cfg; written only to a new file, a prototype that no CAD program has
                opened, run `phoenix dxf-export` alone for its options
  enclosure     the board and its components against the walls, the lid, the floor and the screw
                posts of an enclosure (a box or an inner contour of a DXF drawing and a height):
                collisions and least clearances with the codes PHOENIX-ENCL-NNN, and the board as a
                STEP solid with its holes written only to a new file, a prototype, run
                `phoenix enclosure` alone for its options
  perf          how much work the copper clearance check and the ratsnest do on a board with the
                spatial index and without it, counted in comparisons and not timed, with the codes
                PHOENIX-SPATIAL-NNN; read-only, a prototype, run `phoenix perf` alone for its
                options

phoenix eagle-check [--layers FILE] [--json] [--lang xx] <file.brd|file.sch|file.lbr>
phoenix eagle-convert <dru-to-rules|rules-to-dru|cam-to-profile|layers|variants|xml> [options] <file>

  eagle-check   what a rewrite of an EAGLE file keeps, simplifies and leaves out: the proof that
                writing the XML tree and reading it again changes nothing, and the kinds of element
                that the design model simplifies or leaves out, with the codes
                PHOENIX-EAGLEX-<NNN> in eight languages; read-only, a prototype, run
                `phoenix eagle-check` alone for its options
  eagle-convert design rule files (.dru) into rule files and back, CAM jobs (.cam) into export
                profiles, the table of the layers and the variants and attributes of parts, each
                with the list of what has no equivalent; written only to a new file, a prototype,
                run `phoenix eagle-convert` alone for its options

phoenix eagle-import [--sch FILE] [--to-board FILE] [--json] [--lang xx] <board.brd>

  eagle-import  turn an EAGLE board (XML, or binary of versions 3 to 5) into a board of the design
                model and write it to a new file, with a code for what is not read; the files are
                only read, run `phoenix eagle-import` alone for its options

phoenix view [--settings FILE] [--lang xx] [<board or schematic>]
phoenix view --summary <file>  |  phoenix view --snapshot OUT.svg <file>  |  phoenix view --bench
phoenix --shot FILE.png [--size WxH] [--theme dark|light|contrast] [--window NAME] [--workspace edit|review|compact]
              [--wait N] [--replace] [--open FILE]

  view          a viewer and editor window of a board or a schematic (a build with the gui
                feature; a prototype), a text summary of a file, a picture of it as SVG, or a
                timing of the preparation and the selection on three synthetic boards; --shot takes
                a picture of the window and closes by itself (a build with the gui feature)

phoenix kit list [--kit FOLDER] [--type TYPE] [--config FILE] [--json] [--lang xx]
phoenix kit info [--kit FOLDER] [--config FILE] [--json] [--lang xx] <identifier>
phoenix kit copy [--kit FOLDER] [--config FILE] [--all] --out FOLDER [<identifier>...]

  kit           the starter kit made for this program (libraries, sample boards and schematics, user
                programs, rule and output profiles; GPL-3.0-or-later, not verified): list shows
                its pieces, info one of them, copy copies pieces (or --all) under --out after
                checking their SHA-256 and never writes over a file; run `phoenix kit` alone for
                every option; exit code 0 done, 1 not done, 2 wrong use

phoenix ai status [--config FILE] [--lang xx]
phoenix ai preview --task TEXT [--board FILE] [--config FILE] [--lang xx]
phoenix ai ask --task TEXT [--board FILE] --confirm CODE [--out FILE] [--config FILE] [--lang xx]

  ai            the bounded assistance, which is off: status shows the provider and the limits,
                preview shows the exact data of one operation and its confirmation code without
                sending anything, ask sends it only with that code and prints a proposal to
                review that is never applied; run `phoenix ai` alone for every option; exit code 0
                done, 1 not done, 2 wrong use

phoenix help [<topic or command>] [--lang xx]
phoenix --help [--lang xx]

  help          the listing of the commands and of the topics (schematic, board, libraries,
                manufacturing, simulation, rf, signal, formats, safety, errors, scripts), or the
                help of one topic or one command, in en, es, de, fr, it, ja, zh or pt

phoenix --limits FILE <command> ...  |  phoenix <command> ... --limits FILE

  --limits      every command takes it: the limits of the readers of EAGLE files
                (max_outline_rings, max_restrict_checks, max_bus_checks of config/eagle_board.cfg)
                of the checks of a board (max_polygon_points of config/board.cfg) and of the cut
                of the arcs of the outline (tolerance_nm, max_pieces of config/outline_arcs.cfg), as
                `key = value` lines of one file; without it the defaults of those files are used and
                no output changes. The file is only read
";

/// The options whose value is a path that a command writes to (or a folder it writes in).
pub const OUTPUT_OPTIONS: [&str; 20] = [
    "--out",
    "--dir",
    "--into",
    "--svg",
    "--csv",
    "--html",
    "--parts-out",
    "--assembler-file",
    "--to-board",
    "--stackup-out",
    "--to-schematic",
    "--to-lbr",
    "--board-out",
    "--zones-out",
    "--poured-out",
    "--ses-out",
    "--json-file",
    "--glb",
    "--obj",
    "--eh3dproj",
];

/// The message for the first value of an output option that is not an acceptable path to write
/// (see `output_path_problem` of the model), or none when every value is acceptable.
pub fn output_option_problem(args: &[String]) -> Option<String> {
    for pair in args.windows(2) {
        if OUTPUT_OPTIONS.contains(&pair[0].as_str()) {
            if let Some(reason) = eh3d_phoenix_model::output_path_problem(&pair[1]) {
                return Some(format!(
                    "{}: {}: {reason}",
                    sec_codes::OUTPUT_PATH_REFUSED,
                    pair[0]
                ));
            }
        }
    }
    None
}

/// Run the command line with the arguments that follow the program name. Returns the exit code.
pub fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    check::take_conversion_notes();
    check::take_lost();
    exit::reset();
    let mut code = dispatch(args, out, err);
    // fabrication files written from a design that was not read whole: done, but not as asked
    let command = match args.first().map(String::as_str) {
        Some("--config") => args.get(2),
        _ => args.first(),
    };
    let fabrication = [
        "export",
        "fabpack",
        "panel",
        "pnp",
        "stencil",
        "ipc2581",
        "dxf-export",
    ];
    if check::take_lost() && code == 0 && command.is_some_and(|c| fabrication.contains(&c.as_str()))
    {
        code = 3;
    }
    for note in check::take_conversion_notes() {
        let _ = writeln!(err, "{note}");
    }
    code
}

fn dispatch(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let mut args = args.to_vec();
    let mut config = InventoryConfig::default();
    if args.first().map(String::as_str) == Some("--config") {
        if args.len() < 3 {
            let _ = err.write_all(USAGE.as_bytes());
            return 2;
        }
        let parsed = bounded::read_config_text(&args[1])
            .map_err(|e| e.to_string())
            .and_then(|text| InventoryConfig::parse(&text).map_err(|e| e.to_string()));
        match parsed {
            Ok(parsed) => config = parsed,
            Err(message) => {
                let _ = writeln!(err, "error: cannot use the configuration: {message}");
                return 1;
            }
        }
        args.drain(..2);
    }
    if let Some(message) = output_option_problem(&args) {
        let _ = writeln!(err, "error: {message}");
        return 2;
    }
    // `--limits FILE` is read by every command: the limits of the readers of EAGLE files and of
    // the checks of a board (config/eagle_board.cfg and config/board.cfg); without it the defaults
    // are in force. The file is read, never written, so it is not an output option
    let limits_file = match limits::take_option(&mut args) {
        Ok(file) => file,
        Err(message) => {
            let _ = writeln!(err, "error: {message}");
            return 2;
        }
    };
    let _limits_guard = match limits_file {
        Some(path) => match limits::Limits::load(&path) {
            Ok(loaded) => limits::Guard::set(loaded),
            Err(message) => {
                let _ = writeln!(err, "error: {message}");
                return 1;
            }
        },
        None => limits::Guard::set(limits::Limits::default()),
    };
    let rest: Vec<&str> = args.iter().map(String::as_str).collect();
    // the words of the table of commands, then `help` and the options that ask for it
    if let Some((name, tail)) = rest.split_first() {
        if let Some(handler) = commands::command(name).and_then(|c| c.run) {
            return handler(tail, out, err);
        }
        if *name == "help" {
            return help::help_command(tail, false, out, err);
        }
        if matches!(*name, "--help" | "-h") {
            return help::help_command(tail, true, out, err);
        }
    }
    if let ["eagle-rate", source, copies] = rest.as_slice() {
        return eagle_rate(Path::new(source), Path::new(copies), out, err);
    }
    let (json, folder) = match rest.as_slice() {
        ["inventory", "--json", folder] => (true, *folder),
        ["inventory", folder] if *folder != "--json" => (false, *folder),
        _ => {
            let _ = err.write_all(USAGE.as_bytes());
            return 2;
        }
    };
    match inventory(Path::new(folder), &config) {
        Ok(report) => {
            let text = if json {
                report.to_json() + "\n"
            } else {
                report.to_text()
            };
            let _ = out.write_all(text.as_bytes());
            0
        }
        Err(error) => {
            // the message names a path the caller gave or one below it: the caller already knows it
            let _ = writeln!(err, "error: {error}");
            1
        }
    }
}

/// The largest job or settings file that `stackup` reads, in bytes.
const MAX_STACKUP_FILE_BYTES: u64 = 4 * 1024 * 1024;

fn read_bounded(path: &str) -> Result<String, String> {
    let length = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if length > MAX_STACKUP_FILE_BYTES {
        return Err(format!(
            "the file is larger than {MAX_STACKUP_FILE_BYTES} bytes"
        ));
    }
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}

fn stackup_command(args: &[&str], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    if args.contains(&"--library") {
        return stackup_library::library_command(args, out, err);
    }
    let mut file: Option<&str> = None;
    let mut freq: Option<f64> = None;
    let mut settings_path: Option<&str> = None;
    let mut language = Language::En;
    let mut json = false;
    let mut compare_field = false;
    let mut html_path: Option<&str> = None;
    let mut material_ids: Vec<&str> = Vec::new();
    let mut iter = args.iter().copied();
    while let Some(arg) = iter.next() {
        match arg {
            "--json" => json = true,
            "--field2d" => compare_field = true,
            "--html" => match iter.next() {
                Some(path) => html_path = Some(path),
                None => {
                    let _ = err.write_all(USAGE.as_bytes());
                    return 2;
                }
            },
            "--material" => match iter.next() {
                Some(id) => material_ids.push(id),
                None => {
                    let _ = err.write_all(USAGE.as_bytes());
                    return 2;
                }
            },
            "--freq-ghz" => freq = iter.next().and_then(|v| v.parse::<f64>().ok()),
            "--settings" => match iter.next() {
                Some(path) => settings_path = Some(path),
                None => {
                    let _ = err.write_all(USAGE.as_bytes());
                    return 2;
                }
            },
            "--lang" => match iter.next().and_then(Language::from_tag) {
                Some(found) => language = found,
                None => {
                    let _ = err.write_all(USAGE.as_bytes());
                    return 2;
                }
            },
            other if !other.starts_with("--") && file.is_none() => file = Some(other),
            _ => {
                let _ = err.write_all(USAGE.as_bytes());
                return 2;
            }
        }
    }
    let (Some(file), Some(freq)) = (file, freq) else {
        let _ = err.write_all(USAGE.as_bytes());
        return 2;
    };
    let settings = match settings_path {
        None => StackupSettings::default(),
        Some(path) => match read_bounded(path)
            .and_then(|text| StackupSettings::parse(&text).map_err(|e| e.to_string()))
        {
            Ok(settings) => settings,
            Err(message) => {
                let _ = writeln!(err, "error: cannot use the settings: {message}");
                return 1;
            }
        },
    };
    let extra = match materials::samples(&material_ids) {
        Ok(extra) => extra,
        Err(error) => {
            let _ = writeln!(err, "error {}: {}", error.code(), error.message(language));
            return 2;
        }
    };
    let job = match read_bounded(file) {
        Ok(text) => match StackupJob::parse_with(&text, extra) {
            Ok(job) => job,
            Err(error) => {
                let _ = writeln!(err, "error {}: {}", error.code(), error.message(language));
                return 1;
            }
        },
        Err(message) => {
            let _ = writeln!(err, "error: cannot read the job file: {message}");
            return 1;
        }
    };
    let html = match html_path {
        None => None,
        Some(path) => {
            if Path::new(path).exists() {
                let _ = writeln!(err, "error: {path} exists and is never replaced");
                return 1;
            }
            match stackup_html(&job.stackup, language) {
                Ok(page) => Some((path, page)),
                Err(error) => {
                    let _ = writeln!(err, "error {}: {}", error.code(), error.message(language));
                    return 1;
                }
            }
        }
    };
    let outcomes = job.run(freq, &settings);
    let appendix = if compare_field {
        match field2d::appendix(&job, freq, &settings, language) {
            Ok(found) => Some(found),
            Err(error) => {
                let _ = writeln!(err, "error: {}", error.message(language));
                return 1;
            }
        }
    } else {
        None
    };
    let text = if json {
        let mut json_text = report_json(&job.stackup.name, freq, &outcomes, language);
        if let Some((_, value)) = &appendix {
            if let Ok(mut merged) = serde_json::from_str::<serde_json::Value>(&json_text) {
                if let Some(map) = merged.as_object_mut() {
                    map.insert("field2d".to_owned(), value.clone());
                }
                json_text = serde_json::to_string_pretty(&merged).unwrap_or(json_text);
            }
        }
        json_text.push('\n');
        json_text
    } else {
        let mut shown = report_text(&job.stackup.name, freq, &outcomes, language);
        if let Some((extra, _)) = &appendix {
            shown.push_str("\nthe field solver (phoenix field2d) on the same lines\n");
            shown.push_str(extra);
        }
        shown
    };
    if let Some((path, page)) = &html {
        let written = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .and_then(|mut file| file.write_all(page.as_bytes()));
        if let Err(error) = written {
            let _ = writeln!(err, "error: cannot write {path}: {error}");
            return 1;
        }
    }
    let _ = out.write_all(text.as_bytes());
    if let Some((path, _)) = &html {
        if !json {
            let _ = writeln!(out, "written: {path}");
        }
    }
    if outcomes.iter().any(|o| o.result.is_err()) {
        1
    } else {
        0
    }
}

fn eagle_rate(source: &Path, copies: &Path, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    use eh3d_phoenix_eagle::{corpus, Limits};
    match corpus::snapshot(source, copies, &["lbr", "brd", "sch"]) {
        Ok((records, problems)) => {
            let rate = corpus::measure(&records, &Limits::default());
            let _ = out.write_all(rate.to_text().as_bytes());
            let _ = writeln!(out, "copy problems: {}", problems.len());
            0
        }
        Err(error) => {
            let _ = writeln!(err, "error: {error}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(list: &[&str]) -> (i32, String, String) {
        let args: Vec<String> = list.iter().map(|s| s.to_string()).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn the_view_command_is_reached_and_says_what_it_refuses() {
        let (code, out, err) = call(&["view", "--summary"]);
        assert_eq!(code, 2);
        assert!(out.is_empty());
        assert!(err.contains("--summary needs a file"), "{err}");
        let (code, out, _) = call(&["view", "--bench", "--settings", "/nonexistent/viewer.cfg"]);
        assert_eq!(code, 1);
        assert!(out.is_empty());
    }

    #[test]
    fn usage_errors_exit_2() {
        for list in [
            &[][..],
            &["inventory"],
            &["inventory", "--json"],
            &["nonsense", "x"],
            &["--config", "x"],
        ] {
            let (code, out, err) = call(list);
            assert_eq!((code, out.is_empty()), (2, true), "{list:?}");
            assert!(err.contains("inventory"));
        }
    }

    #[test]
    fn inventory_prints_text_and_json_without_names() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("TopSecret.brd"),
            "<eagle version=\"9.6.2\"></eagle>",
        )
        .unwrap();
        let folder = dir.path().to_str().unwrap();
        let (code, text, _) = call(&["inventory", folder]);
        assert_eq!(code, 0);
        assert!(text.contains("files: 1") && text.contains("version 9.6.2: 1"));
        let (code, json, _) = call(&["inventory", "--json", folder]);
        assert_eq!(code, 0);
        assert!(json.contains("\"eagle-xml\""));
        assert!(!text.contains("TopSecret") && !json.contains("TopSecret"));
    }

    #[test]
    fn eagle_rate_copies_measures_and_shows_no_names() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("originals");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            src.join("TopSecret.brd"),
            "<eagle version=\"9.6.2\"><drawing><board><elements/><signals/></board></drawing></eagle>",
        )
        .unwrap();
        std::fs::write(src.join("Broken.sch"), "not xml").unwrap();
        let copies = dir.path().join("copies");
        let (code, text, _) = call(&[
            "eagle-rate",
            src.to_str().unwrap(),
            copies.to_str().unwrap(),
        ]);
        assert_eq!(code, 0);
        assert!(text.contains("files: 2") && text.contains("version 9.6.2: 1"));
        assert!(text.contains("code PHOENIX-EAGLE-001: 1"));
        assert!(text.contains("copy problems: 0"));
        assert!(!text.contains("TopSecret") && !text.contains("Broken"));
        // a folder for the copies inside the originals is refused
        let (code, _, err) = call(&[
            "eagle-rate",
            src.to_str().unwrap(),
            src.join("in").to_str().unwrap(),
        ]);
        assert_eq!(code, 1);
        assert!(err.contains("outside"));
    }

    #[test]
    fn a_missing_folder_and_a_bad_config_exit_1() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("absent");
        assert_eq!(call(&["inventory", missing.to_str().unwrap()]).0, 1);
        let cfg = dir.path().join("p.cfg");
        std::fs::write(&cfg, "max_files = lots\n").unwrap();
        let (code, _, err) = call(&[
            "--config",
            cfg.to_str().unwrap(),
            "inventory",
            dir.path().to_str().unwrap(),
        ]);
        assert_eq!(code, 1);
        assert!(err.contains("configuration"));
    }

    #[test]
    fn the_config_file_changes_the_bounds() {
        let dir = tempfile::tempdir().unwrap();
        for n in 0..3 {
            std::fs::write(dir.path().join(format!("f{n}.txt")), "x").unwrap();
        }
        let cfg = dir.path().join("p.cfg");
        std::fs::write(&cfg, "max_files = 2\n").unwrap();
        let (code, _, err) = call(&[
            "--config",
            cfg.to_str().unwrap(),
            "inventory",
            dir.path().to_str().unwrap(),
        ]);
        assert_eq!(code, 1);
        assert!(err.contains("number of files"));
    }

    /// A job with invented material values: one line with a width and one with a target.
    const STACKUP_JOB: &str = r#"{
        "stackup": {"name": "two-layer", "layers": [
            {"kind": "copper", "name": "top", "thickness": {"um": 35.0}},
            {"kind": "core", "name": "core", "thickness_nm": 1600000, "material": "fr4-test"},
            {"kind": "copper", "name": "bottom", "thickness": {"um": 35.0}}]},
        "materials": [{"name": "fr4-test", "dk_points": [[1.0, 4.5], [10.0, 4.3]],
                       "df_points": [[1.0, 0.02], [10.0, 0.022]]}],
        "lines": [
            {"name": "fixed", "kind": "microstrip", "layer": "top", "width_nm": 3000000},
            {"name": "fifty", "kind": "microstrip", "layer": "top", "target_ohm": 50.0}]
    }"#;

    #[test]
    fn stackup_prints_the_lines_as_text_and_as_json() {
        let dir = tempfile::tempdir().unwrap();
        let job = dir.path().join("job.json");
        std::fs::write(&job, STACKUP_JOB).unwrap();
        let path = job.to_str().unwrap();
        let (code, text, err) = call(&["stackup", path, "--freq-ghz", "2"]);
        assert_eq!((code, err.is_empty()), (0, true), "{err}");
        assert!(text.contains("line fixed (microstrip)") && text.contains("impedance:"));
        assert!(text.contains("(found from the target impedance)"));
        let (code, json, _) = call(&["stackup", "--json", "--freq-ghz", "2", path]);
        assert_eq!(code, 0);
        assert!(json.starts_with('{') && json.ends_with("}\n"));
        assert!(json.contains("\"impedance_ohm\""));
        let (code, german, _) = call(&["stackup", path, "--freq-ghz", "20", "--lang", "de"]);
        assert_eq!(code, 1);
        assert!(german.contains("Frequenz außerhalb der veröffentlichten Punkte"));
    }

    #[test]
    fn stackup_writes_the_layers_as_a_page_to_a_new_file_only() {
        let dir = tempfile::tempdir().unwrap();
        let job = dir.path().join("job.json");
        std::fs::write(&job, STACKUP_JOB).unwrap();
        let path = job.to_str().unwrap();
        let html = dir.path().join("stack.html");
        let html_path = html.to_str().unwrap();
        let (code, text, err) = call(&["stackup", path, "--freq-ghz", "2", "--html", html_path]);
        assert_eq!((code, err.is_empty()), (0, true), "{err}");
        assert!(text.ends_with(&format!("written: {html_path}\n")), "{text}");
        let page = std::fs::read_to_string(&html).unwrap();
        assert!(page.contains("<html lang=\"en\">") && page.contains("two-layer"));
        assert!(page.contains("Total thickness (um): 1670.000"), "{page}");
        // A page that exists is never replaced, and nothing is computed then.
        let before = std::fs::read(&html).unwrap();
        let (code, text, err) = call(&["stackup", path, "--freq-ghz", "2", "--html", html_path]);
        assert_eq!((code, text.is_empty()), (1, true));
        assert!(err.contains("never replaced"), "{err}");
        assert_eq!(std::fs::read(&html).unwrap(), before);
        // The words follow --lang and the JSON on the screen is not changed.
        let other = dir.path().join("pila.html");
        let other_path = other.to_str().unwrap();
        let (code, json, _) = call(&[
            "stackup",
            path,
            "--freq-ghz",
            "2",
            "--json",
            "--lang",
            "es",
            "--html",
            other_path,
        ]);
        assert_eq!(code, 0);
        assert!(json.starts_with('{') && json.ends_with("}\n"));
        assert!(std::fs::read_to_string(&other).unwrap().contains("Apilado"));
        // The option needs a file.
        let (code, _, err) = call(&["stackup", path, "--freq-ghz", "2", "--html"]);
        assert_eq!(code, 2);
        assert!(err.contains("phoenix stackup"));
    }

    #[test]
    fn stackup_reads_the_settings_file() {
        let dir = tempfile::tempdir().unwrap();
        let job = dir.path().join("job.json");
        std::fs::write(&job, STACKUP_JOB).unwrap();
        let path = job.to_str().unwrap();
        let settings = dir.path().join("s.cfg");
        std::fs::write(&settings, "synth_max_iterations = 1\n").unwrap();
        let (code, text, _) = call(&[
            "stackup",
            path,
            "--freq-ghz",
            "2",
            "--settings",
            settings.to_str().unwrap(),
        ]);
        // one step is not enough to find the width of the second line
        assert_eq!(code, 1);
        assert!(text.contains("PHOENIX-STACK-008"));
        std::fs::write(&settings, "nonsense\n").unwrap();
        let (code, _, err) = call(&[
            "stackup",
            path,
            "--freq-ghz",
            "2",
            "--settings",
            settings.to_str().unwrap(),
        ]);
        assert_eq!(code, 1);
        assert!(err.contains("settings"));
    }

    #[test]
    fn stackup_arguments_and_files_that_cannot_be_used_exit_2() {
        let dir = tempfile::tempdir().unwrap();
        let job = dir.path().join("job.json");
        std::fs::write(&job, STACKUP_JOB).unwrap();
        let path = job.to_str().unwrap();
        let bad = dir.path().join("bad.json");
        std::fs::write(&bad, "not json").unwrap();
        let missing = dir.path().join("absent.json");
        let (bad_path, missing_path) = (bad.to_str().unwrap(), missing.to_str().unwrap());
        for list in [
            &["stackup"][..],
            &["stackup", path],
            &["stackup", path, "--freq-ghz"],
            &["stackup", path, "--freq-ghz", "fast"],
            &["stackup", path, "--freq-ghz", "2", "--lang", "xx"],
            &["stackup", path, "--freq-ghz", "2", "--nonsense"],
            &["stackup", "--freq-ghz", "2", bad_path],
            &["stackup", "--freq-ghz", "2", missing_path],
        ] {
            let (code, out, err) = call(list);
            // a job file that cannot be used is work not done, the rest is wrong use
            let unread = [bad_path, missing_path].iter().any(|f| list.contains(f));
            let wanted = if unread { 1 } else { 2 };
            assert_eq!((code, out.is_empty()), (wanted, true), "{list:?}");
            assert!(!err.is_empty(), "{list:?}");
        }
    }
}
