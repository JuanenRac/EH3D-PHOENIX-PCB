# EH3D-PHOENIX-PCB: geometric checks of Gerber files against a maker

`phoenix check --gerber-dfm FOLDER|ZIP --profile NAME|FILE` reads the Gerber and Excellon files of a folder, or of a ZIP archive (unpacked in memory, never written to disk), and checks their **geometry** against the figures of a capability profile of a maker (`docs/DFM.md`, the profiles in `config/dfm_*.cfg`). It is the check for files that come from outside, where there is no board model: the same figures the check of a board uses, applied to what was drawn.

**State: prototype.** It has been tried on synthetic files only. The figures of the profiles that come with the program are not verified against the makers, and the report says so (`PHOENIX-GDF-011`).

## What it checks

The order is the one of the rule check: copper to copper, minimum width, drill and ring, board edge, mask, legend over pads.

| Check | Code | Figure of the profile | How |
|---|---|---|---|
| Spacing | `PHOENIX-GDF-001` | `min_clearance_nm` | every flash, track, arc and region is a thing; things that touch or overlap are one, and two separate things closer than the limit are found by growing each by half the limit |
| Conductor width | `PHOENIX-GDF-002` | `min_track_width_nm` | the width of the pen of every track and arc |
| Annular ring, worst case | `PHOENIX-GDF-003` | `min_annular_ring_nm` | the copper of the outer layers round each plated hole, less `registration_nm` of the settings for the error of the drill |
| Copper at the edge | `PHOENIX-GDF-004` | `min_edge_clearance_nm` | copper within the limit of what the outline layer draws |
| Mask bridge | `PHOENIX-GDF-005` | `min_mask_bridge_nm` | the openings of the mask layer, as for the spacing |
| Legend over pads | `PHOENIX-GDF-006` | `silkscreen_over_pads` | legend over copper that the mask leaves open |
| Via in a pad | `PHOENIX-GDF-007` | `forbid_via_in_pad` | the centre of a via (a tool told `ViaDrill`, or a plated drill not over `via_max_drill_nm`) inside copper that the mask leaves open |
| Floating copper | `PHOENIX-GDF-008` | none | a piece of copper with no flash, no end of a track and no hole inside it (a warning) |

## Checks that are off unless asked for

Each one is a key of `config/gerber_dfm.cfg` (or of `--config FILE`) and is 0, off, in the file that comes with the program.

| Check | Code | Key | How |
|---|---|---|---|
| Neck of copper | `PHOENIX-GDF-012` | `measured_width_check` | the copper of a layer less the same copper shrunk and grown again by half `min_track_width_nm`; a piece larger than the rounded corners is a neck, in a plane or between antipads too |
| Via in a pad | `PHOENIX-GDF-013`, `014` | `via_pad_policy` | `thermal_min_vias` vias in one opened pad, or a pad `thermal_area_factor` times the area of its holes and at least `thermal_min_area_nm2`, are a thermal field (a note, left open); any other via is to be filled and capped (IPC-4761 type VII): an error when the profile says `forbid_via_in_pad`, else a warning. It replaces `PHOENIX-GDF-007` |
| Web between holes | `PHOENIX-GDF-015`, `016` | `drill_web_check` | round holes of every drill file closer than `min_drill_spacing_nm`, and holes that overlap (slots are not compared) |
| Density of holes | `PHOENIX-GDF-017` | `drill_density_cell_nm`, `drill_density_max_holes` | more holes than the number in one square cell (a warning) |
| Missing mask opening | `PHOENIX-GDF-018` | `mask_opening_check` | a flash of an outer copper layer (not told `ViaPad`, no via on it) or a plated hole that is not a via whose centre the mask does not open |
| Bare track | `PHOENIX-GDF-019` | `mask_opening_check` | a piece of a track that the mask leaves open with no pad inside its box |
| Hatched copper | `PHOENIX-GDF-020` | `hatch_min_lines` | two crossing families of at least that many straight parallel lines of one width at one pitch; the line width against `min_track_width_nm` and the opening against `min_clearance_nm` |
| Acid trap | `PHOENIX-GDF-024` | `acid_trap_min_angle_deg` | two tracks or arcs that leave one point at less than this angle and are not under a round or oblong flash (a warning); tracks that cross away from their ends are not looked for |

## Opens and shorts against a netlist

`--d356 FILE` reads an IPC-D-356 netlist (records 317 and 327, units `CUST 0` or `CUST 1`, the columns that `phoenix ipc2581 --d356` writes) and compares it with the copper: the islands of every copper layer, joined through the plated holes and the ends of the plated slots (a blind or buried drill file told by its `.FileFunction` joins only its layers). A net on copper that is not joined is an open (`PHOENIX-GDF-021`), copper that joins two nets (or a net and a pad on no net) is a short (`PHOENIX-GDF-022`) and a point that is not on copper is told (`PHOENIX-GDF-023`). The netlist and the files must share one origin. `netlist_probe_nm` says how far outside a hole the copper of its ring is looked for. It has been run on synthetic files only, never on a netlist of another program.

## Measuring apart from judging

`--measure` measures the figures of the files once (copper layers, narrowest pen, holes, smallest and largest drill, thinnest web between holes, thinnest ring of the outer layers, smallest plain flash, copper left open by the mask on each face, fiducials told by `.AperFunction`) and, with `--profile A,B`, judges the same figures against every profile: format `phoenix-gerber-facts/1` with `--json`. A figure that was not measured is told so, never taken as passed. The spacing of copper is not one of these figures: only the check against one profile looks for it. The ring is not measured over `measure_max_rings` plated holes and is looked for up to `measure_ring_reach_nm` beyond the hole. Exit code 1 when a judged figure is outside.

## One level and numbered markers

`--summary` adds the level of the whole report (`ok`, `info`, `warn`, `block`) and its places numbered from 1, the top first, then the bottom, then the rest, the worst first on each face (key `summary` with `--json`). Notes about checks that could not be made have no marker. The window of the program does not draw these markers.

The shapes are made with the 2D geometry of EH3D-CORE-LIBS (unions, differences and offsets of regions). The layers are told from the X2 attributes of each file or from its name, as `gerber-import` does.

## What it does not know

* A Gerber file has no nets unless X2 says them, so the spacing is the spacing between any two separate things, the same net included.
* The mask layers are taken as positive: a flash is an opening.
* Without `measured_width_check` the width is the width of tracks and arcs; a narrow neck inside a region is not found.
* A layer with clear polarity is not checked for spacing or mask bridge (`PHOENIX-GDF-009` says so); the other checks use the layer with the clear parts taken off.
* The width of a spacing finding is an estimate, good for a long narrow gap. Arcs are cut into straight pieces within `arc_chord_nm`.
* Nothing here is a certification: the maker's own review is what counts.

## The settings

`config/gerber_dfm.cfg` (or `--config FILE`) holds the numbers of the method, never the limits of the maker: the tolerance and the grid of the geometry, the registration error of the drill, the size under which a drill is taken as a via, the area of the rounding that is ignored, how many findings are kept for each check, and the limits of the ZIP archive. A key that is not known, a key twice and a value that is not a whole number are refused with the number of the line.

## The report and the exit code

Text (the default), `--json` (format `phoenix-gerber-dfm/1`, with the title of every finding in the eight languages) or `--csv FILE` (a new file; one is never replaced), in the language of `--lang` (en, es, de, fr, it, ja, zh, pt of Portugal). Exit code **0** when the files pass, **1** when the verification is not passed (at least one error) or the command could not run (an input that cannot be read or a profile that does not exist), **2** for a wrong call. Warnings and notes do not fail the files.

The JSON also carries a `verdict`: `failed` when a finding is an error, `inconclusive` when no finding is an error but a check was skipped (`PHOENIX-GDF-009`), a layer a check needs was missing (`PHOENIX-GDF-010`) or the figures of the profile were not verified (`PHOENIX-GDF-011`), and `confirmed` only when every check was done against a verified profile; `confirmed_findings` and `inconclusive_findings` count the findings that were measured and the notes about checks that could not be made. A profile that asks for a ring without a drill file, for a mask check with an outer copper layer that has no mask file, or for the legend over pads with no legend file at all reports the layer as missing. The exit code does not change. Every finding can also be turned into the common diagnostic of the suite (`finding_diagnostic`, with the layer as its location and the numbers as arguments), where a check that could not be made is marked as inconclusive.

Without `--config`, `config/gerber_dfm.cfg` is read when it is there under the folder where the program runs, and the run says so.
