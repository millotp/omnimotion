# Hardware

One folder per board; the scripts, the part library and the footprints are shared, and
so is the [firmware](../software/README.md).

| Board | |
| --- | --- |
| [`omnimotion`](boards/omnimotion/README.md) | Rev B: three axes, six endstops, switched outputs, 73 × 84 mm |
| [`omnimotion-lite`](boards/omnimotion-lite/README.md) | Rev A: two axes, RGB strip and microSD, 64 × 57 mm |

## Folders

| Path | Contents |
| --- | --- |
| `boards/<board>/` | The KiCad 10 project `<board>.kicad_*`, which is the source of truth for the board, and its README |
| `boards/<board>/bom.py` | The board's title, the part each schematic value stands for, and why it is there |
| `boards/<board>/assembly.py` | The sections of its assembly guide; a board without this file has no guide |
| `boards/<board>/generated/` | What the scripts build from the files above |
| `lib/` | Footprints and 3D models the KiCad library lacks or gets wrong |
| `scripts/` | The generators and checks. `parts.py` is the part library: manufacturer data and footprint |
| `tools/` | [`pcb.py`](tools/pcb.py), for DRC, routing and board edits, and the KiCad UI in a browser |
| [`KICAD.md`](KICAD.md) | How to work on a KiCad project here |
| `LICENSE` | CERN-OHL-P-2.0, covering everything in this folder |

## Commands

Each takes the board's folder name:

```bash
mise run hardware:check                       # every board: schematic, BOM and PCB agree
mise run hardware:docs -- omnimotion-lite     # BOM, footprint sheet, assembly guide
mise run hardware:render -- omnimotion-lite   # pictures (Docker)
mise run hardware:fab -- omnimotion-lite      # JLCPCB order files, in build/jlcpcb/<board> (Docker)
mise run hardware:pcb -- omnimotion-lite drc  # design-rule check (Docker)
mise run hardware:gui -- omnimotion-lite      # KiCad in the browser (Docker)
```

| File in `generated/` | What it is | Made by |
| --- | --- | --- |
| `<board>_BOM.csv` | A row per part, with the manufacturer part, the JLCPCB (LCSC) code, the KiCad footprint, the sheets it appears on and its rating | `gen_bom.py` |
| `<board>_pcb_{top,bottom,angle}.jpg` | 3D renders of the PCB | `render_pcb.py` |
| `<board>_footprints.{html,pdf}` | A printable parts list and every distinct footprint drawn at 1:1, to lay the real parts on before you order the PCB | `gen_footprint_sheet.py` |
| `<board>_assembly_guide.{html,pdf}` | A printable assembly guide | `gen_assembly_guide.py` |

The BOM and the renders are committed; the footprint sheet and the guide are not. The
PDFs need Google Chrome; without it you get the HTML only.

- **`gen_bom.py`** fails on a value that `bom.py` does not name, on a part with no `LCSC`
  field, and when two parts of one line disagree on it. `--check` fails if the
  committed CSV is stale.
- **`check_kicad.py`** reports schematic values with no BOM line, footprints that
  differ from the one the BOM names, and any part, footprint or pad net where the
  PCB has drifted from the schematic.
- **`gen_assembly_guide.py`** needs each part in exactly one step of one section, or it
  stops.
- **`gen_footprint_sheet.py`** draws the footprint each BOM line names, from the
  PCB's own copy when it has one (compared pad by pad with the library) and from
  the library otherwise: `lib/`, or the KiCad library downloaded into
  `build/footprints/`. References that are missing from the PCB, or that sit on another
  footprint there, are flagged in red.
- **`render_pcb.py`** downloads the 3D models the PCB names once into
  `build/3dmodels/`. Adjust the angle, zoom or size in `VIEWS` at the top of the script.
  `python3 scripts/render_pcb.py omnimotion models board.step --glb board.glb` exports
  the board as a STEP for CAD and a GLB for viewers.
- **`export_fabrication.py`** runs [KiBot](https://github.com/INTI-CMNB/KiBot)'s JLCPCB
  template, configured in `scripts/kibot.yaml`, on a copy of the project. It writes the
  Gerbers, BOM and placement file, with rotations corrected to JLCPCB's footprint
  orientations.
- **`gen_3d_models.py`** builds two of the models in `lib/`, the Bourns inductor and the
  Littelfuse fuse holder:
  `uv run --python 3.12 --with cadquery python3 scripts/gen_3d_models.py`.

## Adding a board

Create `boards/<board>/` with a KiCad project of the same name, a `README.md` and a
`bom.py`; add the parts it needs to `scripts/parts.py`. Its `fp-lib-table` points at
`${KIPRJMOD}/../../lib/Omnimotion.pretty`. Every script then accepts its name, and
`mise run check` covers it.
