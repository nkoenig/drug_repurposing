#!/usr/bin/env python3
"""Fetch PubTator3 annotated FULL TEXT for cached PMIDs that have a PMCID.

Writes into a scratchpad directory, never into .dr-cache: a Python probe must
not populate the pipeline's provenance-carrying cache (CLAUDE.md, invariant 4).
Restartable -- it skips files already present.

    python3 -I fetch_fulltext.py <cache_root> <out_dir> [max]
"""
import glob, json, os, sys, time, urllib.error, urllib.request

API = "https://www.ncbi.nlm.nih.gov/research/pubtator3-api/publications/export/biocjson"


def cached_pmids_with_pmc(cache_root):
    seen = {}
    for p in glob.glob(os.path.join(cache_root, "pubtator", "*", "*.json")):
        try:
            with open(p, encoding="utf-8") as fh:
                blob = json.load(fh)
        except (OSError, ValueError):
            continue
        if not isinstance(blob, dict):
            continue
        for r in blob.get("results") or []:
            if isinstance(r, dict) and r.get("pmcid") and r.get("pmid"):
                seen.setdefault(str(r["pmid"]), r["pmcid"])
    return seen


def main():
    cache_root, out_dir = sys.argv[1], sys.argv[2]
    cap = int(sys.argv[3]) if len(sys.argv) > 3 else 0
    os.makedirs(out_dir, exist_ok=True)
    pmids = sorted(cached_pmids_with_pmc(cache_root), key=int)
    if cap:
        pmids = pmids[:cap]
    todo = [p for p in pmids if not os.path.exists(os.path.join(out_dir, f"{p}.json"))]
    print(f"{len(pmids)} pmids with a pmcid; {len(todo)} to fetch", flush=True)

    ok = empty = failed = 0
    for i, pmid in enumerate(todo, 1):
        url = f"{API}?pmids={pmid}&full=true"
        for attempt in range(3):
            try:
                with urllib.request.urlopen(url, timeout=90) as resp:
                    body = resp.read().decode("utf-8", "replace")
                break
            except (urllib.error.URLError, TimeoutError, OSError) as exc:
                body = None
                if attempt == 2:
                    print(f"  FAIL {pmid}: {exc}", flush=True)
                time.sleep(1.5 * (attempt + 1))
        if body is None:
            failed += 1
        elif len(body.strip()) < 40:
            empty += 1          # never written: an empty body must not be frozen (OQ-17)
        else:
            with open(os.path.join(out_dir, f"{pmid}.json"), "w", encoding="utf-8") as fh:
                fh.write(body)
            ok += 1
        time.sleep(0.4)         # <=3 req/s is NCBI's ask without a key
        if i % 50 == 0:
            print(f"  {i}/{len(todo)}  ok={ok} empty={empty} failed={failed}", flush=True)
    print(f"done: ok={ok} empty={empty} failed={failed}", flush=True)


if __name__ == "__main__":
    main()
