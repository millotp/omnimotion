#!/usr/bin/env python3
"""Work on a board of boards/. Run from hardware/; paths are relative to it.

    python3 tools/pcb.py <board> <command> [args]

Commands that need KiCad run this same file inside the kicad/kicad:10.0 image.
Freerouting 2.6.0 is downloaded on first use into tools/cache/, which is
git-ignored and also holds the files the commands pass to each other.

    drc [pcb]                       violations by type, then the unconnected count;
                                    the board's own PCB by default
    route <pcb> <out> [passes]      route with Freerouting and refill the zones
                                    (ROUTE_ONLY=<regex> routes only matching nets)

After parts have moved, or after a fresh route:

    handsolder <in> <out> [--report]   move a passive until an iron reaches its pads
    rip <original> <placed> <out> [stubs]
    finish <routed> <out>              outer GND fills, vias out of SMD pads
    post <installed> <in> <out> [drc.json]
    widen <orig> <in> <out>            necked-down rails back to width
    relief <in> <out> [drc.json]       thermal spokes, solid where current flows
                                       (SOLID in the board's bom.py)
    silk <in> <out> REF...             re-seat the reference labels of moved parts
    refill <in> <out>                  refill every zone, e.g. after holes move or go
"""

import argparse
import collections
import json
import math
import os
import re
import shutil
import subprocess
import sys
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
HW = os.path.dirname(HERE)
CACHE = os.path.join(HERE, "cache")
sys.path.insert(0, os.path.join(HW, "scripts"))
import kicadlib

FREEROUTING_URL = (
    "https://github.com/freerouting/freerouting/releases/download/"
    "v2.6.0/freerouting-cli-2.6.0-linux-arm64.tar.gz"
)


# --- DSN adjustments for Freerouting


def tweak_dsn(src, dst):
    with open(src) as f:
        text = f.read()

    # routing widths in µm by net name; widen takes them up to full width later
    WIDTHS = [
        (r"^VMOTOR$", "BranchVM", 250),
        (r"^5V_USB$", "UsbPower", 300),
        (r"/(OUT1_SW|OUT2_SW|RGB_5V)$", "Switched", 1000),
        (r"/M\d_[AB][12]$", "Phase", 300),
        (r"/M\d_BR[AB]$", "Sense", 300),
        (r"/5V_BUCK$", "Buck5V", 300),
    ]
    MOVE = {}
    for m in re.finditer(
        r'^    \(net ("[^"]*"|\S+)\n      \(pins', text, flags=re.MULTILINE
    ):
        for pattern, cls, width in WIDTHS:
            if re.search(pattern, m.group(1).strip('"')):
                MOVE[m.group(1)] = (cls, width)
                break

    def drop_from_classes(text, name):
        found = 0

        def strip(m):
            nonlocal found
            body, n = re.subn(
                r"(?<=[\s(])" + re.escape(name) + r"(?=[\s)])", "", m.group(2)
            )
            found += n
            return m.group(1) + body + m.group(3)

        text = re.sub(r"(\(class \S+)(.*?)(\(circuit)", strip, text, flags=re.DOTALL)
        assert found == 1, (name, found)
        return text

    for name in MOVE:
        text = drop_from_classes(text, name)

    classes = {}
    for name, (cls, width) in MOVE.items():
        classes.setdefault((cls, width), []).append(name)
    extra = ""
    for (cls, width), names in classes.items():
        extra += (
            f'    (class {cls} {" ".join(names)}\n      (circuit\n        (use_via "Via[0-3]_600:300_um")\n'
            f"      )\n      (rule\n        (width {width})\n        (clearance 200)\n      )\n    )\n"
        )
    i = text.index("  (wiring")
    j = text.rindex("  )", 0, i)
    text = text[:j] + extra + text[j:]
    # no vias inside SMD pads: they wick solder away from the joint
    i = text.index("    (rule\n", text.index("  (structure"))
    text = text[:i] + "    (control\n      (via_at_smd off)\n    )\n" + text[i:]
    # Freerouting ignores via_at_smd, so every SMD pad also gets a via keepout
    keep = ""
    with open(
        os.path.join(
            os.path.dirname(os.path.abspath(__file__)), "cache", "smd_pads.txt"
        )
    ) as f:
        for line in f:
            x0, y0, x1, y1 = (int(v) / 1000 for v in line.split())
            keep += f'    (via_keepout "" (rect F.Cu {x0:.1f} {-y1:.1f} {x1:.1f} {-y0:.1f}))\n'
    text = text[:i] + keep + text[i:]
    # the pre-routed copper is fixed
    i = text.index("  (wiring")
    text = text[:i] + text[i:].replace("(type route)", "(type protect)")
    only = os.environ.get("ROUTE_ONLY")
    if only:
        keep_net = re.compile(only)

        def drop_net(m):
            name = m.group(1).strip('"')
            return m.group(0) if keep_net.search(name) else ""

        text = re.sub(
            r'    \(net ("[^"]*"|\S+)\n      \(pins [^)]*\)\n    \)\n', drop_net, text
        )
    with open(dst, "w") as f:
        f.write(text)
    print("wrote", dst)


# --- KiCad operations, each run inside the container


def k_export(args):
    import pcbnew

    sys.argv = ["k", *list(args)]
    b = pcbnew.LoadBoard(sys.argv[1])
    assert pcbnew.ExportSpecctraDSN(b, "tools/cache/board.dsn")
    with open("tools/cache/smd_pads.txt", "w") as f:
        for p in b.GetPads():
            if p.GetAttribute() == pcbnew.PAD_ATTRIB_SMD:
                r = p.GetBoundingBox()
                f.write(f"{r.GetLeft()} {r.GetTop()} {r.GetRight()} {r.GetBottom()}\n")
    print("exported", sys.argv[1])


def k_import(args):
    import pcbnew

    sys.argv = ["k", *list(args)]
    b = pcbnew.LoadBoard(sys.argv[1])
    assert pcbnew.ImportSpecctraSES(b, sys.argv[2])
    # the session replaces all copper: put back the nets this run left out
    only = os.environ.get("ROUTE_ONLY")
    if only:
        src = pcbnew.LoadBoard(sys.argv[1])
        kept = 0
        for t in list(b.GetTracks()):
            if not re.search(only, t.GetNetname()):
                b.Delete(t)
        for t in src.GetTracks():
            if re.search(only, t.GetNetname()):
                continue
            if t.Type() == pcbnew.PCB_VIA_T:
                n = pcbnew.PCB_VIA(b)
                n.SetPosition(t.GetPosition())
                n.SetWidth(t.GetWidth(pcbnew.F_Cu))
                n.SetDrill(t.GetDrill())
            else:
                n = pcbnew.PCB_TRACK(b)
                n.SetStart(t.GetStart())
                n.SetEnd(t.GetEnd())
                n.SetWidth(t.GetWidth())
                n.SetLayer(t.GetLayer())
            n.SetNet(b.FindNet(t.GetNetname()))
            b.Add(n)
            kept += 1
        print("kept", kept, "tracks and vias of other nets")
    pcbnew.ZONE_FILLER(b).Fill(b.Zones())
    b.Save(sys.argv[3])
    print("saved", sys.argv[3])


def k_place(args):
    import pcbnew

    sys.argv = ["k", *list(args)]

    OX = OY = 50.0
    NEED = 2.0
    REACH = 5.0
    STEP = 0.25
    TO = pcbnew.ToMM
    MM = pcbnew.FromMM

    src, dst = sys.argv[1], sys.argv[2]
    report = "--report" in sys.argv
    b = pcbnew.LoadBoard(src)
    fps = {f.GetReference(): f for f in b.GetFootprints()}

    WALL_PREFIX = ("U", "L")
    WALL_REFS = {"D1", "D2", "D3", "D4", "D6", "F1"}
    # Kept where they are: the USB ESD part sits on the pair by design; LEDs and
    # their resistors are a deliberate row; the endstop RCs face THT headers that
    # go on after them.
    SKIP = {"D6", "JP1"}

    def is_wall(ref):
        return ref.startswith(WALL_PREFIX) or ref in WALL_REFS

    def rect_of(bb):
        return (
            TO(bb.GetLeft()) - OX,
            TO(bb.GetTop()) - OY,
            TO(bb.GetRight()) - OX,
            TO(bb.GetBottom()) - OY,
        )

    def body(fp):
        """Fab outline box: the part's real body (the module's antenna included)."""
        fab = [
            g
            for g in fp.GraphicalItems()
            if g.GetLayer() == pcbnew.F_Fab and g.GetClass() != "PCB_TEXT"
        ]
        if not fab:
            return court(fp)
        bb = fab[0].GetBoundingBox()
        for g in fab[1:]:
            bb.Merge(g.GetBoundingBox())
        r = rect_of(bb)
        # pads that stick out of the body (gull wings, castellations) count too
        for p in fp.Pads():
            pr = rect_of(p.GetBoundingBox())
            r = (min(r[0], pr[0]), min(r[1], pr[1]), max(r[2], pr[2]), max(r[3], pr[3]))
        return r

    def court(fp):
        c = fp.GetCourtyard(pcbnew.F_CrtYd)
        if c.OutlineCount():
            return rect_of(c.BBox())
        return rect_of(fp.GetBoundingBox(False))

    def space(fp):
        """Footprint keep-clear box; the module's courtyard spans its antenna
        keep-out, which parts on either side may sit next to."""
        if "ESP32" in fp.GetFPIDAsString():
            return body(fp)
        return court(fp)

    def overlap(a, b_, m=0.0):
        return (
            a[0] < b_[2] + m
            and b_[0] < a[2] + m
            and a[1] < b_[3] + m
            and b_[1] < a[3] + m
        )

    def two_pad(fp):
        ps = [p for p in fp.Pads() if p.IsOnLayer(pcbnew.F_Cu)]
        return ps if len(ps) == 2 else None

    def toe_strips(fp):
        """For each pad: (pad, strip past its toe of length NEED)."""
        ps = two_pad(fp)
        out = []
        for p, q in ((ps[0], ps[1]), (ps[1], ps[0])):
            px, py = TO(p.GetPosition().x) - OX, TO(p.GetPosition().y) - OY
            qx, qy = TO(q.GetPosition().x) - OX, TO(q.GetPosition().y) - OY
            r = rect_of(p.GetBoundingBox())
            if abs(px - qx) > abs(py - qy):
                if px > qx:
                    s = (r[2], r[1], r[2] + NEED, r[3])
                else:
                    s = (r[0] - NEED, r[1], r[0], r[3])
            else:
                if py > qy:
                    s = (r[0], r[3], r[2], r[3] + NEED)
                else:
                    s = (r[0], r[1] - NEED, r[2], r[1])
            out.append((p, s))
        return out

    walls = {r: body(f) for r, f in fps.items() if is_wall(r)}
    edge = rect_of(b.GetBoardEdgesBoundingBox())
    keepouts = [
        z for z in b.Zones() if z.GetIsRuleArea() and z.GetDoNotAllowFootprints()
    ]

    # copper a moved pad must not land on: vias and wide tracks of other nets
    HARD = [
        t
        for t in b.GetTracks()
        if t.Type() == pcbnew.PCB_VIA_T or t.GetWidth() >= pcbnew.FromMM(0.5)
    ]

    def on_copper(fp):
        for p in fp.Pads():
            for layer in p.GetLayerSet().CuStack():
                ps = p.GetEffectiveShape(layer)
                for t in HARD:
                    if (
                        t.GetNetCode() != p.GetNetCode()
                        and t.IsOnLayer(layer)
                        and ps.Collide(t.GetEffectiveShape(layer), pcbnew.FromMM(0.2))
                    ):
                        return True
        return False

    def blocked(fp):
        ref = fp.GetReference()
        out = []
        for p, s in toe_strips(fp):
            hit = [w for w, box in walls.items() if w != ref and overlap(s, box)]
            if hit:
                out.append((p.GetNumber(), hit))
        return out

    def ic_pins(fp):
        """For each pad on a non-power net: nearest pad of a wall on that net."""
        out = []
        for p in two_pad(fp):
            net = p.GetNetname()
            if net.split("/")[-1] in ("GND",):
                continue
            best = None
            for w in walls:
                for q in fps[w].Pads():
                    if q.GetNetname() == net:
                        d = TO((q.GetPosition() - p.GetPosition()).EuclideanNorm())
                        if best is None or d < best[0]:
                            best = (d, q)
            if best:
                out.append((p.GetNumber(), best[1], best[0]))
        return out

    moves = {}
    candidates = []
    for ref, fp in sorted(fps.items()):
        if ref in SKIP or is_wall(ref) or ref.startswith(("J", "TP", "MH", "SW")):
            continue
        if not two_pad(fp):
            continue
        bl = blocked(fp)
        if bl:
            candidates.append(ref)
            print(
                f"{ref:<4} blocked "
                + "; ".join(f"pad {n} by {','.join(w)}" for n, w in bl)
            )
    if report:
        sys.exit(0)

    for ref in candidates:
        fp = fps[ref]
        pos0 = fp.GetPosition()
        rot0 = fp.GetOrientationDegrees()
        links = ic_pins(fp)
        others = {r: space(f) for r, f in fps.items() if r != ref}
        best = None
        n = int(REACH / STEP)
        for rot in (rot0, rot0 + 90, rot0 + 180, rot0 + 270):
            for i in range(-n, n + 1):
                for j in range(-n, n + 1):
                    dx, dy = i * STEP, j * STEP
                    dist = math.hypot(dx, dy)
                    if dist > REACH:
                        continue
                    cost = dist + (0.3 if (rot - rot0) % 180 else 0)
                    if best and cost >= best[0]:
                        continue
                    fp.SetOrientationDegrees(rot)
                    fp.SetPosition(pcbnew.VECTOR2I(pos0.x + MM(dx), pos0.y + MM(dy)))
                    c = court(fp)
                    if (
                        c[0] < edge[0] + 0.5
                        or c[1] < edge[1] + 0.5
                        or c[2] > edge[2] - 0.5
                        or c[3] > edge[3] - 0.5
                    ):
                        continue
                    if any(overlap(c, o) for o in others.values()):
                        continue
                    if any(
                        z.Outline().Collide(fp.GetPosition(), MM(1.0)) for z in keepouts
                    ):
                        continue
                    if blocked(fp) or on_copper(fp):
                        continue
                    far = False
                    for num, q, d0 in links:
                        p = next(p for p in fp.Pads() if p.GetNumber() == num)
                        d = TO((q.GetPosition() - p.GetPosition()).EuclideanNorm())
                        if d > max(d0 + 1.5, 3.5):
                            far = True
                        cost += max(0.0, d - d0)
                    if far or (best and cost >= best[0]):
                        continue
                    best = (cost, dx, dy, rot)
        fp.SetOrientationDegrees(rot0)
        fp.SetPosition(pos0)
        if not best:
            print(f"{ref:<4} no spot within {REACH:.1f} mm")
            continue
        cost, dx, dy, rot = best
        fp.SetOrientationDegrees(rot)
        fp.SetPosition(pcbnew.VECTOR2I(pos0.x + MM(dx), pos0.y + MM(dy)))
        moves[ref] = {
            "dx": dx,
            "dy": dy,
            "rot": rot,
            "rot0": rot0,
            "x": TO(pos0.x) - OX + dx,
            "y": TO(pos0.y) - OY + dy,
        }
        print(f"{ref:<4} move {dx:+.2f} {dy:+.2f} rot {rot0} -> {rot % 360}")

    for ref in moves:
        c = court(fps[ref])
        hits = [r for r, f in fps.items() if r != ref and overlap(c, space(f))]
        bl = blocked(fps[ref])
        cu = on_copper(fps[ref])
        if hits or bl or cu:
            print(
                f"FINAL {ref:<4} overlaps {hits} blocked {bl}"
                f"{' ON COPPER' if cu else ''}"
            )

    with open(os.path.join(os.path.dirname(dst), "moves.json"), "w") as f:
        json.dump(moves, f, indent=1)
    b.Save(dst)


def k_rip(args):
    import pcbnew

    sys.argv = ["k", *list(args)]
    SRC, PLACED, DST = sys.argv[1:4]
    with open(
        os.path.join(os.path.dirname(os.path.abspath(__file__)), "cache", "moves.json")
    ) as fh:
        moves = json.load(fh)
    RAIL = re.compile(
        r"(^|/)(GND|\+3V3|VMOTOR|5V_SYS|5V_USB|5V_BUCK|RGB_5V|VBUS)$|_(A|B)[12]$|USB_D"
    )
    CLEAR = 0.2

    def mm(v):
        return pcbnew.ToMM(v)

    def kid(item):
        return item.m_Uuid.AsString()

    STUB_ONLY = len(sys.argv) > 4 and sys.argv[4] == "stubs"

    def is_rail(net):
        return STUB_ONLY or bool(RAIL.search(net))

    def chain_from_pads(b, refs):
        """KIIDs of tracks/vias from each pad of refs on a rail to the first via or junction."""
        tracks = [t for t in b.GetTracks() if t.Type() != pcbnew.PCB_VIA_T]
        [t for t in b.GetTracks() if t.Type() == pcbnew.PCB_VIA_T]
        [p for f in b.GetFootprints() for p in f.Pads()]
        out = set()
        for f in b.GetFootprints():
            if f.GetReference() not in refs:
                continue
            for p in f.Pads():
                if not is_rail(p.GetNetname()):
                    continue
                net = p.GetNetCode()
                todo = []
                for t in tracks:
                    if t.GetNetCode() != net or not p.IsOnLayer(t.GetLayer()):
                        continue
                    for a, z in (
                        (t.GetStart(), t.GetEnd()),
                        (t.GetEnd(), t.GetStart()),
                    ):
                        if p.HitTest(a):
                            todo.append((t, z))
                # the router necks rails down to 0.15 mm where it must: rip only
                # the stub on the pad and keep the trunk it joins
                out.update(kid(t) for t, _ in todo)
        return out

    orig = pcbnew.LoadBoard(SRC)
    rip = chain_from_pads(orig, moves)

    b = pcbnew.LoadBoard(PLACED)
    GND = b.FindNet("GND").GetNetCode()
    signal = set()
    for f in b.GetFootprints():
        if f.GetReference() in moves:
            for p in f.Pads():
                if not is_rail(p.GetNetname()):
                    signal.add(p.GetNetCode())

    # copper of other nets (or rails) now under a moved pad
    moved_pads = [
        p for f in b.GetFootprints() if f.GetReference() in moves for p in f.Pads()
    ]
    hit_signal, hit = set(), set()
    for t in b.GetTracks():
        for p in moved_pads:
            if t.GetNetCode() == p.GetNetCode() and t.GetNetCode() != 0:
                continue
            if not any(p.IsOnLayer(layer) for layer in t.GetLayerSet().Seq()):
                continue
            sh = t.GetEffectiveShape(p.GetLayer())
            if p.GetEffectiveShape(p.GetLayer()).Collide(sh, pcbnew.FromMM(CLEAR)):
                if is_rail(t.GetNetname()):
                    hit.add(kid(t))
                else:
                    hit_signal.add(t.GetNetCode())
                break
    print(
        "signal nets ripped whole:",
        len(signal | hit_signal),
        sorted(b.FindNet(n).GetNetname().split("/")[-1] for n in hit_signal - signal),
    )

    # free GND vias (no track on them) near moved parts
    boxes = []
    for f in b.GetFootprints():
        if f.GetReference() in moves:
            bb = f.GetBoundingBox(False)
            boxes.append(
                (
                    bb.GetLeft() - pcbnew.FromMM(1.5),
                    bb.GetTop() - pcbnew.FromMM(1.5),
                    bb.GetRight() + pcbnew.FromMM(1.5),
                    bb.GetBottom() + pcbnew.FromMM(1.5),
                )
            )
    trk = [t for t in b.GetTracks() if t.Type() != pcbnew.PCB_VIA_T]
    in_pad = [p for f in b.GetFootprints() for p in f.Pads()]
    free = 0
    gone = {"chain": 0, "hit": 0, "signal": 0}
    for t in list(b.GetTracks()):
        k = kid(t)
        if t.GetNetCode() in signal | hit_signal:
            gone["signal"] += 1
        elif k in rip:
            gone["chain"] += 1
        elif (
            k in hit
            or t.Type() == pcbnew.PCB_VIA_T
            and any(
                p.GetNetCode() == t.GetNetCode() and p.HitTest(t.GetPosition())
                for p in moved_pads
            )
        ):
            gone["hit"] += 1
        elif t.Type() == pcbnew.PCB_VIA_T and t.GetNetCode() == GND:
            pos = t.GetPosition()
            if not any(x0 < pos.x < x1 and y0 < pos.y < y1 for x0, y0, x1, y1 in boxes):
                continue
            if any(u.GetNetCode() == GND and u.HitTest(pos) for u in trk):
                continue
            if any(p.HitTest(pos) for p in in_pad):
                continue
            free += 1
        else:
            continue
        b.RemoveNative(t)
    print("removed", gone, "free GND vias", free)

    for z in list(b.Zones()):
        if (
            not z.GetIsRuleArea()
            and z.GetNetCode() == GND
            and (z.GetLayer() in (pcbnew.F_Cu, pcbnew.B_Cu))
            and z.Outline().Area() > 7000e12
        ):
            b.RemoveNative(z)
            print("removed outer GND fill", b.GetLayerName(z.GetLayer()))
    pcbnew.ZONE_FILLER(b).Fill(b.Zones())
    b.Save(DST)
    print("saved", DST)


def k_finish(args):
    import pcbnew

    sys.argv = ["k", *list(args)]
    SRC, DST = sys.argv[1:3]
    OX, OY = 50.0, 50.0
    b = pcbnew.LoadBoard(SRC)
    edge = b.GetBoardEdgesBoundingBox()
    W, H = pcbnew.ToMM(edge.GetWidth()), pcbnew.ToMM(edge.GetHeight())
    GND = b.FindNet("GND")

    def nm(v):
        return pcbnew.FromMM(v)

    def mm(v):
        return pcbnew.ToMM(v)

    def V(x, y):
        return pcbnew.VECTOR2I(nm(OX + x), nm(OY + y))

    def fill_zone(layer):
        z = pcbnew.ZONE(b)
        z.SetLayer(layer)
        z.SetNet(GND)
        z.SetAssignedPriority(0)
        z.SetMinThickness(nm(0.25))
        z.SetLocalClearance(nm(0.3))
        z.SetThermalReliefGap(nm(0.3))
        z.SetThermalReliefSpokeWidth(nm(0.5))
        z.SetPadConnection(pcbnew.ZONE_CONNECTION_THT_THERMAL)
        z.SetIslandRemovalMode(pcbnew.ISLAND_REMOVAL_MODE_ALWAYS)
        o = z.Outline()
        o.NewOutline()
        for x, y in ((0.4, 0.4), (W - 0.4, 0.4), (W - 0.4, H - 0.4), (0.4, H - 0.4)):
            o.Append(nm(OX + x), nm(OY + y))
        b.Add(z)

    for z in b.Zones():
        # through-holes get thermals in power pours; islands under 30 mm² can't sink the heat anyway
        if (
            not z.GetIsRuleArea()
            and z.GetPadConnection()
            in (pcbnew.ZONE_CONNECTION_FULL, pcbnew.ZONE_CONNECTION_THT_THERMAL)
            and z.GetNetCode() != GND.GetNetCode()
        ):
            z.SetThermalReliefSpokeWidth(nm(0.8))
            z.SetPadConnection(
                pcbnew.ZONE_CONNECTION_FULL
                if z.Outline().Area() < 30e12
                else pcbnew.ZONE_CONNECTION_THT_THERMAL
            )
    fill_zone(pcbnew.F_Cu)
    fill_zone(pcbnew.B_Cu)

    # ------------------------------------------------------ vias out of SMD pads
    # Freerouting drops vias into SMD pads even with (attach off): an open via in a
    # pad wicks the solder away. Move each one just outside its pad, nearest spot
    # first, and bridge the old position to the new one on every layer it used.
    COPPER = (pcbnew.F_Cu, pcbnew.In1_Cu, pcbnew.In2_Cu, pcbnew.B_Cu)
    CLEAR = 0.22

    def seg_dist(px, py, x0, y0, x1, y1):
        dx, dy = x1 - x0, y1 - y0
        L = dx * dx + dy * dy
        t = 0.0 if L == 0 else max(0.0, min(1.0, ((px - x0) * dx + (py - y0) * dy) / L))
        return math.hypot(px - x0 - t * dx, py - y0 - t * dy)

    def seg_seg(a, b_):
        (ax0, ay0, ax1, ay1), (bx0, by0, bx1, by1) = a, b_
        return (
            min(
                seg_dist(ax0, ay0, bx0, by0, bx1, by1),
                seg_dist(ax1, ay1, bx0, by0, bx1, by1),
                seg_dist(bx0, by0, ax0, ay0, ax1, ay1),
                seg_dist(bx1, by1, ax0, ay0, ax1, ay1),
            )
            if not seg_cross(a, b_)
            else 0.0
        )

    def seg_cross(a, b_):
        (x1, y1, x2, y2), (x3, y3, x4, y4) = a, b_
        d = (x2 - x1) * (y4 - y3) - (y2 - y1) * (x4 - x3)
        if d == 0:
            return False
        t = ((x3 - x1) * (y4 - y3) - (y3 - y1) * (x4 - x3)) / d
        u = ((x3 - x1) * (y2 - y1) - (y3 - y1) * (x2 - x1)) / d
        return 0 <= t <= 1 and 0 <= u <= 1

    def seg_box(s, box, m):
        x0, y0, x1, y1 = box
        if x0 - m <= s[0] <= x1 + m and y0 - m <= s[1] <= y1 + m:
            return True
        edges = ((x0, y0, x1, y0), (x1, y0, x1, y1), (x1, y1, x0, y1), (x0, y1, x0, y0))
        return any(seg_seg(s, e) < m for e in edges) or (
            x0 - m <= s[2] <= x1 + m and y0 - m <= s[3] <= y1 + m
        )

    def rel(p):
        return mm(p.x) - OX, mm(p.y) - OY

    def bbox(item):
        bb = item.GetBoundingBox()
        x0, y0 = mm(bb.GetX()) - OX, mm(bb.GetY()) - OY
        return x0, y0, x0 + mm(bb.GetWidth()), y0 + mm(bb.GetHeight())

    SMD = []  # (pad, layer, box)
    PADS = []  # (pad, layers, box)
    for f in b.GetFootprints():
        for p in f.Pads():
            box = bbox(p)
            if p.GetAttribute() == pcbnew.PAD_ATTRIB_SMD:
                SMD.append((p, p.GetLayer(), box))
                PADS.append((p, {p.GetLayer()}, box))
            else:
                PADS.append((p, set(COPPER), box))
    RULE_AREAS = [z for z in b.Zones() if z.GetIsRuleArea() and z.GetDoNotAllowVias()]
    POURS = [
        z
        for z in b.Zones()
        if not z.GetIsRuleArea()
        and z.GetNetCode() != GND.GetNetCode()
        and (z.IsOnLayer(pcbnew.F_Cu) or z.IsOnLayer(pcbnew.B_Cu))
    ]
    # plain-Python copies of the copper, so the search never goes through SWIG
    PADS_L = [(p.GetNetCode(), layers, box) for p, layers, box in PADS]
    SMD_L = [box for _, _, box in SMD]
    TRK = []  # [net, layer, sx, sy, ex, ey, half width]
    VIAS = []  # [via, net, x, y, r]
    for t in b.GetTracks():
        if t.Type() == pcbnew.PCB_VIA_T:
            VIAS.append(
                [
                    t,
                    t.GetNetCode(),
                    *rel(t.GetPosition()),
                    mm(t.GetWidth(pcbnew.F_Cu)) / 2,
                ]
            )
        else:
            TRK.append(
                [
                    t.GetNetCode(),
                    t.GetLayer(),
                    *rel(t.GetStart()),
                    *rel(t.GetEnd()),
                    mm(t.GetWidth()) / 2,
                ]
            )

    def near(x0, y0, R=5.0):
        def box_near(b_):
            return b_[0] - R < x0 < b_[2] + R and b_[1] - R < y0 < b_[3] + R

        return (
            [b_ for b_ in SMD_L if box_near(b_)],
            [q for q in PADS_L if box_near(q[2])],
            [
                t
                for t in TRK
                if min(t[2], t[4]) - R < x0 < max(t[2], t[4]) + R
                and min(t[3], t[5]) - R < y0 < max(t[3], t[5]) + R
            ],
            [v for v in VIAS if abs(v[2] - x0) < R and abs(v[3] - y0) < R],
        )

    def via_ok(L, net, x, y, r, old, host=(), touch=False):
        smd, pads, trk, vias = L
        for box in smd:
            # second pass: the ring may touch its own pad, the 0.3 mm hole stays 0.1 mm outside it
            m = 0.25 if touch and box in host else r + 0.05
            x0, y0, x1, y1 = box
            if x0 - m < x < x1 + m and y0 - m < y < y1 + m:
                return "pad"
        m = r + CLEAR
        for n, _, (x0, y0, x1, y1) in pads:
            if n != net and x0 - m < x < x1 + m and y0 - m < y < y1 + m:
                return "pad"
        for v in vias:
            if v[0] is not old and math.hypot(x - v[2], y - v[3]) < r + v[4] + 0.3:
                return "via"
        for n, _, sx, sy, ex, ey, hw in trk:
            if n != net and seg_dist(x, y, sx, sy, ex, ey) < m + hw:
                return "track"
        for z in RULE_AREAS:
            if z.Outline().Collide(V(x, y), nm(r + 0.05)):
                return "keepout"
        for z in POURS:
            if z.GetNetCode() != net and z.Outline().Collide(V(x, y), nm(m)):
                return "pour"
        return None

    def bridge_ok(L, net, layer, seg, w):
        _, pads, trk, vias = L
        m = w / 2 + CLEAR
        for n, layers, box in pads:
            if n != net and layer in layers and seg_box(seg, box, m):
                return False
        for v in vias:
            if v[1] != net and seg_dist(v[2], v[3], *seg) < m + v[4]:
                return False
        for n, lay, sx, sy, ex, ey, hw in trk:
            if n != net and lay == layer and seg_seg(seg, (sx, sy, ex, ey)) < m + hw:
                return False
        return True

    moved = 0
    for rec in VIAS:
        v, net, x0, y0, r = rec
        pos = v.GetPosition()
        hosts = [
            (p, layer)
            for p, layer, _ in SMD
            if p.GetNetCode() == net and p.HitTest(pos)
        ]
        # test pads carry no paste, so a via there wicks nothing away
        if not [
            p
            for p, _ in hosts
            if not p.GetParentFootprint().GetReference().startswith("TP")
        ]:
            continue
        L = near(x0, y0)
        # layers the via joins by track; the host pads' layers need a bridge too
        ends = {}
        for n, lay, sx, sy, ex, ey, hw in L[2]:
            if n == net and seg_dist(x0, y0, sx, sy, ex, ey) <= hw:
                ends[lay] = max(ends.get(lay, 0.0), 2 * hw)
        for _, layer in hosts:
            ends.setdefault(layer, 0.25)
        planes = {
            layer
            for z in b.Zones()
            if z.GetNetCode() == net and not z.GetIsRuleArea()
            for layer in z.GetLayerSet().Seq()
            if z.HitTestFilledArea(layer, pos)
        } - set(ends)
        fills = {
            layer: [
                (z.GetFill(layer), i)
                for z in b.Zones()
                if z.GetNetCode() == net
                and not z.GetIsRuleArea()
                and z.IsOnLayer(layer)
                for i in range(z.GetFill(layer).OutlineCount())
                if z.GetFill(layer).Contains(pos, i)
            ]
            for layer in ends
        }

        def same_fill(layer, q, fills=fills):
            # the pad's own fill piece already joins it to the new spot
            return any(f.Contains(V(*q), i) for f, i in fills[layer])

        best, why = None, {}
        host = [box for p, _, box in SMD if p.GetNetCode() == net and p.HitTest(pos)]
        for k in [(k, touch) for touch in (False, True) for k in range(1, 80)]:
            k, touch = k
            d = 0.05 * k
            for a in range(32):
                x = x0 + d * math.cos(a * math.pi / 16)
                y = y0 + d * math.sin(a * math.pi / 16)
                bad = via_ok(L, net, x, y, r, v, host, touch)
                if not bad and any(
                    not any(
                        z.GetNetCode() == net and z.HitTestFilledArea(layer, V(x, y))
                        for z in b.Zones()
                    )
                    for layer in planes
                ):
                    bad = "plane"
                if not bad:
                    bad = next(
                        (
                            b.GetLayerName(layer)
                            for layer, w in ends.items()
                            if not same_fill(layer, (x, y))
                            and not bridge_ok(L, net, layer, (x0, y0, x, y), w)
                        ),
                        None,
                    )
                if not bad:
                    best = (x, y)
                    break
                why[bad] = why.get(bad, 0) + 1
            if best:
                break
        name = v.GetNetname().split("/")[-1]
        if not best:
            print("via left in pad", name, round(x0, 2), round(y0, 2), why)
            continue
        v.SetPosition(V(*best))
        rec[2], rec[3] = best
        for layer, w in ends.items():
            t = pcbnew.PCB_TRACK(b)
            t.SetStart(V(x0, y0))
            t.SetEnd(V(*best))
            t.SetWidth(nm(w))
            t.SetLayer(layer)
            t.SetNetCode(net)
            b.Add(t)
            TRK.append([net, layer, x0, y0, *best, w / 2])
        moved += 1
    print("vias moved out of SMD pads:", moved)

    # ------------------------------------------------------------ stitching vias
    VIA_R, CLR = 0.3, 0.35
    segs, circles, boxes = [], [], []

    # vias the router walked past: connected on one layer only
    def track_layers(via):
        return {
            t.GetLayer()
            for t in b.GetTracks()
            if t.Type() != pcbnew.PCB_VIA_T
            and t.GetNetCode() == via.GetNetCode()
            and t.HitTest(via.GetPosition())
        }

    def pad_layers(via):
        out = set()
        for f in b.GetFootprints():
            for p in f.Pads():
                if p.GetNetCode() == via.GetNetCode() and p.HitTest(via.GetPosition()):
                    out |= (
                        {pcbnew.F_Cu, pcbnew.B_Cu}
                        if p.GetAttribute() == pcbnew.PAD_ATTRIB_PTH
                        else {p.GetLayer()}
                    )
        return out

    def zone_layers(via):
        return {
            layer
            for z in b.Zones()
            if z.GetNetCode() == via.GetNetCode()
            for layer in z.GetLayerSet().Seq()
            if z.HitTestFilledArea(layer, via.GetPosition())
        }

    for t in list(b.GetTracks()):
        if t.Type() == pcbnew.PCB_VIA_T and t.GetNetCode() != GND.GetNetCode():
            p = t.GetPosition()
            if len(track_layers(t) | pad_layers(t) | zone_layers(t)) == 1:
                print(
                    "removed one-layer via",
                    t.GetNetname().split("/")[-1],
                    mm(p.x) - OX,
                    mm(p.y) - OY,
                )
                b.RemoveNative(t)
    for t in b.GetTracks():
        if t.Type() == pcbnew.PCB_VIA_T:
            p = t.GetPosition()
            circles.append(
                (mm(p.x) - OX, mm(p.y) - OY, mm(t.GetWidth(pcbnew.F_Cu)) / 2)
            )
            continue
        if t.GetNetCode() == GND.GetNetCode():
            continue
        if t.GetLayer() in (pcbnew.F_Cu, pcbnew.B_Cu):
            s, e = t.GetStart(), t.GetEnd()
            segs.append(
                (
                    mm(s.x) - OX,
                    mm(s.y) - OY,
                    mm(e.x) - OX,
                    mm(e.y) - OY,
                    mm(t.GetWidth()) / 2,
                )
            )
    for f in b.GetFootprints():
        for p in f.Pads():
            bb = p.GetBoundingBox()
            x0, y0 = mm(bb.GetX()) - OX, mm(bb.GetY()) - OY
            boxes.append(
                (
                    x0,
                    y0,
                    x0 + mm(bb.GetWidth()),
                    y0 + mm(bb.GetHeight()),
                    p.GetNetCode() == GND.GetNetCode()
                    and p.GetAttribute() == pcbnew.PAD_ATTRIB_SMD,
                )
            )
    zones = []
    for z in b.Zones():
        if (
            z.GetIsRuleArea()
            or z.GetNetCode() != GND.GetNetCode()
            and (z.IsOnLayer(pcbnew.F_Cu) or z.IsOnLayer(pcbnew.B_Cu))
        ):
            bb = z.GetBoundingBox()
            x0, y0 = mm(bb.GetX()) - OX, mm(bb.GetY()) - OY
            zones.append((z, x0, y0, x0 + mm(bb.GetWidth()), y0 + mm(bb.GetHeight())))

    def ok(x, y):
        m = VIA_R + CLR
        for sx0, sy0, sx1, sy1, r in segs:
            if seg_dist(x, y, sx0, sy0, sx1, sy1) < m + r:
                return False
        for cx, cy, r in circles:
            if math.hypot(x - cx, y - cy) < m + r:
                return False
        for x0, y0, x1, y1, _ in boxes:
            if x0 - m < x < x1 + m and y0 - m < y < y1 + m:
                return False
        for z, x0, y0, x1, y1 in zones:
            if (
                x0 - m < x < x1 + m
                and y0 - m < y < y1 + m
                and z.Outline().Collide(V(x, y), nm(m))
            ):
                return False
        return True

    placed = []
    STEP = 4.0
    y = 2.5
    while y < H - 2.0:
        x = 2.5
        while x < W - 2.0:
            if ok(x, y) and all(math.hypot(x - px, y - py) > 2.5 for px, py in placed):
                v = pcbnew.PCB_VIA(b)
                v.SetPosition(V(x, y))
                v.SetWidth(nm(2 * VIA_R))
                v.SetDrill(nm(0.3))
                v.SetNet(GND)
                b.Add(v)
                placed.append((x, y))
                circles.append((x, y, VIA_R))
            x += STEP
        y += STEP
    print("stitching vias:", len(placed))

    pcbnew.ZONE_FILLER(b).Fill(b.Zones())
    b.Save(DST)
    print("saved", DST)


def k_post(args):
    import pcbnew

    sys.argv = ["k", *list(args)]
    ref = pcbnew.LoadBoard(sys.argv[1])
    b = pcbnew.LoadBoard(sys.argv[2])
    old = {z.m_Uuid.AsString(): z for z in ref.Zones()}
    for z in b.Zones():
        o = old.get(z.m_Uuid.AsString())
        if o is not None and not z.GetIsRuleArea():
            z.SetPadConnection(o.GetPadConnection())
            z.SetThermalReliefSpokeWidth(o.GetThermalReliefSpokeWidth())
            z.SetThermalReliefGap(o.GetThermalReliefGap())

    seen, dup = set(), 0
    for t in list(b.GetTracks()):
        if t.Type() == pcbnew.PCB_VIA_T:
            key = ("v", t.GetNetCode(), t.GetPosition().x, t.GetPosition().y)
        else:
            a, z = sorted(
                [(t.GetStart().x, t.GetStart().y), (t.GetEnd().x, t.GetEnd().y)]
            )
            key = ("t", t.GetNetCode(), t.GetLayer(), a, z, t.GetWidth())
        if key in seen:
            b.RemoveNative(t)
            dup += 1
        seen.add(key)
    print("duplicate tracks/vias removed:", dup)

    gone = 0
    if len(sys.argv) > 4:
        with open(sys.argv[4]) as fh:
            d = json.load(fh)
        ids = {
            i["uuid"]
            for v in d["violations"]
            if v["type"] in ("track_dangling", "via_dangling")
            for i in v["items"]
        }
        pads = [p for f in b.GetFootprints() for p in f.Pads()]
        for t in list(b.GetTracks()):
            if t.m_Uuid.AsString() not in ids:
                continue
            if t.Type() == pcbnew.PCB_VIA_T or t.GetLength() < pcbnew.FromMM(0.05):
                b.RemoveNative(t)
                gone += 1
                continue
            # keep the span between the outermost points where the net touches it
            s, e = t.GetStart(), t.GetEnd()
            d = e - s
            L2 = float(d.x) ** 2 + float(d.y) ** 2
            hw = t.GetWidth() / 2

            def along(p, L2=L2, s=s, d=d):
                return 0.0 if L2 == 0 else ((p.x - s.x) * d.x + (p.y - s.y) * d.y) / L2

            ts = []
            me = t.m_Uuid.AsString()
            for u in b.GetTracks():
                if (
                    u.m_Uuid.AsString() == me
                    or u.GetNetCode() != t.GetNetCode()
                    or not u.IsOnLayer(t.GetLayer())
                ):
                    continue
                if u.Type() == pcbnew.PCB_VIA_T:
                    pts = [u.GetPosition()]
                else:
                    pts = [u.GetStart(), u.GetEnd()]
                    for q in (s, e):
                        if u.HitTest(q, 1000):
                            pts.append(q)
                for q in pts:
                    if t.HitTest(q, int(hw)):
                        ts.append(min(1.0, max(0.0, along(q))))
            for p in pads:
                if p.GetNetCode() == t.GetNetCode() and p.IsOnLayer(t.GetLayer()):
                    for q in (s, e):
                        if p.HitTest(q):
                            ts.append(along(q))
            if len(ts) < 2 or max(ts) - min(ts) < 1e-3:
                b.RemoveNative(t)
            else:
                a, z = min(ts), max(ts)
                t.SetStart(pcbnew.VECTOR2I(int(s.x + a * d.x), int(s.y + a * d.y)))
                t.SetEnd(pcbnew.VECTOR2I(int(s.x + z * d.x), int(s.y + z * d.y)))
            gone += 1
    print("dangling tracks trimmed or removed:", gone)
    pcbnew.ZONE_FILLER(b).Fill(b.Zones())
    b.Save(sys.argv[3])
    print("saved", sys.argv[3])


def k_widen(args):
    import pcbnew

    sys.argv = ["k", *list(args)]
    RAIL = re.compile(
        r"(^|/)(GND|\+3V3|VMOTOR|5V_SYS|5V_USB|5V_BUCK|RGB_5V|DC_IN)$|/M\d_([AB][12]|BR[AB])$"
    )
    CLS = {
        "GND": 0.5,
        "+3V3": 0.6,
        "VMOTOR": 0.8,
        "5V_SYS": 1.0,
        "5V_USB": 0.8,
        "5V_BUCK": 1.0,
        "RGB_5V": 1.0,
        "DC_IN": 2.0,
    }
    CLEAR = pcbnew.FromMM(0.21)
    a = pcbnew.LoadBoard(sys.argv[1])
    b = pcbnew.LoadBoard(sys.argv[2])

    def key(t):
        s, e = t.GetStart(), t.GetEnd()
        ends = sorted(
            [(round(s.x / 1e4), round(s.y / 1e4)), (round(e.x / 1e4), round(e.y / 1e4))]
        )
        return (t.GetNetname(), t.GetLayer(), tuple(ends), t.GetWidth())

    old = {key(t) for t in a.GetTracks() if t.Type() != pcbnew.PCB_VIA_T}
    pads = [p for f in b.GetFootprints() for p in f.Pads()]
    items = list(b.GetTracks())
    keepouts = [z for z in b.Zones() if z.GetIsRuleArea() and z.GetDoNotAllowTracks()]

    def clear(t):
        layer = t.GetLayer()
        sh = t.GetEffectiveShape(layer)
        for z in keepouts:
            if z.IsOnLayer(layer) and z.Outline().Collide(sh, 0):
                return False
        for u in items:
            if (
                u.GetNetCode() != t.GetNetCode()
                and u.IsOnLayer(layer)
                and sh.Collide(u.GetEffectiveShape(layer), CLEAR)
            ):
                return False
        for p in pads:
            if (
                p.GetNetCode() != t.GetNetCode()
                and p.IsOnLayer(layer)
                and sh.Collide(p.GetEffectiveShape(layer), CLEAR)
            ):
                return False
        return True

    for t in items:
        if t.Type() == pcbnew.PCB_VIA_T or key(t) in old:
            continue
        name = t.GetNetname().split("/")[-1]
        if not RAIL.search(t.GetNetname()):
            # Freerouting's pin neck-downs can dip under the 0.15 mm board minimum
            w0 = t.GetWidth()
            if w0 < pcbnew.FromMM(0.15):
                t.SetWidth(pcbnew.FromMM(0.15))
                if clear(t):
                    print(f"{name:<7} {pcbnew.ToMM(w0):.2f} -> 0.15 neck")
                else:
                    t.SetWidth(w0)
            continue
        w0 = t.GetWidth()
        want = pcbnew.FromMM(CLS.get(name) or (1.0 if "_BR" in name else 1.5))
        best = w0
        w = w0 + pcbnew.FromMM(0.05)
        while w <= want:
            t.SetWidth(w)
            if not clear(t):
                break
            best = w
            w += pcbnew.FromMM(0.05)
        t.SetWidth(best)
        if best != w0:
            print(
                f"{name:<7} {pcbnew.ToMM(w0):.2f} -> {pcbnew.ToMM(best):.2f}  "
                f"len {pcbnew.ToMM(t.GetLength()):.2f} at "
                f"{pcbnew.ToMM(t.GetStart().x) - 50:.2f},"
                f"{pcbnew.ToMM(t.GetStart().y) - 50:.2f}"
            )
    pcbnew.ZONE_FILLER(b).Fill(b.Zones())
    b.Save(sys.argv[3])


def k_relief(args):
    import pcbnew

    solid = kicadlib.Board(args[0]).bom.SOLID
    sys.argv = ["k", *args[1:]]
    b = pcbnew.LoadBoard(sys.argv[1])
    GND = b.FindNet("GND").GetNetCode()

    for z in b.Zones():
        if (
            not z.GetIsRuleArea()
            and z.GetNetCode() == GND
            and z.GetLayer() in (pcbnew.F_Cu, pcbnew.B_Cu)
            and z.Outline().Area() > 7000e12
        ):
            z.SetPadConnection(pcbnew.ZONE_CONNECTION_THERMAL)
            z.SetThermalReliefGap(pcbnew.FromMM(0.3))
            z.SetThermalReliefSpokeWidth(pcbnew.FromMM(0.5))

    n = 0
    for f in b.GetFootprints():
        ref = f.GetReference()
        two = (
            len([p for p in f.Pads() if p.GetAttribute() == pcbnew.PAD_ATTRIB_SMD]) == 2
        )
        if ref in solid or (not two and not ref.startswith(("J", "SW", "TP", "MH"))):
            f.SetLocalZoneConnection(pcbnew.ZONE_CONNECTION_FULL)
            n += 1
    print("solid footprints:", n)

    if len(sys.argv) > 3:
        with open(sys.argv[3]) as fh:
            d = json.load(fh)
        ids = {
            i["uuid"]
            for v in d["violations"]
            if v["type"] == "starved_thermal"
            for i in v["items"]
        }
        for f in b.GetFootprints():
            for p in f.Pads():
                if p.m_Uuid.AsString() in ids:
                    p.SetLocalZoneConnection(pcbnew.ZONE_CONNECTION_FULL)
                    print("solid pad", f.GetReference(), p.GetNumber())
    pcbnew.ZONE_FILLER(b).Fill(b.Zones())
    b.Save(sys.argv[2])
    print("saved", sys.argv[2])


def k_refill(args):
    import pcbnew

    src, dst = args[0], args[1]
    b = pcbnew.LoadBoard(src)
    pcbnew.ZONE_FILLER(b).Fill(b.Zones())
    b.Save(dst)
    print("refilled", dst)


def k_silk(args):
    import pcbnew

    sys.argv = ["k", *list(args)]
    SHRINK, PAD_GAP, SILK_GAP, EDGE = 0.15, 0.15, 0.1, 0.5
    src, dst, refs = sys.argv[1], sys.argv[2], sys.argv[3:]
    b = pcbnew.LoadBoard(src)
    e = b.GetBoardEdgesBoundingBox()
    edge = (
        pcbnew.ToMM(e.GetLeft()) + EDGE,
        pcbnew.ToMM(e.GetTop()) + EDGE,
        pcbnew.ToMM(e.GetRight()) - EDGE,
        pcbnew.ToMM(e.GetBottom()) - EDGE,
    )

    def rect(bb, s=0.0):
        return (
            pcbnew.ToMM(bb.GetLeft()) + s,
            pcbnew.ToMM(bb.GetTop()) + s,
            pcbnew.ToMM(bb.GetRight()) - s,
            pcbnew.ToMM(bb.GetBottom()) - s,
        )

    def hits(a, c, gap):
        return not (
            a[2] + gap <= c[0]
            or c[2] + gap <= a[0]
            or a[3] + gap <= c[1]
            or c[3] + gap <= a[1]
        )

    pads = [
        rect(p.GetBoundingBox())
        for f in b.GetFootprints()
        for p in f.Pads()
        if p.IsOnLayer(pcbnew.F_Cu)
    ]
    fps = {f.GetReference(): f for f in b.GetFootprints()}

    def bodies():
        out = []
        for f in b.GetFootprints():
            if f.GetReference().startswith(("TP", "MH")):
                continue
            fab = [
                g
                for g in f.GraphicalItems()
                if g.GetLayer() == pcbnew.F_Fab and g.GetClass() != "PCB_TEXT"
            ]
            if fab:
                bb = fab[0].GetBoundingBox()
                for g in fab[1:]:
                    bb.Merge(g.GetBoundingBox())
                out.append(rect(bb))
        return out

    BODIES = bodies()

    def silk_boxes(skip):
        out = []
        for f in b.GetFootprints():
            r = f.Reference()
            if (
                f.GetReference() != skip
                and r.IsVisible()
                and r.GetLayer() == pcbnew.F_SilkS
            ):
                out.append(rect(r.GetBoundingBox(), SHRINK))
            for g in f.GraphicalItems():
                if g.GetLayer() == pcbnew.F_SilkS:
                    out.append(rect(g.GetBoundingBox()))
        for d in b.Drawings():
            if d.GetLayer() == pcbnew.F_SilkS:
                out.append(
                    rect(
                        d.GetBoundingBox(),
                        SHRINK if d.GetClass() == "PCB_TEXT" else 0.0,
                    )
                )
        return out

    for ref in refs:
        f = fps[ref]
        t = f.Reference()
        others = silk_boxes(ref)
        c = f.GetPosition()
        cx, cy = pcbnew.ToMM(c.x), pcbnew.ToMM(c.y)
        near = (cx - 8, cy - 8, cx + 8, cy + 8)
        pads_n = [p for p in pads if hits(p, near, 0)]
        others = [o for o in others if hits(o, near, 0)]
        # a label under any part body is hidden once the board is assembled
        others += [o for o in BODIES if hits(o, near, 0)]
        best = None
        for ang in (0, 90):
            t.SetTextAngleDegrees(ang)
            for i in range(-50, 51):
                for j in range(-50, 51):
                    dx, dy = i * 0.1, j * 0.1
                    d = math.hypot(dx, dy) + (0.4 if ang else 0.0)
                    if best and d >= best[0]:
                        continue
                    t.SetPosition(
                        pcbnew.VECTOR2I(pcbnew.FromMM(cx + dx), pcbnew.FromMM(cy + dy))
                    )
                    r = rect(t.GetBoundingBox(), SHRINK)
                    if (
                        r[0] < edge[0]
                        or r[1] < edge[1]
                        or r[2] > edge[2]
                        or r[3] > edge[3]
                    ):
                        continue
                    if any(hits(r, p, PAD_GAP) for p in pads_n):
                        continue
                    if any(hits(r, o, SILK_GAP) for o in others):
                        continue
                    best = (d, dx, dy, ang)
        if not best:
            print(ref, "no spot")
            continue
        _, dx, dy, ang = best
        t.SetTextAngleDegrees(ang)
        t.SetPosition(pcbnew.VECTOR2I(pcbnew.FromMM(cx + dx), pcbnew.FromMM(cy + dy)))
        print(f"{ref:<4} {dx:+.2f} {dy:+.2f} {ang}°")
    b.Save(dst)


def run(cmd, **kw):
    r = subprocess.run(cmd, check=False, **kw)
    if r.returncode:
        sys.exit(r.returncode)


def in_kicad(command, args):
    """Run one KiCad command of this file inside the KiCad image."""
    quoted = " ".join("'" + a.replace("'", "'\\''") + "'" for a in [command, *args])
    run(
        [
            "docker",
            "run",
            "--rm",
            "--ulimit",
            "core=0",
            "--platform",
            "linux/amd64",
            "-e",
            "ROUTE_ONLY",
            "-v",
            f"{HW}:/hw",
            "-w",
            "/hw",
            "kicad/kicad:10.0",
            "bash",
            "-c",
            "ulimit -c 0; python3 tools/pcb.py --kicad " + quoted,
        ]
    )


def freerouting():
    """The Freerouting CLI, downloaded into the cache on first use."""
    exe = os.path.join(CACHE, "freerouting-cli")
    if not os.path.exists(exe):
        os.makedirs(CACHE, exist_ok=True)
        archive = os.path.join(CACHE, "freerouting.tgz")
        print("downloading Freerouting 2.6.0")
        urllib.request.urlretrieve(FREEROUTING_URL, archive)
        run(["tar", "xzf", archive, "-C", CACHE])
        os.remove(archive)
        os.chmod(exe, 0o755)
    return exe


def drc(board, pcb):
    os.makedirs(CACHE, exist_ok=True)
    run(
        [
            "docker",
            "run",
            "--rm",
            "--ulimit",
            "core=0",
            "--platform",
            "linux/amd64",
            "-v",
            f"{HW}:/hw",
            "-w",
            "/hw",
            "kicad/kicad:10.0",
            "bash",
            "-c",
            (
                f"cp '{pcb}' /tmp/b.kicad_pcb && "
                f"cp boards/{board.name}/{board.name}.kicad_pro /tmp/b.kicad_pro && "
                f"cp boards/{board.name}/{board.name}.kicad_dru /tmp/b.kicad_dru && "
                "kicad-cli pcb drc --format json --severity-all -o /tmp/drc.json /tmp/b.kicad_pcb "
                ">/dev/null && cp /tmp/drc.json tools/cache/drc.json"
            ),
        ]
    )
    with open(os.path.join(CACHE, "drc.json")) as f:
        d = json.load(f)
    counts = collections.Counter(
        (v["severity"], v["type"]) for v in d.get("violations", [])
    )
    for (severity, kind), n in sorted(counts.items()):
        print(f"{severity:8} {kind:32} {n}")
    unconnected = len(d.get("unconnected_items", []))
    print("unconnected:", unconnected)
    errors = [v for v in d.get("violations", []) if v["severity"] == "error"]
    for v in errors:
        print(v["description"], *(i["description"] for i in v["items"]), sep="\n  ")
    if errors or unconnected:
        sys.exit(1)


def route(board, pcb, out, passes):
    os.makedirs(CACHE, exist_ok=True)
    # export from a copy with no project beside it, so every net starts in the
    # default class and tweak_dsn alone sets the routing widths
    shutil.copy(pcb, os.path.join(CACHE, "route_export.kicad_pcb"))
    in_kicad("export", ["tools/cache/route_export.kicad_pcb"])
    tweak_dsn(os.path.join(CACHE, "board.dsn"), os.path.join(CACHE, "route.dsn"))
    exe = os.path.relpath(freerouting(), CACHE)
    name = f"freerouting-{os.getpid()}"
    p = subprocess.Popen(
        [
            "docker",
            "run",
            "--rm",
            "--name",
            name,
            "--ulimit",
            "core=0",
            "--platform",
            "linux/arm64",
            "-v",
            f"{CACHE}:/w",
            "-w",
            "/w",
            "debian:bookworm-slim",
            f"/w/{exe}",
            "-de",
            "route.dsn",
            "-do",
            "route.ses",
            "-mp",
            passes,
            "-mt",
            "4",
            "--router.autorouter.stagnation_pass_limit",
            passes,
            "--router.optimizer.enabled",
            "false",
            "--router.autorouter.explore_fallback_strategies",
            "false",
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    # a stuck run looks like a slow one: log as it goes, and stop it after ROUTE_TIMEOUT s
    timeout = float(os.environ.get("ROUTE_TIMEOUT", "1200"))
    timer = __import__("threading").Timer(
        timeout,
        lambda: subprocess.run(
            ["docker", "kill", name], check=False, capture_output=True
        ),
    )
    timer.start()
    with open(os.path.join(CACHE, "freerouting.log"), "w") as log:
        for line in p.stdout:
            log.write(line)
            log.flush()
            if (
                "unrouted connection" in line
                or line.strip().startswith("- ")
                or "Saving" in line
            ):
                print(line.strip(), flush=True)
    timer.cancel()
    if p.wait():
        sys.exit(
            f"Freerouting stopped (exit {p.returncode}); see tools/cache/freerouting.log"
        )
    # the zone fill on import needs the project's net classes and custom rules
    shutil.copy(pcb, os.path.join(CACHE, "route_import.kicad_pcb"))
    for ext in ("kicad_pro", "kicad_dru"):
        shutil.copy(
            f"{board.dir}/{board.name}.{ext}",
            os.path.join(CACHE, "route_import." + ext),
        )
    in_kicad(
        "import", ["tools/cache/route_import.kicad_pcb", "tools/cache/route.ses", out]
    )


KICAD = {
    "export": k_export,
    "import": k_import,
    "place": k_place,
    "rip": k_rip,
    "finish": k_finish,
    "post": k_post,
    "widen": k_widen,
    "relief": k_relief,
    "silk": k_silk,
    "refill": k_refill,
}

COMMANDS = {
    "drc": (0, lambda b, a: drc(b, a[0] if a else os.path.relpath(b.pcb, HW))),
    "route": (2, lambda b, a: route(b, a[0], a[1], a[2] if len(a) > 2 else "20")),
    "handsolder": (2, lambda _, a: in_kicad("place", a)),
    "rip": (3, lambda _, a: in_kicad("rip", a)),
    "finish": (2, lambda _, a: in_kicad("finish", a)),
    "post": (3, lambda _, a: in_kicad("post", a)),
    "widen": (3, lambda _, a: in_kicad("widen", a)),
    "relief": (2, lambda b, a: in_kicad("relief", [b.name, *a])),
    "silk": (2, lambda _, a: in_kicad("silk", a)),
    "refill": (2, lambda _, a: in_kicad("refill", a)),
}


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--kicad":
        os.chdir(HW)
        KICAD[sys.argv[2]](sys.argv[3:])
        return
    if len(sys.argv) < 3 or sys.argv[2] not in COMMANDS:
        print(__doc__)
        print("boards:", *kicadlib.board_names())
        sys.exit(len(sys.argv) > 1 and sys.argv[1] not in ("-h", "--help"))
    name, args = sys.argv[2], sys.argv[3:]
    need, fn = COMMANDS[name]
    if len(args) < need:
        sys.exit(f"{name} needs at least {need} arguments; see tools/pcb.py --help")
    try:
        board = kicadlib.Board(sys.argv[1])
    except argparse.ArgumentTypeError as e:
        sys.exit(str(e))
    os.chdir(HW)
    fn(board, args)


if __name__ == "__main__":
    main()
