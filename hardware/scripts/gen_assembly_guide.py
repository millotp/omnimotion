#!/usr/bin/env python3
"""Build the section-by-section assembly and bring-up guide.

The parts of each section come from the KiCad schematic (through gen_bom.py) and
their order from the board's assembly.py. Every placed part is listed exactly
once: the script stops if a part is in no section or in two. Each section also
gets a top view of the board, drawn from the KiCad PCB in black and white: only
the outline and pads of that section's parts, no traces. Section 0 holds the
parts that need a hot plate; every other section lists its parts in the order
they are soldered.

Run:  python3 scripts/gen_assembly_guide.py BOARD
"""

import argparse
import html
import math
import re
from datetime import date

import gen_bom as b
import kicadlib as k
from kicadlib import fmt, rot
from parts import LIB


def E(spec):
    """'R28-R30 C33' -> ['R28', 'R29', 'R30', 'C33']"""
    out = []
    for tok in spec.split():
        m = re.fullmatch(r"([A-Z]+)(\d+)-([A-Z]+)(\d+)", tok)
        if m:
            assert m[1] == m[3], tok
            out += [f"{m[1]}{i}" for i in range(int(m[2]), int(m[4]) + 1)]
        else:
            out.append(tok)
    return out


def section_refs(sec):
    """The parts a section solders, then the bare test pads it probes."""
    return [r for refs, _ in sec["steps"] for r in E(refs)] + sec["tps"].split()


def part_rows(board, refs, parts):
    """BOM-style rows for the given references, in the order given, one row per BOM line."""
    groups = {}
    for ref in refs:
        key = board.bom.VALUES[b.split(ref)[0]][parts[ref]]
        groups.setdefault(key, []).append(ref)
    rows = []
    for key, members in groups.items():
        p = LIB[key]
        rows.append((len(members), " ".join(members), p["value"], p["pkg"], p["mpn"]))
    return rows


def check_assignment(sections, parts):
    """Every placed part in exactly one section, and no unknown reference."""
    owner = {}
    for n, sec in enumerate(sections):
        for ref in section_refs(sec):
            if ref not in parts:
                raise SystemExit(f"section {n} lists unknown part {ref}")
            if ref in owner:
                raise SystemExit(f"{ref} is in sections {owner[ref]} and {n}")
            owner[ref] = n
    missing = sorted(set(parts) - set(owner), key=b.split)
    if missing:
        raise SystemExit("parts in no section: {}".format(" ".join(missing)))
    return owner


def probe_rows(parts, nets, owner):
    """Test point, the net it probes, and the section that uses it."""
    rows = []
    for ref in sorted((r for r in parts if b.split(r)[0] == "TP"), key=b.split):
        net = next(
            n for n, members in nets.items() if any(r == ref for r, _ in members)
        )
        rows.append((ref, net.rsplit("/", 1)[-1], owner[ref]))
    return rows


HOLE = "#fff"
STROKE = "1.1"  # px on the page, whatever the zoom (non-scaling-stroke)
BODY_KINDS = ("fp_line", "fp_rect", "fp_circle", "fp_poly")


def pts(points):
    return " ".join(fmt(x) + "," + fmt(y) for x, y in points)


def place(x, y, r, lx, ly):
    """Footprint-local point to board coordinates (KiCad turns counter-clockwise)."""
    dx, dy = rot(lx, ly, r)
    return x + dx, y + dy


def at3(node):
    v = k.nums(node, "at") or [0.0, 0.0]
    return v[0], v[1], (v[2] if len(v) > 2 else 0.0)


def xy(node, name):
    v = k.nums(node, name)
    return v[0], v[1]


def layer(node):
    return k.child(node, "layer")[1]


def body_svg(fp_at, node):
    """A footprint's outline (F.Fab, no silkscreen), in black, in board coordinates."""
    x, y, r = fp_at
    sw = STROKE

    def P(px, py):
        return place(x, y, r, px, py)

    if node[0] == "fp_line":
        a, b_ = P(*xy(node, "start")), P(*xy(node, "end"))
        return f'<path d="M{fmt(a[0])} {fmt(a[1])}L{fmt(b_[0])} {fmt(b_[1])}" fill="none" stroke="#000" stroke-width="{sw}" vector-effect="non-scaling-stroke"/>'
    if node[0] == "fp_rect":
        (x1, y1), (x2, y2) = xy(node, "start"), xy(node, "end")
        corners = [(x1, y1), (x2, y1), (x2, y2), (x1, y2)]
        return f'<polygon points="{pts([P(*c) for c in corners])}" fill="none" stroke="#000" stroke-width="{sw}" vector-effect="non-scaling-stroke"/>'
    if node[0] == "fp_circle":
        cx, cy = P(*xy(node, "center"))
        c, e = xy(node, "center"), xy(node, "end")
        rad = math.hypot(e[0] - c[0], e[1] - c[1])
        return f'<circle cx="{fmt(cx)}" cy="{fmt(cy)}" r="{fmt(rad)}" fill="none" stroke="#000" stroke-width="{sw}" vector-effect="non-scaling-stroke"/>'
    pl = k.child(node, "pts")
    return '<polygon points="{}" fill="none" stroke="#000" stroke-width="{}" vector-effect="non-scaling-stroke"/>'.format(
        pts([P(float(p[1]), float(p[2])) for p in k.children(pl, "xy")]), sw
    )


def pad_svg(fp_at, pad):
    """Copper takes the class colour of its <use>; drill holes are always dark."""
    x, y, r = fp_at
    px, py, pr = at3(pad)

    def P(lx, ly):
        return place(x, y, r, lx, ly)

    out = []
    size = k.nums(pad, "size")
    if pad[2] != "np_thru_hole" and size:
        w, h = size
        cx, cy = P(px, py)
        if pad[3] == "circle":
            out.append(f'<circle cx="{fmt(cx)}" cy="{fmt(cy)}" r="{fmt(w / 2)}"/>')
        else:
            corners = []
            for sx, sy in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                dx, dy = rot(sx * w / 2, sy * h / 2, pr)
                corners.append(P(px + dx, py + dy))
            out.append(f'<polygon points="{pts(corners)}"/>')
    drill = k.nums(pad, "drill")
    if drill:
        cx, cy = P(px, py)
        out.append(
            f'<circle cx="{fmt(cx)}" cy="{fmt(cy)}" r="{fmt(min(drill) / 2)}" fill="{HOLE}"/>'
        )
    return "".join(out)


def extent(fp_at, fp, pads):
    """Bounding box (x0, y0, x1, y1) of a footprint's F.Fab outline and pads, in board mm."""
    x, y, r = fp_at
    out = []
    for n in fp:
        if not (
            isinstance(n, list) and n and n[0] in BODY_KINDS and layer(n) == "F.Fab"
        ):
            continue
        if n[0] == "fp_circle":
            c, e = xy(n, "center"), xy(n, "end")
            rad = math.hypot(e[0] - c[0], e[1] - c[1])
            local = [(c[0] - rad, c[1] - rad), (c[0] + rad, c[1] + rad)]
        elif n[0] == "fp_poly":
            local = [
                (float(q[1]), float(q[2])) for q in k.children(k.child(n, "pts"), "xy")
            ]
        elif n[0] == "fp_rect":
            (x1, y1), (x2, y2) = xy(n, "start"), xy(n, "end")
            local = [(x1, y1), (x2, y1), (x2, y2), (x1, y2)]
        else:
            local = [xy(n, "start"), xy(n, "end")]
        out += [place(x, y, r, *q) for q in local]
    for pad in pads:
        px, py, pr = at3(pad)
        w, h = k.nums(pad, "size") or (0.0, 0.0)
        for sx, sy in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
            dx, dy = rot(sx * w / 2, sy * h / 2, pr)
            out.append(place(x, y, r, px + dx, py + dy))
    return (
        min(a for a, _ in out),
        min(b_ for _, b_ in out),
        max(a for a, _ in out),
        max(b_ for _, b_ in out),
    )


def pcb_board(path):
    """Everything the figures draw, once: each footprint's outline and pads, and the board edge.

    No tracks, no vias, no copper, no board fill. Bare test pads (TP) are drawn as
    open rings: they are probed, not soldered."""
    with open(path, encoding="utf-8") as f:
        t = k.sexpr(f.read())
    defs, refs, boxes = [], [], {}
    for fp in k.children(t, "footprint"):
        ref = k.props(fp)["Reference"]
        fp_at = at3(fp)
        pads = k.children(fp, "pad")
        body = [
            body_svg(fp_at, n)
            for n in fp
            if isinstance(n, list) and n and n[0] in BODY_KINDS and layer(n) == "F.Fab"
        ]
        refs.append(ref)
        boxes[ref] = extent(fp_at, fp, pads)
        if b.split(ref)[0] == "TP":
            defs.append(
                '<g id="fp-{}" fill="#fff" stroke="#000" stroke-width="1.1" vector-effect="non-scaling-stroke">{}</g>'.format(
                    ref, "".join(pad_svg(fp_at, p) for p in pads)
                )
            )
        else:
            defs.append(
                '<g id="fp-{}">{}{}</g>'.format(
                    ref, "".join(body), "".join(pad_svg(fp_at, p) for p in pads)
                )
            )

    edge = []
    for n in t:
        if (
            isinstance(n, list)
            and n
            and n[0] in ("gr_line", "gr_arc")
            and layer(n) == "Edge.Cuts"
        ):
            edge += [xy(n, "start"), xy(n, "end")]
    x0, x1 = min(a for a, _ in edge), max(a for a, _ in edge)
    y0, y1 = min(b_ for _, b_ in edge), max(b_ for _, b_ in edge)
    defs.append(
        f'<rect id="board" x="{fmt(x0)}" y="{fmt(y0)}" width="{fmt(x1 - x0)}" height="{fmt(y1 - y0)}" rx="1" fill="none" '
        'stroke="#000" stroke-width="1" vector-effect="non-scaling-stroke" '
        'stroke-dasharray="4 3"/>'
    )
    return {
        "defs": "".join(defs),
        "refs": refs,
        "boxes": boxes,
        "edge": (x0, y0, x1 - x0, y1 - y0),
    }


MAX_W, MAX_H, MAX_ZOOM = 118.0, 92.0, 4.0  # mm on the page, and page mm per board mm
FULL_H = 76.0  # full-board figures (sections 0 and the last)


def figure(n, last, owner, drawing):
    """Section n's parts only: black outlines and pads on white, cropped and zoomed to them."""
    mine = [
        r for r in drawing["refs"] if (r in owner if n == last else owner.get(r) == n)
    ]
    if not mine:
        return "", ""
    ex, ey, ew, eh = drawing["edge"]
    if n == last or n == 0:
        crop = (ex - 3, ey - 3, ew + 6, eh + 6)
    else:
        x0 = min(drawing["boxes"][r][0] for r in mine) - 5
        y0 = min(drawing["boxes"][r][1] for r in mine) - 6
        x1 = max(drawing["boxes"][r][2] for r in mine) + 5
        y1 = max(drawing["boxes"][r][3] for r in mine) + 5
        w, h = max(x1 - x0, 40.0), max(y1 - y0, 28.0)
        crop = (x0 - (w - (x1 - x0)) / 2, y0 - (h - (y1 - y0)) / 2, w, h)
    cx, cy, cw, ch = crop
    zoom = min(MAX_W / cw, (FULL_H if n in (0, last) else MAX_H) / ch, MAX_ZOOM)
    fs = 2.3 / zoom  # label height of 2.3 mm on the page
    uses, labels = [], []
    for ref in mine:
        x0_, y0_, x1_, y1_ = drawing["boxes"][ref]
        uses.append(f'<use href="#fp-{ref}" class="cur"/>')
        if y1_ - y0_ < 7.0 and x1_ - x0_ < 12.0:  # small part: label above it
            lx, ly = (x0_ + x1_) / 2, y0_ - fs * 0.75
        else:
            lx, ly = (x0_ + x1_) / 2, (y0_ + y1_) / 2
        labels.append(
            f'<text class="lbl" style="font-size:{fmt(fs)}px;stroke-width:{fmt(fs * 0.28)}px" x="{fmt(lx)}" y="{fmt(ly)}">{ref}</text>'
        )
    main = (
        f'<svg class="pcb" viewBox="{fmt(cx)} {fmt(cy)} {fmt(cw)} {fmt(ch)}" '
        f'width="{fmt(cw * zoom)}mm" height="{fmt(ch * zoom)}mm" role="img" '
        f'aria-label="Board for section {n}"><use href="#board"/>'
        f"{''.join(uses)}{''.join(labels)}</svg>"
    )
    count = sum(1 for r in mine if b.split(r)[0] != "TP")
    if n == last:
        text = f"Every part on the board ({count}). Dashed line: board edge."
    else:
        text = (
            f"The {count} part{'' if count == 1 else 's'} to solder in this section. "
            "Dashed line: board edge."
        )
        if any(b.split(r)[0] == "TP" for r in mine):
            text += " Open rings: bare test pads, nothing to solder."
    inset = ""
    if cw * ch < 0.6 * (ew + 6) * (eh + 6):
        inset = (
            f'<svg class="inset" viewBox="{fmt(ex - 2)} {fmt(ey - 2)} {fmt(ew + 4)} {fmt(eh + 4)}" width="22mm" height="22mm" '
            'role="img" aria-label="Where on the board"><use href="#board"/>'
            f'<rect x="{fmt(cx)}" y="{fmt(cy)}" width="{fmt(cw)}" height="{fmt(ch)}" fill="none" stroke="#000" '
            'stroke-width="2" vector-effect="non-scaling-stroke"/></svg>'
        )
        text += " Box in the small board: the area shown."
    return main, f'<div class="cap">{inset}<span>{text}</span></div>'


def render_steps(board, sec, parts):
    """The solder table, one numbered step per row group, in solder order."""
    out = [
        (
            '<table class="parts"><tr><th>Step</th><th>Reference</th><th>Part</th>'
            "<th>Manufacturer P/N</th><th>How</th></tr>"
        )
    ]
    for number, (spec, how) in enumerate(sec["steps"], 1):
        rows = part_rows(board, E(spec), parts)
        for n, (qty, refs, value, pkg, mpn) in enumerate(rows):
            span = f' rowspan="{len(rows)}"'
            out.append(
                '<tr>{}<td>{}{}</td><td>{}, {}</td><td class="mpn">{}</td>{}</tr>'.format(
                    f'<td class="step"{span}>{number}</td>' if n == 0 else "",
                    f"<b>{qty}&times;</b> " if qty > 1 else "",
                    refs,
                    html.escape(value),
                    html.escape(pkg),
                    html.escape(mpn),
                    f'<td class="how"{span}>{how}</td>' if n == 0 else "",
                )
            )
    out.append("</table>")
    return out


def render_section(board, n, sec, parts, fig):
    svg, side = fig
    stop = ""
    if sec["stop"]:
        stop = '<h3>Stop if</h3><ul class="stop">{}</ul>'.format(
            "".join(f"<li>{t}</li>" for t in sec["stop"])
        )
    needs = '<p class="needs"><b>Needs:</b> {}</p>'.format(sec["needs"])
    out = [
        '<article class="sec">',
        f'<h2><span class="num">{n}</span> {sec["title"]}</h2>',
    ]
    if svg:
        out.append(
            '<div class="top"><div class="figcol">{}</div>'
            '<div class="side">{}{}{}{}</div></div>'.format(
                svg,
                side,
                "".join(f'<div class="box">{t}</div>' for t in sec.get("side", [])),
                needs,
                stop,
            )
        )
    else:
        out.append(needs + stop)
    for text in sec.get("intro", []):
        out.append(f'<div class="box">{text}</div>')
    if sec["steps"]:
        out += render_steps(board, sec, parts)
    for text in sec.get("note", []):
        out.append(f'<div class="box">{text}</div>')
    if sec["test"]:
        out.append('<h3>Test</h3><ol class="tests">')
        out += [
            f'<li><span class="tick">&#9744;</span><span>{t}</span></li>'
            for t in sec["test"]
        ]
        out.append("</ol>")
    if sec.get("commands"):
        out.append("<pre>{}</pre>".format(html.escape("\n".join(sec["commands"]))))
    out.append("</article>")
    return "\n".join(out)


CSS = """
@page { size: A4; margin: 11mm 12mm 11mm; }
* { box-sizing: border-box; }
body { font: 8.8pt/1.3 -apple-system, "Helvetica Neue", Arial, sans-serif;
       color: #111; margin: 0; }
h1 { font-size: 19pt; margin: 0 0 1mm; }
.subtitle { color: #444; margin: 0 0 4mm; }
h2 { font-size: 13pt; margin: 0 0 1.5mm; padding-bottom: 1mm;
     border-bottom: 2px solid #111; }
h2 .num { display: inline-block; min-width: 8mm; color: #fff; background: #111;
          text-align: center; border-radius: 1mm; margin-right: 2mm;
          font-size: 12pt; padding: 0.4mm 1mm; }
h3 { font-size: 8pt; margin: 2mm 0 0.7mm; text-transform: uppercase;
     letter-spacing: .05em; color: #333; }
article.sec { break-before: page; }
.needs { margin: 0 0 1.5mm; color: #222; }
table { border-collapse: collapse; width: 100%; }
th, td { border: 1px solid #999; padding: 0.6mm 1.3mm; text-align: left;
         vertical-align: top; font-size: 8pt; }
th { background: #e9e9e9; font-weight: 600; }
tr { break-inside: avoid; }
ul, ol { margin: 0; padding-left: 5mm; }
ul.plain li, ol.plain li { margin: 0.6mm 0; }
ol.tests { list-style: none; padding-left: 0; }
ol.tests li { display: flex; gap: 1.5mm; margin: 0.7mm 0; break-inside: avoid; }
.box { border: 1.2px solid #111; padding: 1mm 2mm; margin: 1.3mm 0; font-size: 8.4pt;
       break-inside: avoid; }
.tick { font-size: 10pt; line-height: 1.2; min-width: 4mm; }
ol.tests li > span:last-child { flex: 1; }
ul.stop { list-style: none; padding-left: 0; }
ul.stop li::before { content: "\\2715\\00a0\\00a0"; font-weight: 700; }
ul.stop li { margin: 0.6mm 0; }
pre { background: #f3f3f3; border: 1px solid #bbb; padding: 1.5mm 2.5mm;
      font: 7.6pt/1.25 Menlo, Consolas, monospace; white-space: pre-wrap;
      margin: 1mm 0; break-inside: avoid; padding: 1mm 2mm; }
code { font: 8.6pt Menlo, Consolas, monospace; }
table.overview td:first-child { width: 10mm; text-align: center; }
.cover-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 4mm; }
.top { display: grid; grid-template-columns: 118mm 1fr; gap: 3mm; margin-bottom: 1mm; }
.figcol svg.pcb { display: block; }
.cap svg.inset { flex: none; border: 0.6px solid #999; }
.side { font-size: 8.2pt; }
.cap { display: flex; gap: 2mm; align-items: flex-start; color: #333; font-size: 7.6pt;
       margin-bottom: 1.2mm; }
.side .needs { margin: 0 0 1mm; }
.side ul.stop li { margin: 0.3mm 0; }
td.mpn { font-size: 7.2pt; }
.cur { fill: #000; stroke: none; }
.lbl { font-family: Helvetica, Arial, sans-serif; font-weight: 700; fill: #000;
       stroke: #fff; paint-order: stroke; text-anchor: middle;
       dominant-baseline: central; }
td.step { width: 7mm; text-align: center; font-weight: 700; }
td.how { width: 62mm; }
"""


def build(board):
    guide = board.assembly
    sections = guide.SECTIONS
    if sorted(section_refs(sections[0])) != sorted(guide.HOT_PLATE.split()):
        raise SystemExit(
            "section 0 must hold exactly the hot plate parts: " + guide.HOT_PLATE
        )
    parts = {ref: value for ref, (value, _, _) in b.placed(board).items()}
    _, nets, _ = k.schematic(board.sch)
    owner = check_assignment(sections, parts)

    cover = [
        f"<h1>{board.bom.TITLE}: assembly and bring-up guide</h1>",
        (
            '<p class="subtitle">Solder one section, test it, sign it off, then '
            f"go on. Generated {date.today().isoformat()} from the schematic.</p>"
        ),
        '<div class="cover-grid"><div>',
        '<h3>Rules</h3><ul class="plain">',
    ]
    cover += [f"<li>{r}</li>" for r in guide.POWER_RULES]
    cover += ["</ul></div><div>", '<h3>Tools</h3><ul class="plain">']
    cover += [f"<li>{t}</li>" for t in guide.TOOLS]
    cover += ["</ul></div></div>"]

    cover.append("<h3>Sections, in order</h3>")
    cover.append(
        '<table class="overview"><tr><th>No.</th><th>Section</th>'
        "<th>Parts</th><th>Needs</th></tr>"
    )
    for n, sec in enumerate(sections):
        count = len(section_refs(sec))
        cover.append(
            f"<tr><td>{n}</td><td>{sec['title']}</td>"
            f"<td>{f'{count} placed' if count else 'none'}</td><td>{sec['needs']}</td></tr>"
        )
    cover.append("</table>")

    drawing = pcb_board(board.pcb)
    unplaced = [r for r in owner if r not in drawing["refs"]]
    stray = [r for r in drawing["refs"] if r not in owner]
    if unplaced or stray:
        raise SystemExit(
            f"PCB disagrees with the sections: not on the PCB {unplaced}, not in a "
            f"section {stray}"
        )
    defs = (
        '<svg width="0" height="0" style="position:absolute" aria-hidden="true">'
        "<defs>{}</defs></svg>".format(drawing["defs"])
    )

    body = [
        render_section(
            board, n, sec, parts, figure(n, len(sections) - 1, owner, drawing)
        )
        for n, sec in enumerate(sections)
    ]

    probes = probe_rows(parts, nets, owner)
    tail = [
        '<article class="sec">',
        '<h2><span class="num">P</span> Probe points</h2>',
        ('<table class="parts"><tr><th>Point</th><th>Net</th><th>Section</th></tr>'),
    ]
    tail += [
        f"<tr><td>{ref}</td><td>{html.escape(net)}</td><td>{sec}</td></tr>"
        for ref, net, sec in probes
    ]
    tail += [
        "</table>",
        f'<p class="needs">{guide.PROBE_NOTE}</p>',
        "</article>",
    ]

    return (
        '<!doctype html><html lang="en"><head><meta charset="utf-8">'
        f"<title>{board.bom.TITLE} assembly guide</title>"
        "<style>{}</style></head><body>\n{}\n{}\n{}\n{}\n</body></html>\n".format(
            CSS, defs, "\n".join(cover), "\n".join(body), "\n".join(tail)
        )
    )


def main():
    parser = argparse.ArgumentParser(description="Build a board's assembly guide.")
    k.add_board(parser)
    board = parser.parse_args().board
    if not board.assembly:
        print(f"{board.name} has no assembly.py, so no assembly guide")
        return
    k.write_html(board.output("assembly_guide.html"), build(board))


if __name__ == "__main__":
    main()
