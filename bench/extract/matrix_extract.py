#!/usr/bin/env python3
"""Extract the MATRIX baseline arm for a set of diseases, as a tidy CSV.

One-off data prep, not pipeline code (D-018). The pipeline is Rust; this script
exists only because `everycure/matrix-scores` ships as 11 Parquet shards
totalling ~3.6 GB and the harness needs a few thousand rows out of 39.5 M. It
writes the CSV that `dr_bench::baseline::MatrixArm` parses and then gets out of
the way. If this ever becomes a recurring step rather than a refresh, the fix is
the `parquet` crate in `dr-sources`, not more Python.

Two column traps it exists to get right:

  * `rank_drug` ranks drugs within a disease (1..n_drugs). `rank_disease` ranks
    diseases within a drug (1..24,371). The baseline arm needs the former; the
    names invite the latter.
  * `scores.source` is a CHEBI CURIE while `drug-list.id` is an Every Cure
    `EC:` id. The join key is `scores.source_ec_id`.

Usage:
    python3 matrix_extract.py --scores '<glob>' --drugs <parquet> \
        --out <csv> MONDO:0014877 MONDO:0100039
"""

import argparse
import sys

import duckdb


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--scores", required=True, help="glob for matrix-scores parquet shards")
    ap.add_argument("--drugs", required=True, help="path to drug-list.parquet")
    ap.add_argument("--out", required=True, help="output CSV path")
    ap.add_argument("mondo_ids", nargs="+", help="MONDO ids to extract")
    args = ap.parse_args()

    ids = ",".join(f"'{m}'" for m in args.mondo_ids)
    con = duckdb.connect()
    # Per-disease totals are computed over the scored rows themselves rather
    # than assumed, so `drugs_scored` is never a guess. It must exclude the
    # unscored residue: `matrix-scores` holds, alongside the ranked rows, rows
    # with neither `rank_drug` nor `source_ec_id` that carry the
    # is_known_positive / is_known_negative flags (`D-019`). Those rows were
    # never ranked, so counting them inflates the denominator of a rank —
    # DMD reported 680/1748 where only 1742 drugs were actually scored.
    query = f"""
    WITH scoped AS (
        SELECT sc.target, sc.source_ec_id, sc.rank_drug, sc.quantile_drug,
               sc.is_known_positive, sc.is_known_negative
        FROM read_parquet('{args.scores}') sc
        WHERE sc.target IN ({ids})
    ),
    totals AS (
        SELECT target, count(*) AS drugs_scored FROM scoped
        WHERE rank_drug IS NOT NULL AND source_ec_id IS NOT NULL
        GROUP BY target
    )
    SELECT s.target        AS mondo_id,
           dl.name         AS drug_name,
           dl.drugbank_id  AS drugbank_id,
           s.rank_drug     AS rank_drug,
           t.drugs_scored  AS drugs_scored,
           s.quantile_drug AS quantile_drug,
           s.is_known_positive,
           s.is_known_negative
    FROM scoped s
    -- LEFT, so a disease whose only rows are unscored residue still emits its
    -- known-negative rows (with a NULL total) instead of vanishing.
    LEFT JOIN totals t USING (target)
    LEFT JOIN read_parquet('{args.drugs}') dl ON dl.id = s.source_ec_id
    WHERE dl.name IS NOT NULL
    ORDER BY s.target, s.rank_drug
    """

    rel = con.sql(query)
    con.sql(f"COPY ({query}) TO '{args.out}' (HEADER, DELIMITER ',')")

    n = con.sql(f"SELECT count(*) FROM ({query})").fetchone()[0]
    print(f"wrote {n} rows to {args.out}")
    for row in con.sql(
        f"""SELECT mondo_id, count(*) AS drugs, max(drugs_scored) AS scored_total,
                   sum(is_known_positive::INT) AS known_pos,
                   sum(is_known_negative::INT) AS known_neg
            FROM ({query}) GROUP BY mondo_id ORDER BY mondo_id"""
    ).fetchall():
        print(
            f"  {row[0]}: {row[1]} drugs named (of {row[2]} scored), "
            f"known_positive={row[3]}, known_negative={row[4]}"
        )
    del rel
    return 0


if __name__ == "__main__":
    sys.exit(main())
