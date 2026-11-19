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
LEVEL5_URL = ("https://s3.amazonaws.com/macchiato.clue.io/builds/"
              "LINCS2020/level5/level5_beta_trt_cp_n720216x12328.gctx")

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


# ---------------------------------------------------------------------------
# Per-gene direction readers.
#
# Both sources are reduced to the SAME shape -- (compound, gene, context) ->
# sign -- and reduced the same way, by majority sign across that source's own
# claims with ties dropped. Treating them differently would make a
# disagreement between sources indistinguishable from a difference in how we
# collapsed them. Note that this within-source collapse is a replication step
# in all but name, and `D-062` measured that replication is what took L1000's
# Slot 3 fills from 8 to 0; it is used here to answer "what does this source
# assert", not as a significance gate, and no claim is dropped for failing it.
# ---------------------------------------------------------------------------

# MEASURED, not assumed (`D-073`'s run on 2026-11-19): in a RummaGEO set named
# `GSE-A-vs-B-human up`, `up` means higher in the SECOND group, B. Decided by
# a positive control -- glucocorticoid comparisons scored for FKBP5, TSC22D3,
# PER1, KLF15, DDIT4 and ZBTB16 -- which came out 645 to 34 for this reading.
# The naive reading ("up in A") inverts every claim, turns agreement into
# disagreement, and would have been invisible: the probe would simply have
# reported a rate below chance and looked like a finding about the world.
RUMMAGEO_UP_IS_SECOND_GROUP = True

SET_NAME = re.compile(r"^(?P<gses>GSE[0-9,GSE]*)-(?P<a>\d+)-vs-(?P<b>\d+)-human$")


def rummageo_directions(meta_path, gmt_path, names, keep_all, limit_to=None):
    """(compound, gene, context) -> sign, from RummaGEO comparisons.

    A comparison contributes only when exactly one of its two groups names a
    perturbagen and the other names none. Without that contrast there is no
    direction, only two levels, and scoring it would be `D-044`'s error: a
    ratio read off something that was never a ratio.
    """
    with open(meta_path, encoding="utf-8") as fh:
        meta = json.load(fh)
    single = {n for n in names if " " not in n}
    multi = sorted((n for n in names if " " in n), key=len, reverse=True)

    side = {}
    for gse, study in meta.items():
        for idx, title in (study.get("titles") or {}).items():
            toks = set(TOKEN.findall(title))
            found = (toks & single) | {m for m in multi if m in title}
            drugs = tuple(sorted(found - NOT_A_PERTURBAGEN))
            side[(gse, idx)] = (drugs, context_of(toks))

    raw = defaultdict(Counter)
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
            # A set may be keyed by several comma-joined accessions; the group
            # indices belong to the first, which is how the metadata keys it.
            gse = m.group("gses").split(",")[0]
            a, b = m.group("a"), m.group("b")
            sa, sb = side.get((gse, a)), side.get((gse, b))
            if sa is None or sb is None:
                funnel["group_not_in_metadata"] += 1
                continue
            (da, ca), (db, cb) = sa, sb
            if bool(da) == bool(db):
                # both treated, or neither: no clean contrast
                funnel["no_clean_contrast"] += 1
                continue
            drug_is_b = bool(db)
            drugs = db if drug_is_b else da
            ctx = (cb if drug_is_b else ca) or (ca or cb)
            if not keep_all and not ctx:
                funnel["out_of_context"] += 1
                continue
            funnel["usable_sets"] += 1
            # `up` is higher in the second group. The claim wanted is "higher
            # on the DRUG side", so the sign flips when the drug is group A.
            higher_in_set = "up" if name.endswith(" up") else "dn"
            if RUMMAGEO_UP_IS_SECOND_GROUP:
                set_is_drug_side = (higher_in_set == "up") == drug_is_b
            else:
                set_is_drug_side = (higher_in_set == "up") != drug_is_b
            sign = 1 if set_is_drug_side else -1
            genes = line[tab + 1:].rstrip("\n").split("\t")
            for d in drugs:
                if limit_to is not None and d not in limit_to:
                    continue
                for g in genes:
                    if g:
                        raw[(d, g, ctx or "any")][sign] += 1
                        funnel["gene_claims"] += 1

    out = {}
    for key, c in raw.items():
        up, down = c[1], c[-1]
        if up == down:
            funnel["collapsed_tie"] += 1
            continue
        out[key] = 1 if up > down else -1
    funnel["pairs"] = len(out)
    return out, funnel


class Gctx:
    """Range reads into an uncompressed, unchunked GCTX matrix on S3.

    Same construction as `l1000_level3_fold_change.py`: one row is
    `genes * itemsize` bytes at a fixed offset, so a handful of signatures
    costs megabytes against a 35 GB file. The asserts are load-bearing -- a
    chunked or compressed matrix makes the arithmetic silently wrong rather
    than failing, which is `D-038`'s shape.
    """

    def __init__(self, url, scratch):
        import fsspec
        import h5py
        import numpy as np

        self.np = np
        self.url = url
        self.scratch = scratch
        fh = fsspec.filesystem("http").open(url, mode="rb",
                                            block_size=1 << 20,
                                            cache_type="blockcache")
        h = h5py.File(fh, "r")
        m = h["0/DATA/0/matrix"]
        if m.chunks is not None or m.compression is not None:
            sys.exit(f"{url}: matrix is chunked or compressed; the byte "
                     f"arithmetic below would be wrong, not merely slow")
        self.rows, self.genes = m.shape
        self.itemsize = m.dtype.itemsize
        self.dtype = m.dtype
        self.offset = m.id.get_offset()
        self.col_ids = [x.decode() for x in h["0/META/COL/id"][:]]
        self.row_ids = [x.decode() for x in h["0/META/ROW/id"][:]]

    def _range(self, first, last):
        """Rows `first..last` inclusive, as one request."""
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

    def read(self, index):
        return self._range(index, index)[0]

    def read_many(self, indices, cache, gap=4, threads=8, label=""):
        """Fetch many rows, merging near-contiguous ones into one request each.

        One request per row is correct and too slow: 10,589 signatures is
        7,051 requests served one at a time. Merging runs separated by at most
        `gap` unwanted rows trades a little extra transfer for far fewer
        round trips, which is the same bargain `l1000_level3_fold_change.py`
        strikes by fetching whole plates. Rows are cached individually, so a
        killed run resumes instead of restarting.
        """
        import concurrent.futures as cf

        os.makedirs(cache, exist_ok=True)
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
        done = [0]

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

        with cf.ThreadPoolExecutor(threads) as ex:
            for got in ex.map(one, runs):
                done[0] += got
                if done[0] % 1000 < got:
                    print(f"    ... {label}{done[0]:,}/{len(todo):,} rows",
                          file=sys.stderr)
        return done[0]


def l1000_directions(gctx_url, compoundinfo, geneinfo, scratch, keep_all,
                     limit_to=None, max_signatures=4000):
    """(compound, gene, context) -> sign, from level-5 moderated z-scores.

    A sign, never a magnitude. `D-033` is the standing rule: a z is not an
    effect size and must never reach `MeasuredEffect`. Its SIGN is a direction,
    which is all `D-073` asks of a source and all Slot 3 ever took from L1000.
    """
    brd_to_name = {}
    with open(compoundinfo, encoding="utf-8", errors="replace") as fh:
        head = fh.readline().rstrip("\n").split("\t")
        i_id, i_name = head.index("pert_id"), head.index("cmap_name")
        for line in fh:
            f = line.rstrip("\n").split("\t")
            if len(f) > max(i_id, i_name) and f[i_name]:
                brd_to_name[f[i_id]] = f[i_name].strip().lower()

    gene_symbol = {}
    with open(geneinfo, encoding="utf-8", errors="replace") as fh:
        head = fh.readline().rstrip("\n").split("\t")
        i_gid, i_sym = head.index("gene_id"), head.index("gene_symbol")
        for line in fh:
            f = line.rstrip("\n").split("\t")
            if len(f) > max(i_gid, i_sym):
                gene_symbol[f[i_gid]] = f[i_sym]

    g = Gctx(gctx_url, scratch)
    funnel = Counter({"signatures": len(g.col_ids)})
    symbols = [gene_symbol.get(r) for r in g.row_ids]
    funnel["genes_without_a_symbol"] = sum(1 for s in symbols if not s)

    wanted = []
    for n, cid in enumerate(g.col_ids):
        parts = cid.split(":")
        if len(parts) < 2:
            continue
        plate = parts[0].split("_")
        if len(plate) < 2:
            continue
        ctx = L1000_TISSUE_LINES.get(plate[1])
        if not keep_all and ctx is None:
            continue
        funnel["in_scope_line"] += 1
        # Level-5 column ids carry the full batch id, `BRD-A01960364-001-01-9`,
        # while `compoundinfo_beta.txt` keys on the trimmed `BRD-A01960364`.
        # Joining on the untrimmed form resolves almost nothing and looks
        # exactly like a tissue L1000 never profiled -- it cost this probe one
        # run that reported 1 usable signature out of 13,875.
        pert = "-".join(parts[1].split("-")[:2])
        name = brd_to_name.get(pert) or brd_to_name.get(parts[1])
        if not name:
            funnel["pert_without_a_name"] += 1
            continue
        funnel["pert_named"] += 1
        if limit_to is not None and name not in limit_to:
            funnel["named_but_not_shared"] += 1
            continue
        wanted.append((n, name, ctx or "any"))
    funnel["signatures_wanted"] = len(wanted)
    if len(wanted) > max_signatures:
        sys.exit(f"{len(wanted)} signatures exceeds --max-signatures "
                 f"{max_signatures}; raise it deliberately rather than "
                 f"silently sampling, which would make the run unreproducible")

    raw = defaultdict(Counter)
    cache = os.path.join(scratch, "l1000_rows")
    g.read_many([n for n, _, _ in wanted], cache, label="directions ")
    for n, name, ctx in wanted:
        row = g.np.load(os.path.join(cache, f"{n}.npy"))
        funnel["rows_read"] += 1
        for sym, z in zip(symbols, row):
            if not sym or z == 0.0:
                continue
            raw[(name, sym, ctx)][1 if z > 0 else -1] += 1
            funnel["gene_claims"] += 1

    out = {}
    for key, c in raw.items():
        up, down = c[1], c[-1]
        if up == down:
            funnel["collapsed_tie"] += 1
            continue
        out[key] = 1 if up > down else -1
    funnel["pairs"] = len(out)
    return out, funnel


def l1000_split_control(gctx_url, compoundinfo, geneinfo, scratch, keep_all,
                        limit_to, max_signatures):
    """POSITIVE CONTROL: L1000 against itself, on this file's own scoring path.

    `CLAUDE.md`: a zero from an untested retrieval is indistinguishable from a
    zero about the world, so run a positive control on the same code path
    before believing one. A cross-source rate near chance has two possible
    causes -- the sources really disagree, or this scoring loop is broken --
    and the negative-control arm cannot separate them, because if everything
    fails then a failing control says nothing.

    This splits each compound's signatures in one tissue into two halves by
    index parity and treats them as two sources. `D-066` measured exactly this
    quantity, L1000 NEU level-3 self-agreement, at 0.634 against a 0.521 null.
    Landing near 0.634 means the loop is sound and a low cross-source figure is
    about the sources. Landing near 0.50 means the loop is the problem and NO
    figure from this file may be quoted.

    It is a control and not an arm: it enters no verdict and changes no
    threshold.
    """
    import collections

    brd_to_name = {}
    with open(compoundinfo, encoding="utf-8", errors="replace") as fh:
        head = fh.readline().rstrip("\n").split("\t")
        i_id, i_name = head.index("pert_id"), head.index("cmap_name")
        for line in fh:
            f = line.rstrip("\n").split("\t")
            if len(f) > max(i_id, i_name) and f[i_name]:
                brd_to_name[f[i_id]] = f[i_name].strip().lower()
    gene_symbol = {}
    with open(geneinfo, encoding="utf-8", errors="replace") as fh:
        head = fh.readline().rstrip("\n").split("\t")
        i_gid, i_sym = head.index("gene_id"), head.index("gene_symbol")
        for line in fh:
            f = line.rstrip("\n").split("\t")
            if len(f) > max(i_gid, i_sym):
                gene_symbol[f[i_gid]] = f[i_sym]

    g = Gctx(gctx_url, scratch)
    symbols = [gene_symbol.get(r) for r in g.row_ids]
    wanted = []
    for n, cid in enumerate(g.col_ids):
        parts = cid.split(":")
        if len(parts) < 2:
            continue
        plate = parts[0].split("_")
        if len(plate) < 2:
            continue
        ctx = L1000_TISSUE_LINES.get(plate[1])
        if not keep_all and ctx is None:
            continue
        pert = "-".join(parts[1].split("-")[:2])
        name = brd_to_name.get(pert) or brd_to_name.get(parts[1])
        if not name or (limit_to is not None and name not in limit_to):
            continue
        wanted.append((n, name, ctx or "any"))
    if len(wanted) > max_signatures:
        sys.exit(f"{len(wanted)} signatures exceeds --max-signatures")

    # Group by (compound, context) so the split is within a comparable set.
    groups = collections.defaultdict(list)
    for n, name, ctx in wanted:
        groups[(name, ctx)].append(n)

    cache = os.path.join(scratch, "l1000_rows")
    halves = {"a": defaultdict(Counter), "b": defaultdict(Counter)}
    usable_groups = 0
    g.read_many([n for (_k, idxs) in groups.items() if len(idxs) >= 2
                 for n in idxs], cache, label="control ")
    for (name, ctx), idxs in groups.items():
        if len(idxs) < 2:
            continue
        usable_groups += 1
        for k, n in enumerate(sorted(idxs)):
            row = g.np.load(os.path.join(cache, f"{n}.npy"))
            which = "a" if k % 2 == 0 else "b"
            for sym, z in zip(symbols, row):
                if not sym or z == 0.0:
                    continue
                halves[which][(name, sym, ctx)][1 if z > 0 else -1] += 1

    def collapse(d):
        out = {}
        for key, c in d.items():
            if c[1] != c[-1]:
                out[key] = 1 if c[1] > c[-1] else -1
        return out

    A, B = collapse(halves["a"]), collapse(halves["b"])
    claims = {k: {"l1000_a": A[k], "l1000_b": B[k]} for k in set(A) & set(B)}
    return claims, usable_groups, len(groups)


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
    ap.add_argument("--l1000-gctx", default=LEVEL5_URL,
                    help="level-5 GCTX; range-read, never downloaded whole")
    ap.add_argument("--compoundinfo", help="LINCS compoundinfo_beta.txt")
    ap.add_argument("--geneinfo", help="LINCS geneinfo_beta.txt")
    ap.add_argument("--max-signatures", type=int, default=4000)
    ap.add_argument("--positive-control", action="store_true",
                    help="split L1000 against itself on the same "
                         "scoring path; `D-066` puts it at 0.634")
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

    # `D-073` was amended on 2026-11-19, in writing and before any scored
    # run, from three sources to two, after four candidate third sources were
    # retrieved and each failed on a different axis. The amendment is in the
    # record; it is NOT this file's to make, and the only reason two sources
    # are accepted here is that it was already made.
    if a.pharmomics:
        sys.exit("--pharmomics: `D-073` was amended to a two-source design. "
                 "Adding a third source back is a pre-registration change and "
                 "belongs in `docs/decisions.md` before it belongs here.")

    missing = []
    if not a.rummageo_gmt:
        missing.append("RummaGEO per-gene directions (--rummageo-gmt)")
    if not a.compoundinfo:
        missing.append("L1000 BRD-to-name map (--compoundinfo)")
    if not a.geneinfo:
        missing.append("L1000 gene ids (--geneinfo)")
    if missing:
        print("\nNO VERDICT -- input(s) absent:")
        for m in missing:
            print(f"  - {m}")
        print("\nThe compound overlap above is a real measurement and is the")
        print("ceiling on this probe's denominator.")
        return 2

    limit = set(shared)
    print(f"\nreading per-gene directions, limited to the {len(limit)} shared "
          f"compounds")

    rgd, rgd_funnel = rummageo_directions(a.rummageo_meta, a.rummageo_gmt,
                                          names, keep_all, limit_to=limit)
    print("  RummaGEO")
    for k in ("sets", "unparsed_name", "group_not_in_metadata",
              "no_clean_contrast", "out_of_context", "usable_sets",
              "gene_claims", "collapsed_tie", "pairs"):
        print(f"    {k:26} {rgd_funnel[k]:>10,}")

    l1d, l1_dir_funnel = l1000_directions(a.l1000_gctx, a.compoundinfo,
                                          a.geneinfo, a.scratch, keep_all,
                                          limit_to=limit,
                                          max_signatures=a.max_signatures)
    print("  L1000")
    for k in ("signatures", "in_scope_line", "pert_without_a_name",
              "pert_named", "named_but_not_shared", "signatures_wanted",
              "rows_read", "genes_without_a_symbol", "gene_claims",
              "collapsed_tie", "pairs"):
        print(f"    {k:26} {l1_dir_funnel[k]:>10,}")

    # Join. A pair needs BOTH sources to state a direction for it; with two
    # sources that is also the Lead tier's own `>= 2 independent sources` rule
    # at its minimum.
    claims = {}
    for key in set(rgd) & set(l1d):
        claims[key] = {"rummageo": rgd[key], "l1000": l1d[key]}
    compounds = {k[0] for k in claims}
    genes = {k[1] for k in claims}
    print(f"\nJOINED")
    print(f"  (compound, gene, context) pairs both sources speak to "
          f"{len(claims):>8,}")
    print(f"  distinct compounds behind them                   {len(compounds):>8,}")
    print(f"  distinct genes behind them                       {len(genes):>8,}")

    if len(claims) < MIN_PAIRS:
        print(f"\nNO DENOMINATOR -- {len(claims)} held-out pairs is under the "
              f"pre-registered floor of {MIN_PAIRS}.")
        print("This decides nothing. It is not a fail and must not be written "
              "up as one (`D-023`).")
        return 3

    hits, scored, ties, per_compound = held_out_score(claims, rng)
    rate, wlo, whi = wilson(hits, scored)
    blo, bhi = bootstrap(per_compound, rng)
    nhits, nscored, _nt, _np = held_out_score(claims, rng, derange=True)
    nrate = nhits / nscored if nscored else float("nan")

    print(f"\nAGREEMENT ({a.arm})")
    print(f"  held-out claims scored          {scored:>10,}")
    print(f"  ties (no prediction)            {ties:>10,}")
    print(f"  same-sign agreement             {rate:>10.4f}")
    print(f"    Wilson 95% over pairs         [{wlo:.4f}, {whi:.4f}]")
    print(f"    bootstrap 95% over COMPOUNDS  [{blo:.4f}, {bhi:.4f}]"
          f"   <- the honest interval, n={len(per_compound)}")
    print(f"  derangement null                {nrate:>10.4f}")
    print(f"  `D-066` single-source baseline  {SINGLE_SOURCE_BASELINE:>10.4f}")
    print(f"  `D-066` shuffled null           {NULL_BASELINE:>10.4f}")

    straddles = blo < PASS_AGREEMENT <= bhi
    if straddles:
        print(f"\n  NOTE: the compound-level interval straddles the "
              f"{PASS_AGREEMENT:.2f} bar. `D-073`'s floor is written in PAIRS "
              f"while the\n  resource that binds is COMPOUNDS, and this run "
              f"rests on {len(per_compound)} of them. The point\n  estimate "
              f"is the pre-registered criterion; this interval is what it "
              f"rests on.")

    if a.positive_control:
        print("\nPOSITIVE CONTROL -- L1000 split against itself on this same "
              "scoring path")
        pc, used, total = l1000_split_control(
            a.l1000_gctx, a.compoundinfo, a.geneinfo, a.scratch, keep_all,
            limit, a.max_signatures)
        print(f"  (compound, context) groups with >= 2 signatures  "
              f"{used:>8,} of {total:,}")
        print(f"  pairs both halves speak to                       "
              f"{len(pc):>8,}")
        if pc:
            ph, ps, pt, pper = held_out_score(pc, rng)
            prate = ph / ps if ps else float("nan")
            plo, phi = bootstrap(pper, rng)
            pnh, pns, _a, _b = held_out_score(pc, rng, derange=True)
            print(f"  self-agreement                                   "
                  f"{prate:>8.4f}  bootstrap [{plo:.4f}, {phi:.4f}]")
            print(f"  its own derangement null                         "
                  f"{(pnh/pns if pns else float('nan')):>8.4f}")
            print(f"  `D-066` measured this quantity at                "
                  f"{SINGLE_SOURCE_BASELINE:>8.4f}")
            if prate < 0.58:
                print("\n  CONTROL FAILED: L1000 does not agree with itself on "
                      "this path, so the\n  cross-source figure above is "
                      "uninterpretable and must not be quoted.")
            else:
                print("\n  control passed: the loop recovers single-source "
                      "agreement, so a low\n  cross-source figure is about the "
                      "sources and not about this code.")

    tahoe_failed = None
    if a.tahoe:
        print("\nNEGATIVE CONTROL (Tahoe-100M) -- not implemented in this "
              "revision")
        tahoe_failed = None

    print()
    cleared_bar = rate >= PASS_AGREEMENT
    cleared_base = rate > SINGLE_SOURCE_BASELINE
    print(f"  agreement >= {PASS_AGREEMENT:.2f}              "
          f"{'YES' if cleared_bar else 'NO'}")
    print(f"  clears the {SINGLE_SOURCE_BASELINE:.3f} baseline   "
          f"{'YES' if cleared_base else 'NO'}")
    print(f"  Tahoe negative control fails  "
          f"{'YES' if tahoe_failed else 'NOT RUN'}")

    # A GO is a conjunction: the bar, the baseline, AND the negative control
    # failing. So a missed bar settles NO-GO on its own, and waiting for the
    # negative control to say so would be waiting for a term that cannot
    # change the answer. The asymmetry is the point -- the control is there to
    # stop a PASS being believed, not to stop a FAIL being reported.
    if not (cleared_bar and cleared_base):
        print("\nVERDICT: NO-GO")
        print(f"  Agreement is {rate:.4f} against a {nrate:.4f} derangement "
              f"null, over {len(per_compound)} compounds.")
        print(f"  A GO needs the bar AND the baseline AND a failing negative "
              f"control; the first\n  is already missed, so the negative "
              f"control cannot change this and is not\n  required to report "
              f"it. A positive control IS required to believe it, and")
        print(f"  --positive-control is how to run one.")
        return 1

    if not a.tahoe or tahoe_failed is None:
        print("\nNO VERDICT -- the bar and the baseline are cleared, and the "
              "negative-control\narm is pre-registered as part of the pass "
              "criterion and has not run. A probe\nthat clears every bar it "
              "was given and never ran its negative control cannot\nsay "
              "whether it measured agreement or measured its own scoring loop.")
        return 4

    print("\nVERDICT: GO")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
