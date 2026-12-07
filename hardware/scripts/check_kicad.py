#!/usr/bin/env python3
"""Check the KiCad project against the BOM and the PCB against the schematic.

This reads the KiCad project read-only. Every schematic value must map to a
BOM line and carry one of that line's footprints, and the PCB next to the
schematic must carry the same parts, footprints and pad nets.

Run:  python3 scripts/check_kicad.py [path/to/root.kicad_sch]
Exits non-zero when anything differs.
"""

import collections
import os
import sys

import gen_bom
import kicadlib


def compare(root):
    parts, kc_nets, notes = kicadlib.schematic(root)
    kc_of = {pin: n for n, pins in kc_nets.items() for pin in pins}
    out = collections.defaultdict(list)

    # ------------------------------------------------- schematic vs BOM
    wrong_fp = collections.defaultdict(list)
    for ref in sorted(parts, key=gen_bom.split):
        if ref.startswith("MH"):
            continue
        value = parts[ref]["value"]
        key = gen_bom.VALUE_MAP.get(gen_bom.split(ref)[0], {}).get(value)
        if not key:
            out["values with no BOM line"].append(f"{ref}: {value!r}")
            continue
        have = parts[ref]["footprint"]
        if have not in gen_bom.footprints(key):
            wrong_fp[have, " / ".join(gen_bom.footprints(key))].append(ref)
    for (have, want), refs in wrong_fp.items():
        out["footprint differs from the BOM (KiCad / BOM)"].append(
            f"{' '.join(refs)}: {have} / {want}"
        )
    out["KiCad connectivity notes"] = notes

    # ------------------------------------------------- PCB vs schematic
    board_path = os.path.splitext(root)[0] + ".kicad_pcb"
    if os.path.exists(board_path):
        board = kicadlib.pcb(board_path)
        for ref in sorted(set(parts) - set(board)):
            out["on the schematic but not the PCB"].append(ref)
        for ref in sorted(set(board) - set(parts)):
            out["on the PCB but not the schematic"].append(ref)
        for ref in sorted(set(parts) & set(board)):
            if parts[ref]["footprint"] != board[ref][0]:
                out["PCB footprint differs from the schematic"].append(
                    f"{ref}: schematic {parts[ref]['footprint']}, PCB {board[ref][0]}"
                )
        pcb_nets = collections.defaultdict(set)
        for ref, (_, pads) in board.items():
            for pad, net in pads.items():
                if net:
                    pcb_nets[net].add((ref, pad))
        pcb_of = {p: n for n, ps in pcb_nets.items() for p in ps}
        for kn, pins in sorted(kc_nets.items()):
            split = {pcb_of.get(p) for p in pins}
            if len(split) > 1:
                out["PCB pad nets out of sync with the schematic"].append(
                    f"{kn} is split on the PCB into {sorted(map(str, split))}"
                )
        for pn, pins in sorted(pcb_nets.items()):
            merged = {kc_of.get(p) for p in pins} - {None}
            if len(merged) > 1:
                out["PCB pad nets out of sync with the schematic"].append(
                    f"PCB net {pn} joins {sorted(merged)}"
                )
    return {k: v for k, v in out.items() if v}, len(parts), len(kc_nets)


def main():
    root = sys.argv[1] if len(sys.argv) > 1 else kicadlib.SCH
    problems, n_parts, n_nets = compare(root)
    print(f"{os.path.relpath(root, kicadlib.HW)}: {n_parts} parts, {n_nets} nets")
    for title, items in problems.items():
        print(f"\n{title} ({len(items)}):")
        for it in items:
            print("  " + it)
    errors = set(problems) - {"KiCad connectivity notes"}
    if not errors:
        print("schematic, BOM and PCB agree")
    sys.exit(1 if errors else 0)


if __name__ == "__main__":
    main()
