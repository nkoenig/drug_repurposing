#!/usr/bin/env python3
"""Throwaway probe: how many cached openFDA labels could supply a peak blood
level for `--exposure` (`D-087`).

Read-only. It reads `.dr-cache/openfda/` and writes nothing. It counts with
regular expressions, so its figures are an upper bound on what the pipeline's
reader and `dr_sources::label_peak::check` would keep, not a measurement of
them.

    python3 -I bench/extract/label_peak_coverage.py [path to .dr-cache]
"""
import glob
import json
import re
import sys

cache = sys.argv[1] if len(sys.argv) > 1 else ".dr-cache"

labels = {}
for path in glob.glob(f"{cache}/openfda/*/*.json"):
    try:
        doc = json.load(open(path))
    except (OSError, ValueError):
        continue
    body = doc.get("body", doc) if isinstance(doc, dict) else None
    if isinstance(body, str):
        try:
            body = json.loads(body)
        except ValueError:
            continue
    if not isinstance(body, dict):
        continue
    for record in body.get("results") or []:
        if record.get("set_id"):
            labels[record["set_id"]] = record

UNIT = r"(?:ng|mcg|ug|µg|μg|mg)\s*/\s*(?:mL|L)|(?:n|u|µ|μ|m)M\b|(?:n|u|µ|μ|m)mol\s*/\s*L"
FIGURE = re.compile(rf"\d[\d,]*(?:\.\d+)?\s?(?:{UNIT})")
PEAK = re.compile(r"\bC\s?max\b|\b(?:peak|maximum|maximal)\b[^.]{0,40}\b(?:plasma|serum|blood)\b|\b(?:plasma|serum|blood)\b[^.]{0,40}\b(?:peak|maximum)\b", re.I)
TISSUE = re.compile(r"cerebrospinal|\bCSF\b|blood-brain|brain (?:tissue|concentration|level)|muscle (?:tissue|concentration|level)", re.I)
WEIGHT = re.compile(r"molecular weight\s*(?:is|of|:|=)?\s*(?:approximately|about)?\s*(\d+(?:\.\d+)?)(\s*,\d|\s*k|\s*(?:to|-|–)\s*\d)?", re.I)


def one_weight(record):
    """Mirrors `stated_molecular_weight`: exactly one, and not a protein's."""
    found = []
    for number, bad in WEIGHT.findall(" ".join(record.get("description", []))):
        if bad:
            return False
        value = float(number)
        if value >= 10 and not any(abs(value - f) < 0.05 for f in found):
            found.append(value)
    return len(found) == 1


def approved(record):
    return any(
        n.startswith(("NDA", "ANDA", "BLA"))
        for n in record.get("openfda", {}).get("application_number", [])
    )


def single(record):
    """Mirrors `OpenFdaLabel::is_single_ingredient`."""
    block = record.get("openfda", {})
    name = (block.get("generic_name") or block.get("substance_name") or ["unknown"])[0]
    return len(block.get("substance_name", [])) <= 1 and " AND " not in name.upper()


def pk_text(record):
    for key in ("pharmacokinetics", "clinical_pharmacology"):
        text = " ".join(record.get(key, []))
        if text.strip():
            return text
    return ""


def peak_sentence(text):
    return any(PEAK.search(s) and FIGURE.search(s) for s in re.split(r"(?<=[.;])\s+", text))


def is_mass(text):
    return any(
        PEAK.search(s) and re.search(r"\d\s?(?:ng|mcg|ug|µg|μg|mg)\s*/", s)
        for s in re.split(r"(?<=[.;])\s+", text)
    )


pool = [r for r in labels.values() if single(r) and approved(r)]
substances = {tuple(r.get("openfda", {}).get("substance_name", [])) for r in pool}
with_pk = [r for r in pool if pk_text(r)]
with_peak = [r for r in with_pk if peak_sentence(pk_text(r))]
usable = [r for r in with_peak if one_weight(r) or not is_mass(pk_text(r))]
tissue = [r for r in with_pk if TISSUE.search(pk_text(r))]

print(f"distinct cached labels                                   {len(labels)}")
print(f"single-ingredient and approved (NDA, ANDA or BLA)        {len(pool)}  ({len(substances)} distinct substances)")
print(f"  with a pharmacokinetics or clinical-pharmacology text  {len(with_pk)}")
print(f"  a sentence naming a peak beside a concentration figure {len(with_peak)}")
print(f"  ... and exactly one stated weight when it is by mass   {len(usable)}")
print(f"  text mentioning a CSF, brain or muscle level           {len(tissue)}")
