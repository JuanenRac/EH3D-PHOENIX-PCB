# Net ties: a bridge of copper between two nets that is made on purpose

A net tie is a piece of a footprint that joins two nets by a strip of copper drawn in the footprint: the single point where an analogue ground and a digital ground meet, or a shunt that is measured across. The pads at the two ends have different nets in the design, and the copper between them is not a mistake.

**State: prototype.** It has been tried on boards made by hand and by the tests only. No board with a net tie has been opened in KiCad or in EAGLE, and the copper bridge itself is not drawn by this program: only the declaration that the pads may touch is kept.

## What is kept

`Board::net_ties` lists, for each footprint, groups of pad numbers (`["1", "2"]`). Pads of one group may touch each other. It is written to the project only when there is one, so a board made before it existed reads as before.

* `Board::set_net_ties(footprint, groups)` drops a group of fewer than two pads and a footprint with no group left.
* `Board::net_tie_groups(footprint)` and `Board::is_net_tied(footprint, a, b)` read it back.
* `Board::validate` refuses a tie of a footprint that is not there (`PHOENIX-BOARD-001`), a pad number that the footprint does not have (`PHOENIX-BOARD-001`), a group with fewer than two pads and a pad that is in two groups (`PHOENIX-BOARD-004`).

## What it changes in the checks

The connectivity analysis (`phoenix check`, `analyse_board`) does not report `copper_short` between two pads of the same net tie of one placed part, and does not join their nets. A pad of the part that touches a pad of another group, or a track of another net, is still a short. Two pads of the same net that touch are joined as before. The checks of clearance and creepage between the nets of the pads of a tie are not changed by it yet.

## KiCad

The reader of `.kicad_pcb` takes the groups of `(net_tie_pad_groups "1, 2" "3, 4")`. A group of one pad is dropped and a number the footprint does not have is dropped. Two footprints of the same name that differ in their ties are read as two footprints. Writing the ties back to a KiCad board is not done.

## Not done

* The strip of copper that makes the bridge (it is a drawing of the footprint, and the model holds pads only).
* The clearance and the creepage checks between the nets of a tie.
* EAGLE, which has no net tie: the editor of EAGLE libraries does not hold one.
* The window: a tie is declared in the project file or read from KiCad; no tool of the window sets it.
