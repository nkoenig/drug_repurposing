# Agent guidance — drug_repurposing

Read this before doing anything in this repo. `ARCHITECTURE.md` is the design; this file is the operating rules.

## What this project is

Software that takes a confirmed rare monogenic disease case — gene, variant, clinical context — and returns a ranked, evidence-backed list of **already-approved drugs** that might improve quality of life. "Treatment" is deliberately broad: fewer seizures, better motor or GI function, slower decline. It does not have to correct the causal lesion.

Two anchor cases drive everything: CDKL5 deficiency → CDKL2 (paralog) → allopurinol, and ADSS1 myopathy → ADSS2 (paralog) → metformin.

Audience is the internal research team. There is no external deliverable, no hosted UI, and no patient-facing output. If a change only makes sense for a product we have not agreed to build, do not make it.

## Current state

| Path | What it is | Language |
|---|---|---|
| `ARCHITECTURE.md` | canonical design doc, v0.2 | — |
| `docs/decisions.md` | locked decisions and why | — |
| `docs/data-sources.md` | external sources, access status, gotchas | — |
| `docs/phase1-status.md` | plain-language status of the build | — |
| `docs/worklog.md` | what was done when, and what was **not** verified | — |
| `GEMINI.md` | Gemini CLI entry point; imports this file, holds no rules of its own | — |
| `crates/core/` | **shipped** — provenance, gene, tissue, evidence and candidate types. `tissue` is the single tissue vocabulary (invariant 6, `D-032`): `Tissue` categories, `classify()`, and `match_evidence()` returning a six-state `TissueMatch`. GTEx and SigCom LINCS spellings reconcile here and nowhere else | Rust |
| `crates/sources/` | **shipped** — provenance-carrying cache, PubTator 3, HGNC, Ensembl Compara, GTEx v8, Open Targets v4, L1000/SigCom LINCS, OpenFDA SPL clients | Rust |
| `crates/layer1/` | **shipped** — Layer 1 target selection (1a variant gate, 1b 7-dim paralog scorer, 1c upregulation ceiling). Dimension 7 (functional redundancy) loads the AbbVie 36K paralog screen via `--redundancy`; scores for ADSS1/ADSS2 from a measured double knockout, and is `NotInformative` for CDKL5/CDKL2 — not because the genes are unexpressed (A549 expresses both) but because the screens read out proliferation, which is silent on neuronal function (`D-024`, re-grounding `D-023`) | Rust |
| `crates/layer2/` | **shipped** — Layer 2 compound selection (Engine L literature, Engine S signatures + L1000 gate, Engine P pathway, Engine K demoted KG prior) | Rust |
| `crates/layer3/` | **shipped** — Layer 3 adversarial verification (isoform resolution, OpenFDA/OnSIDES/PubTator direction check, tissue/BBB plausibility, counter-evidence search, source-type tags, 4-slot `Candidate` assembly & DrugMechDB paths) | Rust |
| `crates/bench/` | **shipped** — benchmark harness (labeled set, metrics, MATRIX + TxGNN baseline arms) | Rust |
| `crates/cli/` | **shipped** — `dr` binary (`dr pubtator ...`, `dr layer1 ...`, `dr layer2 ...`, `dr layer3 ...`, `dr bench ...`) | Rust |
| `cases/` | **shipped** — normalized anchor case definitions (`cases/cdkl5_n1.yaml`, `cases/adss1.yaml`) | YAML |
| `bench/` | **shipped** — two labeled sets (hand-verified anchors + 32 generated MATRIX entries), generated cases, one-off extract/generator scripts, and `ablation/` (throwaway probe that measures Phase 2's computed-vs-cited criterion, `D-030`); `bench/README.md` is the runbook | YAML + Python |
| `txgnn/` | completed TxGNN evaluation; pinned legacy env, do not modify | Python 3.10 |
| `tahoe_check/` | one-off probes for the tissue-relevance question | Python |
| `data/` | source documents (clinical, slides, correspondence) | — |

**Phase 1 Layers 1, 2, and 3 are complete; the §7 benchmark harness ships as of 2026-10-22.** Seven crates ship, linted clean under `-D warnings`, covered by 254 tests that assert the invariants below rather than merely documenting them. `cargo test --workspace` from the repo root reproduces it.

The harness scores the pipeline against a labeled set with a MATRIX and a TxGNN baseline arm (`D-018`, `D-019`, `bench/README.md`). There are **two labeled sets and they are deliberately not merged**: `bench/labeled_set.yaml` holds the two hand-verified anchors (deep, hand-read sources, measures the mechanistic route) and `bench/labeled_set_matrix.yaml` holds 32 generated entries, 16 runnable (broad, measures recall and specificity at scale). Merging them would average a deep route into a shallow one and report a single misleading recall figure; a test asserts they stay disjoint.

Findings from building this that change how results should be read:

- **ORDON cannot supply negatives.** It is disease×disease with no drug axis.
- **Neither can MATRIX's `is_known_negative` rows, as `D-018` assumed.** All 38,408 of them — and all 25,046 `is_known_positive` rows — live in `matrix-scores`' **unscored residue**, with no `rank_drug` and no `source_ec_id`, therefore no drug name and no MATRIX rank. They are usable only after resolving `scores.source` (a CHEBI CURIE) through `drug-list.translator_id`, and **a negative can never carry a baseline rank**. The two label families are mutually exclusive — when one is set the other is NULL. Counting labels without splitting these populations overstates the usable set by an order of magnitude (`D-019`).
- **MATRIX is a far stronger baseline than TxGNN**, ranking allopurinol #56/1,748 for CDKL5 where TxGNN ranks it #7,077/7,957 — so that pair is differentiating against TxGNN but not against MATRIX.
- **The anchors cannot measure specificity.** One curated indication and zero known negatives exist across all three anchor MONDO terms. The generated set exists to fix that and is the first thing in this repo that makes specificity measurable at all — but **not yet in practice**: the live run abstained on 16 of 16 entries, and a system that emits nothing scores 0 false positives trivially. Read `negatives` next to `abstention`, never alone.
- **Recall against the generated set is 0%, but not for the reason this file used to give** (`D-031`). The old text said the positives are curated MATRIX *indications* unreachable by a paralog route. That is true about the **labels** and does not explain the **run**: we emitted nothing at all, unlabeled emissions were 0, so the label-mismatch question was never reached. Two populations collapsed into one explanation — `D-019`'s error a third time. `D-007` still assigns the indications half to the formulary baseline, and the figure still must not be tuned against.
- **What actually stops the run is Slot 3, uniformly** (`D-031`). Of 16 abstentions: 5 `NoTarget`, 0 `NoCompound`, **11 `AllWithheld`**. Across those 11, **1,242** candidates were considered and **Slot 3 (tissue context) blocked every single one** — 100%, in all 11 entries. Slot 2 blocked 96.1%. **Slots 1 and 4 blocked none.** For Duchenne, Layer 1 ranked 36 targets and put **UTRN** first — the textbook paralog for dystrophin — then withheld all 99 compounds. The biology was right and the documentation was missing. The two engines fail in complementary ways: Engine L finds the relation but no effect size (`OQ-13`), Engine S has effect sizes only in cancer lines (`OQ-14`). **The anchors clear the bar only because a human read their papers and because a Rarebase NGN2 neuron screen exists for CDKL5.**
- **This benchmark cannot exercise the Slot 4 gap at all** (`D-031`). `derive_phenotype_hazard_keywords` triggers on brain or muscle tissue, and the generator admits only cases having one of those — 14 brain + 2 skeletal muscle. So the only cases in the set are exactly the two families the hazard table covers, and `hazard_keywords_missing` was false for all 16. "19 negatives rejected, 0 false positives" stands, but it was earned where Slot 4 is always evaluable. `OQ-6` is invisible here by construction.
- **Compare multi-domain paralogs over the shared domain, never whole-protein** (`D-027`, withdrawing `D-026`). `alntmscore` is normalised by alignment length, so a whole-protein score between two multi-domain proteins largely reports *what fraction of each is the shared domain*. CDKL5 is only 30% kinase domain, and the whole→domain change correlates with kinase fraction: CDK5 (97% kinase) moves +0.001, CDKL3 (48%) moves +0.437. Whole-protein scoring put CDKL2 **last** of nine; domain-restricted puts the three CDKL paralogs **first** (CDKL1 0.980, CDKL3 0.960, CDKL2 0.959). Dimension 2 is now domain-restricted and every summary names its basis.
- **Dimension 2 cannot pick a paralog within a kinase family** (`D-027`). Domain-restricted, all nine score 0.889–0.980 — a 0.09 spread, all far above the 0.5 same-fold threshold. It is a useful *filter* (it would catch a paralog that does not share the fold) and a poor *discriminator* among ones that do. So Phase 2's criterion is not "computed evidence points away from CDKL2" (that was the artifact) nor "it supports CDKL2" — it is that this dimension cannot carry that weight. ADSS1→ADSS2 is 0.990 and that anchor does have computed support on both new dimensions.
- **`--structures` and `--redundancy` are global flags and now reach every command** (`D-028`). They used to be read only in the `layer1 run` arm while Layer 2 called a Layer 1 entry point that defaulted them away, so `dr layer2 run`, `dr layer3 run` and `dr bench run --live` scored every case with dimensions 2 and 7 `Unscored` — CDKL5 at 5/7, composite 0.615 — while `dr layer1 run` with the same flags gave 6/7, 0.653. No error either way; `dr layer3 run --redundancy ...` even printed `35108 paralog pairs loaded` before discarding them. Layer 1's local inputs are now one required `Layer1Inputs` argument threaded through all three layers, and a source-level test forbids `Layer1Inputs::default()` in `layer2/src` and `layer3/src`. **Pass both flags to any command whose result you intend to quote.** **Neither benchmark's metrics are changed by the fix** (anchors byte-identical; generated set 100% abstention, recall 0%, 0 false positives either way, with 97 structure files staged to prove dimension 2 really ran); what changed is the Slot 1 evidence statement inside emitted candidates, which had been understating its own support.
- **Phase 2's success criterion is measured, and it is NOT met** (`D-030`). §9 asks that *"CDKL5 input ranks CDKL2 top paralog on **computed** evidence rather than **cited** evidence."* Ablating each candidate's own `primary`-tier dimensions: **CDKL1 0.584 beats CDKL2 0.542.** CDKL2 has two cited dimensions, not one — `substrate_overlap` 0.900 and `published_compensation` 0.850 — and the load-bearing one is `substrate_overlap`: dropping dimension 6 alone leaves CDKL2 #1, because its rivals lose theirs too. **ADSS1 cannot exercise the criterion at all** — Ensembl returns exactly one human paralog, so ADSS2 is #1 in a field of one (it does hold 0.772 on computed evidence, which is a score and not a ranking). The dimension that could settle CDKL5 is 7, and it needs `OQ-9`'s assay. Do not tune weights until CDKL2 wins; that is fitting the scorer to a conclusion. Reproduce with `python3 -I bench/ablation/dimension_ablation.py <layer1.json>`, which self-checks against the Rust composites before printing.
- **A measured-low dimension is worse than an unmeasured one, and that decided the above** (`OQ-12`, opened by `D-030`). `composite_score` excludes unscored dimensions from the denominator — right, against fabricating zeros — so a candidate is punished for having been investigated. CDKL2's `knockout_phenotype_overlap` is 0.125 and CDKL1's was never measured; had CDKL2's been unmeasured it would score **0.6258 and hold #1** instead of 0.5423 at #2. The whole 0.042 margin is this artifact. Read any composite next to its `scored_count`, and **never compare two candidates at different counts without checking this**.
- **Ablations must drop dimensions per candidate, not uniformly** (`D-030`). Dropping a fixed dimension list for everyone discards *computed* results that live in those dimensions: CDK5's `published_compensation` is `0.0000` at `database` tier — PubTator queried, nothing found, which `D-015` makes a scored negative — and removing it inflates CDK5 from 0.486 to 0.703. My first ablation did this and would have reported "CDKL2 is #15 on computed evidence." Test C in the script keeps that variant, labelled, because "what if we had never built this dimension" is a different and fair question.

- **Tissue was a string in six places, and the Slot 3 comparison could not match anything** (`D-032`, now invariant 6). GTEx spells a tissue `Organ_Subregion`; SigCom LINCS uses a UBERON label. The gate asked whether one *contains* the other. Measured on the live cache: **0 of 156** cached signatures were reachable by **any** of the 18 cases' 5 distinct `target_tissues` strings — never, not rarely. The same rewrite found `Kidney_Cortex` classified as brain (two sites tested `contains("cortex")`), heart folded into skeletal muscle, and two fail-opens crediting tissue context to a case with no known target tissue — `D-020`'s Slot 4 defect with an unnoticed twin in Slot 3. **Measured by controlled A/B** (same warm cache, only the binary differs): abstention **100% → 81.2%**, emissions **0 → 3**, three entries stopped abstaining, all three emitting on `central nervous system` signatures. I had predicted the fix would buy no emission, on the reasoning that Engine S discards `BRD-…` signatures before the tissue gate — **it does not**, and the tissue comparison was the only thing holding them back.
- **The 3 new emissions are not a result, and chasing them found two broken gates** (`D-033`, `D-034`, both **unfixed**). They are `BRD-A32241587`, `PD-0325901`, `BRD-K36651625` — two are Broad screening-library IDs naming no drug, against a project premise of **already-approved drugs**. (a) **Slot 2's L1000 effect size is a rank artifact.** `enrich_rank` is posted a **single gene**; the returned `zscore` is rank-based and saturates — 348 cached hits, **74 distinct values all near ±1.73**, one recurring **42 times to 16 decimal places** — and it is passed into `MeasuredEffect`'s `log2_fold_change` parameter and exponentiated, so **every L1000 candidate reports ≈3.3x**. The number cannot vary with the effect. No endpoint this client speaks to returns a per-gene fold change and **0 cached responses contain one**, so Slot 2 has never held a real L1000 effect size. `CLAUDE.md` already warned about this for the Enrichr route; the replacement route has the same flaw, because the lesson was filed against an instance rather than the class. (b) **Nothing checks that a candidate is a drug**: `Candidate.compound` is a bare `String`, and `is_approved()` exists only in Engine P, only to weight confidence and sort. (c) **Slot 4 passes with no label** — the OpenFDA block is `if let Some(..)` with **no `else`**, so `direction_check_passed` stays `true` and nothing records that the label was never consulted; the emitted BM-M011 candidate's four Slot 4 source tags are all PubTator *gene* relations. That is `D-020`'s own rule — an unevaluated check must never report a pass — nine lines below the comment stating it. **Two gates were broken in a way that cancelled out**, which is the third time in this project a defect has been masked by a second defect downstream.
- **A cross-date benchmark comparison needs a same-cache control arm** (`D-032`). The post-fix run wrote 1,285 fresh PubTator cache files; BM-M020 (SERPINC1) went 71 → **764** candidates considered and BM-M001 99 → 100 — **in both arms**, so both are retrieval drift and neither is attributable to code. Live retrieval moves day to day even with `D-029`'s retries; a run compared against a figure from another date is measuring two things at once.
- **A null from a fitness screen never counts against a neuronal target** (`D-024`). CDKL5/CDKL2 show no interaction in any of Flister's 20 cell lines, +0.92 in A549 — and A549 expresses both genes well (Tahoe `baseMean` 427 and 19.7), so expression does not explain it. The readout does: A549's growth does not depend on CDKL5 phosphorylating neuronal substrates. `RedundancyReading::NullResult` is carried to Layer 1, which gates on `case.target_tissues`; brain/muscle/nerve/unknown → `NotInformative`. Positive hits from the same screen still count in full. Same asymmetry as `D-017`, one layer down.
- **Tahoe is usable as a prior for these targets** (`D-024`, resolving `OQ-1`). All four genes of interest are expressed in its cancer lines. I predicted the opposite from a single H1299 data point and was wrong.
- **An unexpressed gene makes a screen uninformative, not negative** (`D-023`). The AbbVie 36K paralog screen contains CDKL5/CDKL2, but in NCI-H1299 CDKL5 sits at 0.33 and CDKL2 at 0.68 — neither is transcribed, so a double knockout cannot show that one buffers the other. Layer 1 gates on `EXPRESSION_FLOOR` and reports `NotInformative`. Scoring that null as "no buffering" would assert a negative about neuronal biology from an assay incapable of testing it, and would have landed CDKL1/CDKL5 at 0.60 off a gene that is switched off. This is `D-017`'s tissue-relevance problem one layer down, in its more dangerous direction.
- **"I could not fetch it" is not evidence about what exists** (`D-023` correcting `D-022`). A failed `curl` led to a confident written correction of `ARCHITECTURE.md` §3.1b that was itself wrong — the screen, the attribution and the 36,648 figure were all real. The page loaded first try in a browser.
- **An unevaluated check must never report a pass** (`D-020`). Slot 4 cleared compounds it had not tested whenever no hazard keyword derived from the case: `dr layer3 direction Sevoflurane --disease "Malignant hyperthermia of anesthesia"` returned *passed, Low risk* for a canonical triggering agent, having searched the label for `[]`. It now fails closed. `derive_phenotype_hazard_keywords` still covers only the seizure and myopathy families (`OQ-6`).
- **Generated cases are representative, not real patients**: a real, cited ClinVar pathogenic variant in the real Orphanet causal gene. 16 of 32 entries are declined rather than guessed at — 5 with no brain or skeletal-muscle tissue, 4 with no ClinVar variant whose `PhenotypeIDS` names the disease, 4 with no disease-linked variant whose consequence is readable from its HGVS name, 3 gain-of-function genes where paralog upregulation is contraindicated. **ClinVar pools a gene's variants across every disorder it causes**, so the variant must be linked to the entry's own disease — this caught RYR1 malignant hyperthermia being paired with a frameshift that causes central core myopathy.

`OQ-4` is **resolved** (`D-019`): ClinVar supplies the variant, so the set scaled to §7's 20-50 without hand-curation and without dropping Layer 1a. The live run completes 16 of 16 runnable entries with zero failures and zero emissions. What remains open is `OQ-5` — demonstrating a differentiating result against MATRIX, still zero — and `OQ-6`, hazard-keyword coverage outside the two anchor phenotype families.

**The generator is deterministic and its two scripts agree.** Re-running `benchmark_entries.py` against unchanged inputs produces byte-identical YAML, so a diff after regenerating means an upstream source moved. `matrix_extract.py` and the generator now compute the same per-disease denominator — both counting only rows MATRIX actually ranked, which is the `D-019` split applied a second time.

**Reproducing Layer 1, Layer 2, Layer 3, the benchmark, and Engine L two-step retrieval:**

```
cargo run -p dr-cli -- bench run --matrix-baseline data/benchmark/matrix_baseline.csv
cargo run -p dr-cli -- bench run --matrix-baseline data/benchmark/matrix_baseline.csv --live
cargo run -p dr-cli -- bench run --labeled-set bench/labeled_set_matrix.yaml --matrix-baseline data/benchmark/matrix_baseline.csv
cargo run -p dr-cli -- bench run --labeled-set bench/labeled_set_matrix.yaml --matrix-baseline data/benchmark/matrix_baseline.csv --live
cargo run -p dr-cli -- layer3 run cases/adss1.yaml
cargo run -p dr-cli -- layer3 run cases/cdkl5_n1.yaml
# ... and the same two with dimensions 2 and 7 computed (D-028). The flags are
# global, so they work on layer1/layer2/layer3/bench alike:
cargo run -p dr-cli -- --structures /tmp/dr-structures --redundancy data/benchmark/flister2024/h1299_paralog_gi.tsv layer3 run cases/cdkl5_n1.yaml
cargo run -p dr-cli -- layer3 direction Clozapine --disease "CDKL5 epilepsy" --target CDKL5
cargo run -p dr-cli -- layer3 direction Penicillamine --disease "ADSS1 myopathy" --target ADSS1
cargo run -p dr-cli -- layer2 run cases/adss1.yaml
cargo run -p dr-cli -- layer2 run cases/cdkl5_n1.yaml
cargo run -p dr-cli -- layer1 run cases/adss1.yaml
cargo run -p dr-cli -- layer1 run cases/cdkl5_n1.yaml
```

Responses cache to `./.dr-cache/<source>/<date>/<hash>.json`; a re-run reports the original query date, not today's.

**Every request retries with exponential backoff** (`D-029`): 4 attempts, 0.5 s / 1 s / 2 s, `Retry-After` honoured in seconds and capped. Only transport failures and `408/425/429/500/502/503/504` are retried — **a 404 is an answer**, which `openfda` depends on, and a 400 is our own bug. A failed fetch is never cached, and `FetchError::Unavailable { attempts }` distinguishes "we gave up" from "no such record", so a report carrying it is short of data rather than wrong about it. Before this, a host refusing for a few seconds silently cost a benchmark run its coverage: four live runs of the same 16-entry set ran **0, 14, 15** entries without the retry and **16 of 16 with 0 failures** with it. Coverage is no longer weather-dependent, and the negative count stopped drifting (19 vs 18) — but a `coverage` figure is still worth reading next to any specificity claim.

## Non-negotiable invariants

These exist because each one corresponds to an error already made in this project's source material. Breaking one is a correctness bug, not a style preference.

**1. The four-slot evidence contract.** A candidate is not emitted unless all four slots are filled, each with a source: target justification, compound→target effect with an effect size and citation, tissue/context plausibility, safety direction. An empty slot *blocks emission* — it does not lower a score. Three of four is not "pretty good."

**2. Inferred never becomes stated.** `Provenance::Inferred` has no transition to `Provenance::Primary` anywhere in the API surface. If you find yourself wanting one, you have misunderstood the design. A claim's tier travels with it into the score.

**3. Genes are accessions, not strings.** `GeneRef` carries a resolved UniProt/Ensembl/NCBI accession. Symbol strings are input, never identity. This covers both paralog ambiguity (which ADSS?) and symbol history (HGNC renamed `ADSS`→`ADSS2` and `ADSSL1`→`ADSS1`; a pre-2021 paper using the old spelling will silently fail a modern lookup, and the failure looks like absence rather than error).

**4. Every external query is cached with its query date.** A case must be reproducible and auditable months later. The cache key is `(source, query, date)`.

**5. Deterministic code scores; models retrieve, extract and critique.** An LLM never produces a rank or a final score. It may propose a claim only by citing a retrieved source.

**6. Tissues are categories, not strings.** `dr_core::tissue::Tissue` is the only tissue identity; `classify()` and `match_evidence()` are the only comparisons. Never `contains`, never a hand-rolled keyword list. Vocabularies disagree by construction — GTEx writes `Brain_Cortex` and `Muscle_Skeletal`, SigCom LINCS writes `central nervous system` and `skin of body`, and neither is a substring of the other, so a substring test between them returns false forever rather than sometimes. This is invariant 3 with "gene" swapped for "tissue"; it was unnamed until `D-032` and the omission cost three bugs, including a Slot 3 gate that could not match **one** of 156 cached signatures. `TissueMatch` has six states because an unrecognised vocabulary term is a claim about our table and a mismatch is a claim about biology — only `Match` satisfies Slot 3, and an unknown or too-coarse label never does. Extending the category list is routine; comparing tissue strings anywhere is a correctness bug.

## Scientific honesty rules

**Never fabricate a citation.** If a PMID, accession or effect size is not in hand from an actual retrieval, it does not go in the output — not as a placeholder, not as "e.g.", not as a plausible-looking example. This is the single easiest way to destroy the project's value.

**Knowledge-graph output is never mechanistic evidence.** TxGNN and MATRIX scores enter only as a symptomatic formulary baseline and a contraindication signal, tier "computational prediction." They are structurally blind to paralog compensation — that is the measured result in section 1, not an assumption. Do not let a KG score fill slot 2.

**L1000 has three measurement tiers; check which one a target is in.** `lm=1` directly measured (978 genes), `bing=1` well-supported inference, neither = noise. Measured for our targets: CDKL2 `lm=0,bing=1`, ADSS2 `lm=0,bing=1`, XDH `lm=0,bing=1`, CDKL5 `lm=0,bing=0`. So L1000 is usable at an inference tier for the paralog targets but not for CDKL5 itself. Do not blame imputation for the ADSS1 cytotoxic-noise result — that came from the open Enrichr route returning signature *membership* instead of fold-change and q-values, plus no muscle cell line in the panel.

**Do not use the n=9 pilot's effect size as a target or a training signal.** It is an uncontrolled, open-label, off-label cohort with caregiver-reported seizure diaries. The −63.2% median is a positive label, not a calibrated effect size, and the comparison to ganaxolone's ~38% is against a blinded RCT — different designs measured differently. Tuning a ranker against "allopurinol worked, 63%" encodes a number the Phase IIb is likely to regress toward.

**Abstention is a valid, valuable output.** "No druggable paralog, no measured upregulator, here is specifically why, here is what would change the answer" is a real result. Every case produces a report with a verdict field; negatives are the same pipeline, not a separate path. Track abstention rate as a metric — **and never report it without its stage breakdown** (`D-031`): `NoTarget`, `NoCompound` and `AllWithheld` are three different claims about the world, only the first is a statement about the disease, and an `AllWithheld` carrying `hazard_keywords_missing` is a statement about our own table. A bare abstention rate is not a finding.

## Language and stack rules

**Rust for all platform code.** Rationale in `ARCHITECTURE.md` section 8: this workload is typed data plumbing, HTTP clients, large columnar files and deterministic scoring, and the type system is what makes invariants 1–3 structural rather than conventional.

**Python is allowed in exactly three places**, and nowhere else:
- `txgnn/` — pinned to Python 3.10 / torch 1.13 / DGL 0.9.1 against a removed DGL API. Not portable, not in the hot path. Communicates by writing CSVs; the Rust side shells out and parses. **Do not attempt to port or upgrade it.**
- `sidecar/paperqa/` — PaperQA2 behind a JSON contract. Planned; reimplement in Rust in Phase 2 only if Engine L survives its week-one test.
- one-off diagnostic probes (`tahoe_check/`, `bench/extract/`, `bench/ablation/`), clearly marked as throwaway. `bench/ablation/dimension_ablation.py` does arithmetic over an emitted Layer 1 JSON and self-checks against the Rust composites before printing; it never produces a score the pipeline consumes.

Adding a Python dependency to the main pipeline requires a decision record in `docs/decisions.md`.

**No Postgres, no Docker Compose, no Prefect, no Kedro** for now. SQLite via `sqlx` for the evidence store, DuckDB/polars over Parquet for bulk analytics, a `tokio` task graph for orchestration. One binary and a data directory. Postgres is the upgrade path when the work goes multi-user.

**BLASTP and Foldseek are external binaries.** Shell out. Do not vendor or reimplement. Foldseek is installed and wired (`dr --structures <dir>`, `D-025`/`D-026`); dimension 2 computes. `easy-search`'s third positional is an output **path**, not a stream — passing `stdout` writes a file called `stdout` and looks exactly like "no alignment found". `-e inf` is required for pairwise use.

## Things not to build

- Another all-pairs knowledge-graph scorer. Every Cure's MATRIX exists, is CC-BY, and publishes 39.5M drug×disease scores. Consume it as data.
- A paralog layer sourced from a knowledge graph. None of them have paralog edges — not Monarch, PrimeKG, RTX-KG2 or ROBOKOP. Build it from PANTHER families plus Ensembl Compara, annotated with CRISPR redundancy datasets.
- Variant prioritization from raw VCF. Out of scope; delegate to Exomiser if ever needed.
- A patient- or family-facing interface. No platform output reaches a family except through their clinician.

## Working conventions

- Snapshot tests (`insta`) over engine outputs — the question that matters is "did this refactor change what we emit for CDKL5?"
- Every CLI subcommand runnable standalone and able to dump a tidy CSV. This is the mitigation for losing notebooks.
- `tracing` spans are the provenance trace; structure them accordingly.
- When a design decision gets made in conversation, write it to `docs/decisions.md` with its rationale. The reason v0.1 needed a rewrite is that its assumptions were never recorded next to their evidence.
- This file is the single authoritative copy of the operating rules. `GEMINI.md` imports it with `@./CLAUDE.md` and contains no rules of its own — **do not create a second copy for another agent**, point the new file here instead. Two copies drift, and stale guidance has already misled a session in this repo.
- Log substantive work in `docs/worklog.md`, recording what was verified and what was not. A later session needs to tell at a glance which claims are safe to build on.

## When you are unsure

Prefer abstention and a question over a plausible-looking answer. This project's failure mode is not missing a candidate — it is emitting a confident one that a clinician acts on. The grumpy-detective instinct in `ARCHITECTURE.md` section 5 applies to the agent writing the code, not just the code being written.
