# EH3D-PHOENIX-PCB: import of Gerber and Excellon files

The crate `eh3d-phoenix-gerber` and the command `phoenix gerber-import` read manufacturing files for review: Gerber RS-274X layers and Excellon drill files. What they read is kept as read-only geometry, apart from the board model: it is never merged into a board and never written back. The same crate compares the files that the export of this suite writes for a board with that board (the round trip).

**State: prototype.** It has been tried on files written by the tests and on the files that the export of this suite writes, never on files from a CAD program or from a manufacturer, and the geometry has never been compared with a reference viewer. Nothing is shown in the window of the viewer yet.

## What is read

* **Gerber.** The format (`FS`, absolute coordinates, either zero omission, 1 to 8 digits) and the units (`MO`, and the old `G70` and `G71`); standard apertures `C`, `R`, `O` and `P` with their holes; macro apertures (`AM`) with variables and expressions (`+ - x / ( )`, `$n`, `$n=`) and the primitives circle (1), vector line (20), centre line (21), lower-left line (22), outline (4) and polygon (5); the polarity (`LPD`, `LPC`) kept on each object; lines, flashes and arcs (`G01`, `G02`, `G03`, with `G75` multi quadrant and `G74` single quadrant); regions (`G36`, `G37`) with several contours and arcs in them; the file attributes (`TF`, so `.FileFunction`); coordinates with a decimal point. Everything is converted to integer nanometres with `i128` arithmetic, so a coordinate that fits the declared format is exact.
* **Excellon.** The units (`METRIC`, `INCH`, `M71`, `M72`), the zeros that are left out (`LZ`, `TZ`) and the digits (a `FILE_FORMAT=i:d` comment or a pattern such as `000.000`), tools with their diameter (`T01C0.8`), holes, slots (`G85`) and routed paths (`G00`, `M15`, `G01`, `M16`) as slots, and the `TF.FileFunction` attribute that a comment may carry. A drill file of blind or buried vias (`Plated,<from>,<to>,Blind` or `Plated,<from>,<to>,Buried`) is a plated drill file whose layers are told by `drill_span` (`ImportedFile::drill_span`); the round trip compares its holes with the vias of that pair of layers. A file that does not say its units, its zeros or its digits is read with the defaults of `config/gerber_import.cfg` and a finding.
* **Outline files.** A profile layer is an ordinary Gerber file; it is told from the others by its attribute or its name, and the round trip compares its lines (the outline and the cutouts inside it) and its bounding box with the outline of the board.
* **Clear polarity.** The round trip counts the dark objects only: an object of clear polarity (the cutout of a pour or the keep-away around the copper of another net) takes copper away and has no counterpart in the board, and it carries no object attributes.

## What each file is

The layer comes from the `.FileFunction` attribute when the file has one (`Copper,L1,Top`, `Soldermask,Bot`, `Paste`, `Legend`, `Profile`, `Plated`, `NonPlated`), and otherwise from the name: the extensions of Protel (`.gtl`, `.gbl`, `.gts`, `.gbs`, `.gto`, `.gbo`, `.gtp`, `.gbp`, `.gko`, `.gm1`, `.g1` to `.g30`), of EAGLE (`.cmp`, `.sol`, `.stc`, `.sts`, `.plc`, `.pls`, `.crc`, `.crs`, `.ly2` to `.ly30`, `.drd`) and the names KiCad writes (`-F_Cu`, `-B_Cu`, `-In2_Cu`, `-F_Mask`, `-B_Paste`, `-F_Silkscreen`, `-Edge_Cuts`, `-PTH`, `-NPTH`). A file whose layer cannot be told is read all the same, with `PHOENIX-GBR-014`; a name that says a drill file over Gerber content, or the reverse, is a warning.

## What is not read

Step and repeat (`SR`), aperture blocks (`AB`) and aperture transforms (`LM`, `LR`, `LS`), negative image polarity and the obsolete image commands, the thermal and moire primitives of a macro, incremental coordinates, and arcs and repeats in a drill file are skipped with `PHOENIX-GBR-010` and the layer is marked incomplete. A line drawn with an aperture that is not round takes the smaller side of the aperture as its width. Arcs inside a region are replaced by straight pieces that stay within `arc_chord_nm` of the curve. The geometry is not drawn, filled or merged: a flash is a point and an aperture, a line is two points and a width.

## Limits and errors

`config/gerber_import.cfg` holds the limits: the size of a file and the number of files, the commands, the apertures and tools, the drawn objects, the points of the regions, the primitives and the length of a macro, and the largest coordinate. A file over a limit is `PHOENIX-GBR-002` or `PHOENIX-GBR-003` and is not read further. A file that cannot be read gives an error with a stable code and its line; in a set of files the others are still read. The codes `PHOENIX-GBR-001` to `020` are in `docs/ERROR_CODES.md` with their titles in the eight languages. Text that is not valid UTF-8 is read with its bad bytes replaced.

## The matrix of an ODB++ job

The function `parse_matrix` of the module `odb` reads the text of the file `matrix/matrix` of an ODB++ job, the list of its steps and of its layers, and gives each layer its row, its name, its context (`BOARD` or `MISC`), its kind (signal, power or ground, mixed, solder mask, solder paste, silkscreen, drill, route, document, component, dielectric or mask, the last being the cover of a flex part or a stiffener), its polarity and what it adds to the stack of a rigid-flex job (`ADD_TYPE`: cover film, flex adhesive, stiffener, or another word kept as written), in the order of the rows; `is_rigid_flex` says whether a layer is one of the three first. A UTF-8 byte order mark at the start of the file is taken off, and text in UTF-16 or in another coding is refused. `copper_layers` lists the copper layers of the board from the top to the bottom, and `roles` gives each layer the role that the files of the suite use: the first copper layer is the top, the last the bottom and the others are inner layers counted from 1; a mask, a paste or a legend above the first copper layer is of the top and below it of the bottom; a drill is a drill, whether it is plated or not being something the matrix does not say; and a route, a drawing, the components, a dielectric and every layer outside the board have no role.

The reader is strict. A compressed file or an archive (gzip, zip, tar, bzip2 or xz), a file that is not text or that holds a control character, a block other than `STEP` and `LAYER`, a block inside a block, a line outside a block, a block that is not closed, a layer with no row, no name or no type, a row that is not a positive whole number or that is given twice, a name that is given twice in any case, a context, a type or a polarity that is not in the lists, and a job with no layer are all refused with `PHOENIX-GBR-020` and the line of the file; a file over the limits of `OdbLimits` (1 MiB, 100 000 lines, 1024 characters in a line, 256 layers and 64 steps by default) is `PHOENIX-GBR-002` or `PHOENIX-GBR-003`. The keys that are not named (the colour, the old name, the span of a drill, the type of a dielectric) are skipped.

It does not read the components, the nets, the stack-up of the job or any other file of the folder from the matrix alone, it does not unpack archives and it does not merge anything into a board. It has been tried on matrices written by its tests only, not on the files of any ODB++ tool.

## The features, the profile and the tools of an ODB++ job

`parse_features` of the module `odb_features` reads the file `features` of a layer and the file `profile` of a step, which are written the same way: a header (`UNITS=INCH` or `UNITS=MM`, or the old `U INCH`, `ID=`, the count `F`, the table of symbols `$<n> <name>`, the names and texts of attributes) and one record on each line, a line `L`, a pad `P`, an arc `A`, a text `T` or a surface `S ... SE` with its contours (`OB`, `OS`, `OC`, `OE`). The coordinates come out as integer nanometres. The sizes of the symbols are in mils when the units are inch and in microns when they are millimetres, and the standard symbols (`r<d>`, `s<d>`, `rect<w>x<h>`, `oval<w>x<h>`, `di<w>x<h>`, `donut_r<od>x<id>`) are told from their names; any other symbol is kept by its name. The orientation of a pad is turned into a turn in thousandths of a degree and a mirror flag. A file that declares no units takes the ones the caller gives (those of the job or of the step), and the file wins when both are there. The attributes after a `;` are skipped. `holes` gives the round holes of a drill layer (the positive pads with a round symbol), `slots` the slots (the positive lines with a round symbol), `counts` the number of records of each kind and `outline` the contours of the first surface, which for a profile are the outline of the step and its cutouts.

`parse_tools` of the module `odb_tools` reads the file `tools` of a drill layer: for each block `TOOLS` the number, the type (via, plated or not plated), the finished and drill sizes and the tolerances, in nanometres.

Both readers are as strict as the one of the matrix: an unknown record (a barcode too), a record with too few fields, a number that is not one, a polarity, a flag or an orientation that is not in its list, a symbol that the header does not define, a record inside a surface that is not part of it, a contour or a surface that is not closed, a surface with no contour, a tool with no number or given twice, sizes with no units, and text in UTF-16 or another coding, a compressed file or a file with a control character are refused with `PHOENIX-GBR-020` and the line. The limits (`OdbFeatureLimits`: 128 MiB, 4 million lines, 2 million records, 65 536 symbols and 4 million points; `OdbToolLimits`: 1 MiB, 100 000 lines and 4096 tools) give `PHOENIX-GBR-002` or `PHOENIX-GBR-003`. They have been tried on files written by their tests only.

## The components, the netlist and the EDA data of an ODB++ job

`parse_components` of the module `odb_components` reads the file `components` of a layer of the kind `COMPONENT`: for each `CMP` the number of its package, its place, its turn (in thousandths of a degree), whether it is mirrored (on the bottom side), its reference and its part, then its properties `PRP` and its toeprints `TOP` (pin, place, turn, mirror, net, subnet and name). The other records that tools write after a component (part numbers and vendors of the bill of materials) are skipped and counted by name. `parse_netlist` of `odb_netlist` reads `netlists/cadnet/netlist`: the table of nets and the netlist points (net, radius, place and side, top, bottom or both). `parse_eda` of `odb_eda` reads `eda/data`: the program in `HDR`, the layer names in `LYR`, the nets (with how many subnets and features each has, which are counted and not kept) and the packages with their box, their pitch and their pins (name, kind through, blind or surface, place and hole), the shapes of the outline of a package being counted. `parse_keys` of `odb_keys` reads the files of `KEY=VALUE` lines of a job (`misc/info`, the `stephdr` of a step and the `attrlist` of a layer); a block such as a step repeat is skipped with what is in it.

They are strict like the other readers: a record with too few fields, a number that is not one, a flag that is not in its list, a `PRP` or `TOP` before the first `CMP`, a `SNT` before the first `NET`, a `PIN` before the first `PKG`, a net given twice, units that are not declared and not given by the caller, and text in UTF-16 or another coding, a compressed file or a control character are `PHOENIX-GBR-020` with the line; the limits of `OdbTextLimits` (128 MiB, 4 million lines, 4096 characters in a line and 2 million items) give `PHOENIX-GBR-002` or `PHOENIX-GBR-003`. They have been tried on files written by their tests only.

## Rigid-flex zones and the whole job

A rigid-flex job says so in its matrix (the layer type `MASK` and the key `ADD_TYPE` with `COVERLAY`, `PG_FLEX` or `STIFFENER`, read as `add_type`, and `is_rigid_flex`) and in the file `steps/<step>/zones`, which `parse_zones` of the module `odb_zones` reads: for each `ZONE` its name (`rigid` and `flex` in any case, any other name kept as written), the rows of the matrix of its layers in `LYR` (`layers` finds them in the matrix, so the stack of the flexible part, with its cover films, adhesive and stiffeners, is known) and its outline as contours in nanometres. A zone with no `LYR` or no outline, a row that is not a positive whole number and an outline that the reader of the features refuses (with the line of the zones file) are `PHOENIX-GBR-020`.

`read_odb_job` of the module `odb_job` reads a whole job from its archive: the matrix, `misc/info`, and for one step (the one asked for, or the first of the matrix that has a folder) its header, its profile, for each layer of the matrix its features, its attributes, its tools when it is a drill layer and its components when it is a component layer, then the EDA data, the netlist and the zones. Only the matrix must be read; any other file that is refused is kept in `findings` with its path and its error and the rest is still read, so a job with one bad file is not lost. A file `features.Z` (compressed with `compress`) is a finding: it is not unpacked. The units of a file that declares none are those of the step header, then those of the job. The number of records of all the files together is limited (`max_total_records`, 8 million).

## The command `phoenix odb-import`

```
phoenix odb-import [--step NAME] [--json] [--lang CODE] [--out FILE] <job.tgz | job.tar | job.zip>
```

The command reads an ODB++ job from its archive with `read_odb_job` and reports what it holds: the job (name, version, program, units, steps and whether it is rigid-flex), each layer of the matrix with its row, kind, `ADD_TYPE`, whether it lies on the board and what the step holds for it (the number of lines, pads, arcs, texts and surfaces, the holes and slots of a drill layer, its tools, the components of a component layer), the profile with the size of its outline, the nets and packages of the EDA data, the netlist, the zones of a rigid-flex step with the layers of each, and the files that were refused with their path, their code and their message in the language of `--lang`. `--step` chooses the step (the first step of the matrix by default), `--json` prints the summary as JSON (the schema is `phoenix-odb-import/1`) and `--out` writes it to a file that does not exist yet; an existing file and the archive itself are never written. The labels of the text report are in English; the messages of the codes follow `--lang`.

Exit codes: 0 when the whole job was read, 1 when it was read but some files could not be, 2 when the arguments, the archive (an empty, cut or damaged archive, one that is not a tar, a gzip or a zip, one over the limits, or one whose matrix is refused, which includes a matrix in UTF-16 or Latin-1) or the output are unusable. Nothing is merged into a board.

## The round trip

`round_trip(board, profile, settings)` writes the files of a board with the export, reads each layer and drill file back with this import and compares:

* the layer told by the attribute of each file with the kind of the layer;
* on copper, the positions of the flashes (pads and vias), the number of regions (zones with three points or more), lines and arcs of the tracks; on solder mask and paste, the positions of the flashes of the pads;
* on the outline, the number of lines and the bounding box;
* in the drill files, the units, the number of holes, and the diameters and positions of the holes (as long as no slot is in the file); and that a file exists for every kind of hole the board has.

When the profile of the export asks for Gerber X2 attributes (`docs/GERBER_X2.md`) the round trip also compares them: the file attributes, the function of each aperture and drill tool, and the pin, component and net of the objects of copper, solder mask and paste against the board. The import keeps the attributes of apertures and tools and the set of object attributes of every drawn object.

Positions are compared within `compare_tolerance_nm`, so a coarser coordinate format is not a difference. Silkscreen and documentation layers are only read, because their strokes depend on the font. A difference is `PHOENIX-GBR-016`; a file of the export that cannot be read back is a difference too. `compare_files` does the same for files that were made from a board and changed afterwards.

## The command

```
phoenix gerber-import [--config FILE] [--json] [--lang CODE] [--out FILE] <file or folder> ...
phoenix gerber-import [--config FILE] [--json] [--lang CODE] [--profile NAME] [--profiles FILE]
                      --roundtrip <board>
```

A folder is read file by file, not below. The files are only read: the summary goes to the screen, and `--out` writes the JSON summary to a new file (an existing file, and any input, is refused). With `--roundtrip` the board is exported in memory and nothing is written. Exit code 0 is done, 1 a file could not be read or the round trip found a difference, 2 the arguments, the settings or the output are unusable.

The matrix of an ODB++ job is read by `parse_matrix`, and the archive of a job (`.tgz`, `.tar.gz`, a tar or a `.zip`) by `read_odb_archive`, which lists the entries and the steps and reads `matrix/matrix` in memory with limits on the size, the entries, the unpacked size, the growth of the unpacking, the depth and the names; it refuses by name an empty, absolute, drive-letter, backslash, `.` or `..` path, a path twice, a link or device entry, an extension header and a damaged checksum or CRC. A ZIP archive follows the same rules and limits (an entry name that is unsafe, a path twice in any case, a bomb and a cut archive are refused). `read_odb_package` keeps the archive in memory so that each file can be asked for by its path, and the readers of the files are put together in `read_odb_job` (next section).

The structure of Gerber X2 and Excellon files can be checked with `phoenix gerber-check <file or folder> ...`, which reports the codes `PHOENIX-GX2-001` to `-010` (`docs/GERBER_X2.md`).

## What is not here

The imported layers are shown by the window of the viewer (`docs/VIEWER.md`). See `docs/NOT_YET.md`: showing them over the board in one drawing, the step and repeat and aperture blocks, a comparison with a reference viewer and with files of real CAD programs, and the comparison of copper pours and silkscreen text.

## Moving the reader to the shared one

The plan of the suite is to keep one Gerber reader, the one of EH3D-CORE-LIBS, with a set of snapshots as the safety net. The first step is done here and nothing is replaced yet: the module `core_adapter` reads a file with the shared reader (`adapt_gerber`) and gives the model of this crate, and `compare_layers` compares that reading with the one of `parse_gerber` on the same text (units, apertures, the number of every kind of object and the objects in order, each point within a tolerance in nanometres). The tests of the module run both readers over boards with flashes, lines, a region, an arc, clear polarity and inches and they agree.

What the adapter gives: the units, the apertures that are not macros, the attributes of the file, the flashes, the lines with a round pen, the arcs and the regions (their arcs as straight pieces). What it names in `not_converted` and marks with `complete = false`: the primitives of a macro aperture, a flash that is turned or scaled, a pen that is not round, the apertures of blocks, the attributes of apertures and objects and a negative image. The remarks of the shared reader come in `notes` with their own codes.

What is still to do before the old reader can go, following the plan of the shared repository: take its corpus of boards and snapshots into this repository (`-text` in `.gitattributes`), write the adapter that gives the snapshot lines and compare each board and each line, convert the macros, the object attributes and the blocks, put the new reader behind a switch and run both over the corpus for a stated number of releases, and only then remove the old reader and keep the comparison as a permanent test.
