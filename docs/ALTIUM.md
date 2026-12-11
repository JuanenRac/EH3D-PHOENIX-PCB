# Altium board reader (`eh3d-phoenix-altium`)

A first, read-only reader of the binary board documents of Altium Designer (`.PcbDoc`) into the board of the design model. It is a library; no command of the program and no window opens such a file yet. To try it:

```
cargo run -p eh3d-phoenix-altium --example pcbdoc -- board.PcbDoc [board.json]
```

The example prints the counts and what was not carried, and writes the board as JSON when a second path is given (an existing file is never replaced). Exit code 2 means the file was refused.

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

Texts (other than the reference and comment of each part), dimensions, design rules (every zone gets a clearance of 0.254 mm), classes, differential pairs, 3D bodies and models, arrays of boards, keep-outs, mechanical, mask and paste layers, the filled copper of the pours (they are filled again), thermal reliefs, mask and paste expansions, the negative copper of internal planes, other shapes of a pad on inner layers, the size of a via on each layer, octagons (they become rectangles). Strings are read as Latin-1 unless the record gives them in UTF-8. Not read at all: libraries (`.PcbLib`, `.IntLib`), schematics (`.SchDoc`, `.SchLib`), projects (`.PrjPcb`), ASCII board files and documents older than the format 6.

Each thing that is left out is counted with `PHOENIX-ALTIUM-007`, each thing that is changed with `PHOENIX-ALTIUM-008`. Some streams that are never opened are not counted.

## What was checked, and what was not

The layout was checked with a script, before this library was written, on nine board documents published under CC BY 4.0 (kept outside the repository), saved by different versions of Altium Designer: every record of the streams above parsed to its last byte. On two of them the places, shapes and sizes of 200 pads, 200 plated holes, 290 tracks and the direction of 5 partial arcs of the silkscreen agree with the Gerber files exported with them.

Not checked against any exported file: vias, pours, solid areas, slots, rounded corners (the percentage is taken as a fraction of half the shorter side), the order of the pours, parts on the bottom side and boards of more than two layers. No board read by this library has been opened or compared in Altium Designer.

The tests of the crate use documents that the tests write themselves. With `EH3D_ALTIUM_SAMPLES` set to a folder, one more test reads every `.PcbDoc` under it.

## Limits

`Limits` in `src/lib.rs`: file 256 MiB, stream 128 MiB, 20000 entries of the container, 500000 objects, 2000000 points and 200000000 crossing tests of polygon edges. They are not in a settings file yet. The board model holds coordinates of at most about 1.07 m from the origin of the file.
