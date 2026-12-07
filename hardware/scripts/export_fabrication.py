#!/usr/bin/env python3
"""Export the PCB as JLCPCB Gerber and Excellon drill files, zipped.

The zip also carries bom.csv, the assembly bill of materials in the columns
JLCPCB matches: Comment, Designator, Footprint, LCSC Part #. It is built from
the schematic by gen_bom.py. Parts with no LCSC code are left out.

kicad-cli runs inside the official KiCad 10 Docker image, so KiCad does not
have to be installed. The export follows JLCPCB's KiCad guidance:

- RS-274X Gerbers with Protel file extensions (.GTL, .GBL, ...), X2 attributes
  and netlist attributes, coordinates in 4.6 mm.
- Every copper layer, both masks, both silkscreens, both paste layers and
  Edge.Cuts. The fab and courtyard layers are left out.
- Excellon drill files in millimetres, absolute origin, decimal zeros, alternate
  oval-hole mode, with plated and non-plated holes in separate files.

The export runs on a copy of the PCB inside the container, and zone fills are
checked and refilled there first, so the board on disk is never modified.

Run:  python3 scripts/export_fabrication.py OUTPUT.zip
"""

import argparse
import os
import shutil
import sys
import tempfile
import zipfile

import gen_bom
import kicadlib

LAYERS = [
    "F.Cu",
    "In1.Cu",
    "In2.Cu",
    "B.Cu",
    "F.Mask",
    "B.Mask",
    "F.SilkS",
    "B.SilkS",
    "F.Paste",
    "B.Paste",
    "Edge.Cuts",
]
GERBER = ["--precision", "6", "--check-zones", "--layers", ",".join(LAYERS)]
DRILL = [
    "--format",
    "excellon",
    "--drill-origin",
    "absolute",
    "--excellon-zeros-format",
    "decimal",
    "--excellon-units",
    "mm",
    "--excellon-oval-format",
    "alternate",
    "--excellon-separate-th",
]


def main():
    parser = argparse.ArgumentParser(
        description="Export JLCPCB Gerbers, drills and the assembly BOM as a zip."
    )
    parser.add_argument("output", help="path of the zip file to write")
    args = parser.parse_args()
    output = os.path.abspath(args.output)

    staging = tempfile.mkdtemp(prefix="omnimotion-fab-")
    try:
        kicadlib.kicad_cli(
            [
                "mkdir -p /tmp/out/fab",
                f"kicad-cli pcb export gerbers {' '.join(GERBER)} --output /tmp/out/fab /tmp/pcb/omnimotion.kicad_pcb",
                f"kicad-cli pcb export drill {' '.join(DRILL)} --output /tmp/out/fab /tmp/pcb/omnimotion.kicad_pcb",
            ],
            {"/tmp/out/fab/.": staging},
        )
        files = sorted(os.listdir(staging))
        if not files:
            sys.exit("kicad-cli wrote no files")
        os.makedirs(os.path.dirname(output), exist_ok=True)
        bom = gen_bom.jlcpcb_csv()
        with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED) as archive:
            for name in files:
                archive.write(os.path.join(staging, name), arcname=name)
            archive.writestr("bom.csv", bom)
    finally:
        shutil.rmtree(staging, ignore_errors=True)

    print(f"wrote {output}")
    for name in files:
        print(f"  {name}")
    print(f"  bom.csv ({bom.count(chr(10)) - 1} parts)")


if __name__ == "__main__":
    main()
