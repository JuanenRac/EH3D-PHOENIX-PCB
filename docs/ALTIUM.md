# Altium board reader (`eh3d-phoenix-altium`)

A first, read-only reader of the binary board documents of Altium Designer (`.PcbDoc`) into the board of the design model. The command `phoenix altium-import`, the commands that take a board and the window (`phoenix view`, and Import of the project menu) open such a file. To try the library alone:

```
cargo run -p eh3d-phoenix-altium --example pcbdoc -- board.PcbDoc [board.json]
```

The example prints the counts and what was not carried, and writes the board as JSON when a second path is given (an existing file is never replaced). Exit code 2 means the file was refused.

## The command

```
phoenix altium-import [--settings FILE] [--to-board FILE] [--json] [--lang CODE] <board.PcbDoc>
```

It reads the file, prints the report and, with `--to-board FILE`, writes the board of the design model as the canonical JSON of a board to a file that does not exist yet (an existing file, and the input, are refused before anything is written). The report has the counts, what was left out or changed, each with its code and how many (`PHOENIX-ALTIUM-007` and `PHOENIX-ALTIUM-008`), and always the list of what this reader does not read (below), in the language of `--lang` (en, es, de, fr, it, ja, zh or pt). `--json` prints the same as one document (`phoenix-altium-to-board/1`). `--settings FILE` takes the limits; without it `config/altium.cfg` is used when it exists.

Exit codes: 0 the board was read and nothing of the file was left out or changed, 1 it was read but something was left out or changed (the report says what), 2 the arguments, the file, the limits or the output are unusable (the code `PHOENIX-ALTIUM-nnn` is printed). Every command that reads a board file (`check`, `export`, `bom`, `fabpack`, `ratsnest`, `kicad-export`, `connectivity`, `sync` and the others) also takes a `.PcbDoc`; they note on the error stream that part of the file is not read and send you to this command for the report. A `.PcbDoc` carries no design rules that the tool reads, so `check` needs `--rules`. A library (`.PcbLib`, `.IntLib`), a schematic (`.SchDoc`, `.SchLib`) or a project (`.PrjPcb`) is refused with `PHOENIX-ALTIUM-004`.

In the window the file opens with `phoenix view board.PcbDoc` and enters a project (`.eh3d`) through Import; the panel of the document says how many things were left out and lists what the reader does not read.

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

## What is not read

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

Also not read: arrays of boards, other shapes of a pad on inner layers, the size of a via on each layer, octagons (they become rectangles). Strings are read as Latin-1 unless the record gives them in UTF-8. Not read at all: libraries (`.PcbLib`, `.IntLib`), schematics (`.SchDoc`, `.SchLib`), projects (`.PrjPcb`), ASCII board files and documents older than the format 6.

Each thing that is left out is counted with `PHOENIX-ALTIUM-007`, each thing that is changed with `PHOENIX-ALTIUM-008`. Some streams that are never opened are not counted.

## What was checked, and what was not

The layout was checked with a script, before this library was written, on nine board documents published under CC BY 4.0 (kept outside the repository), saved by different versions of Altium Designer: every record of the streams above parsed to its last byte. On two of them the places, shapes and sizes of 200 pads, 200 plated holes, 290 tracks and the direction of 5 partial arcs of the silkscreen agree with the Gerber files exported with them.

Not checked against any exported file: vias, pours, solid areas, slots, rounded corners (the percentage is taken as a fraction of half the shorter side), the order of the pours, parts on the bottom side and boards of more than two layers. No board read by this library has been opened or compared in Altium Designer.

The tests of the crate and of the command use documents that the tests write themselves. With `EH3D_ALTIUM_SAMPLES` set to a folder, one more test of each reads every `.PcbDoc` under it (they are skipped when it is not set; the files are never copied into the repository).

## Limits

`Limits` in `src/lib.rs`, read from `config/altium.cfg`: `max_file_bytes` 256 MiB, `max_stream_bytes` 128 MiB, `max_entries` 20000 entries of the container, `max_objects` 500000, `max_points` 2000000 and `max_crossing_tests` 200000000 crossing tests of polygon edges. A file that passes one of them is refused with `PHOENIX-ALTIUM-003`, and a line of the settings that cannot be read with `PHOENIX-ALTIUM-009`. The board model holds coordinates of at most about 1.07 m from the origin of the file.
