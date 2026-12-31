# EH3D-PHOENIX-PCB: the library editor

**State: prototype.** Four parts make the editor: the library in memory with its operations, checks, generators and plan (`eh3d-phoenix-libedit`), the commands `phoenix libedit` and `phoenix footprint`, and a library mode of the window of the viewer (`docs/VIEWER.md`). It edits the symbols, footprints and devices of EAGLE libraries (`.lbr`) and the symbols of KiCad libraries (`.kicad_sym`). It has only been tried on libraries written by hand for its tests: no EAGLE has opened a file written here, it has not been run on real libraries, the window has never been seen on a screen, and the dimensions of the footprint generators have not been checked against a standard text or a datasheet.

## What a library is here

A library holds footprints (EAGLE packages), symbols and device sets. The drawing items of a footprint or a symbol are integers: lengths in nanometres and the angle of an arc in micro-degrees. A footprint holds pads (surface-mount with a layer and a roundness, or through-hole with a drill and a shape: round, square, octagon, long or offset), lines and arcs, rectangles, circles, texts and holes; a symbol holds pins (name, electrical type, length, orientation, visibility, swap level), lines, arcs, rectangles, circles and texts. A device set holds gates (a symbol placed in the device) and devices (a footprint and the connection of each pin of each gate to one or more pads).

What the model does not read exactly is kept as the XML it came from and written back as it was: the parts of the file outside the three sections (settings, layers, the description of the library), the attributes of an item that the model does not use, the description of every footprint, symbol and device set, the technologies of a device, and every item that the model does not have (a polygon, a dimension, a frame) or cannot hold at all (a text where a number belongs). The command reports how many items are kept like this; the window draws what it can and does not edit them.

A number with more than six decimals, or with an exponent, does not turn its item into one of those: the model reads it to the nearest millionth (half to even; a length counts in nanometres), so the item is drawn, checked and edited like any other, and its text is kept beside the item. Saving writes that text again for as long as the value is the one that was read, so a file that is read and saved says what it said; a value that was edited is written as the new value. The pad number of a pin is not part of a symbol: as in EAGLE, the connections of each device say which pad each pin reaches, so a pin has a name and the check asks for the connections.

## KiCad symbol libraries

A `.kicad_sym` file (KiCad 6 and later) opens with `phoenix libedit` and in the window like any library. Each symbol gives a symbol of the model (`NAME_1`, `NAME_2`, one per unit, when it has several) and a device set of its name with one gate per unit and the prefix of the reference; the texts `>NAME` and `>VALUE` stand where the Reference and the Value are shown. A derived symbol (`extends`) takes the drawing and pins of its parent. Two pins of one name are told apart as `NAME@2`. All the operations of the editor apply.

Writing (`--out NEW.kicad_sym`, or a name that ends so in the window) never replaces a file, and the text is read back and compared before it is written. A symbol that was not edited is written as the node it came from, with everything the model does not hold. An edited symbol is written again: it keeps its other properties (Footprint, Datasheet and the rest), its second drawing style, and for each pin the number, length, electrical type and graphic style where the edit did not change them. A pin with no number (a new one) takes the pad of its connection, its name when that is a free number, or the next free number, and the command says which. In a symbol that is written again these are lost: the background fill of a shape, Bezier curves and text boxes, and the style and text size of pin names and numbers; an arc is computed again from its angle, to the nanometre.

The same writer turns the symbols of an EAGLE library into a `.kicad_sym` file, with the pad numbers of the connections of its devices; footprints are not written. Saving a KiCad library as `.lbr` does not keep the pin numbers: EAGLE holds them in the connections of a device with a footprint. None of this has been opened in KiCad.

## The operations

An operation is one edit. It is a value that can be written in JSON (`"op"` names it), so the same edit can come from a person in the window or from a file.

| Operation | What it does |
|---|---|
| `create_package`, `create_symbol`, `create_device_set` | Makes an empty footprint, symbol or device set (a device set takes a prefix). |
| `rename_package`, `rename_symbol`, `rename_device_set` | Renames it; the devices that use a footprint and the gates that use a symbol follow. |
| `delete_package`, `delete_symbol`, `delete_device_set` | Deletes it; a footprint that a device uses and a symbol that a gate uses stay (`PHOENIX-LIB-033`). |
| `copy_package`, `copy_symbol`, `copy_device_set` | Makes a copy of a footprint, symbol or device set under a new name (`from` and `to`), with every item, gate, device and connection it holds. The copy of a device set uses the same symbols and footprints as the original; the name must be new (a name in use is refused with `PHOENIX-LIB-022`, as for `create_package`). A change to the copy leaves the original alone. |
| `set_prefix` | Sets the prefix of the references of a device set. |
| `add_item`, `remove_item`, `replace_item`, `move_item` | Adds a drawing item to a footprint or a symbol (at the end, or at a place of the list), removes one, replaces one (this is how a property is edited) or moves one. The item is checked: the right kind for the drawing (no pin in a footprint, no pad in a symbol), values inside the range of the design, sizes above zero, keywords that exist, a rotation written as the file writes it. |
| `move_items`, `copy_items` | Moves several items of a footprint or a symbol by the same shift (`indices` are their places in the list, none twice), or copies them, shifted, to the end of the list of the same or another footprint or symbol (`to`; the kind of the items is checked for the target, so a pad cannot go into a symbol). Both are all or nothing: an item out of the list, a place named twice, an empty list or a shift out of the range of the design refuses the whole operation. A copied pad keeps its name, so copying a pad into its own footprint is a name used twice, which the check reports (`PHOENIX-LIB-003`). |
| `set_items_layer`, `set_items_width` | Puts several items on one layer (lines, arcs, rectangles, circles, texts and surface-mount pads have one) or gives several lines, arcs and circles the same width. All or nothing: an item that has no such property (a through-hole pad, a pin, a hole, an item kept as it came), a place named twice or a value the design does not accept refuses the whole operation. |
| `rotate_items` | Turns several items by `quarters` quarter turns counter-clockwise about (`x`, `y`). A mirrored item, a rectangle with an angle of its own and an item kept as it came are refused. |
| `mirror_items` | Mirrors several items in the line `x = at` (`axis` `vertical`) or `y = at` (`horizontal`). Pins and pads keep pointing the right way, an arc bends the other way, a text moves and keeps its angle. |
| `set_pins` | Gives several pins of a symbol the same `direction`, `length`, `function` or `visible`; a property that is not given stays. |
| `create_box_symbol` | Makes a symbol from the pins of its sides (`left`, `right`, `top`, `bottom`, each a list of `name` and `direction`; the name `-` leaves a place empty): connection points on a 100 mil pitch, a rectangle of lines and the texts `>NAME` and `>VALUE`. |
| `shift_origin` | Moves the origin to a point: every item moves the other way. |
| `set_opening` | Gives a pad an opening of the solder mask or of the paste that is larger or smaller than its copper by an expansion, drawn as a shape on the layer of the openings, and switches the automatic opening of the pad off; without an expansion the opening is removed and the pad is left to the automatic one. A through-hole pad is opened on both sides and has no paste. |
| `add_gate`, `remove_gate` | Adds a gate of a symbol to a device set, or removes it with its connections. |
| `add_device`, `remove_device`, `link_device` | Adds a device (a variant, with a footprint or without), removes it, or links it to another footprint or to none. |
| `connect`, `disconnect`, `auto_connect` | Connects a pin of a gate to a pad (or several, separated by spaces), removes the connection, or connects every pin to the pad of the same name when the footprint has one. |

A device that joins a symbol, a footprint and the pads of its pins in one step is made with `unified_device(library, set, symbol, footprint, prefix)`: it gives the four operations (`create_device_set`, `add_gate` as `G$1`, `add_device`, `auto_connect`) to apply together, so that one undo takes the whole device away, and lists the pins that no pad has the name of and the pads that no pin has the name of; those are left unconnected for the person to connect. Nothing is changed by the call itself. Tried on libraries written by the tests only.

A list of operations is applied all or nothing, on a copy: the first operation that is refused ends the run, names its place and leaves the library as it was. The footprints, symbols and device sets are shared, so a copy of the whole library costs a list of pointers; the history of undo and redo keeps one copy for every step (200 steps by default) and an operation copies only what it touches. The history knows whether the library has changed since it was read or saved.

## The checks

`check_library` goes through the library and reports, in a fixed order (kind, name, code, detail), so the same library always gives the same text and the same JSON:

| Code | Finding |
|---|---|
| `PHOENIX-LIB-001`, `002` | A pin of a symbol without a name, or two pins with one name (error). |
| `PHOENIX-LIB-003` | Two pads of a footprint with one name (error). |
| `PHOENIX-LIB-004` | A surface-mount pad on a layer that is not a copper layer of the settings, or without a size, or a through-hole pad without a drill (error). |
| `PHOENIX-LIB-005` | A drill larger than its pad (error). |
| `PHOENIX-LIB-006` | Silkscreen, line or arc or circle, drawn over the copper of a pad, with the clearance of the settings (warning). |
| `PHOENIX-LIB-007` | A pin of the symbol of a gate that reaches no pad in a device that has a footprint (warning). |
| `PHOENIX-LIB-008`, `009`, `010` | A connection to a gate, pin or pad that does not exist; a device with a footprint that the library does not have; a gate with a symbol that it does not have (error). |
| `PHOENIX-LIB-011` | A footprint whose origin is not inside the box of its pads, within a tolerance, or that has no pads (warning). |
| `PHOENIX-LIB-012` | A footprint without the texts `>NAME` or `>VALUE` (warning). |
| `PHOENIX-LIB-013`, `014` | A device set without gates or devices, or without a prefix (warning). |
| `PHOENIX-LIB-015`, `016` | A pin whose connection point is not on `pin_grid_nm` (50 mil), or two pins at one point (warning). |
| `PHOENIX-LIB-017` | A pad named by the connections of two pins of a device (error). |
| `PHOENIX-LIB-018` | A pad of the footprint of a connected device that no pin reaches (warning). |

The silkscreen is measured against the copper of each pad (a rectangle for a square, long or surface-mount pad, a disc for a round one, the disc that holds a pad turned by an angle that is not a quarter of a turn), less half the width of the line. The titles of the codes exist in the eight languages of the suite, with European Portuguese; the table is in `docs/ERROR_CODES.md`.

## Saving

An edited library is saved as a new file and never over an old one. Before anything is written the library is written to text, read back and compared item by item, and written again: the second text must be the first one (`PHOENIX-LIB-026` when it is not, and nothing is written). A file that exists is never replaced, which includes the file the library came from; a copy of the original, named by the first digits of its SHA-256, is kept next to the new file (`PHOENIX-LIB-032` when it cannot be made). After writing, the file is read from the disk and compared once more. The text is the same for the same library: attributes in a fixed order, no date, no name of a user or a computer.

## Footprint generators

`phoenix footprint` and the window make a footprint from parameters: `chip` (sizes 0201 to 2512), `soic` (narrow and wide), `tssop` (4.4 and 6.1 mm), `qfn` (with an optional exposed pad), `qfp`, `dip` (narrow, wide or a distance) and `header` (one row or two). The land of a lead follows the method of IPC-7351B (Generic Requirements for Surface Mount Design and Land Pattern Standard): with the overall length of the part `L`, the length of a terminal or the foot of a lead `T` and the width of a lead `W`, each with its tolerance, the fabrication tolerance `F` and the placement tolerance `P`,

* `Zmax = Lmin + 2 Jt + sqrt(CL^2 + F^2 + P^2)` (the outer edge of the land),
* `Gmin = Smax - 2 Jh - sqrt(CS^2 + F^2 + P^2)` (the inner edge), with `Smax = Lmax - 2 Tmin` and `CS` the root of `CL^2 + 2 CT^2`,
* `Xmax = Wmin + 2 Js + sqrt(CW^2 + F^2 + P^2)` (the width),

where `Jt`, `Jh` and `Js` are the fillet goals of the toe, the heel and the side and `CL`, `CT`, `CW` the ranges of the tolerances. The land is `(Zmax - Gmin) / 2` long, its centre is `(Zmax + Gmin) / 4` from the axis and its width is `Xmax`; all three are rounded to the grid of the file. The footprint also gets silkscreen kept away from the copper by a gap, a dot at the first pad, an assembly outline (layer 51), a courtyard (layer 39) and the texts of name and value; pads are numbered as the packages usually are (down the left column and up the right one for two rows; left, bottom, right and top for four sides).

Every dimension, tolerance and fillet goal is a value of `config/footprints.cfg`, per family and variant. **The file says that its values are a prototype**: the component dimensions and tolerances were entered by hand from the usual outline drawings of each package, and neither they nor the fillet goals have been checked against the text of the standard or against the datasheet of any part. Compare every footprint with the datasheet of the part before a board is made. A generated footprint passes the checks of the library (a test runs them on every family).

## Comparing two libraries

The command `phoenix libedit --compare NEW.lbr OLD.lbr` runs it: it reads both libraries (with the limits of the settings), prints the footprints that only the new library has, the ones that only the old one has, the ones both have with other pads (each with its differences) and the number of the ones with the same pads, and a last line that says whether the libraries are the same. The exit code is 1 when they differ or a library cannot be read and 2 when `--apply`, `--plan` or `--out` is given with it; nothing is written and neither library changes. A shift or a change of size of no more than `compare_tolerance_nm` of `config/libedit.cfg` (0 by default) is not a difference. `--lang` writes the words in the eight languages of the suite (the differences of the pads are sentences in English), and `--json` prints the format `phoenix-libcompare/1` with the names escaped and the keys in a fixed order, the same bytes for the same libraries; the library functions are `compare_text` and `compare_json`.

The library function `compare_libraries` matches the footprints of two libraries by name and lists, in alphabetical order, the footprints that only the new library has, the ones that only the old one has, and for the footprints both have the differences of their pads: a pad that only one has, a pad that moved, a pad of another size, another kind (through-hole or surface-mount), another drill or another copper layer, another shape, turn (as far as the shape shows it) or roundness of the corners, or another automatic opening of the solder mask or of the paste, each as a sentence with the name of the pad and the figures in nanometres. A shift or a change of no more than the tolerance given (a negative one is read as zero) is not a difference; a pad name used twice in a footprint is compared by its first pad and noted. Of a footprint only the pads are compared, not its other drawing items. Symbols are matched by name and compared by their pins (place, rotation, type, length, function), and device sets by prefix, gates, devices and connections; these sections appear in the report only when something differs. The arithmetic is on the integer nanometres of the model, so the answer is exact and the same every time, and neither library is changed.

## Replacing an item by its master

The sanitizer (`docs/SANITIZER.md`) writes a plan: for each group of duplicates, the item to keep and the items it would replace. `phoenix libedit --plan` and the window read that plan for one library and list the steps that would replace its footprints and symbols by the master candidate. Nothing is replaced by reading the plan (`phoenix sanitize --apply`, `docs/SANITIZER.md`, applies a plan to a copy of a whole folder of libraries with a confirmation code). A step is made only when the person confirms it, and then only if the replacement cannot move a part: the pads (or pins) of the master must be named as those of the item it replaces, a step that needs a turn, a mirror or a shift is left out, and device sets are not replaced. The replacement keeps the name, so the devices that use the item keep working, and it is one step that can be undone. The command never makes a step.

## The commands

```
phoenix libedit [--apply OPERATIONS.json] [--symbol NAME=PINS.csv]...
                [--device SET=SYMBOL:FOOTPRINT[:PREFIX]]... [--plan SANITIZER.plan.json]
                [--out NEW.lbr] [--config FILE] [--json] [--lang xx] <library.lbr>
phoenix libedit --pin-table SET <library.lbr>
phoenix footprint <family> [--param NAME=VALUE ...] [--config FILE] [--into LIBRARY.lbr]
                  [--out NEW.lbr] [--json] [--lang xx]
```

`--symbol` reads a CSV with one pin on each line, `name,side,direction` (the side is `left`, `right`, `top` or `bottom`; the direction is `io` when it is not given). `--device` is made after the operations of `--apply` and the symbols of `--symbol`, so it can use them. `--pin-table` prints the columns `device,gate,pin,direction,pad`.

Both are a dry run unless `--out` names a new file: they read, apply, check and report, and write nothing. `--apply` reads a JSON list of operations (or an object with the list under `operations`). `--into` starts a footprint from a copy of a library and refuses a name that is taken. The exit code is 0 when the check finds no error, 1 when it does or the input, an operation or the output could not be used, and 2 for wrong use.

## The window

The library mode opens with a `.lbr` file, XML or binary of versions 3 to 5, or a `.kicad_sym` file (typed in the path box, dropped on the window or given on the command line) or with the button *Library editor*, which starts an empty library. The left panel lists the footprints, symbols and device sets, makes, renames and deletes them, holds the tools, the grid and the snap, the generator, the plan and the saving as a new file. The canvas draws the footprint or the symbol with a grid of the size of the settings (50 µm for footprints, 50 mil for symbols), the origin, the layers in colours and the names of the pads; it zooms with the wheel, pans with a drag and snaps the points to the grid. The tools are: select and drag, surface-mount pad, through-hole pad, hole, line, arc, circle, text, pin and measure. The right panel edits the properties of the item selected (name, position, size, drill, shape, layer, rotation, roundness, the angle of an arc, the type and the length of a pin), sets the openings of a pad and moves the origin to the cursor, edits a device set (prefix, gates, variants, the footprint of a variant and the pad of each pin) and lists the findings of the check, each with a button that goes to its place. Delete, `R` (turn), `Esc`, undo and redo have keys. The check runs again after each edit while the library has up to a number of items given in the settings; above it, the button runs it. The texts are in the eight languages of the suite.

**Several items.** A click with the shift key adds the item under the pointer to the selection (or takes it out), a drag with the shift key that starts where there is no item draws a rectangle and adds what it takes to the selection (drawn from left to right it takes the items that lie wholly inside, from right to left every item that touches it; an item that has no place is never taken; Escape drops a rectangle being drawn, and a plain drag still pans the drawing), and *Select all* selects every item of the footprint or the symbol. With more than one item selected the right panel shows the group: a shift in x and y with the buttons *Move* and *Copy* (the copies are selected), *Delete*, the layer and the line width; each is one step of the history and is all or nothing (`MoveItems`, `CopyItems`, `SetItemsLayer`, `SetItemsWidth`, and the removals in one batch), so a width asked for a pad, or a layer for a pin, refuses the whole change with its code. Dragging one of the items selected moves all of them, and the Delete key deletes all. The logic is in `LibrarySession` (`selection`, `toggle`, `click_add`, `select_all`, `move_selection`, `copy_selection`, `set_selection_layer`, `set_selection_width`, `delete_selection`) and is tested without a screen.

## Settings

`config/libedit.cfg` holds the limits of the file that is read (size, depth, elements and the memory it may take, `xml_max_memory_mb`, 256 MiB by default), the length of the history, the tolerance of the origin and the clearance of the silkscreen, the layers that count, whether the texts of name and value are asked for, the grids and the snap, the distance of a click, the expansions of the openings, what the tools make (the size of a new pad, the width of a new line, the height of a text, the length of a pin) and the limit of the automatic check. `config/footprints.cfg` holds the values of the generators. Both are plain `key = value` text; an unknown key or a value out of range is refused with its line number (`PHOENIX-LIB-029`).

## Codes

The codes are `PHOENIX-LIB-<NNN>`: 001 to 014 are the findings above and 020 to 033 are errors of reading, editing, saving and generating. The titles are in `docs/ERROR_CODES.md` and, in the eight languages, in the crate.

## What is not done

* Binary libraries of versions 3 to 5 are read (`EAGLE_BINARY.md`), by the command, by the window and as the masters of a plan, and never written: saving makes a new XML library, and the window lists what was not read as it is under *Reading of the binary file*. A file written here has not been opened in EAGLE.
* Polygons, dimensions, frames and the other items the model does not read are kept but cannot be edited or drawn.
* Mirrored items and rectangles with an angle of their own are not turned by `rotate_items`, and a property of several items at once is set for pins, layers and line widths only.
* The expansion of a mask or paste opening is a shape drawn on the layer of the openings; the rules for the openings of a board are not applied.
* Footprints with different land rules by density level, and the families not listed above, are not generated; the dimensions are not verified.
* Replacing a device set by its master, and relinking boards and schematics to the replaced items, are not written: a plan changes one library, and the check that no placed part moves needs the boards.
* The window has never been seen on a screen or used with a mouse, and the time of an edit on a library of thousands of items was not measured.
