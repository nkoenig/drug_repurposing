#!/usr/bin/env python3
"""Measure what tissue-matched signature evidence actually exists (`OQ-14`).

Throwaway diagnostic probe, per `CLAUDE.md`'s third Python exemption. Nothing
imports it and it produces no score the pipeline consumes.

`OQ-14` asks for "a tissue-matched signature source for brain and skeletal
muscle", and `D-037` measured Slot 3 as unfilled on **449 of 449** eligible
candidates. Before buying a data project, this answers how far the data we
already hold can get, and the answer on 2026-10-30 is: not at all, and for two
different reasons.

    skeletal muscle : 0 signature records. Not scarce -- absent.
    brain / CNS     : 19 records, 4 distinct perturbations, of which exactly
                      1 is a named compound rather than a screening-library
                      identifier (`dehydrocholate`, which is not a plausible
                      candidate for either anchor phenotype).

The cached LINCS panel is a cancer-cell-line panel, and the two tissues this
project is built around are the two it has least of. That is not a gap a parser
or a gate change can close -- it is the absence of an experiment, which is why
`D-040` records `OQ-14` as a data-acquisition project and `OQ-9`'s proposed
screen as the thing that would settle it.

Read next to `CLAUDE.md`'s standing rule: **do not relax Slot 3 to make the
benchmark emit.** The point of this probe is to show the gate is right and the
evidence is missing, not to argue the gate is too strict.

Run:
    python3 -I bench/extract/tissue_signature_ceiling.py [--cache .dr-cache]
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import re
import sys
from collections import Counter

# A perturbation named like a screening-library or clone identifier is not a
# drug. This is a *reporting* heuristic for this probe only -- the pipeline
# itself must never recognise a compound by the shape of its name (invariant 7,
# `D-036`); it resolves an accession or it does not resolve.
LIBRARY_ID = re.compile(r"^(BRD-|CMAP-|TRCN|DMSO$|[A-Z]{2,4}-?\d{3,}$)", re.I)

BRAIN_CELLS = {"NEU", "NPC", "SHSY5Y", "NEU.KCL", "MNEU", "NEU.KCL.1"}
MUSCLE_CELLS = {"SKL", "HSKM", "SKMC"}


def walk(node):
    stack = [node]
    while stack:
        cur = stack.pop()
        if isinstance(cur, dict):
            yield cur
            stack.extend(cur.values())
        elif isinstance(cur, list):
            stack.extend(cur)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--cache", default=".dr-cache")
    args = ap.parse_args()

    root = os.path.join(args.cache, "sigcomlincs")
    if not os.path.isdir(root):
        print(f"no sigcomlincs cache under {args.cache!r}", file=sys.stderr)
        return 2

    files = sorted(glob.glob(os.path.join(root, "*", "*.json")))
    rows = []
    for path in files:
        try:
            with open(path, encoding="utf-8") as fh:
                blob = json.load(fh)
        except (OSError, ValueError):
            continue
        for node in walk(blob):
            tissue = node.get("tissue") or node.get("primary_site")
            cell = node.get("cell_line") or node.get("cell_id")
            pert = node.get("pert_name") or node.get("pert_iname") or node.get("perturbation")
            if (tissue or cell) and pert:
                rows.append((str(tissue or ""), str(cell or ""), str(pert)))

    tissues = Counter(t for t, _, _ in rows if t)
    brain, muscle = Counter(), Counter()
    for tissue, cell, pert in rows:
        hay = f"{tissue} {cell}".lower()
        if "central nervous" in hay or "brain" in hay or cell.upper() in BRAIN_CELLS:
            brain[pert] += 1
        if "muscle" in hay or "skeletal" in hay or cell.upper() in MUSCLE_CELLS:
            muscle[pert] += 1

    named_brain = sorted(p for p in brain if not LIBRARY_ID.match(p))
    named_muscle = sorted(p for p in muscle if not LIBRARY_ID.match(p))

    print(f"cached sigcomlincs files                       : {len(files)}")
    print(f"co-located (tissue, cell, perturbation) records : {len(rows)}")
    print()
    print("tissue distribution of what we hold:")
    for tissue, n in tissues.most_common():
        flag = "   <-- a tissue this project needs" if (
            "central nervous" in tissue.lower() or "muscle" in tissue.lower()
        ) else ""
        print(f"  {tissue[:40]:42s} {n:5d}{flag}")
    print()
    for label, counter, named in (
        ("BRAIN / CNS", brain, named_brain),
        ("SKELETAL MUSCLE", muscle, named_muscle),
    ):
        print(f"{label}")
        print(f"  signature records        : {sum(counter.values())}")
        print(f"  distinct perturbations   : {len(counter)}")
        print(f"  ... named, not library ID: {len(named)}  {named}")
        if not counter:
            print("  NONE. Not scarce -- absent.")
        print()

    print("Slot 3 cannot be filled from this cache for either anchor tissue.")
    print("That is the absence of an experiment, not a gate that is too strict:")
    print("CLAUDE.md -- do not relax Slot 3 to make the benchmark emit.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
