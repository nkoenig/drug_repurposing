#!/usr/bin/env python3
"""Throwaway probe: how many cached openFDA labels could supply a peak blood
level for the label lookup (`D-087`).

Read-only. It reads `.dr-cache/openfda/` and writes nothing. It counts with
regular expressions, so its figures are a rough estimate of what the
pipeline's reader and `dr_sources::label_peak::check` would keep, not a
measurement of them, and can err either way.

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
CLAUSE_END = re.compile(r";|\.(?!\d)")
WEIGHT = re.compile(
    r"(?:^\s*|\b(?:is|of|approximately|about|weight)\s+|[:=(]\s*)"
    r"(\d+(?:\.\d+)?)(?!\d|\.\d|[a-jl-z]|-[a-z])"
)
NOT_ONE_SMALL_MOLECULE = re.compile(r",\d|\s*k|\s*(?:to|[-\u2010-\u2014\u2212])\s*\(?\d|\s*\(\s*\d")


def one_weight(record):
    """Approximates `stated_molecular_weight`: exactly one, not a protein's.

    Like it, this refuses a clause holding two plainly-written weights -- a
    salt's and its base's, say. Without that the probe reports a weight the
    program refuses, and the coverage figure reads high.
    """
    text = " ".join(" ".join(record.get("description", [])).split()).lower()
    found = []
    for phrase in re.finditer("molecular weight", text):
        clause = CLAUSE_END.split(text[phrase.end():], maxsplit=1)[0]
        match = WEIGHT.search(clause)
        if not match:
            continue
        if len([t for t in re.split(r"[\s(),]+", clause)
                if re.fullmatch(r"\d+(\.\d+)?\.?", t or "")
                and float(t.rstrip(".")) >= 10]) > 1:
            return False
        if NOT_ONE_SMALL_MOLECULE.match(clause[match.end():]):
            return False
        value = float(match.group(1))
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
substances = {tuple(n) for r in pool if (n := r.get("openfda", {}).get("substance_name"))}
with_pk = [r for r in pool if pk_text(r)]
with_peak = [r for r in with_pk if peak_sentence(pk_text(r))]
usable = [r for r in with_peak if one_weight(r) or not is_mass(pk_text(r))]
tissue = [r for r in with_pk if TISSUE.search(pk_text(r))]

print(f"distinct cached labels                                   {len(labels)}")
print(f"single-ingredient and approved (NDA, ANDA or BLA)        {len(pool)}  ({len(substances)} distinct substances)")
print(f"  with a pharmacokinetics or clinical-pharmacology text  {len(with_pk)}")
print(f"  a sentence naming a peak beside a concentration figure {len(with_peak)}")
print(f"  ... and exactly one stated weight when it is by mass   {len(usable)}")
print(f"  text mentioning CSF, brain or muscle at all            {len(tissue)}")
