# Net ties: a bridge of copper between two nets that is made on purpose

A net tie is a piece of a footprint that joins two nets by a strip of copper drawn in the footprint: the single point where an analogue ground and a digital ground meet, or a shunt that is measured across. The pads at the two ends have different nets in the design, and the copper between them is not a mistake.

**State: prototype.** It has been tried on boards made by hand and by the tests only. No board with a net tie has been opened in KiCad or in EAGLE, and no bridge written by this program has been made at a factory.

## What is kept

`Board::net_ties` lists, for each footprint, groups of pad numbers (`["1", "2"]`). Pads of one group may touch each other. It is written to the project only when there is one, so a board made before it existed reads as before.

* `Board::set_net_ties(footprint, groups)` drops a group of fewer than two pads and a footprint with no group left.
* `Board::net_tie_groups(footprint)` and `Board::is_net_tied(footprint, a, b)` read it back.
* `Board::validate` refuses a tie of a footprint that is not there (`PHOENIX-BOARD-001`), a pad number that the footprint does not have (`PHOENIX-BOARD-001`), a group with fewer than two pads and a pad that is in two groups (`PHOENIX-BOARD-004`).

## The bridge

`Board::net_tie_copper` holds, for each footprint, the copper that makes the bridge, in the coordinates of the footprint: `TieCopper` is a stroked line of two or more points, or a filled polygon, on one copper layer. It is placed with the part like its pads (`placed_tie_copper`), mirrored on the bottom side. `Operation::SetNetTieCopper` sets it as one reversible step, and `Board::validate` refuses copper of a footprint with no tie, off a copper layer, or with too few points.

The tie tool draws a strip from the centre of each pad of a group to the next, as wide as the narrower side of the two pads, and draws it again when the groups change. A bridge that was read from a file is kept as it is.

* The copper Gerber files hold the bridge, without a net attribute (it belongs to two nets).
* The pours of zones and the router keep away from it. In the Gerber files a pour of another net keeps its own clearance from the bridge; a pour of a net that the tie joins (in a footprint with several ties, that all of them join) is not cut there.
* The check of an export and the reading back of the files count the lines and the region of the bridge.
* The DXF, IPC-2581 and ODB++ paths do not carry it.

## What it changes in the checks

The connectivity analysis (`phoenix check`, `analyse_board`) does not report `copper_short` between two pads of the same net tie of one placed part, and does not join their nets. A pad of the part that touches a pad of another group, or a track of another net, is still a short. Two pads of the same net that touch are joined as before. The general clearance between pads (`PHOENIX-CHECK-005`) and the checks of clearance by class, isolation and creepage leave out a pair of pads of the same tie of one part (the pad next to them is still judged). Those three also leave out a track or via against a pad of a tie when it enters that tie from the pad of its own net; a pour is not judged against the pads tied to a pad of its net. A tie that names a pad the part does not have changes nothing. Tracks of the two nets are judged against each other as always.

`phoenix check` warns with `PHOENIX-CONN-010` when the pads of a tie of a placed part are joined neither by touching nor by the bridge: the files made from the board would leave the two nets apart. A pair that the shape of a pad is too coarse to judge counts as touching. Copper of a net that is not in the tie and touches the bridge is a short (`PHOENIX-CONN-004`), and a track, via or pad of such a net nearer than the clearance is a finding of the clearance, as is the bridge of another tie that shares no net with it. The bridge is also held to the distance from the board edge and from holes that are not plated, and to the clearance of a net class, which for a bridge is the largest that any net of its tie asks for. The isolation by voltage and the creepage do not judge bridges.

## KiCad

The reader of `.kicad_pcb` takes the groups of `(net_tie_pad_groups "1, 2" "3, 4")`. A group of one pad is dropped and a number the footprint does not have is dropped. Two footprints of the same name that differ in their ties are read as two footprints. The writer of `.kicad_pcb` puts `(net_tie_pad_groups "1, 2")` after `attr` of each footprint, only with numbers the footprint has and groups of two or more, and the reader takes them back. In a footprint with a tie the reader keeps `fp_line`, `fp_rect` and `fp_poly` on a copper layer as the bridge (arcs, circles and curves are still left out and said), and the writer draws the bridge as `fp_line` and `fp_poly`.

## Not done

* Arcs and circles of copper in a footprint are not part of the bridge.
* EAGLE, which has no net tie: the editor of EAGLE libraries does not hold one.
* The window has the ribbon button "Net tie", which takes two clicks on two pads of one footprint and ties them with their strip, or releases them if they are tied, in one step of the history with its undo; a bridge of another shape cannot be drawn there.
