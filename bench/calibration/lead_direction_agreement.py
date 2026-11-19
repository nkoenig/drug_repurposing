"""THROWAWAY probe for `D-073`. Never writes to `.dr-cache` or to any report.

`D-073` pre-registered one go/no-go test before any data was pulled, and this
file is that test. It asks whether independent public sources agree on the
DIRECTION of a compound's effect on a gene, in brain or skeletal-muscle
contexts, better than chance -- the single claim the Lead tier rests on. If
they do not, a Lead is noise carrying citations, which is worse than the
abstention the system already produces.

THE TEST, exactly as `D-073` fixed it and not as this file finds convenient:

  Unit        one (compound, gene) pair in a brain or skeletal-muscle context
              that at least two of the three sources each state a direction for.
  Held out    one source's claim is hidden; its sign is predicted by majority
              vote of the others. A tie predicts nothing and is dropped from
              the numerator AND the denominator, because a coin flip scored as
              half-right would flatter the result.
  Agreement   same-sign rate over held-out claims.
  Null        the same procedure after deranging which compound each held-out
              claim is paired with, inside its own context, so the vote comes
              from a DIFFERENT compound. A nominal 0.5 is the wrong chance
              level: genes that move under one drug move under many.
  Interval    bootstrap over COMPOUNDS, not pairs. Genes inside one signature
              are correlated, so a pair-level interval is too narrow -- the
              same correction `l1000_tissue_transfer.py` makes.
  Agreement rule  SIGN ONLY, no magnitude floor. The Lead tier asserts a
              direction and states magnitude unknown, so this measures what
              would ship. It is also the only rule here with no free
              parameter, and a knob on a go/no-go probe is a knob that gets
              turned until the probe passes.

  PASS        agreement >= 0.80 over >= 100 held-out pairs, with the 0.634
              single-source L1000 baseline (`D-066`) cleared, AND the
              Tahoe-100M negative-control arm failing.
  NO DENOM    under 100 pairs this prints NO DENOMINATOR and decides nothing.
              It does not print a rate. `D-023`: a measurement too thin to
              show the effect is not a negative result.
  ARMS        1 tissue-matched (above). 2 any-tissue, identical with the
              context requirement dropped. Both were named in `D-073` before
              any data existed; there is no third arm and this file must not
              grow one.

NO SIGNIFICANCE TEST DECIDES THIS. With a large denominator 0.53 against a
0.52 null is significant and useless, which is `D-033`'s substitution of a
statistic for an effect size, already made twice in this project. The null is
printed as a reference line, never as a p-value gate.

SOURCES, and why independence is checked rather than asserted:

  L1000 / CMap    `--l1000-sig-info`, `--l1000-level3`. In repo already.
  RummaGEO        `--rummageo-meta`, `--rummageo-gmt`. GEO studies via ARCHS4.
  PharmOmics      `--pharmomics`. Tissue drug signatures.
  Tahoe-100M      `--tahoe`. NEGATIVE CONTROL, expected to fail: `D-063`
                  measured cancer-line transfer at w = +0.020 to +0.039. A run
                  whose negative control passes has measured something other
                  than what it claims, so this arm is not optional decoration.

RummaGEO and PharmOmics both derive from GEO and ArrayExpress, so two claims
can share a study even when the sources are nominally distinct. `--independence`
overlaps the GSE accessions behind each claim and drops any (compound, gene)
whose two sources trace to one study. ChemPert is deliberately NOT a source
here: it ingests L1000 level-3 data, so agreement between the two would be
partly one source agreeing with itself, and "two INDEPENDENT sources" would be
unstatable.

WHAT THIS FILE REFUSES TO DO. If a pre-registered source is missing it prints
NO VERDICT and names it. It does not fall back to two sources. `D-073` offered
a two-source design and it was rejected, and the thresholds and the source set
may be changed only by a person, in writing, BEFORE a run -- changing them
afterwards is not a decision, it is a result.

Two warnings about what the counts below mean, because both bite:

  A compound is matched by NAME, case-folded, whole-token, against US-approved
  names and synonyms on Every Cure's drug list. That is a LOWER BOUND and
  never a compound identity -- invariant 7 is satisfied by `CompoundRef` in
  the pipeline and this probe is not the pipeline. Measured on RummaGEO: the
  commonest matches are DMSO (vehicle), doxycycline and tetracycline (tet
  induction, not pharmacology), glutamine, insulin and selection antibiotics.
  `NOT_A_PERTURBAGEN` removes them and removed 3,190 of 5,930 matching groups,
  so an unfiltered count overstates the drug-perturbation slice by 2.2x.

  A brain or muscle context is matched by token against GEO free text. GEO
  free text is not a vocabulary, which is exactly why invariant 6 forbids this
  construction anywhere but a probe. It is a lower bound on the slice and an
  unreliable guide to any single study.

Run with a venv that has duckdb (only `--drug-list` needs it):

  $VENV/bin/python -I bench/calibration/lead_direction_agreement.py \
      --rummageo-meta  $DATA/rummageo/human-gse-processed-meta.json \
      --l1000-sig-info $DATA/l1000_meta/GSE92742_Broad_LINCS_sig_info.txt.gz \
      --drug-list      $DATA/matrix/drug-list.parquet \
      --scratch        $SCRATCH/lead-probe
"""
import argparse
import gzip
import json
import os
import random
import re
import sys
from collections import Counter, defaultdict

# `D-073`'s thresholds. Changing a value here is changing the pre-registration,
# so it needs the decision record edited first and a line in `docs/worklog.md`.
MIN_PAIRS = 100
PASS_AGREEMENT = 0.80
SINGLE_SOURCE_BASELINE = 0.634   # `D-066`, L1000 NEU level-3 self-agreement
NULL_BASELINE = 0.521            # `D-066`, its shuffled null
BOOT = 1000

# L1000's non-cancer neural and muscle lines (`D-059`, `D-060`). SKBR3 and
# SKLU1 are a breast and a lung tumour line and must never be folded in by a
# prefix test -- that is invariant 6's ban on substring matching, and the
# reason this is an exact-match set.
L1000_TISSUE_LINES = {"NEU": "brain", "NPC": "brain", "SKB": "muscle",
                      "SKL": "muscle"}

# Matches that are not pharmacology in a GEO title: vehicle, media component,
# selection antibiotic, or the inducer of a tet system. Every entry is here
# because it turned up in the measured top matches, not because it was
# predicted -- a predicted list is a keyword list, which is the thing to avoid.
NOT_A_PERTURBAGEN = {
    "dmso", "dimethyl sulfoxide", "doxycycline", "tetracycline", "glutamine",
    "insulin", "streptomycin", "penicillin", "puromycin", "blasticidin",
    "geneticin", "hygromycin", "water", "ethanol", "glucose", "sucrose",
    "sodium chloride", "oxygen", "nitrogen", "glycine", "arginine",
    "cysteine", "methionine", "serine", "alanine", "histidine", "leucine",
    "lysine", "proline", "threonine", "tyrosine", "valine", "trypsin",
    "fetal bovine serum", "albumin", "cholesterol", "retinol",
}

BRAIN_TOKENS = {
    "neuron", "neurons", "neuronal", "brain", "cortex", "cortical",
    "hippocampus", "hippocampal", "astrocyte", "astrocytes", "glia", "glial",
    "microglia", "npc", "neural", "neurite", "sy5y", "neuroblastoma",
    "oligodendrocyte", "cerebellum", "striatum", "dopaminergic", "gabaergic",
    "glutamatergic", "ngn2",
}
MUSCLE_TOKENS = {
    "myoblast", "myoblasts", "myotube", "myotubes", "muscle", "skeletal",
    "myocyte", "myocytes", "c2c12", "rhabdomyosarcoma", "satellite",
    "sarcopenia", "quadriceps", "gastrocnemius", "soleus",
}
TOKEN = re.compile(r"[a-z0-9]+")


def wilson(k, n, z=1.96):
    if n == 0:
        return (float("nan"),) * 3
    p = k / n
    den = 1 + z * z / n
    c = (p + z * z / (2 * n)) / den
    h = z * ((p * (1 - p) / n + z * z / (4 * n * n)) ** 0.5) / den
    return p, c - h, c + h


def approved_names(path):
    """US-approved names and synonyms, case-folded. A lower bound, not identity."""
    import duckdb

    names = set()
    q = ("SELECT name, synonyms FROM read_parquet('%s') "
         "WHERE approved_usa = 'APPROVED' AND NOT deleted" % path)
    for name, syns in duckdb.sql(q).fetchall():
        for n in [name, *(syns or [])]:
            # Under four characters a "name" matches inside unrelated words far
            # more often than it identifies a drug.
            if n and len(n.strip()) >= 4:
                names.add(n.strip().lower())
    return names


def context_of(tokens):
    if tokens & BRAIN_TOKENS:
        return "brain"
    if tokens & MUSCLE_TOKENS:
        return "muscle"
    return None


def rummageo_claims(meta_path, names):
    """(gse, group, drugs, context) for condition groups naming a perturbagen.

    Returns the funnel too, because a bare count of the final stage is not
    readable: `D-050`'s rule, that a report naming only its last number cannot
    say which stage emptied.
    """
    with open(meta_path, encoding="utf-8") as fh:
        meta = json.load(fh)
    single = {n for n in names if " " not in n}
    multi = sorted((n for n in names if " " in n), key=len, reverse=True)

    funnel = Counter()
    claims = []
    for gse, study in meta.items():
        titles = study.get("titles", {})
        groups = study.get("samples", {})
        funnel["gse"] += 1
        untreated = []
        treated = []
        for idx, title in titles.items():
            funnel["groups"] += 1
            toks = set(TOKEN.findall(title))
            found = (toks & single) | {m for m in multi if m in title}
            if found:
                funnel["named_any"] += 1
            pharm = found - NOT_A_PERTURBAGEN
            if not pharm:
                untreated.append(idx)
                continue
            funnel["named_perturbagen"] += 1
            ctx = context_of(toks)
            if ctx:
                funnel["in_" + ctx] += 1
            treated.append((idx, tuple(sorted(pharm)), ctx))
        # A direction needs something to be a direction AGAINST. Without an
        # untreated group in the same study there is no contrast, and scoring
        # one anyway would be reading a level as a change.
        if not untreated:
            funnel["no_control_group"] += len(treated)
            continue
        for idx, drugs, ctx in treated:
            funnel["with_control"] += 1
            if ctx:
                funnel["with_control_" + ctx] += 1
            claims.append((gse, idx, drugs, ctx, len(groups.get(idx, []))))
    return claims, funnel


def l1000_tissue_compounds(sig_info_path):
    """(compound, cell_id, context) for trt_cp signatures in the tissue lines."""
    rows = set()
    funnel = Counter()
    opener = gzip.open if str(sig_info_path).endswith(".gz") else open
    with opener(sig_info_path, "rt", encoding="utf-8", errors="replace") as fh:
        header = fh.readline().rstrip("\n").split("\t")
        try:
            i_name = header.index("pert_iname")
            i_type = header.index("pert_type")
            i_cell = header.index("cell_id")
        except ValueError as e:
            sys.exit(f"{sig_info_path}: not an L1000 sig_info file ({e})")
        for line in fh:
            f = line.rstrip("\n").split("\t")
            if len(f) <= max(i_name, i_type, i_cell):
                continue
            funnel["signatures"] += 1
            ctx = L1000_TISSUE_LINES.get(f[i_cell])
            if ctx is None:
                continue
            funnel["in_tissue_line"] += 1
            if f[i_type] != "trt_cp":
                funnel["not_a_compound_treatment"] += 1
                continue
            funnel["compound_treatment"] += 1
            rows.add((f[i_name].strip().lower(), f[i_cell], ctx))
    return rows, funnel


def held_out_score(claims_by_pair, rng, derange=False):
    """Hide one source per pair, predict its sign by majority of the rest.

    `claims_by_pair` maps (compound, gene, context) -> {source: sign}. With
    `derange`, the voting sources come from a different compound in the same
    context, which is the null.
    """
    by_ctx = defaultdict(list)
    for key in claims_by_pair:
        by_ctx[key[2]].append(key)

    swap = {}
    if derange:
        for ctx, keys in by_ctx.items():
            compounds = sorted({k[0] for k in keys})
            if len(compounds) < 2:
                continue
            shifted = compounds[1:] + compounds[:1]
            swap[ctx] = dict(zip(compounds, shifted))

    hits, scored, ties, per_compound = 0, 0, 0, defaultdict(lambda: [0, 0])
    for key, sources in claims_by_pair.items():
        if len(sources) < 2:
            continue
        compound, gene, ctx = key
        for held in sorted(sources):
            voters = {s: v for s, v in sources.items() if s != held}
            if derange:
                other = swap.get(ctx, {}).get(compound)
                if other is None:
                    continue
                voters = {s: v for s, v in
                          claims_by_pair.get((other, gene, ctx), {}).items()
                          if s != held}
            if not voters:
                continue
            up = sum(1 for v in voters.values() if v > 0)
            down = sum(1 for v in voters.values() if v < 0)
            if up == down:
                ties += 1
                continue
            predicted = 1 if up > down else -1
            scored += 1
            ok = predicted == sources[held]
            hits += ok
            per_compound[compound][0] += ok
            per_compound[compound][1] += 1
    return hits, scored, ties, per_compound


def bootstrap(per_compound, rng, n=BOOT):
    """Resample COMPOUNDS. Genes inside one signature are correlated."""
    compounds = sorted(per_compound)
    if len(compounds) < 2:
        return float("nan"), float("nan")
    draws = []
    for _ in range(n):
        h = t = 0
        for _ in compounds:
            c = compounds[rng.randrange(len(compounds))]
            h += per_compound[c][0]
            t += per_compound[c][1]
        if t:
            draws.append(h / t)
    if not draws:
        return float("nan"), float("nan")
    draws.sort()
    return draws[int(0.025 * len(draws))], draws[int(0.975 * len(draws))]


def self_test(rng):
    """Plant a known agreement rate and check the statistic recovers it.

    The scoring machinery must be exercised before any figure it produces is
    read, for the reason `D-046` gives in the other direction: an untested
    instrument returning a plausible number is indistinguishable from a
    measurement. `dr rank fit` earns its figures the same way, by recovering a
    known vector from synthetic rankings.

    Three properties, each a way the statistic could be wrong and look right:
      1. On claims built to agree at a planted rate, the held-out score
         recovers that rate (within sampling error).
      2. On the SAME claims the deranged null sits near chance, so a high
         score cannot be an artifact of the scoring loop.
      3. A DISAGREEMENT IS A MISS, NOT A DROP. With two sources, holding one
         out leaves one voter, so there is never a tie and the pair scores
         twice with zero hits. Writing this test the other way round -- as
         "a one-to-one disagreement leaves the denominator" -- is how the
         statistic would come to inflate itself, since dropping every
         disagreeing pair raises agreement by construction. A tie needs three
         sources with the two voters split, and only then predicts nothing.
    """
    ok = True
    GENES = [f"GENE{i}" for i in range(60)]
    COMPOUNDS = [f"drug{i}" for i in range(40)]

    for planted in (0.95, 0.80, 0.50):
        claims = {}
        for c in COMPOUNDS:
            for g in GENES:
                truth = rng.choice((1, -1))
                # Three sources; each repeats the truth with probability
                # `planted` and flips otherwise.
                srcs = {}
                for s_name in ("l1000", "rummageo", "pharmomics"):
                    srcs[s_name] = truth if rng.random() < planted else -truth
                claims[(c, g, "brain")] = srcs
        hits, scored, ties, per = held_out_score(claims, rng)
        rate = hits / scored if scored else float("nan")
        lo, hi = bootstrap(per, rng, n=200)
        nhits, nscored, _nties, _np = held_out_score(claims, rng, derange=True)
        nrate = nhits / nscored if nscored else float("nan")
        # With two voters the majority is only defined when they agree, so the
        # scored subset is enriched for agreement; the recovered rate is a
        # monotone function of `planted`, not `planted` itself. What must hold
        # is ordering and that the null does not move with it.
        print(f"  planted {planted:.2f}  recovered {rate:.3f} "
              f"[{lo:.3f}, {hi:.3f}]  null {nrate:.3f}  "
              f"scored {scored:,}  ties {ties:,}")
        if not (0.40 <= rate <= 1.0):
            print("    FAIL recovered rate outside [0.40, 1.0]")
            ok = False
        if abs(nrate - 0.5) > 0.08:
            print("    FAIL null is not near chance")
            ok = False

    # Property 3a: two sources that disagree score twice and hit never. If
    # this ever reports 0 scored, something has started discarding
    # disagreements and every agreement rate above is inflated.
    pair = {("d", "G", "brain"): {"a": 1, "b": -1}}
    hits, scored, ties, _per = held_out_score(pair, rng)
    print(f"  two sources disagreeing: hits {hits}, scored {scored}, ties {ties}")
    if (hits, scored, ties) != (0, 2, 0):
        print("    FAIL a disagreement must count against, not drop out")
        ok = False

    # Property 3b: two sources that agree score twice and hit twice.
    agree = {("d", "G", "brain"): {"a": 1, "b": 1}}
    hits, scored, ties, _per = held_out_score(agree, rng)
    print(f"  two sources agreeing:    hits {hits}, scored {scored}, ties {ties}")
    if (hits, scored, ties) != (2, 2, 0):
        print("    FAIL an agreement must score")
        ok = False

    # Property 3c: a tie needs three sources with the voters split, and then
    # predicts nothing at all.
    split = {("d", "G", "brain"): {"a": 1, "b": 1, "c": -1}}
    hits, scored, ties, _per = held_out_score(split, rng)
    print(f"  three sources, 2:1 split: hits {hits}, scored {scored}, ties {ties}")
    # Holding out `c` leaves a,b unanimous (+1) and predicts wrongly: 1 scored,
    # 0 hits. Holding out `a` or `b` leaves a 1:1 split: 2 ties, nothing scored.
    if (hits, scored, ties) != (0, 1, 2):
        print("    FAIL a split vote must predict nothing")
        ok = False

    # Monotonicity across planted rates, measured rather than assumed.
    rates = []
    for planted in (0.5, 0.7, 0.9):
        claims = {}
        for c in COMPOUNDS:
            for g in GENES:
                truth = rng.choice((1, -1))
                claims[(c, g, "brain")] = {
                    s: (truth if rng.random() < planted else -truth)
                    for s in ("l1000", "rummageo", "pharmomics")}
        h, n, _t, _p = held_out_score(claims, rng)
        rates.append(h / n)
    print(f"  monotonicity across planted 0.5/0.7/0.9: "
          + " < ".join(f"{r:.3f}" for r in rates))
    if not (rates[0] < rates[1] < rates[2]):
        print("    FAIL recovered rate is not monotone in the planted rate")
        ok = False

    print("  self-test PASSED" if ok else "  self-test FAILED")
    return ok


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--rummageo-meta")
    ap.add_argument("--rummageo-gmt")
    ap.add_argument("--l1000-sig-info")
    ap.add_argument("--l1000-level3")
    ap.add_argument("--pharmomics",
                    help="PharmOmics tissue signature export. Pre-registered "
                         "by `D-073`; without it there is NO VERDICT.")
    ap.add_argument("--tahoe", help="negative control, expected to FAIL")
    ap.add_argument("--drug-list")
    ap.add_argument("--arm", choices=["tissue-matched", "any-tissue"],
                    default="tissue-matched")
    ap.add_argument("--scratch")
    ap.add_argument("--seed", type=int, default=73)
    ap.add_argument("--self-test", action="store_true",
                    help="exercise the statistic on synthetic claims "
                         "with a planted agreement rate and exit")
    a = ap.parse_args()
    rng = random.Random(a.seed)

    if a.self_test:
        print("self-test: recovering a planted agreement rate\n")
        return 0 if self_test(rng) else 1

    print(f"`D-073` direction-agreement probe, arm: {a.arm}, seed {a.seed}")
    print(f"pass bar: agreement >= {PASS_AGREEMENT:.2f} over >= {MIN_PAIRS} "
          f"held-out pairs, clearing the {SINGLE_SOURCE_BASELINE:.3f} "
          f"single-source baseline, with the Tahoe arm failing\n")

    for flag, val in (("--rummageo-meta", a.rummageo_meta),
                      ("--l1000-sig-info", a.l1000_sig_info),
                      ("--drug-list", a.drug_list),
                      ("--scratch", a.scratch)):
        if not val:
            sys.exit(f"{flag} is required unless --self-test is given")
    os.makedirs(a.scratch, exist_ok=True)

    names = approved_names(a.drug_list)
    print(f"approved names + synonyms (>= 4 chars)   {len(names):>8,}")

    rg, rg_funnel = rummageo_claims(a.rummageo_meta, names)
    print("\nRummaGEO funnel")
    print(f"  GSE studies                            {rg_funnel['gse']:>8,}")
    print(f"  condition groups                       {rg_funnel['groups']:>8,}")
    print(f"  naming any approved name               {rg_funnel['named_any']:>8,}")
    print(f"  naming a perturbagen (vehicles etc out){rg_funnel['named_perturbagen']:>8,}")
    print(f"    in a brain context                   {rg_funnel['in_brain']:>8,}")
    print(f"    in a skeletal-muscle context         {rg_funnel['in_muscle']:>8,}")
    print(f"  dropped: no untreated group in study   {rg_funnel['no_control_group']:>8,}")
    print(f"  usable, with a contrast                {rg_funnel['with_control']:>8,}")
    print(f"    brain                                {rg_funnel['with_control_brain']:>8,}")
    print(f"    skeletal muscle                      {rg_funnel['with_control_muscle']:>8,}")

    l1000, l1_funnel = l1000_tissue_compounds(a.l1000_sig_info)
    print("\nL1000 funnel")
    print(f"  signatures                             {l1_funnel['signatures']:>8,}")
    print(f"  in NEU/NPC/SKB/SKL                     {l1_funnel['in_tissue_line']:>8,}")
    print(f"  not a compound treatment               {l1_funnel['not_a_compound_treatment']:>8,}")
    print(f"  compound treatments                    {l1_funnel['compound_treatment']:>8,}")
    print(f"  distinct (compound, line)              {len(l1000):>8,}")

    keep_all = a.arm == "any-tissue"
    rg_drugs = {d for (_gse, _idx, drugs, ctx, _n) in rg
                if keep_all or ctx
                for d in drugs}
    l1_drugs = {c for (c, _line, ctx) in l1000 if keep_all or ctx}
    shared = sorted(rg_drugs & l1_drugs)

    print(f"\nCOMPOUND OVERLAP ({a.arm})")
    print(f"  RummaGEO                               {len(rg_drugs):>8,}")
    print(f"  L1000                                  {len(l1_drugs):>8,}")
    print(f"  shared, the ceiling on any pair count  {len(shared):>8,}")
    if shared:
        with open(os.path.join(a.scratch, "shared_compounds.txt"), "w") as fh:
            fh.write("\n".join(shared) + "\n")
        print("  " + ", ".join(shared[:12])
              + (f", ... (+{len(shared)-12})" if len(shared) > 12 else ""))

    # `D-073` pre-registered three sources. Two is a different design, and it
    # is the design the human was offered and declined.
    missing = []
    if not a.pharmomics:
        missing.append("PharmOmics (--pharmomics)")
    if not a.rummageo_gmt:
        missing.append("RummaGEO per-gene directions (--rummageo-gmt)")
    if not a.l1000_level3:
        missing.append("L1000 per-gene fold change (--l1000-level3)")
    if not a.tahoe:
        missing.append("Tahoe-100M negative control (--tahoe)")

    print()
    if missing:
        print("NO VERDICT -- pre-registered input(s) absent:")
        for m in missing:
            print(f"  - {m}")
        print("\nThe compound overlap above is a real measurement and is the")
        print("ceiling on this probe's denominator: no (compound, gene) pair")
        print("can exist for a compound no two sources share. Everything")
        print("below the overlap line needs the inputs named above.")
        print(f"\nThe bar is {MIN_PAIRS} held-out pairs. Read the overlap as")
        print("compounds, not pairs -- one compound contributes many genes,")
        print("but genes inside a signature are correlated, so the bootstrap")
        print("resamples compounds and the compound count is what binds.")
        print("\nThis probe does NOT fall back to the sources it has. `D-073`")
        print("offered a two-source design and it was declined; substituting")
        print("one here would be choosing a design after seeing a blocker.")
        return 2

    sys.exit("unreachable: per-gene scoring is wired only once every "
             "pre-registered input above is present")


if __name__ == "__main__":
    raise SystemExit(main())
