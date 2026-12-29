#!/bin/bash
# Open the Omnimotion project in the KiCad 10 UI, running in Docker and shown
# in the browser at http://localhost:4600. Run from hardware/:
#
#     tools/kicad_gui.sh [file inside kicad/, default omnimotion.kicad_pro]
#
# hardware/ is mounted read-write, so saving in KiCad edits the repo files.
# KiCad's preferences persist in tools/cache/kicad-gui-config/. The image is
# amd64 only, so on Apple Silicon it runs emulated: expect slow panning.
set -e
cd "$(dirname "$0")/.."
IMAGE=omnimotion-kicad-gui
docker build --platform linux/amd64 -q -t "$IMAGE" tools/kicad-gui >/dev/null
mkdir -p tools/cache/kicad-gui-config
(sleep 4 && open "http://localhost:4600/vnc.html?autoconnect=1&resize=scale") &
exec docker run --rm -it --ulimit core=0 --platform linux/amd64 --name omnimotion-kicad-gui \
    -p 127.0.0.1:4600:4600 \
    -v "$PWD":/hw -v "$PWD/tools/cache/kicad-gui-config":/home/kicad/.config/kicad \
    -w /hw/kicad "$IMAGE" "${1:-omnimotion.kicad_pro}"
