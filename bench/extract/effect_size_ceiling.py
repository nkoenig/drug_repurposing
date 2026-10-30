#!/usr/bin/env python3
"""Measure the ceiling of DETERMINISTIC effect-size extraction (`OQ-13`).

Throwaway diagnostic probe, per `CLAUDE.md`'s third Python exemption. It never
produces a score the pipeline consumes and nothing imports it. It exists to
answer one question with a number instead of an opinion:

    can Slot 2 be filled by parsing the text we already retrieve?

Run:
    python3 -I bench/extract/effect_size_ceiling.py [--cache .dr-cache] [--show 12]

The answer it returned on 2026-10-30, over 21,086 cached PubTator documents, is
**no** -- and the interesting part is *where* it fails. Three funnels:

  21,086 documents carrying title/abstract text
     126 sentences with any quantitative effect statement        (0.6%)
      73 where the number modifies a phrase that IS a gene       (strict)
      60 after rejecting negation wording and chemical-free text

The gene side works. The **agent** side does not, and that is the whole finding:
a deterministic pattern can establish *what changed* but not *what changed it*,
because that needs the sentence's causal structure. Hand-read of 10 of the 60:

  CORRECT
    PMID 20109533  memantine -> SERPINF1  3.5-fold
      "PEDF mRNA expression increased significantly by 3.5-fold at 1 day
       after the injection of memantine."
    PMID 22028826  nabumetone -> UTRN  1.2-fold
      "Nabumetone treatment resulted in a 1.2-fold increase in [utrophin]"
      -- and this one matters: UTRN is the target Layer 1 ranked first for
      BM-M001 (Duchenne), and nabumetone is an approved NSAID. It is exactly
      the Slot 2 evidence that entry is missing.

  WRONG, and each in a different way
    PMID 15534073  valsartan -> AGT  47-fold
      "Renal interstitial Ang II increased by 47-fold in response to LS and
       increased further in response to valsartan" -- *LS* (low sodium) caused
       the 47-fold. The extractor credits the nearest chemical.
    PMID 10942735  furosemide -> SLC12A5  20-fold
      "KCC2 cRNA induced a 20-fold increase in Cl(-)-dependent,
       furosemide-sensitive uptake" -- the agent is a cRNA injection and the
       thing that changed is uptake. Furosemide is an adjective here.
    PMID 9453327   ANG II increased 2-fold *by ANG II infusion* -- self-
      referential; the chemical picked is unrelated to the change.
    PMID 12560337  "a 1.9 +/- 0.1-fold increase" -> extracted **0.1**, the
      standard deviation. A parsing bug, fixed below, and a reminder that the
      number is as easy to get wrong as the attribution.

So roughly 2 of 10 sampled are usable. Shipping this into Slot 2 would put a
fabricated effect size behind ~4 of every 5 fills, which is the one thing
`CLAUDE.md` says destroys the project's value, and it is `D-033`'s error a third
time: a number that sits near the right words is not the effect you asked for.

What the numbers argue for instead is the route invariant 5 already permits --
a model that *extracts and cites* while deterministic code scores. That is what
`sidecar/paperqa/` was reserved for and what `D-021` closed as moot on two
anchors whose papers a human had already read. See `D-040`.
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import re
import sys
from collections import Counter

# The number must modify a phrase that IS a gene. Co-occurrence in a sentence is
# not attribution: on the looser pattern, PMID 2879843 ("Neither dibutyryl cAMP
# nor glucocorticoids affected glucagon mRNA, while inducing a 5-fold increase
# in somatostatin") yields "5-fold increase in glucagon", the inverse of what
# the sentence says.
STRICT = [
    re.compile(
        r"(?P<n>\d+(?:\.\d+)?)[-\s]?fold\s+"
        r"(?P<dir>increase|decrease|induction|reduction|up-?regulation|down-?regulation)"
        r"\s+in\s+(?:the\s+)?@?<?m?>?GENE_(?P<g>[A-Za-z0-9-]+)",
        re.I,
    ),
    re.compile(
        r"@?<?m?>?GENE_(?P<g>[A-Za-z0-9-]+)[^.;]{0,60}?"
        r"\b(?P<dir>increased|decreased|reduced|induced|elevated)\b"
        r"[^.;]{0,20}?(?P<n>\d+(?:\.\d+)?)[-\s]?fold",
        re.I,
    ),
]

# "Neither X nor Y affected Z" is a *negative* result, which `D-015` makes a
# scored negative and which must never be read as an effect size.
NEGATION = re.compile(
    r"\b(neither|nor|did not|was not|were not|"
    r"no (?:significant )?(?:change|effect|increase|decrease)|unaffected|unchanged)\b",
    re.I,
)

# `D-033`'s class, restated at the parsing layer: none of these is an effect
# size, however close to the gene it sits.
NOT_AN_EFFECT_SIZE = re.compile(
    r"\b(p\s*[<>=]|p-?value|fdr|q-?value|z-?score|enrichment score|"
    r"\brank\b|odds ratio|hazard ratio|confidence interval)\b",
    re.I,
)

# "1.9 +/- 0.1-fold" must yield 1.9, not 0.1. The naive pattern takes the number
# nearest the word "fold", which is the standard deviation.
PLUS_MINUS = re.compile(r"(\d+(?:\.\d+)?)\s*(?:\+/-|±)\s*\d+(?:\.\d+)?\s*[-\s]?fold", re.I)

CHEMICAL = re.compile(r"@?<?m?>?CHEMICAL_([A-Za-z0-9_.:-]+)")
MARKUP = re.compile(r"</?[a-z][^>]*>")


def clean(sentence: str) -> str:
    out = MARKUP.sub("", sentence)
    out = re.sub(r"@+", "", out)
    return re.sub(r"\s+", " ", out).strip()


def documents(cache: str):
    for path in glob.glob(os.path.join(cache, "pubtator", "*", "*.json")):
        try:
            with open(path, encoding="utf-8") as fh:
                blob = json.load(fh)
        except (OSError, ValueError):
            continue
        if not isinstance(blob, dict):
            continue
        for rec in blob.get("results") or []:
            if isinstance(rec, dict):
                yield rec


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--cache", default=".dr-cache")
    ap.add_argument("--show", type=int, default=12)
    args = ap.parse_args()

    if not os.path.isdir(os.path.join(args.cache, "pubtator")):
        print(f"no pubtator cache under {args.cache!r}", file=sys.stderr)
        return 2

    docs = texted = any_quant = strict = 0
    rejected = Counter()
    kept = []

    for rec in documents(args.cache):
        docs += 1
        text = " ".join(str(rec.get(k, "")) for k in ("title", "text_hl", "abstract"))
        if not text.strip():
            continue
        texted += 1
        for sentence in re.split(r"(?<=[.;])\s+", text):
            if re.search(r"\d+(?:\.\d+)?\s*[-\s]?fold|\d+\s?%", sentence, re.I):
                any_quant += 1
            hit = next((m for rx in STRICT if (m := rx.search(sentence))), None)
            if hit is None:
                continue
            strict += 1

            if NEGATION.search(sentence):
                rejected["negation or no-effect wording"] += 1
                continue
            if NOT_AN_EFFECT_SIZE.search(sentence):
                rejected["statistic that is not an effect size (D-033)"] += 1
                continue
            chems = CHEMICAL.findall(sentence)
            if not chems:
                rejected["no chemical named in the sentence"] += 1
                continue

            # Repair the +/- case before reporting the magnitude.
            magnitude = hit.group("n")
            pm = PLUS_MINUS.search(sentence)
            if pm:
                magnitude = pm.group(1)
                rejected["magnitude repaired from a +/- interval"] += 0  # counted, not dropped

            kept.append(
                {
                    "pmid": rec.get("pmid"),
                    "gene": hit.group("g"),
                    "chemical": chems[0],
                    "fold": magnitude,
                    "direction": hit.group("dir").lower(),
                    "sentence": clean(sentence)[:200],
                }
            )

    print(f"cached PubTator documents                       : {docs}")
    print(f"  carrying title/abstract text                  : {texted}")
    print(f"  sentences with any quantitative statement      : {any_quant}")
    print(f"  matching a STRICT gene-is-the-subject pattern  : {strict}")
    for reason, n in rejected.most_common():
        if n:
            print(f"    rejected: {reason:46s} {n}")
    print(f"  SURVIVING                                      : {len(kept)}")
    print()
    print("The surviving set is NOT fit to fill Slot 2. The gene side is right and")
    print("the agent side is not: see this file's docstring for the hand-read of 10,")
    print("of which 2 are usable. Reported as a ceiling, never as evidence.")
    print()

    for row in kept[: args.show]:
        print(f"  PMID {row['pmid']}  {row['chemical']} -> {row['gene']}  "
              f"{row['fold']}-fold {row['direction']}")
        print(f"      {row['sentence']}")

    genes = sorted({r["gene"] for r in kept})
    print()
    print(f"distinct genes reached: {len(genes)}  {genes[:25]}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
