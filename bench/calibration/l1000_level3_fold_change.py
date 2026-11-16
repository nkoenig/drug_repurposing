"""THROWAWAY probe for `OQ-16` (`D-066`). Never writes to `.dr-cache` or to any report.

Asks whether an L1000 level-3 fold change is an amount Slot 2 could carry: when
one well says a compound moved a gene in neurons (NEU), neural progenitors
(NPC), myoblasts (SKB) or skeletal muscle cells (SKL), does a replicate well say
the same thing?

Fold change, log2: a treated well's level-3 value minus the median of the same
plate's `ctl_vehicle` wells (plates with fewer than 3 are skipped). Level 3 is
quantile-normalised log2 expression per well, so this is the only fold change
L1000 holds; level 4 is a z-score against the plate and level 5 a weighted
consensus z-score, neither an amount.

Data: the LINCS 2020 release on Broad's public S3. The two level-3 GCTX files
(89 GB treated, 18.6 GB controls) are uncompressed HDF5 with a contiguous matrix
of one row per sample, and every plate's samples are adjacent, so a plate is one
HTTP range request at `offset + first_row * 12328 * itemsize`. Only the NEU, NPC,
SKB and SKL plates are read: about 2.3 GB. `instinfo_beta.txt` (675 MB) is
streamed once and only those tissues' rows are kept.

Comparisons, each against a null that pairs a well with a different compound in
the same tissue and time on a different plate:
  single well   two wells of one tissue, compound, dose and time on different plates.
  mean of 2     conditions on >= 4 plates: the mean of two wells against the
                mean of two others, for all compounds and for US-approved ones.
  control       dexamethasone on three glucocorticoid-induced genes.
Approved means the compound's case-folded name exactly matches a US-approved
name or synonym on Every Cure's drug list, as in `l1000_tissue_transfer.py`.

  $VENV/bin/python -I bench/calibration/l1000_level3_fold_change.py \
      --scratch $SCRATCH/level3 \
      --drug-list /home/nkoenig/work/drug_repurposing/data/benchmark/matrix/drug-list.parquet

$VENV needs numpy, h5py, fsspec, aiohttp, requests and duckdb. A rerun reads the
scratch directory and makes no network calls.
"""
import argparse
import collections
import concurrent.futures as cf
import glob
import itertools
import os
import random

import numpy as np
import requests

BUCKET = "https://s3.amazonaws.com/macchiato.clue.io/builds/LINCS2020/"
LEVEL3 = {
    "trt": ("level3/level3_beta_trt_cp_n1805898x12328.gctx", np.float32),
    "ctl": ("level3/level3_beta_ctl_n188708x12328.gctx", np.float64),
}
TISSUES = ("NEU", "NPC", "SKB", "SKL")
GENES = 12328


def stream_instinfo(path):
    keep = 0
    with requests.get(BUCKET + "instinfo_beta.txt", stream=True, timeout=900) as r, open(path + ".part", "w") as o:
        r.raise_for_status()
        lines = r.iter_lines(decode_unicode=True)
        header = next(lines)
        o.write(header + "\n")
        cell = header.split("\t").index("cell_iname")
        for line in lines:
            if line.split("\t")[cell] in TISSUES:
                o.write(line + "\n")
                keep += 1
    os.replace(path + ".part", path)
    print(f"instinfo: kept {keep} rows")


def gctx_layout(kind, scratch):
    """Data offset, column ids of the four tissues (with row index), and row (gene) ids."""
    import fsspec
    import h5py

    f = fsspec.filesystem("http").open(BUCKET + LEVEL3[kind][0], mode="rb", block_size=1 << 20, cache_type="blockcache")
    h = h5py.File(f, "r")
    m = h["0/DATA/0/matrix"]
    assert m.chunks is None and m.compression is None and m.shape[1] == GENES, (m.chunks, m.compression, m.shape)
    assert m.dtype == LEVEL3[kind][1], m.dtype
    with open(f"{scratch}/{kind}_ids.tsv", "w") as o:
        for n, x in enumerate(h["0/META/COL/id"][:]):
            s = x.decode()
            if s.split(":")[0].split("_")[1] in TISSUES:
                o.write(f"{n}\t{s}\n")
    open(f"{scratch}/{kind}_offset.txt", "w").write(f"{m.id.get_offset()}\n")
    if not os.path.exists(f"{scratch}/rows.txt"):
        open(f"{scratch}/rows.txt", "w").write("\n".join(x.decode() for x in h["0/META/ROW/id"][:]) + "\n")


def fetch_plates(kind, scratch):
    rows = collections.defaultdict(list)
    for line in open(f"{scratch}/{kind}_ids.tsv"):
        n, sid = line.rstrip("\n").split("\t")
        rows[sid.split(":")[0]].append((int(n), sid))
    for p, r in rows.items():
        assert r[-1][0] - r[0][0] + 1 == len(r), f"plate {p} is not contiguous"
    name, dtype = LEVEL3[kind]
    offset = int(open(f"{scratch}/{kind}_offset.txt").read())
    size = np.dtype(dtype).itemsize
    os.makedirs(f"{scratch}/plates/{kind}", exist_ok=True)

    def one(plate):
        out = f"{scratch}/plates/{kind}/{plate}.npy"
        if os.path.exists(out):
            return 0
        first, last = rows[plate][0][0], rows[plate][-1][0]
        a, b = offset + first * GENES * size, offset + (last + 1) * GENES * size - 1
        for _ in range(4):
            r = requests.get(BUCKET + name, headers={"Range": f"bytes={a}-{b}"}, timeout=600)
            if r.status_code == 206 and len(r.content) == b - a + 1:
                break
        else:
            raise SystemExit(f"{plate}: status {r.status_code}, {len(r.content)} of {b - a + 1} bytes")
        m = np.frombuffer(r.content, dtype="<f4" if size == 4 else "<f8").reshape(last - first + 1, GENES)
        np.save(out + ".part.npy", m.astype(np.float32))
        os.replace(out + ".part.npy", out)
        open(f"{scratch}/plates/{kind}/{plate}.ids", "w").write("\n".join(s for _, s in rows[plate]) + "\n")
        return b - a + 1

    with cf.ThreadPoolExecutor(6) as ex:
        got = sum(ex.map(one, sorted(rows)))
    print(f"{kind}: {len(rows)} plates, {got} bytes fetched this run")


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
    ap.add_argument("--scratch", required=True)
    ap.add_argument("--drug-list")
    ap.add_argument("--qc-only", action="store_true", help="use only wells and vehicle wells with qc_pass == 1")
    a = ap.parse_args()
    S = a.scratch
    os.makedirs(S, exist_ok=True)
    if not os.path.exists(f"{S}/instinfo_tissue.tsv"):
        stream_instinfo(f"{S}/instinfo_tissue.tsv")
    if not os.path.exists(f"{S}/geneinfo_beta.txt"):
        r = requests.get(BUCKET + "geneinfo_beta.txt", timeout=120)
        r.raise_for_status()
        open(f"{S}/geneinfo_beta.txt", "w").write(r.text)
    for kind in LEVEL3:
        if not os.path.exists(f"{S}/{kind}_offset.txt"):
            gctx_layout(kind, S)
        fetch_plates(kind, S)

    header = open(f"{S}/instinfo_tissue.tsv").readline().rstrip("\n").split("\t")
    ix = {h: i for i, h in enumerate(header)}
    meta = {}
    for line in itertools.islice(open(f"{S}/instinfo_tissue.tsv"), 1, None):
        f = line.rstrip("\n").split("\t")
        meta[f[ix["sample_id"]]] = f
    genes = [x.strip() for x in open(f"{S}/rows.txt")]
    gi = {}
    for line in itertools.islice(open(f"{S}/geneinfo_beta.txt"), 1, None):
        f = line.rstrip("\n").split("\t")
        gi[f[0]] = (f[1], f[6])
    tier = np.array([gi[g][1] for g in genes])
    sym = [gi[g][0] for g in genes]
    LM, BI = tier == "landmark", tier == "best inferred"

    print("\nBroad QC pass rate of treated compound wells:")
    for cell in TISSUES:
        w = [m for m in meta.values() if m[ix["cell_iname"]] == cell and m[ix["pert_type"]] == "trt_cp"]
        ok = sum(m[ix["qc_pass"]] == "1" for m in w)
        print(f"  {cell}: {ok} of {len(w)} ({100 * ok / len(w):.1f}%)")

    fc, skipped = {}, 0
    for path in sorted(glob.glob(f"{S}/plates/trt/*.npy")):
        p = os.path.basename(path)[:-4]
        if not os.path.exists(f"{S}/plates/ctl/{p}.npy"):
            skipped += 1
            continue
        cids = open(f"{S}/plates/ctl/{p}.ids").read().split()
        keep = [
            i
            for i, s in enumerate(cids)
            if s in meta
            and meta[s][ix["pert_type"]] == "ctl_vehicle"
            and (not a.qc_only or meta[s][ix["qc_pass"]] == "1")
        ]
        if len(keep) < 3:
            skipped += 1
            continue
        base = np.median(np.load(f"{S}/plates/ctl/{p}.npy")[keep], axis=0)
        t = np.load(path)
        for i, s in enumerate(open(f"{S}/plates/trt/{p}.ids").read().split()):
            m = meta.get(s)
            if m is None or m[ix["pert_type"]] != "trt_cp":
                continue
            if a.qc_only and m[ix["qc_pass"]] != "1":
                continue
            fc[s] = t[i] - base
    print(f"\nplates without >= 3 vehicle wells: {skipped}; wells with a fold change: {len(fc)}" + (" (qc_pass only)" if a.qc_only else ""))

    def key(s):
        m = meta[s]
        return (m[ix["cell_iname"]], m[ix["cmap_name"]], m[ix["pert_dose"]], m[ix["pert_time"]])

    def plate(s):
        return s.split(":")[0]

    def agreement(pairs, thresholds):
        out = {}
        for name, mask in (("landmark", LM), ("best inferred", BI)):
            A = np.stack([x[mask] for x, _ in pairs])
            B = np.stack([y[mask] for _, y in pairs])
            r = np.median([np.corrcoef(x, y)[0, 1] for x, y in zip(A, B)])
            cells = []
            for thr in thresholds:
                big = np.abs(A) >= thr
                n = int(big.sum())
                same = np.sign(B[big]) == np.sign(A[big])
                cells.append(
                    f"|FC|>={thr:.0f}: n={n} same sign {same.mean():.3f}, holds >= half "
                    f"{(same & (np.abs(B[big]) >= thr / 2)).mean():.3f}, median |diff| {np.median(np.abs(B[big] - A[big])):.2f}"
                )
            out[name] = f"median r {r:+.3f} | " + " | ".join(cells)
        return out

    print("\n== Single wells: one replicate well against another")
    random.seed(0)
    groups = collections.defaultdict(list)
    for s in fc:
        groups[key(s)].append(s)
    for cell in TISSUES:
        rep = [
            (x, y)
            for k, ss in groups.items()
            if k[0] == cell
            for x, y in itertools.combinations(ss, 2)
            if plate(x) != plate(y)
        ]
        by_time = collections.defaultdict(list)
        for s in fc:
            if meta[s][ix["cell_iname"]] == cell:
                by_time[meta[s][ix["pert_time"]]].append(s)
        null = []
        for x, _ in rep:
            pool = by_time[meta[x][ix["pert_time"]]]
            for _ in range(20):
                y = random.choice(pool)
                if key(y)[1] != key(x)[1] and plate(y) != plate(x):
                    null.append((x, y))
                    break
        if not rep:
            print(f"{cell}: no replicate pairs")
            continue
        print(f"{cell}: {len(rep)} replicate pairs over {len({key(x) for x, _ in rep})} conditions; {len(null)} null pairs")
        R = agreement([(fc[x], fc[y]) for x, y in rep], (1.0, 2.0))
        N = agreement([(fc[x], fc[y]) for x, y in null], (1.0, 2.0))
        for name in ("landmark", "best inferred"):
            print(f"  {name:13s} replicate {R[name]}")
            print(f"  {name:13s} null      {N[name]}")

    approved = approved_names(a.drug_list) if a.drug_list else None
    subsets = [("all compounds", fc)]
    if approved is not None:
        subsets.append(("US-approved", {k: v for k, v in fc.items() if meta[k][ix["cmap_name"]].strip().lower() in approved}))
    for label, sub in subsets:
        print(f"\n== Mean of 2 wells against mean of 2 others, {label} ({len(sub)} wells)")
        random.seed(1)
        g = collections.defaultdict(list)
        for s in sub:
            g[key(s)].append(s)
        for cell in TISSUES:
            conds = [k for k, ss in g.items() if k[0] == cell and len({plate(x) for x in ss}) >= 4]
            pool = collections.defaultdict(list)
            for k in conds:
                pool[k[3]].append(k)
            rep, null = [], []
            for k in conds:
                ss = random.sample(g[k], 4)
                x = (sub[ss[0]] + sub[ss[1]]) / 2
                rep.append((x, (sub[ss[2]] + sub[ss[3]]) / 2))
                others = [o for o in pool[k[3]] if o[1] != k[1]]
                if others:
                    o = random.sample(g[random.choice(others)], 4)
                    null.append((x, (sub[o[2]] + sub[o[3]]) / 2))
            print(f"{cell}: {len(conds)} conditions on >= 4 plates")
            if not conds:
                continue
            R = agreement(rep, (1.0,))
            N = agreement(null, (1.0,)) if null else None
            for name in ("landmark", "best inferred"):
                print(f"  {name:13s} replicate {R[name]}")
                if N:
                    print(f"  {name:13s} null      {N[name]}")
            top = collections.Counter(k[1] for k in conds).most_common(5)
            print("  most represented: " + ", ".join(f"{n} ({c})" for n, c in top))

    print("\n== Positive control: dexamethasone on glucocorticoid-induced genes, log2 FC per well")
    want = [sym.index(x) for x in ("TSC22D3", "FKBP5", "PER1")]
    tally = collections.defaultdict(lambda: [0, [0, 0, 0], [0.0, 0.0, 0.0]])
    for s in sorted(fc):
        m = meta[s]
        if m[ix["cmap_name"]].lower() != "dexamethasone":
            continue
        t = tally[m[ix["cell_iname"]]]
        t[0] += 1
        for j, gidx in enumerate(want):
            t[1][j] += fc[s][gidx] > 0
            t[2][j] += fc[s][gidx]
    for cell, (n, up, tot) in sorted(tally.items()):
        print(
            f"  {cell}: {n} wells; "
            + ", ".join(f"{sym[g]} ({tier[g]}) up in {up[j]}, mean {tot[j] / n:+.2f}" for j, g in enumerate(want))
        )


if __name__ == "__main__":
    main()
