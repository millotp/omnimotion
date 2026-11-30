#!/usr/bin/env python3
"""Export the PCB as JLCPCB Gerber and Excellon drill files, zipped.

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
import subprocess
import sys
import tempfile
import zipfile

HW = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
KICAD = os.path.join(HW, "kicad")
IMAGE = "kicad/kicad:10.0"
CONTAINER = f"omnimotion-fab-{os.getpid()}"  # per run, so two runs never kill each other

LAYERS = ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu", "F.Mask", "B.Mask",
          "F.SilkS", "B.SilkS", "F.Paste", "B.Paste", "Edge.Cuts"]
GERBER = ["--precision", "6", "--check-zones", "--layers", ",".join(LAYERS)]
DRILL = ["--format", "excellon", "--drill-origin", "absolute",
         "--excellon-zeros-format", "decimal", "--excellon-units", "mm",
         "--excellon-oval-format", "alternate", "--excellon-separate-th"]


def run(*args, check=True):
    return subprocess.run(["docker", *args], check=check)


def export_commands():
    gerbers = " ".join(GERBER)
    drill = " ".join(DRILL)
    return [
        "cp -r /pcb /tmp/pcb",
        "mkdir -p /tmp/out/fab",
        f"kicad-cli pcb export gerbers {gerbers} --output /tmp/out/fab /tmp/pcb/omnimotion.kicad_pcb",
        f"kicad-cli pcb export drill {drill} --output /tmp/out/fab /tmp/pcb/omnimotion.kicad_pcb",
    ]


def main():
    parser = argparse.ArgumentParser(description="Export JLCPCB Gerber and drill files as a zip.")
    parser.add_argument("output", help="path of the zip file to write")
    args = parser.parse_args()
    output = os.path.abspath(args.output)

    if run("image", "inspect", IMAGE, check=False).returncode != 0:
        run("pull", "--platform", "linux/amd64", IMAGE)

    run("rm", "-f", CONTAINER, check=False)
    staging = tempfile.mkdtemp(prefix="omnimotion-fab-")
    try:
        run("run", "--name", CONTAINER, "--platform", "linux/amd64",
            "-v", f"{KICAD}:/pcb:ro",
            IMAGE, "bash", "-ec", " && ".join(export_commands()))
        run("cp", f"{CONTAINER}:/tmp/out/fab/.", staging)

        files = sorted(os.listdir(staging))
        if not files:
            sys.exit("kicad-cli wrote no files")
        os.makedirs(os.path.dirname(output), exist_ok=True)
        with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED) as archive:
            for name in files:
                archive.write(os.path.join(staging, name), arcname=name)
    finally:
        run("rm", "-f", CONTAINER, check=False)
        shutil.rmtree(staging, ignore_errors=True)

    print(f"wrote {output}")
    for name in files:
        print(f"  {name}")


if __name__ == "__main__":
    main()
