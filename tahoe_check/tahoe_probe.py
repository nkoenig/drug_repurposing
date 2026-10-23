#!/usr/bin/env python3
"""
One-off probe: can Tahoe-100M cancer-line data serve as a prior for a
neuronally-biased target (CDKL2), the way it would need to for Layer 2
to use it as a shortlisting step?

Throwaway diagnostic. NOT platform code -- the platform is Rust.

Stages:
  tree   list the parquet shards and their sizes (cheap, do this first)
  genes  confirm the genes of interest exist in Tahoe's gene set
  probe  is CDKL2 expressed at all? runs on a few shards only (cheap)
  rank   full ranking of all drugs by effect on a gene (expensive)

Usage:
  python3 tahoe_probe.py tree
  python3 tahoe_probe.py genes
  python3 tahoe_probe.py probe --shards 3
  python3 tahoe_probe.py rank --gene CDKL2
"""
import argparse, json, sys, urllib.request

try:
    import duckdb
except ImportError:
    sys.exit("need duckdb:  pip install duckdb --break-system-packages")

DATASET = "tahoebio/Tahoe-100M"
# Layout moved: as of 2026-10-22 the DE tables and the metadata parquets live
# under metadata/, not at the repo root. The original paths 404.
DE_DIR  = "metadata/pseudobulk_differential_expression"
GENE_DIR = "metadata"
GENES   = ["CDKL2", "CDKL5", "ADSS2", "ADSS1", "ADSS", "ADSSL1"]
WATCH   = ["Allopurinol", "Metformin"]
API     = "https://huggingface.co/api/datasets"
RESOLVE = f"https://huggingface.co/datasets/{DATASET}/resolve/main"


def list_files(subdir):
    """Return [(path, size_bytes)] for parquet files under subdir in the HF repo."""
    url = f"{API}/{DATASET}/tree/main/{subdir}?recursive=1"
    req = urllib.request.Request(url, headers={"User-Agent": "tahoe-probe"})
    with urllib.request.urlopen(req, timeout=120) as r:
        entries = json.load(r)
    return [(e["path"], e.get("size", 0))
            for e in entries
            if e.get("type") == "file" and e["path"].endswith(".parquet")]


def con():
    c = duckdb.connect()
    c.execute("INSTALL httpfs; LOAD httpfs;")
    c.execute("SET enable_progress_bar=true;")
    return c


def urls(files):
    """Remote URLs for the shards.

    NOTE (2026-10-22): passing these straight to DuckDB `read_parquet` makes it
    issue thousands of HTTP range requests, and HuggingFace rate-limits
    anonymous IPs at 3,000 requests per 300s window. A 3-shard probe exhausts
    it and fails mid-query with a SerializationException wrapping an HTTP 429.
    Prefer --local against whole shards fetched with curl (one request each).
    """
    return [f"{RESOLVE}/{p}" for p, _ in files]


def local_or_remote(a, files):
    """Shard paths to query: a local directory if given, else remote URLs."""
    if getattr(a, "local", None):
        import glob as _glob
        found = sorted(_glob.glob(f"{a.local}/*.parquet"))
        if not found:
            sys.exit(f"no parquet files in {a.local}")
        return found
    return urls(files)


def cmd_tree(a):
    files = list_files(DE_DIR)
    total = sum(s for _, s in files)
    print(f"{len(files)} parquet shards, {total/1e9:.1f} GB total\n")
    for p, s in files[:25]:
        print(f"  {s/1e6:9.1f} MB  {p}")
    if len(files) > 25:
        print(f"  ... and {len(files)-25} more")
    print("\nIf shard names encode drug or plate, say so -- it makes 'rank' far cheaper.")


def cmd_genes(a):
    files = [f for f in list_files(GENE_DIR) if "gene_metadata" in f[0]]
    if not files:
        print("no gene_metadata parquet found; skip to 'probe'")
        return
    c = con()
    q = f"""
      SELECT * FROM read_parquet({urls(files)!r})
      WHERE upper(CAST(COLUMNS('.*(gene|symbol|name).*') AS VARCHAR))
            IN ({','.join(repr(g) for g in GENES)})
    """
    try:
        print(c.execute(q).df().to_string())
    except Exception as e:
        print(f"column guess failed ({e}); dumping schema instead:\n")
        print(c.execute(f"DESCRIBE SELECT * FROM read_parquet({urls(files)!r})").df().to_string())


def cmd_probe(a):
    files = list_files(DE_DIR)[: a.shards] if not getattr(a, "local", None) else []
    shards = local_or_remote(a, files)
    print(f"probing {len(shards)} shard(s): {shards}\n")
    c = con()
    glist = ",".join(repr(g) for g in GENES)
    q = f"""
      SELECT gene_name,
             count(*)                              AS n_rows,
             round(max(baseMean), 2)               AS max_baseMean,
             round(median(baseMean), 3)            AS med_baseMean,
             count(*) FILTER (WHERE baseMean > 1)  AS n_expressed,
             count(*) FILTER (WHERE log2FoldChange IS NOT NULL) AS n_testable
      FROM read_parquet({shards!r})
      WHERE gene_name IN ({glist})
      GROUP BY gene_name ORDER BY max_baseMean DESC
    """
    df = c.execute(q).df()
    print(df.to_string(index=False) if len(df) else "NONE of the genes appear in these shards.")
    print("\nREAD: max_baseMean at/near 0 and n_testable 0 => not expressed in these lines")
    print("      => Tahoe cannot serve as a prior for that target; screens are mandatory.")


def cmd_rank(a):
    files = [] if getattr(a, "local", None) else list_files(DE_DIR)
    if a.shards and files:
        files = files[: a.shards]
    shards = local_or_remote(a, files)
    print(f"ranking {a.gene} across {len(shards)} shard(s) -- this is the expensive one\n")
    c = con()
    q = f"""
      WITH g AS (
        SELECT drug, log2FoldChange, padj, baseMean
        FROM read_parquet({shards!r})
        WHERE gene_name = '{a.gene}'
      )
      SELECT drug,
             round(median(log2FoldChange), 3) AS med_lfc,
             count(*) FILTER (WHERE padj < 0.1 AND log2FoldChange > 0) AS n_sig_up,
             count(*) AS n_tests,
             round(median(baseMean), 2) AS med_base
      FROM g GROUP BY drug HAVING count(*) > 0 ORDER BY med_lfc DESC
    """
    df = c.execute(q).df()
    out = f"tahoe_rank_{a.gene}.csv"
    df.to_csv(out, index=False)
    print(df.head(25).to_string(index=False))
    print(f"\n... {len(df)} drugs total, written to {out}\n")
    for w in WATCH:
        hit = df.index[df["drug"].str.lower() == w.lower()]
        if len(hit):
            i = int(hit[0])
            print(f"  {w}: rank {i+1} of {len(df)}  (med_lfc={df.iloc[i]['med_lfc']}, "
                  f"n_sig_up={df.iloc[i]['n_sig_up']})")
        else:
            print(f"  {w}: not present in this drug panel")
    print("\nREAD: allopurinol in the top ~20 for CDKL2 => cancer-line data is a usable prior.")
    print("      Buried => the prior does not transfer across tissue.")


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("tree").set_defaults(fn=cmd_tree)
    sub.add_parser("genes").set_defaults(fn=cmd_genes)
    p = sub.add_parser("probe"); p.add_argument("--shards", type=int, default=3)
    p.add_argument("--local", help="directory of already-downloaded shards; "
                                   "avoids the HF range-request rate limit")
    p.set_defaults(fn=cmd_probe)
    r = sub.add_parser("rank");  r.add_argument("--gene", default="CDKL2")
    r.add_argument("--shards", type=int, default=0)
    r.add_argument("--local", help="directory of already-downloaded shards")
    r.set_defaults(fn=cmd_rank)
    a = ap.parse_args(); a.fn(a)
