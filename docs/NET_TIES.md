# Net ties: a bridge of copper between two nets that is made on purpose

A net tie is a piece of a footprint that joins two nets by a strip of copper drawn in the footprint: the single point where an analogue ground and a digital ground meet, or a shunt that is measured across. The pads at the two ends have different nets in the design, and the copper between them is not a mistake.

**State: prototype.** It has been tried on boards made by hand and by the tests only. No board with a net tie has been opened in KiCad or in EAGLE, and the copper bridge itself is not drawn by this program: only the declaration that the pads may touch is kept.

## What is kept

`Board::net_ties` lists, for each footprint, groups of pad numbers (`["1", "2"]`). Pads of one group may touch each other. It is written to the project only when there is one, so a board made before it existed reads as before.

* `Board::set_net_ties(footprint, groups)` drops a group of fewer than two pads and a footprint with no group left.
* `Board::net_tie_groups(footprint)` and `Board::is_net_tied(footprint, a, b)` read it back.
* `Board::validate` refuses a tie of a footprint that is not there (`PHOENIX-BOARD-001`), a pad number that the footprint does not have (`PHOENIX-BOARD-001`), a group with fewer than two pads and a pad that is in two groups (`PHOENIX-BOARD-004`).

## What it changes in the checks

The connectivity analysis (`phoenix check`, `analyse_board`) does not report `copper_short` between two pads of the same net tie of one placed part, and does not join their nets. A pad of the part that touches a pad of another group, or a track of another net, is still a short. Two pads of the same net that touch are joined as before. The checks of clearance, isolation and creepage between pads leave out a pair of pads of the same tie of one part (the pad next to them is still judged); a tie that names a pad the part does not have changes nothing.

`phoenix check` warns with `PHOENIX-CONN-010` when the pads of a tie of a placed part do not touch each other: the tie only says that they may, and the bridge a footprint draws is not kept, so the files made from the board could leave the two nets apart. A pair that the shape of a pad is too coarse to judge counts as touching.

## KiCad

The reader of `.kicad_pcb` takes the groups of `(net_tie_pad_groups "1, 2" "3, 4")`. A group of one pad is dropped and a number the footprint does not have is dropped. Two footprints of the same name that differ in their ties are read as two footprints. The writer of `.kicad_pcb` puts `(net_tie_pad_groups "1, 2")` after `attr` of each footprint, only with numbers the footprint has and groups of two or more, and the reader takes them back.

## Not done

* The strip of copper that makes the bridge (it is a drawing of the footprint, and the model holds pads only).
* The clearance of tracks, vias and zones of one net of a tie against the pads of the other (only the pads of the tie are left out between themselves).
* EAGLE, which has no net tie: the editor of EAGLE libraries does not hold one.
* The window: the ribbon button "Net tie" takes two clicks on two pads of one footprint and ties them, or releases them if they are tied; it is one step of the history (`SetNetTies`) with its undo.
