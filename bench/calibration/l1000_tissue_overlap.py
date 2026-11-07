"""Throwaway probe for `OQ-26` / `D-059`. Never writes to `.dr-cache` or to any report.

Asks L1000's public GEO metadata two questions:
  1. Which non-cancer neural and skeletal-muscle cell types were profiled with
     compounds, and how many compounds each?
  2. How many of those compounds were also profiled in a tumour line at the same
     dose and time? That overlap is what a cross-tissue transfer weight would be
     measured on.
It reads no expression values: it says whether a calibration is possible, not
what the weight is.

Cell groups are explicit cell_id lists rather than a match on tissue strings,
because L1000's own metadata gives the neuron lines no primary_site at all.

With --drug-list (Every Cure's drug-list.parquet, see bench/README.md) it also
counts compounds whose L1000 name exactly matches, case-folded, a US-approved
name or synonym on that list. That is a counting approximation and a lower
bound -- salts and spelling variants miss -- and never a compound identity
(invariant 7). It needs the `duckdb` package, as bench/extract/matrix_extract.py
does.

Usage:
  python3 -I bench/calibration/l1000_tissue_overlap.py \
      --cell-info data/benchmark/l1000_meta/GSE92742_Broad_LINCS_cell_info.txt.gz \
      --sig-info  data/benchmark/l1000_meta/GSE92742_Broad_LINCS_sig_info.txt.gz \
                  data/benchmark/l1000_meta/GSE70138_Broad_LINCS_sig_info_2017-03-06.txt.gz \
      [--drug-list data/benchmark/matrix/drug-list.parquet]
"""
import argparse
import csv
import gzip
from collections import defaultdict

GROUPS = {
    "iPSC neurons": ["NEU", "NEU.KCL", "MNEU.E"],
    "iPSC neural progenitors": ["NPC", "NPC.CAS9", "NPC.TAK"],
    "primary skeletal muscle": ["SKB", "SKL", "SKL.C"],
}


def rows(path):
    with gzip.open(path, "rt", newline="") as fh:
        yield from csv.DictReader(fh, delimiter="\t")


def approved_names(path):
    import duckdb  # only needed with --drug-list

    names = set()
    q = f"SELECT name, synonyms FROM read_parquet('{path}') WHERE approved_usa = 'APPROVED' AND NOT deleted"
    for name, syns in duckdb.sql(q).fetchall():
        for n in [name, *(syns or [])]:
            if n:
                names.add(n.strip().lower())
    return names


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--cell-info", required=True)
    ap.add_argument("--sig-info", required=True, nargs="+")
    ap.add_argument("--drug-list")
    a = ap.parse_args()

    cells = {r["cell_id"]: r for r in rows(a.cell_info)}
    tumour = {c for c, r in cells.items() if r["sample_type"] == "tumor"}

    seen = defaultdict(lambda: defaultdict(set))  # pert_id -> cell_id -> {(dose, time)}
    name = {}
    n_sig = 0
    for p in a.sig_info:
        for r in rows(p):
            if r["pert_type"] != "trt_cp":
                continue
            n_sig += 1
            seen[r["pert_id"]][r["cell_id"]].add((r["pert_idose"], r["pert_itime"]))
            name[r["pert_id"]] = r["pert_iname"].strip().lower()
    approved = approved_names(a.drug_list) if a.drug_list else None

    print(f"compound signatures: {n_sig:,} over {len(seen):,} compounds; tumour lines: {len(tumour)}")
    neural_tumour = sorted(c for c in tumour if cells[c]["primary_site"] in ("central nervous system", "autonomic ganglia"))
    for c in neural_tumour:
        n = sum(1 for by in seen.values() if c in by)
        print(f"neural-origin tumour line {c} ({cells[c]['subtype']}): {n} compounds")

    print("\nPER CELL LINE")
    for group, ids in GROUPS.items():
        for c in ids:
            r = cells.get(c, {})
            n = sum(1 for by in seen.values() if c in by)
            print(f"  {group:24s} {c:9s} {n:6,d} compounds   sample_type={r.get('sample_type')} site={r.get('primary_site')}")

    hdr = f"\n{'group':24s} {'compounds':>9s} {'+tumour, same dose+time':>24s}"
    if approved is not None:
        hdr += f" {'approved (lower bound)':>23s} {'approved, calibratable':>23s}"
    print(hdr)
    for group, ids in GROUPS.items():
        ids = set(ids)
        prof = [p for p, by in seen.items() if ids & by.keys()]
        matched = []
        for p in prof:
            by = seen[p]
            t = tumour & by.keys()
            if t and set().union(*(by[c] for c in ids & by.keys())) & set().union(*(by[c] for c in t)):
                matched.append(p)
        line = f"{group:24s} {len(prof):9,d} {len(matched):24,d}"
        if approved is not None:
            ap_all = sum(1 for p in prof if name[p] in approved)
            ap_cal = sum(1 for p in matched if name[p] in approved)
            line += f" {ap_all:23,d} {ap_cal:23,d}"
        print(line)


if __name__ == "__main__":
    main()
