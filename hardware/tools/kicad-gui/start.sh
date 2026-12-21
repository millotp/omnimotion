#!/bin/bash
# Virtual display, window manager, VNC and noVNC, then KiCad on top.
# The container stops when KiCad is closed.
set -e
export DISPLAY=:1
GEOMETRY=${GEOMETRY:-1920x1080}

Xvfb :1 -screen 0 "${GEOMETRY}x24" -nolisten tcp &
for _ in $(seq 50); do [ -e /tmp/.X11-unix/X1 ] && break; sleep 0.1; done
openbox &
x11vnc -display :1 -localhost -nopw -forever -shared -quiet -rfbport 5900 &
websockify --web /usr/share/novnc 6080 localhost:5900 >/dev/null 2>&1 &

echo "KiCad is at http://localhost:6080/vnc.html?autoconnect=1&resize=scale"
kicad "$@"
