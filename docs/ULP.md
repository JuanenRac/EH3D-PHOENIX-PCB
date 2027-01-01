# EH3D-PHOENIX-PCB: the user programs of the reference tool

The crate `eh3d-phoenix-ulp` and the command `phoenix ulp` read the user programs of the reference tool (files with the extension `.ulp`: reports, bills of materials, exports and batch edits), say what each one uses and whether the list of allowed names covers it, and run the part of them that only computes and reads. This is the first three steps of the plan of `docs/adr/0011-ulp-interpreter-for-the-owner-list.md`: the compatibility report, the reader and the evaluator. The fourth step, the sandbox, is written as a child process (`phoenix ulp run --sandbox`, see "The sandbox"); the operating system puts limits on that process, but **its rights are not lowered with a restricted token**: see "What is not written". A fifth, off by default, lets a program hand script commands to the command as one reversible step: see "Design changes as a reversible step".

**State: prototype.** It has been tried on small programs written for the tests and for `examples/ulp/`, on a board and a schematic built by the tests, and on text made by generators with a fixed seed. No program of a third party was used, none has been compared with the original tool, and the list of allowed names is a first list that waits for the programs that are really used.

```
phoenix ulp check  [--config FILE] [--json] [--lang CODE] <program>...
phoenix ulp report [--config FILE] [--support FILE] [--json] [--lang CODE] <program>...
phoenix ulp run    [--config FILE] [--board FILE] [--schematic FILE] [--expect FILE] [--lang CODE] <program>
phoenix ulp undo   --board FILE --undo FILE --design-out FILE
```

`check` and `report` read files and write nothing. `check` reads each program and lists what is wrong with its shape; the exit code is 0 when every program was read without a problem, 1 when some has one or a file could not be used, and 2 for wrong use. `report` says what each program uses and what the list says about it; the exit code is 0 when every program is covered, 1 when some is partly or not covered, and 2 as above. `--json` prints the result with its keys in a fixed order, the same for the same program; `--lang` chooses one of the eight languages of the suite for the words and the titles of the codes.

`run` runs one program and prints what the program prints (and nothing else) to the standard output. The design is given with `--board` (the JSON of the model, an EAGLE `.brd` or a KiCad `.kicad_pcb`) and `--schematic` (the JSON of the model or an EAGLE `.sch`). The exit code is 0 when the program ran and, with `--expect FILE`, its output is the one in the file (the line ends of the file are normalised); 1 when the verification did not pass, that is, the output differs (`PHOENIX-ULP-041`) or the program ended with `exit(n)` and a number other than zero, and when it could not be run: a file that cannot be read, a program with problems of reading (`PHOENIX-ULP-039`), an error of the run or a limit. A run that ends in an error prints nothing to the standard output, so a partial result is never taken for a result.

## The reader

The reader is a lexer and a parser of the shape of a program: directives (`#include`, `#usage`, `#require`), declarations of `char`, `int`, `real`, `string` and the types of the objects of the design (names that start with `UL_`), functions the program defines, the statements `if`, `for`, `while`, `do`, `switch`, `case`, `default`, `break`, `continue`, `return` and blocks, expressions with the operators of C, member access, indexes and calls, and the statements that a call opens with a block (a walk over the objects of the design, an output file, a dialog and its layouts). A mistake is a problem with its line and column and the reading goes on from the next `;` or `}`, so one run shows several problems. The reader keeps what it could read and drops the part with the problem.

It is bounded, and every bound is a line of `config/ulp.cfg`:

| Key | Default | What it bounds |
|---|---|---|
| `max_source_bytes` | 1048576 | the size of a program; a larger one is refused before it is looked at |
| `max_tokens` | 200000 | the tokens of a program |
| `max_depth` | 100 | the nesting of blocks, parentheses and expressions; the reader calls itself once for each level (the chains of operators, members, indexes and calls may be eight times as long) |
| `max_statements` | 50000 | the statements, with declarations and functions |
| `max_string_chars` | 65536 | a text in quotes |
| `max_name_chars` | 128 | a name |
| `max_problems` | 50 | the problems kept for a program; the rest are counted |

A program that goes beyond the size, the tokens, the nesting or the statements is an error and nothing of it is kept. A file that is not valid UTF-8 is read with the letters that cannot be read replaced, because old programs are often not UTF-8 and only their comments hold such letters.

## The report

For each program the report gives its size, its SHA-256, the number of statements and functions, what it uses, the problems of the reading, a note for each name that needs one, a verdict, and whether the evaluator can run the program.

What a program uses is listed by kind and name, with how many times and the line of the first time: the directives, the kinds of statement, the types, the functions it calls, the members of objects it reads (`E.name`, `B.elements(E)`) and the named values it names (`UL_WIRE`, `PI`, `argv`). A name the program defines itself (a function, a variable, a parameter, the variable of a walk) is not a use of the language.

The list of names is the data file `config/ulp_support.cfg`, one `kind name status` for each line, and `--support FILE` reads another. A name that ends in `*` stands for every name that starts with the rest, and an exact name wins over one with a star. The status is one of four:

| Status | Meaning | Note |
|---|---|---|
| `allowed` | read access to the model and pure computation | none |
| `limited` | allowed inside the limits of the sandbox: a private folder for the files, a size limit, no command of the operating system | `PHOENIX-ULP-022` |
| `pending` | not decided or not written yet | `PHOENIX-ULP-021` |
| `denied` | the sandbox never lets it through | `PHOENIX-ULP-020` |

A name that the list does not know has the note `PHOENIX-ULP-019`.

The verdict follows from the names and from the reading:

* **covered**: the program was read without a problem and every name it uses is allowed or limited;
* **partly covered**: the program was read, no name is denied, and some name is pending or not on the list;
* **not covered**: a name is denied (running a command of the operating system is), or the program could not be read, or a limit stopped the reading.

The verdict says what the list would let through. Whether the evaluator runs each name is said apart, because a name can be allowed by the list and not be written in the evaluator (the sort, the lookup) and a name that is `limited` (a file) is refused by the evaluator unless a folder for files is set. In the JSON: `"evaluator": "read_only"`, `"sandbox": "not_written"`, `"ran": false` (the report never runs a program), `"runnable"` (true when the program was read without a problem and every name it uses is one that the evaluator runs; it does not say that the run will end well), `"not_run"` (the names the evaluator does not run) and `"runs"` in each use. The text of the report says the same in the eight languages. No document of this repository claims that the language as a whole is supported.

## The evaluator

`phoenix ulp run` reads the program (a program with any problem of reading is not run, `PHOENIX-ULP-039`) and evaluates it on a thread with a stack made for the depth that the settings allow. It runs:

* **Values and types:** `int` and `char` (a 64-bit whole number; an overflow is an error, `PHOENIX-ULP-031`), `real` (never infinite and never not-a-number: a result that would be is an error), `string`, arrays of these that grow when an element beyond the end is written, and handles on the objects of the design. An assignment converts to the declared type (a real to an int truncates; a text is never converted to a number or the other way round).
* **Expressions:** a condition is a number other than zero or a text that is not empty; the operators of C (arithmetic, comparison, `&&` and `||` that stop early, bit operators, shifts, `?:`, the comma, `++` and `--` before and after, the assignments `=`, `+=`, `-=` and the like), a text joined with `+` (to a text or to the code of a character), the index of an array and of a text (the character), the member of an object.
* **Statements:** declarations, blocks, `if`, `for`, `while`, `do`, `switch` with `case` and `default`, `break`, `continue`, `return`, and the functions the program defines (they may call themselves; an array is passed as a copy; a variable declared outside any function is seen by all of them).
* **Walks over the design, read only:** `board(B)` and `schematic(S)` bind a variable to the design that `--board` and `--schematic` gave (`PHOENIX-ULP-036` when it was not given), and `X.walk(V)` runs its block for each object. `break` and `continue` work inside a walk. The objects, their walks and their members:

| Object | Walks | Members |
|---|---|---|
| board | `elements`, `signals`, `layers`, `wires`, `vias`, `polygons`, `packages` | `name` |
| element (a placed part) | `pads` (placed) | `name` (the reference), `value`, `package` (a package), `x`, `y`, `angle` (degrees), `mirror` (1 on the bottom side) |
| package (a footprint) | `pads` (relative to its origin) | `name` |
| pad | | `name` (the number), `x`, `y`, `shape` (`circle`, `rect` or `oblong`), `diameter` (a circle; 0 otherwise), `width`, `height`, `drill`, `signal` (the net of a placed pad; an empty text if none) |
| signal (a net) | `wires`, `vias`, `polygons` | `name` |
| layer | | `name`, `number` (the number of the standard layer, as `LAYER_*`: copper is 1 on the top, 16 on the bottom and from 2 on inside in the order of the stack-up; outline 20, silkscreen 21 and 22, solder mask 29 and 30, paste 31 and 32, documentation 48, 51 and 52; a layer without a side counts as of the top) |
| wire (a piece of a track) | | `x1`, `y1`, `x2`, `y2`, `width`, `layer` (its number), `signal`, `length` (the straight distance between its ends) |
| via | | `x`, `y`, `drill`, `diameter`, `signal` |
| polygon (a zone) | `vertices` | `layer`, `signal`, `area` (a real number in square nanometres, from the outline) |
| vertex | | `x`, `y` |
| schematic | `parts`, `nets`, `sheets` | `name` |
| part | | `name` (the reference), `value` |
| net of the schematic | | `name` |
| sheet | | `name`, `number`, `width`, `height` |
| instance | | `name`, `value`, `x`, `y`, `angle`, `part`, `sheet` (the placed parts, with `S.instances(I)`, `H.instances(I)` of a sheet and `P.instances(I)`) |
| text | | `value`, `x`, `y`, `size`, `angle`, `layer`, `ratio`, `mirrored` (the texts of the silkscreen, `B.texts(T)`) |
| hole | | `x`, `y`, `drill`, `diameter`, `radius`, `name` (the unplated pads, `B.holes(H)`, `E.holes(H)`, `K.holes(H)`) |
| library | | `name`; `library(L) { L.packages(K) { ... } }` goes over the packages of the board |

The schematic and the library, read only (the model keeps one device for each part, so the library is made from it):

| Object | Walks | Members |
|---|---|---|
| part, instance | | `device` (the device of the part) |
| device | `gates(G)` | `name` (the name of the symbol), `package` |
| gate | | `name` (`G$1`), `symbol`, `x`, `y` (where the part is placed, 0 when it is not) |
| symbol | `pins(N)` | `name` |
| pin of a symbol | | `name` (the number), `x`, `y`, `direction` (the number of `PIN_DIRECTION_*`), `contact` (the pad of the package of the part with the number of the pin, on the element with the same reference when there is one) |
| net of the schematic | `segments(G)` | `name`; the model keeps the pins of a net and not its drawing in pieces, so a net has one segment with all its pins |
| segment | `pinrefs(R)` | |
| pin reference | | `part`, `pin`, `instance` |
| signal of the board | `contactrefs(C)` | `C.element`, `C.contact` (the pads on the net) |
| board | `circles(C)`, `rectangles(R)` | circle: `x`, `y`, `radius`, `width`, `layer`; rectangle: `x1`, `y1`, `x2`, `y2`, `width`, `angle` (0), `layer` |
| board | | `area`: `x1`, `y1`, `x2`, `y2`, the box around the outline (all 0 without one) |
| via | | `start`, `end` (the numbers of its first and last layer) |
| part | | `deviceset` (the device again); of a device, `prefix` (the letters of the designator before its number) |
| library | `symbols(Y)` | the symbols of the schematic |
| segment | `labels(L)` | the labels that name its net: `x`, `y`, `sheet`, `text.value` |
| board, schematic | | `grid`: `unit`, `distance`, `altunit`, `altdistance`, `style`, `dots`, `multiple` |
| wire | | `dx`, `dy` (the run from the start to the end), `arc` (the piece itself: its `xc`, `yc`, `radius`, `angle1`, `angle2`) |
| pad | | `shape` (the number of `PAD_SHAPE_ROUND` for a circle, `PAD_SHAPE_SQUARE` for a rectangle and `PAD_SHAPE_LONG` for an oblong pad), `element` (of a placed pad) |

The board model has no circles and no rectangles, so `circles` and `rectangles` recognise them by their shape in the silkscreen: a stroke of two half turns that close on each other is a circle, and a stroke of four straight pieces along the axes that close is a rectangle. The model has no grid either: `grid.unit` and `grid.distance` answer the keys `grid_unit` and `grid_distance_nm` of `config/ulp.cfg` (a millimetre by default), the same for the board and for the schematic.

**Named values:** `PAD_SHAPE_*`, `GRID_UNIT_*`, `GRID_STYLE_*`, `PIN_DIRECTION_*`, `PIN_LENGTH_*`, `VIA_SHAPE_*`, `FONT_*`, `WIRE_STYLE_*`, `CAP_*`, `POLYGON_POUR_*`, `PIN_FUNCTION_FLAG_*`, `PIN_VISIBLE_FLAG_*` and the numbers of the standard layers (`LAYER_TOP` is 1, `LAYER_BOTTOM` 16, `LAYER_DIMENSION` 20 and so on) have the numbers that the published description of the language gives; the table is in `constants.rs` of the crate and a test keeps it free of repeated names.

`E.contacts(C)` and `K.contacts(C)` go over every pad of an element or a package (`C.pad` and `C.smd` are the pad itself), `smds(P)` over the pads without a drill, and a piece of track that is an arc has `xc`, `yc` and `radius` (0 for a straight piece).

A length is a nanometre (the unit of the model) and an angle is a real number of degrees. The place of a placed pad is the origin of its part plus the place of the pad (its x mirrored on the bottom side) turned by the angle of the part; a turn by a multiple of a quarter is exact and any other uses the sine and the cosine of the machine, rounded to the nanometre. The objects are visited in the order of the model (by identity), so the same design gives the same order every time.

* **Built-in functions, pure:** `abs`, `acos`, `asin`, `atan`, `ceil`, `cos`, `exp`, `floor`, `frac`, `log`, `log10`, `max`, `min`, `pow`, `round`, `sin`, `sqrt`, `tan`, `trunc` (angles in radians; `ceil`, `floor`, `round` and `trunc` give a whole number, rounding half away from zero); `u2mm`, `u2mic`, `u2mil`, `u2inch` and `mm2u`, `mic2u`, `mil2u`, `inch2u` (from and to nanometres); `strlen`, `strlwr`, `strupr` (they return a new text), `strstr`, `strrstr`, `strchr`, `strrchr` (the place in characters, -1 when it is not found; a third argument says where the search starts, counted from the end when it is negative), `strsub`, `strjoin`, `strtod`, `strtol`, `strsplit` (fills an array of texts, returns how many), `sprintf` (writes its first argument, a text variable, and returns the length); `filedir`, `filename`, `fileext`, `filesetext` (text operations on a name, they touch no file). The constants `PI`, `INT_MAX`, `INT_MIN`, `CHAR_MAX`, `CHAR_MIN`, `REAL_MAX`, `REAL_MIN`, `REAL_EPSILON` and `EOF`.
* **The output:** `printf` formats like the C library for `%d %i %u %c %s %f %F %e %E %g %G %x %X %o` and `%%`, with the flags `- + space 0 #`, a width and a precision, and collects the text in memory; nothing is written until the run ends well. `exit(n)` ends the run with the number `n`.
* **More of the language:** `sort(n, array[])` orders the first `n` elements of the array; `sort(n, index[], key[], ...)` leaves the keys as they are and fills `index`, an array of `int`, with their places in order, each later key deciding what the earlier ones leave equal. The order is ascending and keeps that of equal elements (numbers as numbers, an array declared `numeric` as numbers, any other array of texts by its bytes), and a count beyond the end of an array is an error; `lookup(array, key, field[, separator])` finds the first text of the array whose first field is the key and answers its field (the separator, a text or one character, is a tab when left out; an empty text when nothing matches); `isalnum`, `isalpha`, `isdigit`, `isspace`, `isupper`, `islower`, `ispunct`, `isxdigit`, `isgraph`, `isprint`, `iscntrl`, `tolower` and `toupper` work on the code of an ASCII character; `int(x)`, `real(x)`, `char(x)` and `string(x)` convert; `sheet(S) { ... }` goes over the sheets of the schematic; `xmlelement`, `xmlattribute` and `xmltext` read one element of an XML text, and `xmlelements`, `xmlattributes` and `xmltags` fill an array, with the element addressed by the names from the root (`eagle/drawing/layers`; a text that is not XML is `PHOENIX-ULP-037`, and it is read with at most 64 levels and 100000 elements); `dlgFileOpen`, `dlgFileSave` and `dlgDirectory` answer an empty text, the choice cancelled; `EXIT_SUCCESS` and `EXIT_FAILURE` are 0 and 1, and `EAGLE_VERSION`, `EAGLE_RELEASE` and `EAGLE_SIGNATURE` name the level of the language that the evaluator follows (9 and 5), not a claim of equivalence; `angle1` and `angle2` of an arc are in degrees.
* **Shapes the reader accepts because real programs write them:** several texts one after the other in `#usage`; `f(void)`; `enum [Name] { A, B = 5, C };` (whole numbers, read as variables of type `int`); `numeric` before an array of texts; a walk, a layout or a control followed by a single statement instead of a block; a backslash before a character that is no escape stands for that character, and at the end of a line it joins the text to the next line; the end-of-file mark (code 26) is a blank.
* **Files, in one folder:** `file_dir` in `config/ulp.cfg` (or `--dir FOLDER`) names the one folder where a run may read and write; empty means no file is opened. A program names files with relative names inside it: an absolute name, a drive, `..`, a folder that does not exist and a link are refused (`PHOENIX-ULP-034`). `output(name[, mode]) { ... }` collects what `printf` prints inside the block (modes `w`, `wt`, `wb` replace; `a`, `at`, `ab` append) and writes the file only when the block ends without an error (also when it ends with `exit`); the blocks do not nest; `fileerror()` is 0 or 1 for the last file. `fileread(text, name)` reads a whole file into a text and returns its length; `fileread(array, name)` fills an array of texts with the lines (line ends removed) and returns how many; `fileglob(array, pattern)` lists the names that match (`*` and `?`, one level of folder in the pattern) in sorted order; `filesize(name)` and `filetime(name)` answer -1 for a file that is not there. Limits: `max_file_bytes` (a file written or read, `PHOENIX-ULP-028` or `-026`) and `max_files` (files opened in a run, `PHOENIX-ULP-026`).
* **Other files of the folder:** `#include "name.ulp"` (or `<name.ulp>`) reads the named file of the folder of `file_dir`, with the same refusals as every file of a run, and puts its functions and statements before those of the program that names it; each file is taken once, so files that name each other end. How deep they may go is `max_include_depth`, how many `max_files`, and their bytes together `max_source_bytes`. A file with problems of reading stops the run (`PHOENIX-ULP-039`). The line of an error is that of the file the statement came from. The compatibility report reads the named program only, not the files it includes.
* **Patterns:** `strxstr(text, pattern[, index[, length]])` gives the character where the first match at or after the index starts (-1 when there is none) and puts its length in the variable. A pattern has characters, `.`, `[...]` and `[^...]` with ranges, `\d \w \s` (and the capitals for their opposites), `^`, `$`, groups, `|`, `*`, `+` and `?`; of the matches that start first the longest is the answer. Counted repetitions and back references are `PHOENIX-ULP-035`. The search never goes back, and its work counts as steps of the run. `country()` is `US`, as `language()` is `en`.
* **Arguments and clock:** `argc` and `argv[]` are the program name and the arguments after `--` of the command. `time()` is the clock of the machine, or the one given with `--time SECONDS` (then the output is the same every time, which is the only way two runs of one program can differ); `t2string(time[, format])` formats with the codes `d dd ddd dddd M MM MMM MMMM yy yyyy h hh H HH m mm s ss AP ap` and text between single quotes, and `t2year`, `t2month`, `t2day`, `t2hour`, `t2minute`, `t2second`, `t2dayofweek` (0 is Sunday) read a time, all in UTC; `status` does nothing and `language()` is `en`.
* **Dialogs without a window:** `dlgDialog(title) { ... }` runs its layout (`dlgHBoxLayout`, `dlgVBoxLayout`, `dlgGridLayout`, `dlgGroup`, `dlgTabWidget`, `dlgTabPage`, `dlgCell`) and its controls (`dlgLabel`, `dlgStringEdit`, `dlgIntEdit`, `dlgRealEdit`, `dlgTextEdit`, `dlgTextView`, `dlgCheckBox`, `dlgRadioButton`, `dlgComboBox`, `dlgListBox`, `dlgListView`, `dlgPushButton`, `dlgSpacing`, `dlgStretch`) and keeps them as a model in memory (`Outcome::dialogs`: the title and each control with its text and its depth). The action of a control (`dlgPushButton("+OK") dlgAccept();` or a block) is recorded and never run, the variables are not changed, `dlgDialog` is 1 (accepted) and `dlgMessageBox(text, buttons...)` is 0 (the first button), also in `int r = dlgDialog(...) { ... };`. A control outside a dialog is `PHOENIX-ULP-029`; dialogs do not nest. The window of the suite shows no form yet.

The sine, the cosine, the tangent, the exponential and the logarithms come from the mathematical library of the machine, so their last digit can differ between machines; everything else is exact, and the same program, the same design and the same limits give the same bytes on the same machine.

### The limits of a run

Every limit is a line of `config/ulp.cfg` with its range; a program that goes beyond one stops with its code and prints nothing.

| Key | Default | Range | Code | What it bounds |
|---|---|---|---|---|
| `max_steps` | 1000000 | 1 to 10000000000 | `PHOENIX-ULP-025` | every statement and every part of an expression counts one; an endless loop ends here |
| `max_memory_bytes` | 16777216 | 1024 to 1073741824 | `PHOENIX-ULP-026` | the text and the array elements that the variables hold, and a text made by joining |
| `max_eval_depth` | 200 | 1 to 2000 | `PHOENIX-ULP-027` | the nesting of statements, expressions and calls (a function that calls itself without end ends here) |
| `max_output_bytes` | 1048576 | 0 to 1073741824 | `PHOENIX-ULP-028` | what the program prints |
| `max_array_elements` | 100000 | 1 to 10000000 | `PHOENIX-ULP-026` | the elements of one array |
| `max_include_depth` | 8 | 1 to 64 | `PHOENIX-ULP-027` | how deep the files of `#include` may go |

Two more keys of the same file are not limits: `grid_unit` (0 micron, 1 millimetre, 2 mil, 3 inch; 1 by default) and `grid_distance_nm` (1 to 1000000000; 1000000 by default) are the answer of `grid.unit` and `grid.distance`.

### Errors of a run

An error has a code, the line and the column, and a detail: `PHOENIX-ULP-029` a type that the operation does not accept, `030` a division by zero, `031` a number out of range, `032` a name that is not defined, `033` an index out of range, `034` something the sandbox does not allow, `035` something the evaluator does not run yet, `036` a design that was not given, `037` wrong arguments, `038` a change to the design, `040` a format that does not match its arguments.

### What the evaluator does not do

* **No program, no network, no environment, and files only in one folder.** The names the list marks `denied` (`system`, `sleep`) are refused with `PHOENIX-ULP-034`. The ones it marks `limited` because they need a file (`output`, `fileread`, `fileglob`, `filesize`, `filetime`) run only inside the folder of `file_dir` (or of `--dir`), and are refused with `PHOENIX-ULP-034` when no folder is set, as `#include` is. The names that are `pending` or allowed but not written (`palette`, `project`, the constants `UL_*`, the members not in the list above) are refused with `PHOENIX-ULP-035`; none returns a made-up value.
* **No write to the model, unless the design changes are switched on.** The design is given as shared references that the evaluator cannot change, and an assignment to a member of an object is `PHOENIX-ULP-038`. A program can still ask for a change of the design in one way: `exit("commands")` with a text of EAGLE script commands. With `allow_design_changes = 0` (the default of `config/ulp.cfg`) that call is refused as before (`PHOENIX-ULP-034`). With `allow_design_changes = 1` the run ends there with the exit code 0, as the call `exit(0)` does, and hands the text to the command (see "Design changes as a reversible step"). The evaluator never touches the board: the text is run afterwards by the command, on a copy.

## Design changes as a reversible step

Off by default. With `allow_design_changes = 1` in `config/ulp.cfg`, `phoenix ulp run --board FILE ... --design-out NEW_FILE program.ulp` runs the program, takes the commands that it gave to `exit`, runs them with the reader and the runner of the script language of `docs/SCRIPT_API.md` on the board that was read, and writes the result to `NEW_FILE`. Four things hold:

* **What may change.** Whatever the commands of the script language can change: a program may delete, draw and wire. `max_design_changes` (0 by default, which is no limit; up to 100000) can refuse a step that adds, removes or changes more objects than that.
* **Texts are chosen by the point where they start,** because they have no name: `MOVE (x y) (x y)` moves one, `CHANGE TEXT 'new' (x y)` rewrites it and `CHANGE SIZE height (x y)` changes the height of its letters. A program reads the point as `T.x` and `T.y` in `B.texts(T)`. No text or more than one at the point is an error. These three forms exist only in this step; a file of `phoenix script` is read as before.
* **One step, with its undo.** The commands run as one batch. The command builds the inverse of every operation that was applied and checks that applying the inverse to the result gives back the bytes of the board that was read; if it does not, nothing is written.
* **Taking it back.** `--undo-out NEW_FILE` also writes a record of the step (the inverse operations and the SHA-256 of the board before and after). `phoenix ulp undo --board CHANGED --undo RECORD --design-out NEW_FILE` writes the board of before to a new file; it refuses a board that is not exactly the one the step left and a result that is not the board of before. It runs no program.
* **Files and network.** The commands are run with no folder, so `OPEN`, `WRITE` and `SCRIPT` cannot reach a file. The files of the step are the ones named on the command line; the step opens no connection.
* **Nothing is written over anything.** The output is a new file (never one of the inputs, never one that exists). A batch in which a command fails writes nothing and says which one. Without `--design-out` the commands are only reported (how many, and what would change) and nothing is written.
* **Not in the sandbox.** `--support` is refused with `--sandbox` (exit 2): the child uses the list that ships with the program. `--design-out` is refused with `--sandbox` (exit 2): the child cannot hand the commands back to the parent. The child of the sandbox always runs with `allow_design_changes = 0`, whatever the file says.
* **Limits.** What the script language refuses (a command it does not know, an object that is not there) is a failed batch. The text is limited by the same budget of the run as the rest of the program.

State: prototype, tried on boards built by the tests (`crates/eh3d-phoenix-cli/tests/ulp_design.rs`, `crates/eh3d-phoenix-ulp/tests/design_exit.rs`). Pending: the same step for a schematic, and the step inside the sandbox.
* **No claim of equivalence.** The behaviour was written from the public description of the language and tested with programs written here. It differs on purpose in the whole numbers (64 bits), in the unit of length (the nanometre of the model) and in the members of the objects (the list above); it has not been compared with the original tool.

## The sandbox

`phoenix ulp run --sandbox [--sandbox-log FILE] [--dir FOLDER] <program>` runs the program in a child process of its own, started from this same program (`phoenix ulp sandbox-child`, which nobody types). Without `--sandbox` nothing changes: the program runs in the process of the caller and no private folder is made.

* **The child gets nothing but a frame on its standard input:** the settings (every limit, with `file_dir` pointing at the private folder) and the text of the program. It opens no file for them, it has an **empty environment** (no variable of the person), its working folder is the **private folder** and it has no window.
* **The private folder** is new for every run (a name with the process, the time and a counter) and is removed when the run ends, whatever the result. Before the run the parent copies into it the files of the folder of `--dir` (or of `file_dir`): flat, regular files only, at most `max_files` of at most `max_file_bytes` each and `sandbox_folder_bytes` in all; a subfolder, a link or a name that is not plain is `PHOENIX-ULP-045` and nothing runs. After a run that ends, whether its verification passed or not, the parent reads the private folder again with the same limits and copies back **only the files that are new or changed**, after checking that none of them would replace a folder or a link; after a run that fails nothing is copied. The board and the schematic of `--board` and `--schematic` are read by the child from their own paths and are never written.
* **The time:** the parent stops the child, with a kill, when it has run more than `sandbox_wall_ms` on the wall clock (`PHOENIX-ULP-042`), whatever the steps it has left. **The output:** more than `max_output_bytes` (and a margin of 4 KiB for the messages of the child) on its standard output stops it (`PHOENIX-ULP-043`); its standard error is kept up to 64 KiB. The memory, the steps, the nesting and the size of an array are the limits of the evaluator inside the child, as outside the sandbox.
* **A child that cannot start, that ends without an exit code, with a code other than 0, 1 or 2, or that is given something that is not a frame** is `PHOENIX-ULP-044`; a crash of the child cannot take the parent with it.
* **The log:** with `--sandbox-log FILE` (or `sandbox_log` in `config/ulp.cfg`) every run, also a stopped one, appends one line of JSON (`phoenix-ulp-sandbox-log/1`): the program name and the SHA-256 of its text, the arguments, the clock, whether a board and a schematic were given, the limits, the result (`finished` or the code of the stop), the exit code, the wall time, the size and the SHA-256 of the output and the names of the files written back. No path of the private folder is written.
* **Tried from programs written for the purpose, against the real program** (`crates/eh3d-phoenix-cli/tests/ulp_sandbox.rs`): read a file outside the folder by its absolute name and by `..` (also with a drive and with `~`), start a program (`system`), sleep, open a socket, fetch a page, read the environment, run without end (stopped by the steps and, with the steps out of reach, by the clock), fill the memory, grow an array, nest calls without end, print more than the limit, write a file over `max_file_bytes` or more files than `max_files`, a folder with a subfolder, a file over the limit or too many bytes, a frame that is not one or whose settings are not valid, texts nested thousands of levels deep, a text of 200 thousand characters, a null byte, an `#include` that leaves the folder, an overflow and a division by zero. Each ends with its own code, writes nothing into the folder of the person and leaves no private folder behind; the bytes of a program are the same in the sandbox as outside it.

**The limits of the system on the child (`sandbox_os_limits`, on by default).** On Windows the parent puts the child in a job object (the crate `eh3d-phoenix-jail`, the one reviewed place of `unsafe` code for this, `docs/SECURITY_REVIEW.md`): the child is the only process the job allows, so it cannot start a program; it has no window, clipboard, atom or system setting; the whole process stops at `sandbox_os_memory_bytes`; and it is killed when the parent lets go. If the system refuses to set them the run is refused (`PHOENIX-ULP-044`) and nothing is run; on a system where this program has no such limit (not Windows, not 64-bit Linux on x86-64, ARM64 or RISC-V, not 64-bit macOS) the run is refused (`PHOENIX-ULP-044`) while `sandbox_os_limits` is 1, so nothing is run under the name of a sandbox that is not one; set it to 0 to run with the limits of the evaluator only, and the log of the run records the setting. On Linux and macOS the child puts the limits on itself, before it runs anything: no core file, the ceiling of the address space (`sandbox_os_memory_bytes`), of the size of a file (`sandbox_os_max_file_bytes`), of open files (`sandbox_os_max_open_files`) and of processor time (`sandbox_os_cpu_seconds`); on Linux it also gives up the right to gain rights and installs a filter of system calls that refuses to start a program, to trace, to open a socket and to set up `io_uring`, which can open a connection without that call (`EPERM`; a call by the other interface of 32 bits kills the process). The number of processes is not limited, because the evaluator runs on its own thread and the system counts threads. The child is not limited for the few instants between its start and the call, and it gets nothing to run before that call returns. Tried on Windows by the tests of the crate and of the sandbox of the program; never tried against a hostile program.

**What this is not.** It is not a full operating system boundary: the child still has the rights of the person who runs it, because a restricted token (Windows) is not applied: it needs a way to start the child that the standard library does not offer, and it stays open. The filter of system calls (Linux) has been written and is tried by a test that re-runs the test program; it has not been run against a hostile program, and on macOS only the ceilings apply. What keeps a program from starting a program, opening a socket, reading the environment or leaving the folder is the evaluator (it has no such function), and the tests above show it; the child adds the empty environment, the private copy of the files, the time and output limits that the parent enforces and a failure that stays in the child. The proof by the system is pending, with the exact test: run the child with a restricted token (Windows) and check that it fails to open a file of the person, to start a program and to connect, and that a limit of the memory of the process stops a program that the evaluator did not count.

## What is not written

* **The lowering of the rights of the child by the operating system** (see "The sandbox"): a job object exists on Windows and ceilings plus a filter of system calls on Linux (ceilings only on macOS); the restricted token is not there. Until the test of the last paragraph passes, the word "sandbox" here means a child process with a private folder and limits, not a boundary of the system.
* A window for the dialogs, the design changes of a schematic, the design changes inside the sandbox, and the comparison with the original tool, which needs the programs that are really used. Until then the list of names is a first list.

## Codes

`PHOENIX-ULP-001` to `PHOENIX-ULP-045` (`docs/ERROR_CODES.md`; 042 to 045 are the stops of the sandbox): 001 to 003, 018 and 024 belong to the settings, the command, the files and the list of names; 004 to 007 are the limits of the reader; 008 to 017 are what the reader finds in a program; 019 to 023 are the notes of the report; 025 to 028 are the limits of a run, 029 to 038 and 040 are the errors of a run, 039 is a program with problems of reading and 041 is a verification that did not pass. The titles are in the eight languages of the suite.

## Examples

`examples/ulp/` holds programs written for this project, each with the output that it gives (the file `.expected` next to it). The tests run every one and compare the bytes; you can do the same by hand:

```
phoenix ulp run examples/ulp/math_table.ulp --expect examples/ulp/math_table.expected
phoenix ulp run --board examples/tutorials/tut.brd examples/ulp/parts_list.ulp
phoenix ulp report examples/ulp/refused_system.ulp
```

The starter kit (`docs/KIT.md`) has 20 more programs in `kit/ulp/` (counts, bills of materials, drill and length tables, netlists and placement lists), each with its expected output on a sample design of the kit.

## How it was made

The names and the meanings of the language were taken from its public description, and nothing of it is copied (`docs/adr/0006-clean-room.md`); no code under a copyleft licence was read to write the reader or the evaluator. The tests use small programs written for them that exercise the same constructs, a board and a schematic built in the test, and generators with a fixed seed: random pieces of the language, a good program with characters changed, deleted and added, the same program cut at every point, bytes that are not text, programs nested a hundred thousand levels deep, and programs made of good pieces that loop and grow. Every one must end in a result, a problem, a refusal or an error with its code, inside the budget of steps, memory and output, and never in a panic.
