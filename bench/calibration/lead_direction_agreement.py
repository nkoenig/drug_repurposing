"""THROWAWAY probe for `D-073`. Never writes to `.dr-cache` or to any report.

`D-073` pre-registered one go/no-go test before any data was pulled, and this
file is that test. It asks whether independent public sources agree on the
DIRECTION of a compound's effect on a gene, better than chance. If they do
not, a Lead is noise carrying citations, which is worse than the abstention
the system already produces.

THE TEST, as `D-073` fixed it and not as this file finds convenient:

  Unit        one (compound, gene) pair, in a context, that both sources state
              a direction for.
  Held out    one source is hidden and its sign predicted from the other.
              With two sources that is pairwise agreement -- the same quantity
              `D-066` measured within L1000 -- so no tie can occur and every
              disagreement counts as a miss. Dropping disagreements would
              raise agreement by construction.
  Null        the same procedure after deranging which compound each claim is
              paired with, inside its own context, so the prediction comes
              from a DIFFERENT compound. 0.5 is the wrong chance level:
              genes that move under one drug move under many.
  Interval    bootstrap over COMPOUNDS. Genes inside one signature are
              correlated, so a pair-level interval is too narrow.
  Rule        SIGN ONLY, no magnitude floor. The Lead tier asserts a direction
              and states magnitude unknown, so this measures what would ship,
              and it is the only rule here with no free parameter.

  PASS        agreement >= 0.80 over >= 100 pairs, clearing the 0.634
              single-source baseline, with the negative-control arm failing.
  NO DENOM    under 100 pairs this prints NO DENOMINATOR and decides nothing.
              `D-023`: a measurement too thin to show the effect is not a
              negative result.
  ARMS        1 tissue-matched. 2 any-tissue, pooling every context into one
              bucket. Both were named in `D-073` before any data existed;
              there is no third arm and this file must not grow one.

NO SIGNIFICANCE TEST DECIDES THIS. With a large denominator 0.53 against a
0.52 null is significant and useless, which is `D-033`'s substitution of a
statistic for an effect size. The null is a reference line, never a gate.

SOURCES. L1000 level 5 (`--l1000-gctx`, range-read) and RummaGEO
(`--rummageo-meta`, `--rummageo-gmt`). `D-073` was amended on 2026-11-19, in
writing and before any scored run, from three sources to two, after four
candidate third sources were retrieved and each failed on a different axis.
ChemPert is excluded for ingesting L1000 level 3, which would make "two
INDEPENDENT sources" unstatable.

INDEPENDENCE is checked at the source level by `--independence`: LINCS's own
GEO series must not appear in RummaGEO's metadata, or the two sources would
partly be one. It is NOT a per-claim check -- a RummaGEO claim names its GSE
and an L1000 claim does not, so no per-claim overlap is computable from these
two inputs. Earlier revisions of `D-073` described a per-claim check; it was
never implemented and the record is corrected.

TWO WARNINGS about what the counts mean, because both bite.

  A compound is matched by NAME, case-folded, whole-token, against US-approved
  names and synonyms. A LOWER BOUND, never a compound identity -- invariant 7
  is satisfied by `CompoundRef` in the pipeline and this is not the pipeline.
  Measured on RummaGEO: the commonest matches are DMSO (vehicle), doxycycline
  and tetracycline (tet induction), glutamine, insulin and selection
  antibiotics. `NOT_A_PERTURBAGEN` removes 3,208 of 5,930 matching groups, so
  an unfiltered count overstates the drug slice by 2.2x.

  A context is matched by TOKEN against GEO free text, which is not a
  vocabulary -- exactly why invariant 6 forbids this outside a probe. A lower
  bound on the slice and an unreliable guide to any single study.

MEASURED, not assumed: in a RummaGEO set `GSE-A-vs-B-human up`, `up` means
higher in the SECOND group, B. Settled by positive control -- glucocorticoid
comparisons scored for FKBP5, TSC22D3, PER1, KLF15, DDIT4 and ZBTB16 came out
645 to 34. The naive reading inverts every claim and reports anti-agreement,
which looks like a finding about the world.

Reproduce (venv needs duckdb, fsspec, h5py, numpy, requests):

  P=$VENV/bin/python; S=bench/calibration/lead_direction_agreement.py
  $P -I $S --self-test                      # no data, no network
  $P -I $S --rummageo-meta $D/human-gse-processed-meta.json \\
           --rummageo-gmt  $D/human-geo-auto.gmt.gz \\
           --compoundinfo  $D/compoundinfo_beta.txt \\
           --geneinfo      $D/geneinfo_beta.txt \\
           --drug-list     data/benchmark/matrix/drug-list.parquet \\
           --scratch $SCRATCH/arm1 --arm tissue-matched \\
           --positive-control --independence
  # arm 2 needs the larger signature budget, and the value is part of the run:
  $P -I $S ... --scratch $SCRATCH/arm2 --arm any-tissue \\
           --positive-control --independence --max-signatures 20000
"""
import argparse
import gzip
import json
import os
import random
import re
import sys
from collections import Counter, defaultdict

# `D-073`'s pre-registered thresholds. Changing a value here changes the
# pre-registration, so it needs the decision record edited first.
MIN_PAIRS = 100
PASS_AGREEMENT = 0.80
SINGLE_SOURCE_BASELINE = 0.634
BOOT = 1000
NULL_PERMUTATIONS = 200

# NOT pre-registered: the cut below which the positive control is declared
# failed. It gates whether this file's own output may be quoted, not whether
# the probe passes, and it is named here rather than buried in a comparison.
CONTROL_FLOOR = 0.58

LEVEL5_URL = ("https://s3.amazonaws.com/macchiato.clue.io/builds/LINCS2020/"
              "level5/level5_beta_trt_cp_n720216x12328.gctx")

# LINCS's own GEO series. If any appears in RummaGEO, the sources are not
# independent and `--independence` says so.
LINCS_SERIES = ("GSE92742", "GSE70138", "GSE106127")

# L1000's non-cancer neural and muscle lines and their documented
# derivatives, as an EXACT-MATCH set. `SKBR3` and `SKLU1` are a breast and a
# lung tumour line, so a prefix test on `SKB` or `SKL` folds tumour lines into
# the muscle set -- invariant 6's ban on substring matching, with a price.
# Extending this list is routine; comparing by substring is a correctness bug.
L1000_TISSUE_LINES = {
    "NEU": "brain", "MNEU.E": "brain",
    "NPC": "brain", "NPC.CAS9": "brain", "NPC.TAK": "brain",
    "NPC.141": "brain", "NPC.170": "brain", "NPC.177": "brain",
    "NPC.179": "brain", "NPC.215": "brain", "NPC.8330": "brain",
    "FIBRNPC": "brain",
    "SKB": "muscle", "SKB.141": "muscle",
    "SKL": "muscle", "SKL.C": "muscle",
}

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
SET_NAME = re.compile(r"^(?P<gses>GSE[0-9,GSE]*)-(?P<a>\d+)-vs-(?P<b>\d+)-human$")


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
            # Under four characters a "name" matches inside unrelated words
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


def read_meta(path):
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


def study_key(meta, gses):
    """Which metadata key a GMT set's accession field refers to.

    MEASURED: 3,963 of 16,920 metadata keys contain a comma and are keyed by
    the FULL joined string. Of 45,353 comma-joined GMT sets, all 45,353
    resolve under the full key and only 103 under the first accession -- and
    those 103 resolve to a DIFFERENT study's group indices, so taking the
    first accession is not merely lossy, it silently mismatches. An earlier
    revision of this file keyed on the first accession and discarded 45,250
    sets (25.3%) as unresolvable.
    """
    if gses in meta:
        return gses
    first = gses.split(",")[0]
    return first if first in meta else None


# ---------------------------------------------------------------------------
# Per-gene direction readers. Both sources are reduced to the SAME shape --
# (compound, gene, context) -> sign -- and reduced the same way, by majority
# sign across that source's own claims with ties dropped. Reducing them
# differently would make a disagreement between sources indistinguishable from
# a difference in how we collapsed them.
# ---------------------------------------------------------------------------

def rummageo_directions(meta, gmt_path, names, keep_all, limit_to=None):
    """(compound, gene, context) -> sign, from RummaGEO comparisons.

    A comparison contributes only when exactly one of its groups names a
    perturbagen and the other names none. Without that contrast there is no
    direction, only two levels, and scoring it would read a level as a change.
    """
    single = {n for n in names if " " not in n}
    multi = sorted((n for n in names if " " in n), key=len, reverse=True)

    side = {}
    for gse, study in meta.items():
        for idx, title in (study.get("titles") or {}).items():
            toks = set(TOKEN.findall(title))
            found = (toks & single) | {m for m in multi if m in title}
            side[(gse, idx)] = (tuple(sorted(found - NOT_A_PERTURBAGEN)),
                                context_of(toks))

    raw = defaultdict(Counter)
    gses_used = set()
    funnel = Counter()
    with gzip.open(gmt_path, "rt", encoding="utf-8", errors="replace") as fh:
        for line in fh:
            tab = line.find("\t")
            if tab < 0:
                continue
            name = line[:tab]
            if not (name.endswith(" up") or name.endswith(" dn")):
                continue
            funnel["sets"] += 1
            m = SET_NAME.match(name[:-3])
            if not m:
                funnel["unparsed_name"] += 1
                continue
            key = study_key(meta, m.group("gses"))
            if key is None:
                funnel["study_not_in_metadata"] += 1
                continue
            a, b = m.group("a"), m.group("b")
            sa, sb = side.get((key, a)), side.get((key, b))
            if sa is None or sb is None:
                funnel["group_not_in_study"] += 1
                continue
            (da, ca), (db, cb) = sa, sb
            if bool(da) == bool(db):
                funnel["no_clean_contrast"] += 1
                continue
            drug_is_b = bool(db)
            drugs = db if drug_is_b else da
            ctx = (cb if drug_is_b else ca) or (ca or cb)
            if not keep_all and not ctx:
                funnel["out_of_context"] += 1
                continue
            bucket = "any" if keep_all else ctx
            funnel["usable_sets"] += 1
            # `up` is higher in the second group; the claim wanted is "higher
            # on the drug side", so the sign flips when the drug is group A.
            set_is_drug_side = (name.endswith(" up")) == drug_is_b
            sign = 1 if set_is_drug_side else -1
            genes = line[tab + 1:].rstrip("\n").split("\t")
            for d in drugs:
                if limit_to is not None and d not in limit_to:
                    continue
                gses_used.add(key)
                for g in genes:
                    if g:
                        raw[(d, g, bucket)][sign] += 1
                        funnel["gene_claims"] += 1

    out = {}
    for k, c in raw.items():
        if c[1] == c[-1]:
            funnel["collapsed_tie"] += 1
            continue
        out[k] = 1 if c[1] > c[-1] else -1
    funnel["pairs"] = len(out)
    return out, funnel, gses_used


class Gctx:
    """Range reads into an uncompressed, unchunked GCTX matrix on S3.

    Same construction as `l1000_level3_fold_change.py`: one row is
    `genes * itemsize` bytes at a fixed offset, so a few hundred signatures
    cost megabytes against a 35 GB file. The guards are load-bearing -- a
    chunked or compressed matrix makes the arithmetic silently wrong rather
    than failing, which is `D-038`'s shape.
    """

    def __init__(self, url):
        import fsspec
        import h5py
        import numpy as np

        self.np = np
        self.url = url
        fh = fsspec.filesystem("http").open(url, mode="rb",
                                            block_size=1 << 20,
                                            cache_type="blockcache")
        h = h5py.File(fh, "r")
        m = h["0/DATA/0/matrix"]
        if m.chunks is not None or m.compression is not None:
            sys.exit(f"{url}: matrix is chunked or compressed; the byte "
                     f"arithmetic here would be wrong, not merely slow")
        self.rows, self.genes = m.shape
        self.dtype = m.dtype
        self.itemsize = m.dtype.itemsize
        self.offset = m.id.get_offset()
        self.col_ids = [x.decode() for x in h["0/META/COL/id"][:]]
        self.row_ids = [x.decode() for x in h["0/META/ROW/id"][:]]

    def _range(self, first, last):
        import requests

        a = self.offset + first * self.genes * self.itemsize
        b = self.offset + (last + 1) * self.genes * self.itemsize - 1
        for _ in range(4):
            r = requests.get(self.url, headers={"Range": f"bytes={a}-{b}"},
                             timeout=600)
            if r.status_code == 206 and len(r.content) == b - a + 1:
                return self.np.frombuffer(r.content, dtype=self.dtype).reshape(
                    last - first + 1, self.genes)
        sys.exit(f"{self.url}: range {a}-{b} did not return 206 with "
                 f"{b - a + 1} bytes after 4 attempts")

    def read_many(self, indices, cache, gap=4, threads=8):
        """Fetch rows, merging near-contiguous ones into one request each.

        Rows are cached individually, so a killed run resumes. The cache is
        keyed on column index alone, so it is only valid for ONE matrix: the
        directory records which URL filled it and refuses a different one.
        """
        import concurrent.futures as cf

        os.makedirs(cache, exist_ok=True)
        stamp = os.path.join(cache, "SOURCE_URL")
        if os.path.exists(stamp):
            was = open(stamp, encoding="utf-8").read().strip()
            if was != self.url:
                sys.exit(f"{cache} holds rows from {was}, not {self.url}. "
                         f"Row caches are keyed on column index alone, so "
                         f"mixing matrices would serve the wrong genes "
                         f"silently. Use a fresh --scratch.")
        else:
            with open(stamp, "w", encoding="utf-8") as fh:
                fh.write(self.url + "\n")

        todo = sorted(i for i in indices
                      if not os.path.exists(os.path.join(cache, f"{i}.npy")))
        if not todo:
            return 0
        runs, start, prev = [], todo[0], todo[0]
        for i in todo[1:]:
            if i - prev > gap + 1:
                runs.append((start, prev))
                start = i
            prev = i
        runs.append((start, prev))
        wanted = set(todo)

        def one(run):
            first, last = run
            block = self._range(first, last)
            n = 0
            for off in range(last - first + 1):
                idx = first + off
                if idx in wanted:
                    path = os.path.join(cache, f"{idx}.npy")
                    self.np.save(path + ".part.npy", block[off])
                    os.replace(path + ".part.npy", path)
                    n += 1
            return n

        got = 0
        with cf.ThreadPoolExecutor(threads) as ex:
            for n in ex.map(one, runs):
                got += n
        return got


def l1000_index(g, compoundinfo, geneinfo, keep_all):
    """Signature rows in scope, their compound and context, and gene symbols.

    One source of truth for both the compound universe and the directions.
    An earlier revision took the universe from GSE92742's `sig_info` (2017)
    while reading directions from the LINCS2020 beta, so the two disagreed --
    `SKL` has no compound treatment in GSE92742 and 1,053 in the beta -- and
    the universe was tissue-gated even in the any-tissue arm.
    """
    brd = {}
    with open(compoundinfo, encoding="utf-8", errors="replace") as fh:
        head = fh.readline().rstrip("\n").split("\t")
        i_id, i_name = head.index("pert_id"), head.index("cmap_name")
        for line in fh:
            f = line.rstrip("\n").split("\t")
            if len(f) > max(i_id, i_name) and f[i_name]:
                brd[f[i_id]] = f[i_name].strip().lower()
    sym = {}
    with open(geneinfo, encoding="utf-8", errors="replace") as fh:
        head = fh.readline().rstrip("\n").split("\t")
        i_g, i_s = head.index("gene_id"), head.index("gene_symbol")
        for line in fh:
            f = line.rstrip("\n").split("\t")
            if len(f) > max(i_g, i_s):
                sym[f[i_g]] = f[i_s]

    funnel = Counter({"signatures": len(g.col_ids)})
    rows = []
    for n, cid in enumerate(g.col_ids):
        parts = cid.split(":")
        if len(parts) < 2:
            continue
        plate = parts[0].split("_")
        if len(plate) < 2:
            continue
        ctx = L1000_TISSUE_LINES.get(plate[1])
        if ctx is not None:
            funnel["in_a_tissue_line"] += 1
        if not keep_all and ctx is None:
            continue
        funnel["in_scope"] += 1
        # Level-5 column ids carry the full batch id,
        # `BRD-A01960364-001-01-9`, while `compoundinfo_beta.txt` keys on the
        # trimmed `BRD-A01960364`. Joining untrimmed resolved a name for
        # 1,446 of 13,875 in-scope signatures and left ONE usable, which looks
        # exactly like a tissue L1000 never profiled -- `D-046`'s shape.
        pert = "-".join(parts[1].split("-")[:2])
        name = brd.get(pert) or brd.get(parts[1])
        if not name:
            funnel["pert_without_a_name"] += 1
            continue
        funnel["pert_named"] += 1
        rows.append((n, name, "any" if keep_all else ctx))
    symbols = [sym.get(r) for r in g.row_ids]
    funnel["genes_without_a_symbol"] = sum(1 for s in symbols if not s)
    return rows, symbols, funnel


def l1000_directions(g, rows, symbols, scratch, limit_to, max_signatures):
    """(compound, gene, context) -> sign, from level-5 moderated z-scores.

    A sign, never a magnitude. `D-033` is the standing rule: a z is not an
    effect size. Its SIGN is a direction, which is all `D-073` asks.
    """
    wanted = [r for r in rows if limit_to is None or r[1] in limit_to]
    if len(wanted) > max_signatures:
        sys.exit(f"{len(wanted)} signatures exceeds --max-signatures "
                 f"{max_signatures}; raise it deliberately rather than "
                 f"silently sampling, which would make the run "
                 f"unreproducible")
    cache = os.path.join(scratch, "l1000_rows")
    g.read_many([n for n, _, _ in wanted], cache)
    funnel = Counter({"signatures_used": len(wanted)})
    raw = defaultdict(Counter)
    for n, name, ctx in wanted:
        row = g.np.load(os.path.join(cache, f"{n}.npy"))
        for s, z in zip(symbols, row):
            if not s or z == 0.0:
                continue
            raw[(name, s, ctx)][1 if z > 0 else -1] += 1
            funnel["gene_claims"] += 1
    out = {}
    for k, c in raw.items():
        if c[1] == c[-1]:
            funnel["collapsed_tie"] += 1
            continue
        out[k] = 1 if c[1] > c[-1] else -1
    funnel["pairs"] = len(out)
    return out, funnel


def l1000_split_control(g, rows, symbols, scratch, limit_to, max_signatures,
                        rng, plate_disjoint=True):
    """POSITIVE CONTROL: L1000 against itself, on this file's scoring path.

    `CLAUDE.md`: a zero from an untested retrieval is indistinguishable from a
    zero about the world, so run a positive control on the same code path
    before believing one. A cross-source rate near chance has two causes --
    the sources disagree, or this loop is broken -- and the NEGATIVE control
    cannot separate them, because when every arm fails a failing control says
    nothing.

    `plate_disjoint` splits a compound's signatures by plate rather than by
    index parity, so the two halves share no plate and plate or batch
    concordance cannot contribute. Parity splitting is available for
    comparison because an adversarial review reported it inflating the result;
    this file measures both rather than asserting either.

    It is a control, not an arm: it enters no verdict and changes no
    threshold. Its scope follows the arm, so the tissue-matched arm's control
    covers only tissue lines -- report it with its arm.
    """
    wanted = [r for r in rows if limit_to is None or r[1] in limit_to]
    if len(wanted) > max_signatures:
        sys.exit(f"control: {len(wanted)} signatures exceeds "
                 f"--max-signatures {max_signatures}")
    cache = os.path.join(scratch, "l1000_rows")
    g.read_many([n for n, _, _ in wanted], cache)

    groups = defaultdict(list)
    for n, name, ctx in wanted:
        groups[(name, ctx)].append((n, g.col_ids[n].split(":")[0]))

    halves = {"a": defaultdict(Counter), "b": defaultdict(Counter)}
    used = 0
    for (name, ctx), items in groups.items():
        if len(items) < 2:
            continue
        if plate_disjoint:
            plates = sorted({p for _n, p in items})
            if len(plates) < 2:
                continue
            order = list(plates)
            rng.shuffle(order)
            which = {p: ("a" if i % 2 == 0 else "b")
                     for i, p in enumerate(order)}
            assign = {n: which[p] for n, p in items}
        else:
            assign = {n: ("a" if i % 2 == 0 else "b")
                      for i, (n, _p) in enumerate(sorted(items))}
        if len({*assign.values()}) < 2:
            continue
        used += 1
        for n, _p in items:
            row = g.np.load(os.path.join(cache, f"{n}.npy"))
            for s, z in zip(symbols, row):
                if not s or z == 0.0:
                    continue
                halves[assign[n]][(name, s, ctx)][1 if z > 0 else -1] += 1

    def collapse(d):
        return {k: (1 if c[1] > c[-1] else -1)
                for k, c in d.items() if c[1] != c[-1]}

    A, B = collapse(halves["a"]), collapse(halves["b"])
    claims = {k: {"half_a": A[k], "half_b": B[k]} for k in set(A) & set(B)}
    return claims, used, len(groups)


def agreement(claims):
    """Pairwise same-sign rate, with per-compound tallies for the bootstrap.

    With two sources, holding each out in turn evaluates the SAME comparison
    twice -- `predicted == held` is `A == B` either way -- so an earlier
    revision reported `scored` as twice the effective sample size and a
    Wilson interval a factor of sqrt(2) too narrow. The unit here is the pair.
    """
    hits = 0
    per_compound = defaultdict(lambda: [0, 0])
    for (compound, _gene, _ctx), sources in claims.items():
        vals = list(sources.values())
        if len(vals) != 2:
            continue
        ok = vals[0] == vals[1]
        hits += ok
        per_compound[compound][0] += ok
        per_compound[compound][1] += 1
    return hits, len(claims), per_compound


def null_agreement(claims, rng, permutations=NULL_PERMUTATIONS):
    """Agreement after deranging which compound each claim is compared to.

    An earlier revision used ONE fixed cyclic shift of the sorted compound
    list and never touched `rng`, so the null had no interval and arm 2's
    single draw sat at the 26th percentile of the random distribution -- in
    the flattering direction. This averages over `permutations` random
    derangements and reports the spread.
    """
    by_ctx = defaultdict(list)
    for key in claims:
        by_ctx[key[2]].append(key)
    rates = []
    for _ in range(permutations):
        hits = scored = 0
        for ctx, keys in by_ctx.items():
            compounds = sorted({k[0] for k in keys})
            if len(compounds) < 2:
                continue
            shuffled = list(compounds)
            for _try in range(32):
                rng.shuffle(shuffled)
                if all(a != b for a, b in zip(compounds, shuffled)):
                    break
            else:
                continue
            swap = dict(zip(compounds, shuffled))
            for compound, gene, c in keys:
                other = swap[compound]
                partner = claims.get((other, gene, c))
                if not partner:
                    continue
                mine = list(claims[(compound, gene, c)].values())
                theirs = list(partner.values())
                scored += 1
                hits += mine[0] == theirs[-1]
        if scored:
            rates.append(hits / scored)
    if not rates:
        return float("nan"), float("nan"), float("nan"), 0
    rates.sort()
    mean = sum(rates) / len(rates)
    return (mean, rates[int(0.025 * len(rates))],
            rates[int(0.975 * len(rates))], len(rates))


def bootstrap(per_compound, rng, n=BOOT):
    """Resample COMPOUNDS. Genes inside one signature are correlated.

    The gene axis is a crossed cluster and is NOT resampled, so this interval
    is a little narrower than a two-way one. With few compounds it is coarse
    whatever it resamples, which is why the compound count prints beside it.
    """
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

    The machinery must be exercised before any figure it produces is read,
    for `D-046`'s reason in the other direction: an untested instrument
    returning a plausible number is indistinguishable from a measurement.

    Properties, each a way this could be wrong and look right:
      1. recovered rate tracks the planted rate;
      2. the derangement null stays near chance whatever is planted, so a
         high score cannot come from the scoring loop;
      3. A DISAGREEMENT IS A MISS, NOT A DROP. Writing this the other way --
         "a disagreement leaves the denominator" -- is how the statistic
         would inflate itself, since dropping disagreements raises agreement
         by construction.
    """
    ok = True
    genes = [f"GENE{i}" for i in range(60)]
    compounds = [f"drug{i}" for i in range(40)]
    rates = []
    for planted in (0.95, 0.80, 0.50):
        claims = {}
        for c in compounds:
            for g in genes:
                truth = rng.choice((1, -1))
                claims[(c, g, "brain")] = {
                    s: (truth if rng.random() < planted else -truth)
                    for s in ("l1000", "rummageo")}
        hits, n, per = agreement(claims)
        rate = hits / n
        rates.append(rate)
        lo, hi = bootstrap(per, rng, n=200)
        nmean, nlo, nhi, ndraw = null_agreement(claims, rng, permutations=25)
        print(f"  planted {planted:.2f}  recovered {rate:.3f} "
              f"[{lo:.3f}, {hi:.3f}]  null {nmean:.3f} "
              f"[{nlo:.3f}, {nhi:.3f}] over {ndraw} draws  pairs {n:,}")
        if abs(nmean - 0.5) > 0.08:
            print("    FAIL null is not near chance")
            ok = False
    if not (rates[0] > rates[1] > rates[2]):
        print("    FAIL recovered rate is not monotone in the planted rate")
        ok = False

    pair = {("d", "G", "brain"): {"a": 1, "b": -1}}
    h, n, _ = agreement(pair)
    print(f"  two sources disagreeing: hits {h}, pairs {n}")
    if (h, n) != (0, 1):
        print("    FAIL a disagreement must count against, not drop out")
        ok = False
    same = {("d", "G", "brain"): {"a": 1, "b": 1}}
    h, n, _ = agreement(same)
    print(f"  two sources agreeing:    hits {h}, pairs {n}")
    if (h, n) != (1, 1):
        print("    FAIL an agreement must score")
        ok = False
    print("  self-test PASSED" if ok else "  self-test FAILED")
    return ok


def report(label, claims, rng, note=""):
    hits, pairs, per = agreement(claims)
    rate, wlo, whi = wilson(hits, pairs)
    blo, bhi = bootstrap(per, rng)
    nmean, nlo, nhi, ndraw = null_agreement(claims, rng)
    print(f"\n{label}{note}")
    print(f"  pairs (the unit)                {pairs:>10,}")
    print(f"  same-sign agreement             {rate:>10.4f}")
    print(f"    Wilson 95% over pairs         [{wlo:.4f}, {whi:.4f}]")
    print(f"    bootstrap 95% over COMPOUNDS  [{blo:.4f}, {bhi:.4f}]"
          f"   n={len(per)}")
    print(f"  derangement null, {ndraw} draws   {nmean:>10.4f}  "
          f"[{nlo:.4f}, {nhi:.4f}]")
    return rate, blo, bhi, len(per), nmean


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--rummageo-meta")
    ap.add_argument("--rummageo-gmt")
    ap.add_argument("--compoundinfo", help="LINCS compoundinfo_beta.txt")
    ap.add_argument("--geneinfo", help="LINCS geneinfo_beta.txt")
    ap.add_argument("--drug-list")
    ap.add_argument("--scratch")
    ap.add_argument("--l1000-gctx", default=LEVEL5_URL)
    ap.add_argument("--arm", choices=["tissue-matched", "any-tissue"],
                    default="tissue-matched")
    ap.add_argument("--tahoe", help="negative control, expected to FAIL")
    ap.add_argument("--pharmomics", help=argparse.SUPPRESS)
    ap.add_argument("--max-signatures", type=int, default=4000)
    ap.add_argument("--positive-control", action="store_true")
    ap.add_argument("--control-parity-split", action="store_true",
                    help="split the control by index parity instead of by "
                         "plate; reported for comparison, not for quoting")
    ap.add_argument("--independence", action="store_true",
                    help="check that LINCS's GEO series are absent from "
                         "RummaGEO")
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--seed", type=int, default=73)
    a = ap.parse_args()
    rng = random.Random(a.seed)

    if a.self_test:
        print("self-test: recovering a planted agreement rate\n")
        return 0 if self_test(rng) else 1

    if a.pharmomics:
        sys.exit("--pharmomics: `D-073` was amended to a two-source design. "
                 "Adding a third source back is a pre-registration change "
                 "and belongs in `docs/decisions.md` first.")
    for flag, val in (("--rummageo-meta", a.rummageo_meta),
                      ("--rummageo-gmt", a.rummageo_gmt),
                      ("--compoundinfo", a.compoundinfo),
                      ("--geneinfo", a.geneinfo),
                      ("--drug-list", a.drug_list),
                      ("--scratch", a.scratch)):
        if not val:
            sys.exit(f"{flag} is required unless --self-test is given")
    os.makedirs(a.scratch, exist_ok=True)
    keep_all = a.arm == "any-tissue"

    print(f"`D-073` direction-agreement probe -- arm: {a.arm}, seed {a.seed}")
    print(f"pass: agreement >= {PASS_AGREEMENT:.2f} over >= {MIN_PAIRS} "
          f"pairs, clearing the {SINGLE_SOURCE_BASELINE:.3f} baseline, with "
          f"the negative control failing")

    names = approved_names(a.drug_list)
    meta = read_meta(a.rummageo_meta)
    print(f"\napproved names + synonyms          {len(names):>10,}")

    if a.independence:
        print("\nINDEPENDENCE (source level, not per claim)")
        for s in LINCS_SERIES:
            hit = [k for k in meta if s in k]
            print(f"  {s} in RummaGEO metadata: "
                  f"{'YES -- NOT INDEPENDENT' if hit else 'no'}")
        print("  A RummaGEO claim names its GSE and an L1000 claim does not,")
        print("  so no per-claim overlap is computable from these inputs.")

    import importlib
    importlib.invalidate_caches()
    g = Gctx(a.l1000_gctx)
    rows, symbols, l1_funnel = l1000_index(g, a.compoundinfo, a.geneinfo,
                                           keep_all)
    print(f"\nL1000 index ({a.arm})")
    for k in ("signatures", "in_a_tissue_line", "in_scope",
              "pert_without_a_name", "pert_named", "genes_without_a_symbol"):
        print(f"  {k:28} {l1_funnel[k]:>10,}")

    l1_universe = {n for _i, n, _c in rows}
    rg_all, rg_funnel, _g = rummageo_directions(meta, a.rummageo_gmt, names,
                                                keep_all)
    rg_universe = {k[0] for k in rg_all}
    shared = sorted(l1_universe & rg_universe)
    print(f"\nCOMPOUND OVERLAP ({a.arm}) -- the ceiling on any pair count")
    print(f"  L1000                            {len(l1_universe):>10,}")
    print(f"  RummaGEO, with a usable contrast {len(rg_universe):>10,}")
    print(f"  shared                           {len(shared):>10,}")
    if shared:
        with open(os.path.join(a.scratch, "shared_compounds.txt"), "w") as fh:
            fh.write("\n".join(shared) + "\n")

    print("\nRummaGEO funnel")
    for k in ("sets", "unparsed_name", "study_not_in_metadata",
              "group_not_in_study", "no_clean_contrast", "out_of_context",
              "usable_sets", "gene_claims", "collapsed_tie", "pairs"):
        print(f"  {k:28} {rg_funnel[k]:>10,}")

    limit = set(shared)
    rgd = {k: v for k, v in rg_all.items() if k[0] in limit}
    l1d, l1_dir = l1000_directions(g, rows, symbols, a.scratch, limit,
                                   a.max_signatures)
    print("\nL1000 directions")
    for k in ("signatures_used", "gene_claims", "collapsed_tie", "pairs"):
        print(f"  {k:28} {l1_dir[k]:>10,}")
    print(f"  RummaGEO pairs on shared drugs   {len(rgd):>10,}")

    claims = {k: {"rummageo": rgd[k], "l1000": l1d[k]}
              for k in set(rgd) & set(l1d)}
    print(f"\nJOINED")
    print(f"  pairs both sources speak to      {len(claims):>10,}")
    print(f"  compounds behind them            "
          f"{len({k[0] for k in claims}):>10,}")
    print(f"  genes behind them                "
          f"{len({k[1] for k in claims}):>10,}")
    lost = len(shared) - len({k[0] for k in claims})
    if lost:
        print(f"  shared compounds contributing no pair    {lost:>10,}")

    if len(claims) < MIN_PAIRS:
        print(f"\nNO DENOMINATOR -- {len(claims)} pairs is under the "
              f"pre-registered floor of {MIN_PAIRS}.")
        print("This decides nothing. It is not a fail and must not be "
              "written up as one (`D-023`).")
        return 3

    rate, blo, bhi, ncomp, nmean = report(f"AGREEMENT ({a.arm})", claims, rng)
    print(f"  `D-066` single-source baseline  "
          f"{SINGLE_SOURCE_BASELINE:>10.4f}  <- level 3, NEU only, genes "
          f"moving >= 2-fold:")
    print(f"     a DIFFERENT measurement from this one (level 5, all genes, "
          f"all lines in scope).")
    print(f"     Treat it as a reference point, not a calibration.")

    if blo < PASS_AGREEMENT <= bhi:
        print(f"\n  NOTE: the compound interval straddles the "
              f"{PASS_AGREEMENT:.2f} bar on {ncomp} compounds. `D-073`'s "
              f"floor is in PAIRS\n  while the binding resource is "
              f"COMPOUNDS; the point estimate is the criterion.")

    control_ok = None
    if a.positive_control:
        pc, used, total = l1000_split_control(
            g, rows, symbols, a.scratch, limit, a.max_signatures, rng,
            plate_disjoint=not a.control_parity_split)
        split = "index parity" if a.control_parity_split else "plate-disjoint"
        if pc:
            crate, _lo, _hi, _n, _nm = report(
                f"POSITIVE CONTROL -- L1000 vs itself, {split}", pc, rng,
                note=f"\n  ({used} of {total} (compound, context) groups, "
                     f"same arm scope as above)")
            control_ok = crate >= CONTROL_FLOOR
            if not control_ok:
                print(f"\n  CONTROL FAILED (< {CONTROL_FLOOR}): L1000 does "
                      f"not agree with itself on this path, so the\n  "
                      f"cross-source figure is uninterpretable and must not "
                      f"be quoted.")
            else:
                print(f"\n  control passed (>= {CONTROL_FLOOR}, a bar this "
                      f"file sets and `D-073` does not): the loop\n  recovers "
                      f"single-source agreement, so a low cross-source figure "
                      f"is about the sources.")
        else:
            print("\nPOSITIVE CONTROL: no group had two splittable halves.")

    if a.tahoe:
        print("\nNEGATIVE CONTROL (Tahoe-100M): not implemented.")

    print()
    cleared_bar = rate >= PASS_AGREEMENT
    cleared_base = rate > SINGLE_SOURCE_BASELINE
    print(f"  agreement >= {PASS_AGREEMENT:.2f}            "
          f"{'YES' if cleared_bar else 'NO'}")
    print(f"  clears {SINGLE_SOURCE_BASELINE:.3f}                 "
          f"{'YES' if cleared_base else 'NO'}")
    print(f"  positive control               "
          f"{'passed' if control_ok else 'FAILED' if control_ok is False else 'not run'}")
    print(f"  negative control fails        "
          f"{'not run' if not a.tahoe else 'not implemented'}")

    # A GO is a conjunction, so a missed bar settles NO-GO and the negative
    # control cannot change it. The asymmetry is deliberate: the negative
    # control exists to stop a PASS being believed, not a FAIL being reported.
    # This rule was written into `D-073`'s Decision 4 before any run, and the
    # code was brought into line with it 40 seconds AFTER arm 1's first
    # figure -- see that record's disclosure.
    if not (cleared_bar and cleared_base):
        print("\nVERDICT: NO-GO")
        print(f"  {rate:.4f} against a {nmean:.4f} null over {ncomp} "
              f"compounds. A GO needs the bar AND the")
        print(f"  baseline AND a failing negative control; the bar is missed, "
              f"so the negative")
        print(f"  control cannot change this. A POSITIVE control is what makes "
              f"it believable.")
        if control_ok is False:
            print("  But this run's positive control FAILED, so do not quote "
                  "the figure at all.")
        return 1
    if control_ok is not True or not a.tahoe:
        print("\nNO VERDICT -- the bar and baseline are cleared but a control "
              "is missing.")
        return 4
    print("\nVERDICT: GO")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
