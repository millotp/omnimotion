#!/usr/bin/env python3
"""Export the files a JLCPCB assembled-board order needs, through KiBot.

KiBot runs its JLCPCB_stencil_with_THT template, configured in
kicad/omnimotion.kibot.yaml, inside the KiBot KiCad 10 Docker image, so
neither KiCad nor KiBot has to be installed. It writes three files:

- omnimotion_gerbers.zip: Gerbers for every copper layer, both masks, both
  silkscreens, both paste layers and Edge.Cuts, plus the Excellon drill files
  with plated and non-plated holes apart. Upload it as the PCB.
- omnimotion_bom.csv: Comment, Designator, Footprint, LCSC Part #, one line
  per part, taking the code from each symbol's LCSC field.
- omnimotion_cpl.csv: placement of every part with an LCSC code, rotations
  corrected to JLCPCB's footprint orientations.

The export runs on a copy of kicad/ inside the container, so the files on disk
are never modified. Zones are plotted as filled on disk.

Run:  python3 scripts/export_fabrication.py OUTPUT_DIR
"""

import argparse
import os

import kicadlib

FILES = {
    "omnimotion-_JLCPCB_compress.zip": "omnimotion_gerbers.zip",
    "omnimotion_bom_jlc.csv": "omnimotion_bom.csv",
    "omnimotion_cpl_jlc.csv": "omnimotion_cpl.csv",
}


def main():
    parser = argparse.ArgumentParser(
        description="Export JLCPCB Gerbers, drills, BOM and placement through KiBot."
    )
    parser.add_argument("output", help="directory to write the three files into")
    args = parser.parse_args()
    output = os.path.abspath(args.output)

    kicadlib.kicad_cli(
        [
            "cd /tmp/pcb",
            "kibot -c omnimotion.kibot.yaml -b omnimotion.kicad_pcb"
            " -e omnimotion.kicad_sch -d /tmp/out",
        ],
        {
            f"/tmp/out/JLCPCB/{src}": os.path.join(output, dst)
            for src, dst in FILES.items()
        },
        image=kicadlib.KIBOT_IMAGE,
    )

    print(f"wrote {output}")
    for name in FILES.values():
        print(f"  {name}")


if __name__ == "__main__":
    main()
