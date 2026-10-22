#!/usr/bin/env python3
"""Extract the AbbVie 36K paralog enCas12a screen into the TSV Layer 1 reads.

Source
------
Flister MJ, Verduzco D, Petiwala S, Ghekas C, Shi X, Lu C, Dezso Z.
"Mapping Genetic Interactions of All Paralogs in the Human Genome."
bioRxiv 2024.07.16.603642 (posted 2024-07-19).
doi:10.1101/2024.07.16.603642

Supplemental Tables zip ->
  https://www.biorxiv.org/content/biorxiv/early/2024/07/19/
  2024.07.16.603642/DC1/embed/media-1.zip?download=true

This is the screen `ARCHITECTURE.md` §3.1b names. Table S1 is the
`36K_paralog_enCas12_library`, 113,502 constructs. **Both anchor pairs are in
it** -- `CDKL2_CDKL5` and `ADSS1_ADSS2` -- which is why this is worth the
download where Dede 2020's 403 pairs were not (`D-022`, `D-023`).

Why Table S2 and not Table S5
-----------------------------
S5 carries genetic-interaction scores across ~20 cell lines but **no expression
columns**. S2 carries one cell line (NCI-H1299) *with* the expression of both
genes in that line. Expression is not optional context here, it is what decides
whether a null result means anything at all:

    CDKL5 = 0.33, CDKL2 = 0.68   -- neither gene is on in H1299
    ADSS1 = 4.25, ADSS2 = 5.13   -- both well expressed

A double knockout of two genes that are not expressed cannot show buffering,
so a near-zero score for CDKL5/CDKL2 is an **uninformative assay**, not a
negative finding. Reading it as negative would retire this project's central
hypothesis on the strength of an experiment that could not have detected it.
The TSV therefore carries expression alongside every score and Layer 1 gates on
it. Breadth across S5's other lines is worth adding once per-line expression is
sourced; until then one interpretable context beats twenty ambiguous ones.

Output
------
TSV, one row per pair, with a `#` attribution header:

    pair  gene_a  gene_b  context  diff_z  expr_a  expr_b

Usage
-----
    python3 bench/extract/paralog_redundancy_flister2024.py \
        --table-s2 data/benchmark/flister2024/extracted/'Table S2.xlsx' \
        --out data/benchmark/flister2024/h1299_paralog_gi.tsv

Needs `openpyxl`. One-off data prep under the same boundary as the other
scripts in this directory (`D-019`): it writes a plain table that Rust then
owns. No Python enters the pipeline.
"""

import argparse
import sys

try:
    import openpyxl
except ImportError:  # pragma: no cover - environment guidance only
    sys.exit("needs openpyxl: python3 -m venv .venv && .venv/bin/pip install openpyxl")

CONTEXT = "NCI-H1299"
PMID = None  # preprint: no PMID assigned at time of extract. Cite the DOI.
DOI = "10.1101/2024.07.16.603642"

# Column layout of Table S2, verified against the file on 2026-10-22.
COL_LABEL = 0
COL_DIFF_Z = 4
COL_GENE_A = 6
COL_EXPR_A = 7
COL_GENE_B = 8
COL_EXPR_B = 9


def parse_number(value):
    """S2 uses the literal '#N/A' for a missing expression value."""
    if value is None:
        return None
    text = str(value).strip()
    if text in ("", "#N/A", "NA", "nan"):
        return None
    try:
        return float(text)
    except ValueError:
        return None


def extract(path):
    wb = openpyxl.load_workbook(path, read_only=True, data_only=True)
    ws = wb.worksheets[0]
    rows = {}
    header_seen = False
    for row in ws.iter_rows(values_only=True):
        if not header_seen:
            header_seen = True
            continue
        label = row[COL_LABEL]
        if label is None:
            continue
        label = str(label).strip()
        gene_a = str(row[COL_GENE_A]).strip() if row[COL_GENE_A] else ""
        gene_b = str(row[COL_GENE_B]).strip() if row[COL_GENE_B] else ""
        # Every pair appears once per construct, including non-targeting
        # controls (`NTC`). Those rows carry the pair's score but only one real
        # gene, so they are skipped for gene identity and expression.
        if not gene_a or not gene_b or "NTC" in (gene_a, gene_b):
            continue
        diff_z = parse_number(row[COL_DIFF_Z])
        if diff_z is None:
            continue
        expr_a = parse_number(row[COL_EXPR_A])
        expr_b = parse_number(row[COL_EXPR_B])
        # Pair-level values repeat across that pair's constructs; first wins,
        # and a later row disagreeing would mean the layout assumption is wrong.
        prev = rows.get(label)
        if prev is not None:
            if abs(prev["diff_z"] - diff_z) > 1e-9:
                sys.exit(
                    f"{label}: two different diff_z values ({prev['diff_z']}, {diff_z}); "
                    "the column layout assumption is wrong -- re-check Table S2"
                )
            continue
        rows[label] = {
            "gene_a": gene_a,
            "gene_b": gene_b,
            "diff_z": diff_z,
            "expr_a": expr_a,
            "expr_b": expr_b,
        }
    wb.close()
    return rows


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--table-s2", required=True)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()

    rows = extract(args.table_s2)
    if not rows:
        sys.exit("no usable rows -- is this Table S2?")

    with_expr = sum(1 for r in rows.values() if r["expr_a"] is not None and r["expr_b"] is not None)
    with open(args.out, "w") as fh:
        fh.write(
            "# AbbVie 36K paralog enCas12a screen, genetic interaction scores.\n"
            "# Flister MJ, Verduzco D, Petiwala S, Ghekas C, Shi X, Lu C, Dezso Z.\n"
            '# "Mapping Genetic Interactions of All Paralogs in the Human Genome."\n'
            f"# bioRxiv {DOI} (2024-07-19), Supplemental Table S2.\n"
            f"# Context: {CONTEXT}. diff_z < 0 means the double knockout is worse\n"
            "# than expected from the singles, i.e. the paralogs buffer each other.\n"
            "# expr_a / expr_b are that gene's expression in this line. A pair whose\n"
            "# genes are not expressed cannot show buffering: the assay is\n"
            "# uninformative, NOT negative. Layer 1 gates on this.\n"
            f"# Extracted {len(rows)} pairs, {with_expr} with expression for both genes.\n"
        )
        fh.write("pair\tgene_a\tgene_b\tcontext\tdiff_z\texpr_a\texpr_b\n")
        for label in sorted(rows):
            r = rows[label]
            ea = "" if r["expr_a"] is None else f"{r['expr_a']:.6g}"
            eb = "" if r["expr_b"] is None else f"{r['expr_b']:.6g}"
            fh.write(
                f"{label}\t{r['gene_a']}\t{r['gene_b']}\t{CONTEXT}\t"
                f"{r['diff_z']:.6g}\t{ea}\t{eb}\n"
            )

    print(f"wrote {args.out}")
    print(f"  pairs                    {len(rows)}")
    print(f"  with expression for both {with_expr}")
    for anchor in ("CDKL2_CDKL5", "ADSS1_ADSS2"):
        r = rows.get(anchor)
        if r:
            print(
                f"  {anchor:14s} diff_z={r['diff_z']:+.4f} "
                f"expr {r['gene_a']}={r['expr_a']} {r['gene_b']}={r['expr_b']}"
            )
        else:
            print(f"  {anchor:14s} NOT PRESENT")


if __name__ == "__main__":
    main()
