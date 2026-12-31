# EH3D-PHOENIX-PCB: the board editor

**State: prototype.** Four parts make the editor: the operations, the rule check after each one and the state of the tools, all without a screen (`eh3d-phoenix-boardedit`), the command `phoenix boardedit` and a board editing mode of the window of the viewer (`docs/VIEWER.md`). It has been tried on boards made by hand and by the tests only. The window has never been seen on a screen or used with a mouse, and no real board has been routed with it, so requirement PPCB-015 stays at `prototype`. It does not route by itself: a track is made of the points it is given (the routing through an external autorouter is `docs/AUTOROUTE.md`). A track can push the neighbour tracks aside and a corner can be rounded with a native arc (`docs/SHOVE.md`).

## The operations

An operation is one change that is asked for. It is a value (`EditOp`) that can be written in JSON, so the same change can come from a person in the window or from a file.

| Operation (`"op"`) | What it does |
|---|---|
| `place` | Places a new component of a footprint the board has, at a point, turned, on the top or the bottom side. The reference must not be used by another component. |
| `move`, `rotate`, `mirror` | Moves (and turns), turns or puts a component on the other side (mirrored about the vertical axis). The ends of the tracks that were on its pads follow them (`follow`, by default the setting `follow_tracks`), so a drag keeps the connections. |
| `lock`, `unlock` | Locks a component: moving, turning, mirroring and removing it is refused (`PHOENIX-BEDIT-006`). The locks belong to the editor and are not saved in the board. |
| `remove` | Removes a component with the nets of its pads (and the test point marks of its pads). |
| `add_dimension`, `remove_dimension` | Adds a dimension (`docs/DIMENSIONS.md`, with its layer) or removes one by its id. `add_dimension` is refused (`PHOENIX-BEDIT-004`) when the layer is missing or is not a documentation layer, and with `PHOENIX-BEDIT-007` when the dimension cannot be drawn (it measures nothing, a size is not above zero or an angle has no third point). |
| `test_point` | Marks a pad as a test point (`marked`, true by default) or takes the mark off (`"marked": false`); the mark is the list `test_points` of the board, read by `phoenix testpoints` and by the Gerber X2 function `TestPad` (`docs/TESTPOINTS.md`). A pad that does not exist is refused. |
| `route` | Draws a track of a net on a copper layer through two or more points, with horizontal and vertical pieces and, with the shape `diagonal`, 45-degree pieces. Between two points that are not in line there is one corner; both orders of the corner are tried when `horizontal_first` is left out. The width is the one of the net class (never below the narrowest track of the rules) unless `width_nm` is given. |
| `via` | Adds a via of a net, sized by the rules and the net class, between the top and the bottom copper layer unless two layers are given. |
| `change_layer` | Splits a track at a vertex: the part after it goes to another copper layer and a via is put at the vertex, a through via unless a `via_pair` line of `config/boardedit.cfg` (written as in `docs/ROUTE.md`) holds both layers. |
| `swap_pads` | Swaps the nets of two pads (`a` and `b`, each a component and a pad), the swap of two pins that do the same. The tracks stay where they are, so the rule check shows what no longer fits. Refused when the pads are the same, on the same net or on none, do not exist or belong to a locked component; one step to undo. |
| `set_track_width` | Changes the copper width of a track (`track`, `width_nm`); refused when the track has this width already (`PHOENIX-BEDIT-004`) or the width is not above zero (`PHOENIX-BEDIT-007`). |
| `move_via`, `resize_via` | Moves a via (`via`, `to`; the tracks that end at it stay where they are, so the rule check shows what no longer meets) or changes its drill and pad diameter (`drill_nm`, `diameter_nm`; the pad is larger than the drill). |
| `split_track`, `split_track_at` | Cuts a track in two: `split_track` after one of its pieces (`piece`, from 0), `split_track_at` at a point (`at`) that lies exactly on a straight piece, which is divided there; a point at the end of a piece is a cut after it. The first part keeps the id. |
| `join_tracks` | Joins two tracks (`a`, `b`) of the same net, layer and width whose ends meet; the second is turned round when that is what makes the ends meet. The first keeps its id. |
| `tidy_tracks` | Takes out the pieces of no length and joins two straight pieces in a row that point the same way, in the tracks of a net (`net`) or of every net; refused when everything is tidy already. |
| `set_value`, `set_refdes` | Changes the value or the designator of a component; a designator that is empty or used by another component is refused, and so is a locked component. |
| `rename_net`, `merge_nets` | Renames a net (a name that is empty or used by another net is refused), or merges the net `from` into the net `into`: its pads, tracks and vias go to `into` and the net is removed, as one step; refused while a zone is on it. |
| `snap_to_grid` | Puts components (`components`) on the nearest point of a grid (`grid_nm`); the ones that are on it are left, a locked one is refused. |
| `delete_segment`, `delete_track`, `delete_via`, `delete_net` | Deletes one piece of a track (the rest stays in one or two tracks), a track, a via, or every track and via of a net (its zones and the nets of its pads stay). |
| `route_between` | Draws the shortest route between two pads without a router: a straight piece when they are in line (or at 45 degrees with the diagonal shape), an L otherwise. A pad that has no net takes the net of the other; two pads on different nets are refused. |
| `paste_net` | Pastes a net: the pads get the net of that name (made when the board has none) and are joined in the order given, each with the shortest route to the next. A pad that is on another net is refused. |
| `route_shove` | Draws a track like `route` and makes room for it: the tracks of other nets that its clearance would invade are pushed in parallel or walked around obstacles, and vias are moved with the tracks that end on them; pads, components and arcs never move. Within the depth and the number of items of the settings, all or nothing, and refused with a `PHOENIX-SHOVE-<NNN>` code when it cannot be done, would cut a connection or would leave a rule error (`docs/SHOVE.md`). |
| `route_arc`, `round_corners` | Put an arc of a given radius, tangent to both pieces, at a vertex of a track, or round every corner of a track or of a net with the largest radius that fits (never below `arc_min_radius_nm`). The arc is the native arc piece of the model and is checked against the clearance of the rules by the editor (`PHOENIX-ARC-<NNN>`, `docs/SHOVE.md`). |
| `tune_length` | Adds square meanders to the longest straight pieces (horizontal, vertical or at 45 degrees, the meanders turned with the piece) of a net until its copper length (measured by `eh3d-phoenix-lengths`: tracks and vias) is the target, to within `length_tolerance_nm`. Both sides of the piece are tried in turn. A net already within the tolerance is left as it is; a net longer than the target, or with no piece long enough, is refused (`PHOENIX-BEDIT-008`). |
| `route_pair`, `tune_pair`, `fix_pair_gap` | The operations on a differential pair: the two tracks drawn side by side, the shorter net made as long as the other with meanders, and the pieces with a wrong gap moved to the gap of the pair. They are described in `docs/DIFFPAIRS.md`. |
| `zone_add`, `zone_edit`, `zone_remove`, `zone_fill`, `zone_priority`, `zone_cutout`, `paste_group` | Copper zones with a priority, cutouts and a thermal relief of their own, their fill, and the paste of a net or a group with an offset, a turn and a mirror. They are described in `docs/BOARD_ZONES.md`. |
| `outline_arc` | Makes the edge of the outline (or of the opening `cutout`) that starts at corner `edge` an arc of `sweep_udeg` micro-degrees, counter-clockwise when positive, or a straight edge again when `sweep_udeg` is left out; the corners stay and one undo gives the old edge back (`docs/OUTLINE_ARCS.md`). |
| `select` | Changes the selection of the editor by steps (see *The selection of several objects*). It changes nothing on the board and is not a step of the history. |
| `move_selection`, `delete_selection`, `align_selection` | Move, delete or line up every selected object as one step (see below). |
| `move_items`, `delete_items` | The same on objects that the operation names, each with its own offset. |
| `group` | Several operations that are one step of the history and are refused as a whole when one is. |
| `forced` | An operation that is kept even if it adds a rule error. |

## The rule check after each operation

An operation is planned into the reversible operations of `eh3d-phoenix-board` (one batch), tried on a copy of the board and checked by the design rules (`docs/RULES.md`): the findings before and after are compared. An operation that the board refuses, or that adds a finding that is an error, is refused and changes nothing, not the board, not the history and not the ids (`PHOENIX-BEDIT-004`, `PHOENIX-BEDIT-005`), unless it is `forced` or `reject_new_errors` is off. The result of every operation carries a report: the rule errors before and after, and the findings added and removed. Some operations have alternatives (the other corner, the other side of the meanders); the first one that the board accepts and the rules pass is kept.

The findings of the board before each of the latest steps are kept with the history (`undo_remembered_checks` in `config/boardedit.cfg`, 64 by default, 0 to 4096), so undo and redo show them without checking the whole board again; they are the ones a new check gives, and a step whose findings were not kept, or were made with the advanced checks set the other way, is checked again.

### Only the zone that changed

The rules are about one object or about two objects that are near each other, so after an operation, and in a push, only the zone that changed is judged (`local_checks` in `config/boardedit.cfg`, on by default): the objects that the operation changed and the ones near them, as they were and as they are, and the difference is applied to the findings already known. The findings are the same list that the check of the whole board gives; tests compare the two after random edits and pushes. The whole board is checked when that cannot be certain: the outline, the layers, the nets or the footprints changed; the board already has a short; the edit could join two nets through a pad with no net; much of the board changed; the advanced checks are on; or zones of different priority overlap.

Undo and redo give back the same bytes. The ids of the parts the editor makes come from a supply that skips every id the board uses, so the same board and the same operations always give the same bytes.

## The selection of several objects

The selection is an ordered set of references to components, tracks, vias, zones and silkscreen items (`selection` in `eh3d-phoenix-boardedit`), kept by the editor next to the board. It is not part of the history, and what an operation or an undo removes from the board is dropped from it. An object is written `{"kind": "component", "id": "..."}` (`component`, `track`, `via`, `zone` or `silk`). The operation `select` takes a list of steps, applied in order and all or nothing:

| Step (`"select"`) | What it does |
|---|---|
| `add`, `remove`, `toggle` | The objects of `items`; `add` and `toggle` refuse an object the board does not have (`PHOENIX-BEDIT-010`). |
| `net` | Every object of a net (`net`): its tracks, vias and zones and the components with a pad on it. `action` is `add` (by default), `remove` or `toggle`. |
| `rect` | What the rectangle between `from` and `to` takes in. `mode` is `contained` (by default: the whole extent of the object is inside) or `crossed` (also what it touches; a track is judged by its centre line, the rest by its extent). `action` as above. |
| `all`, `invert`, `clear` | Every object of the board; what is not selected instead of what is; nothing. |

The extent of an object is the box of what it covers: the pads of a component with half of their largest side around each centre, the pieces of a track and of a silkscreen item with half of their width, a via with half of its diameter, the corners of a zone. An arc counts as its chord.

The operations on the selection are one step of the history each, with an exact inverse (undo gives the same bytes):

* `move_selection` (`dx_nm`, `dy_nm`, `snap`) moves every selected object by one offset. The offset is rounded to a multiple of the grid (halves upwards) when `snap` is true, or when it is left out and the setting `snap` is on. A component keeps its rotation; a track, a silkscreen item and a via are drawn again at the new place with the same id; a zone is moved by the zone editor with its cutouts and its fill is dropped (fill it again). The tracks that are not selected do not follow a component: select the net first to carry the copper along. Up is positive.
* `delete_selection` removes every selected object (a component with the nets of its pads; a zone with its properties and fill).
* `align_selection` (`mode`) lines the extents up with the box that holds them all: `left`, `right`, `top` (the largest y) and `bottom` (the smallest y) put the matching edge of each object on the matching edge of the group, `center_x` and `center_y` put the centres on the centre of the group to within a nanometre. `distribute_x` and `distribute_y` (three objects or more) leave the first and the last by centre where they are and spread the others so that the gaps between extents are equal, to within a nanometre.
* `move_items` (`moves`: a list of `{"item": ..., "dx_nm": ..., "dy_nm": ...}`) and `delete_items` (`items`) are the same operations on objects that are named, which the first three are made of.

A locked component refuses the whole operation (`PHOENIX-BEDIT-006`), an empty selection is `PHOENIX-BEDIT-009`, an object the board does not have is `PHOENIX-BEDIT-010`, and fewer than two objects to align, or fewer than three to distribute, is `PHOENIX-BEDIT-011`. An example of a file of operations:

```json
[
  {"op": "select", "steps": [{"select": "net", "net": "<net id>"}]},
  {"op": "move_selection", "dx_nm": 1000000, "dy_nm": 0, "snap": false},
  {"op": "align_selection", "mode": "left"},
  {"op": "delete_selection"}
]
```

The window offers it too (`board_select` of the viewer crate, see *The window*), keeping the set of what a click picks (components, tracks and vias) and joining it with the zones and silkscreen items that a rectangle or a net takes, so that nothing of the window that works with the picked set changes. The window has been neither seen on a screen nor used with a mouse.

## The state without a screen

`eh3d-phoenix-boardedit` holds what the window shows and does:

* **Via layers:** with `via_pair` lines in `config/boardedit.cfg`, the via tool offers a through via and each listed pair that the board has.
* **Tools:** select, place, route, via, delete, tune, test point, dimension and arc (the arc tool bends an edge of the outline or of an opening into an arc through the pointer: a click takes the edge, a second click makes the arc by the operation `outline_arc`, a click with the shift key on an arc makes it straight, `docs/OUTLINE_ARCS.md`; the dimension tool takes the kind from the panel (aligned, horizontal, vertical, radius, diameter or angle) and one click for each point: the two points measured and a point of the dimension line, for a radius the centre, a point of the circle and the end of the leader, for a diameter its two ends and the end of the leader, and for an angle the vertex, a point on each ray and a point of the arc; the points in progress are drawn, the dimension goes on the first documentation layer of the board with the sizes of `dimension_text_height_nm` and `dimension_stroke_nm`, and a board without a documentation layer or points that measure nothing are refused and change nothing; with the tool chosen the window also draws the dimensions already there and the dimension in progress as the pointer would leave it, and shift and a click take a point of a dimension that is placed, the next click puts it down and another kind chosen in the panel changes it, each as one step that undo takes back, and the delete tool removes the dimension that has a point under the click when it finds no other object there; the button *Edit dimension* of the panel turns on a mode in which a click without shift takes the point of a placed dimension, the next click puts it down and no new dimension is started, with `EditState::set_dimension_edit_mode` in the library) and (a click on a pad marks it as a test point, a second click takes the mark off; one step each, and a click where there is no pad is refused). The route starts on a pad, a track or a via (the net comes from there, or from the lit net), goes on with a click for each corner and ends on a pad of the same net, on `finish_route`, or is dropped; the corner goes first along x or along y (`corner_horizontal_first`, and the space key), with 45-degree pieces when `diagonal_routes` is on.
* **Grid and snapping:** a point lands on the grid when `snap` is on.
* **Selection:** by a click (shift adds or takes away) or by a rectangle (what lies wholly inside); a via, then a track, then a component is picked, the nearest first.
* **Drag:** the selected components follow the pointer on the grid; `drag_preview` gives the board as it would be, and letting go makes one step in which the tracks on their pads follow.
* **Active layer, lit net and ratsnest:** tracks are drawn on the active copper layer; the lit net is the one of the last thing picked; the ratsnest is the list of connections that the nets of the pads call for and no copper joins yet, so the nets that a transfer from the schematic gave are drawn as lines to route.
* **Turn, mirror, lock and delete** of the selection, and the placing of a footprint with the reference and the value asked for.
* **Mark / unmark test points**: the button marks every pad of the selected components as a test point (`test_point`), or takes the marks off when every one of those pads is marked already; one step, which a lock does not stop. The marks are read by `phoenix testpoints` and by the Gerber X2 function `TestPad` (`docs/TESTPOINTS.md`).

### Settings

`config/boardedit.cfg` is the file of the editor, and the built-in default. The settings file of the viewer is not used for these values because it refuses keys it does not know.

| Key | Default | Meaning |
|---|---|---|
| `grid_nm`, `snap` | 250000, true | The grid and whether points snap to it. |
| `pick_tolerance_nm`, `part_padding_nm` | 300000, 500000 | How near a click picks a track or a via, and the space around the pads that picks a component. |
| `live_drc`, `reject_new_errors` | true, true | The rule check after each operation, and the refusal of an operation that adds a rule error. |
| `local_checks` | true | Judge only the zone that changed after an operation and in a push, with the same findings as the whole board. |
| `advanced_drc` | false | Also run the advanced checks (`docs/DRC_ADVANCED.md`) in that rule check, so that the findings they add or remove are in the report of an operation. |
| `follow_tracks` | true | The tracks on the pads of a component follow it. |
| `diagonal_routes`, `corner_horizontal_first` | true, true | 45-degree pieces, and which way a corner goes. |
| `track_width_nm`, `via_drill_nm`, `via_diameter_nm` | 250000, 300000, 600000 | The width of a track and the size of a via when the net class asks for no other; the rules and the classes raise them. |
| `meander_amplitude_nm`, `meander_max_amplitude_nm`, `meander_pitch_nm` | 1000000, 3000000, 400000 | The amplitude the meanders start with, the largest amplitude and the run of one half period. |
| `length_tolerance_nm`, `meander_candidates` | 100000, 3 | How far from the target the length may end, and how many of the longest straight pieces are tried. |
| `shove_max_depth`, `shove_max_moved`, `shove_margin_nm` | 3, 8, 1000 | How many levels a push may go, the most tracks and vias it may move and the gap added to the clearance of the rules (`docs/SHOVE.md`). |
| `shove_vias`, `shove_walk_around`, `shove_max_via_shift_nm` | true, true, 2000000 | Whether a push moves vias, whether it walks around obstacles and the furthest it moves a via (`docs/SHOVE.md`). |
| `dimension_text_height_nm`, `dimension_stroke_nm` | 1500000, 150000 | The height of the text, which is also the length of the arrow heads, and the width of the lines of a dimension drawn with the dimension tool. |
| `width_step_nm`, `advance_iterations` | 50000, 30 | The step of the actions that make the selected tracks wider or narrower, and how many times the advance of a route halves its search (see below). |
| `arc_min_radius_nm`, `arc_steps_per_quarter`, `arc_margin_nm` | 500000, 8, 1000 | The smallest radius of an arc, the chords of a quarter turn when an arc is checked and the gap added to the clearance of the rules. |
| `drag_drc`, `drag_drc_max_objects` | true, 25000 | Whether the rules are checked while something is dragged, and the largest number of components, tracks, vias and zones of a board that is checked then (a larger one is checked when the drag ends). The limit counts on the check of the zone that changed (`docs/PERFORMANCE.md`); with `local_checks` off or the advanced checks on, lower it. |
| `measure_snap_nm` | 600000 | How far from a pad, a via, an end of a track or a corner a click of the measure still goes to it. |

A line that is not `key = value`, an unknown key or a value out of range is `PHOENIX-BEDIT-001`.

## The command

```text
phoenix boardedit [--rules FILE] [--settings FILE] [--pair-config FILE] [--pairs FILE] [--zones FILE] [--zones-config FILE] [--zones-out FILE] [--poured-out FILE] [--json] [--lang xx] --apply OPERATIONS.json [--out FILE] <board>
```

`--take-outline FILE` takes the outline, cutouts and keep-outs of an outline file (`outline2d`, as JSON or as the copy inside an `.eh3d` project) before the operations, and `--apply` may then be left out (`docs/KEEPOUTS.md`).

The board is an EAGLE `.brd` file or the JSON of the model. The operations are a JSON list, or an object with the list under `ops`:

```json
[
  {"op": "route", "net": "01234567-89ab-7cde-8fed-cba987654321", "layer": "01234567-89ab-7cde-8fed-cba987654322",
   "points": [{"x_nm": 5000000, "y_nm": 14000000}, {"x_nm": 15000000, "y_nm": 20000000}], "shape": "diagonal"},
  {"op": "forced", "with": {"op": "via", "net": "01234567-89ab-7cde-8fed-cba987654321",
   "at": {"x_nm": 20000000, "y_nm": 20000000}}}
]
```

* It is a dry run: the operations are applied in memory, the design rules are checked after each one and the counts and the findings are printed. Nothing is written unless `--out` names a **new** file (`.json` for the model, `.brd` for EAGLE). An input file (the board, the file of operations, the rules and the settings) and a file that exists are never written over (`PHOENIX-BEDIT-003`). What an EAGLE file cannot hold is told as a warning, and the exit code is then 3 when the rules prove no error.
* All or nothing: the first operation that is refused ends the run, names its number and writes nothing (`PHOENIX-BEDIT-004` to `PHOENIX-BEDIT-011`; a file that cannot be read is `PHOENIX-BEDIT-002`).
* `--pair-config` and `--pairs` give the settings and the pairs for the pair operations (`docs/DIFFPAIRS.md`): the settings file (default `config/diffpairs.cfg` when it exists) and a JSON file of pairs.
* `--rules` is the JSON rule file (`docs/RULES.md`); without it an EAGLE board gives its own design rules and any other board is checked only for shorts.
* Exit codes: 0 done and the rules prove no error on the result, 1 done and they prove an error (one that was there before, or one that a forced operation added), (1 too when the input, an operation or the output could not be used), 2 wrong use.

## The window

In a board, the button *Edit board* of the Properties panel starts the editor on the board that is open. The panel then shows the tools, the active layer, what the tool needs (the footprint, the reference and the value; the corner and the 45-degree pieces; the target length), the selection actions (turn, other side, lock, delete), the count of rule errors and of connections still to route, the length of the lit net, the grid, snapping and the rule check; the panel of the problems of the rules keeps the findings. The mouse draws: the left button works the tool, the right or middle button pans, the wheel zooms about the pointer. The keys are V select, P place, T route, I via, D delete, L tune, R turn (shift: back), X other side, K lock, Delete, Enter ends the route, Space the corner, Escape drops the route, the drag or the measure, S changes what a click of the route does, U turns the measure on and off, Ctrl+Z and Ctrl+Y.

The panel of the board mode has a section *Analysis* with nine buttons, *Board statistics*, *Test points*, *Net lengths*, *Bill of materials*, *Dimensions*, *Suppliers and order*, *Nets*, *Mark this state* and *Changes since the mark*: the first seven each make the report of `phoenix stats`, `phoenix testpoints`, `phoenix lengths`, `phoenix bom` (without prices), the list of the dimensions, `phoenix bom --sourcing` or the report of the nets (the counts, the nets with the most pins and the findings of `phoenix nets --lint`, `docs/NETS.md`) on the board as it is now (the last one reads the price file whose path is typed in the field *Price file* under the buttons, with the suppliers, the shipping and the least order of `config/costs.cfg`, and says that a file is needed while the field is empty), with the settings of `config/stats.cfg`, `config/testpoints.cfg`, `config/lengths.cfg`, `config/costs.cfg` and `config/nets.cfg`, and shows it as text in the language of the window until *Close report* is pressed; *Copy report* puts the text on the clipboard. *Mark this state* keeps a copy of the board as it is now (a later press replaces it), and *Changes since the mark* compares the board as it is then with that copy, with the comparison and the settings of `phoenix boarddiff` (`config/boarddiff.cfg`, `docs/BOARDDIFF.md`): the parts, nets, pins, copper, vias, zones and outline that were added, lost or changed, with their codes `PHOENIX-DIFF-<NNN>`; without a mark it says that one must be made first. The reports change nothing in the board. The window of these buttons has never been seen on a screen; the text of the reports is made and tested without it.

After every change the window gives the workspace the board as it is (`Workspace::replace_board`): the findings, the ratsnest and *Save as* work on what was edited, and the file that was read is never written over. The steps of the editor are its own, and while it is on the undo and redo of the window (the Edit menu and the Tasks panel) work on them; the next step of each is written at the top of the drawing and the list of the steps is in the panel, where a click on a line goes to it. The window reads `config/boardedit.cfg` from the folder it is started in when the file is there and good. A box *Pair tool* adds the section of the differential pairs (`docs/DIFFPAIRS.md`), and a box *Zone tool* the one of the copper zones (`docs/BOARD_ZONES.md`). The texts are in the eight languages of the suite (`board_text`, `board_pair_text`, `board_select_text`).

The Edit menu of the window has the actions of the board editor, which can be chosen only while a board is being edited and only when they apply to what is selected: *Tidy tracks* (the nets of the selected tracks, or every net when none is selected), *Join tracks* (two tracks selected), *Snap to grid* (components selected), *Wider tracks* and *Narrower tracks* (tracks selected, by `width_step_nm`) and *Swap pads*, which takes the swap tool: a click on a pad takes it, a click on a second pad swaps their nets as one step that undo reverts, and the hint at the bottom of the drawing says which click is next. The same actions are buttons of the panel of the tools. Under them, a line shows what the rule check said after the last edit: the rule errors before and after and how many findings it added and fixed, in the colour of the outcome (the editor already made this report after every operation; the window did not show it). The choice of what is enabled and what each action does is made in `eh3d-phoenix-boardedit` (`EditState::available_actions`, `EditState::run_action`) and tested without a screen; the window has never been seen on a screen or used with a mouse.

**Advance of a route.** `BoardEdit::advance_route` takes a net, a layer, a start and a target and goes on along the route (the shape with 45-degree pieces, the corner first along x or along y) for as long as it breaks no rule, on a copy of the editor: it returns the corners that are reached and the last clear point of the leg that is blocked, to the nearest nanometre, and whether the whole route is clear. The board is not changed; the person keeps the clear part with a `route` through the points, or goes on with the push tool. A route that is blocked at its start gives only the start.

**Route click.** With the route tool the panel offers three ways, and S goes round them. *Free* puts the corners where the person clicks, and the rules judge the route when it is finished. *Stop at obstacle* draws, as the pointer moves, the way up to the last place that breaks no rule (the advance above) with a ring where it stops, and a click keeps that part. *Push tracks* shows the tracks and vias that would move and where to, and a click lays the track to the pointer as one step that undo reverts; when the push cannot be done the reason is written at the bottom of the drawing. The proposal is computed again only when the pointer reaches another place of the grid.

**Rules while dragging.** While components or a selection are dragged, a line at the top of the drawing says what the rule check would say if they were let go there: the rule errors before and after and how many findings would be added and fixed. The check runs on a copy of the editor, once for each place.

**Measure.** The box *Measure* (or U) gives the clicks to the measure: two points, each of which goes to the centre of a pad or of a via, to the end of a piece of track or to a corner of the outline when one is near, else to the grid when snapping is on. The line at the bottom gives the distance, the differences in x and y, the angle and what the second point went to, in the unit of the settings of the window; the length is a whole number of nanometres.

The logic of these three and of the list of steps is in `eh3d-phoenix-boardedit` (`assist`, `measure`) and in `edit_assist` of the viewer, and is tested without a screen; the window has never been seen on a screen or used with a mouse.

The selection of several objects in the window, with the tool *Select*:

| Gesture or key | What it does |
|---|---|
| Click | Selects the object under the pointer and drops the rest, as before; a click on an object that is selected keeps the selection |
| Click on a silkscreen item or on the border of a zone | Picks it, where no via, track or component is under the pointer (within the pick tolerance; half of the width of a silkscreen line is added); a click inside a pour still begins a rectangle |
| Drag a selected object | A selected component alone (or components only) is dragged as before, its tracks following as the settings say; any other drag of a selected object moves the whole selection, zones and silkscreen items included, by the offset of the pointer rounded to the grid, as one step of the history (`move_selection`), with the box of the selection shown at the place it would take |
| Shift+click or Ctrl+click | Toggles the object under the pointer |
| Drag on an empty place | The rectangle of the tool, as before (what lies inside is added) |
| Shift+drag or Ctrl+drag on an empty place | Adds what lies wholly inside the rectangle, zones and silkscreen items included |
| Alt+drag on an empty place | Adds what lies inside and what the rectangle touches (a track by its centre line) |
| N | Selects every object of the net under the pointer (else of the lit net) and lights it |
| Ctrl+A | Selects every object of the board |
| Ctrl+I | Inverts the selection: what was not selected is, and what was is not |
| Escape | Drops the selection and the rectangle (and what the tool had in progress) |
| Arrows | Move the selection one step of the grid (Shift: ten steps), as one step of the history |
| Delete | Deletes the selection as one step |
| Alt+Left, Right, Up, Down, Alt+C, Alt+M | Line the selection up on the left, right, top or bottom edge, or centre it along x or along y |
| Alt+H, Alt+V | Spread the selection with equal gaps along x or along y (three objects at least) |

The panel has the buttons *Select all*, *Select the net*, *Invert the selection* and *Clear the selection*, the six alignments (two objects at least), the two distributions in a group of their own (three objects at least) and a line with these keys; the keys are also shown when the pointer rests on a button. The moves, the deletion of zones or silkscreen items and the alignments are made with `BoardEdit::apply` (`move_selection`, `delete_selection`, `align_selection`), so each is one step: undo and redo give the same bytes, a locked component refuses the whole operation and the reason is shown with its code. A move by the arrows is exactly the step of the grid even when snapping is off. The status bar of the drawing shows the number of selected objects, the box that holds them (the corners in millimetres) and its width and height; the conversion of gestures into operations, the rounding of a drag to the grid, the pick of a zone border or a silkscreen line, the inversion and the text of the status bar are in `board_select` and are tested without a window. Turning, putting on the other side and locking work on the selected components as before. Zones and silkscreen items are shown as a box around their extent.

## Codes

`PHOENIX-BEDIT-001` to `PHOENIX-BEDIT-011` are in `docs/ERROR_CODES.md`, with their titles in the eight languages in `eh3d-phoenix-boardedit` (`src/codes.rs`). The codes `PHOENIX-PAIR-001` to `PHOENIX-PAIR-011` of the differential pairs are there too (`src/pair_codes.rs`), and so are `PHOENIX-SHOVE-001` to `007` and `PHOENIX-ARC-001` to `003` of the push and the arcs (`src/shove_codes.rs`) and `PHOENIX-BZONE-001` to `011` of the zones (`src/zone_codes.rs`).

## What is not done

The list is in `NOT_YET.md`. In short: no automatic routing, a push and shove (`docs/SHOVE.md`) that never moves a pad, a component or an arc and does not shorten its result, arcs only at corners, meanders only on straight pieces, differential pairs only as far as `docs/DIFFPAIRS.md` says, copper zones only as far as `docs/BOARD_ZONES.md` says and no silkscreen in the editor, no check of the pieces of a drag while it is drawn (the rules run when it is let go), locks that are not saved, and a window that has not been seen on a screen or used with a mouse.
