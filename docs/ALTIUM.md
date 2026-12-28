# Altium readers (`eh3d-phoenix-altium`)

The crate also reads a symbol library (`.SchLib`), which with a footprint library is made into an EAGLE library (below).

First, read-only readers of three binary files of Altium Designer: board documents (`.PcbDoc`) into the board of the design model, footprint libraries (`.PcbLib`) into a board that holds only footprints, and schematic sheets (`.SchDoc`) into the schematic of the design model. The command `phoenix altium-import` reads the three; the commands that take a board and the window (`phoenix view`, and Import of the project menu) open a `.PcbDoc`. To try the library alone:

```
cargo run -p eh3d-phoenix-altium --example pcbdoc -- board.PcbDoc [board.json]
```

The example prints the counts and what was not carried, and writes the board as JSON when a second path is given (an existing file is never replaced). Exit code 1 means the file was refused.

## The command

```
phoenix altium-import [--settings FILE] [--to-board FILE | --to-schematic FILE] [--json]
                      [--lang CODE] <board.PcbDoc | library.PcbLib | sheet.SchDoc>
```

The kind of file is told by its extension (any other than `.PcbLib` and `.SchDoc` is read as a board). It reads the file, prints the report and, with `--to-board FILE` (a board or a library) or `--to-schematic FILE` (a sheet), writes the board or the schematic of the design model as canonical JSON to a file that does not exist yet (an existing file, and the input, are refused before anything is written). The report has the counts, what was left out or changed, each with its code and how many (`PHOENIX-ALTIUM-007` and `PHOENIX-ALTIUM-008`), and always the list of what this reader does not read (below), in the language of `--lang` (en, es, de, fr, it, ja, zh or pt). `--json` prints the same as one document (`phoenix-altium-to-board/1`, `phoenix-altium-library/1` or `phoenix-altium-to-schematic/1`). `--settings FILE` takes the limits; without it `config/altium.cfg` is used when it exists.

Exit codes: 0 the file was read and nothing of the file was left out or changed, 3 it was read but something was left out or changed (warnings only, the report says what), 1 the file, the limits or the output could not be used, 2 wrong use (the code `PHOENIX-ALTIUM-nnn` is printed). Every command that reads a board file (`check`, `export`, `bom`, `fabpack`, `ratsnest`, `kicad-export`, `connectivity`, `sync` and the others) also takes a `.PcbDoc`; they note on the error stream that part of the file is not read and send you to this command for the report. A `.PcbDoc` carries no design rules that the tool reads, so `check` needs `--rules`. A command that takes a board refuses a library, a schematic or a project with `PHOENIX-ALTIUM-004`; so does `altium-import` with an integrated library (`.IntLib`), a project (`.PrjPcb`) and a file that is not what its extension says.

In the window the file opens with `phoenix view board.PcbDoc` and enters a project (`.eh3d`) through Import; the panel of the document says how many things were left out and lists what the reader does not read.

## An EAGLE library (`--to-lbr`)

```
phoenix altium-import --to-lbr NEW.lbr [--keep-origin] [--settings FILE] [--json] [--lang CODE]
                      <library.PcbLib and/or library.SchLib>
```

In the window: panel of the libraries, «Libraries of Altium Designer» (choose the two files, «Make EAGLE library»); the result opens in the library editor and is saved with «save as new». An existing file is never replaced, and the library is read back and compared before and after writing it.

| Of the files | In the EAGLE library |
|---|---|
| pads | `smd` and `pad` (round, square, octagon, long), holes without copper; size, turn, side, roundness |
| lines, arcs, circles, solid rectangles and areas | `wire`, `circle`, `rectangle`, `polygon`; silkscreen to 21/22, mask and paste to 29 to 32, keep-out to 39, mechanical layers to 51 |
| texts | texts; designator and comment are `>NAME` and `>VALUE`, added when missing |
| pins (binary records of the `.SchLib`) | name, number, direction, inversion and clock, length, turn, what is shown; `R\E\S` is written `!RES`; repeated names are `NAME@n` |
| lines, rectangles, paths, arcs, texts of a symbol | wires, circles and texts on layer 94 |
| parts of a package | a symbol and a gate for each |
| footprint names of a symbol and pin to pad tables | device sets, one device per footprint, each pin connected to the pad of its number (several pads of one number are all connected) |

Each footprint is centred on the middle of its pads and each symbol on the 0.1 inch grid; `--keep-origin` keeps the places of the files. Everything that is changed (`PHOENIX-ALTIUM-008`) or left out (`PHOENIX-ALTIUM-007`: vias, 3D bodies, curves, pies, images, alternative views, pins without a pad...) is listed with how many and on what, in the eight languages; the command then ends with 3. Not read: own solder mask and paste expansions of the pads, fractions of pin positions kept in a separate stream, text justification and fonts.

Checked on one library of each kind (a module of 80 pads and 80 pins): pad places and sizes and the 80 connections. The pin to pad tables (records 46 and 47) and symbols of several parts are read from the description of the records and have not been checked against a real file. No EAGLE has opened a library written this way.

## The format

The file is a compound file (`[MS-CFB]`, a public specification). Each kind of object has a storage with a `Header` stream (how many) and a `Data` stream. The board, nets, parts and pours are text records of `|KEY=VALUE` pairs; pads, vias, lines, arcs, fills, regions and texts are binary records. The layout was worked out from files written by the program; no code of another reader was read or used.

## What is read

| Of the file | In the board |
|---|---|
| copper stack and layer names | copper layers in order; the two silkscreen layers |
| outline with arcs, board cutouts | outline, arcs of the outline, cutouts (straight edges) |
| nets | nets; copper with none is on `ALTIUM-NO-NET` |
| parts | reference, comment (as value), place, turn, side, footprint made from their pads |
| pads | round, oblong, rectangle, rounded rectangle, plated and unplated holes, slots; a pad of no part becomes a part `PAD<n>` |
| lines and arcs | tracks on copper, strokes on the silkscreen; a circle is two halves |
| vias | drill, diameter, first and last layer |
| pours | zones with their order as priority; arcs cut into straight pieces |
| solid areas and rectangles on copper | zones |

## Footprint libraries (`.PcbLib`)

Each footprint is a storage of the compound file; its records have the shape of the ones of a board. The board that comes out has the two copper layers, no part and one footprint for each of the library, with its pads placed about the origin of the footprint (the same pads that a board reads: round, oblong, rectangle, rounded rectangle, holes, slots). Two footprints of one name get a number. Everything of a footprint that is not a pad is counted as left out.

What is not read of a library:

- everything of a footprint that is not a pad: lines, arcs, fills, areas, texts and vias
- 3D bodies and models of the footprints
- solder mask and paste layers and their expansions

## Schematic sheets (`.SchDoc`)

One file is one sheet. The records are text records; a length is a whole number of 10 mil with its hundred-thousandths.

| Of the file | In the schematic |
|---|---|
| parts | reference, value (the parameter `Value`, else `Comment`; `=Name` names a parameter); the parts of one package are one part |
| pins | number, electrical type and the point where they connect; hidden pins with a net name join that net |
| wires, junctions | wires, junction dots |
| net labels, power ports | net labels, power ports |
| ports | a net label at each of its two ends that touches a wire or a pin |

A symbol holds only its pins, at their places about the origin of the part (the part is not turned or mirrored: the places of the pins already say it). The nets are made from the drawing with the rules of the model: what shares a point is joined, and the same name joins. As the program does, the end of a wire, a junction, a pin or a mark in the middle of a piece of a wire is joined to it; two wires that only cross are not. A net with no name is called `N$1`, `N$2`...; a lone pin with no name has no net. A reference that two different parts share gets a number.

What is not read of a sheet:

- drawings, shapes and free texts
- the look of the symbols (only their pins are kept)
- parameters other than the value and the comment
- the names of the footprints and other models of the parts
- sheet symbols and the sheets they show
- buses and signal harnesses
- rules, directives and the marks of pins without a connection

## What is not read of a board

Every import says it. This is the list that the report, the command and the window give:

- texts other than the reference and the comment of each part
- dimensions
- design rules (every pour gets a clearance of 0.254 mm)
- net classes and differential pairs
- solder mask and paste layers and their expansions
- the negative copper of internal planes
- mechanical layers and keep-outs
- 3D bodies and models of the parts
- the filled copper of the pours and their thermal reliefs (the pours are filled again)

Also not read: arrays of boards, other shapes of a pad on inner layers, the size of a via on each layer, octagons (they become rectangles). Strings are read as Latin-1 unless the record gives them in UTF-8. Not read at all: integrated libraries (`.IntLib`), projects (`.PrjPcb`), ASCII board files and documents older than the format 6.

Each thing that is left out is counted with `PHOENIX-ALTIUM-007`, each thing that is changed with `PHOENIX-ALTIUM-008`. Some streams that are never opened are not counted.

## What was checked, and what was not

The layout was checked with a script, before this library was written, on nine board documents published under CC BY 4.0 (kept outside the repository), saved by different versions of Altium Designer: every record of the streams above parsed to its last byte. On two of them the places, shapes and sizes of 200 pads, 200 plated holes, 290 tracks and the direction of 5 partial arcs of the silkscreen agree with the Gerber files exported with them.

Not checked against any exported file: vias, pours, solid areas, slots, rounded corners (the percentage is taken as a fraction of half the shorter side), the order of the pours, parts on the bottom side and boards of more than two layers. No board read by this library has been opened or compared in Altium Designer.

The layout of libraries and sheets was checked in the same way on files published under CC BY 4.0: every record of 273 footprints of 8 libraries parsed to its last byte and their number is the one the file states, and in 25 sheets 1192 of 1441 pins end on a wire at the point that is taken as their connection (the others touch a pin or a mark, or are left open). For three of those projects the nets of the sheet were compared with the nets of the pads of the board of the same project: the 344 pins that are on a net in both give the same 94 nets. No drawing or footprint was compared with what the program shows, and nothing read here has been opened in Altium Designer.

The tests of the crate and of the command use documents that the tests write themselves. With `EH3D_ALTIUM_SAMPLES` set to a folder, more tests read every `.PcbDoc`, `.PcbLib` and `.SchDoc` under it (they are skipped when it is not set; the files are never copied into the repository).

## Limits

`Limits` in `src/lib.rs`, read from `config/altium.cfg` and the same for the three kinds of file: `max_file_bytes` 256 MiB, `max_stream_bytes` 128 MiB, `max_entries` 20000 entries of the container, `max_objects` 500000, `max_points` 2000000 and `max_crossing_tests` 200000000 crossing tests of polygon edges. A file that passes one of them is refused with `PHOENIX-ALTIUM-003`, and a line of the settings that cannot be read with `PHOENIX-ALTIUM-009`. The board model holds coordinates of at most about 1.07 m from the origin of the file.
