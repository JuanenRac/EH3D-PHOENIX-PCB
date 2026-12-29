# Cutouts and keep-out areas

**State: prototype.** It has been tried with the tests only, on no real board and with no file of another program.

## What a board keeps

* **Cutouts** (`outline_cutouts`): the openings inside the outline.
* **Keep-outs** (`keepouts`): areas where something may not be. Each one has a `kind` (`route` for tracks and pours, `via`, or `place` for parts), a `side` (`top`, `bottom`, `both`, `inner` or `all`, the default), an outline and, for a placement keep-out, an optional `height` in nanometres.

A layer whose face cannot be told counts as covered.

In a `.eh3d` project, a board with a cutout or a keep-out is saved as format 2.0 of the `pcb/` branch, so that an older version of the program refuses the branch instead of saving it and exporting it without applying them. A board with neither stays at format 1.0, also after the last one is removed. A board file in JSON carries no such mark.

## Where they come from

The outline file of a board (`outline2d`, `docs/ASSEMBLY3D.md`) carries both. It is version 1, as before, when the board has neither, and version 2 when it has any, so a reader that knows version 1 only refuses it and does not drop them.

`phoenix boardedit --take-outline FILE <board>` takes a file of this kind, or the copy a CAD project keeps in its `.eh3d` file. In the window it is File > "Take outline, cutouts and keep-outs" (also in the ribbon of the suite), on the board that is open: one step that can be undone. The outline is replaced when it differs, cutouts and keep-outs are added, and none that the board already has is removed. The window entry has been tried with the tests only and has not been seen on a screen.

## Who follows them

| Part | Cutouts | Keep-outs |
|---|---|---|
| Zone fill and its check | the copper keeps the edge clearance | no copper in a route keep-out |
| Interactive router and autorouter | kept out on every layer | route and via keep-outs |
| Design rules | as the edge of the board | `PHOENIX-CHECK-019` |
| Gerber | drawn in the outline | taken out of the zone outlines of the layer |
| IPC-2581 | drawn in the profile | taken out of the copper of the layer |
| DSN | not changed by this | `keepout` and `via_keepout` |
| Panel | copied to every board | copied; a mirrored board swaps its faces |
| KiCad and EAGLE writers | written | left out, and the report says so |

## What is not checked

* The height of the parts is not known, so a placement keep-out with a height gives a warning.
* A pad inside a route keep-out is a warning of `PHOENIX-CHECK-019` on the copper layers the area covers, not an error. A hole that is not plated is not copper and is not reported.
