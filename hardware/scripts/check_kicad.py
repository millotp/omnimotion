#!/usr/bin/env python3
"""Check each board's schematic against its BOM and its PCB against the schematic.

This reads the KiCad projects read-only. Every schematic value must map to a
BOM line and carry one of that line's footprints, and the PCB next to the
schematic must carry the same parts, footprints and pad nets.

Run:  python3 scripts/check_kicad.py [BOARD...]    (every board by default)
Exits non-zero when anything differs.
"""

import argparse
import collections
import os
import sys

import gen_bom
import kicadlib


def compare(board):
    parts, kc_nets, notes = kicadlib.schematic(board.sch)
    kc_of = {pin: n for n, pins in kc_nets.items() for pin in pins}
    out = collections.defaultdict(list)

    # ------------------------------------------------- schematic vs BOM
    wrong_fp = collections.defaultdict(list)
    for ref in sorted(parts, key=gen_bom.split):
        value = parts[ref]["value"]
        key = board.bom.VALUES.get(gen_bom.split(ref)[0], {}).get(value)
        if not key:
            out["values with no BOM line"].append(f"{ref}: {value!r}")
            continue
        have = parts[ref]["footprint"]
        if have not in gen_bom.footprints(board, key):
            wrong_fp[have, " / ".join(gen_bom.footprints(board, key))].append(ref)
    for (have, want), refs in wrong_fp.items():
        out["footprint differs from the BOM (KiCad / BOM)"].append(
            f"{' '.join(refs)}: {have} / {want}"
        )
    out["KiCad connectivity notes"] = notes

    # ------------------------------------------------- PCB vs schematic
    if os.path.exists(board.pcb):
        placed = kicadlib.pcb(board.pcb)
        for ref in sorted(set(parts) - set(placed)):
            out["on the schematic but not the PCB"].append(ref)
        for ref in sorted(set(placed) - set(parts)):
            out["on the PCB but not the schematic"].append(ref)
        for ref in sorted(set(parts) & set(placed)):
            if parts[ref]["footprint"] != placed[ref][0]:
                out["PCB footprint differs from the schematic"].append(
                    f"{ref}: schematic {parts[ref]['footprint']}, PCB {placed[ref][0]}"
                )
        pcb_nets = collections.defaultdict(set)
        for ref, (_, pads) in placed.items():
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
    parser = argparse.ArgumentParser(description="Check boards against their BOM.")
    parser.add_argument("boards", nargs="*", type=kicadlib.Board, metavar="board")
    boards = parser.parse_args().boards or map(kicadlib.Board, kicadlib.board_names())
    failed = False
    for board in boards:
        problems, n_parts, n_nets = compare(board)
        print(f"{board.name}: {n_parts} parts, {n_nets} nets")
        for title, items in problems.items():
            print(f"\n{title} ({len(items)}):")
            for it in items:
                print("  " + it)
        if set(problems) - {"KiCad connectivity notes"}:
            failed = True
        else:
            print("schematic, BOM and PCB agree")
    sys.exit(failed)


if __name__ == "__main__":
    main()
