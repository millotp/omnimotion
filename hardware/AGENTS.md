# Working on the Omnimotion hardware

Each board is a folder of `boards/`; everything else is shared, and takes its name.
[`README.md`](README.md) lists the folders and the commands.

One command works on a board: `python3 tools/pcb.py <board>`, run from `hardware/`.
`python3 tools/pcb.py --help` lists the commands. KiCad work runs that same file
inside the `kicad/kicad:10.0` image. Freerouting 2.6.0 is downloaded on first
use into `tools/cache/`, which is git-ignored and also holds the files the
commands pass to each other.

- [`KICAD.md`](KICAD.md): KiCad in Docker, the `pcbnew` API notes,
  preparing a DSN for Freerouting, and the checklist before committing a board.
- [`DESIGN_NOTES.md`](boards/omnimotion/DESIGN_NOTES.md): the layout rules (stackup, zoning, trace
  widths).
- [`scripts/`](scripts/): the generators. `check_kicad.py` must exit 0,
  `render_pcb.py` regenerates the renders, `export_fabrication.py` writes the
  JLCPCB order files with KiBot.

## Rules

- Never create files or folders in the home directory. Scratch goes in
  `tools/cache/`.
- `build/` is git-ignored and holds only generated caches: the 3D models
  (`scripts/render_pcb.py`), the downloaded footprints
  (`scripts/gen_footprint_sheet.py`) and fabrication exports. Don't put scripts there.
- Work on copies of the board. Copy a board over `boards/<board>/<board>.kicad_pcb`
  only when asked, and only after DRC reports 0 errors and 0 unconnected items
  and `python3 scripts/check_kicad.py` exits 0.
- Don't change the schematic as part of a board change, and don't touch
  `software/` as part of hardware work.
- Every orderable symbol carries its LCSC code in a hidden `LCSC` field; the
  BOM and the KiBot export read it from there. After editing a schematic file
  by script, resave it with `kicad-cli sch upgrade --force <file>` (in the
  KiCad image, on a copy first): KiBot's parser rejects anything KiCad would
  not write itself, such as a wire without `(stroke ...)`.
- A long job runs in the background; poll its output instead of blocking on it.
- Start every container with `docker run --ulimit core=0`, as `tools/pcb.py`
  does. The KiCad Python interpreter segfaults on exit, and without the limit
  it leaves a ~500 MB `hardware/core` dump.
- Never delete files from a command (`rm`, `rm -f core`, `rm` before `ln -s`):
  deletions need the user's approval every time. Overwrite in place
  (`cp`, `ln -sfn`) and keep scratch files under `tools/cache/`, not `/tmp`.
- KiCad rotates counter-clockwise with y pointing down, so a 90° footprint maps
  a local point (x, y) to (y, −x). The other sign mirrors a pin header, whose
  origin is pin 1.
- Pack the ESP32 module by its pad box. Its courtyard includes the antenna
  keep-out, which hangs off the board.
- The TMC2209 phase pins run B2, B1, A1, A2 left to right. The motor header
  needs pin 1 on the right, so only A1 and A2 cross.
- Edges, on `omnimotion`: the three motor headers on the top edge, every Phoenix terminal on
  the left edge except J2, which stays beside the barrel jack. The endstop
  headers (J11–J17) form one aligned row in the middle of the board, each with
  its series resistor beneath it, and keep a 3 mm strip from the motor cans
  for the E0–AIN labels. BOOT sits left of U7, RESET on the right edge beside it. The
  board has no mounting holes.
- Silkscreen: every label is on the top side, the test points and their names
  included, and every reference is visible. Check overlaps against the glyph outline
  (`GetEffectiveTextShape().BBox()`): `GetBoundingBox()` adds line spacing.
  Bold needs a height of 0.75 mm or more, or the stroke drops below 0.15 mm.
- The board is reflowed on a hot plate, not hand-soldered: orient passives for
  the shortest connection, with no extra clearance past their pads.
- pcbnew fills zones with the rules of the `.kicad_pro`/`.kicad_dru` beside the
  board it loaded. Copy both from the board's folder next to a cache board before a script
  fills it, or the USB pair's 0.5 mm pour clearance is lost.
- Run one Freerouting container at a time. A second shares the 4 Docker cores
  and halves the speed of both, and a tool call that reports a failure may
  still have started one. Check `docker ps` first.
