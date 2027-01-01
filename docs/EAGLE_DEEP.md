# EAGLE in depth

Crate `eh3d-phoenix-eagle-deep`, commands `phoenix eagle-check` and `phoenix eagle-convert`, options `--rules-dru` of `phoenix check` and `--variant` of `phoenix bom` and `phoenix pnp`, settings `config/eagle_layers.cfg`, codes `PHOENIX-EAGLEX-001` to `024` (`ERROR_CODES.md`, with the titles in the eight languages).

**State: prototype.** Every format here is written from its documentation as the author knows it. It has been tried on small files written for the tests (`tests/corpus/eagle` and the folder `tests/data` of the crate) and on nothing else: no file saved by EAGLE, no real board, rule file or CAM job of a user, and no result of EAGLE has been compared with it. Where the author was not sure of a form (the CAM job), the reader accepts three and says so.

## The principle: the tree keeps everything

An EAGLE file is read into the XML tree of `eh3d-phoenix-eagle` and written back from the same tree, so what is read and written is the same file whatever this crate does or does not understand. The records of this crate (variants, attributes, layers, entities) are views on the tree; they keep every attribute of the elements they cover, and what they do not cover stays in the tree as it is. `phoenix eagle-check` proves it for a file: it writes the tree, reads the text again and compares, and compares the text of the nodes that nothing covers.

The design model of a board or a schematic (`eh3d-phoenix-board`, `eh3d-phoenix-schematic`) is smaller than the format. Reading a file into it and writing the model back is the way that loses things, and the report names them (below).

## Design rules (`.dru`)

`DruFile` is a list of lines: blank lines, comments, `description[xx] = text` and `key = value` parameters, in the order of the file. `to_text` writes them and reading that text gives the same lines. A file larger than 1 MiB, with more than 20000 lines, with a NUL byte or with a line that is not `key = value` is refused (`PHOENIX-EAGLEX-001`).

Lengths are `mil`, `mm`, `inch` or `micron` (a bare number is millimetres), read exactly in nanometres; `nm_text` writes them back in millimetres with up to six decimals.

| EAGLE parameter | Rule of this tool |
|---|---|
| `msWidth` | minimum track width |
| `msDrill` | minimum drill |
| `mdCopperDimension` | distance from copper to the board edge |
| `mdDrill` | distance between drills |
| the nine `mdWireWire`, `mdWirePad`, `mdWireVia`, `mdPadPad`, `mdPadVia`, `mdViaVia`, `mdSmdPad`, `mdSmdVia`, `mdSmdSmd` | one copper clearance: the largest (`PHOENIX-EAGLEX-004` when they differ) |
| the five `rlMinPadTop`, `rlMinPadInner`, `rlMinPadBottom`, `rlMinViaOuter`, `rlMinViaInner` | one annular ring: the largest |

Every other parameter that EAGLE has (the layer set-up, the thicknesses, the ratios `rv...`, the maximum rings, the shapes of the pads `ps...`, the mask and cream frames, the thermals, the differential pair settings and the `check...` switches) is named in one finding (`PHOENIX-EAGLEX-003`), a key that is not an EAGLE parameter in another (`002`) and a value that is not a length in a third (`005`). Nothing is dropped without a finding.

The other way, `rules_to_dru`, writes the rules that are not zero (zero is off). With `--base FILE.dru` the lines of that file are kept and only the parameters the rules give are set, because an EAGLE file has many parameters these rules do not have. The rules that EAGLE has no parameter for (the size of vias, the bridge of the mask, the tolerance of connections, the two checks of the silkscreen and the net classes, which EAGLE keeps in the board file) are named (`PHOENIX-EAGLEX-006`). The `<designrules>` of a board are the same lines in XML (`DruFile::from_designrules`, `to_designrules`).

`phoenix check --rules-dru FILE <board.brd>` runs the rules of a `.dru` instead of the JSON rule file (`--rules`) or the `<designrules>` of the board; the findings of the conversion are printed as notes. Giving both `--rules` and `--rules-dru` is refused, and so is `--rules-dru` for `connectivity`.

## CAM jobs (`.cam`)

A job is read from any of three forms: the text of the old versions (`[CAM Processor Job]` and one `[Section]` for each output file with `Device=`, `Output=`, `Layers=` and the options), an XML form (`<section>` or `<output>` elements with attributes, `<layer number=>` and `<param name= value=>`) and a JSON form (`{"sections": [...]}`). A file larger than 1 MiB, with more than 1000 sections, a section without a device or a layer outside 1 to 255 is refused (`PHOENIX-EAGLEX-007`).

`phoenix eagle-convert cam-to-profile` turns it into a profile file for the export (`config/export_profiles.json`, format `phoenix-export/1`):

* the extension of the Gerber files when all of them have the same, and the decimals of a `Format` such as `2.5`;
* the style of the drill files from a device such as `EXCELLON_24` (fixed, with the digits of the device; at least 3 before the point, since the files are written in millimetres, and a finding says when that changes it).

A profile cannot say more, so the rest is named: the options of each section that are not respected (`PHOENIX-EAGLEX-008`: the names of files, the unit, the wheel, the flags; as a warning the mirror, rotation, scale, offset and tolerance when they are not neutral), the layers that the export does not write as a layer of its own (`009`) and the devices that are not Gerber or Excellon or Gerber without RS-274X (`010`, the section is not converted).

`phoenix eagle-convert cam-run --board FILE --out FOLDER [--name NAME] [--layers FILE] <job.cam>` runs the job on a board and writes the file of each section into a folder that must not exist (a file is never replaced):

* a section with a Gerber device is one file with the union of its layers (`eh3d_phoenix_export::camjob`), where the export of a profile writes one file for each layer: the copper layers 1 to 16 by their place in the stack-up (1 the top, 16 the bottom, the others from the top down), the outline (20), the legend, the solder mask and the paste of each side by the side of the layer of the board; the pads (17) and the vias (18) are part of the copper and add nothing; the other layers (the names and values of the parts, the origins, the keep-outs...) are named with `PHOENIX-EAGLEX-009` and left out;
* the file has the digits and attributes of the profile that the job gives (`cam-to-profile`) and the writer profile like every file of the export, but no `.FileFunction` or `.FilePolarity`, because they name one layer; the note `PHOENIX-EXPORT-030` says it is a union. A layer that clears copper (a pour with a keep-away) is drawn first; two layers that clear cannot share a file (`PHOENIX-EXPORT-029`) and nothing is written;
* a section with an Excellon device is the plated holes (layer 44), the holes that are not plated (45) or both in one file; the blind and buried vias of the board get a file for each pair of layers after the first file with plated holes, named after it (`docs/EXPORT.md`); a section with another device is named with `010` and not written; `%N` in the name of the file is the name of the board file without its extension, any other `%` makes the section fail (exit code 1);
* what the job asks and the run does not do (the mirror, the scale, the offset, the wheel...) is named as in `cam-to-profile` (`008`). The run is made from the description of the format and has not been compared with the files of EAGLE for the same job.

## Project files (`.epf`) and design blocks (`.dbl`)

A project file is text in the form of an INI file: `[Eagle]` (the version and the platform), `[Globals]` (the options of the project and one `UsedLibraryUrn` for each library it used), one `[Win_n]` for each window (`Type`, `Number` and, for an editor, the `File` it has open) and `[Desktop]` (the windows that are open). `phoenix eagle-convert project FILE.epf` reads it and says the version, the libraries used, the windows and the files they have open; a window that the desktop names and no section describes is a warning (`PHOENIX-EAGLEX-025`). The look of the windows (the views, the lists of widths and drills, the grid) is counted and not interpreted. A file with no `[Eagle]` section, a section that is not closed, a line that is not `key=value`, a bad quote, an entry before the first section or a file over 8 MiB or 200000 lines is refused with `PHOENIX-EAGLEX-025`.

A design block is an XML file whose root `eagle` holds a `designblock` with a description, attributes and `drawings`; each `drawing` has the settings, grid and layers of an ordinary file and a `schematic`, a `board` or both. `phoenix eagle-convert design-block FILE.dbl` reports the description, the attributes and, for each drawing, the layers, the parts and sheets of the schematic and the elements and signals of the board; with `--out BASE` each schematic is written as `BASE.sch` and each board as `BASE.brd` (`BASE_2.sch` for the second drawing and so on), as ordinary files that the other commands read. All of them are made before any is written and a file that exists is never replaced (`PHOENIX-EAGLEX-023`). A file that is not a block, or has none of its parts, is refused with `PHOENIX-EAGLEX-026`. Both formats are written from the structure of files of EAGLE 9 and have not been compared with the files of other versions.

## Replace and relink (`phoenix eagle-convert relink`)

A board of EAGLE carries a copy of the footprints it uses (`<libraries>` inside `<board>`) and a schematic a copy of the symbols, so replacing an item in a library does not change the files that were made with it. `phoenix eagle-convert relink --library MASTER.lbr [--library-name NAME] [--rules FILE] [--out FILE] FILE` replaces, in the copy of the file, each footprint (symbol, for a schematic) by the item of the same name in the master library, under the name it had; the placed parts stay where they are with their value and their nets, because only the item changes. An item is replaced only if it holds together afterwards: every pad that a net of the board uses must exist, by name, in the new footprint, and every pin of the old symbol in the new one; an item that would lose one is left as it was and named (`PHOENIX-EAGLEX-027`, a warning). For a board the rules (`--rules FILE`, else the design rules of the board) are run before and after on the board model; if the check after finds more errors of any code than the one before, nothing is written and the exit code is 1 (`PHOENIX-EAGLEX-028`). Without `--out` nothing is written; a file that exists is never replaced. A master from a library with other layers is not mapped: the layer numbers of the master are copied as they are. Applying device sets (a device set replaced by its master) is not done. The tests write every file by hand.

## Part attributes and assembly variants

`read_variants` reads the `<variantdefs>`, the `<attribute>` elements of the file and of each part (`<part>` of a schematic, `<element>` of a board) and the `<variant>` elements of each part, keeping every attribute as it is. A part is fitted in a variant unless its `<variant>` of that name says `populate="no"`, and a `value` of that `<variant>` replaces the value of the part. `view("NAME")` gives that for every part (an empty name is the base design); a variant the file does not define is refused with the names it does define (`PHOENIX-EAGLEX-011`). `check` names the inconsistent data (`012`): a variant defined twice, a name used by two parts, a `<variant>` of a name that is not defined or given twice in one part. When two parts have the same name the first one counts.

`write_variants` writes a changed set back into the tree. Elements that already say the same are not touched, so writing what was read changes nothing; a part of the set that the file does not have is skipped and named.

* `phoenix bom --variant NAME` takes the variants from the board when it is an EAGLE `.brd` or `.sch`, otherwise from `--variant-file FILE`; the parts that the variant does not fit are left out of the bill and the values it changes replace the values of the board.
* `phoenix pnp --variant NAME` (and `--variant-file`) leaves the parts that the variant does not fit out of the placement files like `--dnp`, and lists them.
* `phoenix eagle-convert variants [--variant NAME] <file>` lists the variants and, for one, the parts that are not fitted and the values it changes.

## Layers

`standard_table` is the table of the 63 standard layers (1 to 54 and 91 to 99) with their EAGLE names and a role (`copper`, `outline`, `silk_top`, `mask_bottom`, `drill`, `milling`...). The user layers 100 to 255 have a role only when `config/eagle_layers.cfg` gives them one, by number (`layer.100 = silk_top`) or by the name they have in the file (`name.Milling2 = milling`); the roles are the words listed in that file. Numbers 55 to 90 are not standard layers.

`read_layers` reads the `<layers>` of a file and names a number that is not from 1 to 255 or is used twice (`PHOENIX-EAGLEX-015`), a standard layer with another name (`016`) and a user layer without a role (`014`, kept in the file and not exported). The map is also what decides, for `cam-to-profile`, whether a layer of a job is exported. The command `phoenix eagle-convert layers [file]` prints the table or the layers of a file with their roles.

## The other entities

`read_entities` lists, from the tree, the dimensions, the holes, the vias with their extent and shape, the polygons with `isolate`, `pour`, `thermals`, `orphans` and `rank`, the elements that are smashed or locked, the signals with their class, the net classes with their clearances, the `<designrules>` of a board, the passes of the autorouter with their parameters, and the modules with their ports and instances (`<module>`, `<moduleinst>`). The contents of `<libraries>` are not looked at. They are a view: the elements stay in the tree.

## The loss report: `phoenix eagle-check`

```
phoenix eagle-check [--layers FILE] [--json] [--lang CODE] <file.brd|file.sch|file.lbr>
```

It reads a file and reports:

* whether rewriting the tree changes the file (it must not; if it does, `PHOENIX-EAGLEX-020` is an error and the exit code is 1) and how many of the nodes that nothing covers have the same text after it;
* the layers and the variants, and the findings of both;
* for the way through the design model, one finding for each kind of element that is simplified (`018`, for example the shape of a pad, the roundness of an SMD pad, a smashed or locked element, a net class, the pour, thermals, orphans and rank of a polygon, the contents of a module), one for each kind that is left out and that the records of this crate cover (`019`, for example attributes, variants, dimensions, design rules, the autorouter, net classes and modules), and one for each kind that nothing interprets (`017`, kept byte for byte in the tree and left out by the model).

The list of what the model reads is written from the readers of `eh3d-phoenix-eagle-board` as they stand and is approximate for libraries, which have no reader into a model. `phoenix eagle-convert` has the subcommands `dru-to-rules`, `rules-to-dru`, `cam-to-profile`, `project`, `design-block`, `relink`, `layers` and `variants`; the result is printed (the findings go to the error output) or, with `--out`, written to a new file (an existing file is never replaced, `PHOENIX-EAGLEX-023`). Exit codes: 0 done, 1 an error finding or an input or an output that could not be used, 2 wrong use.

## A board into the design model: `phoenix eagle-import`

`phoenix eagle-import [--sch FILE] [--to-board FILE] [--json] [--lang CODE] <board.brd>` reads an EAGLE board (XML, or the binary form of versions 3 to 5) and, with `--to-board`, writes the board of the design model as canonical JSON to a new file. A board file carries its own packages, so no library is needed. With `--sch` the schematic gives a value to the parts that have none on the board; parts whose values differ are counted and the board is kept. The files are only read, an existing file is never replaced, and the limits of `config/eagle_board.cfg` apply. Exit codes: 0 done; 3 the board was made but something is not in it as the files say it (warnings only: codes `PHOENIX-EAGLE-020` to `022`, or values that differ); 1 the input (`023`) or the output (`025`) could not be used; 2 wrong use (`PHOENIX-EAGLE-024`).

## Tests and corpus

The unit tests of each module, `crates/eh3d-phoenix-eagle-deep/tests/deep.rs` and `crates/eh3d-phoenix-cli/tests/eagle_deep.rs` use the files in `crates/eh3d-phoenix-eagle-deep/tests/data` (a rule file of two layers, a CAM job of nine sections and the same small job in its three forms) and six files added to `tests/corpus/eagle` with their expectations (a board with variants and attributes, a schematic with variants and a module, a board with user layers, a renamed layer, a repeated number and a number out of range, a board with polygons of several pours, holes and a dimension, a board with net classes, design rules and an autorouter, and a board with odd attributes: entities, line breaks, non-ASCII names, a name used twice and a variant that is not defined). A test rewrites every file of the EAGLE corpus through the tree and requires the same tree, or a refusal with a code.

## What is not done

See `NOT_YET.md`: the check against files saved by EAGLE (and with it the form of the CAM job that EAGLE saves), a profile of the export that respects more of a CAM job, and a way through the design model that keeps what the model has no place for. A variant is applied to the bill of materials and the placement file; the electrical rule check of a schematic does not know variants.

## What a board file changes in the fabrication files

How `read_board` takes what the file says of the copper and its openings. The format is read from its public description; nothing here has been compared with the files EAGLE itself makes.

* **Sides.** A mirrored part (`rot="MR..."`) has its surface pads, mask and paste on the other side. A package used both ways gives two footprints of one name; the writer writes them as one package again.
* **Mask and paste.** A pad opens the mask of its side (both for a pad through the board) unless it says `stop="no"`; a surface pad opens the paste unless it says `cream="no"`. The cream frame of the design rules becomes the paste margin of the pad. A stop frame becomes its mask margin only when it is smaller than `stop_frame_applied_below_nm` (`config/eagle_board.cfg`); a larger one is left to the export profile.
* **Pad shapes.** `psTop`, `psBottom` (0 square, 1 round, 2 octagon, -1 as in the library) and `psFirst` for the pads marked `first` are applied. The model has one shape for a pad, so sides that differ are read round, and so is an octagon. When the board gives rings of its own for the bottom side the smaller of the two is kept.
* **Outline.** The wires of layer 20 that share their ends close into rings in whatever order and direction they were drawn, and a circle on that layer is a ring. Curved edges of the outline and of the openings are kept as arcs, and a round opening is four quarter turns. The writer writes them as curved wires. The texts of the layers 25 and 26 (names) are printed on the silkscreen of their side.
* **Holes of the board.** Each is a part `EAGLEH<n>` with one hole that is not plated; the bill of materials and the placement file leave such parts out (a part with no value whose pads are all holes that are not plated).
* **Outline ends.** Ends of the wires of layer 20 no further apart than `outline_join_tolerance_nm` (10000 nm, `config/eagle_board.cfg`) are one corner.
* **Silkscreen texts and packages.** The texts of the board on layers 21 and 22 are read as silkscreen texts at the place their alignment gives. With `package_silk = 1` (0 as shipped) the placement wires of the packages and the texts on layers 21, 22, 25 and 26, with the name and value of each part (where `attribute` elements put them for a smashed part), are read too. Not compared with the output of EAGLE.
* **Libraries of one name** are told apart by their urn.
* **Pours.** The clearance is the largest of `isolate`, the clearances of the design rules and those of the net classes the signals use. Curved edges are cut into their chords. A `cutout` polygon is taken out of the pours of its layer that hold it whole, as restrict areas are. A hatched pour is left out unless `hatched_pours_solid` is 1.
* **Not applied, with a warning:** pours of different signals with the same rank over each other (a different rank is read as a priority and applied in the Gerber files, `docs/EXPORT.md`), the board edge distance of the rules (the export profile has `gerber.zone_edge_clearance_nm`), the rounding of surface pads by the rules, drawings on copper, stop and cream layers outside the signals, restrict areas that are not wholly inside a pour, and `populate="no"`.
* **Not applied, with a note:** the pen width of pours and their orphans, pads and pours without thermals, and vias that EAGLE leaves open in the mask.
