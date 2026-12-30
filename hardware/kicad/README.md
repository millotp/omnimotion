# The KiCad project

This folder is the source of truth for the Omnimotion board: a nine-sheet
schematic and a routed four-layer, 73 × 84 mm PCB. Everything else in
[`hardware/`](../README.md) (the BOM, the assembly guide, the renders) is
generated from these files.

Read this page before editing the board. For the design rationale (stackup,
zoning, layout rules, trace widths) read [`DESIGN_NOTES.md`](../DESIGN_NOTES.md).

## Contents

| File or folder | What it is |
| --- | --- |
| `omnimotion.kicad_sch` | Root schematic sheet, which holds the eight sheets below |
| `02_…09_*.kicad_sch` | Input protection, power rails, MCU and USB, one sheet per axis (M0–M2), endstops and I²C, outputs and test points |
| `omnimotion.kicad_pcb` | The routed board |
| `omnimotion.kicad_pro`, `omnimotion.kicad_dru` | Project settings, net classes and the custom design rules |
| `Omnimotion.pretty/` | Project footprints the KiCad library lacks or gets wrong |
| `Omnimotion.3dshapes/` | Project 3D models, built by [`gen_3d_models.py`](../scripts/gen_3d_models.py) |

The project is made with KiCad 10.

## Working without a local KiCad

Every script in [`../scripts/`](../scripts/) that needs KiCad runs the official
KiCad 10 Docker image, so you only need Docker. To try it yourself:

```bash
cd hardware
docker run --rm --platform linux/amd64 -v "$PWD":/hw -w /hw kicad/kicad:10.0 \
  bash -c "ulimit -c 0; kicad-cli version"
```

A few things that are easy to trip over:

- **The image is amd64 only.** On Apple Silicon it runs under emulation: a DRC
  takes about 5 s and a 3D render about 40 s per view.
- **Run `ulimit -c 0` before any Python that imports `pcbnew`.** The
  interpreter segfaults on exit and otherwise leaves a ~500 MB `core` file in
  the mounted folder. Delete any `hardware/core` you find.
- **Filter the noise.** Python prints leak warnings on exit; pipe the output
  through `grep -v leak`.
- **Write output inside the container, then copy it out.** Bind-mounted folders
  are not reliably writable by the container user for `kicad-cli` output. Write
  to `/tmp` in the container and `cp` the file to the mount, or use `docker cp`,
  as `render_pcb.py` does.
- **DRC needs the project files next to the board.** The `.kicad_pro` and
  `.kicad_dru` must sit beside the `.kicad_pcb` with the same base name. To
  check a scratch board, copy all three to `/tmp` first.
- **The image has no 3D models.** `render_pcb.py` downloads the
  `${KICAD10_3DMODEL_DIR}` models into `build/3dmodels/` (git-ignored) and
  mounts them. The project's own models are referenced as
  `${KIPRJMOD}/Omnimotion.3dshapes/…`, which resolves because the whole
  `kicad/` folder is copied into the container.

### The KiCad UI in a browser

```bash
tools/kicad_gui.sh    # from hardware/; opens http://localhost:4600
```

This builds a small image on top of `kicad/kicad:10.0`
([`../tools/kicad-gui/`](../tools/kicad-gui/)) that serves KiCad's windows
through noVNC, and opens the project. `hardware/` is mounted read-write, so
saving edits the repo files. Preferences persist in
`tools/cache/kicad-gui-config/`. The container stops when KiCad is closed. It
is emulated on Apple Silicon and renders in software, so panning a busy board
is slow: good for checking and small edits.

### `kicad-cli` recipes

```bash
# DRC as JSON (all severities)
kicad-cli pcb drc --format json --severity-all -o /tmp/drc.json /tmp/b.kicad_pcb

# A layer preview as SVG; turn it into a PNG with: rsvg-convert -z 8 -b white p.svg -o p.png
kicad-cli pcb export svg --mode-single --fit-page-to-board --exclude-drawing-sheet \
  --layers Edge.Cuts,F.Cu,F.Silkscreen,F.Courtyard,F.Fab -o /tmp/p.svg board.kicad_pcb

# 3D render (see VIEWS in scripts/render_pcb.py for the angled view)
kicad-cli pcb render --quality high --floor --background opaque --side top \
  --width 2000 --height 2000 -o /tmp/top.jpg board.kicad_pcb
```

To zoom into part of an SVG preview, rewrite its root `viewBox` to the window
you want (board coordinates in mm) before running `rsvg-convert`.

## Scripts

All of these live in [`../scripts/`](../scripts/) and are run from `hardware/`.

| Script | Use |
| --- | --- |
| `check_kicad.py` | Checks schematic values and footprints against the BOM, and the PCB against the schematic, net by net. Must exit 0. |
| `gen_bom.py`, `gen_footprint_sheet.py`, `gen_assembly_guide.py` | Build the BOM, the footprint sheet and the assembly guide. Rerun them after editing the project. |
| `render_pcb.py images` | Regenerates `generated/omnimotion_pcb_{top,angle}.jpg`. |
| `render_pcb.py models a.step [--glb a.glb]` | Exports the board as STEP, and GLB with `--glb`. |
| `export_fabrication.py out_dir` | Runs KiBot (`omnimotion.kibot.yaml`) on a copy and writes the JLCPCB Gerber zip, BOM and placement file. |
| `gen_3d_models.py` | Builds the STEP models for the parts the KiCad library lacks (L1, F1). Run it with `uv run --python 3.12 --with cadquery python3 scripts/gen_3d_models.py`, because CadQuery has no wheel for the newest Python. |

## Scripting the board with `pcbnew`

Notes for editing the PCB from Python in KiCad 10:

- Load and save with `b = pcbnew.LoadBoard(path)` and `b.Save(out)`. Units are
  nanometres, so use `pcbnew.FromMM` and `ToMM`. Points are `pcbnew.VECTOR2I`.
- The board's top-left corner is at (50, 50) mm.
- Delete with `b.RemoveNative(item)`. `b.Remove` fails in this build on its SWIG
  ownership handling (`thisown`).
- Fill zones with `pcbnew.ZONE_FILLER(b).Fill(b.Zones())` before saving.
  Otherwise the saved board has no copper in its pours and DRC reports false
  "unconnected" items.
- Courtyard: `fp.GetCourtyard(pcbnew.F_CrtYd)` returns a polygon set; call
  `.BBox()` on it.
- Hit tests: `pad.HitTest(pos)`, `track.HitTest(pos)` and
  `zone.HitTestFilledArea(layer, pos)`. Use them to decide whether a via
  actually connects to anything on a layer.
- Every SWIG call is slow. For geometry searches, copy pads, tracks and vias
  into plain tuples once and filter to the neighbourhood (±5 mm) before the
  inner loop. That took one via search from 60 s to 4 s.
- Custom design rules match the board's net names. Global-label nets such as
  `USB_D+` have no sheet path, so write `A.NetName == 'USB_D+'` rather than a
  `/sheet/…` pattern.
- Specctra: `pcbnew.ExportSpecctraDSN(b, "x.dsn")` and
  `pcbnew.ImportSpecctraSES(b, "x.ses")`. The import keeps existing pre-routed
  copper.

### Thermal reliefs

- Thermal reliefs on through-hole pads come from
  `zone.SetPadConnection(pcbnew.ZONE_CONNECTION_THT_THERMAL)`. Full SMD
  connection with thermals on through-hole pads avoids starved-thermal errors on
  SMD pads. Every pour uses it except islands under 30 mm² (J2's DC_IN pad),
  which cannot sink heat and are too small for spokes. Power pours use 0.8 mm
  spokes. Exposed-pad thermal vias stay solid through their footprint override.
- The full-board F/B GND fills are the exception: they use
  `ZONE_CONNECTION_THERMAL`, so both pads of a two-pad passive reflow together. Every
  other footprint is set solid with `fp.SetLocalZoneConnection(...FULL)`: ICs,
  D1–D4, F1, the cans C8/C16/C24/C25/C26, and the 1210 caps C36–C38, C41–C46.
  Any pad that DRC reports as a starved thermal also goes solid.

## Autorouting with Freerouting

The board was routed with Freerouting 2.6.0 after the power copper was drawn by
hand. [`../tools/pcb.py`](../tools/pcb.py) does it in one command, `route`, and
downloads the Freerouting binary into `tools/cache/` the first time:

```bash
python3 tools/pcb.py route kicad/omnimotion.kicad_pcb tools/cache/routed.kicad_pcb 8
```

Eight passes take 2–4 minutes and route everything. Don't ask for many more: on
this board the ninth pass has hung with the CPU busy and nothing logged. The
command sets the stagnation
limit equal to the pass count, so Freerouting stops at the pass limit. Without
that, a board it cannot finish is re-routed with up to six fallback strategies,
which takes over an hour. What matters when you prepare the DSN file:

- **Protect pre-routed copper.** Change `(type route)` to `(type protect)` in
  the DSN `wiring` section, or Freerouting rips up hand-placed power copper.
- **Forbid vias in SMD pads with keepouts.** Freerouting 2.6 ignores both
  `(control (via_at_smd off))` and padstack `(attach off)`, and drops vias into
  passive, module and test-point pads (93 on this board), which wick solder away
  from the joint. What works is a `(via_keepout "" (rect F.Cu x0 y0 x1 y1))` per
  SMD pad in `structure` (in µm, y negated). Move any via left in an SMD pad
  afterwards.
- **Take the `neck*` and `tap*` rule areas out first.** They only relax the width
  rules, but the DSN export turns every rule area into a keepout. Put them back
  after importing.
- **Keep signals out of the power pours.** Freerouting cuts straight through a
  pour and leaves it in islands. Cover the VMOTOR, 5V_BUCK and 3V3 pours with
  temporary track keepouts while it runs.
- **Give current-carrying nets a class.** Nets with no project net class are
  routed at the 0.25 mm default. Move them into extra DSN classes with a real
  `(width …)` in µm. The board uses OUT1_SW, OUT2_SW and RGB_5V at 1.0 mm,
  5V_USB and the VMOTOR branches at 0.8 mm, and the 5V_BUCK sense at 0.3 mm. Net
  names with a sheet path are quoted (`"/Outputs and test points/OUT1_SW"`).
  Class net lists span several lines, so edit the whole `(class … (circuit`
  block, not just its first line.
- **Planes on one layer must not overlap.** Freerouting ignores zone priority,
  so draw split planes (L3: VMOTOR / 5V_SYS / 3V3) as adjacent, non-overlapping
  polygons.
- **It ignores copper keepouts it does not understand,** such as the F.Cu
  keepout under the ESP32 module. It does avoid other nets' copper, which is why
  there is a GND F.Cu zone under the module instead of a keepout.
- **Keep tracks off the board edge.** Add 0.7 mm track and via keepouts along
  the edges on all layers, or it routes inside the 0.5 mm edge clearance.
- **Do not let it narrow rails.** Its auto-neck fallback drops rails to 0.15 mm
  and the CLI cannot disable it, so widen them back afterwards.

After importing the `.ses` file:

1. refill the zones;
2. delete vias the router left touching a single layer (KiCad reports
   `via_dangling`);
3. add GND stitching vias, keeping clear of other-net copper, rule areas and
   every existing via (hole to hole);
4. run DRC again.

## Board rules worth knowing

- **Clearances and vias:** clearance 0.2 mm; vias 0.6/0.3 mm; edge clearance
  0.5 mm. A plated hole must be 0.3 mm from inner copper, so set the zone local
  clearance to 0.3 mm.
- **Net classes:** MotorPhase 1.5 mm, MotorSupply 2.0 mm, FiveVolt 1.0 mm,
  LogicPower 0.6 mm.
- **Custom DRC rules:** through-hole GND pads may have a single outer-layer
  spoke, because the L2 plane connects them too; pours keep 0.5 mm from USB
  D+/D−. Tracks have a floor: 1.0 mm on motor phases, 0.8 mm on VMOTOR and the
  5 V rails. Only the rule areas named `neck*` (the fan-out at U1–U3 and U5) and
  `tap*` (LED and sense taps, which carry milliamps) are exempt. USB D+/D− must
  be 0.25 mm wide, with no via on D+ and at most two on D−.
- **USB pair:** 0.25 mm traces with a 0.205 mm gap on F.Cu over L2. That is
  about 90 Ω on JLCPCB's JLC04161H-7628 stackup (0.203 mm 7628 prepreg,
  εr 4.4).
- **Assembly:** the board is reflowed on a hot plate. Passives are oriented
  for the shortest connection, with no iron clearance past their pads.
- **Silkscreen:** titles (axis and endstop names, DC IN, USB) are 0.8–1.0 mm
  bold with a 0.2 mm stroke. References are 0.6 mm on R, C, the status LEDs
  and J11–J17, and 0.7 mm on everything else; pin names, button and header
  titles are 0.6–0.7 mm. Parts in one row, column or grid carry their label on
  the same side, on a shared baseline, and the three motor channels repeat the
  same label offsets. A stacked list (C36/C41/C42) follows the order of the
  parts. All use
  a 0.15 mm stroke, which is below JLCPCB's advice but readable on the
  delivered boards; the project's `min_text_height` is set to match. Bold needs
  0.75 mm or more, or its stroke drops under 0.15 mm. Check overlaps against
  the glyph outline (`GetEffectiveTextShape().BBox()`): a text's
  `GetBoundingBox()` includes line spacing and is about twice the glyph height.
- **Expected DRC warnings:** 6 `lib_footprint_issues`, 5 `lib_footprint_mismatch`
  and 9 `silk_edge_clearance` from connector outlines drawn past the edge.
  Errors must be 0, and so must unconnected items.
- **Top render colour:** the top layer has a full GND pour, so the render looks
  olive rather than dark green. That is copper under the mask, not a missing
  zone.

## Before you commit a board change

1. `python3 tools/pcb.py drc kicad/omnimotion.kicad_pcb` exits 0, with only the
   expected warnings.
2. `python3 scripts/check_kicad.py` exits 0.
3. `python3 scripts/render_pcb.py images` if the board's look changed.
4. `python3 scripts/export_fabrication.py build/jlcpcb` still works, with no
   KiBot warnings.
5. Update [`../README.md`](../README.md), the [root README](../../README.md)
   (board size) and [`../DESIGN_NOTES.md`](../DESIGN_NOTES.md) if the layout
   facts they state changed.
6. Delete any `hardware/core` dump.
