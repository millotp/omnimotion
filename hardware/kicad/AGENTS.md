# Working on the Omnimotion KiCad project

Notes for agents editing `omnimotion.kicad_pcb` / `omnimotion.kicad_sch`
without a local KiCad install. Everything runs through the official KiCad 10
Docker image. Paths below are relative to `hardware/` unless stated.

Read `../DESIGN_NOTES.md` (stackup, zoning, must-follow layout rules, trace
widths) and `../README.md` before moving anything. Don't change the schematic
when the task is a board change, and don't touch `software/` as part of
hardware work.

## KiCad in Docker

```bash
docker run --rm --platform linux/amd64 -v "$PWD":/hw -w /hw kicad/kicad:10.0 \
  bash -c "ulimit -c 0; kicad-cli version"
```

- **amd64 only.** On Apple Silicon it runs under emulation: a DRC takes about
  5 s, a 3D render about 40 s per view.
- **`ulimit -c 0` before any `python3` that imports `pcbnew`.** The interpreter
  segfaults on exit and otherwise leaves a ~500 MB `core` file in the mounted
  folder. Delete any `hardware/core` you find.
- **Filter the noise.** Python prints leak warnings on exit; pipe through
  `grep -v leak`.
- **Writing output.** Bind-mounted folders aren't reliably writable by the
  container user for `kicad-cli` output. Write to `/tmp` inside the container
  and `cp` the file back to the mount, or use `docker cp` (as
  `scripts/render_pcb.py` does).
- **Project files for DRC.** DRC needs the `.kicad_pro` and `.kicad_dru` next
  to the board under the same base name. To check a scratch board, copy all
  three to `/tmp` first.
- **No 3D models in the image.** `scripts/render_pcb.py` downloads the
  `${KICAD10_3DMODEL_DIR}` models into `build/3dmodels/` and mounts them. The
  project's own models live in `Omnimotion.3dshapes/` and are referenced as
  `${KIPRJMOD}/Omnimotion.3dshapes/...`, which resolves because the whole
  `kicad/` folder is copied into the container.

### kicad-cli commands that worked

```bash
# DRC as JSON (all severities), then summarise violations by type
kicad-cli pcb drc --format json --severity-all -o /tmp/drc.json /tmp/b.kicad_pcb

# Layer preview as SVG; render locally with: rsvg-convert -z 8 -b white p.svg -o p.png
kicad-cli pcb export svg --mode-single --fit-page-to-board --exclude-drawing-sheet \
  --layers Edge.Cuts,F.Cu,F.Silkscreen,F.Courtyard,F.Fab -o /tmp/p.svg board.kicad_pcb

# 3D render (see VIEWS in scripts/render_pcb.py for the angled view)
kicad-cli pcb render --quality high --floor --background opaque --side top \
  --width 2000 --height 2000 -o /tmp/top.jpg board.kicad_pcb
```

To zoom into part of an SVG preview, rewrite its root `viewBox` to the window
you want (board coordinates in mm) before running `rsvg-convert`.

## Project scripts (`scripts/`)

| Script | Use |
| --- | --- |
| `check_kicad.py` | Schematic vs generator and PCB vs schematic, net by net. Must exit 0. |
| `render_pcb.py images` | Regenerates `generated/omnimotion_pcb_{top,angle}.jpg`. |
| `render_pcb.py models a.step a.glb` | Exports the board as STEP and GLB. |
| `export_fabrication.py out.zip` | JLCPCB Gerbers and drills. Refills zones on a copy. |
| `gen_3d_models.py` | CadQuery STEP models for parts the KiCad library lacks (L1, F1). Run with `uv run --python 3.12 --with cadquery python3 scripts/gen_3d_models.py`; CadQuery has no wheel for the newest Python. |
| `gen_bom.py`, `gen_schematic.py`, `gen_footprint_sheet.py` | Design generators. The schematic is generated, so don't hand-edit it. |

## pcbnew Python API notes (KiCad 10)

- Load and save with `b = pcbnew.LoadBoard(path)` and `b.Save(out)`. Units are
  nm, so use `pcbnew.FromMM` / `ToMM`. Points are `pcbnew.VECTOR2I`.
- The board's top-left corner is at (50, 50) mm. The layout scripts work in
  board-relative coordinates and add that offset.
- Use `b.RemoveNative(item)` to delete. `b.Remove` fails in this build on
  its SWIG ownership handling (`thisown`).
- Fill zones with `pcbnew.ZONE_FILLER(b).Fill(b.Zones())` before saving.
  Otherwise the saved board has no copper in its pours and DRC reports false
  "unconnected" items.
- Courtyard: `fp.GetCourtyard(pcbnew.F_CrtYd)`, which returns a polygon set;
  call `.BBox()` on it.
- Hit tests: `pad.HitTest(pos)`, `track.HitTest(pos)`, and
  `zone.HitTestFilledArea(layer, pos)`. Use these to decide whether a via
  actually connects to anything on a layer.
- Thermal reliefs on THT pads come from
  `zone.SetPadConnection(pcbnew.ZONE_CONNECTION_THT_THERMAL)`. Full SMD
  connection with thermals on through-hole pads avoids starved-thermal errors
  on SMD pads. Every pour uses it except islands under 30 mm² (J2's DC_IN
  pad), which can't sink heat and are too small for spokes. Power pours use
  0.8 mm spokes. Mounting holes and exposed-pad thermal vias stay solid
  through their footprint override.
- Speed: every SWIG call is slow. For geometry searches, copy pads, tracks
  and vias into plain tuples once, and filter to the neighbourhood (±5 mm)
  before the inner loop. `finish.py`'s via search went from 60 s to 4 s
  this way.
- DRU net conditions match the board's net names. Global-label nets such as
  `USB_D+` have no sheet path, so use `A.NetName == 'USB_D+'` rather than a
  `/sheet/…` pattern.
- Specctra: `pcbnew.ExportSpecctraDSN(b, "x.dsn")` and
  `pcbnew.ImportSpecctraSES(b, "x.ses")`. The import keeps the existing
  pre-routed copper.

## Autorouting with Freerouting

The Freerouting 2.6.0 CLI (arm64) runs natively in a plain Debian container:

```bash
mkdir -p build/tools && cd build/tools
curl -LO https://github.com/freerouting/freerouting/releases/download/v2.6.0/freerouting-cli-2.6.0-linux-arm64.tar.gz
tar xzf freerouting-cli-2.6.0-linux-arm64.tar.gz   # gives freerouting-cli
cd .. && docker run --rm --platform linux/arm64 -v "$PWD":/w -w /w debian:bookworm-slim \
  /w/tools/freerouting-cli -de route.dsn -do route.ses -mp 100 -mt 4
```

A full route of this board takes about 6–7 minutes.

What matters when preparing the DSN:

- **Protect pre-routed copper.** Change `(type route)` to `(type protect)` in
  the DSN `wiring` section, or Freerouting rips up hand-placed power copper.
- **Forbid vias in SMD pads with keepouts.** Freerouting 2.6 ignores both
  `(control (via_at_smd off))` and padstack `(attach off)`, and drops vias
  into passive, module and test-point pads (93 on this board), which wick
  solder away from the joint. What works is a
  `(via_keepout "" (rect F.Cu x0 y0 x1 y1))` per SMD pad in `structure`
  (µm, y negated). `route.sh` writes the pad boxes to `smd_pads.txt` and
  `dsn_tweak.py` turns them into keepouts. `finish.py` still moves any via
  left in an SMD pad, as a fallback.
- **Give current-carrying nets a class.** Nets with no project netclass are
  routed at the 0.25 mm default. Move them into extra DSN classes with a real
  `(width …)` (µm). The board uses OUT1_SW, OUT2_SW and RGB_5V at 1.0 mm,
  5V_USB and VMOTOR branches at 0.8 mm, and 5V_BUCK sense at 0.3 mm. Net names
  with a sheet path are quoted (`"/Outputs and test points/OUT1_SW"`). Class
  net lists span several lines, so edit the whole `(class … (circuit` block,
  not just its first line.
- **Freerouting ignores zone priority, so planes on one layer must not
  overlap.** Draw split planes (L3: VMOTOR / 5V_SYS / 3V3) as adjacent,
  non-overlapping polygons.
- **It ignores copper keepouts it doesn't understand,** such as the F.Cu
  keepout under the ESP32 module. It does avoid other nets' copper, which is
  why there is a GND F.Cu zone under the module instead of a keepout.
- **Keep tracks off the board edge.** Add 0.7 mm track and via keepouts along
  the edges on all layers, or it routes inside the 0.5 mm edge clearance.

After importing the SES:

- refill the zones;
- delete vias the router left touching a single layer (KiCad reports
  `via_dangling`);
- add GND stitching vias, keeping clear of other-net copper, rule areas and
  every existing via (hole-to-hole);
- run DRC again.

## Board rules worth knowing

- **Clearances and vias:** clearance 0.2 mm; vias 0.6/0.3 mm; edge clearance
  0.5 mm. A plated hole must be 0.3 mm from inner copper, so set zone local
  clearance to 0.3 mm.
- **Netclasses:** MotorPhase 1.5 mm, MotorSupply 2.0, FiveVolt 1.0,
  LogicPower 0.6.
- **Custom DRU rules:**
  - through-hole GND pads may have a single outer-layer spoke, because the L2
    plane connects them too;
  - pours keep 0.5 mm from USB D+/D−.
- **USB pair:** pre-routed in `copper.py`, 0.25 mm traces with a 0.205 mm gap
  on F.Cu over L2. That's about 90 Ω on JLCPCB's JLC04161H-7628 stackup
  (0.203 mm 7628 prepreg, εr 4.4).
- **Silkscreen:** titles (connector, axis and button names) are 1.0 mm bold
  with a 0.2 mm stroke. References and pin names are 0.75 mm with a 0.15 mm
  stroke. That is below JLCPCB's advice, but readable on the delivered boards;
  the project's `min_text_height` is set to match. At this size a text
  bounding box is about 1.4 mm tall because it includes line spacing, so
  shrink it by about 0.2 mm per side when checking for overlaps.
- **Expected DRC warnings:** 6 `lib_footprint_issues`, 1
  `lib_footprint_mismatch` (U4), and 6 `silk_edge_clearance` from connector
  outlines drawn past the edge. Errors must be 0, and unconnected items 0.
- **Top render colour:** the top layer has a full GND pour, so the render
  looks olive rather than dark green. That's copper under the mask, not a
  missing zone.

## The 90 × 90 mm re-layout pipeline (`build/layout/`, untracked)

`build/` is git-ignored. These scripts are scratch tooling from the Rev B
re-layout, kept for reference. They read `kicad/omnimotion.kicad_pcb` and never
write to `kicad/` themselves.

```text
build.sh     layout.py  (placement)  ->  copper.py  (pre-routed power copper, planes, keepouts)
route.sh     export DSN -> dsn_tweak.py (classes, protect) -> Freerouting -> import_ses.py
finish.py    outer GND fills, one-layer via cleanup, stitching vias
c5vout_1210.py  1210 5VOUT caps C34/C42/C50, C37/C45/C53 up 0.4 mm (on a finished board)
silk.py      reference placement + silk_labels.py (pin labels, branding)
drc.sh       DRC summary by violation type
preview.sh / crop.sh   SVG -> PNG previews
pads.py / bbox.py / tracks.py   inspect pads, courtyards, tracks
```

```bash
build/layout/build.sh && build/layout/route.sh
docker run --rm --platform linux/amd64 -v "$PWD":/hw -w /hw kicad/kicad:10.0 bash -c "ulimit -c 0; \
  python3 build/layout/finish.py build/layout/routed.kicad_pcb build/layout/fin.kicad_pcb && \
  python3 build/layout/silk.py build/layout/fin.kicad_pcb build/layout/final.kicad_pcb"
build/layout/drc.sh build/layout/final.kicad_pcb
cp build/layout/final.kicad_pcb kicad/omnimotion.kicad_pcb
```

The installed board has moved on since that pipeline last ran:
`build/layout/hand_solder.py` swapped in hand-solder footprints, then
`c5vout_1210.py` fitted the 1210 5VOUT caps. A board rebuilt by the pipeline
lacks both. Never copy a pipeline board over `kicad/omnimotion.kicad_pcb`
without first comparing its footprints with the installed one, and
`check_kicad.py` against the schematic. For a local change, edit the
installed board with a small script instead. A script that refills zones
needs the project's `.kicad_dru` copied next to its input board.

## Before you finish

1. DRC: 0 errors, 0 unconnected, only the expected warnings.
2. Run `python3 scripts/check_kicad.py` and confirm it exits 0.
3. Run `python3 scripts/render_pcb.py images` when the board's look changed.
4. Run `python3 scripts/export_fabrication.py build/omnimotion_jlcpcb.zip`.
5. Update `../README.md`, `../../README.md` (board size) and
   `../DESIGN_NOTES.md` if the layout facts they state changed.
6. Delete any `hardware/core` dump.
