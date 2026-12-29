#!/usr/bin/env python3
"""Build a board's BOM straight out of its KiCad schematic.

Every placed symbol becomes part of a BOM line, so the BOM cannot drift away
from the schematic: the board's bom.py maps each value to exactly one part of
parts.py, and any value it does not name is reported as an error instead of being
silently dropped.

Run:  python3 scripts/gen_bom.py BOARD [--check]
"""

import argparse
import csv
import io
import re

import kicadlib
from parts import FOOTPRINT, LIB

HEADER = [
    "Item",
    "Qty",
    "References",
    "Value",
    "Description",
    "Manufacturer",
    "Manufacturer P/N",
    "Package",
    "Footprint",
    "Rating verified against datasheet",
    "Sheet",
    "LCSC",
    "JLCPCB",
    "Notes / why this part",
]


def split(ref):
    m = re.fullmatch(r"([A-Z]+)(\d+)", ref)
    if not m:
        raise SystemExit(f"malformed reference designator {ref!r}")
    return m.group(1), int(m.group(2))


def footprints(board, key):
    fp = board.bom.FOOTPRINTS.get(key, FOOTPRINT[key])
    return (fp,) if isinstance(fp, str) else fp


def placed(board):
    """{ref: (value, sheet number, LCSC field)} of every part on the
    schematic. The root sheet is sheet 1."""
    parts, _, _ = kicadlib.schematic(board.sch)
    return {
        ref: (
            p["value"],
            int(p["sheet"][:2]) if p["sheet"][:2].isdigit() else 1,
            p["props"].get("LCSC", ""),
        )
        for ref, p in parts.items()
    }


def lines(board):
    """The BOM rows, in HEADER order, and the placed references.

    The LCSC code comes from each symbol's LCSC field: every orderable part
    must carry one, and all parts on one BOM line must carry the same one.
    """
    parts = [
        (ref, val, sheet, lcsc) for ref, (val, sheet, lcsc) in placed(board).items()
    ]

    groups = {}
    unknown = []
    unrated = []
    for ref, val, sheet, lcsc in parts:
        pre = split(ref)[0]
        key = board.bom.VALUES.get(pre, {}).get(val)
        if key is None:
            unknown.append((ref, val))
            continue
        if pre == "C" and LIB[key]["rating"] not in val:
            unrated.append((ref, val))
        e = groups.setdefault((pre, key), {"refs": [], "sheets": set(), "lcsc": {}})
        e["refs"].append(ref)
        e["sheets"].add(sheet)
        e["lcsc"].setdefault(lcsc, []).append(ref)
    if unknown:
        raise SystemExit(f"unmapped values: {sorted(unknown)!r}")
    if unrated:
        raise SystemExit(
            f"capacitor values without their voltage rating: {sorted(unrated)!r}"
        )
    for (pre, key), e in groups.items():
        if len(e["lcsc"]) > 1:
            raise SystemExit(f"{key}: parts disagree on the LCSC field: {e['lcsc']!r}")
        if key != "TP_PAD" and "" in e["lcsc"]:
            raise SystemExit(f"{key}: parts with no LCSC field: {e['lcsc']['']!r}")

    rows = []
    for pre in board.bom.VALUES:
        keys = sorted(
            (k for p, k in groups if p == pre),
            key=lambda k: min(split(r)[1] for r in groups[pre, k]["refs"]),
        )
        for k in keys:
            p, e = LIB[k], groups[pre, k]
            refs = sorted(e["refs"], key=split)
            lcsc = next(iter(e["lcsc"]))
            url = (
                "https://jlcpcb.com/parts/componentSearch?searchTxt=" + lcsc
                if lcsc
                else ""
            )
            rows.append(
                [
                    len(rows) + 1,
                    len(refs),
                    " ".join(refs),
                    p["value"],
                    p["desc"],
                    p["mfr"],
                    p["mpn"],
                    p["pkg"],
                    " / ".join(footprints(board, k)),
                    p["rating"],
                    ",".join(str(s) for s in sorted(e["sheets"])),
                    lcsc,
                    url,
                    board.bom.NOTES.get(k, ""),
                ]
            )
    for refs, qty, value, desc, note in board.bom.EXTRA:
        rows.append(
            [
                len(rows) + 1,
                qty,
                refs,
                value,
                desc,
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                "",
                note,
            ]
        )
    return rows, [ref for ref, _, _, _ in parts]


def main():
    parser = argparse.ArgumentParser(description="Build a board's bill of materials.")
    kicadlib.add_board(parser)
    parser.add_argument(
        "--check", action="store_true", help="fail if the committed CSV is stale"
    )
    args = parser.parse_args()
    board = args.board
    rows, refs = lines(board)
    buf = io.StringIO()
    w = csv.writer(buf, lineterminator="\n")
    w.writerow(HEADER)
    w.writerows(rows)
    kicadlib.emit(board.output("BOM.csv"), buf.getvalue(), args.check)

    pads = sum(1 for ref in refs if split(ref)[0] == "TP")
    print(f"{len(rows)} BOM lines, {len(refs) - pads} placed parts, {pads} test pads")


if __name__ == "__main__":
    main()
