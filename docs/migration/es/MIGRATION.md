# Guía de migración: si viene de EAGLE o de KiCad

Esta página pone las ideas y comandos de EAGLE y KiCad junto a los de este programa, dice qué se lee y qué se escribe, y qué se pierde. El programa es un prototipo: nada de lo que sigue se ha comparado con EAGLE ni con KiCad en diseños reales. Empiece por `phoenix help`.

## Comandos equivalentes

| Lo que hace | En EAGLE | En KiCad | Aquí |
|---|---|---|---|
| Comprobación de reglas de diseño | DRC | Design Rules Checker | `phoenix check`, `phoenix check --advanced` |
| Comprobación de reglas eléctricas | ERC | Electrical Rules Checker | `phoenix erc` |
| Placa frente a esquema | Forward & Back Annotation | Update PCB from Schematic | `phoenix connectivity`, `phoenix sync`, `phoenix annotate` |
| Conexiones por rutar | RATSNEST | ratsnest | `phoenix ratsnest` |
| Rutear | ROUTE, AUTO | interactive router, Freerouting | `phoenix route`, `phoenix boardedit`, `phoenix autoroute` |
| Archivos de fabricación | CAM Processor | Plot, Fabrication Outputs | `phoenix export`, `phoenix fabpack` |
| Lista de materiales y posición | ULP | BOM and position files | `phoenix bom`, `phoenix pnp`, `phoenix stencil` |
| Panel | ULP | KiKit and similar | `phoenix panel` |
| Ejecutar un script | SCRIPT, RUN | Python console | `phoenix script run` |
| Editar una biblioteca | Library editor | Symbol and Footprint editors | `phoenix libedit`, `phoenix footprint`, `phoenix ipc` |
| Simular | SPICE export | ngspice | `phoenix netlist`, `phoenix sim` |

## Qué se lee y qué se escribe

| Archivo | Lectura | Escritura |
|---|---|---|
| EAGLE `.sch`, `.brd`, `.lbr` (XML) | `eagle-import --to-board`, `eagle-check` y todos los comandos que toman una placa o un esquema | placas y esquemas como XML de EAGLE: `boardedit`, `sync --apply`, `annotate --apply`; bibliotecas: `libedit`, `footprint`, `ipc` |
| EAGLE binary `.lbr` (versiones 3 a 5) | `libedit` | no |
| EAGLE binary `.brd` (versiones 3 a 5) | ventana, proyecto de la suite, las órdenes que toman una placa; `eagle-convert xml` | no |
| EAGLE binary `.sch` | no | no |
| EAGLE `.dru` | `check --rules-dru`, `eagle-convert dru-to-rules` | `eagle-convert rules-to-dru` |
| EAGLE `.cam` | `cam-import`, `eagle-convert cam-to-profile` | - |
| EAGLE `.scr` | `script run`, `script report` | - |
| EAGLE ULP | no | - |
| KiCad 6 - 9 `.kicad_pro`, `.kicad_sch`, `.kicad_pcb`, `.kicad_sym`, `.kicad_mod` | `kicad-read`, `kicad-import`; `.kicad_pcb` y `.kicad_sch` también en los comandos que toman una placa o un esquema | KiCad 8: `kicad-export` |
| KiCad 4 y 5 `.sch`, `.net`, `.cmp`, `.pro`, `.brd` | `kicad-legacy-import` (informe; `--to-board` crea una placa nueva desde `.brd`, `.net`, `.cmp` o `.sch`) | no |
| Gerber X2, Excellon | `gerber-import`, `gerber-check` | `export`, `fabpack`, `panel` |
| ODB++ (`.tgz`, `.tar`, `.zip`) | `odb-import`, `odb-import --to-board` | no |
| Altium Designer `.PcbDoc` (binario) | `altium-import` (`--to-board` escribe la placa), la ventana y los comandos que reciben una placa; no se leen textos, cotas, reglas, clases, máscara y pasta, planos negativos ni capas mecánicas | no |
| DXF R12 | `dxf-import` | `dxf-export` |
| Specctra DSN, SES | SES: `autoroute` | DSN: `autoroute` |

## Qué se pierde

* El modelo de diseño no guarda gráficos de KiCad, buses, marcas de no conexión, la configuración de la placa, el cobre relleno de las zonas, las zonas de exclusión ni los modelos 3D; los lectores los cuentan como omitidos y lo dicen en el informe.
* EAGLE: los esquemáticos binarios no se leen (las bibliotecas y las placas binarias sí, `EAGLE_BINARY.md`), los programas ULP solo se ejecutan en parte (`phoenix ulp report` dice qué usa un programa, si la lista de nombres lo cubre y si el evaluador lo ejecuta; `phoenix ulp run` ejecuta cálculo puro y recorridos de solo lectura, y nunca un archivo, un comando ni un cambio del diseño), y `phoenix eagle-check` lista los elementos que el modelo simplifica, con códigos en ocho idiomas.
* Nada se escribe sobre una entrada: una conversión siempre crea un archivo nuevo.

## Primeros pasos

1. Lea su proyecto con `phoenix kicad-import` (KiCad) o `phoenix eagle-check` (EAGLE) y lea el informe.
2. Compruébelo con `phoenix check --rules ARCHIVO` (los límites de sus reglas, o `phoenix eagle-convert dru-to-rules` para un archivo de reglas de EAGLE) y `phoenix erc`.
3. Escriba los archivos de fabricación con `phoenix export` y compárelos con los de su herramienta habitual antes de fiarse de ellos.

## Véase también

* [docs/KICAD_IMPORT.md](../../KICAD_IMPORT.md)
* [docs/KICAD_EXPORT.md](../../KICAD_EXPORT.md)
* [docs/EAGLE_DEEP.md](../../EAGLE_DEEP.md)
* [docs/SCRIPT.md](../../SCRIPT.md)
* [docs/EXPORT.md](../../EXPORT.md)
* [Glosario](../../glossary/es/GLOSSARY.md)
* [Tutoriales](../../tutorials/es/README.md)
* [English](../../MIGRATION.md)
