#!/usr/bin/env python3
"""Render the KiCad PCB in 3D: a top view, a bottom view and an angled view.

kicad-cli runs inside the official KiCad 10 Docker image, so neither KiCad
nor its 3D library has to be installed. The image ships without 3D models,
so the ones the PCB names are downloaded once from the official KiCad 3D
library into build/3dmodels/ and mounted into the container. The two parts the
library has no model for (L1 and F1) use the project's own models in
kicad/Omnimotion.3dshapes/, built by gen_3d_models.py. Some of the library
models are the closest match rather than the exact part, so connector and
package shapes are approximate.

`images` writes generated/omnimotion_pcb_{top,bottom,angle}.jpg. `models`
exports the board as a coloured 3D model and writes it where you say: a STEP,
and a GLB too with --glb. Nothing is written into the repository by default
because the files are large.

Needs Docker. The image is amd64 only, so on Apple Silicon it runs under
emulation and each view takes about a minute.

Run:  python3 scripts/render_pcb.py images
      python3 scripts/render_pcb.py models board.step [--glb board.glb]
"""

import argparse
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request

from kicadlib import HW, PCB, kicad_cli

MODELS = os.path.join(HW, "build", "3dmodels")
OUT = os.path.join(HW, "generated")
LIB_URL = "https://gitlab.com/kicad/libraries/kicad-packages3D/-/raw/master/{path}"

RENDER = ["--quality", "high", "--floor", "--background", "opaque"]
VIEWS = {
    "top": ["--side", "top", "--width", "2000", "--height", "2000"],
    "bottom": ["--side", "bottom", "--width", "2000", "--height", "2000"],
    "angle": [
        "--perspective",
        "--rotate",
        "-40,0,-25",
        "--zoom",
        "0.8",
        "--width",
        "2400",
        "--height",
        "1600",
    ],
}


# 3D exports of the same board: STEP for CAD (solids, colours kept) and GLB for
# viewers (PBR materials). Board body, component models and the soldermask; no
# copper pads, tracks, zones or silkscreen. The pads alone are about 60% of the
# triangles (155k of 250k) and are hidden under the parts or flush with the
# mask, so leaving them out keeps the model light (about 95k triangles, 3.7 MB
# GLB). Components marked do-not-populate are left out.
MODEL_FORMATS = ["step", "glb"]
MODEL_OPTIONS = ["--force", "--no-dnp", "--include-soldermask"]


def models():
    with open(PCB, encoding="utf-8") as f:
        text = f.read()
    return sorted(set(re.findall(r'\(model "\$\{KICAD10_3DMODEL_DIR\}/([^"]+)"', text)))


def fetch(path):
    dest = os.path.join(MODELS, path)
    if os.path.exists(dest):
        return
    url = LIB_URL.format(path=urllib.parse.quote(path))
    try:
        with urllib.request.urlopen(url, timeout=60) as r:
            data = r.read()
    except (urllib.error.URLError, OSError) as e:
        print(f"no model for {path}: {e}", file=sys.stderr)
        return
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    with open(dest, "wb") as f:
        f.write(data)
    print(f"downloaded {path}")


def parse_args():
    parser = argparse.ArgumentParser(
        description="Render or export the KiCad PCB in 3D."
    )
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("images", help="write the top and angle JPEGs to generated/")
    export = commands.add_parser(
        "models", help="export the board as STEP, and GLB with --glb"
    )
    export.add_argument("step", help="where to write the STEP file")
    export.add_argument("--glb", help="where to write a GLB file too")
    return parser.parse_args()


def main():
    args = parse_args()
    for path in models():
        fetch(path)

    commands = []
    outputs = {}  # path in the container -> destination on the host
    if args.command == "images":
        for name, view in VIEWS.items():
            options = " ".join(f"'{a}'" for a in [*RENDER, *view])
            filename = f"omnimotion_pcb_{name}.jpg"
            commands.append(
                f"kicad-cli pcb render {options} "
                f"-o /tmp/out/{filename} "
                f"/tmp/pcb/omnimotion.kicad_pcb > /dev/null"
            )
            outputs[f"/tmp/out/{filename}"] = os.path.join(OUT, filename)
    else:
        for fmt in MODEL_FORMATS:
            if getattr(args, fmt) is None:
                continue
            filename = f"omnimotion_pcb.{fmt}"
            commands.append(
                f"kicad-cli pcb export {fmt} {' '.join(MODEL_OPTIONS)} "
                f"-o /tmp/out/{filename} "
                f"/tmp/pcb/omnimotion.kicad_pcb > /dev/null"
            )
            outputs[f"/tmp/out/{filename}"] = os.path.abspath(getattr(args, fmt))
    kicad_cli(
        commands,
        outputs,
        mounts=[(MODELS, "/models")],
        env=[("KICAD10_3DMODEL_DIR", "/models")],
    )
    for destination in outputs.values():
        print(destination)


if __name__ == "__main__":
    main()
