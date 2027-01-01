# EH3D-PHOENIX-PCB: review of security and robustness

**State: review made by the project itself.** No external audit has been made and nothing here is a certification. The tests listed below show that the checks they make pass; they do not show that the program is secure, and files that nobody has thought of may still make it fail. The threat model is in [THREAT_MODEL.md](THREAT_MODEL.md); how to report a vulnerability is in [SECURITY.md](../SECURITY.md).

## What was assumed

| Who | Assumption |
|---|---|
| The files that are read (boards, schematics, libraries, Gerber and Excellon, DXF, netlists, scripts, parts tables, settings) | not trusted: they may be damaged, huge, deeply nested or made on purpose to make a reader fail |
| The person who runs the program | the user of the computer: they choose the files to read and the places to write; the program must not write anywhere else, over a file that exists or to a place that is not a file |
| The network | not used: the program opens no connection and starts no other program (the window of all the commands runs `phoenix` itself again, for its help and for the command the person runs), except the optional adapter of an external autorouter that is off until it is turned on in the settings and named on the command line, and the server mode (`phoenix server`), which sends a request to EH3D-SERVER only when `allow_network = true` is in the settings and `--send` is on the command line. The comparison of the simulator starts an installed ngspice only when `ngspice_allowed = true` is in the settings and `--compare-ngspice` is on the command line: without a shell, in a new private folder that is removed afterwards, with a time limit, and with an input file that holds only names made by the program and numbers |

## What was looked at

The code of production (not the tests) of every crate that reads or writes a file: the readers of EAGLE, KiCad, Gerber and Excellon, DXF, SPICE-style netlists, scripts, parts tables, touchstone files and settings, and the writers of every command. The method was a search of the source for each of the hazards below, a reading of every place that the search found, and a test for each thing that was changed.

* a panic on data of a file (`unwrap`, `expect`, `panic!`, `unreachable!`, an index that is not checked, a division by zero);
* arithmetic that can overflow on data of a file, and `as` that cuts a number;
* a loop without a limit, a recursion without a depth limit, a memory allocation whose size is a number read from the file;
* a file read whole without a size limit;
* a place where a file is written: how it is created, whether it can write over a file that exists or follow a link, and what decides the name.

## What was found and what was done

| Id | Finding | Change | Test |
|---|---|---|---|
| SR-1 | The settings files of `inventory --config`, `corpus --settings`, `dxf-import --config`, `perf --config` and of the window were read without a size limit | read through `bounded::read_config_text`: at most 1 MiB, then PHOENIX-SEC-003 | `bounded` in the command line crate |
| SR-2 | The list of recent files of the start screen of earlier versions was read without a size limit | at most 1 MiB is read | `only_the_first_megabyte_of_the_list_of_recent_files_is_read` |
| SR-3 | The atomic write of `sync --out` and `netlist --out`, of the reports of the sanitizer and of the results of the simulator wrote its side file with a call that follows links and writes over a file | the side file is created exclusively; one that is already there stops the write (PHOENIX-SEC-002) and is not touched | one test in each of the three crates |
| SR-4 | The preferences of the window are saved through a side file that was created in the same way | created exclusively; a regular file left by an interrupted save is removed first, a link is never followed | `a_side_file_left_by_an_interrupted_save_does_not_block_the_next_one` |
| SR-5 | `FabSet::write_folder`, used by `phoenix export --out`, replaced the files of a folder that existed and followed links | it creates every file exclusively and, before writing anything, refuses a folder in which one of its files is already there | `a_file_that_is_already_in_the_folder_is_never_replaced` |
| SR-6 | The copies of `eagle-rate` replaced the files of an earlier run in the same folder | each copy is created exclusively | `a_copy_never_replaces_a_file_that_is_already_in_the_folder` |
| SR-7 | A name taken from a file (the name of a board, of a footprint, a file name of an export profile or of a CAM job) could be a name that Windows keeps for a device (`CON`, `NUL`, `AUX`, `COM1`...) and then it is not a file | such a name is refused in the profiles and the jobs and gets a `_` in front in the KiCad file names; `eh3d_phoenix_model::is_reserved_device_name` | one test in each of the three crates, and the tests of the function |
| SR-8 | The value of `--out`, `--dir`, `--into`, `--svg` or `--csv` could be a device path, a path of another computer, an alternate data stream (`name:stream`) or a part named like a device | `phoenix` refuses it before any command runs, with PHOENIX-SEC-001 and the exit code 2 (`eh3d_phoenix_model::output_path_problem`) | `every_output_option_refuses_the_paths_that_are_not_acceptable` |

Nothing else was changed: the search did not find, in the code of production of the readers, an `unwrap`, an `expect` or a `panic!` that data of a file can reach (the few that exist are on values fixed in the code, such as the size of an A4 sheet in nanometres, or on a step that was just checked), an allocation whose size is a number read from a file without a limit, or a recursion without a depth limit. That is a result of a search and of a reading, not a proof: the test of hostile input below is what looks for the rest.

## The limits that are in force

Every number of the first table is read from the settings that the repository ships, and the test `the_limits_of_the_document_are_the_ones_of_the_settings` fails when the document and the file say different things. A limit can be lowered or raised in the file; a line that is not a known key is refused.

The limits of the EAGLE readers (`config/eagle_board.cfg`) and of the checks of a board (`config/board.cfg`) are read by every command from the option `--limits FILE`, before or after the name of the command: one file with the `key = value` lines of both settings, and the two keys of the cut of the arcs of the outline (`tolerance_nm` and `max_pieces` of `config/outline_arcs.cfg`), in any order (a message names the line of the file). The option is an input and is never written to, so it is not in the list of output options. Without it the defaults of the two files are used and no output changes. The commands that read an EAGLE board or schematic (`check`, `connectivity`, `erc`, `sync`, `export`, `script` and the others that load one) and the own corpus (`corpus run`) use it.

<!-- limits:start -->
| Reader | Settings | Key | Value |
|---|---|---|---|
| KiCad files | config/kicad.cfg | max_file_bytes | 134217728 |
| KiCad files | config/kicad.cfg | max_depth | 64 |
| KiCad files | config/kicad.cfg | max_nodes | 5000000 |
| KiCad files | config/kicad.cfg | max_string_bytes | 1048576 |
| KiCad files | config/kicad.cfg | max_sheets | 256 |
| KiCad files | config/kicad.cfg | max_sheet_depth | 8 |
| KiCad project | config/kicad.cfg | max_project_bytes | 4194304 |
| KiCad files | config/kicad.cfg | max_keepout_checks | 100000000 |
| KiCad files | config/kicad.cfg | max_outline_rings | 10000 |
| Altium boards | config/altium.cfg | max_file_bytes | 268435456 |
| Altium boards | config/altium.cfg | max_stream_bytes | 134217728 |
| Altium boards | config/altium.cfg | max_entries | 20000 |
| Altium boards | config/altium.cfg | max_objects | 500000 |
| Altium boards | config/altium.cfg | max_points | 2000000 |
| Altium boards | config/altium.cfg | max_crossing_tests | 200000000 |
| IPC-2581 files | config/ipc2581.cfg | read_max_elements | 10000000 |
| Gerber and Excellon | config/gerber_import.cfg | max_file_bytes | 67108864 |
| Gerber and Excellon | config/gerber_import.cfg | max_files | 64 |
| Gerber and Excellon | config/gerber_import.cfg | max_commands | 5000000 |
| Gerber and Excellon | config/gerber_import.cfg | max_apertures | 4096 |
| Gerber and Excellon | config/gerber_import.cfg | max_objects | 2000000 |
| Gerber and Excellon | config/gerber_import.cfg | max_macro_primitives | 256 |
| Gerber and Excellon | config/gerber_import.cfg | arc_max_segments | 4096 |
| Gerber and Excellon | config/gerber_import.cfg | coordinate_limit_nm | 1073741824 |
| ODB++ compressed files | config/gerber_import.cfg | odb_z_max_output_bytes | 268435456 |
| ODB++ compressed files | config/gerber_import.cfg | odb_z_max_codes | 250000000 |
| ODB++ board | config/gerber_import.cfg | odb_board_max_features | 2000000 |
| ODB++ board | config/gerber_import.cfg | odb_board_max_symbols | 65536 |
| ODB++ board | config/gerber_import.cfg | odb_board_max_components | 200000 |
| DXF | config/dxf.cfg | max_file_bytes | 16777216 |
| DXF | config/dxf.cfg | max_entities | 500000 |
| DXF | config/dxf.cfg | max_block_depth | 8 |
| DXF | config/dxf.cfg | max_blocks | 10000 |
| DXF | config/dxf.cfg | max_check_edges | 4000 |
| DXF | config/dxf.cfg | max_contours | 5000 |
| Simulator | config/sim.cfg | max_file_bytes | 4194304 |
| Simulator | config/sim.cfg | max_lines | 200000 |
| Simulator | config/sim.cfg | max_elements | 20000 |
| Simulator | config/sim.cfg | max_unknowns | 1500 |
| Simulator | config/sim.cfg | max_subckt_depth | 16 |
| Simulator | config/sim.cfg | max_include_depth | 4 |
| Simulator | config/sim.cfg | max_include_files | 16 |
| Simulator | config/sim.cfg | max_tran_steps | 1000000 |
| Scripts | config/script.cfg | max_script_bytes | 1048576 |
| Scripts | config/script.cfg | max_lines | 20000 |
| Scripts | config/script.cfg | max_commands | 10000 |
| Scripts | config/script.cfg | max_steps | 1000000 |
| Scripts | config/script.cfg | max_loop_iterations | 10000 |
| Scripts | config/script.cfg | max_block_depth | 16 |
| Scripts | config/script.cfg | max_text_bytes | 262144 |
| Scripts | config/script.cfg | max_file_bytes | 16777216 |
| Parts tables | config/parts.cfg | max_files | 200 |
| Parts tables | config/parts.cfg | max_file_bytes | 16777216 |
| Parts tables | config/parts.cfg | max_parts | 200000 |
| Libraries (editor) | config/libedit.cfg | max_file_bytes | 268435456 |
| Libraries (editor) | config/libedit.cfg | xml_max_memory_mb | 256 |
| Library index | config/import_bulk.cfg | max_index_mb | 256 |
| Footprint families | config/ipc.cfg | max_family_bytes | 1048576 |
| Footprint families | config/ipc.cfg | max_file_bytes | 67108864 |
| Sanitizer | config/sanitizer.cfg | max_files | 200000 |
| Sanitizer | config/sanitizer.cfg | max_depth | 32 |
| Sanitizer | config/sanitizer.cfg | max_file_bytes | 268435456 |
| Router | config/route.cfg | max_cells | 200000 |
| Router | config/route.cfg | max_expansions | 3000000 |
| 3D assembly | config/assembly3d.cfg | max_file_bytes | 16777216 |
| 3D assembly | config/assembly3d.cfg | max_step_entities | 2000000 |
| 3D assembly | config/assembly3d.cfg | max_model_triangles | 100000 |
| 3D assembly | config/assembly3d.cfg | max_scene_triangles | 600000 |
| Own corpus | config/corpus.cfg | max_file_bytes | 8388608 |
| Own corpus | config/corpus.cfg | max_entries | 2000 |
| Own corpus | config/corpus.cfg | max_depth | 8 |
| Board checks | config/board.cfg | max_polygon_points | 10000 |
| EAGLE files | config/eagle_board.cfg | max_outline_rings | 10000 |
| EAGLE files | config/eagle_board.cfg | max_restrict_checks | 100000000 |
| EAGLE files | config/eagle_board.cfg | max_bus_checks | 100000000 |
| EAGLE files | config/eagle_board.cfg | max_xml_nodes | 5000000 |
| EAGLE files | config/eagle_board.cfg | max_xml_memory_mb | 2048 |
<!-- limits:end -->

Two limits are fixed in the code and have no line in the settings; the test `the_limits_fixed_in_the_code_are_the_ones_of_the_document` compares them with the document.

<!-- code-limits:start -->
| Reader | Limit | Value |
|---|---|---|
| EAGLE XML (`Limits::default`) | max_bytes | 536870912 |
| EAGLE XML (`Limits::default`) | max_depth | 256 |
| EAGLE XML (`Limits::default`) | max_nodes | 5000000 |
| EAGLE XML (`Limits::default`) | max_memory_bytes | 2147483648 |
| Settings files of the command line | MAX_CONFIG_BYTES | 1048576 |
<!-- code-limits:end -->

## How the files are written

The commands write new files and new folders and refuse a name that exists; only the ones that go through a side file (second row) replace a result of the same name. The way is one of these; the test `the_code_of_production_writes_only_in_the_ways_of_the_document` searches the source for the calls that do not follow them and fails on one that is not in the list below.

| Way | Where |
|---|---|
| The file is created with `create_new` (the call fails when something is at the name, a link included) | the commands of the command line, the export folders, the package of manufacturing files, the library editor, the parts base, the printing, the sanitizer when it applies a plan, the files that a script writes |
| A side file created with `create_new`, then a rename over the old file; one side file that is already there stops the write | `sync --out`, `netlist --out`, the reports of the sanitizer, the results of the simulator (the old result of the same name is replaced on purpose: a run is repeated), and `ipc2581 --out` (a file that exists is replaced only when `--overwrite` is given, and never the input board, a link or a folder) |
| A side file that an interrupted save left is removed, and the file is then created with `create_new` and renamed | the preferences of the window |

These calls do not follow those ways and are on purpose:

* the error file of the window (`window_run.rs`): a small file of the window in its own folder of settings;
* the save of a file by the window (`session.rs`): it replaces a file only when the window itself saved it before; the new bytes are written whole to a side file, a copy of the old file is made and the side file is renamed over it;
* the project of the suite written by the window (`suite_menu.rs`): before a project that exists is written over, it is copied beside it with the suffix of the backups; a project that was not opened there, a branch that changed, a signature that the write removes and a design that an import replaces are asked about first, and the write itself is the atomic one of the shared library of EH3D-COMMON, which was not reviewed here;
* the save of a settings file by the rules window (`cfg_edit.rs`): it writes a side file next to the destination and renames it, the default destination is never the input, and a file that is already there is replaced only when the person asks for it (with a copy of the old one);
* the files of the external autorouter (`autorouter.rs`): created in a folder that was made new for the run.
* the files of a user program (`phoenix-ulp`, `eval/io.rs`): the block `output(name, mode)` writes (or appends to) a file only inside the folder that the settings give (`file_dir` of `config/ulp.cfg` or `--dir`; no file is opened when none is set), the name is relative and without a drive, a `..` or a link, the size and the number of files are limited (`max_file_bytes`, `max_files`), and the text is written when the block ends without an error, so a failed run leaves no partial file. The mode `w` writes a side file created with `create_new` and renames it over a file of the same name inside that folder on purpose, because a program that is run again writes its result again; the mode `a` adds to the file that is there.

The value of `--out`, `--dir`, `--into`, `--svg` and `--csv` is looked at before any command runs (SR-8). A `..` in a path is accepted: the person who types it chooses where the output goes. In the places that were reviewed, a name that comes from a file is not used as a path: the names of the files that are written are made from letters, digits and a few signs (SR-7). The path where a package of the manufacturing files is written to (`--eh3dproj`, `--package`) is written by the shared library of EH3D-COMMON and was not reviewed here.

## Network and processes

The test `no_source_file_opens_the_network_or_starts_a_program_outside_the_list` reads every source file of the workspace and fails on a use of `std::net`, of a socket, of `Command::new`, of `std::process` or of the name of a library of networking that is not in an explicit list with its reason, and on an item of the list that nothing uses. The list holds the adapter of the external autorouter (`crates/eh3d-phoenix-route/src/autorouter.rs`: off unless `enabled = true` in `config/autorouter.cfg` and `--execute` on the command line, started directly without a shell and with an empty environment), the exit code of the two programs, and the number of the process in the name of the temporary folder of five tests. Another test fails when `Cargo.lock` holds a library of networking (the one TLS library allowed is `rustls` with `ring`, at the fixed versions of the client of the suite, which a third test checks), and one fails when the shipped `config/autorouter.cfg` does not say `enabled = false`. The server mode reaches the network only through the client of the suite (`eh3d-serverclient` of EH3D-COMMON, which is not in this workspace): nothing is sent unless `allow_network = true` is in `config/server.cfg` and `--send` is given, a test fails when the shipped file says otherwise or names an address or a token, and the only files of the workspace that open a socket are two tests that serve the work queue on the loopback address of the computer (`crates/eh3d-phoenix-server/tests/loopback.rs` and `crates/eh3d-phoenix-cli/tests/server.rs`).

## The one place with unsafe code

Every crate of the workspace forbids `unsafe` code except `eh3d-phoenix-console` and `eh3d-phoenix-jail`, which exist to hold it (the second is described at the end of this paragraph). On Windows the program `phoenix` is built for the graphical subsystem (so no console window opens behind the window) and the crate joins it to the console of the process that started it: `AttachConsole` with the constant that names the parent, and, only for a standard output or error that the starter did not give, `GetStdHandle` and `SetStdHandle` with the handle of `CONOUT$` that the function opened and keeps open. No pointer, buffer or string crosses the call, nothing is read from the console and nothing happens on any other system or when there is no console of the parent. The second crate sets the limits of the system on the child that runs a user program in the sandbox (on Windows from the parent, with a job object; on 64-bit Linux and macOS from the child itself, in a module `unix`; on any other system it says the limits are not available and the sandbox refuses to run unless the limits are turned off): it creates a job object, sets on it one active process, a memory limit per process, the end of the process on an unhandled error, the end of all its processes when the last handle closes and the refusal of every user-interface action, and puts the child in it. The calls are `CreateJobObjectW`, `SetInformationJobObject`, `AssignProcessToJobObject` and `CloseHandle`; the only data passed are the handle of the child, which the standard library owns and which the call only reads, and plain structures of the sizes the system documents, whose sizes a test checks. Every `unsafe` block carries the reason it is sound. The module `unix` calls `setrlimit` (core file, address space, file size, open files, processor time) and, on Linux, `prctl` with `PR_SET_NO_NEW_PRIVS` and `PR_SET_SECCOMP`; the only pointers passed are to a plain `rlimit` structure and to a filter program that the crate builds in a vector of the layout the kernel documents (a test runs the same filter in a simulator of the machine and another re-runs the test program as a child that enters the limits and checks that it cannot start a program or open a socket). The filter denies, with `EPERM`, `execve`, `execveat`, `ptrace`, `socket` and `socketpair`, and kills a process that calls by the 32-bit interface; the numbers are those of x86-64, ARM64 and RISC-V. If the system refuses a limit, the sandbox does not start the program. The file `main.rs` of the program and the rest of the crates still forbid `unsafe` code.

## Hostile input

The test `no_reader_panics_or_takes_too_long_on_a_changed_file_of_the_corpus` takes the files of `tests/corpus`, `tests/dxf`, `examples` and `config`, changes each many times with a generator of pseudo-random numbers of the repository (a fixed seed, so the same files are made every time) and gives the result to every reader that takes such a file: EAGLE (XML, board, schematic, library, the deep check and the design rule files), KiCad (board, schematic, footprint, symbols, project), Gerber and Excellon, DXF, the board as JSON, the session of the autorouter, SPICE-style netlists, scripts, parts tables, touchstone files, footprint families, the fabrication package, the settings files, and the readers of the binary and archive formats (binary EAGLE libraries and boards, ODB++ archives and layer files, IPC-2581 files and archives, boards and netlists of KiCad 5 or older and ULP programs, whose seeds the test makes itself). A change is one to three of these: cut the file, repeat a piece of it, change bytes, put an extreme number (the largest and smallest integers, `NaN`, `1e999`, numbers just outside the range of the design), nest 100 to 4100 levels deep, leave a piece out, replace a number by an extreme one. A reader may refuse a file; the test fails on a panic (caught with `catch_unwind`) and on a file that takes longer than the limit. The seed, the number of changed files for each reader (200), the largest size and the time limit are in `config/fuzz.cfg`; a key that is not there is refused. A second test gives every seed, to the readers that take it, six more files made at fixed places and never kept: cut at a quarter, at a half, at three quarters and one byte short, repeated twice, and with its first half repeated in the middle; it fails on a panic or on a file that takes longer than the limit, and it requires the newer pieces of the corpus, of `tests/dxf` and of the guides among the seeds.

The test file `tests/reader_budget.rs` checks three readers at their limits: the EAGLE XML reader at the estimated memory (a file whose estimate is exactly the limit is read, one byte under is refused), the IPC-2581 reader at its size and its number of elements, and the ODB++ archive reader at the size of the input, of an entry, of the whole and the number of entries; each takes less than `max_seconds_per_input` of `config/fuzz.cfg`. The profile `release-checked` of the workspace (release with the checks of overflow on) runs both test files as the program is built for use: `cargo test --profile release-checked -p eh3d-phoenix-cli --test hostile_input --test reader_budget`. It is not a step of a workflow yet because the repository has no server; add it to the test job when there is one.

## What was not covered

* **Memory.** The limits bound the size of the input and the number of items, not the memory that the program uses: the limits of the table can still ask for gigabytes on a computer with little memory. Lower them in the settings for such a computer. Only the EAGLE XML readers have a limit of memory itself: `max_xml_memory_mb` of `config/eagle_board.cfg` (2048 by default) refuses a file whose estimate (185 bytes a node plus the length of the text) is over it; the estimate is not a measure of the memory of the process. The readers of the other formats (KiCad, Gerber, DXF, IPC-2581, ODB++) are bounded by the limits of their size and of their counts, which together bound their memory but are not a limit of memory.
* **Time of the algorithms.** The test of hostile input measures time on the changed files only. The routers, the zone filling, the simulator and the stack-up solvers on a large legitimate design are not bounded in time beyond the limits of the table. The places where the work grows with the square of a count that a file can make large are bounded by a limit of the table: the crossing test of the edges of a polygon of the board checks (`max_polygon_points`, `PHOENIX-BOARD-017`), the assignment of the rule areas of a KiCad board to its zones (`max_keepout_checks`) and the rings of its outline (`max_outline_rings`), the contours of a DXF drawing (`max_contours`, `PHOENIX-DXF-002`) and the edges of one contour (`max_check_edges`), and in the EAGLE readers the rings of the outline layer, the restrict areas against the pours and the ends of the nets against the wires of a bus (`config/eagle_board.cfg`, `PHOENIX-EAGLE-022`). The tests of these limits use inputs made by the test itself; the default of each is far above what the files of the repository hold, and no run on a design of a real project has set it. Other places that grow with the square of a count (the chaining of loose DXF lines that fall in one cell of the grid, for one) are bounded only by the size limits.
* **The EAGLE XML reader has most of its limits in the code only.** The size and the depth of the XML are not in a settings file; the number of nodes (`max_xml_nodes`) and the estimated memory (`max_xml_memory_mb`) are, in `config/eagle_board.cfg`.
* **Arithmetic.** The model keeps coordinates inside a checked range in integer nanometres, and the readers refuse what is outside it; the sums and products of the rules, the router and the zone filling were looked at in the places where the search pointed, not in every line of the workspace.
* **Links.** The commands that read a file follow links, as the system does. The ones that write do not follow a link at the name of the file, but a link in a folder of the path is followed.
* **Races.** A check that a file does not exist before a write is followed by a write that is exclusive; between the two another program on the same computer is not considered.
* **Libraries of other people.** The dependencies are pinned and checked in the build (see [DEPENDENCIES.md](DEPENDENCIES.md)); the code of EH3D-COMMON and of the dependencies was not reviewed.
* **The window.** The code of the graphical interface was read for the files it opens and writes, not for the behaviour of the graphics libraries it uses.
* **Hardware and machines.** Nothing here is about a machine, a controller or a power circuit.

## Codes

`PHOENIX-SEC-001` output path refused, `PHOENIX-SEC-002` the side file of a write is already there, `PHOENIX-SEC-003` settings file larger than its limit; see [ERROR_CODES.md](ERROR_CODES.md).
