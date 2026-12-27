# Omnimotion hardware

Rev B of the Omnimotion board: a three-axis stepper motion controller built
around an ESP32-S3 module and three TMC2209 drivers.

![Omnimotion Rev B, top view of the PCB](generated/omnimotion_pcb_top.jpg)

One board is meant to serve every project in the family, so the I/O is
deliberately generic rather than tuned to any single machine — three axes, six
endstops, two switched output channels, an analogue input, and a pair of I²C
headers for whatever a given build needs.

Simplicity is a hard design constraint here rather than an afterthought: five
IC part numbers, one FET part number, one Schottky part number, and nothing on the board
that one person cannot reflow on a hot plate and reason about without a block diagram.
[`DESIGN_NOTES.md`](DESIGN_NOTES.md) keeps the honest accounting of what that
constraint costs.

## Specifications

| | |
| --- | --- |
| MCU | ESP32-S3-WROOM-1-N16R8 — dual core, 16 MB flash, 8 MB octal PSRAM, Wi-Fi/BLE, native USB |
| Axes | 3 × TMC2209-LA-T on a shared single-wire UART bus, with StallGuard4 for sensorless homing |
| Motor current | ≤ 1.4 A RMS per axis continuous, set in firmware over UART, on 0.11 Ω 2512 shunts |
| Input | 12–24 V DC via barrel jack or screw terminal, behind a 6.3 A replaceable fuse and a TVS clamp |
| 5 V rail | 3 A buck off the motor rail, multiplexed against USB with the buck as priority; 2.5 A usable |
| 3.3 V rail | Linear regulator, ~0.5 A usable |
| Endstops | 6 direct-GPIO inputs, dry contact or 3.3 V hall sensor, with polarity and role set per connector; E0 and E1 have a fast filter for fork optical sensors |
| Outputs | 2 discrete low-side switches, 1 A each — one on 5 V, one on the 12–24 V rail |
| Other I/O | Analogue input, I²C OLED header, I²C expansion header, on-board status RGB pixel ahead of an addressable strip output, aux power take-off |
| PCB | 4 layers, 1.6 mm FR-4, ENIG |
| Assembly | 0603 minimum, 52 BOM lines covering 173 placed parts and 14 bare test pads, sized for one stencil and a hot plate |

Fourteen test points, all on the top side, cover every rail and every bus worth
scoping. Three GPIOs are spare: GPIO15, and the strapping pins GPIO45 and GPIO46.

## Connectors

| Ref | Part / pitch | Function |
| --- | --- | --- |
| J1 | DC-005 barrel, 5.5/2.1 mm | 12–24 V DC input |
| J2 | 2-pin screw, 2.54 mm | 12–24 V DC input, high current |
| J4 | USB-C 2.0 | USB data and 5 V |
| J5 | 4-pin header, 2.54 mm | Console / spare UART |
| J6 | 4-pin header, 2.54 mm | I²C OLED |
| J7 | 4-pin header, 2.54 mm | I²C expansion |
| J8–J10 | 4-pin header, 2.54 mm | Stepper motors M0–M2 |
| J11–J16 | 3-pin header, 2.54 mm | Endstops, min and max per axis |
| J17 | 3-pin header, 2.54 mm | Analogue input |
| J18 | 2-pin screw, 2.54 mm | OUT1, 5 V low-side |
| J19 | 2-pin screw, 2.54 mm | OUT2, 12–24 V low-side |
| J20 | 3-pin screw, 2.54 mm | Addressable RGB strip |
| J21 | 4-pin screw, 2.54 mm | Aux power take-off |
| SW1 / SW2 | 3 × 6 mm tactile | Reset, and the boot strap for flashing |

## What is in this folder

| Path | Contents |
| --- | --- |
| [`kicad/`](kicad/README.md) | The KiCad 10 project, and the source of truth for the design: the nine-sheet schematic and the routed four-layer, 73 × 84 mm PCB |
| [`DESIGN_NOTES.md`](DESIGN_NOTES.md) | Design rationale, datasheet verification, layout constraints, known risks |
| `generated/` | The bill of materials and the PCB renders, built from `kicad/` by the scripts below |
| `scripts/` | The Python scripts that check and generate everything in `generated/` |
| `LICENSE` | CERN-OHL-P-2.0, covering everything in this folder |

The schematic sheets are ordered so you can read them front to back: 1 is the
root sheet that holds the other eight, 2 and 3 are input protection and the
supplies, 4 is the MCU, 5–7 are one axis each, 8 is the endstops and the I²C
headers, and 9 is the outputs, test points and bring-up order.
`DESIGN_NOTES.md` has the full index.

### Generated files

| File | What it is | Made by |
| --- | --- | --- |
| `generated/omnimotion_BOM.csv` | The bill of materials: a row per part, with the manufacturer part, the JLCPCB (LCSC) code, the KiCad footprint, the sheets it appears on and the datasheet rating that justifies it | `scripts/gen_bom.py` |
| `generated/omnimotion_pcb_{top,angle}.jpg` | 3D renders of the PCB | `scripts/render_pcb.py` |
| `generated/omnimotion_footprints.{html,pdf}` | A printable parts list and every distinct footprint drawn at 1:1, to lay the real parts on before you order the PCB | `scripts/gen_footprint_sheet.py` |
| `generated/omnimotion_assembly_guide.{html,pdf}` | A printable assembly guide, described below | `scripts/gen_assembly_guide.py` |

The BOM and the renders are committed. The footprint sheet and the assembly
guide are not: generate them yourself (see below). The PDFs need Google Chrome
to be installed; without it you get the HTML only.

The assembly guide starts with section 0, the six parts that need a hot plate
(U1–U3, U4, U5, U7), which you do first. The other 11 sections each get one
printed A4 page with a black-and-white top view showing only that section's
parts, a table of the parts in the order to solder them (crowded pads first,
connectors last), the test to pass before the next section, and the stop
conditions. A probe-point table closes it.

### Scripts

| Script | What it does |
| --- | --- |
| `gen_bom.py` | Builds the BOM from the KiCad schematic |
| `gen_footprint_sheet.py` | Builds the footprint sheet from the BOM and the footprints placed on the PCB |
| `gen_assembly_guide.py` | Builds the assembly guide from the schematic |
| `check_kicad.py` | Checks every schematic value and footprint against the BOM, and the PCB against the schematic |
| `render_pcb.py` | Renders the PCB to JPEG, or exports it as a STEP (and optionally GLB) 3D model, through Docker |
| `export_fabrication.py` | Exports the JLCPCB Gerber zip, assembly BOM and placement file with KiBot, through Docker |
| `gen_3d_models.py` | Builds the STEP models the KiCad library lacks (L1, F1), with CadQuery |
| `kicadlib.py` | Read-only KiCad file parsing, shared by the scripts above |

## Regenerating the deliverables

Edit the schematic in KiCad, then run these from this folder. Apart from
`render_pcb.py`, `export_fabrication.py` and `gen_3d_models.py`, the scripts need
nothing beyond a Python 3 interpreter: they read the KiCad files directly.

```bash
cd hardware
python3 scripts/gen_bom.py              # rebuild the BOM
python3 scripts/check_kicad.py          # schematic, BOM and PCB must agree; exits non-zero if not
python3 scripts/gen_assembly_guide.py   # rebuild the assembly guide
python3 scripts/gen_footprint_sheet.py  # rebuild the footprint sheet
```

- **`gen_bom.py`** fails loudly on a value with no BOM entry, so every placed
  part is on a BOM line. Add `--check` to regenerate in memory and fail if the
  committed CSV is stale.
- **`check_kicad.py`** reports schematic values with no BOM line, footprints that
  differ from the one the BOM names, and any part, footprint or pad net where the
  PCB has drifted from the schematic.
- **`gen_assembly_guide.py`** takes its section lists from the script itself,
  written by hand in solder order. A new part must go into exactly one step of
  one section, or the script stops.
- **`gen_footprint_sheet.py`** draws the footprint each BOM line names, from the
  PCB's own copy when it has one (compared pad by pad with the library) and from
  the library otherwise. The library is the project's `.pretty` folder or the
  KiCad library downloaded into `build/footprints/`. References that are missing
  from the PCB, or that sit on another footprint there, are flagged in red.
  Capacitors show their voltage and dielectric.

### Rendering the PCB

```bash
python3 scripts/render_pcb.py images
python3 scripts/render_pcb.py models board.step --glb board.glb
```

`images` rewrites the two `generated/omnimotion_pcb_*.jpg` images from
`kicad/omnimotion.kicad_pcb`. Adjust the angle, zoom or size in `VIEWS` at the
top of the script.

`models` exports the board body, component models and soldermask as a STEP (for
CAD) and, with `--glb`, a GLB (for viewers, about 95,000 triangles; decimate it before
animating it in a browser), to paths you give, since the files are several
megabytes.

Only Docker is needed: `kicad-cli` runs in the amd64 `kicad/kicad:10.0` image,
which takes about a minute and a half under emulation on Apple Silicon. The 3D
models the PCB names are downloaded once into `build/3dmodels/`.

Five parts have no exact model in the KiCad library:

- The buck inductor (L1) and the Littelfuse 154 fuse holder (F1) use the
  project's own models in `kicad/Omnimotion.3dshapes/`, built from measured and
  datasheet dimensions by `scripts/gen_3d_models.py` (run it with
  `uv run --python 3.12 --with cadquery python3 scripts/gen_3d_models.py`).
- The Kycon barrel jack (J1), the TMC2209 VQFN-28 (U1–U3) and the LMR33630
  HTSOP-8 (U4) point at the closest library models, so their 3D shapes are
  approximate. The QFN model has a 3.35 mm exposed pad against the footprint's
  3.7 mm.

### Exporting for fabrication

```bash
python3 scripts/export_fabrication.py build/jlcpcb
```

This runs [KiBot](https://github.com/INTI-CMNB/KiBot)'s JLCPCB template
(configured in `kicad/omnimotion.kibot.yaml`) on a copy of the project and
writes the three files a JLCPCB assembly order takes:
`omnimotion_gerbers.zip` (Gerbers, paste layers and drill files),
`omnimotion_bom.csv` and `omnimotion_cpl.csv`, with placement rotations
corrected to JLCPCB's footprint orientations. The LCSC codes come from each
symbol's `LCSC` field in the schematic; `gen_bom.py` fails if a part lacks one
or two parts of one BOM line disagree. The files on disk are not modified.

## Building one

1. **Order.** Every orderable line carries an LCSC code, so the board goes
   into one JLCPCB assembly cart. Passives are basic-library parts where one
   exists at the value and voltage. The four lines that do not are the PCB
   itself, the bare test pads, the mounting hardware and the optional driver
   heatsinks.

   JLCPCB assembly quote for 2 boards, December 2026: €179.39 in total.

   | Item | Price |
   | --- | --- |
   | Setup fee | €24.11 |
   | Stencil | €7.74 |
   | Components (47 lines) | €75.16 |
   | Feeder loading | €60.95 |
   | SMT assembly | €2.54 |
   | Hand-soldering labour | €3.38 |
   | Manual assembly | €1.95 |
   | X-ray inspection | €3.09 |
   | Packaging | €0.47 |

   Too expensive for two boards, so they are assembled by hand.
2. **Assemble.** Nothing is smaller than 0603 and there is exactly one FET part
   number and one Schottky part number on the board. Screw terminals, the USB-C
   hold-down and the 2.54 mm headers stay through-board on purpose: a yanked
   motor or endstop cable will lift an SMD pad. The motor headers are unkeyed,
   so mark pin 1 and never hot-plug a motor.
3. **Bring up in the printed order.** Generate the assembly guide with
   `python3 scripts/gen_assembly_guide.py` and print it. It lists the order
   section by section — rails before ICs, the MCU before any driver, one driver before
   three. TP1–TP4 are the rail-by-rail power check and are worth doing before
   an IC goes on.
4. **Before ordering the PCB**, confirm the buck inductor footprint against the
   part you actually bought, and run DRC with your fab's real constraints.

### Boards from the first PCB order (Rev A.1)

Five boards have arrived from JLCPCB, fabricated from the Rev A.1 design.
Placement differs from Rev B, and so do some footprint sizes (1206 and 0805
capacitors where Rev B has 1210 and 0603). The Rev A.1 BOM and footprint sheet
are not in the current history; the files in `hardware/generated/` are Rev B,
so don't assemble a Rev A.1 board from them. You can also tell one by the
missing R65 next to C5 and J3. Beyond the layout, four
things differ; check each one while you assemble:

1. **C55 and C56 are 10 nF, not 100 nF.** The board doesn't print values, and
   the footprints are the same 0603, so fit the 10 nF part (GRM188R72A103KA01D,
   its own BOM line) on the E0 and E1 filters. A board already built with
   100 nF there needs both swapped. Left at 100 nF, the release lags the beam
   by over a millisecond, and a fork optical sensor's short pulses go missing.
2. **R65 has no pads.** Fit the 1 kΩ in the e-stop cable instead: any 1/4 W
   through-hole 1 kΩ in series with the wire into J3 pin 2 (`A SENSE`), as
   close to the terminal as it goes, sleeved in heat shrink. With it, the
   closed button reads 0.30 V, like a closed endstop. Leave the trace uncut:
   between the terminal and C5 it runs under the terminal block body. Without
   the resistor the board still works, but the sense line has no series
   protection.
3. **The RGB and AUX POWER labels are on the wrong terminals.** "RGB" sits
   beside J21 and "AUX POWER" above J20. Ignore the words and count the pins:
   the 3-pin terminal (J20) is the RGB strip (`+5V / DATA / GND`), and the
   4-pin one (J21) is the aux power take-off (`VMOTOR / 5V_SYS / 3V3 / GND`).
   An RGB strip wired to J21 by its label gets 12–24 V on its supply pin.
4. **In1 has a void under L1.** The inductor's keepout covered all four
   layers, so the ground plane under the buck inductor is missing. There is
   nothing to rework. When the buck first comes up (its section of the
   assembly guide), check `5V_BUCK` at TP2 on a scope for ripple and ringing on the
   switching edges before fitting the drivers.

## Limits worth knowing before you build

No board has been assembled yet, and the board has no overvoltage protection on
the motor rail, no emergency stop, and a current rating
that depends on thermals. [Known risks and open items](DESIGN_NOTES.md#known-risks-and-open-items)
is the one list of what limits what you can safely do with it; read it before
you build.

## Going deeper

[`DESIGN_NOTES.md`](DESIGN_NOTES.md) is the engineering record: which datasheet
was consulted for what and where one changed the plan, the driver-enable
chain, the power budget rail by rail, the pin map the firmware
depends on, the part vocabulary for home assembly, KiCad stackup and routing
constraints, and the open risks.

The firmware that drives this board is in [`../software/`](../software/README.md).
