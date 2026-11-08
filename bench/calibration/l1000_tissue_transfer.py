"""THROWAWAY probe for `OQ-26` / `D-058`. Never writes to `.dr-cache` or to any report.

Measures how often a compound's effect on a gene in a tumour cell line predicts
its effect in iPSC neurons (NEU), neural progenitors (NPC), myoblasts (SKB) or
skeletal muscle cells (SKL), from L1000 signatures served by SigCom LINCS.

The evidence Engine S would transfer is "in a tumour-line signature this
compound puts this gene in the extreme 5% in direction d". For each tumour-line
extreme on a landmark gene (978 genes, `pr_is_lm == 1`; inferred genes are
imputed from them) it asks whether the tissue signature for the same compound,
dose and time puts the gene on the same side of the median (chance 0.5) and in
the same extreme 5% (chance 0.05). Transfer weight w = (agree - chance)/(1 - chance).

Unit of pairing: one (tissue cell line, compound, dose, time). Per unit one
tissue signature and one tumour-line signature are drawn with a fixed seed
(tumour cell line uniformly first, then a signature), so replicate plates and
heavily profiled tumour lines do not count several times. A compound with
several doses or times still contributes several units, and genes within one
signature are correlated, so besides per-gene-case Wilson intervals it reports
a bootstrap interval that resamples compounds.

Comparisons, on the same units:
  tumour -> tissue   the transfer being calibrated.
  tumour -> tumour   the unit's tumour-line signature against a second tumour
                     line for the same compound, dose and time: "same drug,
                     different cell" when neither cell is the target tissue.
  tissue -> tissue   two plates of the same compound, dose and time in the same
                     tissue cell line: the reproducibility ceiling.
  hit in 2 lines     tumour -> tissue, keeping only genes that the second tumour
                     line also puts in the same extreme 5%.
Every comparison has an empirical null: each target signature against a
*different* compound's source signature at the same dose and time (a random
derangement within the group). w is reported against the nominal chance and
against that null. Quote the null-based w: for the 5% metric the nominal
chance is wrong, because a landmark gene lands in a given 5% tail of the
12,327-gene ranking more often than 5% of the time, and genes that move a lot
under one compound tend to move under any compound, so the null sits near 0.10.

Definitions reused from `l1000_tissue_overlap.py`: a tumour line is a cell_id
whose GEO `cell_info` row has `sample_type == "tumor"`; approved means the
compound's name, case-folded, exactly matches a US-approved name or synonym on
Every Cure's drug list (a lower bound, never a compound identity). Pairing is on
SigCom's own metadata, because SigCom serves the LINCS 2020 release, which holds
more signatures than the GEO files. Compound identity is SigCom `pert_name`
case-folded (its `cmap_id` has no stable compound field); doses are matched
after normalising "0.125 uM" and "0.12 uM" to the same nominal step.

Every HTTP response is stored gzipped under --scratch, keyed by the request,
so a rerun makes no network calls. Run with the project venv that has duckdb:

  $VENV/bin/python -I bench/calibration/l1000_tissue_transfer.py \
      --cell-info /home/nkoenig/work/drug_repurposing/data/benchmark/l1000_meta/GSE92742_Broad_LINCS_cell_info.txt.gz \
      --gene-info tahoe_check/GSE92742_Broad_LINCS_gene_info.txt.gz \
      --drug-list /home/nkoenig/work/drug_repurposing/data/benchmark/matrix/drug-list.parquet \
      --scratch $SCRATCH/calibration
"""
import argparse
import csv
import gzip
import hashlib
import json
import os
import random
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from collections import defaultdict

META = "https://maayanlab.cloud/sigcom-lincs/metadata-api"
DATA = "https://data-api.sigcom-lincs.k8s.maayanlab.cloud/v1/api/v1"
TISSUES = ["NEU", "NPC", "SKB", "SKL"]
TAIL = 0.05
NAMES_PER_QUERY = 40
SIGS_PER_RANK_CALL = 2000
BOOT = 1000


class Http:
    def __init__(self, scratch):
        self.dir = os.path.join(scratch, "raw")
        os.makedirs(self.dir, exist_ok=True)
        self.live = self.cached = 0

    def _call(self, key, req):
        path = os.path.join(self.dir, hashlib.sha1(key.encode()).hexdigest() + ".json.gz")
        if os.path.exists(path):
            self.cached += 1
            with gzip.open(path, "rb") as fh:
                return json.loads(fh.read())
        for attempt in range(6):
            try:
                raw = urllib.request.urlopen(req(), timeout=600).read()
                if raw:
                    break
            except (urllib.error.URLError, TimeoutError, ConnectionError) as e:
                print(f"  retry {attempt + 1}: {e}", file=sys.stderr)
            time.sleep(2 ** attempt)
        else:
            raise SystemExit(f"gave up on {key[:200]}")
        self.live += 1
        with gzip.open(path + ".tmp", "wb") as fh:
            fh.write(raw)
        os.replace(path + ".tmp", path)
        return json.loads(raw)

    def get(self, route, flt):
        url = f"{META}/{route}?filter=" + urllib.parse.quote(json.dumps(flt, sort_keys=True))
        return self._call(url, lambda: urllib.request.Request(url))

    def post(self, route, body):
        data = json.dumps(body, sort_keys=True).encode()
        return self._call(
            route + data.decode(),
            lambda: urllib.request.Request(f"{DATA}/{route}", data=data, headers={"content-type": "application/json"}),
        )


def norm_dose(d):
    v, _, unit = d.partition(" ")
    try:
        return f"{float(v):.2g} {unit}"
    except ValueError:
        return d


def wilson(k, n, z=1.96):
    if n == 0:
        return (float("nan"),) * 3
    p = k / n
    den = 1 + z * z / n
    c = (p + z * z / (2 * n)) / den
    h = z * ((p * (1 - p) / n + z * z / (4 * n * n)) ** 0.5) / den
    return p, c - h, c + h


def approved_names(path):
    import duckdb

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
    ap.add_argument("--gene-info", required=True)
    ap.add_argument("--drug-list")
    ap.add_argument("--scratch", required=True)
    ap.add_argument("--seed", type=int, default=26)
    a = ap.parse_args()
    http = Http(a.scratch)
    rng = random.Random(a.seed)

    with gzip.open(a.cell_info, "rt") as fh:
        tumour = {r["cell_id"] for r in csv.DictReader(fh, delimiter="\t") if r["sample_type"] == "tumor"}
    with gzip.open(a.gene_info, "rt") as fh:
        lm_ids = sorted(r["pr_gene_id"] for r in csv.DictReader(fh, delimiter="\t") if r["pr_is_lm"] == "1")
    ents = http.get("entities", {"where": {"meta.geneid": {"inq": lm_ids}}, "limit": 5000})
    ent_ids = sorted(e["id"] for e in ents)

    # 1. Tissue signatures, then every signature of each compound they name.
    def page(where):
        out, skip = [], 0
        while True:
            got = http.get("signatures", {"where": where, "fields": ["id", "meta"], "limit": 5000, "skip": skip, "order": "id ASC"})
            out += got
            if len(got) < 5000:
                return out
            skip += 5000

    names = set()
    for t in TISSUES:
        for s in page({"meta.cell_line": t, "meta.pert_type": "Chemical"}):
            names.add(s["meta"]["pert_name"])
    names = sorted(names, key=lambda n: (str(type(n)), str(n)))  # a few pert_names are numbers
    sigs, incomplete = {}, []
    for i in range(0, len(names), NAMES_PER_QUERY):
        batch = names[i : i + NAMES_PER_QUERY]
        got = http.get("signatures", {"where": {"meta.pert_name": {"inq": batch}, "meta.pert_type": "Chemical"}, "fields": ["id", "meta"], "limit": 100000})
        assert len(got) < 100000, "raise the limit"
        for s in got:
            m = s["meta"]
            if all(k in m for k in ("cell_line", "pert_dose", "pert_time")):
                sigs[s["id"]] = (m["cell_line"], str(m["pert_name"]).strip().lower(), norm_dose(m["pert_dose"]), m["pert_time"])
            elif "cell_line" in m:
                incomplete.append(s["id"])  # cell line known, dose or time not: cannot be paired
        if i // NAMES_PER_QUERY % 20 == 0:
            print(f"  metadata {i + len(batch)}/{len(names)} names, {http.live} live", file=sys.stderr)
    cells_seen = {c for c, *_ in sigs.values()}
    print(f"{len(sigs):,} signatures over {len(names):,} compound names; "
          f"{len(cells_seen & tumour)} tumour lines, {len(cells_seen - tumour - set(TISSUES))} other non-tumour cell lines excluded; "
          f"{len(incomplete):,} per-cell signatures lack a dose or time and are skipped")

    # 2. Units and pairs, all drawn with the seeded rng in a fixed order.
    #    A pair is (source tumour sig, target sig, unit key, gate sig or None).
    by = defaultdict(lambda: defaultdict(list))  # (cmpd, dose, time) -> cell -> [sig]
    for sid in sorted(sigs):
        c, p, d, t = sigs[sid]
        by[(p, d, t)][c].append(sid)
    pairs = defaultdict(list)  # (tissue, kind) -> [pair]
    for t in TISSUES:
        for key in sorted(by):
            cells = by[key]
            tum = sorted(c for c in cells if c in tumour)
            if t not in cells or not tum:
                continue
            tis = rng.choice(cells[t])
            c1 = rng.choice(tum)
            src = rng.choice(cells[c1])
            pairs[(t, "tissue")].append((src, tis, key, None))
            if len(tum) > 1:
                src2 = rng.choice(cells[rng.choice([c for c in tum if c != c1])])
                pairs[(t, "tum-tum")].append((src, src2, key, None))
                pairs[(t, "tissue, hit in 2 tumour lines")].append((src, tis, key, src2))
            if len(cells[t]) > 1:
                r1, r2 = rng.sample(cells[t], 2)
                pairs[(t, "rep")].append((r1, r2, key, None))
    # Null for every kind: each target against a *different* compound's source,
    # by a random derangement within the (dose, time) group. Within one tissue
    # and kind a unit key occurs once, so every group holds distinct compounds.
    for (t, kind) in sorted(pairs):
        groups = defaultdict(list)
        for pr in pairs[(t, kind)]:
            groups[pr[2][1:]].append(pr)
        for dt in sorted(groups):
            g = groups[dt]
            if len(g) < 2:
                continue
            order = list(range(len(g)))
            rng.shuffle(order)
            for j, i in enumerate(order):
                o = g[order[(j + 1) % len(order)]]
                pairs[(t, kind + " NULL")].append((o[0], g[i][1], g[i][2], o[3]))

    # 3. Ranks for every signature used.
    need = sorted({s for v in pairs.values() for p in v for s in p[:2]})
    ranks, maxrank = {}, None
    for i in range(0, len(need), SIGS_PER_RANK_CALL):
        r = http.post("fetch/rank", {"entities": ent_ids, "signatures": need[i : i + SIGS_PER_RANK_CALL], "database": "l1000_cp"})
        maxrank = r["maxrank"]
        assert len(r["entities"]) == 978, len(r["entities"])
        for s in r["signatures"]:
            ranks[s["uid"]] = s["ranks"]
    missing = [s for s in need if s not in ranks]
    print(f"ranks: {len(ranks):,} signatures x 978 landmark genes over {maxrank:,} ranked genes; "
          f"{len(missing)} signatures returned no ranks; HTTP {http.live} live, {http.cached} cached")
    print(f"rank convention: 0 = most decreased, {maxrank - 1} = most increased")

    cut = round(TAIL * maxrank)
    lo, hi, mid = cut, maxrank - cut, (maxrank - 1) / 2
    chance_ext = cut / maxrank
    approved = approved_names(a.drug_list) if a.drug_list else None

    def score(plist, keep=lambda rs: True):
        """Per compound: [gene cases, same side of median, same extreme tail]."""
        per = defaultdict(lambda: [0, 0, 0])
        units = 0
        for src, tgt, key, gate in plist:
            if src not in ranks or tgt not in ranks or (gate and gate not in ranks):
                continue
            units += 1
            c = per[key[0]]
            rg = ranks[gate] if gate else None
            for j, (rs, rt) in enumerate(zip(ranks[src], ranks[tgt])):
                if rs < lo:
                    up = False
                elif rs >= hi:
                    up = True
                else:
                    continue
                if not keep(rs) or (rg and not ((rg[j] >= hi) if up else (rg[j] < lo))):
                    continue
                c[0] += 1
                c[1] += (rt > mid) if up else (rt < mid)
                c[2] += (rt >= hi) if up else (rt < lo)
        return dict(per=dict(per), units=units)

    def w(p, ch):
        return (p - ch) / (1 - ch)

    def boot_w(real, null, idx, brng):
        """Bootstrap over compounds present in both: CI of rate and of w against the null rate."""
        cm = sorted(set(real) & set(null))
        rates, ws = [], []
        for _ in range(BOOT):
            pick = brng.choices(cm, k=len(cm))
            rn = sum(real[c][0] for c in pick)
            rk = sum(real[c][idx] for c in pick)
            nn = sum(null[c][0] for c in pick)
            nk = sum(null[c][idx] for c in pick)
            rates.append(rk / rn)
            ws.append(w(rk / rn, nk / nn))
        rates.sort()
        ws.sort()
        q = lambda v: (v[int(0.025 * BOOT)], v[int(0.975 * BOOT) - 1])
        return q(rates), q(ws)

    def line(label, s, ns, brng):
        per, nper = s["per"], ns["per"]
        n = sum(v[0] for v in per.values())
        if n == 0 or not nper:
            return f"  {label:34s} (no cases)"
        out = f"  {label:34s} {len(per):6,d} {s['units']:6,d} {n:9,d}"
        for idx, nominal in ((1, 0.5), (2, chance_ext)):
            k = sum(v[idx] for v in per.values())
            p, l, h = wilson(k, n)
            nn = sum(v[0] for v in nper.values())
            pn = sum(v[idx] for v in nper.values()) / nn
            (bl, bh), (wl, wh) = boot_w(per, nper, idx, brng)
            out += (f" | {p:.3f} [{l:.3f},{h:.3f}] b[{bl:.3f},{bh:.3f}] w_nom={w(p, nominal):+.3f}"
                    f" null={pn:.3f} w={w(p, pn):+.3f} b[{wl:+.3f},{wh:+.3f}]")
        return out

    hdr = (f"  {'':34s} {'cmpds':>6s} {'units':>6s} {'gene cases':>9s}"
           f" | SAME SIDE OF MEDIAN (nominal chance 0.5): rate [Wilson] b[compound bootstrap] w_nom; empirical null; w vs null b[..]"
           f" | SAME EXTREME 5% (nominal chance {chance_ext:.4f}): same columns")
    brng = random.Random(a.seed + 1)
    for t in TISSUES:
        print(f"\n== {t}")
        print(hdr)
        for kind, label in (("tissue", f"tumour -> {t}"), ("tum-tum", "tumour -> other tumour line"),
                            ("rep", f"{t} -> {t} (replicate plate)"),
                            ("tissue, hit in 2 tumour lines", f"tumour -> {t}, hit in 2 tumour lines")):
            P, N = pairs[(t, kind)], pairs[(t, kind + " NULL")]
            print(line(label, score(P), score(N), brng))
            if approved is not None and kind != "rep":
                print(line("  approved subset", score([p for p in P if p[2][0] in approved]),
                           score([p for p in N if p[2][0] in approved]), brng))
        tis_sigs = [p[1] for p in pairs[(t, "tissue")] if p[1] in ranks]
        in_tail = sum(1 for sg in tis_sigs for r in ranks[sg] if r < lo or r >= hi)
        print(f"  marginal: a landmark gene sits in a given 5% tail of a {t} signature at rate "
              f"{in_tail / (2 * 978 * len(tis_sigs)):.4f} (nominal {chance_ext:.4f})")

    c1 = round(0.01 * maxrank)
    print("\n== Breakdowns, tumour -> tissue")
    print(hdr)
    for t in TISSUES:
        P, N = pairs[(t, "tissue")], pairs[(t, "tissue NULL")]
        dts = sorted({p[2][1:] for p in P}, key=lambda x: (-sum(1 for p in P if p[2][1:] == x), x))
        for d, tm in dts[:3]:
            sel = lambda L: [p for p in L if p[2][1:] == (d, tm)]
            print(line(f"{t} {d} {tm}", score(sel(P)), score(sel(N)), brng))
        for label, keep in ((f"{t} tumour rank in top/bottom 1%", lambda rs: rs < c1 or rs >= maxrank - c1),
                            (f"{t} tumour rank 1-5%", lambda rs: c1 <= rs < lo or hi <= rs < maxrank - c1),
                            (f"{t} tumour up", lambda rs: rs >= hi),
                            (f"{t} tumour down", lambda rs: rs < lo)):
            print(line(label, score(P, keep), score(N, keep), brng))


if __name__ == "__main__":
    main()
