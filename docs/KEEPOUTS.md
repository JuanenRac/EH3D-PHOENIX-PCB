# Cutouts and keep-out areas

**State: prototype.** It has been tried with the tests only, on no real board and with no file of another program.

## What a board keeps

* **Cutouts** (`outline_cutouts`): the openings inside the outline.
* **Keep-outs** (`keepouts`): areas where something may not be. Each one has a `kind` (`route` for tracks and pours, `via`, or `place` for parts), a `side` (`top`, `bottom`, `both`, `inner` or `all`, the default), an outline and, for a placement keep-out, an optional `height` in nanometres.

A layer whose face cannot be told counts as covered. An older version of the program keeps the keep-outs of a board it saves but does not apply them.

## Where they come from

The outline file of a board (`outline2d`, `docs/ASSEMBLY3D.md`) carries both. It is version 1, as before, when the board has neither, and version 2 when it has any, so a reader that knows version 1 only refuses it and does not drop them.

`phoenix boardedit --take-outline FILE <board>` takes a file of this kind, or the copy a CAD project keeps in its `.eh3d` file. The outline is replaced when it differs, cutouts and keep-outs are added, and none that the board already has is removed.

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
* A pad inside a route keep-out is not reported.
