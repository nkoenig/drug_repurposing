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

Method: re-run the composite arithmetic over the emitted dimensions with some
of them forced to unscored, then re-rank. The point estimate excludes unscored
dimensions from the denominator rather than treating them as zero, so dropping a
dimension is not the same as zeroing it, and the script reproduces the real
rule.

Every ranking is reported twice: by point estimate, which is the order the
pipeline prints, and by decidability (`D-047`). A point estimate is a mean over
whichever dimensions a candidate happened to have scored, so two candidates
measured on different subsets are not strictly comparable on it -- and an
ablation makes that worse by construction, since dropping a dimension widens the
interval the true seven-dimension mean could lie in. An order is a finding only
when the higher candidate's floor clears the lower one's ceiling. Where it does
not, the gap between point estimates is partly a statement about coverage rather
than about the genes.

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


ALL_WEIGHT = sum(WEIGHTS.values())


def interval(dims, drop=()):
    """Reimplementation of ParalogDimensions::composite -> CompositeScore.

    Returns (floor, ceiling, point) over the whole weight vector. `point` is
    None when nothing is scored -- the mean of no values is not 0.0.
    """
    weighted_sum = 0.0
    total_weight = 0.0
    for name, w in WEIGHTS.items():
        d = dims.get(name, {})
        if name in drop or d.get("status") != "scored":
            continue
        weighted_sum += min(max(d["score"], 0.0), 1.0) * w
        total_weight += w
    if total_weight == 0.0:
        return (0.0, 1.0, None)
    floor = weighted_sum / ALL_WEIGHT
    return (
        floor,
        floor + (1.0 - total_weight / ALL_WEIGHT),
        min(max(weighted_sum / total_weight, 0.0), 1.0),
    )


def composite(dims, drop=()):
    """The point estimate alone, which is what the Rust emits as
    `composite_score` and what `--verify` checks against."""
    return interval(dims, drop)[2] or 0.0


def decidability(ranking):
    """Which candidates the leader's lead is and is not a finding against.

    `ranking` is the list `rank` produces. Returns (leader, contested, decided):
    a rival is contested when its ceiling reaches the leader's floor, so values
    the unscored dimensions could take would reorder the two.
    """
    if not ranking:
        return (None, [], 0)
    leader = ranking[0]
    contested = [r[1] for r in ranking[1:] if r[3] >= leader[2]]
    return (leader[1], contested, len(ranking) - 1 - len(contested))


def decidability_line(ranking, indent="    "):
    leader, contested, decided = decidability(ranking)
    if leader is None:
        return f"{indent}(no candidates)"
    if not contested:
        if decided == 0:
            return f"{indent}#1 {leader}: decided, in a field of one"
        margin = ranking[0][2] - max(r[3] for r in ranking[1:])
        return (
            f"{indent}#1 {leader}: DECIDED against all {decided} "
            f"(floor clears every rival ceiling by {margin:.3f})"
        )
    shown = ", ".join(contested[:4]) + (" ..." if len(contested) > 4 else "")
    return (
        f"{indent}#1 {leader}: CONTESTED by {len(contested)} of "
        f"{len(contested) + decided} ({shown}); decided against {decided}"
    )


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
    """Rank with the same dimensions dropped for every candidate.

    Rows are (point, symbol, floor, ceiling). Sorted by point estimate, which
    is the order the pipeline prints; `decidability` says which of those
    positions are findings.
    """
    scored = []
    for c in cands:
        floor, ceiling, point = interval(c["dimensions"], drop)
        scored.append((point or 0.0, c["target"]["symbol"], floor, ceiling))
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
        floor, ceiling, point = interval(c["dimensions"], drop)
        scored.append((point or 0.0, c["target"]["symbol"], floor, ceiling))
    return sorted(scored, key=lambda t: (-t[0], t[1]))


def position(ranking, symbol):
    for i, row in enumerate(ranking, start=1):
        if row[1] == symbol:
            return i
    return None


def unscored_dimensions(dims):
    """Dimensions carrying no score, with their weights."""
    return {
        name: w
        for name, w in WEIGHTS.items()
        if dims.get(name, {}).get("status") != "scored"
    }


def settlement(leader_row, leader_dims, rival_row, rival_dims):
    """What measurement would turn a contested lead into a finding.

    An order is `Decided` only when the leader's floor clears the rival's
    ceiling (`D-047`). Both bounds move when an unscored dimension is scored,
    so "which experiment settles this" is arithmetic, not judgement -- and the
    answer is usually a *condition on the value*, not a yes.

    Yields one line per dimension that could still move the pair.
    """
    _, lead_sym, lead_floor, lead_ceil = leader_row
    _, riv_sym, riv_floor, riv_ceil = rival_row
    lead_rem, riv_rem = lead_ceil - lead_floor, riv_ceil - riv_floor
    lines = []
    for name, w in WEIGHTS.items():
        on_lead = name in unscored_dimensions(leader_dims)
        on_riv = name in unscored_dimensions(rival_dims)
        if not (on_lead or on_riv):
            continue
        if on_lead and on_riv:
            # One assay covering both genes: the pair turns on the difference.
            t = (riv_floor + riv_rem - w - lead_floor) / w
            if t < -1.0:
                verdict = f"settles it for {lead_sym} whatever both score"
            elif t >= 1.0:
                verdict = "cannot settle it, whatever both score"
            else:
                verdict = (
                    f"settles it for {lead_sym} iff {lead_sym} - {riv_sym} > {t:+.3f}"
                )
            lines.append(f"scored on both: {name:<28} {verdict}")
        elif on_riv:
            t = (lead_floor - riv_floor - riv_rem + w) / w
            if t > 1.0:
                verdict = f"settles it for {lead_sym} whatever {riv_sym} scores"
            elif t <= 0.0:
                verdict = f"cannot settle it, whatever {riv_sym} scores"
            else:
                verdict = f"settles it for {lead_sym} iff {riv_sym} < {t:.3f}"
            lines.append(f"scored on {riv_sym:<9} {name:<28} {verdict}")
        else:
            t = (riv_floor + riv_rem - lead_floor) / w
            if t < 0.0:
                verdict = f"settles it for {lead_sym} whatever {lead_sym} scores"
            elif t > 1.0:
                verdict = f"cannot settle it, whatever {lead_sym} scores"
            else:
                verdict = f"settles it for {lead_sym} iff {lead_sym} > {t:.3f}"
            lines.append(f"scored on {lead_sym:<9} {name:<28} {verdict}")
    return lines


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
    print("\n  baseline")
    for i, (sc, sym, lo, hi) in enumerate(baseline[:5], start=1):
        mark = " <-" if sym == top else ""
        print(f"    #{i} {sym:<10} {sc:.3f}  [{lo:.3f}, {hi:.3f}]  "
              f"{(hi - lo) * 100:4.0f}% unmeasured{mark}")
    print(decidability_line(baseline))

    # What would make the baseline order a finding (`D-047`, Phase 2's
    # criterion). Printed only when the lead is contested, because a decided
    # lead needs no further measurement to be read as one.
    by_symbol = {c["target"]["symbol"]: c["dimensions"] for c in cands}
    _, contested, _ = decidability(baseline)
    if contested:
        print("\n  what would settle the contested lead")
        for riv in contested[:3]:
            riv_row = next(r for r in baseline if r[1] == riv)
            lines = settlement(baseline[0], by_symbol[baseline[0][1]], riv_row, by_symbol[riv])
            print(f"    vs {riv}:")
            for line in lines:
                print(f"      {line}")
            if not lines:
                print("      nothing unscored on either: the lead is as measured as it gets")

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
        print(f"    {top}: {held} on point estimate")
        for i, (sc, sym, lo, hi) in enumerate(r[:5], start=1):
            mark = " <-" if sym == top else ""
            print(f"      #{i} {sym:<10} {sc:.3f}  [{lo:.3f}, {hi:.3f}]{mark}")
        print(decidability_line(r, indent="      "))
        # Whether the *ablated* order between the top two is a finding at all.
        if len(r) > 1:
            a, b = r[0], r[1]
            verdict = (
                f"DECIDED by {a[2] - b[3]:.3f}"
                if a[2] > b[3]
                else f"UNDECIDED (intervals overlap by "
                f"{min(a[3], b[3]) - max(a[2], b[2]):.3f})"
            )
            print(f"      {a[1]} over {b[1]}: {verdict}")
    print(f"\n  cited dimensions for {top}: {', '.join(cited_for_top) or '(none)'}")

    # Per-dimension leave-one-out, to show which single dimension the #1 depends on.
    print(f"\n  leave-one-out sensitivity for {top}")
    for name in WEIGHTS:
        if cands[0]["dimensions"].get(name, {}).get("status") != "scored":
            continue
        r = rank(cands, (name,))
        pos = position(r, top)
        row = r[pos - 1]
        delta = row[0] - baseline[0][0]
        # Dropping a dimension widens the interval by exactly its weight, so a
        # leave-one-out that moves the point estimate up is buying that rise
        # with coverage it no longer has.
        widened = (row[3] - row[2]) - (baseline[0][3] - baseline[0][2])
        print(
            f"    without {name:<28} {top} #{pos}  point {delta:+.3f}  "
            f"interval +{widened:.2f} wide  {decidability_line(r, indent='').strip()}"
        )
    return True


def main(argv):
    if len(argv) < 2:
        print(__doc__)
        return 2
    return 0 if all(report(p) for p in argv[1:]) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
