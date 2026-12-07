# Working on the Omnimotion hardware

One command works on the board: `python3 tools/pcb.py`, run from `hardware/`.
`python3 tools/pcb.py --help` lists the commands. KiCad work runs that same file
inside the `kicad/kicad:10.0` image. Freerouting 2.6.0 is downloaded on first
use into `tools/cache/`, which is git-ignored and also holds the files the
commands pass to each other.

- [`kicad/README.md`](kicad/README.md): KiCad in Docker, the `pcbnew` API notes,
  preparing a DSN for Freerouting, and the checklist before committing a board.
- [`DESIGN_NOTES.md`](DESIGN_NOTES.md): the layout rules (stackup, zoning, trace
  widths, hand-soldering clearances).
- [`scripts/`](scripts/): the generators. `check_kicad.py` must exit 0,
  `render_pcb.py` regenerates the renders, `export_fabrication.py` writes the
  JLCPCB zip.

## Rules

- Never create files or folders in the home directory. Scratch goes in `/tmp`
  or in `tools/cache/`.
- `build/` is git-ignored and holds only generated caches: the 3D models
  (`scripts/render_pcb.py`), the downloaded footprints
  (`scripts/gen_footprint_sheet.py`) and fabrication zips. Don't put scripts there.
- Work on copies of the board. Copy a board over `kicad/omnimotion.kicad_pcb`
  only when asked, and only after DRC reports 0 errors and 0 unconnected items
  and `python3 scripts/check_kicad.py` exits 0.
- Don't change the schematic as part of a board change, and don't touch
  `software/` as part of hardware work.
- A long job runs in the background; poll its output instead of blocking on it.
- Delete any `hardware/core` file. The KiCad Python interpreter segfaults on
  exit and leaves a ~500 MB dump when `ulimit -c 0` was forgotten.
- KiCad rotates counter-clockwise with y pointing down, so a 90° footprint maps
  a local point (x, y) to (y, −x). The other sign mirrors a pin header, whose
  origin is pin 1.
- Pack the ESP32 module (U7) by its pad box. Its courtyard includes the antenna
  keep-out, which hangs off the board.
- The TMC2209 phase pins run B2, B1, A1, A2 left to right. The motor header
  needs pin 1 on the right, so only A1 and A2 cross.
- The six endstop headers (J11–J16) stay one aligned column, each with its
  series resistor. The four mounting holes stay in the corners, with 4 mm clear
  around each centre for an M3 button-head bolt.
- Run one Freerouting container at a time. A second shares the 4 Docker cores
  and halves the speed of both, and a tool call that reports a failure may
  still have started one. Check `docker ps` first.
