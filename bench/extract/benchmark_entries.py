#!/usr/bin/env python3
"""Build the MATRIX-derived benchmark set: labeled entries plus runnable cases.

One-off data prep, not pipeline code (D-018, D-019). Same rule as
`matrix_extract.py`: the pipeline is Rust, this exists because the inputs ship
as multi-GB Parquet and 70 MB of Orphanet XML and the harness needs a few
hundred rows out of them.

WHAT THIS RESOLVES (OQ-4)
-------------------------
OQ-4 recorded a two-way choice: hand-curate ~20 variants, or score a
disease-level arm that skips Layer 1a and measures less. Neither is necessary.
Layer 1a needs a *molecular consequence*, and ClinVar publishes pathogenic
variants with a review status and an HGVS name from which the consequence class
is readable. So each entry gets a real, cited, dated variant without anybody
guessing one and without dropping the variant gate.

The join, source by source:

  disease   everycure/disease-list  -> MONDO id, Orphanet xref, speciality flags
  gene      Orphanet en_product6    -> causal gene + HGNC/Ensembl/SwissProt ids
  variant   ClinVar variant_summary -> pathogenic variant + HGVS + review status
  zygosity  Orphanet en_product9_ages -> inheritance mode
  tissue    Orphanet en_product4    -> HPO terms -> brain / skeletal muscle
  labels    everycure/matrix-scores -> on-label, off-label, known-negative

FIVE TRAPS THIS SCRIPT EXISTS TO GET RIGHT
------------------------------------------
1. `matrix-scores` holds two row populations. 39,444,648 rows are scored
   (`rank_drug` and `source_ec_id` present). 63,454 are a label-only residue
   with NEITHER, carrying all 25,046 `is_known_positive` and all 38,408
   `is_known_negative` flags. Not one known-positive or known-negative row is
   scored. Counting labels without splitting these two populations overstates
   the usable set by an order of magnitude -- the first pass of this work
   reported 97 candidates averaging 20 labels each; the true figure is 32
   candidates and the positives come from a different column family entirely.

2. Consequently `is_known_negative` rows have NO drug name and NO MATRIX rank.
   They resolve to a name only through `drug-list.translator_id`, which holds
   the CHEBI CURIE that `scores.source` carries (27,175 of 38,408 resolve).
   They can never carry a MATRIX baseline rank, because MATRIX did not score
   them. That is a property of the label, not a bug, and it is why
   `MatrixArm::lookup` returning `None` for a negative must stay non-fatal.

3. Usable positives come from `ec_indications_list_on_label` / `_off_label`
   (1,132 / 493 rows, 651 diseases), which are mutually exclusive with the
   `is_known_*` family -- when one is set the other is NULL.

4. `rank_drug` ranks drugs within a disease; `rank_disease` ranks diseases
   within a drug. The baseline needs the former (see `matrix_extract.py`).

5. Positives join on `scores.source_ec_id` -> `drug-list.id`; negatives join on
   `scores.source` -> `drug-list.translator_id`. Using one key for both silently
   returns zero rows for the other.

WHAT IS DELIBERATELY EXCLUDED
-----------------------------
* Missense variants. `MolecularConsequence` distinguishes hypomorphic missense,
  dominant-negative and gain-of-function, and those decide whether paralog
  upregulation is permitted at all. That is not readable from an HGVS string,
  and a guess would silently decide the thing the benchmark is measuring. Genes
  whose only pathogenic variants are missense are emitted as
  `case: unavailable` with the reason, not quietly dropped.
* Cancers (`is_cancer_or_benign_tumor`) and polygenic disorders (Orphanet
  listing more than one causal gene) -- out of scope per CLAUDE.md.
* Diseases whose HPO annotations indicate neither brain nor skeletal muscle.
  An empty `target_tissues` makes `context_matches_target_tissues` return TRUE,
  so a case with no tissue would make Slot 3 trivially fillable and inflate
  emissions. Tissue is required, never defaulted.

KNOWN LIMITATION, STATED RATHER THAN HIDDEN
-------------------------------------------
Nonsense and frameshift variants are emitted as `nonsense_or_frameshift_with_nmd`.
Whether a given PTC actually triggers NMD depends on its position relative to
the final exon-exon junction, which `variant_summary.txt` does not carry. This
affects `endogenous_adaptation_plausible` only; `paralog_upregulation_permitted`
is driven by loss of function, which the Orphanet association type and the
variant class together establish. Entries record the assumption in `notes`.

The generated cases are REPRESENTATIVE, not real patients: a real pathogenic
variant in the real causal gene, assembled into a case the pipeline can run.
Every generated case file says so in its header.

Usage:
    python3 bench/extract/benchmark_entries.py \
        --scores 'data/benchmark/matrix/scores/*.parquet' \
        --drugs data/benchmark/matrix/drug-list.parquet \
        --diseases data/benchmark/matrix/disease-list.parquet \
        --product6 data/benchmark/orphanet/en_product6.xml \
        --product4 data/benchmark/orphanet/en_product4.xml \
        --product9 data/benchmark/orphanet/en_product9_ages.xml \
        --clinvar data/benchmark/clinvar/variant_summary.txt.gz \
        --out-set bench/labeled_set_matrix.yaml \
        --out-cases bench/cases \
        --queried 2026-10-22
"""

import argparse
import csv
import glob
import gzip
import os
import re
import sys
import xml.etree.ElementTree as ET

import duckdb

# Orphanet association types that mean "this gene causes this disease".
CAUSAL_TYPES = {
    "Disease-causing germline mutation(s) in": "unspecified",
    "Disease-causing germline mutation(s) (loss of function) in": "loss_of_function",
    "Disease-causing germline mutation(s) (gain of function) in": "gain_of_function",
}

# ClinVar review status -> star rating. Two stars is the floor: one submitter
# with no corroboration is not a basis for a benchmark case.
REVIEW_STARS = {
    "practice guideline": 4,
    "reviewed by expert panel": 3,
    "criteria provided, multiple submitters, no conflicts": 2,
    "criteria provided, single submitter": 1,
    "criteria provided, conflicting classifications": 0,
    "no assertion criteria provided": 0,
}
MIN_STARS = 2

# HPO term text -> affected tissue. Deliberately narrow: the pipeline's two
# anchors are a brain disease and a muscle disease, and GTEx tissue names are
# what Layer 1 and Layer 3 match against.
BRAIN_PATTERNS = (
    "seizure", "epilep", "intellectual disability", "developmental delay",
    "ataxia", "spasticity", "dystonia", "encephalopathy", "microcephaly",
    "psychomotor", "neurodegener", "cognitive", "cerebral", "cerebellar",
    "autis", "dementia", "chorea", "leukodystrophy", "hypsarrhythmia",
)
MUSCLE_PATTERNS = (
    "myopathy", "muscle weakness", "muscular dystrophy", "rhabdomyolysis",
    "myalgia", "myotonia", "elevated circulating creatine kinase",
    "periodic paralysis", "muscular hypotonia", "myoglobinuria",
    "muscle stiffness", "myopathic",
)
BRAIN_TISSUES = ["Brain_Cortex", "Brain_Frontal_Cortex_BA9", "Brain_Hippocampus"]
MUSCLE_TISSUES = ["Muscle_Skeletal"]

INHERITANCE_TO_ZYGOSITY = {
    "Autosomal recessive": ("homozygous", None),
    "Autosomal dominant": ("heterozygous", None),
    "X-linked recessive": ("hemizygous", "male"),
    "X-linked dominant": ("heterozygous", "female"),
}


def q(s):
    """YAML-quote a scalar."""
    if s is None:
        return "null"
    return '"' + str(s).replace("\\", "\\\\").replace('"', '\\"') + '"'


def block(s, indent):
    """Render a folded YAML block scalar."""
    pad = " " * indent
    words, lines, cur = str(s).split(), [], ""
    for w in words:
        if len(cur) + len(w) + 1 > 72:
            lines.append(cur)
            cur = w
        else:
            cur = f"{cur} {w}".strip()
    if cur:
        lines.append(cur)
    return ">-\n" + "\n".join(pad + ln for ln in lines)


def parse_product6(path):
    """Orphanet code -> single causal gene, or None when not monogenic."""
    out = {}
    for d in ET.parse(path).getroot().iter("Disorder"):
        genes = []
        for a in d.iter("DisorderGeneAssociation"):
            t = a.findtext("DisorderGeneAssociationType/Name")
            if t not in CAUSAL_TYPES:
                continue
            g = a.find("Gene")
            xr = {x.findtext("Source"): x.findtext("Reference") for x in g.iter("ExternalReference")}
            genes.append({
                "symbol": g.findtext("Symbol"),
                "mechanism": CAUSAL_TYPES[t],
                "assoc": t,
                "hgnc": xr.get("HGNC"),
                "ensembl": xr.get("Ensembl"),
                "swissprot": xr.get("SwissProt"),
                "omim": xr.get("OMIM"),
                "pmid": a.findtext("SourceOfValidation"),
                "locus": g.findtext("LocusList/Locus/GeneLocus"),
            })
        if genes:
            out[d.findtext("OrphaCode")] = genes
    return out


def parse_product4(path):
    """Orphanet code -> [(HPO id, term)]."""
    out = {}
    for d in ET.parse(path).getroot().iter("Disorder"):
        terms, seen = [], set()
        for a in d.iter("HPODisorderAssociation"):
            hid = a.findtext("HPO/HPOId")
            # Orphanet lists a term once per frequency annotation, so the same
            # HPO id can appear twice for one disorder.
            if not hid or hid in seen:
                continue
            seen.add(hid)
            terms.append((hid, a.findtext("HPO/HPOTerm")))
        if terms:
            out[d.findtext("OrphaCode")] = terms
    return out


def parse_product9(path):
    """Orphanet code -> [inheritance mode]."""
    out = {}
    for d in ET.parse(path).getroot().iter("Disorder"):
        modes = [n.text for n in d.iter("TypeOfInheritance") for n in n.iter("Name")]
        if modes:
            out[d.findtext("OrphaCode")] = modes
    return out


def classify_variant(row):
    """Map a ClinVar row to a MolecularConsequence, or None if not derivable.

    Reads the HGVS `Name`, never the `Type` alone: `Type == "Deletion"` covers
    both a two-codon in-frame deletion and a whole-gene deletion.
    """
    name = row["Name"] or ""
    prot = re.search(r"\(p\.[^)]*\)", name)
    cdna = re.search(r"c\.([^ (]+)", name)

    if prot:
        p = prot.group(0)
        if "Ter)" in p and "del" not in p and "dup" not in p:
            return "nonsense_or_frameshift_with_nmd", "nonsense (PTC)"
        if "fs" in p:
            return "nonsense_or_frameshift_with_nmd", "frameshift (PTC)"
        # In-frame indel or missense: mechanism not readable from the string.
        return None, None

    if cdna:
        c = cdna.group(1)
        # Canonical splice donor/acceptor: +1, +2, -1, -2 of an intron boundary.
        if re.search(r"[+-][12][A-Z]>", c) or re.search(r"[+-][12]del", c):
            return "canonical_splice_loss", "canonical splice site"

    if row["Type"] in ("copy number loss",) or (
        row["Type"] == "Deletion" and not prot and not cdna
    ):
        return "deletion_no_transcript", "gross deletion"

    return None, None


def pick_variant(variants, mechanism, mondo_id, orpha_code):
    """Best derivable pathogenic variant for THIS disease, or (None, reason).

    The disease gate matters as much as the consequence gate. Most of these
    genes cause several distinct disorders, and ClinVar's pathogenic variants
    for a gene are pooled across all of them. Picking the best-reviewed
    derivable variant without checking which disorder it is linked to pairs a
    disease with a variant that causes a different one: RYR1 malignant
    hyperthermia (MONDO:0018493) is a gain-of-function channelopathy whose
    ClinVar variants are all missense, but the gene's best-reviewed derivable
    variant is a frameshift annotated to central core myopathy. So require the
    variant's `PhenotypeIDS` to name this disease -- the field carries entries
    like `MONDO:MONDO:0018493,MedGen:C0024591,Orphanet:423`.

    The gate is the submitters' own disease annotation, not an independent
    judgement, and it is weaker where a submitter annotates one variant to
    several disorders at once. It establishes that somebody deposited this
    variant *for this disease*, which is the standard this project holds for
    any other claim; it does not establish that the variant is typical of it.
    """
    if mechanism == "gain_of_function":
        # Orphanet states the gene-level mechanism; no variant class can
        # override it, and paralog upregulation is contraindicated either way.
        return None, "gain_of_function"

    linked = [
        v for v in variants
        if mondo_id in (v.get("PhenotypeIDS") or "")
        or f"Orphanet:{orpha_code}" in (v.get("PhenotypeIDS") or "")
    ]
    if not linked:
        return None, "no_variant_linked_to_this_disease"

    scored = []
    for v in linked:
        stars = REVIEW_STARS.get(v["ReviewStatus"], 0)
        if stars < MIN_STARS:
            continue
        cons, kind = classify_variant(v)
        if not cons:
            continue
        scored.append((stars, int(v["NumberSubmitters"] or 0), cons, kind, v))
    if not scored:
        return None, "no_derivable_variant"
    scored.sort(key=lambda t: (-t[0], -t[1]))
    stars, _, cons, kind, v = scored[0]
    return {"consequence": cons, "kind": kind, "stars": stars, "row": v}, None


def tissues_for(hpo_terms):
    """Affected GTEx tissues implied by a disorder's HPO annotations."""
    text = " ".join((t or "").lower() for _, t in hpo_terms)
    tis = []
    if any(p in text for p in BRAIN_PATTERNS):
        tis += BRAIN_TISSUES
    if any(p in text for p in MUSCLE_PATTERNS):
        tis += MUSCLE_TISSUES
    return tis


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    for f in ("scores", "drugs", "diseases", "product6", "product4", "product9",
              "clinvar", "out-set", "out-cases", "queried"):
        ap.add_argument("--" + f, required=True)
    ap.add_argument("--max-negatives", type=int, default=12,
                    help="cap negatives per entry so one disease cannot dominate specificity")
    args = ap.parse_args()

    stamp = f"{args.queried}T00:00:00Z"
    shards = sorted(glob.glob(args.scores))
    con = duckdb.connect()

    # --- labels -----------------------------------------------------------
    # Positives: scored rows only, joined on source_ec_id (trap 5).
    positives = {}
    for t, name, db, rank, total, on_label in con.sql(f"""
        WITH sc AS (
            SELECT * FROM read_parquet({shards!r})
            WHERE rank_drug IS NOT NULL AND source_ec_id IS NOT NULL
        ), tot AS (SELECT target, count(*) n FROM sc GROUP BY target)
        SELECT s.target, d.name, d.drugbank_id, s.rank_drug, t.n,
               s.ec_indications_list_on_label
        FROM sc s JOIN tot t ON t.target = s.target
        JOIN '{args.drugs}' d ON d.id = s.source_ec_id
        WHERE s.ec_indications_list_on_label OR s.ec_indications_list_off_label
    """).fetchall():
        positives.setdefault(t, []).append(
            {"drug": name, "drugbank": db, "rank": rank, "of_total": total,
             "on_label": bool(on_label)})

    # Negatives: unscored residue, joined on translator_id (traps 1, 2, 5).
    negatives = {}
    for t, name, db in con.sql(f"""
        SELECT s.target, d.name, d.drugbank_id
        FROM read_parquet({shards!r}) s
        JOIN '{args.drugs}' d ON d.translator_id = s.source
        WHERE s.is_known_negative AND s.rank_drug IS NULL
    """).fetchall():
        negatives.setdefault(t, []).append({"drug": name, "drugbank": db})

    # --- reference data ---------------------------------------------------
    genes_by_orpha = parse_product6(args.product6)
    hpo_by_orpha = parse_product4(args.product4)
    inh_by_orpha = parse_product9(args.product9)

    wanted = set()
    shortlist = []
    for mid, dname, xrefs, neuro, msk, cancer in con.sql(f"""
        SELECT id, name, crossreferences, speciality_neurological,
               speciality_musculoskeletal, is_cancer_or_benign_tumor
        FROM '{args.diseases}'
    """).fetchall():
        if not xrefs or cancer or not (neuro or msk):
            continue
        code = next((p.strip().split(":", 1)[1] for p in xrefs.split(";")
                     if p.strip().startswith("Orphanet:")), None)
        if not code or code not in genes_by_orpha:
            continue
        if len(genes_by_orpha[code]) != 1:
            continue
        if not positives.get(mid) and not negatives.get(mid):
            continue
        gene = genes_by_orpha[code][0]
        shortlist.append((mid, dname, code, gene))
        wanted.add(gene["symbol"])

    # --- ClinVar (one pass over ~456 MB gz) -------------------------------
    cv = {}
    with gzip.open(args.clinvar, "rt", encoding="utf-8", errors="replace") as fh:
        for row in csv.DictReader(fh, delimiter="\t"):
            if row["GeneSymbol"] not in wanted or row["Assembly"] != "GRCh38":
                continue
            if row["ClinicalSignificance"] not in ("Pathogenic", "Pathogenic/Likely pathogenic"):
                continue
            cv.setdefault(row["GeneSymbol"], []).append(row)

    # --- build entries ----------------------------------------------------
    # Clear previously generated cases so a disease that stops qualifying does
    # not leave a stale case file behind that nothing references.
    os.makedirs(args.out_cases, exist_ok=True)
    for stale in glob.glob(os.path.join(args.out_cases, "bench_*.yaml")):
        os.remove(stale)
    shortlist.sort(key=lambda r: (-(len(positives.get(r[0], [])) * 10
                                    + len(negatives.get(r[0], []))), r[0]))
    entries, n_runnable, n_unavail = [], 0, 0

    for i, (mid, dname, code, gene) in enumerate(shortlist, start=1):
        eid = f"BM-M{i:03d}"
        sym = gene["symbol"]
        hpo = hpo_by_orpha.get(code, [])
        tis = tissues_for(hpo)
        inh = inh_by_orpha.get(code, [])
        zyg = next((INHERITANCE_TO_ZYGOSITY[m] for m in inh
                    if m in INHERITANCE_TO_ZYGOSITY), None)
        picked, why = pick_variant(cv.get(sym, []), gene["mechanism"], mid, code)

        # Order matters: report the most fundamental reason first. A
        # gain-of-function gene is declined on mechanism whether or not a
        # tissue could have been assigned, and saying "no tissue" for such a
        # disease would hide the decisive fact.
        reason = None
        if why == "gain_of_function":
            reason = (f"Orphanet annotates {sym} as 'Disease-causing germline "
                      f"mutation(s) (gain of function) in' this disorder. Paralog "
                      f"upregulation is contraindicated for gain-of-function "
                      f"lesions, so a representative loss-of-function case would "
                      f"misrepresent the mechanism.")
        elif why == "no_variant_linked_to_this_disease":
            reason = (f"ClinVar lists pathogenic {sym} variants, but none whose "
                      f"PhenotypeIDS names {mid} or Orphanet:{code}. {sym} causes "
                      f"several distinct disorders and ClinVar pools them, so "
                      f"pairing this disease with the gene's best-reviewed variant "
                      f"would assign it a variant that causes a different disease.")
        elif why == "no_derivable_variant":
            reason = (f"ClinVar links pathogenic {sym} variants to this disease, but "
                      f"none that is {MIN_STARS}-star-or-better AND whose molecular "
                      f"consequence is readable from "
                      f"its HGVS name (missense and in-frame indels are excluded "
                      f"because hypomorphic / dominant-negative / gain-of-function "
                      f"cannot be told apart from the string).")
        elif not tis:
            reason = (f"Orphanet {code} HPO annotations indicate neither brain nor "
                      f"skeletal muscle involvement, so no target tissue can be "
                      f"assigned without inventing one; an empty target_tissues "
                      f"would make Slot 3 trivially satisfiable.")
        elif not zyg:
            reason = (f"Orphanet {code} records inheritance {inh or ['none']}, which "
                      f"does not map to a single zygosity.")

        if reason is None:
            n_runnable += 1
            case_id = f"bench_{sym.lower()}_{mid.split(':')[1]}"
            case_path = os.path.join(args.out_cases, case_id + ".yaml")
            v = picked["row"]
            write_case(case_path, case_id, dname, mid, gene, v, picked, zyg, tis, hpo, code, args.queried)
            case_yaml = (f"      case: runnable\n      case_path: {case_path}")
        else:
            n_unavail += 1
            case_yaml = f"      case: unavailable\n      reason: {block(reason, 8)}"

        labels = []
        # Ordered by baseline rank, then name. DuckDB's row order is not stable
        # across runs, and an unordered emission makes every regeneration
        # produce a gratuitously different file.
        for p in sorted(positives.get(mid, []), key=lambda x: (x["rank"], x["drug"])):
            labels.append(render_label(
                p["drug"], p["drugbank"],
                "matrix_on_label" if p["on_label"] else "matrix_off_label",
                f"everycure/matrix-scores {mid} rank_drug={p['rank']}/{p['of_total']}",
                stamp))
        for n in sorted(negatives.get(mid, []), key=lambda x: x["drug"])[:args.max_negatives]:
            labels.append(render_label(
                n["drug"], n["drugbank"], "matrix_known_negative",
                f"everycure/matrix-scores {mid} is_known_negative (unscored row; "
                f"resolved via drug-list.translator_id)", stamp))

        entries.append(render_entry(eid, mid, dname, code, sym, case_yaml, labels,
                                    gene, picked, reason, hpo, inh))

    desc = (f"MATRIX-derived benchmark entries, generated {args.queried} by "
            f"bench/extract/benchmark_entries.py. {len(entries)} monogenic "
            f"neurological / musculoskeletal rare diseases carrying at least one "
            f"curated MATRIX label, of which {n_runnable} have a runnable "
            f"representative case and {n_unavail} are marked unavailable with a "
            f"stated reason. Positives are everycure on-label / off-label "
            f"indications and carry a MATRIX rank; negatives are is_known_negative "
            f"rows, which MATRIX never scored and which therefore have no baseline "
            f"rank by construction. Cases are representative, not real patients: a "
            f"real ClinVar pathogenic variant in the real causal gene.")

    with open(args.out_set, "w") as fh:
        fh.write(HEADER.format(queried=args.queried, n=len(entries),
                               runnable=n_runnable, unavail=n_unavail))
        fh.write("description: " + block(desc, 2) + "\n\nentries:\n")
        fh.write("\n".join(entries) + "\n")

    npos = sum(len(positives.get(m, [])) for m, _, _, _ in shortlist)
    nneg = sum(min(len(negatives.get(m, [])), args.max_negatives)
               for m, _, _, _ in shortlist)
    print(f"wrote {args.out_set}")
    print(f"  entries        {len(entries)} ({n_runnable} runnable, {n_unavail} unavailable)")
    print(f"  positives      {npos}")
    print(f"  negatives      {nneg} (capped at {args.max_negatives}/entry)")
    print(f"  cases          {args.out_cases}/")
    return 0


def render_label(drug, drugbank, basis, accession, stamp):
    return (f"      - drug_name: {q(drug)}\n"
            f"        drugbank_id: {q(drugbank)}\n"
            f"        basis:\n          basis: {basis}\n"
            f"        provenance:\n"
            f"          kind: database\n"
            f"          source: matrix_every_cure\n"
            f"          accession: {q(accession)}\n"
            f"          queried: {q(stamp)}\n")


def render_entry(eid, mid, dname, code, sym, case_yaml, labels, gene, picked, reason, hpo, inh):
    note = (f"Causal gene from Orphanet {code} ('{gene['assoc']}'), "
            f"HGNC:{gene['hgnc']} Ensembl:{gene['ensembl']} "
            f"UniProt:{gene['swissprot']} locus {gene['locus']}"
            + (f", validated by PMID {gene['pmid']}" if gene["pmid"] else "")
            + f". Inheritance per Orphanet: {', '.join(inh) if inh else 'not recorded'}. "
            + f"{len(hpo)} HPO annotations.")
    if picked:
        v = picked["row"]
        note += (f" Variant: ClinVar VariationID {v['VariationID']} "
                 f"({v['RCVaccession']}), {v['ClinicalSignificance']}, "
                 f"{picked['stars']}-star ({v['ReviewStatus']}), classified "
                 f"{picked['kind']} -> {picked['consequence']}.")
        if picked["consequence"] == "nonsense_or_frameshift_with_nmd":
            note += (" NMD is assumed, not verified: variant_summary.txt carries no "
                     "exon structure, so a PTC in the final exon would escape NMD. "
                     "This affects endogenous_adaptation_plausible only.")
    out = [f"  - entry_id: {eid}",
           f"    disease:",
           f"      mondo_id: {mid}",
           f"      name: {q(dname)}",
           f"      orphanet_id: {q(code)}",
           f"    causal_gene_symbol: {sym}",
           f"    case:",
           case_yaml,
           f"    labels:"]
    out.append("".join(labels).rstrip("\n") if labels else "      []")
    # `unscorable_reason` declares "this entry has no labels on purpose". An
    # entry whose case is Unavailable still has labels, and they are scored as
    # NotRun and do count toward coverage, so setting it here would wrongly
    # imply they are excluded. The reason already travels on CaseAvailability.
    if reason and not labels:
        out.append(f"    unscorable_reason: {block(reason, 6)}")
    out.append(f"    notes: {block(note, 6)}")
    return "\n".join(out) + "\n"


def write_case(path, case_id, dname, mid, gene, v, picked, zyg, tissues, hpo, code, queried):
    zygosity, sex = zyg
    hpo_lines = "\n".join(f"  - {hid} # {term}" for hid, term in hpo[:12]) or "  []"
    tis_lines = "\n".join(f"  - {t}" for t in tissues)
    with open(path, "w") as fh:
        fh.write(f"""# GENERATED benchmark case -- do not hand-edit.
#
# Produced by bench/extract/benchmark_entries.py on {queried}.
#
# This is a REPRESENTATIVE case, not a real patient: a real ClinVar pathogenic
# variant in the real Orphanet causal gene for this disease, assembled into the
# normalized form Layer 1a consumes. It exists so the benchmark can measure the
# full pipeline including the variant gate, rather than a disease-level
# retrieval arm that skips it (OQ-4).
#
# gene      Orphanet {code}: {gene['assoc']}
#           HGNC:{gene['hgnc']} Ensembl:{gene['ensembl']} UniProt:{gene['swissprot']}
# variant   ClinVar VariationID {v['VariationID']} ({v['RCVaccession']})
#           {v['ClinicalSignificance']}, {picked['stars']}-star: {v['ReviewStatus']}
#           classified as {picked['kind']}
# tissue    derived from this disorder's Orphanet HPO annotations
case_id: {case_id}
disease_name: {q(dname)}
disease_id: {mid}
gene_symbol: {gene['symbol']}
variant_hgvs: {q(v['Name'])}
consequence: {picked['consequence']}
zygosity: {zygosity}
""")
        if sex:
            fh.write(f"sex: {sex}\n")
        fh.write(f"target_tissues:\n{tis_lines}\nphenotypes_hpo:\n{hpo_lines}\n"
                 f"current_medications_rxnorm: []\n")


HEADER = """# MATRIX-derived benchmark set, v0.1 -- ARCHITECTURE.md section 7, D-019.
#
# GENERATED by bench/extract/benchmark_entries.py on {queried}. Do not hand-edit;
# re-run the script. The hand-curated anchor entries live in
# bench/labeled_set.yaml and are deliberately NOT merged into this file: they
# carry evidence this one does not (an internal cohort, a read of the source
# PDFs) and they measure the mechanistic route rather than breadth.
#
#   entries     {n}
#   runnable    {runnable}
#   unavailable {unavail}
#
# Read the metrics from this set with three things in mind:
#
#   1. Negatives have NO MATRIX baseline rank. All 38,408 is_known_negative
#      rows are in matrix-scores' unscored residue -- no rank_drug, no
#      source_ec_id. They test OUR specificity; they say nothing about MATRIX's.
#   2. Positives are curated INDICATIONS. Most are symptomatic therapies, which
#      is the half of the problem D-007 assigns to the formulary baseline, not
#      to the paralog route. Low recall here is expected and is not the same
#      failure as missing a paralog-route answer.
#   3. Cases are representative, not real. The variant is real and cited; the
#      pairing of that variant with that patient context is constructed.
#
"""


if __name__ == "__main__":
    sys.exit(main())
