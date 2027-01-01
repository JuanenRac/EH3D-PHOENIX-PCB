# EH3D-PHOENIX-PCB: manufacturing export

The crate `eh3d-phoenix-export` turns a board into the files a manufacturer and an assembler ask for, and the command `phoenix export` runs it. It is a prototype: the files have been read back only by the parsers of this repository (EH3D-CORE-LIBS), never opened in two independent viewers and never sent to a manufacturer (PPCB-009, PPCB-010 and PPCB-011 in `REQUIREMENTS.md`).

## What it writes

| File | Content |
|---|---|
| `NN_<layer>.gbr` | One Gerber X2 file per layer of the board, in the order copper, solder mask, paste, legend, profile, documentation |
| `drill_pth.drl` | Excellon file of the plated holes: vias and the drilled pads that appear on a copper layer |
| `drill_npth.drl` | Excellon file of the holes that are not plated: drilled pads whose field `plated` is false or that appear on no copper layer (mounting holes) |
| `drill_pth_blind_<from>-<to>.drl`, `drill_pth_buried_<from>-<to>.drl` | Excellon file of the blind or the buried vias that join one pair of copper layers (counted from 1 at the top of the stack), one file for each pair and each kind, with `.FileFunction` `Plated,<from>,<to>,Blind` or `Plated,<from>,<to>,Buried`; the name follows `drill.plated_file`; the plated file then holds the through holes only |
| `placement.csv` | Pick and place: reference, value, package, X, Y, rotation, side |
| `bom.csv` | Bill of materials grouped by value and package, with the designators and the quantity |
| `manifest.json` | The SHA-256 and the size of every other file, as canonical JSON (the integrity record of EH3D-COMMON) |

On a board of more than two copper layers that has vias, the stack-up must list every copper layer and every via must join two different layers of it. Otherwise nothing is written (`PHOENIX-EXPORT-034`): the hole would be drilled through inner copper that was not cleared. An output job (`.cam`) has no section for blind and buried vias, so their drill files follow the first file with plated holes it asks for, named after it (`board_blind_1-2.drd`).

A file name and a column come from the profile; the names above are the defaults. A file that has nothing to hold (no hole of its kind) is not written. A board without components still gets the two CSV files, with only their header, and a note. Features of the bare board, such as mounting holes (no value, no schematic part and only holes that are not plated), are in neither CSV file.

## Gerber X2

Every layer file has `.GenerationSoftware` (`EH3D,PHOENIX-PCB,<version of the crate>`), `.FileFunction` and, for copper, solder mask, paste and legend, `.FilePolarity`. This is the level `legacy` of the section `gerber.x2` of a profile and it is the default; the levels `x1` (no attribute), `file`, `aperture` and `full` (the file, aperture and object attributes, with the net, pin and component of every object) are described in `docs/GERBER_X2.md`.

| Layer | `.FileFunction` | `.FilePolarity` |
|---|---|---|
| Copper | `Copper,L<n>,Top\|Inr\|Bot` from the order of `copper_stack` | Positive |
| Solder mask | `Soldermask,Top\|Bot` from the side of the layer | Negative |
| Paste | `Paste,Top\|Bot` | Positive |
| Silkscreen | `Legend,Top\|Bot` | Positive |
| Outline | `Profile,NP` | not written |

A function that needs a fact the board does not give (the order of the copper layers, the side of a mask, paste or legend layer) is left out and a note says so (`PHOENIX-EXPORT-003`, `-008`, `-017`).

What is drawn:

* **Copper:** zones as a region of their outline (the filled copper of a zone goes as one region for each polygon through the board that the board editor pours, `docs/BOARD_ZONES.md`); right after each zone the export clears out of it, with objects of clear polarity (`LPC`, then `LPD` again before the copper of the board), the cutouts of the zone (`cutouts`, regions) a keep-away of the clearance of the zone around every track, via and pad of another net that lies on the layer and around every hole that is not plated (of any layer; the length of the slot for a slot or, when the design says nothing of the hole, for an oblong pad), each written when it takes copper from the outline of that zone (so a track that only crosses the zone is cleared too, and what is away from it takes nothing from other copper) and, when the profile asks for it (`gerber.zone_thermal_spokes = 4`), the gaps of a thermal relief around each round pad of the net of the zone that lies inside it (pieces of the ring between the pad and `gerber.zone_thermal_gap_nm` beyond it, between four spokes of `gerber.zone_thermal_spoke_width_nm` along the axes, or above and below two spokes along the x axis, written as regions of clear polarity so the pad and the spokes stay copper; with `gerber.zone_thermal_non_round` the rectangular and oblong pads get the same ring around their own outline, one L shaped piece in each quadrant for four spokes, a piece above and one below for two; a rectangular pad with a roundness keeps its round corners in the ring, which is the same distance from the pad all round, with corners of the radius of the pad plus the gap cut into the same six chords as the corners of the pad, so that no sliver of the pour is left between the pad and the gap; and the gaps of a pad turned by an angle that is not a right angle are made along its own axes and turned with it) and, when `gerber.zone_island_min_area_nm2` is above 0, the zones of one net and one layer that share a stretch of border make one island whose area (the outlines less the cutouts) is compared with it: a smaller island, with its clearing, is not written (`PHOENIX-EXPORT-021`), so the regions of the pour are dark and what takes copper away from them is clear, in the order that makes the result right: clear polarity takes away everything drawn before it, so a clearing or thermal gap of one pour that reaches a pour drawn earlier is written as the regions of its part inside its own pour, and a pour that lies inside a larger one (in one of its cutouts) is drawn after it; with `gerber.zone_edge_clearance_nm` above 0 a strip of that width on each side of the outline and of its openings is cleared out of the pours; tracks with lines and arcs (an arc is written with its centre offset and direction), vias and pads flashed (a via has a pad on both of its end layers and on every copper layer between them in the stack-up of the board, so a through via has one on the inner layers too).
* **Pads:** circle, rectangle and obround apertures. A pad turned by a multiple of 90 degrees swaps its sides. A rectangular or oblong pad at any other angle, and a rectangular pad with rounded corners (`roundness` above 0) at every angle, is written as a region of straight pieces (six for each quarter of a rounded corner), also in the mask and the paste, where it grows or shrinks like every other pad; its keep-away in a pour is turned with it, and with aperture attributes it carries `.AperFunction`. The angle of a pad on the board is the turn of its part plus its own turn on the top side and minus its own turn on the bottom side, where the part is mirrored before it is turned. A hole that is not plated (`plated` false) has no pad on the copper layers, no paste (layer or stencil) and keeps its opening in the mask. A pad with a form or an offset of its own (`copper` in the board: chamfered, octagonal, trapezoidal, custom or offset from the hole) is written as a region of its copper at every angle, mirrored on the bottom side, and grown or shrunk in the mask and the paste; its keep-away is the copper itself and a round pen along its edges, and it gets the relief of the pour around the box of its copper (a custom pad stays solid). A zone that says how it joins its pads (`zone_reliefs`: `thermal`, `solid` or `none`, with a gap, a spoke width and 2 or 4 spokes) takes the place of the profile for itself.
* **Solder mask and paste:** the pads of the layer, larger by `gerber.mask_expansion_nm` on each side in the mask and smaller by `gerber.paste_shrink_nm` in the paste. A pad with a margin of its own (`margins` of the board model, read from KiCad and EAGLE files) takes it in the mask in place of the expansion of the profile; in the paste, and in the stencil, its opening is never larger than the margin nor than the profile says. An opening is never smaller than 1 micrometre, so no pad is lost from a file. Vias are covered (tented).
* **Legend:** the strokes of the text and lines of the silkscreen layer, from the built-in stroke font.
* **Profile:** the outline polygon and then each cutout inside it (`outline_cutouts`: openings and interior slots), every one a closed contour of lines of `gerber.outline_width_nm`.
* **Apertures** are numbered from 10 in the order of their sorted shapes, so there is one definition per shape.

A zone with a clearance of zero keeps off the copper of other nets as well: the tracks, vias and pads of other nets and the holes that are not plated are cut out of it at their own size, so a pour is never written over them (a KiCad zone that gives no clearance is read as zero, and was written over them before).

Two zones of different nets closer than the keep-away of one of them to a pad or a via of the other still cut that pad or via from its own pour: the clear objects of a Gerber file act on everything drawn before them.

Zones of different nets that lie over each other are never written as one piece of copper. Each zone has a priority in the board (`zone_priorities`; 0 when none is given): the `rank` of an EAGLE polygon (rank 1 wins over rank 2, and so on; EAGLE ranks 1 to 6) and the `priority` of a KiCad zone (a higher number wins) are read into it, and written back by the EAGLE and KiCad writers. The pour of the lower priority is drawn first and the whole outline of the pour that wins, with a keep-away of the larger of the two clearances around its edge, is cleared out of it (`PHOENIX-EXPORT-024`; `PHOENIX-EXPORT-025` when the winning pour has a cutout that meets the other, where copper of the lower pour could stay and is not given back). Two zones of different nets, over each other, with the same priority cannot be told apart in the files: the export of that board stops with `PHOENIX-EXPORT-023` and writes nothing, and the readers of both formats warn when they read such a pair. A zone lying wholly in a cutout of another is not a pair over each other. Two pours of different nets that do not lie over each other but are closer than the larger of their two clearances are treated alike: when their priorities differ, the pour of the lower priority is cut back from the other in the same way, so that the gap in the files is the clearance; when the priorities are the same nothing says which gives way, both are written as they are and the export says so (`PHOENIX-EXPORT-026`, a warning, not an error: the copper is not joined, only closer than asked). The fill of the zones (`docs/ZONES.md`) uses the same priorities when the zone file gives none.

The same rule is applied wherever the files hold pours. The IPC-2581 file orders the pours of a layer in the same way and writes, after a pour that is cut back, a set of negative polarity with the whole outline of the pour that wins and a line along its edge (`PHOENIX-IPC2581-018`); the same pair with one priority stops that export too (`PHOENIX-IPC2581-017`, `docs/IPC2581.md`). The DXF drawing of a board holds no pour at all (`docs/DXF.md`), and there is no ODB++ writer: the ODB++ code of the suite reads the matrix of a job and writes nothing (`docs/GERBER_IMPORT.md`). Boards of real EAGLE or KiCad files have not been exported and compared with the tools that made them, and no viewer of IPC-2581 has opened a file with a cut-back pour. The IPC-2581 file also writes the keep-away of each pour around the tracks, vias, pads and unplated holes of other nets, as a set of negative polarity after the pour (`PHOENIX-IPC2581-020`), so that the pour is not read as copper over them; it has not been opened in a viewer either.

Not done: copper pours made by the export itself beyond the clear-polarity cutouts and keep-away above (a zone is its outline, `PHOENIX-EXPORT-002`; the poured board of `docs/BOARD_ZONES.md` carries the polygons of a fill), thermal reliefs with other numbers of spokes, Gerber aperture macros, back drilling and the component attributes beyond the reference, the pin and the net.

## Excellon

Units are millimetres and the style is chosen in the profile: a decimal point with 1 to 8 decimals, or a fixed format of 1 to 8 integer and 1 to 8 decimal digits (announced in a `FILE_FORMAT` comment). Tools are numbered from 1 in the order of their diameters; the holes are ordered by tool, then Y, then X. Each file starts with comments in the X2 form for Excellon: `.GenerationSoftware` and `.FileFunction` (`Plated,1,<n>,PTH` or `NonPlated,1,<n>,NPTH`, with `<n>` the number of copper layers).

A drilled pad is plated when its field `plated` is true (the default) and its pad appears on a copper layer; a hole that is not plated has no copper at all in the Gerber files, only its opening in the mask. A via is a through hole in the plated file when it joins the first and the last layer of the stack-up, or when the board has no stack-up; a blind via (one end on an outer layer) and a buried via (both ends on inner layers) go to the file of their pair of layers. With `drill.oblong_as_slot` a drilled oblong pad is written as a slot (`G85`) of the tool of its drill: the slot is as long as the pad is long in proportion to the drill (long side times drill over short side, rounded down to a nanometre), centred on the pad and along its long side, at the angle of the pad on the board, any angle. Without the option an oblong pad is a round hole (`PHOENIX-EXPORT-006`). A pad whose design says what its hole is (`slot` in the model) does not depend on the option: a slot is routed with the tool of its width between the centres of its two ends, and a hole that is said to be round stays round (the `long` pads of EAGLE).

## Back drilling

`eh3d_phoenix_export::backdrill` plans and writes the back drills of the through vias of the nets that `config/backdrill.cfg` lists (`nets`; none is listed in the file that comes with the program, so nothing is planned by default). A through via joins only the layers where a track, a pad or a pour of its net touches it; the part of the barrel beyond the deepest of them, on each side, is a stub. A back drill is a second hole, wider by `oversize_nm`, made from the surface on the side of the stub down to `residual_nm` before the centre of that layer.

* The board model holds no thicknesses, so the settings give `board_thickness_nm` and `copper_z_nm` (the depth of the centre of each copper layer from the top surface, in the order of the stack). With nets listed and a stack that these do not describe, nothing is planned and `PHOENIX-EXPORT-031` says so.
* A stub shorter than `min_stub_nm` is left as it is; the stub that is left is `residual_nm` plus `depth_tolerance_nm`, and `PHOENIX-EXPORT-032` tells when it is longer than `max_stub_after_nm` (0 does not judge it).
* Copper of another net on a layer that the drill passes, closer than the radius of the drill plus `clearance_nm`, stops that hole (`PHOENIX-EXPORT-033`, an error).
* `files` writes one Excellon file for each side and depth, with the tools in rising diameter and the holes by Y and X, so the same plan gives the same bytes. The depth is a comment of the file: a controlled-depth hole is taken in the way that each maker says, and there is no standard file function for it, so the syntax is to be confirmed with the maker before a board is ordered.

`phoenix export --back-drill FILE` plans the back drills with the settings file `FILE` and writes their files into the folder of the export, with the Gerber and drill files and with their SHA-256 sums in `manifest.json` (the files are called `backdrill_top_<depth>um.drl` and `backdrill_bottom_<depth>um.drl`; what the plan found wrong is a note of the command). Without the option the switch is off: the command reads `config/backdrill.cfg` when it exists and writes back drill files only if that file says `on_export = yes`, which the file that comes with the program does not. The files are not read back against the board (a back drill is a second hole of a via that the model already has) and the `.eh3dproj` package of `--eh3dproj` is made from the board and the profile alone, so it does not hold them.

It is a prototype tried on boards made by hand only. The export profiles do not call it, blind and buried vias are not back drilled, the barrel of a via is not cut at the stop of the drill in the checks of the rules, and no file has been taken by a maker.

## Placement and bill of materials

Both are plain text with one line per part or group, in the natural order of the designators (`R2` before `R10`), lines ending in a line feed. A field with the delimiter, a quote, or a space at either end is quoted; a line break inside a field becomes a space.

* **Coordinates:** the origin of the component in millimetres, from the origin of the board or, with `placement.origin = outline_min`, from the lower left corner of the bounding box of the outline.
* **Rotation:** the rotation of the component in degrees, from 0 up to a full turn. For a component on the bottom side `placement.bottom_rotation` says what is written: `keep` (the default, the rotation as it is), `mirror` (360 minus the rotation) or `half_turn` (the rotation plus 180). Which one an assembler wants has to be confirmed with its own sample; the rule is a setting, not a belief of the code.
* **Rounding:** nanometres and micro-degrees are shown by integer arithmetic, rounded half away from zero to `placement.coordinate_decimals` and `placement.rotation_decimals`.
* **Columns:** `placement.columns` and `bom.columns` list, in order, a key and the text of its header. The keys of the placement are `ref`, `value`, `package`, `x`, `y`, `rotation` and `side`; those of the bill of materials are `designators`, `quantity`, `value` and `package`.

The files above are the simple ones of a profile. The pick and place files with the centre of each part, the extra rotations of a machine, the origin and the unit (`docs/PNP.md`), the solder paste stencil (`docs/STENCIL.md`), the bills of the assembly by face (`docs/BOM.md`) and a deterministic zip file with a manifest of SHA-256 sums that holds all of them with the Gerber and Excellon files (`docs/FABPACK.md`) are made on top of this export by `phoenix pnp`, `phoenix stencil` and `phoenix fabpack`.

## Profiles

A profile file is JSON: `{"format": "phoenix-export/1", "profiles": [...]}`. `config/export_profiles.json` holds `generic`, `jlc-like` (shaped after the files low-cost assemblers ask for and not compared with any manufacturer), `x2-full` (the generic profile with every Gerber X2 attribute) and `x1` (the generic profile without any attribute). The profiles of the manufacturers (names of the files, formats and order of the CAM jobs of several makers, and the names that the page of JLCPCB lists for three programs) are in `config/export_profiles_makers.json` and are found by name when the default file has none of that name (`phoenix export --profile jlcpcb-2l-cam`); see `docs/FAB_PROFILES.md`. A missing field takes the default of its profile section; an unknown field, a value out of its range or a file name that is not a plain name is an error (`PHOENIX-EXPORT-011`). Lengths are integer nanometres.

| Section | Field | Meaning (default) |
|---|---|---|
| `gerber` | `extension`, `decimal_digits` | Extension of the layer files (`gbr`) and digits after the point, 1 to 6 (6) |
| | `zone_thermal_non_round`, `zone_island_min_area_nm2` | `zone_thermal_non_round` (false) gives the relief to the rectangular and oblong pads too; `zone_island_min_area_nm2` (0, no island is left out; at most 1000000000000000) is the smallest island of a pour that is written, as the `min_island_area_nm2` of `config/zones.cfg` (a square millimetre is 1000000000000) |
| | `zone_cut_island_removal` | false (the default) writes the pours as before; true clears too the pieces that the clearing cuts off from the copper of the net inside one zone (`PHOENIX-EXPORT-027`; a pour too large to search is written as it is, `PHOENIX-EXPORT-028`) |
| | `zone_thermal_spokes`, `zone_thermal_gap_nm`, `zone_thermal_spoke_width_nm` | The thermal relief of the pads of the net of a pour: 0 (the default) leaves them solid, 4 clears four gaps, 2 clears a gap above and a gap below; the gap and the spoke are 1 to 5000000 nm (250000 each, the values of `thermal_gap_nm` and `thermal_spoke_width_nm` of `config/zones.cfg`) |
| | `zone_edge_clearance_nm` | How far the copper of a pour stays from the board edge and its openings in the files, 0 to 10000000 nm; 0 (the default) writes the pours as drawn |
| | `mask_expansion_nm`, `paste_shrink_nm` | Opening past the pad in the mask (50000) and inside the pad in the paste (0), per side, within 1 mm |
| | `outline_width_nm` | Width of the line of the profile (100000) |
| `gerber.names` | `copper_top`, `copper_inner`, `copper_bottom`, `mask_top`, `mask_bottom`, `silk_top`, `silk_bottom`, `paste_top`, `paste_bottom`, `outline` | The template of the file name of each role, with `{board}` (the name of the board as a plain file name) and, for `copper_inner`, `{inner}` (the inner layer from 1) and `{layer}` (its place in the copper stack, the first inner layer being 2). Empty (the default) keeps the numbered name `NN_<layer>.<extension>`; a layer without a role keeps it too. Two files with one name are an error |
| | `order` | The roles whose files come first, in that order (empty keeps the usual order) |
| `gerber.x2` | `level`, `object_attributes`, `strict` | `legacy`, `x1`, `file`, `aperture` or `full` (`legacy`); the object attributes `net`, `pin`, `component` of the level `full` (all three); refuse instead of escaping text a field cannot hold (false) |
| | `creation_date`, `project_id`, `project_revision`, `same_coordinates` | `.CreationDate` (not written unless given), the UUID of `.ProjectId` (derived from the name of the board), its revision (`1`) and the identifier of `.SameCoordinates` (`Original`) |
| | `fiducial_names`, `fiducial_scope`, `heatsink_pad_numbers` | Words of a footprint name that make its pads fiducials (`fiducial`), `local` or `global` (`local`) and the pad numbers that are heatsink pads (`EP`) |
| | `testpoint_prefixes`, `testpoint_names` | Words that start the reference of a part (`TP`; the next character is not a letter) or that a footprint name holds (`testpoint`) and make its pads test pads, `TestPad` at the levels `aperture` and `full`; an empty list switches that way off |
| `drill` | `style`, `decimals` | `decimal` or `fixed`, and the decimals of the decimal style (`decimal`, 6) |
| | `fixed_integer_digits`, `fixed_decimal_digits` | The fixed format (3 and 3) |
| | `plated_file`, `non_plated_file`, `oblong_as_slot` | File names (`{board}` is allowed) and slots for oblong pads (`drill_pth.drl`, `drill_npth.drl`, false) |
| | `mixed`, `mixed_file` | One drill file for the plated and the not plated holes, every tool saying which it is (`MixedPlating`), in the file `mixed_file` (false, `{board}.drl`); it needs `gerber.x2.level` of `aperture` or `full`, which is what tells the tools apart, and replaces the two files |
| `placement` | `file`, `delimiter` | `placement.csv` and `,` |
| | `coordinate_decimals`, `rotation_decimals` | 4 and 2, each 0 to 6 |
| | `bottom_rotation`, `origin` | `keep` and `absolute` |
| | `side_top`, `side_bottom`, `columns` | Texts for the sides (`top`, `bottom`) and the columns |
| `bom` | `file`, `delimiter`, `designator_separator`, `columns` | `bom.csv`, `,`, a space and the columns |

## The writer profile in every file

A writer gives the same bytes for the same board and the same profile, and the profile has a name. The name is written into the files as one comment, by one rule (`eh3d_phoenix_model::writer_profile`): the tag of the format of the profile file and the name of the profile, `phoenix-export/1:generic`.

* A Gerber file has the line `G04 EH3D writer profile: phoenix-export/1:generic*` as its first line, at every level of X2 (a comment is not an attribute, so even the plain X1 files carry it).
* An Excellon file has the line `; EH3D writer profile: phoenix-export/1:generic` after its `M48` line.
* The placement file and the bill of materials, which a loader of a machine reads line by line, do not carry it; the manifest of a package (`docs/FABPACK.md`) names the profile for them, and `FabSet::writer_profile` holds it.
* The comment says the profile and nothing else: no date, no name of a person, of a computer or of a file, and no version of the program. A name of a profile has 1 to 64 letters, digits, `.`, `_` and `-`, with no two `-` in a row; a profile with another name is refused (`PHOENIX-EXPORT-011`) before any file is made.
* The stencil (`profile` in `config/stencil.cfg`, `phoenix-stencil/1`), the IPC-2581 file (`profile` in `config/ipc2581.cfg`, `phoenix-ipc2581/1`) and the JSON file of pick and place (`writer_profile`, `phoenix-pnp/1` with the section of the settings that is in force or `default`) carry it in the same way.

The tests make every file twice and compare the bytes, check that taking the line out gives the files of another profile name byte for byte, and that the files with the line are read back by the check and by the parser.

## Check by reading back

`verify` reads every file back with the parsers of EH3D-CORE-LIBS and compares it with the model, so that a loss shows in a test and not at the manufacturer:

* every layer: the number and the place of the flashes against the pads (and, on copper, the vias), on copper also the regions against the zones and the lines and arcs outside the regions against the track segments;
* the profile: the number of lines and the bounding box against the outline of the board, within half of the last digit the file keeps;
* the drill files: the holes and slots against the vias and the drilled pads (their number, and the place and diameter of each, a slot by its middle), the declared units and the order of the tools by diameter; a hole kind that has no file is a difference;
* the placement file: one line per component with the designators of the board; the bill of materials: quantities that add up to the number of components.

A file that cannot be read is `PHOENIX-EXPORT-018`; a difference is `PHOENIX-EXPORT-014`. Silkscreen and documentation layers are only read back, because their strokes depend on the font. `phoenix export` runs the check before it writes anything and exits with 1 when the files differ.

## Package and folder

`build` makes the files in memory (`FabSet`). `FabSet::write_folder` writes them flat to a folder with `manifest.json`; a file that is already in the folder (a link included) is never replaced, and the call fails before it writes anything. `export_package_with` puts them in an `.eh3dproj` 1.0.0 package under `layers/` (layers and drill files are named in the metadata; the CSV files are entries without a layer) with the identity and the time stamp given by the caller; `export_package_reproducible` takes the identity from the first 128 bits of the SHA-256 of the manifest and the start of the Unix epoch as the time stamp, so the same board and profile give the same bytes anywhere. Nothing reads the clock or makes a random number.

## Command

```
phoenix export [--profile NAME] [--profiles FILE] [--gbrjob] [--lang CODE] [--eh3dproj FILE] --out <folder> <board>
```

`<board>` is an EAGLE board (`.brd`) or the JSON board of a project (`.json`). `--profiles` defaults to `config/export_profiles.json` when that file exists; without a file only `generic` (the defaults) is known. `--lang` writes the messages in en, es, de, fr, it, ja, zh or pt. Exit codes: 0 done, 1 the check found a difference (nothing is written) or the board, the profile file or the output folder could not be used, 2 wrong use (a profile name that no one has included).

## Gerber job file

With `--gbrjob` the folder also gets `<board>-job.gbrjob`: the generating program, the name of the board, the width and height of the box of the outline, the number of copper layers and, for every Gerber file, its `FileFunction` and `FilePolarity` as the file itself says them. It is listed in `manifest.json` with its SHA-256. It is off unless asked for, carries no date and no material stack-up (the board does not hold the thicknesses), does not list the drill files and is not put in the `.eh3dproj` package. It has not been opened in the viewer of another program.

## Acceptance with a viewer of another program

The check by reading back uses the parsers of the suite, so a mistake that writer and parser share is not seen. Before an export is taken as good for a new version, open it in a viewer that the suite did not write and note the result (date, viewer and its version, board):

1. Every Gerber and drill file loads without an error or a warning.
2. The layers lie on each other and the holes are at the centre of their pads.
3. The units and the size of the board are the ones of the design.
4. Bottom layers are seen from the top (not mirrored), and texts read on their own face.
5. Zones, thermals, clearances and mask openings look as in the editor.
6. With `--gbrjob`: the viewer reads the job file and gives each layer its function.

This has not been done yet for any version.

## Codes

`PHOENIX-EXPORT-001` to `PHOENIX-EXPORT-026`, with their titles in the eight languages (`messages.rs`) and in `ERROR_CODES.md`. A message is built from the title and a detail; the detail is in English.

## Rounding and units

The model holds integer nanometres and micro-degrees. A length becomes millimetres in floating point only at the moment of writing, and the writers of EH3D-CORE-LIBS round it half to even to the decimals of the format; with six decimals a nanometre is kept exactly. The length of a slot, the sizes of a mask or paste opening and every CSV value are computed with integers, as described above.
