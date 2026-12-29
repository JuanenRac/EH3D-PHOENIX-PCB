# 0007: polygon offsets and boolean operations come from the general library, with a benchmark of degenerate cases

Status: accepted for the choice of the implementation. The benchmark has been run (see "What was measured") and found that the offset of the general library refuses some inputs and is much slower than the published candidates. Whether to keep the decision is pending a review by the project owner (to be confirmed).

## Context

Checks of Gerber files, copper zones, offsets for clearance and the comparison of shapes need boolean operations and offsets of polygons and polylines with arcs. The development plan names the candidates `geo`, `lyon`, `cavalier_contours`, `i_overlay` and `Clipper2`, and asks for the choice to be made on robustness with degenerate input (touching edges, zero-area slivers, collinear points, coincident vertices), performance and licence compatibility with GPL-3.0-or-later.

## Options

* **A published crate** for each operation (several candidates). Less code to own; each has its own handling of degenerate input, its own number type (floating point) and its own release rhythm, and a young crate is a risk that needs its own record.
* **An implementation of our own in the general library of the suite** (`eh3d-geometry` in EH3D-CORE-LIBS: polygon, offset, boolean, arc fitting), with a named tolerance and grid. More code to own; the behaviour on degenerate input is ours to test, and it is shared by every program of the suite.

## Decision

The project uses the implementation of the general library (`eh3d-geometry`), not a published crate. The tolerance and the grid of the geometry are settings (`config/gerber_dfm.cfg` for the checks of Gerber files), never constants buried in the code. A published crate may be adopted later for one operation if the benchmark below shows a real gain, with its own record.

## Consequences

* The design domain stays in integer nanometres (`docs/adr/0003-integer-nanometre-coordinates.md`); the geometry library works in floating point inside a check and returns findings with positions rounded to nanometres.
* The measured width of a sliver is an estimate and is reported as such.
* Until the benchmark exists, the checks say that their figures are not compared with another tool.

## What was measured

`tools/geometry_compare` (a tool on its own, not part of the program; the workflow `Geometry comparison` runs it) gives the same shapes to `eh3d-geometry` 0.2.3, `i_overlay` 9.5.0 and `clipper2` 0.6.1 (a wrapper of a C++ library). The figures below come from one run of a release build on a hosted Linux runner with 4 processors (AMD EPYC 9V74). The fixtures and the boards are made up by the tool; none comes from a real design.

**Degenerate cases.** 17 fixtures: overlapping, shared edge and corner, identical, contained, hole, ring of no area, edges 1e-9 mm apart, a sliver of 1e-5 mm, collinear and repeated points, tiny arcs, two circles of 2000 sides, a ring that crosses itself, a spike, far from the origin, shapes 1e6 mm apart, a comb over bars.

* Union, intersection and difference: the three give the same areas (within 0.000001 mm2) in 16 fixtures. They differ only on the ring that crosses itself, which is not valid input: union, intersection and difference are 36, 0 and 0 mm2 with `eh3d-geometry` and 68, 18 and 32 mm2 with the other two. It does not refuse that input, and why it differs was not analysed.
* No property failed (union not smaller than a part, intersection not larger, union + intersection = A + B, difference + intersection = A, offset by zero changes nothing).
* Offset by +0.5 mm and -0.2 mm: the areas agree to about 0.001 mm2, with two exceptions. `eh3d-geometry` **refuses a circle of 2000 sides** ("edges of the result could not be joined into rings"), which the other two offset; and on the crossing ring it gives an empty result.

**Time**, in seconds: the union of the copper of a made-up board (round and square pads and tracks), then that union grown by 0.2 mm.

| Shapes | Library | Union | Offset |
| --- | --- | --- | --- |
| 100 | `eh3d-geometry` | 0.012 | 0.214 |
| 100 | `i_overlay` | 0.0007 | 0.0024 |
| 100 | `clipper2` | 0.0005 | 0.0017 |
| 1000 | `eh3d-geometry` | 0.359 | 4.35, refused |
| 1000 | `i_overlay` | 0.0081 | 0.028 |
| 1000 | `clipper2` | 0.0076 | 0.032 |
| 4000 | `eh3d-geometry` | 4.38 | 16.6, refused |
| 4000 | `i_overlay` | 0.028 | 0.113 |
| 4000 | `clipper2` | 0.050 | 0.226 |

The three give the same union area (within 0.0001 mm2) and, on 100 shapes, offset areas within 0.0004 mm2.

**What follows.** The booleans of the general library agree with the candidates on valid input but are 17 to 155 times slower. Its offset is 90 times slower on the smallest board and **does not finish the two larger ones**: a check that needs such an offset ends with an error and gives no result. This meets the condition of "Decision" for reviewing the offset operation. The options are to repair the offset of the general library, or to use a published crate for it (`i_overlay` is pure Rust; `clipper2` needs a C++ build), with its own record.

## What has to be done before this is closed

* The choice above for the offset, by the project owner.
* The comparison of clearances with the result of another CAM tool on files that the owner provides.

Review date: when the offset is settled.
