#!/usr/bin/env python3
"""The OQ-13 funnel over annotated FULL TEXT instead of query snippets.

Reads BioC JSON fetched by fetch_fulltext.py. Identity of a gene or a chemical
comes from PubTator's own annotation (an NCBI gene id, a MeSH id) at a character
offset -- never from a regex over the prose. That is the one thing the earlier
ceiling probe could not do, because a highlight snippet carries markup instead
of offsets.

    python3 -I fulltext_funnel.py <fulltext_dir> [--dump candidates.json]

Measured 2026-10-30 over 666 PMC articles (`D-041`):

    213,096 sentences
      8,028 carrying a magnitude (N-fold or N%)
        407 candidate effect statements
            ... of which 391 a strict "annotated here" gate would find, 36 with
            the gene and 62 with the chemical recovered from the passage, and 60
            carrying a chemical with no MeSH id at all -- recognised, not
            normalised, so invariant 7 can never emit it.

For contrast, the same filters over the `text_hl` snippets the cache already
held yield 60 candidates from 4,134 papers. The text was never the limit; the
retrieval was, and `effect_size_ceiling.py` measured the snippets.

Two findings worth reading off the output:

  * 65.1% of candidate sentences name exactly ONE non-vehicle chemical, so
    attribution there has nothing to confuse. The other 34.9% name two or more
    and a nearest-chemical rule is a guess.
  * 152 of 869 distinct (pmid, chemical, gene) pairs carry more than one
    magnitude and 62 differ only by measurand -- PMID 22028826 reports
    nabumetone on utrophin at 1.8-fold (mRNA), 1.2-fold (protein) and 3.5-fold
    (promoter), all correct. An effect size without a measurand is ambiguous
    between contradictory numbers.

`measurand_of` here is a keyword heuristic and is WRONG on the known-answer
case: it labels the 1.2-fold protein result "mrna" because the word appears in
a trailing clause. That is the argument for taking the measurand from an
extractor's own quote, not for a better keyword list.

Precision is NOT measured here. `bench/extract/effect_size_gold.yaml` holds the
hand-read of 40 of these candidates: 18 usable, 22 wrong across five classes.
"""
import glob, json, os, re, sys
from collections import Counter, defaultdict

# Sections where a measured result is reported. INTRO/DISCUSS carry numbers
# quoted from other papers; REF carries cited titles; METHODS carries protocol
# quantities. Keeping them apart is the point.
RESULT_SECTIONS = {"RESULTS", "FIG", "TABLE", "ABSTRACT", "SUPPL"}

MAGNITUDE = re.compile(r"(?<![\w.])(\d+(?:\.\d+)?)\s*(?:\+/-|±)?\s*(?:\d+(?:\.\d+)?)?\s*[-\s]?fold", re.I)
PERCENT = re.compile(r"(?<![\w.])(\d+(?:\.\d+)?)\s*%")
PLUS_MINUS = re.compile(r"(\d+(?:\.\d+)?)\s*(?:\+/-|±)\s*\d+(?:\.\d+)?\s*[-\s]?fold", re.I)

DIRECTION = re.compile(
    r"\b(increas\w*|decreas\w*|upregulat\w*|up-regulat\w*|downregulat\w*|"
    r"down-regulat\w*|induc\w*|reduc\w*|elevat\w*|enhanc\w*|suppress\w*|inhibit\w*)\b", re.I)

# A number can sit in a sentence and not be a measured effect of a compound on
# a gene. Each of these is observed in the corpus, not imagined.
NOT_A_MEASUREMENT = re.compile(
    r"\b(previous(ly)? (studies|reported|shown)|is sufficient|would be sufficient|"
    r"has been (shown|reported)|it is (thought|believed)|we (aimed|sought)|"
    r"in order to|threshold|required for correction|estimated to)\b", re.I)
NEGATION = re.compile(
    r"\b(neither|nor\b|did not|was not|were not|no (significant )?(change|effect|"
    r"increase|decrease)|unaffected|unchanged|failed to)\b", re.I)
NOT_AN_EFFECT_SIZE = re.compile(
    r"\b(p\s*[<>=]|p-?value|fdr|q-?value|z-?score|enrichment score|\brank\b|"
    r"odds ratio|hazard ratio|confidence interval)\b", re.I)

# Probe-only heuristic. In the shipped route the measurand must come from the
# extractor's verbatim quote and be verified, not guessed by keyword.
MEASURAND = [
    ("promoter_reporter", re.compile(r"\b(promoter|reporter|luciferase|construct)\b", re.I)),
    ("mrna",             re.compile(r"\b(mrna|transcript|qpcr|rt-?pcr|transcription)\b", re.I)),
    ("protein",          re.compile(r"\b(protein|western|immunoblot|immunostain)\b", re.I)),
    ("activity",         re.compile(r"\b(activity|enzymatic|flux|uptake|current)\b", re.I)),
]
VEHICLE = {"MESH:D004121"}  # DMSO -- a comparator, never the agent


def normalised(ident):
    """None for a mention PubTator recognised and could not normalise.

    The API writes that as the string "-", and 20.0% of chemical mentions in
    candidate sentences are in that state. Mirrors `normalised_identifier` in
    crates/sources/src/bioc.rs; the two must agree or this probe is measuring a
    different funnel from the one the pipeline sees.
    """
    if ident is None:
        return None
    t = str(ident).strip()
    return None if t in ("", "-") or t.lower() in ("none", "null") else t


def sentences(text, base):
    """(sentence, absolute_start, absolute_end), offsets into the document."""
    out, start = [], 0
    for m in re.finditer(r"(?<=[.;])\s+", text):
        out.append((text[start:m.start()], base + start, base + m.start()))
        start = m.end()
    if start < len(text):
        out.append((text[start:], base + start, base + len(text)))
    return out


def resolve_in_sentence(sent, inside, passage_anns, kind):
    """Mirror of BiocPassage::resolve_in_sentence (crates/sources/src/bioc.rs).

    Mentions of `kind` annotated in this sentence, plus occurrences the tagger
    missed whose identical surface form it normalised elsewhere in the same
    passage. Each carries its grounding tier, and the weaker one is never
    reported as the stronger.
    """
    out = [(normalised(a[3]), a[4], "annotated_here")
           for a in inside if a[2] == kind and normalised(a[3])]
    taken = [(a[0] - 0, a[4]) for a in inside if a[2] == kind]
    low = sent.lower()
    forms = sorted({(normalised(a[3]), a[4]) for a in passage_anns
                    if a[2] == kind and normalised(a[3])},
                   key=lambda f: -len(f[1]))
    for ident, form in forms:
        if not form:
            continue
        needle = form.lower()
        start = 0
        while True:
            pos = low.find(needle, start)
            if pos < 0:
                break
            start = pos + len(needle)
            before_ok = pos == 0 or not low[pos - 1].isalnum()
            after = pos + len(needle)
            after_ok = after >= len(low) or not low[after].isalnum()
            if not (before_ok and after_ok):
                continue
            if any(t[1].lower() == needle for t in taken):
                continue
            out.append((ident, form, "same_form_in_passage"))
            break
    return out


def measurand_of(sentence):
    for name, rx in MEASURAND:
        if rx.search(sentence):
            return name
    return "unspecified"


def main():
    ft_dir = sys.argv[1]
    dump = None
    if "--dump" in sys.argv:
        dump = sys.argv[sys.argv.index("--dump") + 1]

    files = sorted(glob.glob(os.path.join(ft_dir, "*.json")))
    n = dict.fromkeys(
        ["docs", "passages", "sentences", "magnitude", "in_result_section",
         "has_gene", "has_chemical", "has_direction", "survives_filters",
         "gene_recovered_by_resolution", "chemical_recovered_by_resolution",
         "strict_only_survivors", "unnormalised_chemical_present"], 0)
    sections = Counter()
    rejected = Counter()
    chem_per_sentence = Counter()
    candidates = []

    for path in files:
        try:
            with open(path, encoding="utf-8") as fh:
                blob = json.load(fh)
        except (OSError, ValueError):
            continue
        docs = blob.get("PubTator3") or []
        for d in docs:
            n["docs"] += 1
            pmid = str(d.get("pmid") or d.get("id"))
            for p in d.get("passages") or []:
                n["passages"] += 1
                sec = (p["infons"].get("section_type") or p["infons"].get("type") or "?").upper()
                sections[sec] += 1
                if sec == "REF":
                    continue
                text, base = p.get("text", ""), p.get("offset", 0)
                anns = []
                for a in p.get("annotations") or []:
                    loc = a["locations"][0]
                    anns.append((loc["offset"], loc["offset"] + loc["length"],
                                 a["infons"].get("type"), a["infons"].get("identifier"), a["text"]))
                for sent, s0, s1 in sentences(text, base):
                    n["sentences"] += 1
                    mag = MAGNITUDE.search(sent) or PERCENT.search(sent)
                    if not mag:
                        continue
                    n["magnitude"] += 1
                    inside = [a for a in anns if s0 <= a[0] < s1]
                    strict_genes = {(a[3], a[4]) for a in inside
                                    if a[2] == "Gene" and normalised(a[3])}
                    strict_chems = {(a[3], a[4]) for a in inside
                                    if a[2] == "Chemical" and normalised(a[3])}
                    unnormalised_chems = {a[4] for a in inside
                                          if a[2] == "Chemical" and not normalised(a[3])}
                    rg = resolve_in_sentence(sent, inside, anns, "Gene")
                    rc = resolve_in_sentence(sent, inside, anns, "Chemical")
                    genes = {(i, t) for i, t, _ in rg}
                    chems = {(i, t) for i, t, _ in rc}
                    if genes and not strict_genes:
                        n["gene_recovered_by_resolution"] += 1
                    if chems and not strict_chems:
                        n["chemical_recovered_by_resolution"] += 1
                    if sec in RESULT_SECTIONS:
                        n["in_result_section"] += 1
                    if genes:
                        n["has_gene"] += 1
                    if chems:
                        n["has_chemical"] += 1
                    if DIRECTION.search(sent):
                        n["has_direction"] += 1

                    if sec not in RESULT_SECTIONS:
                        rejected[f"not a result section ({sec})"] += 1
                        continue
                    if not genes:
                        rejected["no annotated gene in the sentence"] += 1
                        continue
                    if not chems:
                        rejected["no annotated chemical in the sentence"] += 1
                        continue
                    if not DIRECTION.search(sent):
                        rejected["no direction word"] += 1
                        continue
                    if NEGATION.search(sent):
                        rejected["negation / no-effect wording"] += 1
                        continue
                    if NOT_A_MEASUREMENT.search(sent):
                        rejected["a literature threshold, not a measurement"] += 1
                        continue
                    if NOT_AN_EFFECT_SIZE.search(sent):
                        rejected["statistic that is not an effect size (D-033)"] += 1
                        continue

                    n["survives_filters"] += 1
                    if unnormalised_chems:
                        n["unnormalised_chemical_present"] += 1
                    if strict_genes and strict_chems:
                        n["strict_only_survivors"] += 1
                    non_vehicle = {c for c in chems if c[0] not in VEHICLE}
                    chem_per_sentence[len(non_vehicle)] += 1
                    pm = PLUS_MINUS.search(sent)
                    candidates.append({
                        "pmid": pmid, "section": sec,
                        "genes": sorted(genes), "chemicals": sorted(non_vehicle),
                        "magnitude": pm.group(1) if pm else mag.group(1),
                        "unit": "fold" if "fold" in mag.group(0).lower() else "percent",
                        "measurand": measurand_of(sent),
                        "quote": re.sub(r"\s+", " ", sent).strip(),
                    })

    print(f"full-text documents parsed                      : {n['docs']}")
    print(f"  passages (REF excluded from here on)          : {n['passages']}")
    print(f"  sentences                                     : {n['sentences']}")
    print(f"  with a magnitude (N-fold or N%)               : {n['magnitude']}")
    print(f"    ... in a results/figure/table section       : {n['in_result_section']}")
    print(f"    ... with >=1 PubTator-annotated gene        : {n['has_gene']}")
    print(f"    ... with >=1 PubTator-annotated chemical    : {n['has_chemical']}")
    print(f"    ... with a direction word                   : {n['has_direction']}")
    for reason, c in rejected.most_common():
        print(f"      rejected: {reason:48s} {c}")
    print(f"  CANDIDATE effect statements                   : {n['survives_filters']}")
    print(f"    ... that a strict annotated-here gate finds   : {n['strict_only_survivors']}")
    print(f"    ... gene recovered from the passage           : {n['gene_recovered_by_resolution']}")
    print(f"    ... chemical recovered from the passage       : {n['chemical_recovered_by_resolution']}")
    print(f"    ... carrying a chemical with no MeSH id       : {n['unnormalised_chemical_present']}"
          "   <- no accession, so invariant 7 can never emit it")
    print()
    print("section distribution:", dict(sections.most_common(12)))
    print()
    print("non-vehicle chemicals annotated in a candidate sentence:")
    tot = sum(chem_per_sentence.values()) or 1
    for k in sorted(chem_per_sentence):
        lab = {0: "0  <- agent is not a chemical (cRNA, siRNA, exercise...)",
               1: "1  <- attribution is unambiguous"}.get(k, f"{k}  <- a nearest-chemical guess is a coin flip")
        print(f"  {lab:60s} {chem_per_sentence[k]:5d}  ({100*chem_per_sentence[k]/tot:.1f}%)")

    # The multi-measurand problem, measured: one paper, one pair, several numbers.
    by_pair = defaultdict(set)
    for c in candidates:
        for g in c["genes"]:
            for ch in c["chemicals"]:
                by_pair[(c["pmid"], ch[0], g[0])].add((c["magnitude"], c["unit"], c["measurand"]))
    multi = {k: v for k, v in by_pair.items() if len(v) > 1}
    print()
    print(f"distinct (pmid, chemical, gene) pairs            : {len(by_pair)}")
    print(f"  carrying more than one magnitude              : {len(multi)}")
    print(f"  ... of which differ only by measurand         : "
          f"{sum(1 for v in multi.values() if len({m for _,_,m in v}) > 1)}")

    if dump:
        with open(dump, "w", encoding="utf-8") as fh:
            json.dump(candidates, fh, indent=1)
        print(f"\ncandidates written to {dump}")


if __name__ == "__main__":
    main()
