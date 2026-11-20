# Benchmark harness

The §7 component: what turns "it works on the two cases we built it around" into
a number. Design and the findings that shaped it are in `docs/decisions.md`
`D-018` (the harness) and `D-019` (the generated set); this file is how to run it.

## Layout

| Path | What |
|---|---|
| `bench/labeled_set.yaml` | **anchor set** — 2 hand-verified entries (ADSS1, CDKL5). Deep, hand-read sources, measures the mechanistic route |
| `bench/labeled_set_matrix.yaml` | **generated set** — 32 MATRIX-derived entries, 16 runnable. Broad, measures recall and specificity at scale |
| `bench/cases/` | generated representative cases, one per runnable entry (do not hand-edit) |
| `bench/screens/rarebase_cdkl5.yaml` | the CDKL5 anchor's Slot 2 measurement, as the file `ScreenLibrary::builtin()` parses and `--screens` loads (`D-079`). Every row names the document and the locus carrying its number |
| `cases/` | the hand-written anchor cases |
| `bench/extract/matrix_extract.py` | one-off Parquet→CSV extract of the MATRIX baseline arm |
| `bench/extract/benchmark_entries.py` | one-off generator for the MATRIX-derived set and its cases |
| `bench/extract/paralog_redundancy_flister2024.py` | one-off extract of the AbbVie 36K paralog screen into the TSV Layer 1 reads (`D-023`) |
| `bench/ablation/dimension_ablation.py` | throwaway probe over an emitted Layer 1 JSON: what the ranking would be on computed evidence alone, and what would settle a contested order (`D-030`, `D-047`, `D-071`). Reads the report's own weight vector since `D-072` |
| `crates/bench/` | `dr-bench` — scoring, metrics, baseline arms |
| `data/benchmark/` | bulk downloads and extracts (gitignored, ~4.1 GB) |

**The two sets are deliberately not merged** (`D-019`). They carry different
evidence and measure different things; averaging a deep hand-verified route into
a broad shallow one would report a single misleading recall figure. A test
asserts they stay disjoint.

## Running it

Scoring is deterministic and offline. Without `--live`, entries are reported as
*not attempted* rather than as misses:

```
cargo run -p dr-cli -- bench run --matrix-baseline data/benchmark/matrix_baseline.csv
cargo run -p dr-cli -- bench run --labeled-set bench/labeled_set_matrix.yaml \
    --matrix-baseline data/benchmark/matrix_baseline.csv
```

With `--live`, each runnable entry goes through Layer 1 → 3 against live
sources first:

```
cargo run -p dr-cli -- bench run --matrix-baseline data/benchmark/matrix_baseline.csv --live
cargo run -p dr-cli -- bench run --labeled-set bench/labeled_set_matrix.yaml \
    --matrix-baseline data/benchmark/matrix_baseline.csv --live
```

`--format csv` dumps one row per labeled pair; `--format json` dumps the whole
report including per-slot withholding reasons.

## Refreshing the data

Four files from Every Cure (`D-003`, CC-BY). Only the scores are large:

```
cd data/benchmark/matrix
curl -L -O https://huggingface.co/datasets/everycure/indications-list/resolve/main/data/train-00000-of-00001.parquet
curl -L -O https://huggingface.co/datasets/everycure/disease-list/resolve/main/data/train-00000-of-00001.parquet
curl -L -O https://huggingface.co/datasets/everycure/drug-list/resolve/main/data/train-00000-of-00001.parquet
# scores: 11 shards, ~348 MB each. Fetch sequentially — parallel range reads
# earn HTTP 429 with a retry-after.
```

Then extract the baseline arm for every disease in both labeled sets:

```
MIDS=$(grep -h "mondo_id:" bench/labeled_set_matrix.yaml bench/labeled_set.yaml \
       | awk '{print $2}' | sort -u | tr '\n' ' ')
python3 bench/extract/matrix_extract.py \
    --scores 'data/benchmark/matrix/scores/*.parquet' \
    --drugs data/benchmark/matrix/drug-list.parquet \
    --out data/benchmark/matrix_baseline.csv $MIDS
```

### Regenerating the MATRIX-derived set

Needs three more downloads, each into its own directory under
`data/benchmark/` (untrusted-data rule):

```
# Orphanet (CC-BY), ~77 MB total
curl -o data/benchmark/orphanet/en_product6.xml      https://www.orphadata.com/data/xml/en_product6.xml
curl -o data/benchmark/orphanet/en_product4.xml      https://www.orphadata.com/data/xml/en_product4.xml
curl -o data/benchmark/orphanet/en_product9_ages.xml https://www.orphadata.com/data/xml/en_product9_ages.xml
# ClinVar, ~456 MB
curl -o data/benchmark/clinvar/variant_summary.txt.gz \
    https://ftp.ncbi.nlm.nih.gov/pub/clinvar/tab_delimited/variant_summary.txt.gz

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
    --queried $(date +%F)
```

Re-run the baseline extract afterwards if the disease set changed. Needs
`duckdb` (Python). This is data prep, not pipeline code — the Rust side reads
only the generated YAML and CSV.

**The generator is deterministic.** Against unchanged inputs, two runs produce
byte-identical YAML — labels are ordered by baseline rank then name, not by
DuckDB's row order. So a diff after regenerating is real news: it means an
upstream source changed, not that the query came back shuffled.

## Reading the output honestly

Three things in the report are easy to misread, and are deliberate:

- **`n/a` is not zero.** Every rate over an empty denominator prints `n/a`. A
  recall of `0.0%` means we attempted positives and returned none; `n/a` means
  we attempted none.
- **`NOT ATTEMPTED` is not a miss.** It means Layer 1a's gate could not be
  evaluated — no derivable variant, no assignable tissue, or a gain-of-function
  mechanism where the paralog route does not apply. The reason is printed next
  to the status. It is excluded from every scored denominator and shows up in
  `coverage`. Its labels still count, as `NOT RUN`.
- **`baseline: not covered` is not a bad baseline rank.** It means that arm
  never scored the pair.
- **`#n/N`'s denominator is drugs MATRIX actually ranked for that disease**, not
  rows it holds. The two differ: the unscored residue that carries the
  known-negative flags lives in the same table (`D-019`). Including it inflated
  every denominator by a handful — fixed, but worth knowing if an older CSV
  turns up, since the symptom is a rank that looks very slightly better than it
  is rather than an error.
- **A perfect false-positive rate under full abstention means nothing.**
  Specificity is only informative *conditional on emitting something*. A run
  that emits zero candidates scores 0 false positives trivially; read that line
  next to `abstention` and `unlabeled emissions`, never alone.
- **The anchor arm is handed one of its two answers** (`D-044`). The Rarebase
  allopurinol -> CDKL2 measurement is compiled into `ScreenLibrary::builtin()`
  and the two ADSS2 papers into `CURATED_LITERATURE_MEASUREMENTS`. Both are
  sourced, hand-read evidence and both are legitimate in a normal run; they
  also mean `recall @1` on `bench/labeled_set.yaml` measures a pipeline that
  already holds the result. Pass **`--no-curated`** to withhold them. Expect
  the withheld run to find less — that is the measurement, not a regression —
  and never compare a withheld number against an admitted one as though they
  were the same arm. Since `D-079` the screen half of that is a **file**,
  `bench/screens/rarebase_cdkl5.yaml`, and `--screens <path>` loads it
  regardless of `--no-curated`: `--no-curated --screens bench/screens/rarebase_cdkl5.yaml`
  reproduces the curated CDKL5 anchor report byte for byte, which is a third
  arm and not a blinded one. Say which of the three any anchor figure came
  from. `CURATED_LITERATURE_MEASUREMENTS` has no such file and is still only
  on or off.

## Known limits

**Of the anchor set:**

- It holds **two entries**. It is not meant to grow — the generated set is where
  breadth lives.
- **Specificity is unmeasurable on the anchors.** MATRIX has zero
  `is_known_negative` rows for all three anchor MONDO terms, and the obvious
  candidates (clozapine for CDKL5, penicillamine for ADSS1 myopathy) would be
  scored against the same FDA labels Layer 3 already reads — circular, so they
  are not entered.
- **ADSS1 myopathy carries no labels at all** (one curated indication exists
  across all three anchor terms). It runs to measure abstention and emission
  behaviour only, and says so via `unscorable_reason`.

**Of both sets, for fitting the dimension weights** (`D-072`):

- **Neither set labels a paralog.** `labels` names a *drug*, which says nothing
  about which target the drug should have been reached through, so no number of
  drug labels can constrain one of Layer 1's seven dimension weights. The
  generated set carries **0** `paralog_answer` entries across 32.
- **The anchor set carries the only two that exist**, and one of them is
  degenerate: ADSS1 has exactly one human paralog in Compara, so ADSS2 is first
  in a field of one and every weight vector ranks it the same way. **One
  informative ranking, against a bar of 12** — `dr rank support` counts it, and
  `dr rank fit` refuses rather than fitting seven weights to one example.
- **The one informative answer is circular, and through two dimensions.**
  Silvestre 2024 (PMID:38326557) makes CDKL2 the answer and is also the
  provenance of `substrate_overlap` 0.900 **and** `published_compensation`
  0.850 — 0.30 of the designed scale. Recorded rather than corrected, because
  correcting it would leave no answers at all. `dr rank support` **measures**
  this against the Layer 1 report and names the dimensions; it used to read a
  hand-set `shares_a_source_with_a_dimension` boolean that nothing checked, and
  that boolean claimed ADSS1 was circular too, which it is not — its citation
  feeds Layer 2's Slot 2 and no ranked dimension.
- Adding a `paralog_answer` is hand-curation with no upstream source — nothing
  publishes "the paralog that compensates for gene X" the way ClinVar publishes
  a variant. A test pins the current counts, so one appearing without that test
  changing is a label someone added without saying where it came from.

**Of the generated set:**

- **Negatives have no MATRIX rank, by construction.** All 38,408
  `is_known_negative` rows live in `matrix-scores`' unscored residue. They test
  *our* specificity and say nothing about MATRIX's (`D-019`).
- **Positives are curated indications, mostly symptomatic.** That is the half of
  the problem `D-007` assigns to the formulary baseline, not to the paralog
  route. Low recall here is expected and is **not** the same failure as missing
  a paralog-route answer.
- **Cases are representative, not real patients.** A real, cited ClinVar
  pathogenic variant in the real causal gene, assembled into a case the pipeline
  can run. Every generated case says so in its header.
- **16 of 32 entries are declined**, with the reason recorded rather than
  guessed around: 5 have no brain or skeletal-muscle tissue in their HPO
  annotations, 4 have no ClinVar variant whose `PhenotypeIDS` names this
  disease, 4 have no disease-linked variant whose consequence is readable from
  its HGVS name (missense and in-frame indels are excluded on purpose), and 3
  are gain-of-function genes where paralog upregulation is contraindicated.
- **The variant must be linked to the entry's own disease.** ClinVar pools a
  gene's pathogenic variants across every disorder it causes, so `PhenotypeIDS`
  is required to name the entry's MONDO id or Orphanet code. This caught RYR1
  malignant hyperthermia being paired with a frameshift that causes central
  core myopathy instead. The gate is the submitters' own annotation: it shows
  somebody deposited the variant *for this disease*, not that it is typical.
- **NMD is assumed for PTC variants, not verified.** `variant_summary.txt`
  carries no exon structure, so a PTC in the final exon would escape NMD. This
  affects `endogenous_adaptation_plausible` only; each affected entry records
  the assumption in `notes`.
- **MATRIX's own curation is not perfect.** It lists olipudase alfa as an
  on-label indication for achondroplasia, which is an ASMD drug. Labels are
  taken as given rather than second-guessed, but a surprising miss is worth
  checking against the label before believing it.
