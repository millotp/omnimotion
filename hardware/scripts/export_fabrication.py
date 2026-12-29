#!/usr/bin/env python3
"""Export the files a JLCPCB assembled-board order needs, through KiBot.

KiBot runs its JLCPCB_stencil_with_THT template, configured in
scripts/kibot.yaml, inside the KiBot KiCad 10 Docker image, so
neither KiCad nor KiBot has to be installed. It writes three files:

- <board>_gerbers.zip: Gerbers for every copper layer, both masks, both
  silkscreens, both paste layers and Edge.Cuts, plus the Excellon drill files
  with plated and non-plated holes apart. Upload it as the PCB.
- <board>_bom.csv: Comment, Designator, Footprint, LCSC Part #, one line
  per part, taking the code from each symbol's LCSC field.
- <board>_cpl.csv: placement of every part with an LCSC code, rotations
  corrected to JLCPCB's footprint orientations.

The export runs on a copy of the board inside the container, so the files on disk
are never modified. Zones are plotted as filled on disk.

Run:  python3 scripts/export_fabrication.py BOARD OUTPUT_DIR
"""

import argparse
import os

import kicadlib

CONFIG = os.path.join(kicadlib.HW, "scripts", "kibot.yaml")
# what KiBot appends to the board's name -> what the order files are called
FILES = {
    "-_JLCPCB_compress.zip": "_gerbers.zip",
    "_bom_jlc.csv": "_bom.csv",
    "_cpl_jlc.csv": "_cpl.csv",
}


def main():
    parser = argparse.ArgumentParser(
        description="Export JLCPCB Gerbers, drills, BOM and placement through KiBot."
    )
    kicadlib.add_board(parser)
    parser.add_argument("output", help="directory to write the three files into")
    args = parser.parse_args()
    name = args.board.name
    output = os.path.abspath(args.output)

    kicadlib.kicad_cli(
        args.board,
        [
            f"kibot -c /tmp/kibot.yaml -b {name}.kicad_pcb"
            f" -e {name}.kicad_sch -d /tmp/out",
        ],
        {
            f"/tmp/out/JLCPCB/{name}{src}": os.path.join(output, name + dst)
            for src, dst in FILES.items()
        },
        mounts=[(CONFIG, "/tmp/kibot.yaml")],
        image=kicadlib.KIBOT_IMAGE,
    )

    print(f"wrote {output}")
    for suffix in FILES.values():
        print(f"  {name}{suffix}")


if __name__ == "__main__":
    main()
