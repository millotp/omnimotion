# KiCad 10 with its windows served to a browser through noVNC.
# Built and started by tools/kicad_gui.sh.
FROM kicad/kicad:10.0

USER root
RUN apt-get update \
    && apt-get install -y --no-install-recommends xvfb x11vnc novnc websockify openbox \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /tmp/.X11-unix && chmod 1777 /tmp/.X11-unix
COPY start.sh /usr/local/bin/kicad-gui
RUN chmod +x /usr/local/bin/kicad-gui

USER kicad
EXPOSE 4600
ENTRYPOINT ["/usr/local/bin/kicad-gui"]
