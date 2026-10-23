#!/usr/bin/env python3
"""One-off probe: does the top paralog survive removing its cited evidence?

THROWAWAY DIAGNOSTIC. Not part of the pipeline, not imported by anything.
Allowed under CLAUDE.md's "one-off diagnostic probes" exemption; it does
arithmetic over a Layer 1 JSON report and never scores or ranks anything the
pipeline will consume.

Phase 2's success criterion (ARCHITECTURE.md section 9) reads:

    on CDKL5 input, CDKL2 ranks top paralog on COMPUTED evidence rather than
    CITED evidence

Nothing measured that. CDKL2 ranks #1 today with two `primary`-provenance
dimensions among its scores -- substrate_overlap and published_compensation,
which are its two highest -- so "is it #1 because of the papers" is a real
question with a numeric answer.

Method: re-run `composite_score()`'s arithmetic over the emitted dimensions
with some of them forced to unscored, then re-rank. `composite_score()`
excludes unscored dimensions from the denominator rather than treating them as
zero, so dropping a dimension is not the same as zeroing it, and the script
reproduces the real rule.

The weights are copied from crates/layer1/src/paralog.rs. `--verify` recomputes
every untouched composite and compares it to the one the Rust emitted; a
mismatch means the copy has drifted and the ablation is meaningless, so the
script exits non-zero rather than printing a number.

Usage:
    python3 -I bench/ablation/dimension_ablation.py <layer1-report.json> ...

Produce an input with:
    cargo run -p dr-cli -- --format json --structures DIR \
        --redundancy data/benchmark/flister2024/h1299_paralog_gi.tsv \
        layer1 run cases/cdkl5_n1.yaml > report.json
"""

import json
import sys

# crates/layer1/src/paralog.rs :: WEIGHTS, in ParalogDimensions::as_array order.
WEIGHTS = {
    "sequence_similarity": 0.20,
    "structural_similarity": 0.10,
    "substrate_overlap": 0.15,
    "expression_overlap": 0.20,
    "knockout_phenotype_overlap": 0.10,
    "published_compensation": 0.15,
    "functional_redundancy": 0.10,
}
TOLERANCE = 1e-9


def composite(dims, drop=()):
    """Reimplementation of ParalogDimensions::composite_score."""
    weighted_sum = 0.0
    total_weight = 0.0
    for name, w in WEIGHTS.items():
        d = dims.get(name, {})
        if name in drop or d.get("status") != "scored":
            continue
        weighted_sum += d["score"] * w
        total_weight += w
    if total_weight == 0.0:
        return 0.0
    return min(max(weighted_sum / total_weight, 0.0), 1.0)


def cited_dimensions(dims):
    """Dimensions whose score rests on a read paper rather than a computation.

    `primary` is the provenance tier a PMID produces. A `database` tier is a
    queried record (Ensembl, GTEx, HGNC, Open Targets) or a binary we ran
    (AlphaFold+Foldseek); either way no human read a paper to produce it.
    """
    return tuple(
        name
        for name, d in dims.items()
        if d.get("status") == "scored" and d["provenance"]["kind"] == "primary"
    )


def rank(cands, drop=()):
    """Rank with the same dimensions dropped for every candidate."""
    scored = [(composite(c["dimensions"], drop), c["target"]["symbol"]) for c in cands]
    # Ties broken by symbol so the output is deterministic.
    return sorted(scored, key=lambda t: (-t[0], t[1]))


def rank_computed_only(cands):
    """Rank each candidate on its own non-cited dimensions.

    This, not `rank(cands, all_cited)`, is the test Phase 2's criterion asks
    for, and the difference matters enormously.

    Dropping a fixed dimension list for everybody also discards *computed*
    results that happen to live in those dimensions. CDK5's
    published_compensation is 0.0000 at `database` tier -- PubTator was
    queried and found no co-citation. Per `D-015` that is a scored negative,
    not an absent measurement. Removing it does not make CDK5's case more
    computational; it deletes the computed finding that CDK5 has no published
    compensation, and inflates its mean because `composite_score` drops
    unscored dimensions from the denominator rather than zeroing them.

    So the drop set is per-candidate: each loses only its own `primary`-tier
    scores and keeps every queried database result, zeros included.
    """
    scored = []
    for c in cands:
        drop = cited_dimensions(c["dimensions"])
        scored.append((composite(c["dimensions"], drop), c["target"]["symbol"]))
    return sorted(scored, key=lambda t: (-t[0], t[1]))


def position(ranking, symbol):
    for i, (_, s) in enumerate(ranking, start=1):
        if s == symbol:
            return i
    return None


def report(path):
    doc = json.load(open(path))
    verdict = doc["verdict"]
    cands = verdict.get("candidates") or []
    if not cands:
        print(f"{path}: no candidates ({verdict.get('verdict')})")
        return True

    gene = doc["disease_gene"]["symbol"]
    print(f"\n=== {gene}  ({len(cands)} paralogs scored)   {path}")

    ok = True
    for c in cands:
        got = composite(c["dimensions"])
        want = c["composite_score"]
        if abs(got - want) > TOLERANCE:
            print(
                f"  WEIGHT DRIFT on {c['target']['symbol']}: "
                f"recomputed {got!r} vs emitted {want!r}"
            )
            ok = False
    if not ok:
        print("  WEIGHTS no longer match crates/layer1/src/paralog.rs — ablation aborted")
        return False
    print(f"  verified: all {len(cands)} composites reproduce the Rust exactly")

    top = cands[0]["target"]["symbol"]
    baseline = rank(cands)
    print(f"\n  baseline            #1 {baseline[0][1]} {baseline[0][0]:.3f}"
          f"   | #2 {baseline[1][1]} {baseline[1][0]:.3f}" if len(baseline) > 1 else "")

    cited_for_top = cited_dimensions(cands[0]["dimensions"])
    runs = [
        (
            "A. uniform: drop published_compensation for every candidate",
            "what the ranking would be if dimension 6 had never been built",
            rank(cands, ("published_compensation",)),
        ),
        (
            "B. per-candidate: each keeps only its non-cited dimensions",
            "THE CRITERION — rank on computed evidence, cited scores removed",
            rank_computed_only(cands),
        ),
        (
            "C. uniform: drop every dimension cited for the #1",
            "counterfactual where neither dimension exists for anyone; "
            "discards computed negatives, so read with care",
            rank(cands, cited_for_top),
        ),
    ]
    for label, note, r in runs:
        pos = position(r, top)
        held = "HOLDS #1" if pos == 1 else f"FALLS to #{pos}"
        print(f"\n  {label}")
        print(f"    ({note})")
        print(f"    {top}: {held}")
        for i, (sc, sym) in enumerate(r[:5], start=1):
            mark = " <-" if sym == top else ""
            print(f"      #{i} {sym:<10} {sc:.3f}{mark}")
    print(f"\n  cited dimensions for {top}: {', '.join(cited_for_top) or '(none)'}")

    # Per-dimension leave-one-out, to show which single dimension the #1 depends on.
    print(f"\n  leave-one-out sensitivity for {top}")
    for name in WEIGHTS:
        if cands[0]["dimensions"].get(name, {}).get("status") != "scored":
            continue
        r = rank(cands, (name,))
        pos = position(r, top)
        delta = r[position(r, top) - 1][0] - baseline[0][0]
        print(f"    without {name:<28} {top} #{pos}  composite {delta:+.3f}")
    return True


def main(argv):
    if len(argv) < 2:
        print(__doc__)
        return 2
    return 0 if all(report(p) for p in argv[1:]) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
