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

The weights are copied from crates/layer1/src/paralog.rs. Every run recomputes
each untouched composite and compares it to the one the Rust emitted; a mismatch
means the copy has drifted and the ablation is meaningless, so the script exits
non-zero rather than printing a number. The settlement arithmetic below carries
its own check, because nothing else in this repository exercises this file and
its entire output is inequalities.

Usage:
    python3 -I bench/ablation/dimension_ablation.py <layer1-report.json> ...

Produce an input with:
    cargo run -p dr-cli -- --format json --structures DIR \
        --redundancy data/benchmark/flister2024/h1299_paralog_gi.tsv \
        layer1 run cases/cdkl5_n1.yaml > report.json
"""

import json
import math
import random
import sys

# The seven dimensions in `ParalogDimensions::as_array` order, which is also
# `dr_rank::DIMENSION_NAMES` order and the order a report's weight vector is
# serialized in.
DIMENSION_ORDER = (
    "sequence_similarity",
    "structural_similarity",
    "substrate_overlap",
    "expression_overlap",
    "knockout_phenotype_overlap",
    "published_compensation",
    "functional_redundancy",
)

# The designed vector, used ONLY by `_self_check`, whose cases are synthetic
# and need some vector to draw weights from. Every figure this script prints
# about a real report comes from that report's own `weights` field instead.
#
# It used to be the script's single source of weights, copied by hand from
# `crates/layer1/src/paralog.rs`. That copy could disagree with the run it was
# measuring and nothing would say so: the composite check below would catch a
# disagreement that changed a composite, and miss one that did not. `D-072`
# put the vector on the report, so the probe reads the scale the run actually
# used.
DESIGNED_WEIGHTS = {
    "sequence_similarity": 0.20,
    "structural_similarity": 0.10,
    "substrate_overlap": 0.15,
    "expression_overlap": 0.20,
    "knockout_phenotype_overlap": 0.10,
    "published_compensation": 0.15,
    "functional_redundancy": 0.10,
}
TOLERANCE = 1e-9

# Rebound per report by `_use_weights`. A module global in a throwaway probe
# that handles one file at a time; the alternative is threading one dict
# through every function here for no gain.
WEIGHTS = dict(DESIGNED_WEIGHTS)
ALL_WEIGHT = sum(WEIGHTS.values())


def _use_weights(doc):
    """Adopt the weight vector the report was scored under.

    Returns an error string, or `None` with `WEIGHTS` rebound. A report with no
    vector is refused rather than scored under the designed one: a composite is
    a share of a scale, and assuming which scale is how this probe would come
    to print confident numbers about a run it did not understand.
    """
    global WEIGHTS, ALL_WEIGHT
    vec = doc.get("weights")
    values = (vec or {}).get("weights")
    if not isinstance(values, list) or len(values) != len(DIMENSION_ORDER):
        return (
            "report carries no `weights` field: it was written by a build from "
            "before D-072, so the scale its composites are shares of is not "
            "recorded. Re-run `dr layer1 run --format json` with this build."
        )
    WEIGHTS = dict(zip(DIMENSION_ORDER, (float(v) for v in values)))
    ALL_WEIGHT = sum(WEIGHTS.values())
    if abs(ALL_WEIGHT - 1.0) > 1e-9:
        return f"report's weight vector sums to {ALL_WEIGHT!r}, not 1.0"
    zeroed = [d for d, w in WEIGHTS.items() if w < 1e-4]
    if zeroed:
        # `dr_rank::MIN_WEIGHT`. A dimension that cannot move a composite is an
        # unscored dimension wearing a score, and `interval()` below would
        # report "nothing scored" for a candidate that measured one.
        return f"report's weight vector switches a dimension off: {zeroed}"
    return None


def _weights_basis(doc):
    """One line naming the vector, for the report header."""
    vec = doc.get("weights") or {}
    basis = vec.get("basis")
    if basis == "designed":
        return "designed (hand-set; `D-072`, `OQ-33`)"
    fit = {k: v for k, v in vec.items() if k not in ("weights", "basis")}
    return f"{basis}: {fit}"


def interval(dims, drop=()):
    """Reimplementation of ParalogDimensions::composite -> CompositeScore.

    Returns (floor, ceiling, point) over the whole weight vector. `point` is
    None when nothing is scored -- the mean of no values is not 0.0.
    """
    weighted_sum = 0.0
    total_weight = 0.0
    dims = dims or {}
    for name, w in WEIGHTS.items():
        d = dims.get(name) or {}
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
        for name, d in (dims or {}).items()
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
    """Dimensions carrying no score: weight, and the reason the report gives.

    The reason is the only place the JSON says whether the measurement is
    *possible*. `DimensionStatus::Unscored` carries prose and there is no
    separate status for "cannot be measured", so an impossible assay and an
    unperformed one look identical here -- `D-054`'s RYR1 has no AlphaFold
    model at all, and a dimension left unscored because `--structures` was
    not passed is a command-line flag rather than an experiment. The reason is
    carried through and printed next to the proposal so the reader sees which
    they are looking at. It is deliberately *not* parsed: a keyword rule over
    prose is the thing invariant 6 bans.
    """
    out = {}
    for name, w in WEIGHTS.items():
        d = (dims or {}).get(name) or {}
        if d.get("status") != "scored":
            out[name] = (w, d.get("reason") or "")
    return out


def _decided_when(a_row, b_row, w, on_a, on_b):
    """Condition under which A's floor clears B's ceiling once `w` is scored.

    `D-047`: an order is `Decided` only when the leader's floor *strictly*
    clears the rival's ceiling, matching `CompositeScore::outranks`, where an
    exact tie is `Undecided`. Scoring a dimension of weight `w` at value `v`
    raises that candidate's floor by `w*v` and lowers its ceiling by `w*(1-v)`,
    so each case is a single inequality in the new score(s).

    Returns `(kind, threshold)`; `kind` names which score the threshold bounds.
    """
    _, _, a_floor, a_ceil = a_row
    _, _, b_floor, b_ceil = b_row
    b_rem = b_ceil - b_floor
    if on_a and on_b:
        # One assay covering both genes: the pair turns on the difference,
        # which lives in [-1, 1].
        t = (b_floor + b_rem - w - a_floor) / w
        if t < -1.0:
            return ("always", t)
        if t >= 1.0:
            return ("never", t)
        return ("diff_above", t)
    if on_b:
        # Only B gains a score, which lives in [0, 1]; A's floor is fixed.
        t = (a_floor - b_floor - b_rem + w) / w
        if t > 1.0:
            return ("always", t)
        if t <= 0.0:
            return ("never", t)
        return ("b_below", t)
    # Only A gains a score. At t == 1.0 exactly the condition is `v > 1`, which
    # `Confidence` clamps out of existence, so 1.0 belongs with "never".
    t = (b_floor + b_rem - a_floor) / w
    if t < 0.0:
        return ("always", t)
    if t >= 1.0:
        return ("never", t)
    return ("a_above", t)


def _fmt_lt(t):
    """A `<` bound, rounded DOWN, so the printed rule is never looser than the
    real one. Round-to-nearest at 3 dp would report values as settling the
    order that do not: the real CDKL1 bound is 0.0345103, and `< 0.035` is
    wrong for everything in (0.0345103, 0.035)."""
    return f"{math.floor(t * 1000) / 1000:.3f}"


def _fmt_gt(t, signed=False):
    """A `>` bound, rounded UP, for the same reason in the other direction."""
    v = math.ceil(t * 1000) / 1000 + 0.0
    return f"{v:+.3f}" if signed else f"{v:.3f}"


def _verdict(who, other, kind, t):
    if kind == "always":
        return f"{who} decided however it comes out"
    if kind == "never":
        return f"{who} cannot be decided by this measurement"
    if kind == "a_above":
        return f"{who} decided iff {who} > {_fmt_gt(t)}"
    if kind == "b_below":
        return f"{who} decided iff {other} < {_fmt_lt(t)}"
    return f"{who} decided iff {who} - {other} > {_fmt_gt(t, signed=True)}"


def settlement(leader_row, leader_dims, rival_row, rival_dims):
    """What measurement would turn a contested pair into a finding.

    Reported in BOTH directions. Asking only whether the leader can be decided
    would print "cannot settle it" over an experiment that decides the order
    the other way -- and an experiment that can refute the lead is a decisive
    experiment, not an uninformative one.

    Returns a list of lines; it is a list and not a generator because the
    caller needs to know whether it is empty.
    """
    lead_sym, riv_sym = leader_row[1], rival_row[1]
    lead_un = unscored_dimensions(leader_dims)
    riv_un = unscored_dimensions(rival_dims)
    lines = []
    for name, w in WEIGHTS.items():
        on_lead, on_riv = name in lead_un, name in riv_un
        if not (on_lead or on_riv):
            continue
        where = "both" if on_lead and on_riv else (lead_sym if on_lead else riv_sym)
        lines.append(f"{name:<28} w={w:.2f}  unscored on {where}")
        for who, other, on_who, on_other, rows in (
            (lead_sym, riv_sym, on_lead, on_riv, (leader_row, rival_row)),
            (riv_sym, lead_sym, on_riv, on_lead, (rival_row, leader_row)),
        ):
            kind, t = _decided_when(rows[0], rows[1], w, on_who, on_other)
            lines.append("    " + _verdict(who, other, kind, t))
        for sym, un in ((lead_sym, lead_un), (riv_sym, riv_un)):
            reason = un.get(name, (0.0, ""))[1]
            if reason:
                lines.append(f"    unscored on {sym} because: {reason}")
    return lines


def ablated_dims(dims, drop):
    """A dimensions view with `drop` forced unscored.

    `settlement` reads coverage off the dimensions, so an ablated arm has to
    be shown the coverage *it* has, not the baseline's. The reason matters as
    much as the weight: a dimension dropped for being `primary` tier cannot be
    refilled by a new measurement without ceasing to be cited, so its weight
    sits in the ceiling permanently and no experiment retires it.
    """
    out = {}
    for name in WEIGHTS:
        d = (dims or {}).get(name) or {}
        if name in drop:
            d = {
                "status": "unscored",
                "reason": "dropped by this arm: scored at `primary` tier (a read "
                "paper), so no computed measurement refills it here",
            }
        out[name] = d
    return out


def _self_check(trials=400):
    """Pin the settlement arithmetic to the rule it claims to implement.

    No test in this repository references this file, and its entire output is
    inequalities, so a flipped sign or an off-by-one boundary would print
    confidently and silently -- and a reader would take it to the bench. Each
    trial re-derives the boundary by simulating the composite arithmetic
    directly and checks the published condition agrees on both sides of it.
    """
    # Rounding is part of the claim: a bound printed to 3 dp must never be
    # looser than the real one, or the line asserts that values settle the
    # order which do not.
    for t in (0.0345103, -0.0345103, 0.5, 0.040499, 0.9999, 0.1234567):
        if float(_fmt_lt(t)) > t:
            return f"`<` bound rounds the wrong way: {t!r} printed {_fmt_lt(t)}"
        if float(_fmt_gt(t)) < t or float(_fmt_gt(t, signed=True)) < t:
            return f"`>` bound rounds the wrong way: {t!r} printed {_fmt_gt(t)}"

    rnd = random.Random(20261116)
    grid = [i / 10.0 for i in range(11)]
    cases = []
    for _ in range(trials):
        w = rnd.choice(list(DESIGNED_WEIGHTS.values()))
        for on_a, on_b in ((True, True), (False, True), (True, False)):
            a_floor, b_floor = rnd.uniform(0.0, 0.5), rnd.uniform(0.0, 0.5)
            a_rem = rnd.uniform(w, w + 0.3) if on_a else rnd.uniform(0.0, 0.3)
            b_rem = rnd.uniform(w, w + 0.3) if on_b else rnd.uniform(0.0, 0.3)
            cases.append((w, on_a, on_b, a_floor, a_rem, b_floor, b_rem))
    # Random floats never land on a boundary, so the cases where the threshold
    # sits exactly at the end of its domain are constructed. They are where an
    # off-by-one hides: at `t == 1.0` the simulation agrees either way and only
    # the printed sentence differs, which is why the domain is asserted below
    # rather than inferred from behaviour.
    # Every value here is a negative power of two, so the arithmetic is exact
    # and the threshold lands *on* the boundary. With 0.1-based values it lands
    # a few ulps past it and the off-by-one hides again.
    cases += [
        # a_above at t == 1.0 ("A > 1", impossible) and t == 0.0.
        (0.125, True, False, 0.25, 0.25, 0.125, 0.25),
        (0.125, True, False, 0.375, 0.25, 0.125, 0.25),
        # b_below at t == 1.0 and t == 0.0 ("B < 0", impossible).
        (0.125, False, True, 0.375, 0.0625, 0.125, 0.25),
        (0.125, False, True, 0.25, 0.0625, 0.125, 0.25),
        # diff_above at t == -1.0 and t == +1.0 ("A - B > 1", impossible).
        (0.125, True, True, 0.375, 0.25, 0.125, 0.25),
        (0.125, True, True, 0.125, 0.25, 0.125, 0.25),
    ]
    for w, on_a, on_b, a_floor, a_rem, b_floor, b_rem in cases:
        a_row = (0.0, "A", a_floor, a_floor + a_rem)
        b_row = (0.0, "B", b_floor, b_floor + b_rem)
        kind, t = _decided_when(a_row, b_row, w, on_a, on_b)
        # A threshold outside the range its score can take is not a
        # condition, it is an impossible one dressed up as a condition.
        domain = {
            "a_above": 0.0 <= t < 1.0,
            "b_below": 0.0 < t <= 1.0,
            "diff_above": -1.0 <= t < 1.0,
        }.get(kind, True)
        if not domain:
            return (
                f"settlement reports an unsatisfiable condition as a "
                f"threshold: kind={kind} t={t!r} w={w} a={a_row} b={b_row}"
            )
        for va in grid:
            for vb in grid:
                na_floor = a_floor + (w * va if on_a else 0.0)
                nb_floor = b_floor + (w * vb if on_b else 0.0)
                nb_ceil = nb_floor + b_rem - (w if on_b else 0.0)
                actual = na_floor > nb_ceil
                if kind == "always":
                    want = True
                elif kind == "never":
                    want = False
                elif kind == "a_above":
                    want = va > t
                elif kind == "b_below":
                    want = vb < t
                else:
                    want = va - vb > t
                # Skip points sitting on the boundary, where the simulated
                # comparison is deciding a float tie rather than the rule.
                if abs(na_floor - nb_ceil) < 1e-9:
                    continue
                if actual != want:
                    return (
                        f"settlement arithmetic is wrong: w={w} kind={kind} "
                        f"t={t!r} a={a_row} b={b_row} va={va} vb={vb} "
                        f"simulated={actual} published={want}"
                    )
    return None


def settlement_block(ranking, by_symbol, heading, caveat, indent="  ", limit=3):
    """Print what would settle a contested order, hardest rival first.

    The binding rival is the one with the highest *ceiling*, which is the
    thinnest-measured candidate and usually nowhere near the top of the list.
    Clearing the rivals shown here does not clear the ones below them, so the
    count is stated rather than implied (`D-019`).
    """
    leader, contested, _ = decidability(ranking)
    if leader is None or not contested:
        return
    rows = {r[1]: r for r in ranking}
    order = sorted(contested, key=lambda s: -rows[s][3])
    shown = order[:limit]
    print(f"\n{indent}{heading}")
    print(f"{indent}  ({caveat})")
    print(
        f"{indent}  showing {len(shown)} of {len(order)} contested rivals, "
        f"hardest first; clearing these does not clear the rest"
    )
    for riv in shown:
        print(f"{indent}  vs {riv}:")
        lines = settlement(ranking[0], by_symbol.get(leader), rows[riv], by_symbol.get(riv))
        for line in lines:
            print(f"{indent}    {line}")
        if not lines:
            print(
                f"{indent}    every dimension scored on both: an exact tie, "
                f"which no measurement settles"
            )


def report(path):
    doc = json.load(open(path))
    bad = _use_weights(doc)
    if bad:
        print(f"{path}: {bad}")
        return False
    verdict = doc["verdict"]
    cands = verdict.get("candidates") or []
    if not cands:
        print(f"{path}: no candidates ({verdict.get('verdict')})")
        return True

    gene = doc["disease_gene"]["symbol"]

    # The residual-allele route emits a candidate with no dimensions at all and
    # a hard-coded route prior for its composite (`D-047`: `NotApplicable`, so
    # it is never `Decided` against a dimension mean). It cannot be ablated and
    # it must not be silently dropped, so it is named and set aside.
    routed = [c for c in cands if not c.get("dimensions")]
    cands = [c for c in cands if c.get("dimensions")]
    print(f"\n=== {gene}  ({len(cands)} paralogs scored)   {path}")
    print(f"  weights: {_weights_basis(doc)}")
    for c in routed:
        print(
            f"  set aside: {c['target']['symbol']} has no dimensions "
            f"(route prior {c.get('composite_score')}), so nothing to ablate"
        )
    if not cands:
        print("  no candidate carries dimensions; nothing to ablate")
        return True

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
        print(
            "  the report's own weight vector does not reproduce its own "
            "composites — ablation aborted"
        )
        return False
    print(
        f"  verified: all {len(cands)} composites reproduce the Rust exactly "
        f"under the report's own weight vector"
    )

    top = cands[0]["target"]["symbol"]
    baseline = rank(cands)
    print("\n  baseline")
    for i, (sc, sym, lo, hi) in enumerate(baseline[:5], start=1):
        mark = " <-" if sym == top else ""
        print(f"    #{i} {sym:<10} {sc:.3f}  [{lo:.3f}, {hi:.3f}]  "
              f"{max(hi - lo, 0.0) * 100:4.0f}% unmeasured{mark}")
    print(decidability_line(baseline))

    # What would make the baseline order a finding. This is the order as
    # scored today, cited dimensions included -- it is NOT section 9's
    # criterion, which is run B below and gets its own block there.
    by_symbol = {c["target"]["symbol"]: (c["dimensions"] or {}) for c in cands}
    settlement_block(
        baseline,
        by_symbol,
        "what would settle the baseline order",
        "the order as scored today, cited dimensions included — "
        "NOT section 9's criterion, which is run B below",
    )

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
        # Section 9's criterion is run B, so this is the block that answers
        # "what experiment would settle it". Run A and C are counterfactuals
        # about dimensions that exist; nobody plans an assay against them.
        if label.startswith("B."):
            settlement_block(
                r,
                {
                    c["target"]["symbol"]: ablated_dims(
                        c["dimensions"], cited_dimensions(c["dimensions"])
                    )
                    for c in cands
                },
                "what would settle THE CRITERION's order",
                "section 9's computed-evidence arm; a `primary`-tier dimension "
                "is dropped here and no measurement refills it",
                indent="      ",
            )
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
    bad = _self_check()
    if bad:
        print(bad)
        print("settlement arithmetic failed its own check — aborted")
        return 1
    return 0 if all(report(p) for p in argv[1:]) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
