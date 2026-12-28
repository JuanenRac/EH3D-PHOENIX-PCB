# EH3D-PHOENIX-PCB: 3D assembly with component models

The crate `eh3d-phoenix-assembly3d` and the command `phoenix assembly3d` put the components of a board on the board in three dimensions, with a model for each footprint taken from a table on the computer, and check the result for collisions and height (requirement PPCB-026, the 3D view and the mechanical export). The viewer has the scene as data in `eh3d_phoenix_viewer::scene3d`.

**State: prototype.** It has been tried on boards made by hand and on STEP and VRML files written by the tests, never on a model from a component maker or a library, nothing has been compared with what another CAD program shows, and no CAD program has opened the files it writes. The shape of a model is drawn and exported; the checks are still between the boxes that enclose the components, not between the real shapes.

Nothing is invented. A STEP shape that cannot be read is replaced by the box that encloses it and a finding says so; a footprint with no model is left out of the scene and a finding says so.

## The table of models

A CSV file (`--models FILE`) with a header line, the columns `footprint` and `model` and, when they are wanted, `dx_mm`, `dy_mm`, `dz_mm`, `rot_x_deg`, `rot_y_deg`, `rot_z_deg`, `scale`, `scale_x`, `scale_y` and `scale_z`.

```
footprint,model,dx_mm,dy_mm,dz_mm,rot_z_deg,scale
R0603,box:1.6x0.8x0.5,,,,,
SOIC8,parts/soic8.step,-2.45,-1.95,,90,
LED5,parts/led5.wrl,,,,,
```

* `model` is the name of a STEP or VRML 2.0 (`.wrl`) file, relative to the folder of the table (an absolute path and `..` are refused, `PHOENIX-3D-008`), or `box:LxWxH`, a plain box in millimetres that you give: centred on the origin of the footprint in the board plane and standing on the board from height 0.
* The model is first scaled: `scale` for the three axes, or `scale_x`, `scale_y` and `scale_z`, which win over it; empty is 1, and a scale is above 0 and up to 1000 (no mirroring).
* Then it is turned around the x, the y and the z axis of the footprint, in that order, by `rot_x_deg`, `rot_y_deg` and `rot_z_deg`, counter-clockwise seen from the end of each axis; empty is 0. Any angle is accepted; multiples of 90 are exact. Other programs may count these angles the other way round, so check a turned model by eye.
* Then it is moved by `dx_mm`, `dy_mm` and `dz_mm`; empty is 0.

A model is given to a footprint by this table, written by hand or from what a KiCad file names in its footprints: `eh3d_phoenix_kicad::read_footprint_models` reads the `(model ...)` of a `.kicad_mod` or `.kicad_pcb` file and `to_table` writes it in the columns above (`docs/KICAD.md`, "The 3D models of the footprints"). There is no command for it yet.

## What is read from a model file

The shape is read by the crate `eh3d-model3d` of EH3D-CORE-LIBS as coloured triangles. A file that starts with `#VRML V2.0` (or is named `.wrl` or `.vrml`) is VRML; any other one is STEP.

### VRML 2.0

Read from the specification ISO/IEC 14772-1: `Transform` and the other grouping nodes, `Switch` and `LOD` (its first level), `DEF` and `USE`, `Shape` with the diffuse colour of its `Material`, `IndexedFaceSet` (with colours of faces; colours of corners are reduced to one for each face), `Box`, `Cylinder`, `Cone` and `Sphere`. One unit of the file is `vrml_unit_nm`, 2.54 mm by default: the specification says metres, but the footprint libraries that use VRML write tenths of an inch. The z axis of the file is the height.

Textures, extrusions, elevation grids, lines, points, texts, inline files and prototypes are not read: `PHOENIX-3D-020` names what was left out and the rest is shown. A damaged file, or one with nothing to show, is `PHOENIX-3D-019` and its components are left out.

### STEP

The solids of a boundary representation (`MANIFOLD_SOLID_BREP`, `BREP_WITH_VOIDS`, `FACETED_BREP`) with flat, cylindrical, conical, spherical, whole toroidal and B-spline faces, edges on lines, circles, ellipses and B-splines, and the colours of solids and faces. A STEP assembly is shown with each part in every place the file gives it (`NEXT_ASSEMBLY_USAGE_OCCURRENCE` with its transformation, or mapped items); `PHOENIX-3D-021` says that the places have only been checked against files written for the tests. The reader is the one of EH3D-PHOENIX-CAD.

What it does not take (an open shell, a part of a torus, a hyperbola, a part placed with no transformation and others) refuses the shape of the whole file. The component is then the box of the simple reader below, with `PHOENIX-3D-005` and the reason; for an assembly that box may be in the wrong place, as it does not move the parts.

### The box of a STEP file

When the shape cannot be read, only the least that a component needs is taken: the box that encloses its solid, in nanometres, from the decimal text of the file and its length unit (milli, centi, deci or micro metres, metres, and the inch), with no floating-point number. The reader looks at the entities of the `DATA` section, the points of the vertices, the lines, the planes and the circles. It sorts the solid in four kinds:

| Kind | What the file has | The box |
|---|---|---|
| box | 8 vertices on 2 values of each axis and 6 plane faces | the solid itself |
| polyhedron | straight edges and plane faces | exact: the box of the vertices |
| curved | circles and cylinders as well | the circles taken by their centre plus and minus the radius on each axis, so it may be larger than the solid |
| approximate | a surface or a curve this reader does not know (a spline, a sphere, a cone) | the box of every point of the file; it may not enclose the solid |

Every kind but the first gives `PHOENIX-3D-005` and names what was replaced. A file with no vertex and no circle has no geometry (`PHOENIX-3D-006`); a file that is not a STEP file or is malformed is `PHOENIX-3D-003`; a unit it does not know is `PHOENIX-3D-004`. A model that cannot be read leaves its components out, once for the file and not once for each component.

## The scene

The scene has no screen and no window of its own; the viewer draws it. The board lies between height 0 and its thickness, the thickness of the stack-up (`--stackup FILE`, the job file of `phoenix stackup`) or `default_board_thickness_nm` with the information `PHOENIX-3D-013`.

* A component on the top side stands on the top of the board, from the height its model starts at.
* A component on the bottom side hangs below height 0 with its model turned upside down; its box is mirrored along x before it is turned by the rotation of the component (the rotation the board file stores).
* The box of a component is the box of its model, scaled, turned and moved by the table, turned by the footprint and put at the place of the component. When the shape was read, it is put there the same way, corner by corner, and the box encloses it. Rotations that are a multiple of 90 degrees are exact; any other angle goes through the sine and the cosine and is rounded to the nanometre.
* The shapes of all the components together have at most `max_scene_triangles` triangles; a component past that is drawn as its box (`PHOENIX-3D-017`). One model file has at most `max_model_triangles`.

## The checks

* **Collisions** (`PHOENIX-3D-010`, an error): two boxes that overlap by more than `min_overlap_nm` in the board plane and in height. Boxes that only touch never collide. The plane test is the separating-axis test on the edges of both quadrilaterals, in 128-bit integers.
* **Height** (`PHOENIX-3D-011`, an error): a component that stands higher above the top of the board, or hangs lower below the bottom, than `max_component_height_nm` (the room of your enclosure; 0 turns it off).
* **Outline** (`PHOENIX-3D-012`, a warning): a corner of a box outside the outline of the board (`check_outline`).

A run lists at most `max_findings` findings of each kind and says how many more there were (`PHOENIX-3D-017`).

## The command

```
phoenix assembly3d [--config FILE] --models FILE [--stackup FILE] [--obj FILE] [--step FILE]
                   [--glb FILE] [--json-file FILE] [--json] [--lang CODE] <board>
```

It is a dry run: without `--obj`, `--step`, `--glb` and `--json-file` nothing is written, and the text report goes to the screen (`--json` prints the JSON instead). Each of the three options writes a new file; a file that exists is never replaced, the input included, and when one of them exists none is written. The default settings file is `config/assembly3d.cfg` when it exists. Exit codes: 0 done, 1 a check found an error or an input or an output could not be used, 2 wrong use.

## The export

`--glb FILE` writes the same prisms as a binary glTF 2.0 file with a profile of our own, `phoenix-board-glb/1`, written from the glTF specification and tested by the conformance tests of `src/glb.rs`: one scene; one node, one mesh and one triangle primitive for each prism, in the order of the OBJ; the name of the prism is the name of the node and its stable identifier (`extras.id` is `phoenix:<name>`, and two prisms with one name are refused); positions in metres as 32-bit floats with the axes of glTF (the height of the board is Y); a flat normal for each face and 32-bit indices; the bounds of every position accessor; one material for each role told by the start of the name (`copper`, `mask`, `silk`, `dielectric`, `board`, anything else `part`) with the colours of `config/glb_profile.cfg`; `asset.extras` carries the profile and the metadata the caller gives. There is no date, host or program version, so the same scene gives the same bytes. A concave outline is cut into triangles by ear clipping; a prism that crosses itself, has no height or no area is refused with its name. **Not in the file yet:** the drilled holes (the faces are not cut), the copper, the mask, the legend and the dielectrics as layers of the board (the scene has the board as one prism and the components as boxes), A component with the shape of its model is written after the prisms as one node with one primitive for each colour of the model (materials `colour_rrggbb`, turned to the linear values of glTF).

The OBJ and the STEP file hold the board as a prism of its outline and thickness, in millimetres, in the same order every time and with no date or program version. The OBJ has each component with its shape when it was read (triangles, no colours), and as a box otherwise. The STEP file has every component as a box. `PHOENIX-3D-018` says what is simplified: no copper, no pads, no holes, and which components are boxes. The STEP file is a boundary representation with plane faces and straight edges (one solid for each prism); it has only been checked for its structure (header, entity numbers, references, counts).

The JSON report (`phoenix-assembly3d/1`) has the board, each component with its corners, heights and where its box came from, the collisions and the findings; every length is an integer number of nanometres.

## The codes

`PHOENIX-3D-001` to `PHOENIX-3D-021`, with their titles in the eight languages; the table is in `docs/ERROR_CODES.md`.

## What it does not do

* The checks do not use the shape of a component: two parts that fit one inside the box of the other are reported as colliding.
* It does not read textures, VRML extrusions or prototypes, or STEP surface models and tessellated geometry, and the STEP export does not carry the shapes.
* It does not check a component against an enclosure; the enclosure lives in EH3D-PHOENIX-CAD.
* It draws nothing itself: the 3D window of the viewer (`docs/VIEWER.md`) draws the scene, and it is a prototype that has never been seen on a screen.

## The outline for the programs of enclosures

The module `outline2d` makes the artifact that the branch `pcb/` of an `.eh3d` project carries (`docs/VIEWER.md`). It uses the scene of the assembly with the table of models, the setting `default_board_thickness_nm`, and two settings of its own: `connector_prefixes` (J,CN,X) and `connector_edge_nm` (3000000). The openings and keep-out areas of the board are in the artifact too, which is then version 2 (`docs/KEEPOUTS.md`); the module `take` reads such a file back into a board.
