#!/usr/bin/env python3
"""Build the 3D models the KiCad library does not have, from datasheet dimensions.

Writes coloured STEP files to lib/Omnimotion.3dshapes/, which the PCBs name
as ${KIPRJMOD}/../../lib/Omnimotion.3dshapes/<name>.step. Each model sits on z = 0 at its
footprint origin, length along x like the footprint pads.

- L_Bourns_SRP1265A: the fitted inductor as measured: body 12.75 x 12.75 mm,
  terminals 4.0 mm wide and 3.0 mm deep under the body. Height and the
  terminal's rise up each end are still the SRP1265A's 6.2 mm and 2.75 mm.
- Fuseholder_Littelfuse_Nano2_154x: Littelfuse 154 series datasheet, holder
  9.73 x 5.03 x 3.81 mm, 10.62 mm over the clips, tan body, carrying a 451/453
  Nano2 fuse (6.1 mm long, 2.69 mm square end caps).

Needs CadQuery, which has no wheel for the newest Pythons:

    uv run --python 3.12 --with cadquery python3 scripts/gen_3d_models.py
"""

import os

import cadquery as cq

HW = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(HW, "lib", "Omnimotion.3dshapes")

TIN = cq.Color(0.82, 0.82, 0.80)
SILVER = cq.Color(0.88, 0.88, 0.90)


def box(x0, x1, y0, y1, z0, z1):
    return (
        cq.Workplane("XY")
        .box(x1 - x0, y1 - y0, z1 - z0, centered=False)
        .translate((x0, y0, z0))
    )


def mirrored(shape):
    return shape.union(shape.mirror("YZ"))


def srp1265a():
    length, width, height = 12.75, 12.75, 6.2
    t_w, t_under, t_up, t_th = 4.0, 3.0, 2.75, 0.15
    body = (
        box(-length / 2, length / 2, -width / 2, width / 2, t_th, height)
        .edges("|Z")
        .fillet(1.0)
        .faces(">Z")
        .edges()
        .chamfer(0.3)
    )
    half = box(
        length / 2 - t_under, length / 2 + t_th, -t_w / 2, t_w / 2, 0, t_th
    ).union(box(length / 2, length / 2 + t_th, -t_w / 2, t_w / 2, 0, t_up))
    assy = cq.Assembly(name="L_Bourns_SRP1265A")
    assy.add(body, name="body", color=cq.Color(0.16, 0.16, 0.17))
    assy.add(mirrored(half), name="terminals", color=TIN)
    return assy


def fuseholder_154():
    length, width, height = 9.73, 5.03, 3.81
    x_out, foot = 10.62 / 2, 0.15
    fuse_len, cap_sq, cap_len = 6.1, 2.69, 0.9
    wall_x = fuse_len / 2
    holder = (
        box(-length / 2, length / 2, -width / 2, width / 2, foot, 1.0)
        .union(mirrored(box(wall_x, length / 2, -width / 2, width / 2, foot, height)))
        .union(box(-wall_x, wall_x, -width / 2, -cap_sq / 2 - 0.05, foot, 2.4))
        .union(box(-wall_x, wall_x, cap_sq / 2 + 0.05, width / 2, foot, 2.4))
    )
    clip = mirrored(
        box(length / 2 - 1.6, x_out, -1.6, 1.6, 0, foot).union(
            box(length / 2, x_out, -1.6, 1.6, 0, height - 0.4)
        )
    )
    zc = height - cap_sq / 2
    caps = mirrored(
        box(
            wall_x - cap_len,
            wall_x,
            -cap_sq / 2,
            cap_sq / 2,
            zc - cap_sq / 2,
            zc + cap_sq / 2,
        )
    )
    tube = (
        cq.Workplane("YZ")
        .center(0, zc)
        .rect(2.4, 2.4)
        .extrude(fuse_len - 2 * cap_len)
        .translate((-(wall_x - cap_len), 0, 0))
    )
    assy = cq.Assembly(name="Fuseholder_Littelfuse_Nano2_154x")
    assy.add(holder, name="holder", color=cq.Color(0.80, 0.64, 0.42))
    assy.add(clip, name="clips", color=TIN)
    assy.add(caps, name="fuse_caps", color=SILVER)
    assy.add(tube, name="fuse_body", color=cq.Color(0.93, 0.92, 0.88))
    return assy


def main():
    os.makedirs(OUT, exist_ok=True)
    for assy in (srp1265a(), fuseholder_154()):
        path = os.path.join(OUT, f"{assy.name}.step")
        assy.export(path)
        print(path)


if __name__ == "__main__":
    main()
